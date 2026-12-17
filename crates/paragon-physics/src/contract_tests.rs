//! Behavioral contracts audited against the GOG executable; see ../GOG_AUDIT.md.
//! Addresses below were checked with objdump, not copied solely from daodecomp.
//! PhysX particle damping/solving and node matrix composition are outside this
//! crate. Tests exercise their exposed inputs and ownership gates instead.

use crate::{cloth, cloth_wind as wind, object_node as node, physics_actor as actor, physics_scene as scene};
use paragon_math::math::Vec3;

fn near(actual: Vec3, expected: Vec3) {
    assert!((actual - expected).length() < 2e-5, "{actual:?} != {expected:?}");
}

fn steady_wind() -> wind::ClothWindBlock {
    wind::ClothWindBlock {
        response: 10.0,
        strength: 2.0,
        world_strength: 3.0,
        world_direction: [0.0, 4.0, 0.0],
        gust_duration: [1.0; 2],
        gust_interval: [1.0; 2],
        ..Default::default()
    }
}

// ObjectNodeCloth::Update: writes parameters 12/13/14 at
// 0x00563CBA/0x00563CD6/0x00563CF2; no addition of the file acceleration.
#[test]
fn cloth_acceleration_is_replaced_even_by_a_calm() {
    let file = Vec3::new(5.0, -4.0, 3.0);
    assert_eq!(cloth::external_acceleration(file, None), file);
    for acceleration in [Vec3::ZERO, Vec3::new(-2.0, 1.0, 7.0)] {
        assert_eq!(cloth::external_acceleration(file, Some(acceleration)), acceleration);
    }
}

// AttachToShapes 0x008304F0: type dispatch at 0x00830581 onward, attachToShape at 0x008306A3/0x008306FC, the vertex
// path 0x00830713 onward, and the walk's end at a named shape the object lacks (0x008306FA).
#[test]
fn cloth_attachments_are_walked_in_order_and_end_at_a_missing_shape() {
    let entry = |kind, vertex: Option<u32>, shape: &str| cloth::Attachment {
        kind,
        vertex,
        shape: shape.into(),
    };
    let found = |name: &str| (name == "pole").then_some(0);
    let inside = |shape: Option<usize>, v: usize| shape.is_none_or(|s| s == 0) && v == 6;
    assert!(cloth::held(&[], 8, &found, &inside).is_empty());
    for kind in [cloth::ATTACH_TO_OBJECT, cloth::ATTACH_TO_SHAPE] {
        let list = [
            entry(kind, None, "pole"),
            entry(3, Some(5), "pole"),
            entry(3, Some(1), "pole"),
        ];
        assert_eq!(cloth::held(&list, 8, &found, &inside), [6, 5, 1]);
    }
    // A shape the object lacks ends the walk: the pin after it is never read.
    let list = [
        entry(3, Some(2), "pole"),
        entry(2, None, "missing"),
        entry(3, Some(0), "pole"),
    ];
    assert_eq!(cloth::held(&list, 8, &found, &inside), [2]);
    // Host projection, not PhysX's: each vertex once, an index past the count dropped, an unknown type skipped.
    let list = [
        entry(3, Some(2), "pole"),
        entry(99, Some(1), "pole"),
        entry(3, None, "pole"),
        entry(3, Some(2), "pole"),
        entry(3, Some(0), "pole"),
        entry(3, Some(u32::MAX), "pole"),
    ];
    assert_eq!(cloth::held(&list, 3, &found, &inside), [2, 0]);
}

// ObjectNodeCloth::Update 0x00563AC3, 0x00563B6A–0x00563B93;
// sleep/static at 0x00563ADF/0x00563AEA, wake/clear at 0x00563BAE/0x00563BB9.
#[test]
fn cloth_step_gate_requires_every_condition_and_can_resume() {
    for bits in 0..16 {
        assert_eq!(
            wind::cloth_runs(bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0),
            bits == 7
        );
    }
    let frames = [true, false, false, true].map(|shown| wind::cloth_runs(true, shown, true, false));
    assert_eq!(frames, [true, false, false, true]);
}

// GetBoundingSphere 0x008307BC–0x00830896: box midpoint and half-diagonal.
#[test]
fn cloth_bounds_are_translation_invariant_and_include_all_box_corners() {
    let low = Vec3::new(-2.0, -4.0, -4.0);
    let high = Vec3::new(2.0, 4.0, 4.0);
    assert_eq!(wind::bounding_sphere_centre(low, high), Vec3::ZERO);
    assert_eq!(wind::bounding_sphere_radius(low, high), 6.0);
    let offset = Vec3::new(23.0, -19.0, 7.0);
    assert_eq!(wind::bounding_sphere_centre(low + offset, high + offset), offset);
    assert_eq!(wind::bounding_sphere_radius(low + offset, high + offset), 6.0);
    assert_eq!(wind::bounding_sphere_radius(offset, offset), 0.0);
}

// Distance sum/store/compare 0x00563A1A–0x00563A73; unordered is near.
#[test]
fn cloth_distance_gate_includes_boundary_and_uses_all_axes() {
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        assert!(wind::is_near(axis * 100.0));
        assert!(!wind::is_near(axis * f32::from_bits(100.0f32.to_bits() + 1)));
    }
    assert!(!wind::is_near(Vec3::new(100.0, 0.0175, 0.0175)));
    assert!(wind::is_near(Vec3::new(f32::NAN, 0.0, 0.0)));
    assert!(!wind::is_near(Vec3::new(f32::INFINITY, 0.0, 0.0)));
}

// LoadWind 0x005C8830: empty-name branch; failure at 0x005C88B5.
#[test]
fn world_wind_loading_is_lazy_and_preserves_names_and_failure() {
    assert_eq!(wind::world_wind::<u8>("", |_| panic!("empty name must not load")), None);
    assert_eq!(
        wind::world_wind("Wind.WND", |name| {
            assert_eq!(name, "Wind.WND");
            Some(42)
        }),
        Some(42)
    );
    assert_eq!(wind::world_wind::<u8>("missing", |_| None), None);
}

// Constructor/Reset 0x005867C0/0x005864E0; Update strictly-negative
// timer tests 0x00586895–0x005868BC. A zero-time first call samples nothing.
#[test]
fn wind_starts_at_rest_and_zero_time_does_not_sample() {
    let mut train = wind::GustTrain::new(steady_wind());
    let mut random = wind::ClothRandom::default();
    assert_eq!(train.block(), &steady_wind());
    assert_eq!(train.get_wind_vector(), Vec3::ZERO);
    train.update(0.0, &mut random);
    assert_eq!(train.get_wind_vector(), Vec3::ZERO);
    train.update(0.05, &mut random);
    near(train.get_wind_vector(), Vec3::Y * 1.5);
}

// Advance 0x00586270: dt capped to .05, response chasing target;
// GetWindVector 0x005865B0 multiplies smoothed axes by smoothed strength.
#[test]
fn wind_response_damps_strength_and_direction_independently() {
    let mut train = wind::GustTrain::new(steady_wind());
    let mut random = wind::ClothRandom::default();
    for expected in [1.5, 3.375, 4.59375] {
        train.update(0.05, &mut random);
        near(train.get_wind_vector(), Vec3::Y * expected);
    }
}

// 0x00586274–0x00586289 clamps each channel, not the gust countdown
// (0x00586860 onward). Compare while still within a long first gust.
#[test]
fn wind_channel_time_is_capped_without_substepping() {
    let mut block = steady_wind();
    block.gust_duration = [20.0; 2];
    let mut short = wind::GustTrain::new(block);
    let mut long = short.clone();
    short.update(0.05, &mut wind::ClothRandom::default());
    long.update(10.0, &mut wind::ClothRandom::default());
    assert_eq!(long.get_wind_vector(), short.get_wind_vector());
}

// Rate limiting requires a growing step and positive previous dt:
// 0x005862DA, 0x005862E9, 0x005862F9; rate clamps 0x00586322/0x00586337.
#[test]
fn wind_response_limit_does_not_cap_the_first_step_but_caps_a_growing_step() {
    let mut block = steady_wind();
    block.response_limit = 1.0;
    let mut train = wind::GustTrain::new(block);
    let mut random = wind::ClothRandom::default();
    train.update(0.01, &mut random);
    near(train.get_wind_vector(), Vec3::Y * 0.06);
    train.update(0.05, &mut random);
    // Strength .6 -> .65, direction .1 -> .15; both growing steps limited.
    near(train.get_wind_vector(), Vec3::Y * 0.0975);
}

// Gust/calm transitions 0x005868B4–0x00586945; timers must be BELOW
// zero, exactly zero stays; excess elapsed is not consumed in a loop.
#[test]
fn wind_gust_and_calm_timers_have_strict_boundaries() {
    let mut block = steady_wind();
    block.response = 20.0;
    block.gust_strength = [2.0; 2];
    block.gust_duration = [0.125; 2];
    block.gust_interval = [0.125; 2];
    let mut train = wind::GustTrain::new(block);
    let mut random = wind::ClothRandom::default();
    for (dt, strength) in [(0.05, 8.0), (0.125, 8.0), (0.05, 6.0), (0.125, 6.0), (0.05, 8.0)] {
        train.update(dt, &mut random);
        near(train.get_wind_vector(), Vec3::Y * strength);
    }
}

// SampleWorldWind normalizes 0x00586727, fallback Vector3::Normalized
// 0x00451A30; strength scaling 0x00586755–0x0058675B.
#[test]
fn zero_world_direction_falls_back_to_x_and_zero_response_stays_at_rest() {
    let mut block = steady_wind();
    block.world_direction = [0.0; 3];
    let mut train = wind::GustTrain::new(block);
    train.update(0.05, &mut wind::ClothRandom::default());
    near(train.get_wind_vector(), Vec3::X * 1.5);
    block.response = 0.0;
    let mut still = wind::GustTrain::new(block);
    still.update(1.0, &mut wind::ClothRandom::default());
    assert_eq!(still.get_wind_vector(), Vec3::ZERO);
}

// UpdateWorldTransform type test 0x0055EA05–0x0055EA19 and kinematic
// pose write 0x0055EB99–0x0055EC33. Composition/child recursion at
// 0x0055EA6E–0x0055EB66 / 0x0055EC54–0x0055EC6B belong to the host.
#[test]
fn node_transform_ownership_and_dirty_flag_are_independent_per_node() {
    use node::{ActorType::*, NodeWorld::*};
    for (actor, expected, writes) in [
        (None, Composed, false),
        (Some(Static), Composed, false),
        (Some(Kinematic), Composed, true),
        (Some(Dynamic), FromActor, false),
    ] {
        let mut changed = true;
        assert_eq!(
            node::update_world_transform(actor, &mut changed),
            node::NodeUpdate {
                world: expected,
                set_actor_pose: writes
            }
        );
        assert_eq!(changed, actor != Some(Dynamic));
    }
    let mut parent_changed = true;
    let mut child_changed = false;
    assert_eq!(
        node::update_world_transform(Some(Dynamic), &mut parent_changed).world,
        FromActor
    );
    assert_eq!(
        node::update_world_transform(Some(Dynamic), &mut child_changed).world,
        Unchanged
    );
    assert_eq!(
        node::update_world_transform(Some(Dynamic), &mut parent_changed).world,
        Unchanged
    );
    child_changed = true;
    assert_eq!(
        node::update_world_transform(Some(Dynamic), &mut child_changed).world,
        FromActor
    );
}

// Export dispatch/table 0x0055DBE0–0x0055DCA3; object owner byte
// set at 0x0055DC51, node-local fields retain zero.
#[test]
fn node_export_tags_bind_exactly_eight_fields_to_their_owners() {
    use node::{ExportValue::*, NodeField, ObjectField};
    let expected = [
        (0, Node(NodeField::Rotation)),
        (1, Node(NodeField::Translation)),
        (2, Object(ObjectField::MinBBox)),
        (3, Object(ObjectField::MaxBBox)),
        (4, Object(ObjectField::Rotation)),
        (5, Object(ObjectField::Translation)),
        (26, Object(ObjectField::Scale)),
        (27, Node(NodeField::Scale)),
    ];
    for tag in 0..=255 {
        let want = expected
            .iter()
            .find(|(number, _)| *number == tag)
            .map(|(_, value)| *value);
        assert_eq!(node::get_export_value(tag), want, "tag {tag}");
        if let Some(value) = want {
            assert_eq!(value.owner_value(), matches!(tag, 2..=5 | 26));
        }
    }
    assert_eq!(node::get_export_value(u32::MAX), None);
}

// SetTintColor 0x0055A9CF–0x0055AA08: only RGB >= 1 replaced;
// SetUserParameters gates 0x00541441/0x0054146A/0x00541470.
#[test]
fn node_material_inputs_preserve_unclamped_values_and_exact_names() {
    let mut tint = [1.0, f32::INFINITY, -2.0, 7.0];
    node::set_tint_color(&mut tint);
    assert_eq!(tint, [0.98, 0.98, -2.0, 7.0]);
    let mut tint = [f32::NAN, 0.999, -0.0, f32::NAN];
    node::set_tint_color(&mut tint);
    assert!(tint[0].is_nan() && tint[3].is_nan());
    assert_eq!(tint[1], 0.999);
    assert_eq!(tint[2].to_bits(), (-0.0f32).to_bits());
    let parameters = [(String::from("Tint"), 17), (String::from("tint"), 23)];
    assert_eq!(node::set_user_parameters("Tint", true, &parameters), Some(&17));
    for (name, material) in [("", true), ("TINT", true), ("Tint", false)] {
        assert_eq!(node::set_user_parameters(name, material, &parameters), None);
    }
}

// FindActorByLooseName 0x00839955/0x0083995D: nonempty equal UTF-16
// lengths; mismatch exception 0x008399BA–0x00839A77 only before a dot.
#[test]
fn actor_loose_names_only_ignore_a_digit_immediately_before_a_dot() {
    for (a, b, matches) in [
        ("", "", false),
        ("leaf", "leaf", true),
        ("Leaf", "leaf", false),
        ("leaf1.0", "leaf9.0", true),
        ("leaf1.0", "leaf1.1", false),
        ("leaf11.0", "leaf21.0", false),
        ("leaf11.0", "leaf12.0", true),
        ("a1.b2.c", "a9.b8.c", true),
        ("a1.x", "a2.y", false),
        ("a1", "a2", false),
        ("a1.x", "a_.x", false),
        ("葉1.0", "葉2.0", true),
        ("😀1.0", "😀2.0", true),
        ("a１.x", "a２.x", false),
        ("é", "e\u{301}", false),
    ] {
        assert_eq!(actor::loose_name_match(a, b), matches, "{a:?} / {b:?}");
        assert_eq!(actor::loose_name_match(b, a), matches);
    }
}

// MakeTriggerBoxShapeDesc 0x0081CAE8–0x0081CB07 adds margin once
// to EACH HALF extent. No absolute value, minimum size, or scale.
#[test]
fn trigger_box_margins_add_to_half_extents_without_clamping() {
    let half = Vec3::new(1.0, 2.0, 3.0);
    assert_eq!(
        actor::trigger_twin_half_extents(half, 0.25),
        Vec3::new(1.25, 2.25, 3.25)
    );
    assert_eq!(actor::trigger_twin_half_extents(half, 0.0), half);
    assert_eq!(actor::trigger_twin_half_extents(half, -2.0), Vec3::new(-1.0, 0.0, 1.0));
}

// SetGroupsMask 0x0081E676–0x0081E69A writes replacement bits0 and
// zeroes bits1..3 for every shape (including existing trigger twins).
#[test]
fn actor_group_mask_overrides_replace_rather_than_combine() {
    for own in [0, 1, 0x8000_0000, u32::MAX] {
        assert_eq!(actor::shape_groups_mask(own, None), own);
        for replacement in [0, 2, 0x8000_0001, u32::MAX] {
            assert_eq!(actor::shape_groups_mask(own, Some(replacement)), replacement);
        }
    }
}

// Box inside sampler 0x0081CF15–0x0081CFC7: third draw x, second y,
// first z. Deliberately axis-aligned points despite the box rotation.
#[test]
fn actor_box_interior_draw_order_and_orientation_contract() {
    let shape = actor::WorldShape::Box {
        centre: Vec3::new(10.0, 20.0, 30.0),
        half: Vec3::new(2.0, 3.0, 4.0),
        axes: [Vec3::Y, -Vec3::X, Vec3::Z],
    };
    let mut draws = [0, 32767, 32767].into_iter();
    let point = actor::get_random_point_in_shape(
        &shape,
        || draws.next().expect("three draws"),
        || panic!("box has no direction draw"),
    );
    near(point, Vec3::new(12.0, 23.0, 26.0));
    assert_eq!(draws.next(), None);
}

// Surface box face modulo six 0x0081D3B1–0x0081D3D0; normals use
// orientation columns, while positions remain axis aligned (0x0081D3E0 onward).
#[test]
fn actor_box_surface_covers_six_faces_with_rotated_normals() {
    let shape = actor::WorldShape::Box {
        centre: Vec3::ZERO,
        half: Vec3::new(2.0, 3.0, 4.0),
        axes: [Vec3::Y * 2.0, -Vec3::X * 2.0, Vec3::Z * 2.0],
    };
    let points = [
        Vec3::new(-2.0, -3.0, -4.0),
        Vec3::new(2.0, -3.0, -4.0),
        Vec3::new(-2.0, -3.0, -4.0),
        Vec3::new(-2.0, 3.0, -4.0),
        Vec3::new(-2.0, -3.0, -4.0),
        Vec3::new(-2.0, -3.0, 4.0),
    ];
    let normals = [-Vec3::Y, Vec3::Y, Vec3::X, -Vec3::X, -Vec3::Z, Vec3::Z];
    for face in 0..18 {
        let mut draws = [face, 0, 0].into_iter();
        let (point, normal) =
            actor::get_random_point_and_normal_in_shape(&shape, || draws.next().unwrap(), || panic!("box direction"));
        assert_eq!((point, normal), (points[face as usize % 6], normals[face as usize % 6]));
        assert_eq!(draws.next(), None);
    }
}

// Sphere interior 0x0081D114–0x0081D164 uses one radius draw;
// sphere surface 0x0081D9BF–0x0081DA62 uses only a geodesic direction.
#[test]
fn actor_sphere_interior_and_surface_have_distinct_radius_contracts() {
    let centre = Vec3::new(3.0, 4.0, 5.0);
    for radius in [-2.0, 0.0, 2.0] {
        let shape = actor::WorldShape::Sphere { centre, radius };
        assert_eq!(actor::get_random_point_in_shape(&shape, || 0, || Vec3::Z), centre);
        let (point, normal) =
            actor::get_random_point_and_normal_in_shape(&shape, || panic!("surface radius draw"), || Vec3::Z);
        assert_eq!(point, centre + Vec3::Z * radius);
        assert_eq!(
            normal,
            if radius < 0.0 {
                -Vec3::Z
            } else if radius == 0.0 {
                Vec3::X
            } else {
                Vec3::Z
            }
        );
    }
}

// Capsule interpolation 0x0081D020–0x0081D0C7; surface closest-point
// clamping 0x0081D81D–0x0081D87B and radial push 0x0081D8F4 onward.
#[test]
fn actor_capsule_surface_projects_interior_samples_and_clamps_segment_ends() {
    let shape = actor::WorldShape::Capsule {
        p0: Vec3::ZERO,
        p1: Vec3::Z * 10.0,
        radius: 2.0,
    };
    for (u, expected_z) in [(0, 10.0), (32767, 0.0)] {
        let mut draws = [u, 8192].into_iter();
        let (point, normal) = actor::get_random_point_and_normal_in_shape(&shape, || draws.next().unwrap(), || Vec3::Y);
        near(point, Vec3::new(0.0, 2.0, expected_z));
        near(normal, Vec3::Y);
    }
    for (u, direction, expected_z) in [(0, Vec3::Z, 12.0), (32767, -Vec3::Z, -2.0)] {
        let mut draws = [u, 16384].into_iter();
        let (point, normal) =
            actor::get_random_point_and_normal_in_shape(&shape, || draws.next().unwrap(), || direction);
        near(point, Vec3::Z * expected_z);
        near(normal, direction);
    }
    let point = actor::get_random_point_in_shape(&shape, || 0, || Vec3::Y);
    assert_eq!(point, Vec3::Z * 10.0);
}

// Degenerate capsule shortcut 0x0081D7BB; fallback normalization
// 0x00451A30; unsupported shape 0x0081DA65 (normal +Z, no random draws).
#[test]
fn actor_degenerate_and_unsupported_shapes_have_defined_fallbacks() {
    let capsule = actor::WorldShape::Capsule {
        p0: Vec3::Y,
        p1: Vec3::Y,
        radius: 0.0,
    };
    assert_eq!(
        actor::get_random_point_and_normal_in_shape(&capsule, || 0, || Vec3::Z),
        (Vec3::Y, Vec3::X)
    );
    assert_eq!(
        actor::get_random_point_in_shape(&actor::WorldShape::Other, || panic!("draw"), || panic!("direction")),
        Vec3::ZERO
    );
    assert_eq!(
        actor::get_random_point_and_normal_in_shape(
            &actor::WorldShape::Other,
            || panic!("draw"),
            || panic!("direction")
        ),
        (Vec3::ZERO, Vec3::Z)
    );
}

// GetRandomVertex 0x00A3C9E0–0x00A3CA0C: LCG, 15-bit extraction,
// remainder by vertex count. Sampler calls at 0x0081D767/0x0081DA05.
#[test]
fn actor_geodesic_sampling_uses_one_independent_direction_draw_per_surface() {
    let table = paragon_math::geodesic::get_geodesic_sphere();
    assert_eq!(table.vertices().len(), 162);
    let mut seed = 0;
    let sphere = actor::WorldShape::Sphere {
        centre: Vec3::ZERO,
        radius: 3.0,
    };
    let (point, normal) = actor::get_random_point_and_normal_in_shape(
        &sphere,
        || panic!("radius draw"),
        || table.random_vertex(&mut seed),
    );
    assert_eq!(seed, 0x0026_9ec3);
    near(point, table.vertices()[38] * 3.0);
    near(normal, table.vertices()[38]);
    let capsule = actor::WorldShape::Capsule {
        p0: Vec3::ZERO,
        p1: Vec3::Z,
        radius: 1.0,
    };
    actor::get_random_point_in_shape(&capsule, || 1234, || table.random_vertex(&mut seed));
    assert_eq!(seed, 0x1e27_8e7a);
}

// setTiming 0x0082DE1D–0x0082DE50 configures 1/30, maxIter 1, fixed.
// The DLL accumulator/drop policy is inferred, not disassembled from the EXE.
#[test]
fn scene_accumulator_carries_fractions_but_drops_excess_whole_steps() {
    assert_eq!(scene::MAX_TIMESTEP.to_bits(), 0x3d08_8889);
    assert_eq!(scene::MAX_ITERATIONS, 1);
    let mut clock = scene::SceneClock::default();
    for expected in [0, 0, 0, 1, 0, 0, 0, 1] {
        assert_eq!(clock.simulate(scene::MAX_TIMESTEP * 0.25, false), expected);
    }
    assert_eq!(clock.simulate(scene::MAX_TIMESTEP * 8.0, false), 1);
    assert_eq!(clock.simulate(0.0, false), 0);
    assert_eq!(clock.simulate(scene::MAX_TIMESTEP * 0.5, false), 0);
    assert_eq!(clock.simulate(scene::MAX_TIMESTEP * 0.5, false), 1);
}

// Simulate pause overrides dt 0x0082D044–0x0082D053; cap branch
// 0x0082D055–0x0082D062. Fractional accumulation remains DLL inference.
#[test]
fn scene_pause_preserves_fraction_and_elapsed_cap_is_one_second() {
    let mut clock = scene::SceneClock::default();
    assert_eq!(clock.simulate(scene::MAX_TIMESTEP * 0.5, false), 0);
    for elapsed in [10.0, f32::INFINITY, f32::NAN] {
        assert_eq!(clock.simulate(elapsed, true), 0);
    }
    assert_eq!(clock.simulate(scene::MAX_TIMESTEP * 0.5, false), 1);
    for elapsed in [1.0, 20.0, f32::INFINITY] {
        let mut capped = scene::SceneClock::default();
        let mut second = scene::SceneClock::default();
        assert_eq!(capped.simulate(elapsed, false), 1);
        second.simulate(1.0, false);
        assert_eq!(capped, second);
    }
}

// REGRESSION: 0x0082D057 compares 1 against dt; TEST AH,5/JNP at
// 0x0082D05D/0x0082D060 preserves unordered dt. f32::min changed NaN
// to 1, inventing a full elapsed second. Only input propagation is GOG-verified;
// the Rust accumulator's subsequent behavior does not assert DLL NaN handling.
#[test]
fn scene_nan_elapsed_is_not_converted_to_one_second() {
    let mut clock = scene::SceneClock::default();
    assert_eq!(clock.simulate(f32::NAN, false), 0);
}

// RaycastAllSegment 0x0082E485: f32 endpoint subtraction; x87 sum
// stored at 0x0082E4A9; strict epsilon compare 0x0082E4B7–0x0082E4C4.
#[test]
fn scene_raycast_epsilon_is_squared_and_summed_across_axes() {
    assert_eq!(scene::SEGMENT_MIN_SQUARED.to_bits(), 1e-6f32.to_bits());
    for end in [[0.0; 3], [0.0005, 0.0, 0.0], [0.0007, 0.0007, 0.0]] {
        assert!(!scene::raycast_all_segment_casts([0.0; 3], end));
    }
    for end in [[0.002, 0.0, 0.0], [0.0007; 3], [0.0, 0.0, -0.002]] {
        assert!(scene::raycast_all_segment_casts([0.0; 3], end));
        assert!(scene::raycast_all_segment_casts(end, [0.0; 3]));
    }
}

// 0x0082E4C0 JP explicitly sends unordered to the cast; infinities
// also pass (including NaN caused by infinity minus infinity).
#[test]
fn scene_raycast_preserves_unordered_and_endpoint_precision_behavior() {
    let below = f32::from_bits(0.001f32.to_bits() - 1);
    assert!(!scene::raycast_all_segment_casts([0.0; 3], [below, 0.0, 0.0]));
    assert!(scene::raycast_all_segment_casts([0.0; 3], [0.001, 0.0, 0.0]));
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(scene::raycast_all_segment_casts([0.0; 3], [value, 0.0, 0.0]));
    }
    assert!(scene::raycast_all_segment_casts([f32::INFINITY; 3], [f32::INFINITY; 3]));
    let rounded = 16_777_216.0f32;
    assert!(!scene::raycast_all_segment_casts([rounded; 3], [rounded + 1.0; 3]));
}

// RandomFloatInRange 0x00586770; axis draws 0x0058694D–0x005869FF
// are z,y,x, then normalized/scaled at 0x00586A02–0x00586A4A.
// With initial seed 1, draws are 41,18467,6334,26500,19169.
#[test]
fn wind_gust_direction_uses_axis_ratios_and_reverse_random_draw_order() {
    let mut block = steady_wind();
    block.response = 20.0;
    block.gust_strength = [2.0; 2];
    block.gust_axis_ratio = [1.0, 2.0, 3.0];
    block.gust_direction_change = 0.5;
    let mut train = wind::GustTrain::new(block);
    // The stream starts at 0 (`ClothWindRandomSeed` 0x00C32238, a static never seeded).
    train.update(0.05, &mut wind::ClothRandom::default());
    near(
        train.get_wind_vector(),
        Vec3::new(-1.494_465_8, 7.308_137_4, 2.890_967_8),
    );
}

// ObjectNodeCloth::Update returns before wind update while disabled or
// hidden (0x00563AC3–0x00563B93); this models the caller's use of the gate.
// It verifies the exposed contract, not an absent particle integrator.
#[test]
fn cloth_host_gate_freezes_wind_and_acceleration_until_resumed() {
    let file = Vec3::new(0.0, 0.0, -3.0);
    let mut train = wind::GustTrain::new(steady_wind());
    let mut random = wind::ClothRandom::default();
    let mut acceleration = cloth::external_acceleration(file, None);
    for (shown, expected) in [
        (false, file),
        (true, Vec3::Y * 1.5),
        (false, Vec3::Y * 1.5),
        (true, Vec3::Y * 3.375),
    ] {
        if wind::cloth_runs(true, shown, true, false) {
            train.update(0.05, &mut random);
            acceleration = cloth::external_acceleration(file, Some(train.get_wind_vector()));
        }
        near(acceleration, expected);
    }
}
