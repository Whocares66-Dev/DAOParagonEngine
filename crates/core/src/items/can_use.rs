//! Whether a creature can use an item: `CCCreature::ForScript_CanUseItem` (0x006AE8B0, DAOLib dev/script_commands/item_prop.md,
//! "CanUseItem"), what command 812 and the interface's `CreatureCanUseItem` (0x00715180) ask, and what it is made of, which
//! the tooltip's lines ask too (`ui/requirements.rs`).
//!
//! Its tail (0x006AEB7C..0x006AEC0C) asks two more things: that the item's `EquippableSlots` (0 for none, as `CItem::GetEquippableSlots`
//! 0x00A66440 answers where the column is missing) share a bit with the creature's available slots (`HasEquippableSlotMatch`
//! 0x0069F110; +0xCB0, which `CCCreature::LoadEquipmentLayout` 0x006A3EB0 reads from `equipmentlayout` at the end of the creature's
//! load, 0x006AC064), and that the item's stack is not used in full by others: fewer creatures holding a place for it (+0x6EC) than its
//! stack, or this one among them. The places are made at an item ability's pending step and let go at its end (below).

use super::{BITM_BASE, ITEM_PROPERTIES, MATERIAL_RULES, MATERIAL_TYPES};
use crate::combat::{TOTAL, read_unsigned};
use crate::vm::events::{EventData, run_event};
use crate::vm::functions::Functions;
use crate::vm::value::OBJECT_INVALID;
use crate::world::ObjectType;
use crate::world::game::Data;

/// `itemprps.IPType` of a restriction ("Required: ...").
pub const RESTRICTION: i32 = 3;
/// The event a restriction's script is run on.
const EVENT_RESTRICTION: i32 = 70;
/// The state `SetCanUseItem` writes (creature +0xC70).
const CAN_USE_ITEM: &str = "can_use_item";
/// `ITEM_PROPERTY_IGNORE_ITEM_REQUIREMENTS`, `globals` row 18 (`CCItem::IgnoresRequirements` 0x00755E50; 10000 in the shipped table).
pub const IGNORE_REQUIREMENTS: i32 = 10_000;
/// `equipmentlayout`, GDA table 161 (`CCCreature::LoadEquipmentLayout` 0x006A3EB0).
const EQUIPMENT_LAYOUT: i32 = 161;
/// `INVALID_ITEM_ABILITY`, an item's ability when it has none (the immediate 0x30D40 of `CCItem::InitDefaults` 0x00752ECC
/// and of `CCItem::ReadFields` 0x007575EF).
pub(crate) const NO_ITEM_ABILITY: i32 = 200_000;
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
pub fn meets_item_requirement(total: f32, value: f32, in_pool: bool) -> bool {
    !in_pool || total < 1e-6 || value <= total
}

/// What `CCCreature::LoadEquipmentLayout` (0x006A3EB0, from the end of `CCCreature::Load` 0x006AC064) gives a creature from the
/// `equipmentlayout` table: its available equipment slots (+0xCB0), its layout (+0x634) and whether weapon sets may be
/// switched (+0x644).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EquipmentLayout {
    /// `AvailableEquipmentSlots`, a mask; all of them (-1) as the constructor leaves it (0x006BA6EE).
    pub available_slots: i32,
    /// `Layout` (0x35A753C0), 0 as the constructor leaves it (0x006BA20D, EBX).
    pub layout: u32,
    /// `EnableWeaponSets != 0` (0xAF79BA5C, the SETNZ at 0x006A3F9F), true as the constructor leaves it (0x006BA221).
    pub can_switch_weapon_sets: bool,
}

impl Default for EquipmentLayout {
    fn default() -> Self {
        Self {
            available_slots: -1,
            layout: 0,
            can_switch_weapon_sets: true,
        }
    }
}

/// A creature's layout: the table's rows in order, the first row and every row whose `Tag` is the creature's own (as strings,
/// case and all) giving `Layout`, `EnableWeaponSets` and `AvailableEquipmentSlots` (0x006A3F8F, 0x006A3FA9): the last of them
/// stands, each column that is missing leaving the value before. No table leaves it as the constructor made it.
pub fn equipment_layout(d: &dyn Data, tag: &str) -> EquipmentLayout {
    let mut layout = EquipmentLayout::default();
    for index in 0..d.m2da_rows(EQUIPMENT_LAYOUT, "").unwrap_or(0) {
        let Some(row) = d.m2da_row_id(EQUIPMENT_LAYOUT, index, "") else {
            continue;
        };
        if index == 0
            || d.m2da_string(EQUIPMENT_LAYOUT, "Tag", row, "")
                .is_some_and(|t| t == tag)
        {
            if let Some(v) = d.m2da_int(EQUIPMENT_LAYOUT, "Layout", row, "") {
                layout.layout = v as u32;
            }
            if let Some(v) = d.m2da_int(EQUIPMENT_LAYOUT, "EnableWeaponSets", row, "") {
                layout.can_switch_weapon_sets = v != 0;
            }
            if let Some(v) = d.m2da_int(EQUIPMENT_LAYOUT, "AvailableEquipmentSlots", row, "") {
                layout.available_slots = v;
            }
        }
    }
    layout
}

/// A creature's available equipment slots, a mask (+0xCB0): [`equipment_layout`]'s.
pub fn available_slots(d: &dyn Data, tag: &str) -> i32 {
    equipment_layout(d, tag).available_slots // 0x006A3EB0, called at the end of Load (0x006AC064)
}

/// The tail's slot test (0x006AEB82..0x006AEB97): an item with no equippable slot is not asked; else one of them must be among the
/// creature's available ones (`HasEquippableSlotMatch`, 0x0069F110).
pub fn slot_fits(item_slots: i32, available: i32) -> bool {
    item_slots == 0 || item_slots & available != 0
}

/// The tail's stack test (0x006AEBDD..0x006AEC0A): a stack with fewer places held than items is free to any; a full one only to the
/// creatures holding a place (`CCItem::HasReservation` 0x006AE360: the creature is in the item's +0x6EC list).
pub fn stack_free_to(stack: i32, reservations: &[u32], creature: u32) -> bool {
    (reservations.len() as i64) < i64::from(stack) || reservations.contains(&creature)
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
/// party data's byte, which `CCCreatureStats::IsQuickbarLocked` 0x0071A1D0 answers, 0 for a creature with no party data), unless it may change its equipment (creature +0x5F4, `SetCanChangeEquipment`).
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
    pub(crate) fn can_use_item(&mut self, creature: u32, item: u32) -> bool {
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
                if !meets_item_requirement(total, value, in_pool) {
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
        // The tail: a slot the creature can equip it in, then a stack not used in full by others (0x006AEB7C).
        let tag = self.world.get(creature).map_or("", |o| o.tag.as_str());
        let item_slots = self.base_column(item, "EquippableSlots").unwrap_or(0);
        slot_fits(item_slots, available_slots(d, tag))
            && self
                .item(item)
                .is_some_and(|i| stack_free_to(i.stack, &i.reservations, creature))
    }

    /// `GuiFSCommand::CreatureCanUseItem` 0x00715180, the interface's "<creature> <item>": [`Self::can_use_item`], the number
    /// 1 or 0 the movie gets back (type 3, the byte widened, 0x0071527D..0x00715297). Both ids come in turn from one wide
    /// stringstream's `operator>>` ([`read_unsigned`], 0x00715230 and 0x00715246), each preset 0xFFFFFFFF (0x00715228 and
    /// 0x0071523E), which `operator>>` leaves as it is when it finds no number: 0xFFFFFFFF is no object, so no answer. The
    /// creature is any object of the world of type creature (`CClientExoApp::GetCreatureById` 0x005D58C0), the item any of
    /// type item (`GetItemById` 0x005D5870, which asks the type byte alone, 0x005D589F); either missing, no answer
    /// (0x0071526F, 0x00715273).
    pub fn creature_can_use_item(&mut self, args: &str) -> Option<bool> {
        let mut rest = args;
        let creature = read_unsigned(&mut rest)?;
        let item = read_unsigned(&mut rest)?;
        let is = |id: u32, kind: ObjectType| self.world.get(id).is_some_and(|o| o.kind == kind);
        (is(creature, ObjectType::Creature) && is(item, ObjectType::Item)).then(|| self.can_use_item(creature, item))
    }
}

/// A creature's place held for an item's use, at the pending step of an item ability (`CSSubActionHandler::UseAbilityPending`
/// 0x007A8600, 0x007A8715..0x007A8790): the item must be the creature's own, or the party's where the creature is active in the
/// party; and the stack not used in full by others, or the creature already among them; then the place is made if it is not
/// there (`CCItem::AddReservationIfAbsent` 0x007A83C0). False fails the use (-1).
pub(crate) fn reserve_for_use(world: &mut crate::world::World, creature: u32, item: u32) -> bool {
    let Some(i) = world.get(item).and_then(|o| o.item.as_ref()) else {
        return true;
    };
    let owned = i.owner == creature || (i.owner == world.party() && crate::party::in_party(world, creature));
    if !owned || !stack_free_to(i.stack, &i.reservations, creature) {
        return false;
    }
    if let Some(i) = world.get_mut(item).and_then(|o| o.item.as_mut())
        && !i.reservations.contains(&creature)
    {
        i.reservations.push(creature);
    }
    true
}

/// A creature's place let go (`Core::VectorRemoveValue` on +0x6EC, which the exe's `CCItem::AddReservation` 0x006AEC10 is, named for
/// the opposite): at the end of an item ability's use (`Commands::UseAbilityEnd` 0x00746BA0, 0x00746CDE), and where its impact
/// is raised (`CCCreature::RaiseAbilityImpact` 0x006AF600; the direct use's, 0x007A77F1).
pub(crate) fn release_for_use(world: &mut crate::world::World, creature: u32, item: u32) {
    if item != OBJECT_INVALID
        && let Some(i) = world.get_mut(item).and_then(|o| o.item.as_mut())
    {
        i.reservations.retain(|c| *c != creature);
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
        assert!(meets_item_requirement(5.0, 12.0, false));
        assert!(meets_item_requirement(0.0, 12.0, true));
        assert!(!meets_item_requirement(11.9, 12.0, true));
        assert!(meets_item_requirement(12.0, 12.0, true));
    }

    #[test]
    fn no_ability_does_not_count_for_the_lock() {
        assert!(!has_item_ability(200_000));
        assert!(!has_item_ability(-1));
        assert!(has_item_ability(11_106));
    }

    /// `equipmentlayout`: the default row, a row for a tagged creature (a hound's slots, no armour).
    struct Layouts(bool);

    impl Data for Layouts {
        fn m2da_int(&self, _: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (column == "AvailableEquipmentSlots").then_some([0x3FF7, 0xC_2000][row as usize])
        }

        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }

        fn m2da_string(&self, _: i32, _: &str, row: i32, _: &str) -> Option<String> {
            Some(["DEFAULT", "gen00fl_dog"][row as usize].into())
        }

        fn m2da_rows(&self, _: i32, _: &str) -> Option<i32> {
            self.0.then_some(2)
        }

        fn m2da_row_id(&self, _: i32, index: i32, _: &str) -> Option<i32> {
            Some(index)
        }
    }

    /// An item that fits none of the slots a creature can equip in is refused it (0x006AEB82), whoever it is; one with no
    /// slot at all is not asked.
    #[test]
    fn an_item_with_no_slot_the_creature_can_equip_in_is_refused() {
        let armour = 1 << 4;
        let (people, hound) = (
            available_slots(&Layouts(true), "gen00fl_alistair"),
            available_slots(&Layouts(true), "gen00fl_dog"),
        );
        assert!(slot_fits(armour, people));
        assert!(!slot_fits(armour, hound));
        assert!(slot_fits(0, hound));
        // No table: every slot, as the constructor leaves it.
        assert!(slot_fits(armour, available_slots(&Layouts(false), "gen00fl_dog")));
    }

    /// A stack is not used by more creatures than it has items: a full one is free only to those holding a place
    /// (`UseAbilityPending` 0x007A8600, `CanUseItem` 0x006AE8B0), and a use's end lets the place go.
    #[test]
    fn a_stack_used_in_full_is_free_only_to_those_holding_a_place() {
        use crate::world::World;
        let mut world = World::default();
        let (hero, other) = (
            world.hero(),
            world.add(ObjectType::Creature, "other", "", OBJECT_INVALID, [0.0; 3]),
        );
        world
            .get_mut(other)
            .unwrap()
            .state
            .insert("follower_state", crate::party::ACTIVE);
        let item = world.add(ObjectType::Item, "poultice", "", OBJECT_INVALID, [0.0; 3]);
        let mut data = crate::items::ItemData::of(&Default::default());
        data.owner = world.party();
        world.get_mut(item).unwrap().item = Some(data);
        let free_to = |world: &World, c: u32| {
            let i = world.get(item).unwrap().item.as_ref().unwrap();
            stack_free_to(i.stack, &i.reservations, c)
        };
        assert!(reserve_for_use(&mut world, hero, item));
        assert!(free_to(&world, hero) && !free_to(&world, other));
        assert!(!reserve_for_use(&mut world, other, item));
        release_for_use(&mut world, hero, item);
        assert!(reserve_for_use(&mut world, other, item));
    }

    /// A world with a creature outside the party and an item of no owner, ready to use (no tables: nothing asked of them).
    fn creature_and_item() -> (crate::world::World, u32, u32) {
        let mut world = crate::world::World::default();
        let creature = world.add(ObjectType::Creature, "stranger", "", OBJECT_INVALID, [0.0; 3]);
        let item = world.add(ObjectType::Item, "sword", "", OBJECT_INVALID, [0.0; 3]);
        world.get_mut(item).unwrap().item = Some(crate::items::ItemData::of(&Default::default()));
        (world, creature, item)
    }

    /// `CreatureCanUseItem` 0x00715180 asked of the world.
    fn ask(world: &mut crate::world::World, args: &str) -> Option<bool> {
        Functions::new(world).creature_can_use_item(args)
    }

    /// 0x00715230, 0x00715246: the creature is read first, the item second; swapped, the item is taken for the creature and
    /// nothing is found.
    #[test]
    fn creature_can_use_item_0x00715180_reads_the_creature_then_the_item() {
        let (mut world, creature, item) = creature_and_item();
        assert_eq!(ask(&mut world, &format!("{creature} {item}")), Some(true));
        assert_eq!(ask(&mut world, &format!("{item} {creature}")), None);
    }

    /// 0x00715278..0x0071529B: with both there, the answer is `ForScript_CanUseItem`'s, false as well as true (a damaged item
    /// is refused, 0x006AE8B0).
    #[test]
    fn creature_can_use_item_0x00715180_answers_can_use_item() {
        let (mut world, creature, item) = creature_and_item();
        assert_eq!(ask(&mut world, &format!("{creature} {item}")), Some(true));
        world.get_mut(item).unwrap().item.as_mut().unwrap().damaged = true;
        assert_eq!(ask(&mut world, &format!("{creature} {item}")), Some(false));
    }

    /// 0x0071526F: an id that is no creature (none, or an object of another type, 0x005D58C0) answers nothing.
    #[test]
    fn creature_can_use_item_0x00715180_without_a_creature_answers_nothing() {
        let (mut world, _, item) = creature_and_item();
        let placeable = world.add(ObjectType::Placeable, "p", "", OBJECT_INVALID, [0.0; 3]);
        assert_eq!(ask(&mut world, &format!("999999 {item}")), None);
        assert_eq!(ask(&mut world, &format!("{placeable} {item}")), None);
    }

    /// 0x00715273: an id that is no item (none, or an object of another type, 0x005D589F) answers nothing, even where the
    /// creature is there.
    #[test]
    fn creature_can_use_item_0x00715180_without_an_item_answers_nothing() {
        let (mut world, creature, _) = creature_and_item();
        let placeable = world.add(ObjectType::Placeable, "p", "", OBJECT_INVALID, [0.0; 3]);
        assert_eq!(ask(&mut world, &format!("{creature} 999999")), None);
        assert_eq!(ask(&mut world, &format!("{creature} {placeable}")), None);
        assert_eq!(ask(&mut world, &format!("{creature} {creature}")), None);
    }

    /// 0x00715228, 0x0071523E: each id is preset 0xFFFFFFFF, which `operator>>` (0x00454190) keeps where it finds no number;
    /// that is no object. A failed read sets the stream's fail bit, so a later number is taken for neither id.
    #[test]
    fn creature_can_use_item_0x00715180_an_unread_id_answers_nothing() {
        let (mut world, creature, item) = creature_and_item();
        assert_eq!(ask(&mut world, ""), None);
        assert_eq!(ask(&mut world, &format!("{creature}")), None);
        assert_eq!(ask(&mut world, &format!("{creature} abc {item}")), None);
        assert_eq!(ask(&mut world, &format!("abc {creature} {item}")), None);
        assert_eq!(ask(&mut world, &format!("{OBJECT_INVALID} {item}")), None);
    }

    /// 0x00454190: blanks are skipped, a number ends at its first non-digit, and a minus wraps modulo 2^32 ("-1" is
    /// 0xFFFFFFFF, no object).
    #[test]
    fn creature_can_use_item_0x00715180_reads_as_the_unsigned_stream_does() {
        let (mut world, creature, item) = creature_and_item();
        assert_eq!(ask(&mut world, &format!(" \t{creature}  \t{item} ")), Some(true));
        assert_eq!(ask(&mut world, &format!("{creature} {item}xyz")), Some(true));
        let negative = format!("-{} -{}", creature.wrapping_neg(), item.wrapping_neg());
        assert_eq!(ask(&mut world, &negative), Some(true));
        assert_eq!(ask(&mut world, &format!("-1 {item}")), None);
    }

    /// 0x005D58C0: any creature of the world is asked, in the party or not.
    #[test]
    fn creature_can_use_item_0x00715180_answers_a_creature_outside_the_party() {
        let (mut world, creature, item) = creature_and_item();
        assert!(!crate::party::in_party(&world, creature));
        assert_eq!(ask(&mut world, &format!("{creature} {item}")), Some(true));
        let hero = world.hero();
        assert_eq!(ask(&mut world, &format!("{hero} {item}")), Some(true));
    }
}
