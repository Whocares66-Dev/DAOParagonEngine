//! cla_data (m2da_base 3, Classes): one row a creature class (1 warrior, 2 mage, 3 rogue, ...).

use super::table;

table! { cla_data = 3 {
    /// Whether the class has mana rather than stamina, as the stats' flag (+0x6C) holds it; 0 where absent, stamina:
    /// `CCCreatureStats::SetClassHasMana` 0x0071A070 stores 0 in its out before the read.
    b_uses_mana: Int "BUsesMana" 0x34E302CF, absent 0;
    /// The talk table's string of the class's name. `ForScript_ShowSpecUnlockedNotification` 0x00628E10 takes no text
    /// where the read does not answer (the `TEST AL, AL` at 0x00628EE4 past the copy), so it answers none and that
    /// reader's port says what it leaves.
    name_str_ref: Int "NameStrRef" 0x3273F70D, absent by reader;
    /// The class's icon; empty where absent: 0x00628E10 reads it into an empty string it makes first (0x00628F33).
    icon: Text "Icon" 0xBCDDB871, absent "";
} }
