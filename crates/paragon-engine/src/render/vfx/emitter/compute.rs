//! Sprite compute. Core owns births, slot order, and gameplay-dependent motion. The renderer
//! keeps ordinary billboard motion in GPU buffers and expands sprites into Bevy's packed mesh format.

// This root is loaded through a path attribute in material::effects.
#[path = "compute/abi.rs"]
mod abi;
#[path = "compute/main_world.rs"]
mod main_world;
#[path = "compute/mesh.rs"]
mod mesh;
#[path = "compute/render_world.rs"]
mod render_world;
#[cfg(test)]
#[path = "compute/tests.rs"]
mod tests;

use abi::{GpuInput, GpuParticle};
use bevy::asset::embedded_asset;
use bevy::prelude::*;
use bevy::render::render_resource::{binding_types::*, *};
use bevy::render::{ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use render_world::{Pipelines, RenderVfx, dispatch, extract_updates};
use std::{
    ffi::OsStr,
    sync::{Arc, atomic::AtomicBool},
};

pub(crate) use main_world::GpuVfx;

const ENTRY_POINTS: [&str; 2] = ["vfx_step_particles", "vfx_expand_billboards"];

#[derive(Resource, Default, Clone)]
struct Ready(Arc<AtomicBool>);

pub struct VfxComputePlugin;

fn shader_path() -> bevy::asset::AssetPath<'static> {
    bevy::asset::AssetPath::from(bevy::asset::embedded_path!("../../shaders/dao_vfx_compute.wgsl"))
        .with_source("embedded")
}

pub fn register_compute_assets(app: &mut App) {
    embedded_asset!(app, "../../shaders/dao_vfx_compute.wgsl");
}

impl Plugin for VfxComputePlugin {
    fn build(&self, app: &mut App) {
        if app
            .world()
            .contains_resource::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
        {
            register_compute_assets(app);
        }
        let setting = crate::settings::Settings::in_world(app.world())
            .graphics
            .gpu_vfx
            .clone();
        install(app, setting.as_deref());
    }
}

fn install(app: &mut App, setting: Option<&OsStr>) {
    if setting.is_some_and(|value| value == "0" || value == "false") {
        return;
    }
    let Some(render) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    let ready = Ready::default();
    render
        .insert_resource(ready.clone())
        .init_resource::<RenderVfx>()
        .add_systems(RenderStartup, init_pipelines)
        .add_systems(ExtractSchedule, extract_updates)
        .add_systems(Render, dispatch.in_set(RenderSystems::PrepareResources));
    app.insert_resource(GpuVfx { ready, ..default() });
}

fn init_pipelines(mut commands: Commands, assets: Res<AssetServer>, cache: Res<PipelineCache>) {
    let layout = compute_layout();
    let bind_group_layout = cache.get_bind_group_layout(&layout);
    let shader = assets.load(shader_path());
    let [step, expand] = [(ENTRY_POINTS[0], shader.clone()), (ENTRY_POINTS[1], shader)].map(|(entry, shader)| {
        cache.queue_compute_pipeline(ComputePipelineDescriptor {
            label: Some(entry.into()),
            layout: vec![layout.clone()],
            shader,
            entry_point: Some(entry.into()),
            ..default()
        })
    });
    commands.insert_resource(Pipelines {
        layout: bind_group_layout,
        step,
        expand,
    });
}

fn compute_layout() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor::new(
        "vfx compute layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                storage_buffer_read_only_sized(false, BufferSize::new(abi::BATCH_MIN_BYTES)),
                storage_buffer_read_only::<Vec<GpuInput>>(false),
                storage_buffer_read_only::<Vec<UVec2>>(false),
                storage_buffer::<Vec<GpuParticle>>(false),
                storage_buffer::<Vec<f32>>(false),
            ),
        ),
    )
}
