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
pub fn static_link_d_name() -> &'static str {
    "static_link_d"
}

#[php_function]
pub fn static_link_d_panic() {
    panic!("static_link_d panicked");
}

#[php_class]
pub struct StaticLinkD {
    count: i64,
}

#[php_impl]
impl StaticLinkD {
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
        .function(wrap_function!(static_link_d_name))
        .function(wrap_function!(static_link_d_panic))
        .class::<StaticLinkD>()
}
