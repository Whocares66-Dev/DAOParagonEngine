//! The attack swing animations and their selection keys.

use super::table;

table! { nosynccombatanims = 104 {
    /// CombatAnimTable::Load (0x00A3B240) skips an incomplete key.
    weapon_wield: Int "WeaponWield" 0x1DE44006, absent by reader;
    /// CombatAnimTable::Load (0x00A3B240) skips an incomplete key.
    attacker_result: Int "AttackerResult" 0xE4D64BCE, absent by reader;
    /// The swing picker uses animation 0 where absent.
    attacker_animation: Int "AttackerAnimation" 0x7A868A6A, absent 0;
} }
