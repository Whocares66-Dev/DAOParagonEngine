//! Dates and durations as the interface writes them: the patterns and words of `DateTimeLocalization` (0x0061FBA0 to 0x006208D0)
//! and `ApplyDateTimeFormat` (0x0061FFE0). Moved from the app's ui/datetime.rs (#392), which reads the table and the clock.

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
        assert_eq!(dates("en-us").format_elapsed_time(3 * 3600 + 7 * 60 + 9), "3:07:09");
        assert_eq!(dates("en-us").format_elapsed_time(100 * 3600), "100:00:00");
    }

    /// The patterns of the shipped table's rows.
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

    /// The hour's edges (0x0061FFE0): 0 is 12 AM, 12 is 12 PM, 13 is 1 PM.
    #[test]
    fn the_twelve_hour_clock_at_its_edges() {
        let d = dates("en-us");
        let at = |hour| Parts { hour, ..NOON_FIRST };
        assert_eq!(d.apply_date_time_format("[12h] [AM/PM]", at(0)), "12 AM");
        assert_eq!(d.apply_date_time_format("[12h] [AM/PM]", at(11)), "11 AM");
        assert_eq!(d.apply_date_time_format("[12h] [AM/PM]", at(12)), "12 PM");
        assert_eq!(d.apply_date_time_format("[12h] [AM/PM]", at(13)), "1 PM");
    }

    /// fr-fr writes the first as "1er" and only the first.
    #[test]
    fn french_writes_the_first_of_the_month() {
        let d = dates("fr-fr");
        assert_eq!(d.apply_date_time_format("[d]", NOON_FIRST), "1er");
        assert_eq!(d.apply_date_time_format("[d]", Parts { day: 2, ..NOON_FIRST }), "2");
        assert_eq!(dates("en-us").apply_date_time_format("[d]", NOON_FIRST), "1");
    }
}
