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
mod tests {}
