use super::super::{for_each_stat, stat_of};
use super::slot_item;
use crate::game::Game;
use crate::game::items::{inventory, item_props};
use crate::game::party::membership;
use crate::tables::{areadata, bitm_base, ts_material};
use crate::world::World;
use crate::world::creature::life;
use crate::world::game::Data;
use crate::world::properties::MODIFIER;

/// `ScaleEquippedItems` (386, `0x006664D0` to `0x006A88F0`), read in the exe by lib-agent-2
/// (2026-10-18, lib-agent-2-scalepass.md): nothing for anything not a creature, for a level 0
/// once the creature's ItemsScaled is set (`+0xCC4`, which the spawn's call sets), for a
/// non-combatant (its Combatant, `+0xBD4`) or a party member. Else ItemsScaled is set, before
/// any item is looked at; a level 0 or less takes the area's areadata `TargetLevel` (table
/// 225, the area's AREA_ID row; -1 where it cannot be read), and does nothing where the area
/// has no AREA_ID. The column is level / 3 (signed, toward zero), ts_material's
/// `Material<column + 1>`; a column outside 0 to 7 (a level of 24 or more, or -3 or less)
/// ends the call. Each item in slots 0, 1, 2, 4, 5, 6, 7, 9, 10, 11, 12 and 13 of the active
/// set (not the cloak, nor Shale's or the dog's) whose bitm_base `ShowMaterial` is set and
/// whose MaterialProgress is not 0 takes that cell's material, a 0 or unread cell skipping
/// it, by `SetItemMaterialType` even where the material is the same (its stats off and on).
pub(crate) fn scale_equipped_items(game: &mut Game<'_>, creature: u32, level: i32) {
    let (Some(c), Some(place)) = (game.world.creature(creature), game.world.place(creature)) else {
        return;
    };
    if (c.items_scaled && level == 0) || c.profile.combatant != 0 || membership::in_party(game.world, creature) {
        return;
    }
    let area = place.area;
    if let Some(o) = game.world.creature_mut(creature) {
        o.items_scaled = true;
    }
    let area_id = game
        .world
        .script_state(area)
        .and_then(|a| a.locals.ints.get("AREA_ID").copied())
        .unwrap_or(0);
    if area_id == 0 && level <= 0 {
        return;
    }
    let data = game.tables();
    let level = if level > 0 {
        level
    } else {
        areadata::target_level(data, area_id)
    };
    // The level's band (`level / 3`, toward zero), compared unsigned with the bands' count: a negative one ends the
    // call too.
    let Some(band) = usize::try_from(level / 3)
        .ok()
        .filter(|&band| band < ts_material::BANDS)
    else {
        return;
    };
    for slot in [0, 1, 2, 4, 5, 6, 7, 9, 10, 11, 12, 13] {
        let Some((item, item_data)) = slot_item(game.world, creature, slot, -1) else {
            continue;
        };
        let (progression, base) = (item_data.material_progress, item_data.base_item);
        // `CCItem::GetShowMaterial` (0x00752C80): the item's +0x6E4, bitm_base's `ShowMaterial`.
        if bitm_base::show_material(data, base) == 0 || progression == 0 {
            continue;
        }
        let material = ts_material::material(data, band, progression);
        if material != 0 {
            inventory::set_material(game, item, material);
        }
    }
}

/// `GetItemStat` of an item; 0 for no item or no tables.
pub(crate) fn item_stat(world: &World, tables: &dyn Data, item: u32, stat: i32) -> f32 {
    world
        .item(item)
        .map_or(0.0, |i| stat_of(tables, i.base_item, i.material, stat))
}

/// `CCCreatureStats::ApplyItemStats` (0x0071B3C0): each of an equipped item's stats ([`super::super::stats_of`], worked out from the
/// item as it is at the call) times `scale` added to its wearer's property modifier by `AddModifier` (0x0071B2D0) with
/// the flag 1 (`PUSH 0x1` at 0x0071B582), in itemstatdefines' order. Nothing is kept of what was added: the scale -1
/// takes off what the scale 1 put on because the item's base and material are as they were, the material's change
/// bracketing itself with the two ([`inventory::set_material`]).
fn apply_item_stats(game: &mut Game<'_>, creature: u32, item: u32, scale: f32) {
    let Some((base_item, material)) = game.world.item(item).map(|i| (i.base_item, i.material)) else {
        return;
    };
    let tables = game.tables();
    for_each_stat(tables, base_item, material, |p, v| {
        life::update_property_flagged(game, creature, p, MODIFIER, v * scale, true); // CALL 0x0071B5AC
    });
}

/// [`apply_item_stats`] at the scale 1: an item's stats put on its wearer.
pub(in crate::game::items) fn add_stat_modifiers(game: &mut Game<'_>, creature: u32, item: u32) {
    apply_item_stats(game, creature, item, 1.0);
}

/// [`apply_item_stats`] at the scale -1: an item's stats taken off its wearer.
pub(in crate::game::items) fn remove_stat_modifiers(game: &mut Game<'_>, creature: u32, item: u32) {
    apply_item_stats(game, creature, item, -1.0);
}

/// An equipped item's stats and its own properties' effects (item_props.rs) on its wearer.
pub(in crate::game::items) fn add_stats(game: &mut Game<'_>, creature: u32, item: u32) {
    add_stat_modifiers(game, creature, item);
    item_props::apply_item_properties(game, creature, item);
}

/// Takes off what [`add_stats`] put on, in the order of `CCCreature::OnItemUnequipped` (0x006C19F0): the effects the
/// item made on its wearer first (`CCItem::RemoveCreatedEffects` 0x00757B90, CALL at 0x006C1A3E), then its stats
/// (`CCCreatureStats::ApplyItemStats` 0x0071B3C0 with the scale -1, CALL at 0x006C1A5D).
pub(in crate::game::items) fn remove_stats(game: &mut Game<'_>, creature: u32, item: u32) {
    item_props::unapply_item_properties(game, creature, item); // CALL 0x006C1A3E
    remove_stat_modifiers(game, creature, item); // CALL 0x006C1A5D
}
