//! # temps
//!
//! A natural language time expression parser for Rust.
//!
//! This crate provides a unified interface for parsing human-readable time expressions
//! like "in 5 minutes", "tomorrow at 3pm", or "next Monday" into concrete datetime
//! values. It supports multiple datetime backends through feature flags.
//!
//! ## Features
//!
//! - **Natural language parsing**: Parse expressions like "in 2 hours", "yesterday", "next Friday"
//! - **Multiple languages**: Currently supports English and German
//! - **Backend flexibility**: Choose between the jiff, time and chrono datetime libraries
//! - **Type-safe**: Strong typing for time units, directions, and expressions
//! - **Comprehensive error handling**: Detailed error types for debugging
//!
//! ## Quick Start
//!
//! Add to your `Cargo.toml`:
//!
//! ```toml
//! [dependencies]
//! temps = { version = "6", features = ["jiff"] }
//! # or
//! temps = { version = "6", features = ["time"] }
//! # or (chrono is unmaintained, see the `chrono` feature below)
//! temps = { version = "6", features = ["chrono"] }
//! ```
//!
//! ## Examples
//!
//! ### Using with chrono
//!
//! ```rust
//! # #[cfg(feature = "chrono")] {
//! use temps::chrono::{parse_to_datetime, Language};
//!
//! let dt = parse_to_datetime("in 30 minutes", Language::English).unwrap();
//! println!("In 30 minutes: {}", dt);
//!
//! let dt = parse_to_datetime("morgen um 15:30", Language::German).unwrap();
//! println!("Tomorrow at 15:30: {}", dt);
//! # }
//! ```
//!
//! ### Using with jiff
//!
//! ```rust
//! # #[cfg(feature = "jiff")] {
//! use temps::jiff::{parse_to_zoned, Language};
//!
//! let dt = parse_to_zoned("next Monday at 9:00 am", Language::English).unwrap();
//! println!("Next Monday at 9:00 am: {}", dt);
//! # }
//! ```
//!
//! ### Using with time
//!
//! ```rust
//! # #[cfg(feature = "time")] {
//! use temps::time::{parse_to_offset_datetime, Language};
//!
//! let dt = parse_to_offset_datetime("tomorrow at 3:30 pm", Language::English).unwrap();
//! println!("Tomorrow at 3:30 pm: {}", dt);
//! # }
//! ```
//!
//! ### Lower-level API
//!
//! ```rust
//! # #[cfg(feature = "chrono")] {
//! use temps::chrono::{parse, Language, TimeExpression, ChronoProvider, TimeParser};
//!
//! // Parse to an expression first
//! let expr = parse("in 2 hours", Language::English).unwrap();
//!
//! // Then convert to datetime
//! let provider = ChronoProvider::new();
//! let dt = provider.parse_expression(expr).unwrap();
//! # }
//! ```
//!
//! ## Supported Expressions
//!
//! ### Relative Time
//! - "in 5 minutes" / "in 5 Minuten"
//! - "2 hours ago" / "vor 2 Stunden"
//! - "in 3 days" / "in 3 Tagen"
//!
//! ### Day References
//! - "today" / "heute"
//! - "tomorrow" / "morgen"
//! - "yesterday" / "gestern"
//! - "next Monday" / "nächsten Montag"
//! - "last Friday" / "letzten Freitag"
//!
//! ### Absolute Times
//! - "3:30 pm" / "15:30"
//! - "tomorrow at 10:00 am" / "morgen um 10:00"
//! - "2024-12-25T15:30:00Z" (ISO format)
//!
//! ## Feature Flags
//!
//! - `jiff`: Enable the jiff datetime backend. Full IANA time zone support.
//! - `time`: Enable the [time](https://docs.rs/time) datetime backend. Results carry a
//!   fixed UTC offset; there is no time zone database, so daylight-saving changes are
//!   not applied (see the [`time`](mod@time) module).
//! - `chrono`: Enable the chrono datetime backend. **chrono is unmaintained**: RustSec
//!   advisory [RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543.html)
//!   (November 2026) marks every release as unmaintained, so `cargo audit` and
//!   `cargo deny` flag it. The backend stays for existing users; prefer `jiff` or `time`
//!   in new code (see the [`chrono`](mod@chrono) module).
//!
//! None is enabled by default. Enable at least one: without a backend feature the crate
//! still compiles, but it exports nothing.
#![cfg_attr(docsrs, feature(doc_cfg))]

/// Chrono backend support.
///
/// This module is available when the `chrono` feature is enabled.
/// It provides chrono-specific types and functions for parsing time expressions
/// into `chrono::DateTime<Local>` values.
///
/// This module re-exports all necessary types for using temps with chrono.
///
/// # Maintenance status
///
/// chrono is unmaintained. RustSec advisory
/// [RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543.html), issued
/// 2026-11-17, covers every chrono release: its maintainers no longer ship fixes or
/// releases, security fixes included. Enabling this feature puts chrono in your
/// dependency tree, where `cargo audit` and `cargo deny` report the advisory.
///
/// temps keeps this backend so existing users can upgrade temps without switching
/// datetime libraries, and it is still tested like the others, but new code should
/// enable `jiff` (full time zone support, the closest replacement for
/// `DateTime<Local>`) or `time` (fixed UTC offsets only). Both accept the same
/// expressions and report the same errors.
#[cfg(feature = "chrono")]
#[cfg_attr(docsrs, doc(cfg(feature = "chrono")))]
pub mod chrono {

    /// The chrono-based time parser implementation
    pub use temps_chrono::ChronoProvider;
    /// Convenience function to parse directly to `DateTime<Local>`
    pub use temps_chrono::parse_to_datetime;
    /// Re-export all core types
    pub use temps_core::*;
}

/// Jiff backend support.
///
/// This module is available when the `jiff` feature is enabled.
/// It provides jiff-specific types and functions for parsing time expressions
/// into `jiff::ZonedDateTime` values.
///
/// This module re-exports all necessary types for using temps with jiff.
#[cfg(feature = "jiff")]
#[cfg_attr(docsrs, doc(cfg(feature = "jiff")))]
pub mod jiff {

    /// Re-export all core types
    pub use temps_core::*;
    /// The jiff-based time parser implementation
    pub use temps_jiff::JiffProvider;
    /// Convenience function to parse directly to `ZonedDateTime`
    pub use temps_jiff::parse_to_zoned;
}

/// time backend support.
///
/// This module is available when the `time` feature is enabled.
/// It provides types and functions for parsing time expressions into
/// `time::OffsetDateTime` values.
///
/// The `time` crate has no time zone database, so results carry a fixed UTC
/// offset: the pinned clock's, or the system's current local offset (UTC when
/// it cannot be determined, which on Unix includes multi-threaded programs).
/// Daylight-saving changes between now and the result are not applied. Use
/// `jiff` when results must follow a zone's rules.
///
/// This module re-exports all necessary types for using temps with time.
#[cfg(feature = "time")]
#[cfg_attr(docsrs, doc(cfg(feature = "time")))]
pub mod time {

    /// Re-export all core types
    pub use temps_core::*;
    /// The time-based parser implementation
    pub use temps_time::TimeProvider;
    /// Convenience function to parse directly to `OffsetDateTime`
    pub use temps_time::parse_to_offset_datetime;
}
