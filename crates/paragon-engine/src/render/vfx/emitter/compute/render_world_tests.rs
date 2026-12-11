use super::super::{VfxComputePlugin, mesh::mesh_room, tests::empty_mesh};
use super::*;
use bevy::render::RenderApp;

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
fn gpu_expands_billboards_and_copies_packed_vertices_into_bevy_mesh() {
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
            counts: UVec4::new(1, capacity, 0, 0),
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
    let center = Vec3::new(1.0, 2.0, 3.0);
    let frame_index = 0.25_f32;
    let input = GpuInput {
        position_frame: center.extend(frame_index),
        across: across.extend(2.0),
        along: along.extend(3.0),
        normal: normal.extend(1.0),
        color: Vec4::new(0.25, 0.5, 0.75, 1.0),
    };
    draw(&mut app, input);

    // Growing the mesh reallocates its Bevy slice and clears unused tail quads.
    mesh_room(&mut app.world_mut().resource_mut::<Assets<Mesh>>(), mesh, 2).unwrap();
    draw(&mut app, input);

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
        let position = center + across * ((2.0 * v - 1.0) * 2.0) + along * ((2.0 * u - 1.0) * 3.0);
        let expected = position
            .to_array()
            .into_iter()
            .chain(normal.to_array())
            .chain([u, v])
            .chain(across.extend(1.0).to_array())
            .chain(input.color.to_array())
            .chain([frame_index, 1.0])
            .chain(along.to_array());
        for (word, expected) in vertex.as_chunks::<4>().0.iter().zip(expected) {
            assert!((f32::from_ne_bytes(*word) - expected).abs() < 1e-5);
        }
    }
    assert!(bytes[(4 * STRIDE) as usize..].iter().all(|&byte| byte == 0));
}
