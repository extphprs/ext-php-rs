use super::bailout_guard::{cleanup_depth, run_cleanups_above};
use crate::exception::{PhpException, PhpResult};
use crate::ffi::{
    ext_php_rs_zend_bailout, ext_php_rs_zend_first_try_catch, ext_php_rs_zend_try_catch,
};
use crate::zend::ce;
use std::any::Any;
use std::cell::Cell;
use std::ffi::c_void;
use std::mem::{ManuallyDrop, MaybeUninit};
use std::panic::{AssertUnwindSafe, UnwindSafe, catch_unwind, resume_unwind};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Error returned when the engine did not run the closure to completion.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CatchError {
    /// The engine bailed out, unwinding past the closure.
    #[error("the engine bailed out")]
    Bailout,
    /// The closure result was never written back.
    #[error("the closure result pointer was null")]
    NullPanicPtr,
    /// The closure panicked. Holds the panic message; the frames inside the
    /// closure have already been unwound and their destructors run.
    #[error("the closure panicked: {0}")]
    Panic(String),
    /// A Zend allocation did not fit in `memory_limit`. The frames inside the
    /// closure have already been unwound and their destructors run.
    #[error("the engine is out of memory")]
    OutOfMemory,
}

/// Whether a Zend allocation may fail at `memory_limit`. A `panic = "abort"`
/// build cannot unwind from the failure, and neither can a destructor that
/// runs during an unwind.
#[inline]
pub(crate) fn fallible_alloc() -> bool {
    cfg!(panic = "unwind") && !std::thread::panicking()
}

/// Payload of the unwind that [`out_of_memory`] starts.
pub(crate) struct OutOfMemory;

/// Unwinds to the handler boundary after a fallible Zend allocation failed,
/// as `RETURN_OOM()` returns in C. The engine has queued its memory limit
/// error.
pub(crate) fn out_of_memory() -> ! {
    resume_unwind(Box::new(OutOfMemory))
}

/// `ZEND_HAS_OOM()`: the engine has queued or raised its memory limit error
/// in this request.
pub(crate) fn has_pending_oom() -> bool {
    // SAFETY: reads the executor globals of the calling thread.
    unsafe { crate::ffi::ext_php_rs_zend_has_oom() }
}

/// Raises the queued memory limit error in a handler that the VM does not
/// follow with an interrupt check, as `zend_call_function` does. The engine
/// throws its unwind exit, so the VM stops at the current opcode. With no PHP
/// frame the error stays queued.
fn raise_pending_oom() {
    // SAFETY: called on a request thread. The engine reports the error
    // inside its own `zend_try`, so the call returns.
    unsafe { crate::ffi::ext_php_rs_zend_handle_oom() }
}

/// Runs the body of an `extern "C"` callback that has no way to report a
/// failure. An [`out_of_memory`] unwind ends the body and gives `None`: the
/// engine raises its queued error later. Any other panic goes on.
pub(crate) fn catch_out_of_memory<R>(func: impl FnOnce() -> R) -> Option<R> {
    match catch_unwind(AssertUnwindSafe(func)) {
        Ok(value) => Some(value),
        Err(payload) if payload.is::<OutOfMemory>() => None,
        Err(payload) => resume_unwind(payload),
    }
}

/// The payload for a caller outside the crate, which cannot name
/// [`OutOfMemory`]: its message, as for a panic.
#[cfg(feature = "embed")]
pub(crate) fn public_payload(payload: Box<dyn Any + Send>) -> Box<dyn Any + Send> {
    if payload.is::<OutOfMemory>() {
        Box::new(panic_message(payload.as_ref()))
    } else {
        payload
    }
}

/// [`PhpException::throw`] does not throw it while the engine has its own
/// error queued.
fn out_of_memory_exception() -> PhpException {
    PhpException::new("Out of memory".into(), 0, ce::error())
}

pub(crate) fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else if payload.is::<OutOfMemory>() {
        CatchError::OutOfMemory.to_string()
    } else {
        "non-string panic payload".to_owned()
    }
}

fn panic_exception(message: &str) -> PhpException {
    PhpException::new(format!("Rust panic: {message}"), 0, ce::error())
}

/// Bailouts that [`try_catch`] caught, on every thread. A callback reads it
/// on entry and on exit: a static costs less than a thread-local there.
static CAUGHT_BAILOUTS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// `CAUGHT_BAILOUTS` after the last bailout that this thread caught.
    static LAST_CAUGHT: Cell<usize> = const { Cell::new(0) };
}

/// Runs the body of a callback that the engine calls, and resumes a bailout
/// that the body caught with [`try_catch`].
///
/// A bailout skips the frames that put the state of the engine back: the VM
/// stack pointers stay on the page of a frame that never returned. The engine
/// code that called the callback must not go on, so the bailout continues to
/// the enclosing `zend_try` once `body` has returned and dropped its values.
/// <https://github.com/php/php-src/blob/d7edfa9140f/Zend/zend.c#L1278-L1293>
///
/// With no enclosing `zend_try`, as in MINIT, the engine would end the process:
/// the bailout stays caught.
pub(crate) fn engine_callback<R: Copy>(body: impl FnOnce() -> R) -> R {
    // `Relaxed`: a thread reads its own increment back, and it compares the
    // counter with `LAST_CAUGHT`, which only this thread writes.
    let caught = CAUGHT_BAILOUTS.load(Ordering::Relaxed);
    let result = body();
    if CAUGHT_BAILOUTS.load(Ordering::Relaxed) != caught && LAST_CAUGHT.get() > caught {
        // SAFETY: a request thread has executor globals.
        let has_zend_try = unsafe {
            !(*crate::ffi::ext_php_rs_executor_globals())
                .bailout
                .is_null()
        };
        if has_zend_try {
            // SAFETY: `EG(bailout)` is the `jmp_buf` of a live `zend_try`. `body`
            // was consumed by its call and `result` is `Copy`, so the jump skips
            // no destructor of this frame, and the caller is an `extern "C"`
            // callback that returns `result` to the engine at once.
            unsafe { bailout() }
        }
    }
    result
}

/// Runs the body of an `extern "C"` handler and keeps every Rust failure on the
/// Rust side of the boundary.
///
/// A bailout inside `func` drops the [`BailoutGuard`](crate::zend::BailoutGuard)s
/// of this frame and is re-raised to the enclosing `zend_try`. A bailout that
/// `func` caught with [`try_catch`] is re-raised when `func` returns. A panic inside
/// `func` has already unwound and run the destructors of every frame inside the
/// handler; it is reported to PHP as an `Error` exception whose message starts
/// with `Rust panic: `, and the handler returns normally. An exception that was
/// already pending is kept, the panic message then only reaches the panic hook.
///
/// A PHP string or array that does not fit in `memory_limit` unwinds `func` in
/// the same way. The handler returns normally, and the engine raises its
/// memory limit error.
///
/// The handlers generated by the macros use this. Hand-written handlers passed
/// to [`FunctionBuilder::new`](crate::builders::FunctionBuilder::new) must call
/// it themselves, since a panic escaping an `extern "C"` function aborts the
/// process.
pub fn run_handler<F: FnOnce() + UnwindSafe>(func: F) {
    engine_callback(|| match try_catch(func) {
        Ok(()) => {}
        Err(CatchError::Bailout) => unsafe { bailout() },
        Err(CatchError::Panic(message)) => panic_exception(&message).throw(),
        Err(CatchError::OutOfMemory) => out_of_memory_exception().throw(),
        Err(err @ CatchError::NullPanicPtr) => panic_exception(&err.to_string()).throw(),
    });
}

/// Runs `func` under `catch_unwind` only, with no `zend_try`, and turns a panic
/// into the same `Error` exception [`run_handler`] throws. Used by the object
/// handlers, where a `setjmp` per property access is not acceptable. An
/// [`out_of_memory`] unwind raises the engine's queued error before it returns.
pub(crate) fn catch_panic<R>(func: impl FnOnce() -> PhpResult<R>) -> PhpResult<R> {
    match catch_unwind(AssertUnwindSafe(func)) {
        Ok(result) => result,
        Err(payload) if payload.is::<OutOfMemory>() => {
            raise_pending_oom();
            Err(out_of_memory_exception())
        }
        Err(payload) => Err(panic_exception(&panic_message(payload.as_ref()))),
    }
}

/// On a bailout the closure is never dropped, so the values it captured leak.
pub(crate) struct CatchFrame<R, F> {
    func: ManuallyDrop<F>,
    result: MaybeUninit<std::thread::Result<R>>,
}

impl<R, F: FnOnce() -> R + UnwindSafe> CatchFrame<R, F> {
    pub(crate) fn new(func: F) -> Self {
        Self {
            func: ManuallyDrop::new(func),
            result: MaybeUninit::uninit(),
        }
    }

    /// # Safety
    ///
    /// [`panic_wrapper`] must have returned for this frame.
    pub(crate) unsafe fn into_result(self) -> std::thread::Result<R> {
        unsafe { self.result.assume_init() }
    }
}

/// # Safety
///
/// `ctx` must point to a live `CatchFrame<R, F>` whose closure was not taken.
pub(crate) unsafe extern "C" fn panic_wrapper<R, F: FnOnce() -> R + UnwindSafe>(
    ctx: *const c_void,
) -> *const c_void {
    // SAFETY: `ctx` comes from `&raw mut` on a live `CatchFrame<R, F>`, and the
    // engine calls this exactly once per frame, so `func` is taken only once.
    let frame = unsafe { &mut *ctx.cast_mut().cast::<CatchFrame<R, F>>() };
    let func = unsafe { ManuallyDrop::take(&mut frame.func) };
    frame.result.write(catch_unwind(func));
    ctx
}

/// PHP proposes a try catch mechanism in C using setjmp and longjmp (bailout)
/// It stores the arg of setjmp into the bailout field of the global executor
/// If a bailout is triggered, the executor will jump to the setjmp and restore
/// the previous setjmp
///
/// [`try_catch`] allows to use this mechanism
///
/// On bailout, this function drops every [`BailoutGuard`](crate::zend::BailoutGuard)
/// that was created inside `func`, newest first, before it returns. The guards that
/// were created before the call are not changed.
///
/// A panic inside `func` is caught and reported as [`CatchError::Panic`]; it is
/// not resumed. Callers that want the panic to propagate call
/// [`std::panic::resume_unwind`] with their own payload.
///
/// Called from PHP, for example in a `#[php_function]`, the bailout is only
/// delayed. Rust code continues after [`CatchError::Bailout`], and the bailout
/// goes on when the function returns to the engine: PHP does not continue the
/// script.
///
/// # Returns
///
/// * The result of the function
///
/// # Errors
///
/// * [`CatchError::Bailout`] - A bailout occurred during the execution
/// * [`CatchError::Panic`] - The closure panicked
/// * [`CatchError::OutOfMemory`] - A Zend allocation did not fit in
///   `memory_limit`
pub fn try_catch<R, F: FnOnce() -> R + UnwindSafe>(func: F) -> Result<R, CatchError> {
    do_try_catch(func, false)
}

/// PHP proposes a try catch mechanism in C using setjmp and longjmp (bailout)
/// It stores the arg of setjmp into the bailout field of the global executor
/// If a bailout is triggered, the executor will jump to the setjmp and restore
/// the previous setjmp
///
/// [`try_catch_first`] allows to use this mechanism
///
/// This functions differs from [`try_catch`] as it also initialize the bailout
/// mechanism for the first time
///
/// # Returns
///
/// * The result of the function
///
/// # Errors
///
/// * [`CatchError::Bailout`] - A bailout occurred during the execution
/// * [`CatchError::Panic`] - The closure panicked
/// * [`CatchError::OutOfMemory`] - A Zend allocation did not fit in
///   `memory_limit`
pub fn try_catch_first<R, F: FnOnce() -> R + UnwindSafe>(func: F) -> Result<R, CatchError> {
    do_try_catch(func, true)
}

fn do_try_catch<R, F: FnOnce() -> R + UnwindSafe>(func: F, first: bool) -> Result<R, CatchError> {
    let mut frame = CatchFrame::new(func);
    let ctx = (&raw mut frame).cast::<c_void>().cast_const();
    let mut done = null_mut();
    let depth = cleanup_depth();
    let has_bailout = unsafe {
        if first {
            ext_php_rs_zend_first_try_catch(panic_wrapper::<R, F>, ctx, &raw mut done)
        } else {
            ext_php_rs_zend_try_catch(panic_wrapper::<R, F>, ctx, &raw mut done)
        }
    };

    if has_bailout {
        LAST_CAUGHT.set(
            CAUGHT_BAILOUTS
                .fetch_add(1, Ordering::Relaxed)
                .wrapping_add(1),
        );
        run_cleanups_above(depth);
        return Err(CatchError::Bailout);
    }

    if done.is_null() {
        return Err(CatchError::NullPanicPtr);
    }

    // SAFETY: `done` is non-null, so `panic_wrapper` returned for this frame.
    match unsafe { frame.into_result() } {
        Ok(r) => Ok(r),
        Err(payload) if payload.is::<OutOfMemory>() => Err(CatchError::OutOfMemory),
        Err(payload) => Err(CatchError::Panic(panic_message(payload.as_ref()))),
    }
}

/// Trigger a bailout
///
/// This function will stop the execution of the current script
/// and jump to the last try catch block
///
/// # Safety
///
/// This function is unsafe because it can cause memory leaks
/// Since it will jump to the last try catch block, it will not call the
/// destructor of the current scope
///
/// When using this function you should ensure that all the memory allocated in
/// the current scope is released
pub unsafe fn bailout() -> ! {
    unsafe { ext_php_rs_zend_bailout() };
}

#[cfg(feature = "embed")]
#[cfg(test)]
mod tests {
    use super::{CatchError, engine_callback};
    use crate::embed::Embed;
    use crate::zend::{BailoutGuard, bailout, try_catch};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct DropCounter(Arc<AtomicUsize>);
    impl Drop for DropCounter {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn bailout_drops_inner_guard_and_spares_outer() {
        let outer_drops = Arc::new(AtomicUsize::new(0));
        let inner_drops = Arc::new(AtomicUsize::new(0));
        let (caught, outer_alive_after) = Embed::run(|| {
            let outer = BailoutGuard::new(DropCounter(Arc::clone(&outer_drops)));
            let inner_drops = Arc::clone(&inner_drops);
            let caught = try_catch(move || {
                let _inner = BailoutGuard::new(DropCounter(inner_drops));
                unsafe { bailout() }
            });
            let outer_alive_after = outer.get().0.load(Ordering::SeqCst) == 0;
            drop(outer);
            (caught.is_err(), outer_alive_after)
        });

        assert!(caught);
        assert!(outer_alive_after);
        assert_eq!(inner_drops.load(Ordering::SeqCst), 1);
        assert_eq!(outer_drops.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn normal_return_drops_guard_once() {
        let drops = Arc::new(AtomicUsize::new(0));
        let ok = Embed::run(|| {
            let drops = Arc::clone(&drops);
            try_catch(move || {
                let _guard = BailoutGuard::new(DropCounter(drops));
            })
            .is_ok()
        });

        assert!(ok);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn test_catch() {
        let caught = Embed::run(|| {
            let catch = try_catch(|| unsafe { bailout() });
            matches!(catch, Err(CatchError::Bailout))
        });

        assert!(caught);
    }

    #[test]
    fn test_no_catch() {
        let ok = Embed::run(|| try_catch(|| 1).is_ok());

        assert!(ok);
    }

    #[test]
    fn test_bailout() {
        Embed::run(|| {
            unsafe {
                bailout();
            }

            #[allow(unreachable_code)]
            #[allow(clippy::assertions_on_constants)]
            {
                assert!(false);
            }
        });
    }

    #[test]
    fn engine_callback_resumes_a_caught_bailout() {
        let returned = Embed::run(|| {
            engine_callback(|| {
                let caught: Result<(), _> = try_catch(|| unsafe { bailout() });
                assert!(caught.is_err());
            });
            true
        });
        assert!(!returned);
    }

    #[test]
    fn engine_callback_returns_without_a_caught_bailout() {
        let value = Embed::run(|| engine_callback(|| 5));
        assert_eq!(value, 5);
    }

    #[test]
    fn test_panic_is_reported_not_resumed() {
        let message = Embed::run(|| match try_catch(|| panic!("should panic")) {
            Err(CatchError::Panic(message)) => message,
            other => format!("unexpected: {other:?}"),
        });

        assert_eq!(message, "should panic");
    }

    #[test]
    fn out_of_memory_unwind_is_reported_and_runs_destructors() {
        let drops = Arc::new(AtomicUsize::new(0));
        let caught = Embed::run(|| {
            let drops = Arc::clone(&drops);
            let result = try_catch(move || {
                let _local = DropCounter(drops);
                super::out_of_memory()
            });
            matches!(result, Err(CatchError::OutOfMemory))
        });

        assert!(caught);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn out_of_memory_unwind_in_an_object_handler_is_not_a_panic() {
        let exception = Embed::run(|| {
            super::catch_panic(|| -> crate::exception::PhpResult<()> { super::out_of_memory() })
                .err()
                .map(|exception| format!("{exception:?}"))
        });

        let exception = exception.expect("the unwind is an error");
        assert!(exception.contains("\"Out of memory\""), "{exception}");
    }

    #[test]
    fn out_of_memory_unwind_ends_a_callback_and_a_panic_goes_on() {
        let (value, ended, panic) = Embed::run(|| {
            let value = super::catch_out_of_memory(|| 7);
            let ended = super::catch_out_of_memory(|| -> i32 { super::out_of_memory() });
            let panic = try_catch(|| super::catch_out_of_memory(|| panic!("goes on")));
            (
                value,
                ended,
                matches!(panic, Err(CatchError::Panic(message)) if message == "goes on"),
            )
        });

        assert_eq!(value, Some(7));
        assert_eq!(ended, None);
        assert!(panic);
    }

    #[test]
    fn out_of_memory_unwind_leaves_embed_as_a_message() {
        let payload = std::panic::catch_unwind(|| Embed::run(|| -> () { super::out_of_memory() }))
            .expect_err("the unwind must leave `Embed::run`");

        assert_eq!(
            payload.downcast_ref::<String>().map(String::as_str),
            Some("the engine is out of memory")
        );
    }

    #[test]
    fn no_fallible_allocation_during_an_unwind() {
        struct Probe(Arc<AtomicUsize>);

        impl Drop for Probe {
            fn drop(&mut self) {
                self.0
                    .store(usize::from(super::fallible_alloc()), Ordering::SeqCst);
            }
        }

        let during = Arc::new(AtomicUsize::new(usize::MAX));
        let before = Embed::run(|| {
            let during = Arc::clone(&during);
            let before = super::fallible_alloc();
            let _ = try_catch(move || {
                let _probe = Probe(during);
                super::out_of_memory()
            });
            before
        });

        assert!(before);
        assert_eq!(during.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn test_panic_payload_fallback() {
        let message = Embed::run(|| match try_catch(|| std::panic::panic_any(42)) {
            Err(CatchError::Panic(message)) => message,
            other => format!("unexpected: {other:?}"),
        });

        assert_eq!(message, "non-string panic payload");
    }

    #[test]
    fn test_return() {
        let foo = Embed::run(|| {
            let result = try_catch(|| "foo");

            assert!(result.is_ok());

            #[allow(clippy::unwrap_used)]
            result.unwrap()
        });

        assert_eq!(foo, "foo");
    }

    #[test]
    fn test_memory_leak() {
        let drops = Arc::new(AtomicUsize::new(0));
        Embed::run(|| {
            let drops = Arc::clone(&drops);
            let _ = try_catch(move || {
                let _unguarded = DropCounter(drops);
                unsafe { bailout() }
            });
        });

        assert_eq!(drops.load(Ordering::SeqCst), 0);
    }
}
