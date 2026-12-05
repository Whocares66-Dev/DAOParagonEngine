//! The scripts' own reads of a table: `GetM2DAInt` 0x006544F0, `GetM2DAFloat` 0x006547C0, `GetM2DAString` 0x00653EF0
//! and `GetM2DAResource` 0x00654150 (a cell by a column a script names), `GetHashedM2DAInt` (a cell by a hash a script
//! gives), `GetM2DARows`, `GetM2DARowIdFromRowIndex` and `GetM2DAColumns` 0x00654AE0 (a table's shape). The table, the
//! column and the file are the script's, so these are the only reads that take them from outside a declaration; the
//! commands' handlers (`scripting/commands/world`) call nothing else.
//!
//! A script may ask a cell at another type than its column's. The table's getters do not convert: each reads the
//! field's bytes at its own type (`M2DA::GetIntByIndices` 0x004EC420 `ReadDwordById`, `GetFloatByIndices` 0x004EC370
//! `ReadFloatById`; `Gff4::StructReader::ReadDword` 0x004E4300 takes four bytes at the field's offset whatever the
//! field is). So an int asked of a float cell is the float's bit pattern ([`int_of_float_cell`]), and a float asked of
//! an int cell is the int's ([`float_of_int_cell`]). The host says how a cell is kept
//! ([`Data::m2da_cell_is_float`]); where it cannot, the cell's number is converted as before.
//!
//! Left: a cell kept as one byte (a bool column) asked as an int or a float, which in the exe takes the three bytes
//! after it in the row as well, and a text cell asked as a number, which gives the bytes of the text's reference. The
//! host's cells hold neither.

use crate::world::game::Data;

/// What an int read gives of a cell kept as a float: its four bytes as they are.
pub fn int_of_float_cell(cell: f32) -> i32 {
    cell.to_bits() as i32
}

/// What a float read gives of a cell kept as an int: its four bytes as they are.
pub fn float_of_int_cell(cell: i32) -> f32 {
    f32::from_bits(cell as u32)
}

/// An int cell, the column by its name (`GetM2DAInt`).
pub fn int(tables: &dyn Data, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
    if tables.m2da_cell_is_float(table, column, row, file) == Some(true) {
        return tables
            .m2da_float(table, column, row, file)
            .map(int_of_float_cell);
    }
    tables.m2da_int(table, column, row, file)
}

/// A float cell, the column by its name (`GetM2DAFloat`).
pub fn float(tables: &dyn Data, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
    if tables.m2da_cell_is_float(table, column, row, file) == Some(false) {
        return tables
            .m2da_int(table, column, row, file)
            .map(float_of_int_cell);
    }
    tables.m2da_float(table, column, row, file)
}

/// A text cell, the column by its name (`GetM2DAString`, `GetM2DAResource`).
pub fn string(tables: &dyn Data, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
    tables.m2da_string(table, column, row, file)
}

/// An int cell, the column by its hash (`GetHashedM2DAInt`).
pub fn int_hashed(tables: &dyn Data, table: i32, column_hash: i32, row: i32) -> Option<i32> {
    if tables.m2da_cell_is_float_hashed(table, column_hash, row) == Some(true) {
        return tables
            .m2da_float_hashed(table, column_hash, row)
            .map(int_of_float_cell);
    }
    tables.m2da_int_hashed(table, column_hash, row)
}

/// How many rows a table has (`GetM2DARows`).
pub fn rows(tables: &dyn Data, table: i32, file: &str) -> Option<i32> {
    tables.m2da_rows(table, file)
}

/// The ID of a table's row by its index from 0 (`GetM2DARowIdFromRowIndex`).
pub fn row_id(tables: &dyn Data, table: i32, index: i32, file: &str) -> Option<i32> {
    tables.m2da_row_id(table, index, file)
}

/// How many columns a table has, its ID column too (`GetM2DAColumns`).
pub fn columns(tables: &dyn Data, table: i32) -> Option<i32> {
    tables.m2da_columns(table)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a table of one number cell, kept as a float or as an int.
    struct OneCell {
        float: Option<f32>,
        int: Option<i32>,
    }

    impl Data for OneCell {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            self.int.or(self.float.map(|f| f as i32))
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            self.float.or(self.int.map(|i| i as f32))
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_cell_is_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<bool> {
            Some(self.float.is_some())
        }
        fn m2da_int_hashed(&self, _: i32, _: i32, _: i32) -> Option<i32> {
            self.m2da_int(0, "", 0, "")
        }
        fn m2da_float_hashed(&self, _: i32, _: i32, _: i32) -> Option<f32> {
            self.m2da_float(0, "", 0, "")
        }
        fn m2da_cell_is_float_hashed(&self, _: i32, _: i32, _: i32) -> Option<bool> {
            Some(self.float.is_some())
        }
    }

    /// When a script asks a table's cell at another number type than the cell is kept at, the engine shall answer the
    /// cell's four bytes read at the type asked, not the number converted: GetM2DAInt of a float cell holding 1.0 is
    /// 0x3F800000, and GetM2DAFloat of an int cell holding 0x3F800000 is 1.0; a cell asked at its own type is itself.
    /// [M2DA::GetIntByIndices 0x004EC420; M2DA::GetFloatByIndices 0x004EC370; Gff4::StructReader::ReadDword 0x004E4300]
    #[test]
    fn a_cell_asked_at_another_number_type_is_its_bytes_not_its_value() {
        const ONE_AS_BITS: i32 = 0x3F80_0000;
        let float_cell = OneCell {
            float: Some(1.0),
            int: None,
        };
        assert_eq!(int(&float_cell, 1, "c", 1, ""), Some(ONE_AS_BITS));
        assert_eq!(int_hashed(&float_cell, 1, 1, 1), Some(ONE_AS_BITS));
        assert_eq!(float(&float_cell, 1, "c", 1, ""), Some(1.0));
        let int_cell = OneCell {
            float: None,
            int: Some(ONE_AS_BITS),
        };
        assert_eq!(float(&int_cell, 1, "c", 1, ""), Some(1.0));
        assert_eq!(int(&int_cell, 1, "c", 1, ""), Some(ONE_AS_BITS));
    }
}
