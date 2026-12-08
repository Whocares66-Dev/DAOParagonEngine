use crate::game::effects::EffectData;
use crate::game::effects::script_commands::{effect_value, null_effect};
use crate::scripting::commands::effects::tests_support::{effect_of, one_effect};
use crate::scripting::commands::names::{
    GET_EFFECT_CREATOR, SET_EFFECT_ABILITY_ID, SET_EFFECT_ANIMATION, SET_EFFECT_CREATOR, SET_EFFECT_FLAGS,
};
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::{call, world};
use crate::world::World;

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
        script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            ints: vec![1],
            ..crate::game::data_arrays::Lists::default()
        }),
        ..EffectData::default()
    }
}

/// The setter run on `effect` with `value`: the whole stack it leaves.
fn set(w: &mut World, command: u16, effect: Value, value: Value) -> Vec<Value> {
    let hero = w.hero();
    call(w, hero, command, &[effect, value])
}

/// 0x0065C36F then 0x0065C3BB / 0x0065C39B: the effect popped, then the value (an object for SetEffectCreator,
/// an int for the rest); one effect pushed (0x0065C415). The jump table at 0x0065C3EC: flags +0x3C, animation
/// +0x34, creator +0x40 (SetCreator 0x00A65250), ability +0x44; every other field as it was.
#[test]
fn set_effect_property_0x0065c360_each_setter_writes_its_own_field() {
    let (mut w, _) = world();
    let cases: [(u16, Value, EffectData); 4] = [
        (SET_EFFECT_FLAGS, I(101), EffectData { flags: 101, ..effect() }),
        (
            SET_EFFECT_ANIMATION,
            I(102),
            EffectData {
                animation: 102,
                ..effect()
            },
        ),
        (
            SET_EFFECT_CREATOR,
            O(103),
            EffectData {
                creator: 103,
                ..effect()
            },
        ),
        (
            SET_EFFECT_ABILITY_ID,
            I(104),
            EffectData {
                ability: 104,
                ..effect()
            },
        ),
    ];
    for (command, value, want) in cases {
        let out = set(&mut w, command, effect_value(effect()), value);
        assert_eq!(one_effect(&out), want, "{command}");
    }
}

/// StackPushEngineStructure (0x0065C415) pushes a copy: the handle given still reads its old creator, the one
/// pushed the new, through GetEffectCreator.
#[test]
fn set_effect_property_0x0065c360_pushes_a_copy() {
    let (mut w, _) = world();
    let e = effect_value(effect());
    let out = set(&mut w, SET_EFFECT_CREATOR, e.clone(), O(9)).remove(0);
    let hero = w.hero();
    assert_eq!(
        call(&mut w, hero, GET_EFFECT_CREATOR, std::slice::from_ref(&e)),
        [O(55)]
    );
    assert_eq!(call(&mut w, hero, GET_EFFECT_CREATOR, &[out]), [O(9)]);
    assert_eq!(effect_of(&e), effect());
}

/// A null effect (`JZ` at 0x0065C3D8): the value popped all the same, nothing written, the null pushed back.
#[test]
fn set_effect_property_0x0065c360_a_null_effect_pushes_the_null_back() {
    let (mut w, _) = world();
    for (command, value) in [
        (SET_EFFECT_FLAGS, I(1)),
        (SET_EFFECT_ANIMATION, I(2)),
        (SET_EFFECT_CREATOR, O(3)),
        (SET_EFFECT_ABILITY_ID, I(4)),
    ] {
        assert_eq!(set(&mut w, command, null_effect(), value), [null_effect()], "{command}");
    }
}

/// No test between the pop and the store: a negative ability or flags, and a creator naming no object, are
/// kept.
#[test]
fn set_effect_property_0x0065c360_writes_any_value_unchecked() {
    let (mut w, _) = world();
    let unknown = 0x0012_3456;
    assert!(w.get(unknown).is_none());
    let out = set(&mut w, SET_EFFECT_ABILITY_ID, effect_value(effect()), I(-5));
    assert_eq!(one_effect(&out).ability, -5);
    let out = set(&mut w, SET_EFFECT_FLAGS, effect_value(effect()), I(-1));
    assert_eq!(one_effect(&out).flags, -1);
    let out = set(&mut w, SET_EFFECT_CREATOR, effect_value(effect()), O(unknown));
    assert_eq!(one_effect(&out).creator, unknown);
}
