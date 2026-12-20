<?php

declare(strict_types=1);

function startupCallee(): int
{
    return 42;
}

function startupCaller(): int
{
    return startupCallee();
}

assert(observer_test_startup_outside_minit(), 'ModuleStartup::startup ran outside MINIT');
assert(startupCaller() === 42);
