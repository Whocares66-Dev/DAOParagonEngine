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
//! The count, in order ([`Functions::recalculate_cost`], `CCItem::RecalculateCost` 0x00755430):
//! 1. the base cost times the cost multiplier of the item's material (materialtypes' `Material` names a materialrules row,
//!    row 1 where it names none; its `CostMultiplier`, 1 where there is none), truncated;
//! 2. where the property and power lists are of one length, each property's itemprps `BaseCost` times its power added;
//!    then, for ammunition (bitm_base `Type` 7), a positive sum cut to a third ([`AMMUNITION_SHARE`]), at least 1;
//! 3. each rune's own counted cost added.
//!
//! A load keeps the saved cost (`ItemData::value`) as the save gives it ([`super::saved::restore_item`]).

use super::equipment::TYPE_AMMO;
use super::{BITM_BASE, ITEM_PROPERTIES, MATERIAL_RULES, MATERIAL_TYPES};
use crate::scripting::commands::Functions;

/// The materialrules row a material that names none counts with (`local_18 = 1`, 0x00755443).
const DEFAULT_MATERIAL_RULE: i32 = 1;
/// The cost multiplier where materialrules gives none (`local_14 = 1.0`, 0x00755433).
const DEFAULT_COST_MULTIPLIER: f32 = 1.0;
/// The share of its counted cost an ammunition item keeps: the double at 0x00B1C4D8, read by the `FMUL`s at 0x00755609 and
/// 0x00755628. Arrows are sold by the stack, so each one is worth a third of what its properties make it.
const AMMUNITION_SHARE: f32 = 0.33;
/// The least an ammunition item with a positive count is worth (0x00755642).
const LEAST_AMMUNITION_COST: i32 = 1;

impl Functions<'_> {
    /// An item's cost counted again from its base cost, material, properties and runes; nothing where there are no tables.
    pub(crate) fn recalculate_cost(&mut self, item: u32) {
        let (Some(data), Some(i)) = (self.data, self.item(item)) else {
            return;
        };
        let rule = data
            .m2da_int(MATERIAL_TYPES, "Material", i.material, "")
            .unwrap_or(DEFAULT_MATERIAL_RULE);
        let multiplier = data
            .m2da_float(MATERIAL_RULES, "CostMultiplier", rule, "")
            .unwrap_or(DEFAULT_COST_MULTIPLIER);
        let properties: Option<Vec<PropertyCost>> = (i.props.properties.len() == i.props.powers.len()).then(|| {
            i.props
                .properties
                .iter()
                .zip(&i.props.powers)
                .map(|(&id, &power)| PropertyCost {
                    base_cost: data.m2da_int(ITEM_PROPERTIES, "BaseCost", id, "").unwrap_or(0),
                    power,
                })
                .collect()
        });
        let ammunition = data.m2da_int(BITM_BASE, "Type", i.base_item, "") == Some(TYPE_AMMO);
        let runes = i
            .runes
            .iter()
            .filter_map(|&rune| self.item(rune))
            .map(|rune| rune.value)
            .fold(0, i32::saturating_add);
        let value = cost_of(i.base_cost, multiplier, properties.as_deref(), ammunition).saturating_add(runes);
        if let Some(i) = self.item_mut(item) {
            i.value = value;
        }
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
        value = ((value as f32 * AMMUNITION_SHARE) as i32).max(LEAST_AMMUNITION_COST);
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::items::{ItemData, ItemTemplate};
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::test_support::TableRows;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// A base item of bitm_base Type 7, ammunition, and one of a melee weapon's Type.
    const ARROWS: i32 = 27;
    const SWORD: i32 = 2;
    /// A material type whose materialtypes row names materialrules row 5.
    const MATERIAL: i32 = 60;
    /// A property with an itemprps BaseCost of 20, and one with none.
    const PRICED: i32 = 4;
    const UNPRICED: i32 = 9;

    /// The tables every case counts with: the two base items' Types and the priced property's BaseCost.
    fn tables() -> TableRows {
        TableRows::default()
            .int(BITM_BASE, "Type", ARROWS, TYPE_AMMO)
            .int(BITM_BASE, "Type", SWORD, 2)
            .int(ITEM_PROPERTIES, "BaseCost", PRICED, 20)
    }

    /// An item as a case gives it, with no holder.
    struct Item {
        base: i32,
        cost: i32,
        properties: &'static [i32],
        powers: &'static [i32],
    }

    const PLAIN: Item = Item {
        base: SWORD,
        cost: 0,
        properties: &[],
        powers: &[],
    };

    fn add(w: &mut World, item: &Item, runes: &[u32]) -> u32 {
        let id = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate::default());
        data.base_item = item.base;
        data.base_cost = item.cost;
        data.material = MATERIAL;
        data.props.properties = item.properties.to_vec();
        data.props.powers = item.powers.to_vec();
        data.runes = runes.to_vec();
        w.get_mut(id).unwrap().item = Some(data);
        id
    }

    /// The item's counted cost after a count with `data`.
    fn counted(w: &mut World, data: &TableRows, item: u32) -> i32 {
        let mut f = Functions::new(w);
        f.data = Some(data);
        f.recalculate_cost(item);
        f.item(item).unwrap().value
    }

    /// A rune worth `value`, as the runes' step reads it.
    fn rune(w: &mut World, value: i32) -> u32 {
        let r = add(w, &PLAIN, &[]);
        w.get_mut(r).unwrap().item.as_mut().unwrap().value = value;
        r
    }

    /// The count's steps, each a named case: the material's multiplier (0x007554AC-0x007554D1, its defaults 0x00755443 and
    /// 0x00755433), the properties (0x0075552C-0x007555D5), the ammunition cut (0x007555E3-0x00755642, `JLE` at 0x007555F8,
    /// `JNZ` at 0x007555ED), and lists of two lengths (0x00755526).
    #[test]
    fn an_items_cost_is_counted_from_its_base_cost_material_and_properties() {
        let multiplied = tables()
            .int(MATERIAL_TYPES, "Material", MATERIAL, 5)
            .float(MATERIAL_RULES, "CostMultiplier", 5, 2.5)
            .float(MATERIAL_RULES, "CostMultiplier", 1, 7.0);
        let row_one = tables().float(MATERIAL_RULES, "CostMultiplier", 1, 3.0);
        let arrows = |cost, properties, powers| Item {
            base: ARROWS,
            cost,
            properties,
            powers,
        };
        let cases: [(&str, &TableRows, Item, i32); 10] = [
            (
                "the material's multiplier, truncated",
                &multiplied,
                Item { cost: 101, ..PLAIN },
                252,
            ),
            (
                "a material naming no rule counts with row 1",
                &row_one,
                Item { cost: 10, ..PLAIN },
                30,
            ),
            ("no multiplier counts as 1", &tables(), Item { cost: 10, ..PLAIN }, 10),
            (
                "each property's base cost times its power",
                &tables(),
                Item {
                    cost: 10,
                    properties: &[PRICED, UNPRICED, PRICED],
                    powers: &[3, 5, 2],
                    ..PLAIN
                },
                10 + 20 * 3 + 20 * 2,
            ),
            (
                "lists of two lengths: no properties, no cut",
                &tables(),
                arrows(100, &[PRICED], &[]),
                100,
            ),
            ("ammunition keeps a third", &tables(), arrows(100, &[], &[]), 33),
            (
                "ammunition's properties are cut too",
                &tables(),
                arrows(80, &[PRICED], &[1]),
                33,
            ),
            (
                "ammunition is worth at least 1",
                &tables(),
                arrows(2, &[], &[]),
                LEAST_AMMUNITION_COST,
            ),
            ("ammunition worth nothing stays so", &tables(), arrows(0, &[], &[]), 0),
            (
                "a negative ammunition cost is not cut",
                &tables(),
                arrows(-9, &[], &[]),
                -9,
            ),
        ];
        for (case, data, item, want) in cases {
            let mut w = World::default();
            let id = add(&mut w, &item, &[]);
            assert_eq!(counted(&mut w, data, id), want, "{case}");
        }
    }

    /// Each rune's counted cost is added last (0x00755644 on): after the ammunition cut, past lists of two lengths, and
    /// nothing for an empty slot or a rune that is gone (0x0075568F, 0x007556A2).
    #[test]
    fn an_items_runes_add_their_own_cost_after_the_rest() {
        let data = tables();
        let cases: [(&str, Item, i32); 3] = [
            ("beside the base cost", Item { cost: 10, ..PLAIN }, 10 + 7),
            (
                "after the ammunition cut",
                Item {
                    base: ARROWS,
                    cost: 100,
                    ..PLAIN
                },
                33 + 7,
            ),
            (
                "where the lists differ in length",
                Item {
                    base: ARROWS,
                    cost: 100,
                    properties: &[PRICED],
                    powers: &[],
                },
                100 + 7,
            ),
        ];
        for (case, item, want) in cases {
            let mut w = World::default();
            let worth = rune(&mut w, 7);
            let gone = rune(&mut w, 1000);
            w.destroy(gone);
            let id = add(&mut w, &item, &[OBJECT_INVALID, worth, gone]);
            assert_eq!(counted(&mut w, &data, id), want, "{case}");
        }
    }

    /// DAOLib's check of the arithmetic against the running game: Cost 3000 in Drakeskin (x18) with one property of BaseCost
    /// 2500 at power 5 is 66500; 34 arrows of a save, a property of 4000 at power 1, are worth 1320 each.
    #[test]
    fn an_items_cost_matches_the_games_own_figures() {
        let drakeskin = [PropertyCost {
            base_cost: 2500,
            power: 5,
        }];
        assert_eq!(cost_of(3000, 18.0, Some(&drakeskin), false), 66500);
        let arrow = [PropertyCost {
            base_cost: 4000,
            power: 1,
        }];
        assert_eq!(cost_of(0, 1.0, Some(&arrow), true), 1320);
    }
}
