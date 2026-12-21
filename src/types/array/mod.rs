//! Represents an array in PHP. As all arrays in PHP are associative arrays,
//! they are represented by hash tables.

use std::{convert::TryFrom, fmt::Debug, ptr};

use crate::{
    boxed::{ZBox, ZBoxable},
    convert::{FromZval, FromZvalMut, IntoZval},
    error::Result,
    ffi::zend_ulong,
    ffi::{
        _zend_new_array, GC_FLAGS_MASK, GC_FLAGS_SHIFT, HT_MIN_SIZE,
        ext_php_rs_zend_hash_index_update, ext_php_rs_zend_hash_next_index_insert,
        ext_php_rs_zend_hash_str_update, ext_php_rs_zend_hash_update, zend_array_count,
        zend_array_destroy, zend_array_dup, zend_empty_array, zend_hash_clean, zend_hash_del,
        zend_hash_find, zend_hash_index_del, zend_hash_index_find, zend_hash_str_del,
        zend_hash_str_find,
    },
    flags::{DataType, ZvalTypeFlags},
    types::{
        ZendLong, Zval,
        zval::{DebugParent, fmt_nested},
    },
    zend::{fallible_alloc, out_of_memory},
};

mod array_key;
mod conversions;
mod entry;
mod iterators;

pub use array_key::ArrayKey;
pub use entry::{Entry, OccupiedEntry, VacantEntry};
pub use iterators::{Iter, Keys, Values};

/// A PHP hashtable.
///
/// In PHP, arrays are represented as hashtables. This allows you to push values
/// onto the end of the array like a vector, while also allowing you to insert
/// at arbitrary string key indexes.
///
/// A PHP hashtable stores values as [`Zval`]s. This allows you to insert
/// different types into the same hashtable. Types must implement [`IntoZval`]
/// to be able to be inserted into the hashtable.
///
/// # Examples
///
/// ```no_run
/// use ext_php_rs::types::ZendHashTable;
///
/// let mut ht = ZendHashTable::new();
/// ht.push(1);
/// ht.push("Hello, world!");
/// ht.insert("Like", "Hashtable");
///
/// assert_eq!(ht.len(), 3);
/// assert_eq!(ht.get_index(0).and_then(|zv| zv.long()), Some(1));
/// ```
pub type ZendHashTable = crate::ffi::HashTable;

fn live(bucket: &Zval) -> Option<&Zval> {
    let value = bucket.indirect().unwrap_or(bucket);
    (!value.is_undef()).then_some(value)
}

fn live_mut(bucket: &mut Zval) -> Option<&mut Zval> {
    let value = if bucket.is_indirect() {
        bucket.indirect_mut()?
    } else {
        bucket
    };
    (!value.is_undef()).then_some(value)
}

// Clippy complains about there being no `is_empty` function when implementing
// on the alias `ZendStr` :( <https://github.com/rust-lang/rust-clippy/issues/7702>
#[allow(clippy::len_without_is_empty)]
impl ZendHashTable {
    /// Creates a new, empty, PHP hashtable, returned inside a [`ZBox`].
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let ht = ZendHashTable::new();
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if memory for the hashtable could not be allocated.
    #[must_use]
    pub fn new() -> ZBox<Self> {
        Self::with_capacity(HT_MIN_SIZE)
    }

    /// Creates a new, empty, PHP hashtable with an initial size, returned
    /// inside a [`ZBox`].
    ///
    /// # Parameters
    ///
    /// * `size` - The size to initialize the array with.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let ht = ZendHashTable::with_capacity(10);
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if memory for the hashtable could not be allocated.
    #[must_use]
    pub fn with_capacity(size: u32) -> ZBox<Self> {
        unsafe {
            // SAFETY: PHP allocator handles the creation of the array.
            #[allow(clippy::used_underscore_items)]
            let ptr = _zend_new_array(size);

            ZBox::from_zend_alloc(ptr)
        }
    }

    /// Returns the current number of elements in the array.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// ht.push(1);
    /// ht.push("Hello, world");
    ///
    /// assert_eq!(ht.len(), 2);
    /// ```
    #[must_use]
    pub fn len(&self) -> usize {
        unsafe { zend_array_count(ptr::from_ref(self).cast_mut()) as usize }
    }

    /// Returns whether the hash table is empty.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// assert_eq!(ht.is_empty(), true);
    ///
    /// ht.push(1);
    /// ht.push("Hello, world");
    ///
    /// assert_eq!(ht.is_empty(), false);
    /// ```
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Clears the hash table, removing all values.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// ht.insert("test", "hello world");
    /// assert_eq!(ht.is_empty(), false);
    ///
    /// ht.clear();
    /// assert_eq!(ht.is_empty(), true);
    /// ```
    pub fn clear(&mut self) {
        unsafe { zend_hash_clean(self) }
    }

    /// Attempts to retrieve a value from the hash table with a string key.
    ///
    /// # Parameters
    ///
    /// * `key` - The key to search for in the hash table.
    ///
    /// # Returns
    ///
    /// * `Some(&Zval)` - A reference to the zval at the position in the hash
    ///   table.
    /// * `None` - No value at the given position was found.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// ht.insert("test", "hello world");
    /// assert_eq!(ht.get("test").and_then(|zv| zv.str()), Some("hello world"));
    /// ```
    #[must_use]
    pub fn get<'a, K>(&self, key: K) -> Option<&Zval>
    where
        K: Into<ArrayKey<'a>>,
    {
        self.get_key(&key.into())
    }

    fn find(&self, key: &ArrayKey<'_>) -> *mut Zval {
        // SAFETY: `self` is a live table. Each string pointer and length
        // describe the bytes of `key`, which outlives the call, and the lookups
        // keep no pointer to the key. The table is only read.
        unsafe {
            match key {
                #[allow(clippy::cast_sign_loss)]
                ArrayKey::Long(index) => zend_hash_index_find(self, *index as zend_ulong),
                ArrayKey::String(key) => {
                    zend_hash_str_find(self, key.as_ptr().cast(), key.len() as _)
                }
                ArrayKey::Str(key) => zend_hash_str_find(self, key.as_ptr().cast(), key.len() as _),
                ArrayKey::ZendString(key) => zend_hash_find(self, key.as_ptr().cast_mut()),
            }
        }
    }

    fn get_key(&self, key: &ArrayKey<'_>) -> Option<&Zval> {
        // SAFETY: `find` returns null or a pointer to a live bucket of `self`.
        // Buckets only move when the table changes, which the shared borrow of
        // `self` rules out for the returned lifetime.
        unsafe { self.find(key).as_ref() }.and_then(live)
    }

    fn get_key_mut(&mut self, key: &ArrayKey<'_>) -> Option<&mut Zval> {
        // SAFETY: `find` returns null or a pointer to a live bucket of `self`.
        // The exclusive borrow of `self` keeps the table unchanged and the
        // bucket unaliased for the returned lifetime.
        unsafe { self.find(key).as_mut() }.and_then(live_mut)
    }

    /// Attempts to retrieve a mutable reference to a value in the hash table
    /// with a string key.
    ///
    /// # Parameters
    ///
    /// * `key` - The key to search for in the hash table.
    ///
    /// # Returns
    ///
    /// * `Some(&mut Zval)` - A mutable reference to the zval at the position in
    ///   the hash table.
    /// * `None` - No value at the given position was found.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// ht.insert("test", "hello world");
    /// if let Some(zv) = ht.get_mut("test") {
    ///     zv.set_long(42);
    /// }
    /// assert_eq!(ht.get("test").and_then(|zv| zv.long()), Some(42));
    /// ```
    ///
    /// Holding two mutable references to the same entry is rejected at compile
    /// time, which is why this takes `&mut self`:
    ///
    /// ```compile_fail
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    /// let _ = ht.insert("test", 1);
    ///
    /// let first = ht.get_mut("test").unwrap();
    /// let second = ht.get_mut("test").unwrap();
    ///
    /// first.set_long(2);
    /// ```
    #[must_use]
    pub fn get_mut<'a, K>(&mut self, key: K) -> Option<&mut Zval>
    where
        K: Into<ArrayKey<'a>>,
    {
        self.get_key_mut(&key.into())
    }

    /// Attempts to retrieve a value from the hash table with an index.
    ///
    /// # Parameters
    ///
    /// * `key` - The key to search for in the hash table.
    ///
    /// # Returns
    ///
    /// * `Some(&Zval)` - A reference to the zval at the position in the hash
    ///   table.
    /// * `None` - No value at the given position was found.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// ht.push(100);
    /// assert_eq!(ht.get_index(0).and_then(|zv| zv.long()), Some(100));
    /// ```
    #[must_use]
    pub fn get_index(&self, key: ZendLong) -> Option<&Zval> {
        self.get_key(&ArrayKey::Long(key))
    }

    /// Attempts to retrieve a mutable reference to a value in the hash table
    /// with an index.
    ///
    /// # Parameters
    ///
    /// * `key` - The key to search for in the hash table.
    ///
    /// # Returns
    ///
    /// * `Some(&mut Zval)` - A mutable reference to the zval at the position in
    ///   the hash table.
    /// * `None` - No value at the given position was found.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// ht.push(100);
    /// if let Some(zv) = ht.get_index_mut(0) {
    ///     zv.set_long(200);
    /// }
    /// assert_eq!(ht.get_index(0).and_then(|zv| zv.long()), Some(200));
    /// ```
    ///
    /// Holding two mutable references to the same index is rejected at compile
    /// time, which is why this takes `&mut self`:
    ///
    /// ```compile_fail
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    /// let _ = ht.push(100);
    ///
    /// let first = ht.get_index_mut(0).unwrap();
    /// let second = ht.get_index_mut(0).unwrap();
    ///
    /// first.set_long(200);
    /// ```
    #[must_use]
    pub fn get_index_mut(&mut self, key: ZendLong) -> Option<&mut Zval> {
        self.get_key_mut(&ArrayKey::Long(key))
    }

    /// Attempts to remove a value from the hash table with a string key.
    ///
    /// # Parameters
    ///
    /// * `key` - The key to remove from the hash table.
    ///
    /// # Returns
    ///
    /// * `Some(value)` - The value that was removed.
    /// * `None` - No key was removed, did not exist.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// ht.insert("test", "hello world");
    /// assert_eq!(ht.len(), 1);
    ///
    /// assert_eq!(ht.remove("test").and_then(|v| v.string()), Some("hello world".to_string()));
    /// assert_eq!(ht.len(), 0);
    /// ```
    pub fn remove<'a, K>(&mut self, key: K) -> Option<Zval>
    where
        K: Into<ArrayKey<'a>>,
    {
        let key = key.into();
        let removed = self.get_key(&key).map(Zval::shallow_clone);
        let result = match key {
            ArrayKey::Long(index) => unsafe {
                #[allow(clippy::cast_sign_loss)]
                zend_hash_index_del(self, index as zend_ulong)
            },
            ArrayKey::String(key) => unsafe {
                zend_hash_str_del(self, key.as_ptr().cast(), key.len() as _)
            },
            ArrayKey::Str(key) => unsafe {
                zend_hash_str_del(self, key.as_ptr().cast(), key.len() as _)
            },
            ArrayKey::ZendString(key) => unsafe { zend_hash_del(self, key.as_ptr().cast_mut()) },
        };

        if result < 0 { None } else { removed }
    }

    /// Attempts to remove a value from the hash table with a string key.
    ///
    /// # Parameters
    ///
    /// * `key` - The key to remove from the hash table.
    ///
    /// # Returns
    ///
    /// * `Some(value)` - The value that was removed.
    /// * `None` - No key was removed, did not exist.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// ht.push("hello");
    /// assert_eq!(ht.len(), 1);
    ///
    /// assert_eq!(ht.remove_index(0).and_then(|v| v.string()), Some("hello".to_string()));
    /// assert_eq!(ht.len(), 0);
    /// ```
    pub fn remove_index(&mut self, key: ZendLong) -> Option<Zval> {
        let removed = self.get_index(key).map(Zval::shallow_clone);
        let result = unsafe {
            #[allow(clippy::cast_sign_loss)]
            zend_hash_index_del(self, key as zend_ulong)
        };

        if result < 0 { None } else { removed }
    }

    /// Attempts to insert an item into the hash table, or update if the key
    /// already exists. Returns nothing in a result if successful.
    ///
    /// # Parameters
    ///
    /// * `key` - The key to insert the value at in the hash table.
    /// * `value` - The value to insert into the hash table.
    ///
    /// # Returns
    ///
    /// Returns nothing in a result on success.
    ///
    /// # Errors
    ///
    /// Returns an error if converting the value into a [`Zval`] failed.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// ht.insert("a", "A");
    /// ht.insert("b", "B");
    /// ht.insert("c", "C");
    /// assert_eq!(ht.len(), 3);
    /// ```
    pub fn insert<'a, K, V>(&mut self, key: K, val: V) -> Result<()>
    where
        K: Into<ArrayKey<'a>>,
        V: IntoZval,
    {
        let mut val = val.into_zval(false)?;
        // SAFETY: `val` is a live zval, and the table owns its value from here.
        unsafe { self.update_raw(&key.into(), &raw mut val) };
        val.release();
        Ok(())
    }

    /// `zend_hash_update` and its siblings for `key`. Returns the slot.
    ///
    /// # Safety
    ///
    /// `value` must point to a live zval. The table takes its value, unless
    /// this unwinds with [`out_of_memory`].
    #[inline]
    pub(super) unsafe fn update_raw(&mut self, key: &ArrayKey<'_>, value: *mut Zval) -> *mut Zval {
        // SAFETY: `find` returns null or a pointer to a live bucket of `self`,
        // and the exclusive borrow of `self` leaves it unaliased.
        if let Some(slot) = unsafe { self.find(key).as_mut() }.and_then(Zval::indirect_mut) {
            let flags = slot.u2;
            // SAFETY: by this function's precondition `value` points to a live
            // zval whose value the table takes. The bitwise copy becomes the
            // only owner, and the caller gives up its copy.
            let old = std::mem::replace(slot, unsafe { value.read() });
            slot.u2 = flags;
            drop(old);
            return slot;
        }
        let fallible = fallible_alloc();
        // The string functions take a length, so a key can hold NUL bytes
        // (PHP property mangling).
        let slot = unsafe {
            match key {
                #[allow(clippy::cast_sign_loss)]
                ArrayKey::Long(index) => {
                    ext_php_rs_zend_hash_index_update(self, *index as zend_ulong, value, fallible)
                }
                ArrayKey::String(key) => ext_php_rs_zend_hash_str_update(
                    self,
                    key.as_ptr().cast(),
                    key.len(),
                    value,
                    fallible,
                ),
                ArrayKey::Str(key) => ext_php_rs_zend_hash_str_update(
                    self,
                    key.as_ptr().cast(),
                    key.len(),
                    value,
                    fallible,
                ),
                ArrayKey::ZendString(key) => {
                    ext_php_rs_zend_hash_update(self, key.as_ptr().cast_mut(), value, fallible)
                }
            }
        };
        // An update only fails when the table or the key did not fit in
        // `memory_limit`.
        if slot.is_null() {
            out_of_memory();
        }
        slot
    }

    /// `zend_hash_next_index_insert`. Returns the slot, or null when the next
    /// index is taken.
    ///
    /// # Safety
    ///
    /// `value` must point to a live zval. The table takes its value when the
    /// slot is not null, and not when this unwinds with [`out_of_memory`].
    #[inline]
    unsafe fn append_raw(&mut self, value: *mut Zval) -> *mut Zval {
        let mut nomem = false;
        let slot = unsafe {
            ext_php_rs_zend_hash_next_index_insert(self, value, fallible_alloc(), &raw mut nomem)
        };
        if nomem {
            out_of_memory();
        }
        slot
    }

    /// Inserts an item into the hash table at a specified index, or updates if
    /// the key already exists. Returns nothing in a result if successful.
    ///
    /// # Parameters
    ///
    /// * `key` - The index at which the value should be inserted.
    /// * `val` - The value to insert into the hash table.
    ///
    /// # Returns
    ///
    /// Returns nothing in a result on success.
    ///
    /// # Errors
    ///
    /// Returns an error if converting the value into a [`Zval`] failed.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// ht.insert_at_index(0, "A");
    /// ht.insert_at_index(5, "B");
    /// ht.insert_at_index(0, "C"); // notice overriding index 0
    /// assert_eq!(ht.len(), 2);
    /// ```
    pub fn insert_at_index<V>(&mut self, key: ZendLong, val: V) -> Result<()>
    where
        V: IntoZval,
    {
        let mut val = val.into_zval(false)?;
        // SAFETY: `val` is a live zval, and the table owns its value from here.
        unsafe { self.update_raw(&ArrayKey::Long(key), &raw mut val) };
        val.release();
        Ok(())
    }

    /// Pushes an item onto the end of the hash table. Returns a result
    /// containing nothing if the element was successfully inserted.
    ///
    /// # Parameters
    ///
    /// * `val` - The value to insert into the hash table.
    ///
    /// # Returns
    ///
    /// Returns nothing in a result on success.
    ///
    /// # Errors
    ///
    /// Returns an error if converting the value into a [`Zval`] failed.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// ht.push("a");
    /// ht.push("b");
    /// ht.push("c");
    /// assert_eq!(ht.len(), 3);
    /// ```
    pub fn push<V>(&mut self, val: V) -> Result<()>
    where
        V: IntoZval,
    {
        let mut val = val.into_zval(false)?;
        // SAFETY: `val` is a live zval.
        unsafe { self.append_raw(&raw mut val) };
        val.release();

        Ok(())
    }

    /// Checks if the hashtable only contains numerical keys.
    ///
    /// # Returns
    ///
    /// True if all keys on the hashtable are numerical.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// ht.push(0);
    /// ht.push(3);
    /// ht.push(9);
    /// assert!(ht.has_numerical_keys());
    ///
    /// ht.insert("obviously not numerical", 10);
    /// assert!(!ht.has_numerical_keys());
    /// ```
    #[must_use]
    pub fn has_numerical_keys(&self) -> bool {
        !self.into_iter().any(|(k, _)| !k.is_long())
    }

    /// Checks if the hashtable has numerical, sequential keys.
    ///
    /// # Returns
    ///
    /// True if all keys on the hashtable are numerical and are in sequential
    /// order (i.e. starting at 0 and not skipping any keys).
    ///
    /// # Panics
    ///
    /// Panics if the number of elements in the hashtable exceeds `ZendLong::MAX`.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// ht.push(0);
    /// ht.push(3);
    /// ht.push(9);
    /// assert!(ht.has_sequential_keys());
    ///
    /// ht.insert_at_index(90, 10);
    /// assert!(!ht.has_sequential_keys());
    /// ```
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "a hash table cannot hold more than ZendLong::MAX elements"
    )]
    pub fn has_sequential_keys(&self) -> bool {
        !self.into_iter().enumerate().any(|(i, (k, _))| {
            ArrayKey::Long(ZendLong::try_from(i).expect("Integer overflow")) != k
        })
    }

    /// Returns an iterator over the values contained inside the hashtable, as
    /// if it was a set or list.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// for val in ht.values() {
    ///     dbg!(val);
    /// }
    #[inline]
    #[must_use]
    pub fn values(&self) -> Values<'_> {
        Values::new(self)
    }

    /// Returns an iterator over the keys of the hashtable.
    ///
    /// An int key comes as [`ArrayKey::Long`]. A string key comes as
    /// [`ArrayKey::ZendString`], borrowed from the hashtable without a copy.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::{ArrayKey, ZendHashTable};
    ///
    /// let mut ht = ZendHashTable::new();
    /// ht.push("a");
    /// ht.insert("key", "b");
    ///
    /// let mut keys = ht.keys();
    /// assert_eq!(keys.next(), Some(ArrayKey::Long(0)));
    /// assert_eq!(keys.next().map(|key| key.to_string()), Some("key".to_string()));
    /// assert_eq!(keys.next(), None);
    /// ```
    #[inline]
    #[must_use]
    pub fn keys(&self) -> Keys<'_> {
        Keys::new(self)
    }

    /// Returns an iterator over the key(s) and value contained inside the
    /// hashtable.
    ///
    /// An int key comes as [`ArrayKey::Long`]. A string key comes as
    /// [`ArrayKey::ZendString`], borrowed from the hashtable without a copy.
    /// The iterator never yields [`ArrayKey::String`] or [`ArrayKey::Str`].
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::{ZendHashTable, ArrayKey};
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// for (key, val) in ht.iter() {
    ///     match &key {
    ///         ArrayKey::Long(index) => {
    ///         }
    ///         ArrayKey::ZendString(key) => {
    ///         }
    ///         ArrayKey::String(_) | ArrayKey::Str(_) => unreachable!(),
    ///     }
    ///     dbg!(key, val);
    /// }
    #[inline]
    #[must_use]
    pub fn iter(&self) -> Iter<'_> {
        self.into_iter()
    }

    /// Gets the given key's corresponding entry in the hashtable for in-place
    /// manipulation.
    ///
    /// This API is similar to Rust's [`std::collections::hash_map::HashMap::entry`].
    ///
    /// # Parameters
    ///
    /// * `key` - The key to look up in the hashtable.
    ///
    /// # Returns
    ///
    /// An `Entry` enum that can be used to insert or modify the value at
    /// the given key.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// // Insert a default value if the key doesn't exist
    /// ht.entry("counter").or_insert(0i64);
    ///
    /// // Modify the value if it exists
    /// ht.entry("counter").and_modify(|v| {
    ///     if let Some(n) = v.long() {
    ///         v.set_long(n + 1);
    ///     }
    /// });
    ///
    /// // Use or_insert_with for lazy initialization
    /// ht.entry("computed").or_insert_with(|| "computed value");
    ///
    /// // Works with numeric keys too
    /// ht.entry(42i64).or_insert("value at index 42");
    /// ```
    #[must_use]
    pub fn entry<'a, 'k, K>(&'a mut self, key: K) -> Entry<'a, 'k>
    where
        K: Into<ArrayKey<'k>>,
    {
        let key = key.into();
        if self.has_key(&key) {
            Entry::Occupied(OccupiedEntry::new(self, key))
        } else {
            Entry::Vacant(VacantEntry::new(self, key))
        }
    }

    /// Checks if a key exists in the hash table.
    ///
    /// # Parameters
    ///
    /// * `key` - The key to check for in the hash table.
    ///
    /// # Returns
    ///
    /// * `true` - The key exists in the hash table.
    /// * `false` - The key does not exist in the hash table.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::{ZendHashTable, ArrayKey};
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// ht.insert("test", "hello world");
    /// assert!(ht.has_key(&ArrayKey::from("test")));
    /// assert!(!ht.has_key(&ArrayKey::from("missing")));
    /// ```
    #[must_use]
    pub fn has_key(&self, key: &ArrayKey<'_>) -> bool {
        self.get_key(key).is_some()
    }

    /// Determines whether this hashtable is immutable.
    ///
    /// Immutable hashtables are shared and cannot be modified. The primary
    /// example is the empty immutable shared array returned by
    /// [`ZendEmptyArray`].
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let ht = ZendHashTable::new();
    /// assert!(!ht.is_immutable());
    /// ```
    #[must_use]
    pub fn is_immutable(&self) -> bool {
        // SAFETY: Type info is initialized by Zend on array init.
        let gc_type_info = unsafe { self.gc.u.type_info };
        let gc_flags = (gc_type_info >> GC_FLAGS_SHIFT) & (GC_FLAGS_MASK >> GC_FLAGS_SHIFT);

        gc_flags & ZvalTypeFlags::Immutable.bits() != 0
    }

    #[cfg(any(php82, test))]
    #[inline]
    pub(crate) fn is_packed(&self) -> bool {
        // SAFETY: `u.flags` and `u.v` are integers over the same 4 bytes, which
        // Zend initializes when it creates the table.
        let flags = unsafe { self.u.flags };
        flags & crate::ffi::HASH_FLAG_PACKED != 0
    }
}

unsafe impl ZBoxable for ZendHashTable {
    fn free(&mut self) {
        // Do not attempt to free the immutable shared empty array.
        if self.is_immutable() {
            return;
        }
        // SAFETY: ZBox has immutable access to `self`.
        unsafe { zend_array_destroy(self) }
    }
}

impl Debug for ZendHashTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.fmt_debug(f, None)
    }
}

impl ZendHashTable {
    pub(crate) fn fmt_debug(
        &self,
        f: &mut std::fmt::Formatter<'_>,
        parent: Option<&DebugParent<'_>>,
    ) -> std::fmt::Result {
        fmt_nested(f, ptr::from_ref(self).cast(), parent, |f, parent| {
            f.debug_map()
                .entries(self.into_iter().map(|(k, v)| {
                    (
                        k.to_string(),
                        std::fmt::from_fn(move |f| v.fmt_debug(f, Some(parent))),
                    )
                }))
                .finish()
        })
    }
}

impl ToOwned for ZendHashTable {
    type Owned = ZBox<ZendHashTable>;

    fn to_owned(&self) -> Self::Owned {
        unsafe {
            // SAFETY: FFI call does not modify `self`, returns a new hashtable.
            let ptr = zend_array_dup(ptr::from_ref(self).cast_mut());

            ZBox::from_zend_alloc(ptr)
        }
    }
}

impl Default for ZBox<ZendHashTable> {
    fn default() -> Self {
        ZendHashTable::new()
    }
}

impl Clone for ZBox<ZendHashTable> {
    fn clone(&self) -> Self {
        (**self).to_owned()
    }
}

impl IntoZval for ZBox<ZendHashTable> {
    const TYPE: DataType = DataType::Array;
    const NULLABLE: bool = false;

    fn set_zval(self, zv: &mut Zval, _: bool) -> Result<()> {
        zv.set_hashtable(self);
        Ok(())
    }
}

impl<'a> FromZval<'a> for &'a ZendHashTable {
    const TYPE: DataType = DataType::Array;

    fn from_zval(zval: &'a Zval) -> Option<Self> {
        zval.array()
    }
}

impl<'a> FromZvalMut<'a> for &'a mut ZendHashTable {
    const TYPE: DataType = DataType::Array;
    const BY_REF: bool = true;

    fn from_zval_mut(zval: &'a mut Zval) -> Option<Self> {
        zval.array_mut()
    }
}

impl<'a> FromZvalMut<'a> for Option<&'a mut ZendHashTable> {
    const TYPE: DataType = DataType::Array;
    const NULLABLE: bool = true;
    const BY_REF: bool = true;

    fn from_zval_mut(zval: &'a mut Zval) -> Option<Self> {
        if zval.dereference().is_null() {
            Some(None)
        } else {
            zval.array_mut().map(Some)
        }
    }

    fn from_missing() -> Option<Self> {
        Some(None)
    }
}

/// Represents an empty, immutable, shared PHP array.
///
/// Since PHP 7.3, it's possible for extensions to return a zval backed by
/// an immutable shared hashtable. This helps avoid redundant hashtable
/// allocations when returning empty arrays to userland PHP code.
///
/// This struct provides a safe way to return an empty array without allocating
/// a new hashtable. It implements [`IntoZval`] so it can be used as a return
/// type for PHP functions.
///
/// # Safety
///
/// Unlike [`ZendHashTable`], this type does not allow any mutation of the
/// underlying array, as it points to a shared static empty array in PHP's
/// memory.
///
/// # Example
///
/// ```rust,ignore
/// use ext_php_rs::prelude::*;
/// use ext_php_rs::types::ZendEmptyArray;
///
/// #[php_function]
/// pub fn get_empty_array() -> ZendEmptyArray {
///     ZendEmptyArray
/// }
/// ```
///
/// This is more efficient than returning `Vec::<i32>::new()` or creating
/// a new `ZendHashTable` when you know the result will be empty.
#[derive(Debug, Clone, Copy, Default)]
pub struct ZendEmptyArray;

impl ZendEmptyArray {
    /// Returns a reference to the underlying immutable empty hashtable.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendEmptyArray;
    ///
    /// let empty = ZendEmptyArray;
    /// let ht = empty.as_hashtable();
    /// assert!(ht.is_empty());
    /// assert!(ht.is_immutable());
    /// ```
    #[must_use]
    pub fn as_hashtable(&self) -> &ZendHashTable {
        // SAFETY: zend_empty_array is a static global initialized by PHP.
        unsafe { &zend_empty_array }
    }
}

impl IntoZval for ZendEmptyArray {
    const TYPE: DataType = DataType::Array;
    const NULLABLE: bool = false;

    fn set_zval(self, zv: &mut Zval, _persistent: bool) -> Result<()> {
        // Set the zval to point to the immutable shared empty array.
        // This mirrors the ZVAL_EMPTY_ARRAY macro in PHP.
        zv.set_null();
        zv.u1.type_info = ZvalTypeFlags::Array.bits();
        zv.value.arr = ptr::from_ref(self.as_hashtable()).cast_mut();
        Ok(())
    }
}

#[cfg(test)]
#[cfg(feature = "embed")]
mod tests {
    use super::*;
    use crate::embed::Embed;
    use crate::ffi::GC_IMMUTABLE;
    use crate::types::ZendStr;

    fn describe((key, value): (ArrayKey<'_>, &Zval)) -> String {
        let key = match key {
            ArrayKey::Long(index) => format!("Long({index})"),
            ArrayKey::String(key) => format!("String({key})"),
            ArrayKey::Str(key) => format!("Str({key})"),
            ArrayKey::ZendString(key) => {
                format!("ZendString({})", String::from_utf8_lossy(key.as_bytes()))
            }
        };
        match value.long() {
            Some(value) => format!("{key}={value}"),
            None => key,
        }
    }

    fn both_ways(ht: &ZendHashTable) -> [Vec<String>; 2] {
        [
            ht.iter().map(describe).collect(),
            ht.iter().rev().map(describe).collect(),
        ]
    }

    #[test]
    fn empty_array_set_zval_releases_previous_value() {
        let refcount = Embed::run(|| {
            let mut target = Zval::new();
            target
                .set_string("not an interned string value", false)
                .ok()?;
            let other = target.shallow_clone();
            ZendEmptyArray.set_zval(&mut target, false).ok()?;
            other.zend_str().map(|s| s.gc.refcount)
        });
        assert_eq!(refcount, Some(1));
    }

    #[test]
    fn insert_at_an_existing_string_key_releases_the_previous_value() {
        let (len, value, refcount) = Embed::run(|| {
            let mut previous = Zval::new();
            previous
                .set_string("not an interned string value", false)
                .ok()?;
            let mut ht = ZendHashTable::new();
            ht.insert("key", previous.shallow_clone()).ok()?;
            ht.insert("key", "second").ok()?;
            Some((
                ht.len(),
                ht.get("key").and_then(Zval::string),
                previous.zend_str().map(|s| s.gc.refcount),
            ))
        })
        .expect("the inserts succeed");
        assert_eq!(len, 1);
        assert_eq!(value.as_deref(), Some("second"));
        assert_eq!(refcount, Some(1));
    }

    #[test]
    fn test_has_key_string() {
        Embed::run(|| {
            let mut ht = ZendHashTable::new();
            let _ = ht.insert("test", "value");

            assert!(ht.has_key(&ArrayKey::from("test")));
            assert!(!ht.has_key(&ArrayKey::from("missing")));
        });
    }

    #[test]
    fn test_has_key_long() {
        Embed::run(|| {
            let mut ht = ZendHashTable::new();
            let _ = ht.push(42i64);

            assert!(ht.has_key(&ArrayKey::Long(0)));
            assert!(!ht.has_key(&ArrayKey::Long(1)));
        });
    }

    #[test]
    fn test_has_key_str_ref() {
        Embed::run(|| {
            let mut ht = ZendHashTable::new();
            let _ = ht.insert("hello", "world");

            let key = ArrayKey::Str("hello");
            assert!(ht.has_key(&key));
            // Key is still usable after has_key (no clone needed)
            assert!(ht.has_key(&key));

            assert!(!ht.has_key(&ArrayKey::Str("missing")));
        });
    }

    #[test]
    fn test_has_key_zend_string() {
        Embed::run(|| {
            let mut ht = ZendHashTable::new();
            let key = ZendStr::new("hello", false);

            let _ = ht.insert(&key, "world");
            assert!(ht.has_key(&ArrayKey::ZendString(&key)));
        });
    }

    #[test]
    fn test_zend_string_numeric_key_normalizes_to_long() {
        Embed::run(|| {
            let mut ht = ZendHashTable::new();
            let numeric_key = ZendStr::new("42", false);

            let _ = ht.insert(&numeric_key, "value");

            assert_eq!(ht.get_index(42).and_then(|v| v.str()), Some("value"));
            assert_eq!(ht.get("42").and_then(|v| v.str()), Some("value"));
            assert_eq!(ht.get(&numeric_key).and_then(|v| v.str()), Some("value"));
            assert!(ht.has_key(&ArrayKey::from(&numeric_key)));
        });
    }

    #[test]
    fn iter_yields_non_utf8_string_key_in_both_directions() {
        let keys = Embed::run(|| {
            let mut ht = ZendHashTable::new();
            let _ = ht.insert(&ZendStr::new([0xff], false), 1);
            ht.iter()
                .chain(ht.iter().rev())
                .map(|(key, _)| match key {
                    ArrayKey::ZendString(key) => key.as_bytes().to_vec(),
                    _ => Vec::new(),
                })
                .collect::<Vec<_>>()
        });
        assert_eq!(keys, [[0xff], [0xff]]);
    }

    #[test]
    fn key_predicates_accept_non_utf8_string_key() {
        let predicates = Embed::run(|| {
            let mut ht = ZendHashTable::new();
            let _ = ht.insert(&ZendStr::new([0xff], false), 1);
            Some((ht.has_sequential_keys(), ht.has_numerical_keys()))
        });
        assert_eq!(predicates, Some((false, false)));
    }

    fn reversed(ht: &ZendHashTable) -> Vec<(String, Option<ZendLong>)> {
        ht.iter()
            .rev()
            .map(|(key, value)| (key.to_string(), value.long()))
            .collect()
    }

    #[test]
    fn rev_iter_skips_removed_first_entry() {
        let entries = Embed::run(|| {
            let mut packed = ZendHashTable::new();
            for value in [10, 20, 30] {
                let _ = packed.push(value);
            }
            let _ = packed.remove_index(0);

            let mut hash = ZendHashTable::new();
            for (key, value) in [("a", 10), ("b", 20), ("c", 30)] {
                let _ = hash.insert(key, value);
            }
            let _ = hash.remove("a");

            [reversed(&packed), reversed(&hash)]
        });
        assert_eq!(
            entries,
            [
                [("2".to_string(), Some(30)), ("1".to_string(), Some(20))],
                [("c".to_string(), Some(30)), ("b".to_string(), Some(20))],
            ]
        );
    }

    #[test]
    fn iter_size_counts_only_remaining_entries() {
        let counts = Embed::run(|| {
            let mut ht = ZendHashTable::new();
            for value in [10, 20, 30] {
                let _ = ht.push(value);
            }
            let mut iter = ht.iter();
            iter.next();
            Some((
                iter.len(),
                iter.size_hint(),
                ht.iter().skip(1).count(),
                ht.values().skip(1).count(),
            ))
        });
        assert_eq!(counts, Some((2, (2, Some(2)), 2, 2)));
    }

    #[test]
    fn iter_front_and_back_meet_in_the_middle() {
        let keys = Embed::run(|| {
            let mut ht = ZendHashTable::new();
            for value in [10, 20, 30] {
                let _ = ht.push(value);
            }
            let mut iter = ht.iter();
            vec![
                iter.next().map(|(key, _)| key.to_string()),
                iter.next_back().map(|(key, _)| key.to_string()),
                iter.next().map(|(key, _)| key.to_string()),
                iter.next_back().map(|(key, _)| key.to_string()),
            ]
        });
        assert_eq!(
            keys,
            [
                Some("0".to_string()),
                Some("2".to_string()),
                Some("1".to_string()),
                None
            ]
        );
    }

    #[test]
    fn uninitialized_table_yields_nothing() {
        let result = Embed::run(|| {
            let ht = ZendHashTable::new();
            Some((
                ht.nNumUsed,
                both_ways(&ht),
                ht.iter().len(),
                ht.keys().next_back().is_none(),
                ht.values().next().is_none(),
            ))
        });
        assert_eq!(result, Some((0, [vec![], vec![]], 0, true, true)));
    }

    #[test]
    fn iter_skips_holes_of_a_packed_table() {
        let result = Embed::run(|| {
            let mut ht = ZendHashTable::new();
            for value in [10, 20, 30, 40, 50] {
                ht.push(value).ok()?;
            }
            ht.remove_index(1)?;
            ht.remove_index(3)?;
            Some((ht.is_packed(), ht.iter().len(), both_ways(&ht)))
        });
        assert_eq!(
            result,
            Some((
                true,
                3,
                [
                    vec!["Long(0)=10", "Long(2)=30", "Long(4)=50"],
                    vec!["Long(4)=50", "Long(2)=30", "Long(0)=10"],
                ]
                .map(|v| v.into_iter().map(String::from).collect::<Vec<_>>())
            ))
        );
    }

    #[test]
    fn iter_skips_holes_of_a_hash_table() {
        let result = Embed::run(|| {
            let mut ht = ZendHashTable::new();
            for (key, value) in [("a", 1), ("b", 2), ("c", 3)] {
                ht.insert(key, value).ok()?;
            }
            ht.remove("b")?;
            Some((ht.is_packed(), ht.iter().len(), both_ways(&ht)))
        });
        assert_eq!(
            result,
            Some((
                false,
                2,
                [
                    vec!["ZendString(a)=1", "ZendString(c)=3"],
                    vec!["ZendString(c)=3", "ZendString(a)=1"],
                ]
                .map(|v| v.into_iter().map(String::from).collect::<Vec<_>>())
            ))
        );
    }

    #[test]
    fn iter_yields_every_string_key_as_zend_string() {
        let result = Embed::run(|| {
            let mut ht = ZendHashTable::new();
            ht.insert("a", 1).ok()?;
            ht.insert(&ZendStr::new([0xff], false), 2).ok()?;
            ht.insert("", 3).ok()?;
            ht.insert(&ZendStr::new_interned("interned", false), 4)
                .ok()?;
            Some(both_ways(&ht))
        });
        assert_eq!(
            result,
            Some(
                [
                    vec![
                        "ZendString(a)=1",
                        "ZendString(\u{FFFD})=2",
                        "ZendString()=3",
                        "ZendString(interned)=4",
                    ],
                    vec![
                        "ZendString(interned)=4",
                        "ZendString()=3",
                        "ZendString(\u{FFFD})=2",
                        "ZendString(a)=1",
                    ],
                ]
                .map(|v| v.into_iter().map(String::from).collect::<Vec<_>>())
            )
        );
    }

    #[test]
    fn keys_yields_keys_in_both_directions() {
        let result = Embed::run(|| {
            let mut ht = ZendHashTable::new();
            ht.push(10).ok()?;
            ht.insert("k", 20).ok()?;
            ht.push(30).ok()?;
            let mut keys = ht.keys();
            let first = keys.next().map(|key| key.to_string());
            let len = keys.len();
            Some((
                ht.keys().map(|key| key.to_string()).collect::<Vec<_>>(),
                ht.keys()
                    .rev()
                    .map(|key| key.to_string())
                    .collect::<Vec<_>>(),
                first,
                len,
                keys.next_back().map(|key| key.to_string()),
                keys.next().map(|key| key.to_string()),
                keys.next().is_none(),
            ))
        });
        assert_eq!(
            result,
            Some((
                vec!["0".to_string(), "k".to_string(), "1".to_string()],
                vec!["1".to_string(), "k".to_string(), "0".to_string()],
                Some("0".to_string()),
                2,
                Some("1".to_string()),
                Some("k".to_string()),
                true,
            ))
        );
    }

    #[test]
    fn next_zval_string_key_holds_its_own_reference() {
        fn refcounts(ht: &ZendHashTable) -> Vec<(u32, bool)> {
            ht.keys()
                .filter_map(|key| match key {
                    ArrayKey::ZendString(key) => {
                        // SAFETY: `type_info` is the only field of the `u`
                        // union.
                        let type_info = unsafe { key.gc.u.type_info };
                        Some((key.gc.refcount, type_info & GC_IMMUTABLE != 0))
                    }
                    _ => None,
                })
                .collect()
        }

        let result = Embed::run(|| {
            let zv = Embed::eval("[chr(97) => 1, str_repeat('k', 3) => 2]").ok()?;
            let ht = zv.array()?;
            let before = refcounts(ht);
            let mut iter = ht.iter();
            let (first, _) = iter.next_zval()?;
            let (second, _) = iter.next_zval()?;
            let during = refcounts(ht);
            let strings = (first.string(), second.string());
            drop((first, second));
            Some((before, during, refcounts(ht), strings))
        });
        let (before, during, after, strings) = result.expect("the iteration succeeds");
        assert!(before[0].1);
        assert_eq!(before[1], (1, false));
        assert_eq!(during, [before[0], (2, false)]);
        assert_eq!(after, before);
        assert_eq!(strings, (Some("a".to_string()), Some("kkk".to_string())));
    }
}
