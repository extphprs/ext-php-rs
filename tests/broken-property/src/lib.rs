//! An extension whose class declares a property with the name of a typed
//! property of its parent class. Loading it must make PHP refuse the module.
#![cfg_attr(windows, feature(abi_vectorcall))]
#![allow(missing_docs)]

use ext_php_rs::prelude::*;
use ext_php_rs::zend::ce;

#[php_class]
#[php(extends(ce = ce::exception, stub = "\\Exception"))]
pub struct FileException {
    #[php(prop)]
    file: String,
}

#[php_module]
pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
    module.class::<FileException>()
}
