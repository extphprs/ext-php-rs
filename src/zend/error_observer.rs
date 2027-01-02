//! Zend Observer API bindings for PHP error observation.
//!
//! Enables creation of error loggers, APM integrations, and monitoring tools.
//!
//! # Example
//!
//! ```ignore
//! use ext_php_rs::prelude::*;
//!
//! struct MyErrorLogger;
//!
//! impl ErrorObserver for MyErrorLogger {
//!     fn should_observe(&self, error_type: ErrorType) -> bool {
//!         ErrorType::Fatal.contains(error_type)
//!     }
//!
//!     fn on_error(&self, error: &ErrorInfo) {
//!         eprintln!("[{}:{}] {}",
//!             error.filename.unwrap_or("<unknown>"),
//!             error.lineno,
//!             error.message
//!         );
//!     }
//! }
//! ```

use std::sync::OnceLock;

use crate::ffi;
pub use crate::flags::ErrorType;
use crate::zend::observer::{FcallInfo, zend_str};
use crate::zend::{ExecuteData, catch_out_of_memory, engine_callback};

/// A single frame in a PHP backtrace.
#[derive(Debug, Clone)]
pub struct BacktraceFrame {
    /// Function name (`None` for main script).
    pub function: Option<String>,
    /// Class name for method calls.
    pub class: Option<String>,
    /// Source file.
    pub file: Option<String>,
    /// Line number (0 for internal functions).
    pub line: u32,
}

impl BacktraceFrame {
    /// # Safety
    ///
    /// `ex` is a live call frame whose `func` is null or a live
    /// `zend_function`. For a user function, `opline` is null or points into
    /// that function's opcodes.
    pub(crate) unsafe fn from_execute_data(ex: &ExecuteData) -> Self {
        // SAFETY: the contract of this function covers the frame and its
        // function, and the owned copies below end the borrow of the names.
        let info = unsafe { FcallInfo::from_execute_data(ex) };
        // The engine never writes the `opline` of an internal function's frame.
        let line = if info.is_internal || ex.function().is_none() {
            info.lineno
        } else {
            // SAFETY: by the contract, a user frame's `opline` is null or
            // points into its opcodes.
            unsafe { ex.opline.as_ref() }.map_or(info.lineno, |op| op.lineno)
        };

        Self {
            function: info.function_name.map(String::from),
            class: info.class_name.map(String::from),
            file: info.filename.map(String::from),
            line,
        }
    }
}

/// Walks the call stack of the current thread.
pub(crate) fn current_backtrace() -> Option<Vec<BacktraceFrame>> {
    // SAFETY: reads the executor globals of the calling thread.
    let eg = unsafe { crate::ffi::ext_php_rs_executor_globals().as_ref()? };
    // SAFETY: `EG(current_execute_data)` is null or the live top frame.
    let top = unsafe { eg.current_execute_data.as_ref() };
    let frames: Vec<_> = std::iter::successors(top, |ex| ex.previous())
        // SAFETY: every frame linked from `EG(current_execute_data)` through
        // `prev_execute_data` is live, and a user frame's `opline` points into
        // its opcodes once the frame runs.
        .map(|ex| unsafe { BacktraceFrame::from_execute_data(ex) })
        .collect();

    (!frames.is_empty()).then_some(frames)
}

/// Information about a PHP error passed to observers.
#[derive(Debug)]
pub struct ErrorInfo<'a> {
    /// The error type/severity level.
    pub error_type: ErrorType,
    /// Source filename where the error occurred.
    pub filename: Option<&'a str>,
    /// Line number where the error occurred.
    pub lineno: u32,
    /// The error message.
    pub message: &'a str,
}

impl ErrorInfo<'_> {
    /// Captures the current PHP call stack.
    ///
    /// This is lazy - only captures when called, zero cost if unused.
    /// Returns `None` if no execution context is available.
    ///
    /// # Example
    ///
    /// ```ignore
    /// fn on_error(&self, error: &ErrorInfo) {
    ///     if let Some(trace) = error.backtrace() {
    ///         for frame in trace {
    ///             eprintln!("  at {}:{}",
    ///                 frame.file.as_deref().unwrap_or("<internal>"),
    ///                 frame.line
    ///             );
    ///         }
    ///     }
    /// }
    /// ```
    #[must_use]
    pub fn backtrace(&self) -> Option<Vec<BacktraceFrame>> {
        current_backtrace()
    }
}

/// Trait for observing PHP errors.
///
/// # Lifecycle
///
/// 1. `should_observe` is called for each error to filter by type
/// 2. If `true`, `on_error` is called with error details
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
/// struct ErrorCounter {
///     count: AtomicU64,
/// }
///
/// impl ErrorObserver for ErrorCounter {
///     fn should_observe(&self, error_type: ErrorType) -> bool {
///         ErrorType::Fatal.contains(error_type)
///     }
///
///     fn on_error(&self, error: &ErrorInfo) {
///         self.count.fetch_add(1, Ordering::Relaxed);
///     }
/// }
/// ```
pub trait ErrorObserver: 'static {
    /// Filter which error types to observe.
    ///
    /// Called for every error. Return `true` to receive `on_error` callback.
    /// Use bitflags for efficient filtering.
    fn should_observe(&self, error_type: ErrorType) -> bool;

    /// Called when an observed error occurs.
    fn on_error(&self, error: &ErrorInfo);
}

type ErrorObserverFactory = Box<dyn Fn() -> Box<dyn ErrorObserver + Send + Sync> + Send + Sync>;

static ERROR_OBSERVER_FACTORY: OnceLock<ErrorObserverFactory> = OnceLock::new();
static ERROR_OBSERVER_INSTANCE: OnceLock<Box<dyn ErrorObserver + Send + Sync>> = OnceLock::new();

fn get_error_observer() -> Option<&'static (dyn ErrorObserver + Send + Sync)> {
    ERROR_OBSERVER_INSTANCE
        .get()
        .map(std::convert::AsRef::as_ref)
}

/// # Safety
///
/// Called from PHP's C code. In ZTS mode, called from the correct thread context.
unsafe extern "C" fn error_observer_callback(
    error_type: std::ffi::c_int,
    error_filename: *mut ffi::zend_string,
    error_lineno: u32,
    message: *mut ffi::zend_string,
) {
    engine_callback(|| {
        let Some(observer) = get_error_observer() else {
            return;
        };

        let error_type = ErrorType::from_bits_truncate(error_type.cast_unsigned());

        catch_out_of_memory(|| {
            if !observer.should_observe(error_type) {
                return;
            }

            // SAFETY: the engine passes null or strings it keeps alive and
            // unchanged until the observers return.
            let filename = unsafe { zend_str(error_filename) };
            let message_str = unsafe { zend_str(message) }.unwrap_or("");

            let info = ErrorInfo {
                error_type,
                filename,
                lineno: error_lineno,
                message: message_str,
            };

            observer.on_error(&info);
        });
    });
}

/// # Panics
///
/// Panics if called more than once.
pub(crate) fn register_error_observer_factory(factory: ErrorObserverFactory) {
    assert!(
        ERROR_OBSERVER_FACTORY.set(factory).is_ok(),
        "error_observer can only be registered once per extension"
    );
}

/// # Safety
///
/// The caller runs in the MINIT of a module that the engine loads at startup
/// (`MODULE_PERSISTENT`), on the startup thread: request threads read the
/// error observer list without a lock.
pub(crate) unsafe fn error_observer_startup() {
    let Some(factory) = ERROR_OBSERVER_FACTORY.get() else {
        return;
    };
    ERROR_OBSERVER_INSTANCE.get_or_init(factory);
    // SAFETY: by the contract, no request runs yet.
    unsafe { ffi::zend_observer_error_register(Some(error_observer_callback)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestErrorObserver {
        observe_all: bool,
    }

    unsafe impl Send for TestErrorObserver {}
    unsafe impl Sync for TestErrorObserver {}

    impl ErrorObserver for TestErrorObserver {
        fn should_observe(&self, _error_type: ErrorType) -> bool {
            self.observe_all
        }

        fn on_error(&self, _error: &ErrorInfo) {}
    }

    #[test]
    fn test_error_type_bitflags() {
        assert!(ErrorType::Fatal.contains(ErrorType::Error));
        assert!(ErrorType::Fatal.contains(ErrorType::Parse));
        assert!(!ErrorType::Fatal.contains(ErrorType::Warning));
        assert!(!ErrorType::Fatal.contains(ErrorType::Notice));
    }

    #[test]
    fn test_error_type_all() {
        assert!(ErrorType::All.contains(ErrorType::Error));
        assert!(ErrorType::All.contains(ErrorType::Warning));
        assert!(ErrorType::All.contains(ErrorType::Notice));
        assert!(ErrorType::All.contains(ErrorType::Deprecated));
    }

    #[test]
    #[allow(deprecated)]
    fn test_error_type_all_matches_php_e_all() {
        assert_eq!(ErrorType::All.contains(ErrorType::Strict), !cfg!(php84));
    }

    #[test]
    fn test_observer_trait_impl() {
        let observer = TestErrorObserver { observe_all: true };
        assert!(observer.should_observe(ErrorType::Error));

        let observer = TestErrorObserver { observe_all: false };
        assert!(!observer.should_observe(ErrorType::Error));
    }

    #[test]
    fn test_error_type_from_bits() {
        let error_type = ErrorType::from_bits_truncate(1); // E_ERROR
        assert_eq!(error_type, ErrorType::Error);

        let error_type = ErrorType::from_bits_truncate(2); // E_WARNING
        assert_eq!(error_type, ErrorType::Warning);

        let error_type = ErrorType::from_bits_truncate(3); // E_ERROR | E_WARNING
        assert!(error_type.contains(ErrorType::Error));
        assert!(error_type.contains(ErrorType::Warning));
    }
}
