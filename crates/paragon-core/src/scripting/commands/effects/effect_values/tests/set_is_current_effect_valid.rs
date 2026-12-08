use super::{applied, with_event};
use crate::game::effects::life::{EVENT_APPLY, EVENT_REMOVE};
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::one_effect;
use crate::scripting::commands::names::{GET_CURRENT_EFFECT, IS_EFFECT_VALID, SET_IS_CURRENT_EFFECT_VALID};
use crate::scripting::value::Value::Int as I;
use crate::test_support::{call, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// The invalid flag of effect 0 of `o`'s own current event.
fn invalid(w: &World, o: u32) -> Option<bool> {
    w.script_state(o)?
        .current_event
        .as_ref()?
        .effects
        .first()
        .map(|e| e.invalid)
}

/// SetIsCurrentEffectValid(`value`) run by `caller`: one int popped (StackPopInteger at 0x00660597), nothing
/// pushed.
fn set(w: &mut World, caller: u32, value: i32) {
    assert!(call(w, caller, SET_IS_CURRENT_EFFECT_VALID, &[I(value)]).is_empty());
}

/// A creature in `area` whose own current event is an APPLY_EFFECT one holding [`applied`].
fn applying(w: &mut World, area: u32) -> u32 {
    let me = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    with_event(w, me, EVENT_APPLY, vec![applied()]);
    me
}

/// `SETZ` at 0x0066063A, SetInvalidWord at 0x00660640: FALSE marks the APPLY_EFFECT event's effect 0 invalid,
/// which GetCurrentEffect's copy reads and the running raise's flag carries back.
#[test]
fn setiscurrenteffectvalid_0x00660580_false_marks_the_apply_events_effect_invalid() {
    let (mut w, area) = world();
    let me = applying(&mut w, area);
    w.effect_events_mut().valid = Some(true);
    set(&mut w, me, 0);
    assert_eq!(invalid(&w, me), Some(true));
    assert_eq!(w.effect_events().valid, Some(false));
    let copy = call(&mut w, me, GET_CURRENT_EFFECT, &[]);
    let e = one_effect(&copy);
    assert!(e.invalid && e.id == 42);
    assert_eq!(call(&mut w, me, IS_EFFECT_VALID, &copy), [I(0)]);
}

/// `SETZ`: any non-zero value writes 0, valid; FALSE then TRUE leaves it valid.
#[test]
fn setiscurrenteffectvalid_0x00660580_any_non_zero_value_makes_it_valid_again() {
    for value in [1, 2, -1] {
        let (mut w, area) = world();
        let me = applying(&mut w, area);
        w.effect_events_mut().valid = Some(true);
        set(&mut w, me, 0);
        set(&mut w, me, value);
        assert_eq!(invalid(&w, me), Some(false), "{value}");
        assert_eq!(w.effect_events().valid, Some(true), "{value}");
    }
}

/// `CMP EAX,0x22` at 0x00660624: a REMOVE_EFFECT event's effect 0 is marked too.
#[test]
fn setiscurrenteffectvalid_0x00660580_marks_the_remove_events_effect_too() {
    let (mut w, area) = world();
    let me = applying(&mut w, area);
    with_event(&mut w, me, EVENT_REMOVE, vec![applied()]);
    set(&mut w, me, 0);
    assert_eq!(invalid(&w, me), Some(true));
}

/// `JNZ` at 0x00660627, `TEST ECX,ECX` at 0x00660618: another event's type, or none, writes nothing.
#[test]
fn setiscurrenteffectvalid_0x00660580_writes_nothing_in_another_event_or_none() {
    let (mut w, area) = world();
    let me = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    w.effect_events_mut().valid = Some(true);
    set(&mut w, me, 0);
    assert_eq!(w.effect_events().valid, Some(true));
    for kind in [EVENT_APPLY - 1, EVENT_REMOVE + 1, 10] {
        with_event(&mut w, me, kind, vec![applied()]);
        set(&mut w, me, 0);
        assert_eq!(invalid(&w, me), Some(false), "event {kind}");
        assert_eq!(w.effect_events().valid, Some(true), "event {kind}");
    }
}

/// `JZ` at 0x006605BD, `JNZ` at 0x00660603: no object, the party, a map or a pin writes nothing.
#[test]
fn setiscurrenteffectvalid_0x00660580_writes_nothing_for_no_object_or_one_with_no_event_slot() {
    let (mut w, _) = world();
    if w.get(w.party()).is_none() {
        w.create_party();
    }
    let party = w.party();
    let module = w.module();
    let map = w.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
    let pin = w.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
    w.effect_events_mut().valid = Some(true);
    for o in [party, map, pin] {
        with_event(&mut w, o, EVENT_APPLY, vec![applied()]);
        set(&mut w, o, 0);
        assert_eq!(invalid(&w, o), Some(false), "{o}");
    }
    set(&mut w, 9999, 0);
    assert_eq!(w.effect_events().valid, Some(true));
}

/// `CMP AL,0x4` at 0x006605E8 (the area's event, +0x3C4), `CMP AL,0x3` at 0x00660601 (the module's, +0x390): an
/// area's or the module's own effect event has its effect 0 marked as any object's.
#[test]
fn setiscurrenteffectvalid_0x00660580_marks_an_areas_and_the_modules_effect() {
    let (mut w, area) = world();
    let module = w.module();
    for o in [area, module] {
        with_event(&mut w, o, EVENT_APPLY, vec![applied()]);
        set(&mut w, o, 0);
        assert_eq!(invalid(&w, o), Some(true), "{o}");
    }
}

/// GetIntegerAt (0x0069BDB0) 0, `JZ` at 0x00660632: an effect event with no effect writes nothing.
#[test]
fn setiscurrenteffectvalid_0x00660580_writes_nothing_for_an_effect_event_with_no_effect() {
    let (mut w, area) = world();
    let me = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    with_event(&mut w, me, EVENT_APPLY, Vec::new());
    w.effect_events_mut().valid = Some(true);
    set(&mut w, me, 0);
    assert_eq!(w.effect_events().valid, Some(true));
}

/// No raise running (the event handed on later): the effect is marked all the same, and the script's
/// GetCurrentEffect reads it invalid.
#[test]
fn setiscurrenteffectvalid_0x00660580_marks_the_effect_outside_a_raise() {
    let (mut w, area) = world();
    let me = applying(&mut w, area);
    assert_eq!(w.effect_events().valid, None);
    set(&mut w, me, 0);
    assert_eq!(invalid(&w, me), Some(true));
    let copy = call(&mut w, me, GET_CURRENT_EFFECT, &[]);
    assert_eq!(call(&mut w, me, IS_EFFECT_VALID, &copy), [I(0)]);
}

/// The caller's own event alone: another object's current effect event is left as it was.
#[test]
fn setiscurrenteffectvalid_0x00660580_writes_only_the_callers_own_event() {
    let (mut w, area) = world();
    let me = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let other = applying(&mut w, area);
    set(&mut w, me, 0);
    assert_eq!(invalid(&w, other), Some(false));
    with_event(&mut w, me, EVENT_APPLY, vec![applied()]);
    set(&mut w, me, 0);
    assert_eq!((invalid(&w, me), invalid(&w, other)), (Some(true), Some(false)));
}
