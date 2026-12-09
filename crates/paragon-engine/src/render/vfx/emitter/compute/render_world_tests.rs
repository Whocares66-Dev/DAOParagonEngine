use super::super::{VfxComputePlugin, main_world::SEED_PARTICLE, mesh::mesh_room, tests::empty_mesh};
use super::*;
use crate::vector::{ToCore, ToGlam};
use bevy::render::RenderApp;
use paragon_core::rendering::emitter::particle::Particle;

#[test]
fn particle_pool_allocates_reuses_and_resets() {
    let mut pool = ParticlePool::default();
    let (a_base, a_cap) = pool.allocate(5);
    assert_eq!((a_base, a_cap), (0, MIN_EMITTER_SLOTS));
    let (b_base, b_cap) = pool.allocate(20);
    assert_eq!((b_base, b_cap), (MIN_EMITTER_SLOTS * 2, 32));
    assert_eq!(pool.used, MIN_EMITTER_SLOTS * 2 + 64);

    pool.release(a_base, a_cap);
    assert_eq!(pool.allocate(1), (a_base, a_cap));
    pool.reset();
    assert_eq!(pool.used, 0);
    assert_eq!(pool.allocate(1), (0, MIN_EMITTER_SLOTS));
}

#[test]
fn extraction_recycles_inputs_without_replaying_a_frame() {
    let mut app = App::new();
    app.init_resource::<MainWorld>()
        .init_resource::<RenderVfx>()
        .add_systems(Update, extract_updates);
    let mut meshes = Assets::default();
    let mesh = meshes.add(empty_mesh());
    let id = mesh.id();
    let mut frames = GpuVfx::default();
    frames.ready.0.store(true, Ordering::Release);
    frames.emitters.entry(id).or_default();
    frames.updates.entry(id).or_default().inputs.push(default());
    let capacity = frames.updates[&id].inputs.capacity();
    app.world_mut().resource_mut::<MainWorld>().insert_resource(frames);

    app.update();
    assert_eq!(app.world().resource::<RenderVfx>().updates[&id].inputs.len(), 1);
    // Extract without simulation or dispatch, as can happen while shaders are unavailable.
    app.update();
    assert!(app.world().resource::<RenderVfx>().updates.is_empty());
    let mut main = app.world_mut().resource_mut::<MainWorld>();
    let mut frames = main.resource_mut::<GpuVfx>();
    assert!(frames.updates[&id].inputs.is_empty());
    assert_eq!(frames.updates[&id].inputs.capacity(), capacity);

    meshes.remove(id);
    assert!(frames.begin_frame(&meshes));
    assert!(frames.updates.is_empty());
}

#[test]
#[ignore = "requires a graphics adapter and GPU VFX enabled"]
fn gpu_steps_particles_and_copies_packed_vertices_into_bevy_mesh() {
    use bevy::render::{RenderPlugin, pipelined_rendering::PipelinedRenderingPlugin};
    use bevy::window::ExitCondition;
    use bevy::winit::WinitPlugin;

    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .set(RenderPlugin {
                synchronous_pipeline_compilation: true,
                ..default()
            })
            .disable::<WinitPlugin>()
            .disable::<PipelinedRenderingPlugin>()
            .disable::<bevy::audio::AudioPlugin>()
            .disable::<bevy::gilrs::GilrsPlugin>(),
    )
    .add_plugins(VfxComputePlugin);
    assert!(app.world().contains_resource::<GpuVfx>());
    app.finish();
    app.cleanup();

    let mesh = {
        let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
        let mesh = meshes.add(empty_mesh());
        mesh_room(&mut meshes, mesh.id(), 1).unwrap();
        mesh
    };
    for _ in 0..30 {
        app.update();
        if app.world().resource::<GpuVfx>().ready.0.load(Ordering::Acquire) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(app.world().resource::<GpuVfx>().ready.0.load(Ordering::Acquire));

    let mesh = mesh.id();
    let view = Quat::from_rotation_x(0.6) * Quat::from_rotation_y(0.2);
    let (across, along, normal) = (view * Vec3::X, view * Vec3::Y, view * Vec3::Z);
    let draw = |app: &mut App, input| {
        let capacity = app
            .world()
            .resource::<Assets<Mesh>>()
            .get(mesh)
            .unwrap()
            .count_vertices() as u32
            / VERTICES_PER_QUAD;
        let frame = GpuFrame {
            counts: UVec4::new(1, 1, capacity, 0),
            offsets: UVec4::ZERO,
            motion: Vec4::new(0.25, 0.5, 1.0, 0.25),
            world_frame: Vec4::new(0.5, 0.0, 1.0, 0.125),
            camera_across: across.extend(0.0),
            camera_along: along.extend(0.0),
            camera_normal: normal.extend(0.0),
        };
        {
            let mut state = app.world_mut().resource_mut::<GpuVfx>();
            state.emitters.entry(mesh).or_default();
            state.updates.insert(
                mesh,
                Update {
                    frame,
                    inputs: vec![input],
                },
            );
        }
        app.update();
    };
    let mut reference = Particle {
        position: Vec3::new(1.0, 2.0, 3.0).core(),
        velocity: Vec3::new(2.0, -1.0, 0.5).core(),
        age: 0.25,
        spin: 0.5,
        frame: 0.25,
        ..default()
    };
    let mut input = GpuInput {
        seed: (&reference).into(),
        source: UVec4::splat(SEED_PARTICLE),
        across: Vec3::X.extend(2.0),
        along: Vec3::Y.extend(3.0),
        normal: Vec3::Z.extend(1.0),
        color: Vec4::new(0.25, 0.5, 0.75, 1.0),
    };
    draw(&mut app, input);

    // Growing the mesh reallocates its Bevy slice, while the GPU particle state survives.
    mesh_room(&mut app.world_mut().resource_mut::<Assets<Mesh>>(), mesh, 2).unwrap();
    // Only the previous GPU particle supplies position, velocity, angle and flipbook frame.
    input.seed = GpuParticle::default();
    input.source = UVec4::ZERO;
    for _ in 0..2 {
        draw(&mut app, input);
        reference.age_by(0.25);
        reference.advance(0.5, Vec3::new(0.5, 0.0, 1.0).core(), 1.0, None, 0.25);
        reference.spin_by(0.25, 0.25);
        reference.frame += 0.125;
        let rotation = view * Quat::from_rotation_z(reference.angle);
        let across = rotation * Vec3::X;
        let along = rotation * Vec3::Y;

        let render = app.sub_app(RenderApp).world();
        let device = render.resource::<RenderDevice>();
        let queue = render.resource::<RenderQueue>();
        let allocator = render.resource::<MeshAllocator>();
        let slab = allocator.mesh_vertex_slice(&mesh).unwrap();
        let (offset, size) = (u64::from(slab.range.start) * STRIDE, 8 * STRIDE);
        let readback = device.create_buffer(&BufferDescriptor {
            label: None,
            size,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor::default());
        encoder.copy_buffer_to_buffer(slab.buffer, offset, &readback, 0, size);
        let submission_index = queue.submit([encoder.finish()]);
        let slice = readback.slice(..);
        let (send, receive) = std::sync::mpsc::channel();
        slice.map_async(MapMode::Read, move |result| send.send(result).unwrap());
        device
            .poll(PollType::Wait {
                submission_index: Some(submission_index),
                timeout: None,
            })
            .unwrap();
        receive.recv().unwrap().unwrap();
        let bytes = slice.get_mapped_range().unwrap();
        for (vertex, (u, v)) in
            bytes
                .as_chunks::<{ STRIDE as usize }>()
                .0
                .iter()
                .zip([(0.0, 0.0), (0.0, 1.0), (1.0, 1.0), (1.0, 0.0)])
        {
            let position =
                reference.position.glam() + across * ((2.0 * v - 1.0) * 2.0) + along * ((2.0 * u - 1.0) * 3.0);
            let expected = position
                .to_array()
                .into_iter()
                .chain(normal.to_array())
                .chain([u, v])
                .chain(across.extend(1.0).to_array())
                .chain(input.color.to_array())
                .chain([reference.frame, 1.0])
                .chain(along.to_array());
            for (word, expected) in vertex.as_chunks::<4>().0.iter().zip(expected) {
                assert!((f32::from_ne_bytes(*word) - expected).abs() < 1e-5);
            }
        }
        assert!(bytes[(4 * STRIDE) as usize..].iter().all(|&byte| byte == 0));
    }
}
