//! Reuse one headless wgpu device. Each test still owns its app, render world and buffers.

use bevy::prelude::*;
use bevy::render::{
    RenderPlugin,
    pipelined_rendering::PipelinedRenderingPlugin,
    renderer::{RenderAdapter, RenderAdapterInfo, RenderDevice, RenderInstance, RenderQueue},
    settings::RenderResources,
};
use bevy::tasks::block_on;
use bevy::window::ExitCondition;
use std::sync::LazyLock;

pub(super) fn resources() -> Option<RenderResources> {
    static GPU: LazyLock<Option<RenderResources>> = LazyLock::new(|| {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let Ok(adapter) = block_on(instance.request_adapter(&Default::default())) else {
            eprintln!("Skipping render tests because wgpu found no graphics adapter");
            return None;
        };
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: adapter.features() - wgpu::Features::all_experimental_mask(),
            required_limits: adapter.limits(),
            ..default()
        }))
        .expect("request render test device");
        Some(RenderResources(
            RenderDevice::from(device),
            RenderQueue::new(queue),
            RenderAdapterInfo::new(adapter.get_info()),
            RenderAdapter::new(adapter),
            RenderInstance::new(instance),
        ))
    });
    GPU.clone()
}

pub(super) fn app() -> Option<App> {
    let gpu = resources()?;
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .set(RenderPlugin {
                render_creation: gpu.into(),
                synchronous_pipeline_compilation: true,
                ..default()
            })
            .disable::<bevy::log::LogPlugin>()
            .disable::<bevy::winit::WinitPlugin>()
            .disable::<PipelinedRenderingPlugin>()
            .disable::<bevy::audio::AudioPlugin>()
            .disable::<bevy::gilrs::GilrsPlugin>(),
    );
    Some(app)
}

/// Embedded shaders load asynchronously even with synchronous pipeline compilation.
/// Stop submitting frames as soon as the test can exercise its pipeline.
#[track_caller]
pub(super) fn warm_up(app: &mut App, ready: impl Fn(&App) -> bool) {
    for _ in 0..30 {
        app.update();
        if ready(app) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("test render assets were not ready after 30 frames");
}

/// Wait for submitted work before checking its bytes. Counting CPU frames instead can
/// enqueue many copies of a texture while the GPU is still processing the first one.
pub(super) fn wait_for_gpu(app: &App) {
    use bevy::render::render_resource::PollType;
    app.sub_app(bevy::render::RenderApp)
        .world()
        .resource::<RenderDevice>()
        .poll(PollType::wait_indefinitely())
        .expect("test GPU did not complete its submitted work");
}

/// Read one mesh's vertex range from Bevy's shared slab after compute has written it.
pub(super) fn mesh_bytes(app: &App, mesh: AssetId<Mesh>, stride: u64, size: u64) -> Vec<u8> {
    use bevy::render::mesh::allocator::MeshAllocator;
    let render = app.sub_app(bevy::render::RenderApp).world();
    let device = render.resource::<RenderDevice>();
    let queue = render.resource::<RenderQueue>();
    let slab = render.resource::<MeshAllocator>().mesh_vertex_slice(&mesh).unwrap();
    buffer_bytes(device, queue, slab.buffer, u64::from(slab.range.start) * stride, size)
}

/// Wait for this copy's submission and check map errors on the test thread.
pub(super) fn buffer_bytes(
    device: &RenderDevice,
    queue: &RenderQueue,
    source: &bevy::render::render_resource::Buffer,
    offset: u64,
    size: u64,
) -> Vec<u8> {
    use bevy::render::render_resource::{BufferDescriptor, BufferUsages, CommandEncoderDescriptor, MapMode, PollType};
    let readback = device.create_buffer(&BufferDescriptor {
        label: None,
        size,
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor::default());
    encoder.copy_buffer_to_buffer(source, offset, &readback, 0, size);
    let submission = queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    let (send, receive) = std::sync::mpsc::channel();
    slice.map_async(MapMode::Read, move |result| {
        // A device error can unwind the test before the callback runs.
        let _ = send.send(result);
    });
    device
        .poll(PollType::Wait {
            submission_index: Some(submission),
            // This checks GPU output, not throughput. A busy Metal queue can take
            // longer than a minute, even when this is the only test using it.
            timeout: None,
        })
        .expect("GPU readback did not complete");
    receive.try_recv().unwrap().unwrap();
    slice.get_mapped_range().unwrap().to_vec()
}
