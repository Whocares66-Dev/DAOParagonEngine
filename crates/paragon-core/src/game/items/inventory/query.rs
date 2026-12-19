//! Item counts and the ordered queries over a possessor's inventory and equipment.

use super::InventoryList;
use crate::game::items::list_item_location::Holdings;
use crate::game::items::{OPTION_BACKPACK, OPTION_EQUIPPED, WEAPON_SLOTS, active_set};
use crate::game::party::stored_items::StoredItem;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// An item's count where items are counted: its stack for one that stacks, else 1.
pub(crate) fn count_of(world: &World, tables: &dyn Data, item: u32) -> i32 {
    // A single item counts as one regardless of its base row.
    world
        .item(item)
        .filter(|i| i.stack != 1 && i.stackable(tables))
        .map_or(1, |i| i.stack)
}

/// What can hold items (the exe's item possessor, 0x005D5C20: a creature, a placeable, the
/// party or a store).
pub(crate) fn possessor(world: &World, o: u32) -> bool {
    world.get(o).is_some_and(|o| {
        matches!(
            o.kind,
            ObjectType::Creature | ObjectType::Placeable | ObjectType::Store | ObjectType::Party
        )
    })
}

pub(crate) fn held_iter(world: &World, o: u32, option: i32) -> impl Iterator<Item = u32> + '_ {
    let object = world.holdings(o);
    let equipped = object
        .filter(|_| option != OPTION_BACKPACK)
        .into_iter()
        .flat_map(Holdings::equipped_items);
    let pack = if option != OPTION_EQUIPPED && object.is_some() {
        world.backpack(o)
    } else {
        &[]
    };
    equipped.chain(pack.iter().copied())
}

/// The items an object holds: equipped (each weapon set's) and in its backpack, by
/// `GET_ITEMS_OPTION_*`.
pub(crate) fn held(world: &World, o: u32, option: i32) -> Vec<u32> {
    held_iter(world, o, option).collect()
}

/// A creature's pack in the order the exe's Inventory walks it: the Backpack's items, then the PlotItems'
/// (`Inventory::CreateIterator` 0x00740530 appends the two lists in that order; `Inventory::RemoveByTag` 0x00740430
/// walks them in it). An item with the plot flag is kept in PlotItems, any other in the Backpack
/// (`Inventory::FindLocationFor` 0x0073F710 tests the byte +0x2C4 first), so the plot items go last, each group in the
/// pack's own order.
pub(crate) fn backpack_then_plot(world: &World, owner: u32, include_copper: bool) -> Vec<u32> {
    let is_party = world.is_party_inventory(owner);
    let (mut rest, mut plot) = (Vec::new(), Vec::new());
    for i in held_iter(world, owner, OPTION_BACKPACK) {
        match world.item(i).map(|d| InventoryList::of(d, is_party)) {
            Some(InventoryList::Money) if !include_copper => {}
            Some(InventoryList::PlotItems) => plot.push(i),
            _ => rest.push(i),
        }
    }
    rest.extend(plot);
    rest
}

/// The items of a possessor's item location (its slot +0x18, `GetItemLocation`) in the order the location's iterator
/// (`ItemIteratorHandle` 0x007641D0, slot +0x5C) walks them, as `ItemLocation::MoveAllItems` (0x00762E90, the walk at
/// 0x00762F02..0x00762F4B) gathers them before any move. A creature's location is its Inventory (+0x7B0,
/// `CCCreature::GetItemLocation` 0x006BA800), the party's for a pool member, and the party's its Inventory too
/// (`CCParty::GetItemLocation` 0x0062EC90): `Inventory::CreateIterator` (0x00740530) yields the Backpack's items, then
/// the PlotItems', never the Money's copper. A placeable's or a store's (`Store::GetItemLocation` 0x007EB500) is its
/// one list, walked as it is. What is worn is the Equipment, another location, and is not listed.
pub(crate) fn location_items(world: &World, o: u32) -> Vec<u32> {
    if world.is_inventory(o) {
        backpack_then_plot(world, o, false)
    } else {
        held(world, o, OPTION_BACKPACK)
    }
}

/// The items with exactly this tag an object holds, for `CountItemsByTag` (0x006A2EA0 to `Backpack::CountByTag`, which
/// compares the item's tag (+0xB8) with the string by `std::operator==` at 0x00761657: case-sensitive).
///
/// A creature's are its Inventory's (+0x7B0, CALL 0x007615F0 at 0x006A2EB7) and its Equipment's (+0x7A0, at
/// 0x006A2ECC), each walked by the location's own iterator (`ItemIteratorHandle` 0x007641D0, slot +0x5C). The
/// Inventory's (`Inventory::CreateIterator` 0x00740530) is made of the Backpack and the PlotItems alone, so a copper
/// item in its Money is never counted. The Equipment's covers every weapon set (`EquipmentItemIteratorImpl`
/// 0x00797510).
///
/// The party's, a placeable's and a store's are `ItemPossessor::CountItemsByTag` (0x007630D0): the possessor's location
/// (slot +0x18) counted by `Backpack::CountByTag` (JMP 0x007615F0 at 0x007630EA), 0 for none (0x007630EF). The party's
/// location is its Inventory (+0x20C), walked by the same iterator as a creature's, so its copper is not counted
/// either; a placeable's or a store's one list is counted whole.
pub(crate) fn held_by_tag(world: &World, o: u32, tag: &str) -> Vec<u32> {
    let inventory = world.is_inventory(o);
    let is_party = world.is_party_inventory(o);
    held_iter(world, o, OPTION_BACKPACK)
        .filter(|&i| {
            !inventory
                || world
                    .item(i)
                    .is_none_or(|d| InventoryList::of(d, is_party) != InventoryList::Money)
        })
        .chain(held_iter(world, o, OPTION_EQUIPPED))
        .filter(|&i| world.get(i).is_some_and(|i| *i.tag == *tag))
        .collect()
}

pub(crate) fn is_placeable(world: &World, o: u32) -> bool {
    world.get(o).is_some_and(|o| o.kind == ObjectType::Placeable)
}

/// A placeable's items the party's map (+0x434, `PartyData::stored_items`) notes as stored for `owner`.
pub(crate) fn stored_in(world: &World, chest: u32, owner: u32) -> impl Iterator<Item = (u32, &StoredItem)> {
    let stored = &world.party_state().stored_items;
    held_iter(world, chest, OPTION_BACKPACK).filter_map(move |item| {
        let at = stored.get(&item)?;
        (at.owner == owner).then_some((item, at))
    })
}

/// Snapshot both sets before removing items from the chest erases their storage records.
pub(crate) fn stored_equipment(world: &World, chest: u32, owner: u32) -> Vec<(u32, i32, i32)> {
    let mut worn: Vec<_> = stored_in(world, chest, owner)
        .map(|(item, at)| (item, at.slot as i32, at.weapon_set as i32))
        .collect();
    // Improvement over the exe. After a switch while stripped, -1 and the old stowed set can
    // name the same hand. Keep the live loadout together and the spare weapons on the other set.
    // Older Paragon records name both sets explicitly and need no remapping.
    if worn
        .iter()
        .any(|&(_, slot, set)| set == -1 && WEAPON_SLOTS.contains(&slot))
    {
        let active = active_set(world, owner);
        for (_, _, set) in &mut worn {
            if *set == active {
                *set = 1 - active;
            }
        }
    }
    worn
}
