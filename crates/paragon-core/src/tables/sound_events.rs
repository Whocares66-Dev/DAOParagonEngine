//! Sound events whose column names come from labels or animation event text.

use crate::world::game::Data;

/// The named sound event as stored in its file. Its reader decides how to handle missing and empty values.
pub fn event(tables: &dyn Data, file: &str, row: i32, column: &str) -> Option<String> {
    tables.m2da_string(-1, column, row, file)
}
