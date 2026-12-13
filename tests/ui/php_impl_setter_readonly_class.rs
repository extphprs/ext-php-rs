use ext_php_rs::prelude::*;

#[php_class]
#[php(readonly)]
pub struct Person {
    age: i64,
}

#[php_impl]
impl Person {
    #[php(setter)]
    pub fn set_age(&mut self, age: i64) {
        self.age = age;
    }
}

fn main() {}
