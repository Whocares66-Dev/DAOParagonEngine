//! cla_data (m2da_base 3, Classes): one row a creature class (1 warrior, 2 mage, 3 rogue, ...).

use super::table;
use crate::world::game::Data;

table! { cla_data = 3 {
    /// Whether the class has mana rather than stamina, as the stats' flag (+0x6C) holds it; 0 where absent, stamina:
    /// `CCCreatureStats::SetClassHasMana` 0x0071A070 stores 0 in its out before the read.
    b_uses_mana: Int "BUsesMana" 0x34E302CF, absent 0;
    /// The talk table's string of the class's name. `ForScript_ShowSpecUnlockedNotification` 0x00628E10 takes no text
    /// where the read does not answer (the `TEST AL, AL` at 0x00628EE4 past the copy), so it answers none and that
    /// reader's port says what it leaves.
    name_str_ref: Int "NameStrRef" 0x3273F70D, absent by reader;
    /// The talk table's string of the class or specialization description; 0 where absent.
    desc_str_ref: Int "DescStrRef" 0x50A903B6, absent 0;
    /// The class's icon; empty where absent: 0x00628E10 reads it into an empty string it makes first (0x00628F33).
    icon: Text "Icon" 0xBCDDB871, absent "";
    /// The base class of a specialisation row (`CCCreature::CanLevelUp` 0x006ACBC0 checks `ok && rowVal != 0 && rowVal
    /// == cls`), so it answers none where absent.
    base_class: Int "BaseClass" 0x37760E31, absent by reader;
    /// The starting ability granted by a specialisation (`CCCreature::CanLevelUp` 0x006ACBC0 skips the row where the
    /// read fails), so it answers none where absent.
    starting_ability1: Int "StartingAbility1" 0x4D8C23AB, absent by reader;
    /// The achievement name that unlocks a specialisation (`CCCreature::CanLevelUp` 0x006ACBC0 skips the row where the
    /// read fails), so it answers none where absent.
    achievement: Text "Achievement" 0x1E6721D3, absent by reader;
} }

/// Resolve the class label through the same column used by CCCreatureStats::SetClassName
/// (0x00719FC0) and ShowSpecUnlockedNotification (0x00628E10). Views start with empty
/// text, so an unresolved class cannot inherit another party member's label.
pub fn display_name(data: &dyn Data, class: i32) -> String {
    name_str_ref(data, class)
        .and_then(|id| data.string(id))
        .unwrap_or_default()
}

/// The rows' ids in the table's order (`CCCreature::CanLevelUp` 0x006ACBC0 walks by row index); none where there is no
/// such table.
pub fn ids(tables: &dyn Data) -> Option<Vec<i32>> {
    super::row_ids(tables, ID)
}
