use crate::gff3;

use super::variables::var_table;
use super::{InventoryEntry, VarEntry, int, list_entries, loc, resref, text};

view!(
    /// A store template's top struct (`.utm`).
    Store
);
view!(
    /// A panel of a store's `StoreList`.
    StorePanel
);

fields!(Store<'a> {
    /// LocName. Keeps the object's name (`CCObject::ReadFields`).
    loc_name: loc("LocName") -> gff3::LocString<'a>;
    /// Tag. Keeps the object's.
    tag: text("Tag") -> String;
    /// EventScript. Taken only where present and not empty.
    event_script: resref("EventScript") -> String;
    /// MarkUp. Keeps the store's (`Store::ReadFields`).
    mark_up: int("MarkUp") -> i32;
    /// MarkDown. Keeps the store's.
    mark_down: int("MarkDown") -> i32;
});

impl<'a> Store<'a> {
    /// The BaseItem of each WillNotBuy entry, none for an entry without one: the exe takes 0 and keeps every entry
    /// (`Store::ReadFields`).
    pub fn will_not_buy(&self) -> Vec<Option<i32>> {
        list_entries(&self.0, "WillNotBuy")
            .map(|entry| entry.i32("BaseItem"))
            .collect()
    }

    /// The BaseItem of each WillOnlyBuy entry, as WillNotBuy's.
    pub fn will_only_buy(&self) -> Vec<Option<i32>> {
        list_entries(&self.0, "WillOnlyBuy")
            .map(|entry| entry.i32("BaseItem"))
            .collect()
    }

    /// StoreList: its panels, in order.
    pub fn store_list(&self) -> Vec<StorePanel<'a>> {
        self.0.list("StoreList").into_iter().map(StorePanel).collect()
    }

    /// Every panel's items, the panels' in their order: the stock as `Store::ReadFields` loads it.
    pub fn stock(&self) -> Vec<InventoryEntry<'a>> {
        let mut stock = Vec::new();
        for panel in list_entries(&self.0, "StoreList") {
            stock.extend(list_entries(&panel, "ItemList").map(InventoryEntry::of));
        }
        stock
    }

    /// VarTable.
    pub fn var_table(&self) -> Vec<VarEntry<'a>> {
        var_table(&self.0)
    }
}

impl<'a> StorePanel<'a> {
    /// The panel's ItemList.
    pub fn item_list(&self) -> Vec<InventoryEntry<'a>> {
        self.0.list("ItemList").into_iter().map(InventoryEntry::of).collect()
    }
}
