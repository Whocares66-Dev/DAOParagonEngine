//! A store loaded with its area: its template first, then the area's own fields or the save's over it.
//!
//! In order:
//! 1. the template's fields: its four numbers replace the store's defaults, its rows are appended;
//! 2. with no save, the template's stock is made and added by the ordinary add, so like entries merge and the store hears
//!    INVENTORY_ADDED of each (under its own gates); then the area's fields for the store are read over the template's
//!    by the same reader;
//! 3. with a save, silently (no inventory event): the template's fields without its stock, then the save's event script,
//!    numbers, rows (appended to the template's, so they are listed twice) and stock;
//! 4. the stock is given no limit.
//!
//! A store with no template is not made: the area deletes it. What a save keeps of a store is [`super::Store::fields`] and its stock.
//!
//! The exe's: `Store::LoadFromAreaStruct` 0x007EB7F0 ([`load`]), `Store::LoadTemplate` 0x007EB3A0 and `Store::ReadFields`
//! 0x007EBDD0 (the template, [`read_template`]), `Store::LoadFromStruct` 0x007EC0B0 (the save, [`read_save`]),
//! `ItemLocation::LoadItemsFromTemplate` 0x00761EC0 (the stock).

use super::{StoreFields, StoreStock, StoreTemplate, get, get_mut};
use crate::game::Game;
use crate::game::items::saved::{Holding, SavedItem};
use crate::game::items::{NO_EVENTS, NO_ITEM_LIMIT, TemplateItem};

/// Where a store's own state comes from once its template is read.
pub enum Source<'a> {
    /// A store new to the game: the area file's struct for it (the reader of flags 2).
    Area(&'a StoreFields),
    /// A store the save kept.
    Save(&'a SavedStore<'a>),
}

/// What a save keeps of a store (the struct `STO1`, `SaveSchema::MakeSTO1Template` 0x007EC600).
#[derive(Clone, Debug, Default)]
pub struct SavedStore<'a> {
    /// The object's event script (`CCObject::LoadFromStruct` 0x00698ED0); empty leaves the template's.
    pub event_script: &'a str,
    /// The four numbers and the two lists (0x3F16 to 0x3F1B).
    pub fields: StoreFields,
    /// The stock's MaxItems (16226), none where the record lacks it; the load gives the stock no limit after it.
    pub max_items: Option<i32>,
    /// The stock (0x3F1C).
    pub items: &'a [SavedItem],
}

/// `store` loaded from its template and `source`. False where it has no template, or is no store: the area deletes it.
pub fn load(game: &mut Game<'_>, store: u32, template: Option<&StoreTemplate>, source: Source<'_>) -> bool {
    let Some(template) = template else {
        return false;
    };
    if get(game.world, store).is_none() {
        return false;
    }
    match source {
        Source::Area(fields) => {
            read_template(game, store, template, true);
            if let Some(s) = get_mut(game.world, store) {
                s.read_fields(fields);
            }
        }
        // The save's path runs under the flag 0x2 (0x007EB862): nothing it adds is heard.
        Source::Save(saved) => crate::game::items::inventory::with_flags(game, NO_EVENTS, |game| {
            read_template(game, store, template, false);
            read_save(game, store, saved);
        }),
    }
    game.world.set_max_slots(store, NO_ITEM_LIMIT);
    true
}

/// The template's fields read over the store, and its stock made where `with_stock` (`ReadFields`' flags 9 leave it out,
/// the test at 0x007EBFFC).
fn read_template(game: &mut Game<'_>, store: u32, template: &StoreTemplate, with_stock: bool) {
    if let Some(s) = get_mut(game.world, store) {
        s.read_fields(&template.fields);
    }
    if with_stock {
        for entry in &template.items {
            stock(game, store, entry);
        }
    }
}

/// One stock entry made and added to the stock by the ordinary add (`AddItemFindingPlace` 0x00761940): it merges onto a
/// like stack, and the store hears INVENTORY_ADDED. The entry's StackSize and Infinite are read over the item's own; a store's
/// entry has no Droppable or Stealable, so a stocked item is neither (the template's own, which no `.uti` sets).
fn stock(game: &mut Game<'_>, store: u32, entry: &StoreStock) {
    let Some(item) = crate::game::items::inventory::make_item(game, &entry.resref) else {
        game.print(format!("store: no item {}", entry.resref));
        return;
    };
    let fields = TemplateItem {
        resref: entry.resref.clone(),
        stack: entry.stack,
        infinite: Some(entry.infinite),
        ..TemplateItem::default()
    };
    crate::game::items::inventory::read_entry_fields(game.world, item, &fields);
    crate::game::items::inventory::add_item(game, item, store);
}

/// The save's state read over the template's (`Store::LoadFromStruct` 0x007EC0B0): the event script, the fields, then the
/// stock with its MaxItems.
fn read_save(game: &mut Game<'_>, store: u32, saved: &SavedStore<'_>) {
    if let Some(o) = game.world.get_mut(store)
        && !saved.event_script.is_empty()
    {
        o.script = saved.event_script.to_owned();
    }
    if let Some(s) = get_mut(game.world, store) {
        s.read_fields(&saved.fields);
    }
    if let Some(slots) = saved.max_items {
        game.world.set_max_slots(store, slots);
    }
    for item in saved.items {
        crate::game::items::saved::restore_item(game, store, item, Holding::Pack);
    }
}
