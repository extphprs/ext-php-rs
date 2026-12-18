//! Worker lifecycle, eval and teardown tests for a custom SAPI.
#![cfg_attr(windows, feature(abi_vectorcall))]
#![cfg(feature = "embed")]
#![allow(missing_docs, clippy::must_use_candidate)]

use ext_php_rs::builders::SapiBuilder;
use ext_php_rs::ffi::{
    ZEND_RESULT_CODE_SUCCESS, php_module_shutdown, php_module_startup, php_request_shutdown,
    php_request_startup, sapi_header_struct, sapi_shutdown, sapi_startup,
};
use ext_php_rs::prelude::*;
use ext_php_rs::sapi::{
    PhpThreadGuard, RequestInfo, Sapi, ScriptError, ServerContext, ServerVarRegistrar, WorkerError,
    cleanup_sapi_allocations, eval, ext_php_rs_sapi_shutdown, ext_php_rs_sapi_startup, run_script,
    worker_request_shutdown, worker_request_startup,
};
use ext_php_rs::types::Zval;
use ext_php_rs::zend::{
    ExecutorGlobals, ProcessGlobals, SapiGlobals, bailout, try_catch, try_catch_first,
};
use std::ffi::{CStr, c_char, c_void};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

static SAPI_TEST_MUTEX: Mutex<()> = Mutex::new(());
static OUTPUT: Mutex<String> = Mutex::new(String::new());
static REQUEST_NUMBER: AtomicU32 = AtomicU32::new(0);
static HEADERS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static FLUSHES: AtomicU32 = AtomicU32::new(0);
static FAIL_REGISTRATION: AtomicBool = AtomicBool::new(false);

extern "C" fn capture_output(str: *const c_char, str_length: usize) -> usize {
    if str.is_null() || str_length == 0 {
        return 0;
    }
    // SAFETY: the SAPI `ub_write` contract gives `str_length` readable bytes
    // at the non-null `str` for the duration of the call.
    // https://github.com/php/php-src/blob/d7edfa9140f/main/output.c#L1124-L1131
    let bytes = unsafe { std::slice::from_raw_parts(str.cast::<u8>(), str_length) };
    OUTPUT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push_str(&String::from_utf8_lossy(bytes));
    str_length
}

extern "C" fn capture_header(header: *mut sapi_header_struct, _server_context: *mut c_void) {
    // SAFETY: PHP passes null or a header of the live `SG(sapi_headers)` list,
    // whose `header` holds `header_len` bytes, for the duration of the call.
    // https://github.com/php/php-src/blob/d7edfa9140f/main/SAPI.c#L916-L931
    let Some(header) = (unsafe { header.as_ref() }) else {
        return;
    };
    // SAFETY: see above.
    let bytes =
        unsafe { std::slice::from_raw_parts(header.header.cast::<u8>(), header.header_len) };
    HEADERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(String::from_utf8_lossy(bytes).into_owned());
}

extern "C" fn count_flush(_server_context: *mut c_void) {
    FLUSHES.fetch_add(1, Ordering::SeqCst);
}

extern "C" fn register_request_number(vars: *mut Zval) {
    if FAIL_REGISTRATION.load(Ordering::SeqCst) {
        // SAFETY: PHP calls this callback while a request starts, inside a
        // `zend_try`, and this frame owns no value with a destructor.
        unsafe { bailout() };
    }
    // SAFETY: PHP passes the live `$_SERVER` array to this callback, and the
    // registrar does not outlive the call.
    let mut registrar = unsafe { ServerVarRegistrar::from_raw(vars) };
    let number = REQUEST_NUMBER.load(Ordering::SeqCst).to_string();
    assert!(registrar.register("REQUEST_NUMBER", &number).is_ok());
}

#[php_function]
pub fn shutdown_from_php() -> String {
    // SAFETY: the call is refused because PHP runs this function.
    match unsafe { worker_request_shutdown() } {
        Err(WorkerError::ExecutionActive) => "refused".into(),
        other => format!("{other:?}"),
    }
}

#[php_function]
pub fn upper_output(buffer: &str, _phase: i64) -> String {
    buffer.to_uppercase()
}

#[php_function]
pub fn request_line() -> String {
    let globals = SapiGlobals::get();
    let info = globals.request_info();
    format!(
        "{} {}",
        info.request_method().unwrap_or("-"),
        info.request_uri().unwrap_or("-")
    )
}

#[php_function]
pub fn eval_in_php(code: &str) -> bool {
    eval(code).is_err()
}

#[php_module]
pub fn module(module: ModuleBuilder) -> ModuleBuilder {
    module
        .function(wrap_function!(eval_in_php))
        .function(wrap_function!(shutdown_from_php))
        .function(wrap_function!(upper_output))
        .function(wrap_function!(request_line))
}

struct WorkerCtx {
    method: &'static str,
    uri: &'static str,
    cookies: &'static str,
    output: Vec<u8>,
}

impl WorkerCtx {
    fn new(method: &'static str, uri: &'static str, cookies: &'static str) -> Self {
        Self {
            method,
            uri,
            cookies,
            output: Vec::new(),
        }
    }
}

impl ServerContext for WorkerCtx {
    fn init_request_info(&self, info: &mut RequestInfo) {
        info.request_method = Some(self.method.to_owned());
        info.request_uri = Some(self.uri.to_owned());
    }

    fn read_post(&mut self, _buf: &mut [u8]) -> usize {
        0
    }

    fn read_cookies(&self) -> Option<&str> {
        Some(self.cookies)
    }
}

struct WorkerSapi;

impl Sapi for WorkerSapi {
    type Context = WorkerCtx;

    fn name() -> &'static str {
        "test-worker-sapi"
    }

    fn pretty_name() -> &'static str {
        "Test Worker Sapi"
    }

    fn ub_write(ctx: &mut WorkerCtx, buf: &[u8]) -> usize {
        ctx.output.extend_from_slice(buf);
        buf.len()
    }

    fn log_message(_message: &str, _syslog_type: i32) {}
}

fn output() -> String {
    OUTPUT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

fn clear_output() {
    OUTPUT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
}

fn headers() -> Vec<String> {
    HEADERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

fn with_php<R>(f: impl FnOnce() -> R) -> R {
    run_php(None, f, || ()).0
}

fn with_php_ini<R>(ini: &'static CStr, f: impl FnOnce() -> R) -> R {
    run_php(Some(ini), f, || ()).0
}

fn run_php<R, T>(
    ini: Option<&'static CStr>,
    f: impl FnOnce() -> R,
    after_teardown: impl FnOnce() -> T,
) -> (R, T) {
    let _guard = SAPI_TEST_MUTEX
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    clear_output();
    FAIL_REGISTRATION.store(false, Ordering::SeqCst);
    HEADERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
    let builder = SapiBuilder::new("test-worker", "Test Worker")
        .ub_write_function(capture_output)
        .send_header_function(capture_header)
        .flush_function(count_flush)
        .register_server_variables_function(register_request_number)
        .php_ini_ignore(1);
    let mut sapi = builder.build().unwrap();
    let sapi = &raw mut sapi;
    // SAFETY: one SAPI at a time under the mutex, started and stopped in
    // order on this thread, and freed after `sapi_shutdown`.
    unsafe {
        ext_php_rs_sapi_startup();
        sapi_startup(sapi);
        if let Some(ini) = ini {
            (*sapi).ini_entries = ini.as_ptr().cast_mut();
        }
        php_module_startup(sapi, get_module());
        assert_eq!(php_request_startup(), ZEND_RESULT_CODE_SUCCESS);
    }
    let result = f();
    // SAFETY: see above.
    unsafe {
        php_request_shutdown(std::ptr::null_mut());
        php_module_shutdown();
        sapi_shutdown();
        ext_php_rs_sapi_shutdown();
        cleanup_sapi_allocations(sapi);
    }
    (result, after_teardown())
}

fn cycle() {
    // SAFETY: a request runs on this thread and no value of it is used after.
    unsafe { worker_request_shutdown() }.expect("worker shutdown failed");
    // SAFETY: PHP runs on this thread and the previous request stopped.
    unsafe { worker_request_startup() }.expect("worker startup failed");
}

fn eval_long(code: &str) -> Option<i64> {
    try_catch_first(|| eval(code).ok().and_then(|z| z.long()))
        .ok()
        .flatten()
}

#[test]
fn thread_guard_on_the_startup_thread_keeps_its_state() {
    let value = with_php(|| {
        // SAFETY: `php_module_startup` returned on this thread, and the guard
        // drops before `php_module_shutdown`.
        drop(unsafe { PhpThreadGuard::new() });
        eval_long("1 + 2")
    });

    assert_eq!(value, Some(3));
}

#[cfg(php_zts)]
#[test]
fn thread_guard_inside_a_guard_keeps_the_thread_state() {
    let kept = with_php(|| {
        std::thread::spawn(|| {
            // SAFETY: `php_module_startup` returned before the spawn, and the
            // thread ends before `php_module_shutdown`.
            let _outer = unsafe { PhpThreadGuard::new() };
            // SAFETY: as above.
            drop(unsafe { PhpThreadGuard::new() });
            // SAFETY: reads the TLS slot of this thread.
            !unsafe { ext_php_rs::ffi::tsrm_get_ls_cache() }.is_null()
        })
        .join()
        .unwrap()
    });

    assert!(kept);
}

#[cfg(php_zts)]
#[test]
fn thread_state_is_not_freed_after_the_shutdown_of_another_thread() {
    use ext_php_rs::sapi::{ext_php_rs_sapi_per_thread_init, ext_php_rs_sapi_per_thread_shutdown};
    use std::sync::mpsc;

    let (shut_down, wait_shut_down) = mpsc::channel::<()>();
    let (freed, wait_freed) = mpsc::channel::<()>();
    let (owns, returned) = run_php(
        None,
        || {
            let (owns, wait_owns) = mpsc::channel();
            std::thread::spawn(move || {
                // SAFETY: `php_module_startup` returned before the spawn.
                owns.send(unsafe { ext_php_rs_sapi_per_thread_init() })
                    .unwrap();
                wait_shut_down.recv().unwrap();
                // SAFETY: `ext_php_rs_sapi_shutdown` returned on the test
                // thread before the message, and this thread made its state.
                unsafe { ext_php_rs_sapi_per_thread_shutdown() };
                freed.send(()).unwrap();
            });
            wait_owns.recv().unwrap()
        },
        || {
            shut_down.send(()).unwrap();
            wait_freed.recv_timeout(Duration::from_secs(10)).is_ok()
        },
    );

    assert!(owns);
    assert!(returned);
}

fn with_worker_sapi<R>(f: impl FnOnce() -> R) -> R {
    let _guard = SAPI_TEST_MUTEX
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let mut sapi = WorkerSapi::build_module().unwrap();
    let sapi = &raw mut sapi;
    // SAFETY: one SAPI at a time under the mutex, started and stopped in
    // order on this thread, and freed after `sapi_shutdown`.
    unsafe {
        (*sapi).php_ini_ignore = 1;
        ext_php_rs_sapi_startup();
        sapi_startup(sapi);
        (*sapi).ini_entries = c"output_buffering=4096".as_ptr().cast_mut();
        php_module_startup(sapi, get_module());
    }
    let result = f();
    // SAFETY: see above. No request runs.
    unsafe {
        php_module_shutdown();
        sapi_shutdown();
        ext_php_rs_sapi_shutdown();
        cleanup_sapi_allocations(sapi);
    }
    result
}

fn echo_request() {
    let _ =
        try_catch(|| eval("(function () { echo request_line(), ' ', $_COOKIE['id'] ?? '-'; })()"));
}

#[test]
fn run_request_gives_each_worker_request_its_context() {
    let mut first = WorkerCtx::new("GET", "/first", "id=1");
    let mut second = WorkerCtx::new("POST", "/second", "id=2");
    let mut third = WorkerCtx::new("PUT", "/third", "id=3");
    let mut last = WorkerCtx::new("GET", "/last", "id=4");
    let results = with_worker_sapi(|| {
        // SAFETY: the module of `WorkerSapi` runs on this thread, no request
        // started yet, and the closure stops the request that it starts.
        let full = unsafe {
            WorkerSapi::run_request(&mut first, || {
                assert_eq!(php_request_startup(), ZEND_RESULT_CODE_SUCCESS);
                echo_request();
                worker_request_shutdown()
            })
        };
        // SAFETY: `worker_request_shutdown` stopped the last request, and
        // the closure stops the request that it starts.
        let worker = [&mut second, &mut third].map(|ctx| unsafe {
            WorkerSapi::run_request(ctx, || {
                worker_request_startup()?;
                echo_request();
                worker_request_shutdown()
            })
        });
        // SAFETY: as above.
        let end = unsafe {
            WorkerSapi::run_request(&mut last, || {
                worker_request_startup().map(|()| php_request_shutdown(std::ptr::null_mut()))
            })
        };
        (full, worker, end)
    });

    assert!(results.0.is_ok(), "{results:?}");
    assert!(results.1.iter().all(Result::is_ok), "{results:?}");
    assert!(results.2.is_ok(), "{results:?}");
    assert_eq!(String::from_utf8_lossy(&first.output), "GET /first 1");
    assert_eq!(String::from_utf8_lossy(&second.output), "POST /second 2");
    assert_eq!(String::from_utf8_lossy(&third.output), "PUT /third 3");
    assert_eq!(String::from_utf8_lossy(&last.output), "");
}

#[test]
fn worker_shutdown_twice_is_refused() {
    let (second, startup) = with_php(|| {
        // SAFETY: a request runs, and the second call is refused.
        let first = unsafe { worker_request_shutdown() };
        assert!(first.is_ok());
        // SAFETY: refused, the request is already stopped.
        let second = unsafe { worker_request_shutdown() };
        // SAFETY: PHP runs on this thread and the request stopped.
        let startup = unsafe { worker_request_startup() };
        (second, startup)
    });

    assert!(matches!(second, Err(WorkerError::OutOfOrder)));
    assert!(startup.is_ok());
}

#[test]
fn worker_startup_without_shutdown_is_refused() {
    // SAFETY: refused, the request of this thread still runs.
    let startup = with_php(|| unsafe { worker_request_startup() });

    assert!(matches!(startup, Err(WorkerError::OutOfOrder)));
}

#[test]
fn worker_shutdown_from_php_is_refused() {
    let answer = with_php(|| {
        try_catch_first(|| eval("shutdown_from_php()").ok().and_then(|z| z.string()))
            .ok()
            .flatten()
    });

    assert_eq!(answer.as_deref(), Some("refused"));
}

#[test]
fn worker_cycle_restarts_the_execution_timer() {
    let value = with_php(|| {
        eval_long("set_time_limit(1) ? 1 : 0");
        // SAFETY: a request runs on this thread and no value of it is used after.
        unsafe { worker_request_shutdown() }.unwrap();
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(1200) {
            std::hint::spin_loop();
        }
        // SAFETY: PHP runs on this thread and the previous request stopped.
        unsafe { worker_request_startup() }.unwrap();
        eval_long("(function () { for ($i = 0; $i < 10; $i++) {} return 7; })()")
    });

    assert_eq!(value, Some(7));
}

#[test]
fn eval_returns_an_uncaught_exception() {
    let (class, next) = with_php(|| {
        let class = try_catch_first(|| match eval("throw new LogicException('boom')") {
            Err(ScriptError::ExecuteError(Some(exception))) => exception.get_class_name().ok(),
            _ => None,
        })
        .ok()
        .flatten();
        (class, eval_long("1 + 2"))
    });

    assert_eq!(class.as_deref(), Some("LogicException"));
    assert_eq!(next, Some(3));
}

#[test]
fn eval_from_php_leaves_the_exception_to_the_php_caller() {
    let caught = with_php(|| {
        try_catch_first(|| {
            eval(
                "(function () {
                    try {
                        return eval_in_php('throw new LogicException(\\'from eval\\')')
                            ? 'swallowed'
                            : 'not reported';
                    } catch (LogicException $e) {
                        return $e->getMessage();
                    }
                })()",
            )
            .ok()
            .and_then(|zval| zval.string())
        })
        .ok()
        .flatten()
    });

    assert_eq!(caught.as_deref(), Some("from eval"));
}

#[test]
fn eval_from_php_leaves_exit_to_the_php_caller() {
    let status = with_php(|| {
        try_catch_first(|| {
            match eval("(function () { eval_in_php('exit(4)'); return 'continued'; })()") {
                Err(ScriptError::Exit(status)) => Some(status),
                _ => None,
            }
        })
        .ok()
        .flatten()
    });

    assert_eq!(status, Some(4));
}

#[test]
fn eval_reports_exit() {
    let (status, next) = with_php(|| {
        let status = try_catch_first(|| match eval("exit(3)") {
            Err(ScriptError::Exit(status)) => Some(status),
            _ => None,
        })
        .ok()
        .flatten();
        (status, eval_long("1 + 2"))
    });

    assert_eq!(status, Some(3));
    assert_eq!(next, Some(3));
}

#[cfg(not(php_zts))]
fn compiler_options() -> u32 {
    // SAFETY: NTS PHP keeps the compiler globals in one static, and only this
    // thread runs PHP under the test mutex.
    unsafe { ext_php_rs::ffi::compiler_globals.compiler_options }
}

#[cfg(not(php_zts))]
#[test]
fn eval_restores_the_compiler_options_after_a_compile_error() {
    let (before, after, bailout) = with_php(|| {
        let before = compiler_options();
        let bailout = try_catch_first(|| eval("new class { const A = 1; const A = 2; }"))
            .map_or(true, |result| result.is_err_and(|err| err.is_bailout()));
        (before, compiler_options(), bailout)
    });

    assert!(bailout);
    assert_ne!(before, 0);
    assert_eq!(after, before);
}

#[test]
fn eval_restores_no_extensions_after_a_fatal_error() {
    let (bailout, no_extensions) = with_php(|| {
        let bailout = try_catch_first(|| eval("trigger_error('fatal', E_USER_ERROR)"))
            .map_or(true, |result| result.is_err_and(|err| err.is_bailout()));
        (bailout, ExecutorGlobals::get().no_extensions)
    });

    assert!(bailout);
    assert!(!no_extensions);
}

#[test]
fn worker_cycle_runs_the_shutdown_functions_once() {
    let (after_first, after_second) = with_php(|| {
        eval_long("register_shutdown_function(function () { echo 'S'; }) ?? 1");
        cycle();
        let after_first = output();
        cycle();
        (after_first, output())
    });

    assert_eq!(after_first.matches('S').count(), 1);
    assert_eq!(after_second.matches('S').count(), 1);
}

#[test]
fn worker_shutdown_survives_a_failing_output_handler() {
    let (shutdown, startup, next) = with_php(|| {
        eval_long("ob_start(fn ($b) => undefined_fn()) ? 1 : 0");
        // SAFETY: a request runs on this thread and no value of it is used after.
        let shutdown = unsafe { worker_request_shutdown() };
        // SAFETY: PHP runs on this thread and the previous request stopped.
        let startup = unsafe { worker_request_startup() };
        (shutdown, startup, eval_long("1 + 2"))
    });

    assert!(shutdown.is_ok(), "{shutdown:?}");
    assert!(startup.is_ok(), "{startup:?}");
    assert_eq!(next, Some(3));
}

#[test]
fn worker_shutdown_survives_a_failing_header_callback() {
    let (shutdown, startup, next) = with_php_ini(c"output_buffering=0", || {
        eval_long("header_register_callback(fn () => undefined_fn()) ? 1 : 0");
        // SAFETY: a request runs on this thread and no value of it is used after.
        let shutdown = unsafe { worker_request_shutdown() };
        // SAFETY: PHP runs on this thread and the previous request stopped.
        let startup = unsafe { worker_request_startup() };
        (shutdown, startup, eval_long("1 + 2"))
    });

    assert!(shutdown.is_ok(), "{shutdown:?}");
    assert!(startup.is_ok(), "{startup:?}");
    assert_eq!(next, Some(3));
}

#[test]
fn worker_cycle_resets_the_connection_status() {
    let status = with_php(|| {
        ProcessGlobals::get_mut().connection_status = 1;
        cycle();
        eval_long("connection_status()")
    });

    assert_eq!(status, Some(0));
}

#[test]
fn worker_cycle_refreshes_server_for_compiled_code() {
    REQUEST_NUMBER.store(1, Ordering::SeqCst);
    let (first, second) = with_php(|| {
        let first = eval_long(
            "(function () { $GLOBALS['f'] = fn () => (int) $_SERVER['REQUEST_NUMBER']; return $GLOBALS['f'](); })()",
        );
        REQUEST_NUMBER.store(2, Ordering::SeqCst);
        cycle();
        (first, eval_long("$f()"))
    });

    assert_eq!(first, Some(1));
    assert_eq!(second, Some(2));
}

fn restart_with_a_failing_registration() -> (Result<(), WorkerError>, Option<i64>) {
    // SAFETY: a request runs on this thread and no value of it is used after.
    unsafe { worker_request_shutdown() }.expect("worker shutdown failed");
    FAIL_REGISTRATION.store(true, Ordering::SeqCst);
    // SAFETY: PHP runs on this thread and the previous request stopped.
    let failed = unsafe { worker_request_startup() };
    FAIL_REGISTRATION.store(false, Ordering::SeqCst);
    // SAFETY: PHP runs on this thread and the failed startup stopped its
    // request.
    unsafe { worker_request_startup() }.expect("worker startup failed");
    let next = eval_long("register_shutdown_function(function () { echo 'S'; }) ?? 1");
    (failed, next)
}

#[test]
fn a_bailout_while_the_worker_request_starts_leaves_the_next_request_working() {
    let ((failed, next), output) = run_php(None, restart_with_a_failing_registration, output);

    assert!(
        matches!(failed, Err(WorkerError::StartupFailed)),
        "{failed:?}"
    );
    assert_eq!(next, Some(1));
    assert_eq!(output, "S");
}

#[test]
fn a_bailout_while_the_worker_request_restarts_leaves_the_next_request_working() {
    let ((failed, next), output) = run_php(
        Some(c"auto_globals_jit=0"),
        || {
            // SAFETY: `try_catch_first` runs the closure inside a `zend_try`,
            // and the closure owns no value with a destructor.
            let _ = try_catch_first(|| unsafe { bailout() });
            restart_with_a_failing_registration()
        },
        output,
    );

    assert!(
        matches!(failed, Err(WorkerError::StartupFailed)),
        "{failed:?}"
    );
    assert_eq!(next, Some(1));
    assert_eq!(output, "S");
}

#[test]
fn run_script_reports_a_missing_file_as_a_bailout() {
    let bailout = with_php(|| {
        try_catch_first(|| run_script("tests/missing-script.php"))
            .map_or(true, |result| result.is_err_and(|err| err.is_bailout()))
    });

    assert!(bailout);
}

#[cfg(unix)]
#[test]
fn run_script_accepts_a_non_utf8_path() {
    use std::os::unix::ffi::OsStrExt;
    let dir = std::env::temp_dir().join(format!("ext-php-rs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(std::ffi::OsStr::from_bytes(b"script-\xff.php"));
    std::fs::write(&path, "<?php $ran = 5;").unwrap();

    let ran = with_php(|| {
        let ok = try_catch_first(|| run_script(&path).is_ok()).unwrap_or(false);
        ok.then(|| eval_long("$ran")).flatten()
    });
    std::fs::remove_dir_all(&dir).unwrap();

    assert_eq!(ran, Some(5));
}

#[test]
fn cleanup_clears_the_global_sapi_name() {
    let ((), name) = run_php(
        None,
        || (),
        // SAFETY: PHP is stopped and the mutex is held, so nothing writes the
        // global `sapi_module` during the read.
        || unsafe { ext_php_rs::ffi::sapi_module.name },
    );

    assert!(name.is_null());
}

#[test]
fn worker_request_starts_the_output_buffer() {
    let levels = with_php_ini(c"output_buffering=4096", || {
        let first = eval_long("ob_get_level()");
        cycle();
        (first, eval_long("ob_get_level()"))
    });

    assert_eq!(levels, (Some(1), Some(1)));
}

#[test]
fn worker_request_starts_the_output_handler() {
    let output = with_php_ini(c"output_handler=upper_output\noutput_buffering=0", || {
        cycle();
        clear_output();
        eval_long("print 'b'");
        cycle();
        output()
    });

    assert_eq!(output, "B");
}

#[test]
fn worker_request_sets_implicit_flush() {
    let flushes = with_php_ini(c"implicit_flush=1\noutput_buffering=0", || {
        cycle();
        FLUSHES.store(0, Ordering::SeqCst);
        eval_long("print 'b'");
        FLUSHES.load(Ordering::SeqCst)
    });

    assert!(flushes > 0);
}

#[test]
fn worker_request_sends_the_php_version_header() {
    let headers = with_php_ini(c"expose_php=1\noutput_buffering=0", || {
        cycle();
        HEADERS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        eval_long("print 'b'");
        headers()
    });

    assert!(
        headers.iter().any(|h| h.starts_with("X-Powered-By: PHP/")),
        "{headers:?}"
    );
}
