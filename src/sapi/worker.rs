use std::cell::Cell;

use super::ffi::{
    ext_php_rs_worker_execution_active, ext_php_rs_worker_request_shutdown,
    ext_php_rs_worker_request_startup,
};
use crate::ffi::ZEND_RESULT_CODE_SUCCESS;

thread_local! {
    static SHUT_DOWN: Cell<bool> = const { Cell::new(false) };
}

/// Errors from the worker request lifecycle.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum WorkerError {
    /// PHP could not start the request, for example after a bailout in a
    /// SAPI callback. No request runs: the next call to
    /// `worker_request_startup` starts a full request.
    #[error("worker request startup failed")]
    StartupFailed,
    /// A PHP function is running on this thread, for example when PHP calls
    /// the Rust function that tries to stop or start the request.
    #[error("a PHP function is running")]
    ExecutionActive,
    /// The calls do not alternate: the request is already stopped, or it is
    /// not stopped yet.
    #[error("worker requests must alternate shutdown and startup")]
    OutOfOrder,
}

/// Stops the worker request.
///
/// The function removes the pending exception, if there is one. The exception
/// is part of the request that stopped. Then it calls the shutdown functions
/// of the request, and removes them.
///
/// After a request without errors, the function stops only the output layer
/// and the SAPI. The executor stays in memory, thus this sequence is faster
/// than `php_request_shutdown()`. Global variables, static variables and
/// objects stay alive for the next request.
///
/// After a fatal error or a memory limit error, it is not safe to use the
/// engine again. The function then calls `php_request_shutdown()`, and
/// [`worker_request_startup`] calls `php_request_startup()`.
///
/// # Errors
///
/// * [`WorkerError::ExecutionActive`] if a PHP function is running.
/// * [`WorkerError::OutOfOrder`] if the request is already stopped.
///
/// # Safety
///
/// * A request is active on this thread: `php_request_startup()` or
///   [`worker_request_startup`] returned `SUCCESS`, and this function did not
///   run since then.
/// * No value of the request is used after the call: no [`Zval`],
///   [`ZendObject`], [`ZendStr`] or other pointer into the request memory.
///   After a fatal error, the call frees all request memory.
/// * The SAPI server context stays valid until the call returns: the call
///   flushes output and headers.
///
/// ```compile_fail,E0133
/// let _ = ext_php_rs::sapi::worker_request_shutdown();
/// ```
///
/// [`Zval`]: crate::types::Zval
/// [`ZendObject`]: crate::types::ZendObject
/// [`ZendStr`]: crate::types::ZendStr
pub unsafe fn worker_request_shutdown() -> Result<(), WorkerError> {
    if SHUT_DOWN.get() {
        return Err(WorkerError::OutOfOrder);
    }
    // SAFETY: the caller guarantees an active request on this thread and no
    // live request value. The C helper refuses to run inside a PHP frame.
    match unsafe { ext_php_rs_worker_request_shutdown() } {
        ZEND_RESULT_CODE_SUCCESS => {
            SHUT_DOWN.set(true);
            Ok(())
        }
        _ => Err(WorkerError::ExecutionActive),
    }
}

/// Starts the next worker request, after [`worker_request_shutdown`].
///
/// After a request without errors, the function starts the output layer and
/// the SAPI again, sets the `max_execution_time` timer, and fills the
/// superglobals (`$_SERVER`, `$_GET`, `$_POST`, `$_COOKIE`, `$_REQUEST`,
/// `$_ENV`, `$_FILES`) for the new request. After a full
/// `php_request_shutdown()`, the function calls `php_request_startup()`.
///
/// If the start fails, the function calls `php_request_shutdown()` on the
/// part of the request that started. Do not call it again.
///
/// # Errors
///
/// * [`WorkerError::StartupFailed`] if PHP cannot start the request. No
///   request runs after this error.
/// * [`WorkerError::ExecutionActive`] if a PHP function is running.
/// * [`WorkerError::OutOfOrder`] if [`worker_request_shutdown`] did not stop
///   the previous request on this thread.
///
/// # Safety
///
/// * PHP runs on this thread: the module started, and on ZTS this thread has
///   its PHP state (see [`PhpThreadGuard`](super::PhpThreadGuard)).
/// * The SAPI server context of the new request is set before the call and
///   stays valid until the call returns: the call reads the request headers,
///   the body and the server variables, and a failed start flushes output
///   and headers.
pub unsafe fn worker_request_startup() -> Result<(), WorkerError> {
    if !SHUT_DOWN.get() {
        return Err(WorkerError::OutOfOrder);
    }
    // SAFETY: `SHUT_DOWN` proves that `worker_request_shutdown` stopped the
    // request of this thread, and the caller guarantees that PHP runs here.
    match unsafe { ext_php_rs_worker_request_startup() } {
        ZEND_RESULT_CODE_SUCCESS => {
            SHUT_DOWN.set(false);
            Ok(())
        }
        code if code == ext_php_rs_worker_execution_active => Err(WorkerError::ExecutionActive),
        _ => Err(WorkerError::StartupFailed),
    }
}
