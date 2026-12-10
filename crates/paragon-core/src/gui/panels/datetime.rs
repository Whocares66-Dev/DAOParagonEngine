//! Dates and durations as the interface writes them: the patterns and words of `DateTimeLocalization` (0x0061FBA0 to
//! 0x006208D0) and `ApplyDateTimeFormat` (0x0061FFE0). Moved from the app's ui/datetime.rs (#392), which reads the
//! table and the clock.

mod format;
mod locale;
mod number;
mod release_date;

pub use locale::read_column;
pub use number::{format_float, format_localized_number};
pub use release_date::{DATE_FORMAT_COLUMN, parse_release_date};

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

#[cfg(test)]
mod tests;
