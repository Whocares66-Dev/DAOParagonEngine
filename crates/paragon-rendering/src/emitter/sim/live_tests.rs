//! Tests for emitter blueprint node selection, live parameters, attachments, and the shared LCG stream.

use super::super::blueprint::{Attachment, Emitter, ShapeKind};
use super::super::tag;
use super::super::test_frames::{is_mesh_emitter, is_ribbon, state_before};
use super::{FOLLOWED_ACTOR_ATTACHMENT, Lcg, Live, WorldShape, attachment_shapes};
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

fn places(shapes: Option<Vec<WorldShape>>) -> Option<Vec<f32>> {
    shapes.map(|s| s.iter().map(|w| w.a.x).collect())
}

/// CreateStandardEmitter 0x005609E0: a blueprint with a mesh particle model (+0x2C0, 0x00560A0E) is a mesh emitter
/// (0x00560080), its link bit (+0x130 bit 0x20) not looked at: linked and meshed is no ribbon.
#[test]
fn create_standard_emitter_0x005609e0_a_mesh_model_wins_over_the_link() {
    let mut emitter = Emitter {
        link_particles_together: true,
        mesh_particle_model: "fx_rock".into(),
        ..Default::default()
    };
    assert!(!is_ribbon(&emitter));
    emitter.link_particles_together = false;
    assert!(!is_ribbon(&emitter));
}

/// CreateStandardEmitter 0x005609E0: with no mesh model, the link bit (0x00560A29) makes a linked sprite node
/// (0x005600E0), and its absence a plain sprite node (0x00560140).
#[test]
fn create_standard_emitter_0x005609e0_without_a_mesh_the_link_makes_a_ribbon() {
    let mut emitter = Emitter {
        link_particles_together: true,
        ..Default::default()
    };
    assert!(is_ribbon(&emitter));
    emitter.link_particles_together = false;
    assert!(!is_ribbon(&emitter));
}

/// CreatePhysicsEmitter 0x00560E10: the physics maker builds a physics sprite node whatever the mesh particle model
/// (its only branch on the node kind is `TEST byte ptr [ESI + 0x130], 0x20` at 0x00560E3E, choosing 0x005601A0 or
/// 0x00560200, both physics sprite nodes): a physics emitter with a model is no mesh emitter,
/// while a standard one with the same model is.
#[test]
fn create_physics_emitter_0x00560e10_a_mesh_model_makes_no_mesh_emitter() {
    let mut emitter = Emitter {
        mesh_particle_model: "fx_rock".into(),
        is_physics_emitter: true,
        ..Default::default()
    };
    assert!(!is_mesh_emitter(&emitter));
    emitter.is_physics_emitter = false;
    assert!(is_mesh_emitter(&emitter));
    emitter.mesh_particle_model.clear();
    assert!(!is_mesh_emitter(&emitter));
}

/// CreatePhysicsEmitter 0x00560E10: the link bit (+0x130 bit 0x20, 0x00560E3E) alone picks the linked physics node
/// (0x005601A0) over the plain one (0x00560200): linked and physics is a ribbon even with a mesh model.
#[test]
fn create_physics_emitter_0x00560e10_the_link_alone_makes_a_ribbon() {
    let mut emitter = Emitter {
        link_particles_together: true,
        mesh_particle_model: "fx_rock".into(),
        is_physics_emitter: true,
        ..Default::default()
    };
    assert!(is_ribbon(&emitter));
    emitter.mesh_particle_model.clear();
    assert!(is_ribbon(&emitter));
    emitter.link_particles_together = false;
    assert!(!is_ribbon(&emitter));
    emitter.mesh_particle_model = "fx_rock".into();
    assert!(!is_ribbon(&emitter));
}

/// CreatePhysicsEmitter 0x00560E10: a standard emitter keeps the numbers the physics maker drops, so the drop is
/// the physics flag's alone (the standard maker copies +0x194, +0x1AC and +0x1C8/+0x1CC at 0x00560ACD-0x00560B41).
#[test]
fn create_physics_emitter_0x00560e10_a_standard_emitter_keeps_acceleration() {
    let emitter = Emitter {
        acceleration: 5.0,
        rotational_acceleration: 5.0,
        movement_spread_x: 30.0,
        gravity_multiplier: 2.0,
        is_physics_emitter: false,
        ..Default::default()
    };
    let live = Live::of(&emitter);
    assert_ne!(live.acceleration, 0.0);
    assert_ne!(live.spin_acceleration, 0.0);
    assert_ne!(live.movement_spread, [0.0; 2]);
    assert_eq!(live.gravity, 2.0);
}

/// 0x00548B66-0x00548C0E: every type-4 emitter of a non-crust effect is born on the followed actor's shapes.
#[test]
fn bind_emitters_to_followed_actor_shapes_binds_every_type_4_emitter() {
    let owner = [world_sphere(1.0)];
    let followed = [world_sphere(2.0), world_sphere(3.0)];
    let emitter = attached(FOLLOWED_ACTOR_ATTACHMENT);
    for _ in 0..2 {
        assert_eq!(
            places(attachment_shapes(&emitter, &owner, || None, &followed)),
            Some(vec![2.0, 3.0])
        );
    }
}

/// 0x00548BD6: an emitter whose attachment is not type 4 is not bound to the followed actor: it keeps the owner's
/// own.
#[test]
fn bind_emitters_to_followed_actor_shapes_leaves_other_types_their_owners_shapes() {
    let owner = [world_sphere(1.0)];
    let followed = [world_sphere(2.0)];
    assert_eq!(
        places(attachment_shapes(&attached(1), &owner, || None, &followed)),
        Some(vec![1.0])
    );
}

/// 0x0054DE56 then 0x0054DF0C: a crust effect's type-4 emitters take their bone's shapes (the followed route binds
/// none for an effect with a crust map, 0x00548A95); with neither, an emitter's binding is left as it was.
#[test]
fn bind_emitters_to_followed_actor_shapes_yields_to_the_crust_route() {
    let emitter = attached(FOLLOWED_ACTOR_ATTACHMENT);
    assert_eq!(
        places(attachment_shapes(&emitter, &[], || Some(vec![world_sphere(5.0)]), &[])),
        Some(vec![5.0])
    );
    assert_eq!(
        places(attachment_shapes(&emitter, &[world_sphere(1.0)], || None, &[])),
        None
    );
}

#[test]
fn a_signed_draw_advances_the_shared_state_once() {
    let mut random = Lcg(0);
    random.signed_unit();
    assert_eq!(random.0, 0x269EC3);
    random.signed_unit();
    assert_eq!(random.0, 0x269EC3_u32.wrapping_mul(0x343FD).wrapping_add(0x269EC3));
    // The state wraps.
    let mut random = Lcg(u32::MAX);
    random.signed_unit();
    assert_eq!(random.0, u32::MAX.wrapping_mul(0x343FD).wrapping_add(0x269EC3));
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
        paragon_math::math::angle::degrees_to_radians(90.0),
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

/// A physics emitter has no blueprint acceleration or movement spread (0x00560E10).
#[test]
fn a_physics_emitter_ignores_acceleration() {
    let emitter = Emitter {
        acceleration: 5.0,
        rotational_acceleration: 5.0,
        movement_spread_x: 30.0,
        gravity_multiplier: 2.0,
        is_physics_emitter: true,
        ..Default::default()
    };
    let live = Live::of(&emitter);
    assert_eq!(live.acceleration, 0.0);
    assert_eq!(live.spin_acceleration, 0.0);
    assert_eq!(live.movement_spread, [0.0; 2]);
    assert_eq!(live.gravity, 2.0);
}
