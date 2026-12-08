/// The column naming each row's locale (its hash 0x2496775E pushed at 0x0061FC33).
pub(super) const TAG_COLUMN: &str = "LocalizationTag";
/// The locale a column falls back to (the string 0x00ADFF18, pushed at 0x0061FD42).
pub(super) const FALLBACK_LOCALE: &str = "en-us";

/// `DateTimeLocalization::ReadColumnForTag` (0x0061FBA0): the first of the table's `rows` whose LocalizationTag is
/// `tag`, its `column`'s text, `cell` reading a row's column (none where the cell holds no text). None where no row has
/// the tag, or the table is not there (no rows). A row found ends the search even when its cell is empty: the text is
/// then empty, and the exe still returns true (0x0061FC87).
pub(super) fn read_column_for_tag<R: Copy>(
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
