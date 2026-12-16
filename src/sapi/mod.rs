//! Runs PHP from a Rust program through a custom SAPI.
//!
//! The program starts PHP itself with [`SapiBuilder`], `sapi_startup` and
//! `php_module_startup`. This feature does not link `libphp`, so PHP needs no
//! embed SAPI: the program links PHP itself, for example with
//! `ext_php_rs_build::PhpBinaryBuild`. The `embed` feature links `libphp` and
//! adds `Embed`, which starts PHP through its embed SAPI.
//!
//! [`SapiBuilder`]: crate::builders::SapiBuilder

mod context;
mod ffi;
mod module;
mod sapi_trait;
mod server_vars;
mod thread;
mod worker;

use crate::boxed::ZBox;
use crate::ffi::{
    _zend_file_handle__bindgen_ty_1, ZEND_RESULT_CODE_SUCCESS, php_execute_script,
    zend_destroy_file_handle, zend_file_handle, zend_stream_init_filename,
};
use crate::types::{ZendObject, Zval};
use crate::zend::{CatchError, ExecutorGlobals, try_catch};
use std::ffi::{CString, NulError, c_char};
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::ptr::null_mut;

pub use context::{RequestInfo, ServerContext};
pub use ffi::*;
pub use module::{SapiModule, cleanup_sapi_allocations};
pub use sapi_trait::{Sapi, SapiHeader, SapiHeaders, SendHeadersResult};
pub use server_vars::ServerVarRegistrar;
pub use thread::PhpThreadGuard;
pub use worker::{
    WorkerError, worker_request_shutdown, worker_request_startup, worker_reset_superglobals,
};

/// Error of [`eval`] and [`run_script`].
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ScriptError {
    /// The script threw an exception, carried here when the engine still had
    /// it to give.
    #[error("the script threw an exception")]
    ExecuteError(Option<ZBox<ZendObject>>),
    /// The script exited with a non-zero code
    #[error("the script exited with a non-zero code")]
    ExecuteScriptError,
    /// The script is not a valid [`CString`]
    #[error("the script is not a valid C string")]
    InvalidEvalString(#[from] NulError),
    /// Failed to open the script file at the given path
    #[error("failed to open the script file")]
    InvalidPath,
    /// The engine did not run the script to completion
    #[error(transparent)]
    CatchError(#[from] CatchError),
}

impl ScriptError {
    /// Check if the engine aborted the run instead of returning from it.
    ///
    /// Covers both an explicit bailout and a run whose result never came back,
    /// since either leaves the interpreter in a state callers must recover from.
    #[must_use]
    pub fn is_bailout(&self) -> bool {
        matches!(self, ScriptError::CatchError(_))
    }
}

/// Runs the PHP script at `path`.
///
/// PHP must run a request: call it after `php_request_startup`, or inside
/// `Embed::run`. Otherwise the behaviour is unexpected.
///
/// # Errors
///
/// Returns an error if the path is not a valid C string, or if the script
/// fails or bails out.
///
/// # Example
///
/// ```rust,no_run
/// use ext_php_rs::sapi;
///
/// // In a request:
/// sapi::run_script("index.php").expect("the script failed");
/// ```
pub fn run_script<P: AsRef<Path>>(path: P) -> Result<(), ScriptError> {
    let path = match path.as_ref().to_str() {
        Some(path) => match CString::new(path) {
            Ok(path) => path,
            Err(err) => return Err(ScriptError::InvalidEvalString(err)),
        },
        None => return Err(ScriptError::InvalidPath),
    };

    let mut file_handle = zend_file_handle {
        #[allow(clippy::used_underscore_items)]
        handle: _zend_file_handle__bindgen_ty_1 { fp: null_mut() },
        filename: null_mut(),
        opened_path: null_mut(),
        type_: 0,
        primary_script: false,
        in_list: false,
        buf: null_mut(),
        len: 0,
    };

    unsafe {
        zend_stream_init_filename(&raw mut file_handle, path.as_ptr());
    }

    let exec_result = try_catch(AssertUnwindSafe(|| unsafe {
        php_execute_script(&raw mut file_handle)
    }));

    unsafe { zend_destroy_file_handle(&raw mut file_handle) }

    match exec_result {
        Err(err) => Err(ScriptError::CatchError(err)),
        Ok(true) => Ok(()),
        Ok(false) => Err(ScriptError::ExecuteScriptError),
    }
}

/// Evaluates a PHP expression and returns its value.
///
/// PHP compiles `return <code>;`. PHP must run a request: call it after
/// `php_request_startup`, or inside `Embed::run`.
///
/// # Errors
///
/// Returns an error if `code` contains a NUL byte, or if the code does not
/// compile, throws or bails out.
///
/// # Example
///
/// ```rust,no_run
/// use ext_php_rs::sapi;
///
/// // In a request:
/// let sum = sapi::eval("1 + 2").unwrap();
/// assert_eq!(sum.long(), Some(3));
/// ```
pub fn eval(code: &str) -> Result<Zval, ScriptError> {
    let cstr = match CString::new(code) {
        Ok(cstr) => cstr,
        Err(err) => return Err(ScriptError::InvalidEvalString(err)),
    };

    let mut result = Zval::new();

    let exec_result = try_catch(AssertUnwindSafe(|| unsafe {
        ext_php_rs_eval_string(
            cstr.as_ptr().cast::<c_char>(),
            &raw mut result,
            c"run".as_ptr().cast(),
        )
    }));

    match exec_result {
        Err(err) => Err(ScriptError::CatchError(err)),
        Ok(ZEND_RESULT_CODE_SUCCESS) => Ok(result),
        Ok(_) => Err(ScriptError::ExecuteError(ExecutorGlobals::take_exception())),
    }
}

#[cfg(all(test, feature = "embed"))]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::{ScriptError, eval, run_script};
    use crate::embed::Embed;

    #[test]
    fn eval_returns_the_value() {
        let value = Embed::run(|| eval("1 + 2").unwrap().long());

        assert_eq!(value, Some(3));
    }

    #[test]
    fn eval_keeps_variables_between_calls() {
        let value = Embed::run(|| {
            eval("$foo = 'foo'").unwrap();
            eval("$foo").unwrap().string()
        });

        assert_eq!(value.as_deref(), Some("foo"));
    }

    #[test]
    fn eval_returns_the_parse_error() {
        let class = Embed::run(|| match eval("stupid code") {
            Err(ScriptError::ExecuteError(Some(exception))) => exception.get_class_name().ok(),
            _ => None,
        });

        assert_eq!(class.as_deref(), Some("ParseError"));
    }

    #[test]
    fn eval_rejects_a_nul_byte() {
        let rejected =
            Embed::run(|| matches!(eval("'a\0b'"), Err(ScriptError::InvalidEvalString(_))));

        assert!(rejected);
    }

    #[test]
    fn eval_reports_a_bailout() {
        let bailout = Embed::run(|| {
            eval("trigger_error('Fatal error', E_USER_ERROR)")
                .unwrap_err()
                .is_bailout()
        });

        assert!(bailout);
    }

    #[test]
    fn run_script_runs_the_file() {
        let class = Embed::run(|| {
            run_script("src/embed/test-script.php").unwrap();
            eval("$foo")
                .unwrap()
                .object()
                .unwrap()
                .get_class_name()
                .ok()
        });

        assert_eq!(class.as_deref(), Some("Test"));
    }

    #[test]
    fn run_script_reports_an_uncaught_exception() {
        let failed = Embed::run(|| run_script("src/embed/test-script-exception.php").is_err());

        assert!(failed);
    }

    #[test]
    fn run_script_rejects_a_nul_byte() {
        let rejected = Embed::run(|| {
            matches!(
                run_script("a\0b.php"),
                Err(ScriptError::InvalidEvalString(_))
            )
        });

        assert!(rejected);
    }
}
