use crate::game::effects::{EffectData, TYPE_AOE};
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::{aoe, effect_of, one_effect};
use crate::scripting::commands::names::EFFECT_AREA_OF_EFFECT;
use crate::scripting::contract_tests::res;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::test_support::{call, call_counted, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// The effect made by `caller` with the three arguments.
fn made(w: &mut World, caller: u32, script: &str, vfx: i32) -> EffectData {
    one_effect(&call(w, caller, EFFECT_AREA_OF_EFFECT, &[I(7), res(script), I(vfx)]))
}

/// CGameEffect(5) at 0x00662700: an area-of-effect effect, with a new id of its own each time.
#[test]
fn effectareaofeffect_0x00662610_pushes_a_new_type_5_effect() {
    let (mut w, _) = world();
    let hero = w.hero();
    let a = made(&mut w, hero, "s", 0);
    let b = made(&mut w, hero, "s", 0);
    assert_eq!((a.kind, b.kind), (TYPE_AOE, TYPE_AOE));
    assert_ne!(a.id, 0);
    assert_ne!(a.id, b.id);
}

/// SetInteger(0) at 0x00662795: the id in int 0, alone.
#[test]
fn effectareaofeffect_0x00662610_keeps_the_id_in_int_0() {
    let (mut w, _) = world();
    let hero = w.hero();
    assert_eq!(made(&mut w, hero, "s", 0).script.ints(), [7]);
}

/// ToLowerAscii (0x0066271C) before ReplaceFirst (0x00662765): string 0 the lower-cased name, its ".ncs" cut;
/// ReplaceFirst replaces one occurrence only, and a name without one is kept, lower-cased.
#[test]
fn effectareaofeffect_0x00662610_lowercases_then_cuts_the_first_ncs() {
    let (mut w, _) = world();
    let hero = w.hero();
    for (given, kept) in [
        ("My_Script.NCS", "my_script"),
        ("a.ncs.ncs", "a.ncs"),
        ("Fire_AoE", "fire_aoe"),
    ] {
        assert_eq!(made(&mut w, hero, given, 0).script.strings(), [kept], "{given}");
    }
}

/// 0x006627CA `JLE`: a visual effect above 0 goes to engine int 2 (SetInteger(2) on +0x54 at 0x006627D4); 0 or
/// below writes nothing, and the script's ints are not touched.
#[test]
fn effectareaofeffect_0x00662610_sets_engine_int_2_for_a_positive_vfx() {
    let (mut w, _) = world();
    let hero = w.hero();
    let e = made(&mut w, hero, "s", 9);
    assert_eq!(e.engine.ints().get(2), Some(&9));
    assert_eq!(e.script.ints(), [7]);
    for vfx in [0, -3] {
        assert!(made(&mut w, hero, "s", vfx).engine.ints().is_empty());
    }
}

/// 0x006626C4 `CMP argc,2 / JLE`: with two arguments the third is not popped, what lies below stays, and the
/// visual effect is the 0 of 0x0066264C: no engine int.
#[test]
fn effectareaofeffect_0x00662610_with_two_arguments_pops_no_vfx() {
    let (mut w, _) = world();
    let hero = w.hero();
    let stack = call_counted(&mut w, hero, EFFECT_AREA_OF_EFFECT, &[I(7), res("s"), I(77)], 2);
    assert_eq!(stack.len(), 2);
    assert_eq!(stack[0], I(77));
    let e = effect_of(&stack[1]);
    assert_eq!(e.script.ints(), [7]);
    assert!(e.engine.ints().is_empty());
}

/// GetGameObjectById (0x005D5840 at 0x006627B2) then SetCreator (0x00A65250): the caller's own id, an area, the
/// module and an area of effect too (not the area of effect's creator).
#[test]
fn effectareaofeffect_0x00662610_the_creator_is_the_caller_as_it_is() {
    let (mut w, area) = world();
    let hero = w.hero();
    let module = w.module();
    let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let owned = aoe(&mut w, area, other);
    for caller in [hero, area, module, owned] {
        assert_eq!(made(&mut w, caller, "s", 0).creator, caller);
    }
}

/// No object found (`JZ` at 0x006627B9): the constructor's -1; the party is not in the object array.
#[test]
fn effectareaofeffect_0x00662610_no_object_leaves_the_creator_invalid() {
    let (mut w, _) = world();
    let party = w.party();
    for caller in [9999, OBJECT_INVALID, party] {
        assert_eq!(made(&mut w, caller, "s", 0).creator, OBJECT_INVALID);
    }
}

/// A pop of the wrong type (0x0066268C, 0x006626BA): the command fails and pushes nothing.
#[test]
fn effectareaofeffect_0x00662610_a_failed_pop_fails_the_command() {
    for args in [[F(1.0), res("s"), I(0)], [I(1), O(3), I(0)], [I(1), res("s"), F(2.0)]] {
        let (mut w, _) = world();
        let hero = w.hero();
        let ran = crate::scripting::contract_tests::call(&mut w, hero, EFFECT_AREA_OF_EFFECT, &args);
        assert!(!ran.ok());
        assert!(!ran.stack.iter().any(|v| matches!(v, Value::Engine(_))));
    }
}
