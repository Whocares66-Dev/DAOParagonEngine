//! Volumetric Sunlight Shafts (Screen-Space Crepuscular Rays) running in `Core3d` after XeGTAO
//! and before HDR bloom.
//!
//! Two MSAA-compatible linear HDR passes (`@if(SUN_SHAFTS_MSAA)`):
//! 1. Half-resolution `R16Float` radial occlusion march from each pixel toward the projected sun,
//!    jittered with interleaved gradient noise to eliminate step banding.
//! 2. Full-resolution 3×3 depth-aware bilateral upsample with Mie / Henyey-Greenstein forward
//!    scattering, blended additively directly onto the linear HDR `ViewTarget` (preserving alpha).
//!
//! Automatically disables cleanly when `SunShaftsMode::Off`, in indoor/room areas, on Fade skies,
//! under opaque overcast/storm/Blight cloud cover (`AreaLook::celestial_shaft_light` is `None`),
//! on pitch-dark moonless nights, or when the sun/moon is behind/far off-screen.

use crate::render::enhancements::{GraphicsEnhancements, SunShaftsMode};
use crate::render::frame::GameFrameEffects;
use crate::render::frame_space::{luminance, srgb_to_linear_rgb};
use crate::render::material::sky::SKY_SCALE;
use crate::render::pre_render::{
    AttachmentLoad, CachedBindGroup, CachedDepthView, ScratchTarget, additive_rgb_target, draw_fullscreen,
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
    Extent3d, FilterMode, PipelineCache, Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages, ShaderType,
    TextureFormat, TextureSampleType, TextureViewId, UniformBuffer,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::view::{ExtractedView, Msaa, ViewDepthStencilTexture, ViewTarget};
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use std::collections::HashMap;

const SHAFTS_FORMAT: TextureFormat = TextureFormat::R16Float;
/// Minimum `dot(camera_forward, to_sun)` before shafts activate (smoothly faded to avoid pops).
const SUN_FACING_MIN: f32 = 0.05;
/// `dot(camera_forward, to_sun)` at which the horizon/behind-camera fade reaches full strength.
const SUN_FACING_FULL: f32 = 0.35;
/// Off-screen distance in normalized UV units where shafts begin fading out smoothly.
const OFFSCREEN_FADE_START: f32 = 0.35;
/// Off-screen distance in normalized UV units where shafts are fully faded out.
const OFFSCREEN_FADE_END: f32 = 1.15;

/// Uniform parameters for `dao_sun_shafts.wesl`.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub(crate) struct SunShaftsUniform {
    /// `(lens_x, lens_y, proj_c22, proj_c32)` extracted from `clip_from_view`.
    pub(crate) lens_proj: Vec4,
    /// Camera origin and size in target UV.
    pub(crate) viewport: Vec4,
    /// `(sun_uv.x, sun_uv.y, aspect_ratio, sky_depth_threshold)`.
    pub(crate) sun_screen: Vec4,
    /// `(sun_view_dir.x, sun_view_dir.y, sun_view_dir.z, decay)` in `+Z`-forward view space.
    pub(crate) sun_view_decay: Vec4,
    /// `(color.r, color.g, color.b, max_march_uv)` scaled by mode intensity and visibility fade.
    pub(crate) color_reach: Vec4,
    /// `(1.0 / half_width, 1.0 / half_height, steps as f32, 0.0)`.
    pub(crate) texel_steps: Vec4,
}

pub(super) fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Screen-space projection and camera-facing visibility for an authored directional sun.
pub(super) struct ProjectedSun {
    pub(super) to_sun: Vec3,
    pub(super) sun_facing: f32,
    pub(super) sun_uv: Vec2,
    pub(super) overshoot_len: f32,
    pub(super) visibility: f32,
}

/// Converts a DAO Z-up sun light-travel direction into Bevy Y-up world space and projects it into
/// normalized texture UV coordinates, returning `None` when behind the camera or faded off-screen.
pub(super) fn project_sun(
    world_from_view: GlobalTransform,
    clip_from_view: Mat4,
    clip_from_world: Option<Mat4>,
    sun_dir_game: Vec3,
    facing_range: (f32, f32),
    offscreen_fade_range: (f32, f32),
) -> Option<ProjectedSun> {
    // `AreaLook::sun.0` is the light travel direction in DAO Z-up game space; negate after
    // converting to Bevy Y-up world space to get the unit vector pointing toward the sun.
    let to_sun = -crate::coords::to_bevy(sun_dir_game).normalize_or_zero();
    if !to_sun.is_finite() || to_sun.length_squared() < 0.5 {
        return None;
    }
    let forward = world_from_view.forward().as_vec3();
    let sun_facing = forward.dot(to_sun);
    if !sun_facing.is_finite() || sun_facing <= facing_range.0 {
        return None;
    }
    let facing_fade = smoothstep(facing_range.0, facing_range.1, sun_facing);

    let view_from_world = world_from_view.to_matrix().inverse();
    let clip_from_world = clip_from_world.unwrap_or_else(|| clip_from_view * view_from_world);
    let clip = clip_from_world * to_sun.extend(0.0);
    if !clip.is_finite() || clip.w <= 1e-4 {
        return None;
    }
    let ndc = Vec2::new(clip.x / clip.w, clip.y / clip.w);
    // Bevy NDC is Y-up; texture UV is Y-down.
    let sun_uv = Vec2::new(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);

    let overshoot = ((sun_uv - Vec2::splat(0.5)).abs() - Vec2::splat(0.5)).max(Vec2::ZERO);
    let overshoot_len = overshoot.length();
    let offscreen_fade = 1.0 - smoothstep(offscreen_fade_range.0, offscreen_fade_range.1, overshoot_len);
    let visibility = facing_fade * offscreen_fade;
    if visibility <= 1e-4 {
        return None;
    }
    Some(ProjectedSun {
        to_sun,
        sun_facing,
        sun_uv,
        overshoot_len,
        visibility,
    })
}

/// Reversed-Z depth threshold at or below which a sample is treated as unoccluded sky.
///
/// `DaoSky` and `DaoClouds` disable depth writes (`raw == 0.0`), and the threshold also stays
/// safely above the sky dome's `SKY_SCALE` distance so sky pixels are never treated as occluders
/// while world geometry, trees, towers, and horizon vistas remain solid occluders.
pub(crate) fn sky_depth_threshold(clip_from_view: Mat4) -> f32 {
    let proj_c22 = clip_from_view.z_axis.z;
    let proj_c32 = clip_from_view.w_axis.z.abs().max(0.01);
    (proj_c32 / (SKY_SCALE * 0.95) - proj_c22).max(1e-5)
}

/// Linear light luminance below which crepuscular shafts stay off (keeps pitch-dark moonless
/// nights such as `stb000d` / `lel100n` / `ltm200d` free of false shafts while preserving moonlit
/// camps like `brc999d` at `0.103` and hazy daytime forests like `brc100d` / `ost100d`).
const SHAFT_LUMA_MIN: f32 = 0.045;
/// Linear light luminance at which crepuscular shafts reach full luminance response.
const SHAFT_LUMA_FULL: f32 = 0.095;

/// Conditions `AreaLook::celestial_shaft_light`'s authored RGB (decoded once into working linear
/// HDR) into an atmospheric shaft tint: warms golden daylight while preserving cool silver-blue
/// moonlight hues, and gates out pitch-dark moonless nights.
fn condition_sun_color(sun_color_authored: Vec3) -> Option<Vec3> {
    let raw = srgb_to_linear_rgb(sun_color_authored).max(Vec3::ZERO);
    let luma = luminance(raw);
    if !luma.is_finite() || luma <= SHAFT_LUMA_MIN {
        return None;
    }
    let luma_gate = smoothstep(SHAFT_LUMA_MIN, SHAFT_LUMA_FULL, luma);
    // Softly compress very bright HDR sun colors while preserving hazy daytime / moonlit proportions.
    let compressed = raw / (1.0 + raw.max_element() * 0.35);
    let compressed_luma = luminance(compressed);
    let tint = if raw.x >= raw.z {
        Vec3::new(1.04, 1.00, 0.92)
    } else {
        Vec3::ONE
    };
    let atmospheric = compressed.lerp(Vec3::splat(compressed_luma), 0.20) * tint;
    Some(atmospheric * luma_gate)
}

/// Builds `dao_sun_shafts.wesl`'s uniform block, or returns `None` when shafts should be skipped
/// (disabled, indoor/no sun, black sun, behind camera, or too far off-screen).
pub(crate) fn sun_shafts_uniform(
    world_from_view: GlobalTransform,
    clip_from_view: Mat4,
    clip_from_world: Option<Mat4>,
    sun: Option<(Vec3, Vec3)>,
    mode: SunShaftsMode,
    size: Extent3d,
    viewport: UVec4,
) -> Option<SunShaftsUniform> {
    let (intensity, decay, max_march_uv, steps) = mode.params()?;
    let (sun_dir_game, sun_color_linear) = sun?;
    let tint = condition_sun_color(sun_color_linear)?;
    let projected = project_sun(
        world_from_view,
        clip_from_view,
        clip_from_world,
        sun_dir_game,
        (SUN_FACING_MIN, SUN_FACING_FULL),
        (OFFSCREEN_FADE_START, OFFSCREEN_FADE_END),
    )?;

    let sun_view_dir = Vec3::new(
        projected.to_sun.dot(world_from_view.right().as_vec3()),
        projected.to_sun.dot(world_from_view.up().as_vec3()),
        projected.sun_facing,
    )
    .normalize_or_zero();

    let march = crate::render::post_scratch_extent(size);
    let aspect = (viewport.z.max(1) as f32) / (viewport.w.max(1) as f32);
    let scaled_color = tint * (intensity * projected.visibility);

    Some(SunShaftsUniform {
        lens_proj: lens_proj(clip_from_view),
        viewport: viewport_uv(viewport, size),
        sun_screen: Vec4::new(
            projected.sun_uv.x,
            projected.sun_uv.y,
            aspect,
            sky_depth_threshold(clip_from_view),
        ),
        sun_view_decay: sun_view_dir.extend(decay),
        color_reach: scaled_color.extend(max_march_uv),
        texel_steps: Vec4::new(
            1.0 / (march.width as f32),
            1.0 / (march.height as f32),
            steps as f32,
            0.0,
        ),
    })
}

/// Registers the 2-pass MSAA-compatible volumetric sunlight shafts post-process in `Core3d`
/// after XeGTAO and before HDR bloom.
pub(crate) fn register(app: &mut App) {
    if app
        .world()
        .contains_resource::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
    {
        embedded_asset!(app, "shaders/dao_sun_shafts.wesl");
    }
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .init_resource::<SunShaftsScratch>()
        .add_systems(RenderStartup, init_sun_shafts_pipelines)
        .add_systems(
            Render,
            (
                prepare_sun_shafts_pipelines.in_set(RenderSystems::Prepare),
                prepare_sun_shafts_resources.in_set(RenderSystems::PrepareResources),
            ),
        )
        .add_systems(
            Core3d,
            sun_shafts_pass
                .after(crate::render::gtao::gtao_pass)
                .before(crate::render::super_resolution::super_resolution_upscale)
                .in_set(Core3dSystems::EarlyPostProcess),
        );
}

struct SunShaftsLayoutSet {
    march: BindGroupLayoutDescriptor,
    composite: BindGroupLayoutDescriptor,
}

#[derive(Clone, Copy)]
struct SunShaftsPipelineIds {
    march: CachedRenderPipelineId,
    composite: CachedRenderPipelineId,
}

#[derive(Resource)]
pub(crate) struct SunShaftsPipelines {
    single: SunShaftsLayoutSet,
    msaa: SunShaftsLayoutSet,
    linear_sampler: Sampler,
    shader: Handle<Shader>,
    vertex: bevy::render::render_resource::VertexState,
    variants: HashMap<(TextureFormat, bool), SunShaftsPipelineIds>,
}

impl SunShaftsPipelines {
    fn layouts(&self, msaa: bool) -> &SunShaftsLayoutSet {
        if msaa { &self.msaa } else { &self.single }
    }
}

#[derive(Resource, Default)]
pub(crate) struct SunShaftsScratch {
    half_size: Option<Extent3d>,
    shaft_tex: Option<ScratchTarget>,
    uniform: UniformBuffer<SunShaftsUniform>,
    active: bool,
}

fn make_layout_set(
    label_suffix: &str,
    depth: bevy::render::render_resource::BindGroupLayoutEntryBuilder,
) -> SunShaftsLayoutSet {
    let float_tex = texture_2d(TextureSampleType::Float { filterable: true });
    let march = BindGroupLayoutDescriptor::new(
        format!("dao_sun_shafts_march_{label_suffix}"),
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (depth, uniform_buffer::<SunShaftsUniform>(false)),
        ),
    );
    let composite = BindGroupLayoutDescriptor::new(
        format!("dao_sun_shafts_composite_{label_suffix}"),
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                depth,
                uniform_buffer::<SunShaftsUniform>(false),
                float_tex,
                sampler(SamplerBindingType::Filtering),
            ),
        ),
    );
    SunShaftsLayoutSet { march, composite }
}

fn init_sun_shafts_pipelines(
    mut commands: Commands,
    device: Res<RenderDevice>,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
) {
    let linear_sampler = device.create_sampler(&SamplerDescriptor {
        label: Some("dao_sun_shafts_linear_sampler"),
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..default()
    });
    commands.insert_resource(SunShaftsPipelines {
        single: make_layout_set("single", texture_depth_2d()),
        msaa: make_layout_set("msaa", texture_depth_2d_multisampled()),
        linear_sampler,
        shader: assets.load("embedded://paragon_engine/render/shaders/dao_sun_shafts.wesl"),
        vertex: fullscreen.to_vertex_state(),
        variants: HashMap::new(),
    });
}

fn prepare_sun_shafts_pipelines(
    enhancements: Option<Res<GraphicsEnhancements>>,
    mut pipelines: ResMut<SunShaftsPipelines>,
    cache: Res<PipelineCache>,
    views: Query<(&ViewTarget, &Msaa), With<GameFrameEffects>>,
) {
    if enhancements.as_ref().and_then(|e| e.sun_shafts.params()).is_none() {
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
        let shader_defs = vec![ShaderDefVal::Bool("SUN_SHAFTS_MSAA".into(), multisampled)];
        let march = cache.queue_render_pipeline(fullscreen_pipeline(
            "dao_sun_shafts_march".into(),
            &layouts.march,
            &pipelines.vertex,
            &pipelines.shader,
            "sun_shafts_march",
            shader_defs.clone(),
            SHAFTS_FORMAT.into(),
        ));
        let composite = cache.queue_render_pipeline(fullscreen_pipeline(
            "dao_sun_shafts_composite".into(),
            &layouts.composite,
            &pipelines.vertex,
            &pipelines.shader,
            "sun_shafts_composite",
            shader_defs,
            additive_rgb_target(format),
        ));
        pipelines
            .variants
            .insert(key, SunShaftsPipelineIds { march, composite });
    }
}

fn prepare_sun_shafts_resources(
    enhancements: Option<Res<GraphicsEnhancements>>,
    area_look: Option<Res<AreaLook>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut scratch: ResMut<SunShaftsScratch>,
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
    let mode = enhancements.as_ref().map_or(SunShaftsMode::Off, |e| e.sun_shafts);
    let sun = area_look.as_deref().and_then(AreaLook::celestial_shaft_light);
    let Some((target, view, resolution_override)) = (mode != SunShaftsMode::Off && sun.is_some())
        .then(|| views.iter().next())
        .flatten()
    else {
        scratch.shaft_tex = None;
        scratch.half_size = None;
        return;
    };
    let size = target.main_texture().size();
    let effective_viewport = effective_viewport(view.viewport, resolution_override);
    let Some(uniform) = sun_shafts_uniform(
        view.world_from_view,
        view.clip_from_view,
        view.clip_from_world,
        sun,
        mode,
        size,
        effective_viewport,
    ) else {
        return;
    };
    let march = crate::render::post_scratch_extent(size);
    if scratch.half_size != Some(march) {
        scratch.shaft_tex = Some(ScratchTarget::new(&device, march, SHAFTS_FORMAT, "dao_sun_shafts_half"));
        scratch.half_size = Some(march);
    }
    scratch.uniform.set(uniform);
    scratch.uniform.write_buffer(&device, &queue);
    scratch.active = true;
}

type SunShaftsView<'w, 's> =
    ViewQuery<'w, 's, (&'static ViewTarget, &'static ViewDepthStencilTexture), With<GameFrameEffects>>;

#[derive(Default)]
pub(crate) struct SunShaftsBindGroups {
    depth_cache: CachedDepthView,
    march: CachedBindGroup<(bool, TextureViewId, BufferId)>,
    composite: CachedBindGroup<(bool, TextureViewId, BufferId, TextureViewId)>,
}

impl SunShaftsBindGroups {
    fn clear(&mut self) {
        self.depth_cache.clear();
        self.march.clear();
        self.composite.clear();
    }
}

pub(crate) fn sun_shafts_pass(
    view: SunShaftsView,
    pipelines: Res<SunShaftsPipelines>,
    scratch: Res<SunShaftsScratch>,
    cache: Res<PipelineCache>,
    mut bind_groups: Local<SunShaftsBindGroups>,
    mut ctx: RenderContext,
) {
    if !scratch.active {
        bind_groups.clear();
        return;
    }
    let (target, depth) = view.into_inner();
    let multisampled = depth.texture().sample_count() > 1;
    let Some(ids) = pipelines.variants.get(&(target.main_texture_format(), multisampled)) else {
        return;
    };
    let (Some(march_pipe), Some(composite_pipe)) = (
        cache.get_render_pipeline(ids.march),
        cache.get_render_pipeline(ids.composite),
    ) else {
        return;
    };
    let (Some(shaft_tex), Some(uniform_binding), Some(uniform_id)) = (
        scratch.shaft_tex.as_ref(),
        scratch.uniform.binding(),
        scratch.uniform.buffer().map(Buffer::id),
    ) else {
        return;
    };

    let bgs = &mut *bind_groups;
    let Some(depth_view) = bgs.depth_cache.get_or_create(depth, "dao_sun_shafts_depth") else {
        return;
    };

    let layouts = pipelines.layouts(multisampled);
    let device = ctx.render_device();
    let depth_id = depth_view.id();

    let march_bg = bgs.march.get_or_create((multisampled, depth_id, uniform_id), || {
        device.create_bind_group(
            "dao_sun_shafts_march_bg",
            &cache.get_bind_group_layout(&layouts.march),
            &BindGroupEntries::sequential((depth_view, uniform_binding.clone())),
        )
    });
    let composite_bg = bgs
        .composite
        .get_or_create((multisampled, depth_id, uniform_id, shaft_tex.view.id()), || {
            device.create_bind_group(
                "dao_sun_shafts_composite_bg",
                &cache.get_bind_group_layout(&layouts.composite),
                &BindGroupEntries::sequential((
                    depth_view,
                    uniform_binding,
                    &shaft_tex.view,
                    &pipelines.linear_sampler,
                )),
            )
        });

    let encoder = ctx.command_encoder();

    draw_fullscreen(
        encoder,
        "dao_sun_shafts_march",
        &shaft_tex.view,
        AttachmentLoad::Clear,
        march_pipe,
        march_bg,
        &[],
    );

    draw_fullscreen(
        encoder,
        "dao_sun_shafts_composite",
        target.main_texture_view(),
        AttachmentLoad::Load,
        composite_pipe,
        composite_bg,
        &[],
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::camera::CameraProjection;

    fn test_proj(near: f32) -> (PerspectiveProjection, Mat4) {
        let proj = PerspectiveProjection {
            fov: std::f32::consts::FRAC_PI_3,
            aspect_ratio: 16.0 / 9.0,
            near,
            far: 500.0,
            ..default()
        };
        let clip = proj.get_clip_from_view();
        (proj, clip)
    }

    const VIEWPORT_720P: UVec4 = UVec4::new(0, 0, 1280, 720);

    fn size_720p() -> Extent3d {
        Extent3d {
            width: 1280,
            height: 720,
            depth_or_array_layers: 1,
        }
    }

    #[test]
    fn sun_projection_maps_center_and_corners_to_exact_uv_and_view_ray() {
        let (proj, clip_from_view) = test_proj(0.1);
        let cam = GlobalTransform::IDENTITY; // looking along Bevy -Z
        let sun_color = Vec3::new(0.85, 0.70, 0.45);

        // Sun straight ahead: to_sun_bevy = (0, 0, -1) => light_travel_bevy = (0, 0, +1) => game (0, -1, 0).
        let center_dir_game = crate::coords::to_game(Vec3::Z);
        let u = sun_shafts_uniform(
            cam,
            clip_from_view,
            None,
            Some((center_dir_game, sun_color)),
            SunShaftsMode::Subtle,
            size_720p(),
            VIEWPORT_720P,
        )
        .expect("center sun active");
        assert!((u.sun_screen.x - 0.5).abs() < 1e-5, "u={}", u.sun_screen.x);
        assert!((u.sun_screen.y - 0.5).abs() < 1e-5, "v={}", u.sun_screen.y);
        assert!(u.sun_view_decay.truncate().abs_diff_eq(Vec3::Z, 1e-5));

        // Sun at the exact top-right corner of the frustum: UV = (1.0, 0.0).
        let half_y = (proj.fov * 0.5).tan();
        let half_x = half_y * proj.aspect_ratio;
        let to_sun_corner_bevy = Vec3::new(half_x, half_y, -1.0).normalize();
        let corner_dir_game = crate::coords::to_game(-to_sun_corner_bevy);
        let corner = sun_shafts_uniform(
            cam,
            clip_from_view,
            None,
            Some((corner_dir_game, sun_color)),
            SunShaftsMode::Dramatic,
            size_720p(),
            VIEWPORT_720P,
        )
        .expect("top-right corner sun active");
        assert!((corner.sun_screen.x - 1.0).abs() < 1e-4, "u={}", corner.sun_screen.x);
        assert!(corner.sun_screen.y.abs() < 1e-4, "v={}", corner.sun_screen.y);

        // Shader view_dir at UV = (1, 0) must align exactly with sun_view_dir.
        let view_dir = Vec3::new(
            (corner.sun_screen.x - 0.5) * corner.lens_proj.x,
            (0.5 - corner.sun_screen.y) * corner.lens_proj.y,
            1.0,
        )
        .normalize();
        assert!((view_dir.dot(corner.sun_view_decay.truncate()) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn behind_camera_and_horizon_fade_disable_or_attenuate_smoothly() {
        let (_, clip_from_view) = test_proj(0.1);
        let cam = GlobalTransform::IDENTITY;
        let sun_color = Vec3::splat(0.8);

        // Sun directly behind camera: to_sun_bevy = +Z -> light_travel_bevy = -Z.
        let behind_game = crate::coords::to_game(Vec3::NEG_Z);
        assert!(
            sun_shafts_uniform(
                cam,
                clip_from_view,
                None,
                Some((behind_game, sun_color)),
                SunShaftsMode::Subtle,
                size_720p(),
                VIEWPORT_720P,
            )
            .is_none()
        );

        // Sun exactly 90 degrees overhead (DAO straight-down light (0, 0, -1)): sun_facing = 0 <= 0.05.
        assert!(
            sun_shafts_uniform(
                cam,
                clip_from_view,
                None,
                Some((Vec3::NEG_Z, sun_color)),
                SunShaftsMode::Subtle,
                size_720p(),
                VIEWPORT_720P,
            )
            .is_none()
        );

        // Camera pitched up to look at an overhead sun: becomes active!
        let looking_up = GlobalTransform::from(Transform::IDENTITY.looking_to(Vec3::Y, Vec3::NEG_Z));
        let overhead = sun_shafts_uniform(
            looking_up,
            clip_from_view,
            None,
            Some((Vec3::NEG_Z, sun_color)),
            SunShaftsMode::Subtle,
            size_720p(),
            VIEWPORT_720P,
        )
        .expect("looking up at overhead sun should activate");
        assert!((overhead.sun_screen.x - 0.5).abs() < 1e-5);
        assert!((overhead.sun_screen.y - 0.5).abs() < 1e-5);
    }

    #[test]
    fn offscreen_sun_fades_smoothly_and_disables_far_outside_viewport() {
        let (proj, clip_from_view) = test_proj(0.1);
        let cam = GlobalTransform::IDENTITY;
        let sun_color = Vec3::splat(0.8);
        let half_y = (proj.fov * 0.5).tan();

        // Construct sun at a desired screen UV (0.5, v) above the top edge (v < 0).
        let at_v = |v: f32| {
            let ndc_y = 1.0 - 2.0 * v;
            let to_sun_bevy = Vec3::new(0.0, ndc_y * half_y, -1.0).normalize();
            let dir_game = crate::coords::to_game(-to_sun_bevy);
            sun_shafts_uniform(
                cam,
                clip_from_view,
                None,
                Some((dir_game, sun_color)),
                SunShaftsMode::Subtle,
                size_720p(),
                VIEWPORT_720P,
            )
        };

        let onscreen = at_v(0.1).expect("on-screen sun");
        let slightly_above = at_v(-0.25).expect("sun just above top edge still streams shafts");
        let fading_above = at_v(-0.75).expect("sun moderately above top edge is fading");
        let far_above = at_v(-1.35);

        assert!(onscreen.color_reach.x >= slightly_above.color_reach.x * 0.99);
        assert!(slightly_above.color_reach.x > fading_above.color_reach.x);
        assert!(fading_above.color_reach.x > 0.0);
        assert!(far_above.is_none(), "far off-screen sun must auto-disable");
    }

    #[test]
    fn indoor_off_and_black_sun_are_inactive() {
        let (_, clip_from_view) = test_proj(0.1);
        let cam = GlobalTransform::IDENTITY;
        let center_dir_game = crate::coords::to_game(Vec3::Z);

        // Indoor / room area: AreaLook::sun is None.
        assert!(
            sun_shafts_uniform(
                cam,
                clip_from_view,
                None,
                None,
                SunShaftsMode::Subtle,
                size_720p(),
                VIEWPORT_720P,
            )
            .is_none()
        );

        // Mode Off.
        assert!(
            sun_shafts_uniform(
                cam,
                clip_from_view,
                None,
                Some((center_dir_game, Vec3::ONE)),
                SunShaftsMode::Off,
                size_720p(),
                VIEWPORT_720P,
            )
            .is_none()
        );

        // Night / black sunlight.
        assert!(
            sun_shafts_uniform(
                cam,
                clip_from_view,
                None,
                Some((center_dir_game, Vec3::ZERO)),
                SunShaftsMode::Dramatic,
                size_720p(),
                VIEWPORT_720P,
            )
            .is_none()
        );

        // Dim moonlight / heavy night ambient (`luma <= DAYLIGHT_SUN_LUMA_MIN`) even on a day sky.
        assert!(
            sun_shafts_uniform(
                cam,
                clip_from_view,
                None,
                Some((center_dir_game, Vec3::new(0.18, 0.20, 0.28))),
                SunShaftsMode::Dramatic,
                size_720p(),
                VIEWPORT_720P,
            )
            .is_none()
        );
    }

    #[test]
    fn overcast_night_and_storms_disable_shafts_while_moonlit_camp_and_sunny_day_stay_active() {
        use crate::render::material::sky::{DaoCloudsParams, DaoSkyParams};

        let (_, clip_from_view) = test_proj(0.1);
        let cam = GlobalTransform::IDENTITY;
        // Elevated sun/moon (`up = 0.5 > 0.3` in DAO Z-up, matching real outdoor levels) while
        // still forward of the camera (`to_sun_bevy = (0, 0.5, -0.866)`).
        let elevated_dir_game = crate::coords::to_game(Vec3::new(0.0, -0.5, 0.866_025_4).normalize());
        let clouds_with = |density: f32, sharpness: f32| DaoCloudsParams {
            cloud: [
                Vec4::new(density, sharpness, -360.0, 2.0),
                Vec4::new(0.1, 0.1, 0.1, 3.0),
                Vec4::Z,
            ],
            opacity: Vec4::new(1.0, 0.0, 0.0, 0.0),
            ..default()
        };
        let day_look = AreaLook {
            sky: Some(DaoSkyParams::default()),
            sky_has_sun: true,
            sun: Some((elevated_dir_game, Vec3::new(0.85, 0.72, 0.50))),
            ..default()
        };

        // 1. Vigil's Keep cloudy rainy night (`vgk100d`: `sb_night`, density=0.375, sharpness=0.001):
        //    opaque overcast hides the light source -> shafts and lens flare both off.
        let vigils_keep_night = AreaLook {
            sky_has_sun: false,
            sun: Some((elevated_dir_game, Vec3::new(0.50, 0.42, 0.30))),
            clouds: Some(clouds_with(0.375, 0.001)),
            ..day_look.clone()
        };
        assert_eq!(vigils_keep_night.cloud_sun_transmission(), 0.0);
        assert!(vigils_keep_night.celestial_shaft_light().is_none());
        assert!(vigils_keep_night.daytime_sun().is_none());

        // 2. Opaque Blight smoke / blizzard (`den200n`/`den502d`, `kcc000d`, `lak403d`) even on `sb_day`: off.
        for (density, sharpness) in [(0.5526, 0.0842), (0.208, 0.063), (0.338, 0.118)] {
            let overcast = AreaLook {
                clouds: Some(clouds_with(density, sharpness)),
                ..day_look.clone()
            };
            assert_eq!(overcast.cloud_sun_transmission(), 0.0);
            assert!(overcast.celestial_shaft_light().is_none());
            assert!(overcast.daytime_sun().is_none());
        }

        // 3. Fade sky (`disc_toward.w > 0.5`): off.
        let mut fade_sky = DaoSkyParams::default();
        fade_sky.disc_toward.w = 1.0;
        let fade_look = AreaLook {
            sky: Some(fade_sky),
            sky_has_sun: false,
            ..day_look.clone()
        };
        assert!(fade_look.celestial_shaft_light().is_none());

        // 4. Party Camp moonlit night (`brc999d`: `sb_night`, density=0.500, sharpness=0.147, cool moonlight):
        //    moonlight rays stay active (cool hue preserved), while daytime sun glare stays off.
        let camp_night = AreaLook {
            sky_has_sun: false,
            sun: Some((elevated_dir_game, Vec3::new(0.25, 0.37, 0.48))),
            clouds: Some(clouds_with(0.500, 0.147)),
            ..day_look.clone()
        };
        assert!(camp_night.daytime_sun().is_none());
        let camp_shafts = sun_shafts_uniform(
            cam,
            clip_from_view,
            None,
            camp_night.celestial_shaft_light(),
            SunShaftsMode::Subtle,
            size_720p(),
            VIEWPORT_720P,
        )
        .expect("moonlit camp keeps soft moonlight rays");
        assert!(
            camp_shafts.color_reach.z > camp_shafts.color_reach.x,
            "moonlight shafts must stay cool silver-blue: {:?}",
            camp_shafts.color_reach
        );

        // 5. Clear moonlit night (`lak100n`: density=0.456, sharpness=0.528): full transmission.
        let redcliffe_night = AreaLook {
            sky_has_sun: false,
            sun: Some((elevated_dir_game, Vec3::new(0.27, 0.41, 0.79))),
            clouds: Some(clouds_with(0.456, 0.528)),
            ..day_look.clone()
        };
        assert!((redcliffe_night.cloud_sun_transmission() - 1.0).abs() < 1e-5);
        assert!(
            sun_shafts_uniform(
                cam,
                clip_from_view,
                None,
                redcliffe_night.celestial_shaft_light(),
                SunShaftsMode::Subtle,
                size_720p(),
                VIEWPORT_720P,
            )
            .is_some()
        );

        // 6. Sunny / partly-cloudy daytime skies (`lak100d`, `brc100d`, `oth000d`): full transmission.
        for (density, sharpness) in [(0.6701, 0.6798), (0.5166, 0.5792), (0.3988, 0.4469)] {
            let sunny = AreaLook {
                clouds: Some(clouds_with(density, sharpness)),
                ..day_look.clone()
            };
            assert!((sunny.cloud_sun_transmission() - 1.0).abs() < 1e-5);
            assert!(
                sun_shafts_uniform(
                    cam,
                    clip_from_view,
                    None,
                    sunny.celestial_shaft_light(),
                    SunShaftsMode::Subtle,
                    size_720p(),
                    VIEWPORT_720P,
                )
                .is_some()
            );
        }
    }

    #[test]
    fn real_install_arls_disable_vigils_keep_and_blight_smoke_while_keeping_camp_and_day() {
        let game = paragon_assets::game_install();
        if !game.exists() {
            return;
        }
        let index = paragon_assets::Index::build(&game, None, None).expect("open game install");
        let check = |bytes: &[u8]| {
            let layout = paragon_assets::LevelLayout::parse(bytes).expect("parse arl");
            let look = crate::world::level::lights::area_look_live(&layout, &[]);
            (look.cloud_sun_transmission(), look.celestial_shaft_light().is_some())
        };

        let vgk_path = game.join("Addins/dao_prc_ep_1/core/env/vgk100d.arl");
        if vgk_path.exists() {
            let (trans, active) = check(&std::fs::read(&vgk_path).unwrap());
            assert_eq!(trans, 0.0, "Vigil's Keep rainy night must have zero cloud transmission");
            assert!(!active, "Vigil's Keep rainy night must disable shafts");
        }
        for overcast in ["den200n", "den502d", "lak403d"] {
            let (trans, active) = check(&index.read(&format!("{overcast}.arl")).unwrap());
            assert_eq!(trans, 0.0, "{overcast} overcast/smoke must disable shafts");
            assert!(!active);
        }
        for clear in ["brc999d", "ost000a", "lak100n", "brc100d", "lak100d", "oth000d"] {
            let (trans, active) = check(&index.read(&format!("{clear}.arl")).unwrap());
            assert!(trans > 0.5, "{clear} must keep shafts (trans={trans})");
            assert!(active);
        }
    }

    #[test]
    fn sky_depth_threshold_treats_sky_as_open_and_world_and_vista_as_occluders() {
        for near in [0.1_f32, 0.25, 0.5] {
            let (_, clip_from_view) = test_proj(near);
            let threshold = sky_depth_threshold(clip_from_view);

            // Cleared reverse-Z sky depth (DaoSky/DaoClouds do not write depth) is always unoccluded.
            assert!(0.0 <= threshold);

            // Even a hypothetical fragment at SKY_SCALE (2000m) is treated as sky.
            let sky_clip = clip_from_view * Vec4::new(0.0, 0.0, -SKY_SCALE, 1.0);
            let sky_raw = sky_clip.z / sky_clip.w;
            assert!(
                sky_raw <= threshold,
                "near={near}: sky_raw={sky_raw} must be <= threshold={threshold}"
            );

            // Real occluders (characters, towers, distant horizon vistas up to 1500m) exceed threshold.
            for z in [1.0_f32, 15.0, 120.0, 500.0, 1500.0] {
                let clip = clip_from_view * Vec4::new(0.0, 0.0, -z, 1.0);
                let raw = clip.z / clip.w;
                assert!(
                    raw > threshold,
                    "near={near}, z={z}: raw={raw} must exceed threshold={threshold}"
                );
            }
        }
    }

    #[test]
    fn uniform_packing_reflects_resolution_adaptive_march_size_and_mode_presets() {
        let (_, clip_from_view) = test_proj(0.1);
        let cam = GlobalTransform::IDENTITY;
        let center_dir_game = crate::coords::to_game(Vec3::Z);

        // <= 1080p stays 1:1 full-res for crisp sun shafts.
        let hd = Extent3d {
            width: 1920,
            height: 1080,
            depth_or_array_layers: 1,
        };
        let subtle_hd = sun_shafts_uniform(
            cam,
            clip_from_view,
            None,
            Some((center_dir_game, Vec3::new(0.9, 0.75, 0.5))),
            SunShaftsMode::Subtle,
            hd,
            UVec4::new(0, 0, hd.width, hd.height),
        )
        .expect("subtle 1080p uniform");
        assert!((subtle_hd.texel_steps.x - 1.0 / 1920.0).abs() < 1e-7);
        assert!((subtle_hd.texel_steps.y - 1.0 / 1080.0).abs() < 1e-7);

        // > 1080p switches to half-res (rounding up for odd dimensions: 2561 -> 1281, 1441 -> 721).
        let odd_hi = Extent3d {
            width: 2561,
            height: 1441,
            depth_or_array_layers: 1,
        };
        let subtle = sun_shafts_uniform(
            cam,
            clip_from_view,
            None,
            Some((center_dir_game, Vec3::new(0.9, 0.75, 0.5))),
            SunShaftsMode::Subtle,
            odd_hi,
            UVec4::new(0, 0, odd_hi.width, odd_hi.height),
        )
        .expect("subtle uniform");
        let dramatic = sun_shafts_uniform(
            cam,
            clip_from_view,
            None,
            Some((center_dir_game, Vec3::new(0.9, 0.75, 0.5))),
            SunShaftsMode::Dramatic,
            odd_hi,
            UVec4::new(0, 0, odd_hi.width, odd_hi.height),
        )
        .expect("dramatic uniform");

        assert!((subtle.texel_steps.x - 1.0 / 1281.0).abs() < 1e-6);
        assert!((subtle.texel_steps.y - 1.0 / 721.0).abs() < 1e-6);
        assert_eq!(subtle.texel_steps.z, 32.0);
        assert_eq!(dramatic.texel_steps.z, 48.0);
        assert!(dramatic.color_reach.x > subtle.color_reach.x);
        assert!(dramatic.color_reach.w > subtle.color_reach.w);
        assert!(dramatic.sun_view_decay.w > subtle.sun_view_decay.w);
        assert!((subtle.sun_screen.z - 2561.0 / 1441.0).abs() < 1e-5);
    }
}
