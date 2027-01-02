//! Macros for the `php-ext` crate.
mod class;
mod constant;
mod enum_;
mod extern_;
mod fastcall;
mod function;
mod helpers;
mod impl_;
mod impl_interface;
mod interface;
mod module;
mod parsing;
mod syn_ext;
mod zval;

use darling::FromMeta;
use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use syn::{
    DeriveInput, ItemConst, ItemEnum, ItemFn, ItemForeignMod, ItemImpl, ItemStruct, ItemTrait,
};

extern crate proc_macro;

// BEGIN DOCS FROM classes.md
/// # `#[php_class]` Attribute
///
/// Structs can be exported to PHP as classes with the `#[php_class]` attribute
/// macro. This attribute derives the `RegisteredClass` trait on your struct, as
/// well as registering the class to be registered with the `#[php_module]`
/// macro.
///
/// ## Options
///
/// There are additional macros that modify the class. These macros **must** be
/// placed underneath the `#[php_class]` attribute.
///
/// - `name` - Changes the name of the class when exported to PHP. The Rust
///   struct name is kept the same. If no name is given, the name of the struct
///   is used. Useful for namespacing classes.
/// - `change_case` - Changes the case of the class name when exported to PHP.
/// - `readonly` - Marks the class as readonly (PHP 8.2+). All properties in a
///   readonly class are implicitly readonly.
/// - `flags` - Sets class flags using `ClassFlags`, e.g. `#[php(flags =
///   ClassFlags::Final)]` for a final class.
/// - `no_constructor` - A class without a constructor declares none, rather
///   than one that throws: `new` creates an object initialized with
///   `Default::default()`. The struct must implement `Default`. See
///   [Constructors](./impl.md#constructors).
/// - `#[php(extends(...))]` - Sets the parent class of the class. Can only be
///   used once. Two forms are supported:
///   - Simple type form: `#[php(extends(MyBaseClass))]` - For Rust-defined
///     classes that implement `RegisteredClass`.
///   - Explicit form: `#[php(extends(ce = ce_fn, stub = "ParentClass"))]` - For
///     built-in PHP classes. `ce_fn` must be a function with the signature
///     `fn() -> &'static ClassEntry`.
/// - `#[php(implements(...))]` - Implements the given interface on the class.
///   Can be used multiple times. Two forms are supported:
///   - Simple type form: `#[php(implements(MyInterface))]` — For Rust-defined
///     interfaces that implement `RegisteredClass`.
///   - Explicit form: `#[php(implements(ce = ce_fn, stub = "InterfaceName"))]`
///     — For built-in PHP interfaces. `ce_fn` must be a valid function with the
///     signature `fn() -> &'static ClassEntry`.
/// - Generated stubs write each parent class and interface name as a fully
///   qualified name, with a leading `\`. A leading `\` in `stub = "..."` is
///   optional.
///
/// You may also use the `#[php(prop)]` attribute on a struct field to use the
/// field as a PHP property. By default, the property is public and its name is
/// the field name converted to camelCase: the field `first_name` gives the
/// property `firstName`. Property types must implement `IntoZval` and
/// `FromZval`.
///
/// You can customize properties with these options:
///
/// - `name` - Allows you to rename the property, e.g. `#[php(prop, name =
///   "new_name")]`
/// - `change_case` - Allows you to rename the property using rename rules, e.g.
///   `#[php(prop, change_case = "PascalCase")]`
/// - `static` - Makes the property static (shared across all instances), e.g.
///   `#[php(prop, static)]`
/// - `flags` - Sets property visibility flags, e.g. `#[php(prop, flags =
///   ext_php_rs::flags::PropertyFlags::Private)]`
///
/// ### How PHP code uses a Rust property
///
/// The value of a `#[php(prop)]` field is in the Rust struct. PHP reads the
/// value with the getter and writes the value with the setter.
///
/// These operations use the getter and the setter:
///
/// - `$obj->prop += 1`, `$obj->prop .= 'x'`, `$obj->prop++` and `$obj->prop ??=
///   1`.
/// - `==` and `foreach`, which use the current Rust values. Thus `==` calls
///   each getter of the two objects.
///
/// These operations change only a copy, and the Rust value does not change:
///
/// - `$obj->prop[] = 1`, `$obj->prop['key'] = 1` and `$r = &$obj->prop`. PHP
///   gives the notice "Indirect modification of overloaded property", as for
///   `__get`.
/// - `foreach ($obj as &$value)`.
///
/// These operations throw an `Error`:
///
/// - `$obj->prop = &$value`.
/// - `unset($obj->prop)`, because the Rust value cannot be removed.
///
/// If a PHP subclass declares the property again with hooks, PHP uses the Rust
/// getter and setter, not the hooks.
///
/// ### Properties of a Parent Class
///
/// A Rust property can have the name of a property that the class inherits. The
/// Rust property then replaces the inherited property, and the methods of the
/// parent class read the Rust value.
///
/// ```rust,ignore
/// #[php_class]
/// #[php(extends(ce = ce::exception, stub = "\\Exception"))]
/// pub struct MessageException {
///     #[php(prop)]
///     message: String,
/// }
///
/// #[php_function]
/// pub fn make_message_exception() -> MessageException {
///     MessageException { message: "from Rust".into() }
/// }
/// ```
///
/// ```php
/// var_dump(make_message_exception()->getMessage()); // string(9) "from Rust"
/// ```
///
/// The module does not start, and PHP reports `Error::InheritedProperty`, in
/// these cases:
///
/// - The inherited property has a type, or is private, final or abstract.
/// - Only one of the two properties is static.
/// - The Rust property is less visible than the inherited property.
///
/// ### Typed properties
///
/// A property PHP stores itself, rather than in the Rust struct, can be
/// declared with a type, as `protected int $count = 0;` declares one in PHP.
/// Add it with `ClassBuilder::typed_property` from the class's `modifier`
/// function: the engine enforces the type on every write (coercing in weak
/// mode), reflection reports it, and without a default the property starts
/// uninitialized. PHP subclasses read and write it like any declared property.
///
/// ```rust,ignore
/// use ext_php_rs::builders::{ClassBuilder, ClassProperty};
/// use ext_php_rs::flags::{DataType, PropertyFlags};
/// use ext_php_rs::prelude::*;
/// use ext_php_rs::types::Zval;
///
/// #[php_class]
/// #[php(modifier = counter_properties)]
/// pub struct Counter;
///
/// fn counter_properties(builder: ClassBuilder) -> ClassBuilder {
///     builder.typed_property(ClassProperty {
///         name: "count".into(),
///         flags: PropertyFlags::Protected,
///         default: Some(Box::new(|| {
///             let mut zero = Zval::new();
///             zero.set_long(0);
///             Ok(zero)
///         })),
///         docs: &[],
///         ty: Some(DataType::Long),
///         nullable: false,
///         readonly: false,
///         default_stub: Some("0".into()),
///     })
/// }
/// ```
///
/// A property type is `bool`, `int`, `float`, `string`, `array`, `object`,
/// `mixed` or a class, nullable or not; `iterable`, `resource`, `callable` and
/// the other `DataType`s are refused. A default must be a value of the type (an
/// `int` default of a `float` property becomes a float). Readonly typed
/// properties, and typed properties of a readonly class, are not supported yet.
/// Registration fails with `Error::InvalidPropertyType` otherwise.
///
/// `ClassBuilder::property` declares a property without a type; its `ty` only
/// shapes the generated stubs.
///
/// ## Access to the Rust Value
///
/// The object keeps its Rust value in a borrow cell. Each method borrows the
/// value until the method returns:
///
/// - A `&self` method borrows the value as shared. Other `&self` methods and
///   property reads can use the value at the same time.
/// - A `&mut self` method borrows the value as exclusive. No other method and
///   no other property access can use the value at the same time.
///
/// A method can call PHP code, for example a callback. That PHP code can call a
/// method on the same object. If the second call conflicts with the borrow, PHP
/// throws an `Error`:
///
/// | Conflict | `Error` message |
/// | --- | --- |
/// | A `&self` method or a property read while a `&mut self` method runs | `Cannot use object of class Foo while one of its methods modifies it` |
/// | A `&mut self` method or a property write while a different method runs | `Cannot modify object of class Foo while it is in use` |
/// | The object has no Rust value, for example a subclass that does not call `parent::__construct()` | `Object of class Foo is not initialized` |
///
/// ### Class Arguments
///
/// A parameter of a `#[php_class]` type borrows the Rust value of the object:
///
/// - `&Foo` gives shared access to the value.
/// - `&mut Foo` gives exclusive access to the value.
/// - `Option<&Foo>` and `Option<&mut Foo>` also accept `null`.
///
/// The borrow starts before the function body and stops when the function
/// returns. The rules of [Access to the Rust Value](#access-to-the-rust-value) apply during
/// the call. If two parameters, or the object of the method and a parameter,
/// get the same object and the borrows conflict, PHP throws an `Error`.
///
/// The borrow guards `ClassRef<Foo>` and `ClassRefMut<Foo>` are also parameter
/// types. A variadic parameter must use them, for example `&[ClassRef<Foo>]`.
/// The value parameter of a property setter accepts the same types.
///
/// Only a `#[php_class]` type can be a class parameter. The PHP objects of a
/// `#[php_enum]` type hold no Rust value, so a `&Suit` parameter does not
/// compile. Take the enum by value, for example `suit: Suit`.
///
/// A PHP fatal error during the call stops the function without the release of
/// the borrow. The object stays borrowed until the end of the request.
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// #[php_class]
/// pub struct Counter {
///     count: i64,
/// }
///
/// #[php_function]
/// pub fn add_to(target: &mut Counter, source: &Counter) -> i64 {
///     target.count += source.count;
///     target.count
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.class::<Counter>().function(wrap_function!(add_to))
/// }
/// # fn main() {}
/// ```
///
/// ### Class Objects in a `Zval`
///
/// `Zval::extract::<ClassRef<Foo>>()` gives `None` if the value is not a `Foo`.
/// It also gives `None` if a method of the object borrows the Rust value. To
/// know the cause, use `Zval::try_extract`:
///
/// - `Error::ZvalConversion` tells that the value is not a `Foo`.
/// - `Error::Borrow` tells that the borrow conflicts with a method of the
///   object.
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::{error::Error, prelude::*, types::Zval};
///
/// #[php_class]
/// pub struct Counter {
///     count: i64,
/// }
///
/// #[php_function]
/// pub fn count_of(value: &Zval) -> PhpResult<Option<i64>> {
///     match value.try_extract::<ClassRef<Counter>>() {
///         Ok(counter) => Ok(Some(counter.count)),
///         Err(Error::ZvalConversion(_)) => Ok(None),
///         Err(err) => Err(err.into()),
///     }
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.class::<Counter>().function(wrap_function!(count_of))
/// }
/// # fn main() {}
/// ```
///
/// ### Call PHP Code from a Method
///
/// A `&mut self` method keeps the exclusive borrow until it returns. If a PHP
/// callback of the method calls a method on the same object, the callback gets
/// an `Error`. To let the callback use the object, use `self_:
/// &ZendClassObject<Self>` in place of `&mut self`. Then borrow the value only
/// when it is necessary:
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::{
///     prelude::*,
///     types::{ZendClassObject, Zval},
/// };
///
/// #[php_class]
/// pub struct EventEmitter {
///     listeners: Vec<Zval>,
/// }
///
/// #[php_impl]
/// impl EventEmitter {
///     pub fn __construct() -> Self {
///         Self {
///             listeners: Vec::new(),
///         }
///     }
///
///     pub fn on(&mut self, listener: &Zval) {
///         self.listeners.push(listener.shallow_clone());
///     }
///
///     pub fn emit(self_: &ZendClassObject<Self>) -> PhpResult<()> {
///         let listeners: Vec<Zval> = self_
///             .try_borrow()?
///             .listeners
///             .iter()
///             .map(Zval::shallow_clone)
///             .collect();
///         for listener in &listeners {
///             listener.try_call(vec![])?;
///         }
///         Ok(())
///     }
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.class::<EventEmitter>()
/// }
/// # fn main() {}
/// ```
///
/// The guard of `try_borrow()` stops at the end of the `let` statement. Thus a
/// listener can call `$emitter->on()` during `emit()`.
///
/// ## PHP Values in Rust Fields
///
/// A field can keep a PHP value, for example a callback. Two objects that refer
/// to each other make a cycle. The PHP cycle collector finds and frees each
/// cycle that no other value refers to. The collector must know the values that
/// each object keeps.
///
/// `#[php_class]` gives the collector the value of each field that has one of
/// these types:
///
/// - `Zval`.
/// - `ZBox<ZendObject>` and `ZBox<ZendClassObject<T>>`.
/// - `ZendCallable` when it owns its value.
/// - `Option`, `Box`, `Vec` and arrays of these types, and the values of a
///   `HashMap` or a `BTreeMap` of these types.
///
/// You do not write code for these fields. In this example, the collector frees
/// the emitter and the closure after `unset($emitter)`:
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::{prelude::*, types::Zval};
///
/// #[php_class]
/// pub struct EventEmitter {
///     listeners: Vec<Zval>,
/// }
///
/// #[php_impl]
/// impl EventEmitter {
///     pub fn __construct() -> Self {
///         Self {
///             listeners: Vec::new(),
///         }
///     }
///
///     pub fn on(&mut self, listener: &Zval) {
///         self.listeners.push(listener.shallow_clone());
///     }
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.class::<EventEmitter>()
/// }
/// # fn main() {}
/// ```
///
/// ```php
/// $emitter = new EventEmitter();
/// $emitter->on(fn() => $emitter);
/// unset($emitter);
/// gc_collect_cycles();
/// ```
///
/// While a `&mut self` method runs, the collector does not read the Rust fields
/// of the object. The collector then counts the values of these fields as used
/// from outside the cycle. A later collection frees the cycle.
///
/// The collector does not see the values in other types, for example
/// `ZBox<ZendHashTable>`, `Rc`, `Arc`, `RefCell` and Rust closures. A cycle
/// through these fields stays in memory until the end of the request. To let
/// the collector see a PHP array, keep the array in a `Zval`.
///
/// For a field of your own type, implement the unsafe trait `GcTrace` for the
/// type. The implementation must give only the PHP values that the type owns,
/// and each value one time. If it gives a value two times, the collector can
/// free a value that is in use. Do not give the values in a `RefCell`, a `Cell`
/// or a `Mutex`. A shared borrow does not stop a change of these values.
///
/// ```rust,no_run,ignore
/// # extern crate ext_php_rs;
/// use ext_php_rs::{
///     gc::{GcRoots, GcTrace},
///     types::Zval,
/// };
///
/// pub struct Listener {
///     name: String,
///     callback: Zval,
/// }
///
/// unsafe impl GcTrace for Listener {
///     unsafe fn gc_trace(&self, roots: &mut GcRoots) {
///         // SAFETY: `callback` is the only PHP value of `Listener`.
///         unsafe { self.callback.gc_trace(roots) };
///     }
/// }
/// # fn main() {}
/// ```
///
/// ## Restrictions
///
/// ### No lifetime parameters
///
/// Rust lifetimes are used by the Rust compiler to reason about a program's
/// memory safety. They are a compile-time only concept;
/// there is no way to access Rust lifetimes at runtime from a dynamic language
/// like PHP.
///
/// As soon as Rust data is exposed to PHP,
/// there is no guarantee which the Rust compiler can make on how long the data
/// will live. PHP is a reference-counted language and those references can be
/// held for an arbitrarily long time, which is untraceable by the Rust
/// compiler. The only possible way to express this correctly is to require that
/// any `#[php_class]` does not borrow data for any lifetime shorter than the
/// `'static` lifetime, i.e. the `#[php_class]` cannot have any lifetime
/// parameters.
///
/// When you need to share ownership of data between PHP and Rust,
/// instead of using borrowed references with lifetimes, consider using
/// reference-counted smart pointers such as [Arc](https://doc.rust-lang.org/std/sync/struct.Arc.html).
///
/// ### No generic parameters
///
/// A Rust struct `Foo<T>` with a generic parameter `T` generates new compiled
/// implementations each time it is used with a different concrete type for `T`.
/// These new implementations are generated by the compiler at each usage site.
/// This is incompatible with wrapping `Foo` in PHP,
/// where there needs to be a single compiled implementation of `Foo` which is
/// integrated with the PHP interpreter.
///
/// ## Example
///
/// This example creates a PHP class `Human`, adding a PHP property `address`.
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// #[php_class]
/// pub struct Human {
///     name: String,
///     age: i32,
///     #[php(prop)]
///     address: String,
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.class::<Human>()
/// }
/// # fn main() {}
/// ```
///
/// Create a custom exception `RedisException`, which extends `Exception`, and
/// put it in the `Redis\Exception` namespace:
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::{
///     prelude::*,
///     exception::PhpException,
///     zend::ce
/// };
///
/// #[php_class]
/// #[php(name = "Redis\\Exception\\RedisException")]
/// #[php(extends(ce = ce::exception, stub = "\\Exception"))]
/// #[derive(Default)]
/// pub struct RedisException;
///
/// // Throw our newly created exception
/// #[php_function]
/// pub fn throw_exception() -> PhpResult<i32> {
///     Err(PhpException::from_class::<RedisException>("Not good!".into()))
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module
///         .class::<RedisException>()
///         .function(wrap_function!(throw_exception))
/// }
/// # fn main() {}
/// ```
///
/// ### Extending a Rust-defined Class
///
/// When extending another Rust-defined class, you can use the simpler type
/// syntax:
///
/// ```rust,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// #[php_class]
/// #[derive(Default)]
/// pub struct Animal;
///
/// #[php_impl]
/// impl Animal {
///     pub fn speak(&self) -> &'static str {
///         "..."
///     }
/// }
///
/// #[php_class]
/// #[php(extends(Animal))]
/// #[derive(Default)]
/// pub struct Dog;
///
/// #[php_impl]
/// impl Dog {
///     pub fn speak(&self) -> &'static str {
///         "Woof!"
///     }
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module
///         .class::<Animal>()
///         .class::<Dog>()
/// }
/// # fn main() {}
/// ```
///
/// #### Sharing Methods Between Parent and Child Classes
///
/// When both parent and child are Rust-defined classes, methods defined only in
/// the parent won't automatically work when called on a child instance. This is
/// because each Rust type has its own object handlers.
///
/// The recommended workaround is to use a Rust trait for shared behavior:
///
/// ```rust,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// /// Trait for shared behavior
/// trait AnimalBehavior {
///     fn speak(&self) -> &'static str {
///         "..."
///     }
/// }
///
/// #[php_class]
/// #[derive(Default)]
/// pub struct Animal;
///
/// impl AnimalBehavior for Animal {}
///
/// #[php_impl]
/// impl Animal {
///     pub fn speak(&self) -> &'static str {
///         AnimalBehavior::speak(self)
///     }
/// }
///
/// #[php_class]
/// #[php(extends(Animal))]
/// #[derive(Default)]
/// pub struct Dog;
///
/// impl AnimalBehavior for Dog {
///     fn speak(&self) -> &'static str {
///         "Woof!"
///     }
/// }
///
/// #[php_impl]
/// impl Dog {
///     // Re-export the method so it works on Dog instances
///     pub fn speak(&self) -> &'static str {
///         AnimalBehavior::speak(self)
///     }
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module
///         .class::<Animal>()
///         .class::<Dog>()
/// }
/// # fn main() {}
/// ```
///
/// This pattern ensures that:
/// - `$animal->speak()` returns `"..."`
/// - `$dog->speak()` returns `"Woof!"`
/// - `$dog instanceof Animal` is `true`
///
/// ## Implementing an Interface
///
/// To implement an interface, use `#[php(implements(...))]`. For built-in PHP
/// interfaces, use the explicit form with `ce` and `stub`. For Rust-defined
/// interfaces, you can use the simple type form. The following example implements [`ArrayAccess`](https://www.php.net/manual/en/class.arrayaccess.php):
///
/// ````rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::{
///     prelude::*,
///     exception::PhpResult,
///     types::Zval,
///     zend::ce,
/// };
///
/// #[php_class]
/// #[php(implements(ce = ce::arrayaccess, stub = "\\ArrayAccess"))]
/// #[derive(Default)]
/// pub struct EvenNumbersArray;
///
/// /// Returns `true` if the array offset is an even number.
/// /// Usage:
/// /// ```php
/// /// $arr = new EvenNumbersArray();
/// /// var_dump($arr[0]); // true
/// /// var_dump($arr[1]); // false
/// /// var_dump($arr[2]); // true
/// /// var_dump($arr[3]); // false
/// /// var_dump($arr[4]); // true
/// /// var_dump($arr[5] = true); // Fatal error:  Uncaught Exception: Setting values is not supported
/// /// ```
/// #[php_impl]
/// impl EvenNumbersArray {
///     pub fn __construct() -> EvenNumbersArray {
///         EvenNumbersArray {}
///     }
///     // We need to use `Zval` because ArrayAccess needs $offset to be a `mixed`
///     pub fn offset_exists(&self, offset: &'_ Zval) -> bool {
///         offset.is_long()
///     }
///     pub fn offset_get(&self, offset: &'_ Zval) -> PhpResult<bool> {
///         let integer_offset = offset.long().ok_or("Expected integer offset")?;
///         Ok(integer_offset % 2 == 0)
///     }
///     pub fn offset_set(&mut self, _offset: &'_ Zval, _value: &'_ Zval) -> PhpResult {
///         Err("Setting values is not supported".into())
///     }
///     pub fn offset_unset(&mut self, _offset: &'_ Zval) -> PhpResult {
///         Err("Setting values is not supported".into())
///     }
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.class::<EvenNumbersArray>()
/// }
/// # fn main() {}
/// ````
///
/// ## Static Properties
///
/// Static properties are shared across all instances of a class. Use
/// `#[php(prop, static)]` to declare a static property. Unlike instance
/// properties, static properties are managed entirely by PHP and do not use
/// Rust property handlers.
///
/// You can specify a default value using the `default` attribute:
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
/// use ext_php_rs::class::RegisteredClass;
///
/// #[php_class]
/// pub struct Counter {
///     #[php(prop)]
///     pub instance_value: i32,
///     #[php(prop, static, default = 0)]
///     pub count: i32,
///     #[php(prop, static, flags = ext_php_rs::flags::PropertyFlags::Private)]
///     pub internal_state: String,
/// }
///
/// #[php_impl]
/// impl Counter {
///     pub fn __construct(value: i32) -> Self {
///         Self {
///             instance_value: value,
///             count: 0,
///             internal_state: String::new(),
///         }
///     }
///
///     /// Increment the static counter from Rust
///     pub fn increment() {
///         let ce = Self::get_metadata().ce();
///         let current: i64 = ce.get_static_property("count").unwrap_or(0);
///         ce.set_static_property("count", current + 1).unwrap();
///     }
///
///     /// Get the current count
///     pub fn get_count() -> i64 {
///         let ce = Self::get_metadata().ce();
///         ce.get_static_property("count").unwrap_or(0)
///     }
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.class::<Counter>()
/// }
/// # fn main() {}
/// ```
///
/// From PHP, you can access static properties directly on the class:
///
/// ```php
/// // No need to initialize - count already has default value of 0
/// Counter::increment();
/// Counter::increment();
/// echo Counter::$count; // 2
/// echo Counter::getCount(); // 2
/// ```
///
/// ## Abstract Classes
///
/// Abstract classes cannot be instantiated directly and may contain abstract
/// methods that must be implemented by subclasses. Use `#[php(flags =
/// ClassFlags::Abstract)]` to declare an abstract class:
///
/// ```rust,ignore
/// use ext_php_rs::prelude::*;
/// use ext_php_rs::flags::ClassFlags;
///
/// #[php_class]
/// #[php(flags = ClassFlags::Abstract)]
/// pub struct AbstractAnimal;
///
/// #[php_impl]
/// impl AbstractAnimal {
///     // Protected constructor for subclasses
///     #[php(vis = "protected")]
///     pub fn __construct() -> Self {
///         Self
///     }
///
///     // Abstract method - must be implemented by subclasses.
///     // Body is never called; use unimplemented!() as a placeholder.
///     #[php(abstract)]
///     pub fn speak(&self) -> String {
///         unimplemented!()
///     }
///
///     // Concrete method - inherited by subclasses
///     pub fn breathe(&self) {
///         println!("Breathing...");
///     }
/// }
/// ```
///
/// From PHP, you can extend this abstract class:
///
/// ```php
/// class Dog extends AbstractAnimal {
///     public function __construct() {
///         parent::__construct();
///     }
///
///     public function speak(): string {
///         return "Woof!";
///     }
/// }
///
/// $dog = new Dog();
/// echo $dog->speak(); // "Woof!"
/// $dog->breathe();    // "Breathing..."
///
/// // This would cause an error:
/// // $animal = new AbstractAnimal(); // Cannot instantiate abstract class
/// ```
///
/// See the [impl documentation](./impl.md#abstract-methods) for more details on
/// abstract methods.
///
/// ## Final Classes
///
/// Final classes cannot be extended. Use `#[php(flags = ClassFlags::Final)]` to
/// declare a final class:
///
/// ```rust,ignore
/// use ext_php_rs::prelude::*;
/// use ext_php_rs::flags::ClassFlags;
///
/// #[php_class]
/// #[php(flags = ClassFlags::Final)]
/// pub struct FinalClass;
/// ```
///
/// ## Readonly Classes (PHP 8.2+)
///
/// PHP 8.2 introduced [readonly classes](https://www.php.net/manual/en/language.oop5.basic.php#language.oop5.basic.class.readonly),
/// where all properties are implicitly readonly. You can create a readonly
/// class using the `#[php(readonly)]` attribute:
///
/// ```rust,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// #[php_class]
/// #[php(readonly)]
/// pub struct ImmutablePoint {
///     #[php(prop)]
///     x: f64,
///     y: f64,
/// }
///
/// #[php_impl]
/// impl ImmutablePoint {
///     pub fn __construct(x: f64, y: f64) -> Self {
///         Self { x, y }
///     }
///
///     pub fn get_x(&self) -> f64 {
///         self.x
///     }
///
///     pub fn get_y(&self) -> f64 {
///         self.y
///     }
///
///     pub fn distance_from_origin(&self) -> f64 {
///         (self.x * self.x + self.y * self.y).sqrt()
///     }
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.class::<ImmutablePoint>()
/// }
/// # fn main() {}
/// ```
///
/// From PHP:
///
/// ```php
/// $point = new ImmutablePoint(3.0, 4.0);
/// echo $point->getX(); // 3.0
/// echo $point->getY(); // 4.0
/// echo $point->distanceFromOrigin(); // 5.0
///
/// // On PHP 8.2+, you can verify the class is readonly:
/// $reflection = new ReflectionClass(ImmutablePoint::class);
/// var_dump($reflection->isReadOnly()); // true
/// ```
///
/// PHP cannot change a `#[php(prop)]` field of a readonly class. A readonly
/// class also does not accept dynamic properties:
///
/// ```php
/// $point = new ImmutablePoint(3.0, 4.0);
/// var_dump($point->x); // float(3)
/// $point->x = 5.0;     // Exception: No setter available for this property.
/// $point->z = 1.0;     // Error: Cannot create dynamic property ImmutablePoint::$z
/// ```
///
/// These rules also apply to `#[php(flags = ClassFlags::ReadonlyClass)]`. A
/// readonly class can have a `#[php(getter)]` method, but a `#[php(setter)]`
/// method is a compile error.
///
/// The `readonly` attribute is compatible with other class attributes:
///
/// ```rust,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
/// use ext_php_rs::flags::ClassFlags;
///
/// // Readonly + Final class
/// #[php_class]
/// #[php(readonly)]
/// #[php(flags = ClassFlags::Final)]
/// pub struct FinalImmutableData {
///     value: String,
/// }
/// # fn main() {}
/// ```
///
/// **Note:** The `readonly` attribute requires PHP 8.2 or later. Using it when
/// compiling against an earlier PHP version will result in a compile error.
///
/// ### Conditional Compilation for Multi-Version Support
///
/// If your extension needs to support both PHP 8.1 and PHP 8.2+, you can use
/// conditional compilation to only enable readonly on supported versions.
///
/// First, add `ext-php-rs-build` as a build dependency in your `Cargo.toml`:
///
/// ```toml
/// [build-dependencies]
/// ext-php-rs-build = "0.1"
/// anyhow = "1"
/// ```
///
/// Then create a `build.rs` that detects the PHP version and emits cfg flags:
///
/// ```rust,ignore
/// use ext_php_rs_build::{
///     find_php, PHPInfo, ApiVersion, emit_php_cfg_flags, emit_check_cfg,
///     emit_rerun_if_changed, emit_rerun_if_env_changed,
/// };
///
/// fn main() -> anyhow::Result<()> {
///     emit_rerun_if_env_changed();
///     let php = find_php()?;
///     emit_rerun_if_changed([&php]);
///     let info = PHPInfo::get(&php)?;
///     let version: ApiVersion = info.zend_version()?.try_into()?;
///
///     emit_check_cfg();
///     emit_php_cfg_flags(version);
///     Ok(())
/// }
/// ```
///
/// Now you can use `#[cfg(php82)]` to conditionally apply the readonly
/// attribute:
///
/// ```rust,ignore
/// #[php_class]
/// #[cfg_attr(php82, php(readonly))]
/// pub struct MaybeReadonlyClass {
///     value: String,
/// }
/// ```
///
/// The `ext-php-rs-build` crate provides several useful utilities:
///
/// - `find_php()` - Locates the PHP executable (respects the `PHP` env var)
/// - `PHPInfo::get()` - Runs `php -i` and parses the output
/// - `PHPBuild::from_headers()` - Reads the PHP API version, ZTS and debug mode
///   from the PHP headers, without running PHP
/// - `ApiVersion` - Enum for the PHP versions (Php80, Php81, Php82, etc.). It
///   is `#[non_exhaustive]`, so a `match` on it must have a `_` arm.
/// - `emit_php_cfg_flags()` - Emits `cargo:rustc-cfg=phpXX` for all supported
///   versions
/// - `emit_check_cfg()` - Emits check-cfg to avoid unknown cfg warnings
/// - `emit_rerun_if_env_changed()` - Reruns the build script when `PHP` or
///   `PATH` changes
/// - `emit_rerun_if_changed()` - Reruns the build script when a given path
///   changes, such as a PHP binary replaced at the same path
///
/// This is **optional** - if your extension only targets PHP 8.2+, you can use
/// `#[php(readonly)]` directly without any build script setup.
///
/// ## Cloning
///
/// PHP's native `clone` operator is supported for `#[php_class]` structs that
/// implement `Clone`. A derive or a hand-written `impl Clone` both work, and
/// the spelling of the derive path does not matter. The cloned PHP object
/// contains a copy of the Rust data:
///
/// ```rust,ignore
/// use ext_php_rs::prelude::*;
///
/// #[php_class]
/// #[derive(Clone)]
/// pub struct Style {
///     #[php(prop)]
///     pub font_size: f64,
///     #[php(prop)]
///     pub color: String,
/// }
///
/// #[php_impl]
/// impl Style {
///     pub fn __construct(font_size: f64, color: String) -> Self {
///         Self { font_size, color }
///     }
/// }
/// ```
///
/// ```php
/// $style = new Style(12.0, 'red');
/// $copy = clone $style;
///
/// $copy->fontSize = 16.0;
/// echo $style->fontSize;  // 12.0 — original is unchanged
/// ```
///
/// The clone of a PHP subclass has the class of the subclass. PHP copies the
/// properties of the subclass and calls its `__clone` method.
///
/// A class whose struct does not implement `Clone` has no clone handler, like
/// the uncloneable classes of PHP. `clone` throws an `Error` that names the
/// class of the object, and `ReflectionClass::isCloneable()` returns `false`:
///
/// ```php
/// // If MyClass does not implement Clone:
/// $obj = new MyClass();
/// $copy = clone $obj; // Error: Trying to clone an uncloneable object of class MyClass
/// ```
///
/// A `clone` of an object that one of its methods modifies at that time throws
/// an `Error`. A `clone` of an object that has no Rust value, for example a PHP
/// subclass that did not call the parent constructor, also throws an `Error`.
/// When a clone fails, PHP does not call `__destruct` on the failed copy.
///
/// A `__clone` method does not make a class cloneable. If the struct does not
/// implement `Clone`, `clone` throws, but `ReflectionClass::isCloneable()`
/// returns `true` because PHP sees the `__clone` method.
///
/// ## Implementing Iterator
///
/// To make a Rust class usable with PHP's `foreach` loop, implement the
/// [`Iterator`](https://www.php.net/manual/en/class.iterator.php) interface.
/// This requires implementing five methods: `current()`, `key()`, `next()`,
/// `rewind()`, and `valid()`.
///
/// The following example creates a `RangeIterator` that iterates over a range
/// of integers:
///
/// ````rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::{prelude::*, zend::ce};
///
/// #[php_class]
/// #[php(implements(ce = ce::iterator, stub = "\\Iterator"))]
/// pub struct RangeIterator {
///     start: i64,
///     end: i64,
///     current: i64,
///     index: i64,
/// }
///
/// #[php_impl]
/// impl RangeIterator {
///     /// Create a new range iterator from start to end (inclusive).
///     pub fn __construct(start: i64, end: i64) -> Self {
///         Self {
///             start,
///             end,
///             current: start,
///             index: 0,
///         }
///     }
///
///     /// Return the current element.
///     pub fn current(&self) -> i64 {
///         self.current
///     }
///
///     /// Return the key of the current element.
///     pub fn key(&self) -> i64 {
///         self.index
///     }
///
///     /// Move forward to next element.
///     pub fn next(&mut self) {
///         self.current += 1;
///         self.index += 1;
///     }
///
///     /// Rewind the Iterator to the first element.
///     pub fn rewind(&mut self) {
///         self.current = self.start;
///         self.index = 0;
///     }
///
///     /// Checks if current position is valid.
///     pub fn valid(&self) -> bool {
///         self.current <= self.end
///     }
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.class::<RangeIterator>()
/// }
/// # fn main() {}
/// ````
///
/// Using the iterator in PHP:
///
/// ```php
/// <?php
///
/// $range = new RangeIterator(1, 5);
///
/// // Use with foreach
/// foreach ($range as $key => $value) {
///     echo "$key => $value\n";
/// }
/// // Output:
/// // 0 => 1
/// // 1 => 2
/// // 2 => 3
/// // 3 => 4
/// // 4 => 5
///
/// // Works with iterator functions
/// $arr = iterator_to_array(new RangeIterator(10, 12));
/// // [0 => 10, 1 => 11, 2 => 12]
///
/// $count = iterator_count(new RangeIterator(1, 100));
/// // 100
/// ```
///
/// ### Iterator with Mixed Types
///
/// You can return different types for keys and values. The following example
/// uses string keys:
///
/// ````rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::{prelude::*, zend::ce};
///
/// #[php_class]
/// #[php(implements(ce = ce::iterator, stub = "\\Iterator"))]
/// pub struct MapIterator {
///     keys: Vec<String>,
///     values: Vec<String>,
///     index: usize,
/// }
///
/// #[php_impl]
/// impl MapIterator {
///     pub fn __construct() -> Self {
///         Self {
///             keys: vec!["first".into(), "second".into(), "third".into()],
///             values: vec!["one".into(), "two".into(), "three".into()],
///             index: 0,
///         }
///     }
///
///     pub fn current(&self) -> Option<String> {
///         self.values.get(self.index).cloned()
///     }
///
///     pub fn key(&self) -> Option<String> {
///         self.keys.get(self.index).cloned()
///     }
///
///     pub fn next(&mut self) {
///         self.index += 1;
///     }
///
///     pub fn rewind(&mut self) {
///         self.index = 0;
///     }
///
///     pub fn valid(&self) -> bool {
///         self.index < self.keys.len()
///     }
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.class::<MapIterator>()
/// }
/// # fn main() {}
/// ````
///
/// ```php
/// <?php
///
/// $map = new MapIterator();
/// foreach ($map as $key => $value) {
///     echo "$key => $value\n";
/// }
/// // Output:
/// // first => one
/// // second => two
/// // third => three
/// ```
// END DOCS FROM classes.md
#[proc_macro_attribute]
pub fn php_class(args: TokenStream, input: TokenStream) -> TokenStream {
    php_class_internal(args.into(), input.into()).into()
}

#[allow(clippy::needless_pass_by_value)]
fn php_class_internal(args: TokenStream2, input: TokenStream2) -> TokenStream2 {
    let input = parse_macro_input2!(input as ItemStruct);
    if let Err(e) = reject_args(&args, "php_class", PHP_ATTR_HINT) {
        return e.to_compile_error();
    }

    class::parser(input).unwrap_or_else(|e| e.to_compile_error())
}

// BEGIN DOCS FROM enum.md
/// # `#[php_enum]` Attribute
///
/// Enums can be exported to PHP as enums with the `#[php_enum]` attribute
/// macro. This attribute derives the `RegisteredClass` and `PhpEnum` traits on
/// your enum. To register the enum use the `enumeration::<EnumName>()` method
/// on the `ModuleBuilder` in the `#[php_module]` macro.
///
/// ## Options
///
/// The `#[php_enum]` attribute can be configured with the following options:
/// - `#[php(name = "EnumName")]` or `#[php(change_case = "snake_case")]`: Sets
///   the name of the enum in PHP. The default is the `PascalCase` name of the
///   enum.
/// - `#[php(allow_native_discriminants)]`: Allows the use of native Rust
///   discriminants (e.g., `Hearts = 1`).
/// - `#[php(change_cases_case = "snake_case")]`: Sets the rename rule for every
///   case that has no `name` or `change_case` of its own. The old name of this
///   option, `rename_cases`, is a compile error.
///
/// PHP enums are always public. `#[php(vis = "...")]` on an enum is a compile
/// error, and so is any argument passed to the macro itself, such as
/// `#[php_enum(name = "Suit")]`.
///
/// The cases of the enum can be configured with the following options:
/// - `#[php(name = "CaseName")]` or `#[php(change_case = "snake_case")]`: Sets
///   the name of the enum case in PHP. The default is the `PascalCase` name of
///   the case.
/// - `#[php(value = "value")]` or `#[php(value = 123)]`: Sets the discriminant
///   value for the enum case. This can be a string or an integer. If not set,
///   the case will be exported as a simple enum case without a discriminant.
///
/// ### Example
///
/// This example creates a PHP enum `Suit`.
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// #[php_enum]
/// pub enum Suit {
///     Hearts,
///     Diamonds,
///     Clubs,
///     Spades,
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.enumeration::<Suit>()
/// }
/// # fn main() {}
/// ```
///
/// ## Backed Enums
/// Enums can also be backed by either `i64` or `&'static str`. Those values can
/// be set using the `#[php(value = "value")]` or `#[php(value = 123)]`
/// attributes on the enum variants.
///
/// All variants must have a value of the same type, either all `i64` or all
/// `&'static str`.
///
/// A backed enum converts to and from its value. The macro implements
/// `From<Enum>` for the value type, and `TryFrom<i64>` or `TryFrom<&str>` for
/// the enum. `TryFrom` returns `Error::InvalidEnumCase` when no case has the
/// value.
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// #[php_enum]
/// pub enum Suit {
///     #[php(value = "hearts")]
///     Hearts,
///     #[php(value = "diamonds")]
///     Diamonds,
///     #[php(value = "clubs")]
///     Clubs,
///     #[php(value = "spades")]
///     Spades,
/// }
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.enumeration::<Suit>()
/// }
/// # fn main() {}
/// ```
///
/// ### 'Native' Discriminators
/// Native rust discriminants are currently not supported and will not be
/// exported to PHP.
///
/// To avoid confusion a compiler error will be raised if you try to use a
/// native discriminant. You can ignore this error by adding the
/// `#[php(allow_native_discriminants)]` attribute to your enum.
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// #[php_enum]
/// #[php(allow_native_discriminants)]
/// pub enum Suit {
///     Hearts = 1,
///     Diamonds = 2,
///     Clubs = 3,
///     Spades = 4,
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.enumeration::<Suit>()
/// }
/// # fn main() {}
/// ```
///
///
/// TODO: Add backed enums example
// END DOCS FROM enum.md
#[proc_macro_attribute]
pub fn php_enum(args: TokenStream, input: TokenStream) -> TokenStream {
    php_enum_internal(args.into(), input.into()).into()
}

#[allow(clippy::needless_pass_by_value)]
fn php_enum_internal(args: TokenStream2, input: TokenStream2) -> TokenStream2 {
    let input = parse_macro_input2!(input as ItemEnum);
    if let Err(e) = reject_args(&args, "php_enum", PHP_ATTR_HINT) {
        return e.to_compile_error();
    }

    enum_::parser(input).unwrap_or_else(|e| e.to_compile_error())
}

// BEGIN DOCS FROM interface.md
/// # `#[php_interface]` Attribute
///
/// You can export a `Trait` block to PHP. This exports all methods as well as
/// constants to PHP on the interface. Trait method SHOULD NOT contain default
/// implementations, as these are not supported in PHP interfaces.
///
/// ## Options
///
/// By default all constants are renamed to `UPPER_CASE` and all methods are
/// renamed to `camelCase`. This can be changed by passing the
/// `change_method_case` and `change_constant_case` as `#[php]` attributes on
/// the `impl` block. The options are:
///
/// - `#[php(change_method_case = "snake_case")]` - Renames the method to snake
///   case.
/// - `#[php(change_constant_case = "snake_case")]` - Renames the constant to
///   snake case.
///
/// See the [`name` and `change_case`](./php.md#name-and-change_case) section for a list of all
/// available cases.
///
/// The macro itself takes no arguments: `#[php_interface(name = "Foo")]` is a
/// compile error. Put the options in `#[php(...)]` on the trait.
///
/// ## Methods
///
/// A trait method accepts the `name`, `change_case`, `defaults`, `optional`,
/// `sensitive` and `vis` options. Interfaces cannot declare property accessors
/// or constructors, so `getter`, `setter` and `constructor` are compile errors
/// here. See [`php_impl`](./impl.md#) for how each accepted option behaves.
///
/// ## Constants
///
/// A trait constant accepts the `name` and `change_case` options. Interface
/// constants are always public, so `vis` is a compile error here. See
/// [`php_impl`](./impl.md#constants) for the value types.
///
/// ## Example
///
/// Define an example trait with methods and constant:
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::{prelude::*, types::ZendClassObject};
///
///
/// #[php_interface]
/// #[php(name = "Rust\\TestInterface")]
/// trait Test {
///     const TEST: &'static str = "TEST";
///
///     fn co();
///
///     #[php(defaults(value = 0))]
///     fn set_value(&mut self, value: i32);
/// }
///
/// #[php_module]
/// pub fn module(module: ModuleBuilder) -> ModuleBuilder {
///     module
///         .interface::<PhpInterfaceTest>()
/// }
///
/// # fn main() {}
/// ```
///
/// Using our newly created interface in PHP:
///
/// ```php
/// <?php
///
/// assert(interface_exists("Rust\TestInterface"));
///
/// class B implements Rust\TestInterface {
///
///     public static function co() {}
///
///     public function setValue(?int $value = 0) {
///
///     }
/// }
///
/// ```
///
/// ## Interface Inheritance
///
/// PHP interfaces can extend other interfaces. You can achieve this in two
/// ways:
///
/// ### Using `#[php(extends(...))]`
///
/// Use the `extends` attribute to extend a built-in PHP interface or another
/// Rust-defined interface. Generated stubs write each parent interface name as
/// a fully qualified name, with a leading `\`. A leading `\` in `stub = "..."`
/// is optional.
///
/// For built-in PHP interfaces, use the explicit form:
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
/// use ext_php_rs::zend::ce;
///
/// #[php_interface]
/// #[php(extends(ce = ce::throwable, stub = "\\Throwable"))]
/// #[php(name = "MyException")]
/// trait MyExceptionInterface {
///     fn get_error_code(&self) -> i32;
/// }
///
/// # fn main() {}
/// ```
///
/// For Rust-defined interfaces, you can use the simpler type syntax:
///
/// ```rust,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// #[php_interface]
/// trait BaseInterface {
///     fn base_method(&self) -> i32;
/// }
///
/// #[php_interface]
/// #[php(extends(BaseInterface))]
/// trait ExtendedInterface {
///     fn extended_method(&self) -> String;
/// }
///
/// # fn main() {}
/// ```
///
/// ### Using Rust Trait Bounds
///
/// You can also use Rust's trait bound syntax. When a trait marked with
/// `#[php_interface]` has supertraits, the PHP interface will automatically
/// extend those parent interfaces:
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// #[php_interface]
/// #[php(name = "Rust\\ParentInterface")]
/// trait ParentInterface {
///     fn parent_method(&self) -> String;
/// }
///
/// // ChildInterface extends ParentInterface in PHP
/// #[php_interface]
/// #[php(name = "Rust\\ChildInterface")]
/// trait ChildInterface: ParentInterface {
///     fn child_method(&self) -> String;
/// }
///
/// #[php_module]
/// pub fn module(module: ModuleBuilder) -> ModuleBuilder {
///     module
///         .interface::<PhpInterfaceParentInterface>()
///         .interface::<PhpInterfaceChildInterface>()
/// }
///
/// # fn main() {}
/// ```
///
/// In PHP:
///
/// ```php
/// <?php
///
/// // ChildInterface extends ParentInterface
/// assert(is_a('Rust\ChildInterface', 'Rust\ParentInterface', true));
/// ```
///
/// # `#[php_impl_interface]` Attribute
///
/// The `#[php_impl_interface]` attribute allows a Rust class to implement a
/// custom PHP interface defined with `#[php_interface]`. This creates a
/// relationship where PHP's `instanceof` and `is_a()` recognize the
/// implementation.
///
/// **Key feature**: The macro automatically registers the trait methods as PHP
/// methods on the class. You don't need to duplicate them in a separate
/// `#[php_impl]` block.
///
/// ## Example
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// // Define a custom interface
/// #[php_interface]
/// #[php(name = "Rust\\Greetable")]
/// trait Greetable {
///     fn greet(&self) -> String;
/// }
///
/// // Define a class
/// #[php_class]
/// #[php(name = "Rust\\Greeter")]
/// pub struct Greeter {
///     name: String,
/// }
///
/// #[php_impl]
/// impl Greeter {
///     pub fn __construct(name: String) -> Self {
///         Self { name }
///     }
///
///     // Note: No need to add greet() here - it's automatically
///     // registered by #[php_impl_interface] below
/// }
///
/// // Implement the interface for the class
/// // This automatically registers greet() as a PHP method
/// #[php_impl_interface]
/// impl Greetable for Greeter {
///     fn greet(&self) -> String {
///         format!("Hello, {}!", self.name)
///     }
/// }
///
/// #[php_module]
/// pub fn module(module: ModuleBuilder) -> ModuleBuilder {
///     module
///         .interface::<PhpInterfaceGreetable>()
///         .class::<Greeter>()
/// }
///
/// # fn main() {}
/// ```
///
/// Using in PHP:
///
/// ```php
/// <?php
///
/// $greeter = new Rust\Greeter("World");
///
/// // instanceof works
/// assert($greeter instanceof Rust\Greetable);
///
/// // is_a() works
/// assert(is_a($greeter, 'Rust\Greetable'));
///
/// // The greet() method is available (registered by #[php_impl_interface])
/// echo $greeter->greet(); // Output: Hello, World!
///
/// // Can be used as type hint
/// function greet(Rust\Greetable $obj): void {
///     echo $obj->greet();
/// }
///
/// greet($greeter);
/// ```
///
/// ## When to Use
///
/// - Use `#[php_impl_interface]` for custom interfaces you define with
///   `#[php_interface]`
/// - Use `#[php(implements(ce = ...))]` on `#[php_class]` for built-in PHP
///   interfaces like `Iterator`, `ArrayAccess`, `Countable`, etc.
///
/// See the [Classes documentation](./classes.md#implementing-an-interface) for examples
/// of implementing built-in interfaces.
///
/// ## Cross-Crate Support
///
/// The `#[php_impl_interface]` macro supports cross-crate interface discovery
/// via the [`inventory`](https://crates.io/crates/inventory) crate. This means you can define
/// an interface in one crate and implement it in another crate, and the
/// implementation will be automatically discovered at link time.
///
/// ### Example: Defining an Interface in a Library Crate
///
/// First, create a library crate that defines the interface:
///
/// ```toml
/// # my-interfaces/Cargo.toml
/// [package]
/// name = "my-interfaces"
/// version = "0.1.0"
///
/// [dependencies]
/// ext-php-rs = "0.15"
/// ```
///
/// ```rust,no_run,ignore,ignore
/// // my-interfaces/src/lib.rs
/// use ext_php_rs::prelude::*;
///
/// /// A serializable interface that can convert objects to JSON.
/// #[php_interface]
/// #[php(name = "MyInterfaces\\Serializable")]
/// pub trait Serializable {
///     fn to_json(&self) -> String;
/// }
///
/// // Re-export the generated PHP interface struct for consumers
/// pub use PhpInterfaceSerializable;
/// ```
///
/// ### Example: Implementing the Interface in Another Crate
///
/// Now create your extension crate that implements the interface:
///
/// ```toml
/// # my-extension/Cargo.toml
/// [package]
/// name = "my-extension"
/// version = "0.1.0"
///
/// [lib]
/// crate-type = ["cdylib"]
///
/// [dependencies]
/// ext-php-rs = "0.15"
/// my-interfaces = { path = "../my-interfaces" }
/// ```
///
/// ```rust,no_run,ignore,ignore
/// // my-extension/src/lib.rs
/// use ext_php_rs::prelude::*;
/// use my_interfaces::Serializable;
///
/// #[php_class]
/// #[php(name = "MyExtension\\User")]
/// pub struct User {
///     name: String,
///     email: String,
/// }
///
/// #[php_impl]
/// impl User {
///     pub fn __construct(name: String, email: String) -> Self {
///         Self { name, email }
///     }
///
///     // Note: No need to add to_json() here - it's automatically
///     // registered by #[php_impl_interface] below
/// }
///
/// // Register the interface implementation
/// // This automatically registers to_json() as a PHP method
/// #[php_impl_interface]
/// impl Serializable for User {
///     fn to_json(&self) -> String {
///         format!(r#"{{"name":"{}","email":"{}"}}"#, self.name, self.email)
///     }
/// }
///
/// #[php_module]
/// pub fn module(module: ModuleBuilder) -> ModuleBuilder {
///     module
///         // Register the interface from the library crate
///         .interface::<my_interfaces::PhpInterfaceSerializable>()
///         .class::<User>()
/// }
/// ```
///
/// ### Using in PHP
///
/// ```php
/// <?php
///
/// use MyExtension\User;
/// use MyInterfaces\Serializable;
///
/// $user = new User("John", "john@example.com");
///
/// // instanceof works across crates
/// assert($user instanceof Serializable);
///
/// // Type hints work
/// function serialize_object(Serializable $obj): string {
///     return $obj->toJson();
/// }
///
/// echo serialize_object($user);
/// // Output: {"name":"John","email":"john@example.com"}
/// ```
///
/// ### Important Notes
///
/// 1. **Automatic method registration**: The `#[php_impl_interface]` macro
///    automatically registers all trait methods as PHP methods on the class.
///    You don't need to duplicate them in a `#[php_impl]` block.
///
/// 2. **Interface registration**: The interface must be registered in the
///    `#[php_module]` function using `.interface::<PhpInterfaceName>()`.
///
/// 3. **Link-time discovery**: The `inventory` crate uses link-time
///    registration for interface discovery, so all implementations are
///    automatically discovered when the final binary is linked.
///
/// 4. **Method names**: Each method gets the PHP name that `#[php_interface]`
///    declared for it. The trait's `change_method_case` and the `name` or
///    `change_case` of a trait method apply to the class too.
///    `#[php_impl_interface]` takes no arguments.
///
/// 5. **Sensitive parameters**: `#[php(sensitive(...))]` on a trait method also
///    applies to the class method, so exception traces from the class hide the
///    same arguments. The macro marks the argument at the same position, thus
///    the parameter names in the `impl` can be different. A PHP class that
///    implements the interface does not get the attribute, because PHP does not
///    copy parameter attributes from an interface. Declare
///    `#[\SensitiveParameter]` on its method.
// END DOCS FROM interface.md
#[proc_macro_attribute]
pub fn php_interface(args: TokenStream, input: TokenStream) -> TokenStream {
    php_interface_internal(args.into(), input.into()).into()
}

#[allow(clippy::needless_pass_by_value)]
fn php_interface_internal(args: TokenStream2, input: TokenStream2) -> TokenStream2 {
    let input = parse_macro_input2!(input as ItemTrait);
    if let Err(e) = reject_args(&args, "php_interface", PHP_ATTR_HINT) {
        return e.to_compile_error();
    }

    interface::parser(input).unwrap_or_else(|e| e.to_compile_error())
}

// BEGIN DOCS FROM function.md
/// # `#[php_function]` Attribute
///
/// Used to annotate functions which should be exported to PHP. Note that this
/// should not be used on class methods - see the `#[php_impl]` macro for that.
///
/// See the [list of types](../types/index.md) that are valid as parameter and
/// return types. If the caller passes a value that the parameter type does not
/// accept, the call throws a `TypeError`.
///
/// A function accepts the `name`, `change_case`, `defaults`, `optional` and
/// `sensitive` options. PHP functions have no visibility, so `#[php(vis =
/// "...")]` is a compile error on a function.
///
/// ## Optional parameters
///
/// An `Option<T>` parameter accepts `null` and can be omitted. The macro reads
/// this from the type through `FromZvalMut::NULLABLE`, so a type alias such as
/// `type MaybeAge = Option<i64>` or the qualified path
/// `std::option::Option<i64>` behaves like `Option<i64>`. The trailing run of
/// parameters that are nullable or have a default value is optional.
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// #[php_function]
/// pub fn greet(name: String, age: Option<i32>) -> String {
///     let mut greeting = format!("Hello, {}!", name);
///
///     if let Some(age) = age {
///         greeting += &format!(" You are {} years old.", age);
///     }
///
///     greeting
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.function(wrap_function!(greet))
/// }
/// # fn main() {}
/// ```
///
/// Default parameter values can also be set for optional parameters. This is
/// done through the `#[php(defaults)]` attribute option. When an optional
/// parameter has a default, it does not need to be a variant of `Option`. The
/// default expression is converted into the parameter type with `Into`, and the
/// type must implement `StubLiteral`, which every scalar, string, `Option`,
/// `Vec` and `HashMap` does. The module renders the value once at load time
/// into the stub file and into `ReflectionParameter::getDefaultValue()`. Each
/// key in `defaults` must name a parameter of the function. If a key names no
/// parameter, the build fails:
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// #[php_function]
/// #[php(defaults(offset = 0))]
/// pub fn rusty_strpos(haystack: &str, needle: &str, offset: i64) -> Option<usize> {
///     let haystack: String = haystack.chars().skip(offset as usize).collect();
///     haystack.find(needle)
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.function(wrap_function!(rusty_strpos))
/// }
/// # fn main() {}
/// ```
///
/// Note that if there is a non-optional argument after an argument that is a
/// variant of `Option<T>`, the `Option<T>` argument will be deemed a nullable
/// argument rather than an optional argument.
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// /// `age` will be deemed required and nullable rather than optional.
/// #[php_function]
/// pub fn greet(name: String, age: Option<i32>, description: String) -> String {
///     let mut greeting = format!("Hello, {}!", name);
///
///     if let Some(age) = age {
///         greeting += &format!(" You are {} years old.", age);
///     }
///
///     greeting += &format!(" {}.", description);
///     greeting
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.function(wrap_function!(greet))
/// }
/// # fn main() {}
/// ```
///
/// You can also specify the optional arguments if you want to have nullable
/// arguments before optional arguments. This is done through the `optional`
/// attribute option, which names the first optional parameter. PHP callers can
/// omit that parameter and every parameter after it. Each of these parameters
/// must be an `Option<T>`, have a default, or be the variadic `&[T]` tail.
/// Otherwise the build fails with an error on the type of that parameter. If
/// `optional` names no parameter, the build also fails:
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// /// `age` will be deemed required and nullable rather than optional,
/// /// while description will be optional.
/// #[php_function]
/// #[php(optional = "description")]
/// pub fn greet(name: String, age: Option<i32>, description: Option<String>) -> String {
///     let mut greeting = format!("Hello, {}!", name);
///
///     if let Some(age) = age {
///         greeting += &format!(" You are {} years old.", age);
///     }
///
///     if let Some(description) = description {
///         greeting += &format!(" {}.", description);
///     }
///
///     greeting
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.function(wrap_function!(greet))
/// }
/// # fn main() {}
/// ```
///
/// ## Sensitive parameters
///
/// `#[php(sensitive(...))]` names parameters that PHP declares
/// [`#[\SensitiveParameter]`](https://www.php.net/manual/en/class.sensitiveparameter.php),
/// as it does for `password_hash()`'s password. When an exception is thrown,
/// its trace holds a `SensitiveParameterValue` in place of the value, so a
/// password or connection string does not reach logs or error trackers. Each
/// name must be a parameter of the function. It has no effect before PHP 8.2,
/// which introduced the attribute.
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// #[php_function]
/// #[php(sensitive(password))]
/// pub fn login(user: String, password: String) -> PhpResult<bool> {
///     let _ = password;
///     Err(PhpException::from_message(format!("Unknown user {user}")))
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.function(wrap_function!(login))
/// }
/// # fn main() {}
/// ```
///
/// ## Variadic Functions
///
/// A slice parameter `&[T]` in last position is variadic, the equivalent of the
/// PHP `...$args` syntax. `T` is any argument type: `&[&Zval]` receives the raw
/// values, `&[i64]` receives converted integers. If one of the values cannot be
/// converted into `T`, the call throws a `TypeError`. If one of the values is a
/// class object whose Rust value is borrowed or not initialized, the call
/// throws an `Error`, see [Class Arguments](./classes.md#class-arguments). A variadic parameter that is
/// not the last parameter is a compile error. The slice must be spelled in the
/// signature; a type alias that hides the slice is not detected.
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::{prelude::*, types::Zval};
///
/// /// This can be called from PHP as `add(1, 2, 3, 4, 5)`
/// #[php_function]
/// pub fn add(number: u32, numbers:&[&Zval]) -> u32 {
///     // numbers is a slice of 4 Zvals all of type long
///     number
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.function(wrap_function!(add))
/// }
/// # fn main() {}
/// ```
///
/// ## Performance
///
/// The `#[php_function]` macro generates a zero-allocation fast path that reads
/// arguments directly from the PHP call frame, matching how native C extensions
/// parse parameters. This applies automatically — no configuration needed.
///
/// The same fast path is used for class methods defined with `#[php_impl]`,
/// including instance methods (`&self`, `&mut self`), static methods and
/// constructors.
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// # use ext_php_rs::prelude::*;
/// // Fast path: standalone functions
/// #[php_function]
/// pub fn fast(name: String, age: Option<i32>) -> String { name }
///
/// // Fast path: parameters with defaults
/// #[php_function]
/// #[php(defaults(offset = 0))]
/// pub fn also_fast(haystack: &str, offset: i64) -> i64 { offset }
/// # fn main() {}
/// ```
///
/// ```rust,ignore
/// #[php_impl]
/// impl MyClass {
///     // Fast path: constructors
///     pub fn __construct(n: i32) -> Self { /* ... */ }
///
///     // Fast path: static methods
///     pub fn create(n: i32) -> Self { /* ... */ }
///
///     // Fast path: instance methods
///     pub fn get_value(&self, offset: i32) -> i32 { /* ... */ }
/// }
/// ```
///
/// The only case that falls back to the runtime argument parser is when using
/// variadic arguments (`&[T]`, the Rust equivalent of PHP's `...$args`):
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// # use ext_php_rs::{prelude::*, types::Zval};
/// // Slower path: variadic arguments require runtime parsing
/// #[php_function]
/// pub fn add(first: u32, rest: &[&Zval]) -> u32 { first }
/// # fn main() {}
/// ```
///
/// ## Returning `Result<T, E>`
///
/// You can also return a `Result` from the function. The error variant will be
/// translated into an exception and thrown. See the section on
/// [exceptions](../exceptions.md) for more details.
// END DOCS FROM function.md
#[proc_macro_attribute]
pub fn php_function(args: TokenStream, input: TokenStream) -> TokenStream {
    php_function_internal(args.into(), input.into()).into()
}

#[allow(clippy::needless_pass_by_value)]
fn php_function_internal(args: TokenStream2, input: TokenStream2) -> TokenStream2 {
    let input = parse_macro_input2!(input as ItemFn);
    if let Err(e) = reject_args(&args, "php_function", PHP_ATTR_HINT) {
        return e.to_compile_error();
    }

    function::parser(input).unwrap_or_else(|e| e.to_compile_error())
}

// BEGIN DOCS FROM constant.md
/// # `#[php_const]` Attribute
///
/// Exports a Rust constant as a global PHP constant. The constant can be any
/// type that implements `IntoConst`.
///
/// The `wrap_constant!()` macro can be used to simplify the registration of
/// constants. It sets the name and doc comments for the constant.
///
/// You can rename the const with options:
///
/// - `name` - Allows you to rename the property, e.g. `#[php(name =
///   "new_name")]`
/// - `change_case` - Allows you to rename the property using rename rules, e.g.
///   `#[php(change_case = "PascalCase")]`
///
/// A global constant has no visibility. `#[php(vis = "...")]` on a
/// `#[php_const]` is a compile error. Use `vis` on constants inside a
/// `#[php_impl]` block.
///
/// ## Examples
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// #[php_const]
/// const TEST_CONSTANT: i32 = 100;
///
/// #[php_const]
/// #[php(name = "I_AM_RENAMED")]
/// const TEST_CONSTANT_THE_SECOND: i32 = 42;
///
/// #[php_const]
/// const ANOTHER_STRING_CONST: &'static str = "Hello world!";
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module
///         .constant(wrap_constant!(TEST_CONSTANT))
///         .constant(wrap_constant!(TEST_CONSTANT_THE_SECOND))
///         .constant(("MANUAL_CONSTANT", ANOTHER_STRING_CONST, &[]))
/// }
/// # fn main() {}
/// ```
///
/// ## PHP usage
///
/// ```php
/// <?php
///
/// var_dump(TEST_CONSTANT); // int(100)
/// var_dump(I_AM_RENAMED); // int(42)
/// var_dump(MANUAL_CONSTANT); // string(12) "Hello world!"
/// ```
// END DOCS FROM constant.md
#[proc_macro_attribute]
pub fn php_const(args: TokenStream, input: TokenStream) -> TokenStream {
    php_const_internal(args.into(), input.into()).into()
}

#[allow(clippy::needless_pass_by_value)]
fn php_const_internal(args: TokenStream2, input: TokenStream2) -> TokenStream2 {
    let input = parse_macro_input2!(input as ItemConst);
    if let Err(e) = reject_args(&args, "php_const", PHP_ATTR_HINT) {
        return e.to_compile_error();
    }

    constant::parser(input).unwrap_or_else(|e| e.to_compile_error())
}

// BEGIN DOCS FROM module.md
/// # `#[php_module]` Attribute
///
/// The module macro is used to annotate the `get_module` function, which is
/// used by the PHP interpreter to retrieve information about your extension,
/// including the name, version, functions and extra initialization functions.
/// Regardless if you use this macro, your extension requires a `extern "C" fn
/// get_module()` so that PHP can get this information.
///
/// The function is renamed to `get_module` if you have used another name. The
/// macro also exports a crate-prefixed `<crate_name>_get_module` alias, used
/// when [statically linking the extension into php-src](../advanced/static_linking.md).
/// Building with `EXT_PHP_RS_STATIC_EXT=1` removes the unmangled `get_module`
/// export (the function itself stays callable from Rust) so a statically linked
/// extension cannot collide with another extension exporting `get_module`.
/// Dynamic builds (`extension=` / `dl()`) must not set the variable.
///
/// The function is passed an instance of `ModuleBuilder` which allows you to
/// register the following (if required):
///
/// - Functions, classes, and constants
/// - Extension and request startup and shutdown functions.
///   - Read more about the PHP extension lifecycle [here](https://www.phpinternalsbook.com/php7/extensions_design/php_lifecycle.html).
/// - PHP extension information function
///   - Used by the `phpinfo()` function to get information about your
///     extension.
///
/// Classes and constants are not registered with PHP in the `get_module`
/// function. These are registered inside the extension startup function.
///
/// ## Startup failures
///
/// If a constant, an interface, a class or an enum cannot be registered, the
/// generated startup function logs the cause as an `E_CORE_WARNING` and returns
/// `FAILURE`. PHP then reports `Unable to start <extension> module`. At engine
/// startup PHP exits. From `dl()` the request fails. A panic during
/// registration gets the same treatment. The process does not abort in either
/// case.
///
/// `get_module` cannot report a failure, because PHP reads the returned entry
/// without a check. If the `ModuleBuilder` cannot become a module entry, for
/// example because a function name, an argument name or the module name
/// contains a NUL byte, the macro returns a placeholder entry with the name of
/// the crate. The startup function of that entry logs the build error and fails
/// as described above.
///
/// The `startup` function that you name in `#[php(startup = ...)]` is your own
/// `extern "C"` function. A panic inside it is not caught.
///
/// You can also give a startup function to `ModuleBuilder::startup_function`.
/// The generated startup function calls it after the `#[php(startup = ...)]`
/// function. The two functions run before the macro registers the constants,
/// interfaces, classes and enums.
///
/// ## Usage
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::{
///     prelude::*,
///     zend::ModuleEntry,
///     info_table_start,
///     info_table_row,
///     info_table_end
/// };
///
/// #[php_const]
/// pub const MY_CUSTOM_CONST: &'static str = "Hello, world!";
///
/// #[php_class]
/// pub struct Test {
///     a: i32,
///     b: i32
/// }
/// #[php_function]
/// pub fn hello_world() -> &'static str {
///     "Hello, world!"
/// }
///
/// /// Used by the `phpinfo()` function and when you run `php -i`.
/// /// This will probably be simplified with another macro eventually!
/// pub extern "C" fn php_module_info(_module: *mut ModuleEntry) {
///     info_table_start!();
///     info_table_row!("my extension", "enabled");
///     info_table_end!();
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module
///         .constant(wrap_constant!(MY_CUSTOM_CONST))
///         .class::<Test>()
///         .function(wrap_function!(hello_world))
///         .info_function(php_module_info)
/// }
/// # fn main() {}
/// ```
// END DOCS FROM module.md
#[proc_macro_attribute]
pub fn php_module(args: TokenStream, input: TokenStream) -> TokenStream {
    php_module_internal(args.into(), input.into()).into()
}

#[allow(clippy::needless_pass_by_value)]
fn php_module_internal(args: TokenStream2, input: TokenStream2) -> TokenStream2 {
    let input = parse_macro_input2!(input as ItemFn);
    if let Err(e) = reject_args(&args, "php_module", PHP_ATTR_HINT) {
        return e.to_compile_error();
    }

    module::parser(input).unwrap_or_else(|e| e.to_compile_error())
}

// BEGIN DOCS FROM impl.md
/// # `#[php_impl]` Attribute
///
/// You can export an entire `impl` block to PHP. This exports all methods as
/// well as constants to PHP on the class that it is implemented on. This
/// requires the `#[php_class]` macro to already be used on the underlying
/// struct. Trait implementations cannot be exported to PHP. Only one `impl`
/// block can be exported per class.
///
/// If you do not want a function exported to PHP, you should place it in a
/// separate `impl` block.
///
/// If you want to use async Rust, use `#[php_async_impl]`, instead: see [here &raquo;](./async_impl.md) for more info.
///
/// ## Options
///
/// By default all constants are renamed to `UPPER_CASE` and all methods are
/// renamed to camelCase. This can be changed by passing the
/// `change_method_case` and `change_constant_case` as `#[php]` attributes on
/// the `impl` block. The options are:
///
/// - `#[php(change_method_case = "snake_case")]` - Renames the method to snake
///   case.
/// - `#[php(change_constant_case = "snake_case")]` - Renames the constant to
///   snake case.
///
/// See the [`name` and `change_case`](./php.md#name-and-change_case) section for a list of all
/// available cases.
///
/// ## Methods
///
/// Methods basically follow the same rules as functions, so read about the
/// [`php_function`] macro first. The primary difference between functions and
/// methods is they are bounded by their class object.
///
/// Instance methods, static methods and constructors benefit from the same
/// zero-allocation fast path as standalone functions. See the [Performance](./function.md#performance)
/// section for details.
///
/// Class methods can take a `&self` or `&mut self` parameter. They cannot take
/// a consuming `self` parameter. Static methods can omit this `self` parameter.
///
/// To access the Zend object, use `self_: &ZendClassObject<Self>` in place of
/// the self parameter. The parameter must have the name `self_`. Borrow the
/// Rust value with `self_.try_borrow()` or `self_.try_borrow_mut()`. You can
/// also return `self_` to return `$this`. A `&mut ZendClassObject<Self>`
/// parameter does not compile. Refer to [Access to the Rust Value](./classes.md#access-to-the-rust-value)
/// for the borrow rules.
///
/// The rest of the options are passed as separate attributes:
///
/// - `#[php(defaults(i = 5, b = "\"hello\""))]` - Sets the default value for
///   parameter(s). Each key must name a parameter.
/// - `#[php(optional = i)]` - Sets the first optional parameter. Note that this
///   also sets the remaining parameters as optional, so each of them must be an
///   `Option<T>` or have a default. Otherwise the build fails.
/// - `#[php(sensitive(password))]` - Declares the named parameter(s)
///   `#[\SensitiveParameter]`, so exception traces hide their values. See
///   [sensitive parameters](./function.md#sensitive-parameters).
/// - `#[php(vis = "public")]`, `#[php(vis = "protected")]` and `#[php(vis =
///   "private")]` - Sets the visibility of the method.
/// - `#[php(name = "method_name")]` - Renames the PHP method to a different
///   identifier, without renaming the Rust method name.
/// - `#[php(final)]` - Makes the method final (cannot be overridden in
///   subclasses).
/// - `#[php(abstract)]` - Makes the method abstract (must be implemented by
///   subclasses). Can only be used in abstract classes.
///
/// The `#[php(defaults)]` and `#[php(optional)]` attributes operate the same as
/// the equivalent function attribute parameters. A `self_` parameter is the PHP
/// object, not a PHP parameter, so `defaults` and `optional` cannot name it. A
/// `getter` or `setter` method accepts neither option.
///
/// ### Static Methods
///
/// Methods that do not take a `&self` or `&mut self` parameter are
/// automatically exported as static methods. These can be called on the class
/// itself without creating an instance.
///
/// ```rust,ignore
/// #[php_impl]
/// impl MyClass {
///     // Static method - no self parameter
///     pub fn create_default() -> Self {
///         Self { /* ... */ }
///     }
///
///     // Instance method - takes &self
///     pub fn get_value(&self) -> i32 {
///         self.value
///     }
/// }
/// ```
///
/// From PHP:
///
/// ```php
/// $obj = MyClass::createDefault(); // Static call
/// $val = $obj->getValue();         // Instance call
/// ```
///
/// ### Final Methods
///
/// Methods marked with `#[php(final)]` cannot be overridden in subclasses. This
/// is useful when you want to prevent modification of critical functionality.
///
/// ```rust,ignore
/// use ext_php_rs::prelude::*;
///
/// #[php_class]
/// pub struct SecureClass;
///
/// #[php_impl]
/// impl SecureClass {
///     #[php(final)]
///     pub fn secure_method(&self) -> &str {
///         "This cannot be overridden"
///     }
///
///     // Final static methods are also supported
///     #[php(final)]
///     pub fn secure_static() -> i32 {
///         42
///     }
/// }
/// ```
///
/// ### Abstract Methods
///
/// Methods marked with `#[php(abstract)]` must be implemented by subclasses.
/// Abstract methods can only be defined in abstract classes (classes with
/// `ClassFlags::Abstract`).
///
/// ```rust,ignore
/// use ext_php_rs::prelude::*;
/// use ext_php_rs::flags::ClassFlags;
///
/// #[php_class]
/// #[php(flags = ClassFlags::Abstract)]
/// pub struct AbstractShape;
///
/// #[php_impl]
/// impl AbstractShape {
///     // Protected constructor for subclasses
///     #[php(vis = "protected")]
///     pub fn __construct() -> Self {
///         Self
///     }
///
///     // Abstract method - subclasses must implement this.
///     // The body is never called; use unimplemented!() as a placeholder.
///     #[php(abstract)]
///     pub fn area(&self) -> f64 {
///         unimplemented!()
///     }
///
///     // Concrete method in abstract class
///     pub fn describe(&self) -> String {
///         format!("A shape with area {}", self.area())
///     }
/// }
/// ```
///
/// **Note:** Abstract method bodies are never called - they exist only because
/// Rust syntax requires a body for methods in `impl` blocks. Use
/// `unimplemented!()` as a clear placeholder.
///
/// **Note:** If you try to use `#[php(abstract)]` on a method in a non-abstract
/// class, you will get a compile-time error.
///
/// **Note:** PHP does not support abstract static methods. If you need static
/// behavior that can be customized by subclasses, use a regular instance method
/// or the [late static binding](https://www.php.net/manual/en/language.oop5.late-static-bindings.php)
/// pattern in PHP.
///
/// ### Constructors
///
/// By default, if a class does not have a constructor, it is not constructable
/// from PHP. It can only be returned from a Rust function to PHP.
///
/// With `#[php(no_constructor)]` on a struct that implements `Default`, the
/// class declares no constructor instead, as a PHP class without one: `new`, on
/// the class or on a PHP subclass, creates an object initialized with
/// `Default::default()`, and `ReflectionClass::getConstructor()` returns
/// `null`. An exception class extending `\Exception` inherits
/// `Exception::__construct`. Under a Rust class that declares a constructor,
/// the class keeps the one that throws, since the parent's would run on an
/// object of another type.
///
/// Constructors are Rust methods which can take any amount of parameters and
/// returns either `Self` or `Result<Self, E>`, where `E: Into<PhpException>`.
/// When the error variant of `Result` is encountered, it is thrown as an
/// exception and the class is not constructed.
///
/// Constructors are designated by either naming the method `__construct` or by
/// annotating a method with the `#[php(constructor)]` attribute. Note that when
/// using the attribute, the function is not exported to PHP like a regular
/// method.
///
/// Constructors cannot use the visibility or rename attributes listed above.
///
/// ## Constants
///
/// Constants are defined as regular Rust `impl` constants. Any type that
/// implements `IntoZval` can be used as a constant. A constant accepts the
/// `name`, `change_case` and `vis` options. The default visibility is `public`.
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// # use ext_php_rs::prelude::*;
/// #[php_class]
/// pub struct Limits;
///
/// #[php_impl]
/// impl Limits {
///     const MAX_USERS: i64 = 100;
///
///     #[php(vis = "protected")]
///     const MAX_RETRIES: i64 = 3;
///
///     #[php(vis = "private", name = "SEED")]
///     const RANDOM_SEED: i64 = 42;
/// }
/// # fn main() {}
/// ```
///
/// PHP sees `public const MAX_USERS`, `protected const MAX_RETRIES` and
/// `private const SEED`. Reflection reports the same visibility, and the
/// generated stubs print it.
///
/// ## Property getters and setters
///
/// A class can expose a property whose value comes from Rust methods. Mark the
/// method that reads the value with `#[php(getter)]` and the method that writes
/// it with `#[php(setter)]`. The property name is the method name without its
/// `get_` or `set_` prefix, converted to camelCase. This is the same rule as
/// for `#[php(prop)]` fields: `get_first_name` gives the property `firstName`.
/// Properties are declared in the order in which their first
/// getter or setter appears in the `impl` block, after the `#[php(prop)]` field
/// properties of the struct.
///
/// If you want a different property name, pass a `name` or `change_case` option
/// to the `#[php]` attribute: `#[php(getter, name = "first_name")]` or
/// `#[php(getter, change_case = "snake_case")]`.
///
/// A property does not need both methods. A property with only a getter is
/// read-only. A property with only a setter is write-only.
///
/// One method cannot be both a getter and a setter. A property cannot have two
/// getters or two setters. The getter and the setter of one property must have
/// the same visibility. Each of these cases is a compile error.
///
/// A readonly class cannot have a setter, because all its properties are
/// readonly. A `#[php(setter)]` method on a readonly class is a compile error:
///
/// ```text
/// A readonly class cannot have a `#[php(setter)]`: all its properties are readonly.
/// ```
///
/// A method property cannot have the same name as a `#[php(prop)]` field of the
/// struct. The two macros are expanded separately, so this is not a compile
/// error. The extension fails to load with this error:
///
/// ```text
/// property `Book::$title` is declared twice
/// ```
///
/// The PHP type of the property comes from the return type of the getter. If
/// the property has no getter, the type comes from the argument of the setter.
/// The documentation of the property comes from the getter, or from the setter
/// when the getter has none. Like field properties, the type must implement
/// `IntoZval` and `FromZval`.
///
/// ## Example
///
/// Continuing on from our `Human` example in the structs section, we will
/// define a constructor, as well as getters for the properties. We will also
/// define a constant for the maximum age of a `Human`.
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::{prelude::*, types::ZendClassObject};
///
/// #[php_class]
/// #[derive(Debug, Default)]
/// pub struct Human {
///     name: String,
///     age: i32,
///     #[php(prop)]
///     address: String,
/// }
///
/// #[php_impl]
/// impl Human {
///     const MAX_AGE: i32 = 100;
///
///     // No `#[constructor]` attribute required here - the name is `__construct`.
///     pub fn __construct(name: String, age: i32) -> Self {
///         Self {
///             name,
///             age,
///             address: String::new()
///         }
///     }
///
///     #[php(getter)]
///     pub fn get_name(&self) -> String {
///         self.name.to_string()
///     }
///
///     #[php(setter)]
///     pub fn set_name(&mut self, name: String) {
///         self.name = name;
///     }
///
///     #[php(getter)]
///     pub fn get_age(&self) -> i32 {
///         self.age
///     }
///
///     pub fn introduce(&self) {
///         println!("My name is {} and I am {} years old. I live at {}.", self.name, self.age, self.address);
///     }
///
///     pub fn get_raw_obj(self_: &ZendClassObject<Human>) -> &ZendClassObject<Human> {
///         dbg!(self_)
///     }
///
///     pub fn get_max_age() -> i32 {
///         Self::MAX_AGE
///     }
/// }
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module.class::<Human>()
/// }
/// # fn main() {}
/// ```
///
/// Using our newly created class in PHP:
///
/// ```php
/// <?php
///
/// $me = new Human('David', 20);
///
/// $me->introduce(); // My name is David and I am 20 years old.
/// var_dump(Human::get_max_age()); // int(100)
/// var_dump(Human::MAX_AGE); // int(100)
/// ```
///
/// [`php_async_impl`]: ./async_impl.md
// END DOCS FROM impl.md
#[proc_macro_attribute]
pub fn php_impl(args: TokenStream, input: TokenStream) -> TokenStream {
    php_impl_internal(args.into(), input.into()).into()
}

#[allow(clippy::needless_pass_by_value)]
fn php_impl_internal(args: TokenStream2, input: TokenStream2) -> TokenStream2 {
    let input = parse_macro_input2!(input as ItemImpl);
    if let Err(e) = reject_args(&args, "php_impl", PHP_ATTR_HINT) {
        return e.to_compile_error();
    }

    impl_::parser(input).unwrap_or_else(|e| e.to_compile_error())
}

/// # `#[php_impl_interface]` Attribute
///
/// Marks a trait implementation as implementing a PHP interface. This allows
/// Rust structs marked with `#[php_class]` to implement Rust traits marked
/// with `#[php_interface]`, and have PHP recognize the relationship.
///
/// **Key feature**: The macro automatically registers the trait methods as PHP
/// methods on the class. You don't need to duplicate them in a separate
/// `#[php_impl]` block.
///
/// ## Usage
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// #[php_interface]
/// trait MyInterface {
///     fn my_method(&self) -> String;
/// }
///
/// #[php_class]
/// struct MyClass;
///
/// // The trait method my_method() is automatically registered as a PHP method
/// #[php_impl_interface]
/// impl MyInterface for MyClass {
///     fn my_method(&self) -> String {
///         "Hello from MyClass!".to_string()
///     }
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module
///         .interface::<PhpInterfaceMyInterface>()
///         .class::<MyClass>()
/// }
/// # fn main() {}
/// ```
///
/// After registration, PHP's `is_a($obj, 'MyInterface')` will return `true`
/// for instances of `MyClass`, and `$obj->myMethod()` will be callable.
///
/// ## Method names
///
/// Each method is registered under the name that `#[php_interface]` gave it.
/// The trait's `change_method_case` and the `name` or `change_case` of a trait
/// method apply to the class too. The macro takes no arguments:
/// `#[php_impl_interface(change_method_case = "...")]` is a compile error.
///
/// ## Requirements
///
/// - The trait must be marked with `#[php_interface]`
/// - The struct must be marked with `#[php_class]`
/// - The interface must be registered before the class in the module builder
#[proc_macro_attribute]
pub fn php_impl_interface(args: TokenStream, input: TokenStream) -> TokenStream {
    php_impl_interface_internal(args.into(), input.into()).into()
}

#[allow(clippy::needless_pass_by_value)]
fn php_impl_interface_internal(args: TokenStream2, input: TokenStream2) -> TokenStream2 {
    let input = parse_macro_input2!(input as ItemImpl);
    let attr_args = match darling::ast::NestedMeta::parse_meta_list(args) {
        Ok(v) => v,
        Err(e) => return e.to_compile_error(),
    };
    let args = match impl_interface::PhpImplInterfaceArgs::from_list(&attr_args) {
        Ok(v) => v,
        Err(e) => return e.write_errors(),
    };

    impl_interface::parser(&args, &input).unwrap_or_else(|e| e.to_compile_error())
}

// BEGIN DOCS FROM extern.md
/// # `#[php_extern]` Attribute
///
/// Attribute used to annotate `extern` blocks which are deemed as PHP
/// functions.
///
/// This allows you to 'import' PHP functions into Rust so that they can be
/// called like regular Rust functions. Parameters can be any type that
/// implements [`IntoZval`], and the return type can be anything that implements
/// [`From<Zval>`] (notice how [`Zval`] is consumed rather than borrowed in this
/// case).
///
/// Unlike most other attributes, this does not need to be placed inside a
/// `#[php_module]` block.
///
/// # Panics
///
/// The function can panic when called under a few circumstances:
///
/// * The function could not be found or was not callable.
/// * One of the parameters could not be converted into a [`Zval`].
/// * The actual function call failed internally.
/// * The output [`Zval`] could not be parsed into the output type.
///
/// Inside a function that PHP calls, these panics become a PHP `Error`. The
/// process does not abort. See [Exceptions](../exceptions.md#panics).
///
/// The last point can be important when interacting with functions that return
/// unions, such as [`strpos`] which can return an integer or a boolean. In this
/// case, a [`Zval`] should be returned as parsing a boolean to an integer is
/// invalid, and vice versa.
///
/// # Example
///
/// This `extern` block imports the [`strpos`] function from PHP. Notice that
/// the string parameters can take either [`String`] or [`&str`], the optional
/// parameter `offset` is an [`Option<i64>`], and the return value is a [`Zval`]
/// as the return type is an integer-boolean union.
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::{
///     prelude::*,
///     types::Zval,
/// };
///
/// #[php_extern]
/// extern "C" {
///     fn strpos(haystack: &str, needle: &str, offset: Option<i64>) -> Zval;
/// }
///
/// #[php_function]
/// pub fn my_strpos() {
///     assert_eq!(unsafe { strpos("Hello", "e", None) }.long(), Some(1));
/// }
///
/// #[php_module]
/// pub fn module(module: ModuleBuilder) -> ModuleBuilder {
///     module.function(wrap_function!(my_strpos))
/// }
/// # fn main() {}
/// ```
///
/// [`strpos`]: https://www.php.net/manual/en/function.strpos.php
/// [`IntoZval`]: crate::convert::IntoZval
/// [`Zval`]: crate::types::Zval
// END DOCS FROM extern.md
#[proc_macro_attribute]
pub fn php_extern(args: TokenStream, input: TokenStream) -> TokenStream {
    php_extern_internal(args.into(), input.into()).into()
}

#[allow(clippy::needless_pass_by_value)]
fn php_extern_internal(args: TokenStream2, input: TokenStream2) -> TokenStream2 {
    let input = parse_macro_input2!(input as ItemForeignMod);
    if let Err(e) = reject_args(&args, "php_extern", NO_ARGS_HINT) {
        return e.to_compile_error();
    }

    extern_::parser(input).unwrap_or_else(|e| e.to_compile_error())
}

// BEGIN DOCS FROM zval_convert.md
/// # `ZvalConvert` Derive Macro
///
/// The `#[derive(ZvalConvert)]` macro derives the `FromZval` and `IntoZval`
/// traits on a struct or enum.
///
/// ## Structs
///
/// When used on a struct, the `FromZendObject` and `IntoZendObject` traits are
/// also implemented, mapping fields to properties in both directions. All
/// fields on the struct must implement `FromZval` as well. Generics are allowed
/// on structs that use the derive macro, however, the implementation will add a
/// `FromZval` bound to all generics types.
///
/// ### Examples
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// #[derive(ZvalConvert)]
/// pub struct ExampleClass<'a> {
///     a: i32,
///     b: String,
///     c: &'a str
/// }
///
/// #[php_function]
/// pub fn take_object(obj: ExampleClass) {
///     dbg!(obj.a, obj.b, obj.c);
/// }
///
/// #[php_function]
/// pub fn give_object() -> ExampleClass<'static> {
///     ExampleClass {
///         a: 5,
///         b: "String".to_string(),
///         c: "Borrowed",
///     }
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module
///         .function(wrap_function!(take_object))
///         .function(wrap_function!(give_object))
/// }
/// # fn main() {}
/// ```
///
/// Calling from PHP:
///
/// ```php
/// <?php
///
/// $obj = new stdClass;
/// $obj->a = 5;
/// $obj->b = 'Hello, world!';
/// $obj->c = 'another string';
///
/// take_object($obj);
/// var_dump(give_object());
/// ```
///
/// Another example involving generics:
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// // T must implement both `PartialEq<i32>` and `FromZval`.
/// #[derive(Debug, ZvalConvert)]
/// pub struct CompareVals<T: PartialEq<i32>> {
///     a: T,
///     b: T
/// }
///
/// #[php_function]
/// pub fn take_object(obj: CompareVals<i32>) {
///     dbg!(obj);
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module
///         .function(wrap_function!(take_object))
/// }
/// # fn main() {}
/// ```
///
/// ## Enums
///
/// When used on an enum, the `FromZval` implementation will treat the enum as a
/// tagged union with a mixed datatype. This allows you to accept multiple types
/// in a parameter, for example, a string and an integer.
///
/// The enum variants must not have named fields, and each variant must have
/// exactly one field (the type to extract from the zval). Optionally, the enum
/// may have one default variant with no data contained, which will be used when
/// the rest of the variants could not be extracted from the zval.
///
/// The ordering of the variants in the enum is important, as the `FromZval`
/// implementation will attempt to parse the zval data in order. For example, if
/// you put a `String` variant before an integer variant, the integer would be
/// converted to a string and passed as the string variant. Because an `f64` or
/// `f32` variant also accepts an integer, the integer variants must come before
/// it.
///
/// ### Examples
///
/// Basic example showing the importance of variant ordering and default field:
///
/// ```rust,no_run,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// # extern crate ext_php_rs;
/// use ext_php_rs::prelude::*;
///
/// #[derive(Debug, ZvalConvert)]
/// pub enum UnionExample<'a> {
///     Long(u64), // Long
///     ProperStr(&'a str), // Actual string - not a converted value
///     ParsedStr(String), // Potentially parsed string, i.e. a double
///     None // Zval did not contain anything that could be parsed above
/// }
///
/// #[php_function]
/// pub fn test_union(val: UnionExample) {
///     dbg!(val);
/// }
///
/// #[php_function]
/// pub fn give_union() -> UnionExample<'static> {
///     UnionExample::Long(5)
/// }
///
/// #[php_module]
/// pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {
///     module
///         .function(wrap_function!(test_union))
///         .function(wrap_function!(give_union))
/// }
/// # fn main() {}
/// ```
///
/// Use in PHP:
///
/// ```php
/// test_union(5); // UnionExample::Long(5)
/// test_union("Hello, world!"); // UnionExample::ProperStr("Hello, world!")
/// test_union(5.66666); // UnionExample::ParsedStr("5.6666")
/// test_union(null); // UnionExample::None
/// var_dump(give_union()); // int(5)
/// ```
// END DOCS FROM zval_convert.md
#[proc_macro_derive(ZvalConvert, attributes(php))]
pub fn zval_convert_derive(input: TokenStream) -> TokenStream {
    zval_convert_derive_internal(input.into()).into()
}

fn zval_convert_derive_internal(input: TokenStream2) -> TokenStream2 {
    let input = parse_macro_input2!(input as DeriveInput);

    zval::parser(input).unwrap_or_else(|e| e.to_compile_error())
}

/// Defines an `extern` function with the calling convention of
/// `ZEND_FASTCALL` for the target.
///
/// PHP uses `vectorcall` on Windows and `fastcall` on 32-bit x86. All other
/// targets use the C calling convention.
///
/// This macro wraps a function and applies the correct calling convention.
///
/// ## Examples
///
/// ```rust,ignore
/// # #![cfg_attr(windows, feature(abi_vectorcall))]
/// use ext_php_rs::zend_fastcall;
///
/// zend_fastcall! {
///     pub extern fn test_hello_world(a: i32, b: i32) -> i32 {
///         a + b
///     }
/// }
/// ```
///
/// On Windows, this function has the signature `pub extern "vectorcall"
/// fn(i32, i32) -> i32`. On 32-bit x86 Linux, it is `pub extern "fastcall"
/// fn(i32, i32) -> i32`. On other targets, it is `pub extern "C" fn(i32, i32)
/// -> i32`.
///
/// ## Support
///
/// The `vectorcall` ABI is currently only supported on Windows with nightly
/// Rust and the `abi_vectorcall` feature enabled.
#[proc_macro]
pub fn zend_fastcall(input: TokenStream) -> TokenStream {
    zend_fastcall_internal(input.into()).into()
}

fn zend_fastcall_internal(input: TokenStream2) -> TokenStream2 {
    let input = parse_macro_input2!(input as ItemFn);

    fastcall::parser(&input)
}

/// Wraps a function to be used in the [`Module::function`] method.
#[proc_macro]
pub fn wrap_function(input: TokenStream) -> TokenStream {
    wrap_function_internal(input.into()).into()
}

fn wrap_function_internal(input: TokenStream2) -> TokenStream2 {
    let input = parse_macro_input2!(input as syn::Path);

    match function::wrap(&input) {
        Ok(parsed) => parsed,
        Err(e) => e.to_compile_error(),
    }
}

/// Wraps a constant to be used in the [`ModuleBuilder::constant`] method.
#[proc_macro]
pub fn wrap_constant(input: TokenStream) -> TokenStream {
    wrap_constant_internal(input.into()).into()
}

fn wrap_constant_internal(input: TokenStream2) -> TokenStream2 {
    let input = parse_macro_input2!(input as syn::Path);

    match constant::wrap(&input) {
        Ok(parsed) => parsed,
        Err(e) => e.to_compile_error(),
    }
}

const PHP_ATTR_HINT: &str = "Use `#[php(<args>)]` on the item instead.";
const NO_ARGS_HINT: &str = "It takes no arguments.";

fn reject_args(args: &TokenStream2, macro_name: &str, hint: &str) -> Result<(), syn::Error> {
    if args.is_empty() {
        return Ok(());
    }
    Err(err!(args => "`#[{macro_name}(<args>)]` args are not supported. {hint}"))
}

macro_rules! parse_macro_input2 {
    ($tokenstream:ident as $ty:ty) => {
        match syn::parse2::<$ty>($tokenstream) {
            Ok(data) => data,
            Err(err) => {
                return proc_macro2::TokenStream::from(err.to_compile_error());
            }
        }
    };
    ($tokenstream:ident) => {
        $crate::parse_macro_input!($tokenstream as _)
    };
}

pub(crate) use parse_macro_input2;

macro_rules! err {
    ($span:expr => $($msg:tt)*) => {
        ::syn::Error::new(::syn::spanned::Spanned::span(&$span), format!($($msg)*))
    };
    ($($msg:tt)*) => {
        ::syn::Error::new(::proc_macro2::Span::call_site(), format!($($msg)*))
    };
}

/// Bails out of a function with a syn error.
macro_rules! bail {
    ($span:expr => $($msg:tt)*) => {
        return Err($crate::err!($span => $($msg)*))
    };
    ($($msg:tt)*) => {
        return Err($crate::err!($($msg)*))
    };
}

pub(crate) use bail;
pub(crate) use err;

pub(crate) mod prelude {
    pub(crate) trait OptionTokens {
        fn option_tokens(&self) -> proc_macro2::TokenStream;
    }

    impl<T: quote::ToTokens> OptionTokens for Option<T> {
        fn option_tokens(&self) -> proc_macro2::TokenStream {
            if let Some(token) = self {
                quote::quote! { ::std::option::Option::Some(#token) }
            } else {
                quote::quote! { ::std::option::Option::None }
            }
        }
    }

    pub(crate) use crate::{bail, err};
    pub(crate) type Result<T> = std::result::Result<T, syn::Error>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use quote::ToTokens;
    use syn::visit::Visit;

    type AttributeFn = fn(TokenStream2, TokenStream2) -> TokenStream2;
    type FunctionLikeFn = fn(TokenStream2) -> TokenStream2;

    const ATTRIBUTES: &[(&str, AttributeFn)] = &[
        ("php_class", php_class_internal),
        ("php_const", php_const_internal),
        ("php_enum", php_enum_internal),
        ("php_interface", php_interface_internal),
        ("php_extern", php_extern_internal),
        ("php_function", php_function_internal),
        ("php_impl", php_impl_internal),
        ("php_impl_interface", php_impl_interface_internal),
        ("php_module", php_module_internal),
    ];

    const FUNCTION_LIKE: &[(&str, FunctionLikeFn)] = &[
        ("zend_fastcall", zend_fastcall_internal),
        ("wrap_function", wrap_function_internal),
        ("wrap_constant", wrap_constant_internal),
    ];

    fn item_attrs(item: &syn::Item) -> &[syn::Attribute] {
        match item {
            syn::Item::Const(i) => &i.attrs,
            syn::Item::Enum(i) => &i.attrs,
            syn::Item::ExternCrate(i) => &i.attrs,
            syn::Item::Fn(i) => &i.attrs,
            syn::Item::ForeignMod(i) => &i.attrs,
            syn::Item::Impl(i) => &i.attrs,
            syn::Item::Macro(i) => &i.attrs,
            syn::Item::Mod(i) => &i.attrs,
            syn::Item::Static(i) => &i.attrs,
            syn::Item::Struct(i) => &i.attrs,
            syn::Item::Trait(i) => &i.attrs,
            syn::Item::TraitAlias(i) => &i.attrs,
            syn::Item::Type(i) => &i.attrs,
            syn::Item::Union(i) => &i.attrs,
            syn::Item::Use(i) => &i.attrs,
            _ => &[],
        }
    }

    struct Expander;

    impl<'ast> Visit<'ast> for Expander {
        fn visit_item(&mut self, item: &'ast syn::Item) {
            for attr in item_attrs(item) {
                let path = attr.path();
                let args = attr
                    .meta
                    .require_list()
                    .map_or_default(|list| list.tokens.clone());
                if path.is_ident("derive") {
                    attr.parse_nested_meta(|meta| {
                        if meta.path.is_ident("ZvalConvert") {
                            zval_convert_derive_internal(item.to_token_stream());
                        }
                        Ok(())
                    })
                    .expect("Failed to parse derive list");
                }
                for (name, expand) in ATTRIBUTES {
                    if path.is_ident(name) {
                        expand(args.clone(), item.to_token_stream());
                    }
                }
            }
            syn::visit::visit_item(self, item);
        }

        fn visit_macro(&mut self, mac: &'ast syn::Macro) {
            for (name, expand) in FUNCTION_LIKE {
                if mac.path.is_ident(name) {
                    expand(mac.tokens.clone());
                }
            }
        }
    }

    #[test]
    pub fn test_expand() {
        for entry in glob::glob("tests/expand/*.rs").expect("Failed to read expand tests glob") {
            let path = entry.expect("Failed to read expand test file");
            let source = std::fs::read_to_string(&path).expect("Failed to read expand test file");
            let file = syn::parse_file(&source).expect("Failed to parse expand test file");
            Expander.visit_file(&file);
        }
    }
}
