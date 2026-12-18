use super::super::{SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO, in_slot};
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
/// Returns the base item for the range lookup. Strafing already has the mover's appearance.
pub(crate) fn ranged_weapon(world: &World, tables: &dyn Data, creature: u32, appearance: Option<i32>) -> Option<i32> {
    let (_, main) = slot_item(world, creature, SLOT_MAIN, -1)?;
    // Check the type first to avoid fetching the owned CombatModelTree string for melee fighters.
    if !matches!(bitm_base::type_(tables, main.base_item), 5 | 6) {
        return None;
    }
    let look = appearance.unwrap_or_else(|| world.model_state(creature).map_or(0, |m| m.appearance));
    crate::game::combat::attack::deathblow_start::combat_humanoid_look(tables, look).then_some(main.base_item)
}

pub fn has_ranged_weapon(world: &World, tables: &dyn Data, creature: u32) -> bool {
    ranged_weapon(world, tables, creature, None).is_some()
}

/// The range of a creature's ranged attack as `Commands::AttackStart` (0x00742FD0) builds its approach: none where it
/// has no ranged weapon (0x0074304B `HasRangedWeapon`, 0x00743057 the melee branch); else the main hand's bitm_base
/// `Range` (0x0074307E), defaulting to [`bitm_base::NO_RANGE`] (the float at 0x00B07ECC, loaded at 0x0074305D),
/// capped at 60 m (`ClampReach60` 0x0069F330).
pub(crate) fn ranged_attack_range(world: &World, tables: &dyn Data, creature: u32) -> Option<f32> {
    let base = ranged_weapon(world, tables, creature, None)?;
    Some(bitm_base::range(tables, base).min(RANGED_CAP))
}

/// The bitm_base `Type` of the main hand's weapon of the active set (item +0x6E0): 5 staff, 6 bow or crossbow.
pub(crate) fn main_hand_type(world: &World, tables: &dyn Data, creature: u32) -> Option<i32> {
    let (_, main) = slot_item(world, creature, SLOT_MAIN, -1)?;
    Some(bitm_base::type_(tables, main.base_item))
}

/// The live weapon and ammunition at the projectile load mark (0x006B6F60).
pub(crate) struct WeaponProjectile {
    pub row: i32,
    pub ammo: u32,
    pub base_item: i32,
    pub crust: i32,
    pub offset: f32,
}

/// The launcher can override the ammunition's projectile but cannot shoot without
/// ammunition (0x006B6FF1..0x006B709B). Only an ordinary attack uses the main hand's
/// ProjectileOffset (0x006B6FE4). Aimed talents still take the ammo's ITEM_CRUST (0x006B7101).
pub(crate) fn weapon_projectile(
    world: &World,
    tables: &dyn Data,
    creature: u32,
    attack: bool,
) -> Option<WeaponProjectile> {
    let slots = &world.holdings(creature)?.equipped;
    let ammo = *slots.get(&SLOT_RANGEDAMMO)?;
    let base_item = world.item(ammo)?.base_item;
    let main = slots.get(&SLOT_MAIN).copied();
    let local = |id, name: &str| world.script_state(id)?.locals.ints.get(name).copied();
    let row = main
        .and_then(|id| local(id, "PROJECTILE_OVERRIDE"))
        .filter(|&v| v != 0)
        .unwrap_or_else(|| bitm_base::projectile(tables, base_item));
    if row <= 0 {
        return None;
    }
    let offset = main
        .filter(|_| attack)
        .and_then(|id| world.item(id))
        .map_or(0.0, |item| bitm_base::projectile_offset(tables, item.base_item));
    Some(WeaponProjectile {
        row,
        ammo,
        base_item,
        crust: local(ammo, "ITEM_CRUST").unwrap_or(0),
        offset,
    })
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
    let main = in_slot(world, creature, SLOT_MAIN, -1)?;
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
