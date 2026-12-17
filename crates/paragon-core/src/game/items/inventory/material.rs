//! Item material changes and holder notifications.

use super::re_add_item;
use crate::animation::character;
use crate::game::Game;
use crate::game::items::{equipment, item_props, runes, worth};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::creature::drawn_weapons;

/// `SetItemMaterialType` (`ForScript_SetItemMaterialType` 0x00756540): on a wearer, the old material's stats off and
/// the new one's on (`ApplyItemStats` -1 then +1, 0x007565A3, 0x007565D8: the itemstats modifiers alone, the item's own
/// property effects left as they are); then, when the wearer has an appearance and the item's slot maps to an
/// appearance slot (`CAppearance::SlotOfInventorySlot` 0x007480D0: inventory slots 0, 1, 2, 4, 5, 6, 7 and 8; any other
/// maps to none), the model's part reloaded (`0x006C1400`) and `RecheckWeaponsDrawn(1, 1)` (0x00756634).
pub(crate) fn set_material(game: &mut Game<'_>, item: u32, material: i32) {
    let wearer = item_props::wearer(game.world, item);
    if let Some(owner) = wearer {
        equipment::remove_stat_modifiers(game, owner, item);
    }
    if let Some(i) = game.world.item_mut(item) {
        i.material = material;
    }
    if let Some(owner) = wearer {
        equipment::add_stat_modifiers(game, owner, item);
        // `SlotItemLocation::GetSlotOfItem` (0x007F4EE0): the slot the wearer holds the item in.
        let slot = game
            .world
            .holdings(owner)
            .and_then(|o| o.equipped.iter().find(|(_, i)| **i == item))
            .map_or(crate::animation::character::NO_SLOT.into(), |(slot, _)| *slot);
        let appearance_slot = character::slot_of_inventory_slot(slot);
        if usize::from(appearance_slot) < crate::animation::character::APPEARANCE_SLOTS {
            // `CAppearance::SetSlotMaterialType` (0x00747DD0, called at 0x00756615), then `SetAppearance` (0x00756629).
            if let Some(o) = game.world.creature_mut(owner) {
                o.slot_looks.set_slot_material_type(appearance_slot, material);
            }
            // `SetAppearance` with the creature's own appearance (all its arguments 0): unchanged.
            equipment::set_appearance(game, owner, false); // CALL 0x006C1400 at 0x00756629
            // The draws it raises (events 3 and 4) are left on the creature's state, as the load's own call leaves
            // them.
            if let Some(c) = game.world.creature_mut(owner) {
                drawn_weapons::recheck_instant(c, true);
            }
        }
    }
    // 0x00756540 step 5: the rune slots sized to the new count (runes.rs).
    runes::fit_runes(game, item);
    // The holder's slot 0x28 with the item (0x007566D8).
    notify_holder(game, item);
    // Then the Cost counted again (0x007566DC).
    worth::recalculate_cost(game.world, game.tables, item);
}

/// `CCItem::SetDamaged` (0x00753250) leaves a worn item alone. Otherwise the full integer is stored
/// and the location re-adds the item, even for a repeated value. The final vf64 is a no-op (0x005BDCF0).
pub(crate) fn set_damaged(game: &mut Game<'_>, item: u32, value: i32) {
    if item_props::wearer(game.world, item).is_none()
        && let Some(data) = game.world.item_mut(item)
    {
        data.damaged = value;
        notify_holder(game, item);
    }
}

/// The tail of `ForScript_SetItemMaterialType`, `ForScript_SetItemIrremovable` (0x00752BF0),
/// `ForScript_SetItemIndestructible` (0x00752C30) and `ForScript_SetItemAbilityId` (0x00752D80): the holder's slot 0x28
/// with the item, called where the holder (+0x4E8) is non-null: `ListItemLocation::ReAddItem` (0x007CA770) for a list
/// location (a Backpack, the plot items and an ItemRepository share it), a bare `ret 4` (0x00455850) for an equipment
/// slot and for the base `ItemLocation`. With the global flags or'd with 0x46 (no events, no alert, no new mark) the
/// item is removed whole (`ItemLocation::Remove` with count -1, the vtable's slot 2) and added again
/// (`Backpack::AddItem` 0x00761940, 0x007CA7DF), which `FindLocationFor` places.
pub(crate) fn notify_holder(game: &mut Game<'_>, item: u32) {
    let owner = game.world.item(item).map_or(OBJECT_INVALID, |i| i.owner);
    if owner != OBJECT_INVALID
        && item_props::wearer(game.world, item).is_none()
        && game.world.backpack(owner).contains(&item)
    {
        re_add_item(game, item, owner); // 0x007566D8, 0x00752C1E, 0x00752C5E, 0x00752DAE
    }
}
