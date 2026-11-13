//! Dates and durations as the interface writes them: the patterns and words of `DateTimeLocalization` (0x0061FBA0 to 0x006208D0)
//! and `ApplyDateTimeFormat` (0x0061FFE0). Moved from the app's ui/datetime.rs (#392), which reads the table and the clock.

/// The column naming each row's locale (its hash 0x2496775E pushed at 0x0061FC33).
pub const TAG_COLUMN: &str = "LocalizationTag";
/// The locale a column falls back to (the string 0x00ADFF18, pushed at 0x0061FD42).
pub const FALLBACK_LOCALE: &str = "en-us";

/// `DateTimeLocalization::ReadColumnForTag` (0x0061FBA0): the first of the table's `rows` whose LocalizationTag is `tag`,
/// its `column`'s text, `cell` reading a row's column (none where the cell holds no text). None where no row has the tag,
/// or the table is not there (no rows). A row found ends the search even when its cell is empty: the text is then empty,
/// and the exe still returns true (0x0061FC87).
pub fn read_column_for_tag<R: Copy>(
    rows: &[R],
    cell: &impl Fn(R, &str) -> Option<String>,
    tag: &str,
    column: &str,
) -> Option<String> {
    let row = rows
        .iter()
        .find(|row| cell(**row, TAG_COLUMN).as_deref() == Some(tag))?;
    Some(cell(*row, column).unwrap_or_default())
}

/// `DateTimeLocalization::ReadColumn` (0x0061FCC0): the `column` of the player's `locale`'s row, else of en-us's
/// (0x0061FD34, 0x0061FD5C); empty where neither row is there.
pub fn read_column<R: Copy>(
    rows: &[R],
    cell: &impl Fn(R, &str) -> Option<String>,
    locale: &str,
    column: &str,
) -> String {
    read_column_for_tag(rows, cell, locale, column)
        .or_else(|| read_column_for_tag(rows, cell, FALLBACK_LOCALE, column))
        .unwrap_or_default()
}

/// The locale's patterns and the words they use.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dates {
    pub locale: String,
    pub date_time: String,
    pub elapsed: String,
    pub am_pm: [String; 2],
    pub months: Vec<String>,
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
    /// `FormatElapsedTime` (0x0061FDB0): `[hh]` with %d, `[mm]` and `[ss]` with %02d; a count of zero or less gives
    /// 0:00:00 (the branch at 0x0061FDED leaves the three parts 0 unless seconds > 0).
    pub fn format_elapsed_time(&self, seconds: i64) -> String {
        let seconds = seconds.max(0);
        self.elapsed
            .replace("[hh]", &(seconds / 3600).to_string())
            .replace("[mm]", &format!("{:02}", seconds / 60 % 60))
            .replace("[ss]", &format!("{:02}", seconds % 60))
    }

    /// `FormatDateAndTime` (0x006208D0): the DateTimeFormat pattern over a moment.
    pub fn date_and_time(&self, p: Parts) -> String {
        self.apply_date_time_format(&self.date_time, p)
    }

    /// `ApplyDateTimeFormat` (0x0061FFE0), its tokens in its order. In fr-fr the 1st of a month is "1er" (the `%der`, 0x00B046F4), and
    /// the twelve-hour clock is 12 for hour 0, the hour up to 12, else the hour less 12.
    pub fn apply_date_time_format(&self, pattern: &str, p: Parts) -> String {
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
            months: vec!["January".into(), "February".into(), "March".into()],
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

    /// A table: each row its cells by column name (a column absent where the cell holds no text).
    fn table(rows: &[&[(&str, &str)]]) -> (Vec<usize>, impl Fn(usize, &str) -> Option<String>) {
        let owned: Vec<Vec<(String, String)>> = rows
            .iter()
            .map(|r| r.iter().map(|(c, v)| (c.to_string(), v.to_string())).collect())
            .collect();
        let ids = (0..owned.len()).collect();
        let cell = move |row: usize, column: &str| owned[row].iter().find(|(c, _)| c == column).map(|(_, v)| v.clone());
        (ids, cell)
    }

    /// The row whose LocalizationTag is the tag gives its column (0x0061FC43 to 0x0061FC81).
    #[test]
    fn the_tagged_row_gives_its_column() {
        let (rows, cell) = table(&[
            &[(TAG_COLUMN, "fr-fr"), ("DateTimeFormat", "a")],
            &[(TAG_COLUMN, "de-de"), ("DateTimeFormat", "b")],
        ]);
        assert_eq!(
            read_column_for_tag(&rows, &cell, "de-de", "DateTimeFormat").as_deref(),
            Some("b")
        );
        assert_eq!(
            read_column_for_tag(&rows, &cell, "fr-fr", "DateTimeFormat").as_deref(),
            Some("a")
        );
    }

    /// The first row with the tag wins: the loop breaks at 0x0061FC51.
    #[test]
    fn the_first_row_with_the_tag_wins() {
        let (rows, cell) = table(&[
            &[(TAG_COLUMN, "x"), ("C", "first")],
            &[(TAG_COLUMN, "x"), ("C", "second")],
        ]);
        assert_eq!(read_column_for_tag(&rows, &cell, "x", "C").as_deref(), Some("first"));
    }

    /// No row with the tag: false (0x0061FC6B), and the tag is matched exactly.
    #[test]
    fn no_row_with_the_tag_is_none() {
        let (rows, cell) = table(&[&[(TAG_COLUMN, "fr-fr"), ("C", "a")]]);
        assert_eq!(read_column_for_tag(&rows, &cell, "de-de", "C"), None);
        assert_eq!(read_column_for_tag(&rows, &cell, "FR-FR", "C"), None);
    }

    /// No table (no rows): false (0x0061FC9A, 0x0061FC6B).
    #[test]
    fn no_table_is_none() {
        let (rows, cell) = table(&[]);
        assert_eq!(read_column_for_tag(&rows, &cell, "en-us", "C"), None);
    }

    /// A row found returns true whatever its cell holds (0x0061FC87): an empty cell is empty text, not none.
    #[test]
    fn a_found_row_with_no_cell_is_empty_text() {
        let (rows, cell) = table(&[&[(TAG_COLUMN, "fr-fr")], &[(TAG_COLUMN, "fr-fr"), ("C", "later")]]);
        assert_eq!(read_column_for_tag(&rows, &cell, "fr-fr", "C").as_deref(), Some(""));
    }

    /// ReadColumn (0x0061FCC0) takes the locale's row, else en-us's (0x0061FD5C), else nothing.
    #[test]
    fn read_column_falls_back_to_en_us_only_without_the_locales_row() {
        let (rows, cell) = table(&[
            &[(TAG_COLUMN, FALLBACK_LOCALE), ("C", "us")],
            &[(TAG_COLUMN, "fr-fr"), ("C", "fr")],
            &[(TAG_COLUMN, "de-de")],
        ]);
        assert_eq!(read_column(&rows, &cell, "fr-fr", "C"), "fr");
        assert_eq!(read_column(&rows, &cell, "it-it", "C"), "us");
        assert_eq!(read_column(&rows, &cell, "de-de", "C"), "");
        let (none, cell) = table(&[&[(TAG_COLUMN, "fr-fr"), ("C", "fr")]]);
        assert_eq!(read_column(&none, &cell, "it-it", "C"), "");
    }

    /// The hours %d, the minutes and seconds %02d (0x0061FE47, 0x0061FEC3, 0x0061FF44).
    #[test]
    fn a_duration_pads_all_but_its_hours() {
        assert_eq!(dates("en-us").format_elapsed_time(3 * 3600 + 7 * 60 + 9), "3:07:09");
        assert_eq!(dates("en-us").format_elapsed_time(100 * 3600), "100:00:00");
    }

    /// Whole patterns: every token in one string, the text between them kept.
    #[test]
    fn the_patterns_take_their_tokens() {
        let d = dates("en-us");
        assert_eq!(
            d.apply_date_time_format("[12h]:[mm] [AM/PM], [d]/[M]/[yyyy]", NOON_FIRST),
            "12:05 PM, 1/1/2026"
        );
        assert_eq!(
            d.apply_date_time_format("[24h]:[mm] [dd].[MM].[yyyy]", NOON_FIRST),
            "12:05 01.01.2026"
        );
        assert_eq!(d.apply_date_time_format("[mon]", NOON_FIRST), "January");
    }

    /// [d] is the day, %d (0x006200F7).
    #[test]
    fn the_day_is_unpadded() {
        let d = dates("en-us");
        assert_eq!(d.apply_date_time_format("[d]", Parts { day: 7, ..NOON_FIRST }), "7");
        assert_eq!(d.apply_date_time_format("[d]", Parts { day: 23, ..NOON_FIRST }), "23");
    }

    /// fr-fr, in any case, writes the first as "1er" (0x00620087, `%der` 0x00B046F4), and only the first.
    #[test]
    fn french_writes_the_first_of_the_month() {
        let d = dates("fr-fr");
        assert_eq!(d.apply_date_time_format("[d]", NOON_FIRST), "1er");
        assert_eq!(d.apply_date_time_format("[d]", Parts { day: 2, ..NOON_FIRST }), "2");
        assert_eq!(dates("FR-fr").apply_date_time_format("[d]", NOON_FIRST), "1er");
        assert_eq!(dates("en-us").apply_date_time_format("[d]", NOON_FIRST), "1");
        // [dd] is not [d]: the padded day keeps its zero in fr-fr.
        assert_eq!(d.apply_date_time_format("[dd]", NOON_FIRST), "01");
    }

    /// [dd] is the day, %02d (0x0062016E).
    #[test]
    fn the_padded_day_has_two_digits() {
        let d = dates("en-us");
        assert_eq!(d.apply_date_time_format("[dd]", Parts { day: 7, ..NOON_FIRST }), "07");
        assert_eq!(d.apply_date_time_format("[dd]", Parts { day: 23, ..NOON_FIRST }), "23");
    }

    /// [mon] is the month's name, the table's entry at tm_mon (0x00620243): January first.
    #[test]
    fn the_month_name_is_by_month() {
        let d = dates("en-us");
        assert_eq!(d.apply_date_time_format("[mon]", NOON_FIRST), "January");
        assert_eq!(
            d.apply_date_time_format("[mon]", Parts { month: 3, ..NOON_FIRST }),
            "March"
        );
    }

    /// [M] is the month from 1, %d; [MM] the same, %02d (0x00620308).
    #[test]
    fn the_month_number_counts_from_one() {
        let d = dates("en-us");
        let march = Parts { month: 3, ..NOON_FIRST };
        assert_eq!(d.apply_date_time_format("[M]", march), "3");
        assert_eq!(d.apply_date_time_format("[MM]", march), "03");
        assert_eq!(
            d.apply_date_time_format(
                "[MM]",
                Parts {
                    month: 12,
                    ..NOON_FIRST
                }
            ),
            "12"
        );
    }

    /// [yyyy] is the whole year (tm_year + 1900, 0x00620035).
    #[test]
    fn the_year_is_whole() {
        let d = dates("en-us");
        assert_eq!(
            d.apply_date_time_format(
                "[yyyy]",
                Parts {
                    year: 1999,
                    ..NOON_FIRST
                }
            ),
            "1999"
        );
    }

    /// The hour's edges (0x0062046B to 0x00620482): 0 is 12, 1 to 12 themselves, 13 on less 12.
    #[test]
    fn the_twelve_hour_clock_at_its_edges() {
        let d = dates("en-us");
        let at = |hour| Parts { hour, ..NOON_FIRST };
        assert_eq!(d.apply_date_time_format("[12h]", at(0)), "12");
        assert_eq!(d.apply_date_time_format("[12h]", at(1)), "1");
        assert_eq!(d.apply_date_time_format("[12h]", at(11)), "11");
        assert_eq!(d.apply_date_time_format("[12h]", at(12)), "12");
        assert_eq!(d.apply_date_time_format("[12h]", at(13)), "1");
        assert_eq!(d.apply_date_time_format("[12h]", at(23)), "11");
    }

    /// [24h] is the hour, %d (0x0062049C).
    #[test]
    fn the_twenty_four_hour_clock_is_unpadded() {
        let d = dates("en-us");
        let at = |hour| Parts { hour, ..NOON_FIRST };
        assert_eq!(d.apply_date_time_format("[24h]", at(0)), "0");
        assert_eq!(d.apply_date_time_format("[24h]", at(7)), "7");
        assert_eq!(d.apply_date_time_format("[24h]", at(23)), "23");
    }

    /// [AM/PM]: the first word to hour 11, the second from 12 (`SETGE` against 12 at 0x00620575).
    #[test]
    fn am_until_eleven_pm_from_noon() {
        let d = dates("en-us");
        let at = |hour| Parts { hour, ..NOON_FIRST };
        assert_eq!(d.apply_date_time_format("[AM/PM]", at(0)), "AM");
        assert_eq!(d.apply_date_time_format("[AM/PM]", at(11)), "AM");
        assert_eq!(d.apply_date_time_format("[AM/PM]", at(12)), "PM");
        assert_eq!(d.apply_date_time_format("[AM/PM]", at(23)), "PM");
    }

    /// [mm] is the minute, %02d (0x006205D0); case tells it from [MM], and every one is replaced.
    #[test]
    fn the_minute_is_padded_and_not_the_month() {
        let d = dates("en-us");
        let p = Parts {
            month: 3,
            minute: 4,
            ..NOON_FIRST
        };
        assert_eq!(d.apply_date_time_format("[mm]", p), "04");
        assert_eq!(d.apply_date_time_format("[MM]-[mm]", p), "03-04");
        assert_eq!(d.apply_date_time_format("[mm] at [mm]", p), "04 at 04");
        assert_eq!(d.apply_date_time_format("no tokens", p), "no tokens");
    }

    /// `FormatElapsedTime` 0x0061FDB0 (branch 0x0061FDED), the time played the save list shows (`ReadMetaTimePlayed` 0x006CC040
    /// passes the dword as it is): a count of zero or less gives 0:00:00, a negative one (a corrupt or edited save) no negative parts.
    #[test]
    fn format_elapsed_time_0x0061fdb0_gives_zero_for_a_count_of_zero_or_less() {
        let dates = crate::panels::datetime::Dates {
            elapsed: "[hh]:[mm]:[ss]".into(),
            ..Default::default()
        };
        assert_eq!(dates.format_elapsed_time(3725), "1:02:05");
        assert_eq!(dates.format_elapsed_time(0), "0:00:00");
        assert_eq!(dates.format_elapsed_time(-65), "0:00:00");
    }
}
