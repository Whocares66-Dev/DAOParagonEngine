//! The script commands whose handlers pop an argument only where the call's count carries it, and the rules the sweep found
//! beside them: GetTeam, CommandDeathBlow, SetCommandObject, GetCreaturesInMeleeRing, GetNearestObjectToLocation,
//! GetItemsInInventory, GetObjectsInArea and GetAbilityList.

mod common;

use common::{call, creature, world};
use paragon_core::Value::{self, Float as F, Int as I, Object as O};
use paragon_core::{Functions, Machine, Op, Script};
use std::sync::Arc;

const OBJECT_TYPE_CREATURE: i32 = 32;
const OBJECT_INVALID_ID: u32 = paragon_core::OBJECT_INVALID;
const TEAM: i32 = 7;
const GET_TEAM: u16 = 808;
const COMMAND_DEATH_BLOW: u16 = 246;
const SET_COMMAND_OBJECT: u16 = 551;
const GET_COMMAND_OBJECT: u16 = 550;
const GET_CREATURES_IN_MELEE_RING: u16 = 205;
const GET_ITEMS_IN_INVENTORY: u16 = 180;
const GET_OBJECTS_IN_AREA: u16 = 707;
const GET_ABILITY_LIST: u16 = 859;
const VECTOR: u16 = 41;
const LOCATION: u16 = 454;
const GET_NEAREST_OBJECT_TO_LOCATION: u16 = 434;

fn ids(v: &[Value]) -> Vec<u32> {
    match v {
        [Value::Array(_, items)] => items
            .iter()
            .map(|i| if let O(o) = i { *o } else { panic!("not an object") })
            .collect(),
        other => panic!("not one array: {other:?}"),
    }
}

/// GetTeam 0x0066E570: the type is popped only for more than 1 argument (0x0066E5D6), else creature, and only the module's
/// current area's team is listed (0x0066E638 CurrentArea, CCArea::GetTeam).
#[test]
fn get_team_0x0066e570_defaults_to_creatures_in_the_current_area() {
    let (mut w, area) = world();
    let other = w.add(paragon_core::ObjectType::Area, "b", "b", w.module(), [0.0; 3]);
    let here = creature(&mut w, area, 0, [0.0; 3]);
    let there = creature(&mut w, other, 0, [0.0; 3]);
    for c in [here, there] {
        w.get_mut(c).unwrap().state.insert("team", TEAM);
    }
    let hero = w.hero();
    assert_eq!(ids(&call(&mut w, hero, GET_TEAM, &[I(TEAM)])), [here]);
    assert_eq!(
        ids(&call(&mut w, hero, GET_TEAM, &[I(TEAM), I(OBJECT_TYPE_CREATURE)])),
        [here]
    );
}

/// CommandDeathBlow 0x0066E860: a third argument is an object that replaces the target (0x0066E8DF).
#[test]
fn command_death_blow_0x0066e860_pops_the_optional_replacing_target() {
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, [0.0; 3]);
    let b = creature(&mut w, area, 0, [0.0; 3]);
    let hero = w.hero();
    let got = call(&mut w, hero, COMMAND_DEATH_BLOW, &[O(a), I(1), O(b)]);
    assert_eq!(got.len(), 1, "the command alone is left");
    let target = call(&mut w, hero, GET_COMMAND_OBJECT, &[got[0].clone(), I(0)]);
    assert_eq!(target, [O(b)]);
}

/// SetCommandObject 0x0066EFC0: a negative index clears the objects and returns the command (0x0066F03D).
#[test]
fn set_command_object_0x0066efc0_negative_index_clears_and_returns_the_command() {
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, [0.0; 3]);
    let hero = w.hero();
    let cmd = call(&mut w, hero, COMMAND_DEATH_BLOW, &[O(a), I(0)]).remove(0);
    let back = call(&mut w, hero, SET_COMMAND_OBJECT, &[cmd, O(a), I(-1)]).remove(0);
    assert!(matches!(back, Value::Engine(_)), "the command is returned");
    assert_eq!(
        call(&mut w, hero, GET_COMMAND_OBJECT, &[back, I(0)]),
        [O(OBJECT_INVALID_ID)]
    );
}

/// GetCreaturesInMeleeRing 0x006712F0: the ring is popped for more than 4 arguments alone (0x006713A1), and the hostile
/// filter runs for a flag of exactly 1 (0x0067143E).
#[test]
fn get_creatures_in_melee_ring_0x006712f0_ring_is_optional() {
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, [0.0; 3]);
    let got = call(&mut w, a, GET_CREATURES_IN_MELEE_RING, &[O(a), F(0.0), F(360.0), I(2)]);
    assert!(matches!(got.as_slice(), [Value::Array(_, _)]));
}

/// GetItemsInInventory 0x00672410: bIgnorePlotItems is popped for more than 4 arguments alone (0x006724F7).
#[test]
fn get_items_in_inventory_0x00672410_plot_flag_is_optional() {
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, [0.0; 3]);
    let got = call(
        &mut w,
        a,
        GET_ITEMS_IN_INVENTORY,
        &[O(a), I(0), I(0), Value::String(Arc::from(""))],
    );
    assert!(matches!(got.as_slice(), [Value::Array(_, _)]));
}

/// GetObjectsInArea 0x00672CC0: the tag is popped for more than 1 argument alone (0x00672D3A).
#[test]
fn get_objects_in_area_0x00672cc0_tag_is_optional() {
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, [0.0; 3]);
    let got = call(&mut w, a, GET_OBJECTS_IN_AREA, &[O(area)]);
    assert!(ids(&got).contains(&a));
}

/// GetNearestObjectToLocation 0x00671510: a count of 0 is 1, and the ids are cut to the count (0x006716AB, 0x00671845).
#[test]
fn get_nearest_object_to_location_0x00671510_count_is_at_least_one_and_cuts() {
    let (mut w, area) = world();
    for x in [1.0, 2.0, 3.0] {
        creature(&mut w, area, 0, [x, 0.0, 0.0]);
    }
    let hero = w.hero();
    for count in [0, 1] {
        // Vector, then Location(area, vector, 0.0), then the command, in one script: the handles live in its stack.
        let ops = vec![
            Op::Const(I(count)),
            Op::Const(I(OBJECT_TYPE_CREATURE)),
            Op::Const(F(0.0)),
            Op::Const(F(0.0)),
            Op::Const(F(0.0)),
            Op::Const(F(0.0)),
            Op::Action {
                command: VECTOR,
                args: 3,
            },
            Op::Const(O(area)),
            Op::Action {
                command: LOCATION,
                args: 3,
            },
            Op::Action {
                command: GET_NEAREST_OBJECT_TO_LOCATION,
                args: 3,
            },
            Op::Retn,
        ];
        let mut machine = Machine::default();
        machine.caller = hero;
        machine
            .run(&Arc::new(Script::assemble("test", ops)), &mut Functions::new(&mut w))
            .unwrap();
        let got = machine.stack().to_vec();
        assert_eq!(ids(&got).len(), 1, "count {count}");
    }
}

/// GetAbilityList 0x00673080: a creature without party data (GetStats 0, 0x00673144) gives an empty list.
#[test]
fn get_ability_list_0x00673080_needs_party_data() {
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, [0.0; 3]);
    w.get_mut(a).unwrap().abilities.extend([10]);
    let got = call(&mut w, a, GET_ABILITY_LIST, &[O(a), I(0), I(0)]);
    assert!(matches!(got.as_slice(), [Value::Array(_, items)] if items.is_empty()));
}
