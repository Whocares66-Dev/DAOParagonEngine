//! Optical Camera Sun Glare & Lens Flare running in `Core3d` after Sun Shafts and before
//! Super Resolution / HDR Bloom.
//!
//! Two MSAA-compatible linear HDR passes (`@if(SUN_GLARE_MSAA)`):
//! 1. `1×1` `R16Float` visibility pass sampling a 64-tap Gaussian-weighted Vogel disk around the
//!    projected sun in `ViewDepthStencilTexture` (averaging all MSAA subsamples and temporally
//!    smoothing against the previous frame's `1×1` ping-pong visibility target so occlusion behind
//!    swaying foliage, towers, and cliffs fades smoothly without flickering or popping).
//! 2. Fullscreen analytical additive lens-flare pass onto the linear HDR `ViewTarget` (preserving
//!    alpha): physical inverse-square solar bloom + constant-width tapered optical streaks around
//!    the sun, paired with compact curved prismatic halo arcs, hollow chromatic rings, and
//!    translucent rim-lit polygonal aperture bokeh reflections along the optical axis.
//!
//! Driven directly by DAO's authored `AreaLook::daytime_sun()` so it overlays DAO's vanilla sky
//! dome cleanly without replacing it, and automatically disables indoors, on night/moon skies
//! (`sb_night`), on Fade skies/tears, when `GraphicsEnhancements::lens_flare` is off, or when the
//! sun is behind/off-screen.

use crate::render::enhancements::GraphicsEnhancements;
use crate::render::frame::GameFrameEffects;
use crate::render::pre_render::{AttachmentLoad, CachedBindGroup, draw_fullscreen, fullscreen_pipeline};
use crate::render::render_path::AreaLook;
use crate::render::sun_shafts::sky_depth_threshold;
use bevy::asset::embedded_asset;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::render_resource::binding_types::{
    texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation,
    BlendState, Buffer, BufferId, CachedRenderPipelineId, ColorTargetState, ColorWrites, Extent3d, PipelineCache,
    ShaderStages, ShaderType, Texture, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat, TextureId,
    TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor, TextureViewId, UniformBuffer,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::view::{ExtractedView, Msaa, ViewDepthStencilTexture, ViewTarget};
use bevy::render::{ExtractSchedule, MainWorld, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use std::collections::HashMap;

const VISIBILITY_FORMAT: TextureFormat = TextureFormat::R16Float;
/// Minimum `dot(camera_forward, to_sun)` before glare activates (smoothly faded to avoid pops).
const SUN_FACING_MIN: f32 = 0.10;
/// `dot(camera_forward, to_sun)` at which the facing fade reaches full strength.
const SUN_FACING_FULL: f32 = 0.42;
/// Off-screen distance in normalized UV units where camera lens flare starts fading out.
const OFFSCREEN_FADE_START: f32 = 0.02;
/// Off-screen distance in normalized UV units where lens flare is fully faded out.
const OFFSCREEN_FADE_END: f32 = 0.30;
/// Linear sun luminance below which glare stays off (keeps night/moonlit skies atmospheric).
const SUN_LUMA_MIN: f32 = 0.05;
/// Linear sun luminance at which daylight glare reaches full response.
const SUN_LUMA_FULL: f32 = 0.24;
/// Apparent solar disc radius in screen-height UV units for the 64-tap depth occlusion test.
const OCCLUSION_DISC_RADIUS: f32 = 0.028;
/// Exponential smoothing time constant (seconds) for the `1×1` sun visibility scalar, damping
/// high-frequency foliage wind flicker while remaining responsive to camera movement.
const VISIBILITY_SMOOTH_TAU: f32 = 0.12;
/// Screen-space sun UV jump that snaps visibility immediately (e.g. camera cut).
const CAMERA_CUT_SUN_UV_JUMP: f32 = 0.25;
/// World-space camera translation (metres) that snaps visibility immediately (e.g. teleport/cut).
const CAMERA_CUT_DISTANCE: f32 = 5.0;
/// Linear HDR lens flare intensity (~1.3× over the 0.75 baseline when combined with `GLARE_RING_GAIN`).
const GLARE_INTENSITY: f32 = 0.94;
/// Relative gain for optical rings and polygonal aperture bokeh.
const GLARE_RING_GAIN: f32 = 1.04;

/// Uniform parameters for `dao_sun_glare.wesl`.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub(crate) struct SunGlareUniform {
    /// Camera origin and size in target UV.
    pub(crate) viewport: Vec4,
    /// `(sun_uv.x, sun_uv.y, aspect_ratio, sky_depth_threshold)`.
    pub(crate) sun_screen: Vec4,
    /// `(color.r, color.g, color.b, offscreen_core_fade)` scaled by intensity and visibility fade.
    pub(crate) color_core: Vec4,
    /// `(ring_ghost_gain, occlusion_disc_radius, temporal_blend, 0.0)`.
    pub(crate) params: Vec4,
}

/// Computes the temporal EMA blend weight in `[0, 1]` for sun visibility smoothing (`1.0` snaps
/// immediately to the instantaneous depth-test visibility with no prior history).
pub(crate) fn temporal_visibility_blend(prev_pose: Option<(Vec2, Vec3)>, sun_uv: Vec2, cam_pos: Vec3, dt: f32) -> f32 {
    let Some((prev_sun_uv, prev_cam_pos)) = prev_pose else {
        return 1.0;
    };
    if !dt.is_finite() || dt <= 0.0 {
        return 0.0;
    }
    if (sun_uv - prev_sun_uv).length() > CAMERA_CUT_SUN_UV_JUMP
        || cam_pos.distance_squared(prev_cam_pos) > CAMERA_CUT_DISTANCE * CAMERA_CUT_DISTANCE
    {
        return 1.0;
    }
    1.0 - (-dt / VISIBILITY_SMOOTH_TAU).exp()
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Conditions `AreaLook::sun`'s authored RGB into a warm linear HDR flare tint while gating out
/// dim night/moonlight skies.
fn condition_glare_color(sun_color_authored: Vec3) -> Option<Vec3> {
    let raw = crate::render::frame_space::srgb_to_linear_rgb(sun_color_authored).max(Vec3::ZERO);
    let luma = raw.dot(Vec3::new(0.2126, 0.7152, 0.0722));
    if !luma.is_finite() || luma <= SUN_LUMA_MIN {
        return None;
    }
    let daylight_gate = smoothstep(SUN_LUMA_MIN, SUN_LUMA_FULL, luma);
    // Softly compress very bright HDR sun colors while keeping a rich golden Ferelden warmth.
    let compressed = raw / (1.0 + raw.max_element() * 0.40);
    let compressed_luma = compressed.dot(Vec3::new(0.2126, 0.7152, 0.0722));
    let warm = compressed.lerp(Vec3::splat(compressed_luma), 0.16) * Vec3::new(1.06, 0.99, 0.88);
    Some(warm * daylight_gate)
}

/// Builds `dao_sun_glare.wesl`'s uniform block, or returns `None` when sun glare should be skipped
/// (disabled, indoor/no sun, dim/night sun, behind camera, or far off-screen).
pub(crate) fn sun_glare_uniform(
    world_from_view: GlobalTransform,
    clip_from_view: Mat4,
    clip_from_world: Option<Mat4>,
    sun: Option<(Vec3, Vec3)>,
    enabled: bool,
    size: Extent3d,
    viewport: UVec4,
) -> Option<SunGlareUniform> {
    if !enabled {
        return None;
    }
    let (sun_dir_game, sun_color_authored) = sun?;

    // `AreaLook::sun.0` is the light travel direction in DAO Z-up game space; negate after
    // converting to Bevy Y-up world space to get the unit vector pointing toward the sun.
    let to_sun = -crate::coords::to_bevy(sun_dir_game).normalize_or_zero();
    if !to_sun.is_finite() || to_sun.length_squared() < 0.5 {
        return None;
    }
    let tint = condition_glare_color(sun_color_authored)?;

    let forward = world_from_view.forward().as_vec3();
    let sun_facing = forward.dot(to_sun);
    if !sun_facing.is_finite() || sun_facing <= SUN_FACING_MIN {
        return None;
    }
    let facing_fade = smoothstep(SUN_FACING_MIN, SUN_FACING_FULL, sun_facing);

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
    let offscreen_fade = 1.0 - smoothstep(OFFSCREEN_FADE_START, OFFSCREEN_FADE_END, overshoot_len);
    let visibility = facing_fade * offscreen_fade;
    if visibility <= 1e-4 {
        return None;
    }
    // Solar bloom fades slightly faster than rings/bokeh as the solar disc exits the viewport edge.
    let offscreen_core_fade = 1.0 - smoothstep(0.0, 0.16, overshoot_len);
    let aspect = (viewport.z.max(1) as f32) / (viewport.w.max(1) as f32);
    let scaled_color = tint * (GLARE_INTENSITY * visibility);

    Some(SunGlareUniform {
        viewport: crate::render::pre_render::viewport_uv(viewport, size),
        sun_screen: Vec4::new(sun_uv.x, sun_uv.y, aspect, sky_depth_threshold(clip_from_view)),
        color_core: scaled_color.extend(offscreen_core_fade),
        params: Vec4::new(GLARE_RING_GAIN, OCCLUSION_DISC_RADIUS, 1.0, 0.0),
    })
}

/// Registers the 2-pass MSAA-compatible optical sun glare post-process in `Core3d`
/// after Sun Shafts and before Super Resolution / HDR Bloom.
pub(crate) fn register(app: &mut App) {
    if app
        .world()
        .contains_resource::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
    {
        embedded_asset!(app, "shaders/dao_sun_glare.wesl");
    }
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .init_resource::<SunGlareDelta>()
        .init_resource::<SunGlareScratch>()
        .add_systems(RenderStartup, init_sun_glare_pipelines)
        .add_systems(ExtractSchedule, extract_sun_glare_delta)
        .add_systems(
            Render,
            (
                prepare_sun_glare_pipelines.in_set(RenderSystems::Prepare),
                prepare_sun_glare_resources.in_set(RenderSystems::PrepareResources),
            ),
        )
        .add_systems(
            Core3d,
            sun_glare_pass
                .after(crate::render::sun_shafts::sun_shafts_pass)
                .before(crate::render::super_resolution::super_resolution_upscale)
                .in_set(Core3dSystems::EarlyPostProcess),
        );
}

/// Real-clock frame delta extracted from `MainWorld` so visibility smoothing continues during
/// tactical pause when the player orbits the camera around trees or buildings.
#[derive(Resource, Default)]
struct SunGlareDelta(f32);

fn extract_sun_glare_delta(mut delta: ResMut<SunGlareDelta>, main_world: Res<MainWorld>) {
    delta.0 = main_world
        .get_resource::<Time<Real>>()
        .map_or(1.0 / 60.0, Time::delta_secs);
}

#[derive(Clone, Copy)]
struct SunGlarePipelineIds {
    visibility: CachedRenderPipelineId,
    composite: CachedRenderPipelineId,
}

#[derive(Resource)]
pub(crate) struct SunGlarePipelines {
    vis_single: BindGroupLayoutDescriptor,
    vis_msaa: BindGroupLayoutDescriptor,
    composite: BindGroupLayoutDescriptor,
    shader: Handle<Shader>,
    vertex: bevy::render::render_resource::VertexState,
    variants: HashMap<(TextureFormat, bool), SunGlarePipelineIds>,
}

impl SunGlarePipelines {
    fn vis_layout(&self, msaa: bool) -> &BindGroupLayoutDescriptor {
        if msaa { &self.vis_msaa } else { &self.vis_single }
    }
}

struct VisibilityTarget {
    _texture: Texture,
    view: TextureView,
}

#[derive(Resource, Default)]
pub(crate) struct SunGlareScratch {
    /// Ping-pong `1×1` `R16Float` visibility targets (`vis_index` is written this frame, `1 - vis_index`
    /// holds the previous frame's smoothed visibility).
    vis_tex: Option<[VisibilityTarget; 2]>,
    vis_index: usize,
    prev_pose: Option<(Vec2, Vec3)>,
    uniform: UniformBuffer<SunGlareUniform>,
    active: bool,
}

fn make_vis_layout(
    label_suffix: &str,
    depth: bevy::render::render_resource::BindGroupLayoutEntryBuilder,
) -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor::new(
        format!("dao_sun_glare_vis_{label_suffix}"),
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                depth,
                uniform_buffer::<SunGlareUniform>(false),
                texture_2d(TextureSampleType::Float { filterable: false }),
            ),
        ),
    )
}

fn init_sun_glare_pipelines(mut commands: Commands, assets: Res<AssetServer>, fullscreen: Res<FullscreenShader>) {
    let composite = BindGroupLayoutDescriptor::new(
        "dao_sun_glare_composite",
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::FRAGMENT,
            (
                (1, uniform_buffer::<SunGlareUniform>(false)),
                (2, texture_2d(TextureSampleType::Float { filterable: false })),
            ),
        ),
    );
    commands.insert_resource(SunGlarePipelines {
        vis_single: make_vis_layout("single", texture_depth_2d()),
        vis_msaa: make_vis_layout("msaa", texture_depth_2d_multisampled()),
        composite,
        shader: assets.load("embedded://paragon_engine/render/shaders/dao_sun_glare.wesl"),
        vertex: fullscreen.to_vertex_state(),
        variants: HashMap::new(),
    });
}

fn prepare_sun_glare_pipelines(
    enhancements: Option<Res<GraphicsEnhancements>>,
    mut pipelines: ResMut<SunGlarePipelines>,
    cache: Res<PipelineCache>,
    views: Query<(&ViewTarget, &Msaa), With<GameFrameEffects>>,
) {
    if !enhancements.as_ref().is_some_and(|e| e.lens_flare) {
        return;
    }
    let additive_rgb = BlendState {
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
    for (target, msaa) in &views {
        let format = target.main_texture_format();
        let multisampled = msaa.samples() > 1;
        let key = (format, multisampled);
        if pipelines.variants.contains_key(&key) {
            continue;
        }
        let vis_layout = pipelines.vis_layout(multisampled);
        let shader_defs = vec![ShaderDefVal::Bool("SUN_GLARE_MSAA".into(), multisampled)];
        let visibility = cache.queue_render_pipeline(fullscreen_pipeline(
            "dao_sun_glare_visibility".into(),
            vis_layout,
            &pipelines.vertex,
            &pipelines.shader,
            "sun_glare_visibility",
            shader_defs.clone(),
            VISIBILITY_FORMAT.into(),
        ));
        let composite = cache.queue_render_pipeline(fullscreen_pipeline(
            "dao_sun_glare_composite".into(),
            &pipelines.composite,
            &pipelines.vertex,
            &pipelines.shader,
            "sun_glare_composite",
            shader_defs,
            ColorTargetState {
                format,
                blend: Some(additive_rgb),
                write_mask: ColorWrites::COLOR,
            },
        ));
        pipelines
            .variants
            .insert(key, SunGlarePipelineIds { visibility, composite });
    }
}

fn create_visibility_target(device: &RenderDevice, slot: usize) -> VisibilityTarget {
    let label = if slot == 0 {
        "dao_sun_glare_vis_0"
    } else {
        "dao_sun_glare_vis_1"
    };
    let texture = device.create_texture(&TextureDescriptor {
        label: Some(label),
        size: Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: VISIBILITY_FORMAT,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&TextureViewDescriptor::default());
    VisibilityTarget {
        _texture: texture,
        view,
    }
}

#[expect(clippy::too_many_arguments, reason = "Bevy render prepare system")]
fn prepare_sun_glare_resources(
    enhancements: Option<Res<GraphicsEnhancements>>,
    area_look: Option<Res<AreaLook>>,
    delta: Res<SunGlareDelta>,
    pipelines: Res<SunGlarePipelines>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut scratch: ResMut<SunGlareScratch>,
    views: Query<
        (
            &ViewTarget,
            &Msaa,
            &ExtractedView,
            Option<&bevy::camera::MainPassResolutionOverride>,
        ),
        With<GameFrameEffects>,
    >,
) {
    scratch.active = false;
    let enabled = enhancements.as_ref().is_some_and(|e| e.lens_flare);
    let sun = area_look.as_deref().and_then(AreaLook::daytime_sun);
    let Some((target, msaa, view, resolution_override)) =
        (enabled && sun.is_some()).then(|| views.iter().next()).flatten()
    else {
        scratch.vis_tex = None;
        scratch.prev_pose = None;
        return;
    };
    let size = target.main_texture().size();
    let effective_viewport = resolution_override.map_or(view.viewport, |r| {
        UVec4::new(view.viewport.x, view.viewport.y, r.0.x, r.0.y)
    });
    let Some(mut uniform) = sun_glare_uniform(
        view.world_from_view,
        view.clip_from_view,
        view.clip_from_world,
        sun,
        enabled,
        size,
        effective_viewport,
    ) else {
        scratch.prev_pose = None;
        return;
    };
    // Only advance temporal ping-pong state once both render pipelines are compiled so `prev_vis`
    // is guaranteed to contain a previously rendered frame whenever `temporal_blend < 1.0`.
    let key = (target.main_texture_format(), msaa.samples() > 1);
    let ready = pipelines.variants.get(&key).is_some_and(|ids| {
        cache.get_render_pipeline(ids.visibility).is_some() && cache.get_render_pipeline(ids.composite).is_some()
    });
    if !ready {
        scratch.prev_pose = None;
        return;
    }
    if scratch.vis_tex.is_none() {
        scratch.vis_tex = Some([
            create_visibility_target(&device, 0),
            create_visibility_target(&device, 1),
        ]);
        scratch.vis_index = 0;
        scratch.prev_pose = None;
    } else {
        scratch.vis_index = 1 - scratch.vis_index;
    }
    let sun_uv = uniform.sun_screen.truncate().truncate();
    let cam_pos = view.world_from_view.translation();
    uniform.params.z = temporal_visibility_blend(scratch.prev_pose, sun_uv, cam_pos, delta.0);
    scratch.prev_pose = Some((sun_uv, cam_pos));
    scratch.uniform.set(uniform);
    scratch.uniform.write_buffer(&device, &queue);
    scratch.active = true;
}

type SunGlareView<'w, 's> =
    ViewQuery<'w, 's, (&'static ViewTarget, &'static ViewDepthStencilTexture), With<GameFrameEffects>>;

#[derive(Default)]
pub(crate) struct SunGlareBindGroups {
    depth_cache: Option<(TextureId, TextureView)>,
    visibility: [CachedBindGroup<(bool, TextureViewId, BufferId, TextureViewId)>; 2],
    composite: [CachedBindGroup<(BufferId, TextureViewId)>; 2],
}

impl SunGlareBindGroups {
    fn clear(&mut self) {
        self.depth_cache = None;
        for bg in &mut self.visibility {
            bg.clear();
        }
        for bg in &mut self.composite {
            bg.clear();
        }
    }
}

pub(crate) fn sun_glare_pass(
    view: SunGlareView,
    pipelines: Res<SunGlarePipelines>,
    scratch: Res<SunGlareScratch>,
    cache: Res<PipelineCache>,
    mut bind_groups: Local<SunGlareBindGroups>,
    mut ctx: RenderContext,
) {
    if !scratch.active {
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
    let (Some(vis_pipe), Some(composite_pipe)) = (
        cache.get_render_pipeline(ids.visibility),
        cache.get_render_pipeline(ids.composite),
    ) else {
        return;
    };
    let (Some(vis_pair), Some(uniform_binding), Some(uniform_id)) = (
        scratch.vis_tex.as_ref(),
        scratch.uniform.binding(),
        scratch.uniform.buffer().map(Buffer::id),
    ) else {
        return;
    };
    let curr_idx = scratch.vis_index;
    let curr_vis = &vis_pair[curr_idx];
    let prev_vis = &vis_pair[1 - curr_idx];

    let bgs = &mut *bind_groups;
    let id = depth_tex.id();
    let depth_view = match &mut bgs.depth_cache {
        Some((cached_id, view)) if *cached_id == id => &*view,
        slot => {
            let created = depth_tex.create_view(&TextureViewDescriptor {
                label: Some("dao_sun_glare_depth"),
                aspect: TextureAspect::DepthOnly,
                ..default()
            });
            &slot.insert((id, created)).1
        }
    };

    let vis_layout = pipelines.vis_layout(multisampled);
    let device = ctx.render_device();
    let depth_id = depth_view.id();

    let vis_bg =
        bgs.visibility[curr_idx].get_or_create((multisampled, depth_id, uniform_id, prev_vis.view.id()), || {
            device.create_bind_group(
                "dao_sun_glare_vis_bg",
                &cache.get_bind_group_layout(vis_layout),
                &BindGroupEntries::sequential((depth_view, uniform_binding.clone(), &prev_vis.view)),
            )
        });
    let composite_bg = bgs.composite[curr_idx].get_or_create((uniform_id, curr_vis.view.id()), || {
        device.create_bind_group(
            "dao_sun_glare_composite_bg",
            &cache.get_bind_group_layout(&pipelines.composite),
            &BindGroupEntries::with_indices(((1, uniform_binding), (2, &curr_vis.view))),
        )
    });

    let encoder = ctx.command_encoder();

    draw_fullscreen(
        encoder,
        "dao_sun_glare_visibility",
        &curr_vis.view,
        AttachmentLoad::Clear,
        vis_pipe,
        vis_bg,
        &[],
    );

    draw_fullscreen(
        encoder,
        "dao_sun_glare_composite",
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
    fn sun_glare_projection_maps_center_and_corners() {
        let (proj, clip_from_view) = test_proj(0.1);
        let cam = GlobalTransform::IDENTITY;
        let sun_color = Vec3::new(0.88, 0.72, 0.46);

        let center_dir_game = crate::coords::to_game(Vec3::Z);
        let center = sun_glare_uniform(
            cam,
            clip_from_view,
            None,
            Some((center_dir_game, sun_color)),
            true,
            size_720p(),
            VIEWPORT_720P,
        )
        .expect("center sun active");
        assert!((center.sun_screen.x - 0.5).abs() < 1e-5);
        assert!((center.sun_screen.y - 0.5).abs() < 1e-5);
        assert!((center.color_core.w - 1.0).abs() < 1e-5, "on-screen core fade is 1.0");

        let half_y = (proj.fov * 0.5).tan();
        let half_x = half_y * proj.aspect_ratio;
        let to_sun_corner_bevy = Vec3::new(half_x, half_y, -1.0).normalize();
        let corner_dir_game = crate::coords::to_game(-to_sun_corner_bevy);
        let corner = sun_glare_uniform(
            cam,
            clip_from_view,
            None,
            Some((corner_dir_game, sun_color)),
            true,
            size_720p(),
            VIEWPORT_720P,
        )
        .expect("top-right corner sun active");
        assert!((corner.sun_screen.x - 1.0).abs() < 1e-4);
        assert!(corner.sun_screen.y.abs() < 1e-4);
        assert!((corner.params.x - GLARE_RING_GAIN).abs() < 1e-5);
    }

    #[test]
    fn behind_offscreen_indoor_off_and_dim_moonlight_disable_cleanly() {
        let (proj, clip_from_view) = test_proj(0.1);
        let cam = GlobalTransform::IDENTITY;
        let sun_color = Vec3::splat(0.85);
        let center_dir_game = crate::coords::to_game(Vec3::Z);

        // Behind camera.
        assert!(
            sun_glare_uniform(
                cam,
                clip_from_view,
                None,
                Some((crate::coords::to_game(Vec3::NEG_Z), sun_color)),
                true,
                size_720p(),
                VIEWPORT_720P,
            )
            .is_none()
        );

        // Indoor / no sun.
        assert!(sun_glare_uniform(cam, clip_from_view, None, None, true, size_720p(), VIEWPORT_720P).is_none());

        // Disabled.
        assert!(
            sun_glare_uniform(
                cam,
                clip_from_view,
                None,
                Some((center_dir_game, sun_color)),
                false,
                size_720p(),
                VIEWPORT_720P,
            )
            .is_none()
        );

        // Dim cool moonlight (linear luma < SUN_LUMA_MIN) stays off so night skies stay atmospheric.
        assert!(
            sun_glare_uniform(
                cam,
                clip_from_view,
                None,
                Some((center_dir_game, Vec3::new(0.15, 0.20, 0.30))),
                true,
                size_720p(),
                VIEWPORT_720P,
            )
            .is_none()
        );

        // Off-screen fade: just above top edge fades gently, far outside disables completely.
        let half_y = (proj.fov * 0.5).tan();
        let at_v = |v: f32| {
            let ndc_y = 1.0 - 2.0 * v;
            let to_sun_bevy = Vec3::new(0.0, ndc_y * half_y, -1.0).normalize();
            let dir_game = crate::coords::to_game(-to_sun_bevy);
            sun_glare_uniform(
                cam,
                clip_from_view,
                None,
                Some((dir_game, sun_color)),
                true,
                size_720p(),
                VIEWPORT_720P,
            )
        };
        let onscreen = at_v(0.10).expect("onscreen");
        let edge = at_v(-0.10).expect("just off top edge still casts subtle ghosts");
        let far = at_v(-0.40);
        assert!(onscreen.color_core.x > edge.color_core.x);
        assert!(onscreen.color_core.w > edge.color_core.w);
        assert!(far.is_none());
    }

    #[test]
    fn glare_activates_only_for_daytime_sun_skies_not_moons_or_fade_tears() {
        use crate::world::level::surface_materials::environment::sky_material_has_sun;

        // `sb_day_base`: sky.psh + DefaultSun.dds -> true.
        assert!(sky_material_has_sun("sky.psh", Some("DefaultSun.dds")));
        assert!(sky_material_has_sun("sky.psh", Some("defaultsun")));
        // `sb_night_base`: sky.psh + omitted CelestialBody (defaults to DefaultMoon.dds) -> false.
        assert!(!sky_material_has_sun("sky.psh", None));
        assert!(!sky_material_has_sun("sky.psh", Some("DefaultMoon.dds")));
        // `FadeSky` & `FadeSky2`: fadesky.psh or fx_sb_tear.dds -> false.
        assert!(!sky_material_has_sun("fadesky.psh", Some("fx_sb_tear.dds")));
        assert!(!sky_material_has_sun("fadesky.psh", Some("DefaultSun.dds")));
        assert!(!sky_material_has_sun("sky.psh", Some("fx_sb_tear.dds")));

        let base = AreaLook {
            sky: Some(crate::render::material::sky::DaoSkyParams::default()),
            sun: Some((Vec3::new(0.0, 0.5, -0.8), Vec3::new(0.9, 0.8, 0.6))),
            ..default()
        };
        assert!(base.outdoor_sun().is_some());
        assert!(
            base.daytime_sun().is_none(),
            "night/moon/fade sky must not emit sun glare"
        );

        let daytime = AreaLook {
            sky_has_sun: true,
            ..base
        };
        assert_eq!(daytime.daytime_sun(), daytime.outdoor_sun());
    }

    #[test]
    fn temporal_visibility_blend_smooths_steady_frames_and_snaps_on_first_frame_or_camera_cut() {
        let uv = Vec2::new(0.4, 0.2);
        let pos = Vec3::new(1.0, 2.0, 3.0);
        // First active frame snaps immediately with no prior history.
        assert_eq!(temporal_visibility_blend(None, uv, pos, 1.0 / 60.0), 1.0);
        // Zero dt holds previous visibility steady.
        assert_eq!(temporal_visibility_blend(Some((uv, pos)), uv, pos, 0.0), 0.0);
        // Normal 60 fps frame strongly damps single-frame foliage needle oscillations.
        let frame_60 = temporal_visibility_blend(Some((uv, pos)), uv, pos, 1.0 / 60.0);
        assert!(
            frame_60 > 0.08 && frame_60 < 0.20,
            "expected smooth 60fps EMA weight, got {frame_60}"
        );
        // Frame-rate independence: two 120 fps steps equal one 60 fps step.
        let frame_120 = temporal_visibility_blend(Some((uv, pos)), uv, pos, 1.0 / 120.0);
        let two_120 = 1.0 - (1.0 - frame_120) * (1.0 - frame_120);
        assert!((two_120 - frame_60).abs() < 1e-5, "{two_120} != {frame_60}");
        // Large sun screen jump or camera teleport snaps immediately with no stale ghosting.
        assert_eq!(
            temporal_visibility_blend(Some((uv, pos)), uv + Vec2::new(0.3, 0.0), pos, 1.0 / 60.0),
            1.0
        );
        assert_eq!(
            temporal_visibility_blend(Some((uv, pos)), uv, pos + Vec3::X * 6.0, 1.0 / 60.0),
            1.0
        );
    }

    #[test]
    fn gpu_sun_glare_renders_rings_and_bokeh_and_respects_occlusion_and_daytime_flag() {
        use bevy::camera::{Hdr, RenderTarget};
        use bevy::render::{
            extract_component::ExtractComponentPlugin,
            extract_resource::ExtractResourcePlugin,
            gpu_readback::{Readback, ReadbackComplete},
            view::Tonemapping,
        };

        const W: u32 = 960;
        const H: u32 = 540;

        let Some(mut app) = crate::render::test_gpu::app() else {
            return;
        };
        app.init_resource::<GraphicsEnhancements>()
            .init_resource::<AreaLook>()
            .add_plugins((
                ExtractComponentPlugin::<GameFrameEffects>::default(),
                ExtractResourcePlugin::<GraphicsEnhancements>::default(),
                ExtractResourcePlugin::<AreaLook>::default(),
            ));
        crate::render::sun_shafts::register(&mut app);
        register(&mut app);
        app.sub_app_mut(RenderApp).add_systems(
            Core3d,
            crate::render::super_resolution::super_resolution_upscale.in_set(Core3dSystems::EarlyPostProcess),
        );
        // Disable sun shafts so this test isolates optical sun glare output.
        app.world_mut().resource_mut::<GraphicsEnhancements>().sun_shafts =
            crate::render::enhancements::SunShaftsMode::Off;
        app.world_mut().resource_mut::<GraphicsEnhancements>().lens_flare = true;

        app.finish();
        app.cleanup();

        let proj = PerspectiveProjection {
            fov: std::f32::consts::FRAC_PI_3,
            aspect_ratio: (W as f32) / (H as f32),
            near: 0.1,
            far: 500.0,
            ..default()
        };
        // Place the sun at UV = (0.30, 0.30) (upper-left, matching the #636 reference composition).
        let half_y = (proj.fov * 0.5).tan();
        let half_x = half_y * proj.aspect_ratio;
        let ndc_x = 0.30 * 2.0 - 1.0;
        let ndc_y = 1.0 - 0.30 * 2.0;
        let to_sun_bevy = Vec3::new(ndc_x * half_x, ndc_y * half_y, -1.0).normalize();
        let sun_dir_game = crate::coords::to_game(-to_sun_bevy);
        let sun_color = Vec3::new(0.96, 0.72, 0.38);

        *app.world_mut().resource_mut::<AreaLook>() = AreaLook {
            sky: Some(crate::render::material::sky::DaoSkyParams::default()),
            sky_has_sun: true,
            sun: Some((sun_dir_game, sun_color)),
            ..default()
        };

        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        let mut target = Image::new_target_texture(W, H, TextureFormat::Rgba8UnormSrgb, None);
        target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        let target = images.add(target);

        let camera = app
            .world_mut()
            .spawn((
                Camera3d {
                    depth_texture_usages: (TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING).into(),
                    ..default()
                },
                Hdr,
                GameFrameEffects,
                Msaa::Off,
                Tonemapping::None,
                bevy::render::view::DebandDither::Disabled,
                Projection::Perspective(proj),
                Transform::IDENTITY,
                Camera {
                    clear_color: ClearColorConfig::Custom(Color::BLACK),
                    ..default()
                },
                RenderTarget::Image(target.clone().into()),
            ))
            .id();

        crate::render::test_gpu::warm_up(&mut app, |app| {
            let render = app.sub_app(RenderApp).world();
            let cache = render.resource::<PipelineCache>();
            render.resource::<SunGlarePipelines>().variants.values().any(|ids| {
                cache.get_render_pipeline(ids.visibility).is_some()
                    && cache.get_render_pipeline(ids.composite).is_some()
            })
        });

        let capture = |app: &mut App| -> Vec<u8> {
            let (tx, rx) = std::sync::mpsc::channel();
            let request = app
                .world_mut()
                .spawn(Readback::texture(target.clone()))
                .observe(move |event: On<ReadbackComplete>| {
                    tx.send(event.data.clone()).unwrap();
                })
                .id();
            app.update();
            crate::render::test_gpu::wait_for_gpu(app);
            app.world_mut().entity_mut(request).remove::<Readback>();
            app.update();
            rx.try_recv().expect("sun glare readback")
        };

        let pixel = |buf: &[u8], u: f32, v: f32| -> [u8; 3] {
            let x = ((u * W as f32) as usize).min(W as usize - 1);
            let y = ((v * H as f32) as usize).min(H as usize - 1);
            let idx = (y * W as usize + x) * 4;
            [buf[idx], buf[idx + 1], buf[idx + 2]]
        };

        // 1. Open daytime sky: soft luminous solar glow/burst at (0.30, 0.30) + compact rings/bokeh opposite center.
        let open = capture(&mut app);
        let glint_rgb = pixel(&open, 0.30, 0.30);
        assert!(
            glint_rgb[0] > 110 && glint_rgb[0] >= glint_rgb[2],
            "expected luminous warm solar glow/burst at (0.30, 0.30), got {glint_rgb:?}"
        );
        // Opposite diagonal along center + axis * 0.34: (0.5 + 0.2 * 0.34, 0.5 + 0.2 * 0.34) = (0.568, 0.568).
        let ghost_rgb = pixel(&open, 0.568, 0.568);
        assert!(
            ghost_rgb[0] > 8 && ghost_rgb[0] < 220,
            "expected compact translucent polygonal aperture bokeh opposite the sun, got {ghost_rgb:?}"
        );
        // Primary curved prismatic ring at radius 0.22 opposite center along diagonal (+0.707, +0.707).
        let ring_u = 0.5 + 0.2 * 0.14 + (0.22 * std::f32::consts::FRAC_1_SQRT_2) / (W as f32 / H as f32);
        let ring_v = 0.5 + 0.2 * 0.14 + 0.22 * std::f32::consts::FRAC_1_SQRT_2;
        let ring_rgb = pixel(&open, ring_u, ring_v);
        assert!(
            ring_rgb[0] > 8 || ring_rgb[1] > 8 || ring_rgb[2] > 8,
            "expected visible compact prismatic optical ring opposite the sun at ({ring_u:.3}, {ring_v:.3}), got {ring_rgb:?}"
        );

        // 2a. Spawning an occluder decays visibility smoothly over real time (preventing single-frame foliage strobe).
        let mesh = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .add(Cuboid::new(4.0, 4.0, 0.5));
        let mat = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color: Color::BLACK,
                unlit: true,
                ..default()
            });
        let occluder = app
            .world_mut()
            .spawn((
                Mesh3d(mesh),
                MeshMaterial3d(mat),
                Transform::from_translation(to_sun_bevy * 5.0),
            ))
            .id();
        app.update();
        let decaying = capture(&mut app);
        let decaying_glint = pixel(&decaying, 0.30, 0.30);
        assert!(
            decaying_glint[0] < glint_rgb[0],
            "occluded sun glint must start decaying immediately ({decaying_glint:?} vs {glint_rgb:?})"
        );

        // 2b. Camera cut (> 5 m jump) snaps temporal history immediately so a solid occluder blocks glare completely.
        let cut_offset = Vec3::X * 10.0;
        app.world_mut()
            .entity_mut(camera)
            .insert(Transform::from_translation(cut_offset));
        app.world_mut()
            .entity_mut(occluder)
            .insert(Transform::from_translation(cut_offset + to_sun_bevy * 5.0));
        app.update();
        let occluded = capture(&mut app);
        assert_eq!(
            pixel(&occluded, 0.30, 0.30),
            [0, 0, 0],
            "occluded sun glint must stay dark"
        );
        assert_eq!(
            pixel(&occluded, 0.568, 0.568),
            [0, 0, 0],
            "occluded sun must produce no aperture ghosts"
        );
        assert_eq!(
            pixel(&occluded, ring_u, ring_v),
            [0, 0, 0],
            "occluded sun must produce no prismatic ring"
        );

        // 3. Remove occluder, switch to night/moon sky (`sky_has_sun = false`): glare must stay off.
        app.world_mut().entity_mut(occluder).despawn();
        app.world_mut().resource_mut::<AreaLook>().sky_has_sun = false;
        app.update();
        let moonlit = capture(&mut app);
        assert_eq!(
            pixel(&moonlit, 0.30, 0.30),
            [0, 0, 0],
            "night/moon sky must not emit sun glare"
        );
    }
}
