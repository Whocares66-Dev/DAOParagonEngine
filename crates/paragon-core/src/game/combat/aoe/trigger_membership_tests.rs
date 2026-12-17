use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::commands::names::IS_IN_TRIGGER;
use crate::scripting::value::Value;
use crate::test_support::{call, creature, events, set_health, world};
use crate::world::state::object::ObjectType;

use super::ENTER;

/// A world with a plate trigger over (-1..1, -1..1) and a living, active creature at `at`, its trigger set not yet
/// refreshed.
fn plate(at: Vec3) -> (crate::world::World, u32, u32) {
    let (mut w, area) = world();
    let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    w.script_state_mut(trigger).unwrap().script = "plate".into();
    w.set_trigger_outlines(vec![(
        trigger,
        vec![
            Vec2::new(-1.0, -1.0),
            Vec2::new(1.0, -1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(-1.0, 1.0),
        ],
    )]);
    let c = creature(&mut w, area, 0, at);
    set_health(&mut w, c, 10.0);
    (w, trigger, c)
}

/// Fixture: The one safe place the walk grid below finds, inside the plate trigger of [`plate`].
const SAFE: Vec3 = Vec3::new(0.5, 0.0, 0.0);
/// Fixture: Where the creature stands before the deathblow ends, outside the plate.
const OUTSIDE: Vec3 = Vec3::new(3.0, 0.0, 0.0);

/// A walk grid that finds the one safe place [`SAFE`].
fn safe_place() -> crate::test_support::Collision {
    crate::test_support::Collision {
        safe: Some(Some(SAFE)),
        ..crate::test_support::Collision::default()
    }
}

/// `c`'s deathblow command ended as cleared, over [`safe_place`]'s walk grid: its end (`Commands::DeathblowEnd`
/// 0x00747360) looks for the safe place inside it.
fn end_deathblow(w: &mut crate::world::World, c: u32) {
    w.orders_mut(c).unwrap().current = Some(crate::game::commands::CommandData {
        kind: crate::game::commands::DEATHBLOW,
        ..Default::default()
    });
    assert!(w.clear_current_command(&safe_place(), c, true, true));
}

/// `Commands::DeathblowEnd` 0x00747403 to 0x00747459: the creature is put on the safe place by
/// `CCObject::SetPosition(found, 0)` (0x00695540), whose handler `CCCreature::OnPositionChanged` (0x006B5EF0) ends
/// with `RefreshTriggerMembership` (0x006B610A): the triggers it now stands in are its set at once, its ENTER
/// queued.
#[test]
fn deathblow_end_0x00747403_refreshes_the_triggers_as_set_position_does() {
    let (mut w, trigger, c) = plate(OUTSIDE);
    end_deathblow(&mut w, c);
    assert_eq!(w.place(c).unwrap().position, SAFE);
    assert_eq!(
        call(&mut w, c, IS_IN_TRIGGER, &[Value::Object(c), Value::Object(trigger)]),
        [Value::Int(1)]
    );
    assert!(events(&mut w).iter().any(|e| e.0 == trigger && e.1 == ENTER));
}

/// `Commands::DeathblowEnd`'s `SetPosition(found, 0)` (0x00695540) with the found place equal to the creature's
/// own: nothing (0x0069555E), its stale set kept and nothing queued. Exact equality, not a tolerance.
#[test]
fn deathblow_end_at_its_own_place_refreshes_nothing_0x0069555e() {
    let (mut w, trigger, c) = plate(SAFE);
    w.creature_data_mut(c).regions.clear();
    end_deathblow(&mut w, c);
    assert_eq!(w.place(c).unwrap().position, SAFE);
    assert!(w.creature_data(c).regions.is_empty(), "no refresh");
    assert!(!events(&mut w).iter().any(|e| e.0 == trigger));
}
