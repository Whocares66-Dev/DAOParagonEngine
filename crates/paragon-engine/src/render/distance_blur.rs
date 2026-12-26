//! Far-Only Exploration Distance Blur running in `Core3d` after Sun Glare and before Super
//! Resolution / HDR Bloom.
//!
//! Single-pass MSAA-compatible linear HDR gather (`@if(DISTANCE_BLUR_MSAA)`) using a 19-tap
//! 3-ring hexagonal disc with conservative foreground depth rejection so close characters,
//! village roofs, and foreground silhouettes stay 100% crisp while distant towers, hills, and
//! horizons soften organically.
//!
//! Automatically disables at zero GPU cost when `GraphicsEnhancements::distant_fog` is false,
//! indoors/Fade skies, when dialogue/cutscene `da_dof` is active (`FramePlan::has_dof`), or in
//! overhead tactical camera zoom (`SplitBlend`).

use crate::render::enhancements::GraphicsEnhancements;
use crate::render::frame::{FramePlan, GameFrameEffects};
use crate::render::pre_render::{
    AttachmentLoad, CachedBindGroup, CachedDepthView, draw_fullscreen, effective_viewport, fullscreen_pipeline,
    lens_proj, viewport_uv,
};
use crate::render::render_path::AreaLook;
use crate::render::sun_shafts::{sky_depth_threshold, smoothstep};
use bevy::asset::embedded_asset;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, Buffer, BufferId, CachedRenderPipelineId,
    Extent3d, FilterMode, PipelineCache, Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages, ShaderType,
    TextureFormat, TextureSampleType, TextureViewId, UniformBuffer,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::view::{ExtractedView, Msaa, ViewDepthStencilTexture, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use std::collections::HashMap;

/// `SplitBlend` (`0` close to `1` overhead tactical) range over which exploration distance blur
/// smoothly fades out so tactical targeting stays sharp.
const TACTICAL_FADE_START: f32 = 0.15;
const TACTICAL_FADE_END: f32 = 0.35;
/// Calibrated distant horizon softening (equivalent to the tested 40% level).
const BLUR_START_DISTANCE: f32 = 37.6;
const BLUR_FAR_SPAN: f32 = 98.0;
const BLUR_MAX_RADIUS_1080P: f32 = 2.56;
const BLUR_STRENGTH: f32 = 0.67;

/// Uniform parameters for `dao_distance_blur.wesl`.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub(crate) struct DistanceBlurUniform {
    /// `(lens_x, lens_y, proj_c22, proj_c32)` extracted from `clip_from_view`.
    pub(crate) lens_proj: Vec4,
    /// Camera origin and size in target UV.
    pub(crate) viewport: Vec4,
    /// `(start_distance, inv_far_span, max_radius_px, strength)`.
    pub(crate) blur_params: Vec4,
    /// `(sky_depth_threshold, 0.0, 0.0, 0.0)`.
    pub(crate) sky_params: Vec4,
}

/// Builds `dao_distance_blur.wesl`'s uniform block, or returns `None` when the pass should skip
/// (disabled, indoor/Fade level, dialogue/cutscene `da_dof` active, or fully faded in tactical zoom).
pub(crate) fn distance_blur_uniform(
    clip_from_view: Mat4,
    enabled: bool,
    outdoor: bool,
    da_dof_active: bool,
    split_blend: f32,
    size: Extent3d,
    viewport: UVec4,
) -> Option<DistanceBlurUniform> {
    if !enabled || !outdoor || da_dof_active {
        return None;
    }
    let tactical_keep = 1.0 - smoothstep(TACTICAL_FADE_START, TACTICAL_FADE_END, split_blend);
    if tactical_keep <= 1e-4 {
        return None;
    }
    let height_scale = (viewport.w.max(1) as f32 / 1080.0).clamp(0.5, 2.5);
    let max_radius_px = BLUR_MAX_RADIUS_1080P * height_scale;
    let strength = BLUR_STRENGTH * tactical_keep;
    Some(DistanceBlurUniform {
        lens_proj: lens_proj(clip_from_view),
        viewport: viewport_uv(viewport, size),
        blur_params: Vec4::new(BLUR_START_DISTANCE, 1.0 / BLUR_FAR_SPAN, max_radius_px, strength),
        sky_params: Vec4::new(sky_depth_threshold(clip_from_view), 0.0, 0.0, 0.0),
    })
}

/// Extracted camera `SplitBlend` in the render world for tactical-view fade-out.
#[derive(Resource, Default, Clone, Copy)]
struct ExtractedSplitBlend(f32);

fn extract_split_blend(
    split: Extract<Option<Res<crate::camera::projection::SplitBlend>>>,
    mut out: ResMut<ExtractedSplitBlend>,
) {
    out.0 = split.as_deref().map_or(0.0, |s| s.0);
}

/// Registers the MSAA-compatible far-only distance blur pass in `Core3d` after Sun Glare and
/// before Super Resolution / HDR Bloom.
pub(crate) fn register(app: &mut App) {
    if app
        .world()
        .contains_resource::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
    {
        embedded_asset!(app, "shaders/dao_distance_blur.wesl");
    }
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .init_resource::<ExtractedSplitBlend>()
        .init_resource::<DistanceBlurScratch>()
        .add_systems(RenderStartup, init_distance_blur_pipelines)
        .add_systems(ExtractSchedule, extract_split_blend)
        .add_systems(
            Render,
            (
                prepare_distance_blur_pipelines.in_set(RenderSystems::Prepare),
                prepare_distance_blur_resources.in_set(RenderSystems::PrepareResources),
            ),
        )
        .add_systems(
            Core3d,
            distance_blur_pass
                .after(crate::render::sun_glare::sun_glare_pass)
                .before(crate::render::super_resolution::super_resolution_upscale)
                .in_set(Core3dSystems::EarlyPostProcess),
        );
}

#[derive(Resource)]
struct DistanceBlurPipelines {
    single: BindGroupLayoutDescriptor,
    msaa: BindGroupLayoutDescriptor,
    linear_sampler: Sampler,
    shader: Handle<Shader>,
    vertex: bevy::render::render_resource::VertexState,
    variants: HashMap<(TextureFormat, bool), CachedRenderPipelineId>,
}

impl DistanceBlurPipelines {
    fn layout(&self, multisampled: bool) -> &BindGroupLayoutDescriptor {
        if multisampled { &self.msaa } else { &self.single }
    }
}

fn make_layout(multisampled: bool) -> BindGroupLayoutDescriptor {
    let label = if multisampled {
        "dao_distance_blur_msaa"
    } else {
        "dao_distance_blur_single"
    };
    let depth_entry = if multisampled {
        texture_depth_2d_multisampled()
    } else {
        texture_depth_2d()
    };
    BindGroupLayoutDescriptor::new(
        label,
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
                depth_entry,
                uniform_buffer::<DistanceBlurUniform>(false),
            ),
        ),
    )
}

fn init_distance_blur_pipelines(
    mut commands: Commands,
    device: Res<RenderDevice>,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
) {
    let linear_sampler = device.create_sampler(&SamplerDescriptor {
        label: Some("dao_distance_blur_linear_sampler"),
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..default()
    });
    commands.insert_resource(DistanceBlurPipelines {
        single: make_layout(false),
        msaa: make_layout(true),
        linear_sampler,
        shader: assets.load("embedded://paragon_engine/render/shaders/dao_distance_blur.wesl"),
        vertex: fullscreen.to_vertex_state(),
        variants: HashMap::new(),
    });
}

fn prepare_distance_blur_pipelines(
    mut pipelines: ResMut<DistanceBlurPipelines>,
    enhancements: Option<Res<GraphicsEnhancements>>,
    cache: Res<PipelineCache>,
    views: Query<(&ViewTarget, &Msaa), With<GameFrameEffects>>,
) {
    if !enhancements.as_ref().is_some_and(|e| e.distant_fog) {
        return;
    }
    for (target, msaa) in &views {
        let format = target.main_texture_format();
        let multisampled = *msaa != Msaa::Off;
        if pipelines.variants.contains_key(&(format, multisampled)) {
            continue;
        }
        let defs = vec![ShaderDefVal::Bool("DISTANCE_BLUR_MSAA".into(), multisampled)];
        let id = cache.queue_render_pipeline(fullscreen_pipeline(
            "dao_distance_blur".into(),
            pipelines.layout(multisampled),
            &pipelines.vertex,
            &pipelines.shader,
            "distance_blur",
            defs,
            format.into(),
        ));
        pipelines.variants.insert((format, multisampled), id);
    }
}

#[derive(Resource, Default)]
struct DistanceBlurScratch {
    uniform: UniformBuffer<DistanceBlurUniform>,
    active: bool,
}

#[expect(clippy::too_many_arguments, reason = "Bevy render prepare system parameters")]
fn prepare_distance_blur_resources(
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    enhancements: Option<Res<GraphicsEnhancements>>,
    area_look: Option<Res<AreaLook>>,
    plan: Option<Res<FramePlan>>,
    split_blend: Res<ExtractedSplitBlend>,
    mut scratch: ResMut<DistanceBlurScratch>,
    views: Query<
        (
            &ViewTarget,
            &ExtractedView,
            Option<&bevy::camera::MainPassResolutionOverride>,
        ),
        With<GameFrameEffects>,
    >,
) {
    let enabled = enhancements.as_ref().is_some_and(|e| e.distant_fog);
    let outdoor = area_look
        .as_deref()
        .and_then(|l| l.sky)
        .is_some_and(|sky| sky.disc_toward.w <= 0.5);
    let da_dof_active = plan.as_deref().is_some_and(FramePlan::has_dof);
    let Some((target, view, resolution_override)) = (enabled && outdoor && !da_dof_active)
        .then(|| views.iter().next())
        .flatten()
    else {
        scratch.active = false;
        return;
    };
    let size = target.main_texture().size();
    let viewport = effective_viewport(view.viewport, resolution_override);
    let Some(uniform) = distance_blur_uniform(
        view.clip_from_view,
        enabled,
        outdoor,
        da_dof_active,
        split_blend.0,
        size,
        viewport,
    ) else {
        scratch.active = false;
        return;
    };
    scratch.uniform.set(uniform);
    scratch.uniform.write_buffer(&device, &queue);
    scratch.active = true;
}

type DistanceBlurView<'w, 's> =
    ViewQuery<'w, 's, (&'static ViewTarget, &'static ViewDepthStencilTexture), With<GameFrameEffects>>;

#[derive(Default)]
struct DistanceBlurBindGroups {
    depth_cache: CachedDepthView,
    pass: CachedBindGroup<(bool, TextureViewId, TextureViewId, BufferId)>,
}

impl DistanceBlurBindGroups {
    fn clear(&mut self) {
        self.depth_cache.clear();
        self.pass.clear();
    }
}

fn distance_blur_pass(
    view: DistanceBlurView,
    pipelines: Res<DistanceBlurPipelines>,
    scratch: Res<DistanceBlurScratch>,
    cache: Res<PipelineCache>,
    mut bind_groups: Local<DistanceBlurBindGroups>,
    mut ctx: RenderContext,
) {
    if !scratch.active {
        bind_groups.clear();
        return;
    }
    let (target, depth) = view.into_inner();
    let multisampled = depth.texture().sample_count() > 1;
    let Some(&pipe_id) = pipelines.variants.get(&(target.main_texture_format(), multisampled)) else {
        return;
    };
    let Some(pipe) = cache.get_render_pipeline(pipe_id) else {
        return;
    };
    let (Some(uniform_binding), Some(uniform_id)) =
        (scratch.uniform.binding(), scratch.uniform.buffer().map(Buffer::id))
    else {
        return;
    };

    let bgs = &mut *bind_groups;
    let Some(depth_view) = bgs.depth_cache.get_or_create(depth, "dao_distance_blur_depth") else {
        return;
    };

    let post = target.post_process_write();
    let src_id = post.source.id();
    let depth_id = depth_view.id();
    let device = ctx.render_device();

    let bg = bgs
        .pass
        .get_or_create((multisampled, src_id, depth_id, uniform_id), || {
            device.create_bind_group(
                "dao_distance_blur_bg",
                &cache.get_bind_group_layout(pipelines.layout(multisampled)),
                &BindGroupEntries::sequential((post.source, &pipelines.linear_sampler, depth_view, uniform_binding)),
            )
        });

    let encoder = ctx.command_encoder();
    draw_fullscreen(
        encoder,
        "dao_distance_blur",
        post.destination,
        AttachmentLoad::Clear,
        pipe,
        bg,
        &[],
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::camera::CameraProjection;

    fn test_proj() -> Mat4 {
        PerspectiveProjection {
            fov: 60.0_f32.to_radians(),
            aspect_ratio: 16.0 / 9.0,
            near: 0.15,
            far: 4000.0,
            ..default()
        }
        .get_clip_from_view()
    }

    #[test]
    fn distance_blur_skips_when_off_in_dialogue_dof_or_in_tactical_zoom() {
        let proj = test_proj();
        let size = Extent3d {
            width: 1920,
            height: 1080,
            depth_or_array_layers: 1,
        };
        let vp = UVec4::new(0, 0, 1920, 1080);

        assert!(distance_blur_uniform(proj, false, true, false, 0.0, size, vp).is_none());
        assert!(distance_blur_uniform(proj, true, false, false, 0.0, size, vp).is_none());
        assert!(distance_blur_uniform(proj, true, true, true, 0.0, size, vp).is_none());
        assert!(distance_blur_uniform(proj, true, true, false, 0.5, size, vp).is_none());

        let def = distance_blur_uniform(proj, true, true, false, 0.0, size, vp).expect("active in exploration");
        assert!((def.blur_params.x - BLUR_START_DISTANCE).abs() < 1e-4);
        assert!((def.blur_params.z - BLUR_MAX_RADIUS_1080P).abs() < 1e-4);
        assert!((def.blur_params.w - BLUR_STRENGTH).abs() < 1e-4);

        // 4K scales pixel radius proportionally so angular softness matches 1080p.
        let uhd = Extent3d {
            width: 3840,
            height: 2160,
            depth_or_array_layers: 1,
        };
        let def_4k = distance_blur_uniform(proj, true, true, false, 0.0, uhd, UVec4::new(0, 0, 3840, 2160))
            .expect("active at 4K");
        assert!((def_4k.blur_params.z / def.blur_params.z - 2.0).abs() < 1e-4);
    }
}
