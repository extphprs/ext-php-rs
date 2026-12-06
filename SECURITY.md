# Security Policy

## Supported Versions

We release security fixes only for the latest `0.x` release line on crates.io, for example `0.16.x`.
We do not release fixes for older release lines.
This policy applies to all the crates in this repository:

- `ext-php-rs`
- `ext-php-rs-derive`
- `ext-php-rs-build`
- `ext-php-rs-introspection`
- `cargo-php`

We do not fix issues that occur only on PHP versions that are at end of life.

## Report a Vulnerability

Do not open a public issue, discussion, or pull request for a security problem.

Send the report through
[GitHub private vulnerability reporting](https://github.com/extphprs/ext-php-rs/security/advisories/new).

Give this data in the report:

- The crate and the version
- The PHP version and the build type (ZTS or NTS)
- The operating system
- A small example that shows the problem
- The input that the attacker controls, and how this input gets to the extension
- The effect of the problem, for example remote code execution

## Scope

A problem is a security problem only when all these conditions are true:

- The attacker controls only the input of the extension, for example the body of an HTTP request or an uploaded file.
- The extension uses only the safe API and the macros of `ext-php-rs`.
- The effect is one of these:
  - Remote code execution
  - A memory write out of bounds, or a use after free
  - A read of data that the attacker must not see

These problems are not security problems:

- Problems that occur only when the attacker runs their own PHP code. The [PHP security policy](https://github.com/php/policies/blob/main/security-classification.rst) has the same rule.
- Memory errors and undefined behavior that only the Rust code of the extension can cause, with no input from an attacker
- Crashes and panics with no memory corruption
- Problems that occur only when `unsafe` code does not obey its documented safety contract
- Vulnerabilities in PHP itself. Report them to [php-src](https://github.com/php/php-src/security).
- Vulnerabilities in an extension that uses `ext-php-rs`. Report them to the authors of that extension.

Open a [public issue](https://github.com/extphprs/ext-php-rs/issues) for all other bugs, memory errors included.

## Our Process

One volunteer maintains this project. The time below is a target, not a guarantee.

1. We reply to your report in 30 days or less.
2. We find the cause and make a fix in a private fork.
3. We release the fix and publish a GitHub security advisory.
4. We send the advisory to the [RustSec Advisory Database](https://github.com/rustsec/advisory-db).

We put your name in the advisory, unless you tell us not to.
