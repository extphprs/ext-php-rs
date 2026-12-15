//! A binary with PHP, two bundled extensions and a Rust module linked in.
//!
//! It starts PHP with a minimal SAPI, as `tests/sapi.rs` does, and checks what
//! the binary contains. With paths to the shared `calendar` and `zend_test`
//! extensions as arguments, it loads them with `extension=` and checks them
//! too. `php-binary paths` prints the PHP prefix and source tree to build them.

use std::ffi::{CString, c_char};
use std::fmt::Write as _;
use std::io::Write;

use ext_php_rs::builders::SapiBuilder;
use ext_php_rs::embed::{
    Embed, cleanup_sapi_allocations, ext_php_rs_sapi_shutdown, ext_php_rs_sapi_startup,
};
use ext_php_rs::ffi::{
    ZEND_RESULT_CODE_SUCCESS, php_module_shutdown, php_module_startup, php_request_shutdown,
    php_request_startup, sapi_shutdown, sapi_startup,
};
use ext_php_rs::prelude::*;
use ext_php_rs::zend::try_catch_first;

#[php_function]
fn rust_hello(name: &str) -> String {
    format!("Hello {name}, from Rust!")
}

#[php_module]
pub fn module(module: ModuleBuilder) -> ModuleBuilder {
    module.function(wrap_function!(rust_hello))
}

extern "C" fn ub_write(str: *const c_char, len: usize) -> usize {
    if str.is_null() || len == 0 {
        return 0;
    }
    // SAFETY: `from_raw_parts` needs `str` non-null, valid for reads of `len`
    // initialized bytes of one allocation, and not mutated while `buf` lives.
    // `str` is non-null by the check above. The SAPI `ub_write` contract gives
    // the rest: `str` points to `len` bytes of an output buffer that PHP does
    // not touch during the call.
    // https://github.com/php/php-src/blob/bd642b07292/main/output.c#L228-L233
    // https://github.com/php/php-src/blob/bd642b07292/main/output.c#L1124-L1131
    // `u8` has alignment 1, and one allocation is at most `isize::MAX` bytes.
    let buf = unsafe { std::slice::from_raw_parts(str.cast::<u8>(), len) };
    std::io::stdout().write_all(buf).map_or(0, |()| len)
}

fn eval_string(code: &str) -> String {
    Embed::eval(code)
        .unwrap_or_else(|e| panic!("`{code}` failed: {e}"))
        .string()
        .unwrap_or_else(|| panic!("`{code}` did not return a string"))
}

fn main() {
    let shared_extensions: Vec<String> = std::env::args().skip(1).collect();
    if shared_extensions == ["paths"] {
        println!("{}", env!("PHP_BINARY_PREFIX"));
        println!("{}", env!("PHP_BINARY_SOURCE"));
        return;
    }
    let ini = shared_extensions
        .iter()
        .fold(String::new(), |mut ini, path| {
            let _ = writeln!(ini, "extension={path}");
            ini
        });
    let ini = CString::new(ini).expect("a path has a NUL byte");

    assert_eq!(ub_write(std::ptr::null(), 0), 0);

    let mut sapi = SapiBuilder::new("php-binary", "PHP binary test")
        .ub_write_function(ub_write)
        .php_ini_ignore(1)
        .build()
        .expect("failed to build the SAPI");

    // SAFETY:
    // - `ext_php_rs_sapi_startup` is the first PHP call, and `main` runs once.
    // - `sapi_startup` and `php_module_startup` copy `*sf` into the global
    //   `sapi_module` and keep no pointer to `sapi`. `sapi_startup` clears
    //   `ini_entries` first, so it is set between the two calls.
    //   https://github.com/php/php-src/blob/bd642b07292/main/SAPI.c#L66-L69
    //   https://github.com/php/php-src/blob/bd642b07292/main/main.c#L2239
    // - The strings of `sapi` stay allocated until `cleanup_sapi_allocations`,
    //   which runs after `sapi_shutdown`.
    // - PHP reads `ini_entries` only in `php_init_config`, during
    //   `php_module_startup`, and never writes through it. `ini` lives until
    //   the end of `main`.
    //   https://github.com/php/php-src/blob/bd642b07292/main/php_ini.c#L722-L725
    //   https://github.com/php/php-src/blob/php-8.2.0/Zend/zend_ini_scanner.l#L211-L216
    // - `get_module()` is the module entry of `#[php_module]`.
    // - `php_request_startup` runs once `php_module_startup` succeeded.
    unsafe {
        ext_php_rs_sapi_startup();
        sapi_startup(&raw mut sapi);
        sapi.ini_entries = ini.as_ptr().cast_mut();
        assert_eq!(
            php_module_startup(&raw mut sapi, get_module()),
            ZEND_RESULT_CODE_SUCCESS
        );
        assert_eq!(php_request_startup(), ZEND_RESULT_CODE_SUCCESS);
    }

    let results = try_catch_first(|| {
        [
            "PHP_VERSION",
            "implode(',', array_map('intval', [extension_loaded('ctype'), extension_loaded('mbstring'), extension_loaded('xml')]))",
            "mb_strtoupper('héllo')",
            "rust_hello('PHP')",
            "extension_loaded('calendar') ? (string) cal_days_in_month(CAL_GREGORIAN, 2, 2024) : 'none'",
            "extension_loaded('zend_test') ? 'loaded' : 'none'",
        ]
        .map(eval_string)
    });

    // SAFETY: the request and the module started above. The closure returns
    // `[String; 6]`, and `eval_string` drops its `Zval` before it returns, so
    // no PHP value outlives the request. `sapi` comes from `SapiBuilder`, and
    // `cleanup_sapi_allocations` runs once, after `sapi_shutdown`.
    unsafe {
        php_request_shutdown(std::ptr::null_mut());
        php_module_shutdown();
        sapi_shutdown();
        ext_php_rs_sapi_shutdown();
        cleanup_sapi_allocations(&raw mut sapi);
    }

    let [version, extensions, upper, hello, calendar, zend_test] =
        results.expect("PHP did not run the checks");
    assert_eq!(version, env!("PHP_BINARY_VERSION"));
    assert_eq!(
        extensions, "1,1,0",
        "ctype and mbstring must be compiled in, xml must not"
    );
    assert_eq!(upper, "HÉLLO");
    assert_eq!(hello, "Hello PHP, from Rust!");
    if shared_extensions.is_empty() {
        assert_eq!(
            [calendar, zend_test],
            ["none", "none"],
            "calendar and zend_test must not be compiled in"
        );
        println!("php-binary: OK");
    } else {
        assert_eq!(
            [calendar, zend_test],
            ["29", "loaded"],
            "the shared extensions must load"
        );
        println!("php-binary: OK, with shared extensions");
    }
}
