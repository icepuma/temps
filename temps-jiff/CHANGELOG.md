# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [6.1.0](https://github.com/icepuma/temps/compare/temps-jiff-v6.0.0...temps-jiff-v6.1.0) - 2026-12-06

### Added

- add a time crate backend and document chrono as unmaintained

### Fixed

- *(jiff)* report a real date past year 32767 as out of range

### Other

- check all three backends against each other in one crate

## [6.0.0](https://github.com/icepuma/temps/compare/temps-jiff-v5.0.0...temps-jiff-v6.0.0) - 2026-12-06

### Added

- [**breaking**] structured red-team fixes — unified errors, English forms, 5x faster German
- *(core)* [**breaking**] German forms natives use — um 8, yearless dates, 5min, morgen before dawn
- *(core)* [**breaking**] German pass 2 — missing everyday forms, strict Uhr, sharper hints
- *(core)* German dotted clock time like '14.30 Uhr'
- *(core)* German decimal amounts like 'in 1,5 Stunden'
- *(core)* German fractional amounts and regional quarter times
- [**breaking**] a bare time resolves to its next occurrence
- *(core)* German parity for hours, parts of day, named times; faster build
- *(core)* [**breaking**] mark the extensible public enums #[non_exhaustive]

### Fixed

- *(core)* [**breaking**] German first word may be capitalised, never all-caps
- *(core)* [**breaking**] German red-team round 7 — weekday nights, quarter sums, case rule
- *(core)* [**breaking**] German red-team round 6 — case-sensitive abbreviations, week forms, sums
- *(core)* [**breaking**] German re-check — night counting, folds, letter dates, week modifiers
- *(core)* [**breaking**] German red-team round 5 — folds, nights, adverbs, capitals
- *(core)* [**breaking**] keep `heute` + a 12-hour time on today
- *(core)* [**breaking**] German 12-hour times, parts of day and fractional days mean what natives mean
- *(core)* [**breaking**] German accepts only forms people actually use
- *(jiff)* resolve dates in the pinned zone; drop the jiff 0.2 workaround
- *(jiff)* resolve later today on the last day jiff can represent
- *(jiff)* reject calendar arithmetic that lands just before Timestamp::MIN
- *(jiff)* report an out-of-range day-at-time as DateCalculationError
- *(deps)* floor third-party dependencies at the oldest release that works
- *(jiff)* resolve day-at-time from the civil date and name range failures
- *(deps)* declare third-party dependencies as caret requirements

### Other

- fix stale DST, install and format claims; tidy examples
- package licenses, trim testhelpers, CI doc and package checks
- *(deps)* [**breaking**] move to jiff 1.x, chumsky 0.14 and Rust 1.100.1
- *(jiff)* pin the error variant the docs promise for each out-of-range kind
- *(jiff)* say which error each out-of-range result gets, and how chrono differs
- *(jiff)* assert the message at every reachable out-of-range site
- drop unused mockall and temps-testhelpers dev-dependencies
- *(jiff)* document both range limits and the known upstream offset bug
- *(jiff)* cover the checked arithmetic path, German two-day words, upstream bug
- document the facade on docs.rs and compile the README as doctests
- bump jiff to 0.2.37 and refresh Cargo.lock

## [5.0.0](https://github.com/icepuma/temps/compare/temps-jiff-v4.0.0...temps-jiff-v5.0.0) - 2026-08-29

### Added

- *(core)* [**breaking**] add colloquial date and time expressions

### Fixed

- [**breaking**] correct DST, overflow and validation defects

### Other

- correct resolve_local's contract and record jiff's upper range limit
- [**breaking**] make the resolution instant injectable
- correct the install version and a non-compiling example
- upgrade dependencies, pin toolchain and declare MSRV

## [4.0.0](https://github.com/icepuma/temps/compare/temps-jiff-v3.0.1...temps-jiff-v4.0.0) - 2026-05-14

### Other

- *(parser)* [**breaking**] switch from winnow to chumsky + ariadne and pin deps

## [3.0.1](https://github.com/icepuma/temps/compare/temps-jiff-v3.0.0...temps-jiff-v3.0.1) - 2026-04-26

### Fixed

- *(parser)* validate date and time components

### Other

- *(readme)* fix install and parser examples

## [3.0.0](https://github.com/icepuma/temps/compare/temps-jiff-v2.0.2...temps-jiff-v3.0.0) - 2026-02-05

### Other

- add Copy/Eq/Hash derives, #[must_use], shared error constants, doc comments; update deps

## [2.0.2](https://github.com/icepuma/temps/compare/temps-jiff-v2.0.1...temps-jiff-v2.0.2) - 2025-12-02

### Other

- *(deps)* update all dependencies via cargo search
- *(deps)* update via cargo search; fix clippy warning

## [2.0.1](https://github.com/icepuma/temps/compare/temps-jiff-v2.0.0...temps-jiff-v2.0.1) - 2025-07-24

### Other

- replace korora-tech with icepuma in all repository references
- update repository URL and bump dependencies

## [2.0.0](https://github.com/icepuma/temps/compare/temps-jiff-v1.1.0...temps-jiff-v2.0.0) - 2025-06-17

### Added

- implement comprehensive error handling and API documentation

## [1.1.0](https://github.com/icepuma/temps/compare/temps-jiff-v1.0.0...temps-jiff-v1.1.0) - 2025-05-30

### Added

- add comprehensive examples for chrono and jiff backends

## [1.0.0](https://github.com/icepuma/temps/releases/tag/temps-jiff-v1.0.0) - 2025-05-30

### Added

- [**breaking**] complete rewrite as workspace with winnow parser
- integrate https://github.com/TianyiShi2001/hhmmss to temps

### Other

- fix links for badges
- fix version in readme
- rename all files under ".github" to .yml
- [feat] interpreter
- [init] repo
