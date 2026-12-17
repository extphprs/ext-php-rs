/// Per-request state for a custom SAPI.
///
/// Implementors provide the bridge between an HTTP server's request
/// representation and PHP's SAPI globals. [`Sapi::run_request`] lends an
/// instance to the callbacks of the request.
///
/// [`Sapi::run_request`]: crate::sapi::Sapi::run_request
pub trait ServerContext: Sized + Send {
    /// Fills the request info. [`Sapi::run_request`] copies it into
    /// `SG(request_info)` before the request starts.
    ///
    /// A string that contains a NUL byte is left out.
    ///
    /// [`Sapi::run_request`]: crate::sapi::Sapi::run_request
    fn init_request_info(&self, info: &mut RequestInfo);

    /// Reads the next chunk of the POST body into `buf` and returns the
    /// number of bytes read.
    ///
    /// Return `0` at the end of the body. PHP calls this function until it
    /// gets less than a full buffer. At request shutdown, PHP reads the rest
    /// of the body that the script did not read.
    fn read_post(&mut self, buf: &mut [u8]) -> usize;

    /// Returns the raw `Cookie` header value, if any.
    ///
    /// PHP reads it once, when the request starts. A value that contains a
    /// NUL byte gives no cookies.
    fn read_cookies(&self) -> Option<&str>;
}

/// Writable request info for populating `SG(request_info)` before the request
/// starts.
///
/// Not to be confused with `SapiRequestInfo` (the read-only type alias for
/// the raw FFI `sapi_request_info` struct defined in `zend::globals`).
#[derive(Debug, Default, Clone)]
pub struct RequestInfo {
    /// HTTP method (GET, POST, etc.)
    pub request_method: Option<String>,
    /// Query string (after `?`)
    pub query_string: Option<String>,
    /// Full request URI
    pub request_uri: Option<String>,
    /// Filesystem path to the script
    pub path_translated: Option<String>,
    /// Content-Type header value
    pub content_type: Option<String>,
    /// Content-Length header value
    pub content_length: i64,
    /// HTTP protocol version: 1000 = HTTP/1.0, 1100 = HTTP/1.1, 2000 = HTTP/2.
    /// `0` keeps the default of PHP, HTTP/1.0.
    pub proto_num: u16,
    /// HTTP Basic auth username
    pub auth_user: Option<String>,
    /// HTTP Basic auth password
    pub auth_password: Option<String>,
}
