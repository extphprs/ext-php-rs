//! Types related to the PHP executor, sapi and process globals.

use parking_lot::{ArcRwLockReadGuard, ArcRwLockWriteGuard, RawRwLock, RwLock};
use std::collections::HashMap;
use std::ffi::CStr;
use std::ops::{Deref, DerefMut};
use std::slice;
use std::str;
use std::sync::{Arc, LazyLock};

use crate::boxed::ZBox;
use crate::error::{Error, Result};
use crate::exception::{PhpException, PhpResult};
#[cfg(php82)]
use crate::ffi::zend_atomic_bool_store;
use crate::ffi::{
    _sapi_module_struct, _zend_compiler_globals, _zend_executor_globals, TRACK_VARS_COOKIE,
    TRACK_VARS_ENV, TRACK_VARS_FILES, TRACK_VARS_GET, TRACK_VARS_POST, TRACK_VARS_SERVER,
    ext_php_rs_compiler_globals, ext_php_rs_executor_globals, ext_php_rs_file_globals,
    ext_php_rs_process_globals, ext_php_rs_sapi_globals, ext_php_rs_sapi_module, php_core_globals,
    php_file_globals, sapi_globals_struct, sapi_header_struct, sapi_headers_struct,
    sapi_request_info, zend_clear_exception, zend_ini_entry, zend_is_auto_global,
};
#[cfg(not(php81))]
use crate::ffi::{_zend_hash_find_known_hash, _zend_string};
#[cfg(php81)]
use crate::ffi::{
    _zend_known_string_id_ZEND_STR_AUTOGLOBAL_REQUEST, zend_hash_find_known_hash,
    zend_known_strings,
};

use crate::types::{ZendHashTable, ZendObject, ZendStr, Zval};

use super::linked_list::ZendLinkedListIterator;

/// Names the class of an exception object, falling back to `Exception` when the
/// engine cannot report one.
fn class_name_or_fallback(obj: &ZendObject) -> String {
    obj.get_class_name().unwrap_or_else(|_| "Exception".into())
}

/// Stores global variables used in the PHP executor.
pub type ExecutorGlobals = _zend_executor_globals;

impl ExecutorGlobals {
    /// Returns a reference to the PHP executor globals.
    ///
    /// The executor globals are guarded by a [`RwLock`]. There can be multiple
    /// immutable references at one time but only ever one mutable reference.
    /// Attempting to retrieve the globals while already holding the global
    /// guard will lead to a deadlock. Dropping the globals guard will release
    /// the lock.
    ///
    /// # Panics
    ///
    /// * If static executor globals are not set
    #[expect(
        clippy::expect_used,
        reason = "the engine declares these globals statically, so the pointer is valid for the life of the process"
    )]
    pub fn get() -> GlobalReadGuard<Self> {
        // SAFETY: PHP executor globals are statically declared therefore should never
        // return an invalid pointer.
        let globals = unsafe { ext_php_rs_executor_globals().as_ref() }
            .expect("Static executor globals were invalid");

        cfg_if::cfg_if! {
            if #[cfg(php_zts)] {
                let guard = lock::GLOBALS_LOCK.with(RwLock::read_arc);
            } else {
                let guard = lock::GLOBALS_LOCK.read_arc();
            }
        }

        GlobalReadGuard { globals, guard }
    }

    /// Returns a mutable reference to the PHP executor globals.
    ///
    /// The executor globals are guarded by a [`RwLock`]. There can be multiple
    /// immutable references at one time but only ever one mutable reference.
    /// Attempting to retrieve the globals while already holding the global
    /// guard will lead to a deadlock. Dropping the globals guard will release
    /// the lock.
    ///
    /// # Panics
    ///
    /// * If static executor globals are not set
    #[expect(
        clippy::expect_used,
        reason = "the engine declares these globals statically, so the pointer is valid for the life of the process"
    )]
    pub fn get_mut() -> GlobalWriteGuard<Self> {
        // SAFETY: PHP executor globals are statically declared therefore should never
        // return an invalid pointer.
        let globals = unsafe { ext_php_rs_executor_globals().as_mut() }
            .expect("Static executor globals were invalid");

        cfg_if::cfg_if! {
            if #[cfg(php_zts)] {
                let guard = lock::GLOBALS_LOCK.with(RwLock::write_arc);
            } else {
                let guard = lock::GLOBALS_LOCK.write_arc();
            }
        }

        GlobalWriteGuard { globals, guard }
    }

    /// Attempts to retrieve the global class hash table.
    #[must_use]
    pub fn class_table(&self) -> Option<&ZendHashTable> {
        unsafe { self.class_table.as_ref() }
    }

    /// Attempts to retrieve the global functions hash table.
    #[must_use]
    pub fn function_table(&self) -> Option<&ZendHashTable> {
        unsafe { self.function_table.as_ref() }
    }

    /// Attempts to retrieve the global functions hash table as mutable.
    #[must_use]
    pub fn function_table_mut(&mut self) -> Option<&mut ZendHashTable> {
        unsafe { self.function_table.as_mut() }
    }

    /// Retrieves the ini values for all ini directives in the current executor
    /// context..
    ///
    /// Returns an empty map if the ini directives have not been registered yet,
    /// which is only the case before engine startup. Values that are not valid
    /// UTF-8 are decoded lossily, since a `php.ini` directive may hold arbitrary
    /// bytes; an absent value is reported as `None`.
    #[must_use]
    pub fn ini_values(&self) -> HashMap<String, Option<String>> {
        // SAFETY: `EG(ini_directives)` is assigned during `zend_ini_startup` and
        // remains valid for the lifetime of the request, but is null before that.
        let Some(hash_table) = (unsafe { self.ini_directives.as_ref() }) else {
            return HashMap::new();
        };
        let mut ini_hash_map: HashMap<String, Option<String>> = HashMap::new();
        for (key, entry) in hash_table {
            // SAFETY: entries are stored with `zend_hash_add_ptr` and owned by the
            // hash table, which outlives this loop. A non-pointer zval is not
            // reachable, but is skipped rather than trusted.
            let value = unsafe {
                let Some(entry) = entry.ptr::<zend_ini_entry>().and_then(|e| e.as_ref()) else {
                    continue;
                };
                entry
                    .value
                    .as_ref()
                    .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned())
            };
            ini_hash_map.insert(key.to_string(), value);
        }
        ini_hash_map
    }

    /// Attempts to retrieve the global constants table.
    #[must_use]
    pub fn constants(&self) -> Option<&ZendHashTable> {
        unsafe { self.zend_constants.as_ref() }
    }

    /// Attempts to extract the last PHP exception captured by the interpreter.
    /// Returned inside a [`ZBox`].
    ///
    /// The engine forgets the exception as [`clear_exception`](Self::clear_exception)
    /// does, and the caller owns it.
    ///
    /// This function reads the executor globals, which could lead to a
    /// deadlock if the globals are already borrowed mutably.
    #[must_use]
    pub fn take_exception() -> Option<ZBox<ZendObject>> {
        let exception = Self::get().exception;
        // SAFETY: `EG(exception)` is null or a live object that the engine owns.
        let exception = unsafe { exception.as_mut() }?;
        exception.add_ref();
        Self::clear_exception();
        // SAFETY: `zend_clear_exception` released the reference of the engine,
        // so the box owns the one added above.
        Some(unsafe { ZBox::from_raw(exception) })
    }

    /// Checks if the executor globals contain an exception.
    #[must_use]
    pub fn has_exception() -> bool {
        !Self::get().exception.is_null()
    }

    /// Discards the pending exception, as `zend_clear_exception()` does.
    ///
    /// Does nothing when no exception is pending. An `exit()` is also pending
    /// as an object: check [`ZendObject::is_unwind_exit`] first, so that the
    /// request still ends.
    ///
    /// The destructor of the exception can run PHP code. Do not hold an
    /// executor globals guard across this call.
    pub fn clear_exception() {
        // SAFETY: `zend_clear_exception` returns early when no exception is
        // pending. Otherwise it releases the exception and gives the current
        // frame back the opline that the engine saved when it threw.
        unsafe { zend_clear_exception() };
    }

    /// Borrows the pending exception without taking ownership of it.
    ///
    /// The exception stays in the executor globals, so it keeps propagating on
    /// its own once control returns to PHP. Use
    /// [`take_exception`](Self::take_exception) to handle it from Rust instead.
    #[must_use]
    pub fn exception(&self) -> Option<&ZendObject> {
        // SAFETY: the pointer is either null or a valid object owned by the engine,
        // borrowed for no longer than the globals guard this method is called on.
        unsafe { self.exception.as_ref() }
    }

    /// Returns the class name of the pending exception, leaving the exception
    /// where it is.
    ///
    /// Returns [`None`] when no exception is pending. A class the engine cannot
    /// name is reported as `Exception`.
    #[must_use]
    pub fn pending_exception_class() -> Option<String> {
        Some(class_name_or_fallback(Self::get().exception()?))
    }

    /// Attempts to extract the last PHP exception captured by the interpreter.
    /// Returned inside a [`PhpResult`].
    ///
    /// This function requires the executor globals to be mutably held, which
    /// could lead to a deadlock if the globals are already borrowed immutably
    /// or mutably.
    ///
    /// # Errors
    ///
    /// If an exception is present, it will be returned as `Err` value inside a
    /// [`PhpResult`].
    pub fn throw_if_exception() -> PhpResult<()> {
        let Some(mut obj) = Self::take_exception() else {
            return Ok(());
        };

        let class = class_name_or_fallback(&obj);
        let mut zv = Zval::new();
        zv.set_object(&mut obj);
        Err(PhpException::from_message(class).with_object(zv))
    }

    /// Request an interrupt of the PHP VM. This will call the registered
    /// interrupt handler function.
    /// set with [`crate::ffi::zend_interrupt_function`].
    pub fn request_interrupt(&mut self) {
        cfg_if::cfg_if! {
            if #[cfg(php82)] {
                unsafe {
                    zend_atomic_bool_store(&raw mut self.vm_interrupt, true);
                }
            } else {
                self.vm_interrupt = true;
            }
        }
    }

    /// Cancel a requested interrupt of the PHP VM.
    pub fn cancel_interrupt(&mut self) {
        cfg_if::cfg_if! {
            if #[cfg(php82)] {
                unsafe {
                    zend_atomic_bool_store(&raw mut self.vm_interrupt, false);
                }
            } else {
                self.vm_interrupt = false;
            }
        }
    }
}

pub type CompilerGlobals = _zend_compiler_globals;

impl CompilerGlobals {
    /// Returns a reference to the PHP compiler globals.
    ///
    /// The compiler globals are guarded by a [`RwLock`]. There can be multiple
    /// immutable references at one time but only ever one mutable reference.
    /// Attempting to retrieve the globals while already holding the global
    /// guard will lead to a deadlock. Dropping the globals guard will release
    /// the lock.
    ///
    /// # Panics
    ///
    /// * If static executor globals are not set
    #[expect(
        clippy::expect_used,
        reason = "the engine declares these globals statically, so the pointer is valid for the life of the process"
    )]
    pub fn get() -> GlobalReadGuard<Self> {
        // SAFETY: PHP compiler globals are statically declared therefore should never
        // return an invalid pointer.
        let globals = unsafe { ext_php_rs_compiler_globals().as_ref() }
            .expect("Static compiler globals were invalid");

        cfg_if::cfg_if! {
            if #[cfg(php_zts)] {
                let guard = lock::GLOBALS_LOCK.with(RwLock::read_arc);
            } else {
                let guard = lock::GLOBALS_LOCK.read_arc();
            }
        }

        GlobalReadGuard { globals, guard }
    }

    /// Returns a mutable reference to the PHP compiler globals.
    ///
    /// The compiler globals are guarded by a [`RwLock`]. There can be multiple
    /// immutable references at one time but only ever one mutable reference.
    /// Attempting to retrieve the globals while already holding the global
    /// guard will lead to a deadlock. Dropping the globals guard will release
    /// the lock.
    ///
    /// # Panics
    ///
    /// * If static compiler globals are not set
    #[expect(
        clippy::expect_used,
        reason = "the engine declares these globals statically, so the pointer is valid for the life of the process"
    )]
    pub fn get_mut() -> GlobalWriteGuard<Self> {
        // SAFETY: PHP compiler globals are statically declared therefore should never
        // return an invalid pointer.
        let globals = unsafe { ext_php_rs_compiler_globals().as_mut() }
            .expect("Static compiler globals were invalid");

        cfg_if::cfg_if! {
            if #[cfg(php_zts)] {
                let guard = lock::GLOBALS_LOCK.with(RwLock::write_arc);
            } else {
                let guard = lock::GLOBALS_LOCK.write_arc();
            }
        }

        GlobalWriteGuard { globals, guard }
    }
}

/// Stores the SAPI module used in the PHP executor.
pub type SapiModule = _sapi_module_struct;

impl SapiModule {
    /// Returns a reference to the PHP SAPI module.
    ///
    /// The executor globals are guarded by a [`RwLock`]. There can be multiple
    /// immutable references at one time but only ever one mutable reference.
    /// Attempting to retrieve the globals while already holding the global
    /// guard will lead to a deadlock. Dropping the globals guard will release
    /// the lock.
    ///
    /// # Panics
    ///
    /// * If static executor globals are not set
    #[expect(
        clippy::expect_used,
        reason = "the engine declares these globals statically, so the pointer is valid for the life of the process"
    )]
    pub fn get() -> GlobalReadGuard<Self> {
        // SAFETY: PHP executor globals are statically declared therefore should never
        // return an invalid pointer.
        let globals = unsafe { ext_php_rs_sapi_module().as_ref() }
            .expect("Static executor globals were invalid");
        let guard = SAPI_MODULE_LOCK.read_arc();
        GlobalReadGuard { globals, guard }
    }

    /// Returns a mutable reference to the global `sapi_module` of PHP.
    ///
    /// The guard holds a lock that [`Self::get`] also takes. Taking the module
    /// again on the same thread while a guard is alive deadlocks. The lock does
    /// not cover the engine: PHP reads `sapi_module` from C on every request
    /// thread without it.
    ///
    /// # Safety
    ///
    /// The caller must call this only from MINIT or MSHUTDOWN, while no other
    /// thread runs PHP code or a request, and must drop the guard before MINIT
    /// or MSHUTDOWN returns.
    ///
    /// # Panics
    ///
    /// * If the engine returns a null `sapi_module` pointer.
    #[expect(
        clippy::expect_used,
        reason = "the engine declares these globals statically, so the pointer is valid for the life of the process"
    )]
    pub unsafe fn get_mut() -> GlobalWriteGuard<Self> {
        // SAFETY: `ext_php_rs_sapi_module` returns `&sapi_module`, a static of
        // `main/SAPI.c`, so the pointer is live and aligned for the whole
        // process. By the `# Safety` contract no other thread reads or writes
        // it while the returned `&mut` is alive, and the write lock below
        // excludes every Rust reference made by `get` or `get_mut`.
        let globals = unsafe { ext_php_rs_sapi_module().as_mut() }
            .expect("Static executor globals were invalid");
        let guard = SAPI_MODULE_LOCK.write_arc();
        GlobalWriteGuard { globals, guard }
    }
}

/// Stores global variables used in the PHP executor.
pub type ProcessGlobals = php_core_globals;

impl ProcessGlobals {
    /// Returns a reference to the PHP process globals.
    ///
    /// The process globals are guarded by a [`RwLock`]. There can be multiple
    /// immutable references at one time but only ever one mutable reference.
    /// Attempting to retrieve the globals while already holding the global
    /// guard will lead to a deadlock. Dropping the globals guard will release
    /// the lock.
    pub fn get() -> GlobalReadGuard<Self> {
        // SAFETY: PHP executor globals are statically declared therefore should never
        // return an invalid pointer.
        let globals = unsafe { &*ext_php_rs_process_globals() };

        cfg_if::cfg_if! {
            if #[cfg(php_zts)] {
                let guard = lock::PROCESS_GLOBALS_LOCK.with(RwLock::read_arc);
            } else {
                let guard = lock::PROCESS_GLOBALS_LOCK.read_arc();
            }
        }

        GlobalReadGuard { globals, guard }
    }

    /// Returns a mutable reference to the PHP executor globals.
    ///
    /// The executor globals are guarded by a [`RwLock`]. There can be multiple
    /// immutable references at one time but only ever one mutable reference.
    /// Attempting to retrieve the globals while already holding the global
    /// guard will lead to a deadlock. Dropping the globals guard will release
    /// the lock.
    pub fn get_mut() -> GlobalWriteGuard<Self> {
        // SAFETY: PHP executor globals are statically declared therefore should never
        // return an invalid pointer.
        let globals = unsafe { &mut *ext_php_rs_process_globals() };

        cfg_if::cfg_if! {
            if #[cfg(php_zts)] {
                let guard = lock::PROCESS_GLOBALS_LOCK.with(RwLock::write_arc);
            } else {
                let guard = lock::PROCESS_GLOBALS_LOCK.write_arc();
            }
        }

        GlobalWriteGuard { globals, guard }
    }

    /// Get the HTTP Server variables. Equivalent of $_SERVER.
    #[must_use]
    pub fn http_server_vars(&self) -> Option<&ZendHashTable> {
        // $_SERVER is lazy-initted, we need to call zend_is_auto_global
        // if it's not already populated.
        if !self.http_globals[TRACK_VARS_SERVER as usize].is_array() {
            let mut name = ZendStr::new("_SERVER", false);
            // SAFETY: `name` is bound to a local so the `ZBox` outlives the call.
            // Taking the pointer from a temporary would free the `zend_string` at the
            // end of the statement and leave `zend_is_auto_global` reading freed
            // Zend memory.
            unsafe { zend_is_auto_global(name.as_mut_ptr()) };
        }
        if self.http_globals[TRACK_VARS_SERVER as usize].is_array() {
            self.http_globals[TRACK_VARS_SERVER as usize].array()
        } else {
            None
        }
    }

    /// Get the HTTP POST variables. Equivalent of $_POST.
    ///
    /// Returns `None` if the global has not been populated as an array (yet).
    #[must_use]
    pub fn http_post_vars(&self) -> Option<&ZendHashTable> {
        self.http_globals[TRACK_VARS_POST as usize].array()
    }

    /// Get the HTTP GET variables. Equivalent of $_GET.
    ///
    /// Returns `None` if the global has not been populated as an array (yet).
    #[must_use]
    pub fn http_get_vars(&self) -> Option<&ZendHashTable> {
        self.http_globals[TRACK_VARS_GET as usize].array()
    }

    /// Get the HTTP Cookie variables. Equivalent of $_COOKIE.
    ///
    /// Returns `None` if the global has not been populated as an array (yet).
    #[must_use]
    pub fn http_cookie_vars(&self) -> Option<&ZendHashTable> {
        self.http_globals[TRACK_VARS_COOKIE as usize].array()
    }

    /// Get the HTTP Request variables. Equivalent of $_REQUEST.
    ///
    /// Returns `Ok(None)` if the global has not been populated (yet).
    ///
    /// # Errors
    ///
    /// * [`Error::AutoGlobalLoadFailed`] - If the engine failed to load the
    ///   `_REQUEST` auto-global.
    /// * [`Error::ZvalConversion`] - If the global is not an array.
    pub fn http_request_vars(&self) -> Result<Option<&ZendHashTable>> {
        cfg_if::cfg_if! {
            if #[cfg(php81)] {
                let key = unsafe {
                    *zend_known_strings.add(_zend_known_string_id_ZEND_STR_AUTOGLOBAL_REQUEST as usize)
                };
            } else {
                // The `ZBox` must be bound so it outlives every use of `key` below;
                // taking the pointer from a temporary would free the `zend_string` at
                // the end of this statement.
                let mut owned_key = _zend_string::new("_REQUEST", false);
                let key = owned_key.as_mut_ptr();
            }
        };

        // `$_REQUEST` is lazy-initted, we need to call `zend_is_auto_global` to make
        // sure it's populated.
        if !unsafe { zend_is_auto_global(key) } {
            return Err(Error::AutoGlobalLoadFailed("_REQUEST"));
        }

        let symbol_table = &ExecutorGlobals::get().symbol_table;
        cfg_if::cfg_if! {
            if #[cfg(php81)] {
                let request = unsafe { zend_hash_find_known_hash(symbol_table, key) };
            } else {
                let request = unsafe { _zend_hash_find_known_hash(symbol_table, key) };
            }
        };

        let Some(request) = (unsafe { request.as_ref() }) else {
            return Ok(None);
        };

        request
            .array()
            .map(Some)
            .ok_or_else(|| Error::ZvalConversion(request.get_type()))
    }

    /// Get the HTTP Environment variables. Equivalent of $_ENV.
    ///
    /// Returns `None` if the global has not been populated as an array (yet).
    #[must_use]
    pub fn http_env_vars(&self) -> Option<&ZendHashTable> {
        self.http_globals[TRACK_VARS_ENV as usize].array()
    }

    /// Get the HTTP Files variables. Equivalent of $_FILES.
    ///
    /// Returns `None` if the global has not been populated as an array (yet).
    #[must_use]
    pub fn http_files_vars(&self) -> Option<&ZendHashTable> {
        self.http_globals[TRACK_VARS_FILES as usize].array()
    }
}

/// Stores global variables used in the SAPI.
pub type SapiGlobals = sapi_globals_struct;

impl SapiGlobals {
    /// Returns a reference to the PHP process globals.
    ///
    /// The process globals are guarded by a [`RwLock`]. There can be multiple
    /// immutable references at one time but only ever one mutable reference.
    /// Attempting to retrieve the globals while already holding the global
    /// guard will lead to a deadlock. Dropping the globals guard will release
    /// the lock.
    #[must_use]
    pub fn get() -> GlobalReadGuard<Self> {
        // SAFETY: PHP executor globals are statically declared therefore should never
        // return an invalid pointer.
        let globals = unsafe { &*ext_php_rs_sapi_globals() };

        cfg_if::cfg_if! {
            if #[cfg(php_zts)] {
                let guard = lock::SAPI_GLOBALS_LOCK.with(RwLock::read_arc);
            } else {
                let guard = lock::SAPI_GLOBALS_LOCK.read_arc();
            }
        }

        GlobalReadGuard { globals, guard }
    }

    /// Returns a mutable reference to the PHP executor globals.
    ///
    /// The executor globals are guarded by a [`RwLock`]. There can be multiple
    /// immutable references at one time but only ever one mutable reference.
    /// Attempting to retrieve the globals while already holding the global
    /// guard will lead to a deadlock. Dropping the globals guard will release
    /// the lock.
    pub fn get_mut() -> GlobalWriteGuard<Self> {
        // SAFETY: PHP executor globals are statically declared therefore should never
        // return an invalid pointer.
        let globals = unsafe { &mut *ext_php_rs_sapi_globals() };

        cfg_if::cfg_if! {
            if #[cfg(php_zts)] {
                let guard = lock::SAPI_GLOBALS_LOCK.with(RwLock::write_arc);
            } else {
                let guard = lock::SAPI_GLOBALS_LOCK.write_arc();
            }
        }

        GlobalWriteGuard { globals, guard }
    }

    /// Get the request info for the Sapi.
    #[must_use]
    pub fn request_info(&self) -> &SapiRequestInfo {
        &self.request_info
    }

    /// Get the sapi headers for the Sapi.
    #[must_use]
    pub fn sapi_headers(&self) -> &SapiHeaders {
        &self.sapi_headers
    }
}

/// Stores SAPI headers. Exposed through `SapiGlobals`.
pub type SapiHeaders = sapi_headers_struct;

impl<'a> SapiHeaders {
    /// Create an iterator over the headers.
    pub fn headers(&'a mut self) -> ZendLinkedListIterator<'a, SapiHeader> {
        self.headers.iter()
    }
}

/// Manage a key/value pair of SAPI headers.
pub type SapiHeader = sapi_header_struct;

impl<'a> SapiHeader {
    /// Get the header as a string.
    ///
    /// Returns `None` if the header is null, empty or not valid UTF-8.
    #[must_use]
    pub fn as_str(&'a self) -> Option<&'a str> {
        if self.header.is_null() || self.header_len == 0 {
            return None;
        }
        unsafe {
            let slice = slice::from_raw_parts(self.header as *const u8, self.header_len);
            str::from_utf8(slice).ok()
        }
    }

    /// Returns the header name (key).
    ///
    /// Returns `None` if the header is null, empty or not valid UTF-8.
    #[must_use]
    pub fn name(&'a self) -> Option<&'a str> {
        Some(self.as_str()?.split(':').next().unwrap_or("").trim())
    }

    /// Returns the header value.
    ///
    /// Returns `None` if the header is null, empty, not valid UTF-8 or has no
    /// value.
    #[must_use]
    pub fn value(&'a self) -> Option<&'a str> {
        self.as_str()?
            .split_once(':')
            .map(|(_, value)| value.trim())
    }
}

/// Information about the current request, as the SAPI gives it.
pub type SapiRequestInfo = sapi_request_info;

impl SapiRequestInfo {
    /// Get the request method.
    #[must_use]
    pub fn request_method(&self) -> Option<&str> {
        if self.request_method.is_null() {
            return None;
        }
        unsafe { CStr::from_ptr(self.request_method).to_str().ok() }
    }

    /// Get the query string.
    #[must_use]
    pub fn query_string(&self) -> Option<&str> {
        if self.query_string.is_null() {
            return None;
        }
        unsafe { CStr::from_ptr(self.query_string).to_str().ok() }
    }

    /// Get the cookie data.
    #[must_use]
    pub fn cookie_data(&self) -> Option<&str> {
        if self.cookie_data.is_null() {
            return None;
        }
        unsafe { CStr::from_ptr(self.cookie_data).to_str().ok() }
    }

    /// Get the content length.
    #[must_use]
    #[allow(clippy::useless_conversion, reason = "ZendLong is i32 on 32-bit PHP")]
    pub fn content_length(&self) -> i64 {
        i64::from(self.content_length)
    }

    /// Get the path info.
    #[must_use]
    pub fn path_translated(&self) -> Option<&str> {
        if self.path_translated.is_null() {
            return None;
        }
        unsafe { CStr::from_ptr(self.path_translated).to_str().ok() }
    }

    /// Get the request uri.
    #[must_use]
    pub fn request_uri(&self) -> Option<&str> {
        if self.request_uri.is_null() {
            return None;
        }
        unsafe { CStr::from_ptr(self.request_uri).to_str().ok() }
    }

    // Todo: request_body _php_stream

    /// Get the content type.
    #[must_use]
    pub fn content_type(&self) -> Option<&str> {
        if self.content_type.is_null() {
            return None;
        }
        unsafe { CStr::from_ptr(self.content_type).to_str().ok() }
    }

    /// Whether the request consists of headers only.
    #[must_use]
    pub fn headers_only(&self) -> bool {
        self.headers_only
    }

    /// Whether the request has no headers.
    #[must_use]
    pub fn no_headers(&self) -> bool {
        self.no_headers
    }

    /// Whether the request headers have been read.
    #[must_use]
    pub fn headers_read(&self) -> bool {
        self.headers_read
    }

    // Todo: post_entry sapi_post_entry

    /// Get the auth user.
    #[must_use]
    pub fn auth_user(&self) -> Option<&str> {
        if self.auth_user.is_null() {
            return None;
        }
        unsafe { CStr::from_ptr(self.auth_user).to_str().ok() }
    }

    /// Get the auth password.
    #[must_use]
    pub fn auth_password(&self) -> Option<&str> {
        if self.auth_password.is_null() {
            return None;
        }
        unsafe { CStr::from_ptr(self.auth_password).to_str().ok() }
    }

    /// Get the auth digest.
    #[must_use]
    pub fn auth_digest(&self) -> Option<&str> {
        if self.auth_digest.is_null() {
            return None;
        }
        unsafe { CStr::from_ptr(self.auth_digest).to_str().ok() }
    }

    /// Get argv0.
    #[must_use]
    pub fn argv0(&self) -> Option<&str> {
        if self.argv0.is_null() {
            return None;
        }
        unsafe { CStr::from_ptr(self.argv0).to_str().ok() }
    }

    /// Get the current user.
    #[must_use]
    pub fn current_user(&self) -> Option<&str> {
        cfg_if::cfg_if! {
            if #[cfg(php86)] {
                unsafe { self.current_user.as_ref() }.and_then(|user| user.as_str().ok())
            } else {
                if self.current_user.is_null() {
                    return None;
                }
                unsafe { CStr::from_ptr(self.current_user).to_str().ok() }
            }
        }
    }

    /// Get the current user length.
    ///
    /// PHP 8.6 removes this field. Use [`Self::current_user`] instead.
    #[cfg(not(php86))]
    #[must_use]
    pub fn current_user_length(&self) -> i32 {
        self.current_user_length
    }

    /// Get argvc.
    #[must_use]
    pub fn argvc(&self) -> i32 {
        self.argc
    }

    /// Get the first entry of argv.
    ///
    /// Returns `None` when `argc` is 0 or the entry is null.
    #[must_use]
    pub fn argv(&self) -> Option<&str> {
        if self.argc < 1 || self.argv.is_null() {
            return None;
        }
        // SAFETY: a SAPI that sets `argc` > 0 and a non-null `argv` points
        // `argv` at an array of at least `argc` entries (`main/SAPI.h`, the
        // C `main` convention), so reading entry 0 stays in bounds.
        let first = unsafe { *self.argv };
        if first.is_null() {
            return None;
        }
        // SAFETY: a non-null argv entry is a NUL-terminated string that the
        // SAPI keeps for the whole request.
        unsafe { CStr::from_ptr(first).to_str().ok() }
    }

    /// Get the protocol number.
    #[must_use]
    pub fn proto_num(&self) -> i32 {
        self.proto_num
    }
}

/// Stores global variables used in the SAPI.
pub type FileGlobals = php_file_globals;

impl FileGlobals {
    /// Returns a reference to the PHP process globals.
    ///
    /// The process globals are guarded by a [`RwLock`]. There can be multiple
    /// immutable references at one time but only ever one mutable reference.
    /// Attempting to retrieve the globals while already holding the global
    /// guard will lead to a deadlock. Dropping the globals guard will release
    /// the lock.
    ///
    /// # Panics
    ///
    /// * If static file globals are not set
    #[expect(
        clippy::expect_used,
        reason = "the engine declares these globals statically, so the pointer is valid for the life of the process"
    )]
    pub fn get() -> GlobalReadGuard<Self> {
        // SAFETY: PHP executor globals are statically declared therefore should never
        // return an invalid pointer.
        let globals = unsafe { ext_php_rs_file_globals().as_ref() }
            .expect("Static file globals were invalid");

        cfg_if::cfg_if! {
            if #[cfg(php_zts)] {
                let guard = lock::FILE_GLOBALS_LOCK.with(RwLock::read_arc);
            } else {
                let guard = lock::FILE_GLOBALS_LOCK.read_arc();
            }
        }

        GlobalReadGuard { globals, guard }
    }

    /// Returns a mutable reference to the PHP executor globals.
    ///
    /// The executor globals are guarded by a [`RwLock`]. There can be multiple
    /// immutable references at one time but only ever one mutable reference.
    /// Attempting to retrieve the globals while already holding the global
    /// guard will lead to a deadlock. Dropping the globals guard will release
    /// the lock.
    #[must_use]
    pub fn get_mut() -> GlobalWriteGuard<Self> {
        // SAFETY: PHP executor globals are statically declared therefore should never
        // return an invalid pointer.
        let globals = unsafe { &mut *ext_php_rs_file_globals() };

        cfg_if::cfg_if! {
            if #[cfg(php_zts)] {
                let guard = lock::FILE_GLOBALS_LOCK.with(RwLock::write_arc);
            } else {
                let guard = lock::FILE_GLOBALS_LOCK.write_arc();
            }
        }

        GlobalWriteGuard { globals, guard }
    }

    /// Returns the stream wrappers
    #[must_use]
    pub fn stream_wrappers(&self) -> Option<&'static ZendHashTable> {
        unsafe { self.stream_wrappers.as_ref() }
    }
}

/// Executor globals rwlock.
///
/// PHP provides no indication if the executor globals are being accessed so
/// this is only effective on the Rust side.
#[cfg(not(php_zts))]
pub(crate) mod lock {
    use parking_lot::RwLock;
    use std::sync::{Arc, LazyLock};

    pub(crate) static GLOBALS_LOCK: LazyLock<Arc<RwLock<()>>> =
        LazyLock::new(|| Arc::new(RwLock::new(())));
    pub(crate) static PROCESS_GLOBALS_LOCK: LazyLock<Arc<RwLock<()>>> =
        LazyLock::new(|| Arc::new(RwLock::new(())));
    pub(crate) static SAPI_GLOBALS_LOCK: LazyLock<Arc<RwLock<()>>> =
        LazyLock::new(|| Arc::new(RwLock::new(())));
    pub(crate) static FILE_GLOBALS_LOCK: LazyLock<Arc<RwLock<()>>> =
        LazyLock::new(|| Arc::new(RwLock::new(())));
}

/// Executor globals rwlock.
///
/// PHP provides no indication if the executor globals are being accessed so
/// this is only effective on the Rust side.
#[cfg(php_zts)]
pub(crate) mod lock {
    use parking_lot::RwLock;
    use std::sync::Arc;

    thread_local! {
        pub(crate) static GLOBALS_LOCK: Arc<RwLock<()>> = Arc::new(RwLock::new(()));
        pub(crate) static PROCESS_GLOBALS_LOCK: Arc<RwLock<()>> = Arc::new(RwLock::new(()));
        pub(crate) static SAPI_GLOBALS_LOCK: Arc<RwLock<()>> = Arc::new(RwLock::new(()));
        pub(crate) static FILE_GLOBALS_LOCK: Arc<RwLock<()>> = Arc::new(RwLock::new(()));
    }
}

/// SAPI globals rwlock.
///
/// PHP provides no indication if the executor globals are being accessed so
/// this is only effective on the Rust side.
static SAPI_MODULE_LOCK: LazyLock<Arc<RwLock<()>>> = LazyLock::new(|| Arc::new(RwLock::new(())));

/// Wrapper guard that contains a reference to a given type `T`. Dropping a
/// guard releases the lock on the relevant rwlock.
pub struct GlobalReadGuard<T: 'static> {
    globals: &'static T,
    #[allow(dead_code)]
    guard: ArcRwLockReadGuard<RawRwLock, ()>,
}

impl<T> Deref for GlobalReadGuard<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        self.globals
    }
}

/// Wrapper guard that contains a mutable reference to a given type `T`.
/// Dropping a guard releases the lock on the relevant rwlock.
pub struct GlobalWriteGuard<T: 'static> {
    globals: &'static mut T,
    #[allow(dead_code)]
    guard: ArcRwLockWriteGuard<RawRwLock, ()>,
}

impl<T> Deref for GlobalWriteGuard<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        self.globals
    }
}

impl<T> DerefMut for GlobalWriteGuard<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.globals
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::raw::c_char;

    #[test]
    fn argv_skips_null_and_empty_entries() {
        // SAFETY: all fields of `sapi_request_info` are integers, booleans or
        // nullable pointers, for which all-zero is valid.
        let mut info: SapiRequestInfo = unsafe { std::mem::zeroed() };
        let mut entries: [*mut c_char; 1] = [std::ptr::null_mut()];
        info.argv = entries.as_mut_ptr();

        info.argc = 1;
        assert_eq!(info.argv(), None);

        let mut name = *b"php\0";
        entries[0] = name.as_mut_ptr().cast();
        info.argv = entries.as_mut_ptr();
        info.argc = 0;
        assert_eq!(info.argv(), None);

        info.argc = 1;
        assert_eq!(info.argv(), Some("php"));
    }

    #[test]
    fn sapi_header_parses_name_and_value() {
        let headers = [
            ("Content-Type: text/html", "Content-Type", "text/html"),
            ("X: Custom:Header", "X", "Custom:Header"),
        ];

        for (header_text, name, value) in headers {
            let header = SapiHeader {
                header: header_text.as_bytes().as_ptr() as *mut c_char,
                header_len: header_text.len(),
            };
            assert_eq!(header.name(), Some(name), "Header name mismatch");
            assert_eq!(header.value(), Some(value), "Header value mismatch");
            assert_eq!(
                header.as_str(),
                Some(format!("{name}: {value}").as_str()),
                "Header string mismatch"
            );
        }
    }

    #[test]
    fn sapi_header_with_invalid_utf8_returns_none() {
        let bytes: &[u8] = b"X: \xFF\xFE";
        let header = SapiHeader {
            header: bytes.as_ptr() as *mut c_char,
            header_len: bytes.len(),
        };
        assert_eq!(header.as_str(), None);
        assert_eq!(header.name(), None);
        assert_eq!(header.value(), None);
    }

    #[test]
    fn sapi_header_with_null_pointer_returns_none() {
        let header = SapiHeader {
            header: std::ptr::null_mut(),
            header_len: 0,
        };
        assert_eq!(header.as_str(), None);
        assert_eq!(header.name(), None);
        assert_eq!(header.value(), None);
    }

    #[test]
    fn sapi_header_with_zero_length_returns_none() {
        let header = SapiHeader {
            header: c"".as_ptr().cast_mut(),
            header_len: 0,
        };
        assert_eq!(header.as_str(), None);
        assert_eq!(header.name(), None);
        assert_eq!(header.value(), None);
    }
}

#[cfg(feature = "embed")]
#[cfg(test)]
mod embed_tests {
    use super::*;
    use crate::embed::Embed;

    #[test]
    fn test_executor_globals() {
        Embed::run(|| {
            let state = ExecutorGlobals::get().active;
            ExecutorGlobals::get_mut().active = !state;
            let changed = ExecutorGlobals::get().active;
            ExecutorGlobals::get_mut().active = state;
            assert_eq!(changed, !state);
        });
    }

    #[test]
    fn test_compiler_globals() {
        Embed::run(|| {
            let state = CompilerGlobals::get().in_compilation;
            CompilerGlobals::get_mut().in_compilation = !state;
            let changed = CompilerGlobals::get().in_compilation;
            CompilerGlobals::get_mut().in_compilation = state;
            assert_eq!(changed, !state);
        });
    }

    #[test]
    fn test_file_globals_reflect_ini_set() {
        let timeout = Embed::run(|| {
            Embed::eval("ini_set('default_socket_timeout', '123');")
                .expect("failed to set the ini value");
            FileGlobals::get().default_socket_timeout
        });
        assert_eq!(timeout, 123);
    }

    #[test]
    fn test_ini_values_decodes_invalid_utf8_lossily() {
        // A `php.ini` directive may hold arbitrary bytes, which used to panic.
        let value: Option<String> = Embed::run(|| {
            Embed::eval("ini_set('error_append_string', \"\\xFF\\xFE\");")
                .expect("failed to set the ini value");
            ExecutorGlobals::get()
                .ini_values()
                .remove("error_append_string")
                .expect("the directive should be present")
        });
        assert_eq!(value.as_deref(), Some("\u{FFFD}\u{FFFD}"));
    }
}
