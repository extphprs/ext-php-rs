use crate::alloc::{efree, estrndup};
use crate::error::{Error, Result};
use crate::ffi::{PARSE_SERVER, php_register_variable_safe};
use crate::types::Zval;
use crate::zend::SapiModule;
use std::ffi::{c_char, c_int, c_uint};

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
///     registrar.register("SERVER_SOFTWARE", "my-server/1.0").ok();
/// }
/// ```
pub struct ServerVarRegistrar {
    track_vars: *mut Zval,
    input_filter: Option<
        unsafe extern "C" fn(c_int, *const c_char, *mut *mut c_char, usize, *mut usize) -> c_uint,
    >,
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
        Self {
            track_vars,
            input_filter: SapiModule::get().input_filter,
        }
    }

    /// Registers a server variable with a string value.
    ///
    /// The value goes through the input filter of the SAPI first, as in the
    /// SAPIs of PHP. Thus `filter_input(INPUT_SERVER, ...)` sees it. The filter
    /// decides what PHP stores: ext/filter stores the value itself, and a
    /// custom filter can drop it.
    ///
    /// # Errors
    ///
    /// * [`Error::InvalidCString`] - If `name` contains a NUL byte. Nothing is
    ///   registered.
    pub fn register(&mut self, name: &str, value: &str) -> Result<()> {
        if let Some(position) = name.bytes().position(|byte| byte == 0) {
            return Err(Error::InvalidCString { position });
        }
        let c_name = estrndup(name.as_bytes());
        let mut c_value = estrndup(value.as_bytes());
        let mut new_len = value.len();
        let caller_stores = self.input_filter.is_none_or(|input_filter| {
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
        if caller_stores {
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
        Ok(())
    }
}
