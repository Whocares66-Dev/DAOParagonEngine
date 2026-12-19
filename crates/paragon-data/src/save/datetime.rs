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

/// The active locale's patterns and words, read from the table and the talk table.
pub fn dates(install: &Index, talks: &Talks) -> Dates {
    dates_for_locale(install, talks, &paragon_assets::language())
}

/// The `locale`'s patterns and words, read from table 0xA2 (`datetimelocalization`, falling back to `en-us` in
/// core's [`read_column`]) and the talk table.
pub fn dates_for_locale(install: &Index, talks: &Talks, locale: &str) -> Dates {
    let locale = locale.to_ascii_lowercase();
    let [date_time, elapsed] = read_columns(install, &locale, ["DateTimeFormat", "ElapsedTimeFormat"]);
    Dates {
        date_time,
        elapsed,
        ..date_words(talks, &locale)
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
    let locale = locale.to_ascii_lowercase();
    let [date, thousands, decimal] = read_columns(
        install,
        &locale,
        [DATE_FORMAT_COLUMN, "ThousandSeparator", "DecimalSeparator"],
    );
    let separators = [thousands, decimal].map(|cell| cell.chars().next().unwrap_or_default());
    (date_words(talks, &locale), date, separators)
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

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_formats::gda;
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec as F, Writer};

    fn make_m2da_base(rows: &[(i32, &str)]) -> Vec<u8> {
        let mut w = Writer::new("G2DA", "V0.2");
        let cols = w.add_template("colm", &[F::scalar(10001, Type::U32)]);
        let row_tmpl = w.add_template("rows", &[F::scalar(10005, Type::S32), F::scalar(10006, Type::String)]);
        let root = w.root(
            "gtop",
            &[F::of_struct(10002, cols, LIST), F::of_struct(10003, row_tmpl, LIST)],
        );
        let columns = w.structs(root, 10002, 2);
        w.u32(columns[0], 10001, gda::ID);
        w.u32(columns[1], 10001, gda::hash("Worksheet"));
        let out_rows = w.structs(root, 10003, rows.len());
        for (node, &(id, name)) in out_rows.into_iter().zip(rows) {
            w.i32(node, 10005, id);
            w.string(node, 10006, name);
        }
        w.save()
    }

    fn make_datetime_table(rows: &[(i32, &str, &str, &str)]) -> Vec<u8> {
        let mut w = Writer::new("G2DA", "V0.2");
        let cols = w.add_template("colm", &[F::scalar(10001, Type::U32)]);
        let row_tmpl = w.add_template(
            "rows",
            &[
                F::scalar(10005, Type::S32),
                F::scalar(10006, Type::String),
                F::scalar(10007, Type::String),
                F::scalar(10008, Type::String),
            ],
        );
        let root = w.root(
            "gtop",
            &[F::of_struct(10002, cols, LIST), F::of_struct(10003, row_tmpl, LIST)],
        );
        let columns = w.structs(root, 10002, 4);
        w.u32(columns[0], 10001, gda::ID);
        w.u32(columns[1], 10001, gda::hash("LocalizationTag"));
        w.u32(columns[2], 10001, gda::hash("DateTimeFormat"));
        w.u32(columns[3], 10001, gda::hash("ElapsedTimeFormat"));
        let out_rows = w.structs(root, 10003, rows.len());
        for (node, &(id, tag, dt, elapsed)) in out_rows.into_iter().zip(rows) {
            w.i32(node, 10005, id);
            w.string(node, 10006, tag);
            w.string(node, 10007, dt);
            w.string(node, 10008, elapsed);
        }
        w.save()
    }

    #[test]
    fn dates_for_locale_selects_requested_locale_and_falls_back_to_en_us() {
        let game = std::env::temp_dir().join(format!("paragon-datetime-locale-{}", std::process::id()));
        let index = Index::build(&game, None, None).unwrap();
        index.add_virtual_file(
            "test",
            "m2da_base.gda",
            make_m2da_base(&[(TABLE, "datetimelocalization")]),
        );
        index.add_virtual_file(
            "test",
            "datetimelocalization.gda",
            make_datetime_table(&[
                (1, "en-us", "%m/%d/%Y %I:%M %p", "%H:%M:%S"),
                (2, "fr-fr", "%d/%m/%Y %H:%M", "%Hh%M"),
                (3, "de-de", "%d.%m.%Y %H:%M", "%H:%M"),
            ]),
        );
        let talks = Talks::default();

        let fr = dates_for_locale(&index, &talks, "FR-FR");
        assert_eq!(fr.locale, "fr-fr");
        assert_eq!(fr.date_time, "%d/%m/%Y %H:%M");
        assert_eq!(fr.elapsed, "%Hh%M");

        let de = dates_for_locale(&index, &talks, "de-de");
        assert_eq!(de.date_time, "%d.%m.%Y %H:%M");
        assert_eq!(de.elapsed, "%H:%M");

        let fallback = dates_for_locale(&index, &talks, "ja-jp");
        assert_eq!(fallback.locale, "ja-jp");
        assert_eq!(fallback.date_time, "%m/%d/%Y %I:%M %p");
        assert_eq!(fallback.elapsed, "%H:%M:%S");
    }
}
