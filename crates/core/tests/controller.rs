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

/// apr_base rows for the decay behaviour of an appearance: 2 for appearance 2, else 0.
struct Decay;

impl paragon_core::Data for Decay {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn decay_behaviour(&self, appearance: i32) -> Option<i32> {
        Some(if appearance == 2 { 2 } else { 0 })
    }
}

/// A dead creature is placed plainly where `CreatePhysicsController` builds no capsule (0x006B1ED0: dead with a decay behaviour
/// other than 2, `CMP EAX, 2` at 0x006B1F36) or once its event set the manual placement flag (0x006A0E02); one of decay behaviour 2
/// keeps its capsule until then, and one alive is never placed plainly.
#[test]
fn plain_placed_follows_the_capsule_condition_0x006b1f36() {
    let (mut w, area) = world();
    let corpse = creature(&mut w, area, 0, [3.0, 0.0, 0.0]);
    let kept = creature(&mut w, area, 0, [4.0, 0.0, 0.0]);
    let alive = creature(&mut w, area, 0, [5.0, 0.0, 0.0]);
    for c in [corpse, kept, alive] {
        common::set_health(&mut w, c, if c == alive { 10.0 } else { 0.0 });
    }
    w.get_mut(kept).unwrap().appearance = 2;
    let d = Decay;
    assert!(paragon_core::movement::plain_placed(&mut w, Some(&d), corpse));
    assert!(
        !paragon_core::movement::plain_placed(&mut w, Some(&d), kept),
        "decay 2: the capsule stays"
    );
    assert!(!paragon_core::movement::plain_placed(&mut w, Some(&d), alive));
    disable_controller_collision(&mut w, kept);
    assert!(
        paragon_core::movement::plain_placed(&mut w, Some(&d), kept),
        "+0x420 set"
    );
}
