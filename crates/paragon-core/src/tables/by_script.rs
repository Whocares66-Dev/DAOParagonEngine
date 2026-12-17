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
        return tables.m2da_float(table, column, row, file).map(int_of_float_cell);
    }
    tables.m2da_int(table, column, row, file)
}

/// A float cell, the column by its name (`GetM2DAFloat`).
pub fn float(tables: &dyn Data, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
    if tables.m2da_cell_is_float(table, column, row, file) == Some(false) {
        return tables.m2da_int(table, column, row, file).map(float_of_int_cell);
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
        return tables.m2da_float_hashed(table, column_hash, row).map(int_of_float_cell);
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

    // Expose only the stored type. The script reader must choose the right getter
    // before interpreting those four bytes as the requested type.
    enum Cell {
        Float(f32),
        Int(i32),
    }

    impl Data for Cell {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            match self {
                Self::Int(value) => Some(*value),
                Self::Float(_) => None,
            }
        }

        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            match self {
                Self::Float(value) => Some(*value),
                Self::Int(_) => None,
            }
        }

        fn m2da_cell_is_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<bool> {
            Some(matches!(self, Self::Float(_)))
        }

        fn m2da_int_hashed(&self, table: i32, _: i32, row: i32) -> Option<i32> {
            self.m2da_int(table, "", row, "")
        }

        fn m2da_float_hashed(&self, table: i32, _: i32, row: i32) -> Option<f32> {
            self.m2da_float(table, "", row, "")
        }

        fn m2da_cell_is_float_hashed(&self, table: i32, _: i32, row: i32) -> Option<bool> {
            self.m2da_cell_is_float(table, "", row, "")
        }
    }

    /// GetIntByIndices (0x004EC420) and GetFloatByIndices (0x004EC370) read the same field
    /// as a dword or a float. The signed bit pattern survives both named and hashed reads.
    #[test]
    fn script_numeric_reads_preserve_the_cells_four_bytes() {
        for (number, bits) in [(1.0, 0x3F80_0000), (-2.5, -0x3FE0_0000)] {
            for cell in [Cell::Float(number), Cell::Int(bits)] {
                assert_eq!(int(&cell, 1, "c", 3, ""), Some(bits));
                assert_eq!(int_hashed(&cell, 1, 123, 3), Some(bits));
                assert_eq!(float(&cell, 1, "c", 3, ""), Some(number));
            }
        }
    }
}
