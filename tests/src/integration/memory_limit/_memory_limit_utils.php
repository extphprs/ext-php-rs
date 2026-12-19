<?php

function memory_limit_setup(): void
{
    // @mago-expect lint:no-ini-set
    ini_set('memory_limit', '16M');
    register_shutdown_function(static function (): void {
        $peak = memory_get_peak_usage(true);
        echo 'shutdown function ran drops=', memory_limit_drops(), " peak={$peak}\n";
    });
}
