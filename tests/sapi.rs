//! Sapi Tests
#![cfg_attr(windows, feature(abi_vectorcall))]
#![cfg(feature = "embed")]
#![allow(
    missing_docs,
    clippy::needless_pass_by_value,
    clippy::must_use_candidate
)]
extern crate ext_php_rs;

use ext_php_rs::builders::SapiBuilder;
use ext_php_rs::embed::Embed;
use ext_php_rs::ffi::{
    ZEND_RESULT_CODE_SUCCESS, php_module_shutdown, php_module_startup, php_request_shutdown,
    php_request_startup, sapi_shutdown, sapi_startup,
};
use ext_php_rs::php_eval;
use ext_php_rs::prelude::*;
use ext_php_rs::sapi::{
    RequestInfo, Sapi, SapiHeader, SapiHeaders, SendHeadersResult, ServerContext,
    ServerVarRegistrar, cleanup_sapi_allocations, ext_php_rs_sapi_shutdown,
    ext_php_rs_sapi_startup, worker_request_shutdown, worker_request_startup,
};
use ext_php_rs::types::ZendStr;
#[cfg(php_zts)]
use ext_php_rs::zend::try_catch;
use ext_php_rs::zend::try_catch_first;
#[cfg(feature = "observer")]
use ext_php_rs::{
    types::Zval,
    zend::{ExecuteData, FcallInfo, FcallObserver},
};
use std::ffi::c_char;
use std::sync::{Mutex, PoisonError};

#[cfg(php_zts)]
use ext_php_rs::sapi::{
    PhpThreadGuard, ext_php_rs_sapi_per_thread_init, ext_php_rs_sapi_per_thread_shutdown,
};
#[cfg(php_zts)]
use std::sync::Arc;
#[cfg(php_zts)]
use std::thread;

static mut LAST_OUTPUT: String = String::new();

// Global mutex to ensure SAPI tests don't run concurrently. PHP does not allow
// multiple SAPIs to exist at the same time. This prevents the tests from
// overwriting each other's state.
static SAPI_TEST_MUTEX: Mutex<()> = Mutex::new(());

extern "C" fn output_tester(str: *const c_char, str_length: usize) -> usize {
    if str.is_null() || str_length == 0 {
        return 0;
    }
    // SAFETY: `from_raw_parts` needs `str` non-null, valid for reads of
    // `str_length` initialized bytes of one allocation, and not mutated while
    // `char` lives. `str` is non-null by the check above. The SAPI `ub_write`
    // contract gives the rest: `str` points to `str_length` bytes of an output
    // buffer that PHP does not touch during the call.
    // https://github.com/php/php-src/blob/bd642b07292/main/output.c#L228-L233
    // https://github.com/php/php-src/blob/bd642b07292/main/output.c#L1124-L1131
    // `u8` has alignment 1, and one allocation is at most `isize::MAX` bytes.
    let char = unsafe { std::slice::from_raw_parts(str.cast::<u8>(), str_length) };
    let string = String::from_utf8_lossy(char);

    println!("{string}");

    unsafe {
        LAST_OUTPUT = string.to_string();
    };

    str_length
}

#[test]
fn output_tester_ignores_a_null_buffer() {
    assert_eq!(output_tester(std::ptr::null(), 0), 0);
}

#[test]
fn test_sapi() {
    let _guard = SAPI_TEST_MUTEX
        .lock()
        .unwrap_or_else(PoisonError::into_inner);

    let mut builder = SapiBuilder::new("test", "Test");
    builder = builder.ub_write_function(output_tester);

    let mut sapi = builder.build().unwrap();
    let sapi = &raw mut sapi;
    let module = get_module();

    unsafe {
        ext_php_rs_sapi_startup();
    }

    unsafe {
        sapi_startup(sapi);
    }

    unsafe {
        php_module_startup(sapi, module);
    }

    let result = unsafe { php_request_startup() };

    assert_eq!(result, ZEND_RESULT_CODE_SUCCESS);

    let result = try_catch_first(|| {
        let greeting = Embed::eval("$foo = hello_world('foo');")
            .ok()
            .and_then(|zval| zval.string());
        let dumped = Embed::eval("var_dump($foo);").is_ok();
        (greeting, dumped)
    });

    unsafe {
        php_request_shutdown(std::ptr::null_mut());
    }

    unsafe {
        php_module_shutdown();
    }

    unsafe {
        sapi_shutdown();
    }

    unsafe {
        ext_php_rs_sapi_shutdown();
        cleanup_sapi_allocations(sapi);
    }

    assert_eq!(result.ok(), Some((Some("Hello, foo!".to_string()), true)));
}

#[test]
fn test_default_sapi_error_formats_arguments() {
    let _guard = SAPI_TEST_MUTEX
        .lock()
        .unwrap_or_else(PoisonError::into_inner);

    let mut sapi = SapiBuilder::new("test", "Test")
        .ub_write_function(output_tester)
        .php_ini_ignore(1)
        .build()
        .unwrap();
    let sapi = &raw mut sapi;
    let module = get_module();

    unsafe {
        ext_php_rs_sapi_startup();
    }
    unsafe {
        sapi_startup(sapi);
    }
    unsafe {
        php_module_startup(sapi, module);
    }

    let result = unsafe { php_request_startup() };
    assert_eq!(result, ZEND_RESULT_CODE_SUCCESS);

    let _ = try_catch_first(|| Embed::eval("(function () { echo 'x'; header('X-Late: 1'); })()"));
    let output = unsafe { (&raw const LAST_OUTPUT).as_ref() }
        .cloned()
        .unwrap_or_default();

    unsafe {
        php_request_shutdown(std::ptr::null_mut());
    }
    unsafe {
        php_module_shutdown();
    }
    unsafe {
        sapi_shutdown();
    }
    unsafe {
        ext_php_rs_sapi_shutdown();
        cleanup_sapi_allocations(sapi);
    }

    assert!(
        output.contains("headers already sent by (output started at run:1)"),
        "unexpected output: {output}"
    );
}

/// Gives you a nice greeting!
///
/// @param string $name Your name.
///
/// @return string Nice greeting!
#[php_function]
pub fn hello_world(name: String) -> String {
    format!("Hello, {name}!")
}

#[cfg(feature = "observer")]
struct ObserveAll;

#[cfg(feature = "observer")]
impl FcallObserver for ObserveAll {
    fn should_observe(&self, _: &FcallInfo) -> bool {
        true
    }

    fn begin(&self, _: &ExecuteData) {}

    fn end(&self, _: &ExecuteData, _: Option<&Zval>) {}
}

#[php_module]
pub fn module(module: ModuleBuilder) -> ModuleBuilder {
    let module = module.function(wrap_function!(hello_world));
    #[cfg(feature = "observer")]
    let module = module.fcall_observer(|| ObserveAll);
    module
}

#[test]
#[cfg(php_zts)]
fn test_sapi_multithread() {
    let _guard = SAPI_TEST_MUTEX
        .lock()
        .unwrap_or_else(PoisonError::into_inner);

    let mut builder = SapiBuilder::new("test-mt", "Test Multi-threaded");
    builder = builder.ub_write_function(output_tester);

    let mut sapi = builder.build().unwrap();
    let sapi = &raw mut sapi;
    let module = get_module();

    unsafe {
        ext_php_rs_sapi_startup();
    }

    unsafe {
        sapi_startup(sapi);
    }

    unsafe {
        php_module_startup(sapi, module);
    }

    let results = Arc::new(Mutex::new(Vec::new()));
    let mut handles = vec![];

    for i in 0..4 {
        let results = Arc::clone(&results);

        let handle = thread::spawn(move || {
            unsafe {
                ext_php_rs_sapi_per_thread_init();
            }

            let result = unsafe { php_request_startup() };
            assert_eq!(result, ZEND_RESULT_CODE_SUCCESS);

            let output = try_catch_first(|| {
                Embed::eval(&format!("hello_world('thread-{i}');"))
                    .ok()
                    .and_then(|zval| zval.string())
            });

            unsafe {
                php_request_shutdown(std::ptr::null_mut());
            }

            unsafe {
                ext_php_rs_sapi_per_thread_shutdown();
            }

            results.lock().unwrap().push((i, output.ok().flatten()));
        });

        handles.push(handle);
    }

    for handle in handles {
        handle.join().expect("Thread panicked");
    }

    unsafe {
        php_module_shutdown();
    }

    unsafe {
        sapi_shutdown();
    }

    unsafe {
        ext_php_rs_sapi_shutdown();
        cleanup_sapi_allocations(sapi);
    }

    let mut results = results.lock().unwrap().clone();
    results.sort();
    let expected: Vec<_> = (0..4)
        .map(|i| (i, Some(format!("Hello, thread-{i}!"))))
        .collect();
    assert_eq!(results, expected);
}

extern "C" fn register_vars(vars: *mut ext_php_rs::types::Zval) {
    let mut registrar = unsafe { ServerVarRegistrar::from_raw(vars) };
    registrar.register("SERVER_SOFTWARE", "registrar-test/1.0");
    registrar.register("REQUEST_METHOD", "POST");
}

// --- Test context and SAPI trait implementations ---

struct TestContext {
    output: Vec<u8>,
    headers: Vec<(String, String)>,
    response_code: i32,
}

#[cfg(php_zts)]
impl TestContext {
    fn new() -> Self {
        Self {
            output: Vec::new(),
            headers: Vec::new(),
            response_code: 0,
        }
    }
}

impl ServerContext for TestContext {
    fn init_request_info(&self, info: &mut RequestInfo) {
        info.request_method = Some("GET".to_string());
        info.request_uri = Some("/test".to_string());
    }

    fn read_post(&mut self, _buf: &mut [u8]) -> usize {
        0
    }

    fn read_cookies(&self) -> Option<&str> {
        None
    }
}

struct TestSapi;

impl Sapi for TestSapi {
    type Context = TestContext;

    fn name() -> &'static str {
        "test-sapi-trait"
    }

    fn pretty_name() -> &'static str {
        "Test SAPI Trait"
    }

    fn ub_write(ctx: &mut TestContext, buf: &[u8]) -> usize {
        ctx.output.extend_from_slice(buf);
        buf.len()
    }

    fn log_message(msg: &str, _syslog_type: i32) {
        eprintln!("[test-sapi] {msg}");
    }

    fn send_headers(ctx: &mut TestContext, headers: &SapiHeaders) -> SendHeadersResult {
        ctx.response_code = headers.http_response_code();
        SendHeadersResult::DoSend
    }

    fn send_header(ctx: &mut TestContext, header: &SapiHeader) {
        if let Some((name, value)) = header.as_name_value() {
            ctx.headers.push((name.to_string(), value.to_string()));
        }
    }

    fn register_server_variables(_ctx: &mut TestContext, registrar: &mut ServerVarRegistrar) {
        registrar.register("SERVER_SOFTWARE", "test-sapi/1.0");
    }
}

#[test]
#[cfg(php_zts)]
fn test_php_thread_guard_drop() {
    let _guard = SAPI_TEST_MUTEX
        .lock()
        .unwrap_or_else(PoisonError::into_inner);

    let mut builder = SapiBuilder::new("test-guard", "Test Guard");
    builder = builder.ub_write_function(output_tester);
    let mut sapi = builder.build().unwrap();
    let sapi = &raw mut sapi;
    let module = get_module();

    unsafe {
        ext_php_rs_sapi_startup();
    }
    unsafe {
        sapi_startup(sapi);
    }
    unsafe {
        php_module_startup(sapi, module);
    }

    let handle = thread::spawn(|| {
        // SAFETY: `php_module_startup` returned before the spawn, and the
        // thread ends before `php_module_shutdown`.
        let _thread_guard = unsafe { PhpThreadGuard::new() };

        let result = unsafe { php_request_startup() };
        assert_eq!(result, ZEND_RESULT_CODE_SUCCESS);

        let value = try_catch_first(|| Embed::eval("'guard_ok';").ok().and_then(|z| z.string()));

        unsafe {
            php_request_shutdown(std::ptr::null_mut());
        }

        value.ok().flatten()
    });

    let value = handle.join().expect("Thread panicked");

    unsafe {
        php_module_shutdown();
    }
    unsafe {
        sapi_shutdown();
    }
    unsafe {
        ext_php_rs_sapi_shutdown();
        cleanup_sapi_allocations(sapi);
    }

    assert_eq!(value.as_deref(), Some("guard_ok"));
}

#[test]
fn test_server_var_registrar() {
    let _guard = SAPI_TEST_MUTEX
        .lock()
        .unwrap_or_else(PoisonError::into_inner);

    let builder = SapiBuilder::new("test-registrar", "Test Registrar")
        .ub_write_function(output_tester)
        .register_server_variables_function(register_vars);

    let mut sapi = builder.build().unwrap();
    let sapi = &raw mut sapi;
    let module = get_module();

    unsafe {
        ext_php_rs_sapi_startup();
    }
    unsafe {
        sapi_startup(sapi);
    }
    unsafe {
        php_module_startup(sapi, module);
    }

    let result = unsafe { php_request_startup() };
    assert_eq!(result, ZEND_RESULT_CODE_SUCCESS);

    let vars = try_catch_first(|| {
        ["SERVER_SOFTWARE", "REQUEST_METHOD"].map(|name| {
            Embed::eval(&format!("$_SERVER['{name}'];"))
                .ok()
                .and_then(|z| z.string())
        })
    });

    unsafe {
        php_request_shutdown(std::ptr::null_mut());
    }
    unsafe {
        php_module_shutdown();
    }
    unsafe {
        sapi_shutdown();
    }
    unsafe {
        ext_php_rs_sapi_shutdown();
        cleanup_sapi_allocations(sapi);
    }

    assert_eq!(
        vars.ok(),
        Some([
            Some("registrar-test/1.0".to_string()),
            Some("POST".to_string())
        ])
    );
}

#[test]
fn test_sapi_trait_lifecycle() {
    let _guard = SAPI_TEST_MUTEX
        .lock()
        .unwrap_or_else(PoisonError::into_inner);

    let mut sapi = TestSapi::build_module().unwrap();
    let sapi = &raw mut sapi;
    let module = get_module();

    unsafe {
        ext_php_rs_sapi_startup();
    }
    unsafe {
        sapi_startup(sapi);
    }
    unsafe {
        php_module_startup(sapi, module);
    }

    let result = unsafe { php_request_startup() };
    assert_eq!(result, ZEND_RESULT_CODE_SUCCESS);

    let greeting = try_catch_first(|| {
        Embed::eval("hello_world('trait');")
            .ok()
            .and_then(|z| z.string())
    });

    unsafe {
        php_request_shutdown(std::ptr::null_mut());
    }
    unsafe {
        php_module_shutdown();
    }
    unsafe {
        sapi_shutdown();
    }
    unsafe {
        ext_php_rs_sapi_shutdown();
        cleanup_sapi_allocations(sapi);
    }

    assert_eq!(greeting.ok().flatten().as_deref(), Some("Hello, trait!"));
}

#[test]
fn test_worker_request_cycle() {
    let _guard = SAPI_TEST_MUTEX
        .lock()
        .unwrap_or_else(PoisonError::into_inner);

    let mut builder = SapiBuilder::new("test-worker", "Test Worker");
    builder = builder.ub_write_function(output_tester);
    let mut sapi = builder.build().unwrap();
    let sapi = &raw mut sapi;
    let module = get_module();

    unsafe {
        ext_php_rs_sapi_startup();
    }
    unsafe {
        sapi_startup(sapi);
    }
    unsafe {
        php_module_startup(sapi, module);
    }

    let result = unsafe { php_request_startup() };
    assert_eq!(result, ZEND_RESULT_CODE_SUCCESS);

    let assigned = try_catch_first(|| Embed::eval("$x = 42;").ok().and_then(|z| z.long()));

    // SAFETY: a request runs on this thread and no value of it is used after.
    unsafe { worker_request_shutdown() }.expect("worker shutdown failed");
    // SAFETY: PHP runs on this thread and the previous request stopped.
    unsafe { worker_request_startup() }.expect("worker startup failed");

    let after_cycle = try_catch_first(|| {
        Embed::eval("isset($x) ? 'exists' : 'gone';")
            .ok()
            .and_then(|z| z.string())
    });

    unsafe {
        php_request_shutdown(std::ptr::null_mut());
    }
    unsafe {
        php_module_shutdown();
    }
    unsafe {
        sapi_shutdown();
    }
    unsafe {
        ext_php_rs_sapi_shutdown();
        cleanup_sapi_allocations(sapi);
    }

    assert_eq!(assigned.ok().flatten(), Some(42));
    assert_eq!(after_cycle.ok().flatten().as_deref(), Some("exists"));
}

#[test]
fn test_worker_request_cycle_does_not_leak() {
    let _guard = SAPI_TEST_MUTEX
        .lock()
        .unwrap_or_else(PoisonError::into_inner);

    let mut sapi = SapiBuilder::new("test-worker", "Test Worker")
        .ub_write_function(output_tester)
        .build()
        .unwrap();
    let sapi = &raw mut sapi;
    let module = get_module();

    unsafe {
        ext_php_rs_sapi_startup();
        sapi_startup(sapi);
        php_module_startup(sapi, module);
    }
    assert_eq!(unsafe { php_request_startup() }, ZEND_RESULT_CODE_SUCCESS);

    let cycle = || {
        // SAFETY: a request runs on this thread and no value of it is used after.
        unsafe { worker_request_shutdown() }.expect("worker shutdown failed");
        // SAFETY: PHP runs on this thread and the previous request stopped.
        unsafe { worker_request_startup() }.expect("worker startup failed");
    };
    let memory_usage = || {
        try_catch_first(|| {
            Embed::eval("memory_get_usage()")
                .ok()
                .and_then(|z| z.long())
        })
        .ok()
        .flatten()
    };

    cycle();
    let before = memory_usage();
    for _ in 0..100 {
        cycle();
    }
    let after = memory_usage();

    unsafe {
        php_request_shutdown(std::ptr::null_mut());
        php_module_shutdown();
        sapi_shutdown();
        ext_php_rs_sapi_shutdown();
        cleanup_sapi_allocations(sapi);
    }

    assert!(before.is_some());
    assert_eq!(before, after);
}

const WORKER_HEALTH_CHECK: &str = "(function () {
    $cycle = new stdClass();
    $cycle->self = $cycle;
    unset($cycle);
    $GLOBALS['destructed'] = false;
    $object = new class {
        public function __destruct() { $GLOBALS['destructed'] = true; }
    };
    unset($object);
    return (gc_collect_cycles() > 0 ? 'gc' : 'no gc')
        . ', ' . ($GLOBALS['destructed'] ? 'destructor' : 'no destructor');
})()";

#[test]
fn test_worker_recovers_after_failed_request() {
    let _guard = SAPI_TEST_MUTEX
        .lock()
        .unwrap_or_else(PoisonError::into_inner);

    let mut sapi = SapiBuilder::new("test-worker", "Test Worker")
        .ub_write_function(output_tester)
        .build()
        .unwrap();
    let sapi = &raw mut sapi;
    let module = get_module();

    unsafe {
        ext_php_rs_sapi_startup();
        sapi_startup(sapi);
        php_module_startup(sapi, module);
    }
    assert_eq!(unsafe { php_request_startup() }, ZEND_RESULT_CODE_SUCCESS);

    let failing_requests: [(&str, fn()); 6] = [
        ("exit", || {
            let _ = Embed::eval("(function () { exit(0); })()");
        }),
        ("uncaught exception", || {
            let _ = Embed::eval("(function () { throw new RuntimeException('boom'); })()");
        }),
        ("memory limit in PHP", || {
            let _ = Embed::eval(
                "(function () { ini_set('memory_limit', '32M'); return str_repeat('x', 40 * 1024 * 1024); })()",
            );
        }),
        ("memory limit in Rust", || {
            let _ = Embed::eval("ini_set('memory_limit', '32M')");
            drop(ZendStr::new(vec![b'x'; 40 * 1024 * 1024], false));
        }),
        ("fatal error", || {
            let _ = Embed::eval("(function () { trigger_error('boom', E_USER_ERROR); })()");
        }),
        ("fatal error in php_eval", || {
            let _ = php_eval::execute(
                "<?php (function () { trigger_error('boom', E_USER_ERROR); })();",
            );
        }),
    ];
    let mut health = Vec::new();
    for (script, request) in failing_requests {
        let _ = try_catch_first(request);
        // SAFETY: a request runs on this thread and no value of it is used after.
        unsafe { worker_request_shutdown() }.expect("worker shutdown failed");
        // SAFETY: PHP runs on this thread and the previous request stopped.
        unsafe { worker_request_startup() }.expect("worker startup failed");
        let report = try_catch_first(|| {
            Embed::eval(WORKER_HEALTH_CHECK)
                .ok()
                .and_then(|z| z.string())
        });
        health.push((script, report.ok().flatten()));
    }

    unsafe {
        php_request_shutdown(std::ptr::null_mut());
        php_module_shutdown();
        sapi_shutdown();
        ext_php_rs_sapi_shutdown();
        cleanup_sapi_allocations(sapi);
    }

    assert!(
        health
            .iter()
            .all(|(_, report)| report.as_deref() == Some("gc, destructor")),
        "{health:#?}"
    );
}

#[test]
#[cfg(php_zts)]
fn test_full_sapi_worker_flow() {
    let _guard = SAPI_TEST_MUTEX
        .lock()
        .unwrap_or_else(PoisonError::into_inner);

    let mut sapi = TestSapi::build_module().unwrap();
    let sapi = &raw mut sapi;
    let module = get_module();

    unsafe {
        ext_php_rs_sapi_startup();
    }
    unsafe {
        sapi_startup(sapi);
    }
    unsafe {
        php_module_startup(sapi, module);
    }

    let handle = thread::spawn(move || {
        // SAFETY: `php_module_startup` returned before the spawn, and the
        // thread ends before `php_module_shutdown`.
        let _thread_guard = unsafe { PhpThreadGuard::new() };

        let mut ctx = TestContext::new();

        let greet = |name: &str| {
            try_catch(|| {
                Embed::eval(&format!("hello_world('{name}');"))
                    .ok()
                    .and_then(|z| z.string())
            })
            .ok()
            .flatten()
        };

        // SAFETY: the module of `TestSapi` runs between `php_module_startup`
        // and `php_module_shutdown`, the thread guard gives this thread PHP
        // state, no request runs here yet, and the closure shuts its request
        // down. The worker calls run inside that request, outside any PHP
        // frame, in the order shutdown then startup, and no value of the
        // first request is used after the shutdown.
        unsafe {
            TestSapi::run_request(&mut ctx, || {
                let started = php_request_startup() == ZEND_RESULT_CODE_SUCCESS;
                let first = greet("req1");

                worker_request_shutdown().expect("worker shutdown failed");
                worker_request_startup().expect("worker startup failed");

                let second = greet("req2");
                php_request_shutdown(std::ptr::null_mut());
                (started, first, second)
            })
        }
    });

    let greetings = handle.join().expect("Thread panicked");

    unsafe {
        php_module_shutdown();
    }
    unsafe {
        sapi_shutdown();
    }
    unsafe {
        ext_php_rs_sapi_shutdown();
        cleanup_sapi_allocations(sapi);
    }

    assert_eq!(
        greetings,
        (
            true,
            Some("Hello, req1!".to_string()),
            Some("Hello, req2!".to_string())
        )
    );
}

#[test]
#[cfg(php_zts)]
fn test_sapi_trait_captures_headers() {
    let _guard = SAPI_TEST_MUTEX
        .lock()
        .unwrap_or_else(PoisonError::into_inner);

    let mut sapi = TestSapi::build_module().unwrap();
    let sapi = &raw mut sapi;
    let module = get_module();

    unsafe {
        ext_php_rs_sapi_startup();
    }
    unsafe {
        sapi_startup(sapi);
    }
    unsafe {
        php_module_startup(sapi, module);
    }

    let handle = thread::spawn(move || {
        // SAFETY: `php_module_startup` returned before the spawn, and the
        // thread ends before `php_module_shutdown`.
        let _thread_guard = unsafe { PhpThreadGuard::new() };

        let mut ctx = TestContext::new();

        // SAFETY: the module of `TestSapi` runs between `php_module_startup`
        // and `php_module_shutdown`, the thread guard gives this thread PHP
        // state, no request runs here yet, and the closure shuts its request
        // down.
        let started = unsafe {
            TestSapi::run_request(&mut ctx, || {
                let started = php_request_startup() == ZEND_RESULT_CODE_SUCCESS;
                let _ = try_catch(|| {
                    Embed::eval("(function () { header('X-Test: ferron'); echo 'x'; })()")
                });
                php_request_shutdown(std::ptr::null_mut());
                started
            })
        };

        (started, ctx.headers, ctx.output)
    });

    let (started, headers, output) = handle.join().expect("Thread panicked");

    assert!(started);
    assert_eq!(output, b"x");
    assert!(
        headers.iter().any(|(n, v)| n == "X-Test" && v == "ferron"),
        "Expected X-Test: ferron header, got: {headers:?}"
    );

    unsafe {
        php_module_shutdown();
    }
    unsafe {
        sapi_shutdown();
    }
    unsafe {
        ext_php_rs_sapi_shutdown();
        cleanup_sapi_allocations(sapi);
    }
}
