use crate::game::effects::EffectData;
use crate::game::effects::script_commands::{effect_value, null_effect};
use crate::scripting::commands::names::{
    GET_EFFECT_ABILITY_ID, GET_EFFECT_ANIMATION, GET_EFFECT_CREATOR, GET_EFFECT_DURATION_TYPE, GET_EFFECT_FLAGS,
    GET_EFFECT_ID, GET_EFFECT_TYPE,
};
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::{call, world};
use crate::world::World;

/// The seven getters the handler serves.
const GETTERS: [u16; 7] = [
    GET_EFFECT_TYPE,
    GET_EFFECT_FLAGS,
    GET_EFFECT_ANIMATION,
    GET_EFFECT_DURATION_TYPE,
    GET_EFFECT_CREATOR,
    GET_EFFECT_ID,
    GET_EFFECT_ABILITY_ID,
];

/// An effect each of whose fields holds its own value.
fn effect() -> EffectData {
    EffectData {
        kind: 11,
        flags: 22,
        animation: 33,
        duration_type: 2,
        creator: 55,
        id: 66,
        ability: 77,
        ..EffectData::default()
    }
}

/// The getter run on `v`: the whole stack it leaves.
fn ask(w: &mut World, command: u16, v: Value) -> Vec<Value> {
    let hero = w.hero();
    call(w, hero, command, &[v])
}

/// 0x0065C27D: the effect popped, one value pushed, for each getter. The jump table at 0x0065C2B0: type +0x24,
/// flags +0x3C, animation +0x34, duration type +0x28, creator +0x40, id +0x20, ability +0x44, each getter its
/// own; `CMP ESI,0x264` at 0x0065C2E2: GetEffectCreator alone pushes an object (0x0065C2FE), the rest an int
/// (0x0065C2EC).
#[test]
fn get_effect_property_0x0065c270_each_getter_reads_its_own_field() {
    let (mut w, _) = world();
    let want = [I(11), I(22), I(33), I(2), O(55), I(66), I(77)];
    for (command, value) in GETTERS.into_iter().zip(want) {
        assert_eq!(ask(&mut w, command, effect_value(effect())), [value], "{command}");
    }
}

/// A null effect (`JZ` at 0x0065C29C) pushes the `OR EAX,-1` default (0x0065C292): -1, OBJECT_INVALID for the
/// creator.
#[test]
fn get_effect_property_0x0065c270_a_null_effect_gives_minus_one() {
    let (mut w, _) = world();
    for command in GETTERS {
        let want = if command == GET_EFFECT_CREATOR {
            O(OBJECT_INVALID)
        } else {
            I(-1)
        };
        assert_eq!(ask(&mut w, command, null_effect()), [want], "{command}");
    }
}
