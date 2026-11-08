//! A creature's triggers (its +0xBA8, the set `IsInTrigger` reads) as `CCCreature::SetActive` (0x006B5D90) refreshes them
//! inside the call (DAOLib dev/PARTY.md, "A creature's triggers are refreshed in the call").

mod common;

use common::{call, creature, events, world};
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
