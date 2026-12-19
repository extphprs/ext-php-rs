//! Types and functions used for throwing exceptions from Rust to PHP.

use std::{ffi::CStr, fmt::Debug, ptr};

use crate::{
    class::RegisteredClass,
    error::{Error, Result},
    ffi::{
        _zend_known_string_id, _zend_known_string_id_ZEND_STR_FILE,
        _zend_known_string_id_ZEND_STR_LINE, _zend_known_string_id_ZEND_STR_TRACE,
        DEBUG_BACKTRACE_IGNORE_ARGS, ext_php_rs_executor_globals, zend_fetch_debug_backtrace,
        zend_get_executed_filename, zend_get_executed_lineno, zend_known_strings,
        zend_std_write_property, zend_throw_exception, zend_throw_exception_object,
    },
    flags::ClassFlags,
    types::{ZendLong, ZendObject, ZendStr, Zval},
    zend::{ClassEntry, ExecutorGlobals, ce, has_pending_oom},
};

/// Result type with the error variant as a [`PhpException`].
pub type PhpResult<T = ()> = std::result::Result<T, PhpException>;

/// Represents a PHP exception which can be thrown using the `throw()` function.
/// Primarily used to return from a [`Result<T, PhpException>`] which can
/// immediately be thrown by the `ext-php-rs` macro API.
///
/// [`From`] is implemented for [`String`], [`&str`], [`crate::error::Error`]
/// and, behind the `anyhow` feature, `anyhow::Error`. Implement [`From<T>`]
/// for your own error type to return it from these functions.
#[derive(Debug)]
pub struct PhpException {
    message: String,
    code: i32,
    ex: &'static ClassEntry,
    object: Option<Zval>,
}

impl PhpException {
    /// Creates a new exception instance.
    ///
    /// # Parameters
    ///
    /// * `message` - Message to contain in the exception.
    /// * `code` - Integer code to go inside the exception.
    /// * `ex` - Exception type to throw.
    #[must_use]
    pub fn new(message: String, code: i32, ex: &'static ClassEntry) -> Self {
        Self {
            message,
            code,
            ex,
            object: None,
        }
    }

    /// Creates a new exception instance from a message, using the default PHP
    /// `Exception` type as the exception type, with an integer code of
    /// zero.
    ///
    /// # Parameters
    ///
    /// * `message` - Message to contain in the exception.
    #[must_use]
    pub fn from_message(message: String) -> Self {
        Self::new(message, 0, ce::exception())
    }

    /// Creates an instance of an exception from a PHP class type and a message.
    ///
    /// # Parameters
    ///
    /// * `message` - Message to contain in the exception.
    #[must_use]
    pub fn from_class<T: RegisteredClass>(message: String) -> Self {
        Self::new(message, 0, T::get_metadata().ce())
    }

    /// Set the Zval object for the exception.
    ///
    /// Exceptions can be based of instantiated Zval objects when you are
    /// throwing a custom exception with stateful properties.
    ///
    /// # Parameters
    ///
    /// * `object` - The Zval object.
    pub fn set_object(&mut self, object: Option<Zval>) {
        self.object = object;
    }

    /// Builder function that sets the Zval object for the exception.
    ///
    /// Exceptions can be based of instantiated Zval objects when you are
    /// throwing a custom exception with stateful properties.
    ///
    /// # Parameters
    ///
    /// * `object` - The Zval object.
    #[must_use]
    pub fn with_object(mut self, object: Zval) -> Self {
        self.object = Some(object);
        self
    }

    /// Throws the exception. Always leaves an exception pending in the engine,
    /// unless the engine has queued or raised its memory limit error.
    ///
    /// Does nothing if an exception is already pending: the engine propagates
    /// that one, and throwing over it would discard its class and stack trace.
    /// Does nothing after the memory limit error either: the engine ends the
    /// request with that error.
    ///
    /// When the exception itself cannot be thrown (an interface or abstract
    /// class, a message containing a NUL byte, or an attached value that is not
    /// an object) a plain `Error` is thrown instead. Its message names the
    /// cause and carries the original message, so the failure is reported to
    /// PHP rather than to the Rust caller, which sits inside an `extern "C"`
    /// frame with no way to propagate it.
    pub fn throw(self) {
        if ExecutorGlobals::has_exception() || has_pending_oom() {
            return;
        }

        // The engine can bail out of every call below, and a bailout skips this
        // frame's destructors. So the Rust strings are copied to the Zend heap and
        // dropped first. The Zend allocator frees its copies at request shutdown.
        let Self {
            message,
            code,
            ex,
            object,
        } = self;
        let Some(zend_message) = ZendStr::try_new(&message, false) else {
            return;
        };
        drop(message);

        let result = match object {
            Some(object) => throw_object(object),
            None => throw_zend_str(ex, code, &zend_message),
        };

        if let Err(err) = result {
            let class = ex.name().unwrap_or_default();
            let message = String::from_utf8_lossy(zend_message.as_bytes()).replace('\0', "\\0");
            let fallback = format!("cannot throw {class}: {err}; original message: {message}");
            drop(message);
            let Some(zend_fallback) = ZendStr::try_new(&fallback, false) else {
                return;
            };
            drop(fallback);
            let _ = throw_zend_str(ce::error(), 0, &zend_fallback);
        }
    }
}

impl From<String> for PhpException {
    fn from(str: String) -> Self {
        Self::from_message(str)
    }
}

impl From<&str> for PhpException {
    fn from(str: &str) -> Self {
        Self::from_message(str.into())
    }
}

#[cfg(feature = "anyhow")]
impl From<anyhow::Error> for PhpException {
    fn from(err: anyhow::Error) -> Self {
        Self::new(format!("{err:#}"), 0, crate::zend::ce::exception())
    }
}

/// Throws an exception with a given message. See [`ClassEntry`] for some
/// built-in exception types.
///
/// Returns a result containing nothing if the exception was successfully
/// thrown.
///
/// # Parameters
///
/// * `ex` - The exception type to throw.
/// * `message` - The message to display when throwing the exception.
///
/// # Errors
///
/// * [`Error::InvalidException`] - If the exception type is an interface or
///   abstract class.
/// * If the message contains NUL bytes.
///
/// # Examples
///
/// ```no_run
/// use ext_php_rs::{zend::{ce, ClassEntry}, exception::throw};
///
/// throw(ce::compile_error(), "This is a CompileError.");
/// ```
pub fn throw(ex: &ClassEntry, message: &str) -> Result<()> {
    throw_with_code(ex, 0, message)
}

/// Throws an exception with a given message and status code. See [`ClassEntry`]
/// for some built-in exception types.
///
/// Returns a result containing nothing if the exception was successfully
/// thrown.
///
/// # Parameters
///
/// * `ex` - The exception type to throw.
/// * `code` - The status code to use when throwing the exception.
/// * `message` - The message to display when throwing the exception.
///
/// # Errors
///
/// * [`Error::InvalidException`] - If the exception type is an interface or
///   abstract class.
/// * If the message contains NUL bytes.
///
/// # Examples
///
/// ```no_run
/// use ext_php_rs::{zend::{ce, ClassEntry}, exception::throw_with_code};
///
/// throw_with_code(ce::compile_error(), 123, "This is a CompileError.");
/// ```
pub fn throw_with_code(ex: &ClassEntry, code: i32, message: &str) -> Result<()> {
    throw_zend_str(ex, code, &ZendStr::new(message, false))
}

/// Throws an exception whose message is already on the Zend heap.
fn throw_zend_str(ex: &ClassEntry, code: i32, message: &ZendStr) -> Result<()> {
    let flags = ex.flags();

    // Can't throw an interface or abstract class.
    if flags.contains(ClassFlags::Interface) || flags.contains(ClassFlags::Abstract) {
        return Err(Error::InvalidException(flags));
    }

    let message_ptr = message.as_c_str()?.as_ptr();
    #[allow(clippy::useless_conversion, reason = "ZendLong is i32 on 32-bit PHP")]
    let code = code.into();

    // SAFETY: We are given a reference to a `ClassEntry` therefore when we cast it
    // to a pointer it will be valid. `message` is NUL-terminated and outlives the
    // call; if the engine bails out here the Zend allocator reclaims it at request
    // shutdown, as php-src does for its own copy of the message.
    unsafe { zend_throw_exception(ptr::from_ref(ex).cast_mut(), message_ptr, code) };
    Ok(())
}

/// Throws an exception object.
///
/// Returns a result containing nothing if the exception was successfully
/// thrown.
///
/// # Parameters
///
/// * `object` - The zval of type object
///
/// # Errors
///
/// * [`Error::Object`] - If the zval does not hold an object.
///
/// # Examples
///
/// ```no_run
/// use ext_php_rs::prelude::*;
/// use ext_php_rs::exception::throw_object;
/// use crate::ext_php_rs::convert::IntoZval;
///
/// #[php_class]
/// #[php(extends(ce = ext_php_rs::zend::ce::exception, stub = "\\Exception"))]
/// pub struct JsException {
///     #[php(prop, flags = ext_php_rs::flags::PropertyFlags::Public)]
///     message: String,
///     #[php(prop, flags = ext_php_rs::flags::PropertyFlags::Public)]
///     code: i32,
///     #[php(prop, flags = ext_php_rs::flags::PropertyFlags::Public)]
///     file: String,
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module
/// }
///
/// let error = JsException { message: "A JS error occurred.".to_string(), code: 100, file: "index.js".to_string() };
/// throw_object( error.into_zval(true).unwrap() );
/// ```
pub fn throw_object(zval: Zval) -> Result<()> {
    if !zval.is_object() {
        return Err(Error::Object);
    }

    let mut zv = core::mem::ManuallyDrop::new(zval);
    unsafe { zend_throw_exception_object(core::ptr::addr_of_mut!(zv).cast()) };
    Ok(())
}

/// Sets `file`, `line` and `trace` on a new object of a `Throwable` class, as
/// `zend_default_exception_new` does. A Rust class replaces that
/// `create_object` handler of `Exception` and `Error`.
///
/// A `Throwable` class extends `Exception` or `Error`
/// (`zend_implement_throwable`), and `trace` is private to them, so the values
/// are written in the scope of that parent. They go through the standard
/// handler, not the handlers of the class: a property hook of a PHP subclass
/// runs, and a Rust property with one of these names keeps its value.
///
/// # Safety
///
/// `object` is a live object.
pub(crate) unsafe fn init_throwable(object: &mut ZendObject) {
    // SAFETY: a live object points to its class entry.
    let class = unsafe { &*object.ce };
    if !class.instance_of(ce::throwable()) {
        return;
    }
    let scope = if class.instance_of(ce::exception()) {
        ce::exception()
    } else {
        ce::error()
    };

    // SAFETY: the executor globals live as long as the process.
    let eg = unsafe { ext_php_rs_executor_globals().as_ref() };
    let has_frame = eg.is_some_and(|eg| !eg.current_execute_data.is_null());
    let ignore_args = eg.is_some_and(|eg| eg.exception_ignore_args);

    // SAFETY: the engine returns a NUL-terminated name that outlives the call,
    // `[no active file]` outside a frame.
    let name = unsafe { CStr::from_ptr(zend_get_executed_filename()) };
    let mut file = Zval::new();
    file.set_zend_string(ZendStr::from_c_str(name, false));
    // SAFETY: `object` is live.
    unsafe {
        write_property(
            scope,
            object,
            _zend_known_string_id_ZEND_STR_FILE,
            &mut file,
        );
    };

    // SAFETY: reads the executor globals only.
    let lineno = unsafe { zend_get_executed_lineno() };
    #[allow(
        clippy::unnecessary_fallible_conversions,
        reason = "ZendLong is i32 on 32-bit PHP"
    )]
    let lineno = ZendLong::try_from(lineno).unwrap_or(ZendLong::MAX);
    let mut line = Zval::new();
    line.set_long(lineno);
    // SAFETY: `object` is live.
    unsafe {
        write_property(
            scope,
            object,
            _zend_known_string_id_ZEND_STR_LINE,
            &mut line,
        );
    };

    if has_frame {
        let options = if ignore_args {
            DEBUG_BACKTRACE_IGNORE_ARGS.cast_signed()
        } else {
            0
        };
        let mut trace = Zval::new();
        // SAFETY: a frame is executing, and `trace` is an empty zval the engine
        // overwrites with an array.
        unsafe { zend_fetch_debug_backtrace(&raw mut trace, 0, options, 0) };
        // SAFETY: `object` is live.
        unsafe {
            write_property(
                scope,
                object,
                _zend_known_string_id_ZEND_STR_TRACE,
                &mut trace,
            );
        };
    }
}

/// `zend_update_property_ex` with `zend_std_write_property` in place of the
/// `write_property` handler of the object.
///
/// # Safety
///
/// `object` is a live object.
unsafe fn write_property(
    scope: &ClassEntry,
    object: &mut ZendObject,
    name: _zend_known_string_id,
    value: &mut Zval,
) {
    // SAFETY: the known strings are interned for the life of the process.
    let name = unsafe { *zend_known_strings.add(name as usize) };
    // SAFETY: the executor globals live as long as the process. `fake_scope`
    // lets `scope` reach its private and protected properties, and is restored
    // after the write, as `zend_update_property_ex` does. The standard handler
    // copies `value` and adds a reference to it.
    unsafe {
        let eg = ext_php_rs_executor_globals();
        let old_scope = (*eg).fake_scope;
        (*eg).fake_scope = ptr::from_ref(scope).cast_mut();
        zend_std_write_property(object, name, value, ptr::null_mut());
        (*eg).fake_scope = old_scope;
    }
}

#[cfg(feature = "embed")]
#[cfg(test)]
mod tests {
    #![allow(clippy::assertions_on_constants)]
    use super::*;
    use crate::embed::Embed;

    #[test]
    fn test_new() {
        Embed::run(|| {
            let ex = PhpException::new("Test".into(), 0, ce::exception());
            assert_eq!(ex.message, "Test");
            assert_eq!(ex.code, 0);
            assert_eq!(ex.ex, ce::exception());
            assert!(ex.object.is_none());
        });
    }

    #[test]
    fn test_default() {
        Embed::run(|| {
            let ex = PhpException::from_message("Test".into());
            assert_eq!(ex.message, "Test");
            assert_eq!(ex.code, 0);
            assert_eq!(ex.ex, ce::exception());
            assert!(ex.object.is_none());
        });
    }

    #[test]
    fn test_set_object() {
        Embed::run(|| {
            let mut ex = PhpException::from_message("Test".into());
            assert!(ex.object.is_none());
            let obj = Zval::new();
            ex.set_object(Some(obj));
            assert!(ex.object.is_some());
        });
    }

    #[test]
    fn test_with_object() {
        Embed::run(|| {
            let obj = Zval::new();
            let ex = PhpException::from_message("Test".into()).with_object(obj);
            assert!(ex.object.is_some());
        });
    }

    #[test]
    fn test_from_string() {
        Embed::run(|| {
            let ex: PhpException = "Test".to_string().into();
            assert_eq!(ex.message, "Test");
            assert_eq!(ex.code, 0);
            assert_eq!(ex.ex, ce::exception());
            assert!(ex.object.is_none());
        });
    }

    #[test]
    fn test_from_str() {
        Embed::run(|| {
            let ex: PhpException = "Test str".into();
            assert_eq!(ex.message, "Test str");
            assert_eq!(ex.code, 0);
            assert_eq!(ex.ex, ce::exception());
            assert!(ex.object.is_none());
        });
    }

    #[cfg(feature = "anyhow")]
    #[test]
    fn test_from_anyhow() {
        Embed::run(|| {
            let ex: PhpException = anyhow::anyhow!("Test anyhow").into();
            assert_eq!(ex.message, "Test anyhow");
            assert_eq!(ex.code, 0);
            assert_eq!(ex.ex, ce::exception());
            assert!(ex.object.is_none());
        });
    }

    #[test]
    fn test_throw_ex() {
        Embed::run(|| {
            assert!(throw(ce::exception(), "Test").is_ok());

            assert!(false, "Should not reach here");
        });
    }

    #[test]
    fn test_throw_with_code() {
        Embed::run(|| {
            assert!(throw_with_code(ce::exception(), 1, "Test").is_ok());

            assert!(false, "Should not reach here");
        });
    }

    // TODO: Test abstract class
    #[test]
    fn test_throw_with_code_interface() {
        Embed::run(|| {
            assert!(throw_with_code(ce::arrayaccess(), 0, "Test").is_err());
        });
    }

    #[test]
    fn test_static_throw_object_rejects_a_non_object() {
        Embed::run(|| {
            assert!(matches!(throw_object(Zval::new()), Err(Error::Object)));
        });
    }
}
