//! Native Ground-Truth Ambient Occlusion (XeGTAO) with screen-space sun contact shadows,
//! subtle color-tinted indirect bounce, and depth-pyramid prefiltering, running in `Core3d` before bloom.
//!
//! Ported from DAOElgaraShaders (`occlusion.hlsl` + `occlusion_blur.hlsl`) to Bevy's reverse-Z depth
//! buffer and linear HDR `ViewTarget`, upgraded with:
//! - **XeGTAO Depth Pyramid Prefilter (`R32Float`, up to 4 mips) + Half-Res Bounce Color:**
//!   Resolves MSAA depth once into a compact single-sample linear-depth mipchain and pre-clamps
//!   indirect bounce radiance at scratch resolution so horizon marching and separable bilateral
//!   blurring stay L1-cache-hot without ever thrashing the full-res MSAA depth buffer.
//! - **Screen-Space Contact Shadows (Micro-Shadows)** along the outdoor sun direction or dominant
//!   nearby indoor/night practical light, grounding boots, armor creases, weapons, and foliage.
//! - **Subtle Color-Tinted Indirect Bounce (Lightweight SSGI)** gathered alongside the XeGTAO horizon
//!   rays into an `Rgba16Float` bilateral-filtered buffer so torches, fire, lava, stained glass, and
//!   sunlit grass gently bleed natural color bounce into nearby crevices without washing out DAO's mood.
//! - **Separable Half-Res Bilateral Blur + 2x2 Joint Bilateral Full-Res Upsample:** Replaces heavy
//!   full-Retina multi-tap depth loops with a single MSAA depth fetch + 4-tap depth-aware upsample.
//!
//! Unlike Bevy's built-in `ScreenSpaceAmbientOcclusion`, this pass works with every MSAA sample count
//! (`@if(GTAO_MSAA)`), requires no `NormalPrepass`, skips completely at zero cost when `AoMode::Off`,
//! and preserves DAO's fog veil and bright HDR emissives.

use super::ray_scene::RayScene;
use crate::render::enhancements::{AoMode, GraphicsEnhancements};
use crate::render::frame::GameFrameEffects;
use crate::render::material::scene_fog::{FogScene, SceneFogRow, SceneFogs};
use crate::render::pre_render::{
    AttachmentLoad, CachedBindGroup, CachedDepthView, GpuPassTimer, ScratchTarget, draw_fullscreen_scissored_timed,
    effective_viewport, fullscreen_pipeline, lens_proj, viewport_uv,
};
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
    ColorTargetState, Extent3d, FilterMode, FragmentState, LoadOp, Operations, PipelineCache,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, Sampler, SamplerBindingType,
    SamplerDescriptor, ShaderStages, ShaderType, StoreOp, Texture, TextureDescriptor, TextureDimension, TextureFormat,
    TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor, TextureViewId, UniformBuffer,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::view::{ExtractedView, Msaa, ViewDepthStencilTexture, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use std::collections::HashMap;

/// `Rgba16Float` intermediate format: `.rgb` = subtle indirect color bounce, `.a` = AO Ãƒâ€” contact shadow visibility.
const GTAO_FORMAT: TextureFormat = TextureFormat::Rgba16Float;

/// Compact single-sample linear view-space depth format (`R32Float` for exact normal reconstruction via `textureLoad`).
const GTAO_DEPTH_FORMAT: TextureFormat = TextureFormat::R32Float;

/// Maximum mip levels in the prefiltered linear-depth pyramid (`mip 0..3`).
const GTAO_DEPTH_MAX_MIPS: u32 = 4;

/// Computes the valid mip level count (`1..=4`) for a prefiltered depth pyramid of `size`.
pub(crate) fn depth_mip_count(size: Extent3d) -> u32 {
    let max_dim = size.width.max(size.height).max(1);
    (u32::BITS - max_dim.leading_zeros()).clamp(1, GTAO_DEPTH_MAX_MIPS)
}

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
    pub(crate) rays: u32,
}

/// Returns the combined GTAO + contact shadow + indirect bounce parameters for `mode`, or `None` when disabled.
pub(crate) fn gtao_quality(mode: AoMode) -> Option<GtaoQuality> {
    let (ao_strength, ao_radius) = mode.params()?;
    let (contact_strength, contact_range, bounce_strength, rays) = match mode {
        AoMode::Off => return None,
        AoMode::Low => (0.25, 0.42, 0.12, 2),
        AoMode::Medium => (0.42, 0.52, 0.17, 4),
        AoMode::High => (0.55, 0.62, 0.22, 8),
    };
    Some(GtaoQuality {
        ao_strength,
        ao_radius,
        contact_strength,
        contact_range,
        bounce_strength,
        rays,
    })
}

/// Outdoor sun direction (unit vector pointing *toward* the sun in Bevy Y-up world space) and
/// active level fog, extracted for screen-space contact shadows and fog-preserving AO compositing.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ExtractedSunDir {
    pub(crate) to_sun_world: Option<Vec3>,
    pub(crate) sun_color: Vec3,
    pub(crate) level_fog: SceneFogRow,
}

/// Extracts a unit vector pointing *toward* the outdoor sun in Bevy world space (Y-up) from
/// [`AreaLook::sun`] (which stores light travel direction in DAO Z-up space and authored RGB color).
/// Returns `None` indoors (`sun == None`), when the sun color is black, or when the direction is degenerate.
pub(crate) fn extract_to_sun_world(look: &AreaLook) -> Option<Vec3> {
    let (direction, _) = look.outdoor_sun()?;
    Some(crate::coords::to_bevy(-direction).normalize())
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
        let luma = crate::render::frame_space::luminance(light.color.max(Vec3::ZERO));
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
    /// `(contact_strength, contact_range_meters, bounce_strength, rays)`.
    pub(crate) lighting: Vec4,
    /// Active level fog colour (sanitized authored RGB) and squared fog intensity in `w` (`SceneFogRow::colour`).
    pub(crate) fog_colour: Vec4,
    /// Active level fog parameters: `x = 1.0 - cap`, `y = 1.0` when fog is active (`SceneFogRow::params`).
    pub(crate) fog_params: Vec4,
    pub(crate) world_from_gtao: Mat4,
    /// Bounce count and sun radiance.
    pub(crate) path: Vec4,
    /// Samples per working pixel, BVH node count, and number of active local lights.
    pub(crate) gi: Vec4,
    /// Projection jitter in viewport UVs, matching Bevy's main pass.
    pub(crate) jitter_uv: Vec4,
    /// Current view to prior view, previous jitter and valid-history flag.
    previous_view: Mat4,
    pub(super) history: Vec4,
    // Count, aperture samples, shaft integration steps, scattering strength.
    window_params: Vec4,
    // Alternating world position/scale and direction/radiance.
    windows: [Vec4; 32],
    study: Vec4,
    transport: Vec4,
    area_fill: Vec4,
    figure_fill: Vec4,
}

fn set_windows(params: &mut GtaoUniform, windows: &[(Vec3, Vec3, f32)], rays: u32) {
    // Calibrated in linear HDR with the level fog and exposure still active.
    const SCATTERING: f32 = 0.30;
    const RADIANCE: f32 = 0.50;
    let mut sources = windows.to_vec();
    let eye = params.world_from_gtao.w_axis.truncate();
    if sources.len() > 16 {
        sources.sort_by(|a, b| a.0.distance_squared(eye).total_cmp(&b.0.distance_squared(eye)));
        sources.truncate(16);
    }
    // Inherit the existing RT quality. No separate daylight settings.
    params.window_params = Vec4::new(
        sources.len() as f32,
        (rays / 2).max(1) as f32,
        rays.max(3) as f32,
        SCATTERING,
    );
    for (rows, (pos, axis, scale)) in params.windows.chunks_exact_mut(2).zip(sources) {
        rows[0] = pos.extend(scale);
        rows[1] = axis.extend(RADIANCE);
    }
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
    let scratch_size = crate::render::post_scratch_extent(size);
    let inv_w = 1.0 / (scratch_size.width.max(1) as f32);
    let inv_h = 1.0 / (scratch_size.height.max(1) as f32);
    GtaoUniform {
        lens_proj: lens_proj(clip_from_view),
        viewport: viewport_uv(viewport, size),
        params: Vec4::new(quality.ao_strength, quality.ao_radius, inv_w, inv_h),
        sun_view_dir: sun_view_dir(world_from_view, to_sun_world),
        point_view_pos: indoor_point_view_pos(world_from_view, to_sun_world, practicals),
        lighting: Vec4::new(
            quality.contact_strength,
            quality.contact_range,
            quality.bounce_strength,
            quality.rays as f32,
        ),
        fog_colour: level_fog.colour,
        fog_params: level_fog.params,
        path: Vec4::ZERO,
        gi: Vec4::ZERO,
        jitter_uv: Vec4::ZERO,
        previous_view: Mat4::IDENTITY,
        history: Vec4::ZERO,
        window_params: Vec4::ZERO,
        windows: [Vec4::ZERO; 32],
        study: Vec4::ZERO,
        transport: Vec4::ZERO,
        area_fill: Vec4::ZERO,
        figure_fill: Vec4::ZERO,

        world_from_gtao: world_from_view * Mat4::from_scale(Vec3::new(1., 1., -1.)),
    }
}

/// Registers the 3-pass MSAA-compatible XeGTAO + contact shadow + indirect bounce post-process
/// in `Core3d` before HDR bloom.
pub struct GtaoPlugin;

/// Packed receiver alpha is only valid between the opaque and transparent draws.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct OpaqueTransport;

impl Plugin for GtaoPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/dao_gtao.wesl");
        embedded_asset!(app, "shaders/dao_ray_lighting.wesl");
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
                    prepare_relighting
                        .in_set(RenderSystems::PrepareBindGroups)
                        .after(prepare_gtao_pipelines),
                ),
            );
        if lighting_study().x >= 8. {
            use bevy::core_pipeline::core_3d::{main_opaque_pass_3d, main_transparent_pass_3d};
            render_app.add_systems(Core3d, (
                gtao_pass.in_set(OpaqueTransport)
                    .after(main_opaque_pass_3d)
                    .before(main_transparent_pass_3d)
                    .in_set(Core3dSystems::MainPass),
                resolve_transparent_water
                    .after(main_transparent_pass_3d)
                    .in_set(Core3dSystems::MainPass),
            ));
        } else {
            render_app.add_systems(Core3d, gtao_pass
                .before(crate::render::super_resolution::super_resolution_upscale)
                .in_set(Core3dSystems::EarlyPostProcess));
        }
    }
    fn finish(&self, app: &mut App) {
        super::ray_scene::install(app);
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
    let color = look
        .as_deref()
        .and_then(AreaLook::outdoor_sun)
        .map_or(Vec3::ZERO, |(_, rgb)| rgb);
    if target.sun_color != color || target.to_sun_world != next_sun || target.level_fog != next_fog {
        target.sun_color = color;
        target.to_sun_world = next_sun;
        target.level_fog = next_fog;
    }
}

struct GtaoDepthLayouts {
    prefilter: BindGroupLayoutDescriptor,
    composite: BindGroupLayoutDescriptor,
}

struct GtaoSharedLayouts {
    depth_mip: BindGroupLayoutDescriptor,
    trace: BindGroupLayoutDescriptor,
    blur: BindGroupLayoutDescriptor,
}

#[derive(Clone, Copy)]
struct GtaoSharedPipelines {
    depth_mip: CachedRenderPipelineId,
    trace: CachedRenderPipelineId,
    blur_h: CachedRenderPipelineId,
    blur_v: CachedRenderPipelineId,
}

#[derive(Clone, Copy)]
struct GtaoViewPipelines {
    prefilter: CachedRenderPipelineId,
    composite: CachedRenderPipelineId,
}

#[derive(Resource)]
pub(crate) struct GtaoPipelines {
    single: GtaoDepthLayouts,
    msaa: GtaoDepthLayouts,
    shared: GtaoSharedLayouts,
    ray: Option<(
        BindGroupLayoutDescriptor,
        CachedRenderPipelineId,
        CachedRenderPipelineId,
    )>,
    shared_pipelines: Option<GtaoSharedPipelines>,
    linear_sampler: Sampler,
    shader: Handle<Shader>,
    vertex: bevy::render::render_resource::VertexState,
    variants: HashMap<(TextureFormat, bool), GtaoViewPipelines>,
}

impl GtaoPipelines {
    fn depth_layouts(&self, msaa: bool) -> &GtaoDepthLayouts {
        if msaa { &self.msaa } else { &self.single }
    }
}

struct DepthMipChain {
    _texture: Texture,
    full_view: TextureView,
    mip_views: Vec<TextureView>,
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

    fn sync(&mut self, desired_size: Option<Extent3d>, mut create: impl FnMut(Extent3d, &'static str) -> T) -> bool {
        let Some(size) = desired_size else {
            self.release();
            return false;
        };
        if self.size != Some(size) || self.ao_a.is_none() || self.ao_b.is_none() {
            self.ao_a = Some(create(size, "dao_gtao_a"));
            self.ao_b = Some(create(size, "dao_gtao_b"));
            self.size = Some(size);
            return true;
        }
        false
    }
}

#[derive(Resource, Default)]
pub(crate) struct GtaoScratch {
    targets: ScratchTargets<ScratchTarget>,
    depth_chain: Option<DepthMipChain>,
    bounce: Option<ScratchTarget>,
    history: Option<(ScratchTarget, ScratchTarget)>,
    uniform: UniformBuffer<GtaoUniform>,
    water_uniform: UniformBuffer<GtaoUniform>,
    atlas: Option<Buffer>,
    saved: bool,
    ray_lights: Option<bevy::render::render_resource::RawBufferVec<[f32; 4]>>,
}

impl GtaoScratch {
    fn release_all(&mut self) {
        self.targets.release();
        self.depth_chain = None;
        self.bounce = None;
        self.history = None;
        self.ray_lights = None;
        self.atlas = None;
        self.saved = false;
    }
}

fn make_depth_layouts(
    label_suffix: &str,
    depth: bevy::render::render_resource::BindGroupLayoutEntryBuilder,
) -> GtaoDepthLayouts {
    let float_tex = || texture_2d(TextureSampleType::Float { filterable: true });
    let unfilterable_tex = || texture_2d(TextureSampleType::Float { filterable: false });
    let prefilter = BindGroupLayoutDescriptor::new(
        format!("dao_gtao_prefilter_{label_suffix}"),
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
                unfilterable_tex(),
                unfilterable_tex(),
            ),
        ),
    );
    GtaoDepthLayouts { prefilter, composite }
}

fn make_shared_layouts() -> GtaoSharedLayouts {
    let float_tex = || texture_2d(TextureSampleType::Float { filterable: true });
    let unfilterable_tex = || texture_2d(TextureSampleType::Float { filterable: false });
    let depth_mip = BindGroupLayoutDescriptor::new(
        "dao_gtao_depth_mip",
        &BindGroupLayoutEntries::with_indices(ShaderStages::FRAGMENT, ((5, unfilterable_tex()),)),
    );
    let trace = BindGroupLayoutDescriptor::new(
        "dao_gtao_trace",
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::FRAGMENT,
            (
                (1, uniform_buffer::<GtaoUniform>(false)),
                (3, sampler(SamplerBindingType::Filtering)),
                (4, float_tex()),
                (5, unfilterable_tex()),
            ),
        ),
    );
    let blur = BindGroupLayoutDescriptor::new(
        "dao_gtao_blur",
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::FRAGMENT,
            (
                (1, uniform_buffer::<GtaoUniform>(false)),
                (2, float_tex()),
                (5, unfilterable_tex()),
                (13, float_tex()),
                (14, unfilterable_tex()),
            ),
        ),
    );
    GtaoSharedLayouts { depth_mip, trace, blur }
}

fn init_gtao_pipelines(
    poses: Option<Res<super::ray_dynamic::Poses>>,
    cache: Res<PipelineCache>,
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
    let ray = poses.map(|_| {
        use bevy::render::render_resource::binding_types::{
            acceleration_structure, acceleration_structure_vertex_return, storage_buffer_read_only_sized,
        };
        let fetch = !super::ray_scene::fetch_flags(&device).is_empty();
        let atlas = || texture_2d(TextureSampleType::Float { filterable: true });
        let layout = BindGroupLayoutDescriptor::new(
            "dao_ray_lighting",
            &BindGroupLayoutEntries::with_indices(
                ShaderStages::FRAGMENT,
                (
                    (1, uniform_buffer::<GtaoUniform>(false)),
                    (4, texture_2d(TextureSampleType::Float { filterable: true })),
                    (5, texture_2d(TextureSampleType::Float { filterable: false })),
                    (
                        6,
                        if fetch {
                            acceleration_structure_vertex_return()
                        } else {
                            acceleration_structure()
                        },
                    ),
                    (7, storage_buffer_read_only_sized(false, wgpu::BufferSize::new(32))),
                    (8, atlas()),
                    (9, atlas()),
                    (10, atlas()),
                    (11, atlas()),
                    (12, storage_buffer_read_only_sized(false, wgpu::BufferSize::new(32))),
                    (15, atlas()),
                    (16, storage_buffer_read_only_sized(false, wgpu::BufferSize::new(4))),
                    (17, bevy::render::render_resource::binding_types::storage_buffer_sized(false,wgpu::BufferSize::new(4))),
                    (18, atlas()),
                ),
            ),
        );
        let shader = assets.load("embedded://paragon_engine/render/shaders/dao_ray_lighting.wesl");
        let mut lighting = fullscreen_pipeline(
            "dao_ray_lighting".into(),
            &layout,
            &fullscreen.to_vertex_state(),
            &shader,
            "ray_lighting",
            vec![
                ShaderDefVal::Bool("GTAO_MSAA".into(), false),
                ShaderDefVal::Bool("RAY_FETCH".into(), fetch),
            ],
            GTAO_FORMAT.into(),
        );
        // Reuse the idle horizontal blur target for current-frame direct light.
        lighting
            .fragment
            .as_mut()
            .unwrap()
            .targets
            .push(Some(GTAO_FORMAT.into()));
        let id = cache.queue_render_pipeline(lighting);
        let reflection = cache.queue_render_pipeline(fullscreen_pipeline(
            "dao_water_reflection".into(),
            &layout,
            &fullscreen.to_vertex_state(),
            &shader,
            "water_reflection",
            vec![
                ShaderDefVal::Bool("GTAO_MSAA".into(), false),
                ShaderDefVal::Bool("RAY_FETCH".into(), fetch),
            ],
            GTAO_FORMAT.into(),
        ));
        (layout, id, reflection)
    });
    commands.insert_resource(GtaoPipelines {
        ray,
        single: make_depth_layouts("single", texture_depth_2d()),
        msaa: make_depth_layouts("msaa", texture_depth_2d_multisampled()),
        shared: make_shared_layouts(),
        shared_pipelines: None,
        linear_sampler,
        shader: assets.load("embedded://paragon_engine/render/shaders/dao_gtao.wesl"),
        vertex: fullscreen.to_vertex_state(),
        variants: HashMap::new(),
    });
}

fn prepare_gtao_pipelines(
    enhancements: Option<Res<GraphicsEnhancements>>,
    mut pipelines: ResMut<GtaoPipelines>,
    cache: Res<PipelineCache>,
    views: Query<(&ViewTarget, &Msaa), With<GameFrameEffects>>,
) {
    if enhancements
        .as_ref()
        .and_then(|e| gtao_quality(e.effective_ao()))
        .is_none()
    {
        return;
    }
    if pipelines.shared_pipelines.is_none() {
        let shared_defs = vec![ShaderDefVal::Bool("GTAO_MSAA".into(), false)];
        let queue_shared = |label: &'static str, layout: &BindGroupLayoutDescriptor, entry, target: TextureFormat| {
            cache.queue_render_pipeline(fullscreen_pipeline(
                label.into(),
                layout,
                &pipelines.vertex,
                &pipelines.shader,
                entry,
                shared_defs.clone(),
                target.into(),
            ))
        };
        pipelines.shared_pipelines = Some(GtaoSharedPipelines {
            depth_mip: queue_shared(
                "dao_gtao_depth_mip",
                &pipelines.shared.depth_mip,
                "gtao_depth_mip",
                GTAO_DEPTH_FORMAT,
            ),
            trace: queue_shared("dao_gtao_trace", &pipelines.shared.trace, "gtao_trace", GTAO_FORMAT),
            blur_h: queue_shared("dao_gtao_blur_h", &pipelines.shared.blur, "gtao_blur_h", GTAO_FORMAT),
            blur_v: queue_shared("dao_gtao_blur_v", &pipelines.shared.blur, "gtao_blur_v", GTAO_FORMAT),
        });
    }
    for (target, msaa) in &views {
        let format = target.main_texture_format();
        let multisampled = msaa.samples() > 1;
        let key = (format, multisampled);
        if pipelines.variants.contains_key(&key) {
            continue;
        }
        let layouts = pipelines.depth_layouts(multisampled);
        let shader_defs = vec![ShaderDefVal::Bool("GTAO_MSAA".into(), multisampled)];
        let prefilter = cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some("dao_gtao_prefilter".into()),
            layout: vec![layouts.prefilter.clone()],
            vertex: pipelines.vertex.clone(),
            fragment: Some(FragmentState {
                shader: pipelines.shader.clone(),
                shader_defs: shader_defs.clone(),
                entry_point: Some("gtao_prefilter".into()),
                targets: vec![
                    Some(ColorTargetState::from(GTAO_DEPTH_FORMAT)),
                    Some(ColorTargetState::from(GTAO_FORMAT)),
                ],
                ..default()
            }),
            ..default()
        });
        let composite = cache.queue_render_pipeline(fullscreen_pipeline(
            "dao_gtao_composite".into(),
            &layouts.composite,
            &pipelines.vertex,
            &pipelines.shader,
            "gtao_composite",
            shader_defs,
            format.into(),
        ));
        pipelines
            .variants
            .insert(key, GtaoViewPipelines { prefilter, composite });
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
        usage: TextureUsages::RENDER_ATTACHMENT
            | TextureUsages::TEXTURE_BINDING
            | TextureUsages::COPY_SRC
            | TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&TextureViewDescriptor::default());
    ScratchTarget {
        _texture: texture,
        view,
    }
}

fn history_target(device: &RenderDevice, size: Extent3d, format: TextureFormat) -> ScratchTarget {
    let texture = device.create_texture(&TextureDescriptor {
        label: Some("dao_ray_history"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&TextureViewDescriptor::default());
    ScratchTarget {
        _texture: texture,
        view,
    }
}

fn create_depth_mip_chain(device: &RenderDevice, size: Extent3d) -> DepthMipChain {
    let mip_count = depth_mip_count(size);
    let texture = device.create_texture(&TextureDescriptor {
        label: Some("dao_gtao_linear_depth"),
        size,
        mip_level_count: mip_count,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: GTAO_DEPTH_FORMAT,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let full_view = texture.create_view(&TextureViewDescriptor {
        label: Some("dao_gtao_linear_depth_full"),
        base_mip_level: 0,
        mip_level_count: Some(mip_count),
        ..default()
    });
    let mip_views = (0..mip_count)
        .map(|mip| {
            texture.create_view(&TextureViewDescriptor {
                label: Some("dao_gtao_linear_depth_mip"),
                base_mip_level: mip,
                mip_level_count: Some(1),
                ..default()
            })
        })
        .collect();
    DepthMipChain {
        _texture: texture,
        full_view,
        mip_views,
    }
}

// Process-local study controls. The launcher isolates these from saved game
// options. A normal launch keeps the legacy rendering path byte-for-byte.
fn lighting_study() -> Vec4 {
    static SETTINGS: std::sync::OnceLock<Vec4> = std::sync::OnceLock::new();
    *SETTINGS.get_or_init(|| {
        let read = |key: &str, max: u32| std::env::var(key).ok()
            .and_then(|v| v.parse::<u32>().ok()).filter(|v| *v <= max).unwrap_or(0);
        let mode = read("PARAGON_STUDY",12);
        if mode == 0 { return Vec4::ZERO; }
        let view = read("PARAGON_VIEW",24);
        let omit = read("PARAGON_OMIT",65535);
        let scale = std::env::var("PARAGON_FIT").ok().and_then(|v| v.parse::<f32>().ok())
            .filter(|v| v.is_finite()).unwrap_or(1.).clamp(0.25,2.);
        info!("Lighting study mode={mode} view={view} omit={omit} fit={scale}");
        Vec4::new(mode as f32, view as f32, omit as f32, scale)
    })
}

/// Switch materials and the composite together. During shader warmup or an
/// empty TLAS, retain the normal scene lighting, including on area changes.
fn prepare_relighting(
    enhancements: Option<Res<GraphicsEnhancements>>,
    scene: Option<Res<RayScene>>,
    pipelines: Res<GtaoPipelines>,
    cache: Res<PipelineCache>,
    views: Query<(&ViewTarget, &ViewDepthStencilTexture), With<GameFrameEffects>>,
    buffers: Res<bevy::render::render_asset::RenderAssets<bevy::render::storage::GpuShaderBuffer>>,
    mut scratch: ResMut<GtaoScratch>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut previous: Local<Option<bool>>,
    mut last_frame: Local<Option<(TextureViewId, GtaoUniform)>>,
    water: Option<Res<super::ssr::WaterSsrTarget>>,
) {
    let Some(gpu) = buffers.get(super::material::scene_fog::SCENE_FOG.id()) else {
        return;
    };
    let ready = || -> Option<()> {
        let e = enhancements.as_deref()?;
        if !e.ray_ao || scratch.history.is_none() {
            return None;
        }
        scene.as_deref()?.tlas.as_ref()?;
        scratch.ray_lights.as_ref()?.buffer()?;
        let (target, depth) = views.iter().next()?;
        if !depth.texture().usage().contains(TextureUsages::TEXTURE_BINDING) {
            return None;
        }
        let shared = pipelines.shared_pipelines.as_ref()?;
        let ids = pipelines
            .variants
            .get(&(target.main_texture_format(), depth.texture().sample_count() > 1))?;
        for id in [
            shared.depth_mip,
            shared.trace,
            shared.blur_h,
            shared.blur_v,
            ids.prefilter,
            ids.composite,
            pipelines.ray.as_ref()?.1,
        ] {
            cache.get_render_pipeline(id)?;
        }
        if scratch.uniform.get().path.x >= 1.5 && !e.disable_baked_lighting {
            // Never send packed alpha to a target that cannot resolve it.
            if target.main_texture_format() != GTAO_FORMAT { return None; }
            cache.get_render_pipeline(pipelines.ray.as_ref()?.2)?;
        }
        Some(())
    };
    let tracing = ready().is_some();
    // Keep the composite neutral when ray queries are unavailable or still compiling.
    if !tracing && scratch.uniform.get().window_params.x > 0. {
        let mut params = *scratch.uniform.get();
        params.window_params = Vec4::ZERO;
        scratch.uniform.set(params);
        scratch.uniform.write_buffer(&device, &queue);
    }
    let study = if tracing && scratch.uniform.get().path.x >= 1.5 { lighting_study() } else { Vec4::ZERO };
    let active = tracing
        && enhancements
            .as_deref()
            .is_some_and(|e| e.disable_baked_lighting && e.path_tracing)
        && scratch.uniform.get().path.x >= 1.5 && study.x == 0.;
    // Negative selects UV refinement only in the baked + RT shader path.
    // Restore zero on the first frame without a ready ray pipeline.
    let mode = if active {
        1.0_f32
    } else if tracing && scratch.uniform.get().path.x >= 1.5 {
        // Opaque HDR fragments can pass material data to the reflection resolve.
        // Integer payload shared with the opaque forward shaders.
        -(2. + study.x + 16.*(if study.y<=15. {study.y} else {0.}) + 256.*((study.z as u32 & 511) as f32))
    } else if tracing {
        -1.0
    } else {
        0.0
    };
    if tracing || previous.is_some() {
        queue.write_buffer(&gpu.buffer, SceneFogRow::LEVEL_RELIGHT_OFFSET, &mode.to_le_bytes());
    }
    if tracing && let Some((color, _)) = scratch.history.as_ref() {
        let id = color.view.id();
        let mut params = *scratch.uniform.get();
        params.study = study;
        params.gi.w = f32::from(active);
        params.jitter_uv.z = f32::from(water.is_some_and(|w| w.reflecting));
        static USE_HISTORY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let enabled = *USE_HISTORY.get_or_init(|| std::env::var("PARAGON_RT_HISTORY").as_deref() != Ok("0"));
        if enabled
            && let Some((old_id, old)) = last_frame.take()
            && id == old_id
            && params.viewport == old.viewport
            && params.lens_proj == old.lens_proj
            && params.gi.x == old.gi.x
            && params.gi.w == old.gi.w
            && params.window_params == old.window_params
            && params.windows == old.windows
            && params.jitter_uv.w == old.jitter_uv.w
            && params.path.x == old.path.x
            && params.lighting == old.lighting
        {
            let transform = old.world_from_gtao.inverse() * params.world_from_gtao;
            if transform.z_axis.z > 0.95 && transform.w_axis.truncate().length_squared() < 1.0 {
                params.previous_view = transform;
                params.history = Vec4::new(old.jitter_uv.x, old.jitter_uv.y, 1., 0.);
            }
        }
        if study.x >= 8. {
            static GAINS: std::sync::OnceLock<Vec3> = std::sync::OnceLock::new();
            let gains = *GAINS.get_or_init(|| {
                let read = |name| std::env::var(name).ok().and_then(|x| x.parse::<f32>().ok())
                    .filter(|v| v.is_finite()).unwrap_or(1.).clamp(0.06,8.);
                Vec3::new(read("PARAGON_RED"),read("PARAGON_GREEN"),read("PARAGON_BLUE"))
            });
            params.transport = gains.extend(0.);
            static AREA_FILL: std::sync::OnceLock<Vec4> = std::sync::OnceLock::new();
            params.area_fill = *AREA_FILL.get_or_init(|| {
                let read = |name| std::env::var(name).ok().and_then(|x| x.parse::<f32>().ok())
                    .filter(|v| v.is_finite()).unwrap_or(0.).clamp(0., 2.);
                let fill = Vec4::new(read("PARAGON_FILL_R"), read("PARAGON_FILL_G"),
                    read("PARAGON_FILL_B"), read("PARAGON_AUTHORED_FOG"));
                info!("Transport area fill and authored fog {fill:?}");
                fill
            });
            static FIGURE_FILL: std::sync::OnceLock<Vec4> = std::sync::OnceLock::new();
            params.figure_fill = *FIGURE_FILL.get_or_init(|| {
                let read = |name| std::env::var(name).ok().and_then(|x| x.parse::<f32>().ok())
                    .filter(|v| v.is_finite()).unwrap_or(0.).clamp(0., 2.);
                let fill = Vec4::new(read("PARAGON_FIGURE_R"), read("PARAGON_FIGURE_G"),
                    read("PARAGON_FIGURE_B"), read("PARAGON_GLOSS_RAW"));
                info!("Transport figure fill and raw gloss {fill:?}");
                fill
            });
            // last_frame was consumed above. Keep the sample clock separate from reprojection.
            static CLOCK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let frame = CLOCK.fetch_add(1,std::sync::atomic::Ordering::Relaxed)+1;
            params.transport.w = frame as f32;
            if frame.is_power_of_two() {
                info!("Transport frame={frame} gains={gains:?} paths={}",params.gi.x);
            }
            if frame == 32 && !scratch.saved && matches!(study.x as u32,10|11)
                && let Some(buffer)=scratch.atlas.as_ref()
                && let Some(path)=std::env::var_os("PARAGON_ATLAS")
            {
                // Only the persistent cells belong on disk, never the per-frame reflection plane.
                let len=1u64<<25;
                let gpu=device.wgpu_device();
                let staging=gpu.create_buffer(&wgpu::BufferDescriptor {
                    label:Some("Irradiance readback"), size:len, mapped_at_creation:false,
                    usage:wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                });
                let mut enc=gpu.create_command_encoder(&Default::default());
                enc.copy_buffer_to_buffer(buffer,0,&staging,0,len);
                queue.submit([enc.finish()]);
                let owned=staging.clone();
                staging.slice(..).map_async(wgpu::MapMode::Read,move |status| {
                    if status.is_ok() {
                        let Ok(bytes)=owned.slice(..).get_mapped_range() else {return};
                        if let Ok(mut file)=std::fs::OpenOptions::new().create_new(true).write(true).open(path) {
                            use std::io::Write;
                            if file.write_all(&bytes).is_ok(){ info!("Stored transport atlas {len} bytes"); }
                        }
                    }
                });
                scratch.saved=true;
            }
        }
        if study.x >= 8. && params.jitter_uv.z > 0.5 {
            // The surface mask is cleared by the SSR capture and filled by
            // transparent water. Never sample the previous frame's footprint.
            if study.y == 0. {
                let mut late = params;
                late.jitter_uv.z = 2.;
                scratch.water_uniform.set(late);
                scratch.water_uniform.write_buffer(&device, &queue);
            }
            params.jitter_uv.z = 0.;
        }
        *last_frame = Some((id, params));
        scratch.uniform.set(params);
        scratch.uniform.write_buffer(&device, &queue);
    } else {
        *last_frame = None;
    }
    if previous.unwrap_or(false) != active {
        info!("PARAGON_RT: baked lighting disabled={active}");
    }
    *previous = tracing.then_some(active);
}

fn prepare_gtao_resources(
    enhancements: Option<Res<GraphicsEnhancements>>,
    sun: Option<Res<ExtractedSunDir>>,
    practicals: Option<Res<crate::render::practical_lights::ExtractedPracticalLights>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut scratch: ResMut<GtaoScratch>,
    views: Query<
        (
            &ViewTarget,
            &ExtractedView,
            Option<&bevy::camera::MainPassResolutionOverride>,
            Option<&bevy::render::camera::TemporalJitter>,
        ),
        With<GameFrameEffects>,
    >,
) {
    let Some(quality) = enhancements.as_ref().and_then(|e| gtao_quality(e.effective_ao())) else {
        scratch.release_all();
        return;
    };
    let Some((target, view, resolution_override, jitter)) = views.iter().next() else {
        scratch.release_all();
        return;
    };
    let size = target.main_texture().size();
    let effective_viewport = effective_viewport(view.viewport, resolution_override);
    let scratch_size = crate::render::post_scratch_extent(size);
    let reallocated = scratch.targets.sync(Some(scratch_size), |extent, label| {
        create_scratch_target(&device, extent, label)
    });
    if reallocated || scratch.depth_chain.is_none() || scratch.bounce.is_none() {
        scratch.depth_chain = Some(create_depth_mip_chain(&device, scratch_size));
        scratch.bounce = Some(ScratchTarget::new(
            &device,
            scratch_size,
            GTAO_FORMAT,
            "dao_gtao_bounce",
        ));
    }
    if enhancements.as_ref().is_some_and(|e| e.ray_ao) {
        if reallocated || scratch.history.is_none() {
            scratch.history = Some((
                history_target(&device, scratch_size, GTAO_FORMAT),
                history_target(&device, scratch_size, GTAO_DEPTH_FORMAT),
            ));
        }
    } else {
        scratch.history = None;
    }
    let to_sun_world = sun.as_deref().and_then(|s| s.to_sun_world);
    let level_fog = sun.as_deref().map_or_else(SceneFogRow::default, |s| s.level_fog);
    let practical_slice = practicals.as_deref().map_or(&[][..], |p| p.lights.as_slice());
    let mut params = gtao_uniform_with_lights(
        view.clip_from_view,
        view.world_from_view.to_matrix(),
        to_sun_world,
        practical_slice,
        level_fog,
        quality,
        size,
        effective_viewport,
    );
    // At 2:1 depth_px_for_ao picks the lower-right depth texel. Include
    // its half-pixel centre offset when reconstructing and reprojecting rays.
    let extent = effective_viewport.zw().as_vec2().max(Vec2::ONE);
    let sample_offset = Vec2::new(
        if size.width == 2 * scratch_size.width { 0.5 } else { 0. },
        if size.height == 2 * scratch_size.height {
            0.5
        } else {
            0.
        },
    );
    let jitter_px = jitter.map_or(Vec2::ZERO, |j| j.offset);
    params.jitter_uv = ((jitter_px + sample_offset) / extent).extend(0.).extend(0.);
    if let Some(e) = enhancements.as_deref()
        && e.gi_samples() > 0
        && !super::ray_scene::fetch_flags(&device).is_empty()
    {
        let color = sun
            .as_deref()
            .filter(|_| to_sun_world.is_some())
            .map_or(Vec3::ZERO, |s| s.sun_color);
        params.path = Vec4::new(if e.path_tracing { 2. } else { 1. }, color.x, color.y, color.z);
        params.gi.x = e.gi_samples() as f32;
    }
    if enhancements.as_ref().is_some_and(|e| e.ray_ao) {
        if let Some(p) = practicals.as_deref()
            && !p.windows.is_empty()
        {
            set_windows(&mut params, &p.windows, quality.rays);
        }
        if let Some(light) = sun.as_deref().filter(|_| to_sun_world.is_some()) {
            params.path = Vec4::new(params.path.x, light.sun_color.x, light.sun_color.y, light.sun_color.z);
        }
        let mut lights = practicals.as_deref().map_or_else(Vec::new, |p| p.ray_lights.clone());
        // Negative radius denotes a reconstructed mesh patch. Manager
        // lamps, including their animated effects, always have priority.
        if lighting_study().z as u32 & 64 != 0 {
            lights.retain(|source| source.source_radius >= 0.);
        }
        let settings=lighting_study();
        let lab=settings.x>=8.;
        if lab {
            // Calibrate reconstructed emitters independently of authored
            // lights. The unrestricted reference keeps its original energy.
            if settings.x >= 9. && settings.z as u32 & 8192 == 0 {
                static PATCH_GAIN: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
                let gain = *PATCH_GAIN.get_or_init(|| {
                    std::env::var("PARAGON_PATCH_GAIN").ok()
                        .and_then(|x| x.parse::<f32>().ok()).filter(|x| x.is_finite())
                        .unwrap_or(1.).clamp(0., 1.)
                });
                for light in &mut lights {
                    if light.source_radius < 0. { light.color *= gain; }
                }
            }
            if settings.z as u32 & 512 != 0 { lights.clear(); }
            if settings.z as u32 & 1024 != 0 {params.sun_view_dir.w=0.;}
            if settings.z as u32 & 2048 != 0 {params.window_params=Vec4::ZERO;}
            if matches!(settings.y as i32,19|20) {
                static TICK: std::sync::atomic::AtomicU32=std::sync::atomic::AtomicU32::new(0);
                let t=TICK.fetch_add(1,std::sync::atomic::Ordering::Relaxed) as f32;
                let x=if settings.y==20. {2.2*(t*0.13).sin()} else {0.};
                lights.push(super::practical_lights::PracticalLight{
                    position:params.world_from_gtao.transform_point3(Vec3::new(x,0.,2.)),
                    reach:10.,source_radius:0.16,color:Vec3::new(12.,0.01,4.)});
            }
        }
        if reallocated || scratch.atlas.is_none() {
            let bake=matches!(settings.x as u32,10|11);
            let cells=if bake { 1u64<<25 } else { 0 };
            let len=if settings.x>=9. {
                // Two packed words per scratch pixel. Oversized views fall back to raw rays.
                (cells + 8u64*scratch_size.width as u64*scratch_size.height as u64).min(1<<27)
            } else if settings.x==8. {
                (16u64*size.width as u64*size.height as u64).min(1<<27)
            } else {16};
            let atlas=device.create_buffer(&wgpu::BufferDescriptor{
                label:Some("Transport atlas"),size:len,mapped_at_creation:false,
                usage:wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC});
            if bake && let Some(path)=std::env::var_os("PARAGON_ATLAS")
                && std::fs::metadata(&path).is_ok_and(|m|m.len()==cells)
                && let Ok(bytes)=std::fs::read(path) && bytes.len()==cells as usize {
                queue.write_buffer(&atlas,0,&bytes);
                info!("Reused transport atlas {cells} bytes");
            }
            scratch.atlas=Some(atlas);
        }
        let mut rows = Vec::with_capacity(4 * lights.len());
        super::practical_lights::pack_lights(&mut lights, &mut rows);
        params.gi.y = (rows.len() / 2) as f32;
        params.gi.z = lights.len() as f32;
        let buffer = scratch
            .ray_lights
            .get_or_insert_with(|| bevy::render::render_resource::RawBufferVec::new(wgpu::BufferUsages::STORAGE));
        buffer.clear();
        if rows.is_empty() {
            rows.resize(2, [0.; 4]);
        }
        for row in rows {
            buffer.push(row);
        }
        buffer.write_buffer(&device, &queue);
    }
    #[cfg(windows)]
    {
        params.jitter_uv.w = enhancements.as_ref().map_or(0., |e| e.ray_denoiser as f32);
    }
    scratch.uniform.set(params);
    scratch.uniform.write_buffer(&device, &queue);
}

type GtaoView<'w, 's> = ViewQuery<
    'w,
    's,
    (
        &'static ViewTarget,
        &'static ViewDepthStencilTexture,
        Option<&'static bevy::core_pipeline::prepass::ViewPrepassTextures>,
        Option<&'static bevy::camera::MainPassResolutionOverride>,
    ),
    With<GameFrameEffects>,
>;

#[derive(Default)]
pub(crate) struct GtaoBindGroups {
    depth_cache: CachedDepthView,
    prefilter: CachedBindGroup<(bool, TextureViewId, BufferId, TextureViewId)>,
    depth_mips: [CachedBindGroup<TextureViewId>; (GTAO_DEPTH_MAX_MIPS - 1) as usize],
    trace: CachedBindGroup<(BufferId, TextureViewId, TextureViewId)>,
    blur_h: CachedBindGroup<(BufferId, TextureViewId, TextureViewId, TextureViewId)>,
    blur_v: CachedBindGroup<(BufferId, TextureViewId, TextureViewId, TextureViewId)>,
    composite: CachedBindGroup<(
        bool,
        TextureViewId,
        BufferId,
        TextureViewId,
        TextureViewId,
        TextureViewId,
        TextureViewId,
    )>,
}

impl GtaoBindGroups {
    fn clear(&mut self) {
        self.depth_cache.clear();
        self.prefilter.clear();
        for mip_bg in &mut self.depth_mips {
            mip_bg.clear();
        }
        self.trace.clear();
        self.blur_h.clear();
        self.blur_v.clear();
        self.composite.clear();
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn gtao_pass(
    view: GtaoView,
    scene: Option<Res<RayScene>>,
    dynamic: Option<Res<super::ray_dynamic::Dynamic>>,
    #[cfg(windows)] mut nrd: Local<super::nrd::Denoisers>,
    mut reported: Local<Option<(u32, u32, u32)>>,
    water: Option<Res<super::ssr::WaterSsrTarget>>,
    enhancements: Option<Res<GraphicsEnhancements>>,
    pipelines: Res<GtaoPipelines>,
    scratch: Res<GtaoScratch>,
    cache: Res<PipelineCache>,
    timer: Option<Res<GpuPassTimer>>,
    mut bind_groups: Local<GtaoBindGroups>,
    mut ctx: RenderContext,
) {
    if enhancements
        .as_ref()
        .and_then(|e| gtao_quality(e.effective_ao()))
        .is_none()
    {
        bind_groups.clear();
        return;
    }
    let (target, depth, _prepass, resolution_override) = view.into_inner();
    let multisampled = depth.texture().sample_count() > 1;
    let (Some(shared_ids), Some(view_ids)) = (
        pipelines.shared_pipelines,
        pipelines.variants.get(&(target.main_texture_format(), multisampled)),
    ) else {
        return;
    };
    let (
        Some(prefilter_pipe),
        Some(depth_mip_pipe),
        Some(trace_pipe),
        Some(blur_h_pipe),
        Some(blur_v_pipe),
        Some(composite_pipe),
    ) = (
        cache.get_render_pipeline(view_ids.prefilter),
        cache.get_render_pipeline(shared_ids.depth_mip),
        cache.get_render_pipeline(shared_ids.trace),
        cache.get_render_pipeline(shared_ids.blur_h),
        cache.get_render_pipeline(shared_ids.blur_v),
        cache.get_render_pipeline(view_ids.composite),
    )
    else {
        return;
    };
    let (Some(ao_a), Some(ao_b), Some(depth_chain), Some(bounce), Some(uniform_binding), Some(uniform_id)) = (
        scratch.targets.ao_a.as_ref(),
        scratch.targets.ao_b.as_ref(),
        scratch.depth_chain.as_ref(),
        scratch.bounce.as_ref(),
        scratch.uniform.binding(),
        scratch.uniform.buffer().map(Buffer::id),
    ) else {
        return;
    };
    let Some(depth_mip0) = depth_chain.mip_views.first() else {
        return;
    };

    let bgs = &mut *bind_groups;
    let Some(depth_view) = bgs.depth_cache.get_or_create(depth, "dao_gtao_depth") else {
        return;
    };

    let depth_layouts = pipelines.depth_layouts(multisampled);
    let device = ctx.render_device();
    let post = target.post_process_write();
    let depth_id = depth_view.id();
    let source_id = post.source.id();
    let depth_mip0_id = depth_mip0.id();

    let prefilter_bg = bgs
        .prefilter
        .get_or_create((multisampled, depth_id, uniform_id, source_id), || {
            device.create_bind_group(
                "dao_gtao_prefilter_bg",
                &cache.get_bind_group_layout(&depth_layouts.prefilter),
                &BindGroupEntries::with_indices((
                    (0, depth_view),
                    (1, uniform_binding.clone()),
                    (3, &pipelines.linear_sampler),
                    (4, post.source),
                )),
            )
        });
    let surface = water
        .as_deref()
        .filter(|w| w.reflecting && lighting_study().x < 8.)
        .and_then(|w| w.surface.as_ref());
    let ray = pipelines
        .ray
        .as_ref()
        .filter(|_| enhancements.as_ref().is_some_and(|e| e.ray_ao))
        .and_then(|(layout, id, reflection)| {
            let tlas = scene.as_ref()?.tlas.as_ref()?;
            let hits = scene.as_ref()?.hits.buffer.as_ref()?;
            let animated = dynamic.as_ref()?;
            let atlas = |i: usize| animated.textures.get(i).unwrap_or(&bounce.view);
            let pipeline = cache.get_render_pipeline(*id)?;
            let lamps = scratch.ray_lights.as_ref()?.buffer()?;
            let atlas_buffer = scratch.atlas.as_ref()?;
            let bind = |source: &TextureView, irradiance: &TextureView| {
                device.create_bind_group(
                    "dao_ray_lighting",
                    &cache.get_bind_group_layout(layout),
                    &BindGroupEntries::with_indices((
                        (1, uniform_binding.clone()),
                        (4, source),
                        (5, depth_mip0),
                        (6, tlas.as_binding()),
                        (7, animated.stream.as_entire_binding()),
                        (8, atlas(0)),
                        (9, atlas(1)),
                        (10, atlas(2)),
                        (11, atlas(3)),
                        (12, lamps.as_entire_binding()),
                        (15, surface.unwrap_or(&bounce.view)),
                        (16, hits.as_entire_binding()),
                        (17, atlas_buffer.as_entire_binding()),
                        (18, irradiance),
                    )),
                )
            };
            let params = scratch.uniform.get();
            let materials = params.path.x >= 1.5 && params.gi.w < 0.5;
            let reflection_pass = (target.main_texture_format() == GTAO_FORMAT && (materials || surface.is_some()))
                .then(|| cache.get_render_pipeline(*reflection))
                .flatten()
                .map(|pipe| (pipe, bind(post.destination,&ao_a.view)));
            Some((pipeline, bind(&bounce.view,post.source), reflection_pass))
        });
    let (trace_pipe, trace_bg) = if let Some((pipeline, group, _)) = &ray {
        let u = scratch.uniform.get();
        let state = (u.path.x as u32, u.gi.x as u32, u.gi.z as u32);
        if *reported != Some(state) {
            info!(
                "PARAGON_RT: tracing ambient occlusion and light visibility, path tracing={}, GI paths={}, scene point lights={}",
                scratch.uniform.get().path.x > 1.5,
                scratch.uniform.get().gi.x,
                state.2
            );
            *reported = Some(state);
        }
        (*pipeline, group)
    } else {
        let trace_bg = bgs
            .trace
            .get_or_create((uniform_id, bounce.view.id(), depth_chain.full_view.id()), || {
                device.create_bind_group(
                    "dao_gtao_trace_bg",
                    &cache.get_bind_group_layout(&pipelines.shared.trace),
                    &BindGroupEntries::with_indices((
                        (1, uniform_binding.clone()),
                        (3, &pipelines.linear_sampler),
                        (4, &bounce.view),
                        (5, &depth_chain.full_view),
                    )),
                )
            });
        (trace_pipe, trace_bg)
    };
    let (past, past_depth) = scratch
        .history
        .as_ref()
        .map_or((&bounce.view, depth_mip0), |(c, d)| (&c.view, &d.view));
    let blur_layout = cache.get_bind_group_layout(&pipelines.shared.blur);
    let blur_h_bg = bgs
        .blur_h
        .get_or_create((uniform_id, ao_a.view.id(), depth_mip0_id, past.id()), || {
            device.create_bind_group(
                "dao_gtao_blur_h_bg",
                &blur_layout,
                &BindGroupEntries::with_indices((
                    (1, uniform_binding.clone()),
                    (2, &ao_a.view),
                    (5, depth_mip0),
                    (13, past),
                    (14, past_depth),
                )),
            )
        });
    let blur_v_bg = bgs
        .blur_v
        .get_or_create((uniform_id, ao_b.view.id(), depth_mip0_id, past.id()), || {
            device.create_bind_group(
                "dao_gtao_blur_v_bg",
                &blur_layout,
                &BindGroupEntries::with_indices((
                    (1, uniform_binding.clone()),
                    (2, &ao_b.view),
                    (5, depth_mip0),
                    (13, past),
                    (14, past_depth),
                )),
            )
        });
    let composite_bg = bgs.composite.get_or_create(
        (
            multisampled,
            depth_id,
            uniform_id,
            ao_a.view.id(),
            source_id,
            depth_mip0_id,
            surface.unwrap_or(&bounce.view).id(),
        ),
        || {
            device.create_bind_group(
                "dao_gtao_composite_bg",
                &cache.get_bind_group_layout(&depth_layouts.composite),
                &BindGroupEntries::sequential((
                    depth_view,
                    uniform_binding,
                    &ao_a.view,
                    &pipelines.linear_sampler,
                    post.source,
                    depth_mip0,
                    surface.unwrap_or(&bounce.view),
                )),
            )
        },
    );

    let depth_mip_layout = cache.get_bind_group_layout(&pipelines.shared.depth_mip);
    let mip_count = depth_chain.mip_views.len();
    let depth_mip_bgs: Vec<_> = bgs
        .depth_mips
        .iter_mut()
        .zip(depth_chain.mip_views.iter())
        .take(if ray.is_some() { 0 } else { mip_count.saturating_sub(1) })
        .map(|(slot, src)| {
            slot.get_or_create(src.id(), || {
                device.create_bind_group(
                    "dao_gtao_depth_mip_bg",
                    &depth_mip_layout,
                    &BindGroupEntries::with_indices(((5, src),)),
                )
            })
        })
        .collect();

    #[cfg(windows)]
    let nrd_device = device.wgpu_device().clone();
    #[cfg(windows)]
    let choice = enhancements
        .as_deref()
        .filter(|_| ray.is_some())
        .map_or(0, |e| e.ray_denoiser);
    #[cfg(windows)]
    if choice == 0 {
        *nrd = Default::default();
    }
    let timer_ref = timer.as_deref();
    let encoder = ctx.command_encoder();

    // When temporal super-resolution renders the main 3D pass into a sub-rectangle of `ViewTarget`
    // (`MainPassResolutionOverride`), scissor GTAO passes to the active content region (with a small
    // border margin on scratch passes for bilateral blur / 2x2 upsample edge taps) so unused 4K
    // pixels outside the upscaler's input rect are not shaded.
    let target_size = target.main_texture().size();
    let scratch_size = scratch.targets.size.unwrap_or(target_size);
    let active_content = resolution_override.and_then(|r| {
        let w = r.0.x.clamp(1, target_size.width);
        let h = r.0.y.clamp(1, target_size.height);
        (w < target_size.width || h < target_size.height).then_some([0, 0, w, h])
    });
    let scratch_scissor = |margin: u32| -> Option<[u32; 4]> {
        let [_, _, rw, rh] = active_content?;
        let sw = ((u64::from(rw) * u64::from(scratch_size.width)).div_ceil(u64::from(target_size.width.max(1))) as u32)
            .saturating_add(margin)
            .min(scratch_size.width);
        let sh = ((u64::from(rh) * u64::from(scratch_size.height)).div_ceil(u64::from(target_size.height.max(1)))
            as u32)
            .saturating_add(margin)
            .min(scratch_size.height);
        Some([0, 0, sw.max(1), sh.max(1)])
    };

    // Pass 0a: MRT depth resolve (`linear_depth` mip 0) + pre-clamped half-res `bounce_color`.
    {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("dao_gtao_prefilter"),
            color_attachments: &[
                Some(RenderPassColorAttachment {
                    view: depth_mip0,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(wgpu::Color {
                            r: 10000.0,
                            g: 0.0,
                            b: 0.0,
                            a: 0.0,
                        }),
                        store: StoreOp::Store,
                    },
                }),
                Some(RenderPassColorAttachment {
                    view: &bounce.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(default()),
                        store: StoreOp::Store,
                    },
                }),
            ],
            timestamp_writes: timer_ref.and_then(|t| t.pass_writes("gtao_prefilter")),
            ..default()
        });
        if let Some([x, y, w, h]) = scratch_scissor(8) {
            pass.set_scissor_rect(x, y, w, h);
        }
        pass.set_pipeline(prefilter_pipe);
        pass.set_bind_group(0, prefilter_bg, &[]);
        pass.draw(0..3, 0..1);
    }

    // Pass 0b: Weighted 2x2 depth downsample into mips 1..mip_count.
    for (mip_bg, dst_view) in depth_mip_bgs.into_iter().zip(depth_chain.mip_views.iter().skip(1)) {
        draw_fullscreen_scissored_timed(
            encoder,
            "dao_gtao_depth_mip",
            dst_view,
            AttachmentLoad::Clear,
            depth_mip_pipe,
            mip_bg,
            &[],
            None,
            timer_ref.and_then(|t| t.pass_writes("gtao_depth_mip")),
        );
    }

    if ray.is_some() {
        let attachments = [&ao_a.view, &ao_b.view].map(|view| {
            Some(RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(default()),
                    store: StoreOp::Store,
                },
            })
        });
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("dao_ray_lighting"),
            color_attachments: &attachments,
            timestamp_writes: timer_ref.and_then(|t| t.pass_writes("ray_lighting")),
            ..default()
        });
        if let Some([x, y, w, h]) = scratch_scissor(6) {
            pass.set_scissor_rect(x, y, w, h);
        }
        pass.set_pipeline(trace_pipe);
        pass.set_bind_group(0, trace_bg, &[]);
        pass.draw(0..3, 0..1);
    } else {
        // Pass 1: XeGTAO horizon march + contact shadows + half-res bounce (zero MSAA depth loads).
        draw_fullscreen_scissored_timed(
            encoder,
            "dao_gtao_trace",
            &ao_a.view,
            AttachmentLoad::Clear,
            trace_pipe,
            trace_bg,
            &[],
            scratch_scissor(6),
            timer_ref.and_then(|t| t.pass_writes("gtao_trace")),
        );
    }

    #[cfg(windows)]
    let filtered = choice != 0
        && nrd.run(
            &nrd_device,
            &mut ctx,
            choice,
            false,
            &ao_a._texture,
            &ao_b.view,
            depth_mip0,
            _prepass
                .and_then(|p| p.motion_vectors.as_ref())
                .filter(|m| m.texture.texture.sample_count() == 1)
                .map(|m| &*m.texture.default_view),
            scratch.uniform.buffer().unwrap(),
            scratch.uniform.get(),
        );
    let encoder = ctx.command_encoder();
    // Both paths need the same depth-aware spatial footprint and short
    // reprojection pass. NRD never sees the direct lighting history.
    // Pass 2: Horizontal bilateral blur at scratch resolution -> `ao_b`.
    draw_fullscreen_scissored_timed(
        encoder,
        "dao_gtao_blur_h",
        &ao_b.view,
        AttachmentLoad::Clear,
        blur_h_pipe,
        blur_h_bg,
        &[],
        scratch_scissor(6),
        timer_ref.and_then(|t| t.pass_writes("gtao_blur_h")),
    );

    // Pass 3: Vertical bilateral blur at scratch resolution -> `ao_a` (reused).
    draw_fullscreen_scissored_timed(
        encoder,
        "dao_gtao_blur_v",
        &ao_a.view,
        AttachmentLoad::Clear,
        blur_v_pipe,
        blur_v_bg,
        &[],
        scratch_scissor(2),
        timer_ref.and_then(|t| t.pass_writes("gtao_blur_v")),
    );

    // Store resolved lighting and its matching depth only after all history reads.
    if ray.is_some()
        && let Some((color, z)) = scratch.history.as_ref()
    {
        let extent = ao_a._texture.size();
        encoder.copy_texture_to_texture(ao_a._texture.as_image_copy(), color._texture.as_image_copy(), extent);
        encoder.copy_texture_to_texture(depth_chain._texture.as_image_copy(), z._texture.as_image_copy(), extent);
    }

    // Pass 4: Full-res 2x2 joint bilateral upsample + fog-preserving HDR composite.
    draw_fullscreen_scissored_timed(
        encoder,
        "dao_gtao_composite",
        post.destination,
        AttachmentLoad::Clear,
        composite_pipe,
        composite_bg,
        &[],
        active_content,
        timer_ref.and_then(|t| t.pass_writes("gtao_composite")),
    );
    // Resolve after diffuse lighting so reflected characters carry their
    // final lighting, including when baked lighting has been disabled.
    if let Some((_, _, Some((pipeline, group)))) = &ray {
        bevy::log::info_once!("PARAGON_RT: resolving material and water reflections");
        let output = target.post_process_write();
        draw_fullscreen_scissored_timed(
            encoder,
            "dao_water_reflection",
            output.destination,
            AttachmentLoad::Clear,
            pipeline,
            group,
            &[],
            None,
            timer_ref.and_then(|t| t.pass_writes("water_reflection")),
        );
        #[cfg(windows)]
        if filtered && let Some(mask) = surface {
            nrd.run(
                &nrd_device,
                &mut ctx,
                choice,
                true,
                output.destination_texture,
                mask, // Direct-light input unused for water.
                mask,
                None,
                scratch.uniform.buffer().unwrap(),
                scratch.uniform.get(),
            );
        }
    }
}

/// Only water changes after transparency. The resolved opaque colour is
/// already in the main target and must not pass through material decoding again.
#[allow(clippy::too_many_arguments)]
fn resolve_transparent_water(
    view: GtaoView,
    scene: Option<Res<RayScene>>,
    dynamic: Option<Res<super::ray_dynamic::Dynamic>>,
    #[cfg(windows)] mut nrd: Local<super::nrd::Denoisers>,
    water: Option<Res<super::ssr::WaterSsrTarget>>,
    enhancements: Option<Res<GraphicsEnhancements>>,
    pipelines: Res<GtaoPipelines>,
    scratch: Res<GtaoScratch>,
    cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let u = scratch.uniform.get();
    if u.study.x < 8. || u.study.y != 0. { return; }
    let Some(mask) = water.as_deref().filter(|w| w.reflecting).and_then(|w| w.surface.as_ref()) else { return };
    let (target, _, _, _) = view.into_inner();
    if target.main_texture_format() != GTAO_FORMAT { return; }
    let Some((layout, _, id)) = pipelines.ray.as_ref() else { return };
    let Some(pipe) = cache.get_render_pipeline(*id) else { return };
    let device = ctx.render_device();
    let group = (|| {
        let tlas = scene.as_ref()?.tlas.as_ref()?;
        let hits = scene.as_ref()?.hits.buffer.as_ref()?;
        let animated = dynamic.as_ref()?;
        let fallback = &scratch.bounce.as_ref()?.view;
        let atlas = |i: usize| animated.textures.get(i).unwrap_or(fallback);
        let lamps = scratch.ray_lights.as_ref()?.buffer()?;
        let storage = scratch.atlas.as_ref()?;
        let depth = scratch.depth_chain.as_ref()?.mip_views.first()?;
        Some(device.create_bind_group(
            "dao_transparent_water",
            &cache.get_bind_group_layout(layout),
            &BindGroupEntries::with_indices((
                (1, scratch.water_uniform.binding()?),
                (4, target.main_texture_other_view()),
                (5, depth),
                (6, tlas.as_binding()),
                (7, animated.stream.as_entire_binding()),
                (8, atlas(0)), (9, atlas(1)), (10, atlas(2)), (11, atlas(3)),
                (12, lamps.as_entire_binding()),
                (15, mask),
                (16, hits.as_entire_binding()),
                (17, storage.as_entire_binding()),
                (18, fallback),
            )),
        ))
    })();
    let Some(group) = group else { return };
    #[cfg(windows)]
    let gpu = device.wgpu_device().clone();
    // Keep the main slot stable for the post-processing chain. Snapshot the
    // transparent colour into the spare slot before sampling it for SSR.
    let dst = target.main_texture();
    let src = target.main_texture_other();
    if !dst.usage().contains(TextureUsages::COPY_SRC) || !src.usage().contains(TextureUsages::COPY_DST) {
        return;
    }
    ctx.command_encoder().copy_texture_to_texture(dst.as_image_copy(), src.as_image_copy(), dst.size());
    bevy::log::info_once!("PARAGON_RT: resolving transparent water after opaque transport");
    draw_fullscreen_scissored_timed(
        ctx.command_encoder(), "dao_transparent_water", target.main_texture_view(),
        AttachmentLoad::Clear, pipe, &group, &[], None, None,
    );
    #[cfg(windows)]
    if let Some(e) = enhancements.as_deref()
        && e.ray_denoiser != 0
        && let Some(buffer) = scratch.water_uniform.buffer()
    {
        nrd.run(&gpu, &mut ctx, e.ray_denoiser, true, dst,
            mask, mask, None, buffer, scratch.water_uniform.get());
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
    fn window_sources_inherit_quality_and_keep_the_nearest_sixteen() {
        let sources: Vec<_> = (1..=20).rev().map(|i| (Vec3::X * i as f32, Vec3::NEG_Y, 1.)).collect();
        for (mode, samples, steps) in [(AoMode::Low, 1., 3.), (AoMode::Medium, 2., 4.), (AoMode::High, 4., 8.)] {
            let mut params = GtaoUniform::default();
            set_windows(&mut params, &sources, gtao_quality(mode).unwrap().rays);
            assert_eq!(params.window_params, Vec4::new(16., samples, steps, 0.30));
            assert_eq!(params.windows[0].x, 1.);
            assert_eq!(params.windows[30].x, 16.);
        }
    }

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

        let room = AreaLook {
            sun: Some((Vec3::NEG_Z, Vec3::ONE)),
            ..default()
        };
        assert_eq!(extract_to_sun_world(&room), None);

        // Black sun color disables outdoor contact shadows.
        let black_sun = AreaLook {
            sky: Some(default()),
            sun: Some((Vec3::NEG_Z, Vec3::ZERO)),
            ..default()
        };
        assert_eq!(extract_to_sun_world(&black_sun), None);

        // Degenerate zero direction disables outdoor contact shadows.
        let zero_dir = AreaLook {
            sky: Some(default()),
            sun: Some((Vec3::ZERO, Vec3::ONE)),
            ..default()
        };
        assert_eq!(extract_to_sun_world(&zero_dir), None);

        // Overhead DAO sun: light travels straight down (-Z in DAO) -> toward sun is +Y in Bevy.
        let overhead = AreaLook {
            sky: Some(default()),
            sun: Some((Vec3::new(0.0, 0.0, -1.0), Vec3::splat(0.8))),
            ..default()
        };
        let to_sun = extract_to_sun_world(&overhead).expect("overhead sun");
        assert!(to_sun.abs_diff_eq(Vec3::Y, 1e-5), "got {to_sun}");

        // Angled DAO sun: light travels along (1, 2, -2) in DAO Z-up -> toward sun is (-1, -2, +2)
        // in DAO, which maps via to_bevy(x, y, z) = (x, z, -y) to (-1, +2, +2) normalized in Bevy.
        let angled = AreaLook {
            sky: Some(default()),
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

        assert_eq!([low.rays, med.rays, high.rays], [2, 4, 8]);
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
            Vec4::new(
                high.contact_strength,
                high.contact_range,
                high.bounce_strength,
                high.rays as f32
            )
        );
        assert_eq!(u.world_from_gtao.transform_vector3(Vec3::Z), Vec3::NEG_Z);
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
    fn depth_mip_count_clamps_to_valid_pyramid_levels() {
        let mk = |w, h| Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        assert_eq!(depth_mip_count(mk(1, 1)), 1);
        assert_eq!(depth_mip_count(mk(2, 2)), 2);
        assert_eq!(depth_mip_count(mk(4, 3)), 3);
        assert_eq!(depth_mip_count(mk(8, 8)), 4);
        assert_eq!(depth_mip_count(mk(1920, 1080)), 4);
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
