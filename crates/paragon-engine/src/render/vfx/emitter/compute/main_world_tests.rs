use super::super::tests::empty_mesh;
use super::*;

#[test]
fn gpu_fill_matches_cpu_sprite_attributes_without_rebuilding_a_mesh_that_fits() {
    use paragon_core::rendering::emitter::{blueprint::AgeKey, orientation::Eye, sim::Lcg};

    let emitter = Emitter {
        birth_rate: 4.0,
        life: 2.0,
        update_only_when_visible: true,
        age_map_colour_multiplier: [1.0; 4],
        age_map_scale_x_multiplier: 1.0,
        age_map_scale_y_multiplier: 1.0,
        age_map: vec![AgeKey {
            scale_x: 0.5,
            scale_y: 1.5,
            colour: [0.25, 0.5, 0.75, 1.0],
            ..default()
        }],
        ..default()
    };
    let view = Quat::from_rotation_x(0.6) * Quat::from_rotation_z(0.3);
    let mut frame = Frame {
        step: 0.25,
        real_seconds: 0.25,
        physics_seconds: 0.0,
        node: default(),
        carrier: default(),
        orientation: Quat::IDENTITY.core(),
        target: None,
        emit: false,
        seen: true,
        opacity: 0.75,
        teleported: false,
        presimulate: 0.0,
        eye: Eye {
            at: Vec3::ZERO.core(),
            forward: (view * Vec3::NEG_Z).core(),
            up: (view * Vec3::Y).core(),
            right: (view * Vec3::X).core(),
        },
        scale: 2.0,
    };
    let mut sim = EmitterSim::bare(0, &emitter);
    let mut meshes = Assets::default();
    sim.mesh = meshes.add(empty_mesh());
    let mesh = sim.mesh.id();
    mesh_room(&mut meshes, mesh, 1).unwrap();
    let original = meshes.get(mesh).unwrap().create_packed_vertex_buffer_data();
    let mut gpu = GpuVfx::default();
    gpu.ready.0.store(true, Ordering::Release);
    let mut random = Lcg::default();
    assert!(gpu.begin_frame(&meshes));
    assert!(
        gpu.draw(&sim, &emitter, &frame, 100.0, false, (&mut meshes, &mut default()))
            .is_none()
    );
    assert!(gpu.updates.is_empty());

    frame.emit = true;
    sim.update(&emitter, &frame, None, &mut random);
    sim.fade_by_distance(frame.real_seconds, frame.eye.at, 100.0);
    let bounds = gpu
        .draw(&sim, &emitter, &frame, 100.0, false, (&mut meshes, &mut default()))
        .unwrap();
    let update = &gpu.updates[&mesh];
    let input_storage = update.inputs.as_ptr();
    assert_eq!(update.frame.counts, UVec4::new(1, 1, 0, 0));
    let input = &update.inputs[0];
    let cpu = sim.fill(&emitter, &frame, &mut default()).unwrap();
    let quad = &cpu[0];
    assert_eq!(
        input.color,
        srgb_to_linear_rgba(Vec4::from_array(quad.corners[0].colour))
    );
    assert_eq!(input.position_frame.w, quad.corners[0].texcoord[2]);
    let centre = input.position_frame.truncate();
    let across = input.across.truncate() * input.across.w;
    let along = input.along.truncate() * input.along.w;
    for (corner, expected) in [
        centre - across - along,
        centre + across - along,
        centre + across + along,
        centre - across + along,
    ]
    .into_iter()
    .zip(quad.corners)
    {
        assert!(corner.abs_diff_eq(expected.at.glam(), 1e-6));
        assert!(
            (corner - Vec3::from(bounds.center))
                .abs()
                .cmple(Vec3::from(bounds.half_extents) + Vec3::splat(1e-6))
                .all()
        );
    }
    assert_eq!(meshes.get(mesh).unwrap().create_packed_vertex_buffer_data(), original);

    // Hidden emitter with live particles queues zero GPU inputs.
    frame.seen = false;
    assert!(gpu.begin_frame(&meshes));
    assert!(
        gpu.draw(&sim, &emitter, &frame, 100.0, false, (&mut meshes, &mut default()))
            .is_none()
    );
    assert!(gpu.updates[&mesh].inputs.is_empty());
    assert_eq!(gpu.updates[&mesh].inputs.as_ptr(), input_storage);

    frame.seen = true;
    frame.step = 3.0;
    frame.emit = false;
    sim.update(&emitter, &frame, None, &mut random);
    assert!(gpu.begin_frame(&meshes));
    assert!(
        gpu.draw(&sim, &emitter, &frame, 100.0, false, (&mut meshes, &mut default()))
            .is_none()
    );
    assert!(gpu.updates[&mesh].inputs.is_empty());
    assert_eq!(gpu.updates[&mesh].inputs.as_ptr(), input_storage);
}
