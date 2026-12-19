<?php

require __DIR__ . '/_memory_limit_utils.php';

memory_limit_setup();

memory_limit_call(static fn(): string => memory_limit_string(64 << 20));
echo "after the call\n";
