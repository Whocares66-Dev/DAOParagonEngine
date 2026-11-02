//! Dates and durations as the interface writes them: `DateTimeLocalization` over table 0xA2 `datetimelocalization` (0x0061FBA0 to
//! 0x006208D0, lib-agent's reconciled batch 01; ApplyDateTimeFormat read in Ghidra). A row by its LocalizationTag, the player's
//! locale falling back to en-us (0x0061FD34, 0x0061FD5C). Paragon plays in en-us (as `bindings.rs`), and the times are the local
//! time, as the exe's `localtime` call.

use crate::conversation::dialogue::Talks;
use daolib_sys::Index;

const TABLE: i32 = 162;
/// The locale Paragon plays in (the exe's client option +0x118).
const LOCALE: &str = "en-us";
/// AM, and PM one after (`(hour > 11) + 0x5243F`).
const AM: u32 = 0x5243F;
/// The month names' strings, January first (the table 0x00B04628).
const MONTHS: u32 = 336_947;

/// The locale's patterns and the words they use.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dates {
    locale: String,
    date_time: String,
    elapsed: String,
    am_pm: [String; 2],
    months: Vec<String>,
}

/// One moment's parts, as `localtime` gives them; `month` from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

impl Dates {
    pub fn of(install: &Index, talks: &Talks) -> Self {
        let rows = install.worksheet_rows(TABLE).unwrap_or_default();
        let column = |tag: &str, name: &str| {
            rows.iter()
                .find(|row| {
                    install
                        .worksheet_cell(TABLE, **row, "LocalizationTag")
                        .ok()
                        .and_then(|c| c.text().map(|t| t == tag))
                        .unwrap_or(false)
                })
                .and_then(|row| install.worksheet_cell(TABLE, *row, name).ok())
                .and_then(|c| c.text().map(str::to_owned))
        };
        let read = |name: &str| {
            column(LOCALE, name)
                .or_else(|| column("en-us", name))
                .unwrap_or_default()
        };
        let text = |id: u32| talks.string(id).unwrap_or_default();
        Self {
            locale: LOCALE.to_owned(),
            date_time: read("DateTimeFormat"),
            elapsed: read("ElapsedTimeFormat"),
            am_pm: [text(AM), text(AM + 1)],
            months: (0..12).map(|m| text(MONTHS + m)).collect(),
        }
    }

    /// `FormatElapsedTime` (0x0061FDB0): `[hh]` with %d, `[mm]` and `[ss]` with %02d.
    pub fn elapsed(&self, seconds: i64) -> String {
        self.elapsed
            .replace("[hh]", &(seconds / 3600).to_string())
            .replace("[mm]", &format!("{:02}", seconds / 60 % 60))
            .replace("[ss]", &format!("{:02}", seconds % 60))
    }

    /// `FormatDateAndTime` (0x006208D0): the DateTimeFormat pattern over a moment.
    pub fn date_and_time(&self, unix: u64) -> String {
        use chrono::{Datelike, Local, TimeZone, Timelike};
        let Some(t) = Local.timestamp_opt(unix as i64, 0).single() else {
            return String::new();
        };
        self.apply(
            &self.date_time,
            Parts {
                year: t.year(),
                month: t.month(),
                day: t.day(),
                hour: t.hour(),
                minute: t.minute(),
            },
        )
    }

    /// `ApplyDateTimeFormat` (0x0061FFE0), its tokens in its order. In fr-fr the 1st of a month is "1er" (the `%der`, 0x00B046F4), and
    /// the twelve-hour clock is 12 for hour 0, the hour up to 12, else the hour less 12.
    fn apply(&self, pattern: &str, p: Parts) -> String {
        let day = if p.day == 1 && self.locale.eq_ignore_ascii_case("fr-fr") {
            "1er".to_owned()
        } else {
            p.day.to_string()
        };
        let twelve = match p.hour {
            0 => 12,
            1..=12 => p.hour,
            _ => p.hour - 12,
        };
        pattern
            .replace("[d]", &day)
            .replace("[dd]", &format!("{:02}", p.day))
            .replace(
                "[mon]",
                self.months.get(p.month as usize - 1).map_or("", String::as_str),
            )
            .replace("[M]", &p.month.to_string())
            .replace("[MM]", &format!("{:02}", p.month))
            .replace("[yyyy]", &p.year.to_string())
            .replace("[12h]", &twelve.to_string())
            .replace("[24h]", &p.hour.to_string())
            .replace("[AM/PM]", &self.am_pm[usize::from(p.hour > 11)])
            .replace("[mm]", &format!("{:02}", p.minute))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dates(locale: &str) -> Dates {
        Dates {
            locale: locale.into(),
            elapsed: "[hh]:[mm]:[ss]".into(),
            am_pm: ["AM".into(), "PM".into()],
            months: vec!["January".into()],
            ..Dates::default()
        }
    }

    const NOON_FIRST: Parts = Parts {
        year: 2026,
        month: 1,
        day: 1,
        hour: 12,
        minute: 5,
    };

    /// The hours %d, the minutes and seconds %02d (0x0061FE47, 0x0061FEC3, 0x0061FF44).
    #[test]
    fn a_duration_pads_all_but_its_hours() {
        assert_eq!(dates("en-us").elapsed(3 * 3600 + 7 * 60 + 9), "3:07:09");
        assert_eq!(dates("en-us").elapsed(100 * 3600), "100:00:00");
    }

    /// The patterns of the shipped table's rows.
    #[test]
    fn the_patterns_take_their_tokens() {
        let d = dates("en-us");
        assert_eq!(
            d.apply("[12h]:[mm] [AM/PM], [d]/[M]/[yyyy]", NOON_FIRST),
            "12:05 PM, 1/1/2026"
        );
        assert_eq!(d.apply("[24h]:[mm] [dd].[MM].[yyyy]", NOON_FIRST), "12:05 01.01.2026");
        assert_eq!(d.apply("[mon]", NOON_FIRST), "January");
    }

    /// The hour's edges (0x0061FFE0): 0 is 12 AM, 12 is 12 PM, 13 is 1 PM.
    #[test]
    fn the_twelve_hour_clock_at_its_edges() {
        let d = dates("en-us");
        let at = |hour| Parts { hour, ..NOON_FIRST };
        assert_eq!(d.apply("[12h] [AM/PM]", at(0)), "12 AM");
        assert_eq!(d.apply("[12h] [AM/PM]", at(11)), "11 AM");
        assert_eq!(d.apply("[12h] [AM/PM]", at(12)), "12 PM");
        assert_eq!(d.apply("[12h] [AM/PM]", at(13)), "1 PM");
    }

    /// fr-fr writes the first as "1er" and only the first.
    #[test]
    fn french_writes_the_first_of_the_month() {
        let d = dates("fr-fr");
        assert_eq!(d.apply("[d]", NOON_FIRST), "1er");
        assert_eq!(d.apply("[d]", Parts { day: 2, ..NOON_FIRST }), "2");
        assert_eq!(dates("en-us").apply("[d]", NOON_FIRST), "1");
    }
}
