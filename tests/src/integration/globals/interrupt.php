<?php

function spin(): int
{
    $sum = 0;
    for ($i = 0; $i < 3; $i++) {
        $sum += $i;
    }

    return $sum;
}

test_interrupt_install_counter();

test_interrupt_request(true);
spin();
assert(0 === test_interrupt_count(), 'a cancelled interrupt should not fire');

test_interrupt_request(false);
spin();
assert(1 === test_interrupt_count(), 'a requested interrupt should fire once');
