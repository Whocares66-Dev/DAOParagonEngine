//! Whether a creature can use an item: `CCCreature::ForScript_CanUseItem` (0x006AE8B0, DAOLib dev/script_commands/item_prop.md,
//! "CanUseItem"), what command 812 and the interface's `CreatureCanUseItem` (0x00715180) ask, and what it is made of, which
//! the tooltip's lines ask too (`ui/requirements.rs`).
//!
//! Inferred: a creature's equippable slots (+0xCB0, unread, which `HasEquippableSlotMatch` 0x0069F110 tests) take the item,
//! and no stack is reserved in full (item +0x6EC; nothing here reserves an item yet).

use super::BITM_BASE;
use crate::combat::TOTAL;
use crate::vm::events::{EventData, run_event};
use crate::vm::functions::Functions;
use crate::world::ObjectType;
use crate::world::game::Data;

/// `materialtypes` and `materialrules`.
const MATERIAL_TYPES: i32 = 89;
const MATERIAL_RULES: i32 = 159;
/// `itemprps`.
const ITEM_PROPERTIES: i32 = 107;
/// `itemprps.IPType` of a restriction ("Required: ...").
pub const RESTRICTION: i32 = 3;
/// The event a restriction's script is run on.
const EVENT_RESTRICTION: i32 = 70;
/// The state `SetCanUseItem` writes (creature +0xC70).
const CAN_USE_ITEM: &str = "can_use_item";
/// `ITEM_PROPERTY_IGNORE_ITEM_REQUIREMENTS`, `globals` row 18 (`CCItem::IgnoresRequirements` 0x00755E50; 10000 in the shipped table).
pub const IGNORE_REQUIREMENTS: i32 = 10_000;
/// `INVALID_ITEM_ABILITY`, an item's ability when it has none.
const NO_ITEM_ABILITY: i32 = 200_000;
/// Combat Magic (0x427F).
const COMBAT_MAGIC: i32 = 17_023;

/// `CCItem::GetRequirementCount` (0x007531C0): none without a first `ReqProp`, two with a second.
pub fn requirement_count(d: &dyn Data, base_item: i32) -> usize {
    let property = |c: &str| d.m2da_int(BITM_BASE, c, base_item, "").unwrap_or(0);
    match (property("ReqProp1"), property("ReqProp2")) {
        (0, _) => 0,
        (_, 0) => 1,
        _ => 2,
    }
}

/// `CCItem::GetRequirement` (0x00755270): the base item's `ReqProp<n>` and its value, raised by the material's `materialrules`
/// `ReqProp1Mod`, for the second requirement too (0x00755333); and strength read as magic (property 4) where the creature has
/// Combat Magic and its strength is below its magic (0x00755411). `creature` says what it has and its properties' totals, none
/// for the item alone.
pub fn item_requirement(
    d: &dyn Data,
    base_item: i32,
    material: i32,
    index: usize,
    creature: Option<(&dyn Fn(i32) -> bool, &dyn Fn(i32) -> f32)>,
) -> (i32, f32) {
    let (property, value) = [("ReqProp1", "ReqProp1Val"), ("ReqProp2", "ReqProp2Val")][index];
    let mut property = d.m2da_int(BITM_BASE, property, base_item, "").unwrap_or(0);
    let mut value = d.m2da_float(BITM_BASE, value, base_item, "").unwrap_or(0.0);
    let rule = d.m2da_int(MATERIAL_TYPES, "Material", material, "").unwrap_or(0);
    if rule != 0 {
        value += d.m2da_float(MATERIAL_RULES, "ReqProp1Mod", rule, "").unwrap_or(0.0);
    }
    if let Some((has, total)) = creature
        && property == 1
        && has(COMBAT_MAGIC)
        && total(1) < total(4)
    {
        property = 4;
    }
    (property, value)
}

/// `CCCreature::MeetsItemRequirement` (0x006ACEB0): enforced only on a creature of its party's pool, which passes with a value
/// below 1e-6 or at least the requirement.
pub fn meets_requirement(total: f32, value: f32, in_pool: bool) -> bool {
    !in_pool || total < 1e-6 || value <= total
}

/// An item's restriction asked of a creature (0x006AEA10..0x006AEB4C, as `MeetsItemPropertyCondition` 0x006ACF60): the creature's
/// +0xC70 cleared, the row's `ConditionScript` run on it at once with event 70 (object 0 the item, object 1 the creature, int 0
/// the property), and what the script set with SetCanUseItem answered. A script that does not load leaves it 0.
pub fn item_restriction_answer(f: &mut Functions<'_>, creature: u32, item: u32, property: i32) -> i32 {
    if let Some(o) = f.world.get_mut(creature) {
        o.state.insert(CAN_USE_ITEM, 0);
    }
    let script = f
        .data
        .and_then(|d| d.m2da_string(ITEM_PROPERTIES, "ConditionScript", property, ""));
    if let Some(script) = script.and_then(|s| f.scripts.as_mut().and_then(|scripts| scripts.load(&s))) {
        let mut e = EventData::new(EVENT_RESTRICTION);
        e.creator = creature;
        e.target = creature;
        e.objects = vec![item, creature];
        e.ints = vec![property];
        if let Err(error) = run_event(f, &script, creature, e) {
            f.log.push(format!("an item's restriction: {error}"));
        }
    }
    f.world
        .get(creature)
        .and_then(|o| o.state.get(CAN_USE_ITEM).copied())
        .unwrap_or(0)
}

/// Whether the quickbar's lock keeps a creature from an item with an ability (0x006AE93B): the bar locked (`LockQuickslotBar`, its
/// party data's flag), unless it may change its equipment (creature +0x5F4, `SetCanChangeEquipment`).
pub fn quickbar_locked_out(world: &crate::world::World, creature: u32) -> bool {
    let can_change = world
        .get(creature)
        .and_then(|o| o.state.get("can_change_equipment").copied())
        .unwrap_or(1)
        != 0;
    !can_change && world.interface.quickbars.get(&creature).is_some_and(|b| b.locked)
}

/// Whether an item's ability counts for that lock.
pub fn has_item_ability(ability: i32) -> bool {
    ability >= 0 && ability != NO_ITEM_ABILITY
}

impl Functions<'_> {
    /// `CCCreature::ForScript_CanUseItem` (0x006AE8B0), its steps in order: no creature or no item, or a damaged item, fails; an
    /// item with an ability under a locked quickbar; the base item's requirements unless the item ignores them; each
    /// restriction's script, which fails on a 0 (0x006AEB4C).
    pub(crate) fn creature_can_use_item(&mut self, creature: u32, item: u32) -> bool {
        if self.world.get(creature).is_none_or(|o| o.kind != ObjectType::Creature) {
            return false;
        }
        let Some(i) = self.item(item) else {
            return false;
        };
        let (damaged, ability, base, material) = (i.damaged, i.ability, i.base_item, i.material);
        let properties = i.props.properties.clone();
        if damaged || (has_item_ability(ability) && quickbar_locked_out(self.world, creature)) {
            return false;
        }
        let Some(d) = self.data else {
            return true;
        };
        if !properties.contains(&IGNORE_REQUIREMENTS) {
            let in_pool = crate::party::in_pool(self.world, creature);
            for index in 0..requirement_count(d, base) {
                let has_magic = self
                    .world
                    .get(creature)
                    .is_some_and(|o| o.abilities.contains(&COMBAT_MAGIC));
                let strength = self.property(creature, 1, TOTAL).unwrap_or(0.0);
                let magic = self.property(creature, 4, TOTAL).unwrap_or(0.0);
                let has = |a: i32| a == COMBAT_MAGIC && has_magic;
                let total = |p: i32| if p == 1 { strength } else { magic };
                let (property, value) = item_requirement(d, base, material, index, Some((&has, &total)));
                let total = self.property(creature, property, TOTAL).unwrap_or(0.0);
                if !meets_requirement(total, value, in_pool) {
                    return false;
                }
            }
        }
        for property in properties {
            if d.m2da_int(ITEM_PROPERTIES, "IPType", property, "") == Some(RESTRICTION)
                && item_restriction_answer(self, creature, item, property) == 0
            {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sword asking 20 strength and 10 dexterity, of a material whose rule adds 2; base item 1 asks nothing.
    struct Rows;

    impl Data for Rows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (BITM_BASE, "ReqProp1", 2) => Some(1),
                (BITM_BASE, "ReqProp2", 2) => Some(2),
                (MATERIAL_TYPES, "Material", 7) => Some(3),
                _ => None,
            }
        }

        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (BITM_BASE, "ReqProp1Val", 2) => Some(20.0),
                (BITM_BASE, "ReqProp2Val", 2) => Some(10.0),
                (MATERIAL_RULES, "ReqProp1Mod", 3) => Some(2.0),
                (MATERIAL_RULES, "ReqProp2Mod", 3) => Some(100.0),
                _ => None,
            }
        }

        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    #[test]
    fn the_count_goes_by_the_first_then_the_second() {
        assert_eq!(requirement_count(&Rows, 1), 0);
        assert_eq!(requirement_count(&Rows, 2), 2);
    }

    #[test]
    fn both_requirements_take_the_first_mod_of_the_material() {
        assert_eq!(item_requirement(&Rows, 2, 0, 0, None), (1, 20.0));
        assert_eq!(item_requirement(&Rows, 2, 7, 0, None), (1, 22.0));
        assert_eq!(item_requirement(&Rows, 2, 7, 1, None), (2, 12.0));
    }

    #[test]
    fn strength_is_read_as_magic_only_with_combat_magic_and_strictly_more_magic() {
        let has = |a: i32| a == COMBAT_MAGIC;
        let has_not = |_: i32| false;
        let more = |p: i32| if p == 4 { 30.0 } else { 15.0 };
        let equal = |_: i32| 20.0;
        assert_eq!(item_requirement(&Rows, 2, 0, 0, Some((&has, &more))).0, 4);
        assert_eq!(item_requirement(&Rows, 2, 0, 0, Some((&has, &equal))).0, 1);
        assert_eq!(item_requirement(&Rows, 2, 0, 0, Some((&has_not, &more))).0, 1);
        // Dexterity is left as it is.
        assert_eq!(item_requirement(&Rows, 2, 0, 1, Some((&has, &more))).0, 2);
    }

    #[test]
    fn a_requirement_binds_only_the_pool() {
        assert!(meets_requirement(5.0, 12.0, false));
        assert!(meets_requirement(0.0, 12.0, true));
        assert!(!meets_requirement(11.9, 12.0, true));
        assert!(meets_requirement(12.0, 12.0, true));
    }

    #[test]
    fn no_ability_does_not_count_for_the_lock() {
        assert!(!has_item_ability(200_000));
        assert!(!has_item_ability(-1));
        assert!(has_item_ability(11_106));
    }
}
