use std::{
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail};
use ext_php_rs_build::{PHPBuild, find_executable, path_from_env};

use crate::PHPProvider;

pub struct Provider {
    php_config: PathBuf,
    includes: Vec<PathBuf>,
    build: PHPBuild,
}

impl Provider {
    /// Runs `php-config` with one argument, returning the stdout.
    fn php_config(php_config: &Path, arg: &str) -> Result<String> {
        let cmd = Command::new(php_config)
            .arg(arg)
            .output()
            .context("Failed to run `php-config`")?;
        let stdout = String::from_utf8_lossy(&cmd.stdout);
        if !cmd.status.success() {
            let stderr = String::from_utf8_lossy(&cmd.stderr);
            bail!("Failed to run `php-config`: {stdout} {stderr}");
        }
        Ok(stdout.to_string())
    }

    fn find_bin() -> Result<PathBuf> {
        // If path is given via env, it takes priority.
        if let Some(path) = path_from_env("PHP_CONFIG") {
            if !path.try_exists()? {
                // If path was explicitly given and it can't be found, this is a hard error
                bail!("php-config executable not found at {}", path.display());
            }
            return Ok(path);
        }
        find_executable("php-config").with_context(|| {
            "Could not find `php-config` executable. \
            Please ensure `php-config` is in your PATH or the \
            `PHP_CONFIG` environment variable is set."
        })
    }
}

impl PHPProvider for Provider {
    fn new() -> Result<Self> {
        let php_config = Self::find_bin()?;
        let includes: Vec<PathBuf> = Self::php_config(&php_config, "--includes")?
            .split_whitespace()
            .map(|s| s.trim_start_matches("-I"))
            .map(PathBuf::from)
            .collect();
        let build = PHPBuild::from_headers(&includes)?;
        Ok(Self {
            php_config,
            includes,
            build,
        })
    }

    fn build(&self) -> PHPBuild {
        self.build
    }

    fn get_includes(&self) -> Result<Vec<PathBuf>> {
        Ok(self.includes.clone())
    }

    fn rerun_paths(&self) -> Vec<PathBuf> {
        let mut paths = self.includes.clone();
        paths.push(self.php_config.clone());
        paths
    }

    fn get_defines(&self) -> Result<Vec<(&'static str, &'static str)>> {
        let mut defines = vec![];
        if self.build.zts {
            defines.push(("ZTS", "1"));
        }
        Ok(defines)
    }

    fn print_extra_link_args(&self) -> Result<()> {
        #[cfg(feature = "embed")]
        {
            // `libphp` may be outside the directories the linker searches, as in a PHP
            // built with `--prefix`.
            let lib_dir = ext_php_rs_build::embed_lib_dir(&self.php_config)?;
            println!("cargo:rustc-link-search=native={}", lib_dir.display());
            println!("cargo:rustc-link-lib=php");
        }

        Ok(())
    }
}
