use super::super::{SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO, active_set, in_slot};
use super::slot_item;
use crate::game::combat::attack::reach::RANGED_CAP;
use crate::scripting::commands::names::{GET_WEAPON_ATTACK_RATING, GET_WEAPON_BASE_DAMAGE};
use crate::tables::bitm_base;
use crate::world::World;
use crate::world::game::Data;

/// `CCCreature::HasRangedWeapon` (0x006A2AD0): a humanoid (`ForScript_IsHumanoid` 0x006A25A0, its apr_base
/// `CombatModelTree` naming "combat_humanoid", 0x006A2ADE) whose main hand of the active set holds an item (0x006A2AF6)
/// of bitm_base `Type` 6, a bow or crossbow (0x006A2B26), or 5, a staff (0x006A2B37). The type is read into a zero, so
/// an item with no such cell, or no tables at all (`g_rules` null, 0x006A2B04), is none.
pub(crate) fn has_ranged_weapon(world: &World, tables: &dyn Data, creature: u32) -> bool {
    if !crate::game::combat::attack::deathblow_start::combat_humanoid(world, tables, creature) {
        return false;
    }
    // No item in the main hand: no ranged weapon (0x006A2AF6).
    let Some((_, main)) = slot_item(world, creature, SLOT_MAIN, active_set(world, creature)) else {
        return false;
    };
    // `HasRangedWeapon` 0x006A2AD0: 0x006A2B23 `CMP EAX, 0x6`, 0x006A2B2F `CMP EAX, 0x5`.
    matches!(bitm_base::type_(tables, main.base_item), 5 | 6)
}

/// The range of a creature's ranged attack as `Commands::AttackStart` (0x00742FD0) builds its approach: none where it
/// has no ranged weapon (0x0074304B `HasRangedWeapon`, 0x00743057 the melee branch); else the main hand's bitm_base
/// `Range` (0x0074307E with an item, `CRules::GetFloat` over the default), [`bitm_base::NO_RANGE`] where it has none or
/// there is no item (the float at 0x00B07ECC, loaded at 0x0074305D), capped at 60 m (`ClampReach60` 0x0069F330).
pub(crate) fn ranged_attack_range(world: &World, tables: &dyn Data, creature: u32) -> Option<f32> {
    if !has_ranged_weapon(world, tables, creature) {
        return None;
    }
    // No item: the default the read would have kept (0x0074305D).
    let Some((_, main)) = slot_item(world, creature, SLOT_MAIN, active_set(world, creature)) else {
        return Some(bitm_base::NO_RANGE.min(RANGED_CAP));
    };
    Some(bitm_base::range(tables, main.base_item).min(RANGED_CAP))
}

/// The bitm_base `Type` of the main hand's weapon of the active set (item +0x6E0): 5 staff, 6 bow or crossbow.
pub(crate) fn main_hand_type(world: &World, tables: &dyn Data, creature: u32) -> Option<i32> {
    let (_, main) = slot_item(world, creature, SLOT_MAIN, active_set(world, creature))?;
    Some(bitm_base::type_(tables, main.base_item))
}

/// The prj_base row of the projectile a creature's weapon shoots (`0x006B6FF1..0x006B709B`, DAOLib dev/COMBAT.md "A
/// shot's projectile"): bitm_base's `Projectile` of the base item of the item in RANGEDAMMO (slot 2) of the
/// active set, replaced by the main hand's local `PROJECTILE_OVERRIDE` where that is not 0, and read only where
/// there is an ammunition item. The weapon's own `Projectile` is never read. None for no ammunition or a row of 0
/// (the shot goes straight to its impact). The slot is the engine's own to fill ([`default_ammo`](super::default_ammo)).
pub(crate) fn weapon_projectile(world: &World, tables: &dyn Data, creature: u32) -> Option<i32> {
    let set = active_set(world, creature);
    let (_, ammo) = slot_item(world, creature, SLOT_RANGEDAMMO, set)?;
    let mut row = bitm_base::projectile(tables, ammo.base_item);
    let local = in_slot(world, creature, SLOT_MAIN, set)
        .and_then(|main| world.script_state(main))
        .and_then(|o| o.locals.ints.get("PROJECTILE_OVERRIDE").copied())
        .unwrap_or(0);
    if local != 0 {
        row = local;
    }
    (row > 0).then_some(row)
}

/// The projectile row of an ability's launch: a weapon's (an archer's shot, `abi_base` `Flags` bit 0,
/// `0x006B71B8`) or the ability's own `Projectile` (`ability.projectile`), 0 for none.
pub(crate) fn ability_projectile(
    world: &World,
    tables: &dyn Data,
    caster: u32,
    ability: &crate::game::combat::ability::AbilityRow,
) -> i32 {
    if ability.flags & 1 != 0 {
        weapon_projectile(world, tables, caster).unwrap_or(0)
    } else {
        ability.projectile
    }
}

/// `CCItem::GetPiercingType` (0x007532A0): bitm_base's (table 6) PiercingType of the item's base item (+0x464), 0 where
/// the row has no such cell or there are no rules (0x007532AE, 0x007532AB: `CRules::GetInt` 0x00A2CCC0 writes only a
/// cell it finds).
pub fn get_piercing_type(world: &World, tables: &dyn Data, item: u32) -> i32 {
    // A method of the item: its callers hold one (the deathblow's main hand, 0x00745F11). No item is no type.
    let Some(item) = world.item(item) else {
        return 0;
    };
    bitm_base::piercing_type(tables, item.base_item)
}

/// [`get_piercing_type`] of the item in a creature's main hand (1 blade, 2 blunt: the deathblow's weapon key,
/// `0x00745F11` to `0x00745F3A`); none for an empty hand.
pub(crate) fn main_hand_piercing(world: &World, tables: &dyn Data, creature: u32) -> Option<i32> {
    let main = in_slot(world, creature, SLOT_MAIN, active_set(world, creature))?;
    Some(get_piercing_type(world, tables, main))
}

/// `GetWeaponAttackRating` (693), `GetWeaponBaseDamage` (699) and
/// `GetWeaponArmorPenetration` (703), which share `0x0066A3B0` (DAOLib dev/ITEMS.md, read): the
/// weapon in the hand (1 the main, else the off hand), one bitm_base column at its base item:
/// CombatRating, BaseDamage, and `ArmourPenetration`, a column bitm_base does not have, so
/// always 0. No material, no attributes; 0 for no weapon. Seen in play (Eluvian, 2026-10-18:
/// Valor's longsword 2, 7 and 0, his kite shield 0 and 0, a dagger 1.5 and 1).
pub(crate) fn weapon_column(world: &World, tables: &dyn Data, creature: u32, main_hand: bool, command: u16) -> f32 {
    let slot = if main_hand { SLOT_MAIN } else { SLOT_OFFHAND };
    let Some((_, weapon)) = slot_item(world, creature, slot, -1) else {
        return 0.0;
    };
    match command {
        GET_WEAPON_ATTACK_RATING => bitm_base::combat_rating(tables, weapon.base_item),
        GET_WEAPON_BASE_DAMAGE => bitm_base::base_damage(tables, weapon.base_item) as f32,
        _ => bitm_base::armour_penetration(tables, weapon.base_item),
    }
}

/// The effect row attached to a weapon's projectile (+0x4AC): the ammunition item's local `ITEM_CRUST` (well-known
/// variable 10), 0 for none.
pub(crate) fn weapon_projectile_crust(world: &World, creature: u32) -> i32 {
    in_slot(world, creature, SLOT_RANGEDAMMO, active_set(world, creature))
        .and_then(|ammo| world.script_state(ammo))
        .and_then(|o| o.locals.ints.get("ITEM_CRUST").copied())
        .unwrap_or(0)
}

/// The ammunition in `creature`'s ranged slot of its active set (`Equipment`'s slot 2, `ItemIn(2)` in
/// `CCCreature::OnAnimEventProjectileLoad` 0x006B6F60).
pub(crate) fn ammunition(world: &World, creature: u32) -> Option<u32> {
    in_slot(world, creature, SLOT_RANGEDAMMO, active_set(world, creature))
}

/// The base item of the ammunition in `creature`'s ranged slot of its active set (the slot 2 item's +0x464, which
/// `CCCreature::OnAnimEventProjectileLoad` 0x006B6F60 stores in its projectile's +0x4B0 at 0x006B709A); 0 with none,
/// the constructor's.
pub(crate) fn ammunition_base_item(world: &World, creature: u32) -> i32 {
    ammunition(world, creature)
        .and_then(|ammo| world.item(ammo))
        .map_or(0, |i| i.base_item)
}

/// How far along its hold node's z an attack's projectile is held (+0x4F0, read by `CProjectile::AttachToHoldNode`
/// 0x007E6F70 at 0x007E7006): bitm_base's `ProjectileOffset` (column 0xFA66B18D, DAOLib dev/gda_schema.csv) of the base
/// item of the main hand's item of the active set (`CRules::GetFloat` on table 6, the column pushed at 0x006B6FE4, in
/// `CCCreature::OnAnimEventProjectileLoad` 0x006B6F60); 0 with no item there or no such cell, the 0.0 the local is
/// given first (0x006B6F99).
pub(crate) fn weapon_projectile_offset(world: &World, tables: &dyn Data, creature: u32) -> f32 {
    slot_item(world, creature, SLOT_MAIN, active_set(world, creature))
        .map_or(0.0, |(_, main)| bitm_base::projectile_offset(tables, main.base_item))
}
