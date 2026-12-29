<?php

require __DIR__ . '/_memory_limit_objects.php';

memory_limit_fill(static fn(): MemoryLimitValue => new MemoryLimitValue());
