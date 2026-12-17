//! Object event switches.

use super::area_with;
use crate::math::Vec3;
use crate::scripting::events::gated;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// `EnablevEvent` (`CCObject::SetEventEnabled` 0x00698C00) switches one event type off and on for one object; the
/// others pass.
#[test]
fn an_event_type_switched_off_stays_off_for_that_object_alone() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let a = world.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
    let b = world.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
    // DeliverEventScript consults the gate at 0x00698490 before running the script.
    world.set_event_enabled(a, 7, false);
    assert!(gated(&world, a, 7));
    assert!(!gated(&world, b, 7));
    assert!(!gated(&world, a, 8));
    world.set_event_enabled(a, 8, false);
    world.set_event_enabled(a, 7, true);
    assert!(!gated(&world, a, 7));
    assert!(gated(&world, a, 8));
}
