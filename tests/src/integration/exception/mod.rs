use ext_php_rs::{
    prelude::*,
    types::{ZendCallable, ZendObject, Zval},
    zend::{ExecutorGlobals, ce},
};

#[php_class]
#[php(name = "Test\\TestException")]
#[php(extends(ce = ce::exception, stub = "\\Exception"))]
#[derive(Debug)]
pub struct TestException;

#[php_class]
#[php(name = "Test\\TestError")]
#[php(extends(ce = ce::error, stub = "\\Error"))]
pub struct TestError;

#[php_class]
#[php(name = "Test\\TestNewException")]
#[php(extends(ce = ce::exception, stub = "\\Exception"))]
pub struct TestNewException;

#[php_impl]
impl TestNewException {
    pub fn __construct() -> Self {
        Self
    }
}

#[php_class]
#[php(name = "Test\\TestFileException")]
#[php(extends(ce = ce::exception, stub = "\\Exception"))]
pub struct TestFileException {
    #[php(prop, flags = ext_php_rs::flags::PropertyFlags::Public)]
    file: String,
}

#[php_function]
pub fn throw_custom_exception() -> PhpResult<i32> {
    Err(PhpException::from_class::<TestException>(
        "Not good custom!".into(),
    ))
}

#[php_function]
pub fn throw_custom_error(message: String) -> PhpResult<()> {
    Err(PhpException::from_class::<TestError>(message))
}

#[php_function]
pub fn make_custom_exception() -> TestNewException {
    TestNewException
}

#[php_function]
pub fn make_file_exception() -> TestFileException {
    TestFileException {
        file: "index.js".into(),
    }
}

#[php_function]
pub fn throw_default_exception() -> PhpResult<i32> {
    Err(PhpException::from_message("Not good!".into()))
}

#[php_function]
pub fn call_throwing_callable(call: ZendCallable) -> PhpResult<()> {
    call.try_call(vec![])?;

    Ok(())
}

#[php_function]
pub fn throw_over_pending_exception(call: ZendCallable) {
    let _ = call.try_call(vec![]);
    PhpException::from_message("second".into()).throw();
}

#[php_function]
pub fn call_quietly(call: ZendCallable) -> bool {
    if call.try_call(vec![]).is_ok() {
        return true;
    }
    let exiting = ExecutorGlobals::get()
        .exception()
        .is_some_and(ZendObject::is_unwind_exit);
    if !exiting {
        ExecutorGlobals::clear_exception();
    }
    false
}

#[php_function]
pub fn pending_exit_kind(call: ZendCallable, kind: &mut Zval) -> PhpResult<()> {
    let _ = call.try_call(vec![]);
    let name = match ExecutorGlobals::get().exception() {
        None => "none",
        Some(ex) if ex.is_unwind_exit() => "unwind",
        #[cfg(php81)]
        Some(ex) if ex.is_graceful_exit() => "graceful",
        Some(_) => "exception",
    };
    kind.set_string(name, false)?;
    Ok(())
}

#[php_function]
#[php(sensitive(password))]
pub fn throw_with_password(user: String, password: String) -> PhpResult<()> {
    let _ = (user, password);
    Err(PhpException::from_message("bad credentials".into()))
}

#[php_class]
#[php(name = "Test\\TestCredentials")]
pub struct TestCredentials;

#[php_impl]
impl TestCredentials {
    #[php(sensitive(secret))]
    pub fn __construct(secret: String) -> PhpResult<Self> {
        let _ = secret;
        Err(PhpException::from_message("bad secret".into()))
    }
}

#[php_function]
pub fn throw_non_object() -> PhpResult<()> {
    ext_php_rs::exception::throw_object(Zval::new())?;

    Ok(())
}

#[php_function]
pub fn throw_interface_class() {
    PhpException::new("cannot instantiate".into(), 0, ce::throwable()).throw();
}

#[php_function]
pub fn throw_nul_message() {
    PhpException::from_message("before\0after".into()).throw();
}

pub fn build_module(builder: ModuleBuilder) -> ModuleBuilder {
    builder
        .class::<TestException>()
        .class::<TestError>()
        .class::<TestNewException>()
        .class::<TestFileException>()
        .class::<TestCredentials>()
        .function(wrap_function!(throw_custom_error))
        .function(wrap_function!(make_custom_exception))
        .function(wrap_function!(make_file_exception))
        .function(wrap_function!(throw_with_password))
        .function(wrap_function!(throw_default_exception))
        .function(wrap_function!(throw_custom_exception))
        .function(wrap_function!(call_throwing_callable))
        .function(wrap_function!(throw_over_pending_exception))
        .function(wrap_function!(call_quietly))
        .function(wrap_function!(pending_exit_kind))
        .function(wrap_function!(throw_non_object))
        .function(wrap_function!(throw_interface_class))
        .function(wrap_function!(throw_nul_message))
}

#[cfg(test)]
mod tests {
    #[test]
    fn exception_works() {
        assert!(crate::integration::test::run_php("exception/exception.php"));
    }

    #[test]
    fn exit_stays_pending() {
        let stderr = crate::integration::test::run_php_capturing_stderr("exception/exit.php");
        assert!(stderr.contains("kind: 'unwind'"), "{stderr}");
        assert!(!stderr.contains("after exit"), "{stderr}");
    }
}
