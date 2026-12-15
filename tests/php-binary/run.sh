#!/usr/bin/env bash
# Usage: tests/php-binary/run.sh
# Builds a binary that links PHP statically, runs it, and checks that it does
# not load a PHP shared library. Then builds the calendar and zend_test
# extensions as shared libraries with the phpize of that PHP, and checks that
# the binary loads them. zend_test calls PHP functions that the binary does not
# use itself. LD_BIND_NOW makes a missing one fail at load time.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)

cargo build --manifest-path "$here/Cargo.toml"
binary="$here/target/debug/php-binary"
"$binary"

if [[ "$(uname)" == Darwin ]]; then
  libs=$(otool -L "$binary")
else
  libs=$(ldd "$binary")
fi
if grep -i libphp <<<"$libs"; then
  echo "php-binary: links a PHP shared library" >&2
  exit 1
fi
echo "php-binary: no PHP shared library"

{ read -r prefix; read -r source; } < <("$binary" paths)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
for ext in calendar zend_test; do
  cp -R "$source/ext/$ext" "$work/$ext"
  (
    cd "$work/$ext"
    "$prefix/bin/phpize"
    ./configure --quiet --with-php-config="$prefix/bin/php-config"
    make --silent
  ) >&2
done
LD_BIND_NOW=1 "$binary" "$work/calendar/modules/calendar.so" "$work/zend_test/modules/zend_test.so"
