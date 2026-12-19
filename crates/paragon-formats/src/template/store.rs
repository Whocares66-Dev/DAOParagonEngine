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
/// order, each (TemplateResRef or InventoryRes, StackSize, Infinite).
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
                .map(|e| (e.resource(), e.stack_size(), e.infinite()))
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

#[cfg(test)]
mod tests {
    use super::super::Template;
    use crate::gff3::Type;

    struct MiniGff3 {
        structs: Vec<(u32, Vec<u32>)>,
        fields: Vec<(u32, String, u32)>,
        data: Vec<u8>,
        lists: Vec<u8>,
    }

    impl MiniGff3 {
        fn new() -> Self {
            Self {
                structs: Vec::new(),
                fields: Vec::new(),
                data: Vec::new(),
                lists: Vec::new(),
            }
        }

        fn add(&mut self, id: u32) -> usize {
            self.structs.push((id, Vec::new()));
            self.structs.len() - 1
        }

        fn field(&mut self, s: usize, label: &str, kind: Type, word: u32) {
            self.fields.push((kind as u32, label.to_owned(), word));
            let index = (self.fields.len() - 1) as u32;
            self.structs[s].1.push(index);
        }

        fn byte(&mut self, s: usize, label: &str, v: u8) {
            self.field(s, label, Type::Byte, u32::from(v));
        }

        fn int(&mut self, s: usize, label: &str, v: i32) {
            self.field(s, label, Type::Int, v as u32);
        }

        fn resref(&mut self, s: usize, label: &str, v: &str) {
            let at = self.data.len() as u32;
            self.data.push(v.len() as u8);
            self.data.extend_from_slice(v.as_bytes());
            self.field(s, label, Type::ResRef, at);
        }

        fn list(&mut self, s: usize, label: &str, entries: &[usize]) {
            let at = self.lists.len() as u32;
            self.lists.extend_from_slice(&(entries.len() as u32).to_le_bytes());
            for entry in entries {
                self.lists.extend_from_slice(&(*entry as u32).to_le_bytes());
            }
            self.field(s, label, Type::List, at);
        }

        fn bytes(&self) -> Vec<u8> {
            const HEADER: usize = 56;
            let mut labels: Vec<&str> = Vec::new();
            let mut field_bytes = Vec::new();
            for (kind, label, word) in &self.fields {
                let index = labels.iter().position(|l| l == label).unwrap_or_else(|| {
                    labels.push(label);
                    labels.len() - 1
                });
                for w in [*kind, index as u32, *word] {
                    field_bytes.extend_from_slice(&w.to_le_bytes());
                }
            }
            let mut label_bytes = Vec::new();
            for label in labels {
                let mut padded = [0u8; 16];
                padded[..label.len()].copy_from_slice(label.as_bytes());
                label_bytes.extend_from_slice(&padded);
            }
            let (mut struct_bytes, mut indices) = (Vec::new(), Vec::new());
            for (id, of) in &self.structs {
                let word = if of.len() == 1 { of[0] } else { indices.len() as u32 };
                if of.len() != 1 {
                    for index in of {
                        indices.extend_from_slice(&index.to_le_bytes());
                    }
                }
                for w in [*id, word, of.len() as u32] {
                    struct_bytes.extend_from_slice(&w.to_le_bytes());
                }
            }
            let parts: [(&[u8], usize); 6] = [
                (&struct_bytes, 12),
                (&field_bytes, 12),
                (&label_bytes, 16),
                (&self.data, 1),
                (&indices, 1),
                (&self.lists, 1),
            ];
            let mut out = b"UTM V3.2".to_vec();
            let mut at = HEADER;
            for (part, entry) in &parts {
                out.extend_from_slice(&(at as u32).to_le_bytes());
                out.extend_from_slice(&((part.len() / entry) as u32).to_le_bytes());
                at += part.len();
            }
            for (part, _) in &parts {
                out.extend_from_slice(part);
            }
            out
        }
    }

    /// `Store::read` resolves each stock entry's template via `TemplateResRef` before `InventoryRes`, matching
    /// `CCItem::LoadFromListEntry` (0x00753800) called from `Store::ReadFields` (0x007EBDD0).
    #[test]
    fn store_read_prefers_template_res_ref_and_falls_back_to_inventory_res() {
        let mut g = MiniGff3::new();
        let top = g.add(u32::MAX);
        let panel = g.add(0);
        let by_template = g.add(0);
        g.resref(by_template, "TemplateResRef", "gen_it_template_only");
        g.int(by_template, "StackSize", 2);
        let both = g.add(1);
        g.resref(both, "TemplateResRef", "gen_it_primary");
        g.resref(both, "InventoryRes", "gen_it_fallback");
        let by_inventory = g.add(2);
        g.resref(by_inventory, "InventoryRes", "gen_it_inventory_only");
        g.byte(by_inventory, "Infinite", 1);
        g.list(panel, "ItemList", &[by_template, both, by_inventory]);
        g.list(top, "StoreList", &[panel]);

        let bytes = g.bytes();
        let read = Template::parse(&bytes).unwrap().store().read();
        assert_eq!(
            read.stock,
            vec![
                (Some("gen_it_template_only".to_owned()), Some(2), None),
                (Some("gen_it_primary".to_owned()), None, None),
                (Some("gen_it_inventory_only".to_owned()), None, Some(1)),
            ]
        );
    }
}
