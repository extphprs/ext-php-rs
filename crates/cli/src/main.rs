//! # `cargo-php` CLI
//!
//! Installs extensions and generates stub files for PHP extensions generated
//! with `ext-php-rs`. Use `cargo php --help` for more information.

use std::ffi::c_void;
use std::os::raw::c_char;

/// Mock macro for the `allowed_bindings.rs` script.
/// Excludes functions that need real implementations for stub generation.
#[cfg(not(windows))]
macro_rules! bind {
    ($($s: ident),*) => {
        $(
            bind!(@INTERNAL; $s);
        )*
    };
    // Skip allocator functions - we provide real implementations below
    (@INTERNAL; _emalloc) => {};
    (@INTERNAL; _efree) => {};
    (@INTERNAL; _estrdup) => {};
    // For everything else, use null stub
    (@INTERNAL; $s: ident) => {
        cargo_php::stub_symbols!($s);
    };
}

#[cfg(not(windows))]
include!("../allowed_bindings.rs");

// Real implementations for PHP allocator functions used during stub generation.
// These use the system allocator since PHP's memory manager isn't available.

/// Defines an allocator stub with the ABI of `ZEND_FASTCALL`, which is
/// `fastcall` on 32-bit x86.
#[cfg(not(windows))]
macro_rules! zend_fastcall_stub {
    ($(#[$attr:meta])* fn $name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)? $body:block) => {
        $(#[$attr])*
        #[cfg(target_arch = "x86")]
        #[unsafe(no_mangle)]
        pub unsafe extern "fastcall" fn $name($($arg: $ty),*) $(-> $ret)? $body

        $(#[$attr])*
        #[cfg(not(target_arch = "x86"))]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name($($arg: $ty),*) $(-> $ret)? $body
    };
}

#[cfg(not(windows))]
zend_fastcall_stub! {
    /// Stub implementation of PHP's _emalloc using system malloc.
    ///
    /// # Safety
    ///
    /// This function is unsafe because it directly calls libc malloc.
    /// The caller must ensure proper memory management of the returned pointer.
    fn _emalloc(size: usize) -> *mut c_void {
        unsafe { libc::malloc(size) }
    }
}

#[cfg(not(windows))]
zend_fastcall_stub! {
    /// Stub implementation of PHP's fallible `_femalloc` using system malloc.
    ///
    /// # Safety
    ///
    /// This function is unsafe because it directly calls libc malloc.
    /// The caller must ensure proper memory management of the returned pointer.
    fn _femalloc(size: usize) -> *mut c_void {
        unsafe { libc::malloc(size) }
    }
}

#[cfg(not(windows))]
zend_fastcall_stub! {
    /// Stub implementation of PHP's _efree using system free.
    ///
    /// # Safety
    ///
    /// This function is unsafe because it directly calls libc free.
    /// The caller must ensure the pointer was allocated by `_emalloc` or compatible allocator.
    fn _efree(ptr: *mut c_void) {
        unsafe { libc::free(ptr) }
    }
}

#[cfg(not(windows))]
zend_fastcall_stub! {
    /// Stub implementation of PHP's _estrdup using system strdup.
    ///
    /// # Safety
    ///
    /// This function is unsafe because it directly calls libc strdup.
    /// The caller must ensure `s` is a valid null-terminated C string.
    fn _estrdup(s: *const c_char) -> *mut c_char {
        unsafe { libc::strdup(s) }
    }
}

fn main() -> cargo_php::CrateResult {
    cargo_php::run()
}
