<?php

require __DIR__ . '/_memory_limit_objects.php';

class MemoryLimitChild extends MemoryLimitValue
{
    public int $number = 1;
}

$value = new MemoryLimitChild();
memory_limit_fill(static fn(): MemoryLimitValue => clone $value);
