<?php

function interrupted(): string
{
    request_interrupt_taking_exception();
    $sum = 0;
    for ($i = 0; $i < 3; $i++) {
        $sum += $i;
    }

    return "finished {$sum}";
}

$result = interrupted();
assert('finished 3' === $result, var_export($result, true));
