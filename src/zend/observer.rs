//! Zend Observer API bindings for function call observation.
//!
//! Enables creation of profilers, tracers, and instrumentation tools.
//!
//! # Example
//!
//! ```ignore
//! use ext_php_rs::prelude::*;
//!
//! struct MyProfiler;
//!
//! impl FcallObserver for MyProfiler {
//!     fn should_observe(&self, info: &FcallInfo) -> bool {
//!         !info.is_internal
//!     }
//!
//!     fn begin(&self, _execute_data: &ExecuteData) {}
//!     fn end(&self, _execute_data: &ExecuteData, _retval: Option<&Zval>) {}
//! }
//! ```

use std::sync::OnceLock;

use crate::ffi;
use crate::flags::FunctionType;
use crate::types::Zval;
use crate::zend::{ClassEntry, ExecuteData, catch_out_of_memory, engine_callback};

/// Metadata about a function being called.
#[derive(Debug, Clone)]
pub struct FcallInfo<'a> {
    /// Function name (`None` for anonymous functions or main script).
    pub function_name: Option<&'a str>,
    /// Class name for method calls.
    pub class_name: Option<&'a str>,
    /// Source filename (`None` for internal functions).
    pub filename: Option<&'a str>,
    /// Line number (0 for internal functions).
    pub lineno: u32,
    /// Whether this is an internal (built-in) PHP function.
    pub is_internal: bool,
}

impl FcallInfo<'_> {
    fn empty() -> Self {
        Self {
            function_name: None,
            class_name: None,
            filename: None,
            lineno: 0,
            is_internal: false,
        }
    }
}

/// Trait for observing PHP function calls.
///
/// # Lifecycle
///
/// 1. `should_observe` is called once per unique function (cached by PHP)
/// 2. If `true`, `begin` is called at function entry
/// 3. `end` is called at function exit (even on exceptions)
///
/// # Thread Safety
///
/// Observer must be `Send + Sync`. Use thread-safe primitives for mutable state.
pub trait FcallObserver: 'static {
    /// Whether to observe a specific function (result is cached by PHP).
    fn should_observe(&self, info: &FcallInfo) -> bool;

    /// Called when an observed function begins execution.
    fn begin(&self, execute_data: &ExecuteData);

    /// Called when an observed function ends execution (even on exceptions).
    fn end(&self, execute_data: &ExecuteData, retval: Option<&Zval>);
}

type ObserverFactory = Box<dyn Fn() -> Box<dyn FcallObserver + Send + Sync> + Send + Sync>;

static OBSERVER_FACTORY: OnceLock<ObserverFactory> = OnceLock::new();
static OBSERVER_INSTANCE: OnceLock<Box<dyn FcallObserver + Send + Sync>> = OnceLock::new();

impl FcallInfo<'_> {
    /// # Safety
    ///
    /// `execute_data` is null or points to a live call frame whose `func`
    /// is null or a live `zend_function`. That function, its scope and its
    /// names stay alive for `'a`.
    pub(crate) unsafe fn from_execute_data<'a>(
        execute_data: *const ffi::zend_execute_data,
    ) -> FcallInfo<'a> {
        // SAFETY: by the contract, `execute_data` is null or a live frame whose
        // `func` is null or a live function.
        let Some(func) = (unsafe { execute_data.as_ref() }).and_then(ExecuteData::function) else {
            return FcallInfo::empty();
        };
        let is_internal = matches!(func.function_type(), Ok(FunctionType::Internal));

        // SAFETY: `common` is the prefix that every `zend_function` member
        // shares. The function name lives as long as the function, which the
        // contract keeps alive for `'a`.
        let function_name = unsafe { zend_str(func.common.function_name) };
        // SAFETY: the scope lives as long as the function.
        let class_name = unsafe { func.common.scope.as_ref() }.and_then(ClassEntry::name);

        let (filename, lineno) = if is_internal {
            (None, 0)
        } else {
            // SAFETY: a function that is not internal is a user function, so
            // `op_array` is the active member. Its file name lives as long as
            // the function.
            let op_array = unsafe { &func.op_array };
            (unsafe { zend_str(op_array.filename) }, op_array.line_start)
        };

        FcallInfo {
            function_name,
            class_name,
            filename,
            lineno,
            is_internal,
        }
    }
}

/// Borrows a `zend_string` as UTF-8, or `None` if it is null or not UTF-8.
///
/// # Safety
///
/// `zs` is null or points to a live `zend_string` whose bytes nothing changes
/// for `'a`.
pub(crate) unsafe fn zend_str<'a>(zs: *const ffi::zend_string) -> Option<&'a str> {
    // SAFETY: by the contract, `zs` is null or a live `zend_string`.
    let zs = unsafe { zs.as_ref() }?;
    std::str::from_utf8(zs.as_bytes()).ok()
}

fn get_observer() -> Option<&'static (dyn FcallObserver + Send + Sync)> {
    OBSERVER_INSTANCE.get().map(std::convert::AsRef::as_ref)
}

/// # Safety
///
/// Called from PHP's C code.
unsafe extern "C" fn observer_fcall_init(
    execute_data: *mut ffi::zend_execute_data,
) -> ffi::zend_observer_fcall_handlers {
    engine_callback(|| {
        let empty = ffi::zend_observer_fcall_handlers {
            begin: None,
            end: None,
        };

        let Some(observer) = get_observer() else {
            return empty;
        };

        let observe = catch_out_of_memory(|| {
            // SAFETY: the engine passes the frame it installs handlers for. Its
            // function and names outlive this call.
            let info = unsafe { FcallInfo::from_execute_data(execute_data) };
            observer.should_observe(&info)
        });

        if observe == Some(true) {
            ffi::zend_observer_fcall_handlers {
                begin: Some(observer_begin),
                end: Some(observer_end),
            }
        } else {
            empty
        }
    })
}

/// # Safety
///
/// Called from PHP's C code.
unsafe extern "C" fn observer_begin(execute_data: *mut ffi::zend_execute_data) {
    engine_callback(|| {
        // SAFETY: the engine passes the live frame that begins.
        if let Some(observer) = get_observer()
            && let Some(ex) = unsafe { execute_data.as_ref() }
        {
            catch_out_of_memory(|| observer.begin(ex));
        }
    });
}

/// # Safety
///
/// Called from PHP's C code.
unsafe extern "C" fn observer_end(
    execute_data: *mut ffi::zend_execute_data,
    retval: *mut ffi::zval,
) {
    engine_callback(|| {
        // SAFETY: the engine passes the live frame that ends, and `retval` is
        // null or an initialized zval of that frame that outlives this call.
        if let Some(observer) = get_observer()
            && let Some(ex) = unsafe { execute_data.as_ref() }
        {
            let retval_ref = unsafe { retval.cast_const().cast::<Zval>().as_ref() };
            catch_out_of_memory(|| observer.end(ex, retval_ref));
        }
    });
}

/// # Panics
///
/// Panics if called more than once.
pub(crate) fn register_fcall_observer_factory(factory: ObserverFactory) {
    assert!(
        OBSERVER_FACTORY.set(factory).is_ok(),
        "fcall_observer can only be registered once per extension"
    );
}

/// # Safety
///
/// The caller runs in the MINIT of a module that the engine loads at startup
/// (`MODULE_PERSISTENT`): `zend_observer_post_startup` sizes the observer
/// slots from the handlers registered by then.
pub(crate) unsafe fn observer_startup() {
    let Some(factory) = OBSERVER_FACTORY.get() else {
        return;
    };
    OBSERVER_INSTANCE.get_or_init(factory);
    // SAFETY: by the contract, this runs before `zend_observer_post_startup`
    // on the startup thread.
    unsafe { ffi::zend_observer_fcall_register(Some(observer_fcall_init)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestObserver {
        observe_all: bool,
    }

    unsafe impl Send for TestObserver {}
    unsafe impl Sync for TestObserver {}

    impl FcallObserver for TestObserver {
        fn should_observe(&self, _info: &FcallInfo) -> bool {
            self.observe_all
        }

        fn begin(&self, _execute_data: &ExecuteData) {}

        fn end(&self, _execute_data: &ExecuteData, _retval: Option<&Zval>) {}
    }

    #[test]
    fn test_fcall_info_empty() {
        let info = FcallInfo::empty();
        assert!(info.function_name.is_none());
        assert!(info.class_name.is_none());
        assert!(info.filename.is_none());
        assert_eq!(info.lineno, 0);
        assert!(!info.is_internal);
    }

    #[test]
    fn test_observer_trait_impl() {
        let observer = TestObserver { observe_all: true };
        let info = FcallInfo::empty();
        assert!(observer.should_observe(&info));

        let observer = TestObserver { observe_all: false };
        assert!(!observer.should_observe(&info));
    }
}
