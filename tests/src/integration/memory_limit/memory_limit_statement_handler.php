<?php

require __DIR__ . '/_memory_limit_utils.php';

memory_limit_setup();

$fill = str_repeat('f', 12 << 20);
observer_test_allocate('statement', 4 << 20);
memory_limit_drops();
echo "after the call\n";
