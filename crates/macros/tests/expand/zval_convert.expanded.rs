#[macro_use]
extern crate ext_php_rs_derive;
pub struct ExampleClass<'a> {
    a: i32,
    b: String,
    c: &'a str,
}
impl<'a> ::ext_php_rs::convert::IntoZendObject for ExampleClass<'a> {
    fn into_zend_object(
        self,
    ) -> ::ext_php_rs::error::Result<
        ::ext_php_rs::boxed::ZBox<::ext_php_rs::types::ZendObject>,
    > {
        use ::ext_php_rs::convert::IntoZval;
        let mut obj = ::ext_php_rs::types::ZendObject::new_stdclass();
        obj.set_property("a", self.a)?;
        obj.set_property("b", self.b)?;
        obj.set_property("c", self.c)?;
        ::ext_php_rs::error::Result::Ok(obj)
    }
}
impl<'a> ::ext_php_rs::convert::IntoZval for ExampleClass<'a> {
    const TYPE: ::ext_php_rs::flags::DataType = ::ext_php_rs::flags::DataType::ANY_OBJECT;
    const NULLABLE: bool = false;
    fn set_zval(
        self,
        zv: &mut ::ext_php_rs::types::Zval,
        persistent: bool,
    ) -> ::ext_php_rs::error::Result<()> {
        use ::ext_php_rs::convert::{IntoZval, IntoZendObject};
        self.into_zend_object()?.set_zval(zv, persistent)
    }
}
impl<'a, '_zval> ::ext_php_rs::convert::FromZendObject<'_zval> for ExampleClass<'a>
where
    '_zval: 'a,
{
    fn from_zend_object(
        obj: &'_zval ::ext_php_rs::types::ZendObject,
    ) -> ::ext_php_rs::error::Result<Self> {
        ::ext_php_rs::error::Result::Ok(Self {
            a: obj.get_property("a")?,
            b: obj.get_property("b")?,
            c: obj.get_property("c")?,
        })
    }
}
impl<'a, '_zval> ::ext_php_rs::convert::FromZval<'_zval> for ExampleClass<'a>
where
    '_zval: 'a,
{
    const TYPE: ::ext_php_rs::flags::DataType = ::ext_php_rs::flags::DataType::ANY_OBJECT;
    fn from_zval(zv: &'_zval ::ext_php_rs::types::Zval) -> ::std::option::Option<Self> {
        use ::ext_php_rs::convert::FromZendObject;
        Self::from_zend_object(zv.object()?).ok()
    }
}
pub struct CompareVals<T: PartialEq<i32>> {
    a: T,
    b: T,
}
impl<T: PartialEq<i32>> ::ext_php_rs::convert::IntoZendObject for CompareVals<T>
where
    T: ::ext_php_rs::convert::IntoZval,
{
    fn into_zend_object(
        self,
    ) -> ::ext_php_rs::error::Result<
        ::ext_php_rs::boxed::ZBox<::ext_php_rs::types::ZendObject>,
    > {
        use ::ext_php_rs::convert::IntoZval;
        let mut obj = ::ext_php_rs::types::ZendObject::new_stdclass();
        obj.set_property("a", self.a)?;
        obj.set_property("b", self.b)?;
        ::ext_php_rs::error::Result::Ok(obj)
    }
}
impl<T: PartialEq<i32>> ::ext_php_rs::convert::IntoZval for CompareVals<T>
where
    T: ::ext_php_rs::convert::IntoZval,
{
    const TYPE: ::ext_php_rs::flags::DataType = ::ext_php_rs::flags::DataType::ANY_OBJECT;
    const NULLABLE: bool = false;
    fn set_zval(
        self,
        zv: &mut ::ext_php_rs::types::Zval,
        persistent: bool,
    ) -> ::ext_php_rs::error::Result<()> {
        use ::ext_php_rs::convert::{IntoZval, IntoZendObject};
        self.into_zend_object()?.set_zval(zv, persistent)
    }
}
impl<'_zval, T: PartialEq<i32>> ::ext_php_rs::convert::FromZendObject<'_zval>
for CompareVals<T>
where
    T: ::ext_php_rs::convert::FromZval<'_zval>,
{
    fn from_zend_object(
        obj: &'_zval ::ext_php_rs::types::ZendObject,
    ) -> ::ext_php_rs::error::Result<Self> {
        ::ext_php_rs::error::Result::Ok(Self {
            a: obj.get_property("a")?,
            b: obj.get_property("b")?,
        })
    }
}
impl<'_zval, T: PartialEq<i32>> ::ext_php_rs::convert::FromZval<'_zval>
for CompareVals<T>
where
    T: ::ext_php_rs::convert::FromZval<'_zval>,
{
    const TYPE: ::ext_php_rs::flags::DataType = ::ext_php_rs::flags::DataType::ANY_OBJECT;
    fn from_zval(zv: &'_zval ::ext_php_rs::types::Zval) -> ::std::option::Option<Self> {
        use ::ext_php_rs::convert::FromZendObject;
        Self::from_zend_object(zv.object()?).ok()
    }
}
pub enum UnionExample<'a> {
    Long(u64),
    ProperStr(&'a str),
    ParsedStr(String),
    None,
}
impl<'a> ::ext_php_rs::convert::IntoZval for UnionExample<'a> {
    const TYPE: ::ext_php_rs::flags::DataType = ::ext_php_rs::flags::DataType::Mixed;
    const NULLABLE: bool = false;
    fn set_zval(
        self,
        zv: &mut ::ext_php_rs::types::Zval,
        persistent: bool,
    ) -> ::ext_php_rs::error::Result<()> {
        use ::ext_php_rs::convert::IntoZval;
        match self {
            UnionExample::Long(val) => val.set_zval(zv, persistent),
            UnionExample::ProperStr(val) => val.set_zval(zv, persistent),
            UnionExample::ParsedStr(val) => val.set_zval(zv, persistent),
            _ => {
                zv.set_null();
                ::ext_php_rs::error::Result::Ok(())
            }
        }
    }
}
impl<'a, '_zval> ::ext_php_rs::convert::FromZval<'_zval> for UnionExample<'a>
where
    '_zval: 'a,
{
    const TYPE: ::ext_php_rs::flags::DataType = ::ext_php_rs::flags::DataType::Mixed;
    fn from_zval(
        zval: &'_zval ::ext_php_rs::types::Zval,
    ) -> ::std::option::Option<Self> {
        if let Some(value) = <u64>::from_zval(zval) {
            return ::std::option::Option::Some(Self::Long(value));
        }
        if let Some(value) = <&'a str>::from_zval(zval) {
            return ::std::option::Option::Some(Self::ProperStr(value));
        }
        if let Some(value) = <String>::from_zval(zval) {
            return ::std::option::Option::Some(Self::ParsedStr(value));
        }
        ::std::option::Option::Some(Self::None)
    }
}
fn main() {}
