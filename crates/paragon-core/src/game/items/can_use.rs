//! Whether a creature can use an item: `CCCreature::ForScript_CanUseItem` (0x006AE8B0, DAOLib
//! dev/script_commands/item_prop.md, "CanUseItem"), what command 812 and the interface's `CreatureCanUseItem`
//! (0x00715180) ask, and what it is made of, which the tooltip also uses ([`get_item_requirements`]).
//!
//! Its tail (0x006AEB7C..0x006AEC0C) asks two more things: that the item's `EquippableSlots` (0 for none, as
//! `CItem::GetEquippableSlots` 0x00A66440 answers where the column is missing) share a bit with the creature's
//! available slots (`HasEquippableSlotMatch` 0x0069F110; +0xCB0, which `CCCreature::LoadEquipmentLayout` 0x006A3EB0
//! reads from `equipmentlayout` at the end of the creature's load, 0x006AC064), and that the item's stack is not used
//! in full by others: fewer creatures holding a place for it (+0x6EC) than its stack, or this one among them. The
//! places are made at an item ability's pending step and let go at its end (below).

use super::ops::Snapshot;
use crate::game::Game;
use crate::game::combat::read_unsigned;
use crate::game::party::membership;
use crate::scripting::value::OBJECT_INVALID;
use crate::tables::{GLOBAL_VALUE_COLUMN, bitm_base, equipmentlayout, itemprps, materialrules, properties};
use crate::world::World;
use crate::world::creature::life;
use crate::world::game::Data;
use crate::world::properties::TOTAL;
use crate::world::state::object::ObjectType;
use std::fmt::Write as _;

/// `itemprps.IPType` of a restriction ("Required: ...").
pub const RESTRICTION: i32 = 3;
/// `ITEM_PROPERTY_IGNORE_ITEM_REQUIREMENTS`'s row of `globals` (`PUSH 0x12` at 0x00755E60; 10000 in the shipped table).
pub(crate) const IGNORE_REQUIREMENTS_ROW: i32 = 18;

/// `CCItem::IgnoresRequirements` (0x00755E50): whether the item's properties (+0x680) hold the global
/// `ITEM_PROPERTY_IGNORE_ITEM_REQUIREMENTS` (`CRules::GetGlobalFloat(0x12, Value, 0.0)` truncated by `_ftol2_sse`,
/// 0x00755E6C).
pub fn ignores_requirements(tables: &dyn Data, properties: &[i32]) -> bool {
    let property = crate::global_float(tables, IGNORE_REQUIREMENTS_ROW, GLOBAL_VALUE_COLUMN, 0.0) as i32;
    properties.contains(&property)
}
/// `INVALID_ITEM_ABILITY`, an item's ability when it has none (the immediate 0x30D40 of `CCItem::InitDefaults`
/// 0x00752ECC and of `CCItem::ReadFields` 0x007575EF).
pub const NO_ITEM_ABILITY: i32 = 200_000;
/// Combat Magic (0x427F).
pub const COMBAT_MAGIC: i32 = 17_023;

/// `CCItem::GetRequirementCount` (0x007531C0): none without a first `ReqProp`, two with a second.
pub fn requirement_count(d: &dyn Data, base_item: i32) -> usize {
    match (bitm_base::req_prop1(d, base_item), bitm_base::req_prop2(d, base_item)) {
        (0, _) => 0,
        (_, 0) => 1,
        _ => 2,
    }
}

/// The two requirements' columns of bitm_base, each its property and its value.
const REQUIREMENTS: [(fn(&dyn Data, i32) -> i32, fn(&dyn Data, i32) -> f32); 2] = [
    (bitm_base::req_prop1, bitm_base::req_prop1_val),
    (bitm_base::req_prop2, bitm_base::req_prop2_val),
];

/// `CCItem::GetRequirement` (0x00755270): the base item's `ReqProp<n>` and its value, raised by the material's
/// `materialrules` `ReqProp1Mod`, for the second requirement too (0x00755333); and strength read as magic (property 4)
/// where the creature has Combat Magic and its strength is below its magic (0x00755411).
pub fn item_requirement(
    d: &dyn Data,
    base_item: i32,
    material: i32,
    index: usize,
    has_combat_magic: bool,
    mut total: impl FnMut(i32) -> f32,
) -> (i32, f32) {
    let (property, value) = REQUIREMENTS[index];
    let (mut property, mut value) = (property(d, base_item), value(d, base_item));
    let rule = super::material_type_material(d, material);
    if rule != 0 {
        value += materialrules::req_prop1_mod(d, rule);
    }
    if property == 1 && has_combat_magic && total(1) < total(4) {
        property = 4;
    }
    (property, value)
}

/// `CCCreature::MeetsItemRequirement` (0x006ACEB0): enforced only on a creature of its party's pool, which passes with
/// a value below 1e-6 or at least the requirement.
pub fn meets_item_requirement(total: f32, value: f32, in_pool: bool) -> bool {
    !in_pool || total < 1e-6 || value <= total
}

/// What `CCCreature::LoadEquipmentLayout` (0x006A3EB0, from the end of `CCCreature::Load` 0x006AC064) gives a creature
/// from the `equipmentlayout` table: its available equipment slots (+0xCB0), its layout (+0x634) and whether weapon
/// sets may be switched (+0x644).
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

/// A creature's layout: the table's rows in order, the first row and every row whose `Tag` is the creature's own (as
/// strings, case and all) giving `Layout`, `EnableWeaponSets` and `AvailableEquipmentSlots` (0x006A3F8F, 0x006A3FA9):
/// the last of them stands, each column that is missing leaving the value before. A row without a `Tag` cell is a row
/// of the empty tag: the load reads the cell into an empty string it makes first (0x006A3F1A) and compares that. No
/// table leaves it as the constructor made it.
pub fn equipment_layout(d: &dyn Data, tag: &str) -> EquipmentLayout {
    let mut layout = EquipmentLayout::default();
    for (index, row) in equipmentlayout::ids(d).unwrap_or_default().into_iter().enumerate() {
        if index == 0 || equipmentlayout::tag(d, row) == tag {
            if let Some(v) = equipmentlayout::layout(d, row) {
                layout.layout = v as u32;
            }
            if let Some(v) = equipmentlayout::enable_weapon_sets(d, row) {
                layout.can_switch_weapon_sets = v != 0;
            }
            if let Some(v) = equipmentlayout::available_equipment_slots(d, row) {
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

/// The tail's slot test (0x006AEB82..0x006AEB97): an item with no equippable slot is not asked; else one of them must
/// be among the creature's available ones (`HasEquippableSlotMatch`, 0x0069F110).
pub fn slot_fits(d: &dyn Data, tag: &str, item_slots: i32) -> bool {
    item_slots == 0 || item_slots & available_slots(d, tag) != 0
}

/// The tail's stack test (0x006AEBDD..0x006AEC0A): a stack with fewer places held than items is free to any; a full one
/// only to the creatures holding a place (`CCItem::HasReservation` 0x006AE360: the creature is in the item's +0x6EC
/// list).
pub fn stack_free_to(stack: i32, reservations: &[u32], creature: u32) -> bool {
    (reservations.len() as i64) < i64::from(stack) || reservations.contains(&creature)
}

/// An item's restriction asked of a creature (0x006AEA10..0x006AEB4C, as `MeetsItemPropertyCondition` 0x006ACF60): the
/// creature's +0xC70 cleared, the row's `ConditionScript` run on it at once with event 70 (object 0 the item, object 1
/// the creature, int 0 the property), and what the script set with SetCanUseItem answered. A script that does not load
/// leaves it 0.
///
/// The event goes through `CCObject::DeliverEventScript` (0x006985F0, the call at 0x006AD0D3;
/// [`deliver_named`](crate::scripting::delivery::deliver_named)): a creature that has switched event 70 off,
/// or a row with no script name, runs nothing and the answer stays 0; the event's target, left none, becomes the
/// creature; and the creature's listeners for event 70 are told after the script.
///
/// Not ported: the exe answers false with no `itemprps` table (0x006ACFAF, the install always has it) and for an index
/// past the item's property list (0x006ACFDB; `GetItemRequirements` 0x00715440 walks the item's own list, and Paragon
/// passes the property's id from that list, not an index).
pub fn item_restriction_answer(game: &mut Game<'_>, creature: u32, item: u32, property: i32) -> i32 {
    if let Some(o) = game.world.creature_mut(creature) {
        o.gear.item_condition_result = 0;
    }
    let script = itemprps::condition_script(game.tables, property);
    let e = crate::scripting::event_types::item_ontest_usable::condition(creature, item, property);
    if let Err(error) = crate::scripting::delivery::deliver_named(game, creature, e, &script) {
        game.note(format!("an item's restriction: {error}"));
    }
    game.world
        .creature(creature)
        .map_or(0, |o| o.gear.item_condition_result)
}

/// `CCCreature::MeetsItemPropertyCondition` (0x006ACF60), the interface's question for one of an item's restrictions
/// (`GuiFSCommand::GetItemRequirements` 0x00715440): [`item_restriction_answer`], passing only where the script set
/// exactly 1 (the `CMP [EBP+0xC70], 1` / SETZ at 0x006AD0E6); a 0, another value or a script that does not load fails.
pub fn meets_item_property_condition(game: &mut Game<'_>, creature: u32, item: u32, property: i32) -> bool {
    item_restriction_answer(game, creature, item, property) == 1
}

/// Whether the quickbar's lock keeps a creature from an item with an ability (0x006AE93B): the bar locked
/// (`LockQuickslotBar`, its party data's byte, which `CCCreatureStats::IsQuickbarLocked` 0x0071A1D0 answers, 0 for a
/// creature with no party data), unless it may change its equipment (creature +0x5F4, `SetCanChangeEquipment`).
pub fn quickbar_locked_out(world: &World, creature: u32) -> bool {
    let can_change = world.creature(creature).is_none_or(|o| o.gear.can_change_equipment);
    !can_change && world.interface().quickbars.get(&creature).is_some_and(|b| b.locked)
}

/// Whether an item has an ability for the party's item abilities (`party/item_abilities.rs`). Not the lock's test,
/// which holds every value but [`NO_ITEM_ABILITY`] (0x006AE916).
pub fn has_item_ability(ability: i32) -> bool {
    ability >= 0 && ability != NO_ITEM_ABILITY
}

/// The tooltip and CanUseItem read the same live totals and Combat Magic status.
/// An absent creature gets the item's default requirements, all marked as met.
fn requirements<'a>(
    world: &'a mut World,
    d: &'a dyn Data,
    creature: Option<u32>,
    base: i32,
    material: i32,
) -> impl Iterator<Item = (i32, f32, bool)> + 'a {
    let in_pool = creature.is_some_and(|id| membership::in_pool(world, id));
    let has_magic = creature
        .and_then(|id| world.abilities(id))
        .is_some_and(|a| a.holds(COMBAT_MAGIC));
    let mut total = move |p| {
        creature
            .and_then(|id| life::property(world, d, id, p, TOTAL))
            .unwrap_or(0.0)
    };
    (0..requirement_count(d, base)).map(move |index| {
        let (property, value) = item_requirement(d, base, material, index, has_magic, &mut total);
        (property, value, meets_item_requirement(total(property), value, in_pool))
    })
}

/// A restriction script can change the item's properties while they are being checked.
fn restrictions(world: &World, d: &dyn Data, item: u32) -> Snapshot<i32, 4> {
    let mut result = Snapshot::new([0; 4]);
    if let Some(i) = world.item(item) {
        for &property in &i.props.properties {
            if itemprps::ip_type(d, property) == RESTRICTION {
                result.push(property);
            }
        }
    }
    result
}

/// `CCCreature::ForScript_CanUseItem` (0x006AE8B0), its steps in order: no creature or no item, or a damaged item,
/// fails; an item with an ability under a locked quickbar; the base item's requirements unless the item ignores them;
/// each restriction's script, which fails on a 0 (0x006AEB4C); then the tail, [`slot_fits`] and [`stack_free_to`].
///
/// Not ported: the restrictions skipped with no `itemprps` table (0x006AE99B, the install always has it); the default
/// element read for an index past the property list (0x006AE9F8, only if a restriction's script shortened the list
/// mid-loop: the count is fixed at 0x006AE9C3, and the list is copied here before the loop); the null check of the
/// event's allocation (0x006AEA8F, C++ storage).
pub(crate) fn can_use_item(game: &mut Game<'_>, creature: u32, item: u32) -> bool {
    if !crate::game::combat::is_creature(game.world, creature) {
        return false;
    }
    let Some(i) = game.world.item(item) else {
        return false;
    };
    let (damaged, ability, base, material) = (i.damaged, i.ability, i.base_item, i.material);
    // Only the one value is no ability here (`CMP EAX, 0x30D40` at 0x006AE916): any other, a negative one too, is held
    // by the lock.
    if damaged != 0 || (ability != NO_ITEM_ABILITY && quickbar_locked_out(game.world, creature)) {
        return false;
    }
    let d = game.tables;
    if !ignores_requirements(d, &i.props.properties)
        && !requirements(game.world, d, Some(creature), base, material).all(|(_, _, met)| met)
    {
        return false;
    }
    for property in restrictions(game.world, d, item).iter() {
        if item_restriction_answer(game, creature, item, property) == 0 {
            return false;
        }
    }
    // The tail: a slot the creature can equip it in, then a stack not used in full by others (0x006AEB7C).
    let tag = game.world.get(creature).map_or("", |o| o.tag.as_str());
    let item_slots = bitm_base::equippable_slots(d, base);
    slot_fits(d, tag, item_slots)
        && game
            .world
            .item(item)
            .is_some_and(|i| stack_free_to(i.stack, &i.reservations, creature))
}

/// `GuiFSCommand::CreatureCanUseItem` 0x00715180, the interface's "<creature> <item>": [`can_use_item`], the number
/// 1 or 0 the movie gets back (type 3, the byte widened, 0x0071527D..0x00715297). Both ids come in turn from one wide
/// stringstream's `operator>>` ([`read_unsigned`], 0x00715230 and 0x00715246), each preset 0xFFFFFFFF (0x00715228 and
/// 0x0071523E), which `operator>>` leaves as it is when it finds no number: 0xFFFFFFFF is no object, so no answer. The
/// creature is any object of the world of type creature (`CClientExoApp::GetCreatureById` 0x005D58C0), the item any of
/// type item (`GetItemById` 0x005D5870, which asks the type byte alone, 0x005D589F); either missing, no answer
/// (0x0071526F, 0x00715273).
pub fn creature_can_use_item(game: &mut Game<'_>, args: &str) -> Option<bool> {
    let mut rest = args;
    let creature = read_unsigned(&mut rest)?;
    let item = read_unsigned(&mut rest)?;
    let is = |id: u32, kind: ObjectType| game.world.get(id).is_some_and(|o| o.kind == kind);
    (is(creature, ObjectType::Creature) && is(item, ObjectType::Item)).then(|| can_use_item(game, creature, item))
}

/// "Requires", the head of a requirement's line (the string id at 0x00715543).
pub const REQUIRES: i32 = 0x5213A;
/// The line `GetItemRequirements` ends with for a creature that has no slot the item goes in (the wide string at
/// 0x00B16B08, appended at 0x00715BD6).
pub const CANNOT_EQUIP_ON_CREATURE: &str = "0;CANNOT_EQUIP_ON_CREATURE;";

/// `GuiFSCommand::GetItemRequirements` 0x00715440's ids: the item, then the creature, each read in turn from one wide
/// stream by `operator>>(unsigned int&)` ([`read_unsigned`], 0x00715518 and 0x0071552D) and preset 0xFFFFFFFF
/// (0x00715501), no object, where it reads nothing; after a failed read the stream reads nothing more.
pub fn get_item_requirements_ids(args: &str) -> (u32, u32) {
    let mut rest = args;
    let item = read_unsigned(&mut rest);
    let creature = item.and_then(|_| read_unsigned(&mut rest));
    (item.unwrap_or(u32::MAX), creature.unwrap_or(u32::MAX))
}

/// `GuiFSCommand::GetItemRequirements` (0x00715440): the answer for an item, `<ok>;<text>;` for each line.
///
/// Unless the item ignores requirements (0x00755E50), each of its base item's requirements with a property
/// (0x0071562E), as [`item_requirement`] gives it for the creature: "Requires" (0x5213A), ": ", the value truncated
/// (0x00715652), then where there is a `properties` table (0x007156A7) " " and the property's name, or " ?(" its `Stat`
/// ")" with none; its ok 1 with no creature, else [`meets_item_requirement`]. Then each property of `IPType`
/// [`RESTRICTION`] (0x00715949): its name, or "?(" its label ")"; its ok 1 with no creature (0x00715AB5), else the
/// script's. Last, for a creature, an item with equippable slots none of which it has ([`slot_fits`],
/// 0x00715BB7..0x00715BE2) adds [`CANNOT_EQUIP_ON_CREATURE`]. No item (`GetItemById` 0x005D5870 none, 0x007155D8) is
/// the empty answer.
pub fn get_item_requirements(game: &mut Game<'_>, item: u32, creature: u32) -> String {
    // Inventory rows disappear when the screen closes. Quickbar tooltips still name
    // the same world item, just as GetItemById (0x005D5870) does.
    let Some(i) = game.world.item(item) else {
        return String::new();
    };
    let d = game.tables;
    let (base, material) = (i.base_item, i.material);
    let creature = crate::game::combat::is_creature(game.world, creature).then_some(creature);
    let mut out = String::new();
    if !ignores_requirements(d, &i.props.properties) {
        let names = properties::present(d);
        let requires = d.string(REQUIRES).unwrap_or_default();
        for (property, value, ok) in requirements(game.world, d, creature, base, material) {
            if property == 0 {
                continue;
            }
            let _ = write!(out, "{};{requires}: {}", u8::from(ok), value as i32);
            if names {
                let _ = match properties::name_lower_str_id(d, property) {
                    0 => write!(out, " ?({})", properties::stat(d, property)),
                    name => write!(out, " {}", d.string(name).unwrap_or_default()),
                };
            }
            out.push(';');
        }
    }
    if itemprps::present(d) {
        for property in restrictions(game.world, d, item).iter() {
            let ok = creature.is_none_or(|id| meets_item_property_condition(game, id, item, property));
            let _ = match itemprps::name_str_id(d, property) {
                0 => write!(out, "{};?({});", u8::from(ok), itemprps::label(d, property)),
                name => write!(out, "{};{};", u8::from(ok), d.string(name).unwrap_or_default()),
            };
        }
    }
    if let Some(c) = creature.and_then(|id| game.world.get(id))
        && !slot_fits(d, &c.tag, bitm_base::equippable_slots(d, base))
    {
        out += CANNOT_EQUIP_ON_CREATURE;
    }
    out
}

/// A creature's place held for an item's use, at the pending step of an item ability
/// (`CSSubActionHandler::UseAbilityPending` 0x007A8600, 0x007A8715..0x007A8790): the item must be the creature's own,
/// or the party's where the creature is active in the party; and the stack not used in full by others, or the creature
/// already among them; then the place is made if it is not there (`CCItem::AddReservationIfAbsent` 0x007A83C0). False
/// fails the use (-1).
pub(crate) fn reserve_for_use(world: &mut World, creature: u32, item: u32) -> bool {
    let Some(i) = world.item(item) else {
        return true;
    };
    let owned = i.owner == creature || (i.owner == world.party() && membership::in_party(world, creature));
    if !owned || !stack_free_to(i.stack, &i.reservations, creature) {
        return false;
    }
    if let Some(i) = world.item_mut(item)
        && !i.reservations.contains(&creature)
    {
        i.reservations.push(creature);
    }
    true
}

/// A creature's place let go (`Core::VectorRemoveValue` on +0x6EC, which the exe's `CCItem::AddReservation` 0x006AEC10
/// is, named for the opposite): at the end of an item ability's use (`Commands::UseAbilityEnd` 0x00746BA0, 0x00746CDE),
/// and where its impact is raised (`CCCreature::RaiseAbilityImpact` 0x006AF600; the direct use's, 0x007A77F1).
pub(crate) fn release_for_use(world: &mut World, creature: u32, item: u32) {
    if item != OBJECT_INVALID
        && let Some(i) = world.item_mut(item)
    {
        i.reservations.retain(|c| *c != creature);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::item_restriction_answer;
    use crate::math::Vec3;
    use crate::scripting::commands::names::SET_CAN_USE_ITEM;
    use crate::scripting::contract_tests::{Book, action, i};
    use crate::scripting::delivery::ScriptHost;
    use crate::scripting::event_types::item_ontest_usable;
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::{Op, Script};
    use crate::tables::{engineevents, itemprps};
    use crate::test_support::{TableRows, world};
    use crate::world::game::Data;
    use crate::world::state::object::ObjectType;

    /// `CCCreature::MeetsItemPropertyCondition` (`0x006ACF60`) and `ForScript_CanUseItem` (`0x006AE8B0`) call
    /// `DeliverNamedEvent` directly: even when `game.scripts` is `None` (`with_installed_tables`), the restriction
    /// runs `ConditionScript` via the installed `ScriptHost` without consulting `engineevents.gda`.
    #[test]
    fn item_restriction_answer_uses_script_host_bypassing_engineevents() {
        struct TestHost {
            scripts: HashMap<String, Arc<Script>>,
            tables: TableRows,
        }

        impl ScriptHost for TestHost {
            fn with(&self, run: &mut dyn FnMut(&mut dyn Scripts, &dyn Data)) {
                let mut book = Book(self.scripts.clone());
                run(&mut book, &self.tables);
            }
        }

        const PROP: i32 = 500;
        let (mut w, area) = world();
        let hero = w.hero();
        let item = w.add(ObjectType::Item, "sword", "sword", area, Vec3::ZERO);

        let book = Book::default()
            .with(
                "cond_500",
                vec![i(1), Op::SelfObject, action(SET_CAN_USE_ITEM, 2), Op::Retn],
            )
            .with("engine_override", vec![Op::Retn]);
        let tables = TableRows::default()
            .text(itemprps::ID, "ConditionScript", PROP, "cond_500")
            .text(engineevents::ID, "Script", item_ontest_usable::KIND, "engine_override");
        w.set_script_host(Arc::new(TestHost {
            scripts: book.0,
            tables,
        }));

        let answer = w.with_installed_tables(|game| item_restriction_answer(game, hero, item, PROP));
        assert_eq!(answer, 1);
    }
}
