<?php

require __DIR__ . '/_memory_limit_objects.php';

$value = new MemoryLimitValue();
memory_limit_call(static function () use ($value): void {
    memory_limit_fill(static fn(): MemoryLimitValue => clone $value);
});
