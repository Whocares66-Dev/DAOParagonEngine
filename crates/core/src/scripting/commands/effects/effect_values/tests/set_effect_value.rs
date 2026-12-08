use crate::game::data_arrays::Lists;
use crate::game::effects::script_commands::{effect_value, null_effect};
use crate::scripting::commands::effects::tests_support::{effect_of, one_effect, with_lists};
use crate::scripting::commands::names::{SET_EFFECT_FLOAT, SET_EFFECT_INTEGER, SET_EFFECT_OBJECT, SET_EFFECT_STRING};
use crate::scripting::contract_tests::st as s;
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::test_support::{call, world};
use crate::world::World;

/// The script arguments of [`effect`].
fn lists() -> Lists {
    Lists {
        ints: vec![5, 6],
        floats: vec![1.5, 2.5],
        objects: vec![7, 8],
        strings: vec!["a".into(), "b".into()],
        ..Lists::default()
    }
}

/// An effect holding ints [5, 6], floats [1.5, 2.5], objects [7, 8] and strings ["a", "b"], kept by the world.
fn effect() -> Value {
    effect_value(with_lists(lists()))
}

/// The command run on `effect` with `index` and `value`; the one value it pushes.
fn set(w: &mut World, command: u16, effect: Value, index: i32, value: Value) -> Value {
    let hero = w.hero();
    let mut out = call(w, hero, command, &[effect, I(index), value]);
    assert_eq!(out.len(), 1, "one value pushed");
    out.remove(0)
}

/// The script arguments of the effect `command` pushed after writing `value` at `index` of [`effect`].
fn written(w: &mut World, command: u16, index: i32, value: Value) -> Lists {
    let e = effect_of(&set(w, command, effect(), index, value));
    Lists {
        ints: e.script.ints().to_vec(),
        floats: e.script.floats().to_vec(),
        objects: e.script.objects().to_vec(),
        strings: e.script.strings().to_vec(),
        ..Lists::default()
    }
}

/// 0x00651473, 0x0065148B, then the value: the effect, the index, the value, in that order; one effect pushed
/// back (0x006515CA). The value at the index (the JC at 0x00A5B849 skipping the resize inside the array): the
/// int (0x006514D1, `CDataArrays::SetInteger` 0x00A5B710), the float (0x00651513, `SetFloat` 0x00A5B7D0), the
/// object (0x0065154A, `SetObject` 0x00A5B950) or the string (0x006515A7, `SetString` 0x00A5BA10), that entry
/// alone and in its own array alone, the length kept.
#[test]
fn set_effect_value_0x00651430_writes_the_value_at_the_index_of_its_own_array() {
    let (mut w, _) = world();
    let rows = [
        (
            SET_EFFECT_INTEGER,
            1,
            I(9),
            Lists {
                ints: vec![5, 9],
                ..lists()
            },
        ),
        (
            SET_EFFECT_INTEGER,
            0,
            I(-3),
            Lists {
                ints: vec![-3, 6],
                ..lists()
            },
        ),
        (
            SET_EFFECT_FLOAT,
            1,
            F(4.25),
            Lists {
                floats: vec![1.5, 4.25],
                ..lists()
            },
        ),
        (
            SET_EFFECT_OBJECT,
            0,
            O(42),
            Lists {
                objects: vec![42, 8],
                ..lists()
            },
        ),
        (
            SET_EFFECT_OBJECT,
            1,
            O(3),
            Lists {
                objects: vec![7, 3],
                ..lists()
            },
        ),
        (
            SET_EFFECT_STRING,
            1,
            s("z"),
            Lists {
                strings: vec!["a".into(), "z".into()],
                ..lists()
            },
        ),
    ];
    for (command, index, value, after) in rows {
        assert_eq!(written(&mut w, command, index, value), after, "{command} at {index}");
    }
}

/// The resize to index + 1 (0x00A5B84F): past the end the array grows, the entries between zeroed, those there
/// kept; an object's too (`CDataArrays::SetObject` 0x00A5B950 resizes a `vector<unsigned int>`, 0x00A5B9CF).
#[test]
fn set_effect_value_0x00651430_past_the_end_grows_the_array_with_zeros() {
    let (mut w, _) = world();
    let out = set(&mut w, SET_EFFECT_INTEGER, effect(), 4, I(1));
    assert_eq!(effect_of(&out).script.ints(), [5, 6, 0, 0, 1]);
    let out = set(&mut w, SET_EFFECT_FLOAT, effect(), 3, F(1.0));
    assert_eq!(effect_of(&out).script.floats(), [1.5, 2.5, 0.0, 1.0]);
    let out = set(&mut w, SET_EFFECT_OBJECT, effect(), 3, O(1));
    assert_eq!(effect_of(&out).script.objects(), [7, 8, 0, 1]);
    let out = set(&mut w, SET_EFFECT_STRING, effect(), 3, s("d"));
    assert_eq!(effect_of(&out).script.strings(), ["a", "b", "", "d"]);
}

/// An index of -1: the resize to 0 empties the array; the value goes to the shared default slot (0x00A5B86F).
#[test]
fn set_effect_value_0x00651430_minus_one_empties_the_array() {
    let (mut w, _) = world();
    let out = set(&mut w, SET_EFFECT_INTEGER, effect(), -1, I(9));
    assert!(effect_of(&out).script.ints().is_empty());
    let out = set(&mut w, SET_EFFECT_FLOAT, effect(), -1, F(9.0));
    assert!(effect_of(&out).script.floats().is_empty());
    let out = set(&mut w, SET_EFFECT_OBJECT, effect(), -1, O(9));
    assert!(effect_of(&out).script.objects().is_empty());
    let out = set(&mut w, SET_EFFECT_STRING, effect(), -1, s("x"));
    assert!(effect_of(&out).script.strings().is_empty());
}

/// The null effect: the value popped, nothing written (the JZ to 0x006515BD), the null pushed back
/// (0x006515CA).
#[test]
fn set_effect_value_0x00651430_null_effect_pops_the_value_and_pushes_the_null() {
    let (mut w, _) = world();
    assert_eq!(set(&mut w, SET_EFFECT_INTEGER, null_effect(), 0, I(1)), null_effect());
    assert_eq!(set(&mut w, SET_EFFECT_FLOAT, null_effect(), 0, F(1.0)), null_effect());
    assert_eq!(set(&mut w, SET_EFFECT_OBJECT, null_effect(), 0, O(1)), null_effect());
    assert_eq!(set(&mut w, SET_EFFECT_STRING, null_effect(), 0, s("x")), null_effect());
}

/// CopyGameDefinedStructure (0x00674AF0): an effect (type 3) is copied whole into new memory (CGameEffect_copy
/// 0x00A65130, called at 0x00674C42): a change to the copy leaves the original effect as it was. The exe writes
/// StackPopEngineStructure's copy and pushes that: the handle given still reads as it was.
#[test]
fn copy_game_defined_structure_0x00674af0_copies_an_effect_apart_from_the_original() {
    let (mut w, _) = world();
    let e = effect();
    let before = effect_of(&e);
    let out = set(&mut w, SET_EFFECT_INTEGER, e.clone(), 0, I(42));
    assert_eq!(one_effect(&[out]).script.ints(), [42, 6]);
    assert_eq!(effect_of(&e), before);
    assert_eq!(effect_of(&e).script.ints(), [5, 6]);
}
