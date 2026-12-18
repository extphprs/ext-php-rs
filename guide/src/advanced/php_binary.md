# PHP Binary

A Rust binary can contain PHP, some bundled PHP extensions and your
ext-php-rs module. The user does not need PHP installed.

`ext_php_rs_build::PhpBinaryBuild` runs in `build.rs`. It downloads php-src,
builds it as a static library (`--enable-embed=static`) and links it into the
binary. The binary then starts PHP with a [custom SAPI](./custom_sapi.md).

Only PHP is linked statically. The binary still loads the C library and the
system libraries of the bundled extensions. It can also load shared PHP
extensions at run time.

To link your extension into the `php` binary of php-src instead, see
[Static Linking into php-src](./static_linking.md).

## Crate setup

```toml
[dependencies]
ext-php-rs = { version = "0.17", features = ["sapi"] }

[build-dependencies]
ext-php-rs-build = "0.2"
```

## `build.rs`

```rust,ignore
fn main() {
    ext_php_rs_build::PhpBinaryBuild::new()
        .extension("ctype")
        .extension("mbstring")
        .configure_arg("--disable-mbregex")
        .build()
        .expect("failed to build PHP");
}
```

php-src is configured with `--disable-all`. The binary only has the extensions
that PHP always includes, plus the ones you add:

| Method                       | Effect                                |
| ---------------------------- | ------------------------------------- |
| `.extension("mbstring")`     | `--enable-mbstring`                   |
| `.extension("zlib")`         | `--with-zlib` (known `--with-` names) |
| `.configure_arg("--with-…")` | any `configure` argument              |
| `.version("8.4.16")`         | the PHP version to download           |
| `.source_dir("../php-src")`  | a local php-src tree                  |

The build is cached in `ext-php-rs-binary` in the target directory, keyed by the
version and the `configure` arguments. Set `EXT_PHP_RS_BINARY_CACHE` to share it between
projects.

## `main.rs`

Start PHP as in [Custom SAPI](./custom_sapi.md). Pass the module of your crate
to `php_module_startup`, so PHP registers it like a bundled extension:

```rust,ignore
use ext_php_rs::builders::SapiBuilder;
use ext_php_rs::sapi::{self, ext_php_rs_sapi_startup};
use ext_php_rs::ffi::{
    ZEND_RESULT_CODE_SUCCESS, php_module_startup, php_request_startup, sapi_startup,
};
use ext_php_rs::prelude::*;
use ext_php_rs::zend::try_catch_first;

#[php_function]
pub fn rust_hello(name: &str) -> String {
    format!("Hello {name}, from Rust!")
}

#[php_module]
pub fn module(module: ModuleBuilder) -> ModuleBuilder {
    module.function(wrap_function!(rust_hello))
}

fn main() {
    let mut sapi = SapiBuilder::new("my-app", "My App")
        .php_ini_ignore(1)
        .build()
        .unwrap();
    // SAFETY: this is the first PHP call, and `main` runs once. PHP copies
    // `sapi` and keeps no pointer to it. Its strings stay allocated until
    // `cleanup_sapi_allocations`, after `sapi_shutdown`. The request starts
    // only when the module started.
    unsafe {
        ext_php_rs_sapi_startup();
        sapi_startup(&raw mut sapi);
        assert_eq!(
            php_module_startup(&raw mut sapi, get_module()),
            ZEND_RESULT_CODE_SUCCESS
        );
        assert_eq!(php_request_startup(), ZEND_RESULT_CODE_SUCCESS);
    }

    // `try_catch_first` catches a PHP fatal error.
    let _ = try_catch_first(|| {
        sapi::eval("rust_hello('PHP')");       // "Hello PHP, from Rust!"
        sapi::eval("mb_strtoupper('héllo')");  // "HÉLLO"
        sapi::eval("extension_loaded('xml')"); // false
    });

    // Then shut PHP down, as in Custom SAPI.
}
```

`tests/php-binary` is a complete example, with the shutdown.

## Shared PHP extensions

The binary exports the PHP API, so it loads shared extensions like the `php`
command does. Build them with the `phpize` of the embedded PHP.
`PhpBinaryBuild::build` returns its install prefix and its php-src tree:

```rust,ignore
// build.rs
let php = ext_php_rs_build::PhpBinaryBuild::new().build().unwrap();
println!("cargo:rustc-env=PHP_PREFIX={}", php.prefix.display());
println!("cargo:rustc-env=PHP_SOURCE={}", php.source.display());
```

```sh
cp -R "$PHP_SOURCE/ext/calendar" calendar && cd calendar
"$PHP_PREFIX/bin/phpize"
./configure --with-php-config="$PHP_PREFIX/bin/php-config"
make # modules/calendar.so
```

Then load the extension with an `extension=` INI entry. Set the entries on the
SAPI module after `sapi_startup` and before `php_module_startup`:

```rust,ignore
let ini = c"extension=/path/to/calendar.so\n";
sapi_startup(&raw mut sapi);
sapi.ini_entries = ini.as_ptr().cast_mut();
php_module_startup(&raw mut sapi, get_module());

sapi::eval("cal_days_in_month(CAL_GREGORIAN, 2, 2024)"); // int(29)
```

## Limits

- The PHP built here must match the PHP that ext-php-rs builds against
  (`PHP_CONFIG`, else `php-config` on `PATH`). This means the same minor
  version, ZTS mode, debug mode and Zend options (`ZEND_*` in
  `php_config.h`). `PhpBinaryBuild` takes the modes, Zend signals and Zend
  timers from that `php-config`. It fails if another option differs.
- The bundled extensions link against the system libraries (`libxml2`,
  `openssl`, …). The binary then needs these libraries at run time.
- A shared extension must come from the same PHP version and configuration.
  Build it with the `phpize` of the embedded PHP, not of the system PHP.
- `PhpBinaryBuild` needs PHP 8.2 or later. The `sapi` feature only reads the
  headers of that `php-config`. That PHP needs no embed SAPI and no `libphp`.
- Windows and cross-compilation are not supported.
- `ext_php_rs_sapi_startup()` changes the signal handlers of the whole
  process. It ignores `SIGPIPE`, thus a write to a closed socket returns an
  error. Zend signals replace the handlers that PHP uses, for example
  `SIGPROF` for `max_execution_time`. Install your own handlers for other
  signals only.
