//! Interface-driven item actions: equipping, unequipping, repairing, dropping, closing the inventory, and sound rows.

use super::{EQUIP_EVENT_FLAG, SLOT_MAIN, SLOT_OFFHAND, active_set, destroy_item, equipment, in_slot, inventory};
use crate::game::Game;
use crate::scripting::delivery::through_functions;
use crate::tables::bitm_base;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// `GUIInventory::HandleMessage_ClearNewlyAcquiredFlagMessage` (0x00731B70): the item's NewlyAcquired off (0x00731BC3),
/// and, where it is in one of the party inventory's two lists, the same of every item of that list with the same
/// `StackingGroupID` (+0x600) as its own: the backpack's (the inventory's +0x8, 0x00731BF5) or the plot items' (+0x18,
/// 0x00731C9D). The list an item is in is [`inventory::InventoryList::of`]'s, plot before copper
/// (`Inventory::FindLocationFor` 0x0073F710). An item anywhere else (worn, in the money's location, elsewhere) is the
/// only one cleared, and an id that is not an item's (`GetItemById` 0x005D5870) clears nothing.
///
/// Left: the handled answer (AL = 1, 0x00731D41), which Paragon's caller gives itself; the `ItemIteratorHandle`
/// (0x00731C07), the exe's way of walking a list; and the group's compare as 32 bits (0x00731C4D), the same as the
/// f32's `==` for the whole numbers the groups are.
pub fn clear_newly_acquired(world: &mut World, item: u32) {
    use inventory::InventoryList;
    let Some(i) = world.item(item) else {
        return;
    };
    let (group, own_list) = (i.props.stacking_group, InventoryList::of(i));
    let party = world.party();
    let in_party_lists = i.owner == party && own_list != InventoryList::Money;
    if let Some(i) = world.item_mut(item) {
        i.newly_acquired = false;
    }
    if !in_party_lists {
        return;
    }
    let len = world.backpack(party).len();
    for idx in 0..len {
        let Some(&id) = world.backpack(party).get(idx) else {
            break;
        };
        if id != item
            && let Some(i) = world.item_mut(id)
            && InventoryList::of(i) == own_list
            && i.props.stacking_group == group
        {
            i.newly_acquired = false;
        }
    }
}

/// What an equip or unequip from the interface asks of the host: whether it was done, and the `sound_gui` row to play
/// as `PlayGUISound(row, "Click")` (`None` where no sound plays), and whether the inventory movie flashes its full
/// overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GuiItemMove {
    pub done: bool,
    pub sound_row: Option<i32>,
    pub flash_full: bool,
}

/// The `sound_gui` row of an equip (`CCCreature::HandleMessage_EquipItemMessage` 0x006BE330) by the base item's `Type`
/// and its `SoundVariation` (bitm_base column 0xEC2488DC, `CCItem::GetSoundVariation` 0x00753170).
pub fn equip_sound_row(item_type: i32, variation: i32) -> i32 {
    match item_type {
        2 => 0x13 + 2 * i32::from(variation != 0),
        3 => 0x17,
        4 => 0x17 + 2 * i32::from(variation == 0),
        5 => 0x15,
        6 => 0x1B,
        8 => 0x4E,
        _ => 0xE,
    }
}

/// The row of an unequip (`HandleMessage_UnequipItemMessage` 0x006BC050): the equip table one row on.
pub fn unequip_sound_row(item_type: i32, variation: i32) -> i32 {
    match item_type {
        2 => 0x14 + 2 * i32::from(variation != 0),
        3 => 0x18,
        4 => 0x18 + 2 * i32::from(variation == 0),
        5 => 0x16,
        6 => 0x1C,
        8 => 0x4F,
        _ => 0x11,
    }
}

/// The base item's `Type` and `SoundVariation`, which choose an equip's and an unequip's sound row. The messages ask
/// them of the item they found (0x006BE330, 0x006BC050); no item is a type and a variation of 0, the rows' fallback.
fn sound_cells(world: &World, tables: &dyn Data, item: u32) -> (i32, i32) {
    let Some(item) = world.item(item) else {
        return (0, 0);
    };
    (
        bitm_base::type_(tables, item.base_item),
        bitm_base::sound_variation(tables, item.base_item),
    )
}

/// The equip screen's `GUI.SelectedChar.EquipItem <item> <slot>` (255: the item's own slot), `EquipItemMessage`
/// (0x006BE330): the item, from wherever it is held, equipped on the creature in its active weapon set
/// (`CCCreature::Equip`) with the equip-by-player bit (0x80) set in the global item flags for the call, so the EQUIP
/// event tells the scripts the player did it. The click plays only where the equip was done. An item that is not found
/// is neither equipped nor sounded.
pub fn equip_item_gui(game: &mut Game<'_>, creature: u32, item: u32, slot: i32) -> GuiItemMove {
    if game.world.get(item).is_none() {
        return GuiItemMove::default();
    }
    let (kind, variation) = sound_cells(game.world, game.tables(), item);
    let done = inventory::with_flags(game, EQUIP_EVENT_FLAG, |game| {
        equipment::equip(game, creature, item, slot, -1)
    });
    GuiItemMove {
        done,
        sound_row: done.then(|| equip_sound_row(kind, variation)),
        flash_full: false,
    }
}

/// `GUI.SelectedChar.UnequipItem <item>` (`UnequipItemMessage`, 0x006BC050): the click plays first, whatever comes of
/// the unequip; an unequip the backpack refused flashes the inventory's full overlay (`Inventory.FlashFullOverlay`). An
/// id that is not an item's (`GetItemById` 0x005D5870: an object of type 7 alone) is neither unequipped nor sounded.
pub fn unequip_item_gui(game: &mut Game<'_>, creature: u32, item: u32) -> GuiItemMove {
    if game.world.get(item).is_none_or(|o| o.kind != ObjectType::Item) {
        return GuiItemMove::default();
    }
    let (kind, variation) = sound_cells(game.world, game.tables(), item);
    let done = equipment::unequip(game, creature, item);
    GuiItemMove {
        done,
        sound_row: Some(unequip_sound_row(kind, variation)),
        flash_full: !done,
    }
}

/// `CCItem::HandleMessage_RepairItemMessage` (0x00752CD0): the item is no longer damaged (its attribute +0x5E0, the
/// field saved as Damaged, set 0 through the attribute's vtable +0x54) and the interface plays row 0x4D, "Click". The
/// message is `GUI::RepairItemMessage`, whose `Create` 0x00607BD0 has no caller but the by-name registration
/// (0x006130EF, from `DragonAgeGUISystem` 0x00613B40): nothing in the exe's code posts it, so the shipped game never
/// sends it. The handler is ported for the by-name path alone (ledger: left).
pub fn repair_item_gui(world: &mut World, item: u32) -> GuiItemMove {
    let Some(data) = world.item_mut(item) else {
        return GuiItemMove::default();
    };
    data.damaged = false;
    GuiItemMove {
        done: true,
        sound_row: Some(REPAIR_SOUND_ROW),
        flash_full: false,
    }
}

/// The `sound_gui` row of a repair (`RepairItemMessage`'s handler, 0x00752CD0).
pub const REPAIR_SOUND_ROW: i32 = 0x4D;

/// The inventory's close (`GUIInventory::Close` 0x007315E0, 0x007317B9-0x0073189E): for each active party member whose
/// active set's main hand is empty and whose off hand holds anything but a shield (bitm_base `Type` 3, `TYPE_SHIELD`),
/// that item is unequipped (`CCCreature::Unequip` 0x006B7690) and equipped in the main hand of the active set
/// (`CCCreature::Equip(item, 0, -1)` 0x006BC7F0), so its UNEQUIP and EQUIP reach the scripts. The unequip's result is
/// not looked at (0x00731872), and the equip is the plain one (its flags 0x52, 0x006BC83B, not the wrappers' bypass
/// 0x100): a main hand that does not take the item leaves it in the backpack.
pub fn move_lone_off_hands(game: &mut Game<'_>) {
    for member in crate::game::party::membership::members(game.world) {
        let set = active_set(game.world, member);
        let (main, off) = (
            in_slot(game.world, member, SLOT_MAIN, set),
            in_slot(game.world, member, SLOT_OFFHAND, set),
        );
        // The off hand's item's own `GetBaseItemType`, the item already in hand.
        if let (None, Some(item)) = (main, off)
            && game
                .world
                .item(item)
                .is_none_or(|i| bitm_base::type_(game.tables(), i.base_item) != equipment::TYPE_SHIELD)
        {
            equipment::unequip(game, member, item);
            equipment::equip(game, member, item, SLOT_MAIN, -1);
        }
    }
}

/// `CCCreature::HandleMessage_DropItemMessage` (0x006A72E0) on the creature the screen shows: the item destroyed
/// ([`destroy_item`]), then the creature's quickbar step (`UpdateQuickbarUsable` 0x0071D4A0).
///
/// An id that is no item (`GetItemById` answering 0, 0x006A732A) is neither destroyed nor answered done. The removal
/// itself cannot refuse for an item that exists: `CanRemoveChecked` passes any non-null item (`ItemLocation::CanRemove`
/// answers `item != 0`), and `ForScript_RemoveItem` (0x00762100) answers success for one with no holder.
pub fn drop_item_gui(game: &mut Game<'_>, creature: u32, item: u32) -> GuiItemMove {
    if game.world.item(item).is_none() {
        return GuiItemMove::default();
    }
    destroy_item(game, item);
    through_functions(game, |f| crate::gui::quickbar::update_quickbar_usable(f, creature));
    GuiItemMove {
        done: true,
        ..Default::default()
    }
}
