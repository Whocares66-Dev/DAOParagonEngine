//! Contracts of script commands the Scripting sweep's second batch ported (sweep-scripting), through the script machine's
//! public entry point. A file apart from scripts.rs, party.rs and the rest, which the first batch's tests also append to.

mod common;

use common::{call, creature, events, world};
use paragon_core::Value::{Float as F, Int as I, Object as O, String as S};
use paragon_core::script_commands::{
    ADD_NON_PARTY_FOLLOWER, DELAY_EVENT, EFFECT as EFFECT_COMMAND, EVENT as EVENT_COMMAND, GET_AI_LEVEL,
    GET_ARRAY_SIZE, GET_COMMAND_BY_INDEX, GET_COMMAND_IS_PLAYER_ISSUED, GET_EFFECT_CREATOR, GET_EVENT_LOCATION,
    GET_FACING_FROM_LOCATION, GET_M2DA_FLOAT, GET_M2DA_INT, GET_M2DA_STRING, GET_OBJECT_TYPE, GET_RES_REF,
    REMOVE_NON_PARTY_FOLLOWER, SET_CREATURE_GENDER, SET_GAME_COMPLETION_PERCENTAGE, SPAWN_BODY_BAG, SWITCH_WEAPON_SET,
};
use paragon_core::{
    CommandData, Data, Functions, Machine, OBJECT_INVALID, ObjectType, Op, Script, WAIT, World, queue_player_command,
};
use std::sync::Arc;

fn s(t: &str) -> paragon_core::Value {
    S(Arc::from(t))
}

/// A 2DA host that answers only a lookup with no file name.
struct Unnamed;

impl Data for Unnamed {
    fn m2da_int(&self, _: i32, _: &str, _: i32, file: &str) -> Option<i32> {
        file.is_empty().then_some(7)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, file: &str) -> Option<f32> {
        file.is_empty().then_some(2.5)
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, file: &str) -> Option<String> {
        file.is_empty().then(|| "x".to_string())
    }
    fn ini_value(&self, _: &str, _: &str) -> Option<String> {
        None
    }
}

/// A script command called with fewer arguments than script.ldf declares, over a host that has tables.
fn call_with_data(w: &mut World, command: u16, args: &[paragon_core::Value]) -> Vec<paragon_core::Value> {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut f = Functions::new(w);
    f.data = Some(&Unnamed);
    machine.run(&script, &mut f).unwrap();
    machine.stack().to_vec()
}

/// `RemoveNonPartyFollower` (0x00631E00, command 352): an id in the list leaves it and has UpdateAILevel run (0x00631E60); an
/// id not in the list does nothing at all (0x00631E19).
#[test]
fn remove_non_party_follower_0x00631e00_acts_only_on_a_listed_id() {
    let (mut w, area) = world();
    let hero = w.hero();
    let listed = creature(&mut w, area, 0, [3.0, 0.0, 0.0]);
    let other = creature(&mut w, area, 0, [4.0, 0.0, 0.0]);
    assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(listed)]), [I(1)]);
    let before = w.get(other).unwrap().state.clone();
    call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(other)]);
    assert_eq!(w.get(other).unwrap().state, before, "not in the list: no effect");
    assert_eq!(w.party_state.non_party, [listed]);
    call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(listed)]);
    assert!(w.party_state.non_party.is_empty());
}

/// `DelayEvent` (0x00657F30, command 128): an object id that is not a live game object queues nothing (0x00657FFA).
#[test]
fn delay_event_0x00657f30_drops_an_event_for_no_object() {
    let (mut w, _) = world();
    let hero = w.hero();
    let event = call(&mut w, hero, EVENT_COMMAND, &[I(5)])[0].clone();
    call(
        &mut w,
        hero,
        DELAY_EVENT,
        &[F(0.0), O(OBJECT_INVALID), event.clone(), s("")],
    );
    assert!(events(&mut w).is_empty());
    call(&mut w, hero, DELAY_EVENT, &[F(0.0), O(hero), event, s("")]);
    assert_eq!(events(&mut w).len(), 1);
}

/// `Effect` (0x0065C460, command 19): the effect's creator is the caller where it is a game object, else -1 (0x0065C510);
/// GetEffectCreator is command 612.
#[test]
fn effect_0x0065c460_takes_its_creator_from_a_caller_that_exists() {
    let (mut w, _) = world();
    let hero = w.hero();
    let e = call(&mut w, hero, EFFECT_COMMAND, &[I(1)])[0].clone();
    assert_eq!(call(&mut w, hero, GET_EFFECT_CREATOR, &[e]), [O(hero)]);
    let e = call(&mut w, 0x12345, EFFECT_COMMAND, &[I(1)])[0].clone();
    assert_eq!(call(&mut w, hero, GET_EFFECT_CREATOR, &[e]), [O(OBJECT_INVALID)]);
}

/// `GetObjectType` (0x00659470, command 207) and `GetResRef` (0x006594E0, command 208): the party is not found by the object
/// array, so type 0 and no resref.
#[test]
fn get_object_type_0x00659470_does_not_find_the_party() {
    let (mut w, _) = world();
    let hero = w.hero();
    let party = w.party();
    assert_eq!(call(&mut w, hero, GET_OBJECT_TYPE, &[O(party)]), [I(0)]);
    assert_eq!(call(&mut w, hero, GET_RES_REF, &[O(party)]), [s("")]);
    assert_ne!(call(&mut w, hero, GET_OBJECT_TYPE, &[O(hero)]), [I(0)]);
}

/// `SwitchWeaponSet` (0x0065CCC0, command 273): a set below the count is switched to, -1 is the other of the two, any other
/// number changes nothing (0x0065CCFF).
#[test]
fn switch_weapon_set_0x0065ccc0_ignores_a_set_out_of_range() {
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, [3.0, 0.0, 0.0]);
    let set = |w: &World| w.get(c).unwrap().state.get("weapon_set").copied().unwrap_or(0);
    call(&mut w, hero, SWITCH_WEAPON_SET, &[O(c), I(2)]);
    assert_eq!(set(&w), 0);
    call(&mut w, hero, SWITCH_WEAPON_SET, &[O(c), I(-5)]);
    assert_eq!(set(&w), 0);
    call(&mut w, hero, SWITCH_WEAPON_SET, &[O(c), I(-1)]);
    assert_eq!(set(&w), 1);
    call(&mut w, hero, SWITCH_WEAPON_SET, &[O(c), I(0)]);
    assert_eq!(set(&w), 0);
}

/// `GetArraySize` (0x006608F0, command 708): a value that is not an array has size 0 (0x006609AD).
#[test]
fn get_array_size_0x006608f0_answers_0_for_a_non_array() {
    let (mut w, _) = world();
    let hero = w.hero();
    assert_eq!(call(&mut w, hero, GET_ARRAY_SIZE, &[I(3)]), [I(0)]);
}

/// `SetCreatureGender` (0x0065A470, command 264): the stored gender is 1 where the number is not 1 to 3 (0x0065A554).
#[test]
fn set_creature_gender_0x0065a470_stores_1_for_a_number_out_of_range() {
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, [3.0, 0.0, 0.0]);
    call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(9)]);
    assert_eq!(w.get(c).unwrap().state.get("gender"), Some(&1));
    call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(2)]);
    assert_eq!(w.get(c).unwrap().state.get("gender"), Some(&2));
    call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(0)]);
    assert_eq!(w.get(c).unwrap().state.get("gender"), Some(&1));
}

/// `SetGameCompletionPercentage` (0x0073BF80, command 844): a NaN is 0 (0x0073BF8D); the rest is clamped to 0..100.
#[test]
fn set_game_completion_percentage_0x0073bf80_takes_nan_as_0() {
    let (mut w, _) = world();
    let hero = w.hero();
    call(&mut w, hero, SET_GAME_COMPLETION_PERCENTAGE, &[F(f32::NAN)]);
    assert_eq!(w.interface.completion, 0.0);
    call(&mut w, hero, SET_GAME_COMPLETION_PERCENTAGE, &[F(150.0)]);
    assert_eq!(w.interface.completion, 100.0);
}

/// `GetCommandIsPlayerIssued` (0x00651090, command 628): the command's player flag, which `QueuePlayerCommand` sets (0x0073D060).
#[test]
fn get_command_is_player_issued_0x00651090_reads_the_commands_flag() {
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, [3.0, 0.0, 0.0]);
    let order = CommandData {
        kind: WAIT,
        ..CommandData::default()
    };
    assert!(queue_player_command(&mut Functions::new(&mut w), c, order, false));
    let current = call(&mut w, hero, GET_COMMAND_BY_INDEX, &[O(c), I(0)])[0].clone();
    assert_eq!(call(&mut w, hero, GET_COMMAND_IS_PLAYER_ISSUED, &[current]), [I(1)]);
}

/// `GetAILevel` (0x00659DE0, command 221): -1 where no object is found (0x00659E08).
#[test]
fn get_ai_level_0x00659de0_answers_minus_1_for_no_object() {
    let (mut w, _) = world();
    let hero = w.hero();
    assert_eq!(call(&mut w, hero, GET_AI_LEVEL, &[O(0x12345)]), [I(-1)]);
}

/// `GetEventLocation` (0x00658470, command 131): the event's orientation is the empty one, which `GetFacingFromLocation`
/// (command 463) reads back as -90 (0x00658577).
#[test]
fn get_event_location_0x00658470_gives_the_empty_orientation() {
    let (mut w, _) = world();
    let hero = w.hero();
    let event = call(&mut w, hero, EVENT_COMMAND, &[I(5)])[0].clone();
    let location = call(&mut w, hero, GET_EVENT_LOCATION, &[event, I(0)])[0].clone();
    assert_eq!(call(&mut w, hero, GET_FACING_FROM_LOCATION, &[location]), [F(-90.0)]);
}

/// `GetM2DAInt`, `GetM2DAFloat`, `GetM2DAString` (0x006544F0, 0x006547C0, 0x00653EF0): the file name is popped only for more
/// than 3 arguments, else it is empty (`CMP argc,3 / JLE`), and the call with the short count runs; SpawnBodyBag's bForce
/// likewise for more than 1 (0x0065E3D6).
#[test]
fn get_m2da_0x006544f0_takes_an_empty_file_name_from_a_short_call() {
    let (mut w, area) = world();
    assert_eq!(call_with_data(&mut w, GET_M2DA_INT, &[I(1), s("A"), I(2)]), [I(7)]);
    assert_eq!(call_with_data(&mut w, GET_M2DA_FLOAT, &[I(1), s("A"), I(2)]), [F(2.5)]);
    assert_eq!(call_with_data(&mut w, GET_M2DA_STRING, &[I(1), s("A"), I(2)]), [s("x")]);
    assert_eq!(
        call_with_data(&mut w, GET_M2DA_INT, &[I(1), s("A"), I(2), s("named")]),
        [I(0)]
    );
    let c = w.add(ObjectType::Creature, "c", "c", area, [1.0, 0.0, 0.0]);
    let hero = w.hero();
    assert!(call(&mut w, hero, SPAWN_BODY_BAG, &[O(c)]).is_empty());
}
