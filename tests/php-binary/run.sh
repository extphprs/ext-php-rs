#!/usr/bin/env bash
# Usage: tests/php-binary/run.sh
# Builds a binary that links PHP statically, runs it, and checks that it does
# not load a PHP shared library. Then builds the calendar and zend_test
# extensions as shared libraries with the phpize of that PHP, and checks that
# the binary loads them. zend_test calls PHP functions that the binary does not
# use itself. LD_BIND_NOW makes a missing one fail at load time.
# It also checks that the build script reruns when `php-config` changes, as
# when PHP is rebuilt in place.
# The `php-config` that ext-php-rs builds against shows headers without the
# embed SAPI, as for a PHP built without `--enable-embed`: the `sapi` feature
# must not need them.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

real_php_config=${PHP_CONFIG:-$(command -v php-config)}
real_includes=$("$real_php_config" --include-dir)
cp -R "$real_includes" "$work/include"
rm -rf "$work/include/sapi/embed"
mkdir "$work/bin"
cat >"$work/bin/php-config" <<EOF
#!/bin/sh
out=\$("$real_php_config" "\$@") || exit
printf '%s\n' "\$out" | sed 's|$real_includes|$work/include|g'
EOF
chmod +x "$work/bin/php-config"
export PHP_CONFIG="$work/bin/php-config"

cargo build --manifest-path "$here/Cargo.toml"
touch "$PHP_CONFIG"
log=$(cargo build --manifest-path "$here/Cargo.toml" -v 2>&1)
if ! grep -Eq '/build/php-binary[-/][0-9a-f]+/(out/)?build[-_]script[-_]build`' <<<"$log"; then
  echo "php-binary: the build script did not rerun after php-config changed" >&2
  exit 1
fi
echo "php-binary: the build script reruns after php-config changed"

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
