//! A placeable's two events of its own: EVENT_TYPE_TRAP_TRIGGERED (16) by a use or a physics report
//! (`RaiseTrapTriggeredEvent` 0x0074F900) and EVENT_TYPE_PLACEABLE_COLLISION (77) by the controlled creature walking
//! into its trigger boxes (`RaisePlaceableCollisionEvent` 0x0074DAA0); and SetTrapDetected's value and glow
//! (`ForScript_SetTrapDetected` 0x0074FBD0).

use super::*;
use crate::game::traps::{
    PLACEABLE_COLLISION, PlaceableShape, ShapePair, TRAP_TRIGGERED, TRIGGER_MARGIN, TriggerReport, controller_entered,
    on_trigger, raise_placeable_collision_event, raise_trap_triggered_event, still_door,
};
use crate::scripting::commands::names::SET_TRAP_DETECTED;
use crate::world::objects::placeables::placeable_ai_update;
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
    use crate::game::carry_out::use_object;

    // IsEventEnabled (0x00698490) gates the event but cannot turn a trapped use into a normal one.
    for (appearance, disabled) in [(CHEST, false), (DOOR, false), (CHEST, true)] {
        let (mut w, p, user) = stage(appearance, CLOSED);
        words(&mut w, p).trap.flag = 1;
        if disabled {
            w.script_state_mut(p).unwrap().disabled_events.insert(TRAP_TRIGGERED);
        }
        assert_eq!(use_object(&mut w, &DOORS, p, user, OPEN), 1);
        assert_eq!(stored(&w, p), CLOSED);
        assert_eq!(action_in_use(&mut w, p), Value::Int(OPEN));
        let due = w.take_due_for_test();
        if disabled {
            assert!(due.is_empty());
        } else {
            assert_eq!(due.len(), 1);
            let event = &due[0].1;
            assert_eq!((event.kind, due[0].0, event.creator), (EVENT_TRAP_TRIGGERED, p, user));
            assert!(event.data.objects().is_empty() && event.data.ints().is_empty() && event.data.vectors().is_empty());
        }
        words(&mut w, p).trap.flag = 0;
        assert_eq!(use_object(&mut w, &DOORS, p, user, OPEN), 1);
        assert_eq!(events(&mut w, EVENT_USE).len(), 1);
    }
    #[rustfmt::skip]
    let cases = [("no flag", None, false), ("flag 0", Some(0), false), ("a user that is no creature", Some(1), true)];
    for (case, flag, other_user) in cases {
        let (mut w, p, hero) = stage(CHEST, CLOSED);
        if let Some(f) = flag {
            words(&mut w, p).trap.flag = f;
        }
        let user = if other_user {
            w.add(ObjectType::Placeable, "o", "o", 0, Vec3::ZERO)
        } else {
            hero
        };
        assert_eq!(use_object(&mut w, &DOORS, p, user, OPEN), 1, "{case}");
        let due = w.take_due_for_test();
        assert_eq!(due.len(), 1, "{case}");
        assert_eq!(
            (due[0].0, due[0].1.kind, due[0].1.creator),
            (p, EVENT_USE, user),
            "{case}"
        );
    }
}

/// When a placeable's trap is triggered, the trap shall immediately queue TRAP_TRIGGERED (16) to it for the next drain,
/// created by it, ungated, object 0 and vector 0 those given. [RaiseTrapTriggered- Event 0x0074F900: 0x0074F962,
/// 0x0074F96E, 0x0074F97A, 0x0074F988; AddEventDeltaTime 0x0064ACE0]
#[test]
fn a_triggered_trap_queues_its_own_event_16_with_the_object_and_place() {
    let (mut w, area) = patched_area(false);
    let p = unplaced(&mut w, SHUT_STATE_OF_TRAP, false);
    w.add_object(p, area, crate::world::area_objects::Entry::Arrival);
    let hero = w.hero();
    w.script_state_mut(p).unwrap().disabled_events.insert(TRAP_TRIGGERED);
    let at = Vec3::new(1.0, 2.0, 3.0);
    raise_trap_triggered_event(&mut w, p, hero, at);
    assert_eq!(w.queue_len(), 1, "queued all the same");
    let queued = w.take_last_queued(p, TRAP_TRIGGERED).expect("queued");
    assert_eq!(
        (queued.event.kind, queued.event.creator, queued.at),
        (EVENT_TRAP_TRIGGERED, p, w.world_ms())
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
    let (mut w, area) = patched_area(false);
    let p = unplaced(&mut w, SHUT_STATE_OF_TRAP, false);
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
    assert_eq!(w.placeable(p).unwrap().trap_detected(), 1, "still detected");
    w.for_script_set_trap_detected(p, 0, false);
    assert_eq!(cell_under(&w, area).1, 0, "the undetect's count is at its floor");
}

/// When the controlled creature, moving, enters a placeable's trigger twin, the trigger report shall at that substep
/// raise PLACEABLE_COLLISION once for the placeable, though two of its twins are entered together; standing in it shall
/// raise none until it has left and come in again; and a creature that is not the controlled one, or not moving at its
/// enter, shall raise none, then or while it stays. [OnTrigger 0x007E96B0: 0x007E97CC to 0x007E97DA;
/// RaisePlaceableCollisionEvent 0x0074DAA0; AIUpdate 0x0074D8C0]
#[test]
fn the_controlled_creatures_enter_into_a_twin_raises_the_collision_once() {
    use PlaceableShape::Twin;
    let (mut w, p, hero) = trap_and_hero();
    let other = w.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
    crate::game::party::selection::set_selection(&mut w, hero, false);
    let mut report = TriggerReport::default();
    let mut step = |w: &mut World, moving: bool, pairs: &[ShapePair]| {
        w.set_moving(hero, moving);
        w.set_moving(other, true);
        let before = w.queue_len();
        let reports = report.step(&pairs.iter().copied().collect());
        on_trigger(w, &DOORS, &reports);
        placeable_ai_update(w, &Default::default(), p, false, None);
        w.queue_len() - before
    };
    #[rustfmt::skip]
    let steps: [(&str, bool, &[ShapePair], usize); 9] = [
        ("outside", true, &[], 0),
        ("the enter", true, &[(hero, p, Twin(0))], 1),
        ("standing in it", true, &[(hero, p, Twin(0))], 0),
        ("the leave", true, &[], 0),
        ("two twins of one placeable", true, &[(hero, p, Twin(0)), (hero, p, Twin(1))], 1),
        ("another creature enters", true, &[(hero, p, Twin(0)), (hero, p, Twin(1)), (other, p, Twin(0))], 0),
        ("left again", true, &[], 0),
        ("entered standing still", false, &[(hero, p, Twin(0))], 0),
        ("moving in it: no new enter", true, &[(hero, p, Twin(0))], 0),
    ];
    for (name, moving, pairs, raised) in steps {
        assert_eq!(step(&mut w, moving, pairs), raised, "{name}");
    }
}

/// When a placeable collision is raised, the trap shall immediately queue PLACEABLE_COLLISION (77) to the placeable for
/// the next drain with no delay, created by it, object 0 the creature, ungated. [RaisePlaceableCollisionEvent
/// 0x0074DAA0: 0x0074DB45, AddEventDeltaTime 0x0064ACE0 at 0x0074DB80]
#[test]
fn a_placeable_collision_queues_event_77_with_the_creature() {
    let (mut w, p, hero) = trap_and_hero();
    w.script_state_mut(p)
        .unwrap()
        .disabled_events
        .insert(PLACEABLE_COLLISION);
    crate::game::party::selection::set_selection(&mut w, hero, false);
    w.set_moving(hero, true);
    raise_placeable_collision_event(&mut w, &DOORS, p, hero);
    assert_eq!(w.queue_len(), 1);
    let queued = w
        .take_last_queued(p, PLACEABLE_COLLISION)
        .expect("queued to the placeable");
    assert_eq!(
        (queued.event.kind, queued.event.creator, queued.at),
        (77, p, w.world_ms())
    );
    assert_eq!(queued.event.data.objects(), [hero]);
    assert!(queued.event.data.ints().is_empty() && queued.event.data.vectors().is_empty() && queued.script.is_none());
}

/// RaisePlaceableCollisionEvent sets collisionEventRaised (0x0074DAA0). Only AIUpdate
/// (0x0074D8C0) clears it. The host can deliver multiple physics substeps between updates.
#[test]
fn collision_reentry_waits_for_the_next_placeable_update() {
    let (mut w, p, hero) = trap_and_hero();
    w.party_state_mut().selection.put(&[hero]);
    w.set_moving(hero, true);
    let mut report = TriggerReport::default();
    let inside = HashSet::from([(hero, p, PlaceableShape::Twin(0))]);
    for pairs in [&inside, &HashSet::new(), &inside] {
        on_trigger(&mut w, &DOORS, &report.step(pairs));
    }
    assert_eq!(events(&mut w, PLACEABLE_COLLISION).len(), 1);
}

/// UseObject (0x007A78F0), RaiseTrapTriggeredEvent (0x0074F900) and
/// RaisePlaceableCollisionEvent (0x0074DAA0) set creator but leave the target
/// from CScriptEvent's constructor (0x0069BAC0). AddEventDeltaTime (0x0064ACE0)
/// addresses the outer queue entry separately.
#[test]
fn placeable_events_keep_the_script_target_invalid() {
    let (mut w, p, user) = stage(CHEST, CLOSED);
    for flag in [0, 1] {
        words(&mut w, p).trap.flag = flag;
        crate::game::carry_out::use_object(&mut w, &DOORS, p, user, OPEN);
    }
    raise_trap_triggered_event(&mut w, p, user, Vec3::ZERO);
    w.party_state_mut().selection.put(&[user]);
    w.set_moving(user, true);
    raise_placeable_collision_event(&mut w, &DOORS, p, user);
    let queued: Vec<_> = w
        .take_due_for_test()
        .into_iter()
        .map(|(to, event)| (to, event.kind, event.target))
        .collect();
    assert_eq!(queued, [14, 16, 16, 77].map(|kind| (p, kind, OBJECT_INVALID)));
}

/// When a placeable's model enters the scene, the placeable shall immediately grow each box of its trigger twins by
/// 0.2. [CCPlaceable::AddToScene 0x0074F7A0: CALL 0x0074F841; PhysicsObject::CreateTriggerShapes 0x00839140; the float
/// at 0x00AE7524]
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
    let area = w.place(trap).unwrap().area;
    let other = made_in(&mut w, area);
    let detected = |w: &World, o: u32| w.placeable(o).map_or(0, super::super::Placeable::trap_detected);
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
    assert!(w.placeable(creature).is_none() && w.placeable(trigger).is_none());
}

/// Whenever a placeable's trap detected value is set, the placeable shall glow as a trap. [ForScript_SetTrapDetected
/// 0x0074FBD0; CCObject::UpdateGlow 0x006965E0]
#[test]
fn a_trap_detected_glows_as_a_trap() {
    use crate::world::interact::{GlowLevel, GlowMarks, update_glow};
    let (mut w, p, _) = stage(CHEST, CLOSED);
    for (value, glow) in [(1, GlowLevel::Trapped), (0, GlowLevel::None)] {
        call(&mut w, SET_TRAP_DETECTED, &[Value::Object(p), Value::Int(value)]);
        assert_eq!(update_glow(w.placeable(p), true, true, GlowMarks::default()), glow);
    }
}

/// When a creature's controller capsule begins to overlap a shape of a placeable, the physics report shall trigger that
/// placeable's trap once for the shape, the creature the event's object, whatever the placeable's TrapFlag and
/// whichever creature it is; while the capsule stays it shall report a stay each step and no further enter, until the
/// capsule has left and comes in again. [CPhysicsTriggerReport::OnTrigger 0x007E96B0: 0x007E96B4, 0x007E96C3,
/// 0x007E96D0, 0x007E9735, 0x007E9740; FinishCreateActor's group 8 at 0x00839EB9; the scene's pair (8, 4) in
/// PhysicsScene's constructor 0x0082DA80]
#[test]
fn a_controller_entering_a_placeables_shape_springs_its_trap_once_and_then_stays() {
    use PlaceableShape::Own;
    let set = |pairs: &[ShapePair]| pairs.iter().copied().collect::<HashSet<ShapePair>>();
    let mut edges = TriggerReport::default();
    let (mut w, p, hero) = trap_and_hero();
    let other = w.add(ObjectType::Creature, "other", "other", 0, Vec3::ZERO);
    w.party_state_mut().selection.put(&[hero]);

    let a = (hero, p, Own(0));
    let b = (other, p, Own(0));
    let steps: &[(&[ShapePair], Option<u32>)] = &[
        (&[a], Some(hero)),
        (&[a, b], Some(other)),
        (&[b], None),
        (&[a, b], Some(hero)),
    ];
    for &(pairs, expected) in steps {
        on_trigger(&mut w, &DOORS, &edges.step(&set(pairs)));
        let due = w.take_due_for_test();
        assert_eq!(due.len(), usize::from(expected.is_some()), "{pairs:?}");
        if let Some(creature) = expected {
            let (to, event) = &due[0];
            assert_eq!((event.kind, event.creator, *to), (EVENT_TRAP_TRIGGERED, p, p));
            assert_eq!(event.data.objects(), [creature]);
        }
    }
    assert!(
        !controller_entered(&mut w, hero, hero, Vec3::ZERO),
        "the other shape's owner is no placeable"
    );
    assert!(w.take_last_queued(hero, TRAP_TRIGGERED).is_none());
}

/// While a creature's capsule stays in a placeable's shape, the physics report shall put the creature back only where
/// the placeable is a door whose state change is not under way: a door is moving from its state change until its
/// animation ends, and a placeable that is no door never counts. [OnTrigger 0x007E96B0: 0x007E979A, 0x007E97A7;
/// ForScript_SetPlaceableState 0x0074F9D0: 0x0074F9FD, 0x0074FA06; CCPlaceable::OnAnimationEvent 0x0074C360]
#[test]
fn a_door_counts_as_still_until_its_state_changes_and_again_when_its_animation_ends() {
    let (mut w, door, _) = stage(DOOR, CLOSED);
    assert!(still_door(&w, &DOORS, door), "as made");
    set_state(&mut w, door, OPENED);
    assert!(!still_door(&w, &DOORS, door), "moving from the change");
    super::super::placeable_animation_done(&mut w, &DOORS, door);
    assert!(still_door(&w, &DOORS, door), "still again at the animation's end");
    let (mut w, chest, _) = stage(CHEST, CLOSED);
    assert!(!still_door(&w, &DOORS, chest), "no door");
    set_state(&mut w, chest, OPENED);
    assert!(!still_door(&w, &DOORS, chest));
}

/// When the controlled creature, moving, enters one of a placeable's twins and then another before the placeable's
/// next update, the second enter shall raise no PLACEABLE_COLLISION; after the update an enter shall raise it again.
/// [RaisePlaceableCollisionEvent 0x0074DAA0: the byte +0x6CD tested and set; AIUpdate 0x0074D8C0: cleared at
/// 0x0074D9D0]
#[test]
fn a_placeable_raises_its_collision_once_between_two_of_its_updates() {
    use PlaceableShape::Twin;
    let (mut w, p, hero) = trap_and_hero();
    crate::game::party::selection::set_selection(&mut w, hero, false);
    w.set_moving(hero, true);
    let mut report = TriggerReport::default();
    let mut step = |w: &mut World, pairs: &[ShapePair]| {
        let before = w.queue_len();
        on_trigger(w, &DOORS, &report.step(&pairs.iter().copied().collect()));
        w.queue_len() - before
    };
    assert_eq!(step(&mut w, &[(hero, p, Twin(0))]), 1, "the first twin");
    assert_eq!(
        step(&mut w, &[(hero, p, Twin(1))]),
        0,
        "the second twin, no update between"
    );
    placeable_ai_update(&mut w, &Default::default(), p, false, None);
    assert_eq!(step(&mut w, &[(hero, p, Twin(0))]), 1, "after the update");
}
