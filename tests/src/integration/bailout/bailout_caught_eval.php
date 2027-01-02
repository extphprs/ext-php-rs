<?php

bailout_test_reset();

register_shutdown_function(function () {
    fwrite(STDERR, bailout_test_get_counter() . " destructor ran\n");
});

bailout_test_caught_in_eval();

fwrite(STDERR, "unreachable: PHP went on after a caught bailout\n");
