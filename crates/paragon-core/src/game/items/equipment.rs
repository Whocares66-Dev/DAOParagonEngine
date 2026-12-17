//! An item equipped: the weapon sets and their slots, the stats an equipped item adds and takes off, the weapon style
//! and the hands, and the weapons' ammunition and projectiles.

use super::{ItemData, in_slot};
use crate::world::World;

mod ammunition;
mod appearance;
mod loadout;
mod slots;
mod stats;
mod weapons;

pub(super) use ammunition::destroy_made_ammo;
pub(crate) use ammunition::{default_ammo, is_made, shot_fired};

#[cfg(test)]
pub(crate) use appearance::stuck_removals_told;
pub(crate) use appearance::{
    build_model, equip_event, recompute_weapon_style, remove_projectiles_stuck_in, set_appearance, weapon_style,
};
pub(super) use loadout::equipment_on_item_removed;
pub use loadout::{equip, unequip};
pub(crate) use loadout::{equip_move, switch_weapon_set};
pub(crate) use slots::{can_equip_item_in_slot, find_location_for, item_in_equip_slot};
pub(super) use slots::{set_of, two_handed};
pub(super) use stats::{add_stat_modifiers, add_stats, remove_stat_modifiers, remove_stats};
pub(crate) use stats::{item_stat, scale_equipped_items};
pub(crate) use weapons::{
    ability_projectile, ammunition, ammunition_base_item, main_hand_piercing, main_hand_type, ranged_attack_range,
    ranged_weapon, weapon_column, weapon_projectile, weapon_projectile_crust, weapon_projectile_offset,
};
pub use weapons::{get_piercing_type, has_ranged_weapon};

/// `CanEquipItemInSlot`'s answers (its reason byte).
pub(crate) const EQUIP_NO: u8 = 0;
pub(crate) const EQUIP_OK: u8 = 1;
pub(crate) const EQUIP_UNUSABLE: u8 = 2;

/// The ability a party member needs to hold a heavy one-hander in the off hand (0xBDC, 0x006AF630).
pub(crate) const HEAVY_OFF_HAND_ABILITY: i32 = 3036;

/// The slots an `Equipment` adds (0x00798C60 loops 0 to 0x14).
pub(super) const EQUIPMENT_SLOTS: i32 = 20;

/// bitm_base's Type: a melee weapon, a shield, a staff, ammunition.
const TYPE_MELEE: i32 = 2;
pub(crate) const TYPE_SHIELD: i32 = 3;
const TYPE_STAFF: i32 = 5;
pub(crate) const TYPE_AMMO: i32 = 7;

fn slot_item(world: &World, creature: u32, slot: i32, set: i32) -> Option<(u32, &ItemData)> {
    let id = in_slot(world, creature, slot, set)?;
    Some((id, world.item(id)?))
}
