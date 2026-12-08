use crate::math::Vec3;
use crate::scripting::commands::names::{IS_IN_AOE, IS_IN_TRIGGER, IS_PERCEIVING};
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::test_support::{call, creature, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// IsInTrigger (`ScriptCommand::INTRIGGER` 0x0066DA90) of `o` and `trigger`, the object then the trigger as the
/// script gives them (StackPopObject at 0x0066DA9D, then at 0x0066DABC): the int it pushes (StackPushInteger at
/// 0x0066DAF9, one int on both paths).
fn in_trigger(w: &mut World, o: u32, trigger: u32) -> Vec<Value> {
    let hero = w.hero();
    call(w, hero, IS_IN_TRIGGER, &[O(o), O(trigger)])
}

/// 0x0066DA9D then 0x0066DABC: the object is the cell on top, the trigger under it; asked the other way round, the
/// trigger is no creature and answers 0.
#[test]
fn is_in_trigger_0x0066da90_pops_the_object_then_the_trigger() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let t = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    w.creature_data_mut(c).regions.push(t);
    assert_eq!(in_trigger(&mut w, c, t), [I(1)]);
    assert_eq!(in_trigger(&mut w, t, c), [I(0)]);
}

/// `Core::VectorContains` (0x008663A0, at 0x0066DAEA) over the creature's +0xBA8 as it stands: 0 before the trigger
/// is listed, 1 while it is, 0 once it is taken out.
#[test]
fn is_in_trigger_0x0066da90_answers_the_creatures_trigger_list() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let t = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    let other = w.add(ObjectType::Trigger, "u", "u", area, Vec3::ZERO);
    assert_eq!(in_trigger(&mut w, c, t), [I(0)]);
    w.creature_data_mut(c).regions.extend([other, t]);
    assert_eq!(in_trigger(&mut w, c, t), [I(1)]);
    w.creature_data_mut(c).regions.retain(|&r| r != t);
    assert_eq!(in_trigger(&mut w, c, t), [I(0)]);
    assert_eq!(in_trigger(&mut w, c, other), [I(1)]);
}

/// The id is not looked up (no `GetObjectById` of it): an area of effect listed answers 1 as a trigger does, an id
/// of nothing listed answers 1 too, and one not listed 0.
#[test]
fn is_in_trigger_0x0066da90_any_listed_id_is_in() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let aoe = w.add(ObjectType::AreaOfEffect, "a", "a", area, Vec3::ZERO);
    let gone = 0x7FFF_0000;
    w.creature_data_mut(c).regions.extend([aoe, gone]);
    assert_eq!(in_trigger(&mut w, c, aoe), [I(1)]);
    assert_eq!(in_trigger(&mut w, c, gone), [I(1)]);
    assert_eq!(in_trigger(&mut w, c, 0x7FFF_0001), [I(0)]);
}

/// `GetCreatureById` (0x005D58C0) null, the `JZ` at 0x0066DAD9: a placeable, a trigger, an area, the module, the
/// party and an id of nothing answer 0, whatever they hold.
#[test]
fn is_in_trigger_0x0066da90_anything_not_a_creature_is_in_none() {
    let (mut w, area) = world();
    let t = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for o in [p, t, area, w.module(), w.party(), 0x7FFF_0000, OBJECT_INVALID] {
        assert_eq!(in_trigger(&mut w, o, t), [I(0)], "{o}");
    }
}

/// `ScriptCommand::IsPerceivingOrInAOE` (0x0066E040) as `command` (IsPerceiving or IsInAOE) of `o` and `other`, the
/// creature then the other id as the script gives them (StackPopObject at 0x0066E051, then at 0x0066E071): the int
/// it pushes (StackPushInteger at 0x0066E0C4 on every path).
fn perceiving_or_in_aoe(w: &mut World, command: u16, o: u32, other: u32) -> Vec<Value> {
    let hero = w.hero();
    call(w, hero, command, &[O(o), O(other)])
}

/// The two commands the handler serves: the one 0xAA names (the `CMP` at 0x0066E08E) and IsInAOE.
const PERCEIVING_OR_IN_AOE: [u16; 2] = [IS_PERCEIVING, IS_IN_AOE];

/// 0x0066E051 then 0x0066E071: the creature is the cell on top, the other id under it; asked the other way round,
/// the other creature's own (empty) lists are read.
#[test]
fn is_perceiving_or_in_aoe_0x0066e040_pops_the_creature_then_the_other() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let b = creature(&mut w, area, 0, Vec3::ZERO);
    w.creature_data_mut(c).perception.insert(b);
    w.creature_data_mut(c).regions.push(b);
    for command in PERCEIVING_OR_IN_AOE {
        assert_eq!(perceiving_or_in_aoe(&mut w, command, c, b), [I(1)], "{command}");
        assert_eq!(perceiving_or_in_aoe(&mut w, command, b, c), [I(0)], "{command}");
    }
}

/// IsPerceiving (0xAA): `std::set::Contains` (0x008704D0, at 0x0066E0AB) over the creature's perceived set (+0xC18)
/// as it stands: 0 before the other is in it, 1 while it is, 0 once it is out. The other id is looked up in the set
/// alone (no `GetCreatureById` of it): an id listed answers 1 though it is a placeable or names nothing.
#[test]
fn is_perceiving_or_in_aoe_0x0066e040_is_perceiving_reads_the_perceived_set() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let b = creature(&mut w, area, 0, Vec3::ZERO);
    let d = creature(&mut w, area, 0, Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let gone = 0x7FFF_0000;
    assert_eq!(perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, b), [I(0)]);
    w.creature_data_mut(c).perception.extend([b, d, p, gone]);
    assert_eq!(perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, b), [I(1)]);
    w.creature_data_mut(c).perception.remove(b);
    for (other, answer) in [(b, 0), (d, 1), (p, 1), (gone, 1), (0x7FFF_0001, 0)] {
        assert_eq!(
            perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, other),
            [I(answer)],
            "{other}"
        );
    }
}

/// The `JNZ` at 0x0066E09A: IsInAOE reads the trigger and area-of-effect list (+0xBA8, `IsInsideTriggerOrAOE`
/// 0x006AE2B0), IsPerceiving the perceived set; an id in one list only is in for its own command alone.
#[test]
fn is_perceiving_or_in_aoe_0x0066e040_each_command_reads_its_own_list() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let aoe = w.add(ObjectType::AreaOfEffect, "a", "a", area, Vec3::ZERO);
    let seen = creature(&mut w, area, 0, Vec3::ZERO);
    w.creature_data_mut(c).regions.push(aoe);
    w.creature_data_mut(c).perception.insert(seen);
    assert_eq!(perceiving_or_in_aoe(&mut w, IS_IN_AOE, c, aoe), [I(1)]);
    assert_eq!(perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, aoe), [I(0)]);
    assert_eq!(perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, seen), [I(1)]);
    assert_eq!(perceiving_or_in_aoe(&mut w, IS_IN_AOE, c, seen), [I(0)]);
}

/// IsInAOE (the `JNZ` at 0x0066E09A into `IsInsideTriggerOrAOE` 0x006AE2B0): the creature's +0xBA8 list as it
/// stands, 0 before the id is in it, 1 while it is, 0 once it is out; the id is not looked up, so one naming
/// nothing is in too.
#[test]
fn is_perceiving_or_in_aoe_0x0066e040_is_in_aoe_reads_the_trigger_and_aoe_list() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let aoe = w.add(ObjectType::AreaOfEffect, "a", "a", area, Vec3::ZERO);
    let nothing = 0x7FFF_0000;
    assert_eq!(perceiving_or_in_aoe(&mut w, IS_IN_AOE, c, aoe), [I(0)]);
    w.creature_data_mut(c).regions.extend([aoe, nothing]);
    assert_eq!(perceiving_or_in_aoe(&mut w, IS_IN_AOE, c, aoe), [I(1)]);
    assert_eq!(perceiving_or_in_aoe(&mut w, IS_IN_AOE, c, nothing), [I(1)]);
    w.creature_data_mut(c).regions.retain(|&x| x != aoe);
    assert_eq!(perceiving_or_in_aoe(&mut w, IS_IN_AOE, c, aoe), [I(0)]);
}

/// `GetCreatureById` (0x005D58C0) null, the `JZ` at 0x0066E08C: for either command a placeable, an area, the
/// module, the party and an id of nothing answer 0, whatever their lists hold.
#[test]
fn is_perceiving_or_in_aoe_0x0066e040_anything_not_a_creature_answers_0() {
    let (mut w, area) = world();
    let b = creature(&mut w, area, 0, Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for command in PERCEIVING_OR_IN_AOE {
        for o in [p, area, w.module(), w.party(), 0x7FFF_0000, OBJECT_INVALID] {
            assert_eq!(perceiving_or_in_aoe(&mut w, command, o, b), [I(0)], "{command} {o}");
        }
    }
}
