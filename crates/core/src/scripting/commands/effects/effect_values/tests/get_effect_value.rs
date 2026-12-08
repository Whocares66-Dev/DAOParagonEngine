use crate::game::data_arrays::Lists;
use crate::game::effects::script_commands::{effect_value, null_effect};
use crate::scripting::commands::effects::tests_support::{effect_of, with_lists};
use crate::scripting::commands::names::{GET_EFFECT_FLOAT, GET_EFFECT_INTEGER, GET_EFFECT_OBJECT, GET_EFFECT_STRING};
use crate::scripting::contract_tests::st as s;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::test_support::{call, world};
use crate::world::World;

/// An effect holding ints [5, 6], floats [1.5, 2.5], objects [7, 8] and strings ["a", "b"], kept by the world.
fn effect() -> Value {
    effect_value(with_lists(Lists {
        ints: vec![5, 6],
        floats: vec![1.5, 2.5],
        objects: vec![7, 8],
        strings: vec!["a".into(), "b".into()],
        ..Lists::default()
    }))
}

fn get(w: &mut World, command: u16, effect: Value, index: i32) -> Vec<Value> {
    let hero = w.hero();
    call(w, hero, command, &[effect, I(index)])
}

/// The null effect's answers: 0x006512E9, GetEffectInteger -1; 0x00651323 (0x00AE2E00), GetEffectFloat -1.0;
/// 0x0065136F, GetEffectObject OBJECT_INVALID; 0x006513A2, GetEffectString the empty string.
#[test]
fn get_effect_value_0x00651270_a_null_effect_gives_each_getters_null_answer() {
    let (mut w, _) = world();
    let rows = [
        (GET_EFFECT_INTEGER, 0, I(-1)),
        (GET_EFFECT_INTEGER, 3, I(-1)),
        (GET_EFFECT_FLOAT, 0, F(-1.0)),
        (GET_EFFECT_OBJECT, 0, O(OBJECT_INVALID)),
        (GET_EFFECT_STRING, 0, s("")),
    ];
    for (command, index, answer) in rows {
        assert_eq!(
            get(&mut w, command, null_effect(), index),
            [answer],
            "{command} at {index}"
        );
    }
}

/// 0x006512B3 then 0x006512D1: the effect is popped first, the index second, and one value is pushed: the
/// effect's int at the index (0x006512F5, `CDataArrays::GetInteger` 0x00A5A220), its float (0x00651336,
/// `GetFloat` 0x00A5A250), its object (0x0065137B, `GetObject` 0x00A5A2B0) or its string (0x006513BC,
/// `GetString` 0x00A5A2E0). Past an effect's array each getter's own default, not the null effect's: 0, 0.0
/// (FLDZ at 0x00A5A279), OBJECT_INVALID (0x00A5A2D9) and the empty string; the index compared unsigned (JNC at
/// 0x00A5A26C, 0x00A5A2CC), so a negative one is past the end. The index equal to the array's length (2) is
/// already past it.
#[test]
fn get_effect_value_0x00651270_reads_the_value_at_the_index_else_the_getters_default() {
    let (mut w, _) = world();
    let none = O(OBJECT_INVALID);
    let rows = [
        (GET_EFFECT_INTEGER, [I(5), I(6), I(0), I(0), I(0)]),
        (GET_EFFECT_FLOAT, [F(1.5), F(2.5), F(0.0), F(0.0), F(0.0)]),
        (GET_EFFECT_OBJECT, [O(7), O(8), none.clone(), none.clone(), none]),
        (GET_EFFECT_STRING, [s("a"), s("b"), s(""), s(""), s("")]),
    ];
    for (command, answers) in rows {
        for (index, answer) in [0, 1, 2, 9, -1].into_iter().zip(answers) {
            assert_eq!(get(&mut w, command, effect(), index), [answer], "{command} at {index}");
        }
    }
}

/// 0x0065140A: the getters read a copy; the kept effect's arrays are unchanged after them.
#[test]
fn get_effect_value_0x00651270_leaves_the_effect_as_it_was() {
    let (mut w, _) = world();
    let e = effect();
    let before = effect_of(&e);
    for c in [
        GET_EFFECT_INTEGER,
        GET_EFFECT_FLOAT,
        GET_EFFECT_OBJECT,
        GET_EFFECT_STRING,
    ] {
        get(&mut w, c, e.clone(), 0);
        get(&mut w, c, e.clone(), 5);
    }
    assert_eq!(effect_of(&e), before);
}
