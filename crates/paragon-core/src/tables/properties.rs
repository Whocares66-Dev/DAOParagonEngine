//! properties (m2da_base 98): one row a creature property (strength 1, dexterity 2, magic 4, ...), the property's id
//! its row's index (`LoadDefinitions` 0x007964F0).

use super::table;
use crate::world::game::Data;

table! { properties = 98 {
    /// The talk table's string of the property's name in lower case, which a requirement's line shows; 0 where absent,
    /// the line falls back to the property's stat (`GuiFSCommand::GetItemRequirements` 0x00715440 at 0x007156BB).
    name_lower_str_id: Int "NameLowerStrID" 0xAFEA8EFB, absent 0;
    /// The property's stat name, a requirement's line where the property has no name; empty where absent (0x007156EE).
    stat: Text "Stat" 0x1F872A59, absent "";
    /// The most a property may be. `CCParty::CCParty` 0x0063A3C0 works out no level cap where the read of the
    /// experience row's does not answer (the `JZ` at 0x0063B7AD past the walk), so it answers none and that reader's
    /// port says what it leaves.
    max: Float "Max" 0x61D4DEBF, absent by reader;
} }

/// Whether the table is there (`GdaStore::FindTable(0x62)`, 0x0071569E): `GetItemRequirements` 0x00715440 names no
/// property without it.
pub fn present(tables: &dyn Data) -> bool {
    super::present(tables, ID)
}

/// The name of an attribute in the GUI's StatList (0x007B9D05). A missing name is empty.
pub fn stat_list_label(tables: &dyn Data, row: i32) -> String {
    const STAT: i32 = super::column_hash("Stat") as i32;
    tables.m2da_string_hashed(ID, STAT, row).unwrap_or_default()
}
