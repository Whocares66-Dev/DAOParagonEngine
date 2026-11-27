//! A placeable's two events of its own: EVENT_TYPE_TRAP_TRIGGERED (16) by a use or a physics report
//! (`RaiseTrapTriggeredEvent` 0x0074F900) and EVENT_TYPE_PLACEABLE_COLLISION (77) by the controlled creature walking
//! into its trigger boxes (`RaisePlaceableCollisionEvent` 0x0074DAA0); and SetTrapDetected's value and glow
//! (`ForScript_SetTrapDetected` 0x0074FBD0).

use super::*;
use crate::game::traps::{
    PLACEABLE_COLLISION, PlaceableCollisions, TRAP_TRIGGERED, TRIGGER_MARGIN, raise_placeable_collision_event,
    raise_trap_triggered_event, trap_on_use,
};
use crate::scripting::commands::names::SET_TRAP_DETECTED;
use std::collections::HashSet;

/// A placeable as made in no area, and the hero: (world, placeable, hero).
fn trap_and_hero() -> (World, u32, u32) {
    let mut w = World::default();
    let p = w.add(ObjectType::Placeable, "plc", "plc", 0, Vec3::ZERO);
    let hero = w.hero();
    (w, p, hero)
}

/// When a creature uses a placeable whose TrapFlag is 1, the use shall immediately queue TRAP_TRIGGERED (16) to it for
/// the next drain, the user its creator, and no USE. [UseObject 0x007A78F0]
#[test]
fn a_trapped_placeable_used_by_a_creature_springs_its_trap_in_place_of_the_use() {
    let (mut w, p, user) = stage(CHEST, CLOSED);
    if let Some(h) = object(&mut w, p).placeable.as_mut() {
        h.trap.flag = 1;
    }
    assert_eq!(crate::game::carry_out::use_object(&mut w, &DOORS, p, user, OPEN), 1);
    let due: Vec<(i32, u32)> = w.take_due_for_test().iter().map(|(_, e)| (e.kind, e.creator)).collect();
    assert_eq!(due, [(EVENT_TRAP_TRIGGERED, user)]);
    let (mut w, p, hero) = trap_and_hero();
    if let Some(h) = object(&mut w, p).placeable.as_mut() {
        h.trap.flag = 1;
    }
    assert!(trap_on_use(&mut w, p, hero), "the use ends");
    assert_eq!(w.waiting(), 1);
    let queued = w.take_last_queued(p, TRAP_TRIGGERED).expect("queued");
    assert_eq!((queued.event.creator, queued.event.target), (hero, p));
    assert!(
        queued.event.data.objects().is_empty()
            && queued.event.data.ints().is_empty()
            && queued.event.data.vectors().is_empty()
    );
    #[rustfmt::skip]
    let cases = [("no flag", None, false), ("flag 0", Some(0), false), ("a user that is no creature", Some(1), true)];
    for (case, flag, other_user) in cases {
        let (mut w, p, hero) = trap_and_hero();
        if let Some(f) = flag
            && let Some(h) = object(&mut w, p).placeable.as_mut()
        {
            h.trap.flag = f;
        }
        let user = if other_user {
            w.add(ObjectType::Placeable, "o", "o", 0, Vec3::ZERO)
        } else {
            hero
        };
        assert!(!trap_on_use(&mut w, p, user), "{case}: used as before");
        assert_eq!(w.waiting(), 0, "{case}");
    }
}

/// If a trapped placeable used has TRAP_TRIGGERED switched off, then the use shall immediately queue nothing and still
/// end. [UseObject 0x007A78F0; the gate 0x00698490]
#[test]
fn a_trap_switched_off_sends_nothing_and_the_use_still_ends() {
    let (mut w, p, hero) = trap_and_hero();
    if let Some(h) = object(&mut w, p).placeable.as_mut() {
        h.trap.flag = 1;
    }
    object(&mut w, p).disabled_events.insert(TRAP_TRIGGERED);
    assert!(trap_on_use(&mut w, p, hero));
    assert_eq!(w.waiting(), 0);
}

/// When a placeable's trap is triggered, the trap shall immediately queue TRAP_TRIGGERED (16) to it for the next drain,
/// created by it, ungated, object 0 and vector 0 those given. [RaiseTrapTriggered- Event 0x0074F900: 0x0074F962,
/// 0x0074F96E, 0x0074F97A, 0x0074F988; AddEventDeltaTime 0x0064ACE0]
#[test]
fn a_triggered_trap_queues_its_own_event_16_with_the_object_and_place() {
    let (mut w, area) = patched_area(false, false);
    let p = unplaced(&mut w, SHUT_STATE_OF_TRAP);
    w.add_object(p, area, crate::world::area_objects::Entry::Arrival);
    let hero = w.hero();
    object(&mut w, p).disabled_events.insert(TRAP_TRIGGERED);
    let at = Vec3::new(1.0, 2.0, 3.0);
    raise_trap_triggered_event(&mut w, p, hero, at);
    assert_eq!(w.waiting(), 1, "queued all the same");
    let queued = w.take_last_queued(p, TRAP_TRIGGERED).expect("queued");
    assert_eq!(
        (queued.event.kind, queued.event.creator, queued.event.target),
        (TRAP_TRIGGERED, p, p)
    );
    assert_eq!(queued.event.data.objects(), [hero]);
    assert_eq!(queued.event.data.vectors(), [at]);
    assert!(queued.event.data.ints().is_empty());
}

/// The trapped placeable's state, the patched type's shut one.
const SHUT_STATE_OF_TRAP: i32 = 0;

/// When a placeable's trap is triggered, the trap shall immediately take one off the grid's count under the placeable's
/// current patch, its detected value kept. [RaiseTrapTriggered- Event 0x0074F900: UnstampTrapPatch 0x0074E640 at
/// 0x0074F925; ForScript_SetTrapDetected 0x0074FBD0]
#[test]
fn a_sprung_trap_takes_its_count_off_the_grid_in_the_call_and_stays_detected() {
    let (mut w, area) = patched_area(false, false);
    let p = unplaced(&mut w, SHUT_STATE_OF_TRAP);
    w.add_object(p, area, crate::world::area_objects::Entry::Arrival);
    let hero = w.hero();
    w.for_script_set_trap_detected(p, 1, false);
    assert_eq!(cell_under(&w, area).1, 1, "counted");
    words(&mut w, p).load(2);
    raise_trap_triggered_event(&mut w, p, hero, Vec3::ZERO);
    assert_eq!(cell_under(&w, area).1, 1, "no patch for state 2: nothing off");
    words(&mut w, p).load(SHUT_STATE_OF_TRAP);
    raise_trap_triggered_event(&mut w, p, hero, Vec3::ZERO);
    assert_eq!(cell_under(&w, area).1, 0);
    assert_eq!(
        seen(&w, p).placeable.as_ref().unwrap().trap_detected(),
        1,
        "still detected"
    );
    w.for_script_set_trap_detected(p, 0, false);
    assert_eq!(cell_under(&w, area).1, 0, "the undetect's count is at its floor");
}

/// Open item 4: when the controlled creature, moving, enters a placeable's trigger box while the game runs, the trap
/// shall at that update raise PLACEABLE_COLLISION once for the placeable. [RaisePlaceableCollisionEvent 0x0074DAA0;
/// AIUpdate 0x0074D8C0; open item 4]
#[test]
fn open_item_4_the_controlled_creatures_enter_raises_the_collision_once() {
    let set = |pairs: &[(u32, u32)]| pairs.iter().copied().collect::<HashSet<(u32, u32)>>();
    struct Step {
        name: &'static str,
        paused: bool,
        who: u32,
        moving: bool,
        inside: &'static [(u32, u32)],
        raised: &'static [u32],
    }
    #[rustfmt::skip]
    const fn row(name: &'static str, paused: bool, who: u32, moving: bool, inside: &'static [(u32, u32)], raised: &'static [u32]) -> Step {
        Step { name, paused, who, moving, inside, raised }
    }
    #[rustfmt::skip]
    let runs = [
        vec![
            row("the baseline", false, 1, true, &[], &[]),
            row("the enter", false, 1, true, &[(7, 0)], &[7]),
            row("standing in it", false, 1, true, &[(7, 0)], &[]),
            row("the leave", false, 1, true, &[], &[]),
            row("entered again", false, 1, true, &[(7, 0)], &[7]),
        ],
        vec![
            row("the baseline", false, 1, true, &[], &[]),
            row("not moving", false, 1, false, &[(7, 0)], &[]),
            row("already in it: no new enter", false, 1, true, &[(7, 0)], &[]),
            row("control moves to one inside: its baseline", false, 2, true, &[(7, 0), (8, 0)], &[]),
            row("a new box of another placeable", false, 2, true, &[(7, 0), (8, 0), (9, 1)], &[9]),
        ],
        vec![
            row("the baseline", false, 1, true, &[], &[]),
            row("paused", true, 1, true, &[(7, 0)], &[]),
            row("two boxes of one placeable: one event", false, 1, true, &[(7, 0), (7, 1), (8, 0)], &[7, 8]),
            row("a second box entered while in the first", false, 1, true, &[(7, 0), (7, 1), (8, 0), (8, 1)], &[8]),
        ],
    ];
    for run in runs {
        let mut c = PlaceableCollisions::default();
        for step in run {
            assert_eq!(
                c.step(step.paused, step.who, step.moving, &set(step.inside)),
                step.raised,
                "{}",
                step.name
            );
        }
    }
}

/// When a placeable collision is raised, the trap shall immediately queue PLACEABLE_COLLISION (77) to the placeable for
/// the next drain with no delay, created by it, object 0 the creature, ungated. [RaisePlaceableCollisionEvent 0x0074DAA0:
/// 0x0074DB45, AddEventDeltaTime 0x0064ACE0 at 0x0074DB80]
#[test]
fn a_placeable_collision_queues_event_77_with_the_creature() {
    let (mut w, p, hero) = trap_and_hero();
    object(&mut w, p).disabled_events.insert(PLACEABLE_COLLISION);
    raise_placeable_collision_event(&mut w, p, hero);
    assert_eq!(w.waiting(), 1);
    let queued = w
        .take_last_queued(p, PLACEABLE_COLLISION)
        .expect("queued to the placeable");
    assert_eq!(
        (queued.event.creator, queued.event.target, queued.at),
        (p, p, w.world_ms())
    );
    assert_eq!(queued.event.data.objects(), [hero]);
    assert!(queued.event.data.ints().is_empty() && queued.event.data.vectors().is_empty() && queued.script.is_none());
}

/// When a placeable's model enters the scene, the placeable shall immediately grow each box of its trigger twins by 0.2.
/// [CCPlaceable::AddToScene 0x0074F7A0: CALL 0x0074F841; PhysicsObject::CreateTriggerShapes 0x00839140; the float at
/// 0x00AE7524]
#[test]
fn a_placeables_trigger_twins_are_grown_by_a_fifth_of_a_metre() {
    assert_eq!(TRIGGER_MARGIN.to_bits(), 0x3E4C_CCCD);
}

/// When a script runs SetTrapDetected(o, v), the script command shall immediately pop the object, then the int, and
/// give the whole int to a placeable alone. [SETTRAPDETECTED 0x0065A740: 0x0065A756, 0x0065A774, 0x0065A78F,
/// 0x0065A79E; ForScript_SetTrapDetected 0x0074FBD0, 0x0074FBE7]
#[test]
fn set_trap_detected_gives_the_value_to_the_placeable_named() {
    let (mut w, trap) = made();
    let area = seen(&w, trap).area;
    let other = made_in(&mut w, area);
    let detected = |w: &World, o: u32| seen(w, o).placeable.as_ref().map_or(0, |p| p.trap_detected());
    let set = |w: &mut World, o: u32, v: i32| {
        call_with(
            w,
            None,
            OBJECT_INVALID,
            SET_TRAP_DETECTED,
            &[Value::Object(o), Value::Int(v)],
        )
    };
    #[rustfmt::skip]
    let steps = [(1, 1), (3, 3), (0, 0)];
    for (value, held) in steps {
        assert_eq!(set(&mut w, trap, value), [], "it pushes nothing");
        assert_eq!(
            (detected(&w, trap), detected(&w, other)),
            (held, 0),
            "SetTrapDetected {value}"
        );
    }
    let creature = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let trigger = w.add(ObjectType::Trigger, "g", "g", area, Vec3::ZERO);
    for o in [creature, trigger, trigger + 1000] {
        assert_eq!(set(&mut w, o, 1), [], "object {o}: nothing set, the script runs on");
    }
    assert_eq!((detected(&w, creature), detected(&w, trigger)), (0, 0));
}

/// Whenever a placeable's trap detected value is set, the placeable shall glow as a trap. [ForScript_SetTrapDetected
/// 0x0074FBD0; CCObject::UpdateGlow 0x006965E0]
#[test]
fn a_trap_detected_glows_as_a_trap() {
    use crate::world::interact::{GlowLevel, GlowMarks, update_glow};
    let (mut w, p, _) = stage(CHEST, CLOSED);
    for (value, glow) in [(1, GlowLevel::Trapped), (0, GlowLevel::None)] {
        call(&mut w, SET_TRAP_DETECTED, &[Value::Object(p), Value::Int(value)]);
        assert_eq!(update_glow(seen(&w, p), true, true, GlowMarks::default()), glow);
    }
}
