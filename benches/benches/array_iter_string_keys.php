<?php

declare(strict_types=1);

$map = [];
for ($i = 0; $i < 1000; $i++) {
    $map['key' . $i] = $i;
}

$n = (int) $argv[1];

for ($i = 1; $i <= $n; $i++) {
    bench_array_iter_key_len($map);
}
