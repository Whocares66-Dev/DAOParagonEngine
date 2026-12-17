//! Behavioral contracts for the rendering rules exposed to the host.
//!
//! Oracle: GOG DAOrigins.exe, verified with `objdump -d --x86-asm-syntax=intel
//! --start-address=0x... --stop-address=0x... $PARAGON_GAME/bin_ship/DAOrigins.exe`.
//! Addresses below are instruction addresses in that image, not inferred symbol names.
//! Secondary audit: daodecomp/src/Rendering/{ShadowMaps,SpeedTreeForest,SceneCamera,
//! GraphicsDriver,IGraphicsInternal,TextureManager,ObjectNodeWeapontrail}.cpp,
//! the material/object routines in that directory, and Scripting/ScriptCommand.cpp.
//! Integer results, branch choices, ordering and bytes are exact; geometric arithmetic
//! uses an explicit tolerance. Host encodings (tree MeshTags) are checked separately
//! from executable behavior. Unported device/allocator work is outside these contracts.

use crate::{
    atmosphere as atmo, display_gamma as gamma, material_instance as material, model_node as model,
    remote_material as remote, scene_camera as camera, shadow_maps as shadows, shadow_partition as partition,
    texture_manager as texture, tree_lod as tree, vignette, weapon_trail,
};
use paragon_math::math::{Quat, Vec3};
use paragon_types::GameMode;
use std::cell::RefCell;
use std::collections::BTreeMap;

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() <= 2.0e-5, "{actual} != {expected}");
}

fn close_vec(actual: Vec3, expected: Vec3) {
    close(actual.x, expected.x);
    close(actual.y, expected.y);
    close(actual.z, expected.z);
}

struct Options(f32, f32);
impl shadows::ShadowOptions for Options {
    fn option_number(&self, key: &str) -> f32 {
        match key {
            "VideoOptions.GraphicsDetailLevel" => self.0,
            "VideoOptions.EnableShadows" => self.1,
            _ => panic!("unexpected option {key}"),
        }
    }
}

/// SetDetailLevel 0x004556FC returns for an unchanged level; 0x0045572F
/// skips descriptors at level zero; 0x00455792 writes far² for other changes.
#[test]
fn shadow_detail_rebuilds_only_on_change() {
    let mut maps = shadows::ShadowMaps::default();
    assert_eq!((maps.detail(), maps.reaches(), maps.far_writes()), (3, (10.0, 30.0), 0));
    for (level, reach, writes) in [
        (3, (10.0, 30.0), 0),
        (1, (5.0, 15.0), 1),
        (1, (5.0, 15.0), 1),
        (2, (7.0, 20.0), 2),
        (0, (0.0, 0.0), 2),
        (3, (10.0, 30.0), 3),
    ] {
        maps.set_detail_level(level);
        assert_eq!((maps.reaches(), maps.far_writes()), (reach, writes));
    }
    assert_eq!(shadows::reaches_of_level(-1), None);
    assert_eq!(shadows::reaches_of_level(4), None);
}

/// ApplyChangedOptions calls SetEnabled at 0x005E18CD before graphics detail
/// at 0x005E1B77; unchanged options do not reapply their stores.
#[test]
fn shadow_option_changes_preserve_call_order_and_latches() {
    let mut maps = shadows::ShadowMaps::at_start(&Options(3.0, 1.0));
    maps.apply_changed_options(&Options(2.0, 0.0));
    assert!(maps.enabled());
    maps.set_enabled(false);
    maps.apply_changed_options(&Options(2.0, 0.0));
    assert!(!maps.enabled());
    maps.apply_changed_options(&Options(0.0, 1.0));
    assert!(!maps.enabled());
    maps.apply_changed_options(&Options(0.0, 0.0));
    maps.apply_changed_options(&Options(0.0, 1.0));
    assert!(maps.enabled());
    assert_eq!(maps.maps(), None); // Enabled does not create level-zero maps.
}

/// SetGraphicsDetailLevel 0x00458ED9/0x00458EF0/0x00458EF5 selects 0,1,3,
/// otherwise the default branch; Create 0x00455580 and BlurPartition 0x004518E0.
#[test]
fn shadow_detail_tables_and_partition_sizes_agree() {
    let mut maps = shadows::ShadowMaps::default();
    for (level, distances, side, blurred) in [
        (0, [100.0, 25.0, 5.0], None, false),
        (1, [1000.0, 40.0, 15.0], Some(512), false),
        (2, [1000.0, 60.0, 30.0], Some(512), true),
        (3, [1000.0, 80.0, 30.0], Some(1024), true),
    ] {
        maps.set_graphics_detail_level(level);
        assert_eq!(shadows::emitter_lod_distances(level), distances);
        assert_eq!(maps.maps().map(|m| m.size), side);
        assert_eq!(maps.maps().is_some_and(|m| m.near_blurred), blurred);
        maps.set_enabled(false);
        assert_eq!(maps.maps(), None);
    }
}

/// A frame's far reach with the maps on and the camera close in (`ShadowMaps::Update` 0x00453900): the far map's far end.
fn shadow_far(reach: &mut shadows::ShadowReach, near: f32) -> f32 {
    reach.update_frame(near, true, 0.0, (0.0, f32::INFINITY)).unwrap()[1].1
}

/// Cutscene Load squares only positive radii (0x007E2193-0x007E21A0),
/// UpdateSplits precedes ResetMatrices (0x00453A45), teardown restores 0x00BF2094.
#[test]
fn shadow_cut_override_has_one_frame_latency_and_nested_restore() {
    let mut reach = shadows::ShadowReach::default();
    let outer = reach.begin_cut(12.0);
    assert_eq!(outer, -1.0);
    assert_eq!(shadow_far(&mut reach, 5.0), 30.0);
    assert_eq!(shadow_far(&mut reach, 5.0), 12.0);
    let inner = reach.begin_cut(7.0);
    assert_eq!(inner, 144.0);
    reach.set_detail_far(20.0); // Detail reset takes the active cut immediately.
    assert_eq!(shadow_far(&mut reach, 5.0), 7.0);
    reach.end_cut(inner);
    assert_eq!(shadow_far(&mut reach, 5.0), 7.0);
    assert_eq!(shadow_far(&mut reach, 5.0), 12.0);
    reach.end_cut(outer);
    assert_eq!(shadow_far(&mut reach, 5.0), 12.0); // Restoring unset does not restore far².
    reach.set_detail_far(20.0);
    assert_eq!(shadow_far(&mut reach, 5.0), 20.0);
}

/// Update's drawn-bit test at 0x00453A90 resets once when disabled;
/// later disabled frames do not consume a new override.
#[test]
fn shadow_disabled_frames_reset_only_once() {
    let mut reach = shadows::ShadowReach::default();
    reach.begin_cut(9.0);
    assert_eq!(
        reach
            .update_frame(5.0, false, 0.0, (0.0, f32::INFINITY))
            .map(|s| s[1].1),
        None
    );
    reach.begin_cut(6.0);
    assert_eq!(
        reach
            .update_frame(5.0, false, 0.0, (0.0, f32::INFINITY))
            .map(|s| s[1].1),
        None
    );
    assert_eq!(
        reach.update_frame(5.0, true, 0.0, (0.0, f32::INFINITY)).map(|s| s[1].1),
        Some(9.0)
    );
    assert_eq!(
        reach.update_frame(5.0, true, 0.0, (0.0, f32::INFINITY)).map(|s| s[1].1),
        Some(6.0)
    );
}

/// Positive-only radius compare 0x007E2193 and far-to-near hold in splits.
#[test]
fn shadow_nonpositive_cut_radii_leave_override_unchanged() {
    for radius in [-10.0, -0.0, 0.0, f32::NAN] {
        let mut reach = shadows::ShadowReach::default();
        reach.begin_cut(radius);
        assert_eq!(shadow_far(&mut reach, 40.0), 40.0);
        assert_eq!(shadow_far(&mut reach, 0.0), 30.0);
    }
}

/// UpdateSplits 0x0045377C compares against the DOUBLE 0.4; the nearest
/// float 0.4 is above it. The shift is blend*(20-near), not normalized blend.
#[test]
fn shadow_split_blend_threshold_is_a_double() {
    let below = f32::from_bits(0.4_f32.to_bits() - 1);
    assert_eq!(shadows::update_splits_widened(10.0, 30.0, below), (10.0, 30.0));
    assert_eq!(shadows::update_splits_widened(10.0, 30.0, 0.4), (14.0, 34.0));
    assert_eq!(shadows::update_splits_widened(10.0, 30.0, 1.0), (20.0, 40.0));
    assert_eq!(shadows::update_splits_widened(10.0, 30.0, f32::NAN), (10.0, 30.0));
    assert_eq!(shadows::update_splits_widened(25.0, 30.0, 2.0), (15.0, 20.0));
}

/// 0x004537E9-0x0045383B holds far to near, THEN caps at camera far.
/// No validity repair is applied when the camera far clip is below near.
#[test]
fn shadow_slice_clipping_order_and_equalities() {
    for (far, clip, expected) in [
        (3.0, 100.0, 10.0),
        (10.0, 100.0, 10.0),
        (30.0, 20.0, 20.0),
        (30.0, 5.0, 5.0),
    ] {
        assert_eq!(
            shadows::update_splits_slices(0.1, clip, 10.0, far),
            [(0.1, 10.0), (10.0, expected)]
        );
    }
}

/// Regression: TEST AH,0x41 at 0x004537ED/0x00453810 takes JNE on
/// unordered comparisons: NaN far selects near; NaN camera far selects camera far.
#[test]
fn shadow_slice_unordered_operands_follow_x87_branches() {
    assert_eq!(
        shadows::update_splits_slices(0.1, 100.0, 10.0, f32::NAN)[1],
        (10.0, 10.0)
    );
    assert!(shadows::update_splits_slices(0.1, f32::NAN, 10.0, 30.0)[1].1.is_nan());
    assert_eq!(shadows::update_splits_slices(0.1, 100.0, f32::NAN, 30.0)[1].1, 100.0);
    let mut reach = shadows::ShadowReach::default();
    reach.set_detail_far(f32::NAN);
    assert_eq!(shadow_far(&mut reach, 10.0), 10.0);
}

fn hull() -> partition::Bounds {
    partition::Bounds {
        min: Vec3::new(-2.0, -2.0, -2.0),
        max: Vec3::new(2.0, 2.0, 2.0),
    }
}

/// BuildFrustum 0x00451E19 uses tan(fov/2); right x forward is not
/// normalized (0x00451E8B-0x00451EDB), and near corners precede far corners.
#[test]
fn partition_frustum_respects_aspect_axes_and_corner_order() {
    let view = partition::ViewCamera {
        position: Vec3::new(3.0, 4.0, 5.0),
        forward: Vec3::Y,
        right: Vec3::X,
        fov: std::f32::consts::FRAC_PI_2,
        aspect: 2.0,
    };
    let frustum = partition::build_frustum(&view, 1.0, 3.0);
    let expected = [
        [1.0, 5.0, 6.0],
        [5.0, 5.0, 6.0],
        [5.0, 5.0, 4.0],
        [1.0, 5.0, 4.0],
        [-3.0, 7.0, 8.0],
        [9.0, 7.0, 8.0],
        [9.0, 7.0, 2.0],
        [-3.0, 7.0, 2.0],
    ];
    for (actual, [x, y, z]) in frustum.corners.into_iter().zip(expected) {
        close_vec(actual, Vec3::new(x, y, z));
    }
    close_vec(frustum.centre, Vec3::new(3.0, 6.0, 5.0));
    let degenerate = partition::build_frustum(&view, 0.0, 0.0);
    assert_eq!(degenerate.corners, [view.position; 8]);
    let scaled = partition::build_frustum(
        &partition::ViewCamera {
            right: Vec3::X * 2.0,
            ..view
        },
        1.0,
        1.0,
    );
    close_vec(scaled.corners[0], Vec3::new(-1.0, 5.0, 7.0));
}

/// ComputeLightSpaceBounds 0x004534A0 rotates the corners; BuildLightSpaceHull
/// 0x004536AB takes abs(depth*3). Public bounds use true min/max z.
#[test]
fn partition_hull_rotates_before_bounding_and_extends_sun_side() {
    let view = partition::ViewCamera {
        position: Vec3::ZERO,
        forward: Vec3::Y,
        right: Vec3::X,
        fov: 0.0,
        aspect: 1.0,
    };
    let f = partition::build_frustum(&view, 2.0, 5.0);
    let axes = [Vec3::Y, Vec3::Z, -Vec3::X];
    let (bounds, margin) = partition::build_light_space_hull(&axes, &f.corners);
    assert_eq!(bounds.min, Vec3::new(2.0, 0.0, 0.0));
    assert_eq!(bounds.max, Vec3::new(5.0, 0.0, 0.0));
    assert_eq!(margin, 0.0);
    let (_, margin) = partition::build_light_space_hull(&[Vec3::X, Vec3::Z, Vec3::Y], &f.corners);
    assert_eq!(margin, 9.0);
}

/// AddSphere 0x00452570 clips XY to hull, z to hull plus margin;
/// 0x00452824 onward grows thin XY on the MIN side only, never z.
#[test]
fn partition_sphere_clipping_and_minimum_thickness() {
    let mut bounds = partition::EMPTY;
    partition::add_sphere(&mut bounds, &hull(), 3.0, Vec3::ZERO, 0.0);
    assert_eq!(
        bounds,
        partition::Bounds {
            min: Vec3::new(-1.0, -1.0, 0.0),
            max: Vec3::ZERO
        }
    );
    partition::add_sphere(&mut bounds, &hull(), 3.0, Vec3::new(0.0, 0.0, 10.0), 100.0);
    assert_eq!(
        bounds,
        partition::Bounds {
            min: Vec3::new(-2.0, -2.0, -2.0),
            max: Vec3::new(2.0, 2.0, 5.0)
        }
    );
    let mut outside = partition::EMPTY;
    partition::add_sphere(&mut outside, &hull(), 0.0, Vec3::new(10.0, 10.0, 0.0), 0.0);
    assert_eq!(outside.min, Vec3::new(1.0, 1.0, 0.0));
    assert_eq!(outside.max, Vec3::new(2.0, 2.0, 0.0));
}

/// MarkObjectInPartition 0x00454C12 rejects absent spheres; 0x00454C4F and
/// 0x00454C5B require one casting, visible node before adding the object's sphere.
#[test]
fn partition_marking_requires_a_visible_caster_and_a_sphere() {
    use partition::PartitionNode as Node;
    for nodes in [
        vec![],
        vec![Node {
            casts: false,
            hidden: false,
        }],
        vec![Node {
            casts: true,
            hidden: true,
        }],
    ] {
        let mut bounds = partition::EMPTY;
        assert!(!partition::mark_object_in_partition(
            &mut bounds,
            &hull(),
            0.0,
            &[Vec3::X, Vec3::Y, Vec3::Z],
            Some((Vec3::ZERO, 1.0)),
            &nodes
        ));
        assert_eq!(bounds, partition::EMPTY);
    }
    let nodes = [Node {
        casts: true,
        hidden: false,
    }; 2];
    let mut bounds = partition::EMPTY;
    assert!(!partition::mark_object_in_partition(
        &mut bounds,
        &hull(),
        0.0,
        &[Vec3::X, Vec3::Y, Vec3::Z],
        None,
        &nodes
    ));
    assert!(partition::mark_object_in_partition(
        &mut bounds,
        &hull(),
        0.0,
        &[Vec3::Y, Vec3::X, Vec3::Z],
        Some((Vec3::new(1.0, 0.0, 0.0), 0.5)),
        &nodes
    ));
    assert_eq!(bounds.min, Vec3::new(-0.5, 0.5, -0.5));
    assert_eq!(bounds.max, Vec3::new(0.5, 1.5, 0.5));
}

/// SetCamera 0x004529F1 invalidates above 25 squared metres, including
/// unordered distance; 0x00452A2A keeps equality at cosine 0.95 and unordered turns.
#[test]
fn partition_camera_jump_thresholds_and_unordered_distance() {
    let last = (Vec3::ZERO, Vec3::X);
    assert!(!partition::camera_jumped(last, (Vec3::new(5.0, 0.0, 0.0), Vec3::X)));
    assert!(partition::camera_jumped(
        last,
        (Vec3::new(f32::from_bits(5.0_f32.to_bits() + 1), 0.0, 0.0), Vec3::X)
    ));
    assert!(!partition::camera_jumped(last, (Vec3::ZERO, Vec3::new(0.95, 0.0, 0.0))));
    assert!(partition::camera_jumped(
        last,
        (Vec3::ZERO, Vec3::new(f32::from_bits(0.95_f32.to_bits() - 1), 0.0, 0.0))
    ));
    assert!(partition::camera_jumped(last, (Vec3::new(f32::NAN, 0.0, 0.0), Vec3::X)));
    assert!(!partition::camera_jumped(
        last,
        (Vec3::ZERO, Vec3::new(f32::NAN, 0.0, 0.0))
    ));
}

/// FitProjection 0x00453266-0x004532F5 eases only when the previous frame
/// had casters, including the FIRST empty frame. HasCasters is kept at 0x0045342B.
#[test]
fn partition_projection_eases_then_discards_empty_history() {
    let last = partition::CasterBounds {
        min: Vec3::ZERO,
        max: Vec3::X,
        cast: true,
    };
    let now = partition::CasterBounds {
        min: Vec3::X * 10.0,
        max: Vec3::X * 21.0,
        cast: false,
    };
    assert_eq!(partition::fit_projection(None, now), now);
    let eased = partition::fit_projection(Some(&last), now);
    close_vec(eased.min, Vec3::X * 3.5);
    close_vec(eased.max, Vec3::X * 8.0);
    assert!(!eased.cast);
    assert_eq!(partition::fit_projection(Some(&eased), last), last);
}

/// SetLightDirection 0x00452ABD normalizes; 0x00452AF0 tests the angle,
/// 0x00452B14 replaces z and normalizes again; cross products form the rows.
#[test]
fn partition_light_frame_normalizes_and_limits_direction() {
    for direction in [Vec3::ZERO, Vec3::new(2.0, 3.0, -1.0), -Vec3::Z] {
        let axes = partition::set_light_direction(direction);
        for axis in axes {
            close(axis.length(), 1.0);
        }
        close(axes[0].dot(axes[1]), 0.0);
        close(axes[0].dot(axes[2]), 0.0);
        close(axes[1].dot(axes[2]), 0.0);
        assert!(axes[2].z > 0.0);
    }
    assert_eq!(partition::focus_place(Vec3::X, None), Vec3::X);
    assert_eq!(partition::focus_place(Vec3::X, Some(Vec3::Y)), Vec3::Y);
}

/// SetGraphicsDetailLevel default store 0x00458F1A is 1.2, also for
/// levels outside 0..3; only 0,1,3 have special branches (0x00458ED9-0x00458EF5).
#[test]
fn tree_detail_uses_default_branch_without_clamping() {
    for (level, expected) in [
        (i32::MIN, 1.2),
        (-1, 1.2),
        (0, 0.5),
        (1, 1.0),
        (2, 1.2),
        (3, 1.5),
        (4, 1.2),
        (i32::MAX, 1.2),
    ] {
        assert_eq!(tree::lod_factor(level), expected);
    }
}

/// SetCameraAndLodFactor skips writes for capture/no camera (0x0052E9A3,
/// 0x0052E9AB), BEFORE the rendering-disabled branch at 0x0052E9C3.
#[test]
fn tree_camera_gates_preserve_previous_factor() {
    let mut lod = tree::TreeLodFactor {
        squared: 7.0,
        detail: 1.5,
        capture_movie: true,
        rendering_enabled: false,
    };
    lod.set_camera_and_lod_factor(Some(0.1), GameMode::Dialog);
    assert_eq!(lod.squared, 7.0);
    lod.capture_movie = false;
    lod.set_camera_and_lod_factor(None, GameMode::Explore);
    assert_eq!(lod.squared, 7.0);
    lod.set_camera_and_lod_factor(Some(0.1), GameMode::Explore);
    assert_eq!(lod.squared, 1.0);
    lod.rendering_enabled = true;
    for mode in [GameMode::Explore, GameMode::Combat] {
        lod.set_camera_and_lod_factor(Some(f32::NAN), mode);
        assert_eq!(lod.squared, 2.25);
    }
}

/// FOV division and stores 0x0052E9EF/0x0052E9F5/0x0052EA16/0x0052EA22;
/// cap branch 0x0052EA0E preserves NaN and negative reciprocals.
#[test]
fn tree_fov_cap_zero_infinity_and_unordered_values() {
    let mut lod = tree::TreeLodFactor {
        detail: 2.0,
        ..Default::default()
    };
    for (fov, expected) in [(0.0, 36.0), (0.1, 36.0), (f32::INFINITY, 0.0), (-1.047_196_7, 4.0)] {
        lod.set_camera_and_lod_factor(Some(fov), GameMode::Dialog);
        close(lod.squared, expected);
    }
    lod.set_camera_and_lod_factor(Some(-0.0), GameMode::Dialog);
    assert_eq!(lod.squared, f32::INFINITY);
    lod.set_camera_and_lod_factor(Some(f32::NAN), GameMode::Invalid);
    assert!(lod.squared.is_nan());
}

/// SetLodDistances 0x0052E275/0x0052E28D clamps size to 2..30, then
/// stores near/far before multiplying the distinct table factors at 0x0052E2FC/0x0052E322.
#[test]
fn tree_distance_endpoints_and_draw_distance_factors() {
    for size in [-100.0, 0.0, 2.0, f32::NAN] {
        assert_eq!(tree::lod_distances(size, 0), (15.0, 35.0));
    }
    for size in [30.0, 100.0, f32::INFINITY] {
        assert_eq!(tree::lod_distances(size, 0), (20.0, 120.0));
    }
    assert_eq!(tree::lod_distances(16.0, 0), (17.5, 77.5));
    assert_eq!(tree::lod_distances(16.0, 1), (26.25, 116.25));
    assert_eq!(tree::lod_distances(16.0, 2), (35.0, 155.0));
    let (near, far) = tree::lod_distances(2.0, 3);
    close(near, 0.015);
    close(far, 0.14);
    assert_eq!(tree::lod_distances(2.0, -1), (15.0, 35.0));
    assert_eq!(tree::lod_size(Vec3::new(3.0, 4.0, 0.0), 2.0), 10.0);
}

/// GetKindLod 0x0052CEA2 rounds alpha/255 to float; DrawLeafInstance
/// 0x0052DE94-0x0052DEB0 multiplies and CHOPS, so a byte need not round-trip.
#[test]
fn tree_alpha_reference_chops_the_stored_float() {
    for (alpha, expected) in [
        (0.0, 0.0),
        (1.0, 1.0),
        (127.0, 127.0),
        (128.0, 128.0),
        (254.0, 254.0),
        (255.0, 255.0),
    ] {
        assert_eq!(tree::draw_leaf_instance_alpha_ref(alpha), expected);
    }
    assert_eq!(tree::draw_leaf_instance_alpha_ref(0.5), 0.0);
    assert_eq!(tree::draw_leaf_instance_alpha_ref(127.5), 127.0);
}

/// UpdateShaderConstants 0x0053103C-0x00531077 uses the ORIGINAL XY
/// components, despite the preceding normalization calls; z contributes zero.
#[test]
fn tree_billboard_weight_uses_unscaled_horizontal_components() {
    assert_eq!(tree::billboard_weight(Vec3::Z, Vec3::Z), 0.5);
    assert_eq!(tree::billboard_weight(Vec3::X, Vec3::X), 0.0);
    assert_eq!(tree::billboard_weight(Vec3::X, -Vec3::X), 1.0);
    assert_eq!(tree::billboard_weight(Vec3::X * 2.0, Vec3::X * 3.0), -2.5);
    assert_eq!(
        tree::billboard_weight(Vec3::new(0.0, 1.0, 20.0), Vec3::new(0.0, -1.0, 10.0)),
        1.0
    );
}

/// UpdateAlphaMultiplier 0x0052CC9A compares to double 0.12; JP at
/// 0x0052CCA5 keeps unordered cutoff instead of choosing the floor.
#[test]
fn tree_cut_alpha_preserves_unordered_values_and_has_no_upper_cap() {
    assert_eq!(tree::cut_alpha(-1.0), 0.12);
    assert_eq!(tree::cut_alpha(0.12), 0.12);
    assert_eq!(tree::cut_alpha(2.0), 2.0);
    assert!(tree::cut_alpha(f32::NAN).is_nan());
}

/// Host representation contract: normalized alpha occupies bits 0..15;
/// constructor wind index (0x00531DEE) and forest offset (0x005CBFB7)
/// occupy independent fields. These packed tags are a host encoding, not GOG data.
#[test]
fn tree_host_tags_keep_alpha_and_wind_fields_disjoint() {
    for (value, tag) in [(-1.0, 0), (0.0, 0), (0.5, 32768), (1.0, 65535), (2.0, 65535)] {
        assert_eq!(tree::lod_tag(value), tag);
    }
    for k in 0..15 {
        for offset in 0..18 {
            let tag = tree::wind_tag(k, offset);
            assert_eq!(tag & 0xffff, 0);
            assert_eq!((tag >> 16) & 7, k % 5);
            assert_eq!((tag >> 19) & 7, offset % 6);
        }
    }
    assert_eq!(tree::msvc_rand(1, 0), 0);
    assert_eq!((tree::msvc_rand(1, 1), tree::msvc_rand(1, 2)), (41, 18467));
    assert_eq!(tree::wind_offset(1), 67);
}

/// FrameUpdate mode compares 0x005D7729-0x005D776A; dialog/cutscene
/// set zero even with no orbit, other modes keep the previous value without one.
#[test]
fn camera_split_blend_mode_precedence_and_no_clamping() {
    for mode in [GameMode::Dialog, GameMode::Cutscene] {
        for orbit in [None, Some(0.5), Some(f32::NAN)] {
            assert_eq!(camera::frame_update_split_blend(mode, orbit), Some(0.0));
        }
    }
    for mode in [GameMode::Explore, GameMode::Combat, GameMode::Gui, GameMode::Invalid] {
        assert_eq!(camera::frame_update_split_blend(mode, None), None);
        for (zoom, blend) in [(0.0, 1.0), (1.0, 0.0), (-1.0, 2.0), (2.0, -1.0)] {
            assert_eq!(camera::frame_update_split_blend(mode, Some(zoom)), Some(blend));
        }
    }
}

/// UpdateAspectCorrection 0x0086A500 early exits; 0x0086A6DB uses a
/// DOUBLE 0.05 tolerance. Back-buffer dimensions are guarded by the host too.
#[test]
fn camera_pixel_aspect_gates_and_threshold() {
    assert_eq!(camera::pixel_aspect((1920, 1080), (1280, 1024), false, false), 1.0);
    assert_eq!(camera::pixel_aspect((1920, 1080), (1280, 1024), true, true), 1.0);
    for (display, back) in [
        ((0, 1080), (1280, 720)),
        ((1920, 0), (1280, 720)),
        ((1920, 1080), (0, 720)),
        ((1920, 1080), (1280, 0)),
    ] {
        assert_eq!(camera::pixel_aspect(display, back, true, false), 1.0);
    }
    assert_eq!(camera::pixel_aspect((104, 100), (100, 100), true, false), 1.0);
    assert_eq!(camera::pixel_aspect((105, 100), (100, 100), true, false), 1.0); // float 1.05-1 < double 0.05
    assert_eq!(camera::pixel_aspect((95, 100), (100, 100), true, false), 0.95); // float 1-0.95 > double 0.05
    close(
        camera::pixel_aspect((1920, 1080), (1280, 1024), true, false),
        64.0 / 45.0,
    );
}

/// Plane zero substitution 0x00A2635B-0x00A26395 treats either signed
/// zero as 0.1 and keeps other distances, including negative and NaN.
#[test]
fn camera_plane_substitutes_only_zero() {
    for zero in [0.0, -0.0] {
        assert_eq!(camera::plane(zero), 0.1);
    }
    for value in [-1.0, f32::MIN_POSITIVE, 1.0, f32::INFINITY] {
        assert_eq!(camera::plane(value), value);
    }
    assert!(camera::plane(f32::NAN).is_nan());
}

/// SetEnvModelCutAwayOverride 0x00546650 visits only mesh nodes and
/// overwrites them all, then writes the emitter bit at 0x005466D9-0x005466EB.
#[test]
fn camera_cutaway_override_overwrites_meshes_and_emitter_flag() {
    let mut meshes = [Some(false), None, Some(true), Some(false)];
    let mut emitters = false;
    for over in [true, false, true] {
        camera::set_env_model_cut_away_override(over, &mut meshes, &mut emitters);
        assert_eq!(meshes, [Some(over), None, Some(over), Some(over)]);
        assert_eq!(emitters, over);
    }
    camera::set_env_model_cut_away_override(false, &mut [], &mut emitters);
    assert!(!emitters);
}

/// SetAtmosphere jump table 0x00664CE4 stores directly to the block's
/// scalar offsets; IDs 8,19..21,23 have no scalar store; 10 has no mapped layout field.
#[test]
fn atmosphere_scalar_ids_and_rejected_boundaries() {
    let fields = [
        (3, "AtmoSunIntensity"),
        (4, "AtmoTurbidity"),
        (5, "AtmoEarthReflectance"),
        (6, "AtmoMieMultiplier"),
        (7, "AtmoRayleighMultiplier"),
        (9, "AtmoDistanceMultiplier"),
        (14, "CloudDensity"),
        (15, "CloudSharpness"),
        (16, "CloudDepth"),
        (17, "CloudRangeMultiplier1"),
        (18, "CloudRangeMultiplier2"),
        (22, "AtmoAlpha"),
        (24, "AtmoFogIntensity"),
        (25, "AtmoFogCap"),
        (26, "AtmoFogZenith"),
        (27, "MoonScale"),
        (28, "MoonAlpha"),
        (29, "MoonRotation"),
    ];
    for (id, name) in fields {
        assert_eq!(atmo::float_of(id), Some((name, 0)));
    }
    for channel in 0..3 {
        assert_eq!(atmo::float_of(channel), Some(("AtmoSunColor", channel as usize)));
        assert_eq!(atmo::float_of(channel + 11), Some(("CloudColor", channel as usize)));
    }
    for id in [i32::MIN, -1, 8, 10, 19, 20, 21, 23, 30, i32::MAX] {
        assert_eq!(atmo::float_of(id), None);
    }
}

/// Scalar and RGB writes share offsets: sun +0x28..30 (0x00664E50),
/// clouds +0x68..70 (0x00664E29). The caller expands these RGB IDs to scalar IDs.
#[test]
fn atmosphere_live_values_preserve_channels_order_and_units() {
    let area = [0.1, 0.2, 0.3];
    let sets = [(0, [4.0; 3]), (2, [-2.0; 3]), (0, [255.0; 3]), (11, [8.0; 3])];
    assert_eq!(
        atmo::live_value("atmosuncolor", Some(&area), &sets),
        Some(vec![255.0, 0.2, -2.0])
    );
    assert_eq!(area, [0.1, 0.2, 0.3]);
    assert_eq!(
        atmo::live_value("CloudColor", Some(&area), &sets),
        Some(vec![8.0, 0.2, 0.3])
    );
    assert_eq!(atmo::live_value("MoonScale", Some(&[3.0]), &sets), Some(vec![3.0]));
    assert_eq!(
        atmo::live_value("AtmoSunColor", None, &[(2, [7.0; 3])]),
        Some(vec![0.0, 0.0, 7.0])
    );
    assert_eq!(atmo::live_value("Absent", None, &sets), None);
}

/// Fog RGB has independent offsets +0,+4,+8 at 0x00664E03-0x00664E10;
/// water fog parameters are not aliases. Reset restores the area block (0x00664E80).
#[test]
fn atmosphere_fog_rgb_and_reset_do_not_alias_other_fields() {
    let sets = [(23, [-1.0, 2.0, 255.0]), (24, [10.0; 3]), (23, [4.0, 5.0, 6.0])];
    assert_eq!(atmo::live_value("AtmoFogColor", None, &sets), Some(vec![4.0, 5.0, 6.0]));
    assert_eq!(
        atmo::live_value("AtmoFogIntensity", Some(&[1.0]), &sets),
        Some(vec![10.0])
    );
    assert_eq!(
        atmo::live_value("AtmoWaterFogIntensity", Some(&[1.0]), &sets),
        Some(vec![1.0])
    );
    assert_eq!(
        atmo::live_value("AtmoFogColor", Some(&[0.1, 0.2, 0.3]), &[]),
        Some(vec![0.1, 0.2, 0.3])
    );
}

/// SetMaterialObject 0x004F49EC replaces invalid materials; semantic
/// lookup in Render at 0x004F58FD independently decides whether passes exist.
#[test]
fn material_validity_and_own_semantic_are_independent() {
    assert_eq!(material::set_material_object("custom.mao", true), "custom.mao");
    assert_eq!(material::set_material_object("custom.mao", false), "Default_Miss01.mao");
    assert_eq!(material::set_material_object("", true), "");
    assert!(!material::instance_draws(false));
    assert!(material::instance_draws(true));
}

/// Render 0x004F58C7 gates the opacity check; FCOMP/JP at
/// 0x004F58DF/0x004F58E6 skips only exact zero, including -0, under an applied override.
#[test]
fn material_render_zero_opacity_requires_applied_override() {
    for opacity in [
        None,
        Some(-1.0),
        Some(0.25),
        Some(1.0),
        Some(f32::INFINITY),
        Some(f32::NAN),
    ] {
        assert!(material::render(true, opacity));
        assert!(material::render(false, opacity));
    }
    for zero in [0.0, -0.0] {
        assert!(!material::render(true, Some(zero)));
        assert!(material::render(false, Some(zero)));
    }
}

/// ApplyPassParameters 0x004F339A asks the instance, 0x004F33A1
/// short-circuits the object on success; 0x004F3347 prevents ALL disabled callbacks.
#[test]
fn material_pass_provider_fallback_is_lazy_and_ordered() {
    let calls = RefCell::new(Vec::new());
    let requests = [3, 1, 2, 1];
    let supplied = material::apply_pass_parameters(
        true,
        &requests,
        |r| {
            calls.borrow_mut().push(('i', *r));
            (*r == 1).then_some(10)
        },
        |r| {
            calls.borrow_mut().push(('o', *r));
            (*r == 2).then_some(20)
        },
    );
    assert_eq!(supplied, vec![(&1, 10), (&2, 20), (&1, 10)]);
    assert_eq!(
        *calls.borrow(),
        vec![('i', 3), ('o', 3), ('i', 1), ('i', 2), ('o', 2), ('i', 1)]
    );
    let none: Vec<(&i32, i32)> = material::apply_pass_parameters(
        false,
        &requests,
        |_| panic!("disabled instance"),
        |_| panic!("disabled object"),
    );
    assert!(none.is_empty());
    assert!(
        material::apply_pass_parameters::<i32, i32>(true, &[], |_| panic!("empty"), |_| panic!("empty")).is_empty()
    );
}

/// ParseMaterialCategory 0x004F6660-0x004F6A51 returns a 64-bit mask;
/// ParseMaterialCategories 0x004F6B40 tokenizes comma/SPACE, not arbitrary whitespace.
#[test]
fn material_categories_keep_high_bits_and_exact_delimiters() {
    let names = [
        "transparent",
        "additive",
        "opaque",
        "punchthrough",
        "debug",
        "primitive",
        "emitter",
        "vista",
        "Occluder",
        "terrain",
        "character",
        "shadowreceiver",
        "cloth",
        "speedtree",
        "static1",
        "static2",
        "static3",
        "static0",
        "eye",
        "hair",
        "weapon",
        "sky",
        "tooloverlay",
        "3dgui",
        "face",
        "closeup",
        "2dgui",
        "distortion",
        "prop",
        "emittergroup",
        "MultipassHair",
        "Black",
        "distortion_diffuse",
        "emittersplat",
        "water",
        "transparent_body",
        "StaticBlendFlat",
        "LowLOD",
    ];
    for (bit, name) in names.into_iter().enumerate() {
        assert_eq!(
            material::parse_material_category(&name.to_ascii_uppercase()),
            1_u64 << bit
        );
    }
    assert_eq!(
        material::parse_material_categories(&names.join(", ")),
        (1_u64 << 38) - 1
    );
    assert_eq!(
        material::parse_material_categories(",, water  , WATER,LowLOD,unknown,"),
        (1 << 34) | (1 << 37)
    );
    for value in ["water\tLowLOD", "water\n", "", "waterfall"] {
        assert_eq!(material::parse_material_categories(value), 0);
    }
}

/// CreateMaterialInstance 0x0055A1E5..0x0055A2D5 accumulates object
/// category flags; 0x0055A296 sets character and 0x0055A329 clears NO_PSSM.
#[test]
fn material_mesh_flags_preserve_unrelated_node_bits() {
    let categories = material::parse_material_categories("terrain,water,vista,character,prop");
    let flags = material::create_material_instance(categories, true, u32::MAX);
    assert_eq!(flags.object, 0x400 | 0x40000 | 0x800 | 0x100 | 0x10000);
    assert_eq!(flags.node, !0x20000);
    assert_eq!(
        material::create_material_instance(0, false, 0x20001),
        material::MeshInstanceFlags {
            object: 0,
            node: 0x20001
        }
    );
    let character = material::create_material_instance(material::parse_material_category("character"), false, 1);
    assert_eq!(character.node, 0x4001);
    assert!(material::has_pssm_semantic(["main", "psSm"]));
    assert!(!material::has_pssm_semantic([" PSSM", "PSSM2"]));
    assert!(material::has_float_parameter(["Alpha", "alpha"], "Alpha"));
    assert!(!material::has_float_parameter(["Alpha"], "alpha"));
}

/// ApplyMaterialParams 0x005696E9/0x005696F6 guards nulls; the four
/// tables at 0x005697CB,0x005698B6,0x00569995,0x00569A74 are independent by kind/name.
#[test]
fn material_morph_parameters_replace_and_remove_only_matching_keys() {
    use material::ParameterKind::{Float, Texture, Vector4, Vector4Array};
    let keys = [Texture, Vector4Array, Vector4, Float].map(|kind| (kind, "same".to_owned()));
    let node: material::Parameters<i32> = keys.iter().cloned().enumerate().map(|(i, k)| (k, i as i32)).collect();
    let unrelated = (Float, "other".to_owned());
    let mut instance = BTreeMap::from([(keys[0].clone(), 99), (unrelated.clone(), 8)]);
    material::apply_material_params(Some(&node), Some(&mut instance), false);
    for (key, value) in &node {
        assert_eq!(instance.get(key), Some(value));
    }
    assert_eq!(instance.get(&unrelated), Some(&8));
    material::apply_material_params(Some(&node), Some(&mut instance), true);
    assert_eq!(instance, BTreeMap::from([(unrelated, 8)]));
    let before = instance.clone();
    material::apply_material_params(None, Some(&mut instance), false);
    material::apply_material_params(Some(&node), None, false);
    assert_eq!(instance, before);
}

/// ApplyMorph 0x0055B560 rejects no chunk; 0x0055B585..0x0055B596
/// dispatches only modes 0..2. Vertex skip/availability does not gate parameter writes.
#[test]
fn material_morph_mode_and_vertex_gate_truth_table() {
    use material::ParameterKind::Float;
    let key = (Float, "amount".to_owned());
    let node = BTreeMap::from([(key.clone(), 7)]);
    for mode in [-1, 0, 1, 2, 3] {
        for has_chunk in [false, true] {
            for vertices in [false, true] {
                for skip in [false, true] {
                    let mut instance = BTreeMap::from([(key.clone(), 99)]);
                    let takes =
                        material::apply_morph(has_chunk, Some(&node), vertices, Some(&mut instance), skip, mode);
                    assert_eq!(takes, has_chunk && matches!(mode, 0 | 2) && vertices && !skip);
                    let expected = if has_chunk && matches!(mode, 0 | 1) {
                        Some(&7)
                    } else if has_chunk && mode == 2 {
                        None
                    } else {
                        Some(&99)
                    };
                    assert_eq!(instance.get(&key), expected);
                }
            }
        }
    }
}

/// Load 0x004F738F recognizes .mao without case; 0x004F7485 tries
/// .mao.xml before .mao. It appends rather than replacing other extensions.
#[test]
fn material_resource_attempts_are_ordered_and_preserve_case() {
    for (name, mao) in [("", ".mao"), ("X.MAO", "X.MAO"), ("X.xml", "X.xml.mao")] {
        let calls = RefCell::new(Vec::new());
        assert_eq!(
            material::material_object_resource(name, |file| {
                calls.borrow_mut().push(file.to_owned());
                file == mao
            }),
            Some(mao.to_owned())
        );
        assert_eq!(*calls.borrow(), vec![format!("{mao}.xml"), mao.to_owned()]);
        let calls = RefCell::new(Vec::new());
        assert_eq!(
            material::material_object_resource(name, |file| {
                calls.borrow_mut().push(file.to_owned());
                true
            }),
            Some(format!("{mao}.xml"))
        );
        assert_eq!(calls.borrow().len(), 1);
    }
    assert_eq!(material::material_object_resource("x", |_| false), None);
}

#[derive(Default)]
struct Materials {
    held: BTreeMap<String, u32>,
    loadable: BTreeMap<String, u32>,
    calls: RefCell<Vec<(char, String)>>,
}
impl material::MaterialObjectManager for Materials {
    type Object = u32;
    fn find(&self, name: &str) -> Option<u32> {
        self.calls.borrow_mut().push(('f', name.to_owned()));
        self.held.get(name).copied()
    }
    fn load(&mut self, name: &str) -> Option<u32> {
        self.calls.borrow_mut().push(('l', name.to_owned()));
        self.loadable.get(name).copied()
    }
    fn register(&mut self, name: &str, object: u32) {
        self.calls.borrow_mut().push(('r', name.to_owned()));
        self.held.insert(name.to_owned(), object);
    }
}

/// GetObject 0x004F7930 returns cached objects; 0x004F7967 registers
/// successful loads; 0x004F797C/0x004F7991 stop recursive default fallback without case.
#[test]
fn material_manager_caches_loads_and_terminates_missing_default() {
    let default = material::DEFAULT_MATERIAL_OBJECT;
    let mut manager = Materials::default();
    manager.loadable.insert(default.to_owned(), 42);
    assert_eq!(material::get_object(&mut manager, "missing"), Some(42));
    assert_eq!(
        *manager.calls.borrow(),
        vec![
            ('f', "missing".into()),
            ('l', "missing".into()),
            ('f', default.into()),
            ('l', default.into()),
            ('r', default.into())
        ]
    );
    assert!(!manager.held.contains_key("missing"));
    manager.calls.borrow_mut().clear();
    assert_eq!(material::get_object(&mut manager, default), Some(42));
    assert_eq!(*manager.calls.borrow(), vec![('f', default.into())]);
    let mut absent = Materials::default();
    assert_eq!(material::get_object(&mut absent, &default.to_ascii_uppercase()), None);
    assert_eq!(absent.calls.borrow().len(), 2);
}

/// AddTextureRequest 0x00500E76 recognizes lm.dds in any ASCII case;
/// 0x00500EFF cuts the FIRST dot; 0x00500EA8 selects rendering's substitute.
/// ApplyDeclaredTextures 0x004F6431 renames only exact lowercase "lightmap".
#[test]
fn material_declared_texture_variants_and_substitutes() {
    let mut requests = Vec::new();
    material::add_texture_request(&mut requests, "lightmap", "LM.dds", true, "default_missing");
    material::add_texture_request(&mut requests, "Lightmap", "lm.dds", false, "default_missing");
    material::add_texture_request(&mut requests, "diffuse", "Wall.extra.dds", true, "default_missing");
    material::add_texture_request(&mut requests, "empty", "", true, "default_missing");
    assert_eq!(requests[2].base, "Wall");
    assert_eq!(requests[2].extension, ".extra.dds");
    assert_eq!(
        material::apply_declared_textures(&requests, ""),
        vec![
            ("mml_tLightmap", "default_missing".into()),
            ("Lightmap", "Default_Black".into())
        ]
    );
    assert_eq!(
        material::apply_declared_textures(&requests, "_v"),
        vec![
            ("mml_tLightmap", "LM_v.dds".into()),
            ("Lightmap", "lm_v.dds".into()),
            ("diffuse", "Wall_v.extra.dds".into()),
            ("empty", "_v".into())
        ]
    );
}

/// ApplyModelOpacity 0x00A612D5 floors negatives, 0x00A61346 ends at
/// `>=1` or unordered. Tile opacity's strict 0.001 test is 0x005CC81E/0x005CC829.
/// ApplyCutoffToMesh 0x0046696D/0x0046697D keeps `>=1`, hides `<=0`.
#[test]
fn material_opacity_policies_have_distinct_boundaries() {
    use material::{CutoffToMesh as Cut, ModelOpacity as Opacity};
    for (value, model, tile, cut) in [
        (-1.0, Opacity::Faded(0.0), Opacity::Faded(-1.0), Cut::Hidden),
        (0.0, Opacity::Faded(0.0), Opacity::Faded(0.0), Cut::Hidden),
        (0.5, Opacity::Faded(0.5), Opacity::Faded(0.5), Cut::Faded(0.5)),
        (1.0, Opacity::Ended, Opacity::Ended, Cut::Kept),
        (2.0, Opacity::Ended, Opacity::Faded(2.0), Cut::Kept),
    ] {
        assert_eq!(material::apply_model_opacity(value), model);
        assert_eq!(material::set_model_opacity(value), tile);
        assert_eq!(material::apply_cutoff_to_mesh(value), cut);
    }
    assert_eq!(material::set_model_opacity(0.999), Opacity::Ended);
    assert_eq!(material::set_model_opacity(1.001), Opacity::Faded(1.001));
    assert_eq!(material::apply_model_opacity(f32::NAN), Opacity::Ended);
    assert!(matches!(material::set_model_opacity(f32::NAN),Opacity::Faded(v) if v.is_nan()));
    assert!(matches!(material::apply_cutoff_to_mesh(f32::NAN),Cut::Faded(v) if v.is_nan()));
}

/// GetChannelField 0x00542636/0x0054263B/0x00542640 recognizes only
/// 0x21..0x23; GetRemoteMaterialField 0x00542A5A rejects absent material.
#[test]
fn remote_channel_boundaries_and_mutable_owner() {
    use remote::RemoteMaterialField::{Alpha, FresnelFalloff, Tint};
    for (channel, expected) in [
        (0x20, None),
        (0x21, Some(Tint)),
        (0x22, Some(FresnelFalloff)),
        (0x23, Some(Alpha)),
        (0x24, None),
        (u32::MAX, None),
    ] {
        assert_eq!(remote::get_channel_field(channel), expected);
        assert!(remote::get_remote_material_field::<u32>(None, channel).is_none());
    }
    let mut owner = 7;
    let (value, field) = remote::get_remote_material_field(Some(&mut owner), 0x23).unwrap();
    assert_eq!(field, Alpha);
    *value = 9;
    assert_eq!(owner, 9);
}

/// ApplyRemoteMaterial 0x0054637F/0x0054645C requires a non-null remote
/// and a decal-taking material; RemoveRemoteMaterial 0x005464E6 requires identity match.
#[test]
fn remote_apply_and_remove_preserve_nonmatching_material() {
    let mut laid = Some(10);
    assert!(!remote::apply_remote_material(&mut laid, None, true));
    assert!(!remote::apply_remote_material(&mut laid, Some(20), false));
    assert_eq!(laid, Some(10));
    assert!(remote::apply_remote_material(&mut laid, Some(20), true));
    assert!(!remote::remove_remote_material(&mut laid, None));
    assert!(!remote::remove_remote_material(&mut laid, Some(&10)));
    assert_eq!(laid, Some(20));
    assert!(remote::remove_remote_material(&mut laid, Some(&20)));
    assert_eq!(laid, None);
    assert!(!remote::remove_remote_material(&mut laid, Some(&20)));
}

/// OnAttached 0x00568C95/0x00568C9C requires parent+child; OnObjectAttached
/// 0x005499C9/0x005499D2 requires object-attach kind AND the same child, no priority test.
#[test]
fn remote_attachment_requires_matching_dependency_kind_and_child() {
    let deps = [
        remote::Dependent {
            object_attach: false,
            child: 1,
        },
        remote::Dependent {
            object_attach: true,
            child: 2,
        },
    ];
    assert_eq!(remote::on_attached(Some(1), Some(2)), Some((1, 2)));
    assert_eq!(remote::on_attached::<u32, u32>(None, Some(2)), None);
    assert_eq!(remote::on_attached::<u32, u32>(Some(1), None), None);
    assert_eq!(remote::on_object_attached(Some(&1), Some(8), &deps), None);
    assert_eq!(remote::on_object_attached(Some(&2), Some(8), &deps), Some(8));
    assert_eq!(remote::on_object_attached(None, Some(8), &deps), None);
    assert_eq!(remote::on_object_attached::<_, u32>(Some(&2), None, &deps), None);
    assert_eq!(remote::on_object_attached(Some(&2), Some(8), &[]), None);
}

fn trail() -> weapon_trail::WeaponTrail {
    weapon_trail::WeaponTrail::new(0.125, 2.0)
}
fn update_trail(trail: &mut weapon_trail::WeaponTrail, x: f32, dt: f32) {
    let a = Vec3::new(x, 0.0, 0.0);
    trail.update(a, a + Vec3::Z * 2.0, Quat::IDENTITY, dt);
}

/// Instantiate 0x005B1C2B truncates duration*120; float 0.35 is below
/// the exact decimal, producing 41 entries. Empty history is a host-safe no-op.
#[test]
fn weapon_trail_duration_count_and_empty_history() {
    for (duration, count) in [(0.0, 0), (0.125, 15), (0.35, 41), (1.0, 120)] {
        let mut trail = weapon_trail::WeaponTrail::new(duration, 2.0);
        assert_eq!(trail.entries().len(), count);
        assert_eq!(trail.length(), 2.0);
        assert!(!trail.drawn_now());
        trail.clear();
        trail.switch(true, false);
        update_trail(&mut trail, 4.0, 1.0);
        assert!(trail.entries().is_empty());
    }
}

/// UpdateTrail reset 0x005B1088-0x005B10EF fills all entries regardless
/// of dt; setting the same enabled state does not schedule another reset.
#[test]
fn weapon_trail_switch_reset_and_repeated_enable() {
    let mut trail = trail();
    trail.switch(true, false);
    update_trail(&mut trail, 1.0, 100.0);
    let initial = [Vec3::X, Vec3::X + Vec3::Z * 2.0];
    assert_eq!(trail.entries(), &[initial; 15]);
    assert!(trail.drawn_now());
    trail.switch(true, true); // Same state: no reset and no change to curve kind.
    update_trail(&mut trail, 2.0, 0.0);
    assert_eq!(trail.entries()[0][0], Vec3::X * 2.0);
    assert_eq!(trail.entries()[1], initial);
    trail.switch(false, false);
    assert!(trail.drawn_now());
    trail.switch(true, false);
    update_trail(&mut trail, 3.0, 0.0);
    assert!(trail.entries().iter().all(|entry| entry[0] == Vec3::X * 3.0));
}

/// 0x005B10FC truncates dt*120 independently each update, negative
/// steps become zero (0x005B110B); even with zero steps the head is replaced.
#[test]
fn weapon_trail_subsample_frames_have_no_accumulator() {
    let mut trail = trail();
    trail.switch(true, false);
    update_trail(&mut trail, 1.0, 0.0);
    for (x, dt) in [(2.0, 0.004), (3.0, 0.004), (4.0, 0.004), (5.0, -1.0), (6.0, 0.0)] {
        update_trail(&mut trail, x, dt);
        assert_eq!(trail.entries()[0][0], Vec3::X * x);
        assert_eq!(trail.entries()[1][0], Vec3::X);
    }
}

/// 0x005B12EA-0x005B12F5 moves retained history, 0x005B12FD-0x005B132F
/// starts fraction at 1/steps; loop descends from steps-1 to 1.
#[test]
fn weapon_trail_straight_history_shift_interpolates_tail_first() {
    let mut trail = trail();
    trail.switch(true, false);
    update_trail(&mut trail, 1.0, 0.0);
    update_trail(&mut trail, 9.0, 0.0625); // 7.5 -> 7 samples.
    let expected = [
        9.0,
        55.0 / 7.0,
        47.0 / 7.0,
        39.0 / 7.0,
        31.0 / 7.0,
        23.0 / 7.0,
        15.0 / 7.0,
        1.0,
    ];
    for (entry, x) in trail.entries().iter().zip(expected) {
        close_vec(entry[0], Vec3::X * x);
        close_vec(entry[1], Vec3::X * x + Vec3::Z * 2.0);
    }
    update_trail(&mut trail, 17.0, 1.0); // Clamped to all 15 entries, no retained copy.
    assert_eq!(trail.entries().len(), 15);
    close(trail.entries()[14][0].x, 9.0 + 8.0 / 15.0);
}

/// Fade loop 0x005B11C4-0x005B12AB uses the entry BEFORE it as just
/// updated, not a snapshot; completion comparison is 0x005B12B5.
#[test]
fn weapon_trail_fade_is_sequential_and_repeated_disable_keeps_progress() {
    let mut trail = trail();
    trail.switch(true, false);
    update_trail(&mut trail, 0.0, 0.0);
    trail.switch(false, false);
    update_trail(&mut trail, 8.0, 0.5);
    for (index, x) in [8.0, 4.0, 2.0, 1.0].into_iter().enumerate() {
        close(trail.entries()[index][0].x, x);
    }
    trail.switch(false, true); // A repeated switch must not reset fade to zero.
    update_trail(&mut trail, 8.0, 0.5);
    assert!(!trail.drawn_now());
    assert!(trail.entries().iter().all(|entry| entry[0] == Vec3::X * 8.0));
}

/// Curved branch at 0x005B1466 uses quaternion interpolation for the
/// segment axis and node length; parallel edges have zero bow displacement.
#[test]
fn weapon_trail_curved_parallel_edges_keep_segment_length() {
    let mut trail = trail();
    trail.switch(true, true);
    update_trail(&mut trail, 1.0, 0.0);
    update_trail(&mut trail, 5.0, 0.0625);
    for entry in trail.entries() {
        close((entry[1] - entry[0]).length(), 2.0);
        close(entry[0].y, 0.0);
        close(entry[0].z, 0.0);
    }
}

/// ApplyBrightnessContrastGamma 0x0053AB7C divides by 255, 0x0053ABE8
/// multiplies by 65535, and FISTP at 0x0053AC0A chops instead of rounding.
#[test]
fn gamma_identity_ramp_preserves_endpoints_and_byte_steps() {
    let ramp = gamma::apply_brightness_contrast_gamma(1.0);
    assert_eq!(ramp.len(), 256);
    assert_eq!((ramp[0], ramp[255]), (0, 65535));
    // Pivot subtraction/addition loses low bits below 0.5; these checkpoints
    // are from the single-precision instruction sequence, not i*257 everywhere.
    assert_eq!(
        [ramp[1], ramp[2], ramp[64], ramp[128], ramp[254]],
        [256, 513, 16448, 32896, 65278]
    );
    assert!(ramp.windows(2).all(|pair| pair[0] <= pair[1]));
}

/// 0x0053AB62 uses reciprocal gamma, so gamma>1 brightens; gamma<1
/// darkens. Stored power (0x0053AB93) and pivot round trip precede integer chop.
#[test]
fn gamma_nonlinear_ramps_are_monotone_with_fixed_endpoints() {
    let dark = gamma::apply_brightness_contrast_gamma(0.5);
    let identity = gamma::apply_brightness_contrast_gamma(1.0);
    let bright = gamma::apply_brightness_contrast_gamma(2.0);
    assert_eq!(
        [dark[64], dark[128], bright[64], bright[128]],
        [4128, 16512, 32831, 46431]
    );
    for ramp in [&dark, &bright] {
        assert_eq!((ramp[0], ramp[255]), (0, 65535));
        assert!(ramp.windows(2).all(|pair| pair[0] <= pair[1]));
    }
    for i in 0..256 {
        assert!(dark[i] <= identity[i] && identity[i] <= bright[i]);
    }
}

/// BuildVignetteMesh literals 0x00529898-0x005299B5 describe eight
/// clip-space vertices; index initialization at 0x005299D3-0x00529A52.
#[test]
fn vignette_exact_vertices_mirror_texture_on_outer_quarters() {
    let mesh = vignette::build_vignette_mesh();
    let positions = [
        (-1.0, 1.0),
        (-0.5, 1.0),
        (-1.0, -1.0),
        (-0.5, -1.0),
        (0.5, 1.0),
        (1.0, 1.0),
        (0.5, -1.0),
        (1.0, -1.0),
    ];
    let uvs = [
        [0.0, 0.0],
        [1.0, 0.0],
        [0.0, 1.0],
        [1.0, 1.0],
        [1.0, 0.0],
        [0.0, 0.0],
        [1.0, 1.0],
        [0.0, 1.0],
    ];
    for (i, vertex) in mesh.vertices.iter().enumerate() {
        assert_eq!(vertex.position, [positions[i].0, positions[i].1, 0.0, 1.0]);
        assert_eq!(vertex.uv, uvs[i]);
    }
    assert_eq!(mesh.indices, [0, 1, 2, 2, 1, 3, 4, 5, 6, 6, 5, 7]);
    for triangle in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] = [triangle[0], triangle[1], triangle[2]].map(|i| mesh.vertices[usize::from(i)].position);
        assert!((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) < 0.0);
    }
}

/// Vertex declaration offset +0x10 (0x00529835 onward), buffers sized
/// 0xC0 (0x005299C3) and 0x18 (0x00529A58): LE float4+float2 and LE u16 indices.
#[test]
fn vignette_serialization_matches_d3d_buffer_layout() {
    let mesh = vignette::build_vignette_mesh();
    let vertices = mesh.vertex_bytes();
    let indices = mesh.index_bytes();
    assert_eq!((vertices.len(), indices.len()), (192, 24));
    for (i, bytes) in vertices.as_chunks::<24>().0.iter().enumerate() {
        let decoded: Vec<f32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|v| f32::from_le_bytes(*v))
            .collect();
        assert_eq!(&decoded[..4], &mesh.vertices[i].position);
        assert_eq!(&decoded[4..], &mesh.vertices[i].uv);
    }
    assert_eq!(
        indices
            .as_chunks::<2>()
            .0
            .iter()
            .map(|v| u16::from_le_bytes(*v))
            .collect::<Vec<_>>(),
        mesh.indices
    );
}

/// CreateModelNode tries the unmodified name (0x00527669), appends
/// .mmh only on failure (0x0052766B/0x005276FC), returns the SECOND failure.
#[test]
fn model_creation_fallback_is_lazy_and_keeps_second_result() {
    let mut calls = Vec::new();
    let answer: Result<u32, String> = model::create_model_node("body", |name| {
        calls.push(name.to_owned());
        Ok(7)
    });
    assert_eq!(answer, Ok(7));
    assert_eq!(calls, ["body"]);
    calls.clear();
    let answer: Result<u32, String> = model::create_model_node("body.mmh", |name| {
        calls.push(name.to_owned());
        Err(name.to_owned())
    });
    assert_eq!(answer, Err("body.mmh.mmh".into()));
    assert_eq!(calls, ["body.mmh", "body.mmh.mmh"]);
    let answer: Result<&str, ()> =
        model::create_model_node("", |name| if name == ".mmh" { Ok("found") } else { Err(()) });
    assert_eq!(answer, Ok("found"));
}

/// CreateCrustObjectDirect lowercases at 0x00579F38 and finds the
/// FIRST .mmh at 0x00579F4D, not just an extension at the end.
#[test]
fn model_crust_name_strips_first_mmh_after_ascii_lowering() {
    for (name, expected) in [
        ("Body.MMH.extra.mmh", "body"),
        ("Body.mmhx", "body"),
        ("Body.mesh", "body.mesh"),
        (".mmh", ""),
        ("ÄBC.MMH", "Äbc"),
    ] {
        let actual: Result<String, ()> = model::create_crust_object_direct(name, |key| Ok(key.to_owned()));
        assert_eq!(actual, Ok(expected.to_owned()));
    }
    assert_eq!(model::create_crust_object_direct("body", |_| Err::<(), _>(9)), Err(9));
}

/// AnimBase file loop 0x00A67C33 uses g_modelLodOrder (0x00B03B98);
/// 0x00A67C84 checks bare name only after all suffixes, else falls back to _0.
#[test]
fn model_lod_resource_search_order_and_fallbacks() {
    let lists = model::LodUndrawn::default();
    let rows = [[0, 1, 2, 3], [1, 0, 2, 3], [2, 1, 0, 3], [3, 2, 1, 0]];
    for (level, row) in rows.into_iter().enumerate() {
        for available in 0..16 {
            let calls = RefCell::new(Vec::new());
            let file = model::model_file_for_level(&lists, "body_0", level, |file| {
                calls.borrow_mut().push(file.to_owned());
                (0..4).any(|k| file == format!("body_{k}.mmh") && available & (1 << k) != 0)
            });
            let first = row.iter().position(|k| available & (1 << k) != 0);
            assert_eq!(file, Some(format!("body_{}", first.map_or(0, |i| row[i]))));
            let mut expected: Vec<String> = row[..first.map_or(4, |i| i + 1)]
                .iter()
                .map(|k| format!("body_{k}.mmh"))
                .collect();
            if first.is_none() {
                expected.push("body.mmh".into());
            }
            assert_eq!(*calls.borrow(), expected);
        }
        assert_eq!(
            model::model_file_for_level(&lists, "body", level, |f| f == "body.mmh"),
            Some("body".into())
        );
    }
    assert_eq!(
        model::model_file_for_level(&lists, "", 0, |_| panic!("empty name")),
        None
    );
    assert_eq!(
        model::model_file_for_level(&lists, "body", 4, |_| panic!("invalid level")),
        None
    );
}

/// AddLodModelName 0x00A60B30 plus BuildAppearanceModel head slots
/// 1/5 at 0x006C11CF/0x006C11F9: only eyes/lashes absent at levels 2/3.
#[test]
fn model_hidden_head_parts_and_case_sensitive_names() {
    let mut lists = model::LodUndrawn::default();
    let names = ["head_0", "eyes_0", "hair_0", "beard_0", "other_0", "lashes_0"];
    for (slot, name) in names.into_iter().enumerate() {
        lists.head_part(slot, name);
    }
    lists.add_lod_model_name("eyes_0", 2); // Duplicate insertion is harmless.
    for (slot, name) in names.into_iter().enumerate() {
        for level in 0..4 {
            assert_eq!(
                model::model_file_for_level(&lists, name, level, |_| true).is_none(),
                matches!(slot, 1 | 5) && level >= 2
            );
        }
    }
    assert!(model::model_file_for_level(&lists, "Eyes_0", 2, |_| true).is_some());
}

/// LodLevelFromBand 0x00A5D5F0-0x00A5D608 skips unavailable bits
/// (level 1 forced by 0x00A5CB10), falling back to band itself when exhausted.
#[test]
fn model_band_selection_exhaustive_masks_and_no_band() {
    let rows = [[0, 1, 2, 3], [1, 0, 2, 3], [2, 1, 0, 3], [3, 2, 1, 0]];
    for mask in 0_u8..=255 {
        for (band, row) in rows.into_iter().enumerate() {
            let expected = row
                .into_iter()
                .find(|level| (mask | 2) & (1 << level) == 0)
                .unwrap_or(band);
            assert_eq!(model::lod_level_from_band(Some(band as i32), mask), Some(expected));
        }
        let expected = rows[0].into_iter().find(|level| (mask | 2) & (1 << level) == 0);
        assert_eq!(model::lod_level_from_band(None, mask), expected);
        assert_eq!(model::lod_level_from_band(Some(-1), mask), expected);
        assert_eq!(model::lod_of_band_unavailable(None, mask), expected.unwrap_or(0));
    }
    for level in 0..4 {
        assert_eq!(model::forced_unavailable_levels(level), 0xf ^ (1 << level));
        for band in 0..4 {
            let expected = if level == 1 { band as usize } else { level as usize };
            assert_eq!(
                model::lod_of_band_unavailable(Some(band), model::forced_unavailable_levels(level)),
                expected
            );
            assert_eq!(model::lod_of_band_unavailable(Some(band), 0xe), 0);
        }
    }
    assert_eq!(model::forced_unavailable_levels(-1), 0xf);
}

/// TextureManager Load 0x00845E0E lowercases ASCII; find('.') at
/// 0x00845E26 cuts the cache key at the FIRST dot, even in directory-like names.
#[test]
fn texture_cache_keys_preserve_ascii_only_and_first_dot() {
    for (name, key) in [
        ("Rock.DDS", "rock"),
        ("rock.tga", "rock"),
        ("A.B.C", "a"),
        ("dir.x/TEX.dds", "dir"),
        (".dds", ""),
        ("ÄBC.PNG", "Äbc"),
        ("", ""),
    ] {
        assert_eq!(texture::texture_cache_name(name), key);
    }
}

/// Extension loop 0x0084611B-0x008461A8 tries .dds,.tga,.png,.jpg
/// until found; an explicit dot branches to exact-resource lookup 0x00846316.
#[test]
fn texture_extension_search_observes_exact_attempt_order() {
    for (found, suffix) in [".dds", ".tga", ".png", ".jpg"].into_iter().enumerate() {
        let calls = RefCell::new(Vec::new());
        let result = texture::texture_manager_load("ROCK", |file| {
            calls.borrow_mut().push(file.to_owned());
            file == format!("rock{suffix}")
        });
        assert_eq!(result, texture::TextureLoad::File(format!("rock{suffix}")));
        assert_eq!(
            *calls.borrow(),
            ["rock.dds", "rock.tga", "rock.png", "rock.jpg"][..=found]
        );
    }
    let calls = RefCell::new(Vec::new());
    assert_eq!(
        texture::texture_manager_load("Rock.bad.dds", |file| {
            calls.borrow_mut().push(file.to_owned());
            false
        }),
        texture::TextureLoad::Missing
    );
    assert_eq!(*calls.borrow(), ["rock.bad.dds"]);
    assert_eq!(
        texture::texture_manager_load("", |_| panic!("blank should not probe")),
        texture::TextureLoad::Blank
    );
}

/// 0x008461B7 stops fallback for the missing texture's OWN cache key;
/// 0x008461D4 recursively loads it otherwise, respecting extension order.
#[test]
fn texture_missing_fallback_terminates_and_keeps_requested_identity() {
    let calls = RefCell::new(Vec::new());
    let file = texture::texture_manager_load_file("Gone.DDS", |file| {
        calls.borrow_mut().push(file.to_owned());
        file == "default_missing.png"
    });
    assert_eq!(file, Some("default_missing.png".into()));
    assert_eq!(
        *calls.borrow(),
        [
            "gone.dds",
            "default_missing.dds",
            "default_missing.tga",
            "default_missing.png"
        ]
    );
    assert_eq!(texture::texture_cache_name("Gone.DDS"), "gone");
    for name in ["default_missing", "DEFAULT_MISSING.tga", "Default_Missing.other.dds"] {
        assert_eq!(
            texture::texture_manager_load(name, |_| false),
            texture::TextureLoad::None
        );
        assert_eq!(texture::texture_manager_load_file(name, |_| false), None);
    }
    assert_eq!(texture::texture_manager_load_file("", |_| panic!("blank")), None);
    assert_eq!(texture::texture_manager_load_file("gone", |_| false), None);
}

/// BuildTreeForests rotates node position by room (0x005CBF50), adds
/// room origin (0x005CBF65), then multiplies NODE*ROOM (0x005CBF6E).
/// No quaternion normalization occurs on this path.
#[test]
fn tree_forest_transform_preserves_order_and_nonunit_input() {
    let s = std::f32::consts::FRAC_1_SQRT_2;
    let room = Quat::from_xyzw(s, 0.0, 0.0, s);
    let node = Quat::from_xyzw(0.0, 0.0, s, s);
    let (at, turn) = tree::build_tree_forests(Vec3::new(10.0, 20.0, 30.0), room, Vec3::Y, node);
    close_vec(at, Vec3::new(10.0, 20.0, 31.0));
    for component in turn.to_array() {
        close(component, 0.5);
    }
    let nonunit = Quat::from_xyzw(0.0, 0.0, 1.0, 1.0);
    let (at, turn) = tree::build_tree_forests(Vec3::ZERO, nonunit, Vec3::X, Quat::IDENTITY);
    close_vec(at, Vec3::new(-1.0, 2.0, 0.0));
    assert_eq!(turn, nonunit);
}

/// Host options adapter: the startup reader 0x0040E4F0 clamps detail
/// to 0..3; EnableShadows is tested independently before graphics initialization.
#[test]
fn shadow_startup_options_clamp_and_gate_enabled_state() {
    for (raw, level) in [(-100.0, 0), (0.9, 0), (1.9, 1), (2.9, 2), (3.0, 3), (100.0, 3)] {
        for enabled in [0.0, 1.0] {
            let options = Options(raw, enabled);
            assert_eq!(shadows::graphics_detail_of(&options), level);
            let maps = shadows::ShadowMaps::at_start(&options);
            assert_eq!(maps.detail(), level);
            assert_eq!(maps.enabled(), enabled != 0.0 && level != 0);
            assert_eq!(maps.reaches(), (10.0, 30.0));
        }
    }
}
