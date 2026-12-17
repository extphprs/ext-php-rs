//! Drives every callback of a [`Sapi`] through PHP requests.
#![cfg_attr(windows, feature(abi_vectorcall))]
#![cfg(feature = "embed")]
#![allow(missing_docs)]
extern crate ext_php_rs;

use ext_php_rs::embed::Embed;
use ext_php_rs::error::{Error, Result};
use ext_php_rs::ffi::{
    ZEND_RESULT_CODE_SUCCESS, php_default_input_filter, php_module_shutdown, php_module_startup,
    php_request_shutdown, php_request_startup, sapi_module, sapi_shutdown, sapi_startup,
};
use ext_php_rs::prelude::*;
use ext_php_rs::sapi::{
    RequestInfo, Sapi, SapiHeader, SapiHeaders, SendHeadersResult, ServerContext,
    ServerVarRegistrar, cleanup_sapi_allocations, ext_php_rs_sapi_shutdown,
    ext_php_rs_sapi_startup,
};
use ext_php_rs::zend::{SapiGlobals, bailout, try_catch};
use std::ffi::{CStr, c_char, c_int, c_uint};
use std::panic::AssertUnwindSafe;
use std::sync::{Mutex, PoisonError};

static SAPI_TEST_MUTEX: Mutex<()> = Mutex::new(());

#[derive(Default)]
struct Ctx {
    method: Option<&'static str>,
    query: Option<&'static str>,
    content_type: Option<&'static str>,
    proto_num: u16,
    auth: Option<(&'static str, &'static str)>,
    post: &'static [u8],
    post_read: usize,
    cookies: Option<&'static str>,
    nested_php: Option<&'static str>,
    bail_out: bool,
    output: Vec<u8>,
    headers: Vec<String>,
    end_headers: usize,
    response_code: i32,
    status_line: Option<String>,
    registered: Vec<Result<()>>,
}

impl ServerContext for Ctx {
    fn init_request_info(&self, info: &mut RequestInfo) {
        info.request_method = self.method.map(str::to_owned);
        info.query_string = self.query.map(str::to_owned);
        info.content_type = self.content_type.map(str::to_owned);
        info.content_length = i64::try_from(self.post.len()).unwrap();
        info.proto_num = self.proto_num;
        info.auth_user = self.auth.map(|(user, _)| user.to_owned());
        info.auth_password = self.auth.map(|(_, password)| password.to_owned());
    }

    fn read_post(&mut self, buf: &mut [u8]) -> usize {
        let rest = &self.post[self.post_read..];
        let len = rest.len().min(buf.len());
        buf[..len].copy_from_slice(&rest[..len]);
        self.post_read += len;
        len
    }

    fn read_cookies(&self) -> Option<&str> {
        self.cookies
    }
}

struct RecordingSapi;

impl Sapi for RecordingSapi {
    type Context = Ctx;

    fn name() -> &'static str {
        "recording"
    }

    fn pretty_name() -> &'static str {
        "Recording"
    }

    fn ub_write(ctx: &mut Ctx, buf: &[u8]) -> usize {
        assert_ne!(buf, b"panic", "ub_write panics on request");
        if let Some(code) = ctx.nested_php.take() {
            let _ = Embed::eval(code);
        }
        ctx.output.extend_from_slice(buf);
        buf.len()
    }

    fn log_message(message: &str, _syslog_type: i32) {
        if message == "bailout" {
            // SAFETY: `error_log($message, 4)` calls this callback inside the
            // `zend_try` of the script, and this frame owns no value with a
            // destructor.
            unsafe { bailout() };
        }
    }

    fn send_headers(ctx: &mut Ctx, headers: &SapiHeaders) -> SendHeadersResult {
        ctx.response_code = headers.http_response_code();
        ctx.status_line = headers.http_status_line().map(str::to_owned);
        SendHeadersResult::DoSend
    }

    fn send_header(ctx: &mut Ctx, header: &SapiHeader) {
        ctx.headers
            .push(header.as_str().unwrap_or_default().to_owned());
    }

    fn end_headers(ctx: &mut Ctx) {
        ctx.end_headers += 1;
    }

    fn register_server_variables(ctx: &mut Ctx, registrar: &mut ServerVarRegistrar) {
        ctx.registered
            .push(registrar.register("SERVER_SOFTWARE", "recording/1.0"));
        ctx.registered.push(registrar.register("BAD\0NAME", "x"));
        ctx.registered.push(registrar.register("REJECTED", "x"));
        if ctx.bail_out {
            // SAFETY: PHP calls this callback while it registers `$_SERVER`,
            // inside the `zend_try` of the script, and this frame owns no
            // value with a destructor.
            unsafe { bailout() };
        }
    }
}

#[php_module]
pub fn module(module: ModuleBuilder) -> ModuleBuilder {
    module
}

unsafe extern "C" fn reject_filter(
    _arg: c_int,
    var: *const c_char,
    _val: *mut *mut c_char,
    val_len: usize,
    new_val_len: *mut usize,
) -> c_uint {
    if !new_val_len.is_null() {
        // SAFETY: PHP passes null or a writable `size_t` for the new length.
        unsafe { new_val_len.write(val_len) };
    }
    // SAFETY: PHP passes the variable name as a NUL-terminated string.
    c_uint::from(unsafe { CStr::from_ptr(var) } != c"REJECTED")
}

fn with_php<R>(f: impl FnOnce() -> R) -> R {
    with_php_module(None, || {}, f)
}

fn with_php_module<R>(
    ini: Option<&'static CStr>,
    configure: impl FnOnce(),
    f: impl FnOnce() -> R,
) -> R {
    let _guard = SAPI_TEST_MUTEX
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let mut sapi = RecordingSapi::build_module().unwrap();
    let sapi = &raw mut sapi;
    // SAFETY: `sapi` is a module from `SapiBuilder` that lives until the
    // cleanup below, and the mutex keeps every other SAPI test off PHP.
    unsafe {
        (*sapi).php_ini_ignore = 1;
        ext_php_rs_sapi_startup();
        sapi_startup(sapi);
        if let Some(ini) = ini {
            (*sapi).ini_entries = ini.as_ptr().cast_mut();
        }
        php_module_startup(sapi, get_module());
    }
    configure();
    let result = f();
    // SAFETY: the startup above succeeded on this thread and no request runs.
    unsafe {
        php_module_shutdown();
        sapi_shutdown();
        ext_php_rs_sapi_shutdown();
        cleanup_sapi_allocations(sapi);
    }
    result
}

fn plain_request<R>(f: impl FnOnce() -> R) -> Option<R> {
    // SAFETY: `with_php` started PHP on this thread and no request runs.
    let started = unsafe { php_request_startup() } == ZEND_RESULT_CODE_SUCCESS;
    let result = started
        .then(|| {
            try_catch(AssertUnwindSafe(|| {
                Embed::eval("(function () { while (ob_get_level()) { ob_end_flush(); } })()")
                    .expect("output buffers are flushed");
                f()
            }))
            .ok()
        })
        .flatten();
    // SAFETY: `php_request_startup` ran above on this thread. A failed
    // startup needs the shutdown too: it frees what the startup allocated.
    unsafe { php_request_shutdown(std::ptr::null_mut()) };
    result
}

fn request<R>(ctx: &mut Ctx, f: impl FnOnce() -> R) -> Option<R> {
    // SAFETY: `with_php` runs the module of `RecordingSapi` on this thread,
    // no request runs, and `plain_request` shuts its request down.
    unsafe { RecordingSapi::run_request(ctx, || plain_request(f)) }
}

fn eval_string(code: &str) -> Option<String> {
    Embed::eval(code).ok().and_then(|zval| zval.string())
}

#[test]
fn headers_reach_the_context_with_the_status_line_first() {
    let mut ctx = Ctx::default();

    with_php(|| {
        request(&mut ctx, || {
            Embed::eval(
                "(function () { header('HTTP/1.1 404 Not Found'); header('X-A: b'); echo 'body'; })()",
            )
            .is_ok()
        })
    });

    assert_eq!(ctx.output, b"body");
    assert_eq!(ctx.response_code, 404);
    assert_eq!(ctx.status_line.as_deref(), Some("HTTP/1.1 404 Not Found"));
    assert_eq!(
        ctx.headers.first().map(String::as_str),
        Some("HTTP/1.1 404 Not Found")
    );
    assert!(
        ctx.headers.iter().any(|header| header == "X-A: b"),
        "{:?}",
        ctx.headers
    );
    assert_eq!(ctx.end_headers, 1);
}

#[test]
fn registered_server_variables_go_through_the_input_filter() {
    let mut ctx = Ctx::default();

    let seen = with_php_module(
        None,
        || {
            // SAFETY: the module started on this thread, no request runs, the
            // mutex keeps other threads away from PHP, and no Rust reference
            // to `sapi_module` is alive. Only the filter of PHP is replaced,
            // not the one of ext/filter.
            unsafe {
                let module = &raw mut sapi_module;
                if (*module).input_filter.is_some_and(|filter| {
                    std::ptr::fn_addr_eq(
                        filter,
                        php_default_input_filter as unsafe extern "C" fn(_, _, _, _, _) -> _,
                    )
                }) {
                    (*module).input_filter = Some(reject_filter);
                }
            }
        },
        || {
            request(&mut ctx, || {
                eval_string(
                    "($_SERVER['SERVER_SOFTWARE'] ?? 'null') . '|' . (extension_loaded('filter')
                        ? filter_input(INPUT_SERVER, 'SERVER_SOFTWARE') ?? 'null'
                        : (isset($_SERVER['REJECTED']) ? 'kept' : 'rejected'))",
                )
            })
        },
    );

    assert!(
        matches!(
            seen.flatten().as_deref(),
            Some("recording/1.0|recording/1.0" | "recording/1.0|rejected")
        ),
        "{:?}",
        ctx.registered
    );
    assert!(
        matches!(
            ctx.registered[..],
            [Ok(()), Err(Error::InvalidCString { position: 3 }), Ok(())]
        ),
        "{:?}",
        ctx.registered
    );
}

#[test]
fn request_info_reaches_php() {
    let mut ctx = Ctx {
        method: Some("POST"),
        query: Some("q=hello"),
        content_type: Some("application/x-www-form-urlencoded"),
        proto_num: 1100,
        auth: Some(("alice", "secret")),
        post: b"a=1&b=2",
        ..Ctx::default()
    };

    let seen = with_php(|| {
        request(&mut ctx, || {
            eval_string(
                "(function () {
                    header('Location: /next');
                    return implode('|', [
                        $_GET['q'] ?? '',
                        $_POST['a'] ?? '',
                        file_get_contents('php://input'),
                        $_SERVER['PHP_AUTH_USER'] ?? '',
                        $_SERVER['PHP_AUTH_PW'] ?? '',
                    ]);
                })()",
            )
        })
    });

    assert_eq!(
        seen.flatten().as_deref(),
        Some("hello|1|a=1&b=2|alice|secret")
    );
    assert_eq!(ctx.response_code, 303);
}

#[test]
fn credentials_do_not_outlive_a_scope_that_starts_no_request() {
    let mut ctx = Ctx {
        auth: Some(("alice", "secret")),
        ..Ctx::default()
    };

    let seen = with_php(|| {
        // SAFETY: `with_php` runs the module of `RecordingSapi` on this
        // thread, no request runs, and the closure starts none.
        unsafe { RecordingSapi::run_request(&mut ctx, || ()) };
        plain_request(|| eval_string("$_SERVER['PHP_AUTH_USER'] ?? 'none'"))
    });

    assert_eq!(seen.flatten().as_deref(), Some("none"));
}

#[test]
fn credentials_reach_only_the_first_request_of_a_scope() {
    let mut ctx = Ctx {
        auth: Some(("alice", "secret")),
        ..Ctx::default()
    };
    let user = || eval_string("$_SERVER['PHP_AUTH_USER'] ?? 'none'");

    let seen = with_php(|| {
        // SAFETY: `with_php` runs the module of `RecordingSapi` on this
        // thread, no request runs, and `plain_request` shuts both down.
        let in_scope = unsafe {
            RecordingSapi::run_request(&mut ctx, || (plain_request(user), plain_request(user)))
        };
        let after = plain_request(user);
        (in_scope.0.flatten(), in_scope.1.flatten(), after.flatten())
    });

    assert_eq!(
        seen,
        (
            Some("alice".into()),
            Some("none".into()),
            Some("none".into())
        )
    );
}

#[test]
fn run_request_refuses_a_live_sapi_globals_guard() {
    let mut ctx = Ctx::default();

    let refused = with_php(|| {
        let globals = SapiGlobals::get();
        let refused = std::panic::catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: `with_php` runs the module of `RecordingSapi` on this
            // thread, no request runs, and the closure starts none.
            unsafe { RecordingSapi::run_request(&mut ctx, || ()) }
        }))
        .is_err();
        drop(globals);
        refused
    });

    assert!(refused);
}

#[test]
fn cookies_do_not_leak_into_the_next_request() {
    let mut ctx = Ctx {
        cookies: Some("sid=s"),
        ..Ctx::default()
    };

    let (first, second) = with_php(|| {
        let first = request(&mut ctx, || eval_string("$_COOKIE['sid'] ?? ''"));
        let second = plain_request(|| Embed::eval("$_COOKIE === []").ok().and_then(|z| z.bool()));
        (first.flatten(), second.flatten())
    });

    assert_eq!(first.as_deref(), Some("s"));
    assert_eq!(second, Some(true));
}

#[test]
fn ub_write_gets_a_copy_of_the_output() {
    let mut ctx = Ctx {
        nested_php: Some(
            "(function () { $GLOBALS['x'] = null; $GLOBALS['y'] = str_repeat('b', 3000); echo 'nested'; })()",
        ),
        ..Ctx::default()
    };

    with_php(|| {
        request(&mut ctx, || {
            Embed::eval("$x = str_repeat('a', 3000)").is_ok() && Embed::eval("print $x").is_ok()
        })
    });

    assert_eq!(ctx.nested_php, None);
    assert_eq!(ctx.output, [b'a'; 3000]);
}

#[test]
fn a_panic_in_a_callback_gives_the_fallback() {
    let mut panicking = Ctx::default();
    let mut next = Ctx::default();

    with_php(|| {
        request(&mut panicking, || Embed::eval("print 'panic'").is_ok());
        request(&mut next, || Embed::eval("print 'ok'").is_ok());
    });

    assert_eq!(panicking.output, b"");
    assert_eq!(next.output, b"ok");
}

#[test]
fn a_bailout_in_a_callback_leaves_the_next_request_working() {
    let mut failing = Ctx {
        bail_out: true,
        ..Ctx::default()
    };
    let mut next = Ctx::default();

    let (bailed_out, ok) = with_php(|| {
        let bailed_out = request(&mut failing, || Embed::eval("count($_SERVER)").is_err());
        let ok = request(&mut next, || Embed::eval("print 'ok'").is_ok());
        (bailed_out, ok)
    });

    assert_eq!(bailed_out, Some(true));
    assert_eq!(failing.registered.len(), 3);
    assert_eq!(ok, Some(true));
    assert_eq!(next.output, b"ok");
}

#[test]
fn a_bailout_while_the_request_starts_leaves_the_next_request_working() {
    let mut failing = Ctx {
        bail_out: true,
        ..Ctx::default()
    };
    let mut next = Ctx::default();

    let (failed, ok) = with_php_module(
        Some(c"auto_globals_jit=0"),
        || {},
        || {
            let failed = request(&mut failing, || ());
            let ok = request(&mut next, || Embed::eval("print 'ok'").is_ok());
            (failed, ok)
        },
    );

    assert_eq!(failed, None);
    assert_eq!(failing.registered.len(), 3);
    assert_eq!(ok, Some(true));
    assert_eq!(next.output, b"ok");
}

#[test]
fn a_bailout_in_log_message_leaves_the_next_request_working() {
    let mut failing = Ctx::default();
    let mut next = Ctx::default();

    let (bailed_out, ok) = with_php(|| {
        let bailed_out = request(&mut failing, || {
            Embed::eval("error_log('bailout', 4)").is_err()
        });
        let ok = request(&mut next, || Embed::eval("print 'ok'").is_ok());
        (bailed_out, ok)
    });

    assert_eq!(bailed_out, Some(true));
    assert_eq!(ok, Some(true));
    assert_eq!(next.output, b"ok");
}
