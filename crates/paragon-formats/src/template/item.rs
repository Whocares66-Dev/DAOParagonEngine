use crate::gff3;

use super::variables::var_table;
use super::{VarEntry, byte, int, loc, resref, text};

view!(
    /// An item template's top struct (`.uti`).
    Item
);
view!(
    /// An entry of a list of items: a creature's `Equip_ItemList` or `ItemList`, a placeable's `ItemList`, a store
    /// panel's `ItemList` (`CCItem::LoadFromListEntry` 0x00753800, `ReadEntryFields` 0x00753710).
    InventoryEntry
);
view!(
    /// An entry of an item's `PropertiesList`.
    PropertyEntry
);

impl InventoryEntry<'_> {
    /// A newly created creature wears set zero and items with no set. Its other
    /// weapons stay in storage until a switch. Live and saved gear use their own active set.
    pub fn in_starting_set(&self) -> bool {
        self.set_number().unwrap_or(-1) <= 0
    }

    /// The struct's id: an equipped item's INVENTORY_SLOT_*.
    pub fn id(&self) -> u32 {
        self.0.id()
    }

    /// The item's template as `LoadFromListEntry` (0x00753800) takes it: TemplateResRef where the entry has one,
    /// else InventoryRes (a store's stock names it so); none where it has neither, and the item is then made of no
    /// template.
    pub fn resource(&self) -> Option<String> {
        self.template_res_ref().or_else(|| self.inventory_res())
    }
}

fields!(InventoryEntry<'a> {
    /// TemplateResRef: the item's template.
    template_res_ref: resref("TemplateResRef") -> String;
    /// InventoryRes: the item's template in a store's stock.
    inventory_res: resref("InventoryRes") -> String;
    /// StackSize. Keeps the item template's (`ReadEntryFields`).
    stack_size: int("StackSize") -> i32;
    /// Droppable, tested against 0. Keeps the item template's.
    droppable: byte("Droppable") -> u8;
    /// Stealable, tested against 0. Keeps the item template's.
    stealable: byte("Stealable") -> u8;
    /// Infinite: a store's stock that never runs out, tested against 0. Keeps the item template's.
    infinite: byte("Infinite") -> u8;
    /// SetNumber: the weapon set an equipped item is in. The exe takes -1 (`LoadEquipItemList` 0x006BCC30).
    set_number: int("SetNumber") -> i32;
});

fields!(Item<'a> {
    /// LocalizedName. Keeps the item's name, `"<CCItem>"` until then (`CCItem::ReadFields`).
    localized_name: loc("LocalizedName") -> gff3::LocString<'a>;
    /// Description. Keeps the item's.
    description: loc("Description") -> gff3::LocString<'a>;
    /// Tag. Keeps the object's (`CCObject::ReadFields`).
    tag: text("Tag") -> String;
    /// TemplateResRef. Taken only where present (`CCObject::ReadFields`).
    template_res_ref: resref("TemplateResRef") -> String;
    /// EventScript, the nonempty ResRef taken by `CCObject::ReadFields` (0x0069AAD0).
    event_script: resref("EventScript") -> String;
    /// StackSize. A new item starts with one.
    stack_size: int("StackSize") -> i32;
    /// Droppable, tested against 0.
    droppable: byte("Droppable") -> u8;
    /// Stealable, tested against 0.
    stealable: byte("Stealable") -> u8;
    /// Icon, its extension cut at the last '.'. The exe takes "" and keeps the item's icon for an empty one
    /// (`CCItem::ReadFields`).
    icon: text("Icon") -> String;
    /// BaseItem, a row of the base items table. Keeps the item's; an item whose row the table lacks is not made
    /// (`CCItem::ReadFields` returns 0).
    base_item: int("BaseItem") -> i32;
    /// Plot, tested against 0. Keeps the object's (`CCObject::ReadFields`).
    plot: byte("Plot") -> u8;
    /// Cost: the item's base cost. Keeps the item's cost.
    cost: int("Cost") -> i32;
    /// Material. Keeps the item's.
    material: int("Material") -> i32;
    /// MaterialProgress. Keeps the item's.
    material_progress: int("MaterialProgress") -> i32;
    /// ModelVariation. Keeps the item's.
    model_variation: byte("ModelVariation") -> u8;
    /// Heraldry. Keeps the item's.
    heraldry: byte("Heraldry") -> u8;
    /// TintOverride. Keeps the item's.
    tint_override: int("TintOverride") -> i32;
    /// AbilityID. Keeps the item's; one below 0 is taken as 200000, no ability.
    ability_id: int("AbilityID") -> i32;
    /// CraftingRecipeID. Keeps the item's.
    crafting_recipe_id: int("CraftingRecipeID") -> i32;
    /// OnHitEffectID. The exe takes 200000, none; with an OnHitPower above 0 it adds a property of its own.
    on_hit_effect_id: int("OnHitEffectID") -> i32;
    /// OnHitPower. The exe takes 0.
    on_hit_power: int("OnHitPower") -> i32;
    /// InvSubgroup. Keeps the item's.
    inv_subgroup: int("InvSubgroup") -> i32;
    /// Damaged, tested against 0. The exe takes 0.
    damaged: byte("Damaged") -> u8;
    /// Unique. The exe takes 0.
    unique: byte("Unique") -> u8;
    /// BodyTintMask. Keeps the item's (0, no override).
    body_tint_mask: int("BodyTintMask") -> i32;
    /// BodyTint. Keeps the item's.
    body_tint: int("BodyTint") -> i32;
});

impl<'a> Item<'a> {
    /// The on-hit pair is read only for a PropertiesList, even an empty one.
    pub fn has_properties_list(&self) -> bool {
        self.0
            .field("PropertiesList")
            .is_some_and(|f| f.kind == gff3::Type::List as u32)
    }

    /// PropertiesList, in the file's order.
    pub fn properties_list(&self) -> Vec<PropertyEntry<'a>> {
        self.0.list("PropertiesList").into_iter().map(PropertyEntry).collect()
    }

    /// VarTable.
    pub fn var_table(&self) -> Vec<VarEntry<'a>> {
        var_table(&self.0)
    }
}

fields!(PropertyEntry<'a> {
    /// PropertyID. The exe takes -1, and adds no property where this or the power is -1 (`CCItem::ReadFields`).
    property_id: int("PropertyID") -> i32;
    /// PropertyPower. The exe takes -1.
    property_power: int("PropertyPower") -> i32;
});
