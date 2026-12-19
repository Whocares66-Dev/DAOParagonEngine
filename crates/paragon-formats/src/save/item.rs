//! Items (`ITL1`) and the lists they are kept in: a creature's equipment (16219), backpack (16210) and plot items
//! (16211), a placeable's or the party's items, a store's stock.
//!
//! `CCItem::LoadFromStruct` (0x00758340, CCPlaceable.cpp:5205) is the loader, after the list's (0x007626C0) has made
//! the item from its ObjectID and TemplateResRef (an entry without a resref is skipped there, not here) and
//! `CCObject::LoadFromStruct` has read the object's own fields. What it reads:
//!
//! | Label | Field | When |
//! |---|---|---|
//! | 23, 3, 16222, 4 | id, template, tag, position | the object's read; the position is (slot, weapon set, 0) in equipment |
//! | 16224 | droppable | present |
//! | 16231 | stealable | present |
//! | 1002 | stack | present (`GetRawDword`, the old size its default), set as read |
//! | 16225 | damaged | present |
//! | 1011 | ability | present; and only then the property lists 1013, 1014, 1015, 1018 |
//! | 16233, 16234 | the shown on-hit property and its power | present and not unset |
//! | 1020, 1021, 1001 | crafting recipe, base cost, cost | present |
//! | 16228, 16229 | irremovable, indestructible | present |
//! | 16230 | material | present (`SetMaterialType`, which recalculates the cost) |
//! | 16232 | infinite | present and not unset |
//! | 16237 | heraldry (item +0x46C) | present and not unset |
//! | 1019 | rune resrefs | a list of strings |
//!
//! Every field is none where the struct lacks it (or, as the table says, leaves it unset): the item then keeps its
//! template's value. The stack is kept as the file has it (Paragon's `.max(1)` was its own, FINDINGS "W2 saves"), and
//! the material is present or absent, 0 included.

use super::effect::{SavedEffect, effects};
use super::fields;
use super::labels as l;
use super::variables::{self, Var};
use crate::gff4::Struct;

/// An item (`ITL1`).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedItem {
    pub id: Option<u32>,
    pub template: Option<String>,
    pub tag: Option<String>,
    /// In equipment (slot, weapon set, 0), the slot an INVENTORY_SLOT_* id (truncated to whole numbers, 0x00797420);
    /// in a backpack x and y with no slot.
    pub position: Option<[f32; 3]>,
    pub cost: Option<i32>,
    pub base_cost: Option<i32>,
    pub stack: Option<i32>,
    /// ItemAbilityID (1011). The property lists are read only where it is present.
    pub ability: Option<i32>,
    /// Both list slots are declared under ItemAbilityID. Their offsets may still be null.
    pub has_property_lists: bool,
    /// ItemProperties, their powers, the effect each added (ItemPropertyEffectID) and the visual each put on its holder
    /// (ItemPropertyVFXID), parallel lists; empty where `ability` is none.
    pub properties: Vec<i32>,
    pub powers: Vec<i32>,
    pub property_effects: Vec<i32>,
    pub property_vfx: Vec<i32>,
    /// ItemSubitemsResRefs (1019): the runes' templates, from which the loader makes them.
    pub subitems: Vec<String>,
    pub crafting_recipe: Option<i32>,
    pub droppable: Option<bool>,
    pub damaged: Option<u8>,
    pub irremovable: Option<bool>,
    pub indestructible: Option<bool>,
    pub stealable: Option<bool>,
    pub infinite: Option<bool>,
    pub plot: Option<bool>,
    pub material: Option<i32>,
    pub vars: Vec<Var>,
    pub effects: Vec<SavedEffect>,
    /// SavegameItemCurrentVFXPropertyID (16233) and ...Power (16234): the on-hit property whose visual is shown.
    pub current_vfx: Option<i32>,
    pub current_vfx_power: Option<i32>,
    /// The item's heraldry byte (16237).
    pub heraldry: Option<i32>,
}

impl SavedItem {
    fn read(s: &Struct<'_>) -> Self {
        let ability = fields::int(s, l::ITEM_ABILITY_ID);
        let has_ability = s.has(l::ITEM_ABILITY_ID);
        let property_list = |label| {
            if has_ability {
                fields::ints(s, label)
            } else {
                Vec::new()
            }
        };
        let set_int = |label| fields::unset_aware(s, label, fields::int);
        Self {
            id: fields::dword(s, l::OBJECT_ID),
            template: fields::text(s, l::TEMPLATE_RES_REF),
            tag: fields::text(s, l::OBJECT_TAG),
            position: fields::vec3(s, l::POSITION),
            cost: fields::int(s, l::ITEM_COST),
            base_cost: fields::int(s, l::ITEM_BASE_COST),
            stack: fields::int(s, l::ITEM_STACK_SIZE),
            ability,
            has_property_lists: has_ability
                && s.field(l::ITEM_PROPERTIES).is_some_and(crate::gff4::Field::is_list)
                && s.field(l::ITEM_PROPERTY_POWERS)
                    .is_some_and(crate::gff4::Field::is_list),
            properties: property_list(l::ITEM_PROPERTIES),
            powers: property_list(l::ITEM_PROPERTY_POWERS),
            property_effects: property_list(l::ITEM_PROPERTY_EFFECT_ID),
            property_vfx: property_list(l::ITEM_PROPERTY_VFXID),
            subitems: s.strings(l::ITEM_SUBITEMS_RES_REFS),
            crafting_recipe: fields::int(s, l::ITEM_CRAFTING_RECIPE_ID),
            droppable: fields::flag(s, l::ITEM_DROPPABLE),
            damaged: fields::byte(s, l::ITEM_DAMAGED),
            irremovable: fields::flag(s, l::ITEM_IRREMOVABLE),
            indestructible: fields::flag(s, l::ITEM_INDESTRUCTIBLE),
            stealable: fields::flag(s, l::ITEM_STEALABLE),
            infinite: fields::unset_aware(s, l::ITEM_INFINITE, fields::flag),
            plot: fields::flag(s, l::OBJECT_PLOT),
            material: fields::int(s, l::ITEM_MATERIAL_TYPE),
            vars: variables::read(s),
            effects: effects(s),
            current_vfx: set_int(l::ITEM_CURRENT_VFX_PROPERTY_ID),
            current_vfx_power: set_int(l::ITEM_CURRENT_VFX_PROPERTY_POWER),
            heraldry: fields::unset_aware(s, l::LABEL_16237, fields::byte).map(i32::from),
        }
    }
}

/// The items of a list field in its order; empty where the struct has none.
pub(super) fn items(s: &Struct<'_>, label: u32) -> Vec<SavedItem> {
    s.structs(label).iter().map(SavedItem::read).collect()
}

/// The items of a list field the loader reads only where the struct's template has it: none where it has not, the
/// list (perhaps empty) where it has.
pub(super) fn items_if_present(s: &Struct<'_>, label: u32) -> Option<Vec<SavedItem>> {
    s.has(label).then(|| items(s, label))
}
