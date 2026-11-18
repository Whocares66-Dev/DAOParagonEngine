//! cla_data (m2da_base 3, Classes): one row a creature class (1 warrior, 2 mage, 3 rogue, ...).

use super::table;

table! { cla_data = 3 {
    /// Whether the class has mana rather than stamina, as the stats' flag (+0x6C) holds it; 0 where absent, stamina:
    /// `CCCreatureStats::SetClassHasMana` 0x0071A070 stores 0 in its out before the read.
    b_uses_mana: Int "BUsesMana" 0x34E302CF, absent 0;
} }
