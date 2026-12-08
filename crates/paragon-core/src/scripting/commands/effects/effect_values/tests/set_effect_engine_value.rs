use crate::game::data_arrays::{DataArrays, Lists};
use crate::game::effects::EffectData;
use crate::game::effects::script_commands::{effect_value, null_effect};
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::{effect_of, one_effect, with_lists};
use crate::scripting::commands::names::{
    SET_EFFECT_ENGINE_FLOAT, SET_EFFECT_ENGINE_INTEGER, SET_EFFECT_ENGINE_OBJECT, SET_EFFECT_ENGINE_VECTOR,
};
use crate::scripting::contract_tests;
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::test_support::{call, call_counted};
use crate::world::World;

/// Whether the command run on `cells` (top first) with a count of 3 ran through.
fn runs(w: &mut World, command: u16, cells: &[Value]) -> bool {
    let me = w.module();
    contract_tests::call_counted(w, me, command, 3, cells).ok()
}

/// 0x0066066F, 0x00660683, 0x006606C7: the effect, then the index, then the value of the command's type; the
/// effect pushed back, alone.
#[test]
fn seteffectenginevalue_0x00660650_pops_effect_index_then_value() {
    let mut w = World::default();
    let me = w.module();
    let e = effect_value(EffectData::default());
    let out = call(&mut w, me, SET_EFFECT_ENGINE_INTEGER, &[e, I(1), I(42)]);
    assert_eq!(one_effect(&out).engine.ints(), [0, 42]);
    let e = effect_value(EffectData::default());
    let cells = [e, I(0), F(3.0), F(2.0), F(1.0)];
    let out = call_counted(&mut w, me, SET_EFFECT_ENGINE_VECTOR, &cells, 3);
    assert_eq!(one_effect(&out).engine.vectors(), [Vec3::new(1.0, 2.0, 3.0)]);
}

/// SetInteger at 0x00660776, SetFloat at 0x0066078A, SetObject at 0x0066079B and SetVector at 0x006607AC, each
/// on effect+0x54: the engine's list of the command's type, the script's left as it was.
#[test]
fn seteffectenginevalue_0x00660650_sets_the_engine_list_of_its_type() {
    let mut w = World::default();
    let me = w.module();
    let rows: [(u16, Lists, Vec<Value>, Lists); 4] = [
        (
            SET_EFFECT_ENGINE_INTEGER,
            Lists {
                ints: vec![5],
                ..Lists::default()
            },
            vec![I(9)],
            Lists {
                ints: vec![9],
                ..Lists::default()
            },
        ),
        (
            SET_EFFECT_ENGINE_FLOAT,
            Lists {
                floats: vec![5.0],
                ..Lists::default()
            },
            vec![F(2.5)],
            Lists {
                floats: vec![2.5],
                ..Lists::default()
            },
        ),
        (
            SET_EFFECT_ENGINE_OBJECT,
            Lists {
                objects: vec![7],
                ..Lists::default()
            },
            vec![O(33)],
            Lists {
                objects: vec![33],
                ..Lists::default()
            },
        ),
        (
            SET_EFFECT_ENGINE_VECTOR,
            Lists {
                vectors: vec![Vec3::new(9.0, 9.0, 9.0)],
                ..Lists::default()
            },
            vec![F(6.0), F(5.0), F(4.0)],
            Lists {
                vectors: vec![Vec3::new(4.0, 5.0, 6.0)],
                ..Lists::default()
            },
        ),
    ];
    for (command, script, value, engine) in rows {
        let mut cells = vec![effect_value(with_lists(script.clone())), I(0)];
        cells.extend(value);
        let d = one_effect(&call_counted(&mut w, me, command, &cells, 3));
        assert_eq!(d.engine, DataArrays::from(engine), "{command}");
        assert_eq!(d.script, DataArrays::from(script), "{command}");
    }
}

/// SetSize(index + 1) (0x00A5AA28): past the end the list grows, the slots between the zero, earlier entries
/// kept; an object's too (`CDataArrays::SetObject` 0x00A5B950 resizes a `vector<unsigned int>`, 0x00A5B9CF).
#[test]
fn seteffectenginevalue_0x00660650_grows_the_list_to_the_index() {
    let mut w = World::default();
    let me = w.module();
    let e = effect_value(EffectData::default());
    let e = call(&mut w, me, SET_EFFECT_ENGINE_INTEGER, &[e, I(0), I(4)]).remove(0);
    let e = call(&mut w, me, SET_EFFECT_ENGINE_INTEGER, &[e, I(3), I(8)]).remove(0);
    assert_eq!(effect_of(&e).engine.ints(), [4, 0, 0, 8]);
    let e = call(&mut w, me, SET_EFFECT_ENGINE_OBJECT, &[e, I(2), O(5)]).remove(0);
    assert_eq!(effect_of(&e).engine.objects(), [0, 0, 5]);
    let e = call(&mut w, me, SET_EFFECT_ENGINE_FLOAT, &[e, I(1), F(1.5)]).remove(0);
    assert_eq!(effect_of(&e).engine.floats(), [0.0, 1.5]);
}

/// `JZ` at 0x00660754: a null effect has its index and value popped, nothing written, and the null pushed back
/// (0x006607BE).
#[test]
fn seteffectenginevalue_0x00660650_pushes_a_null_effect_back_unchanged() {
    let mut w = World::default();
    let me = w.module();
    for (command, value) in [
        (SET_EFFECT_ENGINE_INTEGER, I(1)),
        (SET_EFFECT_ENGINE_FLOAT, F(1.0)),
        (SET_EFFECT_ENGINE_OBJECT, O(1)),
    ] {
        assert_eq!(
            call(&mut w, me, command, &[null_effect(), I(0), value]),
            [null_effect()]
        );
    }
    let out = call_counted(
        &mut w,
        me,
        SET_EFFECT_ENGINE_VECTOR,
        &[null_effect(), I(0), F(1.0), F(2.0), F(3.0)],
        3,
    );
    assert_eq!(out, [null_effect()]);
}

/// 0x006606E2 and the like: a value not of the command's type fails its pop and the command, a null effect's
/// too, for the pops come before the effect is tested (0x00660752).
#[test]
fn seteffectenginevalue_0x00660650_fails_on_a_value_of_another_type() {
    let mut w = World::default();
    for (command, wrong) in [
        (SET_EFFECT_ENGINE_INTEGER, F(1.0)),
        (SET_EFFECT_ENGINE_FLOAT, I(1)),
        (SET_EFFECT_ENGINE_OBJECT, I(1)),
    ] {
        let e = effect_value(EffectData::default());
        assert!(!runs(&mut w, command, &[e, I(0), wrong.clone()]), "{command}");
        assert!(!runs(&mut w, command, &[null_effect(), I(0), wrong]), "{command} null");
    }
    let e = effect_value(EffectData::default());
    assert!(!runs(&mut w, SET_EFFECT_ENGINE_VECTOR, &[e, I(0), I(1), I(2), I(3)]));
}

/// `ScriptCommand::SetEffectValue` (0x00651430) pops its value by the command's own typed pop (0x00651478,
/// 0x006514A6, 0x006514D4, 0x00651520) before it looks at the effect: a value of another type fails the
/// command, a null effect's too.
#[test]
fn seteffectvalue_0x00651430_fails_on_a_value_of_another_type() {
    use crate::scripting::commands::names::{
        SET_EFFECT_FLOAT, SET_EFFECT_INTEGER, SET_EFFECT_OBJECT, SET_EFFECT_STRING,
    };
    let mut w = World::default();
    for (command, wrong) in [
        (SET_EFFECT_INTEGER, F(1.0)),
        (SET_EFFECT_FLOAT, I(1)),
        (SET_EFFECT_OBJECT, I(1)),
        (SET_EFFECT_STRING, I(1)),
    ] {
        let e = effect_value(EffectData::default());
        assert!(!runs(&mut w, command, &[e, I(0), wrong.clone()]), "{command}");
        assert!(!runs(&mut w, command, &[null_effect(), I(0), wrong]), "{command} null");
    }
}
