# INI Builder

When configuring a SAPI you may use `IniBuilder` to load INI settings as text.
This is useful for setting up configurations required by the SAPI capabilities.

PHP reads the text in `sapi.ini_entries` after `php.ini`, so it overrides
`php.ini`. A script can still change a setting with `ini_set()`, unless the
setting is `INI_SYSTEM`.

To apply _configurable_ defaults it is recommended to use a `sapi.ini_defaults`
callback instead, which will allow settings to be changed at runtime.

```rust,no_run,ignore
use ext_php_rs::builders::{IniBuilder, SapiBuilder};

# fn main() {
// Create a new IniBuilder instance.
let mut builder = IniBuilder::new();

builder.unquoted("log_errors", "1")?; // log_errors=1
builder.quoted("default_mimetype", "text/html")?; // default_mimetype="text/html"
builder.define("memory_limit=128M")?; // memory_limit=128M
builder.quoted("error_log", "a\nextension=x.so"); // Err(IniBuilderError::LineBreak)
builder.quoted("error_log", "${HOME}/php.log"); // Err(IniBuilderError::Quote)

// Prepend text as it is. No line break is added and nothing is checked.
builder.prepend("error_reporting=0\ndisplay_errors=1\n")?;

// Construct and start the SAPI.
let mut sapi = SapiBuilder::new("name", "pretty_name").build()
  .expect("should build SAPI");
unsafe { sapi_startup(&raw mut sapi) };

// Hand the INI entries to PHP before the engine starts.
sapi.ini_entries = builder.finish().as_ptr();
unsafe { php_module_startup(&raw mut sapi, get_module()) };
# }
```

`unquoted`, `quoted` and `define` refuse a line break, so each call adds one
directive. `quoted` also refuses `"` and `${`. `prepend` checks nothing: never
give it text that a user controls.

`sapi_startup` clears `ini_entries` before copying the module, so the
assignment has to happen between `sapi_startup` and `php_module_startup`, which
is where php-src's own SAPIs set it. The buffer stays owned by the `IniBuilder`.
Keep the builder alive for as long as PHP can start the module, so also during
every restart of the module. `cleanup_sapi_allocations` does not free it.
