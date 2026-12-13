use std::collections::{BTreeMap, HashMap};

use ext_php_rs::{
    convert::IntoZval,
    ffi::HashTable,
    php_function,
    prelude::ModuleBuilder,
    types::{ArrayKey, ZendEmptyArray, ZendHashTable, ZendLong, Zval},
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
}

#[cfg(test)]
mod tests {
    #[test]
    fn array_works() {
        assert!(crate::integration::test::run_php("array/array.php"));
    }

    #[test]
    #[cfg(feature = "embed")]
    fn array_works_embed() {
        crate::integration::test::run_php_embed("array/array.php");
    }
}
