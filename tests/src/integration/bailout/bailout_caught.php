<?php

bailout_test_reset();

register_shutdown_function(function () {
    $counter = bailout_test_get_counter();
    if ($counter !== 1) {
        fwrite(STDERR, "Expected 1 destructors, got {$counter}\n");
        exit(1);
    }
});

bailout_test_caught();

fwrite(STDERR, "unreachable: PHP went on after a caught bailout\n");
exit(1);
