//! The model an item's visual effects are made over (`CCItem::GetModelObject` 0x00753E70): a wielded weapon's own model,
//! or its wearer's; none for an item no one wears. A crust row on the item is made over that model, so the wearer's end
//! ends the item's crust effects too (`crate::rendering::visual_effect::ending`).

/// The wearer's model as `CCItem::GetModelObject` (0x00753E70) reads it: the wearer's slot +0x60 (CALL at 0x00753F56)
/// and, for a model it gives, whether that model wields (its +0x10 bit 2, the test at 0x00753F6D: an `AnimBaseWield`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WearerModel {
    /// The slot gives no model (the test at 0x00753F58).
    None,
    /// A model that wields weapons.
    Wields,
    /// A model that wields none.
    Other,
}

/// What `CCItem::GetModelObject` (0x00753E70) answers for an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemModelObject {
    /// No model: the item has no wearer (+0x4A8 of -1, `XOR EAX,EAX` at 0x00753E82) or its wearer has no model
    /// (0x00753F5C).
    None,
    /// The wearer's weapon model of this appearance slot (`AnimBaseWield::GetWeapon` 0x00A66B40, CALL at 0x00753F76),
    /// none where the slot holds no weapon model (0x00A66B57).
    Weapon(u8),
    /// The wearer's own model (`CCObject::GetModelObject` 0x006958D0, the jump at 0x00753F8C).
    Wearer,
}

/// The wield slots `CCItem::GetModelObject` (0x00753E70) finds the item in, in the order it tries them, each with the
/// appearance slot of its weapon model: the main hand (`ItemIn(0)` at 0x00753EAC) the main hand's 3 (0x00753EFF), the off
/// hand (`ItemIn(1)` at 0x00753EBF) and the ranged ammunition (`ItemIn(2)` at 0x00753ED2) the off hand's 4 (0x00753F45).
const WIELD_SLOTS: [(i32, u8); 3] = [
    (super::SLOT_MAIN, 3),
    (super::SLOT_OFFHAND, 4),
    (super::SLOT_RANGEDAMMO, 4),
];

/// `CCItem::GetModelObject` (0x00753E70): the model an item's effects are made over, given its wearer's equipped items by
/// inventory slot (none for an item no one wears) and the wearer's model. An item in a wield slot of a wielding model is
/// its weapon model of that slot's appearance slot; any other item worn, or a wield slot's item on a model that wields
/// none, is the wearer's own model.
pub fn get_model_object(
    item: u32,
    wearer: Option<&std::collections::BTreeMap<i32, u32>>,
    model: WearerModel,
) -> ItemModelObject {
    let Some(equipped) = wearer else {
        return ItemModelObject::None;
    };
    let wield_slot = WIELD_SLOTS
        .iter()
        .find(|(inventory, _)| equipped.get(inventory) == Some(&item))
        .map(|&(_, slot)| slot);
    match (model, wield_slot) {
        (WearerModel::None, _) => ItemModelObject::None,
        (WearerModel::Wields, Some(slot)) => ItemModelObject::Weapon(slot),
        _ => ItemModelObject::Wearer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::items::{SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO};
    use std::collections::BTreeMap;

    /// Fixture: the item asked about, and two other items.
    const ITEM: u32 = 0x20;
    const OTHER: u32 = 0x30;
    const SECOND: u32 = 0x10;
    /// Fixture: a chest slot (inventory slot 4), no wield slot.
    const CHEST: i32 = 4;

    fn worn(slots: &[(i32, u32)]) -> BTreeMap<i32, u32> {
        slots.iter().copied().collect()
    }

    /// `GetModelObject` (0x00753E70), case by case: the model an item is answered with, from where it is worn and the
    /// wearer's model. No wearer (0x00753E79-0x00753E82) or no model (0x00753F58-0x00753F63) gives none; the main hand is
    /// slot 3 (0x00753EFF), the off hand and the ammunition slot 4 (0x00753F45); the slots are tried in order by id
    /// (0x00753ED7-0x00753F43); an item worn elsewhere (0x00753F8C), or a wield slot's on a model that wields nothing
    /// (0x00753F6D), is the wearer's own model.
    #[test]
    fn an_items_effects_are_made_over_its_weapon_model_or_its_wearers() {
        let main = worn(&[(SLOT_MAIN, ITEM)]);
        let off = worn(&[(SLOT_MAIN, OTHER), (SLOT_OFFHAND, ITEM)]);
        let ammo = worn(&[(SLOT_MAIN, OTHER), (SLOT_RANGEDAMMO, ITEM)]);
        let ammo_beside_off = worn(&[(SLOT_MAIN, OTHER), (SLOT_OFFHAND, SECOND), (SLOT_RANGEDAMMO, ITEM)]);
        let chest = worn(&[(CHEST, ITEM)]);
        let none = BTreeMap::new();
        type Case<'a> = (&'a str, Option<&'a BTreeMap<i32, u32>>, WearerModel, ItemModelObject);
        let cases: &[Case] = &[
            (
                "no wearer, a wielding model",
                None,
                WearerModel::Wields,
                ItemModelObject::None,
            ),
            (
                "no wearer, another model",
                None,
                WearerModel::Other,
                ItemModelObject::None,
            ),
            (
                "a wearer with no model",
                Some(&main),
                WearerModel::None,
                ItemModelObject::None,
            ),
            (
                "worn elsewhere, no model",
                Some(&chest),
                WearerModel::None,
                ItemModelObject::None,
            ),
            (
                "the main hand",
                Some(&main),
                WearerModel::Wields,
                ItemModelObject::Weapon(3),
            ),
            (
                "the off hand",
                Some(&off),
                WearerModel::Wields,
                ItemModelObject::Weapon(4),
            ),
            (
                "the ammunition",
                Some(&ammo),
                WearerModel::Wields,
                ItemModelObject::Weapon(4),
            ),
            (
                "the ammunition beside an off hand",
                Some(&ammo_beside_off),
                WearerModel::Wields,
                ItemModelObject::Weapon(4),
            ),
            (
                "worn elsewhere",
                Some(&chest),
                WearerModel::Wields,
                ItemModelObject::Wearer,
            ),
            (
                "worn elsewhere, no wielding",
                Some(&chest),
                WearerModel::Other,
                ItemModelObject::Wearer,
            ),
            (
                "not worn at all",
                Some(&none),
                WearerModel::Wields,
                ItemModelObject::Wearer,
            ),
            (
                "the main hand, no wielding",
                Some(&main),
                WearerModel::Other,
                ItemModelObject::Wearer,
            ),
            (
                "the off hand, no wielding",
                Some(&off),
                WearerModel::Other,
                ItemModelObject::Wearer,
            ),
        ];
        for &(case, wearer, model, answer) in cases {
            assert_eq!(get_model_object(ITEM, wearer, model), answer, "{case}");
        }
    }

    /// 0x00753EFF and 0x00753F45 beside `CAppearance::SlotOfInventorySlot` (0x007480D0): the slot `GetWeapon` is asked
    /// for (0x00753F76) is the appearance slot the wield slot's weapon model was equipped into.
    #[test]
    fn the_weapon_model_is_the_appearance_slot_the_wield_slot_is_drawn_in() {
        for slot in [SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO] {
            let equipped = worn(&[(slot, ITEM)]);
            assert_eq!(
                get_model_object(ITEM, Some(&equipped), WearerModel::Wields),
                ItemModelObject::Weapon(crate::animation::character::slot_of_inventory_slot(slot)),
                "slot {slot}"
            );
        }
    }
}
