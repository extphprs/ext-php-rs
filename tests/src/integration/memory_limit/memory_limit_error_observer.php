<?php

require __DIR__ . '/_memory_limit_utils.php';

memory_limit_setup();

$fill = str_repeat('f', 12 << 20);
observer_test_allocate('error', 4 << 20);
trigger_error('warning at the limit', E_USER_WARNING);
echo "after the call\n";
