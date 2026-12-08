use super::{Dates, Parts};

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
