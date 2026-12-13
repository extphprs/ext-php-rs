<?php

foreach ([TestReadonlyProps::class, TestReadonlyFlagProps::class] as $class) {
    $object = new $class(1, 'one');
    assert($object->count === 1);
    assert($object->label === 'one');

    foreach (['count' => 2, 'label' => 'two'] as $name => $value) {
        try {
            $object->{$name} = $value;
            assert(false, "{$class}::\${$name} must not be writable");
        } catch (Exception $e) {
            assert($e->getMessage() === 'No setter available for this property.', $e->getMessage());
        }
    }
    assert($object->count === 1, 'a property of a readonly class keeps its value');
    assert($object->label === 'one', 'a property of a readonly class keeps its value');

    try {
        $object->extra = 1;
        assert(false, 'a readonly class must refuse dynamic properties');
    } catch (Error $e) {
        assert($e->getMessage() === "Cannot create dynamic property {$class}::\$extra", $e->getMessage());
    }
}

$object = new TestReadonlyProps(1, 'one');
assert($object->double === 2, 'a getter works on a readonly class');
try {
    $object->double = 4;
    assert(false, 'a getter without a setter must not be writable');
} catch (Exception $e) {
    assert($e->getMessage() === 'No setter available for this property.', $e->getMessage());
}

// A readonly PHP subclass cannot write the Rust properties either.
// @mago-expect lint:no-eval
eval(<<<'PHP'
    readonly class TestReadonlyPropsChild extends TestReadonlyProps
    {
        public function bump(): void
        {
            $this->count = 5;
        }
    }
    PHP);

$child = new TestReadonlyPropsChild(3, 'three');
try {
    $child->bump();
    assert(false, 'a subclass must not write a property of a readonly class');
} catch (Exception $e) {
    assert($e->getMessage() === 'No setter available for this property.', $e->getMessage());
}
assert($child->count === 3, 'a property of a readonly class keeps its value');
