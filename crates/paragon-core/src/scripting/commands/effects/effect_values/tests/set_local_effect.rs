use crate::game::data_arrays::Lists;
use crate::game::effects::EffectData;
use crate::game::effects::script_commands::effect_value;
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::effect_of;
use crate::scripting::commands::names::{GET_LOCAL_EFFECT, GET_LOCAL_INT, SET_EFFECT_INTEGER, SET_LOCAL_EFFECT};
use crate::scripting::contract_tests::{self, st};
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::{call, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// An effect: type 1000, id 7, creator 5, ints [3].
fn effect() -> EffectData {
    EffectData {
        id: 7,
        kind: 1000,
        creator: 5,
        script: crate::game::data_arrays::DataArrays::from(Lists {
            ints: vec![3],
            ..Lists::default()
        }),
        ..EffectData::default()
    }
}

/// `object`'s local effect `name` declared, as its template declares one (SetLocalEffect keeps a declared name
/// alone).
fn declare(w: &mut World, object: u32, name: &str) {
    w.script_state_mut(object)
        .unwrap()
        .locals
        .effects
        .insert(name.into(), EffectData::default());
}

/// SetLocalEffect(object, name, effect) run, a 7 pushed under its arguments: the stack left.
fn set(w: &mut World, object: u32, name: &str, effect: &Value) -> Vec<Value> {
    let hero = w.hero();
    let cells = [O(object), st(name), effect.clone(), I(7)];
    let ran = contract_tests::call_counted(w, hero, SET_LOCAL_EFFECT, 3, &cells);
    assert!(ran.ok(), "{:?}", ran.result);
    ran.stack
}

fn get(w: &mut World, object: u32, name: &str) -> EffectData {
    let hero = w.hero();
    effect_of(&call(w, hero, GET_LOCAL_EFFECT, &[O(object), st(name)]).remove(0))
}

/// 0x0065784B, 0x00657876, 0x006578A7: the object, the name, then the effect popped; nothing pushed, the 7
/// under them left as it was.
#[test]
fn set_local_effect_0x00657800_pops_object_name_effect_and_pushes_nothing() {
    let (mut w, area) = world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    declare(&mut w, c, "E");
    assert_eq!(set(&mut w, c, "E", &effect_value(effect())), [I(7)]);
    assert_eq!(w.script_state(c).unwrap().locals.effects["E"], effect());
}

/// An id `GetGameObjectById` (0x005D5840) does not find (`JZ` at 0x006578C4): nothing stored on any object.
#[test]
fn set_local_effect_0x00657800_an_id_not_found_stores_nothing() {
    let (mut w, area) = world();
    w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let unknown = 0x0012_3456;
    assert!(w.get(unknown).is_none());
    assert_eq!(set(&mut w, unknown, "E", &effect_value(effect())), [I(7)]);
    assert!(w.get(unknown).is_none());
    for id in w.ids() {
        assert!(w.script_state(id).unwrap().locals.effects.is_empty(), "{id}");
    }
}

/// The party, a world map and a pin (slot +0x18 null, `JZ` at 0x006578F6) keep nothing, even under a held name;
/// an area (type 4, +0x260), the module (type 3, +0x394) and a creature (+0x2E0) keep the effect.
#[test]
fn set_local_effect_0x00657800_only_objects_with_a_table_keep_it() {
    let (mut w, area) = world();
    let e = effect_value(effect());
    for kind in [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch] {
        let o = w.add(kind, "o", "o", area, Vec3::ZERO);
        declare(&mut w, o, "E");
        set(&mut w, o, "E", &e);
        set(&mut w, o, "OTHER", &e);
        let locals = &w.script_state(o).unwrap().locals.effects;
        assert_eq!(locals["E"], EffectData::default(), "{kind:?}");
        assert!(!locals.contains_key("OTHER"), "{kind:?}");
    }
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let module = w.module();
    for o in [area, module, c] {
        declare(&mut w, o, "E");
        set(&mut w, o, "E", &e);
        assert_eq!(get(&mut w, o, "E"), effect(), "{o}");
    }
}

/// Create 0 (`PUSH 0x0` at 0x0065792D) to `FindOrCreateVariable` (0x00703BF0): an undeclared name is left alone
/// and a declared one written; set again, the new value replaces the old (`operator=` 0x007023D0). The changed
/// byte (0x00704142) is not kept: a save writes no effect variable (`Locals`, `GetSaveLabelForType`
/// 0x007024A0).
#[test]
fn set_local_effect_0x00657800_writes_only_a_declared_name() {
    let (mut w, area) = world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    declare(&mut w, c, "KNOWN");
    let e = effect_value(effect());
    set(&mut w, c, "NEW", &e);
    set(&mut w, c, "KNOWN", &e);
    let locals = &w.script_state(c).unwrap().locals.effects;
    assert!(!locals.contains_key("NEW"));
    assert_eq!(locals["KNOWN"], effect());
    let second = EffectData { id: 8, ..effect() };
    set(&mut w, c, "KNOWN", &effect_value(second.clone()));
    assert_eq!(w.script_state(c).unwrap().locals.effects["KNOWN"], second);
}

/// A copy is stored (`CGameEffect_copy` 0x00A65130): a SetEffectInteger on the script's effect after the set
/// leaves the variable, which GetLocalEffect reads back as it was set.
#[test]
fn set_local_effect_0x00657800_stores_a_copy() {
    let (mut w, area) = world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let e = effect_value(effect());
    declare(&mut w, c, "E");
    set(&mut w, c, "E", &e);
    let hero = w.hero();
    call(&mut w, hero, SET_EFFECT_INTEGER, &[e, I(0), I(99)]);
    assert_eq!(get(&mut w, c, "E").script.ints(), [3]);
}

/// ForScript_SetLocalEffect (0x007040C0): the copy (`CGameEffect_copy` 0x00A65130 at 0x00704120) keeps every
/// field, read back whole by GetLocalEffect.
#[test]
fn set_local_effect_0x007040c0_stores_every_field() {
    let (mut w, area) = world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let full = super::full(c, area);
    declare(&mut w, c, "E");
    set(&mut w, c, "E", &effect_value(full.clone()));
    assert_eq!(w.script_state(c).unwrap().locals.effects["E"], full);
    assert_eq!(get(&mut w, c, "E"), full);
}

/// ForScript_SetLocalEffect (0x007040C0): over an effect already held, `operator=` (0x007023D0 at 0x00704136)
/// copies every field, so nothing of the old effect is left, its lists neither.
#[test]
fn set_local_effect_0x007040c0_replaces_a_held_effect_whole() {
    let (mut w, area) = world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let old = EffectData {
        ability: 9,
        script: crate::game::data_arrays::DataArrays::from(Lists {
            floats: vec![1.0, 2.0],
            strings: vec!["old".into()],
            ..Lists::default()
        }),
        ..effect()
    };
    declare(&mut w, c, "E");
    set(&mut w, c, "E", &effect_value(old));
    let new = EffectData {
        id: 20,
        kind: 1001,
        ..EffectData::default()
    };
    set(&mut w, c, "E", &effect_value(new.clone()));
    assert_eq!(get(&mut w, c, "E"), new);
}

/// ForScript_SetLocalEffect (0x007040C0): the effect table alone (type 10, `PUSH 0xa` at 0x007040EA). An int of
/// the same name is no declared effect, so nothing is stored, and the int stays.
#[test]
fn set_local_effect_0x007040c0_writes_the_effect_table_alone() {
    let (mut w, area) = world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    w.script_state_mut(c).unwrap().locals.ints.declare("E".into(), 9);
    set(&mut w, c, "E", &effect_value(effect()));
    let hero = w.hero();
    assert!(!w.script_state(c).unwrap().locals.effects.contains_key("E"));
    assert_eq!(call(&mut w, hero, GET_LOCAL_INT, &[O(c), st("E")]), [I(9)]);
}
