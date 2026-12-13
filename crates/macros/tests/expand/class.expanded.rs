#[macro_use]
extern crate ext_php_rs_derive;
/// Doc comments for MyClass.
/// This is a basic class example.
pub struct MyClass {}
impl ::ext_php_rs::class::RegisteredClass for MyClass {
    const CLASS_NAME: &'static str = "MyClass";
    const BUILDER_MODIFIER: ::std::option::Option<
        fn(::ext_php_rs::builders::ClassBuilder) -> ::ext_php_rs::builders::ClassBuilder,
    > = ::std::option::Option::None;
    const EXTENDS: ::std::option::Option<::ext_php_rs::class::ClassEntryInfo> = None;
    const IMPLEMENTS: &'static [::ext_php_rs::class::ClassEntryInfo] = &[];
    const FLAGS: ::ext_php_rs::flags::ClassFlags = ::ext_php_rs::flags::ClassFlags::empty();
    const DOC_COMMENTS: &'static [&'static str] = &[
        " Doc comments for MyClass.",
        " This is a basic class example.",
    ];
    #[inline]
    fn get_metadata() -> &'static ::ext_php_rs::class::ClassMetadata<Self> {
        static FIELD_PROPS: [::ext_php_rs::internal::property::PropertyDescriptor<
            MyClass,
        >; 0usize] = [];
        static METADATA: ::ext_php_rs::class::ClassMetadata<MyClass> = ::ext_php_rs::class::ClassMetadata::new(
            &FIELD_PROPS,
        );
        &METADATA
    }
    #[must_use]
    fn static_properties() -> &'static [(
        &'static str,
        ::ext_php_rs::flags::PropertyFlags,
        ::std::option::Option<&'static (dyn ::ext_php_rs::convert::IntoZvalDyn + Sync)>,
        &'static [&'static str],
    )] {
        static STATIC_PROPS: &[(
            &str,
            ::ext_php_rs::flags::PropertyFlags,
            ::std::option::Option<
                &'static (dyn ::ext_php_rs::convert::IntoZvalDyn + Sync),
            >,
            &[&str],
        )] = &[];
        STATIC_PROPS
    }
    #[inline]
    fn method_properties() -> &'static [::ext_php_rs::internal::property::PropertyDescriptor<
        Self,
    >] {
        use ::ext_php_rs::internal::class::PhpClassImpl;
        ::ext_php_rs::internal::class::PhpClassImplCollector::<Self>::default()
            .get_method_props()
    }
    #[inline]
    fn method_builders() -> ::std::vec::Vec<
        (
            ::ext_php_rs::builders::FunctionBuilder<'static>,
            ::ext_php_rs::flags::MethodFlags,
        ),
    > {
        use ::ext_php_rs::internal::class::PhpClassImpl;
        ::ext_php_rs::internal::class::PhpClassImplCollector::<Self>::default()
            .get_methods()
    }
    #[inline]
    fn constructor() -> ::std::option::Option<
        ::ext_php_rs::class::ConstructorMeta<Self>,
    > {
        use ::ext_php_rs::internal::class::PhpClassImpl;
        ::ext_php_rs::internal::class::PhpClassImplCollector::<Self>::default()
            .get_constructor()
    }
    #[inline]
    fn constants() -> &'static [(
        &'static str,
        &'static dyn ::ext_php_rs::convert::IntoZvalDyn,
        &'static [&'static str],
        ::ext_php_rs::flags::ConstantFlags,
    )] {
        use ::ext_php_rs::internal::class::PhpClassImpl;
        ::ext_php_rs::internal::class::PhpClassImplCollector::<Self>::default()
            .get_constants()
    }
    #[inline]
    fn interface_implementations() -> ::std::vec::Vec<
        ::ext_php_rs::class::ClassEntryInfo,
    > {
        let my_type_id = ::std::any::TypeId::of::<Self>();
        ::ext_php_rs::inventory::iter::<
            ::ext_php_rs::internal::class::InterfaceRegistration,
        >()
            .filter(|reg| reg.class_type_id == my_type_id)
            .map(|reg| (reg.interface_getter)())
            .collect()
    }
    #[inline]
    fn interface_method_implementations() -> ::std::vec::Vec<
        (
            ::ext_php_rs::builders::FunctionBuilder<'static>,
            ::ext_php_rs::flags::MethodFlags,
        ),
    > {
        use ::ext_php_rs::internal::class::InterfaceMethodsProvider;
        ::ext_php_rs::internal::class::PhpClassImplCollector::<Self>::default()
            .get_interface_methods()
    }
    #[inline]
    #[must_use]
    fn default_init() -> ::std::option::Option<Self> {
        use ::ext_php_rs::internal::class::ProbeDefault as _;
        ::ext_php_rs::internal::class::DefaultProbe::<Self>::default().default_init()
    }
    #[inline]
    #[must_use]
    fn clone_fn() -> ::std::option::Option<fn(&Self) -> Self> {
        use ::ext_php_rs::internal::class::ProbeClone as _;
        ::ext_php_rs::internal::class::CloneProbe::<Self>::default().clone_fn()
    }
}
impl ::ext_php_rs::class::PhpClass for MyClass {}
impl ::ext_php_rs::convert::IntoZendObject for MyClass {
    #[inline]
    fn into_zend_object(
        self,
    ) -> ::ext_php_rs::error::Result<
        ::ext_php_rs::boxed::ZBox<::ext_php_rs::types::ZendObject>,
    > {
        Ok(::ext_php_rs::types::ZendClassObject::new(self).into())
    }
}
impl ::ext_php_rs::convert::IntoZval for MyClass {
    const TYPE: ::ext_php_rs::flags::DataType = ::ext_php_rs::flags::DataType::object(
        <MyClass as ::ext_php_rs::class::RegisteredClass>::CLASS_NAME,
    );
    const NULLABLE: bool = false;
    #[inline]
    fn set_zval(
        self,
        zv: &mut ::ext_php_rs::types::Zval,
        persistent: bool,
    ) -> ::ext_php_rs::error::Result<()> {
        use ::ext_php_rs::convert::IntoZendObject;
        self.into_zend_object()?.set_zval(zv, persistent)
    }
}
impl MyClass {
    pub fn __construct(first: i64, second: i64) -> Self {
        let _ = (first, second);
        Self {}
    }
    pub fn get_first(&self) -> i64 {
        1
    }
    pub fn set_first(&mut self, _value: i64) {}
    pub fn get_second(&self) -> String {
        String::new()
    }
    pub fn plain(&self) {}
}
const _: () = if !!::ext_php_rs::internal::class::is_readonly_class(
    <MyClass as ::ext_php_rs::class::RegisteredClass>::FLAGS,
) {
    {
        ::core::panicking::panic_fmt(
            format_args!(
                "A readonly class cannot have a `#[php(setter)]`: all its properties are readonly.",
            ),
        );
    }
};
impl ::ext_php_rs::internal::class::PhpClassImpl<MyClass>
for ::ext_php_rs::internal::class::PhpClassImplCollector<MyClass> {
    fn get_methods(
        self,
    ) -> ::std::vec::Vec<
        (
            ::ext_php_rs::builders::FunctionBuilder<'static>,
            ::ext_php_rs::flags::MethodFlags,
        ),
    > {
        ::alloc::boxed::box_assume_init_into_vec_unsafe(
            ::alloc::intrinsics::write_box_via_move(
                ::alloc::boxed::Box::new_uninit(),
                [
                    (
                        {
                            const __REQUIRED: usize = ::ext_php_rs::args::required_count(
                                &[],
                            );
                            ::ext_php_rs::builders::FunctionBuilder::new(
                                    "plain",
                                    {
                                        #[allow(clippy::used_underscore_binding)]
                                        extern "C" fn handler(
                                            ex: &mut ::ext_php_rs::zend::ExecuteData,
                                            retval: &mut ::ext_php_rs::types::Zval,
                                        ) {
                                            ::ext_php_rs::zend::run_handler(
                                                ::std::panic::AssertUnwindSafe(|| {
                                                    use ::ext_php_rs::convert::{FromZvalMut, IntoZval};
                                                    let __num_args = unsafe { ex.This.u2.num_args } as usize;
                                                    if !(__REQUIRED..=0usize).contains(&__num_args) {
                                                        unsafe {
                                                            ::ext_php_rs::ffi::zend_wrong_parameters_count_error(
                                                                __REQUIRED.try_into().unwrap_or(u32::MAX),
                                                                0u32,
                                                            );
                                                        };
                                                        return;
                                                    }
                                                    let __this = match ex.get_object::<MyClass>() {
                                                        Some(v) => v,
                                                        None => {
                                                            ::ext_php_rs::exception::PhpException::from_message(
                                                                    "Failed to retrieve reference to `$this`".into(),
                                                                )
                                                                .throw();
                                                            return;
                                                        }
                                                    };
                                                    let __payload = match __this.try_borrow() {
                                                        Ok(payload) => payload,
                                                        Err(err) => {
                                                            ::ext_php_rs::exception::PhpException::from(err).throw();
                                                            return;
                                                        }
                                                    };
                                                    let __result = { __payload.plain() };
                                                    if let Err(e) = __result.set_zval(retval, false) {
                                                        let e: ::ext_php_rs::exception::PhpException = e.into();
                                                        e.throw();
                                                    }
                                                }),
                                            );
                                        }
                                        handler
                                    },
                                )
                                .required_args(__REQUIRED)
                                .returns(::ext_php_rs::flags::DataType::Void, false, false)
                        },
                        ::ext_php_rs::flags::MethodFlags::Public,
                    ),
                ],
            ),
        )
    }
    fn get_method_props(
        self,
    ) -> &'static [::ext_php_rs::internal::property::PropertyDescriptor<MyClass>] {
        fn __method_get_0(
            this: &MyClass,
            __zv: &mut ::ext_php_rs::types::Zval,
        ) -> ::ext_php_rs::exception::PhpResult {
            use ::ext_php_rs::convert::IntoZval as _;
            let value = MyClass::get_first(this);
            value
                .set_zval(__zv, false)
                .map_err(|e| ::alloc::__export::must_use({
                    ::alloc::fmt::format(
                        format_args!("Failed to return property value: {0:?}", e),
                    )
                }))?;
            Ok(())
        }
        fn __method_set_0(
            this: &mut MyClass,
            __zv: &::ext_php_rs::types::Zval,
        ) -> ::ext_php_rs::exception::PhpResult {
            let mut __value = __zv.shallow_clone();
            let mut __holder = ::ext_php_rs::internal::argument::holder::<i64, _>();
            let val = match ::ext_php_rs::internal::argument::extract::<
                i64,
                _,
            >(__value.dereference_mut(), &mut __holder) {
                ::std::result::Result::Ok(val) => val,
                ::std::result::Result::Err(
                    ::ext_php_rs::error::Error::Borrow(error),
                ) => {
                    return ::std::result::Result::Err(error.into());
                }
                ::std::result::Result::Err(_) => {
                    return ::std::result::Result::Err(
                        "Unable to convert property value into required type.".into(),
                    );
                }
            };
            MyClass::set_first(this, val);
            ::std::result::Result::Ok(())
        }
        fn __method_get_1(
            this: &MyClass,
            __zv: &mut ::ext_php_rs::types::Zval,
        ) -> ::ext_php_rs::exception::PhpResult {
            use ::ext_php_rs::convert::IntoZval as _;
            let value = MyClass::get_second(this);
            value
                .set_zval(__zv, false)
                .map_err(|e| ::alloc::__export::must_use({
                    ::alloc::fmt::format(
                        format_args!("Failed to return property value: {0:?}", e),
                    )
                }))?;
            Ok(())
        }
        static METHOD_PROPS: [::ext_php_rs::internal::property::PropertyDescriptor<
            MyClass,
        >; 2usize] = [
            ::ext_php_rs::internal::property::PropertyDescriptor {
                name: "first",
                get: ::std::option::Option::Some(__method_get_0),
                set: ::std::option::Option::Some(__method_set_0),
                flags: ::ext_php_rs::flags::PropertyFlags::Public,
                docs: &[],
                ty: <i64 as ::ext_php_rs::convert::IntoZval>::TYPE,
                nullable: <i64 as ::ext_php_rs::convert::IntoZval>::NULLABLE,
                readonly: false,
            },
            ::ext_php_rs::internal::property::PropertyDescriptor {
                name: "second",
                get: ::std::option::Option::Some(__method_get_1),
                set: ::std::option::Option::None,
                flags: ::ext_php_rs::flags::PropertyFlags::Public,
                docs: &[],
                ty: <String as ::ext_php_rs::convert::IntoZval>::TYPE,
                nullable: <String as ::ext_php_rs::convert::IntoZval>::NULLABLE,
                readonly: true,
            },
        ];
        &METHOD_PROPS
    }
    fn get_constructor(
        self,
    ) -> ::std::option::Option<::ext_php_rs::class::ConstructorMeta<MyClass>> {
        ::std::option::Option::Some({
            const __REQUIRED: usize = ::ext_php_rs::args::required_count(
                &[
                    ::ext_php_rs::internal::argument::nullable::<i64, _>() || false,
                    ::ext_php_rs::internal::argument::nullable::<i64, _>() || true,
                ],
            );
            ::ext_php_rs::class::ConstructorMeta {
                constructor: {
                    #[allow(clippy::used_underscore_binding)]
                    fn inner(
                        ex: &mut ::ext_php_rs::zend::ExecuteData,
                    ) -> ::ext_php_rs::class::ConstructorResult<MyClass> {
                        let __num_args = unsafe { ex.This.u2.num_args } as usize;
                        if !(__REQUIRED..=2usize).contains(&__num_args) {
                            unsafe {
                                ::ext_php_rs::ffi::zend_wrong_parameters_count_error(
                                    __REQUIRED.try_into().unwrap_or(u32::MAX),
                                    2u32,
                                );
                            };
                            return ::ext_php_rs::class::ConstructorResult::ArgError;
                        }
                        #[allow(non_snake_case)]
                        let mut __holder_first = ::ext_php_rs::internal::argument::holder::<
                            i64,
                            _,
                        >();
                        let first: i64 = if 0usize < __REQUIRED || __num_args > 0usize {
                            let __zval_0 = unsafe { ex.zend_call_arg(0usize) };
                            let Some(__zval_0) = __zval_0 else {
                                return ::ext_php_rs::class::ConstructorResult::ArgError;
                            };
                            match ::ext_php_rs::internal::argument::extract::<
                                i64,
                                _,
                            >(__zval_0.dereference_mut(), &mut __holder_first) {
                                Ok(value) => value,
                                Err(error) => {
                                    ::ext_php_rs::internal::argument::argument_error(
                                            "first",
                                            &error,
                                        )
                                        .throw();
                                    return ::ext_php_rs::class::ConstructorResult::ArgError;
                                }
                            }
                        } else {
                            match ::ext_php_rs::internal::argument::missing::<i64, _>() {
                                Some(value) => value,
                                None => {
                                    ::ext_php_rs::exception::PhpException::new(
                                            "Invalid value given for argument `first`.".into(),
                                            0,
                                            ::ext_php_rs::zend::ce::type_error(),
                                        )
                                        .throw();
                                    return ::ext_php_rs::class::ConstructorResult::ArgError;
                                }
                            }
                        };
                        #[allow(non_snake_case)]
                        let mut __holder_second = ::ext_php_rs::internal::argument::holder::<
                            i64,
                            _,
                        >();
                        let second: i64 = if 1usize < __REQUIRED || __num_args > 1usize {
                            let __zval_1 = unsafe { ex.zend_call_arg(1usize) };
                            let Some(__zval_1) = __zval_1 else {
                                return ::ext_php_rs::class::ConstructorResult::ArgError;
                            };
                            if !::ext_php_rs::internal::argument::nullable::<i64, _>()
                                && __zval_1.is_null()
                            {
                                ::ext_php_rs::exception::PhpException::new(
                                        "Argument `$second` must not be null".into(),
                                        0,
                                        ::ext_php_rs::zend::ce::type_error(),
                                    )
                                    .throw();
                                return ::ext_php_rs::class::ConstructorResult::ArgError;
                            }
                            match ::ext_php_rs::internal::argument::extract::<
                                i64,
                                _,
                            >(__zval_1.dereference_mut(), &mut __holder_second) {
                                Ok(value) => value,
                                Err(error) => {
                                    ::ext_php_rs::internal::argument::argument_error(
                                            "second",
                                            &error,
                                        )
                                        .throw();
                                    return ::ext_php_rs::class::ConstructorResult::ArgError;
                                }
                            }
                        } else {
                            match ::std::option::Option::Some((2).into()) {
                                Some(value) => value,
                                None => {
                                    ::ext_php_rs::exception::PhpException::new(
                                            "Invalid value given for argument `second`.".into(),
                                            0,
                                            ::ext_php_rs::zend::ce::type_error(),
                                        )
                                        .throw();
                                    return ::ext_php_rs::class::ConstructorResult::ArgError;
                                }
                            }
                        };
                        MyClass::__construct(first, second).into()
                    }
                    inner
                },
                build_fn: {
                    fn inner(
                        func: ::ext_php_rs::builders::FunctionBuilder,
                    ) -> ::ext_php_rs::builders::FunctionBuilder {
                        func.docs(&[])
                            .arg(
                                ::ext_php_rs::internal::argument::arg::<i64, _>("first"),
                            )
                            .arg(
                                ::ext_php_rs::internal::argument::arg::<i64, _>("second")
                                    .default({
                                        let __default: i64 = (2).into();
                                        ::ext_php_rs::convert::StubLiteral::stub_literal(&__default)
                                    }),
                            )
                            .required_args(__REQUIRED)
                    }
                    inner
                },
                flags: ::std::option::Option::Some(
                    ::ext_php_rs::flags::MethodFlags::Public,
                ),
            }
        })
    }
    fn get_constants(
        self,
    ) -> &'static [(
        &'static str,
        &'static dyn ::ext_php_rs::convert::IntoZvalDyn,
        &'static [&'static str],
        ::ext_php_rs::flags::ConstantFlags,
    )] {
        &[]
    }
}
