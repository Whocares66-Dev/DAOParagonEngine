//! Edge-angle, sound-material, and `RaycastAllRay` tests.

use super::{
    BOX_DIM, CAPSULE, CHILDREN, CREATURES, Collision, GENERIC, LIST, MASK_PLACEABLES, MMH_NAME, MODEL_MESH_FILE,
    NODE_SOUND_MATERIAL, NULL, PLACEABLES, REFERENCE, SHAPE_TYPE, STATIC_GEOMETRY, STRUCT, T_STRING, TREE_MASK,
    TYPE_STRUCT, Template, U8, U32, UNTURNED, VECTOR3, box_part, gff4, level, placeable, root_of_one_child, round_part,
    spheres,
};

/// A `.phy` of one box, 1 m each way, in the Placeables group.
fn box_phy() -> Vec<u8> {
    let templates: Vec<Template> = vec![
        (b"root", vec![(CHILDREN, GENERIC | ((LIST | REFERENCE) << 16), 0)], 4),
        (
            b"shap",
            vec![
                (SHAPE_TYPE, U32, 0),
                (MASK_PLACEABLES, U8, 4),
                (TYPE_STRUCT, 2 | (STRUCT << 16), 5),
            ],
            17,
        ),
        (b"kind", vec![(BOX_DIM, VECTOR3, 0)], 12),
    ];
    let mut data = root_of_one_child(&[4]);
    data.extend_from_slice(&2u32.to_le_bytes());
    data.push(1);
    for f in [1.0f32, 1.0, 1.0] {
        data.extend_from_slice(&f.to_le_bytes());
    }
    gff4(*b"PHY ", &templates, &data)
}

/// A `.mmh` of one top node, with the given MMHNodeSoundMaterial byte or without the field.
fn mmh(sound_material: Option<u8>) -> Vec<u8> {
    let mut node = vec![
        (MMH_NAME, T_STRING, 0),
        (CHILDREN, GENERIC | ((LIST | REFERENCE) << 16), 4),
    ];
    if sound_material.is_some() {
        node.push((NODE_SOUND_MATERIAL, U8, 8));
    }
    let templates: Vec<Template> = vec![
        (
            b"MMH ",
            vec![
                (MODEL_MESH_FILE, T_STRING, 0),
                (CHILDREN, GENERIC | ((LIST | REFERENCE) << 16), 4),
            ],
            8,
        ),
        (b"node", node, 8 + u32::from(sound_material.is_some())),
    ];
    let mut data = root_of_one_child(&[NULL, 8]);
    data.extend_from_slice(&NULL.to_le_bytes());
    data.extend_from_slice(&NULL.to_le_bytes());
    data.extend(sound_material);
    gff4(*b"MMH ", &templates, &data)
}

/// The sound of what a ray straight down at `x` meets under `mask`.
fn sound_under(scene: &Collision, x: f32, mask: u32) -> i32 {
    scene
        .cast([x, 0.0, 5.0], [x, 0.0, -5.0], mask)
        .expect("the ray meets the box")
        .sound
}

/// The sound a ray gets from a scene of one placeable alone: the box with the given model bytes.
fn placeable_sound(mmh: &[u8]) -> i32 {
    let mut scene = Collision::new();
    scene
        .add_prop(&box_phy(), mmh, [0.0; 3], [0.0, 0.0, 0.0, 1.0])
        .expect("the box");
    sound_under(&scene, 0.0, PLACEABLES)
}

/// Whenever a ray that asks for the edge angle hits a capsule, the report shall measure the ray's point nearest the
/// capsule's centre along the capsule's axis, divide it by the ray's end measured the same way, hold the quotient
/// to the capsule's height either way, and answer the sphere edge angle about the axis' point there.
/// [RaycastReportAll::onHit 0x00828400: the quotient 0x00828844-0x008288C0, AngleToSphereEdgeDegrees 0x008220D0]
#[test]
fn a_capsules_edge_angle_divides_by_the_rays_end_along_the_axis() {
    type V = [f32; 3];
    let minus = |a: V, b: V| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let plus = |a: V, b: V| [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
    let times = |a: V, k: f32| [a[0] * k, a[1] * k, a[2] * k];
    let dot = |a: V, b: V| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit = |a: V| times(a, 1.0 / dot(a, a).sqrt());
    let (radius, height) = (0.5_f32, 4.0_f32);
    let mut scene = Collision::new();
    placeable(
        &mut scene,
        &[round_part(CAPSULE, [0.0; 3], radius, height)],
        [0.0; 3],
        UNTURNED,
    );
    // A .phy capsule stands on its shape's position: its own y is the model's -z and its centre is its radius and
    // half its height above the position (core's `LocalPoseOf`). The ray crosses it off its centre, and ends two
    // metres along the axis from the centre.
    let (start, end): (V, V) = ([-5.0, 0.3, 1.5], [5.0, 0.3, 0.5]);
    let (centre, axis): (V, V) = ([0.0, 0.0, radius + height / 2.0], [0.0, 0.0, -1.0]);
    let d = minus(end, start);
    let nearest = |to: V| plus(start, times(d, dot(minus(to, start), d) / dot(d, d)));
    let along = dot(minus(nearest(centre), centre), axis) / dot(minus(end, centre), axis);
    assert!(
        along > -height && along < height,
        "the quotient is within the height here"
    );
    let on_axis = plus(centre, times(axis, along));
    let edge = plus(on_axis, times(unit(minus(nearest(on_axis), on_axis)), radius));
    let want = dot(unit(minus(edge, start)), unit(d))
        .clamp(-1.0, 1.0)
        .acos()
        .to_degrees();
    let hit = scene.cast(start, end, PLACEABLES).expect("the ray hits the capsule");
    assert!(
        (hit.edge_angle - want).abs() < 1e-3,
        "{} against {want}",
        hit.edge_angle
    );
    // Without the division the axis' point is the nearest point's own y, and the angle another.
    let undivided = plus(centre, times(axis, dot(minus(nearest(centre), centre), axis)));
    let other_edge = plus(undivided, times(unit(minus(nearest(undivided), undivided)), radius));
    let other = dot(unit(minus(other_edge, start)), unit(d))
        .clamp(-1.0, 1.0)
        .acos()
        .to_degrees();
    assert!((other - want).abs() > 1e-2, "the case tells the two apart");
}

/// `Physics::GetActorSoundMaterial` 0x0081C4F0: an actor whose record has no owner (its +0x4 is 0, 0x0081C511)
/// gives the record's fourth word, its +0xC (0x0081C54C), whatever the record's other words are.
#[test]
fn get_actor_sound_material_of_a_level_actor_is_its_records_fourth_word() {
    assert_eq!(sound_under(&level(Some([-1, 0, 7, 9])), 0.0, STATIC_GEOMETRY), 9);
    assert_eq!(sound_under(&level(Some([-1, 0, 1101, 15])), 0.0, STATIC_GEOMETRY), 15);
    assert_eq!(sound_under(&level(Some([-1, 0, 7, 0])), 0.0, STATIC_GEOMETRY), 0);
    // No clamp on this path: the word is returned as it is.
    assert_eq!(sound_under(&level(Some([-1, 0, 7, -3])), 0.0, STATIC_GEOMETRY), -3);
}

/// `Physics::GetActorSoundMaterial` 0x0081C4F0: an actor with no record (its +0x4 is 0, 0x0081C4F9) gives 0
/// (0x0081C551).
#[test]
fn get_actor_sound_material_of_an_actor_with_no_record_is_zero() {
    assert_eq!(sound_under(&level(None), 0.0, STATIC_GEOMETRY), 0);
}

/// `Physics::GetActorSoundMaterial` 0x0081C4F0: an actor whose record has an owner gives the owner's model
/// Object's +0x2F0 (0x0081C517-0x0081C546, `GetSoundMaterial` 0x005429C0), which `CacheSoundMaterial` 0x00543E70
/// takes from the top node's blueprint byte, widened without its sign (MOVZX, 0x00543EA0): 200 stays 200. A top
/// node without the field leaves the byte 0.
#[test]
fn get_actor_sound_material_of_a_placeable_is_its_models_sound_material() {
    assert_eq!(placeable_sound(&mmh(Some(7))), 7);
    assert_eq!(placeable_sound(&mmh(Some(1))), 1);
    assert_eq!(placeable_sound(&mmh(Some(200))), 200);
    assert_eq!(placeable_sound(&mmh(Some(0))), 0);
    assert_eq!(placeable_sound(&mmh(None)), 0);
}

/// `GetSoundMaterial` 0x005429C0 answers false for a negative +0x2F0 (0x005429C8) and leaves the caller's slot
/// unwritten, so `GetActorSoundMaterial` gives the 0 it set first (0x0081C51A). The cache is only ever written
/// unsigned (MOVZX, 0x00543EA0), and a model with no top node never caches one (0x00543E78): its placeable gives 0.
#[test]
fn get_sound_material_of_a_model_with_no_top_node_is_zero() {
    let templates: Vec<Template> = vec![(
        b"MMH ",
        vec![
            (MODEL_MESH_FILE, T_STRING, 0),
            (CHILDREN, GENERIC | ((LIST | REFERENCE) << 16), 4),
        ],
        8,
    )];
    let mut data = NULL.to_le_bytes().to_vec();
    data.extend_from_slice(&NULL.to_le_bytes());
    assert_eq!(placeable_sound(&gff4(*b"MMH ", &templates, &data)), 0);
}

/// `Physics::GetActorSoundMaterial` 0x0081C4F0: an owner with no model Object (either lookup null, 0x0081C52B,
/// 0x0081C538) leaves the result the 0 it was set to (0x0081C51A).
#[test]
fn get_actor_sound_material_of_a_placeable_with_no_model_is_zero() {
    assert_eq!(placeable_sound(&[]), 0);
    assert_eq!(placeable_sound(b"not a model"), 0);
}

/// `Physics::GetActorSoundMaterial` 0x0081C4F0 is asked for the actor of the shape the ray met
/// (`RaycastReportClosest::onHit` 0x00821F10): in one scene the level's box answers with its record's word and
/// the placeable's with its model's material, neither with the other's.
#[test]
fn get_actor_sound_material_is_of_the_actor_the_ray_met() {
    let mut scene = level(Some([-1, 0, 7, 9]));
    let prop = scene
        .add_prop(&box_phy(), &mmh(Some(4)), [10.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0])
        .expect("the box");
    let both = STATIC_GEOMETRY | PLACEABLES;
    let level_hit = scene
        .cast([0.0, 0.0, 5.0], [0.0, 0.0, -5.0], both)
        .expect("the level's box");
    assert_eq!((level_hit.prop, level_hit.sound), (None, 9));
    let prop_hit = scene
        .cast([10.0, 0.0, 5.0], [10.0, 0.0, -5.0], both)
        .expect("the placeable's box");
    assert_eq!((prop_hit.prop, prop_hit.sound), (Some(prop), 4));
}

/// `PhysicsScene::RaycastAllRay` 0x0082E830 puts the caller's mask into the first word of the scene's groups mask
/// (0x0082E8F4, the other words 0) under the AND filter (`PushFilter` 0x0082E904): a shape is reported when its
/// bits share a bit with the mask, and not when they share none, though it lies across the ray.
#[test]
fn raycast_all_ray_reports_only_the_shapes_whose_bits_share_one_with_the_mask() {
    let mut scene = Collision::new();
    spheres(&mut scene, &[[10.0, 0.0, 0.0]]);
    let prop = placeable(
        &mut scene,
        &[box_part(PLACEABLES, [0.0; 3], [1.0; 3])],
        [20.0, 0.0, 0.0],
        UNTURNED,
    );
    let cast = |mask| scene.cast_all([0.0; 3], [40.0, 0.0, 0.0], mask, 8);

    let trees = cast(STATIC_GEOMETRY);
    assert_eq!(trees.len(), 1, "only the tree has 0x20: {trees:?}");
    assert_eq!((trees[0].prop, trees[0].bits0), (None, TREE_MASK));
    let props = cast(PLACEABLES);
    assert_eq!(props.len(), 1, "only the placeable has 0x4: {props:?}");
    assert_eq!(props[0].prop, Some(prop));
    assert_eq!(cast(STATIC_GEOMETRY | PLACEABLES).len(), 2);
    assert!(
        cast(CREATURES).is_empty(),
        "a mask neither shares a bit with meets nothing"
    );
}

/// `PhysicsScene::RaycastAllRay` 0x0082E830 asks for shapesType 3 (static and dynamic, 0x0082E931) in every group
/// (-1, 0x0082E92F): one ray reports the level's static box and a placeable's shape both.
#[test]
fn raycast_all_ray_reports_the_levels_shapes_and_the_placeables_both() {
    let mut scene = level(None);
    let prop = placeable(
        &mut scene,
        &[box_part(PLACEABLES, [0.0; 3], [1.0; 3])],
        [10.0, 0.0, 0.0],
        UNTURNED,
    );
    let hits = scene.cast_all([-20.0, 0.0, 0.0], [40.0, 0.0, 0.0], STATIC_GEOMETRY | PLACEABLES, 8);
    let mut owners: Vec<Option<u32>> = hits.iter().map(|h| h.prop).collect();
    owners.sort();
    assert_eq!(owners, vec![None, Some(prop)], "{hits:?}");
}

/// `PhysicsScene::RaycastAllRay` 0x0082E830 casts from the origin along the direction with maxDist FLT_MAX (the
/// float at 0x00AF0D18, 0x0082E913): a shape kilometres out, past any level, is still reported on a ray as long as
/// the cursor's, and one behind the origin is not. (Kept within 8 km: the cast steps past each hit by a millimetre,
/// which a float still resolves there.)
#[test]
fn raycast_all_ray_reaches_far_ahead_and_not_behind() {
    let mut scene = Collision::new();
    spheres(&mut scene, &[[-10.0, 0.0, 0.0], [5_000.0, 0.0, 0.0]]);
    let hits = scene.cast_all([0.0; 3], [100_000.0, 0.0, 0.0], TREE_MASK, 8);
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert!((hits[0].point[0] - 4_999.0).abs() < 0.1, "the far sphere: {hits:?}");
}

/// `PhysicsScene::RaycastAllRay` 0x0082E830 is raycastAllShapes (scene slot 0x1B8, 0x0082E93D): every shape the
/// ray meets under the mask is reported, not only the nearest.
#[test]
fn raycast_all_ray_reports_every_shape_the_ray_meets() {
    let mut scene = Collision::new();
    spheres(&mut scene, &[[10.0, 0.0, 0.0], [20.0, 0.0, 0.0], [30.0, 0.0, 0.0]]);
    let hits = scene.cast_all([0.0; 3], [40.0, 0.0, 0.0], TREE_MASK, 8);
    let mut met: Vec<f32> = hits.iter().map(|h| h.point[0].round()).collect();
    met.sort_by(f32::total_cmp);
    assert_eq!(met, vec![9.0, 19.0, 29.0], "{hits:?}");
}

/// Single-pass `CastAll`: distinct co-distant surfaces are all reported (never skipped by an epsilon step), and a
/// rejected back-face never hides a co-distant or nearby valid front-face in `cast_all`.
#[test]
fn cast_all_keeps_co_distant_hits_and_back_faces_never_hide_front_faces() {
    // Level box spans [-1, 1] along x; prop A shares the exact same front face at x = -1; prop B starts at x = 1,
    // touching the level box's back face.
    let mut scene = level(None);
    let prop_same_front = placeable(
        &mut scene,
        &[box_part(PLACEABLES, [0.0; 3], [1.0; 3])],
        [0.0, 0.0, 0.0],
        UNTURNED,
    );
    let prop_behind_exit = placeable(
        &mut scene,
        &[box_part(PLACEABLES, [0.0; 3], [1.0; 3])],
        [2.0, 0.0, 0.0],
        UNTURNED,
    );
    let both = STATIC_GEOMETRY | PLACEABLES;

    // Ray from outside: level box and prop_same_front share entry at distance 3.0 (x = -1).
    let front_hits = scene.cast_all([-4.0, 0.0, 0.0], [6.0, 0.0, 0.0], both, 8);
    let at_entry: Vec<Option<u32>> = front_hits
        .iter()
        .filter(|h| (h.distance - 3.0).abs() < 1e-3)
        .map(|h| h.prop)
        .collect();
    assert_eq!(
        at_entry,
        vec![None, Some(prop_same_front)],
        "both co-distant front faces kept deterministically: {front_hits:?}"
    );
    assert!(
        front_hits
            .iter()
            .any(|h| h.prop == Some(prop_behind_exit) && (h.distance - 5.0).abs() < 1e-3),
        "back face at x = 1 must not hide prop_behind_exit's front face at x = 1: {front_hits:?}"
    );

    // Ray starting inside the level box and prop_same_front at x = 0: their exit faces are back-faces at x = 1,
    // co-distant with prop_behind_exit's front face at x = 1.
    let inside_front = scene.cast_all([0.0, 0.0, 0.0], [6.0, 0.0, 0.0], both, 8);
    assert_eq!(
        inside_front.len(),
        1,
        "only prop_behind_exit's front face: {inside_front:?}"
    );
    assert_eq!(inside_front[0].prop, Some(prop_behind_exit));
    assert!((inside_front[0].distance - 1.0).abs() < 1e-3, "{inside_front:?}");
}

/// `dl_collision_room_hits` queries level shapes alone and skips placeables: even 80 stacked placeables with
/// `STATIC_GEOMETRY` above a room floor cannot mask the level's room or exhaust a 64-hit cap.
#[test]
fn room_hits_ignores_stacked_props_above_level_floor() {
    let mut scene = level(Some([-1, 0, 7, 9]));
    for i in 0..80 {
        placeable(
            &mut scene,
            &[box_part(STATIC_GEOMETRY, [0.0; 3], [1.0, 1.0, 0.02])],
            [0.0, 0.0, 1.5 + i as f32 * 0.05],
            UNTURNED,
        );
    }
    assert_eq!(scene.first_room_hit([0.0, 0.0, 10.0]), Some(7));
    let hits = scene.room_hits([0.0, 0.0, 10.0]);
    assert!(!hits.is_empty() && hits.iter().all(|&r| r == 7), "{hits:?}");
}

/// A placeable's trigger twins in every query of the scene, each as the game's SDK treats a trigger shape
/// (`Collision::set_prop_trigger_margin`). The twin of a box is the box at its own pose with each half extent grown by
/// the margin and the box's groups mask (`PhysicsActor::CreateTriggerShapes` 0x00820120 over `MakeTriggerBoxShapeDesc`
/// 0x0081C9B0), a shape of the placeable's own actor; a sphere, a capsule or a mesh has none (`isBox()`, else null).
/// - Rays meet it, once, where they enter it, as the placeable's shape, and not from inside it (PhysXCore.dll
///   2.8.1.21: the raycast callbacks pass over `NX_SF_DISABLE_RAYCASTING` alone, 0x100D0F82; `BoxShape::raycast`
///   0x1003A060).
/// - Overlaps count it (their filter passes over the actor's `NX_AF_DISABLE_COLLISION` alone, 0x100CB3FC).
/// - Sweeps pass through it (`testb $0x7` then `jne`, 0x100CD0FB) and so does the controller (nxcharacter.dll
///   0x10008999).
#[test]
fn a_placeables_trigger_twin_is_met_by_rays_and_overlaps_and_not_by_sweeps_or_the_controller() {
    const MARGIN: f32 = 0.2;
    /// The box's half extent, and where its twin's face is.
    const HALF: f32 = 0.5;
    const TWIN: f32 = HALF + MARGIN;
    let mut scene = Collision::new();
    let prop = placeable(
        &mut scene,
        &[box_part(PLACEABLES, [0.0; 3], [HALF; 3])],
        [0.0; 3],
        UNTURNED,
    );
    // A sphere beside it: no kind but a box has a twin.
    let ball = placeable(
        &mut scene,
        &[round_part(super::SPHERE, [0.0; 3], HALF, 0.0)],
        [0.0, 10.0, 0.0],
        UNTURNED,
    );
    let (from, to) = ([-4.0, 0.0, 0.0], [4.0, 0.0, 0.0]);
    let first = |scene: &Collision, from: [f32; 3], to: [f32; 3]| scene.cast(from, to, PLACEABLES);
    let entry = |scene: &Collision| first(scene, from, to).expect("the placeable").distance;
    let ball_entry = |scene: &Collision| {
        first(scene, [-4.0, 10.0, 0.0], [4.0, 10.0, 0.0])
            .expect("the sphere")
            .distance
    };
    let capsule_beside =
        |scene: &Collision| scene.overlaps_capsule([TWIN - 0.05, 0.0, -0.2], 0.05, 0.1, 0.2, PLACEABLES);
    let sphere_beside = |scene: &Collision| scene.overlaps_sphere([TWIN - 0.05, 0.0, 0.0], 0.05, PLACEABLES);
    assert!((entry(&scene) - (4.0 - HALF)).abs() < 1e-3, "the box's face");
    assert!(!capsule_beside(&scene) && !sphere_beside(&scene));

    scene.set_prop_trigger_margin(prop, MARGIN);
    scene.set_prop_trigger_margin(ball, MARGIN);

    // The closest ray: the twin's face, the placeable's own.
    let hit = first(&scene, from, to).expect("the twin");
    assert!((hit.distance - (4.0 - TWIN)).abs() < 1e-3, "the twin's face: {hit:?}");
    assert_eq!(hit.prop, Some(prop));
    assert_eq!(hit.bits0 & PLACEABLES, PLACEABLES);
    assert!((ball_entry(&scene) - (4.0 - HALF)).abs() < 1e-3, "a sphere has no twin");
    // The twin is grown on every axis: a ray passing 0.1 m over the box meets the twin alone.
    let over = first(&scene, [-4.0, 0.0, HALF + 0.1], [4.0, 0.0, HALF + 0.1]).expect("the twin");
    assert_eq!(over.prop, Some(prop));
    // A ray that starts inside the twin does not meet it: the box's face is the first.
    let inside = first(&scene, [-(TWIN - 0.1), 0.0, 0.0], to).expect("the box");
    assert!((inside.distance - (TWIN - 0.1 - HALF)).abs() < 1e-3, "{inside:?}");
    // And one that starts inside it and leaves by its far face meets nothing.
    assert!(first(&scene, [TWIN - 0.1, 0.0, 0.0], to).is_none());
    // Every hit of a ray: the twin once, where the ray enters it, then the box where it enters it, both the placeable's.
    let fronts = scene.cast_all(from, to, PLACEABLES, 8);
    let distances: Vec<f32> = fronts.iter().map(|h| h.distance).collect();
    assert_eq!(fronts.len(), 2, "{fronts:?}");
    assert!(
        (distances[0] - (4.0 - TWIN)).abs() < 1e-3 && (distances[1] - (4.0 - HALF)).abs() < 1e-3,
        "{distances:?}"
    );
    assert!(fronts.iter().all(|h| h.prop == Some(prop)));
    // A ray under a mask the box is not in meets neither.
    assert!(first(&scene, from, to).is_some() && scene.cast(from, to, STATIC_GEOMETRY).is_none());
    // A placeable's mask written over its shapes' is its twins' too (`PhysicsActor::SetGroupsMask` 0x0081E5F0 writes
    // every shape of the actor).
    scene.set_prop_mask(prop, Some(STATIC_GEOMETRY));
    let masked = scene
        .cast(from, to, STATIC_GEOMETRY)
        .expect("the twin under the written mask");
    assert!((masked.distance - (4.0 - TWIN)).abs() < 1e-3);
    assert!(first(&scene, from, to).is_none());
    scene.set_prop_mask(prop, None);

    // The overlaps count the twin.
    assert!(capsule_beside(&scene) && sphere_beside(&scene));
    assert!(!scene.overlaps_sphere([TWIN + 0.1, 0.0, 0.0], 0.05, PLACEABLES));
    assert!(!scene.overlaps_sphere([TWIN - 0.05, 0.0, 0.0], 0.05, STATIC_GEOMETRY));

    // The sweeps pass through it and stop at the box.
    let stop = scene
        .sweep_capsule([-4.0, 0.0, 0.0], [0.0, 0.0, 0.0], 0.1, 0.1, PLACEABLES)
        .expect("the box");
    assert!((stop[0] + HALF + 0.1).abs() < 1e-2, "{stop:?}");
    let touch = scene
        .sweep_first([-4.0, 0.0, -0.05], 0.1, 0.1, [4.0, 0.0, 0.0], PLACEABLES, &[])
        .expect("the box");
    assert!((touch.point[0] + HALF).abs() < 1e-2, "{touch:?}");
    // A sweep that starts inside the twin, clear of the box, is not stopped where it starts.
    let started_inside = scene.sweep_capsule([-(TWIN - 0.02), 0.0, 0.0], [0.0, 0.0, 0.0], 0.05, 0.05, PLACEABLES);
    assert!(
        started_inside.is_some_and(|at| (at[0] + HALF + 0.05).abs() < 1e-2),
        "{started_inside:?}"
    );
    // And so does a controller: it walks into the twin and is stopped by the box.
    let movement = super::super::ControllerMove {
        centre: [-3.0, 0.0, 0.0],
        radius: 0.2,
        height: 0.2,
        motion: [3.0, 0.0, 0.0],
        step_offset: 0.0,
        contact_offset: 0.01,
        slope_limit: 0.5,
        min_distance: 0.001,
        elapsed: 1.0 / 30.0,
        mask: PLACEABLES,
    };
    let walked = scene
        .move_controller(movement, &[])
        .expect("the controller moves")
        .centre[0];
    assert!(walked > -(TWIN + 0.2) + 0.05, "inside the twin's reach: {walked}");
    assert!((walked + HALF + 0.2).abs() < 0.05, "against the box: {walked}");

    // A placeable out of the scene has no twin in it.
    scene.set_prop_enabled(prop, false);
    assert!(first(&scene, from, to).is_none() && !sphere_beside(&scene));
    scene.set_prop_enabled(prop, true);
    // The twins taken away, the box's face is the first again and the overlaps are the box's.
    scene.set_prop_trigger_margin(prop, 0.0);
    assert!((entry(&scene) - (4.0 - HALF)).abs() < 1e-3);
    assert!(!capsule_beside(&scene) && !sphere_beside(&scene));
}

#[test]
fn proof_box_rays_ignore_exits_from_inside() {
    // PhysicsScene::RaycastClosestSegment 0x0082DEB0 and RaycastAllSegment 0x0082E420 both use
    // PhysX 2.8.1 BoxShape::raycast (0x1003A060), which rejects an interior origin.
    let scene = level(Some([-1, 0, 7, 9]));
    let from = [0.0; 3];
    let to = [3.0, 0.0, 0.0];
    let closest = scene.cast(from, to, STATIC_GEOMETRY);
    let all = scene.cast_all(from, to, STATIC_GEOMETRY, 8);
    assert_eq!((closest.is_some(), all.len()), (false, 0));
}

#[test]
fn proof_segment_report_excludes_exact_endpoint() {
    // PhysicsScene::RaycastAllSegment 0x0082E420 and RaycastReportAll::onHit 0x00828400
    // accept only hit.distance < maxDistance, also for the sound ray.
    let scene = level(Some([-1, 0, 7, 9]));
    let hits = scene.cast_all([-2.0, 0.0, 0.0], [-1.0, 0.0, 0.0], 0x1024, 8);
    assert_eq!(hits.len(), 0, "{hits:?}");
}

#[test]
fn proof_closest_segment_keeps_near_entry() {
    // PhysicsScene::RaycastClosestSegment 0x0082DEB0 checks the segment length, then casts
    // from the unchanged origin. A long segment can meet the box in its first 0.05 mm.
    let scene = level(Some([-1, 0, 7, 9]));
    let hit = scene.cast([-1.00005, 0.0, 0.0], [0.0; 3], STATIC_GEOMETRY);
    assert!(hit.is_some_and(|h| h.distance > 0.0 && h.distance < 0.0001), "{hit:?}");
}

#[test]
fn proof_ray_reports_keep_the_underside_normal() {
    // PhysicsScene::RaycastClosestSegment 0x0082DEB0 and RaycastReportAll::onHit 0x00828400
    // copy worldNormal unchanged. Entering a box from below hits its downward face.
    let scene = level(Some([-1, 0, 7, 9]));
    let from = [0.0, 0.0, -3.0];
    let closest = scene.cast(from, [0.0; 3], STATIC_GEOMETRY).unwrap();
    let hits = scene.cast_all(from, [0.0; 3], STATIC_GEOMETRY, 8);
    assert_eq!([closest.normal[2], hits[0].normal[2]], [-1.0, -1.0]);
}

#[test]
fn proof_sound_ray_uses_first_tied_box_corner() {
    // RaycastReportAll::onHit 0x00828400 scores the box corners in its own order, (1,-1,1), (1,-1,-1), (1,1,-1),
    // (1,1,1), ..., each by its reach along the ray signed by its side of the line through the centre (the line's
    // point (0,-0.5,0.25), the side (0,0.5,-0.25)): (1,-1,1) -60, then (1,-1,-1), (1,1,-1) and (1,1,1) +60 each. The
    // first strictly highest, (1,-1,-1), wins the tie (60 is not above 60, so `-min < max` fails and maxIdx stays).
    // Of its three edges (to corners 0, 2 and 6), the one to (1,-1,1) passes the hit (-1,-0.5,0.25) nearest: its
    // point (1,-1,0.25), six metres ahead and half a metre aside of the ray. (Reviewed: the review's 11.77 came of
    // corner (1,1,-1) and the edge to it alone.)
    let scene = level(Some([-1, 0, 7, 9]));
    let hits = scene.cast_all([-5.0, -0.5, 0.25], [5.0, -0.5, 0.25], 0x1024, 8);
    let expected = (0.5_f32 / 6.0).atan().to_degrees();
    let actual = hits[0].edge_angle;
    assert!((actual - expected).abs() < 0.001, "expected {expected}, got {actual}");
}

#[test]
fn proof_room_ray_keeps_every_qualifying_shape() {
    // IAreaLayout::RoomAt 0x005D1E00 scans the entire RaycastAllRay (0x0082E830) report
    // until a room resolves. No fixed prefix suffices when earlier room IDs are unknown.
    let mut scene = Collision::new();
    for room in 0..65 {
        let xml = format!(
            r#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103">
            <NxSceneDesc><NxActorDesc hasBody="false" userProperties="0">
            <globalPose>1 0 0 0 1 0 0 0 1 0 0 {}</globalPose>
            <NxBoxShapeDesc dimensions="1 1 1"><NxShapeDesc><NxGroupsMask bits0="32"/></NxShapeDesc></NxBoxShapeDesc>
            </NxActorDesc></NxSceneDesc></NxuPhysicsCollection></NXUSTREAM2>"#,
            -3 * room
        );
        let mut bytes = ((xml.len() + 32) as u32).to_le_bytes().to_vec();
        bytes.extend_from_slice(&(xml.len() as u32).to_le_bytes());
        bytes.extend_from_slice(xml.as_bytes());
        for word in [1_i32, -1, 0, room, 0, 0] {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        scene.add_level(&bytes).unwrap();
    }
    let mut rooms = scene.room_hits([0.0; 3]);
    rooms.sort_unstable();
    rooms.dedup();
    assert_eq!(rooms.len(), 65);
}

#[test]
fn proof_recordless_shape_is_only_visible_to_closest_ray() {
    // NXU_notifyActor 0x0082A6F0 leaves the shape's userData null for -1. RaycastReportAll
    // 0x00828400 (cast_all) and SweepCapsule 0x0082F600 skip it. RaycastClosestSegment
    // 0x0082DEB0 (cast) and RaycastAllRay 0x0082E830 / RaycastReportRay 0x00829900 (cast_all_ray) hit it.
    let xml = r#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103">
        <NxSceneDesc><NxActorDesc hasBody="false" userProperties="-1,-1">
        <NxBoxShapeDesc dimensions="1 1 1"><NxShapeDesc><NxGroupsMask bits0="32"/></NxShapeDesc></NxBoxShapeDesc>
        </NxActorDesc></NxSceneDesc></NxuPhysicsCollection></NXUSTREAM2>"#;
    let mut bytes = ((xml.len() + 16) as u32).to_le_bytes().to_vec();
    bytes.extend_from_slice(&(xml.len() as u32).to_le_bytes());
    bytes.extend_from_slice(xml.as_bytes());
    bytes.extend_from_slice(&[0; 8]);
    let mut scene = Collision::new();
    assert_eq!(scene.add_level(&bytes).unwrap(), 1);
    let (a, b) = ([-3.0, 0.0, 0.0], [3.0, 0.0, 0.0]);
    assert!(scene.cast(a, b, STATIC_GEOMETRY).is_some());
    let ray_all = scene.cast_all_ray(a, b, STATIC_GEOMETRY, 8);
    assert_eq!(ray_all.len(), 1, "RaycastAllRay includes shapes without userData");
    let sound = scene.cast_all(a, b, STATIC_GEOMETRY, 8);
    let camera = scene.sweep_capsule(a, b, 0.2, 0.1, STATIC_GEOMETRY);
    assert_eq!((sound.len(), camera), (0, None));
}

#[test]
fn proof_cast_all_and_cast_enforce_vanilla_segment_epsilons_and_endpoint() {
    // RaycastAllSegment 0x0082E420 rejects len^2 <= 1e-6 (len <= 1e-3).
    // RaycastClosestSegment 0x0082DEB0 rejects len <= 1e-6 and answers `shape != 0`: a shape met at distance == len
    // is met (only the writes of its result are gated on `hit.distance < len`).
    let scene = level(Some([-1, 0, 7, 9]));
    let short_seg_from = [-1.0005, 0.0, 0.0];
    let short_seg_to = [-0.9995, 0.0, 0.0];
    assert!(
        scene
            .cast_all(short_seg_from, short_seg_to, STATIC_GEOMETRY, 8)
            .is_empty(),
        "len 1e-3 (len^2 == 1e-6) is rejected by RaycastAllSegment"
    );
    assert!(
        scene.cast(short_seg_from, short_seg_to, STATIC_GEOMETRY).is_some(),
        "len 1e-3 > 1e-6 is accepted by RaycastClosestSegment"
    );
    assert_eq!(
        scene
            .cast_all([-1.001, 0.0, 0.0], [-0.999, 0.0, 0.0], STATIC_GEOMETRY, 8)
            .len(),
        1
    );
    assert!(
        scene
            .cast([-1.000_000_4, 0.0, 0.0], [-0.999_999_7, 0.0, 0.0], STATIC_GEOMETRY)
            .is_none(),
        "len <= 1e-6 is rejected by RaycastClosestSegment"
    );
    let (from, end) = ([-2.0, 0.0, 0.0], [-1.0, 0.0, 0.0]);
    let at_end = scene.cast(from, end, STATIC_GEOMETRY);
    assert!(
        at_end.is_some_and(|hit| (hit.distance - 1.0).abs() < 1e-6),
        "a shape met at the segment's end itself blocks the segment: {at_end:?}"
    );
    assert!(
        scene.cast_all(from, end, STATIC_GEOMETRY, 8).is_empty(),
        "RaycastReportAll keeps hits short of the end alone"
    );
    assert!(
        scene.cast(from, [-1.001, 0.0, 0.0], STATIC_GEOMETRY).is_none(),
        "a segment that ends short of the shape is clear"
    );
}

#[test]
fn proof_mesh_ray_all_reports_at_most_one_hit_per_shape_and_preserves_coplanar_shapes() {
    // PhysX 2.8.1 Scene::raycastAllShapes (0x100CCE20) calls shape->raycast() once per NxShape:
    // one NxTriangleMeshShape emits at most 1 closest hit, while two distinct coplanar shapes merged
    // into one MaskedMeshes entry both report.
    let pack = |xml: &str| {
        let mut bytes = ((xml.len() + 28) as u32).to_le_bytes().to_vec();
        bytes.extend_from_slice(&(xml.len() as u32).to_le_bytes());
        bytes.extend_from_slice(xml.as_bytes());
        for word in [0_u32, 1, 0, 0, 0] {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        bytes
    };

    // Single NxTriangleMeshShape with back-face at x=2, front-face at x=2.0002, second front-face at x=6.
    let single_shape_xml = r#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103">
      <NxTriangleMeshDesc id="walls"><NxSimpleTriangleMesh>
        <points>
          2 -2 -2  2 2 -2  2 2 3  2 -2 3
          2.0002 -2 -2  2.0002 2 -2  2.0002 2 3  2.0002 -2 3
          6 -2 -2  6 2 -2  6 2 3  6 -2 3
        </points>
        <triangles>0 1 2  0 2 3  4 6 5  4 7 6  8 10 9  8 11 10</triangles>
      </NxSimpleTriangleMesh></NxTriangleMeshDesc>
      <NxSceneDesc><NxActorDesc hasBody="false" userProperties="-1,0">
        <NxTriangleMeshShapeDesc meshData="walls"><NxShapeDesc><NxGroupsMask bits0="32"/>
        </NxShapeDesc></NxTriangleMeshShapeDesc>
      </NxActorDesc></NxSceneDesc></NxuPhysicsCollection></NXUSTREAM2>"#;
    let mut single = Collision::new();
    assert_eq!(single.add_level(&pack(single_shape_xml)).unwrap(), 1);
    for hits in [
        single.cast_all([0.0; 3], [10.0, 0.0, 0.0], STATIC_GEOMETRY, 8),
        single.cast_all_ray([0.0; 3], [10.0, 0.0, 0.0], STATIC_GEOMETRY, 8),
    ] {
        assert_eq!(hits.len(), 1, "at most one closest hit per mesh shape: {hits:?}");
        assert!((hits[0].distance - 2.0002).abs() < 1e-3, "{hits:?}");
    }

    // Single double-sided mesh shape with two parallel walls at x=2 and x=6 still emits only the nearest hit.
    let double_sided_xml = r#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103">
      <NxTriangleMeshDesc id="pair"><NxSimpleTriangleMesh>
        <points>2 -2 -2  2 2 -2  2 2 3  2 -2 3  6 -2 -2  6 2 -2  6 2 3  6 -2 3</points>
        <triangles>0 1 2  0 2 3  4 5 6  4 6 7</triangles>
      </NxSimpleTriangleMesh></NxTriangleMeshDesc>
      <NxSceneDesc><NxActorDesc hasBody="false" userProperties="-1,0">
        <NxTriangleMeshShapeDesc meshData="pair"><NxMeshShapeFlag id="meshFlags">
          <NX_MESH_DOUBLE_SIDED>true</NX_MESH_DOUBLE_SIDED></NxMeshShapeFlag>
          <NxShapeDesc><NxGroupsMask bits0="32"/></NxShapeDesc>
        </NxTriangleMeshShapeDesc>
      </NxActorDesc></NxSceneDesc></NxuPhysicsCollection></NXUSTREAM2>"#;
    let mut dbl = Collision::new();
    assert_eq!(dbl.add_level(&pack(double_sided_xml)).unwrap(), 1);
    let dbl_hits = dbl.cast_all([0.0; 3], [10.0, 0.0, 0.0], STATIC_GEOMETRY, 8);
    assert_eq!(dbl_hits.len(), 1, "{dbl_hits:?}");
    assert!((dbl_hits[0].distance - 2.0).abs() < 1e-3, "{dbl_hits:?}");

    // Two distinct level mesh shapes at the exact same x=2 merged into one MaskedMeshes entry both report.
    let coplanar_xml = r#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103">
      <NxTriangleMeshDesc id="wall"><NxSimpleTriangleMesh>
        <points>2 -2 -2  2 2 -2  2 2 3  2 -2 3</points>
        <triangles>0 2 1  0 3 2</triangles>
      </NxSimpleTriangleMesh></NxTriangleMeshDesc>
      <NxSceneDesc><NxActorDesc hasBody="false" userProperties="-1,0,0">
        <NxTriangleMeshShapeDesc meshData="wall"><NxShapeDesc><NxGroupsMask bits0="32"/>
        </NxShapeDesc></NxTriangleMeshShapeDesc>
        <NxTriangleMeshShapeDesc meshData="wall"><NxShapeDesc><NxGroupsMask bits0="32"/>
        </NxShapeDesc></NxTriangleMeshShapeDesc>
      </NxActorDesc></NxSceneDesc></NxuPhysicsCollection></NXUSTREAM2>"#;
    let mut coplanar = Collision::new();
    assert_eq!(coplanar.add_level(&pack(coplanar_xml)).unwrap(), 2);
    let both = coplanar.cast_all([0.0; 3], [10.0, 0.0, 0.0], STATIC_GEOMETRY, 8);
    assert_eq!(both.len(), 2, "two distinct coplanar mesh shapes both report: {both:?}");
    assert!((both[0].distance - 2.0).abs() < 1e-3 && (both[1].distance - 2.0).abs() < 1e-3);
}

#[test]
fn proof_round_solids_hit_at_the_origin_from_inside() {
    // RaycastClosestSegment 0x0082DEB0 and RaycastAllSegment 0x0082E420 call the SDK's
    // SphereShape::raycast 0x100DE2E0 and CapsuleShape::raycast 0x1003ECB0 (2.8.1.21).
    let mut scene = Collision::new();
    let parts = [
        round_part(super::SPHERE, [0.0; 3], 1.0, 0.0),
        round_part(CAPSULE, [0.0; 3], 1.0, 2.0),
    ];
    placeable(&mut scene, &parts, [0.0; 3], UNTURNED);
    let (a, b) = ([0.0; 3], [3.0, 0.0, 0.0]);
    let closest = scene.cast(a, b, PLACEABLES).map(|h| h.distance);
    let front = scene.cast_all(a, b, PLACEABLES, 8);
    assert_eq!((closest, front.len()), (Some(0.0), 2));
    assert!(front.iter().all(|hit| hit.distance == 0.0));
}

#[test]
fn proof_single_sided_mesh_has_no_hit_from_below() {
    // RaycastClosestSegment 0x0082DEB0 and RaycastAllSegment 0x0082E420 use
    // TriangleMeshShape::raycast 0x100F7CF0 (2.8.1.21). NX_MESH_DOUBLE_SIDED is clear.
    let xml = r#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103">
      <NxTriangleMeshDesc id="floor"><NxSimpleTriangleMesh>
        <points>-2 -2 0 2 -2 0 0 2 0</points><triangles>0 1 2</triangles>
      </NxSimpleTriangleMesh></NxTriangleMeshDesc>
      <NxSceneDesc><NxActorDesc hasBody="false" userProperties="-1,0">
        <NxTriangleMeshShapeDesc meshData="floor"><NxShapeDesc><NxGroupsMask bits0="32"/>
        </NxShapeDesc></NxTriangleMeshShapeDesc>
      </NxActorDesc></NxSceneDesc></NxuPhysicsCollection></NXUSTREAM2>"#;
    let mut bytes = ((xml.len() + 28) as u32).to_le_bytes().to_vec();
    bytes.extend_from_slice(&(xml.len() as u32).to_le_bytes());
    bytes.extend_from_slice(xml.as_bytes());
    for word in [0_u32, 1, 0, 0, 0] {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    let mut scene = Collision::new();
    assert_eq!(scene.add_level(&bytes).unwrap(), 1);
    let (a, b) = ([0.0, 0.0, -1.0], [0.0, 0.0, 1.0]);
    assert_eq!(scene.cast_all(b, a, STATIC_GEOMETRY, 8).len(), 1);
    let closest = scene.cast(a, b, STATIC_GEOMETRY);
    let all = scene.cast_all(a, b, STATIC_GEOMETRY, 8);
    assert_eq!((closest.is_some(), all.len()), (false, 0));
}

#[test]
fn proof_binary_nxu_query_flags_survive_loading() {
    // PhysicsScene::RaycastClosestSegment 0x0082DEB0, OverlapSphere 0x0082E980 and
    // SweepCapsule 0x0082F600. PhysX 2.8.1.21 tests NX_SF_DISABLE_RAYCASTING at
    // 0x100D0DCB and NX_TRIGGER_ENABLE at 0x100CD0FB. Overlaps include triggers.
    // The character controller alone passes over NX_SF_DISABLE_COLLISION (0x10) too:
    // nxcharacter.dll skips `getFlag(0x10)` at 0x10008986 and `getFlag(7)` at 0x10008999.
    let words = |v: &[u32]| v.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<_>>();
    let block = |kind, body: Vec<u8>| {
        let mut bytes = words(&[0x00AB_CDEF, kind, body.len() as u32 + 16, 0x0123_4567]);
        bytes.extend(body);
        bytes
    };
    let one = 1.0f32.to_bits();
    let pose = words(&[one, 0, 0, 0, 0, one, 0, 0, 0, 0, one, 0, 0, 0, 0, one]);
    let query = |flags| {
        let mut shape = words(&[0, 0]);
        shape.extend(&pose);
        shape.extend(words(&[flags, 5]));
        shape.extend(block(17, words(&[STATIC_GEOMETRY, 0, 0, 0])));
        let mut cube = words(&[one; 3]);
        cube.extend(block(32, shape));
        let mut actor = words(&[0, 3]);
        actor.extend(b"0,0\0");
        actor.extend(words(&[0, 0]));
        actor.extend(&pose);
        actor.extend(words(&[0, 0, 5]));
        actor.extend(block(33, cube));
        let mut stream = b"NXUSTREAM\0\0".to_vec();
        stream.extend(words(&[281, 103]));
        stream.extend(block(42, actor));
        let len = stream.len() as u32;
        let mut bytes = words(&[len + 44, len]);
        bytes.extend(stream);
        bytes.extend(words(&[1, u32::MAX, 0, 7, 9, 1, 0, 0, 0]));
        let mut scene = Collision::new();
        assert_eq!(scene.add_level(&bytes).unwrap(), 1);
        let (a, b) = ([-3.0, 0.0, 0.0], [3.0, 0.0, 0.0]);
        assert!(scene.overlaps_sphere([0.0; 3], 0.1, STATIC_GEOMETRY));
        let ray = scene.cast(a, b, STATIC_GEOMETRY);
        let sweep = scene.sweep_capsule(a, b, 0.2, 0.1, STATIC_GEOMETRY);
        // A controller walked from `a` at the cube, whose near face is at x = -1: stopped short of it, or through.
        let walked = scene
            .move_controller(
                super::super::ControllerMove {
                    centre: a,
                    radius: 0.2,
                    height: 0.2,
                    motion: [3.0, 0.0, 0.0],
                    step_offset: 0.0,
                    contact_offset: 0.01,
                    slope_limit: 0.5,
                    min_distance: 0.001,
                    elapsed: 1.0 / 30.0,
                    mask: STATIC_GEOMETRY,
                },
                &[],
            )
            .expect("the controller moves")
            .centre[0];
        (ray.is_some(), sweep.is_some(), walked < -1.0)
    };
    assert_eq!(query(0), (true, true, true));
    assert_eq!(
        (query(0x40), query(7), query(0x10)),
        ((false, true, true), (true, false, false), (true, true, false))
    );
}
