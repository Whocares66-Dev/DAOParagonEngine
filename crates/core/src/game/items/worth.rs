//! What an item is worth: the per-unit cost a store prices and `GetItemValue` answers.
//!
//! An item keeps two costs: the base cost its template gave (`ItemData::base_cost`) and the cost counted from it
//! (`ItemData::value`). Nothing reads the base cost but the count; everything else (a store's prices, the scripts, the
//! interface) reads the counted cost. The count is made again only when what it is made of changes in a way the game
//! chose to follow:
//! - an item made from its template (the template load's last step, 0x0075795C);
//! - a material set (`SetItemMaterialType` 0x00756540, at 0x007566DC);
//! - a rune attached or detached (0x00759BF3, 0x00759DCE).
//!
//! Adding or removing a property, and a stack's size, leave the cost as it was: a script that adds a property to an item
//! sells it at its old price until one of the three above happens.
//!
//! The count, in order ([`recalculate_cost`](crate::game::items::worth::recalculate_cost), `CCItem::RecalculateCost` 0x00755430):
//! 1. the base cost times the cost multiplier of the item's material (materialtypes' `Material` names a materialrules row,
//!    row 1 where it names none; its `CostMultiplier`, 1 where there is none), truncated;
//! 2. where the property and power lists are of one length, each property's itemprps `BaseCost` times its power added;
//!    then, for ammunition (bitm_base `Type` 7), a positive sum cut to a third ([`AMMUNITION_SHARE`]), at least 1;
//! 3. each rune's own counted cost added.
//!
//! A load counts the cost again where the save holds the item's material, before the saved runes are made, and keeps the
//! saved cost (`ItemData::value`) otherwise ([`super::saved::restore_item`]).

use super::equipment::TYPE_AMMO;
use crate::game::items::inventory;
use crate::tables::{bitm_base, itemprps, materialrules, materialtypes};
use crate::world::World;
use crate::world::game::Data;

/// The materialrules row a material that names none counts with (`local_18 = 1`, 0x00755443).
const DEFAULT_MATERIAL_RULE: i32 = 1;
/// The share of its counted cost an ammunition item keeps: the double at 0x00B1C4D8, read by the `FMUL`s at 0x00755609 and
/// 0x00755628. Arrows are sold by the stack, so each one is worth a third of what its properties make it.
const AMMUNITION_SHARE: f64 = 0.33;
/// The least an ammunition item with a positive count is worth (0x00755642).
const LEAST_AMMUNITION_COST: i32 = 1;

/// An item's cost counted again from its base cost, material, properties and runes; nothing where there are no tables.
pub(crate) fn recalculate_cost(world: &mut World, tables: &dyn Data, item: u32) {
    let Some(i) = inventory::item(world, item) else {
        return;
    };
    let rule = materialtypes::material(tables, i.material).unwrap_or(DEFAULT_MATERIAL_RULE);
    let multiplier = materialrules::cost_multiplier(tables, rule);
    let properties: Option<Vec<PropertyCost>> = (i.props.properties.len() == i.props.powers.len()).then(|| {
        i.props
            .properties
            .iter()
            .zip(&i.props.powers)
            .map(|(&id, &power)| PropertyCost {
                base_cost: itemprps::base_cost(tables, id),
                power,
            })
            .collect()
    });
    let ammunition = bitm_base::type_(tables, i.base_item) == TYPE_AMMO;
    let runes = i
        .runes
        .iter()
        .filter_map(|&rune| inventory::item(world, rune))
        .map(|rune| rune.value)
        .fold(0, i32::saturating_add);
    let value = cost_of(i.base_cost, multiplier, properties.as_deref(), ammunition).saturating_add(runes);
    if let Some(i) = inventory::item_mut(world, item) {
        i.value = value;
    }
}

/// One property's part of an item's cost: its itemprps `BaseCost` and the item's power of it.
#[derive(Clone, Copy)]
struct PropertyCost {
    base_cost: i32,
    power: i32,
}

/// Steps 1 and 2 of the count. `properties` is none where the lists differ in length: the exe then skips the sum and the
/// ammunition cut alike (`JNZ` at 0x00755526 to the runes' loop).
fn cost_of(base_cost: i32, multiplier: f32, properties: Option<&[PropertyCost]>, ammunition: bool) -> i32 {
    let mut value = (base_cost as f32 * multiplier) as i32;
    let Some(properties) = properties else {
        return value;
    };
    for p in properties {
        value = value.saturating_add(p.base_cost.saturating_mul(p.power));
    }
    if ammunition && value > 0 {
        // `FILD` the count, `FMUL qword`, `_ftol` (0x00755605 to 0x0075560F): the product is the double's, cut toward 0.
        value = ((f64::from(value) * AMMUNITION_SHARE) as i32).max(LEAST_AMMUNITION_COST);
    }
    value
}

#[cfg(test)]
mod tests {}
