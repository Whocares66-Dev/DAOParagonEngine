//! Dates and durations as the interface writes them: `DateTimeLocalization` over table 0xA2 `datetimelocalization`
//! (0x0061FBA0 to 0x006208D0, lib-agent's reconciled batch 01; ApplyDateTimeFormat read in Ghidra). A row by its
//! LocalizationTag, the player's locale falling back to en-us (0x0061FD34, 0x0061FD5C). Paragon plays in en-us (as
//! `bindings.rs`), and the times are the local time, as the exe's `localtime` call. The patterns' rules, and the row
//! search, are paragon-core's `panels::datetime`.

use crate::conversation::dialogue::talks::Talks;
use paragon_assets::Index;
use paragon_core::gui::panels::datetime::{DATE_FORMAT_COLUMN, Dates, Parts, read_column};
use paragon_data::tables::Tables;

/// Table 0xA2 `datetimelocalization` (pushed to `GdaStore::FindTable` at 0x0061FBF8).
const TABLE: i32 = 162;
/// The locale Paragon plays in (the exe's client option +0x118).
const LOCALE: &str = "en-us";
/// AM, and PM one after (`(hour > 11) + 0x5243F`).
const AM: u32 = 0x5243F;
/// The month names' strings, January first (the table 0x00B04628).
const MONTHS: u32 = 336_947;

/// The locale's cells of the table's `columns` (core's `read_column`).
fn read_columns<const N: usize>(install: &Index, columns: [&str; N]) -> [String; N] {
    let rows = install.worksheet_rows(TABLE).unwrap_or_default();
    let cell = |row: i32, column: &str| {
        install
            .worksheet_cell(TABLE, row, column)
            .ok()
            .and_then(|c| c.text().map(str::to_owned))
    };
    columns.map(|column| read_column(&rows, &cell, LOCALE, column))
}

/// The locale's patterns and words, read from the table and the talk table.
pub fn dates(install: &Index, talks: &Talks) -> Dates {
    let [date_time, elapsed] = read_columns(install, ["DateTimeFormat", "ElapsedTimeFormat"]);
    let text = |id: u32| talks.string(id).unwrap_or_default();
    Dates {
        locale: LOCALE.to_owned(),
        date_time,
        elapsed,
        am_pm: [text(AM), text(AM + 1)],
        months: (0..12).map(|m| text(MONTHS + m)).collect(),
    }
}

/// The locale's `DateFormat` pattern, the one `FormatDate` (0x006208A0) writes a date with.
pub fn date_pattern(install: &Index) -> String {
    let [pattern] = read_columns(install, [DATE_FORMAT_COLUMN]);
    pattern
}

/// `FormatDateAndTime` (0x006208D0): the DateTimeFormat pattern over a moment.
pub fn date_and_time(dates: &Dates, unix: u64) -> String {
    use chrono::{Datelike, Local, TimeZone, Timelike};
    let Some(t) = Local.timestamp_opt(unix as i64, 0).single() else {
        return String::new();
    };
    dates.date_and_time(Parts {
        year: t.year(),
        month: t.month(),
        day: t.day(),
        hour: t.hour(),
        minute: t.minute(),
    })
}
