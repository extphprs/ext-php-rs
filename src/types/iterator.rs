use crate::boxed::{ZBox, ZBoxable};
use crate::convert::FromZvalMut;
use crate::ffi::{ZEND_RESULT_CODE_SUCCESS, zend_object_iterator, zend_objects_store_del};
use crate::flags::DataType;
use crate::types::{ZendLong, Zval};
use crate::zend::ExecutorGlobals;
use std::fmt::{Debug, Formatter};

/// A PHP Iterator.
///
/// In PHP, iterators are represented as `zend_object_iterator`. This allows
/// user to iterate over objects implementing Traversable interface using
/// foreach.
///
/// The engine allocates each iterator and hands ownership to the caller, so
/// ext-php-rs returns it as a [`ZBox<ZendIterator>`] that releases it on drop.
/// The iterator holds its own reference to the object it iterates.
///
/// Use [`Iterable`] to iterate over both iterators and arrays.
///
/// [`Iterable`]: crate::types::iterable::Iterable
pub type ZendIterator = zend_object_iterator;

impl ZendIterator {
    /// Creates a new rust iterator from a `zend_object_iterator`.
    ///
    /// Returns a iterator over the `zend_object_iterator`, or [`None`] if the
    /// iterator cannot be rewound.
    // TODO: Check iter not returning iterator
    #[allow(clippy::iter_not_returning_iterator)]
    pub fn iter(&mut self) -> Option<Iter<'_>> {
        self.index = 0;

        if self.rewind() {
            return Some(Iter { zi: self });
        }

        None
    }

    /// Check if the current position of the iterator is valid.
    ///
    /// As an example this will call the user defined valid method of the
    /// `\Iterator` interface. see <https://www.php.net/manual/en/iterator.valid.php>
    pub fn valid(&mut self) -> bool {
        if let Some(valid) = unsafe { (*self.funcs).valid } {
            let valid = unsafe { valid(&raw mut *self) == ZEND_RESULT_CODE_SUCCESS };

            if ExecutorGlobals::has_exception() {
                return false;
            }

            valid
        } else {
            true
        }
    }

    /// Rewind the iterator to the first element.
    ///
    /// As an example this will call the user defined rewind method of the
    /// `\Iterator` interface. see <https://www.php.net/manual/en/iterator.rewind.php>
    ///
    /// # Returns
    ///
    /// Returns true if the iterator was successfully rewind, false otherwise.
    /// (when there is an exception during rewind)
    pub fn rewind(&mut self) -> bool {
        if let Some(rewind) = unsafe { (*self.funcs).rewind } {
            unsafe {
                rewind(&raw mut *self);
            }
        }

        !ExecutorGlobals::has_exception()
    }

    /// Move the iterator forward to the next element.
    ///
    /// As an example this will call the user defined next method of the
    /// `\Iterator` interface. see <https://www.php.net/manual/en/iterator.next.php>
    ///
    /// # Returns
    ///
    /// Returns true if the iterator was successfully move, false otherwise.
    /// (when there is an exception during next)
    pub fn move_forward(&mut self) -> bool {
        if let Some(move_forward) = unsafe { (*self.funcs).move_forward } {
            unsafe {
                move_forward(&raw mut *self);
            }
        }

        !ExecutorGlobals::has_exception()
    }

    /// Get the current data of the iterator.
    ///
    /// The reference borrows the iterator: Zend owns the returned zval and
    /// releases it on the next [`move_forward`](Self::move_forward),
    /// [`rewind`](Self::rewind) or when the iterator is destroyed
    /// (`zend_user_it_invalidate_current` calls `zval_ptr_dtor` on it). Use
    /// [`Zval::shallow_clone`] to keep the value across iterations.
    ///
    /// # Returns
    ///
    /// Returns a reference to the current data of the iterator if available
    /// , [`None`] otherwise.
    pub fn get_current_data(&mut self) -> Option<&Zval> {
        let get_current_data = unsafe { (*self.funcs).get_current_data }?;
        let value = unsafe { &*get_current_data(&raw mut *self) };

        if ExecutorGlobals::has_exception() {
            return None;
        }

        Some(value)
    }

    /// Get the current key of the iterator.
    ///
    /// # Returns
    ///
    /// Returns a new [`Zval`] containing the current key of the iterator if
    /// available , [`None`] otherwise.
    pub fn get_current_key(&mut self) -> Option<Zval> {
        let get_current_key = unsafe { (*self.funcs).get_current_key? };
        let mut key = Zval::new();

        unsafe {
            get_current_key(&raw mut *self, &raw mut key);
        }

        if ExecutorGlobals::has_exception() {
            return None;
        }

        Some(key)
    }
}

// TODO: Implement `iter_mut`
#[allow(clippy::into_iter_without_iter)]
impl<'a> IntoIterator for &'a mut ZendIterator {
    type Item = (Zval, Zval);
    type IntoIter = Iter<'a>;

    #[expect(
        clippy::expect_used,
        reason = "IntoIterator has no error channel, and a fresh iterator can always be rewound"
    )]
    fn into_iter(self) -> Self::IntoIter {
        self.iter().expect("Could not rewind iterator!")
    }
}

// SAFETY: `free` is `zend_iterator_dtor`
// (https://github.com/php/php-src/blob/d7edfa9140f0b370262e0b5e115e02ffb5a079de/Zend/zend_iterators.c#L89-L96,
// unchanged from PHP 8.1 to 8.6). A `ZBox<ZendIterator>` only comes from a
// `get_iterator` handler, which returns an iterator the caller owns one
// reference to.
unsafe impl ZBoxable for ZendIterator {
    fn free(&mut self) {
        self.std.gc.refcount -= 1;
        if self.std.gc.refcount == 0 {
            // SAFETY: the last reference is gone, and `std` is the object
            // header the engine registered in the object store for this
            // iterator (`zend_iterator_init`).
            unsafe { zend_objects_store_del(&raw mut self.std) };
        }
    }
}

impl Debug for ZendIterator {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZendIterator").finish()
    }
}

/// Immutable iterator upon a reference to a PHP iterator.
///
/// Values are shallow clones of the zval Zend hands out, the same copy
/// `foreach` performs (`ZVAL_COPY` in `ZEND_FE_FETCH_R`), because the engine
/// releases its own copy on the next `move_forward`.
pub struct Iter<'a> {
    zi: &'a mut ZendIterator,
}

impl Iterator for Iter<'_> {
    type Item = (Zval, Zval);

    #[expect(
        clippy::expect_used,
        reason = "the engine keeps the iterator index non-negative and within i64"
    )]
    fn next(&mut self) -> Option<Self::Item> {
        // Call next when index > 0, so next is really called at the start of each
        // iteration, which allow to work better with generator iterator
        if self.zi.index > 0 && !self.zi.move_forward() {
            return None;
        }

        if !self.zi.valid() {
            return None;
        }

        self.zi.index += 1;

        let real_index = ZendLong::try_from(self.zi.index - 1).expect("index out of bounds");

        let key = match self.zi.get_current_key() {
            None => {
                let mut z = Zval::new();
                z.set_long(real_index);
                z
            }
            Some(key) => key,
        };

        self.zi
            .get_current_data()
            .map(|value| (key, value.shallow_clone()))
    }
}

impl<'a> FromZvalMut<'a> for ZBox<ZendIterator> {
    const TYPE: DataType = DataType::object("Traversable");

    fn from_zval_mut(zval: &'a mut Zval) -> Option<Self> {
        zval.object()?.get_class_entry().get_iterator(zval, false)
    }
}

#[cfg(test)]
#[cfg(feature = "embed")]
mod tests {
    #![allow(clippy::unwrap_used)]
    use crate::embed::Embed;
    use crate::types::Zval;

    #[test]
    fn test_generator() {
        Embed::run(|| {
            let result = Embed::run_script("src/types/iterator.test.php");

            assert!(result.is_ok());

            let generator = Embed::eval("$generator;");

            assert!(generator.is_ok());

            let mut zval = generator.unwrap();

            assert!(zval.is_traversable());

            let mut iterator = zval.traversable().unwrap();

            assert!(iterator.valid());

            {
                let mut iter = iterator.iter().unwrap();

                let (key, value) = iter.next().unwrap();

                assert_eq!(key.long(), Some(0));
                assert!(value.is_long());
                assert_eq!(value.long().unwrap(), 1);

                let (key, value) = iter.next().unwrap();

                assert_eq!(key.long(), Some(1));
                assert!(value.is_long());
                assert_eq!(value.long().unwrap(), 2);

                let (key, value) = iter.next().unwrap();

                assert_eq!(key.long(), Some(2));
                assert!(value.is_long());
                assert_eq!(value.long().unwrap(), 3);

                let (key, value) = iter.next().unwrap();

                assert!(key.is_object());
                assert!(value.is_object());

                let next = iter.next();

                assert!(next.is_none());
            }
        });
    }

    #[test]
    fn test_traversable_releases_iterator() {
        let refcounts = Embed::run(|| {
            Embed::run_script("src/types/iterator.test.php").ok()?;
            let mut zval = Embed::eval("$generator;").ok()?;
            let before = zval.object()?.gc.refcount;
            let iterator = zval.traversable()?;
            drop(iterator);
            Some((before, zval.object()?.gc.refcount))
        });

        let (before, after) = refcounts.unwrap();
        assert_eq!(after, before);
    }

    #[test]
    fn test_get_iterator_rejects_an_object_of_another_class() {
        let rejected = Embed::run(|| {
            Embed::run_script("src/types/iterator.test.php").ok()?;
            let generator_ce = Embed::eval("$generator;").ok()?.object()?.get_class_entry();
            let mut iterator = Embed::eval("$iterator;").ok()?;
            Some(generator_ce.get_iterator(&mut iterator, false).is_none())
        });

        assert_eq!(rejected, Some(true));
    }

    #[test]
    fn test_get_iterator_rejects_a_non_object() {
        let rejected = Embed::run(|| {
            Embed::run_script("src/types/iterator.test.php").ok()?;
            let generator_ce = Embed::eval("$generator;").ok()?.object()?.get_class_entry();
            let mut long = Zval::new();
            long.set_long(0);
            Some(generator_ce.get_iterator(&mut long, false).is_none())
        });

        assert_eq!(rejected, Some(true));
    }

    #[test]
    fn test_traversable_through_a_reference() {
        let values = Embed::run(|| {
            Embed::run_script("src/types/iterator.test.php").ok()?;
            let references = Embed::eval("[&$iterator];").ok()?;
            let mut reference = references.array()?.get_index(0)?.shallow_clone();
            if !reference.is_reference() {
                return None;
            }
            let mut iterator = reference.traversable()?;
            let values: Vec<_> = iterator
                .iter()?
                .take(3)
                .map(|(_, value)| value.string())
                .collect();
            Some(values)
        });

        assert_eq!(
            values,
            Some(vec![
                Some("foo".to_owned()),
                Some("bar".to_owned()),
                Some("baz".to_owned())
            ])
        );
    }

    #[test]
    fn test_iterator() {
        Embed::run(|| {
            let result = Embed::run_script("src/types/iterator.test.php");

            assert!(result.is_ok());

            let generator = Embed::eval("$iterator;");

            assert!(generator.is_ok());

            let mut zval = generator.unwrap();

            assert!(zval.is_traversable());

            let mut iterator = zval.traversable().unwrap();

            assert!(iterator.valid());

            {
                let mut iter = iterator.iter().unwrap();

                let (key, value) = iter.next().unwrap();

                assert!(!key.is_long());
                assert_eq!(key.str(), Some("key"));
                assert!(value.is_string());
                assert_eq!(value.str(), Some("foo"));

                let (key, value) = iter.next().unwrap();

                assert!(key.is_long());
                assert_eq!(key.long(), Some(10));
                assert!(value.is_string());
                assert_eq!(value.string().unwrap(), "bar");

                let (key, value) = iter.next().unwrap();

                assert_eq!(key.long(), Some(2));
                assert!(value.is_string());
                assert_eq!(value.string().unwrap(), "baz");

                let (key, value) = iter.next().unwrap();

                assert!(key.is_object());
                assert!(value.is_object());

                let next = iter.next();

                assert!(next.is_none());
            }

            // Test rewind
            {
                let mut iter = iterator.iter().unwrap();

                let (key, value) = iter.next().unwrap();

                assert_eq!(key.str(), Some("key"));
                assert!(value.is_string());
                assert_eq!(value.string().unwrap(), "foo");

                let (key, value) = iter.next().unwrap();

                assert_eq!(key.long(), Some(10));
                assert!(value.is_string());
                assert_eq!(value.string().unwrap(), "bar");

                let (key, value) = iter.next().unwrap();

                assert_eq!(key.long(), Some(2));
                assert!(value.is_string());
                assert_eq!(value.string().unwrap(), "baz");

                let (key, value) = iter.next().unwrap();

                assert!(key.is_object());
                assert!(value.is_object());

                let next = iter.next();

                assert!(next.is_none());
            }
        });
    }
}
