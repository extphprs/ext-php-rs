use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn tmp() -> &'static Path {
    Path::new(env!("CARGO_TARGET_TMPDIR"))
}

pub fn scratch_crate(name: &str, build_script: &str) -> PathBuf {
    let dir = tmp().join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n\n\
             [build-dependencies]\next-php-rs-build = {{ path = {:?} }}\n",
            env!("CARGO_MANIFEST_DIR")
        ),
    )
    .unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"),
        dir.join("Cargo.lock"),
    )
    .unwrap();
    fs::write(dir.join("build.rs"), build_script).unwrap();
    fs::write(dir.join("src").join("lib.rs"), "").unwrap();
    dir
}

pub fn cargo_build(dir: &Path) -> bool {
    Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args(["build", "--quiet", "--offline", "--target-dir"])
        .arg(tmp().join("scratch_target"))
        .current_dir(dir)
        .status()
        .unwrap()
        .success()
}
