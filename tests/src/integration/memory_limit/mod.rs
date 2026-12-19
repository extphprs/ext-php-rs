//! A PHP value that does not fit in `memory_limit` must stop the handler at
//! that limit and end the request with PHP's memory limit error, as in a core
//! function. A non-fallible allocation succeeds past `memory_limit`, and ends
//! the process with status 137 at PHP's hard limit.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

use ext_php_rs::{
    binary::Binary,
    boxed::ZBox,
    prelude::*,
    types::{ArrayKey, ZendHashTable, ZendLong, ZendStr},
    zend::{CatchError, bailout, try_catch},
};

static DROPS: AtomicU32 = AtomicU32::new(0);

/// Counts the handlers that returned or unwound.
struct Frame;

impl Drop for Frame {
    fn drop(&mut self) {
        DROPS.fetch_add(1, Ordering::SeqCst);
    }
}

#[php_function]
pub fn memory_limit_drops() -> u32 {
    DROPS.load(Ordering::SeqCst)
}

#[php_function]
pub fn memory_limit_string(size: usize) -> String {
    let _frame = Frame;
    "s".repeat(size)
}

#[php_function]
pub fn memory_limit_binary(size: usize) -> Binary<u8> {
    let _frame = Frame;
    Binary::new(vec![b'b'; size])
}

#[php_function]
pub fn memory_limit_strings(count: usize, size: usize) -> Vec<String> {
    let _frame = Frame;
    vec!["v".repeat(size); count]
}

#[php_function]
pub fn memory_limit_integers(count: usize) -> Vec<i64> {
    let _frame = Frame;
    vec![7; count]
}

#[php_function]
pub fn memory_limit_map(count: usize, size: usize) -> HashMap<String, String> {
    let _frame = Frame;
    (0..count)
        .map(|index| (format!("key{index}"), "m".repeat(size)))
        .collect()
}

#[php_function]
pub fn memory_limit_table(count: usize, size: usize) -> ZBox<ZendHashTable> {
    let _frame = Frame;
    let value = "t".repeat(size);
    let mut table = ZendHashTable::new();
    for index in 0..count {
        if index % 2 == 0 {
            let _ = table.push(value.as_str());
        } else {
            let _ = table.insert(format!("key{index}").as_str(), value.as_str());
        }
    }
    table
}

/// `mode` selects the insertion that allocates the `capacity` slots of the
/// table.
#[php_function]
pub fn memory_limit_keys(mode: &str, capacity: ZendLong) -> ZBox<ZendHashTable> {
    let _frame = Frame;
    let slots = u32::try_from(capacity).expect("the capacity is a table size");
    let mut table = ZendHashTable::with_capacity(slots);
    // An index that the capacity does not cover makes a hash, not a packed
    // array.
    match mode {
        "index" => {
            let _ = table.insert_at_index(capacity, 1);
        }
        "entry" => {
            let _ = table.entry(capacity).or_insert(1);
        }
        _ => {
            let key = ZendStr::new("key", false);
            let _ = table.insert(ArrayKey::ZendString(&key), 1);
        }
    }
    table
}

/// Builds a PHP value while the handler unwinds.
struct Report;

impl Drop for Report {
    fn drop(&mut self) {
        let mut table = ZendHashTable::new();
        let _ = table.insert("report", "r".repeat(20 << 20));
    }
}

#[php_function]
pub fn memory_limit_report(size: usize) -> usize {
    let _frame = Frame;
    let _report = Report;
    ZendStr::new(vec![b'd'; size], false).len()
}

#[php_function]
pub fn memory_limit_caught(size: usize) -> PhpResult<()> {
    let _frame = Frame;
    match try_catch(move || drop(ZendStr::new(vec![b'c'; size], false))) {
        Err(CatchError::OutOfMemory) => Err(PhpException::from_message("caught".into())),
        // SAFETY: a PHP without the fallible allocation API bails out. The
        // frame owns nothing but the drop counter.
        Err(CatchError::Bailout) => unsafe { bailout() },
        _ => Ok(()),
    }
}

#[php_function]
pub fn memory_limit_call(callback: ZendCallable) -> bool {
    let _frame = Frame;
    callback.try_call(vec![]).is_ok()
}

#[cfg(feature = "closure")]
#[php_function]
pub fn memory_limit_closure() -> Closure {
    Closure::wrap(Box::new(|size: usize| {
        let _frame = Frame;
        "c".repeat(size)
    }) as Box<dyn Fn(usize) -> String>)
}

#[php_class]
#[php(name = "MemoryLimitEager")]
pub struct MemoryLimitEager {
    len: usize,
}

#[php_impl]
impl MemoryLimitEager {
    pub fn __construct(size: usize) -> Self {
        let _frame = Frame;
        Self {
            len: ZendStr::new(vec![b'e'; size], false).len(),
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }
}

#[php_class]
#[php(name = "MemoryLimitBox")]
pub struct MemoryLimitBox {
    size: usize,
}

#[php_impl]
impl MemoryLimitBox {
    pub fn __construct(size: usize) -> Self {
        Self { size }
    }

    #[php(getter)]
    pub fn get_content(&self) -> String {
        let _frame = Frame;
        "g".repeat(self.size)
    }
}

pub fn build_module(builder: ModuleBuilder) -> ModuleBuilder {
    #[cfg(feature = "closure")]
    let builder = builder.function(wrap_function!(memory_limit_closure));

    builder
        .function(wrap_function!(memory_limit_drops))
        .function(wrap_function!(memory_limit_string))
        .function(wrap_function!(memory_limit_binary))
        .function(wrap_function!(memory_limit_strings))
        .function(wrap_function!(memory_limit_integers))
        .function(wrap_function!(memory_limit_map))
        .function(wrap_function!(memory_limit_table))
        .function(wrap_function!(memory_limit_keys))
        .function(wrap_function!(memory_limit_report))
        .function(wrap_function!(memory_limit_caught))
        .function(wrap_function!(memory_limit_call))
        .class::<MemoryLimitEager>()
        .class::<MemoryLimitBox>()
}

#[cfg(test)]
mod tests {
    use std::sync::OnceLock;

    use crate::integration::test::run_php_output;

    /// `memory_limit_setup()` sets it. PHP's hard limit is twice as much.
    const MEMORY_LIMIT: usize = 16 << 20;

    /// What a core function of the `php` under test does at `memory_limit`.
    #[derive(Clone, Copy, PartialEq)]
    enum Engine {
        /// Queues the error and has the fallible allocation API.
        Fallible,
        /// Bails out, over the handler.
        Bailout,
        /// Ends the process, as the mitigation for PHP 8.1 does.
        Exit,
    }

    fn engine() -> Engine {
        static ENGINE: OnceLock<Engine> = OnceLock::new();
        *ENGINE.get_or_init(|| {
            let output = run_php_output("memory_limit/_memory_limit_probe.php");
            let stdout = String::from_utf8_lossy(&output.stdout);
            if stdout.contains("engine=fallible") {
                Engine::Fallible
            } else if stdout.contains("engine=bailout") {
                Engine::Bailout
            } else {
                Engine::Exit
            }
        })
    }

    /// The request ends with the memory limit error, and the destructors of
    /// `drops` handlers run. Returns the output of a request that PHP did not
    /// end with the process.
    fn ends_with_the_memory_limit_error(file: &str, drops: u32) -> Option<String> {
        let engine = engine();
        let output = run_php_output(&format!("memory_limit/{file}"));
        let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&output.stderr));

        assert_eq!(
            output.status.code(),
            Some(if engine == Engine::Exit { 1 } else { 255 }),
            "{file} must end with a fatal error:\n{text}"
        );
        assert!(
            text.contains(&format!(
                "Allowed memory size of {MEMORY_LIMIT} bytes exhausted"
            )),
            "{file} must report the memory limit:\n{text}"
        );
        assert!(
            !text.contains("after the call"),
            "{file} must not continue after the call:\n{text}"
        );
        if engine == Engine::Exit {
            return None;
        }
        assert!(
            text.contains("shutdown function ran"),
            "{file} must leave the process alive:\n{text}"
        );
        if engine == Engine::Fallible {
            assert!(
                text.contains(&format!("drops={drops} ")),
                "{file} must run the destructors of the handler:\n{text}"
            );
        }
        Some(text)
    }

    /// The PHP heap also stays inside `memory_limit`.
    fn stops_at_the_limit(file: &str) {
        let Some(text) = ends_with_the_memory_limit_error(file, 1) else {
            return;
        };
        let peak = text
            .split_once("peak=")
            .and_then(|(_, rest)| rest.split_whitespace().next())
            .and_then(|peak| peak.parse::<usize>().ok())
            .expect("the shutdown function prints the peak");
        assert!(
            peak <= MEMORY_LIMIT,
            "{file} must not allocate past the memory limit:\n{text}"
        );
    }

    #[test]
    fn string_over_the_limit() {
        stops_at_the_limit("memory_limit_string.php");
    }

    #[test]
    fn binary_over_the_limit() {
        stops_at_the_limit("memory_limit_binary.php");
    }

    #[test]
    fn strings_over_the_limit() {
        stops_at_the_limit("memory_limit_strings.php");
    }

    #[test]
    fn integers_over_the_limit() {
        stops_at_the_limit("memory_limit_integers.php");
    }

    #[test]
    fn map_over_the_limit() {
        stops_at_the_limit("memory_limit_map.php");
    }

    #[test]
    fn table_over_the_limit() {
        stops_at_the_limit("memory_limit_table.php");
    }

    #[test]
    fn index_keys_over_the_limit() {
        stops_at_the_limit("memory_limit_keys_index.php");
    }

    #[test]
    fn entry_keys_over_the_limit() {
        stops_at_the_limit("memory_limit_keys_entry.php");
    }

    #[test]
    fn string_keys_over_the_limit() {
        stops_at_the_limit("memory_limit_keys_string.php");
    }

    #[test]
    fn getter_over_the_limit() {
        stops_at_the_limit("memory_limit_getter.php");
    }

    #[test]
    fn constructor_over_the_limit() {
        stops_at_the_limit("memory_limit_constructor.php");
    }

    #[cfg(feature = "closure")]
    #[test]
    fn closure_over_the_limit() {
        stops_at_the_limit("memory_limit_closure.php");
    }

    #[test]
    fn string_between_the_soft_and_the_hard_limit() {
        stops_at_the_limit("memory_limit_soft_string.php");
    }

    #[test]
    fn strings_between_the_soft_and_the_hard_limit() {
        stops_at_the_limit("memory_limit_soft_strings.php");
    }

    #[test]
    fn table_between_the_soft_and_the_hard_limit() {
        stops_at_the_limit("memory_limit_soft_table.php");
    }

    /// The script must not see the failure value of the handler.
    #[test]
    fn getter_between_the_soft_and_the_hard_limit() {
        stops_at_the_limit("memory_limit_soft_getter.php");
    }

    /// The callback and its caller are two handlers.
    #[test]
    fn callback_over_the_limit() {
        ends_with_the_memory_limit_error("memory_limit_callback.php", 2);
    }

    /// The destructor allocates past the limit, as it cannot unwind again.
    #[test]
    fn destructor_that_builds_a_value_during_the_unwind() {
        ends_with_the_memory_limit_error("memory_limit_report.php", 1);
    }

    #[test]
    fn exception_after_a_caught_failure() {
        if let Some(text) = ends_with_the_memory_limit_error("memory_limit_caught.php", 1) {
            assert!(!text.contains("Uncaught"), "{text}");
        }
    }

    #[cfg(feature = "observer")]
    #[test]
    fn error_observer_at_the_limit() {
        ends_with_the_memory_limit_error("memory_limit_error_observer.php", 0);
    }

    #[cfg(feature = "observer")]
    #[test]
    fn fcall_observer_at_the_limit() {
        ends_with_the_memory_limit_error("memory_limit_fcall_observer.php", 0);
    }

    #[cfg(feature = "observer")]
    #[test]
    fn exception_observer_at_the_limit() {
        ends_with_the_memory_limit_error("memory_limit_exception_observer.php", 0);
    }

    #[cfg(feature = "observer")]
    #[test]
    fn statement_handler_at_the_limit() {
        ends_with_the_memory_limit_error("memory_limit_statement_handler.php", 0);
    }

    #[test]
    fn value_under_the_limit_is_returned() {
        assert!(crate::integration::test::run_php(
            "memory_limit/memory_limit_under.php"
        ));
    }
}
