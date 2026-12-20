use std::{convert::TryFrom, ffi::CString, mem, ptr, ptr::NonNull};

use super::{ClassBuilder, FunctionBuilder, class::first_duplicate};
use crate::{
    PHP_DEBUG, PHP_ZTS,
    class::RegisteredClass,
    constant::IntoConst,
    describe::DocComments,
    error::Result,
    ffi::{MODULE_TEMPORARY, ZEND_MODULE_API_NO, ext_php_rs_php_build_id},
    flags::ClassFlags,
    zend::function::{SensitiveParameters, mark_sensitive},
    zend::{
        ExecutorGlobals, FunctionEntry, ModuleAllocations, ModuleEntry, ModuleGlobal,
        ModuleGlobals, SapiRequestInfo,
        sapi_activate::{self, ActivateCallback},
    },
};
#[cfg(feature = "enum")]
use crate::{builders::enum_builder::EnumBuilder, enum_::RegisteredEnum};

/// Builds a Zend module extension to be registered with PHP. Must be called
/// from within an external function called `get_module`, returning a mutable
/// pointer to a `ModuleEntry`.
///
/// ```rust,no_run
/// use ext_php_rs::{
///     builders::ModuleBuilder,
///     zend::{ModuleEntry, StaticModuleEntry},
///     info_table_start, info_table_end, info_table_row
/// };
///
/// #[unsafe(no_mangle)]
/// pub extern "C" fn php_module_info(_module: *mut ModuleEntry) {
///     info_table_start!();
///     info_table_row!("column 1", "column 2");
///     info_table_end!();
/// }
///
/// #[unsafe(no_mangle)]
/// pub extern "C" fn get_module() -> *mut ModuleEntry {
///     static MODULE: StaticModuleEntry = StaticModuleEntry::new();
///     MODULE.get_or_init(|| {
///         let (entry, _startup, owned) = ModuleBuilder::new("ext-name", "ext-version")
///             .info_function(php_module_info)
///             .try_into()
///             .unwrap();
///         (entry, owned)
///     })
/// }
/// ```
#[must_use]
#[derive(Debug)]
pub struct ModuleBuilder<'a> {
    pub(crate) name: String,
    pub(crate) version: String,
    pub(crate) functions: Vec<FunctionBuilder<'a>>,
    pub(crate) constants: Vec<(String, Box<dyn IntoConst + Send>, DocComments)>,
    pub(crate) classes: Vec<fn() -> ClassBuilder>,
    pub(crate) interfaces: Vec<fn() -> ClassBuilder>,
    #[cfg(feature = "enum")]
    pub(crate) enums: Vec<fn() -> EnumBuilder>,
    startup_func: Option<StartupShutdownFunc>,
    shutdown_func: Option<StartupShutdownFunc>,
    request_startup_func: Option<StartupShutdownFunc>,
    request_shutdown_func: Option<StartupShutdownFunc>,
    post_deactivate_func: Option<unsafe extern "C" fn() -> i32>,
    sapi_activate: Option<ActivateCallback>,
    #[cfg(feature = "observer")]
    pub(crate) observers: bool,
    info_func: Option<InfoFunc>,
    globals_size: usize,
    #[cfg(php_zts)]
    globals_id_ptr: *mut i32,
    #[cfg(not(php_zts))]
    globals_ptr: *mut std::ffi::c_void,
    globals_ctor: Option<unsafe extern "C" fn(*mut std::ffi::c_void)>,
    globals_dtor: Option<unsafe extern "C" fn(*mut std::ffi::c_void)>,
}

impl Default for ModuleBuilder<'_> {
    fn default() -> Self {
        Self {
            name: String::new(),
            version: String::new(),
            functions: vec![],
            constants: vec![],
            classes: vec![],
            interfaces: vec![],
            #[cfg(feature = "enum")]
            enums: vec![],
            startup_func: None,
            shutdown_func: None,
            request_startup_func: None,
            request_shutdown_func: None,
            post_deactivate_func: None,
            sapi_activate: None,
            #[cfg(feature = "observer")]
            observers: false,
            info_func: None,
            globals_size: 0,
            #[cfg(php_zts)]
            globals_id_ptr: ptr::null_mut(),
            #[cfg(not(php_zts))]
            globals_ptr: ptr::null_mut(),
            globals_ctor: None,
            globals_dtor: None,
        }
    }
}

impl ModuleBuilder<'_> {
    /// Creates a new module builder with a given name and version.
    ///
    /// # Arguments
    ///
    /// * `name` - The name of the extension.
    /// * `version` - The current version of the extension.
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
            ..Default::default()
        }
    }

    /// Overrides module name.
    ///
    /// # Arguments
    ///
    /// * `name` - The name of the extension.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// Overrides module version.
    ///
    /// # Arguments
    ///
    /// * `version` - The current version of the extension.
    pub fn version(mut self, version: impl Into<String>) -> Self {
        self.version = version.into();
        self
    }

    /// Sets the startup function for the extension.
    ///
    /// # Arguments
    ///
    /// * `func` - The function to be called on startup.
    pub fn startup_function(mut self, func: StartupShutdownFunc) -> Self {
        self.startup_func = Some(func);
        self
    }

    /// Sets the shutdown function for the extension.
    ///
    /// # Arguments
    ///
    /// * `func` - The function to be called on shutdown.
    pub fn shutdown_function(mut self, func: StartupShutdownFunc) -> Self {
        self.shutdown_func = Some(func);
        self
    }

    /// Sets the request startup function for the extension.
    ///
    /// # Arguments
    ///
    /// * `func` - The function to be called when startup is requested.
    pub fn request_startup_function(mut self, func: StartupShutdownFunc) -> Self {
        self.request_startup_func = Some(func);
        self
    }

    /// Sets the request shutdown function for the extension.
    ///
    /// # Arguments
    ///
    /// * `func` - The function to be called when shutdown is requested.
    pub fn request_shutdown_function(mut self, func: StartupShutdownFunc) -> Self {
        self.request_shutdown_func = Some(func);
        self
    }

    /// Sets the post request shutdown function for the extension.
    ///
    /// This function can be useful if you need to do any final cleanup at the
    /// very end of a request, after all other resources have been released. For
    /// example, if your extension creates any persistent resources that last
    /// beyond a single request, you could use this function to clean those up.
    /// # Arguments
    ///
    /// * `func` - The function to be called when shutdown is requested.
    pub fn post_deactivate_function(mut self, func: unsafe extern "C" fn() -> i32) -> Self {
        self.post_deactivate_func = Some(func);
        self
    }

    /// Runs `callback` at the start of every request, with the request
    /// information that the SAPI gives.
    ///
    /// The callback runs from `sapi_module.activate`, after the SAPI handler.
    /// Unlike the request startup function, it also runs for each request of a
    /// `FrankenPHP` worker. At this point the response headers are empty, so
    /// [`set_header`](crate::zend::set_header) and
    /// [`set_response_code`](crate::zend::set_response_code) work. `$_SERVER`
    /// does not exist yet and no PHP code can run.
    ///
    /// A panic in `callback` is printed and ignored. A module loaded with
    /// `dl()` refuses to start when it has this callback. Calling this method
    /// again replaces the callback.
    ///
    /// ```ignore
    /// use ext_php_rs::prelude::*;
    /// use ext_php_rs::zend::{SapiRequestInfo, set_header, set_response_code};
    ///
    /// #[php_module]
    /// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
    ///     module.sapi_activate_function(|info: &SapiRequestInfo| {
    ///         if info.request_uri() == Some("/old") {
    ///             let _ = set_header("Location: /new");
    ///             let _ = set_response_code(301);
    ///         }
    ///     })
    /// }
    /// ```
    pub fn sapi_activate_function<F>(mut self, callback: F) -> Self
    where
        F: Fn(&SapiRequestInfo) + Send + Sync + 'static,
    {
        self.sapi_activate = Some(ActivateCallback::new(callback));
        self
    }

    /// Sets the extension information function for the extension.
    ///
    /// # Arguments
    ///
    /// * `func` - The function to be called to retrieve the information about
    ///   the extension.
    pub fn info_function(mut self, func: InfoFunc) -> Self {
        self.info_func = Some(func);
        self
    }

    /// Registers a module globals struct with this extension.
    ///
    /// PHP will allocate per-thread storage (ZTS) or use the static's inline
    /// storage (non-ZTS), calling GINIT/GSHUTDOWN callbacks automatically.
    ///
    /// Only one globals struct per module is supported (PHP limitation).
    /// Calling this a second time will overwrite the previous registration.
    ///
    /// # Arguments
    ///
    /// * `handle` - A static [`ModuleGlobals`] that will hold the globals.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// use ext_php_rs::prelude::*;
    /// use ext_php_rs::zend::{ModuleGlobal, ModuleGlobals};
    ///
    /// #[derive(Default)]
    /// struct MyGlobals { counter: i64 }
    /// impl ModuleGlobal for MyGlobals {}
    ///
    /// static MY_GLOBALS: ModuleGlobals<MyGlobals> = ModuleGlobals::new();
    ///
    /// #[php_module]
    /// pub fn module(module: ModuleBuilder) -> ModuleBuilder {
    ///     module.globals(&MY_GLOBALS)
    /// }
    /// ```
    pub fn globals<T: ModuleGlobal>(mut self, handle: &'static ModuleGlobals<T>) -> Self {
        use crate::zend::module_globals::{ginit_callback, gshutdown_callback};

        self.globals_size = std::mem::size_of::<T>();
        #[cfg(php_zts)]
        {
            self.globals_id_ptr = handle.id_ptr();
        }
        #[cfg(not(php_zts))]
        {
            self.globals_ptr = handle.data_ptr();
        }
        self.globals_ctor = Some(ginit_callback::<T>);
        self.globals_dtor = Some(gshutdown_callback::<T>);
        self
    }

    /// Registers a function call observer for profiling or tracing.
    ///
    /// The factory function is called once, at the first MINIT, to create
    /// a singleton observer instance shared across all requests and threads.
    /// When the SAPI starts the module again in the same process, the hook is
    /// registered again with the same instance.
    /// The observer must be `Send + Sync` as it may be accessed concurrently
    /// in ZTS builds.
    ///
    /// # Arguments
    ///
    /// * `factory` - A function that creates an observer instance
    ///
    /// # Example
    ///
    /// ```ignore
    /// use ext_php_rs::prelude::*;
    /// use ext_php_rs::zend::{FcallObserver, FcallInfo, ExecuteData};
    /// use ext_php_rs::types::Zval;
    ///
    /// struct MyProfiler;
    ///
    /// impl FcallObserver for MyProfiler {
    ///     fn should_observe(&self, info: &FcallInfo) -> bool {
    ///         !info.is_internal
    ///     }
    ///     fn begin(&self, _: &ExecuteData) {}
    ///     fn end(&self, _: &ExecuteData, _: Option<&Zval>) {}
    /// }
    ///
    /// #[php_module]
    /// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
    ///     module.fcall_observer(|| MyProfiler)
    /// }
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if called more than once on the same module.
    #[cfg(feature = "observer")]
    pub fn fcall_observer<F, O>(mut self, factory: F) -> Self
    where
        F: Fn() -> O + Send + Sync + 'static,
        O: crate::zend::FcallObserver + Send + Sync,
    {
        let boxed_factory: Box<
            dyn Fn() -> Box<dyn crate::zend::FcallObserver + Send + Sync> + Send + Sync,
        > = Box::new(move || Box::new(factory()));
        crate::zend::observer::register_fcall_observer_factory(boxed_factory);
        self.observers = true;
        self
    }

    /// Registers an error observer for monitoring PHP errors.
    ///
    /// The factory function is called once, at the first MINIT, to create
    /// a singleton observer instance shared across all requests.
    /// When the SAPI starts the module again in the same process, the hook is
    /// registered again with the same instance.
    /// The observer must be `Send + Sync` for ZTS builds.
    ///
    /// # Arguments
    ///
    /// * `factory` - A function that creates an observer instance
    ///
    /// # Example
    ///
    /// ```ignore
    /// use ext_php_rs::prelude::*;
    ///
    /// struct MyErrorLogger;
    ///
    /// impl ErrorObserver for MyErrorLogger {
    ///     fn should_observe(&self, error_type: ErrorType) -> bool {
    ///         ErrorType::Fatal.contains(error_type)
    ///     }
    ///
    ///     fn on_error(&self, error: &ErrorInfo) {
    ///         eprintln!("[{}:{}] {}",
    ///             error.filename.unwrap_or("<unknown>"),
    ///             error.lineno,
    ///             error.message
    ///         );
    ///     }
    /// }
    ///
    /// #[php_module]
    /// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
    ///     module.error_observer(MyErrorLogger)
    /// }
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if called more than once on the same module.
    #[cfg(feature = "observer")]
    pub fn error_observer<F, O>(mut self, factory: F) -> Self
    where
        F: Fn() -> O + Send + Sync + 'static,
        O: crate::zend::ErrorObserver + Send + Sync,
    {
        let boxed_factory: Box<
            dyn Fn() -> Box<dyn crate::zend::ErrorObserver + Send + Sync> + Send + Sync,
        > = Box::new(move || Box::new(factory()));
        crate::zend::error_observer::register_error_observer_factory(boxed_factory);
        self.observers = true;
        self
    }

    /// Registers an exception observer for monitoring thrown PHP exceptions.
    ///
    /// The factory function is called once, at the first MINIT, to create
    /// a singleton observer instance shared across all requests.
    /// When the SAPI starts the module again in the same process, the hook is
    /// registered again with the same instance.
    /// The observer must be `Send + Sync` for ZTS builds.
    ///
    /// The observer is called at throw time, before any catch blocks are
    /// evaluated.
    ///
    /// # Arguments
    ///
    /// * `factory` - A function that creates an observer instance
    ///
    /// # Example
    ///
    /// ```ignore
    /// use ext_php_rs::prelude::*;
    ///
    /// struct MyExceptionLogger;
    ///
    /// impl ExceptionObserver for MyExceptionLogger {
    ///     fn on_exception(&self, exception: &ExceptionInfo) {
    ///         eprintln!("[EXCEPTION] {}: {} at {}:{}",
    ///             exception.class_name,
    ///             exception.message.as_deref().unwrap_or("<no message>"),
    ///             exception.file.as_deref().unwrap_or("<unknown>"),
    ///             exception.line
    ///         );
    ///     }
    /// }
    ///
    /// #[php_module]
    /// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
    ///     module.exception_observer(|| MyExceptionLogger)
    /// }
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if called more than once on the same module.
    #[cfg(feature = "observer")]
    pub fn exception_observer<F, O>(mut self, factory: F) -> Self
    where
        F: Fn() -> O + Send + Sync + 'static,
        O: crate::zend::ExceptionObserver + Send + Sync,
    {
        let boxed_factory: Box<
            dyn Fn() -> Box<dyn crate::zend::ExceptionObserver + Send + Sync> + Send + Sync,
        > = Box::new(move || Box::new(factory()));
        crate::zend::exception_observer::register_exception_observer_factory(boxed_factory);
        self.observers = true;
        self
    }

    /// Adds a function to the extension.
    ///
    /// # Arguments
    ///
    /// * `func` - The function to be added to the extension.
    pub fn function(mut self, func: FunctionBuilder<'static>) -> Self {
        self.functions.push(func);
        self
    }

    /// Adds a constant to the extension.
    ///
    /// # Arguments
    ///
    /// * `const` - Tuple containing the name, value and doc comments for the
    ///   constant. This is a tuple to support the [`wrap_constant`] macro.
    ///
    /// [`wrap_constant`]: crate::wrap_constant
    pub fn constant(
        mut self,
        r#const: (&str, impl IntoConst + Send + 'static, DocComments),
    ) -> Self {
        let (name, val, docs) = r#const;
        self.constants.push((
            name.into(),
            Box::new(val) as Box<dyn IntoConst + Send>,
            docs,
        ));
        self
    }

    /// Adds a interface to the extension.
    ///
    /// # Panics
    ///
    /// * Panics if a constant could not be registered.
    #[expect(
        clippy::expect_used,
        reason = "registration runs in MINIT, where a failure is an extension bug the engine cannot recover from"
    )]
    pub fn interface<T: RegisteredClass>(mut self) -> Self {
        self.interfaces.push(|| {
            let mut builder = ClassBuilder::new(T::CLASS_NAME);
            for (method, flags) in T::method_builders() {
                builder = builder.method(method, flags);
            }
            for interface in T::IMPLEMENTS {
                builder = builder.implements(*interface);
            }
            for (name, value, docs, flags) in T::constants() {
                builder = builder
                    .dyn_constant(*name, *value, docs, *flags)
                    .expect("Failed to register constant");
            }

            if let Some(modifier) = T::BUILDER_MODIFIER {
                builder = modifier(builder);
            }

            builder = builder.flags(ClassFlags::Interface);
            // Note: interfaces should NOT have object_override because they cannot be
            // instantiated
            builder
                .registration(|ce, arg_info| {
                    T::get_metadata().set_ce(ce);
                    T::get_metadata().set_arg_info(arg_info);
                })
                .docs(T::DOC_COMMENTS)
        });
        self
    }

    /// Adds a class to the extension.
    ///
    /// # Panics
    ///
    /// * Panics if a constant could not be registered.
    #[expect(
        clippy::expect_used,
        reason = "registration runs in MINIT, where a failure is an extension bug the engine cannot recover from"
    )]
    pub fn class<T: RegisteredClass>(mut self) -> Self {
        self.classes.push(|| {
            let mut builder = ClassBuilder::new(T::CLASS_NAME);
            for (method, flags) in T::method_builders() {
                builder = builder.method(method, flags);
            }
            // Methods from #[php_impl_interface] trait implementations.
            // Uses the inventory crate for cross-crate method discovery.
            for (method, flags) in T::interface_method_implementations() {
                builder = builder.method(method, flags);
            }
            if let Some(parent) = T::EXTENDS {
                builder = builder.extends(parent);
            }
            // Interfaces declared via #[php(implements(...))] attribute
            for interface in T::IMPLEMENTS {
                builder = builder.implements(*interface);
            }
            // Interfaces from #[php_impl_interface] trait implementations.
            // Uses the inventory crate for cross-crate interface discovery.
            for interface in T::interface_implementations() {
                builder = builder.implements(interface);
            }
            for (name, value, docs, flags) in T::constants() {
                builder = builder
                    .dyn_constant(*name, *value, docs, *flags)
                    .expect("Failed to register constant");
            }
            for desc in T::get_metadata().all_properties() {
                let default_stub = if desc.nullable {
                    Some("null".into())
                } else {
                    None
                };
                builder = builder.property(crate::builders::ClassProperty {
                    name: desc.name.into(),
                    flags: desc.flags,
                    default: None,
                    docs: desc.docs,
                    ty: Some(desc.ty),
                    nullable: desc.nullable,
                    readonly: desc.readonly,
                    default_stub,
                });
            }
            for (name, flags, default, docs) in T::static_properties() {
                let default_stub = default.map(crate::convert::IntoZvalDyn::stub_value);
                let default_fn = default.map(|v| {
                    Box::new(move || v.as_zval(true))
                        as Box<dyn FnOnce() -> crate::error::Result<crate::types::Zval>>
                });
                builder = builder.property(crate::builders::ClassProperty {
                    name: (*name).into(),
                    flags: *flags,
                    default: default_fn,
                    docs,
                    ty: None,
                    nullable: false,
                    readonly: false,
                    default_stub,
                });
            }
            if let Some(modifier) = T::BUILDER_MODIFIER {
                builder = modifier(builder);
            }

            builder
                .flags(T::FLAGS)
                .object_override::<T>()
                .registration(|ce, arg_info| {
                    T::get_metadata().set_ce(ce);
                    T::get_metadata().set_arg_info(arg_info);
                })
                .docs(T::DOC_COMMENTS)
        });
        self
    }

    /// Adds an enum to the extension.
    #[cfg(feature = "enum")]
    pub fn enumeration<T>(mut self) -> Self
    where
        T: RegisteredClass + RegisteredEnum,
    {
        self.enums.push(|| {
            let mut builder = EnumBuilder::new(T::CLASS_NAME);
            for case in T::CASES {
                builder = builder.case(case);
            }
            for (method, flags) in T::method_builders() {
                builder = builder.method(method, flags);
            }

            builder
                .registration(|ce, arg_info| {
                    T::get_metadata().set_ce(ce);
                    T::get_metadata().set_arg_info(arg_info);
                })
                .docs(T::DOC_COMMENTS)
        });

        self
    }
}

#[cfg(feature = "observer")]
impl<'a> ModuleBuilder<'a> {
    /// Register a [`ZendExtensionHandler`] and configure which hooks PHP should
    /// call.
    ///
    /// Returns a [`ZendExtensionBuilder`] that exposes three opt-in methods
    /// (`hook_statements`, `hook_fcalls`, `hook_op_array_compile`). Call
    /// [`ZendExtensionBuilder::finish`] to return to `ModuleBuilder`.
    ///
    /// # Example
    ///
    /// ```ignore
    /// module
    ///     .zend_extension(|| MyProfiler::new())
    ///     .hook_statements()
    ///     .finish()
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if called more than once on the same module.
    ///
    /// [`ZendExtensionHandler`]: crate::zend::ZendExtensionHandler
    /// [`ZendExtensionBuilder`]: crate::zend::ZendExtensionBuilder
    /// [`ZendExtensionBuilder::finish`]: crate::zend::ZendExtensionBuilder::finish
    pub fn zend_extension<F, H>(
        self,
        factory: F,
    ) -> crate::zend::zend_extension::ZendExtensionBuilder<'a>
    where
        F: Fn() -> H + Send + Sync + 'static,
        H: crate::zend::ZendExtensionHandler,
    {
        crate::zend::zend_extension::ZendExtensionBuilder::new(self, factory)
    }
}

/// Artifacts from the [`ModuleBuilder`] that should be revisited inside the
/// extension startup function.
pub struct ModuleStartup {
    #[cfg(feature = "observer")]
    name: String,
    #[cfg(feature = "observer")]
    version: String,
    #[cfg(feature = "observer")]
    observers: bool,
    constants: Vec<(String, Box<dyn IntoConst + Send>)>,
    classes: Vec<fn() -> ClassBuilder>,
    interfaces: Vec<fn() -> ClassBuilder>,
    #[cfg(feature = "enum")]
    enums: Vec<fn() -> EnumBuilder>,
    /// Parameters of the module's functions to mark `#[\SensitiveParameter]`.
    /// The engine registers the functions before MINIT, so `startup` can.
    sensitive: SensitiveParameters,
}

impl ModuleStartup {
    /// Completes startup of the module. Should only be called inside the module
    /// startup function, which runs again when the SAPI starts the module again
    /// in the same process (e.g. a `FrankenPHP` worker restart): everything is
    /// registered anew each time.
    ///
    /// # Errors
    ///
    /// * Returns an error if a constant, interface, class or enum could not be
    ///   registered. The generated MINIT then returns `FAILURE` and PHP refuses
    ///   to start the module.
    pub fn startup(&self, _ty: i32, mod_num: i32) -> Result<()> {
        let module = minit_module(mod_num)?;
        // SAFETY: `minit_module` returns the live entry of the running MINIT.
        let temporary = u32::from(unsafe { module.as_ref() }.type_) == MODULE_TEMPORARY;

        // The engine sizes the observer slots after the MINIT of the modules
        // loaded at startup, and unloads a `dl()` module at request end.
        #[cfg(feature = "observer")]
        if temporary && self.observers {
            return Err(crate::error::Error::ObserverUnderDl);
        }

        for (name, val) in &self.constants {
            val.register_constant(name, mod_num)?;
        }

        if !self.sensitive.is_empty() {
            let table = crate::zend::CompilerGlobals::get().function_table;
            mark_sensitive(table, &self.sensitive);
        }

        // Interfaces must be registered before classes so that classes can implement
        // them
        self.interfaces.iter().try_for_each(|c| c().register())?;

        self.classes.iter().try_for_each(|c| c().register())?;

        #[cfg(feature = "enum")]
        self.enums
            .iter()
            .try_for_each(|builder| builder().register())?;

        // Initialize observer systems if registered
        #[cfg(feature = "observer")]
        unsafe {
            crate::zend::observer::observer_startup();
            crate::zend::error_observer::error_observer_startup();
            crate::zend::exception_observer::exception_observer_startup();
            crate::zend::zend_extension::zend_extension_startup(&self.name, &self.version);
        }

        // SAFETY: this runs in MINIT, and the hook goes in last so that no
        // failed step leaves it installed.
        unsafe { sapi_activate::install(module, temporary) }
    }
}

/// Returns `EG(current_module)` while the MINIT of module `mod_num` runs.
fn minit_module(mod_num: i32) -> Result<NonNull<ModuleEntry>> {
    let module = NonNull::new(ExecutorGlobals::get().current_module)
        .ok_or(crate::error::Error::StartupOutsideMinit)?;
    // SAFETY: the engine sets `EG(current_module)` only while it starts a
    // module, to that module's live entry, and clears it after its MINIT.
    if unsafe { module.as_ref() }.module_number == mod_num {
        Ok(module)
    } else {
        Err(crate::error::Error::StartupOutsideMinit)
    }
}

/// A function to be called when the extension is starting up or shutting down.
pub type StartupShutdownFunc = unsafe extern "C" fn(_type: i32, _module_number: i32) -> i32;

/// A function to be called when `phpinfo();` is called.
pub type InfoFunc = unsafe extern "C" fn(zend_module: *mut ModuleEntry);

impl ModuleBuilder<'_> {
    /// Checks that no two functions share a PHP name. The engine compares
    /// function names ignoring ASCII case.
    fn validate(&self) -> Result<()> {
        match first_duplicate(self.functions.iter().map(|f| f.name.as_str()), true) {
            Some(name) => Err(crate::error::Error::DuplicateFunction {
                function: name.to_owned(),
            }),
            None => Ok(()),
        }
    }
}

/// Builds a [`ModuleEntry`] and [`ModuleStartup`] from a [`ModuleBuilder`].
/// This is the entry point for the module to be registered with PHP.
impl TryFrom<ModuleBuilder<'_>> for (ModuleEntry, ModuleStartup, ModuleAllocations) {
    type Error = crate::error::Error;

    #[allow(clippy::too_many_lines)]
    fn try_from(builder: ModuleBuilder) -> Result<Self, Self::Error> {
        builder.validate()?;
        let mut arg_info = Vec::with_capacity(builder.functions.len());
        let mut function_table = Vec::with_capacity(builder.functions.len() + 1);
        let mut sensitive = SensitiveParameters::new();
        for function in builder.functions {
            sensitive.extend(function.sensitive());
            let (entry, args) = function.build()?;
            function_table.push(entry);
            arg_info.push(args);
        }
        function_table.push(FunctionEntry::end());
        let function_table = function_table.into_boxed_slice();
        let functions = function_table.as_ptr();

        #[cfg(feature = "observer")]
        let ext_name = builder.name.clone();
        #[cfg(feature = "observer")]
        let ext_version = builder.version.clone();

        sapi_activate::set_callback(builder.sapi_activate);

        let owned_name = CString::new(builder.name)?;
        let owned_version = CString::new(builder.version)?;
        let name = owned_name.as_ptr();
        let version = owned_version.as_ptr();

        let startup = ModuleStartup {
            #[cfg(feature = "observer")]
            name: ext_name,
            #[cfg(feature = "observer")]
            version: ext_version,
            #[cfg(feature = "observer")]
            observers: builder.observers,
            constants: builder
                .constants
                .into_iter()
                .map(|(n, v, _)| (n, v))
                .collect(),
            classes: builder.classes,
            interfaces: builder.interfaces,
            #[cfg(feature = "enum")]
            enums: builder.enums,
            sensitive,
        };

        #[cfg(not(php_zts))]
        let module_entry = ModuleEntry {
            size: mem::size_of::<ModuleEntry>().try_into()?,
            zend_api: ZEND_MODULE_API_NO,
            zend_debug: u8::from(PHP_DEBUG),
            zts: u8::from(PHP_ZTS),
            ini_entry: ptr::null(),
            deps: ptr::null(),
            name,
            functions,
            module_startup_func: builder.startup_func,
            module_shutdown_func: builder.shutdown_func,
            request_startup_func: builder.request_startup_func,
            request_shutdown_func: builder.request_shutdown_func,
            info_func: builder.info_func,
            version,
            globals_size: builder.globals_size,
            globals_ptr: builder.globals_ptr,
            globals_ctor: builder.globals_ctor,
            globals_dtor: builder.globals_dtor,
            post_deactivate_func: builder.post_deactivate_func,
            module_started: 0,
            type_: 0,
            handle: ptr::null_mut(),
            module_number: 0,
            build_id: unsafe { ext_php_rs_php_build_id() },
        };

        #[cfg(php_zts)]
        let module_entry = ModuleEntry {
            size: mem::size_of::<ModuleEntry>().try_into()?,
            zend_api: ZEND_MODULE_API_NO,
            zend_debug: u8::from(PHP_DEBUG),
            zts: u8::from(PHP_ZTS),
            ini_entry: ptr::null(),
            deps: ptr::null(),
            name,
            functions,
            module_startup_func: builder.startup_func,
            module_shutdown_func: builder.shutdown_func,
            request_startup_func: builder.request_startup_func,
            request_shutdown_func: builder.request_shutdown_func,
            info_func: builder.info_func,
            version,
            globals_size: builder.globals_size,
            globals_id_ptr: builder.globals_id_ptr,
            globals_ctor: builder.globals_ctor,
            globals_dtor: builder.globals_dtor,
            post_deactivate_func: builder.post_deactivate_func,
            module_started: 0,
            type_: 0,
            handle: ptr::null_mut(),
            module_number: 0,
            build_id: unsafe { ext_php_rs_php_build_id() },
        };

        Ok((
            module_entry,
            startup,
            ModuleAllocations {
                functions: function_table,
                arg_info: arg_info.into_boxed_slice(),
                name: owned_name,
                version: owned_version,
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use crate::test::{
        test_deactivate_function, test_function, test_info_function, test_startup_shutdown_function,
    };

    use super::*;

    #[test]
    fn test_new() {
        let builder = ModuleBuilder::new("test", "1.0");
        assert_eq!(builder.name, "test");
        assert_eq!(builder.version, "1.0");
        assert!(builder.functions.is_empty());
        assert!(builder.constants.is_empty());
        assert_eq!(builder.classes.len(), 0);
        assert_eq!(builder.interfaces.len(), 0);
        assert!(builder.startup_func.is_none());
        assert!(builder.shutdown_func.is_none());
        assert!(builder.request_startup_func.is_none());
        assert!(builder.request_shutdown_func.is_none());
        assert!(builder.post_deactivate_func.is_none());
        assert!(builder.info_func.is_none());
        #[cfg(feature = "enum")]
        assert_eq!(builder.enums.len(), 0);
    }

    #[test]
    fn functions_that_differ_only_by_case_fail_the_module_build() {
        let builder = ModuleBuilder::new("test", "1.0")
            .function(FunctionBuilder::new("say_hello", test_function))
            .function(FunctionBuilder::new("Say_Hello", test_function));
        let built = <(ModuleEntry, ModuleStartup, ModuleAllocations)>::try_from(builder);
        assert!(matches!(
            built,
            Err(crate::error::Error::DuplicateFunction { function }) if function == "Say_Hello"
        ));
    }

    #[test]
    fn test_name() {
        let builder = ModuleBuilder::new("test", "1.0").name("new_test");
        assert_eq!(builder.name, "new_test");
    }

    #[test]
    fn test_version() {
        let builder = ModuleBuilder::new("test", "1.0").version("2.0");
        assert_eq!(builder.version, "2.0");
    }

    #[test]
    fn test_startup_function() {
        let builder =
            ModuleBuilder::new("test", "1.0").startup_function(test_startup_shutdown_function);
        assert!(builder.startup_func.is_some());
    }

    #[test]
    fn test_shutdown_function() {
        let builder =
            ModuleBuilder::new("test", "1.0").shutdown_function(test_startup_shutdown_function);
        assert!(builder.shutdown_func.is_some());
    }

    #[test]
    fn test_request_startup_function() {
        let builder = ModuleBuilder::new("test", "1.0")
            .request_startup_function(test_startup_shutdown_function);
        assert!(builder.request_startup_func.is_some());
    }

    #[test]
    fn test_request_shutdown_function() {
        let builder = ModuleBuilder::new("test", "1.0")
            .request_shutdown_function(test_startup_shutdown_function);
        assert!(builder.request_shutdown_func.is_some());
    }

    #[test]
    fn test_set_post_deactivate_function() {
        let builder =
            ModuleBuilder::new("test", "1.0").post_deactivate_function(test_deactivate_function);
        assert!(builder.post_deactivate_func.is_some());
    }

    #[test]
    fn test_set_info_function() {
        let builder = ModuleBuilder::new("test", "1.0").info_function(test_info_function);
        assert!(builder.info_func.is_some());
    }

    #[test]
    fn test_add_function() {
        let builder =
            ModuleBuilder::new("test", "1.0").function(FunctionBuilder::new("test", test_function));
        assert_eq!(builder.functions.len(), 1);
    }

    #[test]
    #[cfg(feature = "embed")]
    fn test_add_constant() {
        let builder =
            ModuleBuilder::new("test", "1.0").constant(("TEST_CONST", 42, DocComments::default()));
        assert_eq!(builder.constants.len(), 1);
        assert_eq!(builder.constants[0].0, "TEST_CONST");
        // TODO: Check if the value is 42
        assert_eq!(builder.constants[0].2, DocComments::default());
    }
}
