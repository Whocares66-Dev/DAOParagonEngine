//! An item's runes (#222, the item upgrade screen): its rune slots (the exe's +0x4BC, a vector of object ids, -1 an
//! empty slot) and the rune put in or taken out.
//!
//! Read in the GOG exe (2026-10-23, for DAOParagonEngine #222):
//! - **The slot count, 0x00753D90** (this = the item): 0 unless the item's local int keyed {0, 13} in its variables (+0x2E0,
//!   `ForScript_GetLocalInt` 0x00702E90) is not 0; then bitm_base's `RuneCount` (hash 0x017132EC) of its base item (+0x464)
//!   plus materialrules' (table 159) `RuneCount` at the row its MaterialType (+0x4FC) names in materialtypes' `Material`
//!   (0x00753C90, hash 0x56BCE3D9), below 1 none and above 4 five. The variable is the engine's well-known id 13,
//!   `ITEM_RUNE_ENABLED` (registered at 0x004E85D8 to 0x004E8700; DAOLib dev/COMBAT.md), the key {0, 13} the function builds.
//! - **The sizing, SetItemMaterialType 0x00756540**: after the material, the vector is resized to that count (new slots
//!   -1); the runes past a smaller count are destroyed first (their slot 0, `(1)`). The template load sets the material so
//!   (0x007572D0 -> 0x00756540 at 0x00757558); the save's load too (`MaterialType` 16230, CCItem slot 35 0x00758340),
//!   before its `ItemSubitemsResRefs` (1019) grow the vector to the list's length (-1) and make each named rune
//!   (0x00757EB0), keeping its id in its slot.
//! - **Attach, `CCItem::HandleMessage_AttachRuneToItemMessage` 0x00759B00** (the message's +4 the rune's id, +8 the slot):
//!   only into an existing empty slot; the rune is taken out of where it is (`ForScript_RemoveItem(rune, -1)`), and only if
//!   that worked: the wearer's (the item's +0x4A8 as a creature) effects of the item come off (0x00757B90), the slot takes
//!   the rune's id, the item's properties go on again (0x00759A40, the runes' with them) and its value is counted again
//!   (0x00755430).
//! - **Detach, `HandleMessage_DetachRuneFromItemMessage` 0x00759C60** (+4 the slot): only a filled slot whose rune exists,
//!   with a party: the rune goes into the party's inventory (party +0x20C, 0x00762B90, with the global flags |= 0x14 for
//!   the add), and only if that worked: the effects off, the slot -1, the properties on again, the value again.
//! - The interface sends them as `<item token>.AttachRuneToItem <rune> <slot>` and `.DetachRuneFromItem <slot>`
//!   (itemupgrade.gfx, `ItemUpgrade.AttachRune`/`DetachRune`): the item's own messages (DAOLib dev/messages.csv).
//!
//! The detach's add reaches the party Inventory's `Inventory::Add` (DAOLib dev/ITEMS.md; 0x00759C60 re-read): with a party,
//! the flags are saved, |= 0x14 (0x4 no "Items received" alert, 0x10 no limit) and `ItemLocation::AddItemTo(rune, party+0x20C)`
//! runs, the flags restored; only on success the effects come off, the slot is -1, the properties go on again and the cost is
//! counted again. It raises INVENTORY_ADDED (to the party and the controlled creature; only 0x2 stops them), not the alert.
//!
//! The worn test is the item's wearer field, not a slot lookup: both handlers (0x00759B00, 0x00759C60) take
//! `GetCreatureById(item+0x4A8)` and skip the effects steps when it is none. `OnItemEquipped` (0x006C16E0) sets it for each
//! item the equipment add puts in the active set alone and `OnItemUnequipped` (0x006C19F0) clears it; `CCItem::ApplyProperties`
//! (0x00759A40) has no worn test of its own: it walks the item's properties (+0x680), then the runes (+0x4BC) with the same
//! wearer, and `RemoveCreatedEffects` (0x00757B90) matches creator == the item with duration type 4, each rune after.
//! An item in a backpack or in the other weapon set has no wearer, so a rune put in it changes no effects.

use super::{BITM_BASE, MATERIAL_RULES, MATERIAL_TYPES, NO_ALERT, NO_CAN_ADD};
use crate::game::Game;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;

/// The item variable the slot count asks first (the well-known id 13, above).
pub const RUNE_ENABLED: &str = "ITEM_RUNE_ENABLED";

/// How many rune slots an item has now (0x00753D90).
pub(crate) fn rune_slot_count(world: &World, tables: &dyn Data, item: u32) -> usize {
    let Some(o) = world.get(item) else { return 0 };
    let Some(i) = o.item.as_ref() else { return 0 };
    if o.locals.ints.get(RUNE_ENABLED).copied().unwrap_or(0) == 0 {
        return 0;
    }
    let data = tables;
    let base = data.m2da_int(BITM_BASE, "RuneCount", i.base_item, "").unwrap_or(0);
    let material = data.m2da_int(MATERIAL_TYPES, "Material", i.material, "").unwrap_or(0);
    let rules = data.m2da_int(MATERIAL_RULES, "RuneCount", material, "").unwrap_or(0);
    usize::try_from((base + rules).clamp(0, 5)).unwrap_or(0)
}

/// The rune slots sized to the count, as the material's setter does (0x00756540): the runes past it destroyed.
pub(crate) fn fit_runes(game: &mut Game<'_>, item: u32) {
    let n = rune_slot_count(game.world, game.tables(), item);
    let Some(i) = crate::game::items::inventory::item_mut(game.world, item) else {
        return;
    };
    if i.runes.len() == n {
        return;
    }
    let gone: Vec<u32> = i
        .runes
        .iter()
        .skip(n)
        .copied()
        .filter(|r| *r != OBJECT_INVALID)
        .collect();
    i.runes.resize(n, OBJECT_INVALID);
    for r in gone {
        game.world.destroy(r);
    }
}

/// A save's runes (`ItemSubitemsResRefs`, 0x00758340): the slots grown to the list's length, each named rune made
/// from its template into its slot.
pub(crate) fn restore_runes(game: &mut Game<'_>, item: u32, resrefs: &[String]) {
    if let Some(i) = crate::game::items::inventory::item_mut(game.world, item)
        && i.runes.len() < resrefs.len()
    {
        i.runes.resize(resrefs.len(), OBJECT_INVALID);
    }
    for (slot, resref) in resrefs.iter().enumerate() {
        if resref.is_empty() {
            continue;
        }
        if let Some(rune) = crate::game::items::inventory::make_item(game, resref)
            && let Some(i) = crate::game::items::inventory::item_mut(game.world, item)
        {
            i.runes[slot] = rune;
        }
    }
}

/// A rune's change on an item: the wearer's effects of it off, the slot set, the properties on again.
fn set_rune(game: &mut Game<'_>, item: u32, slot: usize, rune: u32) {
    let wearer = crate::game::items::item_props::wearer(game.world, item);
    if let Some(w) = wearer {
        crate::game::items::item_props::unapply_item_properties(game, w, item);
    }
    if let Some(i) = crate::game::items::inventory::item_mut(game.world, item) {
        i.runes[slot] = rune;
    }
    if let Some(w) = wearer {
        crate::game::items::item_props::apply_item_properties(game, w, item);
    }
    // The value counted again, the runes' with it (0x00755430 at 0x00759BF3 and 0x00759DCE).
    crate::game::items::worth::recalculate_cost(game.world, game.tables(), item);
}

/// `<item>.AttachRuneToItem <rune> <slot>` (0x00759B00): the rune out of the backpack into an empty slot. Whether it was.
pub fn attach_rune(game: &mut Game<'_>, item: u32, rune: u32, slot: usize) -> bool {
    let empty = crate::game::items::inventory::item(game.world, item)
        .and_then(|i| i.runes.get(slot))
        .is_some_and(|r| *r == OBJECT_INVALID);
    // The exe has no `rune != item` test (0x00759B00..0x00759BC0): a rune that is the item itself goes through the same
    // removal. The slot is empty (0x00759B72 `CMP [..], -1`) and the rune an item (`GetItemById` non-null, else
    // `ForScript_RemoveItem` 0x00762100 leaves its result byte 0).
    if !empty || crate::game::items::inventory::item(game.world, rune).is_none() {
        return false;
    }
    // ForScript_RemoveItem(rune, -1): out of its holder, the holder told. The attach goes on only where its result byte is 1
    // (0x00759BC0): a rune with no location (+0x4E8 null, 0x00762100 sets the byte) or whose holder lets it go
    // (`CanRemoveChecked` 0x007611E0: flag 0x100, else slot 14, which lets everything through that is read).
    crate::game::items::inventory::take_item(game, rune);
    set_rune(game, item, slot, rune);
    true
}

/// `<item>.DetachRuneFromItem <slot>` (0x00759C60): a slot's rune back into the party's inventory. Whether it was.
pub fn detach_rune(game: &mut Game<'_>, item: u32, slot: usize) -> bool {
    let Some(rune) = crate::game::items::inventory::item(game.world, item)
        .and_then(|i| i.runes.get(slot))
        .copied()
    else {
        return false;
    };
    let party = game.world.party();
    // The slot's id must resolve to an item (`GetItemById` 0x00759D17, null for any other object, 0x00759D1E `JZ`).
    if rune == OBJECT_INVALID
        || crate::game::items::inventory::item(game.world, rune).is_none()
        || game.world.get(party).is_none()
    {
        return false;
    }
    // The add (0x00762B90: the flags |= 8 around 0x00762010 into the party's Inventory, party +0x20C) under the flags
    // |= 0x14 (0x00759D3E): 0x10 skips CanAdd, and 0x4 is the "Items received" alert's skip in the party's
    // OnItemAdded (0x006313A0, 0x0063141A); its INVENTORY_ADDED to the party and the controlled creature are tested
    // on 0x2 alone (0x006313AA: ItemPossessor::OnItemAdded 0x00763390 -> 0x00763100, which returns at 0x00763123; 0x00631415), so they are raised, queued
    // (no 0x400). That 0x00762010 reaches `Inventory::Add` and the Backpack's OnItemAdded is [I] (not followed).
    // The slot is cleared, the effects and the cost made again, only where the add's result byte is 1 (0x00759D9A).
    if !crate::game::items::inventory::with_flags(game, NO_CAN_ADD | NO_ALERT, |game| {
        crate::game::items::inventory::add_item(game, rune, party)
    }) {
        return false;
    }
    set_rune(game, item, slot, OBJECT_INVALID);
    true
}
