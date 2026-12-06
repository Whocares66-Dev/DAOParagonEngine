//! Dates and durations as the interface writes them: the patterns and words of `DateTimeLocalization` (0x0061FBA0 to
//! 0x006208D0) and `ApplyDateTimeFormat` (0x0061FFE0). Moved from the app's ui/datetime.rs (#392), which reads the
//! table and the clock.

/// The column naming each row's locale (its hash 0x2496775E pushed at 0x0061FC33).
const TAG_COLUMN: &str = "LocalizationTag";
/// The locale a column falls back to (the string 0x00ADFF18, pushed at 0x0061FD42).
const FALLBACK_LOCALE: &str = "en-us";

/// `DateTimeLocalization::ReadColumnForTag` (0x0061FBA0): the first of the table's `rows` whose LocalizationTag is
/// `tag`, its `column`'s text, `cell` reading a row's column (none where the cell holds no text). None where no row has
/// the tag, or the table is not there (no rows). A row found ends the search even when its cell is empty: the text is
/// then empty, and the exe still returns true (0x0061FC87).
fn read_column_for_tag<R: Copy>(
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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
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

    /// `ApplyDateTimeFormat` (0x0061FFE0), its tokens in its order. In fr-fr the 1st of a month is "1er" (the `%der`,
    /// 0x00B046F4), and the twelve-hour clock is 12 for hour 0, the hour up to 12, else the hour less 12.
    fn apply_date_time_format(&self, pattern: &str, p: Parts) -> String {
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

/// `GuiFSCommand::FormatFloat` (0x0051D4B0): the movies' "<decimals> <number>". The text is cut at its first space
/// (`find(' ', 0)`, 0x0051D514): before it the decimals, read by `String::WideToLong` (`wcstoul` base 0, 0x0051D565)
/// and handed on as an int, after it the number; with no space `find` gives npos, so both halves are the whole text
/// (`substr(0, npos)` and `substr(npos + 1 = 0, npos)`). The answer is `FormatNumber`'s text in a fresh string, so
/// empty where `FormatNumber` refuses the number (0x0051D575); it goes back to the movie as a string (type 5,
/// 0x0051D593).
pub fn format_float(args: &str) -> String {
    let (decimals, number) = args.split_once(' ').unwrap_or((args, args));
    format_number(crate::scripting::strings::wcstoul(decimals) as i32, number)
}

/// The movies' `FormatFloat` ("<decimals> <number>", `GuiFSCommand::FormatFloat` 0x0051D4B0 →
/// `DateTimeLocalization::FormatNumber` 0x00620680): the number's text through Win32 `GetNumberFormatW` with
/// `NumDigits` the decimals, the thousands grouped by 3 with the locale's separator, a leading zero and a leading
/// minus. The system rounds the decimal text half away from zero, so 44.5 at no decimals is "45" (a binary float
/// formatted, as Rust does, ties to even: "44"). The separators are the datetimelocalization table's (162) row for the
/// options' language; Paragon has only "en-us" (`,` and `.`), the engine's own fall-back row. Text `GetNumberFormatW`
/// refuses (not digits with one point and an optional minus) gives an empty answer (the output left as it was). The
/// rounding and the minus are the system's own, KERNEL32's `GetNumberFormatW` (called at 0x0062080F, with no options,
/// so nothing drops a minus; inferred: that the minus of a result rounded to zero stays).
fn format_number(decimals: i32, text: &str) -> String {
    let (negative, digits) = text.strip_prefix('-').map_or((false, text), |t| (true, t));
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let all_digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if (whole.is_empty() && fraction.is_empty()) || !all_digits(whole) || !all_digits(fraction) {
        return String::new();
    }
    let decimals = decimals.max(0) as usize;
    // The digits as one string with the point after `whole`; rounded half up on the magnitude at `decimals`.
    let mut kept: Vec<u8> = whole
        .bytes()
        .chain(fraction.bytes().chain(std::iter::repeat(b'0')).take(decimals))
        .collect();
    let mut whole_len = whole.len();
    let round_up = fraction.as_bytes().get(decimals).is_some_and(|d| *d >= b'5');
    kept.truncate(whole_len + decimals);
    if round_up {
        let mut i = kept.len();
        loop {
            if i == 0 {
                kept.insert(0, b'1');
                whole_len += 1;
                break;
            }
            i -= 1;
            if kept[i] == b'9' {
                kept[i] = b'0';
            } else {
                kept[i] += 1;
                break;
            }
        }
    }
    let (int_part, frac_part) = kept.split_at(whole_len);
    let int_part = std::str::from_utf8(int_part).unwrap_or("0").trim_start_matches('0');
    let int_part = if int_part.is_empty() { "0" } else { int_part };
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    for (i, c) in int_part.chars().enumerate() {
        if i > 0 && (int_part.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if decimals > 0 {
        out.push('.');
        out.push_str(std::str::from_utf8(frac_part).unwrap_or(""));
    }
    out
}

/// The `DateFormat` column of table 0xA2, the pattern `DateTimeLocalization::FormatDate` (0x006208A0) reads (its hash
/// 0x10D9D04A).
pub const DATE_FORMAT_COLUMN: &str = "DateFormat";

/// The last year `_mktime64` takes: it fails (-1) past 3000-12-31.
const MKTIME64_LAST_YEAR: i64 = 3000;

/// `Online::ParseReleaseDate` (0x004AA890): a release date written "day/month/year" (`swscanf_s` with L"%d/%d/%d", each
/// number after optional blanks and a sign, the slashes exact) made a date by `_mktime64` (a day or month out of range
/// carried into the next, as `mktime` normalises) and written with the locale's `date_pattern` (`FormatDate`
/// 0x006208A0, the `DateFormat` column, through `ApplyDateTimeFormat` 0x0061FFE0); none, the text kept as it is, where
/// it fails to parse as three numbers or the date is not one `_mktime64` gives a time for (before 1970 or after 3000;
/// inferred: the local midnight of 1970-01-01 itself, negative east of Greenwich, is taken as a time).
pub fn parse_release_date(text: &str, dates: &Dates, date_pattern: &str) -> Option<String> {
    let (day, rest) = scan_int(text)?;
    let (month, rest) = scan_int(rest.strip_prefix('/')?)?;
    let (year, _) = scan_int(rest.strip_prefix('/')?)?;
    // `tm_mon = month - 1`, `tm_mday = day`, `tm_year = year - 1900`: the month carried into the year, then the day
    // counted from the month's first.
    let months = i64::from(month) - 1;
    let first = days_from_civil(i64::from(year) + months.div_euclid(12), months.rem_euclid(12) + 1, 1);
    let days = first + i64::from(day) - 1;
    let (year, month, day) = civil_from_days(days);
    if days < 0 || year > MKTIME64_LAST_YEAR {
        return None;
    }
    let parts = Parts {
        year: year as i32,
        month: month as u32,
        day: day as u32,
        hour: 0,
        minute: 0,
    };
    Some(dates.apply_date_time_format(date_pattern, parts))
}

/// A `%d` of `swscanf`: blanks skipped, an optional sign, at least one decimal digit; the number and what follows it.
fn scan_int(s: &str) -> Option<(i32, &str)> {
    let s = s.trim_start_matches([' ', '\t', '\n', '\x0B', '\x0C', '\r']);
    let sign = usize::from(s.starts_with(['+', '-']));
    let digits = s[sign..].bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let end = sign + digits;
    let value = s[sign..end]
        .bytes()
        .fold(0i32, |v, d| v.wrapping_mul(10).wrapping_add(i32::from(d - b'0')));
    Some((
        if s.starts_with('-') {
            value.wrapping_neg()
        } else {
            value
        },
        &s[end..],
    ))
}

/// Days since 1970-01-01 of a proleptic Gregorian date (month 1 to 12).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The proleptic Gregorian date (year, month 1 to 12, day) of days since 1970-01-01.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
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

    /// `ParseReleaseDate` (0x004AA890): AddIns.xml's day/month/year written with the locale's DateFormat, en-us's
    /// "[d]/[M]/[yyyy]"; a day past the month's end carried into the next month as `mktime` does; text that is not
    /// three numbers, or a date before 1970, kept.
    #[test]
    fn parse_release_date_0x004aa890_writes_the_date_in_the_locales_format() {
        let d = dates("en-us");
        let en_us = "[d]/[M]/[yyyy]";
        let cases = [
            ("03/11/2009", en_us, Some("3/11/2009")),
            (" 16/3/2010", en_us, Some("16/3/2010")),
            ("31/2/2010", "[dd].[MM].[yyyy]", Some("03.03.2010")),
            ("29/2/2012", en_us, Some("29/2/2012")),
            ("1/13/2009", en_us, Some("1/1/2010")),
            ("2009-11-03", en_us, None),
            ("3/11", en_us, None),
            ("1/1/1969", en_us, None),
        ];
        for (text, pattern, expected) in cases {
            assert_eq!(parse_release_date(text, &d, pattern).as_deref(), expected, "{text}");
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

    /// The row whose LocalizationTag is the tag gives its column (0x0061FC43 to 0x0061FC81); the first row with the tag
    /// wins (the loop breaks at 0x0061FC51); no row with the tag, the tag matched exactly, or no table (no rows) is
    /// none: false (0x0061FC6B, 0x0061FC9A).
    #[test]
    fn the_first_row_with_the_tag_gives_its_column() {
        let (rows, cell) = table(&[
            &[(TAG_COLUMN, "fr-fr"), ("C", "a")],
            &[(TAG_COLUMN, "de-de"), ("C", "b")],
            &[(TAG_COLUMN, "de-de"), ("C", "second")],
        ]);
        for (tag, expected) in [
            ("de-de", Some("b")),
            ("fr-fr", Some("a")),
            ("it-it", None),
            ("FR-FR", None),
        ] {
            assert_eq!(
                read_column_for_tag(&rows, &cell, tag, "C").as_deref(),
                expected,
                "{tag}"
            );
        }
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
    }

    /// `ApplyDateTimeFormat` (0x0061FFE0), a token at a time: each row's doc is the exe's reading of that token.
    #[test]
    fn apply_date_time_format_0x0061ffe0_fills_each_token() {
        let en_us = "en-us";
        let at_hour = |hour| Parts { hour, ..NOON_FIRST };
        let march = Parts { month: 3, ..NOON_FIRST };
        let cases = [
            (
                "[d] is the day, %d (0x006200F7)",
                en_us,
                "[d]",
                Parts { day: 7, ..NOON_FIRST },
                "7",
            ),
            ("[d], two digits", en_us, "[d]", Parts { day: 23, ..NOON_FIRST }, "23"),
            (
                "fr-fr writes the first as \"1er\" (0x00620087, `%der` 0x00B046F4)",
                "fr-fr",
                "[d]",
                NOON_FIRST,
                "1er",
            ),
            (
                "fr-fr, and only the first",
                "fr-fr",
                "[d]",
                Parts { day: 2, ..NOON_FIRST },
                "2",
            ),
            ("fr-fr in any case", "FR-fr", "[d]", NOON_FIRST, "1er"),
            ("en-us has no \"1er\"", en_us, "[d]", NOON_FIRST, "1"),
            (
                "[dd] is not [d]: the padded day keeps its zero in fr-fr",
                "fr-fr",
                "[dd]",
                NOON_FIRST,
                "01",
            ),
            (
                "[dd] is the day, %02d (0x0062016E)",
                en_us,
                "[dd]",
                Parts { day: 7, ..NOON_FIRST },
                "07",
            ),
            ("[dd], two digits", en_us, "[dd]", Parts { day: 23, ..NOON_FIRST }, "23"),
            (
                "[mon] is the table's entry at tm_mon (0x00620243): January first",
                en_us,
                "[mon]",
                NOON_FIRST,
                "January",
            ),
            ("[mon], March", en_us, "[mon]", march, "March"),
            ("[M] is the month from 1, %d (0x00620308)", en_us, "[M]", march, "3"),
            ("[MM] the same, %02d", en_us, "[MM]", march, "03"),
            (
                "[MM], December",
                en_us,
                "[MM]",
                Parts {
                    month: 12,
                    ..NOON_FIRST
                },
                "12",
            ),
            (
                "[yyyy] is the whole year (tm_year + 1900, 0x00620035)",
                en_us,
                "[yyyy]",
                Parts {
                    year: 1999,
                    ..NOON_FIRST
                },
                "1999",
            ),
            (
                "[12h]: 0 is 12 (0x0062046B to 0x00620482)",
                en_us,
                "[12h]",
                at_hour(0),
                "12",
            ),
            ("[12h]: 1 to 12 themselves", en_us, "[12h]", at_hour(1), "1"),
            ("[12h]: 11", en_us, "[12h]", at_hour(11), "11"),
            ("[12h]: 12", en_us, "[12h]", at_hour(12), "12"),
            ("[12h]: 13 on less 12", en_us, "[12h]", at_hour(13), "1"),
            ("[12h]: 23", en_us, "[12h]", at_hour(23), "11"),
            ("[24h] is the hour, %d (0x0062049C)", en_us, "[24h]", at_hour(0), "0"),
            ("[24h], one digit", en_us, "[24h]", at_hour(7), "7"),
            ("[24h], two digits", en_us, "[24h]", at_hour(23), "23"),
            (
                "[AM/PM]: the first word to hour 11 (`SETGE` against 12 at 0x00620575)",
                en_us,
                "[AM/PM]",
                at_hour(0),
                "AM",
            ),
            ("[AM/PM]: hour 11", en_us, "[AM/PM]", at_hour(11), "AM"),
            ("[AM/PM]: the second from 12", en_us, "[AM/PM]", at_hour(12), "PM"),
            ("[AM/PM]: hour 23", en_us, "[AM/PM]", at_hour(23), "PM"),
        ];
        for (doc, locale, pattern, parts, expected) in cases {
            assert_eq!(dates(locale).apply_date_time_format(pattern, parts), expected, "{doc}");
        }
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

    /// `FormatElapsedTime` 0x0061FDB0 over `[hh]:[mm]:[ss]`, each row's doc its rule: `ReadMetaTimePlayed` (0x006CC040)
    /// hands the `.das.met`'s seconds played whole to it (0x006CC079), a missing field leaving 0 (0x006CC051); the
    /// dword is the signed `int` (a top bit set is negative); a count of zero or less gives 0:00:00 (branch
    /// 0x0061FDED); a positive one splits at 0x0061FDEF to 0x0061FE2F (seconds the count % 60, minutes (count / 60) %
    /// 60, hours count / 3600); the hours are %d (0x0061FE47), unpadded and never wrapped at a day; minutes and seconds
    /// are %02d (0x0061FEC3, 0x0061FF44).
    #[test]
    fn format_elapsed_time_0x0061fdb0_splits_the_count_in_sixties() {
        let d = dates("en-us");
        let signed = |dword: u32| i64::from(dword as i32);
        let cases = [
            (3725, "1:02:05"),
            (0, "0:00:00"),
            (-65, "0:00:00"),
            (signed(0xFFFF_FFFF), "0:00:00"),
            (signed(0x8000_0000), "0:00:00"),
            (59, "0:00:59"),
            (60, "0:01:00"),
            (360_000, "100:00:00"),
            (i64::from(i32::MAX), "596523:14:07"),
            (1, "0:00:01"),
            (3599, "0:59:59"),
            (3600, "1:00:00"),
            (3661, "1:01:01"),
            (86_399, "23:59:59"),
            (86_400, "24:00:00"),
            (5 * 3600, "5:00:00"),
            (1000 * 3600 + 1, "1000:00:01"),
            (9 * 60 + 9, "0:09:09"),
            (10 * 60 + 10, "0:10:10"),
            (3 * 3600 + 7 * 60 + 9, "3:07:09"),
        ];
        for (seconds, expected) in cases {
            assert_eq!(d.format_elapsed_time(seconds), expected, "{seconds}");
        }
    }

    /// `FormatElapsedTime` 0x0061FDB0 fills the locale's pattern: its other text kept, the tokens in any order.
    #[test]
    fn format_elapsed_time_0x0061fdb0_keeps_the_patterns_own_text() {
        let with = |elapsed: &str| Dates {
            elapsed: elapsed.into(),
            ..Default::default()
        };
        assert_eq!(
            with("[ss] s, [mm] min, [hh] h").format_elapsed_time(3725),
            "05 s, 02 min, 1 h"
        );
        assert_eq!(with("[hh]h[mm]").format_elapsed_time(3725), "1h02");
    }

    /// `FormatElapsedTime` 0x0061FDB0 takes its pattern from `ReadColumn` (0x0061FCC0, called at 0x0061FE3F): the
    /// locale's row, else en-us's.
    #[test]
    fn format_elapsed_time_0x0061fdb0_uses_the_column_read_column_gives() {
        let (rows, cell) = table(&[
            &[(TAG_COLUMN, FALLBACK_LOCALE), ("Elapsed", "[hh]:[mm]:[ss]")],
            &[(TAG_COLUMN, "fr-fr"), ("Elapsed", "[hh] h [mm] min [ss] s")],
        ]);
        let at = |locale: &str| Dates {
            elapsed: read_column(&rows, &cell, locale, "Elapsed"),
            ..Default::default()
        };
        assert_eq!(at("fr-fr").format_elapsed_time(3725), "1 h 02 min 05 s");
        assert_eq!(at("it-it").format_elapsed_time(3725), "1:02:05");
    }

    /// `FormatDateAndTime` 0x006208D0: the DateTimeFormat pattern, its tokens filled by `ApplyDateTimeFormat`
    /// (0x006208F2) and its other text kept.
    #[test]
    fn format_date_and_time_0x006208d0_fills_the_date_time_pattern() {
        let d = Dates {
            date_time: "Saved [d] [mon] [yyyy], [24h]:[mm]".into(),
            ..dates("en-us")
        };
        assert_eq!(d.date_and_time(NOON_FIRST), "Saved 1 January 2026, 12:05");
        let d = Dates {
            date_time: "[MM]/[dd]/[yyyy] [12h]:[mm] [AM/PM]".into(),
            ..dates("en-us")
        };
        assert_eq!(
            d.date_and_time(Parts {
                month: 3,
                day: 9,
                hour: 0,
                minute: 7,
                ..NOON_FIRST
            }),
            "03/09/2026 12:07 AM"
        );
    }

    /// `FormatDateAndTime` 0x006208D0 reads its pattern by `ReadColumn` (0x0061FCC0): the locale's row, else en-us's; a
    /// locale's row with no DateTimeFormat text is still found (`ReadColumn` true), so the answer is empty, not en-us's
    /// pattern.
    #[test]
    fn format_date_and_time_0x006208d0_reads_its_pattern_by_read_column() {
        let (rows, cell) = table(&[
            &[(TAG_COLUMN, FALLBACK_LOCALE), ("DateTimeFormat", "[M]/[d]/[yyyy]")],
            &[(TAG_COLUMN, "de-de"), ("DateTimeFormat", "[dd].[MM].[yyyy]")],
            &[(TAG_COLUMN, "fr-fr")],
        ]);
        let at = |locale: &str| Dates {
            date_time: read_column(&rows, &cell, locale, "DateTimeFormat"),
            ..dates(locale)
        };
        let march = Parts { month: 3, ..NOON_FIRST };
        assert_eq!(at("de-de").date_and_time(march), "01.03.2026");
        assert_eq!(at("it-it").date_and_time(march), "3/1/2026");
        assert_eq!(at("fr-fr").date_and_time(NOON_FIRST), "");
    }

    /// `FormatNumber` 0x00620680, each row's doc its reading: NumDigits is the decimals (0x006207C7), a short fraction
    /// padded with zeros, a long one cut, no point at 0 decimals; GetNumberFormatW rounds the decimal text half away
    /// from zero, not a binary float's ties to even; Grouping 3 (0x006207DC), the en-us thousands separator ',';
    /// LeadingZero 1 (0x006207D8), a number under one starts with 0; NegativeOrder 1 (0x006207E4), the minus straight
    /// in front; lpDecimalSep (0x006207EC) is en-us's '.', between the whole part and the fraction; text
    /// GetNumberFormatW refuses gives nothing (JLE at 0x00620817, 0x0062082C).
    #[test]
    fn format_number_0x00620680_formats_as_get_number_format_w_does() {
        let cases = [
            (2, "5", "5.00"),
            (3, "1.5", "1.500"),
            (2, "1.234", "1.23"),
            (0, "7.2", "7"),
            (0, "7", "7"),
            (0, "44.5", "45"),
            (0, "43.5", "44"),
            (0, "44.49", "44"),
            (0, "99.5", "100"),
            (1, "31.95", "32.0"),
            (2, "2.675", "2.68"),
            (0, "-0.5", "-1"),
            (0, "999.5", "1,000"),
            (0, "999", "999"),
            (0, "1000", "1,000"),
            (0, "79505", "79,505"),
            (0, "1234567", "1,234,567"),
            (2, "1234.5", "1,234.50"),
            (0, "0.4", "0"),
            (1, ".5", "0.5"),
            (2, "0.25", "0.25"),
            (1, "-2.25", "-2.3"),
            (0, "-1234", "-1,234"),
            (2, "-0.25", "-0.25"),
            (1, "12.3", "12.3"),
            (3, "1000.125", "1,000.125"),
            (0, "abc", ""),
            (0, "", ""),
            (0, "-", ""),
            (0, "1.2.3", ""),
            (0, "1,000", ""),
            (0, "1 2", ""),
            (0, "+5", ""),
            (0, "1e3", ""),
        ];
        for (decimals, text, expected) in cases {
            assert_eq!(format_number(decimals, text), expected, "{decimals} {text:?}");
        }
    }

    /// `FormatFloat` 0x0051D4B0, each row's doc its reading: it cuts at the first space, before it the decimals, all
    /// after it the number (a second space stays in the number, which GetNumberFormatW then refuses); the decimals are
    /// read by String::WideToLong (wcstoul base 0, 0x0051D565: blanks skipped, prefixes choose the base, junk after the
    /// digits ignored, no digits 0), the text before the first space being empty when the text starts with one; with no
    /// space find gives npos, and substr(0, npos) and substr(npos + 1 = 0, npos) are both the whole text (wcstoul stops
    /// at the point); the answer is FormatNumber's output in a fresh empty string (empty for a number it refuses),
    /// going back to the movie as text (type 5, 0x0051D593), the minus included.
    #[test]
    fn format_float_0x0051d4b0_cuts_the_text_and_answers_the_formatted_number() {
        let cases = [
            ("2 1234.567", "1,234.57"),
            ("0 79505", "79,505"),
            ("0 1 2", ""),
            ("0x2 5", "5.00"),
            ("1abc 3.14", "3.1"),
            ("010 1", "1.00000000"),
            (" 44.5", "45"),
            ("x 44.5", "45"),
            ("x 43.5", "44"),
            ("5", "5.00000"),
            ("2", "2.00"),
            ("0", "0"),
            ("1.25", "1.3"),
            ("0 abc", ""),
            ("1 ", ""),
            ("", ""),
            ("1 -2.25", "-2.3"),
            ("0 -1234", "-1,234"),
        ];
        for (args, expected) in cases {
            assert_eq!(format_float(args), expected, "{args:?}");
        }
    }
}
