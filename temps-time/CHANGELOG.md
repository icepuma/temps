# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [6.1.0](https://github.com/icepuma/temps/compare/temps-time-v6.0.0...temps-time-v6.1.0) - 2026-12-06

### Added

- add a time crate backend and document chrono as unmaintained
- [**breaking**] structured red-team fixes — unified errors, English forms, 5x faster German
- *(core)* [**breaking**] German forms natives use — um 8, yearless dates, 5min, morgen before dawn
- *(core)* [**breaking**] German pass 2 — missing everyday forms, strict Uhr, sharper hints
- *(core)* German dotted clock time like '14.30 Uhr'
- *(core)* German decimal amounts like 'in 1,5 Stunden'
- *(core)* German fractional amounts and regional quarter times
- *(core)* German parity for hours, parts of day, named times; faster build
- *(core)* [**breaking**] mark the extensible public enums #[non_exhaustive]
- [**breaking**] complete rewrite as workspace with winnow parser
- integrate https://github.com/TianyiShi2001/hhmmss to temps

### Fixed

- *(core)* [**breaking**] German first word may be capitalised, never all-caps
- *(core)* [**breaking**] German red-team round 7 — weekday nights, quarter sums, case rule
- *(core)* [**breaking**] German red-team round 6 — case-sensitive abbreviations, week forms, sums
- *(core)* [**breaking**] German re-check — night counting, folds, letter dates, week modifiers
- *(core)* [**breaking**] German 12-hour times, parts of day and fractional days mean what natives mean
- *(core)* [**breaking**] German accepts only forms people actually use

### Other

- check all three backends against each other in one crate
- fix stale DST, install and format claims; tidy examples
- package licenses, trim testhelpers, CI doc and package checks
- document the facade on docs.rs and compile the README as doctests
- correct the install version and a non-compiling example
- *(readme)* fix install and parser examples
- replace korora-tech with icepuma in all repository references
- fix links for badges
- fix version in readme
- rename all files under ".github" to .yml
- [feat] interpreter
- [init] repo
