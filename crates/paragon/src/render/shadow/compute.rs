//! Prefilter the near cascade's cover between Bevy's shadow and main passes.

use super::{Quality, apply};
use crate::render::material::{static_mesh::DaoStatic, terrain::DaoTerrain, tree::DaoTree};
use bevy::asset::{AssetEventSystems, uuid_handle};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::light::DirectionalLightShadowMap;
use bevy::pbr::{LATE_SHADOW_PASS, ViewShadowBindings, per_view_shadow_pass, shared_shadow_pass};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{texture_2d, texture_2d_array, texture_storage_2d};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use std::ffi::OsStr;

/// Reserved render-world image ID shared by the receiver bind groups.
pub(crate) static NEAR_COVER_IMAGE: Handle<Image> = uuid_handle!("0418786d-da6c-4d3b-a76e-0a5eb3ef017c");

pub(super) struct ShadowBlurPlugin;

fn shadow_compute_enabled(setting: Option<&OsStr>) -> bool {
    setting.is_none_or(|value| value != "0" && value != "false")
}

impl Plugin for ShadowBlurPlugin {
    fn build(&self, app: &mut App) {
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<BlurSettings>()
            .init_resource::<NearShadowCover>()
            .add_systems(RenderStartup, reset_cover)
            .add_systems(
                Render,
                allocate_cover
                    .after(RenderSystems::ExtractCommands)
                    .before(RenderSystems::PrepareAssets),
            );
        if shadow_compute_enabled(std::env::var_os("PARAGON_SHADOW_COMPUTE").as_deref()) {
            render_app
                .add_systems(ExtractSchedule, extract_settings)
                .add_systems(RenderStartup, init_pipelines)
                .add_systems(
                    Core3d,
                    blur_near
                        .after(per_view_shadow_pass::<LATE_SHADOW_PASS>)
                        .after(shared_shadow_pass::<LATE_SHADOW_PASS>)
                        .before(Core3dSystems::MainPass),
                );
            app.init_resource::<BlurSettings>()
                .add_systems(PostUpdate, update_settings.after(apply).before(AssetEventSystems));
        }
    }
}

#[derive(Resource, Default, Clone, Copy, PartialEq, Eq)]
struct BlurSettings {
    size: u32,
}

fn update_settings(
    mut settings: ResMut<BlurSettings>,
    map: Res<DirectionalLightShadowMap>,
    quality: Res<Quality>,
    mut terrain: ResMut<Assets<DaoTerrain>>,
    mut trees: ResMut<Assets<DaoTree>>,
    mut statics: ResMut<Assets<DaoStatic>>,
) {
    let size = if quality.0.maps().is_some_and(|maps| maps.near_blurred) {
        map.size as u32
    } else {
        0
    };
    if settings.size != size {
        settings.size = size;
        // Changing a GpuImage entry does not update existing material bind groups.
        // Emit material modification events before Bevy extracts this frame's assets.
        terrain.iter_mut().for_each(drop);
        trees.iter_mut().for_each(drop);
        statics.iter_mut().for_each(drop);
    }
}

fn extract_settings(mut settings: ResMut<BlurSettings>, source: Extract<Res<BlurSettings>>) {
    settings.set_if_neq(**source);
}

#[derive(Resource)]
struct ShadowBlurPipelines {
    horizontal_layout: BindGroupLayout,
    vertical_layout: BindGroupLayout,
    horizontal: ComputePipeline,
    vertical: ComputePipeline,
}

fn init_pipelines(mut commands: Commands, device: Res<RenderDevice>) {
    if !device.features().contains(WgpuFeatures::FLOAT32_FILTERABLE) {
        commands.remove_resource::<ShadowBlurPipelines>();
        return;
    }
    let horizontal_layout = device.create_bind_group_layout(
        "dao_shadow_blur_h_layout",
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::COMPUTE,
            (
                (0, texture_2d_array(TextureSampleType::Depth)),
                (
                    1,
                    texture_storage_2d(TextureFormat::R32Float, StorageTextureAccess::WriteOnly),
                ),
            ),
        ),
    );
    let vertical_layout = device.create_bind_group_layout(
        "dao_shadow_blur_v_layout",
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::COMPUTE,
            (
                (2, texture_2d(TextureSampleType::Float { filterable: false })),
                (
                    3,
                    texture_storage_2d(TextureFormat::R32Float, StorageTextureAccess::WriteOnly),
                ),
            ),
        ),
    );
    // Compile at RenderStartup so no receiver can see an allocated cover before its passes are ready.
    let module = device.create_and_validate_shader_module(ShaderModuleDescriptor {
        label: Some("dao_shadow_blur"),
        source: ShaderSource::Wgsl(include_str!("../shaders/dao_shadow_blur.wgsl").into()),
    });
    let compile = |entry, layout: &BindGroupLayout| {
        let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            bind_group_layouts: &[Some(layout.value())],
            ..default()
        });
        device.create_compute_pipeline(&RawComputePipelineDescriptor {
            label: Some(entry),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some(entry),
            compilation_options: default(),
            cache: None,
        })
    };
    commands.insert_resource(ShadowBlurPipelines {
        horizontal: compile("shadow_blur_h", &horizontal_layout),
        vertical: compile("shadow_blur_v", &vertical_layout),
        horizontal_layout,
        vertical_layout,
    });
}

#[derive(Resource, Default)]
pub(crate) struct NearShadowCover {
    size: u32,
    passes: Option<CoverPasses>,
    sampler: Option<Sampler>,
}

struct CoverPasses {
    output: TextureView,
    horizontal: TextureView,
    vertical_group: BindGroup,
    depth: Option<DepthInput>,
}

struct DepthInput {
    id: TextureId,
    _view: TextureView,
    group: BindGroup,
}

impl NearShadowCover {
    pub(crate) fn near_cover_view(&self) -> Option<&TextureView> {
        self.passes.as_ref().map(|passes| &passes.output)
    }
}

fn reset_cover(mut cover: ResMut<NearShadowCover>) {
    *cover = NearShadowCover::default();
}

fn cover_descriptor(label: &'static str, size: u32, compute: bool) -> TextureDescriptor<'static> {
    let (format, usage) = if compute {
        (TextureFormat::R32Float, TextureUsages::STORAGE_BINDING)
    } else {
        (TextureFormat::Rgba8Unorm, TextureUsages::empty())
    };
    TextureDescriptor {
        label: Some(label),
        size: Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::TEXTURE_BINDING | usage,
        view_formats: &[],
    }
}

fn allocate_cover(
    mut cover: ResMut<NearShadowCover>,
    settings: Res<BlurSettings>,
    pipelines: Option<Res<ShadowBlurPipelines>>,
    device: Res<RenderDevice>,
    mut images: ResMut<RenderAssets<GpuImage>>,
) {
    let size = pipelines
        .as_ref()
        .map_or(0, |_| settings.size.min(device.limits().max_texture_dimension_2d));
    if cover.size == size && cover.sampler.is_some() {
        return;
    }

    let output_descriptor = cover_descriptor("dao_shadow_cover", size.max(1), size != 0);
    let output = device.create_texture(&output_descriptor);
    cover.passes = pipelines.filter(|_| size != 0).map(|pipelines| {
        let horizontal = device
            .create_texture(&cover_descriptor("dao_shadow_horizontal", size, true))
            .create_view(&TextureViewDescriptor::default());
        let output = output.create_view(&TextureViewDescriptor::default());
        let vertical_group = device.create_bind_group(
            "dao_shadow_blur_v_group",
            &pipelines.vertical_layout,
            &BindGroupEntries::with_indices(((2, &horizontal), (3, &output))),
        );
        CoverPasses {
            output,
            horizontal,
            vertical_group,
            depth: None,
        }
    });
    let texture_view = cover
        .near_cover_view()
        .cloned()
        .unwrap_or_else(|| output.create_view(&TextureViewDescriptor::default()));
    let sampler = cover.sampler.get_or_insert_with(|| {
        device.create_sampler(&SamplerDescriptor {
            label: Some("dao_shadow_cover_linear_clamp"),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..default()
        })
    });
    images.insert(
        NEAR_COVER_IMAGE.id(),
        GpuImage {
            texture: output,
            texture_view,
            sampler: sampler.clone(),
            texture_descriptor: output_descriptor,
            texture_view_descriptor: None,
            had_data: false,
        },
    );
    cover.size = size;
}

fn blur_near(
    view: ViewQuery<&ViewShadowBindings>,
    mut cover: ResMut<NearShadowCover>,
    pipelines: Option<Res<ShadowBlurPipelines>>,
    mut ctx: RenderContext,
) {
    let size = cover.size;
    let (Some(passes), Some(pipelines)) = (cover.passes.as_mut(), pipelines) else {
        return;
    };
    // Bevy shares the depth array across cameras and renders each camera's cascades before
    // its main pass. The first directional light's near cascade starts at layer zero.
    let texture = &view.into_inner().directional_light_depth_texture;
    if passes.depth.as_ref().is_none_or(|depth| depth.id != texture.id()) {
        let depth = texture.create_view(&TextureViewDescriptor {
            label: Some("dao_shadow_near_depth"),
            dimension: Some(TextureViewDimension::D2Array),
            aspect: TextureAspect::DepthOnly,
            array_layer_count: Some(1),
            ..default()
        });
        let group = ctx.render_device().create_bind_group(
            "dao_shadow_blur_h_group",
            &pipelines.horizontal_layout,
            &BindGroupEntries::with_indices(((0, &depth), (1, &passes.horizontal))),
        );
        passes.depth = Some(DepthInput {
            id: texture.id(),
            _view: depth,
            group,
        });
    }
    let depth = passes.depth.as_ref().expect("near depth binding");
    // Separate passes make the storage-write to texture-read dependency explicit to wgpu.
    for (pipeline, group, x, y) in [
        (&pipelines.horizontal, &depth.group, size.div_ceil(64), size),
        (&pipelines.vertical, &passes.vertical_group, size, size.div_ceil(64)),
    ] {
        let mut pass = ctx.command_encoder().begin_compute_pass(&ComputePassDescriptor {
            label: Some("dao_shadow_blur"),
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.dispatch_workgroups(x, y, 1);
    }
}

#[cfg(test)]
mod tests {
    use super::shadow_compute_enabled;
    use std::ffi::OsStr;

    const RECEIVER: &str = include_str!("../shaders/dao_shadow.wesl");
    const COMPUTE: &str = include_str!("../shaders/dao_shadow_blur.wgsl");

    #[test]
    fn compute_shadows_default_on_and_allow_opt_out() {
        assert!(shadow_compute_enabled(None));
        for setting in ["", "1", "true"] {
            assert!(shadow_compute_enabled(Some(OsStr::new(setting))));
        }
        for setting in ["0", "false"] {
            assert!(!shadow_compute_enabled(Some(OsStr::new(setting))));
        }
    }

    fn blur_once(s: f32) -> f32 {
        // Exact f32 encoding of the shader/exe literal 0.142857149.
        (s * s * f32::from_bits(0x3e12_4925)).clamp(0.0, 1.0)
    }

    // Scalar transcription of across()/blurred(), keeping every addition's order.
    fn reference_pass(center: f32, minus1: f32, plus1: f32, minus2: f32, plus2: f32) -> f32 {
        blur_once(1.6 * center + 2.25 * (minus1 + plus1) + 0.45 * (minus2 + plus2))
    }

    fn load(image: &[f32], width: usize, height: usize, x: i32, y: i32) -> f32 {
        image[y.clamp(0, height as i32 - 1) as usize * width + x.clamp(0, width as i32 - 1) as usize]
    }

    fn across(image: &[f32], width: usize, height: usize, x: i32, y: i32) -> f32 {
        let at = |dx| load(image, width, height, x + dx, y);
        reference_pass(at(0), at(-1), at(1), at(-2), at(2))
    }

    fn blurred(image: &[f32], width: usize, height: usize, x: i32, y: i32) -> f32 {
        let at = |dy| across(image, width, height, x, y + dy);
        reference_pass(at(0), at(-1), at(1), at(-2), at(2))
    }

    // Emulate the actual 64 lanes' strided loads, barrier, and guarded stores, including
    // redundant clamped loads in partial workgroups. No GPU or fused operations required.
    fn tiled_pass(input: &[f32], width: usize, height: usize, vertical: bool) -> Vec<f32> {
        let mut output = vec![f32::NAN; input.len()];
        let (length, lines) = if vertical { (height, width) } else { (width, height) };
        for line in 0..lines {
            for group in 0..length.div_ceil(64) {
                let mut tile = [f32::NAN; 68];
                for lane in 0..64 {
                    for i in (lane..68).step_by(64) {
                        let along = (group * 64 + i) as i32 - 2;
                        let (x, y) = if vertical {
                            (line as i32, along)
                        } else {
                            (along, line as i32)
                        };
                        tile[i] = load(input, width, height, x, y);
                    }
                }
                // All 68 slots have been written before any lane reads the tile.
                assert!(tile.iter().all(|v| v.is_finite()));
                for lane in 0..64 {
                    let s = 1.6 * tile[lane + 2]
                        + 2.25 * (tile[lane + 1] + tile[lane + 3])
                        + 0.45 * (tile[lane] + tile[lane + 4]);
                    let value = blur_once(s);
                    let along = group * 64 + lane;
                    if along < length {
                        let (x, y) = if vertical { (line, along) } else { (along, line) };
                        output[y * width + x] = value;
                    }
                }
            }
        }
        output
    }

    fn fixture(width: usize, height: usize, pattern: u32) -> Vec<f32> {
        let mut state = 0x12345678u32;
        (0..width * height)
            .map(|i| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let empty = match pattern {
                    0 => false,
                    1 => true,
                    2 => i % 2 == 0,
                    3 => i % width >= width / 2,
                    _ => state & 7 == 0,
                };
                f32::from(empty)
            })
            .collect()
    }

    #[test]
    fn tiled_two_pass_matches_receiver_blurred_bit_for_bit() {
        for (width, height) in [(1, 1), (2, 3), (63, 65), (64, 64), (65, 129), (129, 67)] {
            for pattern in 0..5 {
                let input = fixture(width, height, pattern);
                let horizontal = tiled_pass(&input, width, height, false);
                let output = tiled_pass(&horizontal, width, height, true);
                for y in 0..height {
                    for x in 0..width {
                        assert_eq!(
                            output[y * width + x].to_bits(),
                            blurred(&input, width, height, x as i32, y as i32).to_bits(),
                            "{width}x{height}, pattern {pattern}, ({x}, {y})"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn shared_six_by_six_matches_all_four_receiver_corners() {
        let (width, height) = (9, 7);
        for pattern in 0..5 {
            let image = fixture(width, height, pattern);
            for y in -3..height as i32 + 3 {
                for x in -3..width as i32 + 3 {
                    let mut rows = [[0.0; 2]; 6];
                    for (row, pair) in rows.iter_mut().enumerate() {
                        let texels: [f32; 6] = std::array::from_fn(|column| {
                            load(&image, width, height, x + column as i32 - 2, y + row as i32 - 2)
                        });
                        for column in 0..2 {
                            pair[column] = reference_pass(
                                texels[column + 2],
                                texels[column + 1],
                                texels[column + 3],
                                texels[column],
                                texels[column + 4],
                            );
                        }
                    }
                    for dy in 0..2 {
                        for dx in 0..2 {
                            let value = reference_pass(
                                rows[dy + 2][dx],
                                rows[dy + 1][dx],
                                rows[dy + 3][dx],
                                rows[dy][dx],
                                rows[dy + 4][dx],
                            );
                            assert_eq!(
                                value.to_bits(),
                                blurred(&image, width, height, x + dx as i32, y + dy as i32).to_bits()
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn compute_wgsl_parses_and_keeps_receiver_arithmetic() {
        wgsl_parse::parse_str(COMPUTE).expect("portable shared-memory WGSL");
        wgsl_parse::parse_str(RECEIVER).expect("optimized receiver WESL");
        let body = crate::render::shader_fn_body;
        assert_eq!(body(COMPUTE, "blur_once").trim(), body(RECEIVER, "blur_once").trim());
        assert!(body(RECEIVER, "across").contains("1.6 * cover(layer, t) + 2.25 *"));
        assert!(body(RECEIVER, "blurred").contains("1.6 * across(layer, t) + 2.25 *"));
        assert!(body(COMPUTE, "filtered").contains("1.6 * tile[i + 2u] + 2.25 *"));
        for entry in ["shadow_blur_h", "shadow_blur_v"] {
            let kernel = body(COMPUTE, entry);
            assert!(!kernel.contains("return"));
            assert_eq!(kernel.matches("workgroupBarrier();").count(), 1);
            assert!(kernel.find("workgroupBarrier();") < kernel.find("textureStore("));
        }
        assert!(!COMPUTE.contains("textureSample"));
    }

    #[test]
    fn linked_shadow_receivers_lower_to_vulkan_and_metal() {
        use bevy::asset::Assets;
        use bevy::shader::{Shader, ShaderCache, ShaderCacheSource, ShaderDefVal};
        use naga::back::{msl, spv};
        use naga::valid::{Capabilities, ValidationFlags, Validator};

        let mut cache = ShaderCache::new((), |_, source, _| match source {
            ShaderCacheSource::Wgsl(wgsl) => Ok(wgsl),
            _ => panic!("expected WGSL"),
        });
        let mut shaders = Assets::<Shader>::default();
        let mut register = |source: &'static str, path: &'static str| {
            let shader = Shader::from_wesl(source, path);
            let id = shaders.add(shader.clone()).id();
            cache.set_shader(id, shader);
            id
        };
        register(
            r#"
struct View { view_from_world: mat4x4<f32>, world_position: vec3<f32> }
struct Cascade { clip_from_world: mat4x4<f32>, far_bound: f32 }
struct Sun { flags: u32, depth_texture_base_index: u32, cascades: array<Cascade, 2> }
struct Lights { directional_lights: array<Sun, 1>, n_directional_lights: u32 }
@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<uniform> lights: Lights;
@group(0) @binding(5) var directional_shadow_textures: texture_depth_2d_array;
"#,
            "embedded://bevy_pbr/render/mesh_view_bindings.wesl",
        );
        register(RECEIVER, "embedded://paragon/render/shaders/dao_shadow.wesl");
        register(
            include_str!("../shaders/dao_common.wesl"),
            "embedded://paragon/render/shaders/dao_common.wesl",
        );
        register(
            r#"struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) uv_b: vec2<f32>,
    @location(4) world_tangent: vec4<f32>,
    @location(6) @interpolate(flat) instance_index: u32,
};"#,
            "embedded://bevy_pbr/render/forward_io.wesl",
        );
        register(
            "fn get_tag(instance: u32) -> u32 { return instance; }",
            "embedded://bevy_pbr/render/mesh_functions.wesl",
        );
        let static_mesh = register(
            include_str!("../shaders/dao_static.wesl"),
            "embedded://paragon/render/shaders/dao_static.wesl",
        );
        let caller = register(
            r#"
import paragon::render::shaders::dao_shadow::{sun_shadow, sun_shadow_taps, sun_shadow_prefiltered};
@group(3) @binding(15) var cover_tex: texture_2d<f32>;
@group(3) @binding(16) var cover_sampler: sampler;
@fragment
fn fragment(@location(0) p: vec3<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(sun_shadow(p), sun_shadow_taps(p, true),
        sun_shadow_prefiltered(p, cover_tex, cover_sampler), 1.0);
}
"#,
            "shaders/shadow_caller.wesl",
        );
        for shader in [caller, static_mesh] {
            for blur in [false, true] {
                let wgsl = cache
                    .get(
                        0,
                        shader,
                        &[
                            ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
                            ShaderDefVal::Bool("SHADOW_NEAR_BLUR".into(), blur),
                        ],
                    )
                    .unwrap();
                let module =
                    naga::front::wgsl::parse_str(&wgsl).unwrap_or_else(|err| panic!("{}", err.emit_to_string(&wgsl)));
                if shader == static_mesh {
                    assert_eq!(wgsl.contains("sun_shadow_prefiltered"), blur);
                    let binding_type = |binding| {
                        module.global_variables.iter().find_map(|(_, var)| {
                            (var.binding == Some(naga::ResourceBinding { group: 3, binding }))
                                .then_some(&module.types[var.ty].inner)
                        })
                    };
                    for binding in 15..=17 {
                        assert!(matches!(
                            binding_type(binding),
                            Some(naga::TypeInner::Array {
                                size: naga::ArraySize::Dynamic,
                                ..
                            })
                        ));
                    }
                    if blur {
                        assert!(matches!(
                            binding_type(18),
                            Some(naga::TypeInner::Image {
                                dim: naga::ImageDimension::D2,
                                arrayed: false,
                                class: naga::ImageClass::Sampled {
                                    kind: naga::ScalarKind::Float,
                                    multi: false
                                },
                            })
                        ));
                        assert_eq!(binding_type(19), Some(&naga::TypeInner::Sampler { comparison: false }));
                    }
                }
                let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
                    .validate(&module)
                    .unwrap();
                spv::write_vec(&module, &info, &spv::Options::default(), None).unwrap();
                let (_, translation) = msl::write_string(
                    &module,
                    &info,
                    &msl::Options::default(),
                    &msl::PipelineOptions::default(),
                )
                .unwrap();
                assert!(translation.entry_point_names[0].is_ok());
            }
        }
    }
}
