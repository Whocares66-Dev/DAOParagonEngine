use crate::gff3;

use super::variables::var_table;
use super::{InventoryEntry, VarEntry, byte, dword, int, loc, resref, short, text};

view!(
    /// A placeable template's top struct (`.utp`).
    Placeable
);
view!(
    /// A trigger template's top struct (`.utt`).
    Trigger
);

fields!(Placeable<'a> {
    /// LocName. Keeps the object's name (`CCObject::ReadFields`).
    loc_name: loc("LocName") -> gff3::LocString<'a>;
    /// Description. No read of it was found in the placeable's readers.
    description: loc("Description") -> gff3::LocString<'a>;
    /// LocPopupText. Keeps the placeable's (`CCPlaceable::ReadFields`).
    loc_popup_text: loc("LocPopupText") -> gff3::LocString<'a>;
    /// Tag. Keeps the object's (`CCObject::ReadFields`).
    tag: text("Tag") -> String;
    /// TemplateResRef. Taken only where present.
    template_res_ref: resref("TemplateResRef") -> String;
    /// EventScript. Taken only where present and not empty.
    event_script: resref("EventScript") -> String;
    /// Conversation. Keeps the object's.
    conversation: resref("Conversation") -> String;
    /// KeyName: the tag of the key that opens it. Keeps the placeable's.
    key_name: text("KeyName") -> String;
    /// GroupId. Keeps the object's.
    group_id: dword("GroupId") -> u32;
    /// TeamId. Keeps the object's.
    team_id: int("TeamId") -> i32;
    /// Plot, tested against 0. Keeps the object's.
    plot: byte("Plot") -> u8;
    /// Rank. Keeps the placeable's.
    rank: int("Rank") -> i32;
    /// TreasureCategory. Keeps the placeable's.
    treasure_category: int("TreasureCategory") -> i32;
    /// Health. Keeps the placeable's.
    health: short("Health") -> i16;
    /// MaxHealth. Keeps the placeable's.
    max_health: short("MaxHealth") -> i16;
    /// Appearance, a row of the placeable types table, which the exe keeps as 16 bits. Keeps the placeable's.
    appearance: dword("Appearance") -> u32;
    /// AutoRemoveKey. Keeps the placeable's.
    auto_remove_key: byte("AutoRemoveKey") -> u8;
    /// KeyRequired. Keeps the placeable's.
    key_required: byte("KeyRequired") -> u8;
    /// PickLock. Keeps the placeable's.
    pick_lock: int("PickLock") -> i32;
    /// Locked. No read of it was found in `CCPlaceable::ReadFields`.
    locked: byte("Locked") -> u8;
    /// Useable, tested against 0 (the object interactive). Keeps the placeable's.
    useable: byte("Useable") -> u8;
    /// HasInventory. No read of it was found in `CCPlaceable::ReadFields`.
    has_inventory: byte("HasInventory") -> u8;
    /// IsBodyBag. Keeps the placeable's.
    is_body_bag: byte("IsBodyBag") -> u8;
    /// Type. No read of it was found in `CCPlaceable::ReadFields` (the exe takes the base type from the placeable
    /// types table's row).
    placeable_type: byte("Type") -> u8;
    /// TrapFlag: the placeable has a trap. Keeps the placeable's.
    trap_flag: byte("TrapFlag") -> u8;
});

impl<'a> Placeable<'a> {
    /// ItemList: what it holds, each entry's struct id its slot (`ItemLocation::LoadItemsFromTemplate`).
    pub fn item_list(&self) -> Vec<InventoryEntry<'a>> {
        self.0.list("ItemList").into_iter().map(InventoryEntry::of).collect()
    }

    /// VarTable.
    pub fn var_table(&self) -> Vec<VarEntry<'a>> {
        var_table(&self.0)
    }
}

fields!(Trigger<'a> {
    /// Tag. The exe takes "" (`CCTrigger::ReadFields`, after `CCObject::ReadFields` kept the object's).
    tag: text("Tag") -> String;
    /// TemplateResRef. Taken only where present.
    template_res_ref: resref("TemplateResRef") -> String;
    /// EventScript. Taken only where present and not empty.
    event_script: resref("EventScript") -> String;
    /// GroupId. Keeps the object's.
    group_id: dword("GroupId") -> u32;
});

impl<'a> Trigger<'a> {
    /// VarTable.
    pub fn var_table(&self) -> Vec<VarEntry<'a>> {
        var_table(&self.0)
    }
}
