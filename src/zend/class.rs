//! Builder and objects for creating classes in the PHP world.

use crate::ffi::instanceof_function_slow;
#[cfg(php84)]
use crate::ffi::zend_class_can_be_lazy;
use crate::types::{ZendIterator, Zval};
use crate::{
    boxed::ZBox,
    convert::{FromZval, IntoZval},
    error::{Error, Result},
    ffi::{ZEND_RESULT_CODE_SUCCESS, zend_class_entry},
    flags::ClassFlags,
    types::{ZendObject, ZendStr},
    zend::ExecutorGlobals,
};
use std::ffi::CString;
use std::ptr;
use std::{convert::TryInto, fmt::Debug};

/// A PHP class entry.
///
/// Represents a class registered with the PHP interpreter.
pub type ClassEntry = zend_class_entry;

impl ClassEntry {
    /// Attempts to find a reference to a class in the global class table.
    ///
    /// Returns a reference to the class if found, or [`None`] if the class
    /// could not be found or the class table has not been initialized.
    #[inline]
    #[must_use]
    pub fn try_find(name: &str) -> Option<&'static Self> {
        ExecutorGlobals::get().class_table()?;
        let mut name = ZendStr::new(name, false);

        unsafe { crate::ffi::zend_lookup_class_ex(&raw mut *name, ptr::null_mut(), 0).as_ref() }
    }

    /// Creates a new [`ZendObject`], returned inside an [`ZBox<ZendObject>`]
    /// wrapper.
    ///
    /// # Panics
    ///
    /// Panics when allocating memory for the new object fails.
    #[allow(clippy::new_ret_no_self)]
    #[must_use]
    pub fn new(&self) -> ZBox<ZendObject> {
        ZendObject::new(self)
    }

    /// Returns the class flags.
    #[must_use]
    pub fn flags(&self) -> ClassFlags {
        ClassFlags::from_bits_truncate(self.ce_flags)
    }

    /// Returns `true` if the class entry is an interface, and `false`
    /// otherwise.
    #[must_use]
    pub fn is_interface(&self) -> bool {
        self.flags().contains(ClassFlags::Interface)
    }

    /// Returns `true` if instances of this class can be made lazy.
    ///
    /// Only user-defined classes and `stdClass` can be made lazy.
    /// Internal classes (including Rust-defined classes) cannot be made lazy.
    ///
    /// This is a PHP 8.4+ feature.
    #[cfg(php84)]
    #[must_use]
    pub fn can_be_lazy(&self) -> bool {
        unsafe { zend_class_can_be_lazy(ptr::from_ref(self).cast_mut()) }
    }

    /// Checks if the class is an instance of another class or interface.
    ///
    /// # Parameters
    ///
    /// * `other` - The inherited class entry to check.
    #[must_use]
    pub fn instance_of(&self, other: &ClassEntry) -> bool {
        if self == other {
            return true;
        }

        unsafe { instanceof_function_slow(ptr::from_ref(self), ptr::from_ref(other)) }
    }

    /// Returns an iterator of all the interfaces that the class implements.
    ///
    /// Returns [`None`] if the interfaces have not been resolved on the
    /// class.
    ///
    /// # Panics
    ///
    /// Panics if the number of interfaces exceeds `isize::MAX`.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "the interface count comes from the engine and fits in isize"
    )]
    pub fn interfaces(&self) -> Option<impl Iterator<Item = &ClassEntry>> {
        self.flags()
            .contains(ClassFlags::ResolvedInterfaces)
            .then(|| unsafe {
                (0..self.num_interfaces)
                    .map(move |i| {
                        *self
                            .__bindgen_anon_3
                            .interfaces
                            .offset(isize::try_from(i).expect("index exceeds isize"))
                    })
                    .filter_map(|ptr| ptr.as_ref())
            })
    }

    /// Returns the parent of the class.
    ///
    /// If the parent of the class has not been resolved, it attempts to find
    /// the parent by name. Returns [`None`] if the parent was not resolved
    /// and the parent was not able to be found by name.
    #[must_use]
    pub fn parent(&self) -> Option<&Self> {
        if self.flags().contains(ClassFlags::ResolvedParent) {
            unsafe { self.__bindgen_anon_1.parent.as_ref() }
        } else {
            let name = unsafe { self.__bindgen_anon_1.parent_name.as_ref()? };
            Self::try_find(name.as_str().ok()?)
        }
    }

    /// Returns the iterator for the class for a specific instance
    ///
    /// Returns [`None`] if there is no associated iterator for the class, or
    /// if `zval` is not an object that is an instance of the class.
    ///
    /// Takes `zval` by mutable reference because the Zend `get_iterator` handler
    /// may mutate the object it is called on. The returned iterator holds its
    /// own reference to the object and is released when dropped.
    #[must_use]
    pub fn get_iterator(&self, zval: &mut Zval, by_ref: bool) -> Option<ZBox<ZendIterator>> {
        let get_iterator = self.get_iterator?;
        let zval = zval.dereference_mut();
        if !zval.is_object() {
            return None;
        }
        let ce = zval.object()?.get_class_entry();
        if !ce.instance_of(self) {
            return None;
        }

        // SAFETY: `zval` is an `IS_OBJECT` zval whose class is `self` or a
        // subclass of `self`, so its object has the layout `self`'s handler
        // reads with `Z_OBJ_P`. The engine passes the object's own class as
        // the first argument when it calls an inherited handler
        // (https://github.com/php/php-src/blob/d7edfa9140f0b370262e0b5e115e02ffb5a079de/Zend/zend_interfaces.c#L496-L498).
        let iterator = unsafe {
            get_iterator(
                ptr::from_ref(ce).cast_mut(),
                ptr::from_mut(zval),
                i32::from(by_ref),
            )
        };

        if iterator.is_null() {
            return None;
        }

        // SAFETY: a `get_iterator` handler returns a new iterator whose only
        // reference the caller owns: `zend_iterator_init` sets its refcount to
        // 1 (`zend_object_std_init`, Zend/zend_objects.c:31), and every engine
        // caller releases it with `zend_iterator_dtor`.
        Some(unsafe { ZBox::from_raw(iterator) })
    }

    /// Gets the name of the class.
    #[inline]
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        unsafe { self.name.as_ref().and_then(|s| s.as_str().ok()) }
    }

    /// Reads a static property from the class.
    ///
    /// # Parameters
    ///
    /// * `name` - The name of the static property to read.
    ///
    /// # Returns
    ///
    /// Returns the value of the static property if it exists and can be
    /// converted to type `T`, or `None` otherwise.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::zend::ClassEntry;
    ///
    /// let ce = ClassEntry::try_find("MyClass").unwrap();
    /// let value: Option<i64> = ce.get_static_property("counter");
    /// ```
    #[must_use]
    pub fn get_static_property<'a, T: FromZval<'a>>(&'a self, name: &str) -> Option<T> {
        let name = CString::new(name).ok()?;
        let zval = unsafe {
            crate::ffi::zend_read_static_property(
                ptr::from_ref(self).cast_mut(),
                name.as_ptr(),
                name.as_bytes().len(),
                true, // silent - don't throw if property doesn't exist
            )
            .as_ref()?
        };
        T::from_zval(zval)
    }

    /// Sets a static property on the class.
    ///
    /// # Parameters
    ///
    /// * `name` - The name of the static property to set.
    /// * `value` - The value to set the property to.
    ///
    /// # Errors
    ///
    /// Returns an error if the property name contains a null byte, if the
    /// value could not be converted to a Zval, or if the property could not
    /// be updated (e.g., the property does not exist).
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::zend::ClassEntry;
    ///
    /// let ce = ClassEntry::try_find("MyClass").unwrap();
    /// ce.set_static_property("counter", 42).unwrap();
    /// ```
    pub fn set_static_property<T: IntoZval>(&self, name: &str, value: T) -> Result<()> {
        let name = CString::new(name)?;
        let mut zval = value.into_zval(false)?;
        let result = unsafe {
            crate::ffi::zend_update_static_property(
                ptr::from_ref(self).cast_mut(),
                name.as_ptr(),
                name.as_bytes().len(),
                &raw mut zval,
            )
        };
        if result == ZEND_RESULT_CODE_SUCCESS {
            Ok(())
        } else {
            Err(Error::InvalidProperty {
                property: name.to_string_lossy().into_owned(),
            })
        }
    }
}

impl PartialEq for ClassEntry {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Debug for ClassEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name: String = unsafe { self.name.as_ref() }
            .and_then(|s| s.try_into().ok())
            .ok_or(std::fmt::Error)?;

        f.debug_struct("ClassEntry")
            .field("name", &name)
            .field("flags", &self.flags())
            .field("is_interface", &self.is_interface())
            .field(
                "interfaces",
                &self.interfaces().map(Iterator::collect::<Vec<_>>),
            )
            .field("parent", &self.parent())
            .finish()
    }
}
