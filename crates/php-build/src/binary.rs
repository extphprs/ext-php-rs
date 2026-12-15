//! Ship PHP inside a Rust binary.
//!
//! Call [`PhpBinaryBuild`] from the `build.rs` of a binary crate that uses
//! ext-php-rs with the `embed` feature. It downloads php-src, compiles it as a
//! static library (`--enable-embed=static`) with the PHP extensions you
//! choose, and tells cargo to link it. The binary exports the PHP API, so it can
//! also load shared PHP extensions with `extension=`.
//!
//! ```rust,no_run
//! // build.rs
//! ext_php_rs_build::PhpBinaryBuild::new()
//!     .extension("mbstring")
//!     .configure_arg("--disable-mbregex")
//!     .build()
//!     .expect("failed to build PHP");
//! ```
//!
//! ext-php-rs reads the PHP headers from `php-config` (`PHP_CONFIG`, else
//! `PATH`) before this build script runs. So the PHP built here must have the
//! same minor version, ZTS mode, debug mode and Zend options. The version
//! defaults to the version of that `php-config`, and the modes and Zend options
//! always follow it.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::{PHPBuild, find_executable, path_from_env};
use anyhow::{Context, Result, bail};

/// Extensions whose configure switch is `--with-<name>` instead of
/// `--enable-<name>`.
const WITH_EXTENSIONS: &[&str] = &[
    "bz2",
    "curl",
    "ffi",
    "gettext",
    "gmp",
    "iconv",
    "openssl",
    "password-argon2",
    "pdo-mysql",
    "pdo-pgsql",
    "pdo-sqlite",
    "pgsql",
    "readline",
    "sodium",
    "sqlite3",
    "xsl",
    "zip",
    "zlib",
];

/// The `configure` switches that change the Zend headers, with the define
/// they set in `main/php_config.h`.
const ZEND_SWITCHES: &[(&str, &str)] = &[
    ("ZEND_SIGNALS", "zend-signals"),
    ("ZEND_MAX_EXECUTION_TIMERS", "zend-max-execution-timers"),
];

/// Where the php-src sources come from.
#[derive(Debug, Clone)]
enum Source {
    /// Download the release tarball from php.net.
    Release,
    /// Use an extracted php-src tree.
    Dir(PathBuf),
}

/// Builds PHP as a static library and links it into the current crate.
#[derive(Debug, Clone)]
#[must_use]
pub struct PhpBinaryBuild {
    version: Option<String>,
    source: Source,
    configure_args: Vec<String>,
    cache_dir: Option<PathBuf>,
}

impl Default for PhpBinaryBuild {
    fn default() -> Self {
        Self::new()
    }
}

/// The result of [`PhpBinaryBuild::build`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct PhpInstall {
    /// The install prefix of the built PHP.
    pub prefix: PathBuf,
    /// The `php-config` of the built PHP.
    pub php_config: PathBuf,
    /// The PHP version, such as `8.5.1`.
    pub version: String,
    /// The php-src tree, for example to build shared extensions with `phpize`.
    pub source: PathBuf,
}

impl PhpBinaryBuild {
    /// Starts a build with no extra extension.
    ///
    /// php-src is configured with `--disable-all`, so only the extensions
    /// that PHP always compiles in (Core, standard, SPL, pcre, date, hash,
    /// json, random, Reflection…) are present.
    pub fn new() -> Self {
        Self {
            version: None,
            source: Source::Release,
            configure_args: Vec::new(),
            cache_dir: None,
        }
    }

    /// Sets the PHP version to download, such as `8.4.16`.
    ///
    /// Defaults to the version of the `php-config` that ext-php-rs uses. The
    /// minor version must be the same.
    pub fn version(mut self, version: impl Into<String>) -> Self {
        self.version = Some(version.into());
        self
    }

    /// Uses an extracted php-src tree instead of downloading a release.
    ///
    /// The tree needs a `configure` script: run `./buildconf` in a git
    /// checkout first. The build is cached by path: run `cargo clean` after
    /// you change the tree.
    pub fn source_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.source = Source::Dir(dir.into());
        self
    }

    /// Compiles a bundled PHP extension into the binary, such as `mbstring`.
    ///
    /// Use [`PhpBinaryBuild::configure_arg`] for extensions that need options.
    pub fn extension(mut self, name: &str) -> Self {
        self.configure_args.push(configure_switch(name));
        self
    }

    /// Passes a raw argument to php-src's `configure`, such as
    /// `--disable-mbregex`.
    pub fn configure_arg(mut self, arg: impl Into<String>) -> Self {
        self.configure_args.push(arg.into());
        self
    }

    /// Sets the directory where PHP is downloaded and built.
    ///
    /// Defaults to `$EXT_PHP_RS_BINARY_CACHE`, else `<target>/ext-php-rs-binary`.
    /// A build with the same version and options is reused.
    pub fn cache_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.cache_dir = Some(dir.into());
        self
    }

    /// Builds PHP if needed and prints the cargo instructions to link it.
    ///
    /// # Errors
    ///
    /// Returns an error if a tool fails (`curl`, `tar`, `configure`, `make`),
    /// if the target is Windows or another machine, or if the built PHP does
    /// not match the PHP that ext-php-rs uses.
    pub fn build(self) -> Result<PhpInstall> {
        println!("cargo:rerun-if-env-changed=PHP_CONFIG");
        println!("cargo:rerun-if-env-changed=PATH");
        println!("cargo:rerun-if-env-changed=EXT_PHP_RS_BINARY_CACHE");

        if env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
            bail!("PhpBinaryBuild does not support Windows");
        }
        if env::var("TARGET").ok() != env::var("HOST").ok() {
            bail!("PhpBinaryBuild does not support cross-compilation");
        }

        let reference = reference_php()?;
        let version = self
            .version
            .clone()
            .unwrap_or_else(|| reference.version.clone());
        if minor_version(&version) != minor_version(&reference.version) {
            bail!(
                "ext-php-rs builds against PHP {} ({}), but PHP {version} was requested. \
                 Set `PHP_CONFIG` to a PHP {version}",
                reference.version,
                reference.php_config.display(),
            );
        }

        let mut configure_args = vec![
            "--enable-embed=static".to_owned(),
            "--disable-all".to_owned(),
            // PHP 8.6 links the CLI objects into libphp, so it fails with
            // `--disable-cli`.
            "--disable-cgi".to_owned(),
            "--disable-phpdbg".to_owned(),
            "--without-pear".to_owned(),
        ];
        if reference.build.zts {
            configure_args.push("--enable-zts".to_owned());
        }
        if reference.build.debug {
            configure_args.push("--enable-debug".to_owned());
        }
        configure_args.extend(zend_switches(&reference.zend));
        configure_args.extend(self.configure_args.iter().cloned());

        let cache = match &self.cache_dir {
            Some(dir) => dir.clone(),
            None => default_cache_dir()?,
        };
        fs::create_dir_all(&cache)?;
        let key = {
            let mut hasher = DefaultHasher::new();
            version.hash(&mut hasher);
            configure_args.hash(&mut hasher);
            if let Source::Dir(dir) = &self.source {
                dir.hash(&mut hasher);
            }
            format!("php-{version}-{:016x}", hasher.finish())
        };
        let build_root = cache.join(&key);
        let prefix = build_root.join("install");
        let php_config = prefix.join("bin").join("php-config");

        let source = {
            // Another build script can use the same cache, for example through
            // `EXT_PHP_RS_BINARY_CACHE`.
            let lock = fs::File::create(cache.join(format!("{key}.lock")))?;
            lock.lock()?;
            let source = match &self.source {
                Source::Dir(dir) => absolute(dir)?,
                Source::Release => fetch_release(&cache, &version)?,
            };
            // Written after `make install`: an interrupted build has no stamp.
            let stamp = build_root.join("complete");
            if !stamp.exists() {
                compile(&source, &build_root, &prefix, &configure_args).with_context(|| {
                    format!("failed to build PHP {version} in {}", build_root.display())
                })?;
                fs::write(&stamp, "")?;
            }
            source
        };

        let built_includes = includes(&php_config)?;
        let built = PHPBuild::from_headers(built_includes.clone())?;
        check_matches(&reference, built, &zend_config(&built_includes)?)?;

        println!(
            "cargo:rustc-link-search=native={}",
            prefix.join("lib").display()
        );
        // A shared extension calls PHP functions that the binary itself may
        // not use: keep all of libphp, and export its symbols.
        println!("cargo:rustc-link-lib=static:+whole-archive=php");
        println!("cargo:rustc-link-arg-bins=-rdynamic");
        let flags = format!(
            "{} {}",
            php_config_output(&php_config, "--ldflags")?,
            php_config_output(&php_config, "--libs")?
        );
        for instruction in link_instructions(&flags) {
            println!("{instruction}");
        }

        Ok(PhpInstall {
            prefix,
            php_config,
            version,
            source,
        })
    }
}

/// The configure switch that enables the bundled extension `name`.
fn configure_switch(name: &str) -> String {
    let name = name.replace('_', "-");
    let switch = if WITH_EXTENSIONS.contains(&name.as_str()) {
        "with"
    } else {
        "enable"
    };
    format!("--{switch}-{name}")
}

/// The cargo instructions for the `-L` and `-l` flags of `php-config`.
fn link_instructions(flags: &str) -> Vec<String> {
    flags
        .split_whitespace()
        .filter_map(|flag| {
            if let Some(lib) = flag.strip_prefix("-l") {
                Some(format!("cargo:rustc-link-lib={lib}"))
            } else {
                flag.strip_prefix("-L")
                    .map(|dir| format!("cargo:rustc-link-search=native={dir}"))
            }
        })
        .collect()
}

/// The `configure` switches that give the Zend options of `reference`.
fn zend_switches(reference: &BTreeMap<String, String>) -> Vec<String> {
    ZEND_SWITCHES
        .iter()
        .map(|(define, switch)| {
            if reference.contains_key(*define) {
                format!("--enable-{switch}")
            } else {
                format!("--disable-{switch}")
            }
        })
        .collect()
}

/// The `ZEND_*` defines of a `php_config.h`.
fn zend_defines(php_config_h: &str) -> BTreeMap<String, String> {
    php_config_h
        .lines()
        .filter_map(|line| {
            let mut words = line.strip_prefix("#define ")?.split_whitespace();
            let name = words.next().filter(|name| name.starts_with("ZEND_"))?;
            Some((name.to_owned(), words.collect::<Vec<_>>().join(" ")))
        })
        .collect()
}

fn zend_config(includes: &[PathBuf]) -> Result<BTreeMap<String, String>> {
    let header = includes
        .iter()
        .map(|dir| dir.join("main").join("php_config.h"))
        .find(|header| header.exists())
        .context("could not find `main/php_config.h` in the PHP includes")?;
    Ok(zend_defines(&fs::read_to_string(header)?))
}

/// `8.4.16` -> `8.4`.
fn minor_version(version: &str) -> &str {
    version
        .match_indices('.')
        .nth(1)
        .map_or(version, |(i, _)| &version[..i])
}

/// The PHP that ext-php-rs builds against.
struct Reference {
    php_config: PathBuf,
    version: String,
    build: PHPBuild,
    zend: BTreeMap<String, String>,
}

fn reference_php() -> Result<Reference> {
    let php_config = match path_from_env("PHP_CONFIG") {
        Some(path) => path,
        None => find_executable("php-config").context(
            "could not find `php-config`, which ext-php-rs also needs: set `PHP_CONFIG`",
        )?,
    };
    let version = php_config_output(&php_config, "--version")?;
    let includes = includes(&php_config)?;
    crate::emit_rerun_if_changed(includes.iter().chain([&php_config]));
    let zend = zend_config(&includes)?;
    let build = PHPBuild::from_headers(includes)?;
    Ok(Reference {
        php_config,
        version,
        build,
        zend,
    })
}

fn check_matches(
    reference: &Reference,
    built: PHPBuild,
    built_zend: &BTreeMap<String, String>,
) -> Result<()> {
    if reference.build.api_version != built.api_version
        || reference.build.zts != built.zts
        || reference.build.debug != built.debug
    {
        bail!(
            "ext-php-rs builds against {} (API {}, ZTS {}, debug {}), but the embedded PHP is API {}, ZTS {}, debug {}. \
             Set `PHP_CONFIG` to a PHP with the same version and modes",
            reference.php_config.display(),
            reference.build.api_version,
            reference.build.zts,
            reference.build.debug,
            built.api_version,
            built.zts,
            built.debug,
        );
    }
    let differences = zend_differences(&reference.zend, built_zend);
    if !differences.is_empty() {
        bail!(
            "the embedded PHP and the PHP of ext-php-rs ({}) have different Zend options: {}. \
             Change the `configure` arguments, or set `PHP_CONFIG` to a PHP with the same options",
            reference.php_config.display(),
            differences.join(", "),
        );
    }
    Ok(())
}

/// The `ZEND_*` defines that differ, as `NAME (reference -> built)`.
fn zend_differences(
    reference: &BTreeMap<String, String>,
    built: &BTreeMap<String, String>,
) -> Vec<String> {
    let value = |map: &BTreeMap<String, String>, name: &str| {
        map.get(name)
            .map_or_else(|| "undefined".to_owned(), Clone::clone)
    };
    reference
        .keys()
        .chain(built.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|name| reference.get(*name) != built.get(*name))
        .map(|name| {
            format!(
                "{name} ({} -> {})",
                value(reference, name),
                value(built, name)
            )
        })
        .collect()
}

fn default_cache_dir() -> Result<PathBuf> {
    if let Some(dir) = path_from_env("EXT_PHP_RS_BINARY_CACHE") {
        return Ok(dir);
    }
    let out_dir =
        path_from_env("OUT_DIR").context("`OUT_DIR` is not set: call this from a build script")?;
    let target = target_dir(&out_dir).with_context(|| {
        format!(
            "could not find the target directory of {}: call `cache_dir`",
            out_dir.display()
        )
    })?;
    Ok(target.join("ext-php-rs-binary"))
}

/// The directory above the profile directory (`debug`, `release`…) that holds
/// `out_dir`. Cargo puts `OUT_DIR` at `<profile>/build/<pkg>-<hash>/out`, or at
/// `<profile>/build/<pkg>/<hash>/out` in its newer layout.
fn target_dir(out_dir: &Path) -> Option<&Path> {
    let build = out_dir.ancestors().find(|dir| {
        dir.file_name().is_some_and(|name| name == "build")
            && dir
                .parent()
                .is_some_and(|profile| profile.join(".cargo-lock").is_file())
    })?;
    build.parent()?.parent()
}

fn fetch_release(cache: &Path, version: &str) -> Result<PathBuf> {
    let src = cache.join(format!("php-{version}"));
    if src.join("configure").exists() {
        return Ok(src);
    }
    if src.exists() {
        // A tree without `configure` is incomplete, for example after a cache
        // tool restored only part of it.
        fs::remove_dir_all(&src)?;
    }
    let tarball = cache.join(format!("php-{version}.tar.xz"));
    if !tarball.exists() {
        let url = format!("https://www.php.net/distributions/php-{version}.tar.xz");
        let partial = tarball.with_extension("part");
        run(Command::new("curl")
            .args(["-fsSL", "-o"])
            .arg(&partial)
            .arg(&url))
        .with_context(|| format!("failed to download {url}"))?;
        fs::rename(&partial, &tarball)?;
    }
    // Extract next to the cache, then rename: an interrupted `tar` must not
    // leave a tree that looks complete.
    let staging = cache.join(format!(".php-{version}.extract"));
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    fs::create_dir_all(&staging)?;
    run(Command::new("tar")
        .arg("xf")
        .arg(&tarball)
        .arg("-C")
        .arg(&staging))?;
    fs::rename(staging.join(format!("php-{version}")), &src)?;
    fs::remove_dir_all(&staging)?;
    Ok(src)
}

fn compile(src: &Path, build_root: &Path, prefix: &Path, configure_args: &[String]) -> Result<()> {
    // An out-of-tree build keeps the source tree shared between configurations.
    let build_dir = build_root.join("build");
    for dir in [build_dir.as_path(), prefix] {
        if dir.exists() {
            fs::remove_dir_all(dir)?;
        }
    }
    fs::create_dir_all(&build_dir)?;

    run(Command::new(src.join("configure"))
        .current_dir(&build_dir)
        .arg(format!("--prefix={}", prefix.display()))
        .args(configure_args))?;

    let jobs = env::var("NUM_JOBS").unwrap_or_else(|_| "1".to_owned());
    run(Command::new("make")
        .current_dir(&build_dir)
        .arg(format!("-j{jobs}")))?;
    run(Command::new("make").current_dir(&build_dir).arg("install"))?;
    Ok(())
}

fn includes(php_config: &Path) -> Result<Vec<PathBuf>> {
    Ok(php_config_output(php_config, "--includes")?
        .split_whitespace()
        .map(|s| PathBuf::from(s.trim_start_matches("-I")))
        .collect())
}

fn php_config_output(php_config: &Path, arg: &str) -> Result<String> {
    let output = Command::new(php_config)
        .arg(arg)
        .output()
        .with_context(|| format!("failed to run {}", php_config.display()))?;
    if !output.status.success() {
        bail!(
            "{} {arg} failed: {}",
            php_config.display(),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn absolute(path: &Path) -> Result<PathBuf> {
    if path.is_absolute() {
        return Ok(path.to_owned());
    }
    let root = path_from_env("CARGO_MANIFEST_DIR").context("`CARGO_MANIFEST_DIR` is not set")?;
    Ok(root.join(path))
}

fn run(cmd: &mut Command) -> Result<()> {
    // Cargo reads the build script's stdout for instructions: send the tool
    // logs to stderr, which cargo shows when the build fails.
    let status = cmd
        .stdout(Stdio::from(std::io::stderr()))
        .status()
        .with_context(|| format!("failed to start {cmd:?}"))?;
    if !status.success() {
        bail!("{cmd:?} failed with {status}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_use_their_configure_switch() {
        assert_eq!(configure_switch("mbstring"), "--enable-mbstring");
        assert_eq!(configure_switch("zlib"), "--with-zlib");
        assert_eq!(configure_switch("pdo_sqlite"), "--with-pdo-sqlite");
    }

    #[test]
    fn php_config_flags_become_link_instructions() {
        assert_eq!(
            link_instructions("-L/opt/ssl/lib -Wl,-O1  -lxml2 -lm"),
            [
                "cargo:rustc-link-search=native=/opt/ssl/lib",
                "cargo:rustc-link-lib=xml2",
                "cargo:rustc-link-lib=m",
            ]
        );
        assert_eq!(link_instructions(""), Vec::<String>::new());
    }

    #[test]
    fn zend_options_follow_the_reference() {
        let reference = zend_defines(
            "#define ZEND_DEBUG 0\n/* #undef ZEND_SIGNALS */\n#define ZEND_MAX_EXECUTION_TIMERS 1\n",
        );
        assert_eq!(
            zend_switches(&reference),
            [
                "--disable-zend-signals",
                "--enable-zend-max-execution-timers"
            ]
        );
    }

    #[test]
    fn zend_defines_ignore_other_defines() {
        let defines = zend_defines(
            "#define ZEND_DEBUG 0\n#define HAVE_STDIO_H 1\n/* #define ZEND_RC_DEBUG 1 */\n#define ZEND_FIBER_ASM 1\n",
        );
        assert_eq!(
            defines.into_iter().collect::<Vec<_>>(),
            [
                ("ZEND_DEBUG".to_owned(), "0".to_owned()),
                ("ZEND_FIBER_ASM".to_owned(), "1".to_owned()),
            ]
        );
    }

    #[test]
    fn zend_differences_name_each_define() {
        let reference = zend_defines("#define ZEND_DEBUG 0\n#define ZEND_FIBER_ASM 1\n");
        let built = zend_defines("#define ZEND_DEBUG 0\n#define ZEND_SIGNALS 1\n");
        assert_eq!(
            zend_differences(&reference, &built),
            [
                "ZEND_FIBER_ASM (1 -> undefined)",
                "ZEND_SIGNALS (undefined -> 1)"
            ]
        );
        assert_eq!(
            zend_differences(&reference, &reference),
            Vec::<String>::new()
        );
    }

    #[test]
    fn target_dir_is_above_the_profile() {
        let root = env::temp_dir().join(format!("ext-php-rs-target-dir-{}", std::process::id()));
        fs::create_dir_all(root.join("target/debug")).unwrap();
        fs::write(root.join("target/debug/.cargo-lock"), "").unwrap();
        let target = root.join("target");
        assert_eq!(
            target_dir(&root.join("target/debug/build/app-0123/out")),
            Some(target.as_path())
        );
        assert_eq!(
            target_dir(&root.join("target/debug/build/app/0123/out")),
            Some(target.as_path())
        );
        // A package named `build` in the newer layout.
        assert_eq!(
            target_dir(&root.join("target/debug/build/build/0123/out")),
            Some(target.as_path())
        );
        assert_eq!(target_dir(&root.join("elsewhere/out")), None);
        fs::remove_dir_all(root).unwrap();
    }

    // `PhpBinaryBuild` does not support Windows, whose `tar` may lack xz.
    #[cfg(unix)]
    #[test]
    fn fetch_release_replaces_an_incomplete_tree() {
        let cache = env::temp_dir().join(format!("ext-php-rs-fetch-{}", std::process::id()));
        let tree = cache.join("tree/php-8.5.0");
        fs::create_dir_all(&tree).unwrap();
        fs::write(tree.join("configure"), "").unwrap();
        run(Command::new("tar")
            .arg("cJf")
            .arg(cache.join("php-8.5.0.tar.xz"))
            .arg("-C")
            .arg(cache.join("tree"))
            .arg("php-8.5.0"))
        .unwrap();
        // A tree that a cache tool restored without its `configure`.
        fs::create_dir_all(cache.join("php-8.5.0/Zend")).unwrap();

        let src = fetch_release(&cache, "8.5.0").unwrap();

        assert!(src.join("configure").exists());
        assert!(!src.join("Zend").exists());
        fs::remove_dir_all(cache).unwrap();
    }

    #[test]
    fn minor_version_drops_the_patch() {
        assert_eq!(minor_version("8.4.16"), "8.4");
        assert_eq!(minor_version("8.5.0RC1"), "8.5");
        assert_eq!(minor_version("8.5"), "8.5");
    }
}
