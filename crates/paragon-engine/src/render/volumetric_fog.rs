//! Real-Time Shadowed 3D Volumetric Fog running in `Core3d` after XeGTAO and before Sun Shafts /
//! Distance Blur / HDR Bloom.
//!
//! Two MSAA-compatible linear HDR passes (`@if(VOLUMETRIC_FOG_MSAA)`):
//! 1. Half-resolution `Rgba16Float` 36-step stratified raymarch sampling Bevy's 3-cascade
//!    directional shadow maps via [`MeshViewBindGroup`] plus a one-shot full-level `1024×1024`
//!    static macro sun-depth map ([`macro_shadow`]) for distant cliffs, bridges, arches, and
//!    mountains, with height-layered valley mist, drifting 3D world-space fog banks, and AgX-aware
//!    solar scattering.
//! 2. Full-resolution 5×5 wide-stride depth-aware bilateral upsample composited directly onto
//!    `ViewTarget` (`scene * transmittance + inscatter`, preserving alpha).
//!
//! Automatically disables at zero GPU/VRAM cost when `GraphicsEnhancements::distant_fog` is false,
//! when `realtime_shadows` is off, indoors, on Fade skies, or in full tactical zoom.

mod macro_shadow;

use crate::render::enhancements::GraphicsEnhancements;
use crate::render::frame::GameFrameEffects;
use crate::render::frame_space::{luminance, sanitize_fog_rgb, srgb_to_linear_rgb};
use crate::render::pre_render::{
    CachedBindGroup, CachedDepthView, ScratchTarget, effective_viewport, fullscreen_pipeline, lens_proj, viewport_uv,
};
use crate::render::render_path::AreaLook;
use crate::render::sun_shafts::{sky_depth_threshold, smoothstep};
use bevy::asset::embedded_asset;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::pbr::{
    MeshPipelineSystems, MeshPipelineViewLayoutKey, MeshPipelineViewLayouts, MeshViewBindGroup, ViewKeyCache,
};
use bevy::prelude::*;
use bevy::render::mesh::RenderMesh;
use bevy::render::mesh::allocator::MeshAllocator;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation,
    BlendState, Buffer, BufferId, CachedRenderPipelineId, ColorTargetState, ColorWrites, CompareFunction, Extent3d,
    FilterMode, LoadOp, Operations, PipelineCache, RenderPassColorAttachment, RenderPassDescriptor,
    RenderPipelineDescriptor, Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages, ShaderType,
    SpecializedMeshPipelines, StoreOp, TextureFormat, TextureSampleType, TextureViewId, UniformBuffer,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::view::{ExtractedView, Msaa, ViewDepthStencilTexture, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use std::collections::HashMap;

const VOL_FORMAT: TextureFormat = TextureFormat::Rgba16Float;
/// `SplitBlend` (`0` close to `1` tactical) range over which volumetric fog smoothly fades out.
const TACTICAL_FADE_START: f32 = 0.25;
const TACTICAL_FADE_END: f32 = 0.55;
/// Near start distance (m) before volumetric fog begins accumulating (keeps foreground crisp & rich).
const START_DISTANCE: f32 = 14.0;
/// Calibrated distant volumetric fog tuning (equivalent to the tested 50% level).
const FOG_DENSITY: f32 = 0.0034;
const FOG_SUN_SCATTER: f32 = 1.45;
const FOG_AMBIENT_SCATTER: f32 = 0.68;
const FOG_HEIGHT_FALLOFF: f32 = 0.040;
const FOG_PHASE_G: f32 = 0.42;
const FOG_MAX_DISTANCE: f32 = 225.0;
const FOG_MIN_TRANSMITTANCE: f32 = 0.82;
const FOG_STEPS: u32 = 36;

/// Uniform parameters for `dao_volumetric_fog.wesl`.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub(crate) struct VolumetricFogUniform {
    /// `(lens_x, lens_y, proj_c22, proj_c32)` extracted from `clip_from_view`.
    pub(crate) lens_proj: Vec4,
    /// Camera origin and size in target UV.
    pub(crate) viewport: Vec4,
    /// `(sun_rgb * sun_scatter_gain, phase_g)` in linear HDR.
    pub(crate) sun_color_g: Vec4,
    /// `(ambient_rgb * ambient_gain, base_density)` in linear HDR.
    pub(crate) ambient_density: Vec4,
    /// `(height_falloff, valley_y0, start_dist, sky_depth_threshold)`.
    pub(crate) height_params: Vec4,
    /// `(1.0 / half_w, 1.0 / half_h, max_march_dist, min_transmittance)`.
    pub(crate) march_params: Vec4,
    /// `(steps as f32, tactical_keep, 0.0, 0.0)`.
    pub(crate) step_params: Vec4,
    /// Reverse-Z orthographic sun projection for the one-shot full-level static macro shadow map.
    pub(crate) macro_clip_from_world: Mat4,
    /// `(macro_texel_size_m, macro_valid_flag, 0.0, 0.0)`.
    pub(crate) macro_texel_valid: Vec4,
    /// `(to_sun_ws.x, to_sun_ws.y, to_sun_ws.z, use_live_cascades_flag)` in Bevy Y-up world space.
    pub(crate) sun_dir_flags: Vec4,
}

/// Evaluates DAO's exact Rayleigh + Mie sky in-scattering (`dao_sky.wesl:64-75, 101`) in linear HDR
/// for a given `cos_sun` (`-1..1`) and elevation angle `phi` (radians).
///
/// Using the sky shader's own scattering formula instead of raw `AtmoSunColor` (which is pre-Rayleigh
/// and often strongly red-shifted, e.g. `[0.74, 0.32, 0.14]` in Redcliffe) produces the exact golden
/// sunlit hue and ambient sky color actually visible on each level's sky dome.
fn eval_sky_inscatter_linear(sky: &crate::render::material::sky::DaoSkyParams, cos_sun: f32, phi: f32) -> Vec3 {
    let cos_c = cos_sun.clamp(-1.0, 1.0);
    let gamma = cos_c.acos();
    let theta = cos_c.max(0.0);
    let path = 170_000.0 * (0.39 + 0.09 * (2.0 * phi).cos() + 1.0 / (1.0 + 25.0 * gamma * gamma));

    let c0 = sky.params[0];
    let c1 = sky.params[1];
    let c2 = sky.params[2];
    let c3 = sky.params[3];
    let beta = c1.truncate();
    let bp = beta * path;
    let extinction = Vec3::new((-bp.x * bp.x).exp(), (-bp.y * bp.y).exp(), (-bp.z * bp.z).exp());
    let hg = (c0.x - c0.y * theta).max(1e-6).powf(1.5);
    let scatter = (c3.truncate() * (2.0 + 0.5 * theta * theta) + c2.truncate() / hg) / beta.max(Vec3::splat(1e-12));
    let sun = Vec3::new(c1.w, c2.w, c3.w).max(Vec3::ZERO);
    // Saturate authored sky in-scattering to [0, 1] before gamma decode (matching DX9 Sky.psh's
    // saturated output so high AtmoSunIntensity like Redcliffe's 17.38 reads as honey-gold rather
    // than exploding red quadratically via pow(2.2)).
    let authored = (scatter * sun * (Vec3::ONE - extinction)).clamp(Vec3::ZERO, Vec3::ONE);
    srgb_to_linear_rgb(authored)
}

/// Conditions `AreaLook::sun` (when present on chunked terrain levels) and DAO's evaluated sunlit
/// sky color (also available on room-based outdoor cities like Denerim where `AreaLook::sun` is
/// `None`) into natural golden linear HDR sunlight for volumetric fog.
fn condition_volumetric_sun(
    sun_color_authored: Option<Vec3>,
    sky: &crate::render::material::sky::DaoSkyParams,
) -> Option<Vec3> {
    let sky_sun = eval_sky_inscatter_linear(sky, 0.90, 0.16);
    let sky_luma = luminance(sky_sun);

    let (comp_luma, light_hue) = if let Some(authored) = sun_color_authored {
        let raw = srgb_to_linear_rgb(sanitize_fog_rgb(authored));
        let luma = luminance(raw);
        if luma.is_finite() && luma > 1e-4 {
            let compressed = raw / (1.0 + raw.max_element() * 0.45);
            let cl = luminance(compressed).max(1e-4);
            (cl, Some(compressed / cl))
        } else {
            (0.0, None)
        }
    } else {
        (0.0, None)
    };

    if light_hue.is_none() && (!sky_luma.is_finite() || sky_luma <= 1e-4) {
        return None;
    }

    // Sample DAO's own sky scattering ~25 deg off the sun near the horizon to pick up BOTH the
    // sky's sunlit brightness and warm/cool tint. For warm skies (like Redcliffe), constrain the
    // linear hue to a true sub-AgX golden gamut (G in 0.56..0.64 R, B in 0.07..0.13 R) so that
    // after `dao_frame.wesl`'s AgX highlight roll-off and area saturation (`0.85`), sunlit mist
    // renders as rich honey-gold rather than bleaching into pale cream or shifting rust-red.
    let mut sun_hue = match (light_hue, sky_luma.is_finite() && sky_luma > 1e-4) {
        (Some(lh), true) => {
            let sky_hue = (sky_sun / sky_luma).clamp(Vec3::splat(0.10), Vec3::splat(2.0));
            lh.lerp(sky_hue, 0.72)
        }
        (None, true) => (sky_sun / sky_luma).clamp(Vec3::splat(0.10), Vec3::splat(2.0)),
        (Some(lh), false) => lh * Vec3::new(1.12, 0.88, 0.32),
        (None, false) => return None,
    };
    let sky_is_warm = sky_luma > 1e-4 && sky_sun.x > sky_sun.z * 1.35;
    if sun_hue.x > sun_hue.z {
        if sky_is_warm {
            sun_hue.y = sun_hue.y.clamp(sun_hue.x * 0.56, sun_hue.x * 0.64);
            sun_hue.z = sun_hue.z.clamp(sun_hue.x * 0.07, sun_hue.x * 0.13);
        } else {
            sun_hue.y = sun_hue.y.max(sun_hue.x * 0.74);
            sun_hue.z = sun_hue.z.clamp(sun_hue.x * 0.28, sun_hue.y * 0.84);
        }
    }
    let norm = luminance(sun_hue).max(1e-4);
    let sky_energy = (sky_luma * 2.2 / (1.0 + sky_luma * 3.5)).min(0.38);
    let effective_luma = comp_luma.max(sky_energy).min(0.38);
    Some((sun_hue / norm) * effective_luma)
}

/// Builds `dao_volumetric_fog.wesl`'s uniform block, or returns `None` when volumetric fog should
/// skip (disabled, real-time shadows off, indoor/Fade level, black sun, or full tactical zoom).
#[expect(clippy::too_many_arguments, reason = "pure uniform builder from extracted state")]
pub(crate) fn volumetric_fog_uniform(
    clip_from_view: Mat4,
    eye_y: f32,
    level_min_y: Option<f32>,
    look: &AreaLook,
    enabled: bool,
    realtime_shadows: bool,
    split_blend: f32,
    size: Extent3d,
    viewport: UVec4,
) -> Option<VolumetricFogUniform> {
    if !enabled || !realtime_shadows {
        return None;
    }
    let sky = look.sky?;
    if sky.disc_toward.w > 0.5 {
        return None;
    }
    // Support both chunked outdoor terrain levels (`look.sun == Some`) and room-based outdoor
    // cities/courtyards like Denerim Market (`look.sun == None`, `look.sky == Some` with the sky
    // dome's sun direction and scattering params).
    let (sun_dir_game, sun_color_authored, use_live_cascades) = if let Some((dir, color)) = look.sun {
        (dir, Some(color), 1.0_f32)
    } else {
        let sky_dir = sky.sun_direction.truncate();
        if !sky_dir.is_finite() || sky_dir.length_squared() <= 0.01 {
            return None;
        }
        (sky_dir, None, 0.0_f32)
    };
    let to_sun_ws = -crate::coords::to_bevy(sun_dir_game).normalize_or(Vec3::NEG_Y);
    let sun_linear = condition_volumetric_sun(sun_color_authored, &sky)?;
    let tactical_keep = 1.0 - smoothstep(TACTICAL_FADE_START, TACTICAL_FADE_END, split_blend);
    if tactical_keep <= 1e-4 {
        return None;
    }

    let sun_luma = luminance(sun_linear);
    let day_factor = smoothstep(0.015, 0.22, sun_luma);
    let moon_scale = if look.sky_has_sun { 1.0 } else { 0.25 };
    let sun_scatter = sun_linear * (FOG_SUN_SCATTER * day_factor * moon_scale);

    // Sky-lit ambient mist radiance evaluated from DAO's own anti-sun horizon sky blended gently
    // with the area's `AtmoFogColor`, so shadowed mist harmonizes seamlessly with the sky dome
    // (cool blue in blue-sky areas, soft overcast grey-gold in Redcliffe) without purple/red casts.
    let base_fog_lin = look
        .fog
        .map_or_else(
            || srgb_to_linear_rgb(sky.fog_colour.truncate()),
            |(c, _, _)| srgb_to_linear_rgb(c),
        )
        .max(Vec3::ZERO);
    let sky_away = eval_sky_inscatter_linear(&sky, -0.35, 0.24);
    let sky_away_luma = luminance(sky_away);
    let amb_hue = if sky_away_luma.is_finite() && sky_away_luma > 1e-4 {
        let mut s_hue = (sky_away / sky_away_luma).clamp(Vec3::splat(0.55), Vec3::splat(1.50));
        if s_hue.x > s_hue.z {
            // Keep shadowed horizon mist neutral-warm/slate rather than rust-red.
            s_hue.y = s_hue.y.max(s_hue.x * 0.86);
            s_hue.z = s_hue.z.max(s_hue.x * 0.70);
        }
        let f_luma = luminance(base_fog_lin);
        let blended = if f_luma > 1e-4 {
            let f_hue = (base_fog_lin / f_luma).clamp(Vec3::splat(0.60), Vec3::splat(1.40));
            s_hue.lerp(f_hue, 0.45)
        } else {
            s_hue
        };
        blended / luminance(blended).max(1e-4)
    } else {
        Vec3::ONE
    };
    let sky_luma = (sky_away_luma * 0.14)
        .max(luminance(base_fog_lin) * 0.75)
        .clamp(0.026, 0.085)
        * (0.18 + 0.82 * day_factor)
        * (0.30 + 0.70 * moon_scale);
    let ambient = amb_hue * (sky_luma * FOG_AMBIENT_SCATTER);

    // Anchor the dense valley mist floor just below camera/water level (`eye_y - 12..eye_y - 2 m`)
    // rather than deep underground cliff-skirt bounds (`eye_y - 45 m`), so dense mist pools right
    // along rivers, lakes, and cliff bases while thinning sharply up toward castles and peaks.
    let y0 = match level_min_y {
        Some(min_y) if min_y.is_finite() => min_y.clamp(eye_y - 12.0, eye_y - 2.0),
        _ => eye_y - 6.0,
    };
    let march = crate::render::post_scratch_extent(size);

    Some(VolumetricFogUniform {
        lens_proj: lens_proj(clip_from_view),
        viewport: viewport_uv(viewport, size),
        sun_color_g: sun_scatter.extend(FOG_PHASE_G),
        ambient_density: ambient.extend(FOG_DENSITY),
        height_params: Vec4::new(
            FOG_HEIGHT_FALLOFF,
            y0,
            START_DISTANCE,
            sky_depth_threshold(clip_from_view),
        ),
        march_params: Vec4::new(
            1.0 / (march.width as f32),
            1.0 / (march.height as f32),
            FOG_MAX_DISTANCE,
            FOG_MIN_TRANSMITTANCE,
        ),
        step_params: Vec4::new(FOG_STEPS as f32, tactical_keep, 0.0, 0.0),
        macro_clip_from_world: Mat4::IDENTITY,
        macro_texel_valid: Vec4::ZERO,
        sun_dir_flags: to_sun_ws.extend(use_live_cascades),
    })
}

/// Extracted `SplitBlend` and `LevelBounds.min.y` in the render world for volumetric fog.
#[derive(Resource, Default, Clone, Copy)]
struct ExtractedVolumetricContext {
    split_blend: f32,
    level_min_y: Option<f32>,
}

fn extract_volumetric_context(
    split: Extract<Option<Res<crate::camera::projection::SplitBlend>>>,
    bounds: Extract<Option<Res<crate::world::level::LevelBounds>>>,
    mut out: ResMut<ExtractedVolumetricContext>,
) {
    out.split_blend = split.as_deref().map_or(0.0, |s| s.0);
    out.level_min_y = bounds.as_deref().filter(|b| b.max.y > b.min.y).map(|b| b.min.y);
}

/// Registers the 2-pass MSAA-compatible real-time shadowed 3D volumetric fog pass in `Core3d`
/// after XeGTAO and before Sun Shafts / Distance Blur / Super Resolution.
pub(crate) fn register(app: &mut App) {
    if app
        .world()
        .contains_resource::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
    {
        embedded_asset!(app, "shaders/dao_volumetric_fog.wesl");
        embedded_asset!(app, "shaders/dao_macro_shadow.wesl");
    }
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .init_resource::<ExtractedVolumetricContext>()
        .init_resource::<VolumetricFogScratch>()
        .init_resource::<macro_shadow::ExtractedMacroShadow>()
        .init_resource::<macro_shadow::MacroShadowState>()
        .init_resource::<SpecializedMeshPipelines<macro_shadow::MacroShadowPipeline>>()
        .add_systems(
            RenderStartup,
            (
                init_volumetric_fog_pipelines.after(MeshPipelineSystems),
                macro_shadow::init_macro_shadow_pipeline,
            ),
        )
        .add_systems(
            ExtractSchedule,
            (extract_volumetric_context, macro_shadow::extract_macro_shadow),
        )
        .add_systems(
            Render,
            (
                prepare_volumetric_fog_pipelines.in_set(RenderSystems::Prepare),
                macro_shadow::prepare_macro_shadow.in_set(RenderSystems::PrepareResources),
                prepare_volumetric_fog_resources
                    .after(macro_shadow::prepare_macro_shadow)
                    .in_set(RenderSystems::PrepareResources),
            ),
        )
        .add_systems(
            Core3d,
            volumetric_fog_pass
                .after(crate::render::gtao::gtao_pass)
                .before(crate::render::sun_shafts::sun_shafts_pass)
                .in_set(Core3dSystems::EarlyPostProcess),
        );
}

#[derive(Clone, Copy)]
struct VolumetricFogPipelineIds {
    march: CachedRenderPipelineId,
    composite: CachedRenderPipelineId,
}

#[derive(Resource)]
struct VolumetricFogPipelines {
    mesh_view_layouts: MeshPipelineViewLayouts,
    single_layout: BindGroupLayoutDescriptor,
    msaa_layout: BindGroupLayoutDescriptor,
    linear_sampler: Sampler,
    macro_shadow_sampler: Sampler,
    shader: Handle<Shader>,
    vertex: bevy::render::render_resource::VertexState,
    variants: HashMap<(TextureFormat, MeshPipelineViewLayoutKey, bool), VolumetricFogPipelineIds>,
}

impl VolumetricFogPipelines {
    fn pass_layout(&self, multisampled: bool) -> &BindGroupLayoutDescriptor {
        if multisampled {
            &self.msaa_layout
        } else {
            &self.single_layout
        }
    }
}

fn make_pass_layout(multisampled: bool) -> BindGroupLayoutDescriptor {
    let label = if multisampled {
        "dao_volumetric_fog_msaa"
    } else {
        "dao_volumetric_fog_single"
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
                depth_entry,
                uniform_buffer::<VolumetricFogUniform>(false),
                texture_2d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
                texture_depth_2d(),
                sampler(SamplerBindingType::Comparison),
            ),
        ),
    )
}

fn volumetric_composite_target(format: TextureFormat) -> ColorTargetState {
    ColorTargetState {
        format,
        blend: Some(BlendState {
            color: BlendComponent {
                src_factor: BlendFactor::One,
                dst_factor: BlendFactor::SrcAlpha,
                operation: BlendOperation::Add,
            },
            alpha: BlendComponent::OVER,
        }),
        write_mask: ColorWrites::COLOR,
    }
}

fn init_volumetric_fog_pipelines(
    mut commands: Commands,
    device: Res<RenderDevice>,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
    mesh_view_layouts: Res<MeshPipelineViewLayouts>,
) {
    let linear_sampler = device.create_sampler(&SamplerDescriptor {
        label: Some("dao_volumetric_fog_linear_sampler"),
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..default()
    });
    let macro_shadow_sampler = device.create_sampler(&SamplerDescriptor {
        label: Some("dao_volumetric_macro_shadow_sampler"),
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        compare: Some(CompareFunction::GreaterEqual),
        ..default()
    });
    commands.insert_resource(VolumetricFogPipelines {
        mesh_view_layouts: mesh_view_layouts.clone(),
        single_layout: make_pass_layout(false),
        msaa_layout: make_pass_layout(true),
        linear_sampler,
        macro_shadow_sampler,
        shader: assets.load("embedded://paragon_engine/render/shaders/dao_volumetric_fog.wesl"),
        vertex: fullscreen.to_vertex_state(),
        variants: HashMap::new(),
    });
}

fn prepare_volumetric_fog_pipelines(
    mut pipelines: ResMut<VolumetricFogPipelines>,
    enhancements: Option<Res<GraphicsEnhancements>>,
    view_key_cache: Res<ViewKeyCache>,
    cache: Res<PipelineCache>,
    views: Query<(&ViewTarget, &ExtractedView, &Msaa), With<GameFrameEffects>>,
) {
    let enabled = enhancements
        .as_ref()
        .is_some_and(|e| e.realtime_shadows && e.distant_fog);
    if !enabled {
        return;
    }
    for (target, view, msaa) in &views {
        let Some(&mesh_key) = view_key_cache.get(&view.retained_view_entity) else {
            continue;
        };
        let view_layout_key: MeshPipelineViewLayoutKey = mesh_key.into();
        let format = target.main_texture_format();
        let multisampled = *msaa != Msaa::Off;
        let variant_key = (format, view_layout_key, multisampled);
        if pipelines.variants.contains_key(&variant_key) {
            continue;
        }
        let view_layout = pipelines.mesh_view_layouts.get_view_layout(view_layout_key).main_layout;
        let pass_layout = pipelines.pass_layout(multisampled).clone();
        let defs = vec![ShaderDefVal::Bool("VOLUMETRIC_FOG_MSAA".into(), multisampled)];

        let mut march_desc: RenderPipelineDescriptor = fullscreen_pipeline(
            "dao_volumetric_fog_march".into(),
            &pass_layout,
            &pipelines.vertex,
            &pipelines.shader,
            "volumetric_fog_march",
            defs.clone(),
            VOL_FORMAT.into(),
        );
        march_desc.layout = vec![view_layout.clone(), pass_layout.clone()];
        let march = cache.queue_render_pipeline(march_desc);

        let mut comp_desc: RenderPipelineDescriptor = fullscreen_pipeline(
            "dao_volumetric_fog_composite".into(),
            &pass_layout,
            &pipelines.vertex,
            &pipelines.shader,
            "volumetric_fog_composite",
            defs,
            volumetric_composite_target(format),
        );
        comp_desc.layout = vec![view_layout, pass_layout];
        let composite = cache.queue_render_pipeline(comp_desc);

        pipelines
            .variants
            .insert(variant_key, VolumetricFogPipelineIds { march, composite });
    }
}

#[derive(Resource, Default)]
struct VolumetricFogScratch {
    vol_tex: Option<ScratchTarget>,
    half_size: Option<Extent3d>,
    uniform: UniformBuffer<VolumetricFogUniform>,
    active: bool,
}

#[expect(clippy::too_many_arguments, reason = "Bevy render prepare system parameters")]
fn prepare_volumetric_fog_resources(
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    enhancements: Option<Res<GraphicsEnhancements>>,
    area_look: Option<Res<AreaLook>>,
    ctx: Res<ExtractedVolumetricContext>,
    macro_shadow: Res<macro_shadow::MacroShadowState>,
    mut scratch: ResMut<VolumetricFogScratch>,
    views: Query<
        (
            &ViewTarget,
            &ExtractedView,
            Option<&bevy::camera::MainPassResolutionOverride>,
        ),
        With<GameFrameEffects>,
    >,
) {
    scratch.active = false;
    let (enabled, realtime_shadows) = enhancements
        .as_ref()
        .map_or((false, false), |e| (e.distant_fog, e.realtime_shadows));
    let Some((look, (target, view, resolution_override))) = (enabled && realtime_shadows)
        .then(|| area_look.as_deref().zip(views.iter().next()))
        .flatten()
    else {
        scratch.vol_tex = None;
        scratch.half_size = None;
        return;
    };
    let size = target.main_texture().size();
    let viewport = effective_viewport(view.viewport, resolution_override);
    let eye_y = view.world_from_view.translation().y;
    let Some(mut uniform) = volumetric_fog_uniform(
        view.clip_from_view,
        eye_y,
        ctx.level_min_y,
        look,
        enabled,
        realtime_shadows,
        ctx.split_blend,
        size,
        viewport,
    ) else {
        return;
    };
    if macro_shadow.valid || macro_shadow.needs_bake {
        uniform.macro_clip_from_world = macro_shadow.clip_from_world;
        uniform.macro_texel_valid = Vec4::new(macro_shadow.texel_size, 1.0, 0.0, 0.0);
    }
    let march = crate::render::post_scratch_extent(size);
    if scratch.half_size != Some(march) {
        scratch.vol_tex = Some(ScratchTarget::new(
            &device,
            march,
            VOL_FORMAT,
            "dao_volumetric_fog_half",
        ));
        scratch.half_size = Some(march);
    }
    scratch.uniform.set(uniform);
    scratch.uniform.write_buffer(&device, &queue);
    scratch.active = true;
}

type VolumetricFogView<'w, 's> = ViewQuery<
    'w,
    's,
    (
        &'static ViewTarget,
        &'static ViewDepthStencilTexture,
        &'static ExtractedView,
        &'static MeshViewBindGroup,
    ),
    With<GameFrameEffects>,
>;

type FogBindKey = (bool, TextureViewId, BufferId, TextureViewId, TextureViewId);

#[derive(Default)]
struct VolumetricFogBindGroups {
    depth_cache: CachedDepthView,
    march_bg: CachedBindGroup<FogBindKey>,
    composite_bg: CachedBindGroup<FogBindKey>,
    dummy_tex: Option<ScratchTarget>,
    dummy_depth: Option<ScratchTarget>,
}

impl VolumetricFogBindGroups {
    fn clear(&mut self) {
        self.depth_cache.clear();
        self.march_bg.clear();
        self.composite_bg.clear();
    }
}

#[expect(clippy::too_many_arguments, reason = "Bevy Core3d render pass system parameters")]
fn volumetric_fog_pass(
    view: VolumetricFogView,
    pipelines: Res<VolumetricFogPipelines>,
    scratch: Res<VolumetricFogScratch>,
    mut macro_shadow: ResMut<macro_shadow::MacroShadowState>,
    meshes: Res<RenderAssets<RenderMesh>>,
    allocator: Res<MeshAllocator>,
    view_key_cache: Res<ViewKeyCache>,
    cache: Res<PipelineCache>,
    mut bind_groups: Local<VolumetricFogBindGroups>,
    mut ctx: RenderContext,
) {
    if !scratch.active {
        bind_groups.clear();
        return;
    }
    let (target, depth, extracted_view, view_bind_group) = view.into_inner();
    let Some(&mesh_key) = view_key_cache.get(&extracted_view.retained_view_entity) else {
        return;
    };
    let view_layout_key: MeshPipelineViewLayoutKey = mesh_key.into();
    let multisampled = depth.texture().sample_count() > 1;
    let Some(ids) = pipelines
        .variants
        .get(&(target.main_texture_format(), view_layout_key, multisampled))
    else {
        return;
    };
    let (Some(march_pipe), Some(composite_pipe)) = (
        cache.get_render_pipeline(ids.march),
        cache.get_render_pipeline(ids.composite),
    ) else {
        return;
    };
    let (Some(vol_tex), Some(uniform_binding), Some(uniform_id)) = (
        scratch.vol_tex.as_ref(),
        scratch.uniform.binding(),
        scratch.uniform.buffer().map(Buffer::id),
    ) else {
        return;
    };

    // One-shot static macro sun-depth bake (no-op on steady-state frames after area load).
    macro_shadow::bake_macro_shadow_if_needed(&mut macro_shadow, &meshes, &allocator, &cache, &mut ctx);

    let bgs = &mut *bind_groups;
    let Some(depth_view) = bgs.depth_cache.get_or_create(depth, "dao_volumetric_fog_depth") else {
        return;
    };
    let device = ctx.render_device();
    let dummy = bgs.dummy_tex.get_or_insert_with(|| {
        ScratchTarget::new(
            device,
            Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            VOL_FORMAT,
            "dao_volumetric_fog_dummy",
        )
    });
    let dummy_depth = bgs.dummy_depth.get_or_insert_with(|| {
        ScratchTarget::new(
            device,
            Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            macro_shadow::MACRO_SHADOW_FORMAT,
            "dao_volumetric_macro_shadow_dummy",
        )
    });
    let macro_view = macro_shadow.depth_view().unwrap_or(&dummy_depth.view);
    let macro_id = macro_view.id();

    let layout = cache.get_bind_group_layout(pipelines.pass_layout(multisampled));
    let depth_id = depth_view.id();

    // March pass binds dummy texture at slot 2 so vol_tex is never simultaneously sampled & rendered.
    let march_bg = bgs
        .march_bg
        .get_or_create((multisampled, depth_id, uniform_id, dummy.view.id(), macro_id), || {
            device.create_bind_group(
                "dao_volumetric_fog_march_bg",
                &layout,
                &BindGroupEntries::sequential((
                    depth_view,
                    uniform_binding.clone(),
                    &dummy.view,
                    &pipelines.linear_sampler,
                    macro_view,
                    &pipelines.macro_shadow_sampler,
                )),
            )
        });
    let composite_bg = bgs.composite_bg.get_or_create(
        (multisampled, depth_id, uniform_id, vol_tex.view.id(), macro_id),
        || {
            device.create_bind_group(
                "dao_volumetric_fog_composite_bg",
                &layout,
                &BindGroupEntries::sequential((
                    depth_view,
                    uniform_binding,
                    &vol_tex.view,
                    &pipelines.linear_sampler,
                    macro_view,
                    &pipelines.macro_shadow_sampler,
                )),
            )
        },
    );

    let encoder = ctx.command_encoder();
    {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("dao_volumetric_fog_march"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &vol_tex.view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(default()),
                    store: StoreOp::Store,
                },
            })],
            ..default()
        });
        pass.set_pipeline(march_pipe);
        pass.set_bind_group(0, &view_bind_group.main, &view_bind_group.main_offsets);
        pass.set_bind_group(1, march_bg, &[]);
        pass.draw(0..3, 0..1);
    }
    {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("dao_volumetric_fog_composite"),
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
        pass.set_pipeline(composite_pipe);
        pass.set_bind_group(0, &view_bind_group.main, &view_bind_group.main_offsets);
        pass.set_bind_group(1, composite_bg, &[]);
        pass.draw(0..3, 0..1);
    }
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

    fn redcliffe_look() -> AreaLook {
        let values = |name: &str| -> Option<Vec<f32>> {
            match name {
                "AtmoSunColor" => Some(vec![0.74, 0.32, 0.14]),
                "AtmoSunIntensity" => Some(vec![17.37801]),
                "AtmoFogColor" => Some(vec![0.16, 0.19, 0.16]),
                _ => None,
            }
        };
        let sun_dir = Vec3::new(0.6, -0.5, -0.62).normalize();
        let sky = crate::render::material::sky::sky_params(&values, sun_dir);
        AreaLook {
            sun: Some((sun_dir, Vec3::new(0.85, 0.65, 0.45))),
            fog: Some((Vec3::new(0.16, 0.19, 0.16), 0.007874, 0.85)),
            sky: Some(sky),
            sky_has_sun: true,
            ..Default::default()
        }
    }

    #[test]
    fn volumetric_fog_gates_on_mode_shadows_outdoor_sky_and_tactical_zoom() {
        let proj = test_proj();
        let look = redcliffe_look();
        let size = Extent3d {
            width: 1920,
            height: 1080,
            depth_or_array_layers: 1,
        };
        let vp = UVec4::new(0, 0, 1920, 1080);

        assert!(volumetric_fog_uniform(proj, 5.0, Some(0.0), &look, false, true, 0.0, size, vp).is_none());
        assert!(volumetric_fog_uniform(proj, 5.0, Some(0.0), &look, true, false, 0.0, size, vp).is_none());
        assert!(volumetric_fog_uniform(proj, 5.0, Some(0.0), &look, true, true, 0.8, size, vp).is_none());
        let indoor = AreaLook { sky: None, ..look };
        assert!(volumetric_fog_uniform(proj, 5.0, Some(0.0), &indoor, true, true, 0.0, size, vp).is_none());

        let mid = volumetric_fog_uniform(proj, 5.0, Some(0.0), &look, true, true, 0.0, size, vp)
            .expect("active in Redcliffe");
        assert!((mid.ambient_density.w - FOG_DENSITY).abs() < 1e-6);
        let sun_lin = mid.sun_color_g.truncate();
        assert!(
            sun_lin.x > sun_lin.y && sun_lin.y >= sun_lin.x * 0.54 && sun_lin.z <= sun_lin.x * 0.15,
            "sunlit fog stays in sub-AgX linear golden gamut (got {sun_lin:?})"
        );
        // Simulate `dao_frame.wesl`'s exact AgX highlight compression + Redcliffe `saturation = 0.85`
        // on peak sunlit fog (~0.45 * sun_lin) to prove it grades to rich honey-gold, never pale cream.
        let agx_inset = Mat3::from_cols(
            Vec3::new(0.84, 0.075, 0.022),
            Vec3::new(0.135, 0.84, 0.138),
            Vec3::new(0.025, 0.085, 0.84),
        );
        let agx_outset = agx_inset.inverse();
        let peak_inscatter = (sun_lin * 0.65) + mid.ambient_density.truncate() * 0.5;
        let peak = peak_inscatter.max_element();
        let compressed_fog = peak_inscatter * ((peak / (1.0 + peak * 1.72)) / peak.max(1e-5));
        let inset = agx_inset * compressed_fog;
        let compress = |v: f32| if v <= 0.5 { v } else { 1.0 - 0.25 / (v + 0.0) };
        let rolled = Vec3::new(compress(inset.x), compress(inset.y), compress(inset.z));
        let tm = (agx_outset * rolled).clamp(Vec3::ZERO, Vec3::ONE);
        let srgb = Vec3::new(tm.x.powf(1.0 / 2.2), tm.y.powf(1.0 / 2.2), tm.z.powf(1.0 / 2.2));
        let l = luminance(srgb);
        let graded = Vec3::splat(l).lerp(srgb, 0.85);
        assert!(
            graded.x > graded.y && graded.y > graded.z * 1.35 && graded.y > graded.x * 0.72,
            "AgX + Redcliffe grade outputs rich golden sunlight instead of bleached cream or rust-red (got {graded:?})"
        );
        assert!(
            luminance(mid.ambient_density.truncate()) > 0.015,
            "sky-lit distant mist is visibly illuminated even looking away from the sun"
        );
        assert!(
            luminance(sun_lin) > luminance(mid.ambient_density.truncate()) * 5.0,
            "sunlit mist stays dramatically brighter than shadowed ambient mist"
        );

        // Room-based outdoor cities like Denerim Market have `sky: Some` and `sun: None`:
        // volumetric fog must stay active using the sky dome's sun direction and macro shadow map.
        let denerim_room_outdoor = AreaLook { sun: None, ..look };
        let denerim = volumetric_fog_uniform(proj, 5.0, Some(0.0), &denerim_room_outdoor, true, true, 0.0, size, vp)
            .expect("active in room-based outdoor cities like Denerim");
        assert_eq!(
            denerim.sun_dir_flags.w, 0.0,
            "room-based outdoor levels skip room downward cascade"
        );
        assert!(denerim.sun_dir_flags.truncate().length() > 0.99);
        assert!(luminance(denerim.sun_color_g.truncate()) > 0.1);
    }
}
