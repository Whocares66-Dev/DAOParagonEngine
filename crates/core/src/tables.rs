//! The numbers of the m2da tables the rules read (DAOLib dev/gda_tables.csv), once.

/// abi_base (Abilities), m2da_base's table 1.
pub(crate) const TABLE_ABILITIES: i32 = 1;
/// apr_base (the appearances), table 2 (`PUSH 0x2` before `CRules::GetString` at 0x006A0990 in `SetSoundMaterials`).
pub const TABLE_APPEARANCE: i32 = 2;
/// The global table (`CRules::GetGlobalFloat` 0x00A2CD70 reads table 0x69, 105) as `Data` answers it.
pub const TABLE_GLOBAL: i32 = 105;

/// `CRules::GetGlobalFloat(row, column_hash, default)`: the float cell of the global table, the default where the table or the
/// cell is missing.
pub fn global_float(data: Option<&dyn crate::world::game::Data>, row: i32, column_hash: i32, default: f32) -> f32 {
    data.and_then(|d| d.m2da_float_hashed(TABLE_GLOBAL, column_hash, row))
        .unwrap_or(default)
}

/// A numeric cell's text: `%f` for a float column (0x0051C603), else `%d`.
pub fn number_text(value: f64, float: bool) -> String {
    if float {
        format!("{value:.6}")
    } else {
        format!("{}", value as i64)
    }
}

/// `Gui_Get2DACellAsString` 0x0051C580: a table cell's text, by its column's type. A number is an int (type 1,
/// `ForScript_IntToString` 0x004C2B10 at 0x0051C5D2), a bool (type 3, 0 or 1, 0x0051C631) or, with `float`, a float (type
/// 2, `ForScript_FloatToString` 0x004C2B80 at 0x0051C603, `%f`) ([`number_text`]). A text is a string or a resource (types 0
/// and 4, slot +0x30 at 0x0051C656), unchanged. A cell of neither, any other type, writes nothing (0x0051C646).
pub fn gui_get_2da_cell_as_string(number: Option<f64>, text: Option<&str>, float: bool) -> Option<String> {
    match (number, text) {
        (Some(v), _) => Some(number_text(v, float)),
        (_, Some(t)) => Some(t.to_owned()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::game::Data;

    /// Tables holding the float cells given, by table, column hash and row; nothing else.
    struct Cells(Vec<(i32, i32, i32, f32)>);

    impl Data for Cells {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
            self.0
                .iter()
                .find(|c| (c.0, c.1, c.2) == (table, column_hash, row))
                .map(|c| c.3)
        }
    }

    /// `CRules::GetGlobalFloat` (0x00A2CD70) reads table 0x69 alone (`PUSH 0x69` at 0x00A2CD78): another table's cell at the same
    /// row and column hash is not answered.
    #[test]
    fn get_global_float_0x00a2cd70_reads_the_global_table_alone() {
        assert_eq!(TABLE_GLOBAL, 0x69);
        let other = Cells(vec![(TABLE_GLOBAL + 1, 7, 3, 9.0)]);
        assert_eq!(global_float(Some(&other), 3, 7, 1.5), 1.5);
    }

    /// `CRules::GetGlobalFloat` (0x00A2CD70): the cell at the row and column hash given, written over the default by the table's
    /// getter (slot +0x24, 0x00A2CD99), is returned; the row and the hash are not swapped.
    #[test]
    fn get_global_float_0x00a2cd70_answers_the_cell() {
        let data = Cells(vec![(TABLE_GLOBAL, 7, 3, 9.0), (TABLE_GLOBAL, 3, 7, 4.0)]);
        assert_eq!(global_float(Some(&data), 3, 7, 1.5), 9.0);
        assert_eq!(global_float(Some(&data), 7, 3, 1.5), 4.0);
    }

    /// `CRules::GetGlobalFloat` (0x00A2CD70): with no global table (the JZ at 0x00A2CD81) or no such cell (the getter leaves the
    /// argument), the default as given.
    #[test]
    fn get_global_float_0x00a2cd70_answers_the_default_without_the_cell() {
        assert_eq!(global_float(None, 3, 7, 1.5), 1.5);
        let data = Cells(vec![(TABLE_GLOBAL, 7, 3, 9.0)]);
        assert_eq!(global_float(Some(&data), 4, 7, -2.0), -2.0);
        assert_eq!(global_float(Some(&data), 3, 8, 0.0), 0.0);
    }

    /// `Gui_Get2DACellAsString` 0x0051C580: an int cell (type 1) is written by `ForScript_IntToString` (0x0051C5D2) as plain
    /// signed decimal: no padding, no '+', no decimals.
    #[test]
    fn gui_get_2da_cell_as_string_writes_an_int_in_decimal() {
        assert_eq!(
            gui_get_2da_cell_as_string(Some(42.0), None, false).as_deref(),
            Some("42")
        );
        assert_eq!(
            gui_get_2da_cell_as_string(Some(-7.0), None, false).as_deref(),
            Some("-7")
        );
        assert_eq!(gui_get_2da_cell_as_string(Some(0.0), None, false).as_deref(), Some("0"));
    }

    /// `Gui_Get2DACellAsString` 0x0051C580: a float cell (type 2) is written by `ForScript_FloatToString` with `%f`
    /// (0x0051C603): '-' only when negative, exactly six decimals, a whole value included.
    #[test]
    fn gui_get_2da_cell_as_string_writes_a_float_with_six_decimals() {
        assert_eq!(
            gui_get_2da_cell_as_string(Some(1.5), None, true).as_deref(),
            Some("1.500000")
        );
        assert_eq!(
            gui_get_2da_cell_as_string(Some(2.0), None, true).as_deref(),
            Some("2.000000")
        );
        assert_eq!(
            gui_get_2da_cell_as_string(Some(-0.25), None, true).as_deref(),
            Some("-0.250000")
        );
    }

    /// `Gui_Get2DACellAsString` 0x0051C580: a bool cell (type 3) is written as "1" when set and "0" when not (SETNZ at
    /// 0x0051C631, then `ForScript_IntToString`).
    #[test]
    fn gui_get_2da_cell_as_string_writes_a_bool_as_one_or_zero() {
        assert_eq!(gui_get_2da_cell_as_string(Some(1.0), None, false).as_deref(), Some("1"));
        assert_eq!(gui_get_2da_cell_as_string(Some(0.0), None, false).as_deref(), Some("0"));
    }

    /// `Gui_Get2DACellAsString` 0x0051C580: a string or resource cell (types 0 and 4, slot +0x30 at 0x0051C656) is written as
    /// its own text, unchanged: spaces, case and a numeric-looking text kept.
    #[test]
    fn gui_get_2da_cell_as_string_writes_a_text_as_it_is() {
        assert_eq!(
            gui_get_2da_cell_as_string(None, Some("Gen_Im Sword"), false).as_deref(),
            Some("Gen_Im Sword")
        );
        assert_eq!(
            gui_get_2da_cell_as_string(None, Some("1.5"), false).as_deref(),
            Some("1.5")
        );
        assert_eq!(gui_get_2da_cell_as_string(None, Some(""), false).as_deref(), Some(""));
    }

    /// `Gui_Get2DACellAsString` 0x0051C580: the column's type, not the value, decides the text (0x0051C5AC, 0x0051C5DC): the
    /// same whole value is "3" in an int column and "3.000000" in a float column.
    #[test]
    fn gui_get_2da_cell_as_string_writes_by_the_column_type_not_the_value() {
        assert_eq!(gui_get_2da_cell_as_string(Some(3.0), None, false).as_deref(), Some("3"));
        assert_eq!(
            gui_get_2da_cell_as_string(Some(3.0), None, true).as_deref(),
            Some("3.000000")
        );
    }

    /// `Gui_Get2DACellAsString` 0x0051C580: a cell of no known type (preset -1 at 0x0051C59E, or past 4) writes nothing
    /// (the JNZ at 0x0051C646 to the return).
    #[test]
    fn gui_get_2da_cell_as_string_writes_nothing_for_another_type() {
        assert_eq!(gui_get_2da_cell_as_string(None, None, false), None);
        assert_eq!(gui_get_2da_cell_as_string(None, None, true), None);
    }
}
