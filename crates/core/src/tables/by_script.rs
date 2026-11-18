//! The scripts' own reads of a table: `GetM2DAInt` 0x006544F0, `GetM2DAFloat` 0x006547C0, `GetM2DAString` 0x00653EF0
//! and `GetM2DAResource` 0x00654150 (a cell by a column a script names), `GetHashedM2DAInt` (a cell by a hash a script
//! gives), `GetM2DARows`, `GetM2DARowIdFromRowIndex` and `GetM2DAColumns` 0x00654AE0 (a table's shape). The table, the
//! column and the file are the script's, so these are the only reads that take them from outside a declaration; the
//! commands' handlers (`scripting/commands/world`) call nothing else.

use crate::world::game::Data;

/// An int cell, the column by its name (`GetM2DAInt`).
pub fn int(tables: &dyn Data, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
    tables.m2da_int(table, column, row, file)
}

/// A float cell, the column by its name (`GetM2DAFloat`).
pub fn float(tables: &dyn Data, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
    tables.m2da_float(table, column, row, file)
}

/// A text cell, the column by its name (`GetM2DAString`, `GetM2DAResource`).
pub fn string(tables: &dyn Data, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
    tables.m2da_string(table, column, row, file)
}

/// An int cell, the column by its hash (`GetHashedM2DAInt`).
pub fn int_hashed(tables: &dyn Data, table: i32, column_hash: i32, row: i32) -> Option<i32> {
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
