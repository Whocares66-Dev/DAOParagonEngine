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
