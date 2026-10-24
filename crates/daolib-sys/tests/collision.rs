//! The controller's sweep against the other creatures' capsules, with no level: install-free.

use daolib_sys::Collision;

/// A capsule of radius 0.4, its cylinder 1.0 tall, swept 1 m along x.
const RADIUS: f32 = 0.4;
const HEIGHT: f32 = 1.0;
const MOTION: [f32; 3] = [1.0, 0.0, 0.0];

#[test]
fn another_capsule_ahead_is_touched_on_the_way() {
    let scene = Collision::new();
    let other = [[1.2, 0.0, 0.0, HEIGHT, RADIUS]];
    let hit = scene
        .sweep_first([0.0, 0.0, 0.0], HEIGHT, RADIUS, MOTION, 0, &other)
        .expect("the capsule 1.2 m ahead is met");
    assert_eq!(hit.other, Some(0));
    assert!((hit.t - 0.4).abs() < 0.01, "met after 0.4 m of the 1 m, not {}", hit.t);
}

/// PhysX 5's `CollideGeoms` (CctCharacterController.cpp) with no overlap recovery drops a contact at distance 0: a
/// creature standing inside another walks out of it, either way (#246; the game's nxcharacter.dll, as an oracle, does
/// the same).
#[test]
fn another_capsule_already_overlapped_is_no_touch() {
    let scene = Collision::new();
    for x in [0.35, -0.35, 0.0] {
        let other = [[x, 0.0, 0.0, HEIGHT, RADIUS]];
        assert!(
            scene
                .sweep_first([0.0, 0.0, 0.0], HEIGHT, RADIUS, MOTION, 0, &other)
                .is_none(),
            "a capsule overlapped at x {x} holds nothing back"
        );
    }
}

/// The overlapped one ignored, one farther on still stops the sweep.
#[test]
fn an_overlapped_capsule_does_not_hide_one_farther_on() {
    let scene = Collision::new();
    let others = [[0.3, 0.0, 0.0, HEIGHT, RADIUS], [1.5, 0.0, 0.0, HEIGHT, RADIUS]];
    let hit = scene
        .sweep_first([0.0, 0.0, 0.0], HEIGHT, RADIUS, MOTION, 0, &others)
        .expect("the second capsule is met");
    assert_eq!(hit.other, Some(1));
}
