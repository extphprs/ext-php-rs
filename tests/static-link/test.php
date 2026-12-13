<?php

declare(strict_types=1);

$exts = ['a', 'b', 'c', 'd'];

foreach ($exts as $ext) {
    $function = "static_link_{$ext}_name";
    assert($function() === "static_link_{$ext}");
}

$a = new StaticLinkA();
$b = new StaticLinkB();
$c = new StaticLinkC();
$d = new StaticLinkD();
$a->bump();
assert($a->bump() === 2);
assert($b->bump() === 1);
assert($c->bump() === 1);
assert($d->bump() === 1);

foreach ($exts as $ext) {
    $function = "static_link_{$ext}_panic";
    try {
        $function();
        throw new LogicException("{$function} did not throw");
    } catch (Error $e) {
        assert($e->getMessage() === "Rust panic: static_link_{$ext} panicked");
    }
}
