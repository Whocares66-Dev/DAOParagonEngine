//! Native Ground-Truth Ambient Occlusion (XeGTAO) with screen-space sun contact shadows and
//! subtle color-tinted indirect bounce, running in `Core3d` before bloom.
//!
//! Ported from DAOElgaraShaders (`occlusion.hlsl` + `occlusion_blur.hlsl`) to Bevy's reverse-Z depth
//! buffer and linear HDR `ViewTarget`, upgraded with:
//! - **Screen-Space Contact Shadows (Micro-Shadows)** along the outdoor sun direction, grounding
//!   boots, armor creases, weapons, foliage, and close-up facial features where shadow maps cannot reach.
//! - **Subtle Color-Tinted Indirect Bounce (Lightweight SSGI)** gathered alongside the XeGTAO horizon
//!   rays into an `Rgba16Float` bilateral-filtered buffer so torches, fire, lava, stained glass, and
//!   sunlit grass gently bleed natural color bounce into nearby crevices without washing out DAO's mood.
//!
//! Unlike Bevy's built-in `ScreenSpaceAmbientOcclusion`, this pass works with every MSAA sample count
//! (`@if(GTAO_MSAA)`), skips completely at zero cost when `AoMode::Off`, and protects bright HDR emissives.

use crate::render::enhancements::{AoMode, GraphicsEnhancements};
use crate::render::frame::GameFrameEffects;
use crate::render::material::scene_fog::{FogScene, SceneFogRow, SceneFogs};
use crate::render::pre_render::CachedBindGroup;
use crate::render::render_path::AreaLook;
use bevy::asset::embedded_asset;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, Buffer, BufferId, CachedRenderPipelineId,
    ColorTargetState, ColorWrites, Extent3d, FilterMode, FragmentState, LoadOp, Operations, PipelineCache,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, Sampler, SamplerBindingType,
    SamplerDescriptor, ShaderStages, ShaderType, StoreOp, Texture, TextureAspect, TextureDescriptor, TextureDimension,
    TextureFormat, TextureId, TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor, TextureViewId,
    UniformBuffer,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::view::{ExtractedView, Msaa, ViewDepthStencilTexture, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use std::collections::HashMap;
use std::sync::Mutex;

/// `Rgba16Float` intermediate format: `.rgb` = subtle indirect color bounce, `.a` = AO × contact shadow visibility.
const GTAO_FORMAT: TextureFormat = TextureFormat::Rgba16Float;

/// Derived XeGTAO, screen-space contact shadow, and indirect color bounce parameters for an [`AoMode`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GtaoQuality {
    /// XeGTAO occlusion exponent.
    pub(crate) ao_strength: f32,
    /// XeGTAO world-space search radius in meters.
    pub(crate) ao_radius: f32,
    /// Maximum screen-space contact shadow darkening fraction (`0.0..1.0`).
    pub(crate) contact_strength: f32,
    /// Base world-space contact shadow ray range in meters (scaled gracefully with distance).
    pub(crate) contact_range: f32,
    /// Subtle indirect color bounce composite gain.
    pub(crate) bounce_strength: f32,
}

/// Returns the combined GTAO + contact shadow + indirect bounce parameters for `mode`, or `None` when disabled.
pub(crate) fn gtao_quality(mode: AoMode) -> Option<GtaoQuality> {
    let (ao_strength, ao_radius) = mode.params()?;
    let (contact_strength, contact_range, bounce_strength) = match mode {
        AoMode::Off => return None,
        AoMode::Low => (0.25, 0.42, 0.12),
        AoMode::Medium => (0.42, 0.52, 0.17),
        AoMode::High => (0.55, 0.62, 0.22),
    };
    Some(GtaoQuality {
        ao_strength,
        ao_radius,
        contact_strength,
        contact_range,
        bounce_strength,
    })
}

/// Outdoor sun direction (unit vector pointing *toward* the sun in Bevy Y-up world space) and
/// active level fog, extracted for screen-space contact shadows and fog-preserving AO compositing.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ExtractedSunDir {
    pub(crate) to_sun_world: Option<Vec3>,
    pub(crate) level_fog: SceneFogRow,
}

/// Extracts a unit vector pointing *toward* the outdoor sun in Bevy world space (Y-up) from
/// [`AreaLook::sun`] (which stores light travel direction in DAO Z-up space and linear RGB color).
/// Returns `None` indoors (`sun == None`), when the sun color is black, or when the direction is degenerate.
pub(crate) fn extract_to_sun_world(look: &AreaLook) -> Option<Vec3> {
    let (dao_light_dir, sun_color) = look.sun?;
    if !sun_color.is_finite() || sun_color.max_element() <= 1e-4 {
        return None;
    }
    let to_sun_bevy = crate::coords::to_bevy(-dao_light_dir);
    let len_sq = to_sun_bevy.length_squared();
    if !len_sq.is_finite() || len_sq <= 1e-8 {
        return None;
    }
    Some(to_sun_bevy / len_sq.sqrt())
}

/// Transforms a unit Bevy world-space vector pointing toward the sun into `dao_gtao.wesl` view space
/// (`+X` right, `+Y` up, `+Z` into screen), returning `Vec4::ZERO` (`w == 0.0`) when `to_sun_world` is `None`.
pub(crate) fn sun_view_dir(world_from_view: Mat4, to_sun_world: Option<Vec3>) -> Vec4 {
    let Some(to_sun_world) = to_sun_world else {
        return Vec4::ZERO;
    };
    let view_from_world = world_from_view.inverse();
    let in_bevy_view = view_from_world.transform_vector3(to_sun_world);
    // `dao_gtao.wesl` uses +Z into the screen, opposite Bevy's -Z forward view axis.
    let in_gtao_view = Vec3::new(in_bevy_view.x, in_bevy_view.y, -in_bevy_view.z);
    let len_sq = in_gtao_view.length_squared();
    if !len_sq.is_finite() || len_sq <= 1e-8 {
        return Vec4::ZERO;
    }
    (in_gtao_view / len_sq.sqrt()).extend(1.0)
}

/// Selects the dominant nearby practical light for indoor/night screen-space contact shadows and
/// transforms it into `dao_gtao.wesl` view space (`+X` right, `+Y` up, `+Z` into screen, `w = reach`).
/// Returns `Vec4::ZERO` outdoors (`to_sun_world.is_some()`) or when no practical light is in range.
pub(crate) fn indoor_point_view_pos(
    world_from_view: Mat4,
    to_sun_world: Option<Vec3>,
    practicals: &[crate::render::practical_lights::PracticalLight],
) -> Vec4 {
    if to_sun_world.is_some() || practicals.is_empty() {
        return Vec4::ZERO;
    }
    let camera_pos = world_from_view.w_axis.truncate();
    let camera_fwd = -world_from_view.z_axis.truncate().normalize_or(Vec3::NEG_Z);
    let focus = camera_pos + camera_fwd * 4.0;
    let mut best: Option<(f32, &crate::render::practical_lights::PracticalLight)> = None;
    for light in practicals {
        if light.reach <= 0.5 {
            continue;
        }
        let dist = light.position.distance(focus);
        let max_dist = light.reach.min(20.0) + 4.0;
        if dist >= max_dist {
            continue;
        }
        let luma = crate::render::practical_lights::luminance(light.color.max(Vec3::ZERO));
        if luma <= 0.08 {
            continue;
        }
        let score = luma * light.reach / (dist * dist + 1.5);
        if best.is_none_or(|(best_score, _)| score > best_score) {
            best = Some((score, light));
        }
    }
    let Some((_, light)) = best else {
        return Vec4::ZERO;
    };
    let view_from_world = world_from_view.inverse();
    let vp = view_from_world.transform_point3(light.position);
    Vec4::new(vp.x, vp.y, -vp.z, light.reach)
}

/// Uniform parameters for `dao_gtao.wesl`.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub(crate) struct GtaoUniform {
    /// `(lens_x, lens_y, proj_c22, proj_c32)` extracted from `clip_from_view`.
    pub(crate) lens_proj: Vec4,
    /// Camera origin and size in target UV.
    pub(crate) viewport: Vec4,
    /// `(strength, radius_meters, 1.0 / width, 1.0 / height)`.
    pub(crate) params: Vec4,
    /// Unit direction pointing *toward* the outdoor sun in GTAO view space (`+X` right, `+Y` up,
    /// `+Z` into screen), with `w == 1.0` outdoors and `w == 0.0` indoors.
    pub(crate) sun_view_dir: Vec4,
    /// Dominant nearby indoor/night practical light position in GTAO view space (`+X` right, `+Y` up,
    /// `+Z` into screen), with `w = reach` when active indoors and `w == 0.0` outdoors.
    pub(crate) point_view_pos: Vec4,
    /// `(contact_strength, contact_range_meters, bounce_strength, 0.0)`.
    pub(crate) lighting: Vec4,
    /// Active level fog colour (working linear RGB) and squared fog intensity in `w` (`SceneFogRow::colour`).
    pub(crate) fog_colour: Vec4,
    /// Active level fog parameters: `x = 1.0 - cap`, `y = 1.0` when fog is active (`SceneFogRow::params`).
    pub(crate) fog_params: Vec4,
}

/// Computes `dao_gtao.wesl`'s projection, sun direction, fog, and quality uniform from the camera and [`GtaoQuality`].
///
/// `params.zw` encodes the inverse dimensions of the resolution-adaptive AO scratch buffer
/// (full-res at `<= 1080p`, half-res above `1080p`).
#[cfg(test)]
pub(crate) fn gtao_uniform(
    clip_from_view: Mat4,
    world_from_view: Mat4,
    to_sun_world: Option<Vec3>,
    level_fog: SceneFogRow,
    quality: GtaoQuality,
    size: Extent3d,
) -> GtaoUniform {
    gtao_uniform_with_lights(
        clip_from_view,
        world_from_view,
        to_sun_world,
        &[],
        level_fog,
        quality,
        size,
        UVec4::new(0, 0, size.width, size.height),
    )
}

pub(crate) fn gtao_uniform_with_lights(
    clip_from_view: Mat4,
    world_from_view: Mat4,
    to_sun_world: Option<Vec3>,
    practicals: &[crate::render::practical_lights::PracticalLight],
    level_fog: SceneFogRow,
    quality: GtaoQuality,
    size: Extent3d,
    viewport: UVec4,
) -> GtaoUniform {
    let m00 = clip_from_view.x_axis.x.abs().max(1e-5);
    let m11 = clip_from_view.y_axis.y.abs().max(1e-5);
    let lens_x = 2.0 / m00;
    let lens_y = 2.0 / m11;
    let proj_c22 = clip_from_view.z_axis.z;
    let proj_c32 = clip_from_view.w_axis.z;
    let scratch_size = crate::render::post_scratch_extent(size);
    let inv_w = 1.0 / (scratch_size.width.max(1) as f32);
    let inv_h = 1.0 / (scratch_size.height.max(1) as f32);
    GtaoUniform {
        lens_proj: Vec4::new(lens_x, lens_y, proj_c22, proj_c32),
        viewport: crate::render::pre_render::viewport_uv(viewport, size),
        params: Vec4::new(quality.ao_strength, quality.ao_radius, inv_w, inv_h),
        sun_view_dir: sun_view_dir(world_from_view, to_sun_world),
        point_view_pos: indoor_point_view_pos(world_from_view, to_sun_world, practicals),
        lighting: Vec4::new(
            quality.contact_strength,
            quality.contact_range,
            quality.bounce_strength,
            0.0,
        ),
        fog_colour: level_fog.colour,
        fog_params: level_fog.params,
    }
}

/// Registers the 3-pass MSAA-compatible XeGTAO + contact shadow + indirect bounce post-process
/// in `Core3d` before HDR bloom.
pub struct GtaoPlugin;

impl Plugin for GtaoPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/dao_gtao.wesl");
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<GtaoScratch>()
            .init_resource::<ExtractedSunDir>()
            .add_systems(RenderStartup, init_gtao_pipelines)
            .add_systems(ExtractSchedule, extract_sun_dir)
            .add_systems(
                Render,
                (
                    prepare_gtao_pipelines.in_set(RenderSystems::Prepare),
                    prepare_gtao_resources.in_set(RenderSystems::PrepareResources),
                ),
            )
            .add_systems(
                Core3d,
                gtao_pass
                    .before(bevy::post_process::bloom::bloom)
                    .in_set(Core3dSystems::PostProcess),
            );
    }
}

fn extract_sun_dir(
    mut target: ResMut<ExtractedSunDir>,
    look: Extract<Option<Res<AreaLook>>>,
    fogs: Extract<Option<Res<SceneFogs>>>,
) {
    let next_sun = look.as_deref().and_then(extract_to_sun_world);
    let next_fog = fogs
        .as_deref()
        .map_or_else(SceneFogRow::default, |f| f.row(FogScene::Level));
    if target.to_sun_world != next_sun || target.level_fog != next_fog {
        target.to_sun_world = next_sun;
        target.level_fog = next_fog;
    }
}

struct GtaoLayoutSet {
    trace: BindGroupLayoutDescriptor,
    blur_h: BindGroupLayoutDescriptor,
    composite: BindGroupLayoutDescriptor,
}

#[derive(Clone, Copy)]
struct GtaoPipelineIds {
    trace: CachedRenderPipelineId,
    blur_h: CachedRenderPipelineId,
    composite: CachedRenderPipelineId,
}

#[derive(Resource)]
pub(crate) struct GtaoPipelines {
    single: GtaoLayoutSet,
    msaa: GtaoLayoutSet,
    linear_sampler: Sampler,
    shader: Handle<Shader>,
    vertex: bevy::render::render_resource::VertexState,
    variants: HashMap<(TextureFormat, bool), GtaoPipelineIds>,
    depth_cache: Mutex<Option<(TextureId, TextureView)>>,
}

impl GtaoPipelines {
    fn layouts(&self, msaa: bool) -> &GtaoLayoutSet {
        if msaa { &self.msaa } else { &self.single }
    }
}

struct ScratchTarget {
    _texture: Texture,
    view: TextureView,
}

struct ScratchTargets<T> {
    size: Option<Extent3d>,
    ao_a: Option<T>,
    ao_b: Option<T>,
}

impl<T> Default for ScratchTargets<T> {
    fn default() -> Self {
        Self {
            size: None,
            ao_a: None,
            ao_b: None,
        }
    }
}

impl<T> ScratchTargets<T> {
    fn release(&mut self) {
        self.size = None;
        self.ao_a = None;
        self.ao_b = None;
    }

    fn sync(&mut self, desired_size: Option<Extent3d>, mut create: impl FnMut(Extent3d, &'static str) -> T) {
        let Some(size) = desired_size else {
            self.release();
            return;
        };
        if self.size != Some(size) || self.ao_a.is_none() || self.ao_b.is_none() {
            self.ao_a = Some(create(size, "dao_gtao_a"));
            self.ao_b = Some(create(size, "dao_gtao_b"));
            self.size = Some(size);
        }
    }
}

#[derive(Resource, Default)]
pub(crate) struct GtaoScratch {
    targets: ScratchTargets<ScratchTarget>,
    uniform: UniformBuffer<GtaoUniform>,
}

fn make_layout_set(
    label_suffix: &str,
    depth: bevy::render::render_resource::BindGroupLayoutEntryBuilder,
) -> GtaoLayoutSet {
    let float_tex = || texture_2d(TextureSampleType::Float { filterable: true });
    let trace = BindGroupLayoutDescriptor::new(
        format!("dao_gtao_trace_{label_suffix}"),
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::FRAGMENT,
            (
                (0, depth),
                (1, uniform_buffer::<GtaoUniform>(false)),
                (3, sampler(SamplerBindingType::Filtering)),
                (4, float_tex()),
            ),
        ),
    );
    let blur_h = BindGroupLayoutDescriptor::new(
        format!("dao_gtao_blur_h_{label_suffix}"),
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (depth, uniform_buffer::<GtaoUniform>(false), float_tex()),
        ),
    );
    let composite = BindGroupLayoutDescriptor::new(
        format!("dao_gtao_composite_{label_suffix}"),
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                depth,
                uniform_buffer::<GtaoUniform>(false),
                float_tex(),
                sampler(SamplerBindingType::Filtering),
                float_tex(),
            ),
        ),
    );
    GtaoLayoutSet {
        trace,
        blur_h,
        composite,
    }
}

fn init_gtao_pipelines(
    mut commands: Commands,
    device: Res<RenderDevice>,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
) {
    let linear_sampler = device.create_sampler(&SamplerDescriptor {
        label: Some("dao_gtao_linear_sampler"),
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..default()
    });
    commands.insert_resource(GtaoPipelines {
        single: make_layout_set("single", texture_depth_2d()),
        msaa: make_layout_set("msaa", texture_depth_2d_multisampled()),
        linear_sampler,
        shader: assets.load("embedded://paragon_engine/render/shaders/dao_gtao.wesl"),
        vertex: fullscreen.to_vertex_state(),
        variants: HashMap::new(),
        depth_cache: Mutex::new(None),
    });
}

fn prepare_gtao_pipelines(
    enhancements: Option<Res<GraphicsEnhancements>>,
    mut pipelines: ResMut<GtaoPipelines>,
    cache: Res<PipelineCache>,
    views: Query<(&ViewTarget, &Msaa), With<GameFrameEffects>>,
) {
    if enhancements.as_ref().and_then(|e| gtao_quality(e.ao)).is_none() {
        *pipelines.depth_cache.lock().expect("gtao depth cache") = None;
        return;
    }
    for (target, msaa) in &views {
        let format = target.main_texture_format();
        let multisampled = msaa.samples() > 1;
        let key = (format, multisampled);
        if pipelines.variants.contains_key(&key) {
            continue;
        }
        let layouts = pipelines.layouts(multisampled);
        let shader_defs = vec![ShaderDefVal::Bool("GTAO_MSAA".into(), multisampled)];
        let queue_pass = |label: &'static str,
                          layout: BindGroupLayoutDescriptor,
                          entry: &'static str,
                          target_format: TextureFormat| {
            cache.queue_render_pipeline(RenderPipelineDescriptor {
                label: Some(label.into()),
                layout: vec![layout],
                vertex: pipelines.vertex.clone(),
                fragment: Some(FragmentState {
                    shader: pipelines.shader.clone(),
                    shader_defs: shader_defs.clone(),
                    entry_point: Some(entry.into()),
                    targets: vec![Some(ColorTargetState {
                        format: target_format,
                        blend: None,
                        write_mask: ColorWrites::ALL,
                    })],
                    ..default()
                }),
                ..default()
            })
        };
        let ids = GtaoPipelineIds {
            trace: queue_pass("dao_gtao_trace", layouts.trace.clone(), "gtao_trace", GTAO_FORMAT),
            blur_h: queue_pass("dao_gtao_blur_h", layouts.blur_h.clone(), "gtao_blur_h", GTAO_FORMAT),
            composite: queue_pass(
                "dao_gtao_composite",
                layouts.composite.clone(),
                "gtao_blur_v_composite",
                format,
            ),
        };
        pipelines.variants.insert(key, ids);
    }
}

fn create_scratch_target(device: &RenderDevice, size: Extent3d, label: &'static str) -> ScratchTarget {
    let texture = device.create_texture(&TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: GTAO_FORMAT,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&TextureViewDescriptor::default());
    ScratchTarget {
        _texture: texture,
        view,
    }
}

fn prepare_gtao_resources(
    enhancements: Option<Res<GraphicsEnhancements>>,
    sun: Option<Res<ExtractedSunDir>>,
    practicals: Option<Res<crate::render::practical_lights::ExtractedPracticalLights>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut scratch: ResMut<GtaoScratch>,
    views: Query<(&ViewTarget, &ExtractedView), With<GameFrameEffects>>,
) {
    let Some(quality) = enhancements.as_ref().and_then(|e| gtao_quality(e.ao)) else {
        scratch.targets.release();
        return;
    };
    let Some((target, view)) = views.iter().next() else {
        scratch.targets.release();
        return;
    };
    let size = target.main_texture().size();
    let scratch_size = crate::render::post_scratch_extent(size);
    scratch.targets.sync(Some(scratch_size), |extent, label| {
        create_scratch_target(&device, extent, label)
    });
    let to_sun_world = sun.as_deref().and_then(|s| s.to_sun_world);
    let level_fog = sun.as_deref().map_or_else(SceneFogRow::default, |s| s.level_fog);
    let practical_slice = practicals.as_deref().map_or(&[][..], |p| p.lights.as_slice());
    scratch.uniform.set(gtao_uniform_with_lights(
        view.clip_from_view,
        view.world_from_view.to_matrix(),
        to_sun_world,
        practical_slice,
        level_fog,
        quality,
        size,
        view.viewport,
    ));
    scratch.uniform.write_buffer(&device, &queue);
}

type GtaoView<'w, 's> =
    ViewQuery<'w, 's, (&'static ViewTarget, &'static ViewDepthStencilTexture), With<GameFrameEffects>>;

#[derive(Default)]
pub(crate) struct GtaoBindGroups {
    trace: CachedBindGroup<(bool, TextureViewId, BufferId, TextureViewId)>,
    blur_h: CachedBindGroup<(bool, TextureViewId, BufferId, TextureViewId)>,
    composite: CachedBindGroup<(bool, TextureViewId, BufferId, TextureViewId, TextureViewId)>,
}

impl GtaoBindGroups {
    fn clear(&mut self) {
        self.trace.clear();
        self.blur_h.clear();
        self.composite.clear();
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn gtao_pass(
    view: GtaoView,
    enhancements: Option<Res<GraphicsEnhancements>>,
    pipelines: Res<GtaoPipelines>,
    scratch: Res<GtaoScratch>,
    cache: Res<PipelineCache>,
    mut bind_groups: Local<GtaoBindGroups>,
    mut ctx: RenderContext,
) {
    if enhancements.as_ref().and_then(|e| gtao_quality(e.ao)).is_none() {
        bind_groups.clear();
        return;
    }
    let (target, depth) = view.into_inner();
    let depth_tex = depth.texture();
    if !depth_tex.usage().contains(TextureUsages::TEXTURE_BINDING) {
        return;
    }
    let multisampled = depth_tex.sample_count() > 1;
    let Some(ids) = pipelines.variants.get(&(target.main_texture_format(), multisampled)) else {
        return;
    };
    let (Some(trace_pipe), Some(blur_h_pipe), Some(composite_pipe)) = (
        cache.get_render_pipeline(ids.trace),
        cache.get_render_pipeline(ids.blur_h),
        cache.get_render_pipeline(ids.composite),
    ) else {
        return;
    };
    let (Some(ao_a), Some(ao_b), Some(uniform_binding), Some(uniform_id)) = (
        scratch.targets.ao_a.as_ref(),
        scratch.targets.ao_b.as_ref(),
        scratch.uniform.binding(),
        scratch.uniform.buffer().map(Buffer::id),
    ) else {
        return;
    };

    let depth_view = {
        let mut guard = pipelines.depth_cache.lock().expect("gtao depth cache");
        let id = depth_tex.id();
        if !guard.as_ref().is_some_and(|(cached_id, _)| *cached_id == id) {
            let created = depth_tex.create_view(&TextureViewDescriptor {
                label: Some("dao_gtao_depth"),
                aspect: TextureAspect::DepthOnly,
                ..default()
            });
            *guard = Some((id, created));
        }
        guard.as_ref().expect("gtao depth view cached").1.clone()
    };

    let layouts = pipelines.layouts(multisampled);
    let device = ctx.render_device();
    let post = target.post_process_write();
    let depth_id = depth_view.id();
    let source_id = post.source.id();
    let bgs = &mut *bind_groups;

    let trace_bg = bgs
        .trace
        .get_or_create((multisampled, depth_id, uniform_id, source_id), || {
            device.create_bind_group(
                "dao_gtao_trace_bg",
                &cache.get_bind_group_layout(&layouts.trace),
                &BindGroupEntries::with_indices((
                    (0, &depth_view),
                    (1, uniform_binding.clone()),
                    (3, &pipelines.linear_sampler),
                    (4, post.source),
                )),
            )
        });
    let blur_h_bg = bgs
        .blur_h
        .get_or_create((multisampled, depth_id, uniform_id, ao_a.view.id()), || {
            device.create_bind_group(
                "dao_gtao_blur_h_bg",
                &cache.get_bind_group_layout(&layouts.blur_h),
                &BindGroupEntries::sequential((&depth_view, uniform_binding.clone(), &ao_a.view)),
            )
        });
    let composite_bg =
        bgs.composite
            .get_or_create((multisampled, depth_id, uniform_id, ao_b.view.id(), source_id), || {
                device.create_bind_group(
                    "dao_gtao_composite_bg",
                    &cache.get_bind_group_layout(&layouts.composite),
                    &BindGroupEntries::sequential((
                        &depth_view,
                        uniform_binding,
                        &ao_b.view,
                        &pipelines.linear_sampler,
                        post.source,
                    )),
                )
            });

    let encoder = ctx.command_encoder();

    {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("dao_gtao_trace"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &ao_a.view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(default()),
                    store: StoreOp::Store,
                },
            })],
            ..default()
        });
        pass.set_pipeline(trace_pipe);
        pass.set_bind_group(0, trace_bg, &[]);
        pass.draw(0..3, 0..1);
    }

    {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("dao_gtao_blur_h"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &ao_b.view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(default()),
                    store: StoreOp::Store,
                },
            })],
            ..default()
        });
        pass.set_pipeline(blur_h_pipe);
        pass.set_bind_group(0, blur_h_bg, &[]);
        pass.draw(0..3, 0..1);
    }

    {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("dao_gtao_composite"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: post.destination,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(default()),
                    store: StoreOp::Store,
                },
            })],
            ..default()
        });
        pass.set_pipeline(composite_pipe);
        pass.set_bind_group(0, composite_bg, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::camera::CameraProjection;

    const TEST_SIZE: Extent3d = Extent3d {
        width: 1280,
        height: 720,
        depth_or_array_layers: 1,
    };

    #[test]
    fn gtao_uniform_reconstructs_exact_view_depth() {
        let proj = PerspectiveProjection {
            fov: std::f32::consts::FRAC_PI_3,
            aspect_ratio: 16.0 / 9.0,
            near: 0.1,
            far: 500.0,
            ..default()
        };
        let clip_from_view = proj.get_clip_from_view();
        let quality = gtao_quality(AoMode::Medium).expect("medium quality");
        let u = gtao_uniform(
            clip_from_view,
            Mat4::IDENTITY,
            None,
            SceneFogRow::default(),
            quality,
            TEST_SIZE,
        );
        for z in [0.25_f32, 1.5, 8.0, 25.0, 55.0] {
            let view_pos = Vec4::new(0.0, 0.0, -z, 1.0);
            let clip = clip_from_view * view_pos;
            let ndc_z = clip.z / clip.w;
            let recovered = u.lens_proj.w / (ndc_z + u.lens_proj.z);
            assert!(
                (recovered - z).abs() < 1e-4 * z,
                "z={z}: ndc_z={ndc_z}, recovered={recovered}"
            );
        }
        // Check screen edge X/Y reconstruction at uv = (1, 0) -> (+lens_x/2 * z, +lens_y/2 * z).
        let half_y = (proj.fov * 0.5).tan();
        let half_x = half_y * proj.aspect_ratio;
        assert!((u.lens_proj.x * 0.5 - half_x).abs() < 1e-5);
        assert!((u.lens_proj.y * 0.5 - half_y).abs() < 1e-5);
        assert_eq!(u.sun_view_dir, Vec4::ZERO);
    }

    #[test]
    fn extract_to_sun_world_converts_dao_z_up_travel_dir_and_handles_indoors() {
        // Indoor room level: sun is None.
        let indoor = AreaLook::default();
        assert_eq!(extract_to_sun_world(&indoor), None);

        // Black sun color disables outdoor contact shadows.
        let black_sun = AreaLook {
            sun: Some((Vec3::NEG_Z, Vec3::ZERO)),
            ..default()
        };
        assert_eq!(extract_to_sun_world(&black_sun), None);

        // Degenerate zero direction disables outdoor contact shadows.
        let zero_dir = AreaLook {
            sun: Some((Vec3::ZERO, Vec3::ONE)),
            ..default()
        };
        assert_eq!(extract_to_sun_world(&zero_dir), None);

        // Overhead DAO sun: light travels straight down (-Z in DAO) -> toward sun is +Y in Bevy.
        let overhead = AreaLook {
            sun: Some((Vec3::new(0.0, 0.0, -1.0), Vec3::splat(0.8))),
            ..default()
        };
        let to_sun = extract_to_sun_world(&overhead).expect("overhead sun");
        assert!(to_sun.abs_diff_eq(Vec3::Y, 1e-5), "got {to_sun}");

        // Angled DAO sun: light travels along (1, 2, -2) in DAO Z-up -> toward sun is (-1, -2, +2)
        // in DAO, which maps via to_bevy(x, y, z) = (x, z, -y) to (-1, +2, +2) normalized in Bevy.
        let angled = AreaLook {
            sun: Some((Vec3::new(1.0, 2.0, -2.0), Vec3::new(0.9, 0.85, 0.7))),
            ..default()
        };
        let to_sun = extract_to_sun_world(&angled).expect("angled sun");
        let expected = Vec3::new(-1.0, 2.0, 2.0).normalize();
        assert!(to_sun.abs_diff_eq(expected, 1e-5), "got {to_sun}, expected {expected}");
    }

    #[test]
    fn sun_view_dir_transforms_to_gtao_plus_z_forward_view_space() {
        // Indoors: w == 0.0.
        assert_eq!(sun_view_dir(Mat4::IDENTITY, None), Vec4::ZERO);

        // Identity camera looks along Bevy -Z, which is GTAO +Z.
        let overhead = sun_view_dir(Mat4::IDENTITY, Some(Vec3::Y));
        assert!(overhead.truncate().abs_diff_eq(Vec3::Y, 1e-5));
        assert_eq!(overhead.w, 1.0);

        let ahead = sun_view_dir(Mat4::IDENTITY, Some(Vec3::NEG_Z));
        assert!(ahead.truncate().abs_diff_eq(Vec3::Z, 1e-5), "got {ahead}");
        assert_eq!(ahead.w, 1.0);

        let behind = sun_view_dir(Mat4::IDENTITY, Some(Vec3::Z));
        assert!(behind.truncate().abs_diff_eq(Vec3::NEG_Z, 1e-5), "got {behind}");
        assert_eq!(behind.w, 1.0);

        // Camera pitched downward toward the origin: overhead world +Y leans slightly toward camera (-Z in GTAO).
        let cam = Transform::from_xyz(0.0, 2.0, 10.0).looking_at(Vec3::ZERO, Vec3::Y);
        let pitched = sun_view_dir(cam.to_matrix(), Some(Vec3::Y));
        assert_eq!(pitched.w, 1.0);
        assert!((pitched.truncate().length() - 1.0).abs() < 1e-5);
        assert!(pitched.x.abs() < 1e-5);
        assert!(pitched.y > 0.9, "expected strong +Y, got {pitched}");
        assert!(pitched.z < -0.1, "expected slight -Z toward camera, got {pitched}");
    }

    #[test]
    fn ao_mode_scales_ao_contact_shadows_and_bounce_monotonically() {
        assert_eq!(gtao_quality(AoMode::Off), None);

        let low = gtao_quality(AoMode::Low).expect("low");
        let med = gtao_quality(AoMode::Medium).expect("medium");
        let high = gtao_quality(AoMode::High).expect("high");

        assert!(low.ao_strength < med.ao_strength && med.ao_strength < high.ao_strength);
        assert!(low.ao_radius < med.ao_radius && med.ao_radius < high.ao_radius);
        assert!(low.contact_strength < med.contact_strength && med.contact_strength < high.contact_strength);
        assert!(low.contact_range < med.contact_range && med.contact_range < high.contact_range);
        assert!(low.bounce_strength < med.bounce_strength && med.bounce_strength < high.bounce_strength);

        // Keep contact shadows natural (never pitch black) and indirect bounce tasteful.
        assert!(low.contact_strength >= 0.20 && high.contact_strength <= 0.60);
        assert!(low.bounce_strength >= 0.10 && high.bounce_strength <= 0.25);

        let proj = PerspectiveProjection::default().get_clip_from_view();
        let fog = SceneFogRow::of(Some((Vec3::new(0.2, 0.25, 0.35), 0.04, 0.85)));
        let u = gtao_uniform(proj, Mat4::IDENTITY, Some(Vec3::Y), fog, high, TEST_SIZE);
        assert_eq!(u.params.x, high.ao_strength);
        assert_eq!(u.params.y, high.ao_radius);
        assert_eq!(
            u.lighting,
            Vec4::new(high.contact_strength, high.contact_range, high.bounce_strength, 0.0)
        );
        assert_eq!(u.sun_view_dir.w, 1.0);
        assert_eq!(u.fog_colour, fog.colour);
        assert_eq!(u.fog_params, fog.params);
    }

    #[test]
    fn gtao_scratch_releases_on_disable_and_reallocates_across_resize_and_reenable() {
        use std::cell::Cell;
        use std::rc::Rc;

        struct FakeTarget {
            size: Extent3d,
            label: &'static str,
            live: Rc<Cell<usize>>,
        }

        impl Drop for FakeTarget {
            fn drop(&mut self) {
                self.live.set(self.live.get() - 1);
            }
        }

        let live = Rc::new(Cell::new(0usize));
        let created = Cell::new(0usize);
        let make = |size: Extent3d, label: &'static str| {
            created.set(created.get() + 1);
            live.set(live.get() + 1);
            FakeTarget {
                size,
                label,
                live: Rc::clone(&live),
            }
        };

        let hd = Extent3d {
            width: 1920,
            height: 1080,
            depth_or_array_layers: 1,
        };
        let uhd = Extent3d {
            width: 3840,
            height: 2160,
            depth_or_array_layers: 1,
        };

        let mut scratch = ScratchTargets::<FakeTarget>::default();

        // Starting disabled allocates nothing.
        scratch.sync(None, make);
        assert_eq!(live.get(), 0);
        assert_eq!(created.get(), 0);

        // Enable AO at 1080p -> allocates both scratch targets.
        scratch.sync(Some(hd), make);
        assert_eq!(live.get(), 2);
        assert_eq!(created.get(), 2);
        assert_eq!(scratch.size, Some(hd));
        assert_eq!(scratch.ao_a.as_ref().unwrap().label, "dao_gtao_a");
        assert_eq!(scratch.ao_b.as_ref().unwrap().label, "dao_gtao_b");

        // Steady frame at same resolution reuses both targets with zero reallocations.
        scratch.sync(Some(hd), make);
        assert_eq!(live.get(), 2);
        assert_eq!(created.get(), 2);

        // Disable AO -> immediately releases both textures and clears cached size.
        scratch.sync(None, make);
        assert_eq!(live.get(), 0);
        assert_eq!(scratch.size, None);
        assert!(scratch.ao_a.is_none() && scratch.ao_b.is_none());

        // Viewport resizes to 4K while AO stays disabled -> remains released.
        scratch.sync(None, make);
        assert_eq!(live.get(), 0);
        assert_eq!(created.get(), 2);

        // Re-enable AO at 4K -> cleanly allocates two fresh 4K targets.
        scratch.sync(Some(uhd), make);
        assert_eq!(live.get(), 2);
        assert_eq!(created.get(), 4);
        assert_eq!(scratch.size, Some(uhd));
        assert_eq!(scratch.ao_a.as_ref().unwrap().size, uhd);
        assert_eq!(scratch.ao_b.as_ref().unwrap().size, uhd);

        // Disable then re-enable at the same 4K resolution -> cleanly reallocates.
        scratch.sync(None, make);
        assert_eq!(live.get(), 0);
        scratch.sync(Some(uhd), make);
        assert_eq!(live.get(), 2);
        assert_eq!(created.get(), 6);
    }

    #[test]
    fn gtao_shader_validates_for_single_and_msaa_depth() {
        use bevy::shader::{ShaderCache, ShaderCacheSource};

        let mut cache = ShaderCache::new((), |_, source, _| match source {
            ShaderCacheSource::Wgsl(wgsl) => Ok(wgsl),
            _ => panic!("expected WGSL"),
        });
        let mut shaders = Assets::<Shader>::default();
        let fullscreen = Shader::from_wesl(
            r#"struct FullscreenVertexOutput {
                @builtin(position) position: vec4<f32>,
                @location(0) uv: vec2<f32>,
            };"#,
            "embedded://bevy_core_pipeline/fullscreen_vertex_shader.wesl",
        );
        cache.set_shader(shaders.add(fullscreen.clone()).id(), fullscreen);

        let common = Shader::from_wesl(
            include_str!("shaders/dao_common.wesl"),
            "embedded://paragon_engine/render/shaders/dao_common.wesl",
        );
        cache.set_shader(shaders.add(common.clone()).id(), common);

        let gtao = Shader::from_wesl(
            include_str!("shaders/dao_gtao.wesl"),
            "embedded://paragon_engine/render/shaders/dao_gtao.wesl",
        );
        let gtao_id = shaders.add(gtao.clone()).id();
        cache.set_shader(gtao_id, gtao);

        for msaa in [false, true] {
            let wgsl = cache
                .get(0, gtao_id, &[ShaderDefVal::Bool("GTAO_MSAA".into(), msaa)])
                .unwrap();
            let module = naga::front::wgsl::parse_str(&wgsl)
                .unwrap_or_else(|err| panic!("msaa={msaa}:\n{}", err.emit_to_string(&wgsl)));
            let info =
                naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
                    .validate(&module)
                    .unwrap();

            let spirv = naga::back::spv::write_vec(&module, &info, &naga::back::spv::Options::default(), None).unwrap();
            assert_eq!(spirv[0], 0x0723_0203);

            let (_, translation) = naga::back::msl::write_string(
                &module,
                &info,
                &naga::back::msl::Options::default(),
                &Default::default(),
            )
            .unwrap();
            assert_eq!(translation.entry_point_names.len(), 3);
            assert!(translation.entry_point_names.iter().all(Result::is_ok));
        }
    }

    #[test]
    fn gtao_uniform_uses_full_res_up_to_1080p_and_half_res_above_1080p() {
        let proj = PerspectiveProjection::default().get_clip_from_view();
        let quality = gtao_quality(AoMode::Medium).expect("medium quality");

        let hd = Extent3d {
            width: 1920,
            height: 1080,
            depth_or_array_layers: 1,
        };
        let u_hd = gtao_uniform(proj, Mat4::IDENTITY, None, SceneFogRow::default(), quality, hd);
        assert!((u_hd.params.z - 1.0 / 1920.0).abs() < 1e-7);
        assert!((u_hd.params.w - 1.0 / 1080.0).abs() < 1e-7);

        let qhd = Extent3d {
            width: 2560,
            height: 1440,
            depth_or_array_layers: 1,
        };
        let u_qhd = gtao_uniform(proj, Mat4::IDENTITY, None, SceneFogRow::default(), quality, qhd);
        assert!((u_qhd.params.z - 1.0 / 1280.0).abs() < 1e-7);
        assert!((u_qhd.params.w - 1.0 / 720.0).abs() < 1e-7);

        let uhd = Extent3d {
            width: 3840,
            height: 2160,
            depth_or_array_layers: 1,
        };
        let u_uhd = gtao_uniform(proj, Mat4::IDENTITY, None, SceneFogRow::default(), quality, uhd);
        assert!((u_uhd.params.z - 1.0 / 1920.0).abs() < 1e-7);
        assert!((u_uhd.params.w - 1.0 / 1080.0).abs() < 1e-7);

        let odd_hi = Extent3d {
            width: 2561,
            height: 1441,
            depth_or_array_layers: 1,
        };
        let u_odd = gtao_uniform(proj, Mat4::IDENTITY, None, SceneFogRow::default(), quality, odd_hi);
        assert!((u_odd.params.z - 1.0 / 1281.0).abs() < 1e-7);
        assert!((u_odd.params.w - 1.0 / 721.0).abs() < 1e-7);
    }
}
