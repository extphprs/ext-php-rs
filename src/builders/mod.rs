//! Structures that are used to construct other, more complicated types.
//! Generally zero-cost abstractions.

mod class;
#[cfg(feature = "enum")]
mod enum_builder;
mod function;
#[cfg(all(php82, feature = "sapi"))]
mod ini;
mod module;
#[cfg(feature = "sapi")]
mod sapi;

pub use class::{ClassBuilder, ClassProperty};
#[cfg(feature = "enum")]
pub use enum_builder::EnumBuilder;
pub use function::{FunctionBuilder, FunctionHandler};
#[cfg(all(php82, feature = "sapi"))]
pub use ini::{IniBuilder, IniBuilderError};
pub use module::{ModuleBuilder, ModuleStartup};
#[cfg(feature = "sapi")]
pub use sapi::SapiBuilder;
