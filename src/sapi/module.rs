//! Builder and objects for creating modules in PHP. A module is the base of a
//! PHP extension.

use std::ffi::CString;
use std::ptr;

use crate::ffi::sapi_module_struct;

/// A Zend module entry, also known as an extension.
pub type SapiModule = sapi_module_struct;

// SAFETY: the struct holds only integers, function pointers and raw pointers,
// and has no interior mutability. Through `&SapiModule` safe code can only
// read these values, and no safe method reads through the raw pointers, so
// sharing or sending it cannot cause a data race in Rust code. Code that
// reads through the pointers is `unsafe` and carries its own contract.
unsafe impl Send for SapiModule {}
unsafe impl Sync for SapiModule {}

/// Frees the string allocations that
/// [`SapiBuilder`](crate::builders::SapiBuilder) placed inside a
/// [`SapiModule`]: `name`, `pretty_name`, `executable_location` and
/// `php_ini_path_override`. PHP only reads these and never frees them.
///
/// `ini_entries` is left untouched: `sapi_startup` clears it before copying
/// the module, so after startup it holds whatever the embedder assigned
/// (typically an [`IniBuilder`](crate::builders::IniBuilder) buffer) and stays
/// theirs to free.
///
/// # Safety
///
/// * `module` must point to a valid [`SapiModule`] built by `SapiBuilder`.
///   Calling this on a module built by hand or by C is UB.
/// * Must be called **at most once**, and only after `sapi_shutdown`: PHP's
///   global `sapi_module` copy shares these pointers until then.
/// * Each of the four string fields (`name`, `pretty_name`,
///   `executable_location`, `php_ini_path_override`) must be null or still
///   hold the pointer that `SapiBuilder` stored. The fields are public, so
///   the caller must not have overwritten them with foreign pointers.
pub unsafe fn cleanup_sapi_allocations(module: *mut SapiModule) {
    let module = unsafe { &mut *module };
    // SAFETY: the caller calls this after `sapi_shutdown`, so no PHP code
    // reads the global `sapi_module` copy any more. It keeps the four string
    // pointers that `sapi_startup` copied from `module`, and nulling them
    // stops `php_sapi_name()` and the SAPI getters from reading freed memory.
    // https://github.com/php/php-src/blob/d7edfa9140f/main/SAPI.c#L65-L68
    let global = &raw mut crate::ffi::sapi_module;
    unsafe {
        for (field, own) in [
            (&raw mut (*global).name, module.name),
            (&raw mut (*global).pretty_name, module.pretty_name),
            (
                &raw mut (*global).executable_location,
                module.executable_location,
            ),
            (
                &raw mut (*global).php_ini_path_override,
                module.php_ini_path_override,
            ),
        ] {
            if *field == own {
                *field = ptr::null_mut();
            }
        }
    }

    if !module.name.is_null() {
        unsafe { drop(CString::from_raw(module.name)) };
        module.name = ptr::null_mut();
    }
    if !module.pretty_name.is_null() {
        unsafe { drop(CString::from_raw(module.pretty_name)) };
        module.pretty_name = ptr::null_mut();
    }
    if !module.executable_location.is_null() {
        unsafe { drop(CString::from_raw(module.executable_location)) };
        module.executable_location = ptr::null_mut();
    }
    if !module.php_ini_path_override.is_null() {
        unsafe { drop(CString::from_raw(module.php_ini_path_override)) };
        module.php_ini_path_override = ptr::null_mut();
    }
}
