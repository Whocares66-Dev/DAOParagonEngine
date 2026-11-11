//! A creature's controller turned off (`CCCreature::DisableControllerCollision` 0x006A0DF0).

mod common;

use common::{creature, world};
use paragon_core::movement::{INTERACTION_COUNT, MANUAL_PLACEMENT, disable_controller_collision, obstacles};
use paragon_core::{Functions, ObjectType};
use std::collections::HashMap;

/// The death clip's event 0x23 (and `Fly`) set the interaction count to 0 (0x0069EBB0: the controller is EXCLUDEd) and the
/// manual placement flag (0x006A0E02): the creature is no obstacle in another's sweep, and is placed plainly.
#[test]
fn disable_controller_collision_excludes_the_controller_and_sets_manual_placement_0x006a0e02() {
    let (mut w, area) = world();
    let walker = creature(&mut w, area, 0, [0.0; 3]);
    let other = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    let blocking = |w: &mut paragon_core::World| {
        let f = Functions::new(w);
        obstacles(&f, walker, &HashMap::new(), [1.0, 0.0]).len()
    };
    common::set_health(&mut w, other, 10.0);
    assert_eq!(blocking(&mut w), 1);
    assert!(!w.get(other).unwrap().state.contains_key(MANUAL_PLACEMENT));
    disable_controller_collision(&mut w, other);
    assert_eq!(w.get(other).unwrap().state[INTERACTION_COUNT], 0);
    assert_eq!(w.get(other).unwrap().state[MANUAL_PLACEMENT], 1);
    assert_eq!(blocking(&mut w), 0);
    // A placeable has no controller: nothing is set.
    let door = w.add(ObjectType::Placeable, "d", "d", area, [2.0, 0.0, 0.0]);
    disable_controller_collision(&mut w, door);
    assert!(!w.get(door).unwrap().state.contains_key(MANUAL_PLACEMENT));
}
