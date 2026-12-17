# Worker Mode

Worker mode lets you recycle the PHP engine between requests without the
overhead of a full `php_request_shutdown()` / `php_request_startup()` cycle.
This is useful for long-running servers that serve many requests on the same
thread.

## How it works

A full PHP request cycle destroys the executor state and makes it again.
Worker mode stops only the SAPI and the output layers, and starts them again
for the next request. PHP keeps the compiled classes and functions in memory.
Global variables, static variables and `ini_set()` values also stay from one
request to the next.

## API

```rust,ignore
use ext_php_rs::sapi::{worker_request_shutdown, worker_request_startup};

// After the request. No `Zval` or other value of the request stays alive.
// SAFETY: a request runs on this thread, and no PHP function runs.
unsafe { worker_request_shutdown() }.expect("shutdown failed");

// Before the next request. The server context of the new request is set.
// SAFETY: PHP runs on this thread, and the previous request stopped.
unsafe { worker_request_startup() }.expect("startup failed");
```

The two functions are `unsafe`. Read their `# Safety` sections. They return
`WorkerError::OutOfOrder` if the calls do not alternate on the thread. They
return `WorkerError::ExecutionActive` if PHP calls the Rust function that
calls them.

`worker_request_shutdown()` calls the shutdown functions of the request, for
example `register_shutdown_function()`, and then removes them.
`worker_request_startup()` fills the superglobals (`$_SERVER`, `$_GET`,
`$_POST`, `$_COOKIE`, `$_REQUEST`, `$_ENV`, `$_FILES`) again. Code that PHP
compiled in an earlier request also sees the new values.

## Typical lifecycle

```text
1. sapi_startup() + php_module_startup()    once per process
2. php_request_startup()                    first request
3. execute PHP script
4. worker_request_shutdown()                light teardown
5. worker_request_startup()                 light start, new superglobals
6. execute PHP script                       next request
   ... repeat 4-6 ...
7. php_request_shutdown()                   final cleanup
8. php_module_shutdown() + sapi_shutdown()  once per process
```

## State that stays between requests

The engine keeps the global scope between worker requests. Global variables,
static variables, objects, `ini_set()` values and the declared classes and
functions stay alive.

> **Security:** one request can read the data that the previous request left.
> For example, `$user` from request 1 is still set in request 2. Do not keep
> client data in global or static state. Clear it at the end of each request.

## Execution time limit

`worker_request_shutdown()` stops the `max_execution_time` timer.
`worker_request_startup()` starts it again for the new request. Time between
two requests does not count.

## Errors in a request

`worker_request_shutdown()` removes the pending exception. The next request
does not get this exception.

Some errors make the engine not safe for the next request:

- A fatal error, for example `trigger_error()` with `E_USER_ERROR`.
- A memory limit error.

After one of these errors, `worker_request_shutdown()` calls
`php_request_shutdown()`. Then `worker_request_startup()` calls
`php_request_startup()`. The engine removes all the classes and functions that
the PHP scripts declared. You do not have to change the worker loop.

If PHP cannot start the request, `worker_request_startup()` stops the part of
the request that started. An example is a bailout in a SAPI callback. The
function then returns `WorkerError::StartupFailed`, and no request runs.

For the next request, call `worker_request_startup()` again. To stop the
worker, do not call `php_request_shutdown()`.

## ZTS and `PhpThreadGuard`

When PHP is compiled with ZTS (Zend Thread Safety), each OS thread needs its
own thread-local storage. Use `PhpThreadGuard` to manage this automatically:

```rust,ignore
use ext_php_rs::sapi::PhpThreadGuard;

std::thread::spawn(|| {
    // SAFETY: `php_module_startup()` returned before the spawn, and the
    // thread ends before `php_module_shutdown()`.
    let _guard = unsafe { PhpThreadGuard::new() };
    // This thread can now run PHP requests.
    // TLS is cleaned up when _guard is dropped.
});
```

`PhpThreadGuard::new()` is `unsafe`. Make the guard after
`php_module_startup()` returns. Drop the guard before `php_module_shutdown()`
starts. The guard stays on the thread that made it: it is not `Send`. On the
main thread, or on a thread that already has PHP state, the guard does nothing.

## Worker mode with the `Sapi` trait

Run each request in its own `Sapi::run_request`, with the context of that
request. The closure starts the request, runs the scripts and stops the
request.

```rust,ignore
// The first request.
// SAFETY: the module of `MySapi` runs on this thread, no request started yet,
// and the closure stops its request.
unsafe {
    MySapi::run_request(&mut first, || {
        php_request_startup();
        let _ = try_catch(|| sapi::eval("handle();"));
        worker_request_shutdown()
    })
}?;

// Each next request.
// SAFETY: `worker_request_shutdown()` stopped the last request, and the
// closure stops its request.
unsafe {
    MySapi::run_request(&mut next, || {
        worker_request_startup()?;
        let _ = try_catch(|| sapi::eval("handle();"));
        worker_request_shutdown()
    })
}?;

// At the end of the worker.
// SAFETY: as above.
unsafe {
    MySapi::run_request(&mut last, || {
        worker_request_startup()?;
        php_request_shutdown(std::ptr::null_mut());
        Ok(())
    })
}?;
```

Each request reads its method, URI and cookies from its own context. Its
output goes to its own context. This includes the output that PHP flushes in
`worker_request_shutdown()`.

Do not start or stop a request outside `run_request`. The callbacks of the
module then get no context.

## Run code at the start of each request

In worker mode, PHP does not call the request startup function of an
extension for each request. This is also true for a `FrankenPHP` worker. To
run code for each request, use `ModuleBuilder::sapi_activate_function`.

```rust,ignore
use ext_php_rs::prelude::*;
use ext_php_rs::zend::{SapiRequestInfo, set_header, set_response_code};

#[php_module]
pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
    module.sapi_activate_function(|info: &SapiRequestInfo| {
        if info.request_uri() == Some("/old") {
            let _ = set_header("Location: /new");
            let _ = set_response_code(301);
        }
    })
}
```

PHP calls the closure from `sapi_module.activate` at the start of each
request. This includes each request of a `FrankenPHP` worker, and the first
request that starts the worker script.

The closure gets the request data from the SAPI: the method, the URI, the
query string and the cookies. The response headers are empty, so
`set_header` and `set_response_code` work. `$_SERVER` does not exist yet, and
PHP code cannot run.

Obey these rules:

- Do not load the extension with `dl()`. PHP removes the extension at the end
  of the request, but the SAPI keeps the hook. The extension refuses to start.
- Do not use a panic for control. PHP prints the panic message and continues
  the request.

A redirect in the closure does not stop the application. The script, or the
worker callback, runs after the closure. It can replace the headers and write
a body.
