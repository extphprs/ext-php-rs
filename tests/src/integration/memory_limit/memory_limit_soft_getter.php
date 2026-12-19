<?php

require __DIR__ . '/_memory_limit_utils.php';

memory_limit_setup();

$box = new MemoryLimitBox(20 << 20);
$content = $box->content;
echo "after the call\n";
