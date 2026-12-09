use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use ext_php_rs::{
    boxed::ZBox,
    ffi,
    prelude::*,
    types::ZendHashTable,
    zend::{ExecutorGlobals, ProcessGlobals},
};

type InterruptFunction = unsafe extern "C" fn(*mut ffi::zend_execute_data);

static INTERRUPTS: AtomicU32 = AtomicU32::new(0);
static PREVIOUS_INTERRUPT: OnceLock<Option<InterruptFunction>> = OnceLock::new();

unsafe extern "C" fn count_interrupt(execute_data: *mut ffi::zend_execute_data) {
    INTERRUPTS.fetch_add(1, Ordering::Relaxed);
    if let Some(Some(previous)) = PREVIOUS_INTERRUPT.get() {
        // SAFETY: the engine passes the frame it would have passed to the
        // handler that was installed before this one.
        unsafe { previous(execute_data) };
    }
}

#[php_function]
pub fn test_interrupt_install_counter() {
    // SAFETY: the engine reads `zend_interrupt_function` only on this thread,
    // between opcodes, so nothing reads it while it changes.
    unsafe {
        PREVIOUS_INTERRUPT.get_or_init(|| ffi::zend_interrupt_function);
        ffi::zend_interrupt_function = Some(count_interrupt);
    }
}

#[php_function]
pub fn test_interrupt_request(cancel: bool) {
    let mut globals = ExecutorGlobals::get_mut();
    globals.request_interrupt();
    if cancel {
        globals.cancel_interrupt();
    }
}

#[php_function]
pub fn test_interrupt_count() -> u32 {
    INTERRUPTS.load(Ordering::Relaxed)
}

#[php_function]
pub fn test_globals_http_get() -> ZBox<ZendHashTable> {
    ProcessGlobals::get().http_get_vars().unwrap().to_owned()
}

#[php_function]
pub fn test_globals_http_post() -> ZBox<ZendHashTable> {
    ProcessGlobals::get().http_post_vars().unwrap().to_owned()
}

#[php_function]
pub fn test_globals_http_cookie() -> ZBox<ZendHashTable> {
    ProcessGlobals::get().http_cookie_vars().unwrap().to_owned()
}

#[php_function]
pub fn test_globals_http_server() -> ZBox<ZendHashTable> {
    ProcessGlobals::get().http_server_vars().unwrap().to_owned()
}

#[php_function]
pub fn test_globals_http_request() -> ZBox<ZendHashTable> {
    ProcessGlobals::get()
        .http_request_vars()
        .unwrap()
        .unwrap()
        .to_owned()
}

#[php_function]
pub fn test_globals_http_files() -> ZBox<ZendHashTable> {
    ProcessGlobals::get().http_files_vars().unwrap().to_owned()
}

pub fn build_module(builder: ModuleBuilder) -> ModuleBuilder {
    builder
        .function(wrap_function!(test_globals_http_get))
        .function(wrap_function!(test_globals_http_post))
        .function(wrap_function!(test_globals_http_cookie))
        .function(wrap_function!(test_globals_http_server))
        .function(wrap_function!(test_globals_http_request))
        .function(wrap_function!(test_globals_http_files))
        .function(wrap_function!(test_interrupt_install_counter))
        .function(wrap_function!(test_interrupt_request))
        .function(wrap_function!(test_interrupt_count))
}

#[cfg(test)]
mod tests {
    #[test]
    fn globals_works() {
        assert!(crate::integration::test::run_php("globals/globals.php"));
    }

    #[test]
    fn cancelled_interrupt_does_not_fire() {
        assert!(crate::integration::test::run_php("globals/interrupt.php"));
    }
}
