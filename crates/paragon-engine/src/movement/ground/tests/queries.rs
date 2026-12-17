use super::*;

/// `CCArea::IsSegmentClearExceptMover` 0x0067CFA0 with the creatures-excluded flag: a placeable's shape (group 0x4
/// is in mask 0x2011124) blocks the ray, with both ends lifted by 0.500001 (0x0067D030), and nothing blocks an
/// empty scene.
#[test]
fn is_segment_clear_except_mover_with_creatures_excluded_stops_at_a_shape() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let g = scene(&[]);
    let (eye, beyond) = ([0.0, 0.0, RAY_HEIGHT], [REACHED, 0.0, RAY_HEIGHT]);
    assert!(g.segment_clear_except_creatures(eye, beyond));
    let (phy, mmh) = model_shapes(&install, "plc_invisowide_01_0").expect("the exit's shapes");
    add(&g, PROP, &phy, &mmh, [BOX_AT, 0.0, 0.0], true);
    assert!(!g.segment_clear_except_creatures(eye, beyond));
    // Beside the box: clear.
    assert!(g.segment_clear_except_creatures([0.0, ASIDE, RAY_HEIGHT], [REACHED, ASIDE, RAY_HEIGHT]));
}

/// 0x0067D022..0x0067D034: both ends are raised by 0.500001 (0xB0DAA0) before the cast. A segment that passes under
/// the box only as given meets it once raised; one that crosses the box's top only as given clears it once raised.
#[test]
fn is_segment_clear_except_mover_lifts_both_ends() {
    let g = boxes_at(&[(OWNER, [0.0; 3])]);
    let along = |z: f32| ([-ACROSS, 0.0, z], [ACROSS, 0.0, z]);
    let (from, to) = along(-HALF_EXTENT - RAY_LIFT / 2.0);
    assert!(g.ray_clear(from, to, SAFE_FLAG_MASK), "under the box as given");
    assert!(
        !g.segment_clear_except_creatures(from, to),
        "through the box once raised"
    );
    let (from, to) = along(HALF_EXTENT - RAY_LIFT / 2.0);
    assert!(!g.ray_clear(from, to, SAFE_FLAG_MASK), "through the box as given");
    assert!(g.segment_clear_except_creatures(from, to), "over the box once raised");
    // Only z is raised: a segment beside the box in y stays beside it.
    assert!(g.segment_clear_except_creatures([-ACROSS, 2.0 * HALF_EXTENT, 0.0], [ACROSS, 2.0 * HALF_EXTENT, 0.0]));
}

/// 0x0067CFF0 and 0x0067D03A: the creatures-excluded flag casts under 0x2011124, the flag clear under 0x2011134.
/// The two differ by the creature controllers' group alone, so with the flag set no controller can be the hit, and
/// a placeable's shape (group 0x4) is met under either mask.
#[test]
fn is_segment_clear_except_mover_masks_differ_by_the_creature_group() {
    assert_eq!(SAFE_FLAG_MASK, 0x0201_1124);
    assert_eq!(WALK_MASK, 0x0201_1134);
    assert_eq!(WALK_MASK & !CREATURE_GROUP, SAFE_FLAG_MASK);
    assert_eq!(SAFE_FLAG_MASK & CREATURE_GROUP, 0);
    assert_ne!(SAFE_FLAG_MASK & PLACEABLES_GROUP, 0);
    // Under the flag clear, the level's and the placeables' shapes are met as well (the ray IsLocationSafe casts).
    let g = boxes_at(&[(OWNER, [0.0; 3])]);
    assert!(
        g.segment_hit_distance([-ACROSS, 0.0, 0.0], [ACROSS, 0.0, 0.0])
            .is_some()
    );
    let z = -RAY_LIFT;
    assert!(!g.segment_clear_except_creatures([-ACROSS, 0.0, z], [ACROSS, 0.0, z]));
    // An empty scene: nothing is hit, the answer is true (0x0067D0AD).
    let empty = scene(&[]);
    assert!(empty.segment_clear_except_creatures([-ACROSS, 0.0, 0.0], [ACROSS, 0.0, 0.0]));
    assert!(
        empty
            .segment_hit_distance([-ACROSS, 0.0, 0.0], [ACROSS, 0.0, 0.0])
            .is_none()
    );
}

/// `CCArea::IsSegmentClear` (0x0067C530): the scene's closest-hit ray under 0x24 (PUSH 0x24 at 0x0067C5C7) meeting
/// nothing between the ends is clear (0x0067C5E0): an empty scene, and boxes off the segment or past its end.
#[test]
fn is_segment_clear_0x0067c530_a_segment_meeting_nothing_is_clear() {
    assert_eq!(SIGHT_MASK, 0x24);
    assert!(scene(&[]).ray_clear(SEGMENT.0, SEGMENT.1, SIGHT_MASK));
    let aside = boxes_at(&[(OWNER, [10.0, 5.0, 0.0]), (8, [30.0, 0.0, 0.0])]);
    assert!(aside.ray_clear(SEGMENT.0, SEGMENT.1, SIGHT_MASK));
}

/// 0x0067C5DE: a placeable's shape (group 0x4) or static geometry (group 0x20: a tree's collision object, mask
/// 0x01001020) on the segment makes it not clear, from either end.
#[test]
fn is_segment_clear_0x0067c530_a_placeable_or_static_geometry_blocks() {
    let placeable = boxes_at(&[(OWNER, [10.0, 0.0, 0.0])]);
    assert!(!placeable.ray_clear(SEGMENT.0, SEGMENT.1, SIGHT_MASK));
    assert!(!placeable.ray_clear(SEGMENT.1, SEGMENT.0, SIGHT_MASK));
    let level = scene(&[]);
    assert!(level.ray_clear(SEGMENT.0, SEGMENT.1, SIGHT_MASK));
    assert!(level.add_trees(&one_tree()) > 0);
    assert!(!level.ray_clear(SEGMENT.0, SEGMENT.1, SIGHT_MASK));
}

/// PUSH 0x24 at 0x0067C5C7: a shape in neither group 0x4 nor 0x20 (here a creature's group 0x2 with Walkable
/// 0x02000000) does not block the segment; the same shape put in the Placeables group does.
#[test]
fn is_segment_clear_0x0067c530_a_shape_outside_the_mask_does_not_block() {
    let g = scene(&[]);
    let prop = add(&g, OWNER, &phy_of_actors(&[[0.0; 3]]), &[], [10.0, 0.0, 0.0], true);
    let set = |mask: u32| g.0.collision.write().unwrap().set_prop_mask(prop, Some(mask));
    set(0x2 | 0x0200_0000);
    assert!(g.ray_clear(SEGMENT.0, SEGMENT.1, SIGHT_MASK));
    set(PLACEABLES_GROUP);
    assert!(!g.ray_clear(SEGMENT.0, SEGMENT.1, SIGHT_MASK));
}

/// FindPerceptionNewcomers (0x006B8540) casts it between the two creatures' eyes, each `EYE_HEIGHT` (1.8) above its
/// place (`Ground::sees`): a box low between them, its top under the eyes, does not block; one at eye height does.
#[test]
fn is_segment_clear_0x0067c530_the_perception_ray_runs_between_the_eyes() {
    let (w, a, b) = two_apart(20.0);
    let low = boxes_at(&[(OWNER, [10.0, 0.0, 0.0])]);
    assert!(low.sees(&w, a, b));
    let at_eye = boxes_at(&[(OWNER, [10.0, 0.0, paragon_core::game::combat::perception::EYE_HEIGHT])]);
    assert!(!at_eye.sees(&w, a, b));
}

/// `CastCursorRay` 0x0070B590 calls `World::Raycast` with mask 0x2607 (0x0070B664) and the selection flag 1
/// (0x0070B662), which ORs in the selection group: a placeable's shape (group 0x4) is met.
#[test]
fn cast_cursor_ray_0x0070b590_casts_under_mask_0x2607_and_the_selection_group() {
    assert_eq!(CURSOR_MASK, 0x2607 | SELECTION);
    assert_ne!(CURSOR_MASK & PLACEABLES_GROUP, 0);
    let g = boxes_at(&[(OWNER, [5.0, 0.0, 0.0])]);
    let hits = g.cursor_hits([0.0; 3], [1.0, 0.0, 0.0]);
    assert_eq!(hits.iter().map(|(_, o)| *o).collect::<Vec<_>>(), [Some(OWNER)]);
}

/// `CastCursorRay` 0x0070B590 hands `World::Raycast` room for 0x20 hits (PUSH 0x20 at 0x0070B673): more shapes on
/// the ray than that give 32 hits.
#[test]
fn cast_cursor_ray_0x0070b590_keeps_at_most_32_hits() {
    let placed: Vec<(u32, [f32; 3])> = (0..MANY_BOXES)
        .map(|i| (FIRST_OWNER + i, [SPACING * (i + 1) as f32, 0.0, 0.0]))
        .collect();
    let g = boxes_at(&placed);
    assert_eq!(g.cursor_hits([0.0; 3], [1.0, 0.0, 0.0]).len(), 0x20);
}

/// `CastCursorRay` 0x0070B590 sorts the hits with `World::CompareHitsByCameraDistance` (0x0070B1A0, the qsort at
/// 0x0070B697): nearest first, whatever order the shapes were put in.
#[test]
fn cast_cursor_ray_0x0070b590_orders_the_hits_nearest_first() {
    let g = boxes_at(&[(9, [12.0, 0.0, 0.0]), (8, [4.0, 0.0, 0.0]), (OWNER, [8.0, 0.0, 0.0])]);
    let hits = g.cursor_hits([0.0; 3], [1.0, 0.0, 0.0]);
    assert_eq!(
        hits.iter().map(|(_, o)| *o).collect::<Vec<_>>(),
        [Some(8), Some(OWNER), Some(9)]
    );
    assert!(hits.windows(2).all(|w| w[0].0.distance <= w[1].0.distance));
}

/// `World::Raycast` (0x006497A0) keeps one hit for each object (0x006498A0..0x006498D8): a placeable of two boxes
/// on the ray gives one hit, its nearer.
#[test]
fn cast_cursor_ray_0x0070b590_keeps_one_hit_for_each_object() {
    let g = scene(&[]);
    add(
        &g,
        OWNER,
        &phy_of_actors(&[[0.0; 3], [4.0, 0.0, 0.0]]),
        &[],
        [4.0, 0.0, 0.0],
        true,
    );
    let hits = g.cursor_hits([0.0; 3], [1.0, 0.0, 0.0]);
    assert_eq!(
        hits.len(),
        1,
        "{:?}",
        hits.iter().map(|(h, _)| h.distance).collect::<Vec<_>>()
    );
    assert_eq!(hits[0].1, Some(OWNER));
    assert!((hits[0].0.distance - (4.0 - HALF_EXTENT)).abs() < 1e-3);
}

/// `CastCursorRay` 0x0070B590 hands `World::Raycast` an origin and a direction only (0x0070B669..0x0070B66E): what
/// lies past the far point is met, and what lies behind the origin is not.
#[test]
fn cast_cursor_ray_0x0070b590_runs_on_past_the_far_plane_and_not_behind_its_origin() {
    let far = boxes_at(&[(OWNER, [BEYOND_FAR, 0.0, 0.0])]);
    assert_eq!(
        far.cursor_hits([0.0; 3], [1.0, 0.0, 0.0]).first().map(|(_, o)| *o),
        Some(Some(OWNER))
    );
    let behind = boxes_at(&[(OWNER, [-5.0, 0.0, 0.0])]);
    assert!(behind.cursor_hits([0.0; 3], [1.0, 0.0, 0.0]).is_empty());
}

/// `World::CollectRayHits` 0x00648BD0: with no current scene (0x00648BD7) nothing is cast and there are no hits; an
/// empty scene meets nothing either.
#[test]
fn collect_ray_hits_with_no_scene_casts_nothing() {
    assert!(scene(&[]).sound_ray([-3.0, 0.0, 0.0], [3.0, 0.0, 0.0]).is_empty());
}

/// `World::CollectRayHits` 0x00648BD0 calls the scene's slot 0x18, `RaycastAllSegment` 0x0082E420, under the
/// query's mask. A placeable's box (whose group is in 0x1024) lying between the ends is met at its distance from
/// `from`, with its owner. One beyond `to` is not met, and a segment stopping short of the box meets nothing.
#[test]
fn collect_ray_hits_meets_what_lies_between_the_ends_under_the_mask() {
    assert_ne!(SOUND_QUERY_MASK & PLACEABLES_GROUP, 0);
    let g = boxes_at(&[(1, [0.0; 3]), (2, [5.0, 0.0, 0.0])]);
    let met = g.sound_ray([-3.0, 0.0, 0.0], [3.0, 0.0, 0.0]);
    assert_eq!(met.iter().map(|(_, o)| *o).collect::<Vec<_>>(), [Some(1)], "{met:?}");
    assert!((met[0].0.distance - (3.0 - HALF_EXTENT)).abs() < 1e-3, "{met:?}");
    assert!(
        g.sound_ray([-3.0, 0.0, 0.0], [-1.0, 0.0, 0.0]).is_empty(),
        "short of the box"
    );
    let both = g.sound_ray([-3.0, 0.0, 0.0], [8.0, 0.0, 0.0]);
    assert_eq!(
        both.iter().map(|(_, o)| *o).collect::<Vec<_>>(),
        [Some(1), Some(2)],
        "a longer segment reaches the second, the nearer first"
    );
}

/// `RaycastAllSegment` 0x0082E420 under `CollectRayHits` 0x00648BD0: a segment whose squared length is 1e-6
/// (0x00B26DD8) or less is not cast (0x0082E4BD-0x0082E4C4), so a sound's ray that short meets nothing, even
/// across a box's face. One just longer meets the box.
#[test]
fn collect_ray_hits_casts_no_segment_of_squared_length_1e_6_or_less() {
    let g = boxes_at(&[(OWNER, [0.0; 3])]);
    let face = HALF_EXTENT;
    // 0.0008 m across the face: squared 6.4e-7.
    assert!(
        g.sound_ray([face + 0.0004, 0.0, 0.0], [face - 0.0004, 0.0, 0.0])
            .is_empty()
    );
    assert!(g.sound_ray([face, 0.0, 0.0], [face, 0.0, 0.0]).is_empty(), "no length");
    // 0.002 m across it: squared 4e-6.
    let met = g.sound_ray([face + 0.001, 0.0, 0.0], [face - 0.001, 0.0, 0.0]);
    assert_eq!(met.iter().map(|(_, o)| *o).collect::<Vec<_>>(), [Some(OWNER)]);
}

/// `CollectRayHits` 0x00648BD0 passes the query's flag of 1 (0x00A2C845) on to the report's +0x30, so
/// `RaycastReportAll::onHit` (0x00828612) works out the edge angle of a box it meets: above 0 for a ray striking
/// inside a face, off the box's centre line, and at most 45.
#[test]
fn collect_ray_hits_gives_a_box_hit_its_edge_angle() {
    let g = boxes_at(&[(OWNER, [0.0; 3])]);
    let met = g.sound_ray([-3.0, 0.2, 0.1], [3.0, 0.2, 0.1]);
    let angle = met.first().expect("the box").0.edge_angle;
    assert!(angle > 0.0 && angle <= 45.0, "{angle}");
}

/// `RaycastAllSegment` 0x0082E420: a segment whose squared length is 1e-6 (0x00B26DD8) or less is not cast
/// (0x0082E4BD-0x0082E4C4) and meets nothing, even across a box's face; one just longer meets the box.
#[test]
fn raycast_all_segment_casts_no_segment_of_squared_length_1e_6_or_less() {
    let g = boxes_at(&[(OWNER, [0.0; 3])]);
    let face = HALF_EXTENT;
    // 0.0008 m across the face: squared 6.4e-7.
    assert!(
        g.object_ids([face + 0.0004, 0.0, 0.0], [face - 0.0004, 0.0, 0.0], SIGHT_MASK)
            .is_empty()
    );
    assert!(
        g.object_ids([face, 0.0, 0.0], [face, 0.0, 0.0], SIGHT_MASK).is_empty(),
        "no length"
    );
    // 0.002 m across it: squared 4e-6.
    let met = g.object_ids([face + 0.001, 0.0, 0.0], [face - 0.001, 0.0, 0.0], SIGHT_MASK);
    assert_eq!(met.iter().map(|(_, id)| *id).collect::<Vec<_>>(), [OWNER]);
}

/// 0x0082E420 casts from the start along the unit direction (0x004D47E0 by the length) as far as the length (pushed
/// at 0x0082E5BA): a box between the ends is met at its distance from the start, one beyond the end is not, and a
/// segment stopping short of a box meets nothing.
#[test]
fn raycast_all_segment_meets_what_lies_between_its_ends_and_nothing_beyond() {
    let g = boxes_at(&[(1, [0.0; 3]), (2, [5.0, 0.0, 0.0])]);
    let met = g.object_ids([-3.0, 0.0, 0.0], [3.0, 0.0, 0.0], SIGHT_MASK);
    assert_eq!(met.len(), 1, "{met:?}");
    assert_eq!(met[0].1, 1);
    assert!((met[0].0 - (3.0 - HALF_EXTENT)).abs() < 1e-3, "met at {}", met[0].0);
    assert!(
        g.object_ids([-3.0, 0.0, 0.0], [-1.0, 0.0, 0.0], SIGHT_MASK).is_empty(),
        "short of the box"
    );
    let both = g.object_ids([-3.0, 0.0, 0.0], [8.0, 0.0, 0.0], SIGHT_MASK);
    let mut ids: Vec<u32> = both.iter().map(|(_, id)| *id).collect();
    ids.sort_unstable();
    assert_eq!(ids, [1, 2], "a longer segment reaches the second");
}

/// 0x0082E594: the mask is the groups filter of the scene's raycast (0x0082E5CE): a placeable's box on the segment
/// is met under a mask holding its group, and not under one without it.
#[test]
fn raycast_all_segment_meets_only_shapes_in_the_mask() {
    let g = boxes_at(&[(OWNER, [0.0; 3])]);
    let (from, to) = ([-3.0, 0.0, 0.0], [3.0, 0.0, 0.0]);
    assert_eq!(g.object_ids(from, to, PLACEABLES_GROUP).len(), 1);
    assert!(g.object_ids(from, to, SIGHT_MASK & !PLACEABLES_GROUP).is_empty());
}

/// Fixture: the prop of the first placeable put in a scene.
const FIRST_PROP: u32 = 0;

/// A placeable's trigger twin under the cursor's ray (`Ground::set_trigger_twins`; `CastCursorRay` 0x0070B590 over
/// `RaycastAllRay` 0x0082E830, the SDK's all-shapes ray, which meets a trigger shape as any other): the ray meets the
/// twin [`TRIGGER_MARGIN`] before the box, as the placeable's own shape, and `World::Raycast` still keeps one hit for
/// the object. An object standing before the twin is met first, one behind it after; a camera inside the twin meets
/// the box and not the twin.
#[test]
fn cast_cursor_ray_0x0070b590_meets_a_trigger_twin_as_its_placeables_one_hit() {
    const BEFORE: u32 = 8;
    const BEHIND: u32 = 9;
    let g = boxes_at(&[
        (OWNER, [5.0, 0.0, 0.0]),
        (BEFORE, [3.0, 0.0, 0.0]),
        (BEHIND, [8.0, 0.0, 0.0]),
    ]);
    let face = 5.0 - HALF_EXTENT;
    let met = |g: &Ground, eye: f32| -> Vec<(Option<u32>, f32)> {
        g.cursor_hits([eye, 0.0, 0.0], [1.0, 0.0, 0.0])
            .iter()
            .map(|(hit, owner)| (*owner, eye + hit.distance))
            .collect()
    };
    let at = |hits: &[(Option<u32>, f32)], owner: u32| {
        hits.iter()
            .find(|(o, _)| *o == Some(owner))
            .map(|(_, x)| *x)
            .expect("met")
    };
    let bare = met(&g, 0.0);
    assert_eq!(
        bare.iter().map(|(o, _)| *o).collect::<Vec<_>>(),
        [Some(BEFORE), Some(OWNER), Some(BEHIND)]
    );
    assert!((at(&bare, OWNER) - face).abs() < 1e-3, "{bare:?}");
    g.set_trigger_twins(FIRST_PROP, true);
    let twinned = met(&g, 0.0);
    assert_eq!(
        twinned.iter().map(|(o, _)| *o).collect::<Vec<_>>(),
        [Some(BEFORE), Some(OWNER), Some(BEHIND)],
        "one hit for each object, in the same order"
    );
    assert!(
        (at(&twinned, OWNER) - (face - TRIGGER_MARGIN)).abs() < 1e-3,
        "{twinned:?}"
    );
    assert!((at(&twinned, BEFORE) - at(&bare, BEFORE)).abs() < 1e-6);
    assert!((at(&twinned, BEHIND) - at(&bare, BEHIND)).abs() < 1e-6);
    // From inside the twin, before the box: the box's face.
    let inside = met(&g, face - TRIGGER_MARGIN * 0.5);
    assert!((at(&inside, OWNER) - face).abs() < 1e-3, "{inside:?}");
}

/// A sound's ray (`SoundOcclusionCache::Query` 0x00A2C700 over `RaycastAllSegment` 0x0082E420) meets a placeable's
/// trigger twin and then its box, a hit each, both the placeable's: the fold takes the placeable's
/// `placeable_types.OcclusionFactor` once more. Every type with EnableCollisionEvent has the factor 0 in the game's
/// table (rows 159, 162, 233, 272 and 523), so the fold is what it was.
#[test]
fn collect_ray_hits_meets_a_trigger_twin_and_its_box() {
    use paragon_core::audio::occlusion::{Occluder, direct_occlusion};
    let g = boxes_at(&[(OWNER, [5.0, 0.0, 0.0])]);
    let ray = |g: &Ground| g.sound_ray([0.0; 3], [10.0, 0.0, 0.0]);
    assert_eq!(ray(&g).len(), 1);
    g.set_trigger_twins(FIRST_PROP, true);
    let met = ray(&g);
    assert_eq!(
        met.iter().map(|(_, o)| *o).collect::<Vec<_>>(),
        [Some(OWNER), Some(OWNER)],
        "{met:?}"
    );
    let face = 5.0 - HALF_EXTENT;
    assert!((met[0].0.distance - (face - TRIGGER_MARGIN)).abs() < 1e-3, "{met:?}");
    assert!((met[1].0.distance - face).abs() < 1e-3, "{met:?}");
    assert!(met.iter().all(|(hit, _)| hit.bits0 & PLACEABLES_GROUP != 0));
    let silent = Occluder::Placeable(0.0);
    assert_eq!(direct_occlusion(&[silent, silent]), direct_occlusion(&[silent]));
}

/// The perception ray (`Ground::sees`, FindPerceptionNewcomers 0x006B8540 over `RaycastClosestSegment` 0x0082DEB0)
/// and a trigger twin: the closest-shape ray meets the twin as it meets the box, so a twinned placeable hides a
/// creature from [`TRIGGER_MARGIN`] farther out on every side, and a creature standing inside the twin is not hidden
/// by it (the SDK's box answers nothing to a ray that starts inside it).
#[test]
fn is_segment_clear_0x0067c530_a_trigger_twin_blocks_the_perception_ray_as_its_box_does() {
    let eye = paragon_core::game::combat::perception::EYE_HEIGHT;
    let (w, a, b) = two_apart(20.0);
    // A box whose underside is half the margin over the eyes' line.
    let over = boxes_at(&[(OWNER, [10.0, 0.0, eye + HALF_EXTENT + TRIGGER_MARGIN * 0.5])]);
    assert!(over.sees(&w, a, b));
    over.set_trigger_twins(FIRST_PROP, true);
    assert!(!over.sees(&w, a, b), "the twin reaches down across the line");
    // A creature inside the twin of a box beside it, and one beyond: the twin is not met from inside, and nothing
    // else is between them.
    let (w, a, b) = two_apart(5.0);
    let beside = boxes_at(&[(OWNER, [0.0, HALF_EXTENT + TRIGGER_MARGIN * 0.5, eye])]);
    beside.set_trigger_twins(FIRST_PROP, true);
    assert!(beside.sees(&w, a, b));
}

/// SetPosition's snap and its like (`OverlapCapsule` 0x0082EC20, the SDK's overlapCapsuleShapes) count a trigger
/// twin, and the camera's sweep (`SweepCapsule` 0x0082F600, linearCapsuleSweep) does not: a capsule standing in the
/// twin's margin overlaps, and a swept one stops at the box.
#[test]
fn overlap_capsule_0x0082ec20_counts_a_trigger_twin_and_a_sweep_does_not() {
    let g = boxes_at(&[(OWNER, [5.0, 0.0, 0.0])]);
    let face = 5.0 - HALF_EXTENT;
    // A capsule whose side is half the margin short of the box.
    let radius = 0.1;
    let feet = [face - TRIGGER_MARGIN * 0.5 - radius, 0.0, -0.25];
    let overlaps = |g: &Ground| g.overlaps_capsule(feet, radius, 0.3, 0.25);
    let swept = |g: &Ground| g.camera_sweep([0.0; 3], [5.0, 0.0, 0.0], radius, PLACEABLES_GROUP);
    assert!(!overlaps(&g));
    let bare = swept(&g).expect("the box");
    g.set_trigger_twins(FIRST_PROP, true);
    assert!(overlaps(&g));
    let twinned = swept(&g).expect("the box");
    assert!((twinned[0] - bare[0]).abs() < 1e-6, "{bare:?} {twinned:?}");
    assert!((twinned[0] - (face - radius)).abs() < 1e-2, "{twinned:?}");
}

/// `CCArea::IsSegmentClearExceptMover` (0x0067CFA0) casts from its second point to its first (the pushes at
/// 0x0067D091..0x0067D09F), and the SDK's box answers nothing to a ray that starts inside it: a segment given from
/// inside a trigger twin's margin out of it is cast from outside in and meets the twin, and the same segment given the
/// other way round starts inside the twin and is clear. IsLocationSafe's footprint ray (0x0073DE70) is the first kind
/// at a candidate whose low corner is in a twin.
#[test]
fn is_segment_clear_except_mover_casts_from_its_second_point_into_a_trigger_twin() {
    let g = boxes_at(&[(OWNER, [5.0, 0.0, 0.0])]);
    let face = 5.0 - HALF_EXTENT;
    let lift = paragon_core::world::placement::RAY_LIFT;
    let inside = [face - TRIGGER_MARGIN * 0.5, 0.0, -lift];
    let outside = [face - 1.0, 0.0, -lift];
    assert!(g.segment_clear_except_creatures(inside, outside) && g.segment_clear_except_creatures(outside, inside));
    g.set_trigger_twins(FIRST_PROP, true);
    assert!(
        !g.segment_clear_except_creatures(inside, outside),
        "cast from outside into the twin"
    );
    assert!(
        g.segment_clear_except_creatures(outside, inside),
        "cast from inside the twin out"
    );
}

#[test]
fn proof_cursor_deduplicates_before_limiting_hits() {
    // World::Raycast 0x006497A0 limits accepted records, not the number of raw shapes examined.
    let g = scene(&[]);
    let boxes: Vec<_> = (1..=128).map(|n| [n as f32 * 2.0, 0.0, 0.0]).collect();
    add(&g, OWNER, &phy_of_actors(&boxes), &[], [0.0; 3], true);
    add(&g, OWNER + 1, &phy_of_actors(&[[0.0; 3]]), &[], [260.0, 0.0, 0.0], true);
    let owners: Vec<_> = g
        .cursor_hits([0.0; 3], [1.0, 0.0, 0.0])
        .into_iter()
        .map(|h| h.1)
        .collect();
    assert_eq!(owners, [Some(OWNER), Some(OWNER + 1)]);
}

#[test]
fn proof_script_sight_ignores_a_matching_invalid_id() {
    // CHECKLINEOFSIGHTOBJECT 0x00668DB0 passes -1. CCArea::LineOfSight 0x0067C3F0
    // compares that to GetActorObjectId 0x0081C970 before looking up any placeable.
    let xml = r#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103">
      <NxSceneDesc><NxActorDesc hasBody="false">
      <NxBoxShapeDesc dimensions="1 1 1"><NxShapeDesc><NxGroupsMask bits0="4"/></NxShapeDesc></NxBoxShapeDesc>
      </NxActorDesc></NxSceneDesc></NxuPhysicsCollection></NXUSTREAM2>"#;
    let mut bytes = ((xml.len() + 16) as u32).to_le_bytes().to_vec();
    bytes.extend_from_slice(&(xml.len() as u32).to_le_bytes());
    bytes.extend_from_slice(xml.as_bytes());
    bytes.extend_from_slice(&[0; 8]);
    let g = Ground::empty_static();
    assert_eq!(g.0.collision.write().unwrap().add_level(&bytes).unwrap(), 1);
    let (a, b) = ([-2.0, 0.0, 0.0], [2.0, 0.0, 0.0]);
    assert!(!g.ray_clear(a, b, 0x24));
    assert!(g.line_of_sight(a, b));
}

#[test]
fn proof_splat_fallback_reaches_beyond_one_kilometre() {
    // SpawnSplat 0x005405E0 falls back to RaycastClosestRay 0x0082E620 with NX_MAX_F32.
    let g = floors(false, &[(0.0, 0x20)]);
    assert!(near(g.splat_ground([0.0, 0.0, 1100.0]), 0.0));
}

/// `Combat::LineOfSight`'s ray (0x0067C750 over `CCArea::LineOfSight` 0x0067C3F0) is the scene's closest ray, which a
/// box containing its start does not answer (PhysXCore.dll 2.8.1.21 `NxRayAABBIntersect2` 0x1017A440): from inside a
/// sight-blocking placeable's box the sight passes, where from outside that box blocks it.
#[test]
fn combat_line_of_sight_is_not_blocked_by_a_box_its_ray_starts_inside() {
    let g = boxes_at(&[(OWNER, [0.0; 3])]);
    let (inside, outside, beyond) = ([0.0; 3], [-ACROSS, 0.0, 0.0], [ACROSS, 0.0, 0.0]);
    let target = OWNER + 1;
    assert!(g.attack_sight(inside, beyond, target, beyond, SIGHT_MASK));
    assert!(!g.attack_sight(outside, beyond, target, beyond, SIGHT_MASK));
}
