<?php

// @mago-expect lint:no-ini-set
ini_set('memory_limit', '16M');

assert(strlen(memory_limit_string(1 << 20)) === ( 1 << 20 ));
assert(strlen(memory_limit_binary(1 << 20)) === ( 1 << 20 ));
assert(count(memory_limit_strings(4, 1 << 10)) === 4);
assert(array_sum(memory_limit_integers(1000)) === 7000);
assert(count(memory_limit_map(4, 1 << 10)) === 4);

$table = memory_limit_table(4, 1 << 10);
assert(array_keys($table) === [0, 'key1', 1, 'key3']);
assert(strlen($table['key3']) === ( 1 << 10 ));

assert(strlen(( new MemoryLimitBox(1 << 10) )->content) === ( 1 << 10 ));
assert(memory_limit_keys('index', 8) === [8 => 1]);
assert(memory_limit_keys('entry', 8) === [8 => 1]);
assert(memory_limit_keys('string', 8) === ['key' => 1]);
assert(( new MemoryLimitEager(1 << 10) )->len() === ( 1 << 10 ));
assert(strlen(memory_limit_closure()(1 << 10)) === ( 1 << 10 ));
assert(memory_limit_call(static fn(): string => memory_limit_string(1 << 10)));
memory_limit_caught(1 << 10);
assert(memory_limit_drops() === 15);
