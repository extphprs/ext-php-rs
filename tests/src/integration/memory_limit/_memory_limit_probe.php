<?php

// @mago-expect lint:no-ini-set
ini_set('memory_limit', '16M');
register_shutdown_function(static function (): void {
    echo ini_get('memory_hard_limit_percent') === false ? "engine=bailout\n" : "engine=fallible\n";
});

str_repeat('p', 64 << 20);
