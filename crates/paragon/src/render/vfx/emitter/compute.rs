//! Opt-in GPU integration. Camera axes must be orthonormal and frame count must equal the job count.
//! Particle orientation is a quaternion relative to the camera; zero means identity.
//! The integration uses semi-implicit Euler and clamped linear drag, without collisions or age maps.
//! Add `effects::compute::VfxComputePlugin` to `VfxPlugin`.
//! Submit persistent storage buffers through `ComputeJobs` in the render world before `RenderSystems::Render`.
//! The vertex buffer also needs `VERTEX` usage and the 96-byte layout below; draw six indexed vertices per slot.
//! Atlas UVs are precomputed, so disable the material's contact-sheet transform. Legacy emitters keep their CPU path.

use bevy::asset::embedded_asset;
use bevy::prelude::*;
use bevy::render::render_resource::{binding_types::*, *};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};

/// Packed GPU particle, nine aligned vectors (144 bytes), matching `Particle` in WGSL.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct GpuParticle {
    pub position_age: Vec4,
    pub velocity_lifetime: Vec4,
    pub acceleration_drag: Vec4,
    pub angular: Vec4,
    pub size_life: Vec4,
    pub color: Vec4,
    pub atlas: Vec4,
    pub frame_uv: Vec4,
    pub orientation: Vec4,
}

/// Interleaved storage/vertex buffer ABI. Frame UV xy carries the material's frame attributes.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct GpuBillboardVertex {
    pub position: Vec4,
    pub normal: Vec4,
    pub uv: Vec4,
    pub color: Vec4,
    pub frame_uv: Vec4,
    pub binormal: Vec4,
}

/// dt and count in `step.xy`; gravity and camera axes in the other vectors' xyz.
/// Count is limited to 2^24 so it remains exactly representable as f32.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct GpuFrame {
    pub step: Vec4,
    pub gravity: Vec4,
    pub camera_right: Vec4,
    pub camera_up: Vec4,
}

/// The sprite material's input locations over the interleaved compute output.
impl GpuBillboardVertex {
    pub fn vertex_layout() -> bevy::mesh::VertexBufferLayout {
        bevy::mesh::VertexBufferLayout {
            array_stride: 96,
            step_mode: VertexStepMode::Vertex,
            attributes: vec![
                VertexAttribute {
                    format: VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                },
                VertexAttribute {
                    format: VertexFormat::Float32x2,
                    offset: 32,
                    shader_location: 1,
                },
                VertexAttribute {
                    format: VertexFormat::Float32x2,
                    offset: 64,
                    shader_location: 2,
                },
                VertexAttribute {
                    format: VertexFormat::Float32x4,
                    offset: 48,
                    shader_location: 3,
                },
            ],
        }
    }
}

pub struct VfxComputePlugin;

fn shader_path() -> bevy::asset::AssetPath<'static> {
    // Derive the key from the same source location as embedded_asset!, including #[path] aliases.
    bevy::asset::AssetPath::from(bevy::asset::embedded_path!("../../shaders/dao_vfx_compute.wgsl"))
        .with_source("embedded")
}

/// Register the shader relative to this module's source location.
pub fn register_compute_assets(app: &mut App) {
    embedded_asset!(app, "../../shaders/dao_vfx_compute.wgsl");
}

impl Plugin for VfxComputePlugin {
    fn build(&self, app: &mut App) {
        if app
            .world()
            .contains_resource::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
        {
            register_compute_assets(app);
        }
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .init_resource::<ComputeJobs>()
                .add_systems(RenderStartup, init_pipeline)
                .add_systems(
                    Render,
                    dispatch
                        .in_set(RenderSystems::Render)
                        .before(bevy::render::renderer::render_system),
                );
        }
    }
}

/// A submitted frame owns buffer handles until both passes are encoded. No CPU readback is needed.
pub struct ComputeJob {
    pub frame: Buffer,
    pub particles: Buffer,
    pub vertices: Buffer,
    pub count: u32,
}

/// Jobs stay queued while the pipelines compile, then drain once, in submission order.
#[derive(Resource, Default)]
pub struct ComputeJobs(pub Vec<ComputeJob>);

#[derive(Resource)]
struct Pipelines {
    layout: BindGroupLayoutDescriptor,
    step: CachedComputePipelineId,
    expand: CachedComputePipelineId,
}

fn init_pipeline(mut commands: Commands, assets: Res<AssetServer>, cache: Res<PipelineCache>) {
    let layout = BindGroupLayoutDescriptor::new(
        "vfx compute layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                uniform_buffer::<GpuFrame>(false),
                storage_buffer::<Vec<GpuParticle>>(false),
                storage_buffer::<Vec<GpuBillboardVertex>>(false),
            ),
        ),
    );
    let shader = assets.load(shader_path());
    let pipeline = |entry: &'static str| {
        cache.queue_compute_pipeline(ComputePipelineDescriptor {
            label: Some(entry.into()),
            layout: vec![layout.clone()],
            shader: shader.clone(),
            entry_point: Some(entry.into()),
            ..default()
        })
    };
    let step = pipeline("vfx_step_particles");
    let expand = pipeline("vfx_expand_billboards");
    commands.insert_resource(Pipelines { layout, step, expand });
}

fn dispatch(
    mut jobs: ResMut<ComputeJobs>,
    pipelines: Res<Pipelines>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let (Some(step), Some(expand)) = (
        cache.get_compute_pipeline(pipelines.step),
        cache.get_compute_pipeline(pipelines.expand),
    ) else {
        return;
    };
    if jobs.0.is_empty() {
        return;
    }
    let layout = cache.get_bind_group_layout(&pipelines.layout);
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("vfx compute"),
    });
    for job in jobs.0.drain(..) {
        assert!(job.count <= 1 << 24, "particle count exceeds the frame ABI");
        assert!(job.count.div_ceil(64) <= device.limits().max_compute_workgroups_per_dimension);
        assert!(job.frame.size() >= 64);
        assert!(job.particles.size() >= u64::from(job.count) * GpuParticle::min_size().get());
        assert!(job.vertices.size() >= u64::from(job.count) * 4 * 96);
        if job.count == 0 {
            continue;
        }
        let bindings = device.create_bind_group(
            "vfx compute buffers",
            &layout,
            &BindGroupEntries::sequential((
                job.frame.as_entire_binding(),
                job.particles.as_entire_binding(),
                job.vertices.as_entire_binding(),
            )),
        );
        // Separate passes make the storage write -> read dependency explicit on Vulkan and Metal.
        for pipeline in [step, expand] {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups(job.count.div_ceil(64), 1, 1);
        }
    }
    queue.submit([encoder.finish()]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{align_of, offset_of, size_of};

    /// Vector implementation of the shader formulas, independent of the scalar oracle below.
    fn step(mut p: GpuParticle, frame: GpuFrame) -> GpuParticle {
        if p.size_life.w <= 0.0 {
            return p;
        }
        let dt = frame.step.x.max(0.0);
        let acceleration = p.acceleration_drag.truncate() + frame.gravity.truncate() * p.angular.w;
        let velocity =
            (p.velocity_lifetime.truncate() + acceleration * dt) * (1.0 - p.acceleration_drag.w.max(0.0) * dt).max(0.0);
        p.position_age = (p.position_age.truncate() + velocity * dt).extend(p.position_age.w + dt);
        p.velocity_lifetime = velocity.extend(p.velocity_lifetime.w);
        p.angular.y += p.angular.z * dt;
        p.angular.x += p.angular.y * dt;
        p.size_life.z = (p.position_age.w / p.velocity_lifetime.w.max(1e-5)).clamp(0.0, 1.0);
        p.size_life.w = f32::from(p.position_age.w < p.velocity_lifetime.w);
        p
    }

    fn expand(p: GpuParticle, frame: GpuFrame) -> [GpuBillboardVertex; 4] {
        let rotate = |axis: Vec3| {
            let q = p.orientation / p.orientation.length().max(1e-5);
            axis + 2.0 * q.truncate().cross(q.truncate().cross(axis) + q.w * axis)
        };
        let right = rotate(frame.camera_right.truncate());
        let up = rotate(frame.camera_up.truncate());
        let (s, c) = p.angular.x.sin_cos();
        let across = c * right + s * up;
        let along = c * up - s * right;
        let alive = f32::from(p.size_life.w > 0.0);
        [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y].map(|uv| {
            let offset = (uv * 2.0 - Vec2::ONE) * p.size_life.truncate().truncate() * alive;
            GpuBillboardVertex {
                position: (p.position_age.truncate() + across * offset.x + along * offset.y).extend(1.0),
                normal: across.cross(along).normalize().extend(0.0),
                uv: (p.atlas.truncate().truncate() + uv * Vec2::new(p.atlas.z, p.atlas.w))
                    .extend(0.0)
                    .extend(0.0),
                color: p.color * alive,
                frame_uv: p.frame_uv,
                binormal: along.extend(0.0),
            }
        })
    }

    fn particle() -> GpuParticle {
        GpuParticle {
            position_age: Vec4::new(1.0, 2.0, 3.0, 0.25),
            velocity_lifetime: Vec4::new(2.0, -1.0, 4.0, 2.0),
            acceleration_drag: Vec4::new(1.0, 0.0, -2.0, 0.5),
            angular: Vec4::new(0.0, 0.5, 2.0, 1.0),
            size_life: Vec4::new(2.0, 3.0, 0.0, 1.0),
            color: Vec4::new(0.2, 0.4, 0.6, 0.8),
            atlas: Vec4::new(0.25, 0.5, 0.25, 0.5),
            frame_uv: Vec4::new(0.75, 0.25, 0.0, 0.0),
            orientation: Vec4::W,
        }
    }

    fn frame() -> GpuFrame {
        GpuFrame {
            step: Vec4::new(0.25, 1.0, 0.0, 0.0),
            gravity: Vec4::new(0.0, 0.0, -10.0, 0.0),
            camera_right: Vec4::X,
            camera_up: Vec4::Y,
        }
    }

    #[test]
    fn gpu_layouts_match_wgsl_vectors_and_array_strides() {
        assert_eq!((size_of::<GpuParticle>(), align_of::<GpuParticle>()), (144, 16));
        assert_eq!(
            (size_of::<GpuBillboardVertex>(), align_of::<GpuBillboardVertex>()),
            (96, 16)
        );
        assert_eq!((size_of::<GpuFrame>(), align_of::<GpuFrame>()), (64, 16));
        assert_eq!(GpuParticle::min_size().get(), 144);
        assert_eq!(GpuBillboardVertex::min_size().get(), 96);
        assert_eq!(GpuFrame::min_size().get(), 64);
        assert_eq!(
            [
                offset_of!(GpuParticle, position_age),
                offset_of!(GpuParticle, velocity_lifetime),
                offset_of!(GpuParticle, acceleration_drag),
                offset_of!(GpuParticle, angular),
                offset_of!(GpuParticle, size_life),
                offset_of!(GpuParticle, color),
                offset_of!(GpuParticle, atlas),
                offset_of!(GpuParticle, frame_uv),
                offset_of!(GpuParticle, orientation),
            ],
            [0, 16, 32, 48, 64, 80, 96, 112, 128]
        );
        assert_eq!(
            [
                offset_of!(GpuBillboardVertex, position),
                offset_of!(GpuBillboardVertex, normal),
                offset_of!(GpuBillboardVertex, uv),
                offset_of!(GpuBillboardVertex, color),
                offset_of!(GpuBillboardVertex, frame_uv),
                offset_of!(GpuBillboardVertex, binormal),
            ],
            [0, 16, 32, 48, 64, 80]
        );
        assert_eq!(
            [
                offset_of!(GpuFrame, step),
                offset_of!(GpuFrame, gravity),
                offset_of!(GpuFrame, camera_right),
                offset_of!(GpuFrame, camera_up),
            ],
            [0, 16, 32, 48]
        );
    }

    #[test]
    fn shader_storage_members_match_the_host_layout() {
        use wgsl_parse::syntax::GlobalDeclaration;
        let shader = wgsl_parse::parse_str(include_str!("../../shaders/dao_vfx_compute.wgsl")).unwrap();
        for (name, fields, size) in [
            (
                "Particle",
                &[
                    "position_age",
                    "velocity_lifetime",
                    "acceleration_drag",
                    "angular",
                    "size_life",
                    "color",
                    "atlas",
                    "frame_uv",
                    "orientation",
                ][..],
                size_of::<GpuParticle>(),
            ),
            (
                "BillboardVertex",
                &["position", "normal", "uv", "color", "frame_uv", "binormal"][..],
                size_of::<GpuBillboardVertex>(),
            ),
            (
                "Frame",
                &["step", "gravity", "camera_right", "camera_up"][..],
                size_of::<GpuFrame>(),
            ),
        ] {
            let structure = shader
                .global_declarations
                .iter()
                .find_map(|declaration| match &**declaration {
                    GlobalDeclaration::Struct(s) if s.ident.to_string() == name => Some(s),
                    _ => None,
                })
                .unwrap();
            assert_eq!(structure.members.len() * 16, size);
            for (member, expected) in structure.members.iter().zip(fields) {
                assert_eq!(member.ident.to_string(), *expected);
                assert_eq!(member.ty.to_string(), "vec4<f32>");
                assert!(member.attributes.is_empty());
            }
        }
    }

    #[test]
    fn stepping_matches_scalar_integration_and_lifetime_boundaries() {
        for dt in [-1.0_f32, 0.0, 0.25, 1.75, 3.0] {
            let p = particle();
            let mut f = frame();
            f.step.x = dt;
            let actual = step(p, f);
            let dt = dt.max(0.0);
            for axis in 0..3 {
                let acceleration = p.acceleration_drag[axis] + f.gravity[axis] * p.angular.w;
                let velocity = (p.velocity_lifetime[axis] + acceleration * dt) * (1.0 - 0.5 * dt).max(0.0);
                assert_eq!(actual.velocity_lifetime[axis], velocity);
                assert_eq!(actual.position_age[axis], p.position_age[axis] + velocity * dt);
            }
            assert_eq!(actual.position_age.w, 0.25 + dt);
            assert_eq!(actual.size_life.z, ((0.25 + dt) / 2.0).clamp(0.0, 1.0));
            assert_eq!(actual.size_life.w, f32::from(0.25 + dt < 2.0));
            assert_eq!(actual.angular.y, 0.5 + 2.0 * dt);
            assert_eq!(actual.angular.x, (0.5 + 2.0 * dt) * dt);
        }
        let mut p = particle();
        p.velocity_lifetime.w = 0.0;
        assert_eq!(step(p, frame()).size_life.zw(), Vec2::new(1.0, 0.0));
        p.size_life.w = 0.0;
        assert_eq!(step(p, frame()).position_age, p.position_age);
        p.size_life.w = 1.0;
        p.acceleration_drag.w = -1.0;
        assert_eq!(step(p, frame()).velocity_lifetime.x, 2.25);
    }

    #[test]
    fn billboard_positions_uvs_orientation_and_dead_slots_match_cpu_quad() {
        for angle in [0.0, 0.5, std::f32::consts::FRAC_PI_2] {
            let mut p = particle();
            p.angular.x = angle;
            p.orientation = Vec4::from_array(Quat::from_rotation_y(0.3).to_array());
            let actual = expand(p, frame());
            let rotation = Quat::from_rotation_y(0.3) * Quat::from_rotation_z(angle);
            for (i, (x, y)) in [(-2.0, -3.0), (2.0, -3.0), (2.0, 3.0), (-2.0, 3.0)]
                .into_iter()
                .enumerate()
            {
                let expected = p.position_age.truncate() + rotation * Vec3::new(x, y, 0.0);
                assert!(actual[i].position.truncate().abs_diff_eq(expected, 1e-5));
                assert!(actual[i].normal.truncate().abs_diff_eq(rotation * Vec3::Z, 1e-5));
                assert!(actual[i].binormal.truncate().abs_diff_eq(rotation * Vec3::Y, 1e-5));
                assert_eq!(actual[i].color, p.color);
                assert_eq!(actual[i].frame_uv, p.frame_uv);
            }
            assert_eq!(
                actual.map(|v| v.uv.to_array()),
                [
                    [0.25, 0.5, 0.0, 0.0],
                    [0.5, 0.5, 0.0, 0.0],
                    [0.5, 1.0, 0.0, 0.0],
                    [0.25, 1.0, 0.0, 0.0],
                ]
            );
            p.size_life.w = 0.0;
            for vertex in expand(p, frame()) {
                assert_eq!(vertex.position, p.position_age.truncate().extend(1.0));
                assert_eq!(vertex.color, Vec4::ZERO);
            }
        }
    }

    #[test]
    fn plugin_registers_the_shader_at_the_pipeline_asset_path_without_a_renderer() {
        use bevy::asset::io::embedded::EmbeddedAssetRegistry;
        let mut app = App::new();
        app.init_resource::<EmbeddedAssetRegistry>()
            .add_plugins(VfxComputePlugin);
        let asset = app
            .world()
            .resource::<EmbeddedAssetRegistry>()
            .remove_asset(shader_path().path())
            .unwrap();
        assert_eq!(asset.value(), include_bytes!("../../shaders/dao_vfx_compute.wgsl"));
        let layout = GpuBillboardVertex::vertex_layout();
        assert_eq!(layout.array_stride, size_of::<GpuBillboardVertex>() as u64);
        assert_eq!(
            layout
                .attributes
                .iter()
                .map(|a| (a.shader_location, a.offset))
                .collect::<Vec<_>>(),
            [(0, 0), (1, 32), (2, 64), (3, 48)]
        );
    }

    #[test]
    fn compute_and_material_shaders_parse() {
        for source in [
            include_str!("../../shaders/dao_vfx_compute.wgsl"),
            include_str!("../../shaders/dao_vfx.wesl"),
            include_str!("../../shaders/dao_vfx_mesh.wesl"),
        ] {
            wgsl_parse::parse_str(source).unwrap();
        }
    }
}
