//! Load a creature or container's inventory and equipment from template lists.

use super::{make_item, remove_and_destroy, transfer::put_in_list, with_flags};
use crate::game::Game;
use crate::game::items::equipment::{EQUIP_NO, EQUIP_OK, EQUIP_UNUSABLE};
use crate::game::items::{self, NO_WRAPPER_CHECK, TemplateItem, TemplateItems, equipment, stacking};
use crate::world::World;

/// One entry of a template's item list made and added (the list loader 0x00761EC0 and its entry reader
/// `CCItem::LoadFromListEntry` 0x00753800 / `ReadEntryFields` 0x00753710, which a creature's backpack
/// and a placeable's inventory share): the item as made from its `.uti`, with the entry's StackSize, Droppable and
/// Stealable over it and, for a store's stock, its Infinite, before the add ([`read_entry_fields`]); added through
/// `Backpack::Add` (0x00762240), which merges it onto a stack that takes it (a template's three poultices are one
/// stack of three). No INVENTORY_ADDED is raised: the loads run under the flag 0x2 (DAOLib dev/ITEMS.md, "A
/// store's load"). The item made, or none where there is no such template; the item is gone where it merged.
pub(crate) fn add_listed(game: &mut Game<'_>, to: u32, entry: &TemplateItem) -> Option<u32> {
    let Some(item) = make_item(game, &entry.resref) else {
        game.note(format!("no item {}", entry.resref));
        return None;
    };
    read_entry_fields(game.world, item, entry);
    if stacking::merge_onto_stacks(game.world, game.tables(), to, item) {
        game.world.destroy(item);
    } else {
        put_in_list(game, to, item);
    }
    Some(item)
}

/// `CCItem::ReadEntryFields` (0x00753710): a list entry's fields read over the item just made from its `.uti`, each
/// with the item's own value as the default, so an entry without the field leaves the item as it is. StackSize (an
/// INT, `ReadFieldINT` 0x00A37050) set as read, neither clamped nor raised to 1 (`SetStackSize` 0x00752BA0, the item's
/// slot 0x1CC); Droppable (+0x4B0), Stealable (+0x4B1) and Infinite (+0x650, its setter the slot 0x54) BYTEs
/// (`ReadFieldBYTE` 0x00A36E90), set where not 0. The item's slot 0x64 it calls last is the empty 0x005BDCF0.
pub(crate) fn read_entry_fields(world: &mut World, item: u32, entry: &TemplateItem) {
    if let Some(i) = world.item_mut(item) {
        i.stack = entry.stack.unwrap_or(i.stack);
        i.droppable = entry.droppable.unwrap_or(i.droppable);
        i.stealable = entry.stealable.unwrap_or(i.stealable);
        i.props.infinite = entry.infinite.unwrap_or(i.props.infinite);
    }
}

/// `LoadItemsFromTemplate`: the creature's equipped items destroyed; with `replace`, its backpack too and the
/// template's ItemList loaded into it; then each Equip_ItemList entry made and equipped in its slot and set, into the
/// backpack where the slot does not take it. A creature's spawn gives it its template's items so, with `replace`
/// (bReplaceInventory). `template` is the resref, with or without ".utc"; nothing where there are no tables or no such
/// template.
pub fn load_items_from_template(game: &mut Game<'_>, creature: u32, template: &str, replace: bool) {
    if !crate::game::combat::is_creature(game.world, creature) {
        return;
    }
    let template: std::borrow::Cow<'_, str> = if template.bytes().any(|b| b.is_ascii_uppercase()) {
        std::borrow::Cow::Owned(template.to_ascii_lowercase())
    } else {
        std::borrow::Cow::Borrowed(template)
    };
    let template = template.strip_suffix(".utc").unwrap_or(&template);
    let Some(items) = game.tables().creature_items(template) else {
        game.note(format!("LoadItemsFromTemplate: no template {template}"));
        return;
    };
    let held: Vec<u32> = game.world.holdings(creature).map_or_else(Vec::new, |o| {
        o.equipped.values().chain(o.weapon_sets.values()).copied().collect()
    });
    for item in held {
        remove_and_destroy(game, item);
    }
    if replace {
        // For a member of the party the creature's backpack is the party's: the exe destroys the
        // list at creature+0xBF0, which for a pool member is the shared Inventory (DAOLib
        // dev/ITEMS.md:14 with :124 and :222; "Read for DAOParagonEngine #169 (items)").
        let backpack = game.world.backpack(creature).to_vec();
        for item in backpack {
            remove_and_destroy(game, item);
        }
    }
    super::load_equip_item_list(game, creature, &items, replace);
}

/// `CCCreature::LoadEquipItemList` (0x006BCC30), the end of a creature's template read (`CCCreature::ReadFields`
/// 0x006C06F0) and of `ForScript_LoadItemsFromTemplate` (0x006C1E30). It never runs while a save is being restored: it
/// does nothing while creature +0xC58 is set, and only `CCCreature::Load` 0x006ABDC0 sets that. Paragon's restore
/// (`savegame::apply_saved`) never calls it.
///
/// Each `Equip_ItemList` entry is made from its `.uti` with the entry's fields over it (`CCItem::LoadFromListEntry`
/// 0x00753800). An entry with no such template makes nothing (0x006BCD35). Then `CanEquipItemInSlot` (0x006AF630, at
/// 0x006BCD5B) is asked of the entry's slot (its struct type, 0x006BCD4B). It includes the creature's use test
/// (`CanUseItem` 0x006AE8B0), for the pool's members too: a creature's stats are read before its items (`ReadFields` at
/// 0x006C07A3), and the scripts call `LoadItemsFromTemplate` after the stats they set.
/// - `EQUIP_OK`: `CCCreature::Equip` (0x006BC7F0) puts the item in the slot and the entry's SetNumber (-1 where it has
///   none, 0x006BCD64), and its add runs the on-equip. Equip's answer is ignored (0x006BCD8E): an item it refuses stays
///   where nothing holds it.
/// - `EQUIP_NO` or `EQUIP_UNUSABLE`: `Backpack::AddItem` (0x00761940, at 0x006BCDAE and 0x006BCDD3) adds the item to
///   the backpack: the whole add under the global flag 8 (`add_item_to`), merged onto a stack that takes it or placed
///   where `FindLocationFor` says. Neither this function nor its callers (0x006C06F0, 0x006C1E30, 0x0065D8A0) write the
///   global flags, so for a pool member the party's `OnItemAdded` (0x006313A0) follows: INVENTORY_ADDED, the items
///   alert, the newly-acquired mark, the pack-full flag.
///
/// Then, with `replace`, the template's `ItemList` is loaded into the backpack (`Backpack::LoadItemsFromTemplate`
/// 0x00761EC0, at 0x006BCE20), after the equipped list.
pub(crate) fn load_equip_item_list(game: &mut Game<'_>, creature: u32, items: &TemplateItems, replace: bool) {
    for entry in &items.equipped {
        let Some(item) = make_item(game, &entry.resref) else {
            game.note(format!("LoadEquipItemList: no item {}", entry.resref));
            continue;
        };
        read_entry_fields(game.world, item, entry);
        match equipment::can_equip_item_in_slot(game, creature, item, entry.slot) {
            EQUIP_OK => {
                with_flags(game, NO_WRAPPER_CHECK, |game| {
                    equipment::equip(game, creature, item, entry.slot, entry.set)
                });
            }
            EQUIP_NO | EQUIP_UNUSABLE => {
                items::add_item_to(game, item, creature); // 0x006BCDAE, 0x006BCDD3; its ItemMove is destroyed unused
            }
            _ => {}
        }
    }
    if replace {
        for entry in &items.backpack {
            add_listed(game, creature, entry);
        }
    }
}
