<?php

declare(strict_types=1);

$list = range(1, 1000);

$n = (int) $argv[1];

for ($i = 1; $i <= $n; $i++) {
    bench_array_values_sum($list);
}
