//! Differential tests for the temps backends; everything lives in `tests/`.
//!
//! The chrono, jiff and time backends resolve the same `TimeExpression`s, so
//! wherever two of them can be pinned to the same instant in the same zone
//! they must agree. `tests/agreement.rs` checks that for every backend with
//! one phrase list, fixed clocks and random (proptest) clocks. This crate is
//! unpublished, so it can depend on all three backends without affecting the
//! order in which the published crates are released.
