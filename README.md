# temps

[![](https://img.shields.io/crates/v/temps.svg)](https://crates.io/crates/temps)
[![](https://github.com/icepuma/temps/actions/workflows/ci.yml/badge.svg)](https://github.com/icepuma/temps/actions/workflows/ci.yml)
[![](https://img.shields.io/crates/d/temps.svg)](https://crates.io/crates/temps)

`temps` or `[tã]` is a library for working with time and dates in Rust. Parse human-readable time expressions.

```rust
use temps::chrono::{parse_to_datetime, Language};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // English
    let dt = parse_to_datetime("in 3 hours", Language::English)?;
    let dt = parse_to_datetime("5 minutes ago", Language::English)?;
    let dt = parse_to_datetime("tomorrow", Language::English)?;
    let dt = parse_to_datetime("next monday", Language::English)?;
    let dt = parse_to_datetime("2024-12-25T15:30:00Z", Language::English)?;

    // German
    let dt = parse_to_datetime("in 3 Stunden", Language::German)?;
    let dt = parse_to_datetime("vor 5 Minuten", Language::German)?;
    let dt = parse_to_datetime("morgen", Language::German)?;
    let dt = parse_to_datetime("nächsten Montag", Language::German)?;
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
- 🔧 Works with `chrono` and `jiff`

## Installation

```toml
[dependencies]
# With chrono
temps = { version = "6", features = ["chrono"] }

# With jiff
temps = { version = "6", features = ["jiff"] }
```

## Usage

### Basic

```rust
use temps::chrono::{parse_to_datetime, Language};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Relative times
    let meeting = parse_to_datetime("in 2 hours", Language::English)?;
    let deadline = parse_to_datetime("in 3 days", Language::English)?;
    let reminder = parse_to_datetime("in 30 Minuten", Language::German)?;

    // Day references
    let today = parse_to_datetime("today", Language::English)?;
    let tomorrow = parse_to_datetime("morgen", Language::German)?;

    // Weekdays
    let next_meeting = parse_to_datetime("next tuesday", Language::English)?;
    let last_friday = parse_to_datetime("last friday", Language::English)?;

    // Times
    let afternoon = parse_to_datetime("3:30 pm", Language::English)?;
    let morning = parse_to_datetime("09:00", Language::German)?;

    // Combined day and time
    let appointment = parse_to_datetime("tomorrow at 2:00 pm", Language::English)?;
    let termin = parse_to_datetime("Montag um 15:30", Language::German)?;

    // Date formats
    let birthday = parse_to_datetime("15/03/2024", Language::English)?;
    let holiday = parse_to_datetime("24.12.2024", Language::German)?;

    // Absolute times
    let christmas = parse_to_datetime("2024-12-25T00:00:00Z", Language::English)?;
    Ok(())
}
```

### Supported Formats

**Relative times**:
- English: `in 5 minutes`, `2 hours ago`
- German: `in 5 Minuten`, `vor 2 Stunden`, `in einer halben Stunde`, `vor anderthalb Tagen` (1 day, then 12 hours), `in 1,5 Stunden`, `in einer Viertelstunde`, `in 3 Stunden und 20 Minuten`, `in 2 Stunden 20 Minuten`, `in vierzehn Tagen`, `in ein paar Tagen`, `in einer viertel Stunde`, `in einem Vierteljahr`, `in einem Dreivierteljahr`, `in einem Jahr und 6 Monaten` (18 months), `in einem Vierteljahr und 2 Monaten` (5 months), `in anderthalb Tagen und 3 Stunden`, `in 5 Min.`, `in 5min`, `in 2 h`, `vor 2h`

**Day references**:
- English: `today`, `yesterday`, `tomorrow`
- German: `heute`, `gestern`, `morgen`, `übermorgen` (with a time from 04:00, said before 04:00 they count from the coming morning), `heute in einer Woche`, `heute vor einer Woche`, `morgen in 14 Tagen`

**Weekdays**:
- English: `monday`/`mon`, `tuesday`/`tue`, etc.
- Modifiers: `next monday`, `last friday`
- German: `Montag`/`Mo`, `Dienstag`/`Di`, etc. (capitalised, like the nouns; function words such as `um`, `in`, `nächsten` are lower-case, though the first word may start with a capital; never all-caps)
- Modifiers: `nächsten Montag` (the next Monday after today), `übernächsten Montag` (the one after that), `letzten Freitag`, `vorigen Freitag`, `Freitag nächste Woche` / `nächste Woche Freitag` (Friday of next week), `letzte Woche Freitag`, `übernächste Woche Freitag`, `diese Woche Freitag` / `Freitag dieser Woche` (this week's, perhaps past), `vorletzten Freitag`, `Freitag in 2 Wochen`, `in 2 Wochen am Freitag` (Friday of the week after next), `vorletzte Woche Freitag`, `nächste Freitagnacht` (`Nacht` is feminine), `in der Freitagnacht`, `Freitagnacht um 2` (said Saturday at 01:30, today 02:00)

**Time formats**:
- English: `3:30 pm`, `10:15 am`, `14:30`
- German: `14:30`, `9:45 Uhr`, `14.30 Uhr`, `um 15 Uhr`, `14 Uhr 30`, `um 8 Uhr abends`, `um 7 Uhr früh`, `um acht`, `um 8` (8:00 or 20:00), `acht Uhr`, `acht Uhr dreißig`, `zwanzig Uhr`, `zehn nach acht`, `fünf nach acht Uhr`, `drei vor acht`, `fünf vor halb acht`, `mittags`, `um Mitternacht`, `halb vier` (3:30 or 15:30, whichever comes next), `Viertel nach drei`, `viertel acht` (7:15 or 19:15), `dreiviertel vier` (3:45 or 15:45)

**Combined day and time**:
- English: `tomorrow at 3:30 pm`, `next monday at 9:00 am`
- German: `morgen um 14:30`, `nächsten Montag um 21:00 Uhr`, `morgen um halb vier` (15:30), `heute Abend`, `heute Abend um 8 Uhr` (20:00), `morgen 15 Uhr`, `Freitag, 20 Uhr`, `heute Abend, 20 Uhr`, `Mo 15:30`, `morgen mittags`, `heute zu Mittag`, `morgen früh`, `Freitagabend`, `heute um Mitternacht` (the midnight that ends today)

**Date formats**:
- English: `15/03/2024`, `31-12-2025` (DD/MM/YYYY or DD-MM-YYYY)
- German: `15.03.2024` (DD.MM.YYYY), `05.03.24`, `am 15. März 2024`, `3. Sept. 2025`, `15.03.2024 um 14 Uhr`, `15.03.2024 14:30`, `Freitag, 15.03.2024`, `Freitag, den 15. März 2024`, `am Freitag, den 15. März 2024` (the weekday must match), `am 15. März abends` (18:00); without a year, the next occurrence: `am 1. März`, `15.03.`, `am ersten März um 14 Uhr`

**Special keywords**:
- English: `now`
- German: `jetzt`

**ISO 8601**: `2024-01-15T10:30:00Z`

Time units: seconds, minutes, hours, days, weeks, months, years

### Advanced

```rust
// Direct parser access: every item of the parser is re-exported by `temps::chrono`
// (and `temps::jiff`), so no extra dependency is needed.
use temps::chrono::{parse, Language, TimeExpression};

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
