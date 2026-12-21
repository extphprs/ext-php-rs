use std::iter::{DoubleEndedIterator, ExactSizeIterator, Iterator};
#[cfg(php82)]
use std::ptr;

use super::{ArrayKey, ZendHashTable};
use crate::boxed::ZBox;
use crate::{
    ffi::{Bucket, GC_IMMUTABLE, zend_ulong},
    types::{ZendStr, Zval},
};

/// Immutable iterator upon a reference to a hashtable.
///
/// It walks the slots of the table from both ends and skips the holes that
/// removed elements leave.
pub struct Iter<'a> {
    ht: &'a ZendHashTable,
    front: u32,
    back: u32,
    remaining: usize,
}

/// A live slot of a table borrowed for `'a`.
struct Slot<'a> {
    h: zend_ulong,
    // Safety invariant: `key` is null, or points to a live `zend_string` that
    // the table holds a reference to for `'a`.
    key: *mut ZendStr,
    value: &'a Zval,
}

impl<'a> Slot<'a> {
    #[inline]
    fn key(&self) -> ArrayKey<'a> {
        if self.key.is_null() {
            return ArrayKey::Long(self.h.cast_signed());
        }
        // SAFETY: `key` is non-null, so by its invariant it points to a live,
        // aligned `zend_string` that the table keeps alive for `'a`.
        ArrayKey::ZendString(unsafe { &*self.key })
    }

    fn key_zval(&self) -> Zval {
        let mut zv = Zval::new();
        if self.key.is_null() {
            zv.set_long(self.h.cast_signed());
            return zv;
        }
        // SAFETY: `key` is non-null, so by its invariant it points to a live,
        // aligned `zend_string`, and `gc.u.type_info` (the only field of the
        // `u` union) and `gc.refcount` are in bounds. As `ZVAL_STR_COPY` does,
        // a string without `GC_IMMUTABLE` gets one more reference, and an
        // immutable string is never released. So the `ZBox` owns one
        // reference, which `set_zend_string` moves into `zv`.
        unsafe {
            if (*self.key).gc.u.type_info & GC_IMMUTABLE == 0 {
                (*self.key).gc.refcount += 1;
            }
            zv.set_zend_string(ZBox::from_raw(self.key));
        }
        zv
    }

    #[inline]
    fn live(self) -> Option<Self> {
        let value = self.value.indirect().unwrap_or(self.value);
        if value.is_undef() {
            return None;
        }
        Some(Slot { value, ..self })
    }
}

impl<'a> Iter<'a> {
    /// Creates a new iterator over a hashtable.
    ///
    /// # Parameters
    ///
    /// * `ht` - The hashtable to iterate.
    #[inline]
    #[must_use]
    pub fn new(ht: &'a ZendHashTable) -> Self {
        Self {
            ht,
            front: 0,
            back: ht.nNumUsed,
            remaining: ht.len(),
        }
    }

    /// Advances the iterator and returns the next key-value pair, with the key
    /// as an owned [`Zval`].
    ///
    /// A string key holds its own reference to the key string of the table,
    /// so dropping the key [`Zval`] releases only that reference.
    ///
    /// Returns `None` when iteration is finished.
    pub fn next_zval(&mut self) -> Option<(Zval, &'a Zval)> {
        self.next_slot().map(|slot| (slot.key_zval(), slot.value))
    }

    /// Reads slot `idx` as `ZEND_HASH_FOREACH(ht, 1)` does. Returns `None` for
    /// a hole, and for an index at or past `nNumUsed`.
    #[inline]
    fn slot(&self, idx: u32) -> Option<Slot<'a>> {
        let ht: &'a ZendHashTable = self.ht;
        if idx >= ht.nNumUsed {
            return None;
        }
        let i = idx as usize;

        #[cfg(php82)]
        if ht.is_packed() {
            // SAFETY: on PHP 8.2+, a packed table stores an array of zvals at
            // `arPacked`, and every view of the union is a pointer
            // (https://github.com/php/php-src/blob/d7edfa9140f/Zend/zend_types.h#L407-L411).
            // Bounds, initialization and lifetime hold as for the bucket read
            // below.
            let value: &'a Zval = unsafe { &*ht.__bindgen_anon_1.arPacked.add(i) };
            return Slot {
                h: zend_ulong::from(idx),
                key: ptr::null_mut(),
                value,
            }
            .live();
        }

        #[cfg(php82)]
        // SAFETY: `u.flags` says the table is not packed, so the union holds
        // `arData`, and every view of it is a pointer.
        let buckets = unsafe { ht.__bindgen_anon_1.arData };
        #[cfg(not(php82))]
        let buckets = ht.arData;

        // SAFETY: `buckets` points to the bucket array of the table. On PHP
        // 8.1 every table uses buckets, and a packed bucket has a null key and
        // `h == idx`
        // (https://github.com/php/php-src/blob/381ba9f5d0e/Zend/zend_types.h#L361-L381).
        // The block holds `nTableSize` slots and `i < nNumUsed <= nTableSize`,
        // so `add(i)` stays in it. Zend initializes the slots `0..nNumUsed` and
        // marks a removed one `IS_UNDEF`
        // (https://github.com/php/php-src/blob/d7edfa9140f/Zend/zend_hash.h#L1087-L1111).
        // `ht` is borrowed for `'a`, so Zend does not change or free the block
        // or the key strings for `'a`. A bucket key is null or a `zend_string`
        // that the table holds a reference to, which is the `Slot::key`
        // invariant.
        let bucket: &'a Bucket = unsafe { &*buckets.add(i) };
        Slot {
            h: bucket.h,
            key: bucket.key,
            value: &bucket.val,
        }
        .live()
    }

    #[inline]
    fn next_slot(&mut self) -> Option<Slot<'a>> {
        let end = self.back.min(self.ht.nNumUsed);
        while self.front < end {
            let idx = self.front;
            self.front += 1;
            if let Some(slot) = self.slot(idx) {
                self.remaining = self.remaining.saturating_sub(1);
                return Some(slot);
            }
        }
        None
    }

    #[inline]
    fn next_back_slot(&mut self) -> Option<Slot<'a>> {
        self.back = self.back.min(self.ht.nNumUsed);
        while self.front < self.back {
            self.back -= 1;
            if let Some(slot) = self.slot(self.back) {
                self.remaining = self.remaining.saturating_sub(1);
                return Some(slot);
            }
        }
        None
    }
}

impl<'a> IntoIterator for &'a ZendHashTable {
    type Item = (ArrayKey<'a>, &'a Zval);
    type IntoIter = Iter<'a>;

    /// Returns an iterator over the key(s) and value contained inside the
    /// hashtable.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use ext_php_rs::types::ZendHashTable;
    ///
    /// let mut ht = ZendHashTable::new();
    ///
    /// for (key, val) in ht.iter() {
    /// //   ^ Index if inserted at an index.
    /// //        ^ Optional string key, if inserted like a hashtable.
    /// //             ^ Inserted value.
    ///
    ///     dbg!(key, val);
    /// }
    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        Iter::new(self)
    }
}

impl<'a> Iterator for Iter<'a> {
    type Item = (ArrayKey<'a>, &'a Zval);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.next_slot().map(|slot| (slot.key(), slot.value))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }

    fn count(self) -> usize
    where
        Self: Sized,
    {
        self.remaining
    }
}

impl ExactSizeIterator for Iter<'_> {}

impl DoubleEndedIterator for Iter<'_> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        self.next_back_slot().map(|slot| (slot.key(), slot.value))
    }
}

/// Immutable iterator which iterates over the values of the hashtable, as it
/// was a set or list.
pub struct Values<'a>(Iter<'a>);

impl<'a> Values<'a> {
    /// Creates a new iterator over a hashtables values.
    ///
    /// # Parameters
    ///
    /// * `ht` - The hashtable to iterate.
    #[must_use]
    pub fn new(ht: &'a ZendHashTable) -> Self {
        Self(Iter::new(ht))
    }
}

impl<'a> Iterator for Values<'a> {
    type Item = &'a Zval;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next_slot().map(|slot| slot.value)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }

    fn count(self) -> usize
    where
        Self: Sized,
    {
        self.0.count()
    }
}

impl ExactSizeIterator for Values<'_> {}

impl DoubleEndedIterator for Values<'_> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        self.0.next_back_slot().map(|slot| slot.value)
    }
}

/// Immutable iterator over the keys of a hashtable.
pub struct Keys<'a>(Iter<'a>);

impl<'a> Keys<'a> {
    /// Creates a new iterator over the keys of a hashtable.
    ///
    /// # Parameters
    ///
    /// * `ht` - The hashtable to iterate.
    #[must_use]
    pub fn new(ht: &'a ZendHashTable) -> Self {
        Self(Iter::new(ht))
    }
}

impl<'a> Iterator for Keys<'a> {
    type Item = ArrayKey<'a>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next_slot().map(|slot| slot.key())
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }

    fn count(self) -> usize
    where
        Self: Sized,
    {
        self.0.count()
    }
}

impl ExactSizeIterator for Keys<'_> {}

impl DoubleEndedIterator for Keys<'_> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        self.0.next_back_slot().map(|slot| slot.key())
    }
}

impl FromIterator<Zval> for ZBox<ZendHashTable> {
    fn from_iter<T: IntoIterator<Item = Zval>>(iter: T) -> Self {
        let mut ht = ZendHashTable::new();
        for item in iter {
            // Inserting a zval cannot fail, as `push` only returns `Err` if converting
            // `val` to a zval fails.
            let _ = ht.push(item);
        }
        ht
    }
}

impl FromIterator<(i64, Zval)> for ZBox<ZendHashTable> {
    fn from_iter<T: IntoIterator<Item = (i64, Zval)>>(iter: T) -> Self {
        let mut ht = ZendHashTable::new();
        for (key, val) in iter {
            // Inserting a zval cannot fail, as `push` only returns `Err` if converting
            // `val` to a zval fails.
            let _ = ht.insert(key, val);
        }
        ht
    }
}

impl<'a> FromIterator<(&'a str, Zval)> for ZBox<ZendHashTable> {
    fn from_iter<T: IntoIterator<Item = (&'a str, Zval)>>(iter: T) -> Self {
        let mut ht = ZendHashTable::new();
        for (key, val) in iter {
            // Inserting a zval cannot fail, as `push` only returns `Err` if converting
            // `val` to a zval fails.
            let _ = ht.insert(key, val);
        }
        ht
    }
}
