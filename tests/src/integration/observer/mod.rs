//! Integration tests for the Observer API (fcall, error, exception observers,
//! and `zend_extension` handler).

use ext_php_rs::builders::ModuleStartup;
use ext_php_rs::ffi;
use ext_php_rs::prelude::*;
use ext_php_rs::types::Zval;
use ext_php_rs::zend::{BacktraceFrame, ExecuteData, ModuleAllocations, ModuleEntry};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// Sizes of the PHP string that each observer builds on its next call, for
/// the tests of an observer at `memory_limit`.
static ALLOCATE: [AtomicUsize; 4] = [
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
];

#[php_function]
pub fn observer_test_allocate(observer: &str, size: usize) {
    let index = ["fcall", "error", "exception", "statement"]
        .iter()
        .position(|name| *name == observer)
        .expect("unknown observer");
    ALLOCATE[index].store(size, Ordering::Relaxed);
}

fn allocate(index: usize) {
    let size = ALLOCATE[index].swap(0, Ordering::Relaxed);
    if size > 0 {
        drop(ext_php_rs::types::ZendStr::new(vec![b'o'; size], false));
    }
}

// ============================================================================
// Function Call Observer Tests
// ============================================================================

/// Test observer that counts user function calls.
pub struct TestObserver {
    call_count: AtomicU64,
    end_count: AtomicU64,
}

impl TestObserver {
    fn new() -> Self {
        Self {
            call_count: AtomicU64::new(0),
            end_count: AtomicU64::new(0),
        }
    }

    fn get_call_count(&self) -> u64 {
        self.call_count.load(Ordering::Relaxed)
    }

    fn get_end_count(&self) -> u64 {
        self.end_count.load(Ordering::Relaxed)
    }
}

impl FcallObserver for TestObserver {
    fn should_observe(&self, info: &FcallInfo) -> bool {
        // Only observe user-defined functions, not internal PHP functions
        !info.is_internal
    }

    fn begin(&self, _execute_data: &ExecuteData) {
        allocate(0);
        self.call_count.fetch_add(1, Ordering::Relaxed);
    }

    fn end(&self, _execute_data: &ExecuteData, _retval: Option<&Zval>) {
        self.end_count.fetch_add(1, Ordering::Relaxed);
    }
}

// Static observer instance for testing (needed to access counts from PHP functions)
static OBSERVER: std::sync::OnceLock<TestObserver> = std::sync::OnceLock::new();

fn get_or_init_observer() -> &'static TestObserver {
    OBSERVER.get_or_init(TestObserver::new)
}

/// Get the current call count from the observer.
#[php_function]
pub fn observer_test_get_call_count() -> u64 {
    get_or_init_observer().get_call_count()
}

/// Get the current end count from the observer.
#[php_function]
pub fn observer_test_get_end_count() -> u64 {
    get_or_init_observer().get_end_count()
}

/// Reset the observer counters.
#[php_function]
pub fn observer_test_reset() {
    let observer = get_or_init_observer();
    observer.call_count.store(0, Ordering::Relaxed);
    observer.end_count.store(0, Ordering::Relaxed);
}

/// Wrapper observer that delegates to the static instance.
struct TestObserverWrapper;

impl FcallObserver for TestObserverWrapper {
    fn should_observe(&self, info: &FcallInfo) -> bool {
        get_or_init_observer().should_observe(info)
    }

    fn begin(&self, execute_data: &ExecuteData) {
        get_or_init_observer().begin(execute_data);
    }

    fn end(&self, execute_data: &ExecuteData, retval: Option<&Zval>) {
        get_or_init_observer().end(execute_data, retval);
    }
}

// ============================================================================
// Error Observer Tests
// ============================================================================

/// Test error observer that counts errors by type.
pub struct TestErrorObserver {
    error_count: AtomicU64,
    warning_count: AtomicU64,
    last_message: std::sync::RwLock<String>,
    last_file: std::sync::RwLock<String>,
    last_line: AtomicU64,
}

impl TestErrorObserver {
    fn new() -> Self {
        Self {
            error_count: AtomicU64::new(0),
            warning_count: AtomicU64::new(0),
            last_message: std::sync::RwLock::new(String::new()),
            last_file: std::sync::RwLock::new(String::new()),
            last_line: AtomicU64::new(0),
        }
    }

    fn get_error_count(&self) -> u64 {
        self.error_count.load(Ordering::Relaxed)
    }

    fn get_warning_count(&self) -> u64 {
        self.warning_count.load(Ordering::Relaxed)
    }

    fn get_last_message(&self) -> String {
        self.last_message.read().unwrap().clone()
    }

    fn get_last_file(&self) -> String {
        self.last_file.read().unwrap().clone()
    }

    fn get_last_line(&self) -> u64 {
        self.last_line.load(Ordering::Relaxed)
    }

    fn reset(&self) {
        self.error_count.store(0, Ordering::Relaxed);
        self.warning_count.store(0, Ordering::Relaxed);
        *self.last_message.write().unwrap() = String::new();
        *self.last_file.write().unwrap() = String::new();
        self.last_line.store(0, Ordering::Relaxed);
    }
}

impl ErrorObserver for TestErrorObserver {
    fn should_observe(&self, error_type: ErrorType) -> bool {
        (ErrorType::Warning | ErrorType::UserWarning).contains(error_type)
    }

    fn on_error(&self, error: &ErrorInfo) {
        allocate(1);
        if ErrorType::Warning.contains(error.error_type)
            || ErrorType::UserWarning.contains(error.error_type)
        {
            self.warning_count.fetch_add(1, Ordering::Relaxed);
        } else {
            self.error_count.fetch_add(1, Ordering::Relaxed);
        }

        *self.last_message.write().unwrap() = error.message.to_string();
        *self.last_file.write().unwrap() = error.filename.unwrap_or("").to_string();
        self.last_line
            .store(u64::from(error.lineno), Ordering::Relaxed);
    }
}

// Static error observer instance for testing
static ERROR_OBSERVER: std::sync::OnceLock<TestErrorObserver> = std::sync::OnceLock::new();

fn get_or_init_error_observer() -> &'static TestErrorObserver {
    ERROR_OBSERVER.get_or_init(TestErrorObserver::new)
}

/// Get the current error count from the error observer.
#[php_function]
pub fn error_observer_test_get_error_count() -> u64 {
    get_or_init_error_observer().get_error_count()
}

/// Get the current warning count from the error observer.
#[php_function]
pub fn error_observer_test_get_warning_count() -> u64 {
    get_or_init_error_observer().get_warning_count()
}

/// Get the last error message.
#[php_function]
pub fn error_observer_test_get_last_message() -> String {
    get_or_init_error_observer().get_last_message()
}

/// Get the last error file.
#[php_function]
pub fn error_observer_test_get_last_file() -> String {
    get_or_init_error_observer().get_last_file()
}

/// Get the last error line number.
#[php_function]
pub fn error_observer_test_get_last_line() -> u64 {
    get_or_init_error_observer().get_last_line()
}

/// Reset the error observer counters.
#[php_function]
pub fn error_observer_test_reset() {
    get_or_init_error_observer().reset();
}

/// Wrapper error observer that delegates to the static instance.
struct TestErrorObserverWrapper;

impl ErrorObserver for TestErrorObserverWrapper {
    fn should_observe(&self, error_type: ErrorType) -> bool {
        get_or_init_error_observer().should_observe(error_type)
    }

    fn on_error(&self, error: &ErrorInfo) {
        get_or_init_error_observer().on_error(error);
    }
}

// ============================================================================
// Exception Observer Tests
// ============================================================================

/// Test exception observer that tracks thrown exceptions.
pub struct TestExceptionObserver {
    exception_count: AtomicU64,
    last_class: std::sync::RwLock<String>,
    last_message: std::sync::RwLock<String>,
    last_file: std::sync::RwLock<String>,
    last_line: AtomicU64,
    last_code: std::sync::atomic::AtomicI64,
    last_backtrace: std::sync::RwLock<Vec<BacktraceFrame>>,
}

impl TestExceptionObserver {
    fn new() -> Self {
        Self {
            exception_count: AtomicU64::new(0),
            last_class: std::sync::RwLock::new(String::new()),
            last_message: std::sync::RwLock::new(String::new()),
            last_file: std::sync::RwLock::new(String::new()),
            last_line: AtomicU64::new(0),
            last_code: std::sync::atomic::AtomicI64::new(0),
            last_backtrace: std::sync::RwLock::new(Vec::new()),
        }
    }

    fn get_exception_count(&self) -> u64 {
        self.exception_count.load(Ordering::Relaxed)
    }

    fn get_last_class(&self) -> String {
        self.last_class.read().unwrap().clone()
    }

    fn get_last_message(&self) -> String {
        self.last_message.read().unwrap().clone()
    }

    fn get_last_file(&self) -> String {
        self.last_file.read().unwrap().clone()
    }

    fn get_last_line(&self) -> u64 {
        self.last_line.load(Ordering::Relaxed)
    }

    fn get_last_code(&self) -> i64 {
        self.last_code.load(Ordering::Relaxed)
    }

    fn get_last_backtrace(&self) -> std::sync::RwLockReadGuard<'_, Vec<BacktraceFrame>> {
        self.last_backtrace.read().unwrap()
    }

    fn reset(&self) {
        self.exception_count.store(0, Ordering::Relaxed);
        *self.last_class.write().unwrap() = String::new();
        *self.last_message.write().unwrap() = String::new();
        *self.last_file.write().unwrap() = String::new();
        self.last_line.store(0, Ordering::Relaxed);
        self.last_code.store(0, Ordering::Relaxed);
        self.last_backtrace.write().unwrap().clear();
    }
}

impl ExceptionObserver for TestExceptionObserver {
    fn on_exception(&self, exception: &ExceptionInfo) {
        allocate(2);
        self.exception_count.fetch_add(1, Ordering::Relaxed);
        self.last_class
            .write()
            .unwrap()
            .clone_from(&exception.class_name);
        *self.last_message.write().unwrap() = exception.message.clone().unwrap_or_default();
        *self.last_file.write().unwrap() = exception.file.clone().unwrap_or_default();
        self.last_line
            .store(u64::from(exception.line), Ordering::Relaxed);
        self.last_code.store(exception.code, Ordering::Relaxed);

        *self.last_backtrace.write().unwrap() = exception.backtrace().unwrap_or_default();
    }
}

// Static exception observer instance for testing
static EXCEPTION_OBSERVER: std::sync::OnceLock<TestExceptionObserver> = std::sync::OnceLock::new();

fn get_or_init_exception_observer() -> &'static TestExceptionObserver {
    EXCEPTION_OBSERVER.get_or_init(TestExceptionObserver::new)
}

/// Get the current exception count from the exception observer.
#[php_function]
pub fn exception_observer_test_get_count() -> u64 {
    get_or_init_exception_observer().get_exception_count()
}

/// Get the last exception class name.
#[php_function]
pub fn exception_observer_test_get_last_class() -> String {
    get_or_init_exception_observer().get_last_class()
}

/// Get the last exception message.
#[php_function]
pub fn exception_observer_test_get_last_message() -> String {
    get_or_init_exception_observer().get_last_message()
}

/// Get the last exception file.
#[php_function]
pub fn exception_observer_test_get_last_file() -> String {
    get_or_init_exception_observer().get_last_file()
}

/// Get the last exception line number.
#[php_function]
pub fn exception_observer_test_get_last_line() -> u64 {
    get_or_init_exception_observer().get_last_line()
}

/// Get the last exception code.
#[php_function]
pub fn exception_observer_test_get_last_code() -> i64 {
    get_or_init_exception_observer().get_last_code()
}

/// Reset the exception observer counters.
#[php_function]
pub fn exception_observer_test_reset() {
    get_or_init_exception_observer().reset();
}

/// Get the last exception backtrace depth.
#[php_function]
pub fn exception_observer_test_get_backtrace_depth() -> u64 {
    get_or_init_exception_observer().get_last_backtrace().len() as u64
}

/// Get the last exception backtrace function names as a comma-separated string.
#[php_function]
pub fn exception_observer_test_get_backtrace_functions() -> String {
    get_or_init_exception_observer()
        .get_last_backtrace()
        .iter()
        .filter_map(|frame| frame.function.as_deref())
        .collect::<Vec<_>>()
        .join(",")
}

/// Get the last exception backtrace frames as `function:line` strings.
#[php_function]
pub fn exception_observer_test_get_backtrace_frames() -> Vec<String> {
    get_or_init_exception_observer()
        .get_last_backtrace()
        .iter()
        .map(|frame| {
            format!(
                "{}:{}",
                frame.function.as_deref().unwrap_or("{main}"),
                frame.line
            )
        })
        .collect()
}

/// Calls `ModuleStartup::startup` during a request and returns whether it
/// refused to run.
#[php_function]
pub fn observer_test_startup_outside_minit() -> bool {
    let built = <(ModuleEntry, ModuleStartup, ModuleAllocations)>::try_from(ModuleBuilder::new(
        "observer_test_late",
        "0",
    ));
    built.is_ok_and(|(_entry, startup, _allocations)| startup.startup(0, 0).is_err())
}

/// Wrapper exception observer that delegates to the static instance.
struct TestExceptionObserverWrapper;

impl ExceptionObserver for TestExceptionObserverWrapper {
    fn on_exception(&self, exception: &ExceptionInfo) {
        get_or_init_exception_observer().on_exception(exception);
    }
}

// ============================================================================
// Zend Extension Handler Tests
// ============================================================================

/// Shared state for the zend extension test handler.
#[allow(clippy::struct_field_names)] // every field counts a different hook invocation
struct ZendExtTestState {
    activate_count: AtomicU64,
    op_array_handler_count: AtomicU64,
    statement_count: AtomicU64,
    fcall_begin_count: AtomicU64,
    fcall_end_count: AtomicU64,
}

impl ZendExtTestState {
    fn new() -> Self {
        Self {
            activate_count: AtomicU64::new(0),
            op_array_handler_count: AtomicU64::new(0),
            statement_count: AtomicU64::new(0),
            fcall_begin_count: AtomicU64::new(0),
            fcall_end_count: AtomicU64::new(0),
        }
    }
}

static ZEND_EXT_STATE: std::sync::OnceLock<ZendExtTestState> = std::sync::OnceLock::new();

fn get_or_init_zend_ext_state() -> &'static ZendExtTestState {
    ZEND_EXT_STATE.get_or_init(ZendExtTestState::new)
}

/// Test handler that counts hook invocations via static state.
struct TestZendExtHandler;

impl ZendExtensionHandler for TestZendExtHandler {
    fn on_activate(&self) {
        get_or_init_zend_ext_state()
            .activate_count
            .fetch_add(1, Ordering::Relaxed);
    }

    fn on_op_array_compiled(&self, _op_array: &mut ffi::zend_op_array) {
        get_or_init_zend_ext_state()
            .op_array_handler_count
            .fetch_add(1, Ordering::Relaxed);
    }

    fn on_statement(&self, _execute_data: &ExecuteData) {
        allocate(3);
        get_or_init_zend_ext_state()
            .statement_count
            .fetch_add(1, Ordering::Relaxed);
    }

    fn on_fcall_begin(&self, _execute_data: &ExecuteData) {
        get_or_init_zend_ext_state()
            .fcall_begin_count
            .fetch_add(1, Ordering::Relaxed);
    }

    fn on_fcall_end(&self, _execute_data: &ExecuteData) {
        get_or_init_zend_ext_state()
            .fcall_end_count
            .fetch_add(1, Ordering::Relaxed);
    }
}

#[php_function]
pub fn zend_ext_test_get_activate_count() -> u64 {
    get_or_init_zend_ext_state()
        .activate_count
        .load(Ordering::Relaxed)
}

#[php_function]
pub fn zend_ext_test_get_op_array_handler_count() -> u64 {
    get_or_init_zend_ext_state()
        .op_array_handler_count
        .load(Ordering::Relaxed)
}

#[php_function]
pub fn zend_ext_test_get_statement_count() -> u64 {
    get_or_init_zend_ext_state()
        .statement_count
        .load(Ordering::Relaxed)
}

#[php_function]
pub fn zend_ext_test_get_fcall_begin_count() -> u64 {
    get_or_init_zend_ext_state()
        .fcall_begin_count
        .load(Ordering::Relaxed)
}

#[php_function]
pub fn zend_ext_test_get_fcall_end_count() -> u64 {
    get_or_init_zend_ext_state()
        .fcall_end_count
        .load(Ordering::Relaxed)
}

#[php_function]
pub fn zend_ext_test_reset_statement_count() {
    get_or_init_zend_ext_state()
        .statement_count
        .store(0, Ordering::Relaxed);
}

#[php_function]
pub fn zend_ext_test_reset_fcall_counts() {
    let state = get_or_init_zend_ext_state();
    state.fcall_begin_count.store(0, Ordering::Relaxed);
    state.fcall_end_count.store(0, Ordering::Relaxed);
}

// ============================================================================
// Module Builder
// ============================================================================

pub fn build_module(builder: ModuleBuilder) -> ModuleBuilder {
    // Register the fcall observer factory
    let builder = builder.fcall_observer(|| TestObserverWrapper);

    // Register the error observer factory
    let builder = builder.error_observer(|| TestErrorObserverWrapper);

    // Register the exception observer factory
    let builder = builder.exception_observer(|| TestExceptionObserverWrapper);

    // Register the zend extension handler via builder
    let builder = builder
        .zend_extension(|| TestZendExtHandler)
        .hook_op_array_compile()
        .hook_statements()
        .hook_fcalls()
        .finish();

    builder
        // Fcall observer functions
        .function(wrap_function!(observer_test_get_call_count))
        .function(wrap_function!(observer_test_get_end_count))
        .function(wrap_function!(observer_test_reset))
        .function(wrap_function!(observer_test_allocate))
        // Error observer functions
        .function(wrap_function!(error_observer_test_get_error_count))
        .function(wrap_function!(error_observer_test_get_warning_count))
        .function(wrap_function!(error_observer_test_get_last_message))
        .function(wrap_function!(error_observer_test_get_last_file))
        .function(wrap_function!(error_observer_test_get_last_line))
        .function(wrap_function!(error_observer_test_reset))
        // Exception observer functions
        .function(wrap_function!(exception_observer_test_get_count))
        .function(wrap_function!(exception_observer_test_get_last_class))
        .function(wrap_function!(exception_observer_test_get_last_message))
        .function(wrap_function!(exception_observer_test_get_last_file))
        .function(wrap_function!(exception_observer_test_get_last_line))
        .function(wrap_function!(exception_observer_test_get_last_code))
        .function(wrap_function!(exception_observer_test_reset))
        .function(wrap_function!(exception_observer_test_get_backtrace_depth))
        .function(wrap_function!(
            exception_observer_test_get_backtrace_functions
        ))
        .function(wrap_function!(exception_observer_test_get_backtrace_frames))
        .function(wrap_function!(observer_test_startup_outside_minit))
        // Zend extension handler functions
        .function(wrap_function!(zend_ext_test_get_activate_count))
        .function(wrap_function!(zend_ext_test_get_op_array_handler_count))
        .function(wrap_function!(zend_ext_test_get_statement_count))
        .function(wrap_function!(zend_ext_test_get_fcall_begin_count))
        .function(wrap_function!(zend_ext_test_get_fcall_end_count))
        .function(wrap_function!(zend_ext_test_reset_statement_count))
        .function(wrap_function!(zend_ext_test_reset_fcall_counts))
}

#[cfg(test)]
mod tests {
    #[test]
    fn observer_works() {
        assert!(crate::integration::test::run_php("observer/observer.php"));
    }

    #[test]
    fn error_observer_works() {
        assert!(crate::integration::test::run_php(
            "observer/error_observer.php"
        ));
    }

    #[test]
    fn exception_observer_works() {
        assert!(crate::integration::test::run_php(
            "observer/exception_observer.php"
        ));
    }

    #[test]
    fn startup_refused_outside_minit() {
        assert!(crate::integration::test::run_php(
            "observer/startup_outside_minit.php"
        ));
    }

    #[test]
    fn zend_extension_handler_works() {
        assert!(crate::integration::test::run_php(
            "observer/zend_extension.php"
        ));
    }
}
