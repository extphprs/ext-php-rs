# Changelog

## [0.2.3](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-build-v0.2.2...ext-php-rs-build-v0.2.3) - 2026-12-16

### Added
- *(php-build)* Build PHP as a static library to embed it in a binary ([#887](https://github.com/extphprs/ext-php-rs/pull/887)) (by @joelwurtz) [[#887](https://github.com/extphprs/ext-php-rs/issues/887)] 
- *(sapi)* Let a binary embed PHP without the embed SAPI ([#893](https://github.com/extphprs/ext-php-rs/pull/893)) (by @joelwurtz) [[#893](https://github.com/extphprs/ext-php-rs/issues/893)] 

### Fixed
- *(build)* Link the `libphp` of a PHP outside the system library directories ([#892](https://github.com/extphprs/ext-php-rs/pull/892)) (by @joelwurtz) [[#892](https://github.com/extphprs/ext-php-rs/issues/892)] 
- *(php-build)* Rerun the binary build script when `php-config` changes ([#888](https://github.com/extphprs/ext-php-rs/pull/888)) (by @ptondereau) [[#888](https://github.com/extphprs/ext-php-rs/issues/888)] 
## [0.2.2](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-build-v0.2.1...ext-php-rs-build-v0.2.2) - 2026-12-05

### Added
- *(build)* Build without running php on Linux and macOS ([#867](https://github.com/extphprs/ext-php-rs/pull/867)) (by @ptondereau) [[#867](https://github.com/extphprs/ext-php-rs/issues/867)] 

### Fixed
- *(build)* Rerun the build script when PHP changes at the same path ([#866](https://github.com/extphprs/ext-php-rs/pull/866)) (by @ptondereau) [[#866](https://github.com/extphprs/ext-php-rs/issues/866)] 
## [0.2.1](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-build-v0.2.0...ext-php-rs-build-v0.2.1) - 2026-11-16

### Fixed
- *(php-build)* Accept every PHP 8.6 API version up to 20261112 (by @ptondereau)
## [0.2.0](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-build-v0.1.1...ext-php-rs-build-v0.2.0) - 2026-11-01

### Added
- *(php)* Support PHP 8.6 ([#833](https://github.com/extphprs/ext-php-rs/pull/833)) (by @ptondereau) [[#833](https://github.com/extphprs/ext-php-rs/issues/833)] 
- *(php-build)* Mark ApiVersion as non_exhaustive ([#834](https://github.com/extphprs/ext-php-rs/pull/834)) (by @ptondereau) [[#834](https://github.com/extphprs/ext-php-rs/issues/834)] 
## [0.1.1](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-build-v0.1.0...ext-php-rs-build-v0.1.1) - 2026-01-28

### Other
- Release (by @Xenira)
## [0.1.0](https://github.com/extphprs/ext-php-rs/releases/tag/ext-php-rs-build-v0.1.0) - 2026-01-26

### Added
- *(object)* Lazy ghost and Lazy Proxy ([#636](https://github.com/extphprs/ext-php-rs/pull/636)) (by @kakserpom) [[#636](https://github.com/davidcole1340/ext-php-rs/issues/636)] 