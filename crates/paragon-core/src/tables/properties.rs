//! properties (m2da_base 98): one row a creature property (strength 1, dexterity 2, magic 4, ...), the property's id
//! its row's index (`LoadDefinitions` 0x007964F0).

use super::table;
use crate::world::game::Data;

table! { properties = 98 {
    /// The talk table's string of the property's display name; 0 where absent.
    name_str_id: Int "NameStrID" 0xB133F6F9, absent 0;
    /// The talk table's string of the property's name in lower case, which a requirement's line shows; 0 where absent,
    /// the line falls back to the property's stat (`GuiFSCommand::GetItemRequirements` 0x00715440 at 0x007156BB).
    name_lower_str_id: Int "NameLowerStrID" 0xAFEA8EFB, absent 0;
    /// The talk table's string of the property's tooltip description; 0 where absent.
    desc_str_id: Int "DescStrID" 0x3593B3FD, absent 0;
    /// The property's stat name, a requirement's line where the property has no name; empty where absent (0x007156EE).
    stat: Text "Stat" 0x1F872A59, absent "";
    /// The most a property may be. `CCParty::CCParty` 0x0063A3C0 works out no level cap where the read of the
    /// experience row's does not answer (the `JZ` at 0x0063B7AD past the walk), while `SetLimitsFromRow` 0x0079C390
    /// falls back to `f32::MAX`, so it answers none and each reader's port says what it leaves.
    max: Float "Max" 0x61D4DEBF, absent by reader;
    /// The property's kind string (`DEPLETABLE`, `ATTRIBUTE`, `DERIVED`, else simple); empty where absent
    /// (`CreatureProperty::Create` 0x00796230).
    type_: Text "Type" 0x12A02374, absent "";
    /// The least a property may be; `f32::MIN` where absent (`SetLimitsFromRow` 0x0079C390).
    min: Float "Min" 0xB8F84387, absent f32::MIN;
    /// Which engine formula adds to the property's total; 0 where absent, none (`CreatureProperty::Create`
    /// 0x00796230).
    engine_link: Int "EngineLink" 0x106CCDD5, absent 0;
    /// A depletable property's out-of-combat regeneration property; 0 where absent (`CreatureProperty::Create`
    /// 0x00796230).
    non_combat_effect: Int "NonCombatEffect" 0x7A3DF160, absent 0;
    /// A depletable property's in-combat regeneration property; 0 where absent (`CreatureProperty::Create` 0x00796230).
    combat_effect: Int "CombatEffect" 0xE24B074D, absent 0;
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

/// The rows' ids in index order, defaulting to the index where `m2da_row_id` answers none; empty where there is no
/// table.
pub fn row_ids_or_index(tables: &dyn Data) -> Vec<i32> {
    super::row_ids_or_index(tables, ID)
}
