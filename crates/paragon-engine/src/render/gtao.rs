//! Native Ground-Truth Ambient Occlusion (XeGTAO) running in `Core3d` before bloom.
//!
//! Ported from DAOElgaraShaders (`occlusion.hlsl` + `occlusion_blur.hlsl`) to Bevy's reverse-Z depth
//! buffer and linear HDR `ViewTarget`. Unlike Bevy's built-in `ScreenSpaceAmbientOcclusion`, this
//! pass works with every MSAA sample count (`@if(GTAO_MSAA)`) and shades all custom `Dao*` world,
//! terrain, and character shaders while protecting bright HDR emissives.

use crate::render::enhancements::GraphicsEnhancements;
use crate::render::frame::GameFrameEffects;
use bevy::asset::embedded_asset;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, CachedRenderPipelineId, ColorTargetState,
    ColorWrites, Extent3d, FilterMode, FragmentState, LoadOp, Operations, PipelineCache, RenderPassColorAttachment,
    RenderPassDescriptor, RenderPipelineDescriptor, Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages,
    ShaderType, StoreOp, Texture, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat, TextureId,
    TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor, UniformBuffer,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::view::{ExtractedView, Msaa, ViewDepthStencilTexture, ViewTarget};
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use std::collections::HashMap;
use std::sync::Mutex;

const GTAO_FORMAT: TextureFormat = TextureFormat::R16Float;

/// Uniform parameters for `dao_gtao.wesl`.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub(crate) struct GtaoUniform {
    /// `(lens_x, lens_y, proj_c22, proj_c32)` extracted from `clip_from_view`.
    pub(crate) lens_proj: Vec4,
    /// `(strength, radius_meters, 1.0 / width, 1.0 / height)`.
    pub(crate) params: Vec4,
}

/// Computes `dao_gtao.wesl`'s projection and strength uniform from a camera's `clip_from_view` matrix.
pub(crate) fn gtao_uniform(clip_from_view: Mat4, strength: f32, radius: f32, size: Extent3d) -> GtaoUniform {
    let m00 = clip_from_view.x_axis.x.abs().max(1e-5);
    let m11 = clip_from_view.y_axis.y.abs().max(1e-5);
    let lens_x = 2.0 / m00;
    let lens_y = 2.0 / m11;
    let proj_c22 = clip_from_view.z_axis.z;
    let proj_c32 = clip_from_view.w_axis.z;
    let inv_w = 1.0 / (size.width.max(1) as f32);
    let inv_h = 1.0 / (size.height.max(1) as f32);
    GtaoUniform {
        lens_proj: Vec4::new(lens_x, lens_y, proj_c22, proj_c32),
        params: Vec4::new(strength, radius, inv_w, inv_h),
    }
}

/// Registers the 3-pass MSAA-compatible XeGTAO post-process in `Core3d` before HDR bloom.
pub struct GtaoPlugin;

impl Plugin for GtaoPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/dao_gtao.wesl");
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<GtaoScratch>()
            .add_systems(RenderStartup, init_gtao_pipelines)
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

#[derive(Resource, Default)]
pub(crate) struct GtaoScratch {
    size: Option<Extent3d>,
    ao_a: Option<ScratchTarget>,
    ao_b: Option<ScratchTarget>,
    uniform: UniformBuffer<GtaoUniform>,
}

fn make_layout_set(
    label_suffix: &str,
    depth: bevy::render::render_resource::BindGroupLayoutEntryBuilder,
) -> GtaoLayoutSet {
    let float_tex = || texture_2d(TextureSampleType::Float { filterable: true });
    let trace = BindGroupLayoutDescriptor::new(
        format!("dao_gtao_trace_{label_suffix}"),
        &BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (depth, uniform_buffer::<GtaoUniform>(false))),
    );
    let blur_h = BindGroupLayoutDescriptor::new(
        format!("dao_gtao_blur_h_{label_suffix}"),
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                depth,
                uniform_buffer::<GtaoUniform>(false),
                float_tex(),
                sampler(SamplerBindingType::Filtering),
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
    if enhancements.as_ref().and_then(|e| e.ao.params()).is_none() {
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
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut scratch: ResMut<GtaoScratch>,
    views: Query<(&ViewTarget, &ExtractedView), With<GameFrameEffects>>,
) {
    let Some((strength, radius)) = enhancements.as_ref().and_then(|e| e.ao.params()) else {
        return;
    };
    let Some((target, view)) = views.iter().next() else {
        return;
    };
    let size = target.main_texture().size();
    if scratch.size != Some(size) {
        scratch.ao_a = Some(create_scratch_target(&device, size, "dao_gtao_a"));
        scratch.ao_b = Some(create_scratch_target(&device, size, "dao_gtao_b"));
        scratch.size = Some(size);
    }
    scratch
        .uniform
        .set(gtao_uniform(view.clip_from_view, strength, radius, size));
    scratch.uniform.write_buffer(&device, &queue);
}

type GtaoView<'w, 's> =
    ViewQuery<'w, 's, (&'static ViewTarget, &'static ViewDepthStencilTexture), With<GameFrameEffects>>;

pub(crate) fn gtao_pass(
    view: GtaoView,
    enhancements: Option<Res<GraphicsEnhancements>>,
    pipelines: Res<GtaoPipelines>,
    scratch: Res<GtaoScratch>,
    cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    if enhancements.as_ref().and_then(|e| e.ao.params()).is_none() {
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
    let (Some(ao_a), Some(ao_b), Some(uniform_binding)) =
        (scratch.ao_a.as_ref(), scratch.ao_b.as_ref(), scratch.uniform.binding())
    else {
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

    let trace_bg = device.create_bind_group(
        "dao_gtao_trace_bg",
        &cache.get_bind_group_layout(&layouts.trace),
        &BindGroupEntries::sequential((&depth_view, uniform_binding.clone())),
    );
    let blur_h_bg = device.create_bind_group(
        "dao_gtao_blur_h_bg",
        &cache.get_bind_group_layout(&layouts.blur_h),
        &BindGroupEntries::sequential((
            &depth_view,
            uniform_binding.clone(),
            &ao_a.view,
            &pipelines.linear_sampler,
        )),
    );
    let post = target.post_process_write();
    let composite_bg = device.create_bind_group(
        "dao_gtao_composite_bg",
        &cache.get_bind_group_layout(&layouts.composite),
        &BindGroupEntries::sequential((
            &depth_view,
            uniform_binding,
            &ao_b.view,
            &pipelines.linear_sampler,
            post.source,
        )),
    );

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
        pass.set_bind_group(0, &trace_bg, &[]);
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
        pass.set_bind_group(0, &blur_h_bg, &[]);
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
        pass.set_bind_group(0, &composite_bg, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::camera::CameraProjection;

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
        let u = gtao_uniform(
            clip_from_view,
            0.75,
            0.85,
            Extent3d {
                width: 1280,
                height: 720,
                depth_or_array_layers: 1,
            },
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
}
