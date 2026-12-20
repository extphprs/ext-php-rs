#[macro_use]
extern crate ext_php_rs_derive;

#[derive(ZvalConvert)]
pub struct ExampleClass<'a> {
    a: i32,
    b: String,
    c: &'a str,
}

#[derive(ZvalConvert)]
pub struct CompareVals<T: PartialEq<i32>> {
    a: T,
    b: T,
}

#[derive(ZvalConvert)]
pub enum UnionExample<'a> {
    Long(u64),
    ProperStr(&'a str),
    ParsedStr(String),
    None,
}

fn main() {}
