<?php

$list = ['a', 'b', 'c'];
assert(test_array_iter($list) === [['Long', 0, 'a'], ['Long', 1, 'b'], ['Long', 2, 'c']]);
assert(test_array_iter_rev($list) === array_reverse(test_array_iter($list)));

unset($list[1]);
assert(test_array_iter($list) === [['Long', 0, 'a'], ['Long', 2, 'c']]);
assert(test_array_iter_rev($list) === array_reverse(test_array_iter($list)));

$mixed = [5 => 'x', 'gone' => 'w', 'k' => 'y', -3 => 'z', PHP_INT_MIN => 'm'];
unset($mixed['gone']);
assert(
    test_array_iter($mixed) === [
        ['Long', 5, 'x'],
        ['ZendString', 'k', 'y'],
        ['Long', -3, 'z'],
        ['Long', PHP_INT_MIN, 'm']
    ]
);
assert(test_array_iter_rev($mixed) === array_reverse(test_array_iter($mixed)));

assert(test_array_iter(['clé' => 1, 'ключ' => 2]) === [
    ['ZendString', 'clé',  1],
    ['ZendString', 'ключ', 2]
]);

$runtimeKey = str_repeat('k', 3);
$runtime = [$runtimeKey => 1];
assert(test_array_iter($runtime) === [['ZendString', 'kkk', 1]]);

assert(test_array_iter_meet([10, 20, 30, 40, 50]) === [
    [0, 4],
    [4, 3],
    [1, 2],
    [3, 1],
    [2, 0],
    [null, 0],
    [null, 0]
]);
assert(test_array_iter_meet(['a' => 1, 'b' => 2]) === [['a', 1], ['b', 0], [null, 0], [null, 0]]);

assert(test_array_iter([]) === []);
assert(test_array_iter_rev([]) === []);
assert(test_array_iter_meet([]) === [[null, 0], [null, 0]]);

#[AllowDynamicProperties]
class IterProps
{
    public $a = 1;
    public $b = 2;
    public $c = 3;
}

$rows = [['a', 1], ['c', 3], ['d', 4]];
$expected = [$rows, array_reverse($rows), 3, 3, 1];

$unsetFirst = new IterProps();
unset($unsetFirst->b);
$unsetFirst->d = 4;
assert(test_array_iter_object_properties($unsetFirst) === $expected);

$unsetLast = new IterProps();
$unsetLast->d = 4;
unset($unsetLast->b);
assert(test_array_iter_object_properties($unsetLast) === $expected);
