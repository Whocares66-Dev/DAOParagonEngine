use super::{applied, with_event};
use crate::game::effects::EffectData;
use crate::game::effects::life::{EVENT_APPLY, EVENT_REMOVE};
use crate::game::effects::script_commands::null_effect;
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::{effect_or_null, one_effect};
use crate::scripting::commands::names::{
    GET_CURRENT_EFFECT, GET_EFFECT_TYPE, IS_EFFECT_VALID, SET_IS_CURRENT_EFFECT_VALID,
};
use crate::scripting::value::Value;
use crate::scripting::value::Value::Int as I;
use crate::test_support::{call, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// GetCurrentEffect run by `caller`; the stack after.
fn current(w: &mut World, caller: u32) -> Vec<Value> {
    call(w, caller, GET_CURRENT_EFFECT, &[])
}

fn is_null(w: &mut World, caller: u32, v: Value) -> bool {
    let ty = call(w, caller, GET_EFFECT_TYPE, std::slice::from_ref(&v));
    let valid = call(w, caller, IS_EFFECT_VALID, std::slice::from_ref(&v));
    v == null_effect() && ty == [I(-1)] && valid == [I(0)]
}

/// StackPushEngineStructure(3) at 0x00660561, nothing popped: in an APPLY_EFFECT event (0x00660545) or a
/// REMOVE_EFFECT one (`CMP EAX,0x22` at 0x0066054A), one effect pushed, a copy of the event's effect 0
/// (GetIntegerAt(0) at 0x00660551).
#[test]
fn getcurrenteffect_0x006604d0_gives_the_apply_or_remove_events_effect_0() {
    for kind in [EVENT_APPLY, EVENT_REMOVE] {
        let (mut w, area) = world();
        let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
        with_event(
            &mut w,
            me,
            kind,
            vec![
                applied(),
                EffectData {
                    kind: 7,
                    ..EffectData::default()
                },
            ],
        );
        let e = one_effect(&current(&mut w, me));
        assert_eq!(
            (e.kind, e.id, e.script.ints().to_vec()),
            (1013, 42, vec![3, 4]),
            "event {kind}"
        );
    }
}

/// `JNZ` at 0x0066054D, `TEST ECX,ECX` at 0x0066053E: another event's type, or no event, the null effect.
#[test]
fn getcurrenteffect_0x006604d0_gives_null_in_another_event_or_none() {
    let (mut w, area) = world();
    let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    let out = current(&mut w, me).remove(0);
    assert!(is_null(&mut w, me, out));
    for kind in [EVENT_APPLY - 1, EVENT_REMOVE + 1, 10] {
        with_event(&mut w, me, kind, vec![applied()]);
        let out = current(&mut w, me).remove(0);
        assert!(is_null(&mut w, me, out), "event {kind}");
    }
}

/// `GetGameObjectById` on the command's +8 (0x006604DE), then that object's own event (+0x2A8 at 0x00660503): a
/// run with no event of its own (as Deprecated_ExecuteScript's) on an object inside an APPLY_EFFECT event gets
/// that event's effect, and a caller with no event of its own gets the null effect while another object is in
/// one.
#[test]
fn getcurrenteffect_0x006604d0_reads_the_callers_own_event() {
    let (mut w, area) = world();
    let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    with_event(&mut w, other, EVENT_APPLY, vec![applied()]);
    let out = current(&mut w, me).remove(0);
    assert!(is_null(&mut w, me, out));
    assert_eq!(one_effect(&current(&mut w, other)).id, 42);
}

/// An area's event (+0x3C4) and the module's (+0x390) are read as an object's.
#[test]
fn getcurrenteffect_0x006604d0_reads_an_areas_and_the_modules_event() {
    let (mut w, area) = world();
    let module = w.module();
    for o in [area, module] {
        with_event(&mut w, o, EVENT_APPLY, vec![applied()]);
        assert_eq!(one_effect(&current(&mut w, o)).id, 42, "{o}");
    }
}

/// `JZ` at 0x006604E7, and the party, a map or a pin (no slot 0x18 cast, type byte neither 4 nor 3): the null
/// effect, whatever event they are given.
#[test]
fn getcurrenteffect_0x006604d0_gives_null_for_no_object_or_one_with_no_event_slot() {
    let (mut w, _) = world();
    if w.get(w.party()).is_none() {
        w.create_party();
    }
    let party = w.party();
    let module = w.module();
    let map = w.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
    let pin = w.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
    for o in [party, map, pin] {
        with_event(&mut w, o, EVENT_APPLY, vec![applied()]);
        let out = current(&mut w, o).remove(0);
        assert!(is_null(&mut w, o, out), "{o}");
    }
    let out = current(&mut w, 9999).remove(0);
    assert!(is_null(&mut w, 9999, out));
}

/// GetIntegerAt (0x0069BDB0) answers 0 for an empty list: an effect event with no effect gives the null effect.
#[test]
fn getcurrenteffect_0x006604d0_gives_null_for_an_effect_event_with_no_effect() {
    let (mut w, area) = world();
    let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    with_event(&mut w, me, EVENT_APPLY, Vec::new());
    let out = current(&mut w, me).remove(0);
    assert!(is_null(&mut w, me, out));
}

/// SetIsCurrentEffectValid (0x00660580) writes the effect GetCurrentEffect reads: after FALSE, its copy is
/// invalid.
#[test]
fn getcurrenteffect_0x006604d0_reads_what_setiscurrenteffectvalid_wrote() {
    let (mut w, area) = world();
    let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    with_event(&mut w, me, EVENT_APPLY, vec![applied()]);
    w.effect_events_mut().valid = Some(true);
    let before = current(&mut w, me).remove(0);
    assert_eq!(call(&mut w, me, IS_EFFECT_VALID, &[before]), [I(1)]);
    call(&mut w, me, SET_IS_CURRENT_EFFECT_VALID, &[I(0)]);
    let after = current(&mut w, me).remove(0);
    assert!(effect_or_null(&after).is_some_and(|e| e.invalid));
    assert_eq!(call(&mut w, me, IS_EFFECT_VALID, &[after]), [I(0)]);
    assert_eq!(w.effect_events().valid, Some(false));
}
