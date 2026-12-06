# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [6.1.0](https://github.com/icepuma/temps/compare/temps-core-v6.0.0...temps-core-v6.1.0) - 2026-12-06

### Added

- add a time crate backend and document chrono as unmaintained

### Other

- check all three backends against each other in one crate

## [6.0.0](https://github.com/icepuma/temps/compare/temps-core-v5.0.0...temps-core-v6.0.0) - 2026-12-06

### Added

- [**breaking**] structured red-team fixes — unified errors, English forms, 5x faster German
- *(core)* [**breaking**] German forms natives use — um 8, yearless dates, 5min, morgen before dawn
- *(core)* [**breaking**] German pass 2 — missing everyday forms, strict Uhr, sharper hints
- *(core)* German dotted clock time like '14.30 Uhr'
- *(core)* German decimal amounts like 'in 1,5 Stunden'
- *(core)* German fractional amounts and regional quarter times
- *(core)* German parity for hours, parts of day, named times; faster build
- *(core)* [**breaking**] mark the extensible public enums #[non_exhaustive]
- *(core)* accept every German weekday modifier inflection and 'am'
- *(core)* [**breaking**] fix next weekend, diagnostics and times after 'at'
- *(core)* match NFD umlauts, require two-digit fixed-width fields, sharpen diagnostics

### Fixed

- *(core)* [**breaking**] German first word may be capitalised, never all-caps
- *(core)* [**breaking**] German red-team round 7 — weekday nights, quarter sums, case rule
- *(core)* [**breaking**] German red-team round 6 — case-sensitive abbreviations, week forms, sums
- *(core)* [**breaking**] German re-check — night counting, folds, letter dates, week modifiers
- *(core)* [**breaking**] German red-team round 5 — folds, nights, adverbs, capitals
- *(core)* [**breaking**] keep `heute` + a 12-hour time on today
- *(core)* [**breaking**] German 12-hour times, parts of day and fractional days mean what natives mean
- *(core)* [**breaking**] German accepts only forms people actually use
- *(core)* hide more invisible characters in diagnostics, including tokens
- *(core)* 'diesen Montag' means the coming Monday; tidy German modifiers
- *(core)* hide bidi marks and invisible format chars in diagnostics
- *(chrono)* resolve fold ends and month/year shifts like jiff
- *(core)* mark the front cut of a long line only when it leaves out text
- *(core)* keep a stray combining mark out of words and point at it
- *(chrono)* report every out-of-range result as ArithmeticOverflow, naming its cause
- *(core)* keep the diagnostic pointer on words with combining marks
- *(core)* leave the line terminator out of the diagnostic echo limit
- *(deps)* floor third-party dependencies at the oldest release that works
- *(core)* bound the size of parse diagnostics
- *(core)* show DateCalculationError's context and make errors::format_* the Display
- *(deps)* declare third-party dependencies as caret requirements

### Other

- *(core)* escape <Tag> so rustdoc -D warnings passes
- fix stale DST, install and format claims; tidy examples
- package licenses, trim testhelpers, CI doc and package checks
- *(deps)* [**breaking**] move to jiff 1.x, chumsky 0.14 and Rust 1.100.1
- *(core)* say when to use ERR_RESULT_OUT_OF_RANGE and not ERR_DATE_CALC_ERROR
- *(core)* describe the later-today clamp, Punct tokens and ISO field widths accurately
- *(core)* make the character-offset unit test tell bytes from chars
- *(core)* pin the real left-factored rules and document empty-phrase panics
- document the facade on docs.rs and compile the README as doctests
- *(core)* delete mockall tests that only exercise their own mocks

## [5.0.0](https://github.com/icepuma/temps/compare/temps-core-v4.0.0...temps-core-v5.0.0) - 2026-08-29

### Added

- *(core)* accept "fortnight" as a unit in relative expressions
- *(core)* parse German "übermorgen" and "vorgestern"
- *(core)* [**breaking**] add colloquial date and time expressions

### Fixed

- [**breaking**] correct DST, overflow and validation defects

### Other

- *(core)* add parser regressions and a checked-in behaviour corpus
- *(core)* [**breaking**] parse over a token stream instead of raw characters
- correct the install version and a non-compiling example
- upgrade dependencies, pin toolchain and declare MSRV

## [4.0.0](https://github.com/icepuma/temps/compare/temps-core-v3.0.1...temps-core-v4.0.0) - 2026-05-14

### Other

- *(parser)* [**breaking**] switch from winnow to chumsky + ariadne and pin deps

## [3.0.1](https://github.com/icepuma/temps/compare/temps-core-v3.0.0...temps-core-v3.0.1) - 2026-04-26

### Fixed

- *(parser)* validate date and time components

### Other

- *(readme)* fix install and parser examples

## [3.0.0](https://github.com/icepuma/temps/compare/temps-core-v2.0.2...temps-core-v3.0.0) - 2026-02-05

### Other

- add Copy/Eq/Hash derives, #[must_use], shared error constants, doc comments; update deps

## [2.0.2](https://github.com/icepuma/temps/compare/temps-core-v2.0.1...temps-core-v2.0.2) - 2025-12-02

### Other

- *(deps)* update all dependencies via cargo search
- *(deps)* update via cargo search; fix clippy warning

## [2.0.1](https://github.com/icepuma/temps/compare/temps-core-v2.0.0...temps-core-v2.0.1) - 2025-07-24

### Other

- replace korora-tech with icepuma in all repository references
- update repository URL and bump dependencies

## [2.0.0](https://github.com/icepuma/temps/compare/temps-core-v1.1.0...temps-core-v2.0.0) - 2025-06-17

### Added

- implement comprehensive error handling and API documentation

## [1.0.0](https://github.com/icepuma/temps/releases/tag/temps-core-v1.0.0) - 2025-05-30

### Added

- [**breaking**] complete rewrite as workspace with winnow parser
- integrate https://github.com/TianyiShi2001/hhmmss to temps

### Other

- fix links for badges
- fix version in readme
- rename all files under ".github" to .yml
- [feat] interpreter
- [init] repo
