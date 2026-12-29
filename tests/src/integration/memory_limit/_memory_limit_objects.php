<?php

/**
 * Creates objects until the next one does not fit in the limit. The array has
 * its size from the start, so only the objects allocate memory.
 */
function memory_limit_fill(callable $create): void
{
    // @mago-expect lint:no-global
    global $objects;

    // @mago-expect lint:no-ini-set
    ini_set('memory_limit', '16M');
    $objects = new SplFixedArray(400_000);
    $before = memory_limit_live_values();
    register_shutdown_function(static function () use ($before): void {
        // @mago-expect lint:no-global
        global $objects;

        $objects = null;
        echo 'values left=', memory_limit_live_values() - $before, "\n";
    });

    for ($i = 0; $i < 400_000; $i++) {
        $objects[$i] = $create();
    }
    echo "after the loop\n";
}
