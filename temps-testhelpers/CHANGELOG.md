# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [6.1.0](https://github.com/icepuma/temps/compare/temps-testhelpers-v6.0.0...temps-testhelpers-v6.1.0) - 2026-12-06

### Added

- add a time crate backend and document chrono as unmaintained

### Other

- check all three backends against each other in one crate

## [6.0.0](https://github.com/icepuma/temps/compare/temps-testhelpers-v5.0.0...temps-testhelpers-v6.0.0) - 2026-12-06

### Added

- [**breaking**] structured red-team fixes — unified errors, English forms, 5x faster German
- *(core)* [**breaking**] German forms natives use — um 8, yearless dates, 5min, morgen before dawn
- *(core)* [**breaking**] German pass 2 — missing everyday forms, strict Uhr, sharper hints
- *(core)* German dotted clock time like '14.30 Uhr'
- *(core)* German decimal amounts like 'in 1,5 Stunden'
- *(core)* German fractional amounts and regional quarter times
- *(core)* German parity for hours, parts of day, named times; faster build
- *(core)* [**breaking**] mark the extensible public enums #[non_exhaustive]

### Fixed

- *(core)* [**breaking**] German first word may be capitalised, never all-caps
- *(core)* [**breaking**] German red-team round 7 — weekday nights, quarter sums, case rule
- *(core)* [**breaking**] German red-team round 6 — case-sensitive abbreviations, week forms, sums
- *(core)* [**breaking**] German re-check — night counting, folds, letter dates, week modifiers
- *(core)* [**breaking**] German 12-hour times, parts of day and fractional days mean what natives mean
- *(core)* [**breaking**] German accepts only forms people actually use
- *(chrono)* resolve fold ends and month/year shifts like jiff
- *(deps)* floor third-party dependencies at the oldest release that works
- *(deps)* declare third-party dependencies as caret requirements

### Other

- fix stale DST, install and format claims; tidy examples
- package licenses, trim testhelpers, CI doc and package checks
- *(deps)* [**breaking**] move to jiff 1.x, chumsky 0.14 and Rust 1.100.1
- document the facade on docs.rs and compile the README as doctests
- bump jiff to 0.2.37 and refresh Cargo.lock

## [5.0.0](https://github.com/icepuma/temps/compare/temps-testhelpers-v4.0.0...temps-testhelpers-v5.0.0) - 2026-08-29

### Other

- correct the install version and a non-compiling example
- upgrade dependencies, pin toolchain and declare MSRV

## [4.0.0](https://github.com/icepuma/temps/compare/temps-testhelpers-v3.0.1...temps-testhelpers-v4.0.0) - 2026-05-14

### Other

- *(parser)* [**breaking**] switch from winnow to chumsky + ariadne and pin deps

## [3.0.1](https://github.com/icepuma/temps/compare/temps-testhelpers-v3.0.0...temps-testhelpers-v3.0.1) - 2026-04-26

### Fixed

- *(parser)* validate date and time components

### Other

- *(readme)* fix install and parser examples

## [3.0.0](https://github.com/icepuma/temps/compare/temps-testhelpers-v2.0.2...temps-testhelpers-v3.0.0) - 2026-02-05

### Other

- add Copy/Eq/Hash derives, #[must_use], shared error constants, doc comments; update deps

## [2.0.2](https://github.com/icepuma/temps/compare/temps-testhelpers-v2.0.1...temps-testhelpers-v2.0.2) - 2025-12-02

### Other

- *(deps)* update all dependencies via cargo search

## [2.0.1](https://github.com/icepuma/temps/compare/temps-testhelpers-v2.0.0...temps-testhelpers-v2.0.1) - 2025-07-24

### Other

- replace korora-tech with icepuma in all repository references
- update repository URL and bump dependencies

## [1.0.0](https://github.com/icepuma/temps/releases/tag/temps-testhelpers-v1.0.0) - 2025-05-30

### Added

- [**breaking**] complete rewrite as workspace with winnow parser
- integrate https://github.com/TianyiShi2001/hhmmss to temps

### Other

- fix links for badges
- fix version in readme
- rename all files under ".github" to .yml
- [feat] interpreter
- [init] repo
