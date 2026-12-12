//! Depth-aware analytical volumetric atmospheric halos around active practical point lights.
//!
//! Runs as a single MSAA-compatible fullscreen additive pass in `Core3d` before HDR bloom,
//! reconstructing linear depth from `ViewDepthStencilTexture` so torches, braziers, lyrium veins,
//! and spell lights cast soft misty glows that naturally occlude behind pillars, walls, and
//! characters. Controlled by `PARAGON_LIGHT_HALOS` (enabled by default; `0`/`off` disables).

use crate::render::frame::GameFrameEffects;
use crate::render::lights::uniform_rgb;
use crate::render::pre_render::CachedBindGroup;
use crate::vector::ToGlam;
use crate::world::level::LevelRoot;
use crate::world::level::lights::LevelLights;
use bevy::asset::embedded_asset;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::render_resource::binding_types::{
    texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation,
    BlendState, Buffer, BufferId, CachedRenderPipelineId, ColorTargetState, ColorWrites, Extent3d, FragmentState,
    LoadOp, Operations, PipelineCache, RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor,
    ShaderStages, ShaderType, StoreOp, Texture, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat,
    TextureId, TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor, TextureViewId, UniformBuffer,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::view::{ExtractedView, Msaa, ViewDepthStencilTexture, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use paragon_core::rendering::lights::manager::ListKind;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Maximum number of active practical lights evaluated per frame by `dao_light_halos.wesl`.
pub(crate) const MAX_HALO_LIGHTS: usize = 32;
/// Minimum linear RGB luminance for a practical light to cast an atmospheric halo.
const MIN_LIGHT_LUMA: f32 = 0.08;
/// Minimum physical light reach (metres) considered for an atmospheric halo.
const MIN_LIGHT_REACH: f32 = 0.4;
/// Maximum physical light reach (metres); excludes huge room-wide ambient fill lights.
const MAX_LIGHT_REACH: f32 = 28.0;
/// Maximum camera distance (metres) beyond which light halos fade completely out.
const MAX_HALO_DISTANCE: f32 = 55.0;
/// Distance (metres) where far fade begins before [`MAX_HALO_DISTANCE`].
const FADE_START_DISTANCE: f32 = 38.0;
/// Fallback ray length (metres) when depth buffer holds reverse-Z sky (`0.0`).
const SKY_FALLBACK_DEPTH: f32 = 120.0;
/// Subtle linear HDR atmospheric scattering gain calibrated for DAO's dark fantasy contrast.
const SCATTER_STRENGTH: f32 = 0.0038;
/// Halo sphere radius as a fraction of the light's authored reach.
const HALO_RADIUS_SCALE: f32 = 0.22;
/// Minimum atmospheric halo radius (metres).
const MIN_HALO_RADIUS: f32 = 0.30;
/// Maximum atmospheric halo radius (metres) to avoid room-filling fog orbs around braziers.
const MAX_HALO_RADIUS: f32 = 2.10;
/// Squared world distance threshold (5 cm) below which a `FigureDynamic` light is treated as
/// the dual-domain twin of an already-collected `LevelDynamic` VFX light.
const DUAL_DOMAIN_DEDUP_DIST_SQ: f32 = 0.05 * 0.05;

/// Parses `PARAGON_LIGHT_HALOS` (default enabled; `0`/`off`/`false`/`vanilla` disables).
pub(crate) fn parse_light_halos_env(value: Option<&str>) -> bool {
    !matches!(
        value.map(|v| v.trim().to_ascii_lowercase()).as_deref(),
        Some("0" | "off" | "false" | "vanilla")
    )
}

fn light_halos_env_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| parse_light_halos_env(std::env::var("PARAGON_LIGHT_HALOS").ok().as_deref()))
}

/// A candidate world-space practical point light extracted from [`LevelLights`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PracticalLight {
    /// Position in Bevy world space (metres).
    pub(crate) position: Vec3,
    /// Authored reach radius (metres).
    pub(crate) reach: f32,
    /// Linear HDR RGB radiance (clamped non-negative).
    pub(crate) color: Vec3,
}

/// GPU representation of one light in `dao_light_halos.wesl`'s `HaloLight`.
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub(crate) struct HaloLight {
    /// `(view_x, view_y, view_z_forward, halo_radius)`.
    pub(crate) pos_radius: Vec4,
    /// `(linear_r, linear_g, linear_b, soft_core_radius)`.
    pub(crate) color_core: Vec4,
}

/// Uniform block for `dao_light_halos.wesl`.
#[derive(Clone, Copy, Debug, ShaderType)]
pub(crate) struct LightHalosUniform {
    /// `(lens_x, lens_y, proj_c22, proj_c32)` extracted from `clip_from_view`.
    pub(crate) lens_proj: Vec4,
    /// `(active_count, scatter_strength, sky_fallback_depth, 0.0)`.
    pub(crate) params: Vec4,
    pub(crate) lights: [HaloLight; MAX_HALO_LIGHTS],
}

impl Default for LightHalosUniform {
    fn default() -> Self {
        Self {
            lens_proj: Vec4::ZERO,
            params: Vec4::new(0.0, SCATTER_STRENGTH, SKY_FALLBACK_DEPTH, 0.0),
            lights: [HaloLight::default(); MAX_HALO_LIGHTS],
        }
    }
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(crate) fn luminance(rgb: Vec3) -> f32 {
    rgb.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

/// Filters, transforms into camera-forward space, frustum-culls, and ranks up to
/// [`MAX_HALO_LIGHTS`] active practical lights by expected screen contribution.
pub(crate) fn select_halo_lights(
    candidates: &[PracticalLight],
    view_from_world: Mat4,
    clip_from_view: Mat4,
) -> Vec<HaloLight> {
    let m00 = clip_from_view.x_axis.x.abs().max(1e-5);
    let m11 = clip_from_view.y_axis.y.abs().max(1e-5);
    let half_tan_x = 1.0 / m00;
    let half_tan_y = 1.0 / m11;

    let mut ranked: Vec<(f32, HaloLight)> = Vec::new();
    for light in candidates {
        if !(MIN_LIGHT_REACH..=MAX_LIGHT_REACH).contains(&light.reach) {
            continue;
        }
        let color = light.color.max(Vec3::ZERO);
        let luma = luminance(color);
        if luma < MIN_LIGHT_LUMA {
            continue;
        }
        let view_pos = view_from_world.transform_point3(light.position);
        // Camera-forward frame (+X right, +Y up, +Z into screen), matching `dao_light_halos.wesl`.
        let pos_fwd = Vec3::new(view_pos.x, view_pos.y, -view_pos.z);
        let halo_radius = (light.reach * HALO_RADIUS_SCALE).clamp(MIN_HALO_RADIUS, MAX_HALO_RADIUS);
        if pos_fwd.z + halo_radius <= 0.05 {
            continue;
        }
        let dist = pos_fwd.length();
        if dist >= MAX_HALO_DISTANCE {
            continue;
        }
        // Conservative perspective frustum sphere cull against +/-1 NDC bounds.
        let z_ref = pos_fwd.z.max(0.1);
        let max_x = z_ref * half_tan_x + halo_radius * (1.0 + half_tan_x * half_tan_x).sqrt();
        let max_y = z_ref * half_tan_y + halo_radius * (1.0 + half_tan_y * half_tan_y).sqrt();
        if pos_fwd.x.abs() > max_x || pos_fwd.y.abs() > max_y {
            continue;
        }

        // Smoothly fade lights near the camera clip plane and near the far distance cutoff.
        let near_fade = smoothstep(0.25, 1.15, pos_fwd.z + halo_radius * 0.35);
        let far_fade = 1.0 - smoothstep(FADE_START_DISTANCE, MAX_HALO_DISTANCE, dist);
        let fade = near_fade * far_fade;
        if fade <= 1e-4 {
            continue;
        }

        let core_radius = (halo_radius * 0.045).max(0.05);
        let score = luma * halo_radius * fade / (dist * dist + 1.0);
        ranked.push((
            score,
            HaloLight {
                pos_radius: pos_fwd.extend(halo_radius),
                color_core: (color * fade).extend(core_radius),
            },
        ));
    }

    ranked.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    ranked.truncate(MAX_HALO_LIGHTS);
    ranked.into_iter().map(|(_, light)| light).collect()
}

/// Builds `dao_light_halos.wesl`'s uniform block for a perspective camera view.
pub(crate) fn build_light_halos_uniform(
    clip_from_view: Mat4,
    view_from_world: Mat4,
    candidates: &[PracticalLight],
) -> LightHalosUniform {
    // Only perspective views support the lens_proj ray reconstruction.
    if clip_from_view.w_axis.w.abs() >= 0.5 {
        return LightHalosUniform::default();
    }
    let m00 = clip_from_view.x_axis.x.abs().max(1e-5);
    let m11 = clip_from_view.y_axis.y.abs().max(1e-5);
    let lens_proj = Vec4::new(2.0 / m00, 2.0 / m11, clip_from_view.z_axis.z, clip_from_view.w_axis.z);
    let selected = select_halo_lights(candidates, view_from_world, clip_from_view);
    let mut lights = [HaloLight::default(); MAX_HALO_LIGHTS];
    for (dst, src) in lights.iter_mut().zip(selected.iter()) {
        *dst = *src;
    }
    LightHalosUniform {
        lens_proj,
        params: Vec4::new(selected.len() as f32, SCATTER_STRENGTH, SKY_FALLBACK_DEPTH, 0.0),
        lights,
    }
}

/// Registers the MSAA-compatible analytical volumetric light halo pass in `Core3d` before HDR bloom.
pub(crate) fn register(app: &mut App) {
    if app
        .world()
        .contains_resource::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
    {
        embedded_asset!(app, "shaders/dao_light_halos.wesl");
    }
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .init_resource::<ExtractedPracticalLights>()
        .init_resource::<LightHalosScratch>()
        .add_systems(RenderStartup, init_light_halos_pipelines)
        .add_systems(ExtractSchedule, extract_practical_lights)
        .add_systems(
            Render,
            (
                prepare_light_halos_pipelines.in_set(RenderSystems::Prepare),
                prepare_light_halos_uniform.in_set(RenderSystems::PrepareResources),
            ),
        )
        .add_systems(
            Core3d,
            light_halos_pass
                .after(crate::render::gtao::gtao_pass)
                .after(crate::render::sun_shafts::sun_shafts_pass)
                .before(bevy::post_process::bloom::bloom)
                .in_set(Core3dSystems::PostProcess),
        );
}

#[derive(Resource, Default)]
pub(crate) struct ExtractedPracticalLights {
    pub(crate) lights: Vec<PracticalLight>,
}

/// Decodes a practical light's chromaticity into linear HDR and soft-compresses its total
/// authored intensity (`peak * gain`) so high-intensity DAO lights (which bake authored
/// intensity directly into `node.colour()`) do not blow out via `intensity^2.2` into opaque fog orbs.
pub(crate) fn practical_halo_color(base: Vec3, gain: f32) -> Option<Vec3> {
    if gain <= 0.0 {
        return None;
    }
    let clamped = base.max(Vec3::ZERO);
    let peak = clamped.max_element();
    if peak <= 0.0 {
        return None;
    }
    let chromaticity = clamped / peak;
    let total_gain = peak * gain;
    let compressed_gain = total_gain / (1.0 + total_gain * 0.65);
    Some(uniform_rgb(chromaticity) * compressed_gain)
}

fn extract_node_light(
    node: &paragon_core::rendering::lights::node::SceneLight,
    root: &GlobalTransform,
) -> Option<PracticalLight> {
    if !node.shown {
        return None;
    }
    let point = node.point()?;
    if !(MIN_LIGHT_REACH..=MAX_LIGHT_REACH).contains(&point.radius) {
        return None;
    }
    let base = Vec4::from_array(node.colour()).truncate();
    let gain = point.flicker * point.intensity;
    let color = practical_halo_color(base, gain)?;
    if luminance(color) < MIN_LIGHT_LUMA {
        return None;
    }
    Some(PracticalLight {
        position: root.transform_point(node.place.glam()),
        reach: point.radius,
        color,
    })
}

pub(crate) fn collect_practical_lights(
    manager: &paragon_core::rendering::lights::manager::LightManager,
    root: &GlobalTransform,
    out: &mut Vec<PracticalLight>,
) {
    // Practical lights only: flickering static flame lamps (`LevelStatic`) and dynamic VFX lights
    // (`LevelDynamic`, plus standalone `FigureDynamic`). Excludes steady baked `LevelStatic`
    // architectural/studio fill lights (e.g. `char_stage`'s backdrop lights), `FigureStatic` fills,
    // probes, and ambient lights so invisible room fills never cast glowing fog blobs in mid-air.
    for &id in manager.list(ListKind::LevelStatic) {
        if manager.is_flickering(id)
            && let Some(light) = manager.light(id).and_then(|node| extract_node_light(node, root))
        {
            out.push(light);
        }
    }
    let level_dyn_start = out.len();
    for &id in manager.list(ListKind::LevelDynamic) {
        if let Some(light) = manager.light(id).and_then(|node| extract_node_light(node, root)) {
            out.push(light);
        }
    }
    let level_dyn_end = out.len();
    // Dual-domain VFX (e.g. Flaming Weapons `fxa_fire_swrd_c`, Firewall) author both a
    // `LevelDynamic` (`*_l`) and a `FigureDynamic` (`*_c`) light at the same node. Skip
    // `FigureDynamic` twins co-located with an already-collected `LevelDynamic` light while
    // keeping standalone single-domain `FigureDynamic` VFX lights.
    for &id in manager.list(ListKind::FigureDynamic) {
        let Some(light) = manager.light(id).and_then(|node| extract_node_light(node, root)) else {
            continue;
        };
        if out[level_dyn_start..level_dyn_end]
            .iter()
            .any(|existing| existing.position.distance_squared(light.position) < DUAL_DOMAIN_DEDUP_DIST_SQ)
        {
            continue;
        }
        out.push(light);
    }
}

fn extract_practical_lights(
    lights: Extract<Option<Res<LevelLights>>>,
    roots: Extract<Query<&GlobalTransform, With<LevelRoot>>>,
    mut out: ResMut<ExtractedPracticalLights>,
) {
    out.lights.clear();
    if !light_halos_env_enabled() {
        return;
    }
    let (Some(lights), Ok(root)) = (lights.as_ref(), roots.single()) else {
        return;
    };
    collect_practical_lights(&lights.scene.manager, root, &mut out.lights);
}

/// `Rgba16Float` half-res scratch format: `.rgb` = linear HDR scatter, `.a` = linear depth for bilateral upsample.
const HALO_SCRATCH_FORMAT: TextureFormat = TextureFormat::Rgba16Float;

/// Returns `Some(half_res_extent)` when `size` exceeds 1080p and light halos should evaluate
/// into a half-res scratch texture, or `None` at `<= 1080p` (direct single-pass rendering).
pub(crate) fn halo_scratch_extent(size: Extent3d) -> Option<Extent3d> {
    let viewport = UVec2::new(size.width, size.height);
    crate::render::should_half_res(viewport).then(|| crate::render::post_scratch_extent(size))
}

struct LightHalosLayoutSet {
    scatter: BindGroupLayoutDescriptor,
    upsample: BindGroupLayoutDescriptor,
}

#[derive(Clone, Copy)]
struct LightHalosPipelineIds {
    direct: CachedRenderPipelineId,
    half_res: CachedRenderPipelineId,
    upsample: CachedRenderPipelineId,
}

#[derive(Resource)]
struct LightHalosPipelines {
    single: LightHalosLayoutSet,
    msaa: LightHalosLayoutSet,
    shader: Handle<Shader>,
    vertex: bevy::render::render_resource::VertexState,
    variants: HashMap<(TextureFormat, bool), LightHalosPipelineIds>,
    depth_cache: Mutex<Option<(TextureId, TextureView)>>,
}

impl LightHalosPipelines {
    fn layouts(&self, msaa: bool) -> &LightHalosLayoutSet {
        if msaa { &self.msaa } else { &self.single }
    }
}

struct ScratchTarget {
    _texture: Texture,
    view: TextureView,
}

struct HalfResSlot<T> {
    size: Option<Extent3d>,
    target: Option<T>,
}

impl<T> Default for HalfResSlot<T> {
    fn default() -> Self {
        Self {
            size: None,
            target: None,
        }
    }
}

impl<T> HalfResSlot<T> {
    fn release(&mut self) {
        self.size = None;
        self.target = None;
    }

    fn sync(&mut self, desired_size: Option<Extent3d>, mut create: impl FnMut(Extent3d) -> T) {
        let Some(size) = desired_size else {
            self.release();
            return;
        };
        if self.size != Some(size) || self.target.is_none() {
            self.target = Some(create(size));
            self.size = Some(size);
        }
    }
}

#[derive(Resource, Default)]
struct LightHalosScratch {
    uniform: UniformBuffer<LightHalosUniform>,
    active_count: u32,
    half_res: HalfResSlot<ScratchTarget>,
}

fn make_layout_set(
    label_suffix: &str,
    depth: bevy::render::render_resource::BindGroupLayoutEntryBuilder,
) -> LightHalosLayoutSet {
    let float_tex = texture_2d(TextureSampleType::Float { filterable: true });
    let scatter = BindGroupLayoutDescriptor::new(
        format!("dao_light_halos_{label_suffix}"),
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (depth, uniform_buffer::<LightHalosUniform>(false)),
        ),
    );
    let upsample = BindGroupLayoutDescriptor::new(
        format!("dao_light_halos_upsample_{label_suffix}"),
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (depth, uniform_buffer::<LightHalosUniform>(false), float_tex),
        ),
    );
    LightHalosLayoutSet { scatter, upsample }
}

fn init_light_halos_pipelines(mut commands: Commands, assets: Res<AssetServer>, fullscreen: Res<FullscreenShader>) {
    commands.insert_resource(LightHalosPipelines {
        single: make_layout_set("single", texture_depth_2d()),
        msaa: make_layout_set("msaa", texture_depth_2d_multisampled()),
        shader: assets.load("embedded://paragon_engine/render/shaders/dao_light_halos.wesl"),
        vertex: fullscreen.to_vertex_state(),
        variants: HashMap::new(),
        depth_cache: Mutex::new(None),
    });
}

fn prepare_light_halos_pipelines(
    mut pipelines: ResMut<LightHalosPipelines>,
    cache: Res<PipelineCache>,
    views: Query<(&ViewTarget, &Msaa), With<GameFrameEffects>>,
) {
    const ADDITIVE_RGB: BlendState = BlendState {
        color: BlendComponent {
            src_factor: BlendFactor::One,
            dst_factor: BlendFactor::One,
            operation: BlendOperation::Add,
        },
        alpha: BlendComponent {
            src_factor: BlendFactor::Zero,
            dst_factor: BlendFactor::One,
            operation: BlendOperation::Add,
        },
    };
    if !light_halos_env_enabled() {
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
        let shader_defs = vec![ShaderDefVal::Bool("HALOS_MSAA".into(), multisampled)];
        let direct = cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some("dao_light_halos".into()),
            layout: vec![layouts.scatter.clone()],
            vertex: pipelines.vertex.clone(),
            fragment: Some(FragmentState {
                shader: pipelines.shader.clone(),
                shader_defs: shader_defs.clone(),
                entry_point: Some("light_halos".into()),
                targets: vec![Some(ColorTargetState {
                    format,
                    blend: Some(ADDITIVE_RGB),
                    write_mask: ColorWrites::COLOR,
                })],
                ..default()
            }),
            ..default()
        });
        let half_res = cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some("dao_light_halos_half_res".into()),
            layout: vec![layouts.scatter.clone()],
            vertex: pipelines.vertex.clone(),
            fragment: Some(FragmentState {
                shader: pipelines.shader.clone(),
                shader_defs: shader_defs.clone(),
                entry_point: Some("light_halos".into()),
                targets: vec![Some(ColorTargetState {
                    format: HALO_SCRATCH_FORMAT,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            ..default()
        });
        let upsample = cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some("dao_light_halos_upsample".into()),
            layout: vec![layouts.upsample.clone()],
            vertex: pipelines.vertex.clone(),
            fragment: Some(FragmentState {
                shader: pipelines.shader.clone(),
                shader_defs,
                entry_point: Some("light_halos_upsample".into()),
                targets: vec![Some(ColorTargetState {
                    format,
                    blend: Some(ADDITIVE_RGB),
                    write_mask: ColorWrites::COLOR,
                })],
                ..default()
            }),
            ..default()
        });
        pipelines.variants.insert(
            key,
            LightHalosPipelineIds {
                direct,
                half_res,
                upsample,
            },
        );
    }
}

fn create_scratch_target(device: &RenderDevice, size: Extent3d) -> ScratchTarget {
    let texture = device.create_texture(&TextureDescriptor {
        label: Some("dao_light_halos_half"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: HALO_SCRATCH_FORMAT,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&TextureViewDescriptor::default());
    ScratchTarget {
        _texture: texture,
        view,
    }
}

fn prepare_light_halos_uniform(
    extracted: Res<ExtractedPracticalLights>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    pipelines: Res<LightHalosPipelines>,
    mut scratch: ResMut<LightHalosScratch>,
    views: Query<(&ViewTarget, &ExtractedView), With<GameFrameEffects>>,
) {
    scratch.active_count = 0;
    if !light_halos_env_enabled() || extracted.lights.is_empty() {
        scratch.half_res.release();
        *pipelines.depth_cache.lock().unwrap() = None;
        return;
    }
    let Some((target, view)) = views.iter().next() else {
        scratch.half_res.release();
        *pipelines.depth_cache.lock().unwrap() = None;
        return;
    };
    let desired_scratch = halo_scratch_extent(target.main_texture().size());
    scratch
        .half_res
        .sync(desired_scratch, |extent| create_scratch_target(&device, extent));
    let view_from_world = view.world_from_view.to_matrix().inverse();
    let uniform = build_light_halos_uniform(view.clip_from_view, view_from_world, &extracted.lights);
    scratch.active_count = uniform.params.x as u32;
    if scratch.active_count > 0 {
        scratch.uniform.set(uniform);
        scratch.uniform.write_buffer(&device, &queue);
    }
}

type HalosView<'w, 's> =
    ViewQuery<'w, 's, (&'static ViewTarget, &'static ViewDepthStencilTexture), With<GameFrameEffects>>;

#[derive(Default)]
struct LightHalosBindGroups {
    scatter: CachedBindGroup<(bool, TextureViewId, BufferId)>,
    upsample: CachedBindGroup<(bool, TextureViewId, BufferId, TextureViewId)>,
}

impl LightHalosBindGroups {
    fn clear(&mut self) {
        self.scatter.clear();
        self.upsample.clear();
    }
}

fn light_halos_pass(
    view: HalosView,
    pipelines: Res<LightHalosPipelines>,
    scratch: Res<LightHalosScratch>,
    cache: Res<PipelineCache>,
    mut bind_groups: Local<LightHalosBindGroups>,
    mut ctx: RenderContext,
) {
    if !light_halos_env_enabled() || scratch.active_count == 0 {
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
    let (Some(uniform_binding), Some(uniform_id)) =
        (scratch.uniform.binding(), scratch.uniform.buffer().map(Buffer::id))
    else {
        return;
    };

    let depth_view = {
        let mut guard = pipelines.depth_cache.lock().expect("light halos depth cache");
        let id = depth_tex.id();
        if !guard.as_ref().is_some_and(|(cached_id, _)| *cached_id == id) {
            let created = depth_tex.create_view(&TextureViewDescriptor {
                label: Some("dao_light_halos_depth"),
                aspect: TextureAspect::DepthOnly,
                ..default()
            });
            *guard = Some((id, created));
        }
        guard.as_ref().expect("light halos depth view cached").1.clone()
    };

    let layouts = pipelines.layouts(multisampled);
    let use_half_res = halo_scratch_extent(target.main_texture().size()).is_some();
    let depth_id = depth_view.id();
    let bgs = &mut *bind_groups;

    if use_half_res {
        let (Some(half_pipe), Some(upsample_pipe), Some(half_target)) = (
            cache.get_render_pipeline(ids.half_res),
            cache.get_render_pipeline(ids.upsample),
            scratch.half_res.target.as_ref(),
        ) else {
            return;
        };
        let device = ctx.render_device();
        let scatter_bg = bgs.scatter.get_or_create((multisampled, depth_id, uniform_id), || {
            device.create_bind_group(
                "dao_light_halos_half_bg",
                &cache.get_bind_group_layout(&layouts.scatter),
                &BindGroupEntries::sequential((&depth_view, uniform_binding.clone())),
            )
        });
        let upsample_bg =
            bgs.upsample
                .get_or_create((multisampled, depth_id, uniform_id, half_target.view.id()), || {
                    device.create_bind_group(
                        "dao_light_halos_upsample_bg",
                        &cache.get_bind_group_layout(&layouts.upsample),
                        &BindGroupEntries::sequential((&depth_view, uniform_binding, &half_target.view)),
                    )
                });
        let encoder = ctx.command_encoder();
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("dao_light_halos_half"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &half_target.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(default()),
                        store: StoreOp::Store,
                    },
                })],
                ..default()
            });
            pass.set_pipeline(half_pipe);
            pass.set_bind_group(0, scatter_bg, &[]);
            pass.draw(0..3, 0..1);
        }
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("dao_light_halos_upsample"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: target.main_texture_view(),
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Load,
                        store: StoreOp::Store,
                    },
                })],
                ..default()
            });
            pass.set_pipeline(upsample_pipe);
            pass.set_bind_group(0, upsample_bg, &[]);
            pass.draw(0..3, 0..1);
        }
        return;
    }

    let Some(pipeline) = cache.get_render_pipeline(ids.direct) else {
        return;
    };
    let device = ctx.render_device();
    let bind_group = bgs.scatter.get_or_create((multisampled, depth_id, uniform_id), || {
        device.create_bind_group(
            "dao_light_halos_bg",
            &cache.get_bind_group_layout(&layouts.scatter),
            &BindGroupEntries::sequential((&depth_view, uniform_binding)),
        )
    });

    let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
        label: Some("dao_light_halos"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: target.main_texture_view(),
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Load,
                store: StoreOp::Store,
            },
        })],
        ..default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind_group, &[]);
    pass.draw(0..3, 0..1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::camera::CameraProjection;

    /// Reference implementation of `dao_light_halos.wesl::point_light_scatter` for exact unit testing.
    fn point_light_scatter(light_pos: Vec3, radius: f32, core: f32, ray_dir: Vec3, t_max: f32) -> f32 {
        let t_closest = light_pos.dot(ray_dir);
        let d_perp_sq = (light_pos.length_squared() - t_closest * t_closest).max(0.0);
        let r_sq = radius * radius;
        if d_perp_sq >= r_sq {
            return 0.0;
        }
        let half_chord = (r_sq - d_perp_sq).sqrt();
        let t0 = (t_closest - half_chord).max(0.0);
        let t1 = (t_closest + half_chord).min(t_max);
        if t1 <= t0 {
            return 0.0;
        }
        let s0 = t0 - t_closest;
        let s1 = t1 - t_closest;
        let core_sq = core * core;
        let a = (d_perp_sq + core_sq).sqrt();
        let integral = ((s1 / a).atan() - (s0 / a).atan()) / a - (s1 - s0) / (r_sq + core_sq);
        let radial = (1.0 - d_perp_sq / r_sq).clamp(0.0, 1.0);
        let feather = radial * radial * radial;
        integral.max(0.0) * core * feather
    }

    #[test]
    fn analytical_volumetric_scatter_occludes_behind_walls_and_falls_off_smoothly() {
        let ray = Vec3::Z;
        let light = Vec3::new(0.0, 0.0, 10.0);
        let radius = 3.0;
        let core = 0.25;

        // Wall at 5m completely occludes the light sphere [7m, 13m].
        assert_eq!(point_light_scatter(light, radius, core, ray, 5.0), 0.0);
        assert_eq!(point_light_scatter(light, radius, core, ray, 7.0), 0.0);

        // Surface partway through the halo integrates only the unoccluded foreground air.
        let partial_front = point_light_scatter(light, radius, core, ray, 8.5);
        let half = point_light_scatter(light, radius, core, ray, 10.0);
        let full = point_light_scatter(light, radius, core, ray, 20.0);
        assert!(partial_front > 0.0);
        assert!(partial_front < half);
        assert!(
            (half - full * 0.5).abs() < 1e-5,
            "symmetric chord splits evenly at center"
        );

        // Smooth radial falloff to zero at the sphere boundary.
        let on_axis = point_light_scatter(Vec3::new(0.0, 0.0, 10.0), radius, core, ray, 20.0);
        let mid_off = point_light_scatter(Vec3::new(1.0, 0.0, 10.0), radius, core, ray, 20.0);
        let near_edge = point_light_scatter(Vec3::new(2.8, 0.0, 10.0), radius, core, ray, 20.0);
        let at_edge = point_light_scatter(Vec3::new(3.0, 0.0, 10.0), radius, core, ray, 20.0);
        assert!(on_axis > mid_off && mid_off > near_edge && near_edge > 0.0);
        assert_eq!(at_edge, 0.0);
    }

    #[test]
    fn select_halo_lights_filters_fills_and_ranks_brightest_in_view() {
        let proj = PerspectiveProjection {
            fov: std::f32::consts::FRAC_PI_3,
            aspect_ratio: 16.0 / 9.0,
            near: 0.1,
            far: 500.0,
            ..default()
        };
        let clip_from_view = proj.get_clip_from_view();
        let view_from_world = Mat4::IDENTITY;

        let mut candidates = vec![
            // Huge room fill (should be filtered out).
            PracticalLight {
                position: Vec3::new(0.0, 2.0, -8.0),
                reach: 100.0,
                color: Vec3::splat(2.0),
            },
            // Negative / dim light (filtered out).
            PracticalLight {
                position: Vec3::new(0.0, 1.0, -5.0),
                reach: 6.0,
                color: Vec3::splat(-1.0),
            },
            // Behind camera (filtered out).
            PracticalLight {
                position: Vec3::new(0.0, 1.0, 10.0),
                reach: 6.0,
                color: Vec3::new(2.0, 1.2, 0.4),
            },
            // Too distant (filtered out).
            PracticalLight {
                position: Vec3::new(0.0, 1.0, -80.0),
                reach: 8.0,
                color: Vec3::new(2.0, 1.2, 0.4),
            },
            // Bright close torch (should rank #1).
            PracticalLight {
                position: Vec3::new(0.5, 1.0, -6.0),
                reach: 8.0,
                color: Vec3::new(3.0, 1.8, 0.6),
            },
            // Dimmer farther candle (ranks below torch).
            PracticalLight {
                position: Vec3::new(-1.0, 1.0, -18.0),
                reach: 4.0,
                color: Vec3::new(0.5, 0.35, 0.15),
            },
        ];
        // Add 40 more valid lights to verify MAX_HALO_LIGHTS cap.
        for i in 0..40 {
            candidates.push(PracticalLight {
                position: Vec3::new(((i % 5) as f32 - 2.0) * 1.5, 0.5, -12.0 - (i as f32) * 0.5),
                reach: 5.0,
                color: Vec3::new(0.8, 0.5, 0.2),
            });
        }

        let selected = select_halo_lights(&candidates, view_from_world, clip_from_view);
        assert_eq!(selected.len(), MAX_HALO_LIGHTS);
        // Closest/brightest torch is first, converted to +Z camera-forward coordinates.
        assert!((selected[0].pos_radius.z - 6.0).abs() < 1e-4);
        assert!((selected[0].pos_radius.x - 0.5).abs() < 1e-4);
    }

    #[test]
    fn parse_light_halos_env_defaults_on_and_handles_off_flags() {
        assert!(parse_light_halos_env(None));
        assert!(parse_light_halos_env(Some("1")));
        assert!(parse_light_halos_env(Some("on")));
        assert!(!parse_light_halos_env(Some("0")));
        assert!(!parse_light_halos_env(Some("off")));
        assert!(!parse_light_halos_env(Some("false")));
        assert!(!parse_light_halos_env(Some("vanilla")));
    }

    #[test]
    fn light_halos_scratch_allocates_only_above_1080p_and_releases_on_downsize() {
        use std::cell::Cell;

        let hd = Extent3d {
            width: 1920,
            height: 1080,
            depth_or_array_layers: 1,
        };
        let qhd = Extent3d {
            width: 2560,
            height: 1440,
            depth_or_array_layers: 1,
        };
        let uhd = Extent3d {
            width: 3840,
            height: 2160,
            depth_or_array_layers: 1,
        };

        assert_eq!(halo_scratch_extent(hd), None);
        assert_eq!(
            halo_scratch_extent(qhd),
            Some(Extent3d {
                width: 1280,
                height: 720,
                depth_or_array_layers: 1,
            })
        );
        assert_eq!(
            halo_scratch_extent(uhd),
            Some(Extent3d {
                width: 1920,
                height: 1080,
                depth_or_array_layers: 1,
            })
        );

        let created = Cell::new(0usize);
        let mut slot = HalfResSlot::<Extent3d>::default();
        let make = |size: Extent3d| {
            created.set(created.get() + 1);
            size
        };

        // 1080p -> direct pass, zero scratch allocation.
        slot.sync(halo_scratch_extent(hd), make);
        assert!(slot.target.is_none());
        assert_eq!(created.get(), 0);

        // 4K -> allocates 1080p half-res scratch once and reuses across frames.
        slot.sync(halo_scratch_extent(uhd), make);
        assert_eq!(slot.target, halo_scratch_extent(uhd));
        assert_eq!(created.get(), 1);
        slot.sync(halo_scratch_extent(uhd), make);
        assert_eq!(created.get(), 1);

        // Resize to 1440p -> reallocates to 720p half-res scratch.
        slot.sync(halo_scratch_extent(qhd), make);
        assert_eq!(slot.target, halo_scratch_extent(qhd));
        assert_eq!(created.get(), 2);

        // Resize back to 1080p -> releases half-res scratch cleanly.
        slot.sync(halo_scratch_extent(hd), make);
        assert!(slot.target.is_none());
        assert_eq!(slot.size, None);
    }

    #[test]
    fn practical_halo_color_compresses_baked_intensity_and_preserves_chromaticity() {
        assert_eq!(practical_halo_color(Vec3::new(-1.0, -0.5, 0.0), 1.0), None);
        assert_eq!(practical_halo_color(Vec3::new(2.0, 1.0, 0.5), 0.0), None);
        assert_eq!(practical_halo_color(Vec3::new(2.0, 1.0, 0.5), -0.5), None);

        let sword = practical_halo_color(Vec3::new(1.6, 0.6, 0.2), 1.0).unwrap();
        let campfire = practical_halo_color(Vec3::new(2.4, 0.9, 0.3), 1.0).unwrap();
        let bright_fire = practical_halo_color(Vec3::new(3.2, 1.2, 0.4), 1.0).unwrap();
        let extreme = practical_halo_color(Vec3::new(19.8, 7.425, 2.475), 1.0).unwrap();

        // Chromaticity ratios match pure linearised `(1.0, 0.375, 0.125)` across all intensities.
        let expected_chroma = uniform_rgb(Vec3::new(1.0, 0.375, 0.125));
        for c in [sword, campfire, bright_fire, extreme] {
            assert!((c.y / c.x - expected_chroma.y).abs() < 1e-5);
            assert!((c.z / c.x - expected_chroma.z).abs() < 1e-5);
            assert!(luminance(c) >= MIN_LIGHT_LUMA);
        }
        // Monotonic and bounded below 1 / 0.65 (~1.54), preventing intensity^2.2 blowout.
        assert!(sword.x < campfire.x && campfire.x < bright_fire.x && bright_fire.x < extreme.x);
        assert!(extreme.x < 1.0 / 0.65);
    }

    #[test]
    fn collect_practical_lights_deduplicates_dual_domain_vfx_and_keeps_figure_only_vfx() {
        use paragon_core::rendering::lights::manager::{Flicker, LightManager, NewLight};
        use paragon_core::rendering::lights::node::{Domain, LightKind, PointLight, SceneLight};

        let point = |at: [f32; 3], domain: Domain, is_static: bool, variation: f32| NewLight {
            light: SceneLight::new(
                LightKind::Point(PointLight::new([2.4, 0.9, 0.3, 1.0], 8.0, is_static, 0)),
                paragon_core::math::Vec3::new(at[0], at[1], at[2]),
                domain,
                None,
            ),
            flicker: Flicker {
                variation,
                period: 0.1,
                period_delta: 0.0,
            },
        };

        let mut manager = LightManager::new(3);
        manager.add_model([
            // Flickering static campfire -> included.
            point([0.0, 0.0, 0.0], Domain::Level, true, 0.25),
            // Steady static room fill -> excluded.
            point([1.0, 0.0, 0.0], Domain::Level, true, 0.0),
            // Flickering figure static fill -> excluded.
            point([0.0, 0.0, 0.0], Domain::Figures, true, 0.25),
            // Dual-domain VFX pair (e.g. Flaming Weapons) at identical node -> deduplicated to 1.
            point([3.0, 0.0, 0.0], Domain::Level, false, 0.0),
            point([3.01, 0.0, 0.0], Domain::Figures, false, 0.0),
            // Standalone FigureDynamic VFX at distinct position -> kept.
            point([6.0, 0.0, 0.0], Domain::Figures, false, 0.0),
        ]);

        let mut collected = Vec::new();
        collect_practical_lights(&manager, &GlobalTransform::IDENTITY, &mut collected);
        assert_eq!(collected.len(), 3);
        let xs: Vec<f32> = collected.iter().map(|l| l.position.x).collect();
        assert_eq!(xs, [0.0, 3.0, 6.0]);
    }

    #[test]
    fn select_halo_lights_clamps_halo_radius_within_tight_bounds() {
        let proj = PerspectiveProjection {
            fov: std::f32::consts::FRAC_PI_3,
            aspect_ratio: 16.0 / 9.0,
            near: 0.1,
            far: 500.0,
            ..default()
        };
        let clip_from_view = proj.get_clip_from_view();
        let candidates = [
            PracticalLight {
                position: Vec3::new(-1.0, 0.0, -6.0),
                reach: 0.5,
                color: Vec3::new(0.9, 0.1, 0.01),
            },
            PracticalLight {
                position: Vec3::new(0.0, 0.0, -6.0),
                reach: 5.0,
                color: Vec3::new(0.9, 0.1, 0.01),
            },
            PracticalLight {
                position: Vec3::new(1.0, 0.0, -6.0),
                reach: 15.0,
                color: Vec3::new(0.9, 0.1, 0.01),
            },
        ];
        let selected = select_halo_lights(&candidates, Mat4::IDENTITY, clip_from_view);
        assert_eq!(selected.len(), 3);
        let mut by_x: Vec<(f32, f32)> = selected.iter().map(|h| (h.pos_radius.x, h.pos_radius.w)).collect();
        by_x.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!((by_x[0].1 - MIN_HALO_RADIUS).abs() < 1e-5);
        assert!((by_x[1].1 - 5.0 * HALO_RADIUS_SCALE).abs() < 1e-5);
        assert!((by_x[2].1 - MAX_HALO_RADIUS).abs() < 1e-5);
    }
}
