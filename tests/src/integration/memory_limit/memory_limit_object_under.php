<?php

$value = new MemoryLimitValue();
$objects = [$value, clone $value, $value->next(), memory_limit_value()];
assert(memory_limit_live_values() === 4);

unset($objects);
assert(memory_limit_live_values() === 1);

unset($value);
assert(memory_limit_live_values() === 0);
