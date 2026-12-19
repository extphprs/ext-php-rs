<?php

require __DIR__ . '/_memory_limit_utils.php';

memory_limit_setup();

function observed(): void
{
}

$fill = str_repeat('f', 12 << 20);
observer_test_allocate('fcall', 4 << 20);
observed();
echo "after the call\n";
