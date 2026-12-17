use super::super::{
    ItemData, ItemTemplate, NO_AMMO, SLOT_MAIN, SLOT_RANGEDAMMO, WEAPON_SLOTS, active_set, in_slot, resolve_set,
};
use super::{equip, slot_item};
use crate::game::Game;
use crate::game::items::inventory;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::tables::{bitm_base, item_variations};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// The ammunition of a load: made ammunition is never saved, and Paragon's restore puts a saved item in its slot
/// without the equipment's add, so the add's ammunition step ([`equipment_on_item_added_ammunition`]) is run
/// here for each item the set holds, in the slots' order. Not run on a weapon set's switch: each set keeps its own.
pub(crate) fn default_ammo(game: &mut Game<'_>, creature: u32, set: i32) {
    let set = resolve_set(game.world, creature, set);
    for slot in WEAPON_SLOTS {
        if let Some(item) = in_slot(game.world, creature, slot, set) {
            equipment_on_item_added_ammunition(game, creature, item, set);
        }
    }
}

/// The end of `Equipment::OnItemAdded` (0x00797D10), run for every item added to a creature's equipment, in the
/// active set or a stowed one: the added item's bitm_base `Ammo` (0xE6203B7E, 0x00797DA1) is asked, and where it is
/// not 0 and the set's RANGEDAMMO is empty or holds another base item (`GetItemAt` 0x00761260 at 0x00797DD3, the
/// compare at 0x00797DE7), `MakeAmmunition(ammo, item, set)` (0x006A0750, CALL at 0x00797DF4) runs. The launcher is
/// the item just added, whatever the main hand holds. Nothing is taken off first: the made ammunition's own equip
/// moves whatever was there out, so ammunition the slot refuses leaves the old item in place.
///
/// Not ported: the equipment with no owning creature (0x00797D1C: Paragon's equipment is the creature's own maps); the
/// dirty byte (0x00797DFB: the exe's bookkeeping, no rule reads it).
pub(super) fn equipment_on_item_added_ammunition(game: &mut Game<'_>, creature: u32, item: u32, set: i32) {
    // The record's item is the one added (0x00797D3A), always there.
    let Some(added) = game.world.item(item) else {
        return;
    };
    let ammo = bitm_base::ammo(game.tables, added.base_item);
    if ammo != 0 && slot_item(game.world, creature, SLOT_RANGEDAMMO, set).is_none_or(|(_, a)| a.base_item != ammo) {
        make_ammunition(game, ammo, item, creature, set);
    }
}

/// `CCCreature::MakeAmmunition(ammo base item, launcher, set)` (0x006A0750): nothing under the global flag 0x200
/// (0x006A0795). Else an item of the base item, marked made (+0x5D0) and not droppable (+0x4B0 cleared, so a corpse's
/// made ammunition is no loot for `HasLootableItems` 0x006A90D0 and makes no body bag, #320). Where the base item's
/// bitm_base `DefaultResource` names a template (0x006A0832; the arrows' `gen_im_arrow`, the bolts' `gen_im_bolt`),
/// that `.uti` is loaded over it (`CCItem::LoadTemplate` 0x00755820 through slot 0x1C0, no tag given): the item's
/// fields are those of any item made from the template (the .uti's fields through `CCItem::ReadFields` 0x007572D0 and
/// `CCObject::ReadFields` 0x0069AAD0: its tag, its TemplateResRef, its properties); that load writes no +0x5D0, and its
/// Droppable read (0x0075789D) defaults to 0, which no .uti of the install sets, so the item stays made and not
/// droppable. Then its variation: where the launcher's bitm_base `Variation_Worksheet` names a table (0x006A088D), that
/// table's `DefaultAmmoVariation` at the launcher's variation row, 1 where the cell is not there (0x006A08A3): the
/// quiver its back shows. Last it is equipped in the set's RANGEDAMMO through `CCCreature::Equip` with the global flags
/// as they are (0x006A08D3, no 0x100), so the equipment's `CanEquipItemInSlot` is asked and ammunition the creature may
/// not use is not equipped. The exe ignores `Equip`'s answer (0x006A08D3 is followed by the end, 0x006A08EC): the item
/// made is left unheld, held by no one and in no area, neither destroyed nor put anywhere.
fn make_ammunition(game: &mut Game<'_>, base_item: i32, launcher: u32, creature: u32, set: i32) {
    if game.world.inventory_flags().0 & NO_AMMO != 0 {
        return;
    }
    let resource = bitm_base::default_resource(game.tables, base_item);
    // The template's load over the item (0x006A0855).
    let loaded = if resource.is_empty() {
        None
    } else {
        inventory::make_item(game, &resource)
    };
    let id = loaded.unwrap_or_else(|| {
        let id = game.world.add(ObjectType::Item, "", "", OBJECT_INVALID, Vec3::ZERO);
        let data = ItemData::of(&ItemTemplate {
            base_item,
            stack: 1,
            ability: -1,
            ..ItemTemplate::default()
        });
        if game.world.get(id).is_some() {
            game.world.insert_part(id, data);
        }
        id
    });
    // A worksheet that names no table leaves the item's variation as it was made (`FindTable` null, the jump at
    // 0x006A088D), and so does a launcher whose row has no worksheet: the read's out holds nothing the exe stored, and
    // no table is taken for it. A table without the cell gives its default (0x006A08AA). The launcher is the item its
    // callers hold (0x006A0750's second argument).
    let tables = game.tables;
    let variation = game.world.item(launcher).and_then(|launcher| {
        let sheet = bitm_base::variation_worksheet(tables, launcher.base_item)?;
        item_variations::present(tables, sheet)
            .then(|| item_variations::default_ammo_variation(tables, sheet, launcher.variation))
    });
    if let Some(i) = game.world.item_mut(id) {
        i.made = true;
        i.droppable = false;
        if let Some(v) = variation {
            i.variation = v;
        }
    }
    equip(game, creature, id, SLOT_RANGEDAMMO, set);
}

/// Whether an item is the engine's made ammunition.
pub(crate) fn is_made(world: &World, item: u32) -> bool {
    world.item(item).is_some_and(|i| i.made)
}

pub(super) fn make_ammo_for_main_hand(game: &mut Game<'_>, creature: u32, set: i32) {
    if let Some((launcher, item)) = slot_item(game.world, creature, SLOT_MAIN, set) {
        let want = bitm_base::ammo(game.tables, item.base_item);
        if want != 0 {
            make_ammunition(game, want, launcher, creature, set);
        }
    }
}

/// A weapon shot's Projectile Fire (`0x006985A0` after `0x006AFA40`, weapon path only), `CCCreature::ConsumeAmmunition`
/// (0x006A6740): only a real (not made, `+0x5D0` 0x006A6761) ammunition item in RANGEDAMMO with a `Projectile` (column
/// `0x15032bb`, nonzero, 0x006A67D6) is touched: one is taken (`ForScript_RemoveItem` count 1 as `remove_item`: a copy
/// of one split off a larger or infinite stack, else the whole item, the removed item deleted on success through its
/// deleting destructor, 0x006A680C, which `World::destroy` is here: Paragon has one destroy) and, only if RANGEDAMMO is
/// then empty (0x006A6821) and the launcher in the main hand has an `Ammo` item, ammunition is made (`MakeAmmunition`).
/// With the slot empty, holding made ammunition or an item with no `Projectile` nothing happens.
pub(crate) fn shot_fired(game: &mut Game<'_>, creature: u32) {
    let set = active_set(game.world, creature);
    // An empty RANGEDAMMO ends the call (`JZ` 0x006A678E), as do made ammunition (`JNZ` 0x006A67A1) and an item with no
    // `Projectile` (0x006A67D6): the ammunition is made again only after a removal, never on its own.
    let Some((ammo, item)) = slot_item(game.world, creature, SLOT_RANGEDAMMO, set) else {
        return;
    };
    if item.made || bitm_base::projectile(game.tables, item.base_item) == 0 {
        return;
    }
    // `ForScript_RemoveItem(ammo, 1)` (CALL 0x00762100 at 0x006A67E4) and the moved item deleted (0x006A680C): the
    // holder's `ItemLocation::Remove` (0x007619E0) splits one off a larger stack, or one off an infinite stack (+0x650)
    // leaving it whole, else takes the whole item, as `remove_item` does.
    inventory::remove_item(game, ammo, 1);
    // The launcher in the main hand and its `Ammo` column (`0xe6203b7e`), only where the
    // slot is empty after the removal (`JNZ` 0x006A6821 leaves a stack with ammunition left alone) and displacing none.
    if in_slot(game.world, creature, SLOT_RANGEDAMMO, set).is_none() {
        make_ammo_for_main_hand(game, creature, set);
    }
}

/// The made ammunition of a creature's weapon set destroyed (`CCCreature::DestroyMadeAmmo` 0x006A5CD0): out of its
/// slot, no event but UNEQUIP. Nothing under the global flag 0x200 (0x006A5D0E), the flag a weapon-set switch holds, so
/// made ammunition stays in its slot then.
pub(in crate::game::items) fn destroy_made_ammo(game: &mut Game<'_>, creature: u32, set: i32) {
    if game.world.inventory_flags().0 & NO_AMMO != 0 {
        return;
    }
    if let Some(ammo) = in_slot(game.world, creature, SLOT_RANGEDAMMO, set)
        && is_made(game.world, ammo)
    {
        // `RemoveItemFromItsLocation`, then the item's slot 0x198 with 0 (0x006A5D5E): its destroy queued.
        inventory::for_script_destroy_object(game, ammo, 0);
    }
}
