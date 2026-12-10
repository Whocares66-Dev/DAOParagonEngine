//! effects (m2da_base 136, Effects): one row an effect type, read by the effect's type (`CGameEffect` +0x14).

use super::table;

table! { effects = 136 {
    /// Whether an effect of the type stays on a creature through its death. Where absent it shall answer 0:
    /// `CGameEffect::GetIgnoreDeath` 0x00A653A0 reads it through `CGameEffect::GetEffectsTableInt` 0x00A65260 with the
    /// default 0, which the read leaves where the row or the column is missing.
    ignore_death: Int "IgnoreDeath" 0xB2B84870, absent 0;
    /// CGameEffect's constructor leaves a scripted effect's flags at 0 where absent (0x00A650E2).
    flags: Int "Flags" 0xD97C90C5, absent 0;
    /// CGameEffect's constructor leaves a scripted effect's animation at 0 where absent (0x00A650E2).
    animation: Int "Animation" 0x43C8D895, absent 0;
    /// CGameEffect's constructor leaves a scripted effect's priority at 0 where absent (0x00A650F5).
    priority: Int "Priority" 0x76E5BBCB, absent 0;
    /// The hostility check treats a missing flag as clear.
    b_consider_hostile: Int "BConsiderHostile" 0x1F420294, absent 0;
    /// The apply handler (0x007A0EA4) adds no camera follow where the flag is absent.
    camera_follow: Bool "CameraFollow" 0xB996F185, absent false;
} }
