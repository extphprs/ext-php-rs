//! Zend Exception Hook bindings for PHP exception observation.
//!
//! Enables creation of exception loggers, APM integrations, and monitoring tools.
//!
//! # Example
//!
//! ```ignore
//! use ext_php_rs::prelude::*;
//!
//! struct MyExceptionLogger;
//!
//! impl ExceptionObserver for MyExceptionLogger {
//!     fn on_exception(&self, exception: &ExceptionInfo) {
//!         eprintln!("[EXCEPTION] {}: {}",
//!             exception.class_name,
//!             exception.message.as_deref().unwrap_or("<no message>")
//!         );
//!     }
//! }
//! ```

use std::ffi::CStr;
use std::mem::MaybeUninit;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicPtr, Ordering};

use crate::ffi;
use crate::types::Zval;
use crate::zend::{ClassEntry, catch_out_of_memory, engine_callback};

/// Information about a PHP exception passed to observers.
#[derive(Debug)]
pub struct ExceptionInfo {
    /// The exception class name (e.g., "Exception", "`RuntimeException`").
    pub class_name: String,
    /// The exception message.
    pub message: Option<String>,
    /// The exception code.
    pub code: i64,
    /// Source filename where the exception was thrown.
    pub file: Option<String>,
    /// Line number where the exception was thrown.
    pub line: u32,
}

impl ExceptionInfo {
    /// # Safety
    ///
    /// `exception` is null or points to a live `Throwable` object, and
    /// `EG(exception)` is set so that reading its properties runs no PHP code.
    unsafe fn from_zend_object(exception: *mut ffi::zend_object) -> Option<Self> {
        // SAFETY: by the contract, `exception` is null or a live object, whose
        // class entry outlives this call.
        let ex = unsafe { exception.as_ref() }?;
        let class_name = unsafe { ex.ce.as_ref() }
            .and_then(ClassEntry::name)
            .unwrap_or("Unknown")
            .to_string();

        let string = |zv: &Zval| {
            zv.zend_str()
                .and_then(|zs| String::from_utf8(zs.as_bytes().to_vec()).ok())
        };
        // SAFETY: the contract of this function is the contract of the reads.
        let (message, code, file, line) = unsafe {
            (
                read_property(exception, c"message", string),
                read_property(exception, c"code", Zval::long),
                read_property(exception, c"file", string),
                read_property(exception, c"line", Zval::long),
            )
        };
        #[allow(clippy::useless_conversion, reason = "ZendLong is i32 on 32-bit PHP")]
        let code = code.map_or(0, i64::from);
        let line = line.and_then(|line| line.try_into().ok()).unwrap_or(0);

        Some(Self {
            class_name,
            message,
            code,
            file,
            line,
        })
    }

    /// Captures the current PHP call stack at exception throw time.
    ///
    /// This is lazy - only captures when called, zero cost if unused.
    /// Returns `None` if no execution context is available.
    ///
    /// # Example
    ///
    /// ```ignore
    /// fn on_exception(&self, exception: &ExceptionInfo) {
    ///     if let Some(trace) = exception.backtrace() {
    ///         for frame in trace {
    ///             eprintln!("  at {}:{} in {}",
    ///                 frame.file.as_deref().unwrap_or("<internal>"),
    ///                 frame.line,
    ///                 frame.function.as_deref().unwrap_or("<main>")
    ///             );
    ///         }
    ///     }
    /// }
    /// ```
    #[must_use]
    pub fn backtrace(&self) -> Option<Vec<super::BacktraceFrame>> {
        super::error_observer::current_backtrace()
    }
}

/// Reads the property `name` of `exception` and passes it to `read`.
///
/// # Safety
///
/// Same contract as [`ExceptionInfo::from_zend_object`], with `exception`
/// non-null.
unsafe fn read_property<T>(
    exception: *mut ffi::zend_object,
    name: &CStr,
    read: impl FnOnce(&Zval) -> Option<T>,
) -> Option<T> {
    // SAFETY: by the contract, `exception` is a live object.
    let ce = unsafe { (*exception).ce };
    if ce.is_null() {
        return None;
    }
    let mut rv = MaybeUninit::<ffi::zval>::uninit();

    // SAFETY: `ce` is the class of the live object `exception`, `name` holds
    // `name.count_bytes()` bytes, and `rv` is a zval slot the engine may
    // write. With `EG(exception)` set, `zend_call_function` returns at once,
    // so no `__get` or property hook runs.
    let prop = unsafe {
        ffi::zend_read_property(
            ce,
            exception,
            name.as_ptr(),
            name.count_bytes(),
            true,
            rv.as_mut_ptr(),
        )
    };

    // SAFETY: `zend_read_property` returns null or an initialized zval,
    // either the property slot or `rv`, that lives until the object changes
    // or `rv` goes out of scope after `read`.
    unsafe { prop.cast_const().as_ref() }.and_then(read)
}

/// Trait for observing PHP exceptions.
///
/// # Lifecycle
///
/// `on_exception` is called whenever an exception is thrown in PHP,
/// before any catch blocks are evaluated.
///
/// # Thread Safety
///
/// Observer must be `Send + Sync`. Use thread-safe primitives for mutable state.
///
/// # Example
///
/// ```ignore
/// use ext_php_rs::prelude::*;
/// use std::sync::atomic::{AtomicU64, Ordering};
///
/// struct ExceptionCounter {
///     count: AtomicU64,
/// }
///
/// impl ExceptionObserver for ExceptionCounter {
///     fn on_exception(&self, exception: &ExceptionInfo) {
///         self.count.fetch_add(1, Ordering::Relaxed);
///         eprintln!("Exception #{}: {}",
///             self.count.load(Ordering::Relaxed),
///             exception.class_name
///         );
///     }
/// }
/// ```
pub trait ExceptionObserver: 'static {
    /// Called when an exception is thrown.
    ///
    /// This is called at throw time, before any catch blocks are evaluated.
    /// The exception may or may not be caught.
    fn on_exception(&self, exception: &ExceptionInfo);
}

type ExceptionObserverFactory =
    Box<dyn Fn() -> Box<dyn ExceptionObserver + Send + Sync> + Send + Sync>;

static EXCEPTION_OBSERVER_FACTORY: OnceLock<ExceptionObserverFactory> = OnceLock::new();
static EXCEPTION_OBSERVER_INSTANCE: OnceLock<Box<dyn ExceptionObserver + Send + Sync>> =
    OnceLock::new();

type ThrowHook = unsafe extern "C" fn(*mut ffi::zend_object);

static PREVIOUS_HOOK: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

fn get_exception_observer() -> Option<&'static (dyn ExceptionObserver + Send + Sync)> {
    EXCEPTION_OBSERVER_INSTANCE
        .get()
        .map(std::convert::AsRef::as_ref)
}

/// # Safety
///
/// Called from PHP's C code when an exception is thrown.
unsafe extern "C" fn exception_observer_callback(exception: *mut ffi::zend_object) {
    engine_callback(|| {
        // SAFETY: the engine calls the hook with null or the thrown object,
        // after it sets `EG(exception)`.
        if let Some(observer) = get_exception_observer()
            && let Some(info) = (unsafe { ExceptionInfo::from_zend_object(exception) })
        {
            catch_out_of_memory(|| observer.on_exception(&info));
        }

        let prev = PREVIOUS_HOOK.load(Ordering::Acquire);
        if !prev.is_null() {
            // SAFETY: `PREVIOUS_HOOK` only holds null or a `ThrowHook` stored by
            // `exception_observer_startup`. `zend_startup` resets the hook before
            // the MINITs (php-src Zend/zend.c, `zend_throw_exception_hook = NULL`),
            // so it belongs to a module loaded before ours, which PHP unloads
            // after ours.
            let prev = unsafe { std::mem::transmute::<*mut (), ThrowHook>(prev) };
            // SAFETY: the engine's own argument, passed on unchanged.
            unsafe { prev(exception) };
        }
    });
}

/// # Panics
///
/// Panics if called more than once.
pub(crate) fn register_exception_observer_factory(factory: ExceptionObserverFactory) {
    assert!(
        EXCEPTION_OBSERVER_FACTORY.set(factory).is_ok(),
        "exception_observer can only be registered once per extension"
    );
}

/// # Safety
///
/// The caller runs in the MINIT of a module that the engine loads at startup
/// (`MODULE_PERSISTENT`), on the startup thread: request threads read
/// `zend_throw_exception_hook` without a lock.
pub(crate) unsafe fn exception_observer_startup() {
    let Some(factory) = EXCEPTION_OBSERVER_FACTORY.get() else {
        return;
    };
    EXCEPTION_OBSERVER_INSTANCE.get_or_init(factory);

    let ours: ThrowHook = exception_observer_callback;
    // SAFETY: by the contract, no other thread reads or writes the hook yet.
    let prev = unsafe { ffi::zend_throw_exception_hook }
        .filter(|&prev| !std::ptr::fn_addr_eq(prev, ours))
        .map_or(std::ptr::null_mut(), |prev| prev as *mut ());
    PREVIOUS_HOOK.store(prev, Ordering::Release);

    // SAFETY: as above.
    unsafe {
        ffi::zend_throw_exception_hook = Some(ours);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestExceptionObserver;

    unsafe impl Send for TestExceptionObserver {}
    unsafe impl Sync for TestExceptionObserver {}

    impl ExceptionObserver for TestExceptionObserver {
        fn on_exception(&self, _exception: &ExceptionInfo) {}
    }

    #[test]
    fn test_exception_info_fields() {
        let info = ExceptionInfo {
            class_name: "RuntimeException".to_string(),
            message: Some("Test error".to_string()),
            code: 42,
            file: Some("/path/to/file.php".to_string()),
            line: 100,
        };

        assert_eq!(info.class_name, "RuntimeException");
        assert_eq!(info.message, Some("Test error".to_string()));
        assert_eq!(info.code, 42);
        assert_eq!(info.file, Some("/path/to/file.php".to_string()));
        assert_eq!(info.line, 100);
    }

    #[test]
    fn test_observer_trait_impl() {
        let observer = TestExceptionObserver;
        let info = ExceptionInfo {
            class_name: "Exception".to_string(),
            message: None,
            code: 0,
            file: None,
            line: 0,
        };
        observer.on_exception(&info);
    }
}
