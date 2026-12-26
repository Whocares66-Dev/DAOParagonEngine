//! One-shot full-level static macro sun-depth map for distant 3D volumetric fog.
//!
//! Live directional shadow cascades (`shadow.rs`) cover `105–140 m` at `X1`/`X2` LOD (up to `270 m`
//! at `Max`) and cull distant terrain/architecture via `NotShadowCaster`. Distant mountains,
//! cliffs, bridges, and castles beyond Cascade 2 therefore cannot cast 3D volumetric shadows from
//! the live cascades alone.
//!
//! When volumetric fog is active outdoors, this module bakes a single `1024×1024` reverse-Z
//! `Depth32Float` orthographic sun-depth map across all static [`MacroShadowCaster`] terrain and
//! opaque architecture meshes (`DaoTerrain` + opaque `DaoStatic`).
//!
//! **Zero-cost-when-off contract:**
//! - When `GraphicsEnhancements::distant_fog` is false (or real-time shadows off / indoors / Fade
//!   sky), extraction returns immediately without iterating world meshes, the `1024×1024` texture
//!   and draw buffers are dropped (`0` bytes VRAM), and no render pass runs.
//! - Once baked for the current outdoor level & sun direction, steady-state frames perform `0`
//!   draws, `0` buffer uploads, and `0` shadow-pass GPU time.

use crate::render::enhancements::GraphicsEnhancements;
use crate::render::render_path::AreaLook;
use crate::render::shadow::MacroShadowCaster;
use crate::world::level::LevelBounds;
use bevy::camera::primitives::Aabb;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::prelude::*;
use bevy::render::Extract;
use bevy::render::mesh::allocator::MeshAllocator;
use bevy::render::mesh::{RenderMesh, RenderMeshBufferInfo};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::uniform_buffer;
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BufferId, CachedRenderPipelineId,
    CompareFunction, DepthBiasState, DepthStencilState, DynamicUniformBuffer, Extent3d, LoadOp, MultisampleState,
    Operations, PipelineCache, PrimitiveState, RenderPassDepthStencilAttachment, RenderPassDescriptor,
    RenderPipelineDescriptor, ShaderStages, ShaderType, SpecializedMeshPipeline, SpecializedMeshPipelineError,
    SpecializedMeshPipelines, StoreOp, Texture, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
    TextureView, TextureViewDescriptor, UniformBuffer, VertexState,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue};
use bevy::shader::Shader;

/// Resolution of the static full-level macro sun-depth map (`1024×1024` `Depth32Float` ≈ 4 MiB).
pub(super) const MACRO_SHADOW_SIZE: u32 = 1024;
pub(super) const MACRO_SHADOW_FORMAT: TextureFormat = TextureFormat::Depth32Float;
/// Minimum sun elevation above the horizon (12°, matching `shadow/fitting.rs::MIN_SUN_ELEVATION_RAD`).
const MIN_SUN_ELEVATION_RAD: f32 = 12.0 * std::f32::consts::PI / 180.0;
/// Maximum half-extent (metres) around the level center for caster AABB inclusion so far vista
/// outlier skirts do not waste macro shadow texel density.
const MAX_CASTER_RADIUS: f32 = 550.0;

/// Quantized scene fingerprint triggering a one-shot re-bake when static casters, bounds, or sun
/// direction change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct MacroShadowKey {
    caster_count: usize,
    bounds_q: [i32; 6],
    sun_q: [i32; 3],
}

fn quantize_vec3(v: Vec3, scale: f32) -> [i32; 3] {
    [
        (v.x * scale).round() as i32,
        (v.y * scale).round() as i32,
        (v.z * scale).round() as i32,
    ]
}

/// Fitted reverse-Z orthographic sun-depth projection covering a level's macro static geometry.
#[derive(Clone, Copy, Debug)]
pub(super) struct MacroSunProjection {
    pub(super) clip_from_world: Mat4,
    pub(super) texel_size: f32,
}

/// Builds a reverse-Z (`1.0` near sun, `0.0` far) orthographic `clip_from_world` matrix covering
/// Bevy world-space AABB `[world_min, world_max]` along DAO game-space light travel vector
/// `sun_dir_game` (Z-up).
pub(super) fn fit_macro_sun_matrix(
    sun_dir_game: Vec3,
    world_min: Vec3,
    world_max: Vec3,
    resolution: u32,
) -> Option<MacroSunProjection> {
    if !world_min.is_finite() || !world_max.is_finite() || world_max.cmple(world_min).any() {
        return None;
    }
    let min_sin = MIN_SUN_ELEVATION_RAD.sin();
    let min_cos = MIN_SUN_ELEVATION_RAD.cos();
    let mut going = crate::coords::to_bevy(sun_dir_game).normalize_or_zero();
    if !going.is_finite() || going.length_squared() < 0.5 {
        return None;
    }
    if going.y > -min_sin {
        let horiz = Vec2::new(going.x, going.z);
        let horiz_len = horiz.length();
        going = if horiz_len > 1e-5 {
            let h = horiz / horiz_len * min_cos;
            Vec3::new(h.x, -min_sin, h.y)
        } else {
            Vec3::NEG_Y
        };
    }
    let toward_sun = -going;
    let ref_up = if toward_sun.y.abs() < 0.99 { Vec3::Y } else { Vec3::Z };
    let right = ref_up.cross(toward_sun).normalize();
    let up = toward_sun.cross(right).normalize();

    let mut min_l = Vec3::splat(f32::INFINITY);
    let mut max_l = Vec3::splat(f32::NEG_INFINITY);
    for xi in 0..2 {
        let x = if xi == 0 { world_min.x } else { world_max.x };
        for yi in 0..2 {
            let y = if yi == 0 { world_min.y } else { world_max.y };
            for zi in 0..2 {
                let z = if zi == 0 { world_min.z } else { world_max.z };
                let p = Vec3::new(x, y, z);
                let lp = Vec3::new(p.dot(right), p.dot(up), p.dot(toward_sun));
                min_l = min_l.min(lp);
                max_l = max_l.max(lp);
            }
        }
    }

    let diameter = (max_l.x - min_l.x).max(max_l.y - min_l.y).clamp(64.0, 960.0) + 16.0;
    let half = 0.5 * diameter;
    let cx = 0.5 * (min_l.x + max_l.x);
    let cy = 0.5 * (min_l.y + max_l.y);
    let z_back = min_l.z - 25.0;
    let z_front = max_l.z + 140.0;
    let depth_span = (z_front - z_back).max(1.0);

    // Light-space rows:
    //   ndc.x = (dot(right, p) - cx) / half
    //   ndc.y = (dot(up, p) - cy) / half
    //   ndc.z = (dot(toward_sun, p) - z_back) / depth_span  (1 at sun-side z_front, 0 at z_back)
    let rx = right / half;
    let ry = up / half;
    let rz = toward_sun / depth_span;
    let clip_from_world = Mat4::from_cols(
        Vec4::new(rx.x, ry.x, rz.x, 0.0),
        Vec4::new(rx.y, ry.y, rz.y, 0.0),
        Vec4::new(rx.z, ry.z, rz.z, 0.0),
        Vec4::new(-cx / half, -cy / half, -z_back / depth_span, 1.0),
    );
    Some(MacroSunProjection {
        clip_from_world,
        texel_size: diameter / (resolution.max(1) as f32),
    })
}

#[derive(Default, ShaderType)]
struct MacroShadowView {
    clip_from_world: Mat4,
}

#[derive(ShaderType)]
struct MacroShadowDraw {
    world_from_local: Mat4,
}

#[derive(Resource)]
pub(super) struct MacroShadowPipeline {
    layout: BindGroupLayoutDescriptor,
    shader: Handle<Shader>,
}

impl SpecializedMeshPipeline for MacroShadowPipeline {
    type Key = ();

    fn specialize(
        &self,
        _key: Self::Key,
        layout: &MeshVertexBufferLayoutRef,
    ) -> Result<RenderPipelineDescriptor, SpecializedMeshPipelineError> {
        let vertex_layout = layout.0.get_layout(&[Mesh::ATTRIBUTE_POSITION.at_shader_location(0)])?;
        Ok(RenderPipelineDescriptor {
            label: Some("dao_macro_shadow_pipeline".into()),
            layout: vec![self.layout.clone()],
            vertex: VertexState {
                shader: self.shader.clone(),
                shader_defs: Vec::new(),
                entry_point: Some("vertex".into()),
                buffers: vec![vertex_layout],
                ..default()
            },
            primitive: PrimitiveState {
                cull_mode: None,
                ..default()
            },
            depth_stencil: Some(DepthStencilState {
                format: MACRO_SHADOW_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(CompareFunction::GreaterEqual),
                stencil: default(),
                bias: DepthBiasState {
                    constant: -2,
                    slope_scale: -1.5,
                    clamp: 0.0,
                },
            }),
            multisample: MultisampleState::default(),
            fragment: None,
            ..default()
        })
    }
}

pub(super) fn init_macro_shadow_pipeline(mut commands: Commands, assets: Res<AssetServer>) {
    let layout = BindGroupLayoutDescriptor::new(
        "dao_macro_shadow_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::VERTEX,
            (
                uniform_buffer::<MacroShadowView>(false),
                uniform_buffer::<MacroShadowDraw>(true),
            ),
        ),
    );
    commands.insert_resource(MacroShadowPipeline {
        layout,
        shader: assets.load("embedded://paragon_engine/render/shaders/dao_macro_shadow.wesl"),
    });
}

#[derive(Clone, Copy)]
pub(super) struct ExtractedMacroCaster {
    mesh: AssetId<Mesh>,
    world_from_local: Mat4,
}

#[derive(Resource, Default)]
pub(super) struct ExtractedMacroShadow {
    pub(super) active: bool,
    pub(super) key: Option<MacroShadowKey>,
    pub(super) sun_dir_game: Vec3,
    pub(super) world_min: Vec3,
    pub(super) world_max: Vec3,
    pub(super) casters: Vec<ExtractedMacroCaster>,
    last_extracted_key: Option<MacroShadowKey>,
}

/// Extracts static [`MacroShadowCaster`] meshes ONLY when volumetric fog is active outdoors and
/// the level/caster-count/sun fingerprint changes (zero work on steady-state frames and zero work
/// when volumetric fog is `Off`).
pub(super) fn extract_macro_shadow(
    enhancements: Extract<Option<Res<GraphicsEnhancements>>>,
    look: Extract<Option<Res<AreaLook>>>,
    bounds: Extract<Option<Res<LevelBounds>>>,
    casters: Extract<Query<(&Mesh3d, &GlobalTransform, Option<&Aabb>), With<MacroShadowCaster>>>,
    mut out: ResMut<ExtractedMacroShadow>,
) {
    let enabled = enhancements
        .as_ref()
        .is_some_and(|e| e.realtime_shadows && e.distant_fog);
    let sun_dir_game = enabled
        .then(|| {
            let look = look.as_deref()?;
            let sky = look.sky?;
            if sky.disc_toward.w > 0.5 {
                return None;
            }
            look.sun.map(|(dir, _)| dir).or_else(|| {
                let sky_dir = sky.sun_direction.truncate();
                (sky_dir.is_finite() && sky_dir.length_squared() > 0.01).then_some(sky_dir)
            })
        })
        .flatten();
    let Some(sun_dir_game) = sun_dir_game else {
        out.active = false;
        out.key = None;
        out.last_extracted_key = None;
        out.casters.clear();
        return;
    };

    let caster_count = casters.iter().len();
    if caster_count == 0 {
        out.active = false;
        out.key = None;
        out.last_extracted_key = None;
        out.casters.clear();
        return;
    }

    let level_bounds = bounds.as_deref().filter(|b| !b.max.cmple(b.min).any());
    let (b_min, b_max) = level_bounds.map_or((Vec3::ZERO, Vec3::ZERO), |b| (b.min, b.max));
    let min_q = quantize_vec3(b_min, 0.5);
    let max_q = quantize_vec3(b_max, 0.5);
    let key = MacroShadowKey {
        caster_count,
        bounds_q: [min_q[0], min_q[1], min_q[2], max_q[0], max_q[1], max_q[2]],
        sun_q: quantize_vec3(sun_dir_game.normalize_or_zero(), 500.0),
    };

    out.active = true;
    out.key = Some(key);
    out.sun_dir_game = sun_dir_game;
    if out.last_extracted_key == Some(key) {
        return;
    }

    let center_hint = level_bounds.map(|b| 0.5 * (b.min + b.max));
    let mut world_min = Vec3::splat(f32::INFINITY);
    let mut world_max = Vec3::splat(f32::NEG_INFINITY);
    out.casters.clear();
    out.casters.reserve(caster_count);

    for (mesh, transform, aabb) in &casters {
        let matrix = transform.to_matrix();
        let (c_min, c_max) = if let Some(aabb) = aabb {
            let center = transform.transform_point(Vec3::from(aabb.center));
            let he = Vec3::from(aabb.half_extents);
            let ax = Vec3::from(
                transform.affine().matrix3.x_axis.abs() * he.x
                    + transform.affine().matrix3.y_axis.abs() * he.y
                    + transform.affine().matrix3.z_axis.abs() * he.z,
            );
            (center - ax, center + ax)
        } else {
            let p = transform.translation();
            (p - Vec3::splat(5.0), p + Vec3::splat(5.0))
        };
        if let Some(hint) = center_hint {
            let c = 0.5 * (c_min + c_max);
            if Vec2::new(c.x - hint.x, c.z - hint.z).length() <= MAX_CASTER_RADIUS {
                world_min = world_min.min(c_min);
                world_max = world_max.max(c_max);
            }
        } else {
            world_min = world_min.min(c_min);
            world_max = world_max.max(c_max);
        }
        out.casters.push(ExtractedMacroCaster {
            mesh: mesh.0.id(),
            world_from_local: matrix,
        });
    }

    if !world_min.is_finite() || !world_max.is_finite() {
        world_min = b_min - Vec3::splat(60.0);
        world_max = b_max + Vec3::splat(60.0);
    }
    out.world_min = world_min;
    out.world_max = world_max;
    out.last_extracted_key = Some(key);
}

pub(super) struct PreparedMacroDraw {
    pipeline: CachedRenderPipelineId,
    mesh: AssetId<Mesh>,
    offset: u32,
}

#[derive(Resource, Default)]
pub(super) struct MacroShadowState {
    _texture: Option<Texture>,
    depth_view: Option<TextureView>,
    view_uniform: UniformBuffer<MacroShadowView>,
    draw_uniforms: DynamicUniformBuffer<MacroShadowDraw>,
    bind_group: Option<BindGroup>,
    bind_group_buffers: Option<(BufferId, BufferId)>,
    draws: Vec<PreparedMacroDraw>,
    pub(super) clip_from_world: Mat4,
    pub(super) texel_size: f32,
    pub(super) valid: bool,
    pub(super) needs_bake: bool,
    baked_key: Option<MacroShadowKey>,
    pending_key: Option<MacroShadowKey>,
    all_meshes_ready: bool,
}

impl MacroShadowState {
    fn release(&mut self) {
        self._texture = None;
        self.depth_view = None;
        self.bind_group = None;
        self.bind_group_buffers = None;
        self.draws.clear();
        self.draw_uniforms.clear();
        self.valid = false;
        self.needs_bake = false;
        self.baked_key = None;
        self.pending_key = None;
        self.all_meshes_ready = false;
    }

    pub(super) fn depth_view(&self) -> Option<&TextureView> {
        self.valid.then_some(self.depth_view.as_ref()).flatten()
    }
}

#[expect(clippy::too_many_arguments, reason = "Bevy render prepare system parameters")]
pub(super) fn prepare_macro_shadow(
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    extracted: Res<ExtractedMacroShadow>,
    pipeline: Option<Res<MacroShadowPipeline>>,
    mut specialized: ResMut<SpecializedMeshPipelines<MacroShadowPipeline>>,
    meshes: Res<RenderAssets<RenderMesh>>,
    cache: Res<PipelineCache>,
    mut state: ResMut<MacroShadowState>,
) {
    if !extracted.active || extracted.key.is_none() || extracted.casters.is_empty() {
        if state._texture.is_some() || state.valid || !state.draws.is_empty() {
            state.release();
        }
        return;
    }
    let Some(pipeline) = pipeline else {
        return;
    };
    let key = extracted.key;
    if state.baked_key == key && state.valid && !state.needs_bake {
        return;
    }

    let Some(proj) = fit_macro_sun_matrix(
        extracted.sun_dir_game,
        extracted.world_min,
        extracted.world_max,
        MACRO_SHADOW_SIZE,
    ) else {
        state.release();
        return;
    };

    if state._texture.is_none() {
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("dao_volumetric_macro_shadow"),
            size: Extent3d {
                width: MACRO_SHADOW_SIZE,
                height: MACRO_SHADOW_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: MACRO_SHADOW_FORMAT,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&TextureViewDescriptor::default());
        state._texture = Some(texture);
        state.depth_view = Some(view);
    }

    state.clip_from_world = proj.clip_from_world;
    state.texel_size = proj.texel_size;
    state.view_uniform.set(MacroShadowView {
        clip_from_world: proj.clip_from_world,
    });
    state.view_uniform.write_buffer(&device, &queue);

    state.draws.clear();
    state.draw_uniforms.clear();
    let mut missing_meshes = 0usize;
    for caster in &extracted.casters {
        let Some(gpu_mesh) = meshes.get(caster.mesh) else {
            missing_meshes += 1;
            continue;
        };
        if !matches!(gpu_mesh.buffer_info, RenderMeshBufferInfo::Indexed { .. }) {
            continue;
        }
        let Ok(pipe_id) = specialized.specialize(&cache, &pipeline, (), &gpu_mesh.layout) else {
            continue;
        };
        let offset = state.draw_uniforms.push(&MacroShadowDraw {
            world_from_local: caster.world_from_local,
        });
        state.draws.push(PreparedMacroDraw {
            pipeline: pipe_id,
            mesh: caster.mesh,
            offset,
        });
    }
    state.draw_uniforms.write_buffer(&device, &queue);

    if let (Some(view_buf), Some(draw_buf), Some(view_binding), Some(draw_binding)) = (
        state.view_uniform.buffer(),
        state.draw_uniforms.buffer(),
        state.view_uniform.binding(),
        state.draw_uniforms.binding(),
    ) {
        let ids = (view_buf.id(), draw_buf.id());
        if state.bind_group_buffers != Some(ids) {
            let layout = cache.get_bind_group_layout(&pipeline.layout);
            state.bind_group = Some(device.create_bind_group(
                "dao_macro_shadow_bg",
                &layout,
                &BindGroupEntries::sequential((view_binding, draw_binding)),
            ));
            state.bind_group_buffers = Some(ids);
        }
    }

    state.pending_key = key;
    state.all_meshes_ready = missing_meshes == 0;
    state.needs_bake = !state.draws.is_empty() && state.bind_group.is_some();
}

/// Records the one-shot `1024×1024` `Depth32Float` bake pass when `state.needs_bake` is true.
/// Steady-state frames skip immediately with zero GPU commands.
pub(super) fn bake_macro_shadow_if_needed(
    state: &mut MacroShadowState,
    meshes: &RenderAssets<RenderMesh>,
    allocator: &MeshAllocator,
    cache: &PipelineCache,
    ctx: &mut RenderContext,
) {
    if !state.needs_bake {
        return;
    }
    let (Some(depth_view), Some(bind_group)) = (state.depth_view.as_ref(), state.bind_group.as_ref()) else {
        return;
    };

    let mut all_ready = state.all_meshes_ready;
    let mut drew_any = false;
    {
        let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
            label: Some("dao_volumetric_macro_shadow_bake"),
            color_attachments: &[],
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: depth_view,
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(0.0),
                    store: StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..default()
        });
        for draw in &state.draws {
            let Some(pipeline) = cache.get_render_pipeline(draw.pipeline) else {
                all_ready = false;
                continue;
            };
            let (Some(gpu_mesh), Some(vertices)) = (meshes.get(draw.mesh), allocator.mesh_vertex_slice(&draw.mesh))
            else {
                all_ready = false;
                continue;
            };
            let RenderMeshBufferInfo::Indexed { count, index_format } = &gpu_mesh.buffer_info else {
                continue;
            };
            let Some(indices) = allocator.mesh_index_slice(&draw.mesh) else {
                all_ready = false;
                continue;
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind_group, &[draw.offset]);
            pass.set_vertex_buffer(0, *vertices.buffer.slice(..));
            pass.set_index_buffer(*indices.buffer.slice(..), *index_format);
            pass.draw_indexed(
                indices.range.start..(indices.range.start + *count),
                vertices.range.start as i32,
                0..1,
            );
            drew_any = true;
        }
    }

    if drew_any {
        state.valid = true;
    }
    if all_ready && drew_any {
        state.baked_key = state.pending_key;
        state.needs_bake = false;
        // Release per-draw staging memory once the static texture is baked.
        state.draws.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macro_sun_projection_uses_reverse_z_and_encloses_level_bounds() {
        let sun_dir_game = Vec3::new(0.6, -0.5, -0.62).normalize();
        let min = Vec3::new(-180.0, -15.0, -200.0);
        let max = Vec3::new(180.0, 95.0, 200.0);
        let proj = fit_macro_sun_matrix(sun_dir_game, min, max, MACRO_SHADOW_SIZE).expect("valid projection");

        assert!(proj.texel_size > 0.1 && proj.texel_size < 1.2);
        // Every corner of the level box must project inside valid NDC [-1, 1] x [-1, 1] x (0, 1).
        for xi in [min.x, max.x] {
            for yi in [min.y, max.y] {
                for zi in [min.z, max.z] {
                    let clip = proj.clip_from_world * Vec4::new(xi, yi, zi, 1.0);
                    assert!(clip.x.abs() <= 1.0, "x out of bounds: {}", clip.x);
                    assert!(clip.y.abs() <= 1.0, "y out of bounds: {}", clip.y);
                    assert!(clip.z > 0.0 && clip.z < 1.0, "z out of bounds: {}", clip.z);
                }
            }
        }
        // Reverse-Z check: moving toward the sun must increase clip.z (1 = near sun, 0 = far).
        let to_sun_bevy = -crate::coords::to_bevy(sun_dir_game).normalize();
        let shadowed = proj.clip_from_world * Vec4::new(0.0, 20.0, 0.0, 1.0);
        let closer_to_sun = proj.clip_from_world * (Vec3::new(0.0, 20.0, 0.0) + to_sun_bevy * 40.0).extend(1.0);
        assert!(
            closer_to_sun.z > shadowed.z,
            "reverse-Z ordering: sun-side ({}) must exceed shadowed ({})",
            closer_to_sun.z,
            shadowed.z
        );
    }
}
