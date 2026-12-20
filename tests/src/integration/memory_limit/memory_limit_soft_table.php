<?php

require __DIR__ . '/_memory_limit_utils.php';

memory_limit_setup();

memory_limit_table(12, 1 << 20);
echo "after the call\n";
