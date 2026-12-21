use std::{
    collections::{BTreeMap, HashMap},
    ptr,
};

use ext_php_rs::{
    convert::IntoZval,
    ffi::{HashTable, zend_std_get_properties},
    php_function,
    prelude::ModuleBuilder,
    types::{ArrayKey, Entry, ZendEmptyArray, ZendHashTable, ZendLong, ZendObject, ZendStr, Zval},
    wrap_function,
};

#[php_function]
pub fn test_array(a: Vec<String>) -> Vec<String> {
    a
}

#[php_function]
pub fn test_array_assoc(a: HashMap<String, String>) -> HashMap<String, String> {
    a
}

#[php_function]
pub fn test_array_assoc_array_keys(a: Vec<(ArrayKey, String)>) -> Vec<(ArrayKey, String)> {
    a
}

#[php_function]
pub fn test_btree_map(a: BTreeMap<ArrayKey, String>) -> BTreeMap<ArrayKey, String> {
    a
}

#[php_function]
pub fn test_btree_map_string_keys(a: BTreeMap<String, String>) -> BTreeMap<String, String> {
    a
}

#[php_function]
pub fn test_array_keys() -> Zval {
    let mut ht = HashTable::new();
    ht.insert(-42, "foo").unwrap();
    ht.insert(0, "bar").unwrap();
    ht.insert(5, "baz").unwrap();
    ht.insert("10", "qux").unwrap();
    ht.insert("quux", "quuux").unwrap();

    ht.into_zval(false).unwrap()
}

#[php_function]
pub fn test_array_wide_keys() -> Zval {
    let mut ht = HashTable::new();
    ht.insert(0, "zero").unwrap();
    ht.insert(1_i64 << 32, "wide").unwrap();

    ht.into_zval(false).unwrap()
}

/// Test that `Option<&ZendHashTable>` can accept literal arrays (issue #515)
#[php_function]
pub fn test_optional_array_ref(arr: Option<&ZendHashTable>) -> i64 {
    arr.map_or(-1, |ht| i64::try_from(ht.len()).unwrap_or(i64::MAX))
}

/// Test that `Option<&mut ZendHashTable>` works correctly (anti-regression for
/// issue #515)
#[php_function]
pub fn test_optional_array_mut_ref(arr: Option<&mut ZendHashTable>) -> i64 {
    match arr {
        Some(ht) => {
            // Add an element to verify mutation works
            ht.insert("added_by_rust", "value").ok();
            i64::try_from(ht.len()).unwrap_or(i64::MAX)
        }
        None => -1,
    }
}

/// Test returning an empty immutable array using `ZendEmptyArray`
#[php_function]
pub fn test_empty_array() -> ZendEmptyArray {
    ZendEmptyArray
}

/// Test that a normal `ZendHashTable` is not immutable
#[php_function]
pub fn test_hashtable_is_immutable() -> bool {
    let ht = ZendHashTable::new();
    ht.is_immutable()
}

/// Test that the empty array from `ZendEmptyArray` is immutable
#[php_function]
pub fn test_empty_array_is_immutable() -> bool {
    ZendEmptyArray.as_hashtable().is_immutable()
}

/// Test that returning an empty `Vec` still works (should allocate a new array)
#[php_function]
pub fn test_empty_vec() -> Vec<i32> {
    Vec::new()
}

/// Test that returning an empty `HashMap` still works (should allocate a new array)
#[php_function]
pub fn test_empty_hashmap() -> HashMap<String, String> {
    HashMap::new()
}

#[php_function]
pub fn test_array_mut_empty(arr: &mut ZendHashTable) -> i64 {
    arr.insert("added", "value").ok();
    i64::try_from(arr.len()).unwrap_or(i64::MAX)
}

#[php_function]
pub fn test_array_get_mut(arr: &mut ZendHashTable) -> i64 {
    for key in ["width", "height"] {
        if let Some(zv) = arr.get_mut(key)
            && let Some(value) = zv.long()
        {
            zv.set_long(value * 2);
        }
    }

    i64::try_from(arr.len()).unwrap_or(i64::MAX)
}

#[php_function]
pub fn test_array_get_index_mut(arr: &mut ZendHashTable) -> i64 {
    if let Some(zv) = arr.get_index_mut(0)
        && let Some(value) = zv.long()
    {
        zv.set_long(value + 100);
    }

    i64::try_from(arr.len()).unwrap_or(i64::MAX)
}

#[php_function]
pub fn test_array_remove(a: &mut ZendHashTable, key: String) -> Option<Zval> {
    a.remove(key.as_str())
}

#[php_function]
pub fn test_array_remove_index(a: &mut ZendHashTable, index: ZendLong) -> Option<Zval> {
    a.remove_index(index)
}

fn key_zval(key: &ArrayKey<'_>) -> Zval {
    match key {
        ArrayKey::Long(index) => index.into_zval(false),
        _ => key.to_string().into_zval(false),
    }
    .unwrap()
}

fn entry_row((key, value): (ArrayKey<'_>, &Zval)) -> Vec<Zval> {
    let variant = match key {
        ArrayKey::Long(_) => "Long",
        ArrayKey::String(_) => "String",
        ArrayKey::Str(_) => "Str",
        ArrayKey::ZendString(_) => "ZendString",
    };
    vec![
        variant.into_zval(false).unwrap(),
        key_zval(&key),
        value.shallow_clone(),
    ]
}

#[php_function]
pub fn test_array_iter(a: &ZendHashTable) -> Vec<Vec<Zval>> {
    a.iter().map(entry_row).collect()
}

#[php_function]
pub fn test_array_iter_rev(a: &ZendHashTable) -> Vec<Vec<Zval>> {
    a.iter().rev().map(entry_row).collect()
}

#[php_function]
pub fn test_array_iter_meet(a: &ZendHashTable) -> Vec<Vec<Zval>> {
    let mut iter = a.iter();
    (0..a.len() + 2)
        .map(|step| {
            let item = if step % 2 == 0 {
                iter.next()
            } else {
                iter.next_back()
            };
            let key = item.map_or_else(Zval::null, |(key, _)| key_zval(&key));
            vec![key, iter.len().into_zval(false).unwrap()]
        })
        .collect()
}

#[php_function]
pub fn test_array_iter_object_properties(object: &ZendObject) -> Vec<Zval> {
    let properties = object.get_properties().unwrap();
    let rows = |iter: &mut dyn Iterator<Item = (ArrayKey<'_>, &Zval)>| {
        iter.map(|(key, value)| vec![key_zval(&key), value.long().into_zval(false).unwrap()])
            .collect::<Vec<_>>()
            .into_zval(false)
            .unwrap()
    };
    let mut iter = properties.iter();
    let before = iter.len();
    iter.next();
    iter.next_back();
    vec![
        rows(&mut properties.iter()),
        rows(&mut properties.iter().rev()),
        properties.len().into_zval(false).unwrap(),
        before.into_zval(false).unwrap(),
        iter.len().into_zval(false).unwrap(),
    ]
}

pub fn build_module(builder: ModuleBuilder) -> ModuleBuilder {
    builder
        .function(wrap_function!(test_array))
        .function(wrap_function!(test_array_remove))
        .function(wrap_function!(test_array_remove_index))
        .function(wrap_function!(test_array_assoc))
        .function(wrap_function!(test_array_assoc_array_keys))
        .function(wrap_function!(test_btree_map))
        .function(wrap_function!(test_btree_map_string_keys))
        .function(wrap_function!(test_array_keys))
        .function(wrap_function!(test_array_wide_keys))
        .function(wrap_function!(test_optional_array_ref))
        .function(wrap_function!(test_optional_array_mut_ref))
        .function(wrap_function!(test_empty_array))
        .function(wrap_function!(test_hashtable_is_immutable))
        .function(wrap_function!(test_empty_array_is_immutable))
        .function(wrap_function!(test_empty_vec))
        .function(wrap_function!(test_empty_hashmap))
        .function(wrap_function!(test_array_mut_empty))
        .function(wrap_function!(test_array_get_mut))
        .function(wrap_function!(test_array_get_index_mut))
        .function(wrap_function!(test_array_iter))
        .function(wrap_function!(test_array_iter_rev))
        .function(wrap_function!(test_array_iter_meet))
        .function(wrap_function!(test_array_iter_object_properties))
        .function(wrap_function!(test_array_object_property_lookups))
}

#[php_function]
pub fn test_array_object_property_lookups(object: &mut ZendObject) -> Vec<Zval> {
    // SAFETY: `object` is a live object that PHP lends for this call.
    // `zend_std_get_properties` returns its property table, which the object
    // owns and keeps alive for the call, and no other reference to the table
    // exists while `properties` is used.
    let properties = unsafe { &mut *zend_std_get_properties(ptr::from_mut(object)) };
    let has_b = properties.has_key(&ArrayKey::from("b"));
    let get_b = properties.get("b").is_some();
    let get_a = properties.get("a").and_then(Zval::long);
    if let Some(a) = properties.get_mut("a") {
        a.set_long(10);
    }
    let occupied_a = match properties.entry("a") {
        Entry::Occupied(entry) => entry.get().and_then(Zval::long),
        Entry::Vacant(_) => None,
    };
    let vacant_b = matches!(properties.entry("b"), Entry::Vacant(_));
    properties.entry("b").or_insert(20).unwrap();
    properties.insert(&ZendStr::new("c", false), 30).unwrap();
    vec![
        has_b.into_zval(false).unwrap(),
        get_b.into_zval(false).unwrap(),
        get_a.into_zval(false).unwrap(),
        occupied_a.into_zval(false).unwrap(),
        vacant_b.into_zval(false).unwrap(),
    ]
}

#[cfg(test)]
mod tests {
    #[test]
    fn array_works() {
        assert!(crate::integration::test::run_php("array/array.php"));
    }

    #[test]
    fn array_iter_works() {
        assert!(crate::integration::test::run_php("array/iter.php"));
    }

    #[test]
    fn array_object_property_lookups_work() {
        assert!(crate::integration::test::run_php("array/properties.php"));
    }

    #[test]
    #[cfg(feature = "embed")]
    fn array_works_embed() {
        crate::integration::test::run_php_embed("array/array.php");
    }
}
