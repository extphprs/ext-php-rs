<?php

class LookupProps
{
    public $a = 1;
    public $b = 2;
    public $c = 3;
}

$object = new LookupProps();
unset($object->b);

assert(test_array_object_property_lookups($object) === [false, false, 1, 10, true]);
assert($object->a === 10);
assert($object->b === 20);
assert($object->c === 30);
assert(get_object_vars($object) === ['a' => 10, 'b' => 20, 'c' => 30]);
