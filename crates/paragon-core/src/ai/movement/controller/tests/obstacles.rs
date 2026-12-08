use super::{Vec3, meets, met, rebuild};
use crate::test_support::{creature, world};
use crate::world::state::object::ObjectType;

/// `Controller::move` (0x10005FC0) meets the controllers of the mover's own scene: the area's creatures
/// (`SceneCreatures`, kept by the frame's rebuild and joined by a creature made since), and no other object of the
/// world.
#[test]
fn obstacles_are_the_scenes_creatures() {
    // A placeable beside it is no creature of the scene.
    /// Fixture: where the placeable stands, within the walker's reach.
    const PLACEABLE_AT: Vec3 = Vec3::new(1.5, 0.0, 0.0);

    let (mut w, area) = world();
    let walker = creature(&mut w, area, 0, Vec3::ZERO);
    // A creature made in the area is in its scene at once, before any rebuild.
    creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    assert!(met(&mut w, walker).contains(&Vec3::new(1.0, 0.0, 0.0)));
    w.add(ObjectType::Placeable, "p", "p", area, PLACEABLE_AT);
    rebuild(&mut w);
    let after = met(&mut w, walker);
    assert!(after.contains(&Vec3::new(1.0, 0.0, 0.0)));
    assert!(!after.contains(&PLACEABLE_AT));
}

/// While a creature has no physics controller (a ghost, an inactive creature, a corpse whose DEATH was raised),
/// another creature's move shall not meet it; a creature that is still dying shall be met until its DEATH.
/// [CCCreature::CreatePhysicsController 0x006B1ED0: 0x006B1F11, 0x006B1F29, 0x006B1FBE; SetGhost 0x006BBFC0;
/// sub-action 51 0x007AAC10's DestroyPhysicsController after DEATH]
#[test]
fn a_creature_with_no_physics_controller_is_no_obstacle() {
    let (mut w, area) = world();
    let walker = creature(&mut w, area, 0, Vec3::ZERO);
    let other = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    crate::test_support::set_health(&mut w, other, 10.0);
    assert!(meets(&mut w, walker, other));
    // A ghost.
    w.creature_data_mut(other).controller.ghost = 1;
    assert!(!meets(&mut w, walker, other));
    w.creature_data_mut(other).controller.ghost = 0;
    // An inactive creature.
    w.activity_mut(other).unwrap().active = false;
    assert!(!meets(&mut w, walker, other));
    w.activity_mut(other).unwrap().active = true;
    assert!(meets(&mut w, walker, other));
    // Dying, its DEATH not yet raised: the controller it had still stands.
    crate::test_support::set_health(&mut w, other, 0.0);
    w.deaths_mut().dying.push(crate::world::state::death_effect::Dying {
        creature: other,
        killer: walker,
        due: None,
    });
    assert!(meets(&mut w, walker, other));
    // Its DEATH raised (the entry gone): a corpse, with no controller.
    w.deaths_mut().dying.clear();
    assert!(!meets(&mut w, walker, other));
}
