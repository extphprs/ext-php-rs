use std::marker::PhantomData;

use super::ffi::{ext_php_rs_sapi_per_thread_init, ext_php_rs_sapi_per_thread_shutdown};

/// RAII guard for PHP ZTS thread-local state.
///
/// [`PhpThreadGuard::new`] gives the current OS thread its PHP thread-local
/// state, and the drop frees it. Create the guard after
/// `php_module_startup()`, and drop it before `php_module_shutdown()`.
///
/// On the main thread, or on a thread that already has PHP state, the guard
/// does nothing: the state belongs to another owner. On NTS PHP, the guard
/// does nothing.
///
/// The guard is neither [`Send`] nor [`Sync`]: the state belongs to the
/// thread that created it.
///
/// ```compile_fail,E0277
/// use ext_php_rs::sapi::PhpThreadGuard;
///
/// // SAFETY: not reached, the example does not compile.
/// let guard = unsafe { PhpThreadGuard::new() };
/// std::thread::spawn(move || drop(guard));
/// ```
///
/// # Examples
///
/// ```rust,no_run
/// use ext_php_rs::sapi::PhpThreadGuard;
///
/// std::thread::spawn(|| {
///     // SAFETY: PHP started before this thread, and the thread ends before
///     // `php_module_shutdown`.
///     let _guard = unsafe { PhpThreadGuard::new() };
///     // ... execute PHP requests on this thread ...
/// });
/// ```
#[must_use]
pub struct PhpThreadGuard {
    owns_thread_state: bool,
    _not_send: PhantomData<*const ()>,
}

impl PhpThreadGuard {
    /// Initialize PHP thread-local state for the current OS thread.
    ///
    /// # Safety
    ///
    /// The caller must ensure that:
    ///
    /// - `php_module_startup` returned before this call, so the thread safe
    ///   resource manager (TSRM) of PHP runs and holds every resource type;
    /// - the guard drops before `php_module_shutdown` starts on any thread.
    pub unsafe fn new() -> Self {
        // SAFETY: by the contract of `new`, TSRM runs with every resource
        // type of the started module. The C helper reads the TSRM main-thread
        // flag and the TLS slot of the current thread, and allocates state
        // only when both say that the thread has none.
        let owns_thread_state = unsafe { ext_php_rs_sapi_per_thread_init() };
        Self {
            owns_thread_state,
            _not_send: PhantomData,
        }
    }
}

impl Drop for PhpThreadGuard {
    fn drop(&mut self) {
        if self.owns_thread_state {
            // SAFETY: `new` allocated the state of this thread, and the guard
            // is `!Send`, so this is the same thread. By the contract of
            // `new`, `php_module_shutdown` did not start, so TSRM still holds
            // that state.
            unsafe { ext_php_rs_sapi_per_thread_shutdown() };
        }
    }
}
