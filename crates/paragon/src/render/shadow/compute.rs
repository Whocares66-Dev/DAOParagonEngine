//! Near-cover prefilter. Receivers retain their existing bindings and shared-block fallback.
//! The independent R32Float result is prepared after the near depth map has been drawn.

use super::Quality;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::light::DirectionalLightShadowMap;
use bevy::pbr::{LATE_SHADOW_PASS, ViewShadowBindings, per_view_shadow_pass, shared_shadow_pass};
use bevy::prelude::*;
use bevy::render::render_resource::binding_types::{texture_2d, texture_2d_array, texture_storage_2d};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};

pub(super) struct ShadowBlurPlugin;

impl Plugin for ShadowBlurPlugin {
    fn build(&self, app: &mut App) {
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        let opt_in = std::env::var_os("PARAGON_SHADOW_COMPUTE").is_some();
        render_app
            .insert_resource(BlurSettings {
                opt_in,
                ..Default::default()
            })
            .init_resource::<NearShadowCover>()
            .add_systems(ExtractSchedule, extract_settings)
            .add_systems(RenderStartup, init_pipelines)
            .add_systems(Render, allocate_cover.in_set(RenderSystems::PrepareResources))
            .add_systems(
                Core3d,
                blur_near
                    .after(per_view_shadow_pass::<LATE_SHADOW_PASS>)
                    .after(shared_shadow_pass::<LATE_SHADOW_PASS>)
                    .before(Core3dSystems::MainPass),
            );
    }
}

#[derive(Resource, Default)]
struct BlurSettings {
    size: u32,
    enabled: bool,
    opt_in: bool,
}

fn extract_settings(
    mut settings: ResMut<BlurSettings>,
    map: Extract<Res<DirectionalLightShadowMap>>,
    quality: Extract<Option<Res<Quality>>>,
) {
    settings.size = map.size as u32;
    settings.enabled = settings.opt_in
        && quality
            .as_ref()
            .is_some_and(|q| q.0.maps().is_some_and(|m| m.near_blurred));
}

#[derive(Resource)]
pub(super) struct ShadowBlurPipelines {
    horizontal_layout: BindGroupLayoutDescriptor,
    vertical_layout: BindGroupLayoutDescriptor,
    horizontal: CachedComputePipelineId,
    vertical: CachedComputePipelineId,
}

fn init_pipelines(mut commands: Commands, assets: Res<AssetServer>, cache: Res<PipelineCache>) {
    let horizontal_layout = BindGroupLayoutDescriptor::new(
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
    let vertical_layout = BindGroupLayoutDescriptor::new(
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
    let shader = assets.load("embedded://paragon/render/shaders/dao_shadow_blur.wgsl");
    let queue = |entry: &'static str, layout: &BindGroupLayoutDescriptor| {
        cache.queue_compute_pipeline(ComputePipelineDescriptor {
            label: Some(entry.into()),
            layout: vec![layout.clone()],
            shader: shader.clone(),
            entry_point: Some(entry.into()),
            ..default()
        })
    };
    commands.insert_resource(ShadowBlurPipelines {
        horizontal: queue("shadow_blur_h", &horizontal_layout),
        vertical: queue("shadow_blur_v", &vertical_layout),
        horizontal_layout,
        vertical_layout,
    });
}

/// Scratch and output are separate textures: no storage read/write or filterable-float features.
/// Camera schedules execute sequentially, so this scratch pair can be reused for each view.
#[derive(Resource, Default)]
pub(super) struct NearShadowCover {
    size: u32,
    textures: Option<(TextureView, TextureView)>,
}

fn allocate_cover(mut cover: ResMut<NearShadowCover>, settings: Res<BlurSettings>, device: Res<RenderDevice>) {
    if !settings.enabled || settings.size == 0 {
        cover.textures = None;
        cover.size = 0;
        return;
    }
    if cover.size == settings.size && cover.textures.is_some() {
        return;
    }
    let make = |label| {
        device
            .create_texture(&TextureDescriptor {
                label: Some(label),
                size: Extent3d {
                    width: settings.size,
                    height: settings.size,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::R32Float,
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::STORAGE_BINDING,
                view_formats: &[],
            })
            .create_view(&TextureViewDescriptor::default())
    };
    cover.textures = Some((make("dao_shadow_horizontal"), make("dao_shadow_cover")));
    cover.size = settings.size;
}

fn blur_near(
    view: ViewQuery<&ViewShadowBindings>,
    cover: Res<NearShadowCover>,
    pipelines: Res<ShadowBlurPipelines>,
    cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let (Some((horizontal, output)), Some(h), Some(v)) = (
        cover.textures.as_ref(),
        cache.get_compute_pipeline(pipelines.horizontal),
        cache.get_compute_pipeline(pipelines.vertical),
    ) else {
        return;
    };
    // The receivers read directional_lights[0]; its first shadow cascade starts at layer zero.
    // Use an array view even with one layer, matching texture_depth_2d_array on every backend.
    let depth = view
        .into_inner()
        .directional_light_depth_texture
        .create_view(&TextureViewDescriptor {
            label: Some("dao_shadow_near_depth"),
            dimension: Some(TextureViewDimension::D2Array),
            base_array_layer: 0,
            array_layer_count: Some(1),
            ..default()
        });
    let device = ctx.render_device();
    let h_group = device.create_bind_group(
        "dao_shadow_blur_h_group",
        &cache.get_bind_group_layout(&pipelines.horizontal_layout),
        &BindGroupEntries::with_indices(((0, &depth), (1, horizontal))),
    );
    let v_group = device.create_bind_group(
        "dao_shadow_blur_v_group",
        &cache.get_bind_group_layout(&pipelines.vertical_layout),
        &BindGroupEntries::with_indices(((2, horizontal), (3, output))),
    );
    // Separate passes make the storage-write -> texture-read dependency explicit to wgpu.
    for (pipeline, group, x, y) in [
        (h, &h_group, cover.size.div_ceil(64), cover.size),
        (v, &v_group, cover.size, cover.size.div_ceil(64)),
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
    const RECEIVER: &str = include_str!("../shaders/dao_shadow.wesl");
    const COMPUTE: &str = include_str!("../shaders/dao_shadow_blur.wgsl");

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
}
