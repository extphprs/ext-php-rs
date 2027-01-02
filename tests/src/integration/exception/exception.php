<?php

require __DIR__ . '/../_utils.php';

final class PhpSubException extends \Test\TestNewException
{
}

function assert_same_origin(\Throwable $expected, \Throwable $actual): void
{
    assert($expected->getFile() === $actual->getFile(), $actual->getFile());
    assert($expected->getLine() === $actual->getLine(), (string) $actual->getLine());
    assert($expected->getTrace() === $actual->getTrace(), $actual->getTraceAsString());
}

function new_exceptions(): array
{
    return [new \Exception(), new \Test\TestNewException(), new PhpSubException()];
}

final class DestructedException extends \Exception
{
    public static bool $destroyed = false;

    public function __destruct()
    {
        self::$destroyed = true;
    }
}

assert_exception_thrown(fn() => throw_default_exception(), \Exception::class);

try {
    throw_custom_exception();
} catch (\Throwable $e) {
    // Check if object is initiated
    assert($e instanceof \Test\TestException);
    assert('Not good custom!' === $e->getMessage());
}

try {
    $line = __LINE__ + 1;
    throw_custom_exception();
    assert(false, 'throw_custom_exception should throw');
} catch (\Test\TestException $e) {
    assert(__FILE__ === $e->getFile(), $e->getFile());
    assert($line === $e->getLine(), (string) $e->getLine());
    assert(1 === count($e->getTrace()), $e->getTraceAsString());
    assert('throw_custom_exception' === $e->getTrace()[0]['function'], $e->getTraceAsString());
}

[$php, $rust, $sub] = new_exceptions();
assert('new_exceptions' === $php->getTrace()[0]['function'], $php->getTraceAsString());
assert_same_origin($php, $rust);
assert_same_origin($php, $sub);

$line = __LINE__ + 1;
$made = make_custom_exception();
assert(__FILE__ === $made->getFile(), $made->getFile());
assert($line === $made->getLine(), (string) $made->getLine());
assert('make_custom_exception' === $made->getTrace()[0]['function'], $made->getTraceAsString());

$line = __LINE__ + 1;
$made = make_message_exception();
assert('from Rust' === $made->getMessage(), $made->getMessage());
assert($line === $made->getLine(), (string) $made->getLine());

// @mago-expect lint:no-ini-set
ini_set('zend.exception_ignore_args', '0');

try {
    $line = __LINE__ + 1;
    throw_custom_error('with args');
    assert(false, 'throw_custom_error should throw');
} catch (\Test\TestError $e) {
    assert(__FILE__ === $e->getFile(), $e->getFile());
    assert($line === $e->getLine(), (string) $e->getLine());
    assert(['with args'] === $e->getTrace()[0]['args'], $e->getTraceAsString());
}

// @mago-expect lint:no-ini-set
ini_set('zend.exception_ignore_args', '1');

try {
    throw_custom_error('without args');
    assert(false, 'throw_custom_error should throw');
} catch (\Test\TestError $e) {
    assert(!array_key_exists('args', $e->getTrace()[0]), $e->getTraceAsString());
}

try {
    call_throwing_callable(function () {
        throw new \LogicException('boom');
    });
    assert(false, 'the original exception should have propagated');
} catch (\Throwable $e) {
    assert($e instanceof \LogicException, get_class($e));
    assert('boom' === $e->getMessage(), $e->getMessage());
    assert(__FILE__ === $e->getFile(), $e->getFile());
    assert(
        '{closure}' === $e->getTrace()[0]['function'] || str_contains($e->getTrace()[0]['function'], 'closure'),
        $e->getTrace()[0]['function']
    );
}

try {
    throw_over_pending_exception(function () {
        throw new \RangeException('first');
    });
    assert(false, 'the pending exception should have propagated');
} catch (\Throwable $e) {
    assert($e instanceof \RangeException, get_class($e));
    assert('first' === $e->getMessage(), $e->getMessage());
}

assert(call_quietly(static fn() => 1) === true);
assert(call_quietly(static fn() => throw new \LogicException('quiet')) === false);
assert(call_quietly(static fn() => throw new DestructedException()) === false);
assert(DestructedException::$destroyed, 'clear_exception should release the exception');

$kind = null;
pending_exit_kind(static fn() => null, $kind);
assert('none' === $kind, (string) $kind);

try {
    pending_exit_kind(static fn() => throw new \RuntimeException('kept'), $kind);
    assert(false, 'the exception should have propagated');
} catch (\RuntimeException $e) {
    assert('kept' === $e->getMessage(), $e->getMessage());
}
assert('exception' === $kind, (string) $kind);

$fiber = new \Fiber(static function () use (&$kind): void {
    pending_exit_kind(\Fiber::suspend(...), $kind);
});
$fiber->start();
$fiber = null;
assert('graceful' === $kind, (string) $kind);

try {
    throw_non_object();
    assert(false, 'throwing a non-object should have failed');
} catch (\Throwable $e) {
    assert('an object was expected' === $e->getMessage(), $e->getMessage());
}

try {
    throw_interface_class();
    assert(false, 'an Error should have been thrown instead of the interface');
} catch (\Throwable $e) {
    assert(get_class($e) === \Error::class, get_class($e));
    assert(str_contains($e->getMessage(), 'cannot throw Throwable'), $e->getMessage());
    assert(str_contains($e->getMessage(), 'original message: cannot instantiate'), $e->getMessage());
}

try {
    throw_nul_message();
    assert(false, 'an Error should have been thrown instead of the NUL message');
} catch (\Throwable $e) {
    assert(get_class($e) === \Error::class, get_class($e));
    assert(str_contains($e->getMessage(), 'original message: before\\0after'), $e->getMessage());
}

if (PHP_VERSION_ID >= 80_400) {
    // @mago-expect lint:no-eval
    eval(<<<'PHP'
        final class HookedPhpException extends \Exception
        {
            protected string $file {
                set(string $value) {
                    $this->file = 'hooked:' . $value;
                }
            }
        }

        final class HookedRustException extends \Test\TestNewException
        {
            protected string $file {
                set(string $value) {
                    $this->file = 'hooked:' . $value;
                }
            }
        }
        PHP);

    $php = new HookedPhpException();
    $rust = new HookedRustException();
    assert('hooked:' . __FILE__ === $php->getFile(), $php->getFile());
    assert($php->getFile() === $rust->getFile(), $rust->getFile());
}

try {
    run_throwing_embedded_code();
    assert(false, 'the exception of the embedded code should reach the PHP caller');
} catch (\RuntimeException $e) {
    assert($e->getMessage() === 'from embedded code', $e->getMessage());
}

// `#[php(sensitive(...))]` marks parameters `#[\SensitiveParameter]`, so traces hide their values.
if (PHP_VERSION_ID >= 80_200) {
    // Production php.ini drops trace arguments, which this checks.
    // @mago-expect lint:no-ini-set
    ini_set('zend.exception_ignore_args', '0');

    try {
        throw_with_password('admin', 'hunter2');
        assert(false, 'throw_with_password should throw');
    } catch (\Exception $e) {
        $args = $e->getTrace()[0]['args'];
        assert($args[0] === 'admin', 'An unmarked argument is kept');
        assert($args[1] instanceof \SensitiveParameterValue, 'A sensitive function argument is hidden');
        assert($args[1]->getValue() === 'hunter2');
        assert(!str_contains($e->getTraceAsString(), 'hunter2'), $e->getTraceAsString());
    }

    try {
        new Test\TestCredentials('s3cret');
        assert(false, 'the constructor should throw');
    } catch (\Exception $e) {
        $args = $e->getTrace()[0]['args'];
        assert($args[0] instanceof \SensitiveParameterValue, 'A sensitive method argument is hidden');
        assert(!str_contains($e->getTraceAsString(), 's3cret'), $e->getTraceAsString());
    }

    $parameters = ( new \ReflectionMethod(Test\TestCredentials::class, '__construct') )->getParameters();
    assert($parameters[0]->getAttributes(\SensitiveParameter::class) !== [], 'Reflection sees the attribute');
}
