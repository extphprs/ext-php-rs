use crate::alloc::{efree, emalloc};
use crate::ffi::{PARSE_SERVER, php_register_variable_safe};
use crate::types::Zval;
use crate::zend::SapiModule;
use std::alloc::Layout;
use std::ffi::c_char;

/// Copies `bytes` into a NUL-terminated string from the Zend allocator.
///
/// The Zend heap of the request frees the copy if a bailout skips the
/// `efree`.
pub(super) fn estrndup(bytes: &[u8]) -> *mut c_char {
    let Ok(layout) = Layout::array::<u8>(bytes.len() + 1) else {
        panic!("a string of {} bytes is too long for PHP", bytes.len());
    };
    let ptr = emalloc(layout);
    // SAFETY: `emalloc` returns a block of `bytes.len() + 1` bytes or bails
    // out, so `ptr` is valid for writes of that many bytes, and it does not
    // overlap `bytes`, which Rust owns. `u8` has alignment 1.
    unsafe {
        ptr.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
        ptr.add(bytes.len()).write(0);
    }
    ptr.cast()
}

/// Safe wrapper around PHP's `php_register_variable_safe()` for populating
/// `$_SERVER` and other `track_vars` arrays.
///
/// # Examples
///
/// ```rust,no_run
/// use ext_php_rs::sapi::ServerVarRegistrar;
/// use ext_php_rs::types::Zval;
///
/// unsafe extern "C" fn register_vars(vars: *mut Zval) {
///     let mut registrar = unsafe { ServerVarRegistrar::from_raw(vars) };
///     registrar.register("SERVER_SOFTWARE", "my-server/1.0");
/// }
/// ```
pub struct ServerVarRegistrar {
    track_vars: *mut Zval,
}

impl ServerVarRegistrar {
    /// Create a registrar from the raw `track_vars_array` pointer
    /// passed to the `register_server_variables` SAPI callback.
    ///
    /// # Safety
    ///
    /// `track_vars` must be a valid pointer to the zval array that PHP passes
    /// to the `register_server_variables` callback. The registrar must not be
    /// used after the callback returns, because PHP owns the array and may
    /// free or reuse it.
    #[must_use]
    pub unsafe fn from_raw(track_vars: *mut Zval) -> Self {
        Self { track_vars }
    }

    /// Registers a server variable with a string value.
    ///
    /// The value goes through the input filter of the SAPI first, as for the
    /// variables that PHP registers itself. Thus `filter_input(INPUT_SERVER,
    /// ...)` sees it.
    ///
    /// Returns `false` and registers nothing if `name` contains a NUL byte or
    /// if the input filter rejects the value.
    pub fn register(&mut self, name: &str, value: &str) -> bool {
        if name.as_bytes().contains(&0) {
            return false;
        }
        let c_name = estrndup(name.as_bytes());
        let mut c_value = estrndup(value.as_bytes());
        let mut new_len = value.len();
        let input_filter = SapiModule::get().input_filter;
        let accepted = input_filter.is_none_or(|input_filter| {
            // SAFETY: `input_filter` has the contract of
            // `sapi_module.input_filter`: `c_name` is a NUL-terminated string,
            // `c_value` points to `value.len()` bytes and a NUL from `emalloc`,
            // which the filter may `efree` and replace with another `emalloc`
            // string whose length it writes to `new_len`:
            // https://github.com/php/php-src/blob/bd642b07292/ext/filter/filter.c#L390-L410
            let kept = unsafe {
                input_filter(
                    PARSE_SERVER.cast_signed(),
                    c_name,
                    &raw mut c_value,
                    value.len(),
                    &raw mut new_len,
                )
            };
            kept != 0
        });
        if accepted {
            // SAFETY: `self.track_vars` was provided by the caller of
            // `from_raw`, who guarantees it points to the live
            // `track_vars_array` zval for the duration of this callback.
            // `c_name` is a NUL-terminated string and `c_value` is readable
            // for `new_len` bytes. `php_register_variable_safe` copies both
            // and does not retain the pointers.
            unsafe { php_register_variable_safe(c_name, c_value, new_len, self.track_vars.cast()) };
        }
        // SAFETY: `c_value` and `c_name` come from `emalloc` (directly or
        // through the input filter), and nothing uses them after this.
        unsafe {
            efree(c_value.cast());
            efree(c_name.cast());
        }
        accepted
    }
}
