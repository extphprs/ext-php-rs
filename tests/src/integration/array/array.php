<?php

require __DIR__ . '/../_utils.php';

// Tests sequential arrays
$array = test_array(['a', 'b', 'c', 'd']);
unset($array[2]);

assert(is_array($array));
assert(count($array) === 3);
assert(in_array('a', $array));
assert(in_array('b', $array));
assert(in_array('d', $array));

// Tests associative arrays
$assoc = test_array_assoc([
    'a' => '1',
    'b' => '2',
    'c' => '3'
]);

assert(array_key_exists('a', $assoc));
assert(array_key_exists('b', $assoc));
assert(array_key_exists('c', $assoc));
assert(in_array('1', $assoc));
assert(in_array('2', $assoc));
assert(in_array('3', $assoc));

$arrayKeys = test_array_keys();
assert($arrayKeys[-42] === 'foo');
assert($arrayKeys[0] === 'bar');
assert($arrayKeys[5] === 'baz');
assert($arrayKeys[10] === 'qux');
assert($arrayKeys['10'] === 'qux');
assert($arrayKeys['quux'] === 'quuux');

$assoc_keys = test_array_assoc_array_keys([
    'a' => '1',
    2 => '2',
    '3' => '3'
]);
assert(
    $assoc_keys === [
        'a' => '1',
        2 => '2',
        '3' => '3'
    ]
);
$assoc_keys = test_btree_map([
    'a' => '1',
    2 => '2',
    '3' => '3'
]);
assert(
    $assoc_keys === [
        2 => '2',
        '3' => '3',
        'a' => '1'
    ]
);

$assoc_keys = test_array_assoc_array_keys(['foo', 'bar', 'baz']);
assert(
    $assoc_keys === [
        0 => 'foo',
        1 => 'bar',
        2 => 'baz'
    ]
);
assert(
    test_btree_map(['foo', 'bar', 'baz']) === [
        0 => 'foo',
        1 => 'bar',
        2 => 'baz'
    ]
);

$leading_zeros = test_array_assoc_array_keys([
    '0' => 'zero',
    '00' => 'zerozero',
    '007' => 'bond'
]);

assert(array_key_exists(0, $leading_zeros), '"0" should become integer key 0');
assert($leading_zeros[0] === 'zero', 'Value at key 0 should be "zero"');

assert(array_key_exists('007', $leading_zeros), '"007" should stay as string key');
assert($leading_zeros['007'] === 'bond', 'Value at key "007" should be "bond"');

assert(array_key_exists('00', $leading_zeros), '"00" should stay as string key');
assert($leading_zeros['00'] === 'zerozero', 'Value at key "00" should be "zerozero"');

// Keys PHP keeps as strings must not be coerced to integers on the way back from Rust.
// Listed in byte order, which is the order `BTreeMap<String, _>` returns them in.
$non_canonical = [
    '+1' => 'plus one',
    '-0' => 'negative zero',
    '-01' => 'negative leading zero',
    '-1' => 'negative one',
    '1' => 'one'
];
$from_hash_map = test_array_assoc($non_canonical);
ksort($from_hash_map, SORT_STRING);
assert($from_hash_map === $non_canonical, 'HashMap<String, _> should preserve string keys');
assert(
    test_btree_map_string_keys($non_canonical) === $non_canonical,
    'BTreeMap<String, _> should preserve string keys'
);

// Test Option<&ZendHashTable> with literal array (issue #515)
// This should work without "could not be passed by reference" error
assert(test_optional_array_ref([1, 2, 3]) === 3, 'Option<&ZendHashTable> should accept literal array');
assert(test_optional_array_ref(null) === -1, 'Option<&ZendHashTable> should accept null');
$arr = ['a', 'b', 'c', 'd'];
assert(test_optional_array_ref($arr) === 4, 'Option<&ZendHashTable> should accept variable array');

// Test Option<&mut ZendHashTable> (anti-regression for issue #515)
$mut_arr = ['x', 'y'];
assert(
    test_optional_array_mut_ref($mut_arr) === 3,
    'Option<&mut ZendHashTable> should accept variable array and add element'
);
assert(array_key_exists('added_by_rust', $mut_arr), 'Rust should have added a key to the array');
assert($mut_arr['added_by_rust'] === 'value', 'Added value should be correct');
$null_arr = null;
assert(test_optional_array_mut_ref($null_arr) === -1, 'Option<&mut ZendHashTable> should accept null');
$not_an_array = 'text';
assert_type_error(fn() => test_optional_array_mut_ref($not_an_array));

// Test ZendEmptyArray - returns an empty immutable shared array
$empty = test_empty_array();
assert(is_array($empty), 'ZendEmptyArray should return an array');
assert(count($empty) === 0, 'ZendEmptyArray should return an empty array');

// Verify we can add elements to a copy (proves it's transparent to userland)
$empty[] = 'added';
assert(count($empty) === 1, 'Should be able to add elements to a copy of the empty array');
assert($empty[0] === 'added', 'Added element should be accessible');

// Test is_immutable() for normal hashtables
assert(test_hashtable_is_immutable() === false, 'Normal ZendHashTable should not be immutable');

// Test is_immutable() for empty array
assert(test_empty_array_is_immutable() === true, 'Empty array from ZendEmptyArray should be immutable');

// Test returning empty Vec (should still work)
$empty_vec = test_empty_vec();
assert(is_array($empty_vec), 'Empty Vec should return an array');
assert(count($empty_vec) === 0, 'Empty Vec should return an empty array');
$empty_vec[] = 42;
assert(count($empty_vec) === 1, 'Should be able to add elements to empty Vec result');

// Test returning empty HashMap (should still work)
$empty_hashmap = test_empty_hashmap();
assert(is_array($empty_hashmap), 'Empty HashMap should return an array');
assert(count($empty_hashmap) === 0, 'Empty HashMap should return an empty array');
$empty_hashmap['key'] = 'value';
assert(count($empty_hashmap) === 1, 'Should be able to add elements to empty HashMap result');

$empty_for_mut = [];
assert(test_array_mut_empty($empty_for_mut) === 1, '&mut ZendHashTable should work on empty array without segfault');
assert(array_key_exists('added', $empty_for_mut), 'Rust should have added a key to the empty array');
assert($empty_for_mut['added'] === 'value', 'Added value should be correct');

// get_mut mutates entries in place through a &mut ZendHashTable parameter.
$dims = ['width' => 3, 'height' => 4, 'depth' => 5];
assert(test_array_get_mut($dims) === 3, 'get_mut should not change the array length');
assert($dims['width'] === 6, 'get_mut should have doubled width');
assert($dims['height'] === 8, 'get_mut should have doubled height');
assert($dims['depth'] === 5, 'get_mut should leave untouched keys alone');

// Missing keys are a None, not a panic.
$partial = ['width' => 7];
assert(test_array_get_mut($partial) === 1, 'get_mut should tolerate missing keys');
assert($partial['width'] === 14, 'get_mut should have doubled the present key');

// get_index_mut mutates by position.
$list = [1, 2, 3];
assert(test_array_get_index_mut($list) === 3, 'get_index_mut should not change the array length');
assert($list[0] === 101, 'get_index_mut should have updated index 0');
assert($list[1] === 2, 'get_index_mut should leave other indexes alone');

$empty_list = [];
assert(test_array_get_index_mut($empty_list) === 0, 'get_index_mut should tolerate an empty array');

$fruits = ['apple' => 'green', 'banana' => 'yellow'];
assert('green' === test_array_remove($fruits, 'apple'));
assert(null === test_array_remove($fruits, 'missing'));

$colours = ['red', 'green'];
assert('red' === test_array_remove_index($colours, 0));
assert(null === test_array_remove_index($colours, 9));

$wide = test_array_wide_keys();
assert(count($wide) === 2, 'a key beyond the PHP int range must not overwrite index 0');
assert($wide[0] === 'zero');
assert($wide['4294967296'] === 'wide');

$numeric = ['4294967296' => 'wide', 0 => 'zero'];
assert('wide' === test_array_remove($numeric, '4294967296'));
assert($numeric === [0 => 'zero']);
