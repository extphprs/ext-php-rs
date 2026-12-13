<?php

function pack_u64(int ...$values): string
{
    $packed = '';
    foreach ($values as $value) {
        $packed .= pack('VV', $value, $value >> 32);
    }

    return $packed;
}

$packed = pack_u64(1, 2, 3, 4, 5);
assert(test_binary_slice_sum($packed) === 15);
assert(test_binary_slice_len($packed) === 5);

assert(test_binary_slice_len('') === 0);
assert(test_binary_slice_sum(pack_u64(PHP_INT_MAX)) === PHP_INT_MAX);

try {
    test_binary_slice_len('1234567');
    assert(false, 'a 7-byte string must be rejected, not truncated');
} catch (TypeError $e) {
}
