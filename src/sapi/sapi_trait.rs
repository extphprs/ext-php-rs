use crate::alloc::{efree, estrndup};
use crate::builders::SapiBuilder;
use crate::error::Result;
use crate::ffi::{
    ZEND_RESULT_CODE_SUCCESS, ext_php_rs_sapi_globals, sapi_header_struct, sapi_headers_struct,
};
use crate::sapi::SapiModule;
use crate::sapi::context::{RequestInfo, ServerContext};
use crate::sapi::server_vars::ServerVarRegistrar;
use crate::types::Zval;
use crate::zend::sapi_activate::sapi_globals_borrowed;
use crate::zend::{CatchError, bailout, try_catch};
use std::any::TypeId;
use std::cell::Cell;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::panic::{AssertUnwindSafe, resume_unwind};
use std::ptr::{self, NonNull};

/// Safe wrapper around `sapi_headers_struct` providing access to the HTTP
/// response code and status line set by PHP.
///
/// ext-php-rs creates this snapshot and passes it to
/// [`Sapi::send_headers`]. The values are copied before user code runs, so
/// the safe API does not borrow the Zend structure.
pub struct SapiHeaders {
    http_response_code: i32,
    http_status_line: Option<Box<str>>,
}

impl std::fmt::Debug for SapiHeaders {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SapiHeaders")
            .field("http_response_code", &self.http_response_code())
            .field("http_status_line", &self.http_status_line())
            .finish()
    }
}

impl SapiHeaders {
    /// Copies a `sapi_headers_struct` into an owned snapshot.
    ///
    /// # Safety
    ///
    /// `raw` must be valid and readable for the duration of the call. Its
    /// `http_status_line` must be null or point to a NUL-terminated string
    /// that is readable for the duration of the call.
    unsafe fn snapshot(raw: NonNull<sapi_headers_struct>) -> Self {
        // SAFETY: The caller guarantees that `raw` is readable for this copy.
        let raw = unsafe { raw.as_ref() };
        let http_status_line = NonNull::new(raw.http_status_line).and_then(|line| {
            // SAFETY: The caller guarantees that a non-null status line is a
            // readable NUL-terminated string during this copy.
            let line = unsafe { CStr::from_ptr(line.as_ptr()) };
            line.to_str().ok().map(Box::from)
        });
        Self {
            http_response_code: raw.http_response_code,
            http_status_line,
        }
    }

    /// Returns the HTTP response code set by PHP (e.g. 200, 404, 500).
    #[must_use]
    pub fn http_response_code(&self) -> i32 {
        self.http_response_code
    }

    /// Returns the status line that the script set with
    /// `header('HTTP/1.1 404 Not Found')`, if any.
    ///
    /// PHP also gives this line to [`Sapi::send_header`] before the other
    /// headers.
    #[must_use]
    pub fn http_status_line(&self) -> Option<&str> {
        self.http_status_line.as_deref()
    }
}

/// Safe wrapper around `sapi_header_struct` providing access to a single
/// HTTP response header sent by PHP.
///
/// ext-php-rs creates this snapshot and passes it to [`Sapi::send_header`].
/// The header bytes are copied before user code runs, so the safe API does not
/// borrow the Zend structure or its buffer.
pub struct SapiHeader {
    header: Option<Box<[u8]>>,
    header_len: usize,
}

impl std::fmt::Debug for SapiHeader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SapiHeader")
            .field("header", &self.as_str())
            .finish()
    }
}

impl SapiHeader {
    /// Copies a `sapi_header_struct` into an owned snapshot.
    ///
    /// # Safety
    ///
    /// `raw` must be valid and readable for the duration of the callback. If
    /// its nested header pointer is non-null, it must be readable for exactly
    /// `header_len` bytes during the copy.
    unsafe fn snapshot(raw: NonNull<sapi_header_struct>) -> Self {
        // SAFETY: The caller guarantees that `raw` is readable for this copy.
        let raw = unsafe { raw.as_ref() };
        let header_len = raw.header_len;
        let header = NonNull::new(raw.header.cast::<u8>()).map(|header| {
            if header_len == 0 {
                Box::default()
            } else {
                // SAFETY: The caller guarantees that a non-null nested header
                // pointer is readable for `header_len` bytes during this copy.
                unsafe { std::slice::from_raw_parts(header.as_ptr(), header_len) }.into()
            }
        });

        Self { header, header_len }
    }

    /// Returns the raw header string (e.g. `"Content-Type: text/html"`).
    ///
    /// Returns `None` if the header data is not valid UTF-8.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        if self.header_len == 0 {
            return None;
        }
        std::str::from_utf8(self.header.as_deref()?).ok()
    }

    /// Returns the header parsed as a `(name, value)` pair, splitting on the
    /// first `:`.
    ///
    /// Both name and value are trimmed of whitespace. Returns `None` if the
    /// header is not valid UTF-8 or does not contain `:`.
    #[must_use]
    pub fn as_name_value(&self) -> Option<(&str, &str)> {
        let s = self.as_str()?;
        let (name, value) = s.split_once(':')?;
        Some((name.trim(), value.trim()))
    }

    /// Returns the length of the header string in bytes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.header_len
    }

    /// Returns `true` if the header is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Result type for the `send_headers` SAPI callback.
#[non_exhaustive]
pub enum SendHeadersResult {
    /// SAPI handled all headers. PHP will not call `send_header` per header.
    SentSuccessfully,
    /// PHP should iterate headers and call `send_header` for each one.
    DoSend,
    /// Header sending failed.
    Failed,
}

impl SendHeadersResult {
    fn into_c_int(self) -> c_int {
        match self {
            Self::SentSuccessfully => 1,
            Self::DoSend => 2,
            Self::Failed => 3,
        }
    }
}

/// High-level trait for implementing a custom PHP SAPI in safe Rust.
///
/// [`Sapi::build_module`] builds a module whose callbacks reach the context
/// of the request that [`Sapi::run_request`] runs on the same thread.
///
/// A callback runs with the context taken out of its request. PHP code that
/// the callback runs, and that calls the SAPI again, gets fallback values.
/// A callback that panics also gives the fallback value: `ub_write` and
/// `read_post` return `0`, `read_cookies` returns no cookies, `send_headers`
/// returns [`SendHeadersResult::SentSuccessfully`], and the other callbacks do
/// nothing. A callback must not run PHP code: the output of the engine is
/// in an intermediate state while it runs.
///
/// While a guard from `SapiGlobals::get` or `SapiGlobals::get_mut` is alive,
/// the callbacks also give the fallback values, so `ub_write` drops the
/// output. On an NTS build, the lock of these guards is process-wide: a guard
/// on any thread has this effect.
///
/// # Examples
///
/// ```rust,no_run
/// use ext_php_rs::sapi::{Sapi, ServerContext, RequestInfo};
///
/// struct MySapi;
/// struct MyCtx;
///
/// impl ServerContext for MyCtx {
///     fn init_request_info(&self, _info: &mut RequestInfo) {}
///     fn read_post(&mut self, _buf: &mut [u8]) -> usize { 0 }
///     fn read_cookies(&self) -> Option<&str> { None }
/// }
///
/// impl Sapi for MySapi {
///     type Context = MyCtx;
///     fn name() -> &'static str { "my-sapi" }
///     fn pretty_name() -> &'static str { "My SAPI" }
///     fn ub_write(_ctx: &mut MyCtx, buf: &[u8]) -> usize { buf.len() }
///     fn log_message(msg: &str, _: i32) { eprintln!("{msg}"); }
/// }
/// ```
pub trait Sapi: Send + Sync + 'static {
    /// Per-request context type.
    type Context: ServerContext;

    /// SAPI identifier (e.g. "ferron-php").
    fn name() -> &'static str;

    /// Human-readable SAPI name (e.g. "Ferron PHP Module").
    fn pretty_name() -> &'static str;

    /// Write output. Called by PHP's `echo`, `print`, etc.
    ///
    /// `buf` is a copy of the output, so it stays valid for the whole call.
    fn ub_write(ctx: &mut Self::Context, buf: &[u8]) -> usize;

    /// Log a message from PHP.
    ///
    /// `syslog_type` is a syslog priority such as `LOG_NOTICE`, or `-1` for
    /// `error_log($message, 4)`. This callback gets no context, and it also
    /// runs outside [`Sapi::run_request`].
    fn log_message(message: &str, syslog_type: i32);

    /// Flush output buffer.
    fn flush(_ctx: &mut Self::Context) {}

    /// Send all response headers at once.
    fn send_headers(_ctx: &mut Self::Context, _headers: &SapiHeaders) -> SendHeadersResult {
        SendHeadersResult::DoSend
    }

    /// Send a single response header.
    ///
    /// When the script sets a status line, PHP gives it first, for example
    /// `HTTP/1.1 404 Not Found`. [`Sapi::end_headers`] follows the last
    /// header.
    fn send_header(_ctx: &mut Self::Context, _header: &SapiHeader) {}

    /// Called after the last [`Sapi::send_header`] of the response.
    fn end_headers(_ctx: &mut Self::Context) {}

    /// Register `$_SERVER` variables.
    fn register_server_variables(_ctx: &mut Self::Context, _registrar: &mut ServerVarRegistrar) {}

    /// Runs `f` as one request with `ctx` as its context.
    ///
    /// Before `f`, the function fills `SG(request_info)` from
    /// [`ServerContext::init_request_info`]. While `f` runs, the callbacks of
    /// the module of [`Sapi::build_module`] get `ctx`. After `f`, the function
    /// clears the context and the request info.
    ///
    /// `f` starts the request, runs the scripts and shuts the request down,
    /// for example with `php_request_startup`, `sapi::eval` and
    /// `php_request_shutdown`. PHP uses the context until the shutdown
    /// returns. A bailout or a panic in `f` passes through after the cleanup.
    ///
    /// # Safety
    ///
    /// The caller must ensure that:
    ///
    /// - PHP runs with the module of [`Sapi::build_module`] of `Self` as its
    ///   SAPI, between `php_module_startup` and `php_module_shutdown`;
    /// - this thread can run PHP requests: on a ZTS build, it has PHP thread
    ///   state, for example from a `PhpThreadGuard`;
    /// - no request is active on this thread when the function starts: no
    ///   request started yet, or `php_request_shutdown` or
    ///   [`worker_request_shutdown`](crate::sapi::worker_request_shutdown)
    ///   stopped the last one;
    /// - `f` stops each request that it starts, with `php_request_shutdown`
    ///   or `worker_request_shutdown`. In worker mode, `f` runs one request:
    ///   [`worker_request_startup`](crate::sapi::worker_request_startup), the
    ///   scripts, then `worker_request_shutdown`;
    /// - no guard from `SapiGlobals::get` or `SapiGlobals::get_mut` that `f`
    ///   takes is alive when `f` returns or bails out.
    ///
    /// # Panics
    ///
    /// If another `run_request` or a SAPI callback runs on this thread, or if
    /// a guard from `SapiGlobals::get` or `SapiGlobals::get_mut` is alive. On
    /// an NTS build, a guard on any thread counts.
    unsafe fn run_request<R>(ctx: &mut Self::Context, f: impl FnOnce() -> R) -> R
    where
        Self: Sized,
    {
        // SAFETY: the caller upholds the contract of `run_request`, which is
        // the contract of `run_request_scope`.
        unsafe { run_request_scope::<Self, R>(ctx, f) }
    }

    /// Build a [`SapiModule`] from this trait implementation.
    ///
    /// # Errors
    ///
    /// Returns an error if the SAPI name or pretty name contain null bytes.
    fn build_module() -> Result<SapiModule>
    where
        Self: Sized,
    {
        SapiBuilder::new(Self::name(), Self::pretty_name())
            .activate_function(trampoline_activate)
            .deactivate_function(trampoline_deactivate)
            .ub_write_function(trampoline_ub_write::<Self>)
            .log_message_function(trampoline_log_message::<Self>)
            .flush_function(trampoline_flush::<Self>)
            .send_headers_function(trampoline_send_headers::<Self>)
            .send_header_function(trampoline_send_header::<Self>)
            .read_post_function(trampoline_read_post::<Self>)
            .read_cookies_function(trampoline_read_cookies::<Self>)
            .register_server_variables_function(trampoline_register_server_variables::<Self>)
            .build()
    }
}

/// The context of the request that [`Sapi::run_request`] runs on this thread.
#[derive(Clone, Copy)]
struct ActiveContext {
    sapi: TypeId,
    // Safety invariant: `ctx` comes from the `&mut S::Context` given to
    // `run_request_scope::<S>`, where `S` is the type of `sapi`, and that
    // borrow lasts until the scope takes this value out of `State::request`.
    ctx: NonNull<c_void>,
    proto_num: Option<c_int>,
}

/// The SAPI state of this thread.
struct State {
    request: Cell<Option<ActiveContext>>,
    in_callback: Cell<bool>,
    output: Cell<Vec<u8>>,
    cookies: Cell<Option<CString>>,
}

impl State {
    /// Runs the user code `f` as a callback, catching a bailout or a panic.
    fn run_callback<R>(&self, f: impl FnOnce() -> R) -> Result<R, CatchError> {
        let outer = self.in_callback.replace(true);
        let result = try_catch(AssertUnwindSafe(f));
        self.in_callback.set(outer);
        result
    }
}

thread_local! {
    static STATE: State = const {
        State {
            request: Cell::new(None),
            in_callback: Cell::new(false),
            output: Cell::new(Vec::new()),
            cookies: Cell::new(None),
        }
    };
}

static SERVER_CONTEXT_MARKER: u8 = 0;

const OUTPUT_BUFFER_KEPT: usize = 64 * 1024;

fn optional_cstring(value: Option<String>) -> Option<CString> {
    value.and_then(|value| CString::new(value).ok())
}

fn cstring_ptr(value: Option<&CString>) -> *mut c_char {
    value.map_or(ptr::null_mut(), |value| value.as_ptr().cast_mut())
}

fn optional_estrndup(value: Option<&str>) -> *mut c_char {
    value.map_or(ptr::null_mut(), |value| estrndup(value.as_bytes()))
}

/// # Safety
///
/// See [`Sapi::run_request`].
unsafe fn run_request_scope<S: Sapi, R>(ctx: &mut S::Context, f: impl FnOnce() -> R) -> R {
    assert!(
        STATE.with(|state| state.request.get().is_none() && !state.in_callback.get()),
        "Sapi::run_request already runs on this thread"
    );
    assert!(!sapi_globals_borrowed(), "a SapiGlobals guard is alive");

    let mut info = RequestInfo::default();
    ctx.init_request_info(&mut info);
    let method = optional_cstring(info.request_method.take());
    let query = optional_cstring(info.query_string.take());
    let uri = optional_cstring(info.request_uri.take());
    let path = optional_cstring(info.path_translated.take());
    let content_type = optional_cstring(info.content_type.take());
    let auth_user = optional_estrndup(info.auth_user.as_deref());
    let auth_password = optional_estrndup(info.auth_password.as_deref());

    // SAFETY: by the contract of `run_request`, PHP runs on this thread, so
    // `ext_php_rs_sapi_globals()` points to its live SAPI globals, and no
    // Rust reference to them is alive (checked above). The writes go through
    // place expressions and create no reference. `sapi_deactivate_module`
    // `efree`s `auth_user` and `auth_password`, which `estrndup` allocated
    // with the Zend allocator:
    // https://github.com/php/php-src/blob/bd642b07292/main/SAPI.c#L488-L495
    // The other strings stay alive until this function nulls the fields.
    let previous_server_context = unsafe {
        let globals = ext_php_rs_sapi_globals();
        let request_info = &raw mut (*globals).request_info;
        (*request_info).request_method = cstring_ptr(method.as_ref());
        (*request_info).query_string = cstring_ptr(query.as_ref());
        (*request_info).request_uri = cstring_ptr(uri.as_ref());
        (*request_info).path_translated = cstring_ptr(path.as_ref());
        (*request_info).content_type = cstring_ptr(content_type.as_ref());
        (*request_info).content_length = info.content_length;
        (*request_info).auth_user = auth_user;
        (*request_info).auth_password = auth_password;
        let previous = (*globals).server_context;
        (*globals).server_context = (&raw const SERVER_CONTEXT_MARKER).cast_mut().cast();
        previous
    };
    STATE.with(|state| {
        state.request.set(Some(ActiveContext {
            sapi: TypeId::of::<S>(),
            ctx: NonNull::from(ctx).cast(),
            proto_num: (info.proto_num != 0).then(|| c_int::from(info.proto_num)),
        }));
    });

    let result = try_catch(AssertUnwindSafe(f));

    STATE.with(|state| state.request.set(None));
    // SAFETY: as above. No guard was alive before `f` (checked above), and by
    // the contract of `run_request` none that `f` took is alive now, so no
    // Rust reference to the globals exists. The fields that pointed to the
    // strings of this frame are nulled before the strings drop. `auth_user`
    // and `auth_password` are null if a request of `f` freed them at its
    // shutdown, because `trampoline_deactivate` nulls them on every PHP
    // version. Otherwise they hold strings from the Zend allocator, which the
    // engine only frees in `sapi_deactivate_module`, so this frees each one
    // once and nulls it:
    // https://github.com/php/php-src/blob/bd642b07292/main/SAPI.c#L488-L495
    unsafe {
        let globals = ext_php_rs_sapi_globals();
        let request_info = &raw mut (*globals).request_info;
        for field in [
            &raw mut (*request_info).auth_user,
            &raw mut (*request_info).auth_password,
        ] {
            if !(*field).is_null() {
                efree((*field).cast());
                *field = ptr::null_mut();
            }
        }
        (*request_info).request_method = ptr::null();
        (*request_info).query_string = ptr::null_mut();
        (*request_info).request_uri = ptr::null_mut();
        (*request_info).path_translated = ptr::null_mut();
        (*request_info).content_type = ptr::null();
        (*request_info).content_length = 0;
        (*request_info).cookie_data = ptr::null_mut();
        (*globals).server_context = previous_server_context;
    }
    STATE.with(|state| state.cookies.take());
    drop((method, query, uri, path, content_type, info));

    match result {
        Ok(value) => value,
        // SAFETY: the strings and the request info of this frame are dropped
        // above, and `f` was moved into `try_catch`. What stays in this frame
        // has no destructor to skip. `bailout` jumps to the `zend_try` that
        // encloses the caller, as the bailout in `f` would have.
        Err(CatchError::Bailout) => unsafe { bailout() },
        Err(CatchError::Panic(message)) => resume_unwind(Box::new(message)),
        Err(error @ CatchError::OutOfMemory) => resume_unwind(Box::new(error.to_string())),
        Err(error) => panic!("the request closure did not return: {error}"),
    }
}

/// Lends the context of the request to `f`, or returns `fallback`.
///
/// Returns `fallback` without calling `f` when no [`Sapi::run_request`] of
/// `S` runs on this thread, when a callback already holds the context
/// (reentrancy), or when a Rust guard to the SAPI globals is alive.
/// `f` also gives `fallback` when it panics. A bailout in `f` passes through
/// after the context is back in its request.
fn with_server_context<S: Sapi, R: Copy>(fallback: R, f: impl FnOnce(&mut S::Context) -> R) -> R {
    if sapi_globals_borrowed() {
        return fallback;
    }
    let result = STATE.with(|state| {
        let active = state
            .request
            .get()
            .filter(|active| active.sapi == TypeId::of::<S>())?;
        state.request.set(None);
        // SAFETY: by the invariant of `ActiveContext`, `active.ctx` is the
        // `&mut S::Context` of the running scope of `S` (the type id
        // matches), and that borrow is alive. `state.request` held the only
        // copy of the pointer, and it is empty until the value goes back, so
        // no other reference to the context is created while this one lives.
        let ctx = unsafe { active.ctx.cast::<S::Context>().as_mut() };
        let result = state.run_callback(|| f(ctx));
        state.request.set(Some(active));
        Some(result)
    });

    match result {
        Some(Ok(value)) => value,
        // SAFETY: `R` is `Copy` and every other value in this frame is `Copy`
        // or moved, so the jump skips no destructor. PHP calls SAPI callbacks
        // from engine code that runs inside the `zend_try` of the request.
        Some(Err(CatchError::Bailout)) => unsafe { bailout() },
        _ => fallback,
    }
}

extern "C" fn trampoline_activate() -> c_int {
    crate::zend::engine_callback(|| {
        if let Some(proto_num) = STATE.with(|state| state.request.get()?.proto_num)
            && !sapi_globals_borrowed()
        {
            // SAFETY: PHP calls `activate` from `sapi_activate` on this thread, so
            // the SAPI globals are live, and no Rust reference to them is alive
            // (checked above). `sapi_activate` sets `proto_num` to 1000 just
            // before, and leaves the override to this callback:
            // https://github.com/php/php-src/blob/bd642b07292/main/SAPI.c#L421-L425
            unsafe { (*ext_php_rs_sapi_globals()).request_info.proto_num = proto_num };
        }
        ZEND_RESULT_CODE_SUCCESS
    })
}

extern "C" fn trampoline_deactivate() -> c_int {
    crate::zend::engine_callback(|| {
        if sapi_globals_borrowed() {
            return ZEND_RESULT_CODE_SUCCESS;
        }
        // SAFETY: PHP calls `deactivate` from `sapi_deactivate_module` on this
        // thread, so the SAPI globals are live, and no Rust reference to them is
        // alive (checked above). The writes go through place expressions.
        // `sapi_deactivate_module` `efree`s the credentials just before this call,
        // and PHP 8.1, 8.2 before 8.2.25 and 8.3 before 8.3.13 leave the pointers
        // dangling. Nulling them here keeps a later request or `run_request_scope`
        // from freeing them again:
        // https://github.com/php/php-src/blob/php-8.1.34/main/SAPI.c#L508-L526
        unsafe {
            let request_info = &raw mut (*ext_php_rs_sapi_globals()).request_info;
            (*request_info).cookie_data = ptr::null_mut();
            (*request_info).auth_user = ptr::null_mut();
            (*request_info).auth_password = ptr::null_mut();
            (*request_info).auth_digest = ptr::null_mut();
        }
        STATE.with(|state| state.cookies.take());
        ZEND_RESULT_CODE_SUCCESS
    })
}

extern "C" fn trampoline_ub_write<S: Sapi>(str: *const c_char, str_length: usize) -> usize {
    crate::zend::engine_callback(|| {
        if str.is_null() || str_length == 0 {
            return 0;
        }
        with_server_context::<S, usize>(0, |ctx| {
            let output = STATE.with(|state| state.output.as_ptr());
            // SAFETY: `output` points to the live buffer of this thread. Only this
            // closure uses it, and only while it holds the context of the request,
            // which a nested call cannot get, so no other reference to the buffer
            // exists. The buffer stays in the thread-local, so a bailout out of
            // `S::ub_write` skips no destructor.
            let output = unsafe { &mut *output };
            output.clear();
            // SAFETY: `str` is non-null (checked above) and `u8` has alignment 1.
            // PHP passes `str_length` initialized bytes of one object, at most
            // `isize::MAX`, and does not change them before user code runs. The
            // slice dies after the copy:
            // https://github.com/php/php-src/blob/bd642b07292/main/output.c#L1124-L1131
            let bytes = unsafe { std::slice::from_raw_parts(str.cast::<u8>(), str_length) };
            output.extend_from_slice(bytes);
            let written = S::ub_write(ctx, output);
            output.clear();
            output.shrink_to(OUTPUT_BUFFER_KEPT);
            written
        })
    })
}

extern "C" fn trampoline_log_message<S: Sapi>(message: *const c_char, syslog_type: c_int) {
    crate::zend::engine_callback(|| {
        if message.is_null() {
            return;
        }
        // SAFETY: PHP passes a NUL-terminated C string from `php_log_err_with_severity`.
        // The pointer is non-null (checked above) and valid for reads up to
        // and including the NUL terminator.
        let msg = unsafe { CStr::from_ptr(message) };
        let msg_str = msg.to_string_lossy();
        let result =
            STATE.with(|state| state.run_callback(|| S::log_message(&msg_str, syslog_type)));
        drop(msg_str);

        if let Err(CatchError::Bailout) = result {
            // SAFETY: `msg_str` is dropped above, `result` holds
            // `CatchError::Bailout`, which owns no heap data, and every other value
            // in this frame is `Copy`, so the jump skips no destructor. `bailout`
            // jumps to the `zend_try` that encloses the caller, as the bailout in
            // `S::log_message` would have.
            unsafe { bailout() }
        }
    });
}

extern "C" fn trampoline_flush<S: Sapi>(_server_context: *mut c_void) {
    crate::zend::engine_callback(|| {
        with_server_context::<S, ()>((), |ctx| S::flush(ctx));
    });
}

extern "C" fn trampoline_send_headers<S: Sapi>(sapi_headers: *mut sapi_headers_struct) -> c_int {
    crate::zend::engine_callback(|| {
        let fallback = SendHeadersResult::SentSuccessfully.into_c_int();
        let Some(sapi_headers) = NonNull::new(sapi_headers) else {
            return fallback;
        };
        with_server_context::<S, c_int>(fallback, |ctx| {
            // SAFETY: PHP passes a readable `sapi_headers_struct` from `sapi_send_headers`
            // (https://github.com/php/php-src/blob/bd642b07292/main/SAPI.c#L880-L911).
            // The pointer is non-null (checked above), aligned, and valid for the
            // duration of this callback. `http_status_line` is null or a string that
            // `sapi_header_op` allocated with `estrdup`. The snapshot copies the
            // values, so no reference outlives the callback.
            let headers = unsafe { SapiHeaders::snapshot(sapi_headers) };
            S::send_headers(ctx, &headers).into_c_int()
        })
    })
}

extern "C" fn trampoline_send_header<S: Sapi>(
    header: *mut sapi_header_struct,
    _server_context: *mut c_void,
) {
    crate::zend::engine_callback(|| {
        let Some(header) = NonNull::new(header) else {
            with_server_context::<S, ()>((), |ctx| S::end_headers(ctx));
            return;
        };
        // SAFETY: PHP passes a readable `sapi_header_struct` from `sapi_send_headers`
        // (https://github.com/php/php-src/blob/bd642b07292/main/SAPI.c#L880-L911).
        // The pointer is non-null (checked above), aligned, and valid for the
        // duration of this callback. If its nested header pointer is non-null,
        // it is readable for `header_len` bytes. The snapshot copies the bytes,
        // so no reference outlives the callback.
        let header = unsafe { SapiHeader::snapshot(header) };
        with_server_context::<S, ()>((), |ctx| S::send_header(ctx, &header));
    });
}

extern "C" fn trampoline_read_post<S: Sapi>(buffer: *mut c_char, length: usize) -> usize {
    crate::zend::engine_callback(|| {
        if buffer.is_null() || length == 0 {
            return 0;
        }
        // SAFETY: `buffer` is non-null (checked above) and `u8` has alignment 1.
        // PHP passes `length` writable bytes of one object, which may be
        // uninitialized, and does not touch them during this call:
        // https://github.com/php/php-src/blob/bd642b07292/main/SAPI.c#L247-L249
        // https://github.com/php/php-src/blob/bd642b07292/main/rfc1867.c#L236-L238
        // https://github.com/php/php-src/blob/bd642b07292/ext/standard/php_fopen_wrapper.c#L81
        unsafe { buffer.cast::<u8>().write_bytes(0, length) };
        // SAFETY: as above, and the write initialized the `length` bytes, which
        // one object holds, so they are at most `isize::MAX`.
        let buf = unsafe { std::slice::from_raw_parts_mut(buffer.cast::<u8>(), length) };
        with_server_context::<S, usize>(0, |ctx| ctx.read_post(buf).min(length))
    })
}

extern "C" fn trampoline_read_cookies<S: Sapi>() -> *mut c_char {
    crate::zend::engine_callback(|| {
        with_server_context::<S, *mut c_char>(ptr::null_mut(), |ctx| {
            let Some(cookies) = ctx.read_cookies().and_then(|c| CString::new(c).ok()) else {
                return ptr::null_mut();
            };
            let ptr = cookies.as_ptr().cast_mut();
            STATE.with(|state| state.cookies.set(Some(cookies)));
            ptr
        })
    })
}

extern "C" fn trampoline_register_server_variables<S: Sapi>(vars: *mut Zval) {
    crate::zend::engine_callback(|| {
        if vars.is_null() {
            return;
        }
        // SAFETY: PHP passes the `track_vars_array` zval from
        // `php_register_server_variables`
        // (https://github.com/php/php-src/blob/bd642b07292/main/php_variables.c#L745-L751).
        // The pointer is non-null (checked above), aligned, and valid for the
        // duration of this callback. The registrar must not be used after the
        // callback returns.
        let mut registrar = unsafe { ServerVarRegistrar::from_raw(vars) };
        with_server_context::<S, ()>((), |ctx| {
            S::register_server_variables(ctx, &mut registrar);
        });
    });
}

#[cfg(all(test, feature = "embed"))]
mod tests {
    use super::*;
    use crate::embed::Embed;

    struct PanicContext;

    impl ServerContext for PanicContext {
        fn init_request_info(&self, _info: &mut RequestInfo) {
            panic!("init_request_info callback must not be invoked");
        }

        fn read_post(&mut self, _buf: &mut [u8]) -> usize {
            panic!("read_post callback must not be invoked");
        }

        fn read_cookies(&self) -> Option<&str> {
            panic!("read_cookies callback must not be invoked");
        }
    }

    struct PanicSapi;

    impl Sapi for PanicSapi {
        type Context = PanicContext;

        fn name() -> &'static str {
            "panic-sapi"
        }

        fn pretty_name() -> &'static str {
            "Panic SAPI"
        }

        fn ub_write(_ctx: &mut Self::Context, _buf: &[u8]) -> usize {
            panic!("ub_write callback must not be invoked");
        }

        fn log_message(_message: &str, _syslog_type: i32) {
            panic!("log_message callback must not be invoked");
        }

        fn send_headers(_ctx: &mut Self::Context, _headers: &SapiHeaders) -> SendHeadersResult {
            panic!("send_headers callback must not be invoked");
        }

        fn send_header(_ctx: &mut Self::Context, _header: &SapiHeader) {
            panic!("send_header callback must not be invoked");
        }
    }

    #[test]
    fn test_sapi_header_valid() {
        let header_bytes = b"Content-Type: text/html";
        let mut raw = sapi_header_struct {
            header: header_bytes.as_ptr().cast_mut().cast::<c_char>(),
            header_len: header_bytes.len(),
        };
        // SAFETY: `raw` and its header buffer are readable for the copy.
        let wrapper = unsafe { SapiHeader::snapshot(NonNull::from(&mut raw)) };

        assert_eq!(wrapper.as_str(), Some("Content-Type: text/html"));
        assert_eq!(wrapper.as_name_value(), Some(("Content-Type", "text/html")));
        assert_eq!(wrapper.len(), 23);
        assert!(!wrapper.is_empty());
    }

    #[test]
    fn test_sapi_header_null_pointer() {
        let mut raw = sapi_header_struct {
            header: std::ptr::null_mut(),
            header_len: 0,
        };
        // SAFETY: `raw` is readable and its nested header pointer is null.
        let wrapper = unsafe { SapiHeader::snapshot(NonNull::from(&mut raw)) };

        assert_eq!(wrapper.as_str(), None);
        assert_eq!(wrapper.as_name_value(), None);
        assert!(wrapper.is_empty());
    }

    #[test]
    fn test_sapi_header_no_colon() {
        let header_bytes = b"InvalidHeader";
        let mut raw = sapi_header_struct {
            header: header_bytes.as_ptr().cast_mut().cast::<c_char>(),
            header_len: header_bytes.len(),
        };
        // SAFETY: `raw` and its header buffer are readable for the copy.
        let wrapper = unsafe { SapiHeader::snapshot(NonNull::from(&mut raw)) };

        assert_eq!(wrapper.as_str(), Some("InvalidHeader"));
        assert_eq!(wrapper.as_name_value(), None);
    }

    #[test]
    fn test_sapi_header_debug_format() {
        let header_bytes = b"X-Custom: value";
        let mut raw = sapi_header_struct {
            header: header_bytes.as_ptr().cast_mut().cast::<c_char>(),
            header_len: header_bytes.len(),
        };
        // SAFETY: `raw` and its header buffer are readable for the copy.
        let wrapper = unsafe { SapiHeader::snapshot(NonNull::from(&mut raw)) };
        let debug = format!("{wrapper:?}");
        assert!(debug.contains("X-Custom: value"));
    }

    #[test]
    fn test_sapi_headers_response_code() {
        // SAFETY: A zeroed C SAPI headers struct has valid null/zero fields.
        let mut raw: sapi_headers_struct = unsafe { std::mem::zeroed() };
        raw.http_response_code = 404;
        // SAFETY: `raw` is readable for the copy.
        let wrapper = unsafe { SapiHeaders::snapshot(NonNull::from(&mut raw)) };

        assert_eq!(wrapper.http_response_code(), 404);
    }

    #[test]
    fn test_sapi_headers_debug_format() {
        // SAFETY: A zeroed C SAPI headers struct has valid null/zero fields.
        let mut raw: sapi_headers_struct = unsafe { std::mem::zeroed() };
        raw.http_response_code = 200;
        // SAFETY: `raw` is readable for the copy.
        let wrapper = unsafe { SapiHeaders::snapshot(NonNull::from(&mut raw)) };
        let debug = format!("{wrapper:?}");
        assert!(debug.contains("200"));
    }

    #[test]
    fn null_header_buffer_preserves_declared_nonzero_length() {
        let mut raw = sapi_header_struct {
            header: std::ptr::null_mut(),
            header_len: 12,
        };
        // SAFETY: `raw` is readable and its nested header pointer is null.
        let wrapper = unsafe { SapiHeader::snapshot(NonNull::from(&mut raw)) };

        assert_eq!(wrapper.as_str(), None);
        assert_eq!(wrapper.as_name_value(), None);
        assert_eq!(wrapper.len(), 12);
        assert!(!wrapper.is_empty());
    }

    #[test]
    fn nonnull_zero_length_header_is_not_dereferenced() {
        let mut raw = sapi_header_struct {
            header: NonNull::<u8>::dangling().as_ptr().cast::<c_char>(),
            header_len: 0,
        };
        // SAFETY: `raw` is readable; a non-null pointer is readable for zero bytes.
        let wrapper = unsafe { SapiHeader::snapshot(NonNull::from(&mut raw)) };

        assert_eq!(wrapper.as_str(), None);
        assert_eq!(wrapper.len(), 0);
        assert!(wrapper.is_empty());
    }

    #[test]
    fn invalid_utf8_header_has_no_string_view() {
        let header_bytes = [0xff, 0xfe];
        let mut raw = sapi_header_struct {
            header: header_bytes.as_ptr().cast_mut().cast::<c_char>(),
            header_len: header_bytes.len(),
        };
        // SAFETY: `raw` and its header buffer are readable for the copy.
        let wrapper = unsafe { SapiHeader::snapshot(NonNull::from(&mut raw)) };

        assert_eq!(wrapper.as_str(), None);
        assert_eq!(wrapper.as_name_value(), None);
        assert_eq!(wrapper.len(), 2);
    }

    #[test]
    fn snapshots_own_copied_source_data() {
        let header = {
            let mut header_bytes = b"X-Owned: original".to_vec();
            let mut raw_header = sapi_header_struct {
                header: header_bytes.as_mut_ptr().cast::<c_char>(),
                header_len: header_bytes.len(),
            };
            // SAFETY: `raw_header` and its header buffer are readable for the copy.
            let header = unsafe { SapiHeader::snapshot(NonNull::from(&mut raw_header)) };

            header_bytes.fill(b'X');
            raw_header.header = std::ptr::null_mut();
            raw_header.header_len = 0;
            assert!(raw_header.header.is_null());
            assert_eq!(raw_header.header_len, 0);
            drop(header_bytes);
            header
        };

        assert_eq!(header.as_str(), Some("X-Owned: original"));
        assert_eq!(header.as_name_value(), Some(("X-Owned", "original")));

        let headers = {
            // SAFETY: A zeroed C SAPI headers struct has valid null/zero fields.
            let mut raw_headers: sapi_headers_struct = unsafe { std::mem::zeroed() };
            raw_headers.http_response_code = 201;
            // SAFETY: `raw_headers` is readable for the copy.
            let headers = unsafe { SapiHeaders::snapshot(NonNull::from(&mut raw_headers)) };
            raw_headers.http_response_code = 500;
            assert_eq!(raw_headers.http_response_code, 500);
            headers
        };

        assert_eq!(headers.http_response_code(), 201);
    }

    #[test]
    fn null_trampoline_inputs_take_fast_paths() {
        assert_eq!(
            trampoline_send_headers::<PanicSapi>(std::ptr::null_mut()),
            SendHeadersResult::SentSuccessfully.into_c_int()
        );
    }

    #[derive(Default)]
    struct RecordingContext {
        saw_zeroed_buffer: bool,
        writes: usize,
        nested_write: Option<usize>,
    }

    impl ServerContext for RecordingContext {
        fn init_request_info(&self, _info: &mut RequestInfo) {}

        fn read_post(&mut self, buf: &mut [u8]) -> usize {
            self.saw_zeroed_buffer = buf.iter().all(|&byte| byte == 0);
            buf.len() + 1
        }

        fn read_cookies(&self) -> Option<&str> {
            Some("session=abc")
        }
    }

    struct RecordingSapi;

    impl Sapi for RecordingSapi {
        type Context = RecordingContext;

        fn name() -> &'static str {
            "recording-sapi"
        }

        fn pretty_name() -> &'static str {
            "Recording SAPI"
        }

        fn ub_write(ctx: &mut Self::Context, buf: &[u8]) -> usize {
            ctx.writes += 1;
            if ctx.writes == 1 {
                ctx.nested_write =
                    Some(trampoline_ub_write::<Self>(buf.as_ptr().cast(), buf.len()));
            }
            buf.len()
        }

        fn log_message(_message: &str, _syslog_type: i32) {}
    }

    fn run_with_context<S: Sapi<Context = RecordingContext>, R: Default>(
        ctx: &mut RecordingContext,
        f: impl FnOnce() -> R,
    ) -> R {
        Embed::run(AssertUnwindSafe(|| {
            STATE.with(|state| {
                state.request.set(Some(ActiveContext {
                    sapi: TypeId::of::<S>(),
                    ctx: NonNull::from(&mut *ctx).cast(),
                    proto_num: None,
                }));
            });
            let result = f();
            STATE.with(|state| state.request.set(None));
            result
        }))
    }

    #[test]
    fn read_post_hands_a_zeroed_buffer_to_the_context() {
        let mut ctx = RecordingContext::default();
        let mut buffer = [0xAA_u8; 16];

        run_with_context::<RecordingSapi, _>(&mut ctx, || {
            trampoline_read_post::<RecordingSapi>(buffer.as_mut_ptr().cast(), buffer.len())
        });

        assert!(ctx.saw_zeroed_buffer);
    }

    #[test]
    fn read_post_never_reports_more_bytes_than_the_buffer_holds() {
        let mut ctx = RecordingContext::default();
        let mut buffer = [0_u8; 16];

        let read = run_with_context::<RecordingSapi, _>(&mut ctx, || {
            trampoline_read_post::<RecordingSapi>(buffer.as_mut_ptr().cast(), buffer.len())
        });

        assert_eq!(read, 16);
    }

    #[test]
    fn nested_ub_write_does_not_reach_the_borrowed_context() {
        let mut ctx = RecordingContext::default();

        let written = run_with_context::<RecordingSapi, _>(&mut ctx, || {
            trampoline_ub_write::<RecordingSapi>(c"out".as_ptr(), 3)
        });

        assert_eq!(written, 3);
        assert_eq!(ctx.writes, 1);
        assert_eq!(ctx.nested_write, Some(0));
    }

    struct BailingSapi;

    impl Sapi for BailingSapi {
        type Context = RecordingContext;

        fn name() -> &'static str {
            "bailing-sapi"
        }

        fn pretty_name() -> &'static str {
            "Bailing SAPI"
        }

        fn ub_write(ctx: &mut Self::Context, buf: &[u8]) -> usize {
            ctx.writes += 1;
            if ctx.writes == 1 {
                // SAFETY: `trampoline_ub_write` calls this inside a
                // `zend_try`, and this frame owns no value with a destructor.
                unsafe { bailout() };
            }
            buf.len()
        }

        fn log_message(_message: &str, _syslog_type: i32) {}
    }

    #[test]
    fn ub_write_keeps_its_buffer_across_a_bailout() {
        let mut ctx = RecordingContext::default();

        let (bailed_out, capacity, written) = run_with_context::<BailingSapi, _>(&mut ctx, || {
            let bailed_out =
                try_catch(|| trampoline_ub_write::<BailingSapi>(c"out".as_ptr(), 3)).is_err();
            let output = STATE.with(|state| state.output.take());
            let capacity = output.capacity();
            STATE.with(|state| state.output.set(output));
            let written = trampoline_ub_write::<BailingSapi>(c"out".as_ptr(), 3);
            (bailed_out, capacity, written)
        });

        assert!(bailed_out);
        assert!(capacity >= 3);
        assert_eq!(written, 3);
    }

    #[test]
    fn read_cookies_returns_the_context_cookies() {
        let mut ctx = RecordingContext::default();

        let (first, second) = run_with_context::<RecordingSapi, _>(&mut ctx, || {
            let first = trampoline_read_cookies::<RecordingSapi>();
            // SAFETY: the string stays alive until the next call on this
            // thread.
            let first = unsafe { CStr::from_ptr(first) }.to_owned();
            let second = trampoline_read_cookies::<RecordingSapi>();
            // SAFETY: as above.
            let second = unsafe { CStr::from_ptr(second) }.to_owned();
            (Some(first), Some(second))
        });

        assert_eq!(first.as_deref(), Some(c"session=abc"));
        assert_eq!(second.as_deref(), Some(c"session=abc"));
    }

    #[test]
    fn send_headers_result_mappings_are_stable() {
        assert_eq!(SendHeadersResult::SentSuccessfully.into_c_int(), 1);
        assert_eq!(SendHeadersResult::DoSend.into_c_int(), 2);
        assert_eq!(SendHeadersResult::Failed.into_c_int(), 3);
    }
}
