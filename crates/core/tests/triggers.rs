//! A creature's triggers (its +0xBA8, the set `IsInTrigger` reads) as `CCCreature::SetActive` (0x006B5D90) refreshes them
//! inside the call (DAOLib dev/PARTY.md, "A creature's triggers are refreshed in the call").

mod common;

use common::{call, call_counted, creature, events, world};
use paragon_core::{ObjectType, Value};

const IS_IN_TRIGGER: u16 = 39;
const SET_OBJECT_ACTIVE: u16 = 140;
/// script.ldf's `EVENT_TYPE_ENTER` and `EVENT_TYPE_EXIT`.
const ENTER: i32 = 8;
const EXIT: i32 = 9;

/// `CCCreature::SetActive` calls `RefreshTriggerMembership` (0x006B2F70) at 0x006B5E84, after the base SetActive wrote
/// +0x2C5: activated where it stands in a trigger, the creature is in it before any frame passes, its ENTER queued
/// (`AddEventNow`, drained by `AIMaster::Update`); deactivated, it is in none at once, its EXIT queued.
#[test]
fn set_active_refreshes_the_trigger_set_inside_the_call() {
    let (mut w, area) = world();
    let trigger = w.add(ObjectType::Trigger, "t", "t", area, [0.0; 3]);
    w.get_mut(trigger).unwrap().script = "plate".into();
    w.triggers = vec![(trigger, vec![[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]])];
    let c = creature(&mut w, area, 0, [0.5, 0.0, 0.0]);
    w.get_mut(c).unwrap().active = false;
    let inside = |w: &mut paragon_core::World| {
        call(w, c, IS_IN_TRIGGER, &[Value::Object(c), Value::Object(trigger)]) == [Value::Int(1)]
    };
    assert!(!inside(&mut w));
    let set_active = |w: &mut paragon_core::World, on: i32| {
        call(
            w,
            c,
            SET_OBJECT_ACTIVE,
            &[Value::Object(c), Value::Int(on), Value::Int(0), Value::Int(0)],
        );
    };
    set_active(&mut w, 1);
    assert!(inside(&mut w), "in the trigger before the next frame");
    let kinds = |w: &mut paragon_core::World| -> Vec<i32> {
        events(w).into_iter().filter(|e| e.0 == trigger).map(|e| e.1).collect()
    };
    assert_eq!(kinds(&mut w), [ENTER]);
    set_active(&mut w, 0);
    assert!(!inside(&mut w), "out of it at once");
    assert_eq!(kinds(&mut w), [EXIT]);
}

const SET_POSITION: u16 = 22;
const SET_CREATURE_PROPERTY: u16 = 740;
/// A property's current value (`PROPERTY_VALUE_CURRENT`).
const CURRENT: i32 = 3;

/// A world with a plate trigger over (-1..1, -1..1) and a living, active creature at `at`, its trigger set not yet refreshed.
fn plate(at: [f32; 3]) -> (paragon_core::World, u32, u32) {
    let (mut w, area) = world();
    let trigger = w.add(ObjectType::Trigger, "t", "t", area, [0.0; 3]);
    w.get_mut(trigger).unwrap().script = "plate".into();
    w.triggers = vec![(trigger, vec![[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]])];
    let c = creature(&mut w, area, 0, at);
    common::set_health(&mut w, c, 10.0);
    (w, trigger, c)
}

/// `SetPosition(c, (x, 0, 0), 0)`: the vector is three cells (popped z first) and one argument.
fn set_position(w: &mut paragon_core::World, c: u32, x: f32) {
    let cells = [
        Value::Object(c),
        Value::Float(0.0),
        Value::Float(0.0),
        Value::Float(x),
        Value::Int(0),
    ];
    call_counted(w, c, SET_POSITION, &cells, 3);
}

fn is_in(w: &mut paragon_core::World, c: u32, trigger: u32) -> bool {
    call(w, c, IS_IN_TRIGGER, &[Value::Object(c), Value::Object(trigger)]) == [Value::Int(1)]
}

fn kinds(w: &mut paragon_core::World, trigger: u32) -> Vec<i32> {
    events(w).into_iter().filter(|e| e.0 == trigger).map(|e| e.1).collect()
}

/// `SetPosition(p, 0)` of a creature: `OnPositionChanged` calls `RefreshTriggerMembership` at 0x006B610A inside the call, so
/// the set is read at once and the ENTER and EXIT are queued, where a move undone before the frame would have raised none.
#[test]
fn set_position_refreshes_the_trigger_set_inside_the_call_0x006b610a() {
    // `RefreshTriggerMembership` 0x006B2F70, called in place from the position set, a health change and a death.
    let (mut w, trigger, c) = plate([5.0, 0.0, 0.0]);
    // Away from it (the old set empty and nothing found, 0x006B301F): nothing raised.
    set_position(&mut w, c, 6.0);
    assert!(kinds(&mut w, trigger).is_empty());
    set_position(&mut w, c, 0.5);
    assert!(is_in(&mut w, c, trigger), "in the set before the next frame");
    assert_eq!(kinds(&mut w, trigger), [ENTER]);
    set_position(&mut w, c, 5.0);
    assert!(!is_in(&mut w, c, trigger));
    assert_eq!(kinds(&mut w, trigger), [EXIT]);
}

/// A creature whose health reaches 0 is dead (`CCCreature::IsDead` 0x006A3660), so the query is skipped (0x006B3002) and the
/// old set, not empty (0x006B2FCF, 0x006B301B), is left: `OnDeath` (slot 0x78, `RefreshTriggerMembership` at 0x006B367D)
/// queues its EXIT inside the health write; the revive (0x006BC5E4) finds the set again, its ENTER queued, in the call.
#[test]
fn a_death_and_a_revive_refresh_the_trigger_set_in_the_call_0x006b367d() {
    let (mut w, trigger, c) = plate([0.5, 0.0, 0.0]);
    w.get_mut(c).unwrap().active = false;
    // Active where it stands: the set is found (0x006B2FF2 not taken, 0x006B302F: an event was raised, the set stored).
    call(
        &mut w,
        c,
        SET_OBJECT_ACTIVE,
        &[Value::Object(c), Value::Int(1), Value::Int(0), Value::Int(0)],
    );
    assert!(is_in(&mut w, c, trigger));
    assert_eq!(kinds(&mut w, trigger), [ENTER]);
    let health = |w: &mut paragon_core::World, value: f32| {
        call(
            w,
            c,
            SET_CREATURE_PROPERTY,
            &[
                Value::Object(c),
                Value::Int(7),
                Value::Float(value),
                Value::Int(CURRENT),
            ],
        );
    };
    health(&mut w, 0.0);
    assert!(!is_in(&mut w, c, trigger), "dead: in no region at once");
    assert_eq!(kinds(&mut w, trigger), [EXIT]);
    health(&mut w, 5.0);
    assert!(is_in(&mut w, c, trigger), "revived: in the region again at once");
    assert_eq!(kinds(&mut w, trigger), [ENTER]);
    // Not active (slot 0x6C, `CCObject::IsActive`: 0x006B2FF2 taken): the query is skipped, the set emptied, the EXIT queued.
    call(
        &mut w,
        c,
        SET_OBJECT_ACTIVE,
        &[Value::Object(c), Value::Int(0), Value::Int(0), Value::Int(0)],
    );
    assert!(!is_in(&mut w, c, trigger));
    assert_eq!(kinds(&mut w, trigger), [EXIT]);
}

/// `RefreshTriggerMembership` returns at once for a creature with no area (0x006B2FA6): nothing is raised and no set kept.
#[test]
fn refresh_trigger_membership_does_nothing_without_an_area_0x006b2fa6() {
    let (mut w, trigger, c) = plate([0.5, 0.0, 0.0]);
    w.get_mut(c).unwrap().area = paragon_core::OBJECT_INVALID;
    set_position(&mut w, c, 0.4);
    assert!(kinds(&mut w, trigger).is_empty());
    assert!(!is_in(&mut w, c, trigger));
}
