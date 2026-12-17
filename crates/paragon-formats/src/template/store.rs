use crate::gff3;

use super::variables::var_table;
use super::{InventoryEntry, VarEntry, int, loc, resref, text};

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
    /// StoreGold, copper (-1 no limit). Keeps the store's.
    store_gold: int("StoreGold") -> i32;
    /// MaxBuyPrice, copper (-1 no limit). Keeps the store's.
    max_buy_price: int("MaxBuyPrice") -> i32;
});

/// What `Store::ReadFields` (0x007EBDD0) reads of a store's struct, a template's top struct and an area's StoreList
/// instance alike, as plain values: each number none where the struct lacks it (the store's own then stands), the
/// BaseItem of each WillNotBuy and WillOnlyBuy entry (none for one without), and the stock, every panel's items in
/// order, each (InventoryRes, StackSize, Infinite).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoreRead {
    pub mark_up: Option<i32>,
    pub mark_down: Option<i32>,
    pub store_gold: Option<i32>,
    pub max_buy_price: Option<i32>,
    pub will_not_buy: Vec<Option<i32>>,
    pub will_only_buy: Vec<Option<i32>>,
    pub stock: Vec<(Option<String>, Option<i32>, Option<u8>)>,
}

impl<'a> Store<'a> {
    /// The BaseItem of each WillNotBuy entry, none for an entry without one: the exe takes 0 and keeps every entry
    /// (`Store::ReadFields`).
    pub fn will_not_buy(&self) -> Vec<Option<i32>> {
        self.0.map_list("WillNotBuy", |entry| entry.i32("BaseItem")).collect()
    }

    /// The BaseItem of each WillOnlyBuy entry, as WillNotBuy's.
    pub fn will_only_buy(&self) -> Vec<Option<i32>> {
        self.0.map_list("WillOnlyBuy", |entry| entry.i32("BaseItem")).collect()
    }

    /// StoreList: its panels, in order.
    pub fn store_list(&self) -> Vec<StorePanel<'a>> {
        self.0.list_iter("StoreList").map(StorePanel).collect()
    }

    /// Every panel's items, the panels' in their order: the stock as `Store::ReadFields` loads it.
    pub fn stock(&self) -> Vec<InventoryEntry<'a>> {
        let mut stock = Vec::new();
        for panel in self.0.list_iter("StoreList") {
            stock.extend(panel.list_iter("ItemList").map(InventoryEntry::of));
        }
        stock
    }

    /// VarTable.
    pub fn var_table(&self) -> Vec<VarEntry<'a>> {
        var_table(&self.0)
    }

    /// The struct as `Store::ReadFields` (0x007EBDD0) reads it.
    pub fn read(&self) -> StoreRead {
        StoreRead {
            mark_up: self.mark_up(),
            mark_down: self.mark_down(),
            store_gold: self.store_gold(),
            max_buy_price: self.max_buy_price(),
            will_not_buy: self.will_not_buy(),
            will_only_buy: self.will_only_buy(),
            stock: self
                .stock()
                .iter()
                .map(|e| (e.inventory_res(), e.stack_size(), e.infinite()))
                .collect(),
        }
    }
}

impl<'a> StorePanel<'a> {
    /// The panel's ItemList.
    pub fn item_list(&self) -> Vec<InventoryEntry<'a>> {
        self.0.list_iter("ItemList").map(InventoryEntry::of).collect()
    }
}
