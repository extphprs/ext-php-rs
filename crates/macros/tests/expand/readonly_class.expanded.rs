#[macro_use]
extern crate ext_php_rs_derive;
pub struct Point {
    x: i64,
}
impl ::ext_php_rs::class::RegisteredClass for Point {
    const CLASS_NAME: &'static str = "Point";
    const BUILDER_MODIFIER: ::std::option::Option<
        fn(::ext_php_rs::builders::ClassBuilder) -> ::ext_php_rs::builders::ClassBuilder,
    > = ::std::option::Option::None;
    const EXTENDS: ::std::option::Option<::ext_php_rs::class::ClassEntryInfo> = None;
    const IMPLEMENTS: &'static [::ext_php_rs::class::ClassEntryInfo] = &[];
    const FLAGS: ::ext_php_rs::flags::ClassFlags = ::ext_php_rs::internal::class::readonly_class();
    const DOC_COMMENTS: &'static [&'static str] = &[];
    #[inline]
    fn get_metadata() -> &'static ::ext_php_rs::class::ClassMetadata<Self> {
        fn __prop_get_0(
            this: &Point,
            __zv: &mut ::ext_php_rs::types::Zval,
        ) -> ::ext_php_rs::exception::PhpResult {
            use ::ext_php_rs::convert::IntoZval as _;
            this.x
                .clone()
                .set_zval(__zv, false)
                .map_err(|e| ::alloc::__export::must_use({
                    ::alloc::fmt::format(
                        format_args!("Failed to get property value: {0:?}", e),
                    )
                }))?;
            Ok(())
        }
        fn __prop_set_0(
            this: &mut Point,
            __zv: &::ext_php_rs::types::Zval,
        ) -> ::ext_php_rs::exception::PhpResult {
            use ::ext_php_rs::convert::FromZval as _;
            let val = <i64 as ::ext_php_rs::convert::FromZval>::from_zval(__zv)
                .ok_or_else(|| {
                    let ty = __zv.get_type();
                    ::alloc::__export::must_use({
                        ::alloc::fmt::format(
                            format_args!(
                                "Failed to set property: could not convert from {0:?}", ty,
                            ),
                        )
                    })
                })?;
            this.x = val;
            Ok(())
        }
        static FIELD_PROPS: [::ext_php_rs::internal::property::PropertyDescriptor<
            Point,
        >; 1usize] = [
            ::ext_php_rs::internal::property::PropertyDescriptor {
                name: "x",
                get: ::std::option::Option::Some(__prop_get_0),
                set: if ::ext_php_rs::internal::class::is_readonly_class(
                    <Point as ::ext_php_rs::class::RegisteredClass>::FLAGS,
                ) {
                    ::std::option::Option::None
                } else {
                    ::std::option::Option::Some(__prop_set_0)
                },
                flags: ::ext_php_rs::flags::PropertyFlags::Public,
                docs: &[],
                ty: <i64 as ::ext_php_rs::convert::IntoZval>::TYPE,
                nullable: <i64 as ::ext_php_rs::convert::IntoZval>::NULLABLE,
                readonly: ::ext_php_rs::internal::class::is_readonly_class(
                    <Point as ::ext_php_rs::class::RegisteredClass>::FLAGS,
                ),
            },
        ];
        static METADATA: ::ext_php_rs::class::ClassMetadata<Point> = ::ext_php_rs::class::ClassMetadata::new(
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
    #[inline]
    fn gc_trace(&self, roots: &mut ::ext_php_rs::gc::GcRoots) {
        use ::ext_php_rs::internal::class::ProbeGcTrace as _;
        unsafe {
            ::ext_php_rs::internal::class::GcTraceProbe::<i64>::default()
                .trace_field(&self.x, roots);
        }
    }
}
impl ::ext_php_rs::class::PhpClass for Point {}
impl ::ext_php_rs::convert::IntoZendObject for Point {
    #[inline]
    fn into_zend_object(
        self,
    ) -> ::ext_php_rs::error::Result<
        ::ext_php_rs::boxed::ZBox<::ext_php_rs::types::ZendObject>,
    > {
        Ok(::ext_php_rs::types::ZendClassObject::new(self).into())
    }
}
impl ::ext_php_rs::convert::IntoZval for Point {
    const TYPE: ::ext_php_rs::flags::DataType = ::ext_php_rs::flags::DataType::object(
        <Point as ::ext_php_rs::class::RegisteredClass>::CLASS_NAME,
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
impl Point {
    pub fn get_double(&self) -> i64 {
        self.x * 2
    }
}
impl ::ext_php_rs::internal::class::PhpClassImpl<Point>
for ::ext_php_rs::internal::class::PhpClassImplCollector<Point> {
    fn get_methods(
        self,
    ) -> ::std::vec::Vec<
        (
            ::ext_php_rs::builders::FunctionBuilder<'static>,
            ::ext_php_rs::flags::MethodFlags,
        ),
    > {
        ::alloc::vec::Vec::new()
    }
    fn get_method_props(
        self,
    ) -> &'static [::ext_php_rs::internal::property::PropertyDescriptor<Point>] {
        fn __method_get_0(
            this: &Point,
            __zv: &mut ::ext_php_rs::types::Zval,
        ) -> ::ext_php_rs::exception::PhpResult {
            use ::ext_php_rs::convert::IntoZval as _;
            let value = Point::get_double(this);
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
            Point,
        >; 1usize] = [
            ::ext_php_rs::internal::property::PropertyDescriptor {
                name: "double",
                get: ::std::option::Option::Some(__method_get_0),
                set: ::std::option::Option::None,
                flags: ::ext_php_rs::flags::PropertyFlags::Public,
                docs: &[],
                ty: <i64 as ::ext_php_rs::convert::IntoZval>::TYPE,
                nullable: <i64 as ::ext_php_rs::convert::IntoZval>::NULLABLE,
                readonly: true,
            },
        ];
        &METHOD_PROPS
    }
    fn get_constructor(
        self,
    ) -> ::std::option::Option<::ext_php_rs::class::ConstructorMeta<Point>> {
        ::std::option::Option::None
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
