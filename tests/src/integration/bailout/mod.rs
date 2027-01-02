//! Test for issue #537 - Rust destructors should be called when PHP bailout occurs.
//!
//! This test verifies that when PHP triggers a bailout (e.g., via `exit()`), Rust
//! destructors are properly called before the bailout is re-triggered.
//!
//! There are two mechanisms for ensuring cleanup:
//!
//! 1. `exit()`: since PHP 8.0 `exit()` is an unwind exception, not a `longjmp`, so the
//!    handler returns normally and regular Rust destructors run.
//!
//! 2. `BailoutGuard`: on a real bailout (fatal error or
//!    `bailout_test_trigger()` below) the frames are jumped over. Values wrapped in
//!    `BailoutGuard` are still dropped by the `try_catch` of the exported handler; plain
//!    values are leaked.

use ext_php_rs::php_eval;
use ext_php_rs::prelude::*;
use ext_php_rs::zend::try_catch;
use std::sync::atomic::{AtomicU32, Ordering};

/// Static counter to track how many times the destructor was called.
/// This is used to verify destructors run even when bailout occurs.
static DROP_COUNTER: AtomicU32 = AtomicU32::new(0);

/// A struct that increments a counter when dropped.
/// Used to verify destructors are called during bailout.
struct DropTracker {
    _id: u32,
}

impl DropTracker {
    fn new(id: u32) -> Self {
        Self { _id: id }
    }
}

impl Drop for DropTracker {
    fn drop(&mut self) {
        // Increment the counter to prove the destructor was called
        DROP_COUNTER.fetch_add(1, Ordering::SeqCst);
    }
}

/// Reset the drop counter (called from PHP before test)
#[php_function]
pub fn bailout_test_reset() {
    DROP_COUNTER.store(0, Ordering::SeqCst);
}

/// Get the current drop counter value
#[php_function]
pub fn bailout_test_get_counter() -> u32 {
    DROP_COUNTER.load(Ordering::SeqCst)
}

/// Create a `DropTracker` and then call a PHP callback that triggers `exit()`.
/// If the fix for issue #537 works, the destructor should be called
/// before the exit actually happens.
#[php_function]
pub fn bailout_test_with_callback(callback: ext_php_rs::types::ZendCallable) {
    let _tracker1 = DropTracker::new(1);
    let _tracker2 = DropTracker::new(2);
    let _tracker3 = DropTracker::new(3);

    // Call the PHP callback which will trigger exit()
    // try_call catches bailouts internally, so we need to check if it failed
    // and re-trigger the bailout manually
    let result = callback.try_call(vec![]);

    // If the callback triggered a bailout (exit/die/fatal error),
    // re-trigger it after our destructors have a chance to run.
    // The destructors will run when this function exits, before the
    // bailout is re-triggered by the handler wrapper.
    if result.is_err() {
        // Don't re-trigger here - let the handler wrapper do it
        // The handler wrapper's try_catch will see this as a normal return,
        // but our destructors will still run when this function's scope ends
    }
}

/// Create a `DropTracker` without bailout (control test)
#[php_function]
pub fn bailout_test_without_exit() {
    let _tracker1 = DropTracker::new(1);
    let _tracker2 = DropTracker::new(2);

    // No bailout - destructors should run normally when function returns
}

#[php_function]
pub fn bailout_test_trigger() {
    unsafe { ext_php_rs::zend::bailout() }
}

#[php_function]
pub fn bailout_test_with_guard(callback: ext_php_rs::types::ZendCallable) {
    let _guarded1 = BailoutGuard::new(DropTracker::new(1));
    let _guarded2 = BailoutGuard::new(DropTracker::new(2));

    let _ = callback.try_call(vec![]);
}

#[php_function]
pub fn bailout_test_outer_guard(callback: ext_php_rs::types::ZendCallable) {
    let guard = BailoutGuard::new(DropTracker::new(1));
    let _ = callback.try_call(vec![]);
    std::hint::black_box(guard.get());
}

/// Inner function for nested bailout test - creates guarded resources
fn nested_inner(callback: &ext_php_rs::types::ZendCallable) {
    let _inner_guard1 = BailoutGuard::new(DropTracker::new(10));
    let _inner_guard2 = BailoutGuard::new(DropTracker::new(11));

    // Call the PHP callback which will trigger exit()
    let _ = callback.try_call(vec![]);
}

/// Test nested calls with `BailoutGuard` - verifies cleanup happens at all nesting levels.
/// This creates guards at multiple call stack levels, then triggers bailout from the innermost.
#[php_function]
pub fn bailout_test_nested(callback: ext_php_rs::types::ZendCallable) {
    // Outer level guards
    let _outer_guard1 = BailoutGuard::new(DropTracker::new(1));
    let _outer_guard2 = BailoutGuard::new(DropTracker::new(2));

    // Call inner function which creates more guards and triggers bailout
    nested_inner(&callback);

    // This code won't be reached due to bailout, but the guards should still be cleaned up
}

/// Test deeply nested calls (3 levels) with `BailoutGuard`
#[php_function]
pub fn bailout_test_deep_nested(callback: ext_php_rs::types::ZendCallable) {
    // Level 1: outer guards
    let _level1_guard = BailoutGuard::new(DropTracker::new(1));

    // Level 2: call a closure that creates more guards
    let level2 = || {
        let _level2_guard = BailoutGuard::new(DropTracker::new(2));

        // Level 3: another closure
        let level3 = || {
            let _level3_guard = BailoutGuard::new(DropTracker::new(3));

            // Trigger bailout at the deepest level
            let _ = callback.try_call(vec![]);
        };

        level3();
    };

    level2();
}

fn catch_a_bailout() {
    let _tracker = DropTracker::new(1);
    let caught: Result<(), _> = try_catch(|| unsafe { ext_php_rs::zend::bailout() });
    assert!(caught.is_err());
}

#[php_function]
pub fn bailout_test_caught() {
    catch_a_bailout();
}

#[php_function]
pub fn bailout_test_caught_in_eval() -> bool {
    let _tracker = DropTracker::new(1);
    php_eval::execute("<?php trigger_error('fatal', E_USER_ERROR);").is_err()
}

#[php_class]
pub struct BailoutCatcher {
    catch_in_drop: bool,
}

#[php_impl]
impl BailoutCatcher {
    pub fn __construct(catch_in_drop: bool) -> Self {
        Self { catch_in_drop }
    }

    #[php(getter)]
    pub fn get_value(&self) -> bool {
        catch_a_bailout();
        self.catch_in_drop
    }
}

impl Drop for BailoutCatcher {
    fn drop(&mut self) {
        if self.catch_in_drop {
            catch_a_bailout();
        }
    }
}

pub fn build_module(builder: ModuleBuilder) -> ModuleBuilder {
    builder
        .class::<BailoutCatcher>()
        .function(wrap_function!(bailout_test_caught))
        .function(wrap_function!(bailout_test_caught_in_eval))
        .function(wrap_function!(bailout_test_reset))
        .function(wrap_function!(bailout_test_get_counter))
        .function(wrap_function!(bailout_test_with_callback))
        .function(wrap_function!(bailout_test_without_exit))
        .function(wrap_function!(bailout_test_trigger))
        .function(wrap_function!(bailout_test_with_guard))
        .function(wrap_function!(bailout_test_outer_guard))
        .function(wrap_function!(bailout_test_nested))
        .function(wrap_function!(bailout_test_deep_nested))
}

#[cfg(test)]
mod tests {
    #[test]
    fn bailout_destructor_called() {
        // First, run the control test (no bailout) to verify basic functionality
        assert!(crate::integration::test::run_php(
            "bailout/bailout_control.php"
        ));

        // Now run the bailout test - this verifies that destructors are called
        // even when a PHP callback triggers exit()
        assert!(crate::integration::test::run_php(
            "bailout/bailout_exit.php"
        ));

        assert!(crate::integration::test::run_php(
            "bailout/bailout_guard.php"
        ));
        assert!(crate::integration::test::run_php(
            "bailout/bailout_nested.php"
        ));
        assert!(crate::integration::test::run_php(
            "bailout/bailout_deep_nested.php"
        ));
        assert!(crate::integration::test::run_php(
            "bailout/bailout_outer_survives.php"
        ));
    }

    #[test]
    fn caught_bailout_resumes_when_a_function_returns() {
        assert!(crate::integration::test::run_php(
            "bailout/bailout_caught.php"
        ));
    }

    #[test]
    fn caught_bailout_resumes_when_a_getter_returns() {
        assert!(crate::integration::test::run_php(
            "bailout/bailout_caught_getter.php"
        ));
    }

    #[test]
    fn caught_bailout_resumes_when_drop_returns() {
        assert!(crate::integration::test::run_php(
            "bailout/bailout_caught_drop.php"
        ));
    }

    #[test]
    fn caught_bailout_resumes_in_a_fiber() {
        assert!(crate::integration::test::run_php(
            "bailout/bailout_caught_fiber.php"
        ));
    }

    #[test]
    fn fatal_error_of_embedded_code_ends_the_script() {
        let output = crate::integration::test::run_php_output("bailout/bailout_caught_eval.php");
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert_eq!(output.status.code(), Some(255), "{stderr}");
        assert!(stderr.contains("1 destructor ran"), "{stderr}");
        assert!(!stderr.contains("unreachable"), "{stderr}");
    }
}
