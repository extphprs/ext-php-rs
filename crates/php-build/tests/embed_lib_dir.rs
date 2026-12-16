//! Checks that `embed_lib_dir` finds `libphp` where the embed SAPI installs it.
#![cfg(unix)]

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use ext_php_rs_build::embed_lib_dir;

/// A `php-config` that answers `options` as `[option, output]` pairs, and shows its usage and
/// fails for any other option, as the real one does.
fn php_config(name: &str, options: &[(&str, &str)]) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("php-config");

    let cases = options
        .iter()
        .map(|(option, output)| format!("{option}) echo \"{output}\";;\n"))
        .collect::<String>();
    fs::write(
        &path,
        format!(
            "#!/bin/sh\ncase \"$1\" in\n{cases}*) echo \"Usage: $0 [OPTION]\"; exit 1;;\nesac\n"
        ),
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[test]
fn php_8_4_gives_its_lib_dir() {
    let php_config = php_config(
        "php-8.4",
        &[("--prefix", "/opt/php"), ("--lib-dir", "/opt/php/lib64")],
    );

    assert_eq!(
        embed_lib_dir(&php_config).unwrap(),
        PathBuf::from("/opt/php/lib64")
    );
}

#[test]
fn php_before_8_4_installs_in_the_prefix() {
    // No `--lib-dir` before PHP 8.4.
    let php_config = php_config("php-8.3", &[("--prefix", "/opt/php")]);

    assert_eq!(
        embed_lib_dir(&php_config).unwrap(),
        PathBuf::from("/opt/php/lib")
    );
}

#[test]
fn php_config_without_a_prefix_is_an_error() {
    let php_config = php_config("no-prefix", &[("--prefix", "")]);

    let error = embed_lib_dir(&php_config).unwrap_err().to_string();
    assert!(error.ends_with("--prefix` gave no prefix"), "{error}");
}

#[test]
fn missing_php_config_is_an_error() {
    let missing = Path::new(env!("CARGO_TARGET_TMPDIR")).join("missing-php-config");

    let error = embed_lib_dir(&missing).unwrap_err().to_string();
    assert!(error.starts_with("Failed to run"), "{error}");
}
