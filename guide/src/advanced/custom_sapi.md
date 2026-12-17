# Custom SAPI

ext-php-rs allows you to implement a fully custom SAPI (Server API) in Rust
using the `Sapi` trait. This lets you embed the PHP engine inside your own
server, such as an HTTP framework, a message queue consumer, or any other
application that needs to drive PHP request processing.

Enable the `sapi` feature:

```toml
[dependencies]
ext-php-rs = { version = "0.17", features = ["sapi"] }
```

On Linux and macOS, the `sapi` feature does not link `libphp`, and PHP needs
no embed SAPI. Your program links PHP itself, for example with a
[PHP binary](./php_binary.md).
To link the `libphp` of an installed PHP, enable the `embed` feature instead.
It includes `sapi` and adds `Embed`.

## Overview

A SAPI implementation consists of three parts:

1. **`ServerContext`** -- per-request state (method, URI, POST body, headers).
2. **`Sapi`** -- the SAPI itself: output, logging, header sending.
3. **Trampolines** -- generated automatically by `Sapi::build_module()`.

## Defining a `ServerContext`

Implement the `ServerContext` trait for your per-request type:

```rust,ignore
use ext_php_rs::sapi::{ServerContext, RequestInfo};

struct MyContext {
    method: String,
    uri: String,
    body: Vec<u8>,
    body_offset: usize,
}

impl ServerContext for MyContext {
    fn init_request_info(&self, info: &mut RequestInfo) {
        info.request_method = Some(self.method.clone());
        info.request_uri = Some(self.uri.clone());
        info.content_length = self.body.len() as i64;
    }

    fn read_post(&mut self, buf: &mut [u8]) -> usize {
        let remaining = &self.body[self.body_offset..];
        let n = buf.len().min(remaining.len());
        buf[..n].copy_from_slice(&remaining[..n]);
        self.body_offset += n;
        n
    }

    fn read_cookies(&self) -> Option<&str> {
        None
    }
}
```

## Implementing the `Sapi` trait

```rust,ignore
use ext_php_rs::sapi::{Sapi, ServerContext, RequestInfo, ServerVarRegistrar};

# struct MyContext { method: String, uri: String, body: Vec<u8>, body_offset: usize, }
# impl ServerContext for MyContext {
#     fn init_request_info(&self, _: &mut RequestInfo) {}
#     fn read_post(&mut self, _: &mut [u8]) -> usize { 0 }
#     fn read_cookies(&self) -> Option<&str> { None }
# }
struct MySapi;

impl Sapi for MySapi {
    type Context = MyContext;

    fn name() -> &'static str { "my-sapi" }
    fn pretty_name() -> &'static str { "My Custom SAPI" }

    fn ub_write(_ctx: &mut MyContext, buf: &[u8]) -> usize {
        // Forward output to your HTTP response
        print!("{}", String::from_utf8_lossy(buf));
        buf.len()
    }

    fn log_message(msg: &str, _syslog_type: i32) {
        eprintln!("[php] {msg}");
    }
}
```

## The request context

`Sapi::run_request` runs one request with your context. Start the request,
run the scripts and shut the request down inside the closure:

```rust,ignore
use ext_php_rs::ffi::{php_request_shutdown, php_request_startup};
use ext_php_rs::sapi::{self, Sapi};
use ext_php_rs::zend::try_catch;

let mut ctx = MyContext::new(request);
// SAFETY: PHP runs with the module of `MySapi`, this thread has PHP thread
// state, and the closure shuts its request down.
let result = unsafe {
    MySapi::run_request(&mut ctx, || {
        php_request_startup();
        let result = try_catch(|| sapi::eval("1 + 1").ok().and_then(|v| v.long()));
        php_request_shutdown(std::ptr::null_mut());
        result
    })
};
// `ctx` has the output and the headers of the request here.
```

Before the closure runs, `run_request` copies `ServerContext::init_request_info`
into `SG(request_info)`. PHP reads the method, the query string, the content
type and length, the auth values and `proto_num` from it. A string that
contains a NUL byte is left out. After the closure, `run_request` clears the
context and the request info.

PHP uses the context until `php_request_shutdown` returns. At shutdown, PHP
sends the headers, flushes the output and reads the rest of the POST body. Keep
the shutdown inside the closure. Inside the closure, use `try_catch`, not
`try_catch_first`.

The callbacks follow these rules:

- `ub_write` gets a copy of the output.
- `read_post` gets a buffer filled with zeros. Return `0` at the end of the
  body. PHP calls `read_post` until it gets less than a full buffer. If it
  returns a number larger than the buffer, PHP gets the length of the buffer.
- `read_cookies` is read once, when the request starts. A value with a NUL
  byte gives no cookies.
- `send_header` gets the status line first, for example
  `HTTP/1.1 404 Not Found`. `SapiHeaders::http_status_line` also returns it.
  `end_headers` follows the last header.
- `ServerVarRegistrar::register` runs the input filter of PHP on the value, so
  `filter_input(INPUT_SERVER, ...)` sees it. It returns `false` if the name
  contains a NUL byte or if the filter rejects the value.
- `log_message` gets no context. `syslog_type` is `-1` for
  `error_log($message, 4)`.

A callback must not run PHP code. If PHP code in a callback calls the SAPI
again, the nested call does not get the context. A callback that panics does
not stop the process. In both cases, PHP gets a fallback value: `ub_write` and
`read_post` return `0`, `read_cookies` returns no cookies, `send_headers`
returns `SentSuccessfully`, and the other callbacks do nothing. A bailout in a
callback goes through to PHP after the context is back in its request.

## Building and starting the SAPI

```rust,ignore
use ext_php_rs::sapi::Sapi;
# struct MySapi;
# impl Sapi for MySapi {
#     type Context = ();
#     fn name() -> &'static str { "x" }
#     fn pretty_name() -> &'static str { "x" }
#     fn ub_write(_ctx: &mut (), _buf: &[u8]) -> usize { 0 }
#     fn log_message(_: &str, _: i32) {}
# }
# impl ext_php_rs::sapi::ServerContext for () {
#     fn init_request_info(&self, _: &mut ext_php_rs::sapi::RequestInfo) {}
#     fn read_post(&mut self, _: &mut [u8]) -> usize { 0 }
#     fn read_cookies(&self) -> Option<&str> { None }
# }

let module = MySapi::build_module().expect("failed to build SAPI module");
```

The returned `SapiModule` can then be passed to `sapi_startup()` and
`php_module_startup()` just like a manually-built one. Both copy the struct by
value (`sapi_module = *sf`), so a local variable is enough: keep it alive until
`sapi_shutdown()` has returned and pass `&raw mut module`.

The builder places the SAPI's `name`, `pretty_name`, `executable_location` and
`php_ini_path_override` strings on the heap. PHP never frees them, so after
`sapi_shutdown()` reclaim them with `ext_php_rs::sapi::cleanup_sapi_allocations`
(call it at most once, and only on a module built by
`SapiBuilder`/`Sapi::build_module`). `ini_entries` is not touched: see the
[INI builder](../ini-builder.md) chapter for who owns it.

## Error handler

`SapiBuilder` uses `zend_error` as the SAPI error handler, as the embed and
CLI SAPIs of PHP do. PHP shows or logs the message with the `display_errors`
and `log_errors` settings.

To use a different handler, give it to `SapiBuilder::sapi_error_function`. The
handler has a C variable argument list, thus it must be `unsafe` (Rust 1.99 or
later). Use `VaList::next_arg` to read each argument of the format:

```rust,ignore
use std::ffi::{c_char, c_int};
use ext_php_rs::builders::SapiBuilder;

unsafe extern "C" fn on_error(_type: c_int, _format: *const c_char, _args: ...) {}

let module = SapiBuilder::new("my-sapi", "My SAPI")
    .sapi_error_function(on_error)
    .build()
    .expect("failed to build SAPI module");
```

## Registering `$_SERVER` variables

Override `register_server_variables` in the `Sapi` trait to populate
`$_SERVER`. `register` sends each value through the input filter of the SAPI.
The filter decides how PHP stores the value. `register` returns
`Error::InvalidCString` if the name contains a NUL byte.

```rust,ignore
use ext_php_rs::sapi::{Sapi, ServerVarRegistrar};

# struct MySapi;
# struct Ctx;
# impl ext_php_rs::sapi::ServerContext for Ctx {
#     fn init_request_info(&self, _: &mut ext_php_rs::sapi::RequestInfo) {}
#     fn read_post(&mut self, _: &mut [u8]) -> usize { 0 }
#     fn read_cookies(&self) -> Option<&str> { None }
# }
# impl Sapi for MySapi {
#     type Context = Ctx;
#     fn name() -> &'static str { "x" }
#     fn pretty_name() -> &'static str { "x" }
#     fn ub_write(_: &mut Ctx, b: &[u8]) -> usize { b.len() }
#     fn log_message(_: &str, _: i32) {}
    fn register_server_variables(
        _ctx: &mut Ctx,
        registrar: &mut ServerVarRegistrar,
    ) {
        registrar.register("SERVER_SOFTWARE", "my-server/1.0").ok();
        registrar.register("SERVER_PROTOCOL", "HTTP/1.1").ok();
    }
# }
```
