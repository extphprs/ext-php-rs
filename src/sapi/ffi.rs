//! Raw FFI bindings to the C helpers of the custom SAPI API.

#![allow(clippy::all)]
#![allow(warnings)]

#[cfg(php82)]
use crate::ffi::php_ini_builder;
use crate::ffi::{zend_result, zval};

use std::ffi::{c_char, c_int};

#[link(name = "wrapper")]
unsafe extern "C" {
    pub fn ext_php_rs_eval_string(
        str: *const c_char,
        retval: *mut zval,
        name: *const c_char,
    ) -> zend_result;

    pub fn ext_php_rs_sapi_startup();
    pub fn ext_php_rs_sapi_shutdown();
    pub fn ext_php_rs_sapi_per_thread_init() -> bool;
    pub fn ext_php_rs_sapi_per_thread_shutdown();

    // SAFETY: `src/sapi/worker.c` defines this symbol as an initialized
    // `const int`, which nothing writes, so a read is a load of a valid `c_int`.
    pub(crate) safe static ext_php_rs_worker_execution_active: c_int;

    pub fn ext_php_rs_worker_request_shutdown() -> c_int;
    pub fn ext_php_rs_worker_request_startup() -> c_int;

    #[cfg(php82)]
    pub fn ext_php_rs_php_ini_builder_deinit(builder: *mut php_ini_builder);
}
