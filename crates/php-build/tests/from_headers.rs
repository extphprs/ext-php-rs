//! Checks that `PHPBuild::from_headers` reads the same PHP build as `php -i`.
#![cfg(unix)]

mod common;

const BUILD_SCRIPT: &str = r#"
use std::process::Command;

use ext_php_rs_build::{PHPBuild, PHPInfo, find_php};

fn main() {
    let php_config = std::env::var_os("PHP_CONFIG").unwrap_or_else(|| "php-config".into());
    let includes = Command::new(php_config).arg("--includes").output().unwrap().stdout;
    let includes = String::from_utf8(includes).unwrap();
    let from_headers =
        PHPBuild::from_headers(includes.split_whitespace().map(|i| i.trim_start_matches("-I")))
            .unwrap();
    let from_info = PHPBuild::from_info(&PHPInfo::get(&find_php().unwrap()).unwrap()).unwrap();
    assert_eq!(from_headers, from_info);
}
"#;

#[test]
fn reads_the_same_build_as_php_info() {
    let dir = common::scratch_crate("from_headers", BUILD_SCRIPT);
    assert!(common::cargo_build(&dir));
}
