<?php

require __DIR__ . '/_memory_limit_objects.php';

class MemoryLimitCloneMethod extends MemoryLimitValue
{
    public function __clone()
    {
        str_repeat('c', 64 << 20);
    }
}

$value = new MemoryLimitCloneMethod();
memory_limit_fill(static fn(): MemoryLimitValue => clone $value);
