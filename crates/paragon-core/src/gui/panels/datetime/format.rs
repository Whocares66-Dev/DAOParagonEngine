use super::{Dates, Parts};
use std::fmt;
use std::io::Write;

impl Dates {
    /// `FormatElapsedTime` (0x0061FDB0): `[hh]` with %d, `[mm]` and `[ss]` with %02d; a count of zero or less gives
    /// 0:00:00 (the branch at 0x0061FDED leaves the three parts 0 unless seconds > 0).
    pub fn format_elapsed_time(&self, seconds: i64) -> String {
        let seconds = seconds.max(0);
        let mut out = self.elapsed.clone();
        replace_number(&mut out, "[hh]", format_args!("{}", seconds / 3600));
        replace_number(&mut out, "[mm]", format_args!("{:02}", seconds / 60 % 60));
        replace_number(&mut out, "[ss]", format_args!("{:02}", seconds % 60));
        out
    }

    /// `FormatDateAndTime` (0x006208D0): the DateTimeFormat pattern over a moment.
    pub fn date_and_time(&self, p: Parts) -> String {
        self.apply_date_time_format(&self.date_time, p)
    }

    /// `ApplyDateTimeFormat` (0x0061FFE0), its tokens in its order. In fr-fr the 1st of a month is "1er" (the `%der`,
    /// 0x00B046F4), and the twelve-hour clock is 12 for hour 0, the hour up to 12, else the hour less 12.
    pub(super) fn apply_date_time_format(&self, pattern: &str, p: Parts) -> String {
        let mut out = pattern.to_owned();
        let twelve = match p.hour {
            0 => 12,
            1..=12 => p.hour,
            _ => p.hour - 12,
        };

        // Localized text can itself contain tokens that are replaced by a later pass.
        if p.day == 1 && self.locale.eq_ignore_ascii_case("fr-fr") {
            replace_token(&mut out, "[d]", "1er");
        } else {
            replace_number(&mut out, "[d]", format_args!("{}", p.day));
        }
        replace_number(&mut out, "[dd]", format_args!("{:02}", p.day));
        replace_token(
            &mut out,
            "[mon]",
            self.months.get(p.month as usize - 1).map_or("", String::as_str),
        );
        replace_number(&mut out, "[M]", format_args!("{}", p.month));
        replace_number(&mut out, "[MM]", format_args!("{:02}", p.month));
        replace_number(&mut out, "[yyyy]", format_args!("{}", p.year));
        replace_number(&mut out, "[12h]", format_args!("{twelve}"));
        replace_number(&mut out, "[24h]", format_args!("{}", p.hour));
        replace_token(&mut out, "[AM/PM]", &self.am_pm[usize::from(p.hour > 11)]);
        replace_number(&mut out, "[mm]", format_args!("{:02}", p.minute));
        out
    }
}

fn replace_number(out: &mut String, token: &str, number: fmt::Arguments<'_>) {
    const MAX_NUMBER_LEN: usize = 20; // A signed 64-bit decimal integer including its sign.
    if !out.contains(token) {
        return;
    }
    let mut buffer = [0; MAX_NUMBER_LEN];
    let mut spare = buffer.as_mut_slice();
    spare.write_fmt(number).expect("integer fits in the buffer");
    let len = MAX_NUMBER_LEN - spare.len();
    replace_token(
        out,
        token,
        str::from_utf8(&buffer[..len]).expect("integer formatting is ASCII"),
    );
}

fn replace_token(out: &mut String, token: &str, value: &str) {
    let mut from = 0;
    while let Some(offset) = out[from..].find(token) {
        let start = from + offset;
        out.replace_range(start..start + token.len(), value);
        from = start + value.len();
    }
}
