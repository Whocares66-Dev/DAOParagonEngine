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
    let cast = |mask| scene.cast_all_front([0.0; 3], [40.0, 0.0, 0.0], mask, 8);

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
    let hits = scene.cast_all_front([-20.0, 0.0, 0.0], [40.0, 0.0, 0.0], STATIC_GEOMETRY | PLACEABLES, 8);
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
    let hits = scene.cast_all_front([0.0; 3], [100_000.0, 0.0, 0.0], TREE_MASK, 8);
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert!((hits[0].point[0] - 4_999.0).abs() < 0.1, "the far sphere: {hits:?}");
}

/// `PhysicsScene::RaycastAllRay` 0x0082E830 is raycastAllShapes (scene slot 0x1B8, 0x0082E93D): every shape the
/// ray meets under the mask is reported, not only the nearest.
#[test]
fn raycast_all_ray_reports_every_shape_the_ray_meets() {
    let mut scene = Collision::new();
    spheres(&mut scene, &[[10.0, 0.0, 0.0], [20.0, 0.0, 0.0], [30.0, 0.0, 0.0]]);
    let hits = scene.cast_all_front([0.0; 3], [40.0, 0.0, 0.0], TREE_MASK, 8);
    let mut met: Vec<f32> = hits.iter().map(|h| h.point[0].round()).collect();
    met.sort_by(f32::total_cmp);
    assert_eq!(met, vec![9.0, 19.0, 29.0], "{hits:?}");
}

/// Single-pass `CastAll`: distinct co-distant surfaces are all reported (never skipped by an epsilon step), and a
/// rejected back-face never hides a co-distant or nearby valid front-face in `cast_all_front`.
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
    let front_hits = scene.cast_all_front([-4.0, 0.0, 0.0], [6.0, 0.0, 0.0], both, 8);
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
    let inside_front = scene.cast_all_front([0.0, 0.0, 0.0], [6.0, 0.0, 0.0], both, 8);
    assert_eq!(
        inside_front.len(),
        1,
        "only prop_behind_exit's front face: {inside_front:?}"
    );
    assert_eq!(inside_front[0].prop, Some(prop_behind_exit));
    assert!((inside_front[0].distance - 1.0).abs() < 1e-3, "{inside_front:?}");

    // Two-sided cast_all from x = 0 reports both back-face exits and prop_behind_exit's entry + exit.
    let inside_all = scene.cast_all([0.0, 0.0, 0.0], [6.0, 0.0, 0.0], both, 8);
    assert_eq!(inside_all.len(), 4, "two exits + entry + exit: {inside_all:?}");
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
    assert_eq!(scene.room_at([0.0, 0.0, 10.0]), Some(7));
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
    // Every hit of a ray: the twin once, where the ray enters it, then the box's faces, all the placeable's.
    let fronts = scene.cast_all_front(from, to, PLACEABLES, 8);
    let distances: Vec<f32> = fronts.iter().map(|h| h.distance).collect();
    assert_eq!(fronts.len(), 2, "{fronts:?}");
    assert!(
        (distances[0] - (4.0 - TWIN)).abs() < 1e-3 && (distances[1] - (4.0 - HALF)).abs() < 1e-3,
        "{distances:?}"
    );
    assert!(fronts.iter().all(|h| h.prop == Some(prop)));
    let all = scene.cast_all(from, to, PLACEABLES, 8);
    assert_eq!(all.len(), 3, "the twin's entry and the box's two faces: {all:?}");
    // A ray under a mask the box is not in meets neither.
    assert!(first(&scene, from, to).is_some() && scene.cast(from, to, STATIC_GEOMETRY).is_none());
    // A placeable's mask written over its shapes' is its twins' too (`PhysicsActor::SetGroupsMask` 0x0081E5F0 writes
    // every shape of the actor).
    scene.set_prop_mask(prop, STATIC_GEOMETRY);
    let masked = scene
        .cast(from, to, STATIC_GEOMETRY)
        .expect("the twin under the written mask");
    assert!((masked.distance - (4.0 - TWIN)).abs() < 1e-3);
    assert!(first(&scene, from, to).is_none());
    scene.set_prop_mask(prop, 0);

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
