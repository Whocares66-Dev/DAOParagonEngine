//! Item, inventory, and store records.

use super::{effects_of, inventory_items_of, script_variable_table_write_to_save};
use paragon_core::game::items::ItemData;
use paragon_core::world::World;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::place::Place;
use paragon_formats::save::{SavedItem, SavedStore};

/// An item as the save keeps it, at `position` (a slot and a weapon set in equipment).
pub(super) fn item_of(world: &World, id: u32, i: &ItemData, position: [f32; 3]) -> Option<SavedItem> {
    // Made ammunition is never saved (item +0x5D0): a load makes it again.
    if i.made {
        return None;
    }
    let o = world.get(id)?;
    let locals = &world.script_state(id)?.locals;
    let effects = world.effects(id)?;
    Some(SavedItem {
        id: Some(id),
        template: Some(o.resref.clone()),
        tag: Some(o.tag.clone()),
        position: Some(position),
        cost: Some(i.value),
        base_cost: Some(i.base_cost),
        stack: Some(i.stack),
        ability: Some(i.ability),
        properties: i.props.properties.clone(),
        powers: i.props.powers.clone(),
        property_effects: i.props.property_effects.clone(),
        // ItemSubitemsResRefs from the rune slots (the writer 0x00754020).
        subitems: paragon_core::game::items::saved::saved_subitems(world, &i.runes),
        crafting_recipe: Some(i.props.crafting_recipe),
        droppable: Some(i.droppable),
        damaged: Some(i.damaged as u8), // SaveToStruct (0x00754020) writes the low byte.
        irremovable: Some(i.irremovable),
        indestructible: Some(i.indestructible),
        stealable: Some(i.stealable),
        infinite: Some(i.props.infinite),
        plot: Some(i.plot),
        material: Some(i.material),
        vars: script_variable_table_write_to_save(locals), // CALL 0x006980E8
        // The item's effect record (+0x158): the base writer 0x00697EE0 writes SavegameEffectList (16623) from the
        // holder's slot 2 as a creature's (DAOLib dev/SAVE_WRITER.md; #318).
        effects: effects_of(effects),
        // ItemPropertyVFXID (1018), one per property, and the property shown (16233, 16234): the writer 0x00754020
        // writes them for every item.
        property_vfx: paragon_core::game::items::saved::saved_property_vfx(
            &i.property_vfx.effects,
            i.props.properties.len(),
        ),
        current_vfx: Some(i.property_vfx.current),
        current_vfx_power: Some(i.property_vfx.power),
        // The byte at +0x46C (SetItemHeraldry's low byte) as field 16237 (0x3F6D, 0x007545A4).
        heraldry: Some(i32::from(i.heraldry as u8)),
    })
}

/// A container's or backpack's items, each at Position (index, StackingGroupID, 0): the list writer (0x00761D10) writes
/// the index and the item's +0x600 over each Position (DAOLib dev/SAVES.md), the index being the writer's own (the
/// item's place in the list); only the equipment's override (0x00797490) writes a place ({0, 0, x, y}). The Position
/// and the location a list's item has are the index and the group, rounded (`ListItemLocation::PositionToLocation`
/// 0x007CA6C0, `LocationToPosition` 0x007CA730); an equipment's the slot and the weapon set
/// (`SlotItemLocation::PositionToLocation` 0x00797420).
pub(in crate::save::capture) fn items_of(world: &World, ids: &[u32]) -> Vec<SavedItem> {
    ids.iter()
        .enumerate()
        .filter_map(|(index, &id)| list_item_of(world, id, world.item(id)?, index))
        .collect()
}

fn list_item_of(world: &World, id: u32, item: &ItemData, index: usize) -> Option<SavedItem> {
    item_of(world, id, item, [index as f32, item.props.stacking_group, 0.0])
}

/// Splits `ids` into `(plot_items, plain_items)` and converts each list into saved items.
pub(in crate::save::capture) fn partition_items_of(world: &World, ids: &[u32]) -> (Vec<SavedItem>, Vec<SavedItem>) {
    let mut plot = Vec::new();
    let mut plain = Vec::new();
    let mut plot_index = 0;
    let mut plain_index = 0;
    for &id in ids {
        let item = world.item(id);
        let (items, index) = if item.is_some_and(|i| i.plot) {
            (&mut plot, &mut plot_index)
        } else {
            (&mut plain, &mut plain_index)
        };
        // Every entry occupies a position in its list, even if the writer skips it.
        if let Some(i) = item
            && let Some(saved) = list_item_of(world, id, i, *index)
        {
            items.push(saved);
        }
        *index += 1;
    }
    (plot, plain)
}

/// A store as the engine writes it (STO1, `Store::SaveToStruct` 0x007EB510) and reads it (`Store::LoadFromStruct`
/// 0x007EB7F0): its markdown (16150, +0x464), markup (16151, +0x454), gold (16152, +0x474) and most it pays (16153,
/// +0x478), its buy lists in their order (16154 +0x480, 16155 +0x490), and its stock with the repository's MaxItems
/// (16156). Its variables are not saved (the struct has none), nor its items' trade state (item +0x5C0).
pub(in crate::save::capture) fn store_of(world: &World, id: u32, o: &Object, place: &Place) -> SavedStore {
    let d = world.store(id).map_or_default(paragon_core::game::store::Store::fields);
    let rows = |list: Vec<i32>| list.into_iter().map(|row| row as u32).collect();
    SavedStore {
        id: Some(id),
        template: Some(o.resref.clone()),
        tag: Some(o.tag.clone()),
        position: Some(place.position.to_array()),
        event_script: Some(
            world
                .script_state(id)
                .filter(|s| s.script_set)
                .map_or_default(|s| s.script.clone()),
        ),
        markup: d.markup,
        markdown: d.markdown,
        gold: d.money,
        max_buy_price: d.max_buy_price,
        will_not_buy: rows(d.will_not_buy),
        will_only_buy: rows(d.will_only_buy),
        items: inventory_items_of(world, id),
        // The repository's own save (+0x444's slot 0x10 at 0x007EB6DF, `ListItemLocation::SaveItemList` 0x007CA810)
        // writes its MaxItems (16226, 0x007CA840) after the list: a store's -1 unless a script set it.
        max_items: Some(world.max_slots(id)),
    }
}
