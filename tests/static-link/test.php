<?php

declare(strict_types=1);

assert(static_link_a_name() === 'static_link_a');
assert(static_link_b_name() === 'static_link_b');

$a = new StaticLinkA();
$b = new StaticLinkB();
$a->bump();
assert($a->bump() === 2);
assert($b->bump() === 1);

foreach (['a', 'b'] as $ext) {
    $function = "static_link_{$ext}_panic";
    try {
        $function();
        throw new LogicException("{$function} did not throw");
    } catch (Error $e) {
        assert($e->getMessage() === "Rust panic: static_link_{$ext} panicked");
    }
}
