#[macro_use]
extern crate ext_php_rs_derive;

#[php_class]
#[php(readonly)]
pub struct Point {
    #[php(prop)]
    x: i64,
}

#[php_impl]
impl Point {
    #[php(getter)]
    pub fn get_double(&self) -> i64 {
        self.x * 2
    }
}
