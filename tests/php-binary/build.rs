fn main() {
    let php = ext_php_rs_build::PhpBinaryBuild::new()
        .extension("ctype")
        .extension("mbstring")
        .configure_arg("--disable-mbregex")
        .build()
        .expect("failed to build PHP");
    println!("cargo:rustc-env=PHP_BINARY_VERSION={}", php.version);
    println!("cargo:rustc-env=PHP_BINARY_PREFIX={}", php.prefix.display());
    println!("cargo:rustc-env=PHP_BINARY_SOURCE={}", php.source.display());
}
