use super::*;
use crate::shadow_partition::{CasterBounds, fit_projection, set_light_direction};

/// The level's own axes, as a sun's frame.
const LEVEL_AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];

fn splat(v: f32) -> Vec3 {
    Vec3::new(v, v, v)
}

fn bounds(min: Vec3, max: Vec3) -> Bounds {
    Bounds { min, max }
}

/// The level's own geometry is no object the sun's light camera marks: it never casts into the sun's maps, whatever
/// its mesh's casts-shadow slot (its shadows are its lightmaps, #452).
#[test]
fn the_levels_geometry_never_casts_into_the_sun_maps() {
    assert!(!casts_into_sun_maps(CasterSource::Level, true));
    assert!(!casts_into_sun_maps(CasterSource::Level, false));
}

/// A model's mesh casts exactly when its own casts-shadow slot is set (`GetByte_0x48` 0x0055B450, the node's +0x48,
/// MMHMeshCastRuntimeShadow): the flag decides, and nothing else changes it.
#[test]
fn a_models_mesh_casts_exactly_when_its_casts_shadow_slot_is_set() {
    assert!(casts_into_sun_maps(CasterSource::Model, true));
    assert!(!casts_into_sun_maps(CasterSource::Model, false));
}

/// `dadefaultsub.sub.xml` `Shadow0_*` / `Shadow1_*` exclude `class eye`, `attribute fadeoutobject` (0x10),
/// `attribute hidden` (0x400), and `attribute UnsupportedCaster` (`NODE_NO_PSSM`, 0x20000).
#[test]
fn shadow_group_excludes_fadeoutobject_unsupported_caster_hidden_and_eye_class() {
    assert!(casts_in_shadow_group(CasterSource::Model, true, 1 << 10, 0x4000));
    assert!(!casts_in_shadow_group(CasterSource::Level, true, 0, 0));
    assert!(!casts_in_shadow_group(CasterSource::Model, false, 0, 0));
    assert!(!casts_in_shadow_group(
        CasterSource::Model,
        true,
        EYE_SHADOW_CATEGORY,
        0
    ));
    for excluded in [0x10, 0x400, 0x2_0000] {
        assert!(
            !casts_in_shadow_group(CasterSource::Model, true, 0, excluded),
            "attribute {excluded:#x} must exclude caster"
        );
    }
}

/// Fixture: a hull wide enough to hold nothing back.
fn wide_hull() -> Bounds {
    bounds(splat(-100.0), splat(100.0))
}

/// Fixture: a hull of x and y from -5 to 5 and z from -1 to 1.
fn small_hull() -> Bounds {
    bounds(Vec3::new(-5.0, -5.0, -1.0), Vec3::new(5.0, 5.0, 1.0))
}

/// The casters' box after [`add_sphere`] of each (centre, radius) in turn from [`EMPTY`].
fn added(hull: &Bounds, margin: f32, spheres: &[(Vec3, f32)]) -> Bounds {
    let mut box_ = EMPTY;
    for &(c, r) in spheres {
        add_sphere(&mut box_, hull, margin, c, r);
    }
    box_
}

fn xy(b: Bounds) -> (f32, f32, f32, f32) {
    (b.min.x, b.max.x, b.min.y, b.max.y)
}

/// AddSphere 0x00452570: on one hull, x is held in the slice while z's sun side passes it by the margin and z's far
/// side is held in it.
#[test]
fn a_sphere_is_held_in_the_slice_but_for_the_light_side_of_z() {
    let hull = bounds(Vec3::new(-5.0, -5.0, 0.0), Vec3::new(5.0, 5.0, 2.0));
    let margin = 6.0;
    let mut box_ = EMPTY;
    add_sphere(&mut box_, &hull, margin, Vec3::new(4.0, 0.0, 30.0), 3.0);
    // x never leaves the hull; z's sun side passes it by 3 depths.
    assert_eq!((box_.min.x, box_.max.x, box_.max.z), (1.0, 5.0, 8.0));
    let mut box_ = EMPTY;
    add_sphere(&mut box_, &hull, margin, Vec3::new(1.0, 1.0, -9.0), 1.0);
    assert_eq!(box_.min.z, 0.0, "the far side is held in the hull");
    assert!((box_.max.x - box_.min.x - 2.0).abs() < 1e-6);
}

/// AddSphere 0x00452570 (0x00452574 to 0x00452734): x and y take the sphere's sides, centre less and plus the
/// radius as given, the box's min the least and max the greatest of it and what it held.
#[test]
fn add_sphere_0x00452570_takes_the_spheres_sides_in_x_and_y() {
    let first = (Vec3::new(1.0, 2.0, 3.0), 2.0);
    assert_eq!(xy(added(&wide_hull(), 0.0, &[first])), (-1.0, 3.0, 0.0, 4.0));
    let both = added(&wide_hull(), 0.0, &[first, (Vec3::new(-5.0, 3.0, 3.0), 1.0)]);
    assert_eq!(xy(both), (-6.0, 3.0, 0.0, 4.0));
}

/// AddSphere 0x00452570 (0x004525AD, 0x0045261C, 0x0045268C, 0x004526FC): x and y are held in the hull, a min never
/// below the hull's and a max never above it.
#[test]
fn add_sphere_0x00452570_holds_x_and_y_in_the_hull() {
    assert_eq!(
        xy(added(&small_hull(), 0.0, &[(Vec3::ZERO, 10.0)])),
        (-5.0, 5.0, -5.0, 5.0)
    );
    let corner = added(&small_hull(), 0.0, &[(Vec3::new(4.0, -4.0, 0.0), 3.0)]);
    assert_eq!(xy(corner), (1.0, 5.0, -5.0, -1.0));
}

/// AddSphere 0x00452570 (0x00452743 to 0x004527A8): z's sun side takes centre plus radius, capped at the hull's sun
/// side plus the margin (+0x288 + +0x6B0, 0x00452768): within the margin it passes the hull, beyond it it stops
/// there.
#[test]
fn add_sphere_0x00452570_lets_zs_sun_side_pass_the_hull_by_the_margin() {
    let margin = 6.0;
    let within = added(&small_hull(), margin, &[(Vec3::new(0.0, 0.0, 2.0), 1.0)]);
    assert_eq!(within.max.z, 3.0, "past the hull's 1, within the margin");
    let beyond = added(&small_hull(), margin, &[(Vec3::new(0.0, 0.0, 30.0), 3.0)]);
    assert_eq!(
        beyond.max.z,
        1.0 + margin,
        "capped at the hull's sun side plus the margin"
    );
}

/// AddSphere 0x00452570 (0x004527B6 to 0x0045281E): z's far side takes centre less radius, held up at the hull's
/// far side (+0x298, 0x004527E6), whatever the margin.
#[test]
fn add_sphere_0x00452570_holds_zs_far_side_in_the_hull() {
    assert_eq!(
        added(&small_hull(), 6.0, &[(Vec3::new(0.0, 0.0, -9.0), 1.0)]).min.z,
        -1.0
    );
    assert_eq!(added(&small_hull(), 6.0, &[(Vec3::ZERO, 0.5)]).min.z, -0.5);
}

/// AddSphere 0x00452570 (0x00452824 to 0x004528BC): x and y are made at least [`LEAST_THICKNESS`] thick, min =
/// min(min, max - 1) and then max = max(max, min + 1): a thin box keeps its max and moves its min.
#[test]
fn add_sphere_0x00452570_makes_x_and_y_a_metre_thick_on_the_min_side() {
    let box_ = added(&wide_hull(), 0.0, &[(Vec3::new(2.0, -3.0, 0.0), 0.25)]);
    assert_eq!((box_.min.x, box_.max.x), (2.25 - LEAST_THICKNESS, 2.25));
    assert_eq!((box_.min.y, box_.max.y), (-2.75 - LEAST_THICKNESS, -2.75));
}

/// AddSphere 0x00452570: a sphere wholly outside the hull in x is clamped to an inverted box, which the tail
/// (0x00452824) turns into one a metre thick, its min its max less 1: on the hull's high side min 4 and max 5, on
/// its low side the box lies past the hull, at the sphere's clamped side.
#[test]
fn add_sphere_0x00452570_leaves_a_sphere_outside_the_hull_a_metre_thick() {
    let high = added(&small_hull(), 0.0, &[(Vec3::new(20.0, 0.0, 0.0), 1.0)]);
    assert_eq!((high.min.x, high.max.x), (5.0 - LEAST_THICKNESS, 5.0));
    let low = added(&small_hull(), 0.0, &[(Vec3::new(-20.0, 0.0, 0.0), 1.0)]);
    assert_eq!((low.min.x, low.max.x), (-19.0 - LEAST_THICKNESS, -19.0));
    assert!(low.min.x <= low.max.x);
}

/// AddSphere 0x00452570 (0x004528C2 to 0x00452900): z gets no thickness; its tail lines leave a thin z as the
/// clamps gave it.
#[test]
fn add_sphere_0x00452570_leaves_z_thin() {
    let box_ = added(&wide_hull(), 0.0, &[(Vec3::ZERO, 0.25)]);
    assert_eq!((box_.min.z, box_.max.z), (-0.25, 0.25));
}

/// AddSphere 0x00452570: spheres add up into one box, each widening what the last left; with no thickening it is
/// the same box whichever goes first.
#[test]
fn add_sphere_0x00452570_adds_spheres_up_in_either_order() {
    let a = (Vec3::new(1.0, 2.0, 3.0), 2.0);
    let b = (Vec3::new(-4.0, 0.0, -1.0), 1.5);
    let ab = added(&wide_hull(), 0.0, &[a, b]);
    assert_eq!(ab, added(&wide_hull(), 0.0, &[b, a]));
    assert_eq!(ab, bounds(Vec3::new(-5.5, -1.5, -2.5), Vec3::new(3.0, 4.0, 5.0)));
}

/// Fixture: a slice's eight corners, a box from (0, -2, -1) to (4, 2, 1) in the level.
fn slice_corners() -> [Vec3; 8] {
    let (lo, hi) = (Vec3::new(0.0, -2.0, -1.0), Vec3::new(4.0, 2.0, 1.0));
    std::array::from_fn(|i| {
        Vec3::new(
            if i & 1 == 0 { lo.x } else { hi.x },
            if i & 2 == 0 { lo.y } else { hi.y },
            if i & 4 == 0 { lo.z } else { hi.z },
        )
    })
}

/// `ComputeLightSpaceBounds` (0x004534A0): the hull is the corners' box in the sun's frame (the light's view rows,
/// 0x00C1E830), not in the level's: a slanted sun gives the box of the corners' dot products with its rows.
/// `BeginFrame` (0x00453710) through `BuildLightSpaceHull` (0x00453684): the frame's hull is the corners' box in
/// the sun's frame, `ComputeLightSpaceBounds`'s own.
#[test]
fn the_hull_is_the_corners_box_in_the_suns_frame() {
    let axes = set_light_direction(Vec3::new(1.0, 1.0, -2.0));
    let corners = slice_corners();
    let hull = compute_light_space_bounds(&axes, &corners);
    for (axis, row) in axes.iter().enumerate() {
        let dots = corners.map(|c| row.dot(c));
        let least = dots.iter().copied().fold(f32::MAX, f32::min);
        let most = dots.iter().copied().fold(f32::MIN, f32::max);
        let extremes = (hull.min.to_array()[axis], hull.max.to_array()[axis]);
        assert_eq!(extremes, (least, most), "axis {axis}");
    }
    let level_box = Bounds::of(&corners);
    assert_ne!(
        hull.max.x - hull.min.x,
        level_box.max.x - level_box.min.x,
        "not the level's box"
    );
    let axes = set_light_direction(Vec3::new(1.0, -1.0, -2.0));
    assert_eq!(
        build_light_space_hull(&axes, &corners).0,
        compute_light_space_bounds(&axes, &corners)
    );
    let (hull, _) = build_light_space_hull(&LEVEL_AXES, &corners);
    assert_eq!(hull, bounds(Vec3::new(0.0, -2.0, -1.0), Vec3::new(4.0, 2.0, 1.0)));
}

/// 0x00453535 to 0x00453593: x and y are the corners' own extremes, and a caster's x and y are held in them
/// (AddSphere 0x00452570).
#[test]
fn the_hull_holds_the_casters_x_and_y() {
    let hull = compute_light_space_bounds(&LEVEL_AXES, &slice_corners());
    assert_eq!(xy(hull), (0.0, 4.0, -2.0, 2.0));
    assert_eq!(
        xy(added(&hull, 0.0, &[(Vec3::new(3.0, 1.0, 0.0), 2.0)])),
        (1.0, 4.0, -1.0, 2.0)
    );
}

/// 0x00453597 to 0x004535BF: z is the corners' range toward the sun (greatest at +0x288, least at +0x298). The
/// caster box's sun side is capped at the greatest plus the margin (AddSphere 0x0045276E), its far side held at the
/// least (0x004527E6).
#[test]
fn the_hulls_depth_caps_the_casters_sides() {
    let hull = compute_light_space_bounds(&LEVEL_AXES, &slice_corners());
    assert_eq!((hull.min.z, hull.max.z), (-1.0, 1.0));
    let margin = (hull.max.z - hull.min.z) * NEAR_MARGIN;
    let box_ = added(&hull, margin, &[(Vec3::new(2.0, 0.0, 0.0), 20.0)]);
    assert_eq!((box_.min.z, box_.max.z), (-1.0, 1.0 + margin));
}

/// 0x00453689 to 0x004536B5: the margin is |depth x +0x6AC| ([`NEAR_MARGIN`]), positive whichever way the sun
/// faces. BuildLightSpaceHull 0x00453680 (0x00453689 to 0x0045369D): the margin is the hull's own depth toward the
/// sun (+0x288 less +0x298) times [`NEAR_MARGIN`] (+0x6AC), under a slanted sun as under a straight one.
/// BuildLightSpaceHull 0x00453680 (FABS at 0x004536AB): the margin is never negative, whichever way the sun's frame
/// faces the slice, and a slice flat toward the sun gives none.
#[test]
fn the_margin_is_the_hulls_depth_times_the_near_margin_made_positive() {
    let corners = slice_corners();
    assert_eq!(build_light_space_hull(&LEVEL_AXES, &corners).1, 2.0 * NEAR_MARGIN);
    let (_, flipped) = build_light_space_hull(&[Vec3::X, -Vec3::Y, -Vec3::Z], &corners);
    assert_eq!(flipped, 2.0 * NEAR_MARGIN);
    let (hull, margin) = build_light_space_hull(&set_light_direction(Vec3::new(1.0, -1.0, -2.0)), &corners);
    let depth = hull.max.z - hull.min.z;
    assert!(
        depth > 2.0,
        "the slanted sun sees the slice deeper than its 2 m: {depth}"
    );
    assert_eq!(margin, depth * NEAR_MARGIN);
    for going in [
        Vec3::new(0.3, 0.2, -1.0),
        Vec3::new(-0.3, 0.5, 1.0),
        Vec3::new(2.0, -1.0, -0.5),
    ] {
        let (hull, margin) = build_light_space_hull(&set_light_direction(going), &corners);
        assert!(margin >= 0.0, "{going:?}");
        assert_eq!(margin, ((hull.max.z - hull.min.z) * NEAR_MARGIN).abs());
    }
    let flat = corners.map(|c| Vec3::new(c.x, c.y, 0.0));
    assert_eq!(build_light_space_hull(&LEVEL_AXES, &flat).1, 0.0);
}

/// BuildLightSpaceHull 0x00453680 (0x004536BB to 0x004536F8, the floats at 0x00AE7124 and 0x00AE7120): the casters'
/// box starts inverted at 1e33, x and y and the far side of z (+0x518) high, the maxes and z's sun side (+0x508)
/// low. So the first sphere inside the hull is the box, exactly.
#[test]
fn build_light_space_hull_0x00453680_starts_the_casters_box_empty() {
    assert_eq!(EMPTY, bounds(splat(1.0e33), splat(-1.0e33)));
    let (hull, margin) = build_light_space_hull(&LEVEL_AXES, &slice_corners());
    let first = added(&hull, margin, &[(Vec3::new(2.0, 0.0, 0.0), 1.0)]);
    assert_eq!(first, bounds(Vec3::new(1.0, -1.0, -1.0), Vec3::new(3.0, 1.0, 1.0)));
}

/// BuildLightSpaceHull 0x00453680 then AddSphere 0x00452570 (0x00452768 reads +0x6B0): the frame's margin is how
/// far the casters' sun side may pass the hull, and no further.
#[test]
fn build_light_space_hull_0x00453680_gives_add_sphere_its_margin() {
    let (hull, margin) = build_light_space_hull(&LEVEL_AXES, &slice_corners());
    let far = added(&hull, margin, &[(Vec3::new(2.0, 0.0, 50.0), 1.0)]);
    assert_eq!(far.max.z, hull.max.z + margin);
    let near = added(&hull, margin, &[(Vec3::new(2.0, 0.0, 2.0), 1.0)]);
    assert_eq!(near.max.z, 3.0, "within the margin the sphere's own side");
}

/// Fixture: a node that casts and is shown.
const CASTING: PartitionNode = PartitionNode {
    casts: true,
    hidden: false,
};
/// Fixture: a node that casts and is hidden.
const HIDDEN: PartitionNode = PartitionNode {
    casts: true,
    hidden: true,
};
/// Fixture: a node that is shown and does not cast.
const NOT_CASTING: PartitionNode = PartitionNode {
    casts: false,
    hidden: false,
};

/// [`mark_object_in_partition`] from [`EMPTY`] under no margin: whether the sphere went in, and the box.
fn marked(hull: &Bounds, axes: &[Vec3; 3], sphere: Option<(Vec3, f32)>, nodes: &[PartitionNode]) -> (bool, Bounds) {
    let mut box_ = EMPTY;
    let went_in = mark_object_in_partition(&mut box_, hull, 0.0, axes, sphere, nodes);
    (went_in, box_)
}

/// 0x00453729: the frame's casters start from none (+0x67C = 0), whatever the last frame had. A frame whose objects
/// add no sphere (`MarkObjectInPartition` 0x00454BD0) leaves the box empty and the map without casters
/// (`FitProjection` 0x00453240 keeps this frame's count, 0x0045342B).
#[test]
fn a_frame_starts_with_no_casters_whatever_the_last_had() {
    let (hull, margin) = build_light_space_hull(&LEVEL_AXES, &slice_corners());
    let last = CasterBounds {
        min: Vec3::new(1.0, -1.0, -1.0),
        max: Vec3::new(3.0, 1.0, 1.0),
        cast: true,
    };
    let mut box_ = EMPTY;
    let sphere = Some((Vec3::new(2.0, 0.0, 0.0), 1.0));
    let cast = mark_object_in_partition(&mut box_, &hull, margin, &LEVEL_AXES, sphere, &[HIDDEN]);
    assert!(!cast);
    assert_eq!(box_, EMPTY);
    let now = CasterBounds {
        min: box_.min,
        max: box_.max,
        cast,
    };
    assert!(!fit_projection(Some(&last), now).cast);
}

/// 0x00454C0E and 0x00454C12: an object that answers no world bounding sphere adds nothing, whatever its nodes.
/// `MarkNodeInPartition` (0x00454D70), 0x00454DC8: a lone node that answers no sphere (its slot +0x7c) adds
/// nothing, though it casts and is shown.
#[test]
fn an_object_without_a_sphere_adds_nothing() {
    assert_eq!(marked(&wide_hull(), &LEVEL_AXES, None, &[CASTING]), (false, EMPTY));
}

/// 0x00454C4F, 0x00454C5B and 0x00454D0D: with no node that both casts and lacks the hidden flag 0x400, the
/// object's sphere is not added. 0x00454DCE: a lone node with the hidden flag 0x400 adds nothing, though it casts
/// and has a sphere. 0x00454DE6: a lone node whose casts-shadow slot (+0x20) is false adds nothing.
#[test]
fn an_object_with_no_casting_shown_node_adds_nothing() {
    let sphere = Some((Vec3::new(1.0, 2.0, 3.0), 2.0));
    for nodes in [&[][..], &[NOT_CASTING], &[HIDDEN], &[NOT_CASTING, HIDDEN]] {
        assert_eq!(
            marked(&wide_hull(), &LEVEL_AXES, sphere, nodes),
            (false, EMPTY),
            "{nodes:?}"
        );
    }
}

/// 0x00454C6E and 0x00454D5E: one casting, shown node among others is enough, and the sphere goes in once however
/// many there are: the box is that of the one sphere. 0x00454E63: a lone node with a sphere, shown and casting,
/// adds its sphere once: the box is `AddSphere`'s for it.
#[test]
fn an_object_with_a_casting_shown_node_adds_its_sphere_once() {
    let sphere = (Vec3::new(1.0, 2.0, 3.0), 2.0);
    let once = added(&wide_hull(), 0.0, &[sphere]);
    assert_eq!(once, bounds(Vec3::new(-1.0, 0.0, 1.0), Vec3::new(3.0, 4.0, 5.0)));
    for nodes in [&[HIDDEN, CASTING][..], &[CASTING, CASTING, CASTING], &[CASTING]] {
        assert_eq!(
            marked(&wide_hull(), &LEVEL_AXES, Some(sphere), nodes),
            (true, once),
            "{nodes:?}"
        );
    }
}

/// 0x00454D0F to 0x00454D49: the centre is (x, y, z, 1) through the light's view rows (0x00C1E830) and divided by
/// w, so its place in the sun's frame is its dot products with the three rows. 0x00454E41 and 0x00454E4E: a lone
/// node's centre is (x, y, z, 1) through the light's view rows (0x00C1E830) divided by w: its dot products with the
/// sun's frame `SetLightDirection` gives.
#[test]
fn the_centre_is_taken_through_the_light_view_rows() {
    for (going, centre, radius) in [
        (Vec3::new(1.0, 1.0, -2.0), Vec3::new(4.0, -3.0, 2.0), 2.0),
        (Vec3::new(-1.0, 2.0, -3.0), Vec3::new(-2.0, 5.0, 1.0), 3.0),
    ] {
        let axes = set_light_direction(going);
        let (went_in, box_) = marked(&wide_hull(), &axes, Some((centre, radius)), &[CASTING]);
        assert!(went_in);
        let at = Vec3::new(axes[0].dot(centre), axes[1].dot(centre), axes[2].dot(centre));
        assert!((box_.min - (at - splat(radius))).length() < 1e-5, "{box_:?}");
        assert!((box_.max - (at + splat(radius))).length() < 1e-5, "{box_:?}");
    }
    // Rows that only swap the level's axes: the centre (1, 2, 3) lands at (2, 3, 1).
    let swapped = marked(
        &wide_hull(),
        &[Vec3::Y, Vec3::Z, Vec3::X],
        Some((Vec3::new(1.0, 2.0, 3.0), 2.0)),
        &[CASTING],
    );
    assert_eq!(
        swapped,
        (true, bounds(Vec3::new(0.0, 1.0, -1.0), Vec3::new(4.0, 5.0, 3.0)))
    );
}

/// 0x00454D4E and 0x00454D5E: the radius goes to `AddSphere` as it is, so the box is held in the hull and the sun
/// side only passes it by the margin. 0x00454E53: a lone node's radius goes to `AddSphere` as it is: a small one
/// gives its own width, a large one is held in the hull but for the sun side of z, which passes it by the margin.
#[test]
fn the_radius_goes_in_as_it_is_through_add_sphere() {
    let (hull, margin) = build_light_space_hull(&LEVEL_AXES, &slice_corners());
    let mark = |radius| {
        let mut box_ = EMPTY;
        let sphere = Some((Vec3::new(2.0, 0.0, 0.0), radius));
        assert!(mark_object_in_partition(
            &mut box_,
            &hull,
            margin,
            &LEVEL_AXES,
            sphere,
            &[CASTING]
        ));
        box_
    };
    assert_eq!((mark(0.5).min.x, mark(0.5).max.x), (1.5, 2.5));
    assert_eq!(xy(mark(0.75)), (1.25, 2.75, -0.75, 0.75));
    for big in [20.0, 30.0] {
        assert_eq!(
            mark(big),
            bounds(Vec3::new(0.0, -2.0, -1.0), Vec3::new(4.0, 2.0, 1.0 + margin))
        );
    }
}
