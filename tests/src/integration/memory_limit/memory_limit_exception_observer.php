<?php

require __DIR__ . '/_memory_limit_utils.php';

memory_limit_setup();

$fill = str_repeat('f', 12 << 20);
observer_test_allocate('exception', 4 << 20);
try {
    throw new RuntimeException('exception at the limit');
} catch (RuntimeException) {
    echo "caught the exception\n";
}
echo "after the call\n";
