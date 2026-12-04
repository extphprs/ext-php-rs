#!/usr/bin/env bash
# Usage: tests/static-link/run.sh <php-src checkout>
set -euo pipefail

php_src=$(cd "$1" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
pass1=$(mktemp -d)
jobs=$(getconf _NPROCESSORS_ONLN)
configure_flags=(--enable-zts --disable-all --enable-cli)

cd "$php_src"
./buildconf --force
./configure "${configure_flags[@]}" --prefix="$pass1"
make -j"$jobs"
make install
make distclean

PHP="$pass1/bin/php" PHP_CONFIG="$pass1/bin/php-config" EXT_PHP_RS_STATIC_EXT=1 \
  cargo build --release --manifest-path "$here/Cargo.toml"
cargo build --release --manifest-path "$repo/Cargo.toml" -p cargo-php
for ext in static_link_a static_link_b; do
  "$repo/target/release/cargo-php" php static-glue \
    --manifest "$here/${ext/static_link_/ext_}/Cargo.toml" \
    --out "$php_src/ext/$ext" --force
done

./buildconf --force
./configure "${configure_flags[@]}" --enable-static_link_a --enable-static_link_b
make -j"$jobs"

sapi/cli/php -n -d zend.assertions=1 -d assert.exception=1 "$here/test.php"
echo "static-link: OK"
