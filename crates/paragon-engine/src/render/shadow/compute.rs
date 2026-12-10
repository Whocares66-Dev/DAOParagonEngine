//! Prefilter the near cascade's cover between Bevy's shadow and main passes.

use super::{Quality, apply};
use crate::render::enhancements::{GraphicsEnhancements, ShadowMode};
use crate::render::material::{static_mesh::DaoStatic, terrain::DaoTerrain, tree::DaoTree};
use bevy::asset::{AssetEventSystems, uuid_handle};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::light::DirectionalLightShadowMap;
use bevy::pbr::{LATE_SHADOW_PASS, ViewShadowBindings, per_view_shadow_pass, shared_shadow_pass};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{texture_2d, texture_2d_array, texture_storage_2d};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use std::ffi::OsStr;

/// Reserved render-world image ID shared by the receiver bind groups.
pub(crate) static NEAR_COVER_IMAGE: Handle<Image> = uuid_handle!("0418786d-da6c-4d3b-a76e-0a5eb3ef017c");

pub(super) struct ShadowBlurPlugin;

fn shadow_compute_enabled(setting: Option<&OsStr>) -> bool {
    setting.is_none_or(|value| value != "0" && value != "false")
}

impl Plugin for ShadowBlurPlugin {
    fn build(&self, app: &mut App) {
        let enabled = shadow_compute_enabled(
            crate::settings::Settings::in_world(app.world())
                .graphics
                .shadow_compute
                .as_deref(),
        );
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<BlurSettings>()
            .init_resource::<NearShadowCover>()
            .add_systems(RenderStartup, reset_cover)
            .add_systems(
                Render,
                allocate_cover
                    .after(RenderSystems::ExtractCommands)
                    .before(RenderSystems::PrepareAssets),
            );
        if enabled {
            render_app
                .add_systems(ExtractSchedule, extract_settings)
                .add_systems(RenderStartup, init_pipelines)
                .add_systems(
                    Core3d,
                    blur_near
                        .after(per_view_shadow_pass::<LATE_SHADOW_PASS>)
                        .after(shared_shadow_pass::<LATE_SHADOW_PASS>)
                        .before(Core3dSystems::MainPass),
                );
            app.init_resource::<BlurSettings>()
                .add_systems(PostUpdate, update_settings.after(apply).before(AssetEventSystems));
        }
    }
}

#[derive(Resource, Default, Clone, Copy, PartialEq, Eq)]
struct BlurSettings {
    size: u32,
}

fn update_settings(
    mut settings: ResMut<BlurSettings>,
    map: Res<DirectionalLightShadowMap>,
    quality: Res<Quality>,
    enhancements: Option<Res<GraphicsEnhancements>>,
    mut terrain: ResMut<Assets<DaoTerrain>>,
    mut trees: ResMut<Assets<DaoTree>>,
    mut statics: ResMut<Assets<DaoStatic>>,
) {
    let enhanced = enhancements.as_ref().is_some_and(|e| e.shadows != ShadowMode::Vanilla);
    let size = if !enhanced && quality.0.maps().is_some_and(|maps| maps.near_blurred) {
        map.size as u32
    } else {
        0
    };
    if settings.size != size {
        settings.size = size;
        // Changing a GpuImage entry does not update existing material bind groups.
        // Emit material modification events before Bevy extracts this frame's assets.
        terrain.iter_mut().for_each(drop);
        trees.iter_mut().for_each(drop);
        statics.iter_mut().for_each(drop);
    }
}

fn extract_settings(mut settings: ResMut<BlurSettings>, source: Extract<Res<BlurSettings>>) {
    settings.set_if_neq(**source);
}

#[derive(Resource)]
struct ShadowBlurPipelines {
    horizontal_layout: BindGroupLayout,
    vertical_layout: BindGroupLayout,
    horizontal: ComputePipeline,
    vertical: ComputePipeline,
}

fn init_pipelines(mut commands: Commands, device: Res<RenderDevice>) {
    if !device.features().contains(WgpuFeatures::FLOAT32_FILTERABLE) {
        commands.remove_resource::<ShadowBlurPipelines>();
        return;
    }
    let horizontal_layout = device.create_bind_group_layout(
        "dao_shadow_blur_h_layout",
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::COMPUTE,
            (
                (0, texture_2d_array(TextureSampleType::Depth)),
                (
                    1,
                    texture_storage_2d(TextureFormat::R32Float, StorageTextureAccess::WriteOnly),
                ),
            ),
        ),
    );
    let vertical_layout = device.create_bind_group_layout(
        "dao_shadow_blur_v_layout",
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::COMPUTE,
            (
                (2, texture_2d(TextureSampleType::Float { filterable: false })),
                (
                    3,
                    texture_storage_2d(TextureFormat::R32Float, StorageTextureAccess::WriteOnly),
                ),
            ),
        ),
    );
    // Compile at RenderStartup so no receiver can see an allocated cover before its passes are ready.
    let module = device.create_and_validate_shader_module(ShaderModuleDescriptor {
        label: Some("dao_shadow_blur"),
        source: ShaderSource::Wgsl(include_str!("../shaders/dao_shadow_blur.wgsl").into()),
    });
    let compile = |entry, layout: &BindGroupLayout| {
        let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            bind_group_layouts: &[Some(layout.value())],
            ..default()
        });
        device.create_compute_pipeline(&RawComputePipelineDescriptor {
            label: Some(entry),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some(entry),
            compilation_options: default(),
            cache: None,
        })
    };
    commands.insert_resource(ShadowBlurPipelines {
        horizontal: compile("shadow_blur_h", &horizontal_layout),
        vertical: compile("shadow_blur_v", &vertical_layout),
        horizontal_layout,
        vertical_layout,
    });
}

#[derive(Resource, Default)]
pub(crate) struct NearShadowCover {
    size: u32,
    passes: Option<CoverPasses>,
    sampler: Option<Sampler>,
}

struct CoverPasses {
    output: TextureView,
    horizontal: TextureView,
    vertical_group: BindGroup,
    depth: Option<DepthInput>,
}

struct DepthInput {
    id: TextureId,
    _view: TextureView,
    group: BindGroup,
}

impl NearShadowCover {
    pub(crate) fn near_cover_view(&self) -> Option<&TextureView> {
        self.passes.as_ref().map(|passes| &passes.output)
    }
}

fn reset_cover(mut cover: ResMut<NearShadowCover>) {
    *cover = NearShadowCover::default();
}

fn cover_descriptor(label: &'static str, size: u32, compute: bool) -> TextureDescriptor<'static> {
    let (format, usage) = if compute {
        (TextureFormat::R32Float, TextureUsages::STORAGE_BINDING)
    } else {
        (TextureFormat::Rgba8Unorm, TextureUsages::empty())
    };
    TextureDescriptor {
        label: Some(label),
        size: Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::TEXTURE_BINDING | usage,
        view_formats: &[],
    }
}

fn allocate_cover(
    mut cover: ResMut<NearShadowCover>,
    settings: Res<BlurSettings>,
    pipelines: Option<Res<ShadowBlurPipelines>>,
    device: Res<RenderDevice>,
    mut images: ResMut<RenderAssets<GpuImage>>,
) {
    let size = pipelines
        .as_ref()
        .map_or(0, |_| settings.size.min(device.limits().max_texture_dimension_2d));
    if cover.size == size && cover.sampler.is_some() {
        return;
    }

    let output_descriptor = cover_descriptor("dao_shadow_cover", size.max(1), size != 0);
    let output = device.create_texture(&output_descriptor);
    cover.passes = pipelines.filter(|_| size != 0).map(|pipelines| {
        let horizontal = device
            .create_texture(&cover_descriptor("dao_shadow_horizontal", size, true))
            .create_view(&TextureViewDescriptor::default());
        let output = output.create_view(&TextureViewDescriptor::default());
        let vertical_group = device.create_bind_group(
            "dao_shadow_blur_v_group",
            &pipelines.vertical_layout,
            &BindGroupEntries::with_indices(((2, &horizontal), (3, &output))),
        );
        CoverPasses {
            output,
            horizontal,
            vertical_group,
            depth: None,
        }
    });
    let texture_view = cover
        .near_cover_view()
        .cloned()
        .unwrap_or_else(|| output.create_view(&TextureViewDescriptor::default()));
    let sampler = cover.sampler.get_or_insert_with(|| {
        device.create_sampler(&SamplerDescriptor {
            label: Some("dao_shadow_cover_linear_clamp"),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..default()
        })
    });
    images.insert(
        NEAR_COVER_IMAGE.id(),
        GpuImage {
            texture: output,
            texture_view,
            sampler: sampler.clone(),
            texture_descriptor: output_descriptor,
            texture_view_descriptor: None,
            had_data: false,
        },
    );
    cover.size = size;
}

fn blur_near(
    view: ViewQuery<&ViewShadowBindings>,
    mut cover: ResMut<NearShadowCover>,
    pipelines: Option<Res<ShadowBlurPipelines>>,
    mut ctx: RenderContext,
) {
    let size = cover.size;
    let (Some(passes), Some(pipelines)) = (cover.passes.as_mut(), pipelines) else {
        return;
    };
    // Bevy shares the depth array across cameras and renders each camera's cascades before
    // its main pass. The first directional light's near cascade starts at layer zero.
    let texture = &view.into_inner().directional_light_depth_texture;
    if passes.depth.as_ref().is_none_or(|depth| depth.id != texture.id()) {
        let depth = texture.create_view(&TextureViewDescriptor {
            label: Some("dao_shadow_near_depth"),
            dimension: Some(TextureViewDimension::D2Array),
            aspect: TextureAspect::DepthOnly,
            array_layer_count: Some(1),
            ..default()
        });
        let group = ctx.render_device().create_bind_group(
            "dao_shadow_blur_h_group",
            &pipelines.horizontal_layout,
            &BindGroupEntries::with_indices(((0, &depth), (1, &passes.horizontal))),
        );
        passes.depth = Some(DepthInput {
            id: texture.id(),
            _view: depth,
            group,
        });
    }
    let depth = passes.depth.as_ref().expect("near depth binding");
    // Separate passes make the storage-write to texture-read dependency explicit to wgpu.
    for (pipeline, group, x, y) in [
        (&pipelines.horizontal, &depth.group, size.div_ceil(64), size),
        (&pipelines.vertical, &passes.vertical_group, size, size.div_ceil(64)),
    ] {
        let mut pass = ctx.command_encoder().begin_compute_pass(&ComputePassDescriptor {
            label: Some("dao_shadow_blur"),
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.dispatch_workgroups(x, y, 1);
    }
}

#[cfg(test)]
mod tests;
