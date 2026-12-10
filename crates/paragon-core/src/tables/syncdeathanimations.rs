//! The synchronized deathblow animations and their selection keys.

use super::table;

table! { syncdeathanimations = 102 {
    /// CombatAnimTable::Load (0x00A3B240) skips an incomplete key.
    piercing_type: Int "PiercingType" 0x97F088C1, absent by reader;
    /// CombatAnimTable::Load (0x00A3B240) skips an incomplete key.
    position: Int "Position" 0x0868DFA9, absent by reader;
    /// CombatAnimTable::Load (0x00A3B240) skips an incomplete key.
    appearance: Int "Appearance" 0x052BEA01, absent by reader;
    /// CombatAnimTable::Load (0x00A3B240) skips an incomplete key.
    weapon_wield: Int "WeaponWield" 0x1DE44006, absent by reader;
    /// CombatAnimTable::Load (0x00A3B240) skips an incomplete key.
    partsbased: Int "Partsbased" 0x79D3E5B1, absent by reader;
    /// GetDeathAnimation (0x005CA740) starts with 0 for the killer's animation.
    cast_anim: Int "CastAnim" 0xF95409F5, absent 0;
    /// GetDeathAnimation (0x005CA740) starts with 0 for the target's animation.
    react: Int "React" 0x2855ABEC, absent 0;
} }
