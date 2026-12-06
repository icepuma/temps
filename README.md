# temps

[![](https://img.shields.io/crates/v/temps.svg)](https://crates.io/crates/temps)
[![](https://github.com/icepuma/temps/actions/workflows/ci.yml/badge.svg)](https://github.com/icepuma/temps/actions/workflows/ci.yml)
[![](https://img.shields.io/crates/d/temps.svg)](https://crates.io/crates/temps)

`temps` or `[tã]` is a library for working with time and dates in Rust. Parse human-readable time expressions.

```rust
use temps::jiff::{parse_to_zoned, Language};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // English
    let dt = parse_to_zoned("in 3 hours", Language::English)?;
    let dt = parse_to_zoned("5 minutes ago", Language::English)?;
    let dt = parse_to_zoned("tomorrow", Language::English)?;
    let dt = parse_to_zoned("next monday", Language::English)?;
    let dt = parse_to_zoned("2024-12-25T15:30:00Z", Language::English)?;

    // German
    let dt = parse_to_zoned("in 3 Stunden", Language::German)?;
    let dt = parse_to_zoned("vor 5 Minuten", Language::German)?;
    let dt = parse_to_zoned("morgen", Language::German)?;
    let dt = parse_to_zoned("nächsten Montag", Language::German)?;
    Ok(())
}
```

## Features

- 🌍 Multiple languages (English, German); the examples below are English unless marked
- 📅 Relative times (`in 2 hours`, `3 days ago`)
- 📆 Day references (`today`, `yesterday`, `tomorrow`)
- 📅 Weekdays (`monday`, `next friday`, `last wed`)
- 🕐 Time parsing (`3:30 pm`, `14:45`, `9:00 am`)
- 📅 Combined expressions (`tomorrow at 3:30 pm`, `next monday at 9:00`)
- 📆 Date formats (`15/03/2024`, `31-12-2025`; German `15.03.2024`, `15. März 2024`)
- 🕐 ISO 8601 dates (`2024-12-25T15:30:00Z`)
- 🔧 Works with `jiff`, `time` and `chrono`

## Installation

```toml
[dependencies]
# With jiff (full time zone support)
temps = { version = "6", features = ["jiff"] }

# With time (fixed UTC offsets)
temps = { version = "6", features = ["time"] }

# With chrono (unmaintained, see below)
temps = { version = "6", features = ["chrono"] }
```

| Feature  | Module          | Result type               | Convenience function       |
|----------|-----------------|---------------------------|----------------------------|
| `jiff`   | `temps::jiff`   | `jiff::ZonedDateTime`     | `parse_to_zoned`           |
| `time`   | `temps::time`   | `time::OffsetDateTime`    | `parse_to_offset_datetime` |
| `chrono` | `temps::chrono` | `chrono::DateTime<Local>` | `parse_to_datetime`        |

All three accept the same expressions and report the same errors.

- **`time`** has no time zone database: results keep the clock's current UTC offset, so a
  daylight-saving change between now and the result is not applied. When the local offset
  cannot be determined (on Unix, whenever the program may be multi-threaded), it falls back
  to UTC; pin the clock with `TimeProvider::at` to choose the offset yourself.
- **`chrono` is unmaintained.** RustSec advisory
  [RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543.html) (November 2026)
  covers every chrono release, so `cargo audit` and `cargo deny` flag it. The backend stays
  for existing users; prefer `jiff` or `time` in new code.

## Usage

### Basic

```rust
use temps::jiff::{parse_to_zoned, Language};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Relative times
    let meeting = parse_to_zoned("in 2 hours", Language::English)?;
    let deadline = parse_to_zoned("in 3 days", Language::English)?;
    let reminder = parse_to_zoned("in 30 Minuten", Language::German)?;

    // Day references
    let today = parse_to_zoned("today", Language::English)?;
    let tomorrow = parse_to_zoned("morgen", Language::German)?;

    // Weekdays
    let next_meeting = parse_to_zoned("next tuesday", Language::English)?;
    let last_friday = parse_to_zoned("last friday", Language::English)?;

    // Times
    let afternoon = parse_to_zoned("3:30 pm", Language::English)?;
    let morning = parse_to_zoned("09:00", Language::German)?;

    // Combined day and time
    let appointment = parse_to_zoned("tomorrow at 2:00 pm", Language::English)?;
    let termin = parse_to_zoned("Montag um 15:30", Language::German)?;

    // Date formats
    let birthday = parse_to_zoned("15/03/2024", Language::English)?;
    let holiday = parse_to_zoned("24.12.2024", Language::German)?;

    // Absolute times
    let christmas = parse_to_zoned("2024-12-25T00:00:00Z", Language::English)?;
    Ok(())
}
```

### Supported Formats

**Relative times**:
- English: `in 5 minutes`, `2 hours ago`, `5 days from now`, `in half an hour`, `in an hour and a half`, `in 1.5 hours` (90 minutes), `in 1.5 days` (1 day, then 12 hours), `in twenty-five minutes`, `in 5min`, `in 2hrs`, `in 30s` (`5m` is rejected: write `min` or `months`)
- German: `in 5 Minuten`, `vor 2 Stunden`, `in einer halben Stunde`, `vor anderthalb Tagen` (1 day, then 12 hours), `in 1,5 Stunden`, `in einer Viertelstunde`, `in 3 Stunden und 20 Minuten`, `in 2 Stunden 20 Minuten`, `in vierzehn Tagen`, `in ein paar Tagen`, `in einer viertel Stunde`, `in einem Vierteljahr`, `in einem Dreivierteljahr`, `in einem Jahr und 6 Monaten` (18 months), `in einem Vierteljahr und 2 Monaten` (5 months), `in anderthalb Tagen und 3 Stunden`, `in 5 Min.`, `in 5min`, `in 2 h`, `vor 2h`

**Day references**:
- English: `today`, `yesterday`, `tomorrow`, `the day after tomorrow`, `tonight`, `this evening`
- German: `heute`, `gestern`, `morgen`, `übermorgen`. With a time of 04:00 or later, `morgen` and `übermorgen` count from the morning after the current night, so at 01:30 `morgen früh` is today 08:00; `heute in einer Woche`, `heute vor einer Woche`, `morgen in 14 Tagen`

**Weekdays**:
- English: `monday`/`mon`, `tuesday`/`tue`/`tues`, `thursday`/`thu`/`thurs`, etc., with an optional dot
- Modifiers: `next monday`, `last friday`, `next week friday` / `friday next week` (Friday of next week), `friday last week`, `friday this week` (this week's, perhaps past), `this weekend` (this week's Saturday, perhaps past), `next weekend`, `last weekend`
- German: `Montag`/`Mo`, `Dienstag`/`Di`, etc. (capitalised, like the nouns; function words such as `um`, `in`, `nächsten` are lower-case, though the first word may start with a capital; never all-caps)
- Modifiers: `nächsten Montag` (the next Monday after today), `übernächsten Montag` (the one after that), `letzten Freitag`, `vorigen Freitag`, `Freitag nächste Woche` / `nächste Woche Freitag` (Friday of next week), `letzte Woche Freitag`, `übernächste Woche Freitag`, `diese Woche Freitag` / `Freitag dieser Woche` (this week's, perhaps past), `vorletzten Freitag`, `Freitag in 2 Wochen`, `in 2 Wochen am Freitag` (Friday of the week after next), `vorletzte Woche Freitag`, `nächste Freitagnacht` (`Nacht` is feminine), `in der Freitagnacht`, `Freitagnacht um 2` (said Saturday at 01:30, today 02:00)

**Time formats**:
- English: `3:30 pm`, `10:15 am`, `3pm`, `3 a.m.`, `14:30`, `noon`, `midnight`, `half past 3` / `quarter to four` (3:30 or 15:30, whichever comes next), `half past 3 pm`
- German: `14:30`, `9:45 Uhr`, `14.30 Uhr`, `um 15 Uhr`, `14 Uhr 30`, `um 8 Uhr abends`, `um 7 Uhr früh`, `um acht`, `um 8` (8:00 or 20:00), `acht Uhr`, `acht Uhr dreißig`, `zwanzig Uhr`, `zehn nach acht`, `fünf nach acht Uhr`, `drei vor acht`, `fünf vor halb acht`, `mittags`, `um Mitternacht`, `halb vier` (3:30 or 15:30, whichever comes next), `Viertel nach drei`, `viertel acht` (7:15 or 19:15), `dreiviertel vier` (3:45 or 15:45)

**Combined day and time**:
- English: `tomorrow at 3:30 pm`, `next monday at 9:00 am`, `tomorrow 3pm`, `tomorrow at 9` (09:00), `monday at 5` (17:00), `today at 9` (9:00 or 21:00, whichever has not passed), `tonight at 9` (21:00), `this afternoon at 3`, `tomorrow evening at 8`, `noon tomorrow`, `today at midnight` (the midnight that ends today)
- German: `morgen um 14:30`, `nächsten Montag um 21:00 Uhr`, `morgen um halb vier` (15:30), `heute Abend`, `heute Abend um 8 Uhr` (20:00), `morgen 15 Uhr`, `Freitag, 20 Uhr`, `heute Abend, 20 Uhr`, `Mo 15:30`, `morgen mittags`, `heute zu Mittag`, `morgen früh`, `Freitagabend`, `heute um Mitternacht` (the midnight that ends today)

**Date formats**:
- English: `15 march 2024`, `march 15th, 2024`, `the 15th of march 2024`, `friday, march 15 2024` (the weekday must match), `15th march 2024 at 14:30`, `15.03.2024`, `2024/03/15`, `15/03/2024` and `03/15/2024` (read whichever way is a date; `03/04/2024` is rejected as ambiguous); without a year, the next occurrence: `on march 15th`, `march 15 at 3pm`
- German: `15.03.2024` (DD.MM.YYYY), `05.03.24`, `am 15. März 2024`, `3. Sept. 2025`, `15.03.2024 um 14 Uhr`, `15.03.2024 14:30`, `Freitag, 15.03.2024`, `Freitag, den 15. März 2024`, `am Freitag, den 15. März 2024` (the weekday must match), `am 15. März abends` (18:00); without a year, the next occurrence: `am 1. März`, `15.03.`, `am ersten März um 14 Uhr`

**Special keywords**:
- English: `now`
- German: `jetzt`

**ISO 8601**: `2024-01-15T10:30:00Z`

Time units: seconds, minutes, hours, days, weeks, months, years

### Advanced

```rust
// Direct parser access: every item of the parser is re-exported by `temps::jiff`
// (and `temps::time`, `temps::chrono`), so no extra dependency is needed.
use temps::jiff::{parse, Language, TimeExpression};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let expr = parse("in 3 hours", Language::English)?;
    match &expr {
        TimeExpression::Relative(rel) => println!("{} {:?} {:?}", rel.amount, rel.unit, rel.direction),
        TimeExpression::Absolute(abs) => println!("ISO date: {:04}-{:02}-{:02}", abs.year, abs.month, abs.day),
        TimeExpression::Now => println!("Right now!"),
        TimeExpression::Day(day) => println!("Day reference: {:?}", day),
        TimeExpression::Time(time) => println!("Time: {:02}:{:02}", time.hour, time.minute),
        TimeExpression::DayTime(dt) => println!("Day + time: {:?} at {:02}:{:02}", dt.day, dt.time.hour, dt.time.minute),
        TimeExpression::Date(date) => println!("Date: {:02}/{:02}/{:04}", date.day, date.month, date.year),
        TimeExpression::LaterToday => println!("Later today"),
        // `TimeExpression` is `#[non_exhaustive]`: later releases may add variants.
        _ => println!("Something newer: {:?}", expr),
    }
    Ok(())
}
```

## License

Licensed under either of

 * Apache License, Version 2.0
   ([LICENSE-APACHE](LICENSE-APACHE) or http://www.apache.org/licenses/LICENSE-2.0)
 * MIT license
   ([LICENSE-MIT](LICENSE-MIT) or http://opensource.org/licenses/MIT)

at your option.
