use ext_php_rs::{php_eval, php_function, prelude::ModuleBuilder, wrap_function};

#[php_function]
pub fn test_php_eval_execute(code: &str) -> bool {
    php_eval::execute(code).is_ok()
}

pub fn build_module(builder: ModuleBuilder) -> ModuleBuilder {
    builder.function(wrap_function!(test_php_eval_execute))
}

#[cfg(test)]
mod tests {
    #[test]
    fn php_eval_works() {
        assert!(crate::integration::test::run_php("php_eval/php_eval.php"));
    }

    #[test]
    #[cfg(feature = "embed")]
    fn php_eval_works_embed() {
        crate::integration::test::run_php_embed("php_eval/php_eval.php");
    }

    #[test]
    fn php_eval_runs_from_a_shutdown_function() {
        let output = crate::integration::test::run_php_output("php_eval/shutdown.php");
        let stdout = String::from_utf8_lossy(&output.stdout);

        assert!(output.status.success(), "status: {}", output.status);
        assert_eq!(stdout, "shutdown ran");
    }
}
