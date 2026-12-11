//! Depth-aware analytical volumetric atmospheric halos around active practical point lights.
//!
//! Runs as a single MSAA-compatible fullscreen additive pass in `Core3d` before HDR bloom,
//! reconstructing linear depth from `ViewDepthStencilTexture` so torches, braziers, lyrium veins,
//! and spell lights cast soft misty glows that naturally occlude behind pillars, walls, and
//! characters. Controlled by `PARAGON_LIGHT_HALOS` (enabled by default; `0`/`off` disables).

use crate::render::frame::GameFrameEffects;
use crate::render::lights::uniform_rgb;
use crate::vector::ToGlam;
use crate::world::level::LevelRoot;
use crate::world::level::lights::LevelLights;
use bevy::asset::embedded_asset;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::render_resource::binding_types::{texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation,
    BlendState, CachedRenderPipelineId, ColorTargetState, ColorWrites, FragmentState, LoadOp, Operations,
    PipelineCache, RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, ShaderStages, ShaderType,
    StoreOp, TextureAspect, TextureFormat, TextureId, TextureUsages, TextureView, TextureViewDescriptor, UniformBuffer,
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
const SCATTER_STRENGTH: f32 = 0.008;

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

fn luminance(rgb: Vec3) -> f32 {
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
        let halo_radius = (light.reach * 0.22).clamp(0.30, 2.5);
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

        let core_radius = (halo_radius * 0.06).max(0.08);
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
struct ExtractedPracticalLights {
    lights: Vec<PracticalLight>,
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
    let manager = &lights.scene.manager;
    // Practical lights only: dynamic level/figure lights (torches, braziers, lyrium, fireballs,
    // flaming weapons) and flickering static flame lamps. Excludes steady baked `LevelStatic`
    // architectural/studio fill lights (e.g. `char_stage`'s backdrop lights), `FigureStatic` fills,
    // probes, and ambient lights so invisible room fills never cast glowing fog blobs in mid-air.
    for kind in [ListKind::LevelStatic, ListKind::LevelDynamic, ListKind::FigureDynamic] {
        for &id in manager.list(kind) {
            if kind == ListKind::LevelStatic && !manager.is_flickering(id) {
                continue;
            }
            let Some(node) = manager.light(id) else {
                continue;
            };
            if !node.shown {
                continue;
            }
            let Some(point) = node.point() else {
                continue;
            };
            if !(MIN_LIGHT_REACH..=MAX_LIGHT_REACH).contains(&point.radius) {
                continue;
            }
            let base = Vec4::from_array(node.colour()).truncate();
            let gain = point.flicker * point.intensity;
            // Skip DAO negative darkening lights.
            if gain <= 0.0 || (base.x <= 0.0 && base.y <= 0.0 && base.z <= 0.0) {
                continue;
            }
            // Decode base chromaticity in linear space and soft-compress intensity linearly so
            // high-intensity point lights don't blow out via intensity^2.2 into opaque fog orbs.
            let compressed_gain = gain / (1.0 + gain * 0.45);
            let color = uniform_rgb(base.max(Vec3::ZERO)) * compressed_gain;
            if luminance(color) < MIN_LIGHT_LUMA {
                continue;
            }
            out.lights.push(PracticalLight {
                position: root.transform_point(node.place.glam()),
                reach: point.radius,
                color,
            });
        }
    }
}

#[derive(Resource)]
struct LightHalosPipelines {
    single_layout: BindGroupLayoutDescriptor,
    msaa_layout: BindGroupLayoutDescriptor,
    shader: Handle<Shader>,
    vertex: bevy::render::render_resource::VertexState,
    variants: HashMap<(TextureFormat, bool), CachedRenderPipelineId>,
    depth_cache: Mutex<Option<(TextureId, TextureView)>>,
}

impl LightHalosPipelines {
    fn layout(&self, msaa: bool) -> &BindGroupLayoutDescriptor {
        if msaa { &self.msaa_layout } else { &self.single_layout }
    }
}

#[derive(Resource, Default)]
struct LightHalosScratch {
    uniform: UniformBuffer<LightHalosUniform>,
    active_count: u32,
}

fn make_layout(
    label: &'static str,
    depth: bevy::render::render_resource::BindGroupLayoutEntryBuilder,
) -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor::new(
        label,
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (depth, uniform_buffer::<LightHalosUniform>(false)),
        ),
    )
}

fn init_light_halos_pipelines(mut commands: Commands, assets: Res<AssetServer>, fullscreen: Res<FullscreenShader>) {
    commands.insert_resource(LightHalosPipelines {
        single_layout: make_layout("dao_light_halos_single", texture_depth_2d()),
        msaa_layout: make_layout("dao_light_halos_msaa", texture_depth_2d_multisampled()),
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
        let layout = pipelines.layout(multisampled).clone();
        let id = cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some("dao_light_halos".into()),
            layout: vec![layout],
            vertex: pipelines.vertex.clone(),
            fragment: Some(FragmentState {
                shader: pipelines.shader.clone(),
                shader_defs: vec![ShaderDefVal::Bool("HALOS_MSAA".into(), multisampled)],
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
        pipelines.variants.insert(key, id);
    }
}

fn prepare_light_halos_uniform(
    extracted: Res<ExtractedPracticalLights>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut scratch: ResMut<LightHalosScratch>,
    views: Query<&ExtractedView, With<GameFrameEffects>>,
) {
    scratch.active_count = 0;
    if !light_halos_env_enabled() || extracted.lights.is_empty() {
        return;
    }
    let Some(view) = views.iter().next() else {
        return;
    };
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

fn light_halos_pass(
    view: HalosView,
    pipelines: Res<LightHalosPipelines>,
    scratch: Res<LightHalosScratch>,
    cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    if !light_halos_env_enabled() || scratch.active_count == 0 {
        return;
    }
    let (target, depth) = view.into_inner();
    let depth_tex = depth.texture();
    if !depth_tex.usage().contains(TextureUsages::TEXTURE_BINDING) {
        return;
    }
    let multisampled = depth_tex.sample_count() > 1;
    let Some(&pipeline_id) = pipelines.variants.get(&(target.main_texture_format(), multisampled)) else {
        return;
    };
    let (Some(pipeline), Some(uniform_binding)) = (cache.get_render_pipeline(pipeline_id), scratch.uniform.binding())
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

    let bind_group = ctx.render_device().create_bind_group(
        "dao_light_halos_bg",
        &cache.get_bind_group_layout(pipelines.layout(multisampled)),
        &BindGroupEntries::sequential((&depth_view, uniform_binding)),
    );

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
    pass.set_bind_group(0, &bind_group, &[]);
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
        integral.max(0.0) * core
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
}
