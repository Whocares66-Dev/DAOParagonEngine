//! A creature's triggers (its +0xBA8, the set `IsInTrigger` reads) as `CCCreature::SetActive` (0x006B5D90) refreshes them
//! inside the call (DAOLib dev/PARTY.md, "A creature's triggers are refreshed in the call").

mod common;

use common::{call, call_counted, creature, events, world};
use paragon_core::script_commands::{IS_IN_TRIGGER, SET_CREATURE_PROPERTY, SET_OBJECT_ACTIVE, SET_POSITION};
use paragon_core::{ObjectType, Value};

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

/// The script's SetPosition (0x006554B0) calls `CCObject::SetPosition(p, 0)` (CALL 0x0065567F): a place equal to the creature's
/// own returns at 0x0069555E before OnPositionChanged, so a stale trigger set is not refreshed and nothing is queued.
#[test]
fn script_set_position_to_its_own_place_refreshes_nothing_0x0069555e() {
    let (mut w, trigger, c) = plate([5.0, 0.0, 0.0]);
    w.get_mut(c).unwrap().creature.regions.push(trigger);
    set_position(&mut w, c, 5.0);
    assert_eq!(w.get(c).unwrap().creature.regions, [trigger], "the set left as it was");
    assert!(kinds(&mut w, trigger).is_empty());
    // A place other than its own: the handler runs, the stale set emptied, its EXIT queued.
    set_position(&mut w, c, 6.0);
    assert!(w.get(c).unwrap().creature.regions.is_empty());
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

/// Fixture: The one safe place the walk grid below finds, inside the plate trigger of [`plate`].
const SAFE: [f32; 3] = [0.5, 0.0, 0.0];
/// Fixture: Where the creature stands before the deathblow ends, outside the plate.
const OUTSIDE: [f32; 3] = [3.0, 0.0, 0.0];

/// A walk grid that finds the one safe place [`SAFE`].
struct SafePlace;

impl paragon_core::Data for SafePlace {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn snap_location(
        &self,
        _: [f32; 3],
        _: f32,
        _: Option<[f32; 2]>,
        _: &paragon_core::SafeProbe,
    ) -> Option<Option<[f32; 3]>> {
        Some(Some(SAFE))
    }
}

/// `Commands::DeathblowEnd` 0x00747403 to 0x00747459: the creature is put on the safe place by `CCObject::SetPosition(found, 0)`
/// (0x00695540), whose handler `CCCreature::OnPositionChanged` (0x006B5EF0) ends with `RefreshTriggerMembership` (0x006B610A): the
/// triggers it now stands in are its set at once, its ENTER queued.
#[test]
fn deathblow_end_0x00747403_refreshes_the_triggers_as_set_position_does() {
    let (mut w, trigger, c) = plate(OUTSIDE);
    w.deathblow_ends.push(c);
    let mut f = paragon_core::Functions::new(&mut w);
    f.data = Some(&SafePlace);
    f.deathblow_safe_places();
    assert_eq!(w.get(c).unwrap().position, SAFE);
    assert_eq!(
        call(&mut w, c, IS_IN_TRIGGER, &[Value::Object(c), Value::Object(trigger)]),
        [Value::Int(1)]
    );
    assert!(events(&mut w).iter().any(|e| e.0 == trigger && e.1 == ENTER));
}

/// `Commands::DeathblowEnd`'s `SetPosition(found, 0)` (0x00695540) with the found place equal to the creature's own: nothing
/// (0x0069555E), its stale set kept and nothing queued. Exact equality, not a tolerance.
#[test]
fn deathblow_end_at_its_own_place_refreshes_nothing_0x0069555e() {
    let (mut w, trigger, c) = plate(SAFE);
    w.get_mut(c).unwrap().creature.regions.clear();
    w.deathblow_ends.push(c);
    let mut f = paragon_core::Functions::new(&mut w);
    f.data = Some(&SafePlace);
    f.deathblow_safe_places();
    assert_eq!(w.get(c).unwrap().position, SAFE);
    assert!(w.get(c).unwrap().creature.regions.is_empty(), "no refresh");
    assert!(!events(&mut w).iter().any(|e| e.0 == trigger));
}
