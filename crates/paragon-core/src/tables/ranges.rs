//! The distances used for combat and detection.

use super::table;
use crate::world::game::Data;

table! { ranges = 134 {
    /// Internal range label (`SpellRngPers`, `SpellRngMed`, `SpellRngParty`, ...); empty where absent.
    label: Text "Label", absent "";
    /// Ability reach and survival tracking use 0.0 where absent.
    primary_range: Float "PrimaryRange" 0x45BD822C, absent 0.0;
    /// Talk-table StrRef of the display range word (`Personal`, `Short`, `Medium`, `Long`, ...); 0 where absent.
    str_id: Int "StrID", absent 0;
} }

/// Row IDs in `ranges.gda` in table order.
pub fn ordered_ids(tables: &dyn Data) -> impl Iterator<Item = i32> + '_ {
    (0..tables.m2da_rows(ID, "").unwrap_or(0)).map_while(|index| tables.m2da_row_id(ID, index, ""))
}
