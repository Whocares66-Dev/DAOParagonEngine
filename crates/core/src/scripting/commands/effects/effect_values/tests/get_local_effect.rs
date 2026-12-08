use crate::game::effects::EffectData;
use crate::game::effects::script_commands::null_effect;
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::effect_of;
use crate::scripting::commands::names::{
    GET_EFFECT_CREATOR, GET_EFFECT_ID, GET_EFFECT_TYPE, GET_LOCAL_EFFECT, IS_EFFECT_VALID, SET_EFFECT_INTEGER,
};
use crate::scripting::contract_tests::st;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::{call, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A stored effect: type 1000, id 7, creator 5, ints [3].
fn stored() -> EffectData {
    EffectData {
        id: 7,
        kind: 1000,
        creator: 5,
        script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            ints: vec![3],
            ..crate::game::data_arrays::Lists::default()
        }),
        ..EffectData::default()
    }
}

fn set_local(w: &mut World, o: u32, name: &str, e: EffectData) {
    w.script_state_mut(o).unwrap().locals.effects.insert(name.into(), e);
}

/// GetLocalEffect(object, name): the one value pushed.
fn get(w: &mut World, object: u32, name: &str) -> Value {
    let hero = w.hero();
    let mut out = call(w, hero, GET_LOCAL_EFFECT, &[O(object), st(name)]);
    assert_eq!(out.len(), 1, "one effect pushed");
    out.remove(0)
}

fn ask(w: &mut World, command: u16, v: Value) -> Value {
    let hero = w.hero();
    call(w, hero, command, &[v]).remove(0)
}

/// No object of that id (`JZ` at 0x00657721): the null effect, which reads as not valid, type -1, creator
/// invalid.
#[test]
fn get_local_effect_0x00657670_no_object_pushes_the_null_effect() {
    let (mut w, _) = world();
    let unknown = 0x7654_3210;
    assert!(w.get(unknown).is_none());
    let v = get(&mut w, unknown, "E");
    assert_eq!(v, null_effect());
    assert_eq!(ask(&mut w, IS_EFFECT_VALID, v.clone()), I(0));
    assert_eq!(ask(&mut w, GET_EFFECT_TYPE, v.clone()), I(-1));
    assert_eq!(ask(&mut w, GET_EFFECT_CREATOR, v), O(OBJECT_INVALID));
}

/// The party, a world map and a pin are neither an area nor the module and their slot +0x18 cast answers null
/// (`JZ` at 0x00657755): no variable table, so the null effect, whatever is held under the name.
#[test]
fn get_local_effect_0x00657670_an_object_with_no_table_pushes_the_null_effect() {
    let (mut w, area) = world();
    for kind in [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch] {
        let o = w.add(kind, "o", "o", area, Vec3::ZERO);
        set_local(&mut w, o, "E", stored());
        assert_eq!(get(&mut w, o, "E"), null_effect(), "{kind:?}: a held name");
        assert_eq!(get(&mut w, o, "NONE"), null_effect(), "{kind:?}: no such name");
    }
}

/// 0x006576BE then 0x006576E9: the object popped, then the name; one effect pushed (0x0065779D). A stored
/// effect variable: a copy of it (`CGameEffect_copy` 0x00A65130), type, id, creator and arrays as stored.
#[test]
fn get_local_effect_0x00657670_pushes_a_copy_of_the_stored_effect() {
    let (mut w, area) = world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    set_local(&mut w, c, "E", stored());
    let v = get(&mut w, c, "E");
    assert_eq!(effect_of(&v), stored());
    assert_eq!(ask(&mut w, GET_EFFECT_TYPE, v.clone()), I(1000));
    assert_eq!(ask(&mut w, GET_EFFECT_ID, v.clone()), I(7));
    assert_eq!(ask(&mut w, GET_EFFECT_CREATOR, v), O(5));
}

/// No variable of that name: a new `CGameEffect(0)` (0x0070328B), type 0, id 0 (no id taken, `JZ` at
/// 0x00A6531F), its creator -1 (0x00A652FD); not null, so IsEffectValid 0 and GetEffectType 0.
#[test]
fn get_local_effect_0x00657670_no_variable_is_a_new_type_zero_effect() {
    let (mut w, area) = world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let last = w.effect_events().last_id;
    let v = get(&mut w, c, "NONE");
    assert_ne!(v, null_effect());
    assert_eq!(ask(&mut w, IS_EFFECT_VALID, v.clone()), I(0));
    assert_eq!(ask(&mut w, GET_EFFECT_TYPE, v.clone()), I(0));
    assert_eq!(ask(&mut w, GET_EFFECT_ID, v.clone()), I(0));
    assert_eq!(ask(&mut w, GET_EFFECT_CREATOR, v), O(OBJECT_INVALID));
    assert_eq!(w.effect_events().last_id, last, "no effect id taken");
}

/// The copy (`CGameEffect_copy` 0x00A65130 at 0x00703263) takes every field: id, type, duration type and
/// length, creator, ability, flags, animation and the int, float, object, string and engine lists.
#[test]
fn get_local_effect_0x00657670_copies_every_field() {
    let (mut w, area) = world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let full = super::full(c, area);
    set_local(&mut w, c, "E", full.clone());
    assert_eq!(effect_of(&get(&mut w, c, "E")), full);
}

/// FindVariable asks type 10 (0x00703238): a local of the same name of another type is not an effect, so the
/// new type-0 effect is answered as for a missing name.
#[test]
fn get_local_effect_0x00657670_reads_effect_variables_alone() {
    let (mut w, area) = world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let l = &mut w.script_state_mut(c).unwrap().locals;
    l.ints.declare("I".into(), 9);
    l.floats.insert("F".to_owned(), 3.0);
    l.strings.insert("S".to_owned(), "5".to_owned());
    l.objects.insert("O".to_owned(), area);
    for name in ["I", "F", "S", "O"] {
        let v = get(&mut w, c, name);
        assert_ne!(v, null_effect(), "{name}");
        let e = effect_of(&v);
        assert_eq!((e.kind, e.id, e.creator), (0, 0, OBJECT_INVALID), "{name}");
    }
}

/// The pushed effect is a copy: a SetEffectInteger on it leaves the variable, which reads back as stored.
#[test]
fn get_local_effect_0x00657670_the_copy_leaves_the_variable() {
    let (mut w, area) = world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    set_local(&mut w, c, "E", stored());
    let v = get(&mut w, c, "E");
    let hero = w.hero();
    call(&mut w, hero, SET_EFFECT_INTEGER, &[v, I(0), I(99)]);
    assert_eq!(w.script_state(c).unwrap().locals.effects["E"], stored());
    let again = get(&mut w, c, "E");
    assert_eq!(effect_of(&again).script.ints(), [3]);
}

/// Each object its own table: a name set on one is not found on another.
#[test]
fn get_local_effect_0x00657670_variables_are_per_object() {
    let (mut w, area) = world();
    let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
    let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
    set_local(&mut w, a, "E", stored());
    let v = get(&mut w, b, "E");
    assert_eq!(effect_of(&v).kind, 0);
}

/// An area (type 4, +0x260 at 0x00657733) and the module (type 3, +0x394 at 0x00657746) have their own tables.
#[test]
fn get_local_effect_0x00657670_reads_an_areas_and_the_modules_own() {
    let (mut w, area) = world();
    let module = w.module();
    set_local(&mut w, area, "E", stored());
    let in_module = EffectData { id: 8, ..stored() };
    set_local(&mut w, module, "E", in_module.clone());
    let v = get(&mut w, area, "E");
    assert_eq!(effect_of(&v), stored());
    let v = get(&mut w, module, "E");
    assert_eq!(effect_of(&v), in_module);
}
