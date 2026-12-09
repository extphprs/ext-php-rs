<?php

$kind = null;

register_shutdown_function(static function () use (&$kind): void {
    fwrite(STDERR, 'kind: ' . var_export($kind, true) . PHP_EOL);
});

call_quietly(static function () use (&$kind): void {
    pending_exit_kind(static fn() => exit(0), $kind);
});

fwrite(STDERR, 'after exit' . PHP_EOL);
