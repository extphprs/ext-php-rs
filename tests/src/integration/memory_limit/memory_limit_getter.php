<?php

require __DIR__ . '/_memory_limit_utils.php';

memory_limit_setup();

$box = new MemoryLimitBox(64 << 20);
$content = $box->content;
echo "after the call\n";
