//! Checks that `emit_rerun_if_changed` reruns a build script when PHP changes in place.

mod common;

use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

const BUILD_SCRIPT: &str = r#"
use std::{fs::OpenOptions, io::Write, path::Path};

fn main() {
    let php = Path::new(env!("CARGO_MANIFEST_DIR")).join("php");
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(php.join("runs"))
        .unwrap()
        .write_all(b"run\n")
        .unwrap();
    ext_php_rs_build::emit_rerun_if_changed([
        php.join("bin").join("php"),
        php.join("include"),
        php.join("missing"),
    ]);
}
"#;

fn scratch_crate(name: &str) -> PathBuf {
    let dir = common::scratch_crate(name, BUILD_SCRIPT);
    fs::create_dir_all(dir.join("php").join("bin")).unwrap();
    fs::create_dir_all(dir.join("php").join("include").join("main")).unwrap();
    fs::write(dir.join("php").join("bin").join("php"), "").unwrap();
    fs::write(
        dir.join("php")
            .join("include")
            .join("main")
            .join("php_config.h"),
        "",
    )
    .unwrap();
    dir
}

fn build(dir: &Path) -> usize {
    assert!(common::cargo_build(dir));
    fs::read_to_string(dir.join("php").join("runs"))
        .unwrap()
        .lines()
        .count()
}

fn touch(path: &Path) {
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(SystemTime::now())
        .unwrap();
}

#[test]
fn skips_missing_paths() {
    let dir = scratch_crate("rerun_skips_missing");
    assert_eq!(build(&dir), 1);
    assert_eq!(build(&dir), 1);
}

#[test]
fn reruns_when_a_header_changes() {
    let dir = scratch_crate("rerun_on_header");
    assert_eq!(build(&dir), 1);
    touch(
        &dir.join("php")
            .join("include")
            .join("main")
            .join("php_config.h"),
    );
    assert_eq!(build(&dir), 2);
}

#[test]
fn reruns_when_the_php_binary_changes() {
    let dir = scratch_crate("rerun_on_binary");
    assert_eq!(build(&dir), 1);
    touch(&dir.join("php").join("bin").join("php"));
    assert_eq!(build(&dir), 2);
}
