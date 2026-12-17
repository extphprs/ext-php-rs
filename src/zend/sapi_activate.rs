//! A hook that runs at the start of every request, through
//! `sapi_module.activate`.

use std::{
    ffi::c_int,
    fmt, mem,
    panic::AssertUnwindSafe,
    ptr,
    sync::{
        OnceLock,
        atomic::{AtomicPtr, Ordering},
    },
};

use parking_lot::Mutex;

use crate::{
    error::{Error, Result},
    ffi::{MODULE_TEMPORARY, ZEND_RESULT_CODE_SUCCESS, ext_php_rs_sapi_globals},
    zend::{
        CatchError, ExecutorGlobals, SapiModule, SapiRequestInfo, bailout, globals::lock, try_catch,
    },
};

type Activate = unsafe extern "C" fn() -> c_int;
type Shutdown = unsafe extern "C" fn(c_int, c_int) -> c_int;

/// The closure given to
/// [`ModuleBuilder::sapi_activate_function`](crate::builders::ModuleBuilder::sapi_activate_function).
pub(crate) struct ActivateCallback(Box<dyn Fn(&SapiRequestInfo) + Send + Sync>);

impl ActivateCallback {
    pub(crate) fn new<F>(callback: F) -> Self
    where
        F: Fn(&SapiRequestInfo) + Send + Sync + 'static,
    {
        Self(Box::new(callback))
    }
}

impl fmt::Debug for ActivateCallback {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ActivateCallback")
    }
}

static CALLBACK: AtomicPtr<ActivateCallback> = AtomicPtr::new(ptr::null_mut());
static CALLBACKS: Mutex<Vec<&'static ActivateCallback>> = Mutex::new(Vec::new());
static USER_SHUTDOWN: OnceLock<Shutdown> = OnceLock::new();
static PREVIOUS: AtomicPtr<()> = AtomicPtr::new(ptr::null_mut());

pub(crate) fn set_callback(callback: Option<ActivateCallback>) {
    if let Some(callback) = callback {
        let callback: &'static ActivateCallback = Box::leak(Box::new(callback));
        CALLBACKS.lock().push(callback);
        CALLBACK.store(ptr::from_ref(callback).cast_mut(), Ordering::Release);
    }
}

/// Puts the hook in `sapi_module.activate` and keeps the handler it replaces.
/// It also puts [`module_shutdown`] in the module entry, so that MSHUTDOWN
/// removes the hook.
///
/// # Safety
///
/// Call it only from MINIT, before any request runs on another thread.
///
/// # Panics
///
/// If `EG(current_module)` is null, that is when the caller is not the MINIT
/// that `zend_startup_module_ex` runs.
pub(crate) unsafe fn install(ty: c_int) -> Result<()> {
    if CALLBACK.load(Ordering::Acquire).is_null() {
        return Ok(());
    }
    if ty == MODULE_TEMPORARY.cast_signed() {
        return Err(Error::SapiActivateUnderDl);
    }

    let entry = ExecutorGlobals::get().current_module;
    assert!(
        !entry.is_null(),
        "sapi_activate_function needs EG(current_module): start the module with zend_startup_module_ex"
    );
    let ours_shutdown: Shutdown = module_shutdown;
    // SAFETY: during MINIT, `EG(current_module)` is the entry that the engine
    // calls at MSHUTDOWN, and only this thread uses it.
    unsafe {
        if let Some(user) = (*entry)
            .module_shutdown_func
            .filter(|&user| !ptr::fn_addr_eq(user, ours_shutdown))
        {
            let _ = USER_SHUTDOWN.set(user);
        }
        (*entry).module_shutdown_func = Some(ours_shutdown);
    }

    let ours: Activate = activate;
    // SAFETY: this function's contract restricts it to MINIT with no request
    // on another thread, which is the contract of `get_mut`. The guard drops
    // before this function returns.
    let mut module = unsafe { SapiModule::get_mut() };
    if module
        .activate
        .is_some_and(|current| ptr::fn_addr_eq(current, ours))
    {
        return Ok(());
    }
    let previous = module
        .activate
        .map_or(ptr::null_mut(), |previous| previous as *mut ());
    PREVIOUS.store(previous, Ordering::Release);
    module.activate = Some(ours);
    Ok(())
}

/// Puts back the handler that [`install`] replaced, if the hook is still the
/// current one. When another extension put its own hook over this one, both
/// stay, so that its chain still reaches the SAPI handler.
///
/// # Safety
///
/// Call it only from MSHUTDOWN, after the last request.
unsafe fn uninstall() {
    let ours: Activate = activate;
    // SAFETY: this function's contract restricts it to MSHUTDOWN after the
    // last request, which is the contract of `get_mut`. The guard drops before
    // this function returns.
    let mut module = unsafe { SapiModule::get_mut() };
    if module
        .activate
        .is_some_and(|current| ptr::fn_addr_eq(current, ours))
    {
        module.activate = previous();
        PREVIOUS.store(ptr::null_mut(), Ordering::Release);
    }
}

fn previous() -> Option<Activate> {
    let previous = PREVIOUS.load(Ordering::Acquire);
    // SAFETY: `PREVIOUS` only holds null or an `Activate` stored by `install`,
    // and function pointers are pointer-sized.
    (!previous.is_null()).then(|| unsafe { mem::transmute::<*mut (), Activate>(previous) })
}

/// Returns `true` while a [`SapiGlobals`](crate::zend::SapiGlobals) guard,
/// shared or exclusive, is alive. On an NTS build the lock is process-wide, so
/// a guard on any thread counts.
pub(crate) fn sapi_globals_borrowed() -> bool {
    cfg_if::cfg_if! {
        if #[cfg(php_zts)] {
            lock::SAPI_GLOBALS_LOCK.with(|lock| lock.is_locked())
        } else {
            lock::SAPI_GLOBALS_LOCK.is_locked()
        }
    }
}

fn sapi_globals_borrowed_mut() -> bool {
    cfg_if::cfg_if! {
        if #[cfg(php_zts)] {
            lock::SAPI_GLOBALS_LOCK.with(|lock| lock.is_locked_exclusive())
        } else {
            lock::SAPI_GLOBALS_LOCK.is_locked_exclusive()
        }
    }
}

unsafe extern "C" fn activate() -> c_int {
    // SAFETY: `sapi_activate` would call the previous handler the same way.
    let result = previous().map_or(ZEND_RESULT_CODE_SUCCESS, |previous| unsafe { previous() });
    // SAFETY: `CALLBACK` is null or points to a callback that `set_callback`
    // leaked, so it lives for the rest of the process. The `Acquire` load
    // pairs with the `Release` store of `set_callback`, which wrote it.
    let Some(callback) = (unsafe { CALLBACK.load(Ordering::Acquire).as_ref() }) else {
        return result;
    };
    if sapi_globals_borrowed_mut() {
        return result;
    }

    // SAFETY: the SAPI globals of this thread are live during `sapi_activate`,
    // and no Rust `&mut` to them is alive. The copy only holds pointers to
    // strings that the SAPI keeps until the request ends.
    let info = unsafe { (*ext_php_rs_sapi_globals()).request_info };
    if let Err(CatchError::Bailout) = try_catch(AssertUnwindSafe(|| (callback.0)(&info))) {
        // SAFETY: this frame holds only `Copy` values, so the jump skips no
        // destructor. The request startup of PHP and FrankenPHP calls
        // `sapi_activate` inside a `zend_try`. Without one, the engine ends
        // the process, as for any other bailout at this point.
        unsafe { bailout() }
    }
    result
}

/// MSHUTDOWN of a module that has the hook. It removes the hook, then runs the
/// shutdown function of the user.
unsafe extern "C" fn module_shutdown(ty: c_int, module_number: c_int) -> c_int {
    // SAFETY: the engine runs MSHUTDOWN after the last request.
    unsafe { uninstall() };
    USER_SHUTDOWN
        .get()
        .map_or(ZEND_RESULT_CODE_SUCCESS, |shutdown| {
            // SAFETY: the engine would call the user function with these arguments.
            unsafe { shutdown(ty, module_number) }
        })
}

#[cfg(all(test, feature = "embed"))]
mod tests {
    use super::*;
    use crate::{
        embed::Embed,
        ffi::MODULE_PERSISTENT,
        zend::{ExecutorGlobals, ModuleEntry},
    };

    #[test]
    fn second_install_does_not_chain_to_itself() {
        let chained_to_itself = Embed::run(|| {
            set_callback(Some(ActivateCallback::new(|_| {})));
            // SAFETY: all-zero is an entry without functions.
            let mut entry: ModuleEntry = unsafe { mem::zeroed() };
            let current = mem::replace(
                &mut ExecutorGlobals::get_mut().current_module,
                &raw mut entry,
            );
            // SAFETY: `Embed::run` holds the lock that every embed test takes,
            // so no other request starts until `uninstall`.
            unsafe {
                install(MODULE_PERSISTENT.cast_signed()).expect("first install failed");
                install(MODULE_PERSISTENT.cast_signed()).expect("second install failed");
            }
            ExecutorGlobals::get_mut().current_module = current;
            let ours: Activate = activate;
            let chained = previous().is_some_and(|previous| ptr::fn_addr_eq(previous, ours));
            // SAFETY: see above.
            unsafe { uninstall() };
            chained
        });

        assert!(!chained_to_itself);
    }

    unsafe extern "C" fn sapi_own_activate() -> c_int {
        ZEND_RESULT_CODE_SUCCESS
    }

    #[test]
    fn second_install_keeps_the_sapi_handler() {
        let kept = Embed::run(|| {
            set_callback(Some(ActivateCallback::new(|_| {})));
            let own: Activate = sapi_own_activate;
            // SAFETY: `Embed::run` holds the lock that every embed test takes,
            // so no request runs on another thread until the handler is put back.
            let saved = unsafe { SapiModule::get_mut() }.activate.replace(own);
            // SAFETY: all-zero is an entry without functions.
            let mut entry: ModuleEntry = unsafe { mem::zeroed() };
            let current = mem::replace(
                &mut ExecutorGlobals::get_mut().current_module,
                &raw mut entry,
            );
            // SAFETY: see above.
            unsafe {
                install(MODULE_PERSISTENT.cast_signed()).expect("first install failed");
                install(MODULE_PERSISTENT.cast_signed()).expect("second install failed");
            }
            ExecutorGlobals::get_mut().current_module = current;
            let kept = previous().is_some_and(|previous| ptr::fn_addr_eq(previous, own));
            // SAFETY: see above.
            unsafe { uninstall() };
            // SAFETY: see above.
            unsafe { SapiModule::get_mut() }.activate = saved;
            kept
        });

        assert!(kept);
    }

    #[test]
    fn last_callback_wins() {
        use std::sync::atomic::AtomicU8;
        static RAN: AtomicU8 = AtomicU8::new(0);

        let ran = Embed::run(|| {
            set_callback(Some(ActivateCallback::new(|_| {
                RAN.store(1, Ordering::SeqCst);
            })));
            set_callback(Some(ActivateCallback::new(|_| {
                RAN.store(2, Ordering::SeqCst);
            })));
            // SAFETY: `Embed::run` runs inside a request, so the SAPI globals
            // that `activate` reads are live, and no guard on them is alive.
            unsafe { activate() };
            RAN.load(Ordering::SeqCst)
        });

        assert_eq!(ran, 2);
    }

    #[test]
    fn install_refuses_dl_module() {
        let refused = Embed::run(|| {
            set_callback(Some(ActivateCallback::new(|_| {})));
            // SAFETY: the refusal returns before it writes the SAPI module.
            let result = unsafe { install(MODULE_TEMPORARY.cast_signed()) };
            matches!(result, Err(Error::SapiActivateUnderDl))
        });

        assert!(refused);
    }
}
