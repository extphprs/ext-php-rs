use anyhow::{Context, Result as AResult, bail};
use cargo_metadata::CrateType;
use clap::Parser;
use std::{
    fs,
    path::{Path, PathBuf},
};

mod symbol_rename;

/// Generates the C glue required to statically link the extension into
/// php-src.
///
/// Writes a `config.m4`, a `php_<name>.h` header, a `<name>_glue.c` shim and
/// a copy of the static library (built with `crate-type = ["staticlib"]` and
/// `EXT_PHP_RS_STATIC_EXT=1`) into an output directory. Copy that directory to
/// `php-src/ext/<name>/`, then run
/// `./buildconf --force && ./configure --enable-<name>`.
///
/// The copy renames every symbol the library defines except
/// `<lib-name>_get_module`, so several extensions can be linked into one PHP
/// binary without sharing the Rust standard library or ext-php-rs state. On
/// macOS, pass `--weak-personality` to link more than three extensions. The
/// shim relies on `__attribute__((constructor))`, so gcc or clang is required.
#[derive(Parser)]
pub struct StaticGlue {
    /// Path to the Cargo manifest of the extension. Defaults to the manifest
    /// in the directory the command is called.
    #[arg(long)]
    manifest: Option<PathBuf>,
    /// Name used for the target library. Defaults to the library target name
    /// with dashes replaced by underscores. Must be a valid library name. Only
    /// affects the Rust symbols. Only use to skip `cargo metadata` call.
    #[arg(long)]
    lib_name: Option<String>,
    /// Path to the static library. Defaults to
    /// `<target-dir>/release/lib<lib-name>.a`.
    #[arg(long)]
    staticlib: Option<PathBuf>,
    /// Directory to write the glue files to. Defaults to `./<ext-name>/`.
    #[arg(short, long)]
    out: Option<PathBuf>,
    /// Name used for the php-src extension. Defaults to `<lib-name>` if
    /// provided, or the library target name with dashes replaced by
    /// underscores. Must be a valid C identifier. Only affects file and
    /// configure naming; the Rust symbols always come from the library target
    /// name.
    #[arg(long)]
    ext_name: Option<String>,
    /// Overwrite existing files in the output directory.
    #[arg(long)]
    force: bool,
    /// Keep the name of the Rust personality routine (`rust_eh_personality`)
    /// and make it weak, so all extensions in the binary share one copy. On
    /// macOS, the linker can't encode more than three personality routines in
    /// one binary ("Too many personality routines for compact unwind to
    /// encode").
    #[arg(long)]
    weak_personality: bool,
}

impl StaticGlue {
    pub fn handle(self) -> AResult<()> {
        let (lib_name, target_dir) = match self.lib_name {
            Some(lib_name) => (lib_name, PathBuf::from("target")),
            None => find_staticlib_target(self.manifest.as_deref())?,
        };
        let lib_name = lib_name.replace('-', "_");
        validate_ext_name(&lib_name)?;
        let ext_name = self.ext_name.unwrap_or_else(|| lib_name.clone());
        validate_ext_name(&ext_name)?;

        let staticlib = self
            .staticlib
            .unwrap_or_else(|| target_dir.join("release").join(format!("lib{lib_name}.a")));
        let archive = fs::read(&staticlib).with_context(|| {
            format!(
                "Failed to read {}. Build it first with `EXT_PHP_RS_STATIC_EXT=1 cargo build --release`, or pass `--staticlib`",
                staticlib.display()
            )
        })?;
        let archive = symbol_rename::isolate_archive(
            &archive,
            &format!("{lib_name}_get_module"),
            if self.weak_personality {
                &["rust_eh_personality"]
            } else {
                &[]
            },
            &format!(".{lib_name}"),
        )
        .with_context(|| format!("Failed to isolate the symbols of {}", staticlib.display()))?;

        let out_dir = self.out.unwrap_or_else(|| PathBuf::from(&ext_name));
        fs::create_dir_all(&out_dir)
            .with_context(|| format!("Failed to create output directory {}", out_dir.display()))?;

        let files = [
            (
                "config.m4".to_owned(),
                render_config_m4(&ext_name, &lib_name).into_bytes(),
            ),
            (
                format!("php_{ext_name}.h"),
                render_header(&ext_name).into_bytes(),
            ),
            (
                format!("{ext_name}_glue.c"),
                render_glue_c(&ext_name, &lib_name).into_bytes(),
            ),
            (format!("lib{lib_name}.a"), archive),
        ];

        for (name, content) in &files {
            let path = out_dir.join(name);
            if !self.force && path.exists() {
                bail!(
                    "{} already exists, pass `--force` to overwrite",
                    path.display()
                );
            }
            fs::write(&path, content)
                .with_context(|| format!("Failed to write {}", path.display()))?;
            println!("Wrote {}", path.display());
        }

        println!(
            "\nNext steps:\n\
             1. Copy the glue into php-src:\n\
             \x20  cp -r {out} /path/to/php-src/ext/{name}\n\
             2. Rebuild the configure script and enable the extension:\n\
             \x20  cd /path/to/php-src && ./buildconf --force && ./configure --enable-{name} <other flags>\n\
             Run `cargo php static-glue --force` again after each rebuild of lib{lib}.a.",
            out = out_dir.display(),
            name = ext_name,
            lib = lib_name,
        );

        Ok(())
    }
}

fn find_staticlib_target(manifest: Option<&Path>) -> AResult<(String, PathBuf)> {
    let mut cmd = cargo_metadata::MetadataCommand::new();
    if let Some(manifest) = manifest {
        cmd.manifest_path(manifest);
    }

    let meta = cmd
        .features(cargo_metadata::CargoOpt::AllFeatures)
        .exec()
        .context("Failed to call `cargo metadata`")?;

    let package = meta
        .root_package()
        .context("Failed to retrieve metadata about crate")?;

    let target = package
        .targets
        .iter()
        .find(|target| target.crate_types.contains(&CrateType::StaticLib))
        .context(
            "No `staticlib` library target was found. Add \"staticlib\" to `crate-type` in the [lib] section of Cargo.toml.",
        )?;

    Ok((target.name.clone(), meta.target_directory.clone().into()))
}

fn validate_ext_name(name: &str) -> AResult<()> {
    let mut chars = name.chars();
    let valid = chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !valid {
        bail!(
            "`{name}` is not a valid extension name: use lowercase letters, digits and underscores, not starting with a digit"
        );
    }
    Ok(())
}

fn render_header(name: &str) -> String {
    let upper = name.to_uppercase();
    format!(
        "/* Generated by `cargo php static-glue`. Do not edit. */\n\
         #ifndef PHP_{upper}_H\n\
         #define PHP_{upper}_H\n\
         \n\
         #include \"php.h\"\n\
         \n\
         extern zend_module_entry {name}_module_entry;\n\
         #define phpext_{name}_ptr &{name}_module_entry\n\
         \n\
         #endif /* PHP_{upper}_H */\n"
    )
}

fn render_glue_c(name: &str, symbol: &str) -> String {
    format!(
        "/* Generated by `cargo php static-glue`. Do not edit. */\n\
         #include \"php_{name}.h\"\n\
         \n\
         /* Exported by the Rust staticlib (#[php_module]). Crate-prefixed to\n\
         \x20\x20\x20avoid colliding with other extensions' get_module. */\n\
         extern zend_module_entry *{symbol}_get_module(void);\n\
         \n\
         zend_module_entry {name}_module_entry;\n\
         \n\
         __attribute__((constructor))\n\
         static void {name}_fill_module_entry(void) {{\n\
         \t{name}_module_entry = *{symbol}_get_module();\n\
         }}\n"
    )
}

fn render_config_m4(name: &str, lib_name: &str) -> String {
    let upper = name.to_uppercase();
    format!(
        "dnl Generated by `cargo php static-glue`. Do not edit.\n\
         PHP_ARG_ENABLE([{name}],\n\
         \x20 [whether to enable {name}],\n\
         \x20 [AS_HELP_STRING([--enable-{name}], [Enable the {name} Rust extension])],\n\
         \x20 [no])\n\
         \n\
         if test \"$PHP_{upper}\" != \"no\"; then\n\
         \x20 if test \"$ext_shared\" = \"yes\"; then\n\
         \x20   AC_MSG_ERROR([{name} only supports static linking; use --enable-{name} without =shared])\n\
         \x20 fi\n\
         \n\
         \x20 if test -z \"${upper}_RUST_LIB_DIR\"; then\n\
         \x20   {upper}_RUST_LIB_DIR=\"$abs_srcdir/ext/{name}\"\n\
         \x20 fi\n\
         \n\
         \x20 AC_MSG_CHECKING([for lib{lib_name}.a])\n\
         \x20 if test ! -f \"${upper}_RUST_LIB_DIR/lib{lib_name}.a\"; then\n\
         \x20   AC_MSG_ERROR([lib{lib_name}.a not found in ${upper}_RUST_LIB_DIR. Copy the output of cargo php static-glue there, or set {upper}_RUST_LIB_DIR.])\n\
         \x20 fi\n\
         \x20 AC_MSG_RESULT([${upper}_RUST_LIB_DIR/lib{lib_name}.a])\n\
         \n\
         \x20 PHP_ADD_LIBRARY_WITH_PATH([{lib_name}], [${upper}_RUST_LIB_DIR])\n\
         \x20 EXTRA_LIBS=\"$EXTRA_LIBS -lpthread -ldl -lm\"\n\
         \n\
         \x20 PHP_NEW_EXTENSION([{name}], [{name}_glue.c], [no])\n\
         fi\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_declares_module_entry_and_phpext_ptr() {
        insta::assert_snapshot!(render_header("my_ext"));
    }

    #[test]
    fn glue_copies_get_module_into_static_entry_before_main() {
        insta::assert_snapshot!(render_glue_c("my_ext", "my_ext"));
    }

    #[test]
    fn glue_symbol_prefix_comes_from_lib_target_not_ext_name() {
        insta::assert_snapshot!(render_glue_c("my_ext", "my_lib"));
    }

    #[test]
    fn config_m4_links_prebuilt_staticlib_and_registers_static_extension() {
        insta::assert_snapshot!(render_config_m4("my_ext", "my_lib"));
    }

    #[test]
    fn ext_name_rejects_invalid_c_identifiers() {
        assert!(validate_ext_name("my_ext2").is_ok());
        assert!(validate_ext_name("_ext").is_ok());
        assert!(validate_ext_name("2ext").is_err());
        assert!(validate_ext_name("my-ext").is_err());
        assert!(validate_ext_name("MyExt").is_err());
        assert!(validate_ext_name("").is_err());
    }
}
