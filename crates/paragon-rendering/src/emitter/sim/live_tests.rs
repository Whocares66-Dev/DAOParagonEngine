//! Tests for emitter blueprint node selection, live parameters, attachments, and the shared LCG stream.

use super::super::blueprint::{Attachment, Emitter, NodeKind, ShapeKind};
use super::super::tag;
use super::super::test_frames::state_before;
use super::{EmitterSim, Lcg, Live, WorldShape};
use paragon_math::math::Vec3;

/// A sphere at `x` of volume 1.
fn world_sphere(x: f32) -> WorldShape {
    WorldShape {
        kind: ShapeKind::Sphere,
        a: Vec3::new(x, 0.0, 0.0),
        b: Vec3::new(x, 0.0, 0.0),
        radius: 1.0,
        half: Vec3::ZERO,
        axes: [Vec3::X, Vec3::Y, Vec3::Z],
        volume: 1.0,
    }
}

fn attached(kind: u32) -> Emitter {
    Emitter {
        attachment: Some(Attachment {
            kind,
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// CreateStandardEmitter (0x005609E0) checks the mesh before the link. CreatePhysicsEmitter
/// (0x00560E10) checks only the link.
#[test]
fn node_kind_by_physics_model_and_link() {
    use NodeKind::{Mesh, Ribbon, Sprite};
    for (is_physics_emitter, model, link_particles_together, expected) in [
        (false, "", false, Sprite),
        (false, "", true, Ribbon),
        (false, "fx_rock", false, Mesh),
        (false, "fx_rock", true, Mesh),
        (true, "", false, Sprite),
        (true, "", true, Ribbon),
        (true, "fx_rock", false, Sprite),
        (true, "fx_rock", true, Ribbon),
    ] {
        let emitter = Emitter {
            is_physics_emitter,
            mesh_particle_model: model.into(),
            link_particles_together,
            ..Default::default()
        };
        assert_eq!(
            emitter.node_kind(),
            expected,
            "{is_physics_emitter} {model} {link_particles_together}"
        );
    }
}

/// CreatePhysicsEmitter (0x00560E10) drops acceleration and movement spread.
/// CreateStandardEmitter (0x005609E0) uses the values from ReadEmitterBlueprint (0x00592C60).
#[test]
fn physics_and_standard_motion_parameters() {
    for (is_physics_emitter, acceleration, spread) in [
        (false, 5.0, f32::from_bits(0x3f06_0a8b)), // 30 degrees
        (true, 0.0, 0.0),
    ] {
        let live = Live::of(&Emitter {
            acceleration: 5.0,
            rotational_acceleration: 5.0,
            movement_spread_x: 30.0,
            gravity_multiplier: 2.0,
            is_physics_emitter,
            ..Default::default()
        });
        assert_eq!(
            (live.acceleration, live.spin_acceleration),
            (acceleration, acceleration)
        );
        assert_eq!(live.movement_spread, [spread, 0.0]);
        assert_eq!(live.gravity, 2.0);
    }
}

/// 0x0054DD80 binds the owner's shapes except for type 4, which uses the crust bone
/// (0x0054B760) or the followed actor (0x00548A70). None preserves the previous binding.
#[test]
fn attachment_selects_the_shape_source() {
    let owner = [world_sphere(1.0)];
    let followed = [world_sphere(2.0), world_sphere(3.0)];
    for (kind, crust, actor, expected) in [
        (4, None, &followed[..], vec![2.0, 3.0]),
        (1, None, &followed[..1], vec![1.0]),
        (4, Some(vec![world_sphere(5.0)]), &[], vec![5.0]),
        (4, Some(vec![world_sphere(5.0)]), &followed[..], vec![5.0]),
        (4, Some(vec![]), &followed[..], vec![]),
        (4, None, &[], vec![7.0]),
    ] {
        let emitter = attached(kind);
        let mut sim = EmitterSim::bare(&emitter);
        sim.bind_shapes([world_sphere(7.0)]);
        sim.bind_attachment_shapes(&emitter, &owner, crust, actor);
        assert_eq!(sim.shapes.iter().map(|s| s.a.x).collect::<Vec<_>>(), expected);
    }
}

#[test]
fn moving_an_attachment_preserves_birth_carry() {
    let emitter = attached(4);
    let mut sim = EmitterSim::bare(&emitter);
    sim.bind_shapes([world_sphere(1.0), world_sphere(2.0)]);
    sim.shares[0] = 0.5;
    for offset in 0..16 {
        let bone = (0..2).map(|i| world_sphere((i + offset) as f32));
        sim.bind_attachment_shapes(&emitter, &[], Some(bone), &[]);
        assert_eq!(sim.shapes[1].a.x, (offset + 1) as f32);
        assert_eq!(sim.shares, [0.5, 0.0]);
    }
}

/// RandomSignedUnitFloat (0x0053DF30), fixed MSVC rand states.
#[test]
fn a_signed_draw_advances_the_shared_state_once() {
    let mut random = Lcg(0);
    random.signed_unit();
    assert_eq!(random.0, 0x269EC3);
    random.signed_unit();
    assert_eq!(random.0, 0x1e27_8e7a);
    // The state wraps.
    let mut random = Lcg(u32::MAX);
    random.signed_unit();
    assert_eq!(random.0, 0x0023_5ac6);
}

/// GetExportValue 0x0053DAD0 hands the animation the live float itself: a keyed spread is written as it is keyed,
/// into the float the loader's radians are in (0x0053EF84 to 0x0053EFAE), where the blueprint's own degrees were
/// made radians once at the load (0x00593178).
#[test]
fn a_keyed_spread_is_written_as_it_is_keyed() {
    let blueprint = Emitter {
        spawn_spread_x: 90.0,
        ..Emitter::default()
    };
    let mut live = Live::of(&blueprint);
    assert_eq!(
        live.spawn_spread[0],
        f32::from_bits(0x3fc9_0fd1),
        "the file's degrees, once"
    );
    assert_eq!(live.value(tag::SPAWN_SPREAD_X)[0], live.spawn_spread[0]);
    for (parameter, key) in [
        (tag::SPAWN_SPREAD_X, 0.5),
        (tag::SPAWN_SPREAD_Y, 0.25),
        (tag::MOVEMENT_SPREAD_X, 1.5),
        (tag::MOVEMENT_SPREAD_Y, -0.75),
    ] {
        live.set(parameter, [key, 0.0, 0.0, 0.0]);
        assert_eq!(live.value(parameter)[0], key);
    }
    assert_eq!((live.spawn_spread, live.movement_spread), ([0.5, 0.25], [1.5, -0.75]));
}

#[test]
fn a_signed_draw_spans_minus_1_to_1() {
    assert_eq!(Lcg(state_before(0)).signed_unit(), -1.0);
    assert_eq!(Lcg(state_before(0x8000_0000)).signed_unit(), -1.0);
    assert_eq!(Lcg(state_before(0x7FFF_0000)).signed_unit(), 1.0);
    assert_eq!(Lcg(state_before(u32::MAX)).signed_unit(), 1.0);
}
