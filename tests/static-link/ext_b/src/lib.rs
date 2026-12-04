use ext_php_rs::prelude::*;
use ext_php_rs::types::Zval;
use ext_php_rs::zend::{ExecuteData, FcallInfo, FcallObserver};

struct NoopObserver;

impl FcallObserver for NoopObserver {
    fn should_observe(&self, _info: &FcallInfo) -> bool {
        false
    }

    fn begin(&self, _execute_data: &ExecuteData) {}

    fn end(&self, _execute_data: &ExecuteData, _retval: Option<&Zval>) {}
}

#[php_function]
pub fn static_link_b_name() -> &'static str {
    "static_link_b"
}

#[php_function]
pub fn static_link_b_panic() {
    panic!("static_link_b panicked");
}

#[php_class]
pub struct StaticLinkB {
    count: i64,
}

#[php_impl]
impl StaticLinkB {
    pub fn __construct() -> Self {
        Self { count: 0 }
    }

    pub fn bump(&mut self) -> i64 {
        self.count += 1;
        self.count
    }
}

#[php_module]
pub fn module(module: ModuleBuilder) -> ModuleBuilder {
    module
        .fcall_observer(|| NoopObserver)
        .function(wrap_function!(static_link_b_name))
        .function(wrap_function!(static_link_b_panic))
        .class::<StaticLinkB>()
}
