//! effects (m2da_base 136, Effects): one row an effect type, read by the effect's type (`CGameEffect` +0x14).

use super::table;

table! { effects = 136 {
    /// Whether an effect of the type stays on a creature through its death. Where absent it shall answer 0:
    /// `CGameEffect::GetIgnoreDeath` 0x00A653A0 reads it through `CGameEffect::GetEffectsTableInt` 0x00A65260 with the
    /// default 0, which the read leaves where the row or the column is missing.
    ignore_death: Int "IgnoreDeath" 0xB2B84870, absent 0;
} }
