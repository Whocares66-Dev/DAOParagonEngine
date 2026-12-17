//! Dates and durations as the interface writes them: `DateTimeLocalization` over table 0xA2 `datetimelocalization`
//! (0x0061FBA0 to 0x006208D0, lib-agent's reconciled batch 01; ApplyDateTimeFormat read in Ghidra). A row by its
//! LocalizationTag, the player's locale falling back to en-us (0x0061FD34, 0x0061FD5C). The times are the local time,
//! as in the exe's `localtime` call. The patterns and row search are in paragon-core's `panels::datetime`.

use crate::tables::Tables;
use crate::talk_tables::Talks;
use paragon_assets::Index;
use paragon_core::gui::panels::datetime::{DATE_FORMAT_COLUMN, Dates, Parts, read_column};

/// Table 0xA2 `datetimelocalization` (pushed to `GdaStore::FindTable` at 0x0061FBF8).
const TABLE: i32 = 162;
/// The locale used for the save catalog dates.
const LOCALE: &str = "en-us";
/// AM, and PM one after (`(hour > 11) + 0x5243F`).
const AM: u32 = 0x5243F;
/// The month names' strings, January first (the table 0x00B04628).
const MONTHS: u32 = 336_947;

/// The locale's cells of the table's `columns` (core's `read_column`).
fn read_columns<const N: usize>(install: &Index, locale: &str, columns: [&str; N]) -> [String; N] {
    let rows = install.worksheet_rows(TABLE).unwrap_or_default();
    let cell = |row: i32, column: &str| {
        install
            .worksheet_cell(TABLE, row, column)
            .ok()
            .and_then(|c| c.text().map(str::to_owned))
    };
    columns.map(|column| read_column(&rows, &cell, locale, column))
}

/// The locale's patterns and words, read from the table and the talk table.
pub fn dates(install: &Index, talks: &Talks) -> Dates {
    let [date_time, elapsed] = read_columns(install, LOCALE, ["DateTimeFormat", "ElapsedTimeFormat"]);
    Dates {
        date_time,
        elapsed,
        ..date_words(talks, LOCALE)
    }
}

fn date_words(talks: &Talks, locale: &str) -> Dates {
    let text = |id: u32| talks.string(id).unwrap_or_default();
    Dates {
        locale: locale.to_owned(),
        am_pm: [text(AM), text(AM + 1)],
        months: (0..12).map(|m| text(MONTHS + m)).collect(),
        ..Dates::default()
    }
}

/// Formatting settings shared by the journal's release dates and offer sizes.
pub fn content_formats(install: &Index, talks: &Talks, locale: &str) -> (Dates, String, [char; 2]) {
    let [date, thousands, decimal] = read_columns(
        install,
        locale,
        [DATE_FORMAT_COLUMN, "ThousandSeparator", "DecimalSeparator"],
    );
    let separators = [thousands, decimal].map(|cell| cell.chars().next().unwrap_or_default());
    (date_words(talks, locale), date, separators)
}

/// Both catalog rows use the same elapsed play time and local file timestamp.
pub(super) fn save_times(dates: &Dates, seconds_played: i32, unix: u64) -> (String, String) {
    use chrono::{Datelike, Local, TimeZone, Timelike};
    let elapsed = dates.format_elapsed_time(i64::from(seconds_played));
    let local = Local.timestamp_opt(unix as i64, 0).single().map(|t| Parts {
        year: t.year(),
        month: t.month(),
        day: t.day(),
        hour: t.hour(),
        minute: t.minute(),
    });
    (elapsed, local.map_or_else(String::new, |p| dates.date_and_time(p)))
}
