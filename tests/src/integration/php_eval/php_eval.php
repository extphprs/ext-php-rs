<?php

function keeps_its_locals(): int
{
    $count = 1;
    $executed = test_php_eval_execute('<?php $count = "changed";');
    assert($executed);

    return $count;
}

assert(keeps_its_locals() === 1, 'Embedded code must not change a local of the calling function');

$top = 1;
$executed = test_php_eval_execute('<?php $top = "changed";');
assert($executed);
assert($top === 1, 'Embedded code must not change a variable of the calling script');

$executed = test_php_eval_execute('<?php $kept = 1;');

assert($executed);
$executed = test_php_eval_execute('<?php $GLOBALS["kept_is_set"] = isset($kept);');
assert($executed);
assert($kept_is_set === false, 'A variable of embedded code must end with the call');
assert(!isset($kept), 'A variable of embedded code must not reach the calling script');

function exports_a_global(): void
{
    $executed = test_php_eval_execute('<?php $GLOBALS["exported"] = 42;');
    assert($executed);
}

exports_a_global();
assert($exported === 42, 'Embedded code must export a value through $GLOBALS');

final class PhpEvalCaller
{
    public function run(): void
    {
        $executed = test_php_eval_execute('<?php $GLOBALS["caller_class"] = $this::class;');
        assert($executed);
    }
}

( new PhpEvalCaller() )->run();
assert($caller_class === PhpEvalCaller::class, 'Embedded code must see $this of the caller');

final class PhpEvalProbe
{
    public static int $destroyed = 0;

    public function __destruct()
    {
        self::$destroyed++;
    }
}

function destroys_embedded_variables(): int
{
    $executed = test_php_eval_execute('<?php $probe = new PhpEvalProbe();');
    assert($executed);

    return PhpEvalProbe::$destroyed;
}

assert(destroys_embedded_variables() === 1, 'A variable of embedded code must be destroyed when the call returns');

final class PhpEvalThrowingProbe
{
    public function __destruct()
    {
        throw new RuntimeException('from destructor');
    }
}

try {
    test_php_eval_execute('<?php $probe = new PhpEvalThrowingProbe();');
    assert(false, 'The exception of the destructor must reach the caller');
} catch (RuntimeException $e) {
    assert($e->getMessage() === 'from destructor');
}

$fiber = new Fiber(static function (): string {
    $local = 'fiber';
    $executed = test_php_eval_execute('<?php $local = Fiber::suspend("suspended");');
    assert($executed);

    return $local;
});

$suspended = $fiber->start();
assert($suspended === 'suspended');
$fiber->resume('resumed');
assert($fiber->getReturn() === 'fiber', 'Embedded code must not change a local of the calling fiber');

$executed = array_map('test_php_eval_execute', ['<?php $top = "changed";']);
assert($executed === [true]);
assert($top === 1, 'Embedded code called by an internal function must not change the calling script');
