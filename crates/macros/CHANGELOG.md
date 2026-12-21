# Changelog

## [0.13.4](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.13.3...ext-php-rs-derive-v0.13.4) - 2026-12-21

### Other
- *(deps)* Drop skeptic and runtime-macros, the last syn 2 users ([#903](https://github.com/extphprs/ext-php-rs/pull/903)) (by @ptondereau) [[#903](https://github.com/extphprs/ext-php-rs/issues/903)] 
- *(macro)* Drop itertools and check enum discriminants in one pass ([#902](https://github.com/extphprs/ext-php-rs/pull/902)) (by @ptondereau) [[#902](https://github.com/extphprs/ext-php-rs/issues/902)] 
## [0.13.3](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.13.2...ext-php-rs-derive-v0.13.3) - 2026-12-17

### Other
- *(macro)* Refresh the interface snapshot for inventory 0.3.27 ([#896](https://github.com/extphprs/ext-php-rs/pull/896)) (by @ptondereau) [[#896](https://github.com/extphprs/ext-php-rs/issues/896)] 
## [0.13.2](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.13.1...ext-php-rs-derive-v0.13.2) - 2026-12-13

### Fixed
- *(class)* Keep the properties of a readonly class read-only ([#883](https://github.com/extphprs/ext-php-rs/pull/883)) (by @ptondereau) [[#883](https://github.com/extphprs/ext-php-rs/issues/883)] 
- Build and run against 32-bit PHP ([#884](https://github.com/extphprs/ext-php-rs/pull/884)) (by @ptondereau) [[#884](https://github.com/extphprs/ext-php-rs/issues/884)] 
## [0.13.1](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.13.0...ext-php-rs-derive-v0.13.1) - 2026-12-05

### Added
- *(build)* Build without running php on Linux and macOS ([#867](https://github.com/extphprs/ext-php-rs/pull/867)) (by @ptondereau) [[#867](https://github.com/extphprs/ext-php-rs/issues/867)] 

### Fixed
- *(build)* Rerun the build script when PHP changes at the same path ([#866](https://github.com/extphprs/ext-php-rs/pull/866)) (by @ptondereau) [[#866](https://github.com/extphprs/ext-php-rs/issues/866)] 
## [0.13.0](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.12.5...ext-php-rs-derive-v0.13.0) - 2026-11-25

### BREAKING CHANGES

- *(class)* [**breaking**] Opt-in constructor-less classes with `#[php(no_constructor)]` ([#855](https://github.com/extphprs/ext-php-rs/pull/855)) (by @ChiragAgg5k) [[#855](https://github.com/extphprs/ext-php-rs/issues/855)] 
> a `#[php_class]` that implements `Default` and declares no
constructor is now constructable from PHP with `new`.
- *(class)* [**breaking**] Collect cycles through Rust fields behind a borrow-checked payload ([#824](https://github.com/extphprs/ext-php-rs/pull/824)) (by @ptondereau) [[#824](https://github.com/extphprs/ext-php-rs/issues/824)] 

### Added
- *(class)* Declare typed properties with `ClassBuilder::typed_property` ([#856](https://github.com/extphprs/ext-php-rs/pull/856)) (by @ChiragAgg5k) [[#856](https://github.com/extphprs/ext-php-rs/issues/856)] 

### Other
- *(macro)* Read constructor arguments from the call frame ([#858](https://github.com/extphprs/ext-php-rs/pull/858)) (by @loks0n) [[#858](https://github.com/extphprs/ext-php-rs/issues/858)] 
- Switch default branch from master to main ([#852](https://github.com/extphprs/ext-php-rs/pull/852)) (by @ptondereau) [[#852](https://github.com/extphprs/ext-php-rs/issues/852)] 
## [0.12.5](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.12.4...ext-php-rs-derive-v0.12.5) - 2026-11-16

### Added
- *(macros)* Mark parameters #[\SensitiveParameter] with #[php(sensitive(...))] ([#840](https://github.com/extphprs/ext-php-rs/pull/840)) (by @ChiragAgg5k) [[#840](https://github.com/extphprs/ext-php-rs/issues/840)] [[#839](https://github.com/extphprs/ext-php-rs/issues/839)] 

### Fixed
- *(macros)* Hide sensitive arguments in #[php_impl_interface] methods ([#850](https://github.com/extphprs/ext-php-rs/pull/850)) (by @ptondereau) [[#850](https://github.com/extphprs/ext-php-rs/issues/850)] 
## [0.12.4](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.12.3...ext-php-rs-derive-v0.12.4) - 2026-11-01

### Added
- *(php-build)* Mark ApiVersion as non_exhaustive ([#834](https://github.com/extphprs/ext-php-rs/pull/834)) (by @ptondereau) [[#834](https://github.com/extphprs/ext-php-rs/issues/834)] 
## [0.12.3](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.12.2...ext-php-rs-derive-v0.12.3) - 2026-10-15

### Added
- *(zend)* Add a per-request sapi activate hook ([#816](https://github.com/extphprs/ext-php-rs/pull/816)) (by @ptondereau) [[#816](https://github.com/extphprs/ext-php-rs/issues/816)] 

### Fixed
- Reject an argument of the wrong type with a TypeError ([#820](https://github.com/extphprs/ext-php-rs/pull/820)) (by @ptondereau) [[#820](https://github.com/extphprs/ext-php-rs/issues/820)] 
## [0.12.2](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.12.1...ext-php-rs-derive-v0.12.2) - 2026-10-10

### Fixed
- *(macros)* Run the ModuleBuilder startup function under #[php_module] ([#811](https://github.com/extphprs/ext-php-rs/pull/811)) (by @ptondereau) [[#811](https://github.com/extphprs/ext-php-rs/issues/811)] 

### Other
- *(macros)* Compile the macrotest expansions against ext-php-rs ([#813](https://github.com/extphprs/ext-php-rs/pull/813)) (by @ptondereau) [[#813](https://github.com/extphprs/ext-php-rs/issues/813)] 
## [0.12.1](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.12.0...ext-php-rs-derive-v0.12.1) - 2026-10-06

### Fixed
- *(class)* Route Rust prop access through the declared slot and the getter/setter ([#801](https://github.com/extphprs/ext-php-rs/pull/801)) (by @ptondereau) [[#801](https://github.com/extphprs/ext-php-rs/issues/801)] 
- *(stubs)* Fully qualify extends and implements references ([#799](https://github.com/extphprs/ext-php-rs/pull/799)) (by @ptondereau) [[#799](https://github.com/extphprs/ext-php-rs/issues/799)] 
## [0.12.0](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.11.14...ext-php-rs-derive-v0.12.0) - 2026-09-29

### BREAKING CHANGES

- *(macro)* [**breaking**] Check parameter names in defaults and optional ([#792](https://github.com/extphprs/ext-php-rs/pull/792)) (by @ptondereau) [[#792](https://github.com/extphprs/ext-php-rs/issues/792)] 
- *(macro)* [**breaking**] Consistent PHP names and deterministic output ([#791](https://github.com/extphprs/ext-php-rs/pull/791)) (by @ptondereau) [[#791](https://github.com/extphprs/ext-php-rs/issues/791)] 
- *(macro)* [**breaking**] Argument metadata from the type, not from its spelling ([#790](https://github.com/extphprs/ext-php-rs/pull/790)) (by @ptondereau) [[#790](https://github.com/extphprs/ext-php-rs/issues/790)] 
- *(macro)* [**breaking**] Consistent getter/setter property naming and order ([#789](https://github.com/extphprs/ext-php-rs/pull/789)) (by @ptondereau) [[#789](https://github.com/extphprs/ext-php-rs/issues/789)] 
- *(macro)* [**breaking**] No silently ignored macro attribute ([#788](https://github.com/extphprs/ext-php-rs/pull/788)) (by @ptondereau) [[#788](https://github.com/extphprs/ext-php-rs/issues/788)] 
- *(introspection)* [**breaking**] Give DataType::Object an ABI-stable payload ([#787](https://github.com/extphprs/ext-php-rs/pull/787)) (by @ptondereau) [[#787](https://github.com/extphprs/ext-php-rs/issues/787)] 
- [**breaking**] Keep Rust panics on the Rust side of the FFI boundary ([#786](https://github.com/extphprs/ext-php-rs/pull/786)) (by @ptondereau) [[#786](https://github.com/extphprs/ext-php-rs/issues/786)] 
- *(bailout)* [**breaking**] Scope BailoutGuard cleanup to the try_catch frame ([#785](https://github.com/extphprs/ext-php-rs/pull/785)) (by @ptondereau) [[#785](https://github.com/extphprs/ext-php-rs/issues/785)] 
- *(error)* [**breaking**] Rebuild the error model around a Send + Sync Error ([#783](https://github.com/extphprs/ext-php-rs/pull/783)) (by @ptondereau) [[#783](https://github.com/extphprs/ext-php-rs/issues/783)] 
- [**breaking**] Rename the static feature to _static ([#781](https://github.com/extphprs/ext-php-rs/pull/781)) (by @ptondereau) [[#781](https://github.com/extphprs/ext-php-rs/issues/781)] 
- [**breaking**] Own or reclaim MINIT registration tables per extension ([#778](https://github.com/extphprs/ext-php-rs/pull/778)) (by @ptondereau) [[#778](https://github.com/extphprs/ext-php-rs/issues/778)] 
- *(describe)* [**breaking**] Extract ext-php-rs-introspection crate ([#775](https://github.com/extphprs/ext-php-rs/pull/775)) (by @ptondereau) [[#775](https://github.com/extphprs/ext-php-rs/issues/775)] 

### Added
- Guard get_module export for statically linked extensions ([#764](https://github.com/extphprs/ext-php-rs/pull/764)) (by @ptondereau) [[#764](https://github.com/extphprs/ext-php-rs/issues/764)] 

### Other
- *(deps)* Update convert_case requirement from 0.11.0 to 0.12.0 ([#768](https://github.com/extphprs/ext-php-rs/pull/768)) (by @dependabot[bot]) [[#768](https://github.com/extphprs/ext-php-rs/issues/768)] 
- *(deps)* Update syn to 3 and darling to 0.24 ([#756](https://github.com/extphprs/ext-php-rs/pull/756)) (by @ptondereau) [[#756](https://github.com/extphprs/ext-php-rs/issues/756)] 
- *(deps)* Update itertools requirement from 0.14.0 to 0.15.0 ([#748](https://github.com/extphprs/ext-php-rs/pull/748)) (by @dependabot[bot]) [[#748](https://github.com/extphprs/ext-php-rs/issues/748)] 
- Migrate benchmarks to CodSpeed ([#767](https://github.com/extphprs/ext-php-rs/pull/767)) (by @ptondereau) [[#767](https://github.com/extphprs/ext-php-rs/issues/767)] 
## [0.11.14](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.11.13...ext-php-rs-derive-v0.11.14) - 2026-06-02

### Added
- Support using ZendStr as ZendHashTable keys ([#743](https://github.com/extphprs/ext-php-rs/pull/743)) (by @hwawshy) [[#743](https://github.com/extphprs/ext-php-rs/issues/743)] 
## [0.11.13](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.11.12...ext-php-rs-derive-v0.11.13) - 2026-05-23

### Other
- *(prop)* Document the Exception::getMessage refcount leak ([#737](https://github.com/extphprs/ext-php-rs/pull/737)) (by @ptondereau) [[#737](https://github.com/extphprs/ext-php-rs/issues/737)] 
## [0.11.12](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.11.11...ext-php-rs-derive-v0.11.12) - 2026-04-20

### Other
- Pre-compute mangled property names in get_properties ([#724](https://github.com/extphprs/ext-php-rs/pull/724)) (by @ptondereau) [[#724](https://github.com/extphprs/ext-php-rs/issues/724)] 
## [0.11.11](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.11.10...ext-php-rs-derive-v0.11.11) - 2026-04-14

### Added
- Static property descriptors, zero heap allocation ([#720](https://github.com/extphprs/ext-php-rs/pull/720)) (by @ptondereau) [[#720](https://github.com/extphprs/ext-php-rs/issues/720)] 
## [0.11.10](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.11.9...ext-php-rs-derive-v0.11.10) - 2026-03-30

### Added
- *(types)* Add Separated and PhpRef wrappers for zval ownership ([#706](https://github.com/extphprs/ext-php-rs/pull/706)) (by @ptondereau) [[#706](https://github.com/extphprs/ext-php-rs/issues/706)] 

### Fixed
- *(memory)* Eliminate module definition memory leak ([#707](https://github.com/extphprs/ext-php-rs/pull/707)) (by @ptondereau) [[#707](https://github.com/extphprs/ext-php-rs/issues/707)] 
- *(readme)* Point CI badge to master.yml workflow ([#703](https://github.com/extphprs/ext-php-rs/pull/703)) (by @ptondereau) [[#703](https://github.com/extphprs/ext-php-rs/issues/703)] 
- *(stubs)* Add type declarations for properties ([#705](https://github.com/extphprs/ext-php-rs/pull/705)) (by @ptondereau) [[#705](https://github.com/extphprs/ext-php-rs/issues/705)] 

### Other
- *(macros)* Zero-alloc fast path for #[php_function] codegen ([#699](https://github.com/extphprs/ext-php-rs/pull/699)) (by @ptondereau) [[#699](https://github.com/extphprs/ext-php-rs/issues/699)] 
## [0.11.9](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.11.8...ext-php-rs-derive-v0.11.9) - 2026-03-24

### Fixed
- *(class)* Implement clone behavior ([#685](https://github.com/extphprs/ext-php-rs/pull/685)) (by @ptondereau) [[#685](https://github.com/extphprs/ext-php-rs/issues/685)] 
- *(stubs)* Syntax error on numeric literal suffixes in defaults #492 ([#679](https://github.com/extphprs/ext-php-rs/pull/679)) (by @kakserpom) [[#492](https://github.com/extphprs/ext-php-rs/issues/492)] [[#679](https://github.com/extphprs/ext-php-rs/issues/679)] 

### Other
- *(showcase)* Add grpc-php-rs to usage examples ([#686](https://github.com/extphprs/ext-php-rs/pull/686)) (by @BSN4) [[#686](https://github.com/extphprs/ext-php-rs/issues/686)] 
- Replace inline project list with awesome-ext-php-rs link ([#691](https://github.com/extphprs/ext-php-rs/pull/691)) (by @ptondereau) [[#691](https://github.com/extphprs/ext-php-rs/issues/691)] 
## [0.11.8](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.11.7...ext-php-rs-derive-v0.11.8) - 2026-02-05

### Added
- *(class)* Getter/setter implementation #325 ([#624](https://github.com/extphprs/ext-php-rs/pull/624)) (by @kakserpom) [[#325](https://github.com/extphprs/ext-php-rs/issues/325)] [[#624](https://github.com/extphprs/ext-php-rs/issues/624)] 
- *(class)* Abstract and final methods ([#656](https://github.com/extphprs/ext-php-rs/pull/656)) (by @kakserpom) [[#656](https://github.com/extphprs/ext-php-rs/issues/656)] 
- *(interface)* Php_impl_interface macro #590 ([#621](https://github.com/extphprs/ext-php-rs/pull/621)) (by @kakserpom) [[#590](https://github.com/extphprs/ext-php-rs/issues/590)] [[#621](https://github.com/extphprs/ext-php-rs/issues/621)] 
- *(oop)* Simplified form of `extends` and `implements`  #173 ([#667](https://github.com/extphprs/ext-php-rs/pull/667)) (by @kakserpom) [[#173](https://github.com/extphprs/ext-php-rs/issues/173)] [[#667](https://github.com/extphprs/ext-php-rs/issues/667)] 
- *(zval)* Zval coercion ([#632](https://github.com/extphprs/ext-php-rs/pull/632)) (by @kakserpom) [[#632](https://github.com/extphprs/ext-php-rs/issues/632)] 

### Fixed
- *(stubs)* Proper stub generation for interfaces ([#662](https://github.com/extphprs/ext-php-rs/pull/662)) (by @kakserpom) [[#662](https://github.com/extphprs/ext-php-rs/issues/662)] 

### Other
- *(deps)* Update convert_case requirement from 0.10.0 to 0.11.0 ([#666](https://github.com/extphprs/ext-php-rs/pull/666)) (by @dependabot[bot]) [[#666](https://github.com/extphprs/ext-php-rs/issues/666)] 
## [0.11.7](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.11.6...ext-php-rs-derive-v0.11.7) - 2026-01-26

### Added
- *(class)* Readonly and final classes ([#639](https://github.com/extphprs/ext-php-rs/pull/639)) (by @kakserpom) [[#639](https://github.com/davidcole1340/ext-php-rs/issues/639)] 

### Fixed
- *(cargo-php)* Use runtime feature for cargo-php to avoid dynamic linking on musl ([#645](https://github.com/extphprs/ext-php-rs/pull/645)) (by @ptondereau) [[#645](https://github.com/davidcole1340/ext-php-rs/issues/645)] 
- *(macro)* Refactor allowed and forbidden keywords to match PHP parser ([#647](https://github.com/extphprs/ext-php-rs/pull/647)) (by @ptondereau) [[#647](https://github.com/davidcole1340/ext-php-rs/issues/647)] 
- Handle PHP mocks and subclasses of Rust-backed classes ([#653](https://github.com/extphprs/ext-php-rs/pull/653)) (by @ptondereau) [[#653](https://github.com/davidcole1340/ext-php-rs/issues/653)] 
## [0.11.6](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.11.5...ext-php-rs-derive-v0.11.6) - 2025-12-28

### Added
- *(class)* Static properties and methods #252 ([#627](https://github.com/extphprs/ext-php-rs/pull/627)) (by @kakserpom) [[#252](https://github.com/davidcole1340/ext-php-rs/issues/252)] [[#627](https://github.com/davidcole1340/ext-php-rs/issues/627)] 

### Fixed
- *(class)* Check property visibility (by @kakserpom) [[#633](https://github.com/davidcole1340/ext-php-rs/issues/633)] [[#375](https://github.com/davidcole1340/ext-php-rs/issues/375)] 
- *(class)* Return Self ($this) #502 ([#626](https://github.com/extphprs/ext-php-rs/pull/626)) (by @kakserpom) [[#502](https://github.com/davidcole1340/ext-php-rs/issues/502)] [[#626](https://github.com/davidcole1340/ext-php-rs/issues/626)] 
- *(clippy)* Clippy v1.92.0 ([#605](https://github.com/extphprs/ext-php-rs/pull/605)) (by @ptondereau) [[#605](https://github.com/davidcole1340/ext-php-rs/issues/605)] 
- *(macro)* Identifier-related bugs #536 ([#616](https://github.com/extphprs/ext-php-rs/pull/616)) (by @kakserpom) [[#536](https://github.com/davidcole1340/ext-php-rs/issues/536)] [[#616](https://github.com/davidcole1340/ext-php-rs/issues/616)] 
- *(macro)* Nullable parameters #538 ([#617](https://github.com/extphprs/ext-php-rs/pull/617)) (by @kakserpom) [[#538](https://github.com/davidcole1340/ext-php-rs/issues/538)] [[#617](https://github.com/davidcole1340/ext-php-rs/issues/617)] 
- *(macro)* Reference mutability inside Option #515 ([#615](https://github.com/extphprs/ext-php-rs/pull/615)) (by @kakserpom) [[#515](https://github.com/davidcole1340/ext-php-rs/issues/515)] [[#615](https://github.com/davidcole1340/ext-php-rs/issues/615)] 
- *(zend_bailout)* Fix zend_bailout handling #537 ([#625](https://github.com/extphprs/ext-php-rs/pull/625)) (by @kakserpom) [[#537](https://github.com/davidcole1340/ext-php-rs/issues/537)] [[#625](https://github.com/davidcole1340/ext-php-rs/issues/625)] 

### Other
- *(deps)* Update darling requirement from 0.21 to 0.23 ([#596](https://github.com/extphprs/ext-php-rs/pull/596)) (by @dependabot[bot]) [[#596](https://github.com/davidcole1340/ext-php-rs/issues/596)] 
## [0.11.5](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.11.4...ext-php-rs-derive-v0.11.5) - 2025-12-06

### Added
- *(interface)* Add support for interfaces (by @Norbytus) [[#533](https://github.com/davidcole1340/ext-php-rs/issues/533)] 

### Other
- *(deps)* Update convert_case requirement from 0.9.0 to 0.10.0 ([#593](https://github.com/extphprs/ext-php-rs/pull/593)) (by @dependabot[bot]) [[#593](https://github.com/davidcole1340/ext-php-rs/issues/593)] 
- *(deps)* Update convert_case requirement from 0.8.0 to 0.9.0 (by @dependabot[bot])
- *(rust)* Bump Rust edition to 2024 (by @ptondereau)
- Add musl build step ([#561](https://github.com/extphprs/ext-php-rs/pull/561)) (by @ptondereau) [[#561](https://github.com/davidcole1340/ext-php-rs/issues/561)] 
## [0.11.4](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.11.3...ext-php-rs-derive-v0.11.4) - 2025-10-29

### Other
- Change links for org move (by @Xenira) [[#500](https://github.com/davidcole1340/ext-php-rs/issues/500)] 
## [0.11.3](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.11.2...ext-php-rs-derive-v0.11.3) - 2025-10-28

### Added
- *(enum)* Add basic enum support (by @Xenira, @joehoyle) [[#178](https://github.com/extphprs/ext-php-rs/issues/178)] [[#302](https://github.com/extphprs/ext-php-rs/issues/302)] 
- Add constructor visibility (by @Norbytus) [[#542](https://github.com/extphprs/ext-php-rs/issues/542)] 

### Other
- *(clippy)* Fix new clippy findings (by @Xenira) [[#543](https://github.com/extphprs/ext-php-rs/issues/543)] 
- *(deps)* Upgrade bindgen to 0.72 (by @ptondereau)
- *(deps)* Remove unused deps (by @robem)
- *(deps)* Update darling requirement from 0.20 to 0.21 (by @dependabot[bot])
- *(macro)* Add test infrastructure for macro crate (by @Xenira) [[#530](https://github.com/extphprs/ext-php-rs/issues/530)] 
- *(readme)* Update example in readme (by @joehoyle) [[#539](https://github.com/extphprs/ext-php-rs/issues/539)] 
- Update guide url and authors (by @Xenira) [[#500](https://github.com/extphprs/ext-php-rs/issues/500)] 
## [0.11.2](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.11.1...ext-php-rs-derive-v0.11.2) - 2025-07-13

### Fixed
- *(macro)* Allow multiple refs with `self_` (by @Xenira) [[#506](https://github.com/extphprs/ext-php-rs/issues/506)] 
- *(macro)* Fix `self_` reference when multiple method arguments supplied (by @Xenira) [[#504](https://github.com/extphprs/ext-php-rs/issues/504)] 
- *(stubs)* Include doc comments in `__construct()` stubs (by @Xenira) [[#497](https://github.com/extphprs/ext-php-rs/issues/497)] 

## [0.11.1](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.11.0...ext-php-rs-derive-v0.11.1) - 2025-07-06

### Other
- Add missing parenthesis (by @Stranger6667) [[#486](https://github.com/extphprs/ext-php-rs/issues/486)] 

## [0.11.0](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.10.2...ext-php-rs-derive-v0.11.0) - 2025-07-04

### BREAKING CHANGES

- *(macro)* [**breaking**] Change rename defaults to match psr (by @Xenira) [[#189](https://github.com/extphprs/ext-php-rs/issues/189)] [[#436](https://github.com/extphprs/ext-php-rs/issues/436)] 
> Methods and Properties are renamed to camelCase by default. Classes to PascalCase, constants to UPPER_CASE and functions to snake_case
- *(class)* [**breaking**] Generate correct stubs for extends and implements (by @Xenira) [[#326](https://github.com/extphprs/ext-php-rs/issues/326)] 
> `extends` and `implements` attributes now require the `stub` property containing the class/interface name to be used in stubs.
- *(macro)* [**breaking**] Uinify attributes in `#[php]` attribute (by @Xenira) [[#391](https://github.com/extphprs/ext-php-rs/issues/391)] 
> Attributes like `#[prop]`, `#[rename]`, etc. have been moved to `#[php]` attributes like `#[php(prop)]`, `#[php(name = "Foo")]`, `#[php(change_case = CamelCase)]`, etc.
- *(macro)* [**breaking**] Switch to builder pattern (by @davidcole1340, @danog, @ptondereau, @Xenira) [[#99](https://github.com/extphprs/ext-php-rs/issues/99)] [[#131](https://github.com/extphprs/ext-php-rs/issues/131)] [[#327](https://github.com/extphprs/ext-php-rs/issues/327)] [[#174](https://github.com/extphprs/ext-php-rs/issues/174)] [[#335](https://github.com/extphprs/ext-php-rs/issues/335)] 
> The old macros were dependent on execution order and have been causing trouble with language servers. They are replaced by a builder. See the migration guide at https://davidcole1340.github.io/ext-php-rs/migration-guides/v0.14.html for information on how to migrate.

### Added
- Argument defaults can be any expr valid in const scope (by @alekitto) [[#433](https://github.com/extphprs/ext-php-rs/issues/433)] 

### Fixed
- *(args)* Fix variadic args (by @Xenira) [[#337](https://github.com/extphprs/ext-php-rs/issues/337)] 
- *(macro)* Add missing static flags in `php_impl` macro (by @Norbytus) [[#419](https://github.com/extphprs/ext-php-rs/issues/419)] 
- *(macro)* Add missing separator pipe in flags (by @Norbytus) [[#412](https://github.com/extphprs/ext-php-rs/issues/412)] 

### Other
- *(bindings)* Add tooling to generate `docsrs_bindings.rs` (by @Xenira) [[#443](https://github.com/extphprs/ext-php-rs/issues/443)] 
- *(cargo-php)* Add locked option to install guide ([#370](https://github.com/extphprs/ext-php-rs/pull/370)) (by @Xenira) [[#370](https://github.com/extphprs/ext-php-rs/issues/370)] [[#314](https://github.com/extphprs/ext-php-rs/issues/314)] 
- *(clippy)* Apply pedantic rules (by @Xenira) [[#418](https://github.com/extphprs/ext-php-rs/issues/418)] 
- *(coverage)* Add coverage badge (by @Xenira)
- *(deps)* Update syn and darling ([#400](https://github.com/extphprs/ext-php-rs/pull/400)) (by @Xenira) [[#400](https://github.com/extphprs/ext-php-rs/issues/400)] 
- *(guide)* Directly include doc comments (by @Xenira)
- *(macro)* Change `rename` to `change_case` (by @Xenira)
- *(macro)* Use `#[php]` attribute for startup function (by @Xenira) [[#423](https://github.com/extphprs/ext-php-rs/issues/423)] 
- *(macro)* Trait rename for general and method names (by @Norbytus) [[#420](https://github.com/extphprs/ext-php-rs/issues/420)] 
- *(macro)* Update documentation for builder pattern (by @Xenira)
- *(macro)* Add stubs for new builder pattern (by @Xenira) [[#183](https://github.com/extphprs/ext-php-rs/issues/183)] 
- Add git hooks and `CONTRIBUTING.md` (by @Xenira) [[#475](https://github.com/extphprs/ext-php-rs/issues/475)] 
- Typo in README.md (by @kakserpom)

## [0.10.2](https://github.com/extphprs/ext-php-rs/compare/ext-php-rs-derive-v0.10.1...ext-php-rs-derive-v0.10.2) - 2025-02-06

### Other
- Typo when error for #[defaults] macro (by @yoramdelangen)
- Don't use symbolic links for git. (by @faassen)
- Fix pipeline (#320) (by @Xenira) [[#320](https://github.com/extphprs/ext-php-rs/issues/320)] 
- Support for variadic functions (by @joehoyle)
