//! SpeedTree collision actor tests and empty-prop group mask tests.

use super::{Collision, TREE_MASK, near, object, tree};

/// `PhysicsActor::GetGroupsMask` 0x0081E6C0: with no actor and no shape the OR is never taken and the answer is the
/// zeroed accumulator (0x0081E6CB), 0.
#[test]
fn physics_actor_get_groups_mask_of_no_shapes_is_zero() {
    let scene = Collision::new();
    assert_eq!(scene.prop_own_mask(0), 0);
    assert_eq!(scene.prop_own_mask(7), 0);
}

/// 0x00531444: with no collision object the actor is not made; nothing is added and nothing is met, and a tree
/// beside it with objects still gets its own.
#[test]
fn create_physics_actor_makes_nothing_for_a_tree_without_collision_objects() {
    let mut scene = Collision::new();
    assert_eq!(scene.add_trees(&[tree(Vec::new(), [10.0, 0.0, 0.0], 0.0, 1.0)]), 0);
    assert!(scene.cast([0.0, 0.0, 0.0], [20.0, 0.0, 0.0], u32::MAX).is_none());

    let sphere = object(0, [0.0; 3], [1.0, 0.0, 0.0], [0.0; 3]);
    let added = scene.add_trees(&[
        tree(Vec::new(), [10.0, 0.0, 0.0], 0.0, 1.0),
        tree(vec![sphere], [30.0, 0.0, 0.0], 0.0, 1.0),
    ]);
    assert_eq!(added, 1);
    assert!(scene.cast([0.0, 0.0, 0.0], [20.0, 0.0, 0.0], u32::MAX).is_none());
    assert!(scene.cast([20.0, 0.0, 0.0], [40.0, 0.0, 0.0], u32::MAX).is_some());
}

/// Type 0: `SphereShapePrototype(scale * dimensions[0])` (0x005315AA).
#[test]
fn create_physics_actor_makes_a_sphere_of_the_scaled_radius() {
    let mut scene = Collision::new();
    let sphere = object(0, [0.0; 3], [2.0, 9.0, 9.0], [0.0; 3]);
    assert_eq!(scene.add_trees(&[tree(vec![sphere], [10.0, 0.0, 0.0], 0.0, 0.5)]), 1);
    let hit = scene
        .cast([0.0, 0.0, 0.0], [20.0, 0.0, 0.0], TREE_MASK)
        .expect("the sphere is met");
    assert!(near(hit.point[0], 9.0), "radius 2 * 0.5 = 1: met at {:?}", hit.point);
    assert!(
        scene.cast([0.0, 0.0, 1.2], [20.0, 0.0, 1.2], TREE_MASK).is_none(),
        "no higher than 1"
    );
    assert!(scene.cast([10.0, 0.0, 10.0], [10.0, 0.0, 1.2], TREE_MASK).is_none());
}

/// Type 1: `CapsuleShapePrototype(scale * dimensions[0], scale * dimensions[1])` (0x0053155C-0x00531583), the
/// radius and the height between the caps' centres, stood up along z from the ground by its prototype (0x0052D380:
/// centre at radius + height / 2).
#[test]
fn create_physics_actor_makes_a_capsule_of_the_scaled_radius_and_height_standing_up() {
    let mut scene = Collision::new();
    let capsule = object(1, [0.0; 3], [0.5, 2.0, 9.0], [0.0; 3]);
    assert_eq!(scene.add_trees(&[tree(vec![capsule], [10.0, 0.0, 0.0], 0.0, 2.0)]), 1);
    // Radius 1, height 4: from z 0 to 1 + 4 + 1 = 6, its axis at (10, 0).
    let hit = scene
        .cast([0.0, 0.0, 3.0], [20.0, 0.0, 3.0], TREE_MASK)
        .expect("the trunk is met");
    assert!(near(hit.point[0], 9.0), "radius 1: met at {:?}", hit.point);
    let top = scene
        .cast([10.0, 0.0, 20.0], [10.0, 0.0, -20.0], TREE_MASK)
        .expect("the top cap is met");
    assert!(near(top.point[2], 6.0), "top at 6: met at {:?}", top.point);
    let bottom = scene
        .cast([10.0, 0.0, -20.0], [10.0, 0.0, 20.0], TREE_MASK)
        .expect("the bottom cap is met");
    assert!(near(bottom.point[2], 0.0), "bottom at 0: met at {:?}", bottom.point);
    let side = scene
        .cast([10.0, -20.0, 3.0], [10.0, 20.0, 3.0], TREE_MASK)
        .expect("met across y");
    assert!(
        near(side.point[1], -1.0),
        "as wide in y as in x: met at {:?}",
        side.point
    );
}

/// Type 2: `BoxShapePrototype` of (scale * dimensions[0], scale * dimensions[1], scale * dimensions[2])
/// (0x005314D4-0x00531535), each a half-extent.
#[test]
fn create_physics_actor_makes_a_box_of_the_scaled_dimensions() {
    let mut scene = Collision::new();
    let cube = object(2, [0.0; 3], [0.5, 1.0, 1.5], [0.0; 3]);
    assert_eq!(scene.add_trees(&[tree(vec![cube], [10.0, 0.0, 0.0], 0.0, 2.0)]), 1);
    let x = scene
        .cast([0.0, 0.0, 0.0], [20.0, 0.0, 0.0], TREE_MASK)
        .expect("met along x");
    assert!(near(x.point[0], 9.0), "half-extent 1 in x: {:?}", x.point);
    let y = scene
        .cast([10.0, -20.0, 0.0], [10.0, 20.0, 0.0], TREE_MASK)
        .expect("met along y");
    assert!(near(y.point[1], -2.0), "half-extent 2 in y: {:?}", y.point);
    let z = scene
        .cast([10.0, 0.0, 20.0], [10.0, 0.0, -20.0], TREE_MASK)
        .expect("met along z");
    assert!(near(z.point[2], 3.0), "half-extent 3 in z: {:?}", z.point);
}

/// Any other type makes no shape (0x005314CE skips to the next object with none), and the tree's other objects are
/// still added.
#[test]
fn create_physics_actor_skips_an_object_of_another_type() {
    let mut scene = Collision::new();
    let unknown = object(3, [0.0; 3], [1.0, 1.0, 1.0], [0.0; 3]);
    let sphere = object(0, [0.0, 0.0, 5.0], [1.0, 0.0, 0.0], [0.0; 3]);
    assert_eq!(
        scene.add_trees(&[tree(vec![unknown, sphere], [10.0, 0.0, 0.0], 0.0, 1.0)]),
        1
    );
    assert!(scene.cast([0.0, 0.0, 0.0], [20.0, 0.0, 0.0], u32::MAX).is_none());
    assert!(scene.cast([0.0, 0.0, 5.0], [20.0, 0.0, 5.0], u32::MAX).is_some());
}

/// The shape's pose: its position times the scale (0x005315D9-0x00531618), turned by `FromYawPitchRoll` 0x0052E6D0
/// of its three angles in degrees, in order (0x00531622-0x0053165E): a rotation about x of the first, then y of the
/// second, then z of the third, as R_x R_y R_z. The position is not turned by the angles.
#[test]
fn create_physics_actor_poses_each_shape_by_its_scaled_position_and_its_angles() {
    let met_top = |angles: [f32; 3]| {
        let mut scene = Collision::new();
        // Half-extents 2 in x, 0.5 in y and z, its centre 2.5 * 2 = 5 up.
        let slab = object(2, [0.0, 0.0, 2.5], [1.0, 0.25, 0.25], angles);
        scene.add_trees(&[tree(vec![slab], [10.0, 0.0, 0.0], 0.0, 2.0)]);
        scene
            .cast([10.0, 0.0, 20.0], [10.0, 0.0, -20.0], TREE_MASK)
            .map(|h| h.point[2])
    };
    let flat = met_top([0.0; 3]).expect("the slab is met");
    assert!(near(flat, 5.5), "centre at the scaled position, 5: top at {flat}");
    // R_x(90) R_z(90): x to y, then y to z, so the long side stands along z.
    let xz = met_top([90.0, 0.0, 90.0]).expect("met");
    assert!(near(xz, 7.0), "x then z turns the long side up: top at {xz}");
    // R_y(90) R_z(90): x to y, which R_y leaves: the long side lies along y.
    let yz = met_top([0.0, 90.0, 90.0]).expect("met");
    assert!(near(yz, 5.5), "y then z leaves it lying: top at {yz}");
    // R_y(90) alone: x to -z, standing.
    let y = met_top([0.0, 90.0, 0.0]).expect("met");
    assert!(near(y, 7.0), "y turns the long side up: top at {y}");
}

/// The capsule's inner pose (0x0052D380) is under the object's: it rises from the scaled position, by the scaled
/// radius and height.
#[test]
fn create_physics_actor_stands_a_capsule_on_its_scaled_position() {
    let mut scene = Collision::new();
    let capsule = object(1, [0.0, 0.0, 1.0], [0.5, 1.0, 0.0], [0.0; 3]);
    scene.add_trees(&[tree(vec![capsule], [10.0, 0.0, 0.0], 0.0, 2.0)]);
    // Base at 1 * 2 = 2, radius 1, height 2: from 2 to 2 + 1 + 2 + 1 = 6.
    let bottom = scene
        .cast([10.0, 0.0, -20.0], [10.0, 0.0, 20.0], TREE_MASK)
        .expect("met from below");
    assert!(near(bottom.point[2], 2.0), "bottom at 2: {:?}", bottom.point);
    let top = scene
        .cast([10.0, 0.0, 20.0], [10.0, 0.0, -20.0], TREE_MASK)
        .expect("met from above");
    assert!(near(top.point[2], 6.0), "top at 6: {:?}", top.point);
}

/// Every shape's mask is 0x01001020 (0x0053167B): a ray sharing any of its bits meets it, one sharing none does
/// not.
#[test]
fn create_physics_actor_gives_every_shape_the_trees_mask() {
    let mut scene = Collision::new();
    let objects = vec![
        object(0, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0; 3]),
        object(1, [0.0, 0.0, 3.0], [1.0, 1.0, 0.0], [0.0; 3]),
        object(2, [0.0, 0.0, 8.0], [1.0, 1.0, 1.0], [0.0; 3]),
    ];
    scene.add_trees(&[tree(objects, [10.0, 0.0, 0.0], 0.0, 1.0)]);
    for z in [0.0, 4.5, 8.0] {
        let hit = scene.cast([0.0, 0.0, z], [20.0, 0.0, z], TREE_MASK).expect("met");
        assert_eq!(hit.bits0, TREE_MASK, "at z {z}");
        for bit in [0x20, 0x1000, 0x0100_0000, 0x1024] {
            assert!(
                scene.cast([0.0, 0.0, z], [20.0, 0.0, z], bit).is_some(),
                "mask {bit:#x} at z {z}"
            );
        }
        assert!(
            scene.cast([0.0, 0.0, z], [20.0, 0.0, z], 0x4).is_none(),
            "mask 0x4 at z {z}"
        );
        assert!(
            scene.cast([0.0, 0.0, z], [20.0, 0.0, z], !TREE_MASK).is_none(),
            "the other bits at z {z}"
        );
    }
}

/// The actor stands at the instance's place (+0x20..+0x28, 0x005316C1), turned about z by its heading in radians
/// (`FromYawPitchRoll(0, 0, yaw)` 0x005316A3): an object's offset turns with it.
#[test]
fn create_physics_actor_places_the_actor_at_the_instance_turned_by_its_heading() {
    let mut scene = Collision::new();
    let sphere = object(0, [2.0, 0.0, 0.0], [0.5, 0.0, 0.0], [0.0; 3]);
    scene.add_trees(&[tree(vec![sphere], [10.0, 5.0, 1.0], std::f32::consts::FRAC_PI_2, 1.0)]);
    // The offset (2, 0, 0) turned a quarter: (0, 2, 0), so the centre is (10, 7, 1).
    let hit = scene
        .cast([0.0, 7.0, 1.0], [20.0, 7.0, 1.0], TREE_MASK)
        .expect("met at y 7");
    assert!(near(hit.point[0], 9.5), "centre at x 10: {:?}", hit.point);
    assert!(
        scene.cast([0.0, 5.0, 1.0], [20.0, 5.0, 1.0], TREE_MASK).is_none(),
        "not at the unturned (12, 5)"
    );
    assert!(
        scene.cast([0.0, 7.0, 1.4], [20.0, 7.0, 1.4], TREE_MASK).is_some(),
        "radius 0.5 about z 1"
    );
    assert!(
        scene.cast([0.0, 7.0, 0.4], [20.0, 7.0, 0.4], TREE_MASK).is_none(),
        "raised by the instance's z: not down to 0.5 below it"
    );
}

/// Every object of the tree goes into the one actor (the loop 0x00531499-0x0053169B): the shapes added are the
/// objects of types 0 to 2, across all trees.
#[test]
fn create_physics_actor_adds_every_object_of_every_tree() {
    let mut scene = Collision::new();
    let objects = vec![
        object(0, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0; 3]),
        object(1, [0.0, 0.0, 3.0], [1.0, 1.0, 0.0], [0.0; 3]),
        object(7, [0.0, 0.0, 7.0], [1.0, 1.0, 1.0], [0.0; 3]),
        object(2, [0.0, 0.0, 10.0], [1.0, 1.0, 1.0], [0.0; 3]),
    ];
    let added = scene.add_trees(&[
        tree(objects.clone(), [10.0, 0.0, 0.0], 0.0, 1.0),
        tree(objects, [30.0, 0.0, 0.0], 0.0, 1.0),
    ]);
    assert_eq!(added, 6);
    for (z, met) in [(0.0, true), (4.5, true), (7.0, false), (10.0, true)] {
        let hits = scene.cast_all([0.0, 0.0, z], [40.0, 0.0, z], TREE_MASK, 16);
        let first = hits.iter().any(|h| h.point[0] < 20.0);
        let second = hits.iter().any(|h| h.point[0] > 20.0);
        assert_eq!((first, second), (met, met), "at z {z}: {hits:?}");
    }
}

/// Large tree batches past the stack scratch threshold spill cleanly to heap storage and add every instance.
#[test]
fn add_trees_handles_empty_and_large_batches() {
    let mut scene = Collision::new();
    assert_eq!(scene.add_trees(&[]), 0);
    let sphere = object(0, [0.0; 3], [0.5, 0.0, 0.0], [0.0; 3]);
    let forest: Vec<_> = (0..40)
        .map(|i| tree(vec![sphere], [10.0 + i as f32 * 5.0, 0.0, 0.0], 0.0, 1.0))
        .collect();
    assert_eq!(scene.add_trees(&forest), 40);
    assert!(scene.cast([0.0; 3], [300.0, 0.0, 0.0], TREE_MASK).is_some());
    assert_eq!(scene.cast_all_front([0.0; 3], [300.0, 0.0, 0.0], TREE_MASK, 0).len(), 0);
    assert_eq!(
        scene.cast_all_front([0.0; 3], [300.0, 0.0, 0.0], TREE_MASK, 80).len(),
        40
    );
}

#[test]
fn tree_batches_and_ray_hits_cross_stack_limits() {
    let mut scene = Collision::new();
    let sphere = object(0, [0.0; 3], [0.5, 0.0, 0.0], [0.0; 3]);
    let forest: Vec<_> = (1..=65)
        .map(|i| tree(vec![sphere], [i as f32 * 2.0, 0.0, 0.0], 0.0, 1.0))
        .collect();
    assert_eq!(scene.add_trees(&forest[..32]), 32);
    assert_eq!(scene.add_trees(&forest[32..]), 33);
    let end = [140.0, 0.0, 0.0];
    let all = scene.cast_all_front([0.0; 3], end, TREE_MASK, 66);
    assert_eq!(all.len(), 65);
    for cap in [63, 64, 65] {
        assert_eq!(scene.cast_all_front([0.0; 3], end, TREE_MASK, cap), all[..cap]);
    }
}
