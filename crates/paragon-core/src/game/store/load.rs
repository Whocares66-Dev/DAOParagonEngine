//! A store loaded with its area: its template first, then the area's own fields or the save's over it.
//!
//! In order:
//! 1. the template's fields: its four numbers replace the store's defaults, its rows are appended;
//! 2. with no save, the template's stock is made and added by the ordinary add, so like entries merge and the store
//!    hears INVENTORY_ADDED of each (under its own gates); then the area's struct for the store is read over the
//!    template's by the same reader, its stock added the same way;
//! 3. with a save, silently (no inventory event): the template's fields without its stock, then the save's event
//!    script, numbers, distinct purchase restrictions and stock;
//! 4. the stock is given no limit.
//!
//! A store with no template is not made: the area deletes it. What a save keeps of a store is [`super::Store::fields`]
//! and its stock.
//!
//! The exe's: `Store::LoadFromAreaStruct` 0x007EB7F0 ([`load`]), `Store::LoadTemplate` 0x007EB3A0 and
//! `Store::ReadFields` 0x007EBDD0 (the template, [`read_template`]), `Store::LoadFromStruct` 0x007EC0B0 (the save,
//! [`read_save`]), `ItemLocation::LoadItemsFromTemplate` 0x00761EC0 (the stock).

use super::{StoreFields, StoreStock, StoreTemplate};
use crate::game::Game;
use crate::game::items::inventory;
use crate::game::items::saved;
use crate::game::items::saved::{Holding, SavedItem};
use crate::game::items::{NO_EVENTS, NO_ITEM_LIMIT, TemplateItem};

/// Where a store's own state comes from once its template is read.
pub enum Source<'a> {
    /// A store new to the game: the area file's struct for it, read as the template is (`Store::ReadFields` 0x007EBDD0
    /// with flags 2, slot +0x5C at 0x007EB94E): its numbers over the template's, its rows appended, and its stock added
    /// (`(flags & 9) != 9` at 0x007EBFFC).
    Area(&'a StoreTemplate),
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
    if game.world.store(store).is_none() {
        return false;
    }
    match source {
        Source::Area(instance) => {
            read_template(game, store, template, true);
            read_template(game, store, instance, true);
        }
        // The save's path runs under the flag 0x2 (0x007EB862): nothing it adds is heard.
        Source::Save(saved) => inventory::with_flags(game, NO_EVENTS, |game| {
            read_template(game, store, template, false);
            read_save(game, store, saved);
        }),
    }
    game.world.set_max_slots(store, NO_ITEM_LIMIT);
    true
}

/// The template's fields read over the store, and its stock made where `with_stock` (`ReadFields`' flags 9 leave it
/// out, the test at 0x007EBFFC).
fn read_template(game: &mut Game<'_>, store: u32, template: &StoreTemplate, with_stock: bool) {
    if let Some(s) = game.world.store_mut(store) {
        s.read_fields(&template.fields);
    }
    if with_stock {
        for entry in &template.items {
            stock(game, store, entry);
        }
    }
}

/// One stock entry made and added to the stock by the ordinary add (`AddItemFindingPlace` 0x00761940): it merges onto a
/// like stack, and the store hears INVENTORY_ADDED. The entry's StackSize and Infinite are read over the item's own; a
/// store's entry has no Droppable or Stealable, so a stocked item is neither (the template's own, which no `.uti`
/// sets).
fn stock(game: &mut Game<'_>, store: u32, entry: &StoreStock) {
    let Some(item) = inventory::make_item(game, &entry.resref) else {
        game.note(format!("store: no item {}", entry.resref));
        return;
    };
    let fields = TemplateItem {
        resref: entry.resref.clone(),
        stack: entry.stack,
        infinite: Some(entry.infinite),
        ..TemplateItem::default()
    };
    inventory::read_entry_fields(game.world, item, &fields);
    inventory::add_item(game, item, store);
}

/// The save's state read over the template's (`Store::LoadFromStruct` 0x007EC0B0): the event script, the fields, then
/// the stock with its MaxItems.
fn read_save(game: &mut Game<'_>, store: u32, saved: &SavedStore<'_>) {
    // Store::LoadFromStruct calls CCObject::LoadFromStruct first (0x007EC0C8).
    if let Some(o) = game.world.script_state_mut(store) {
        o.restore_event_script(saved.event_script);
    }
    if let Some(s) = game.world.store_mut(store) {
        s.read_fields(&saved.fields);
        // Improvement over the exe (0x007EC0B0). The save already includes the template rows.
        // Keep the first occurrence of each restriction so revisiting a store cannot grow its
        // next save. WillBuy tests membership, with the two lists taking different precedence.
        for rows in [&mut s.will_not_buy, &mut s.will_only_buy] {
            let mut seen = std::collections::HashSet::new();
            rows.retain(|&row| seen.insert(row));
        }
    }
    if let Some(slots) = saved.max_items {
        game.world.set_max_slots(store, slots);
    }
    for item in saved.items {
        saved::restore_item(game, store, item, Holding::Pack);
    }
}
