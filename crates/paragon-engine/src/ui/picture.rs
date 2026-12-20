//! A save's picture: the world without the interface. The engine asks for it as a deferred screenshot with the
//! hide-the-interface flag (`IGraphicsInternal::RequestScreenshot` 0x00527F90, from `GameModeLoading::Worker`
//! 0x006C6520's state 10 at 0x006C6BC0: `SaveLoadProxy::ScreenshotPath` 0x006CB7A0's `screen.dds`), and
//! `IGraphicsInternal::EndFrame` 0x00528BB0 takes it in the GUI pass after the scene and the vignette and before
//! `DisplayMovies` 0x00528640 and `DrawGuiMovies` 0x005287B0, clearing the flag (+0x154) so that the movies are drawn
//! on the frame that follows it. Here the frame is captured before the interface's movies and the display gamma ramp.
//! HDR frames are already tonemapped at that point. The GPU center-crops the frame to vanilla's `436:256`
//! `Screenshot_mc` aspect ratio (`D3DSwapChain::SaveToFile` `0x00879750`, `mode == 1`) and box-filters it down to
//! `1024x512` (2x vanilla's `512x256`) sRGB bytes before readback and DDS encoding
//! ([`crate::ui::saves::dds_from_rgba_rows`]).

use crate::ui::saves::{SAVE_THUMBNAIL_HEIGHT, SAVE_THUMBNAIL_WIDTH};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::render_resource::{
    Buffer, BufferDescriptor, BufferUsages, Extent3d, MapMode, TexelCopyBufferInfo, TexelCopyBufferLayout, Texture,
    TextureDescriptor, TextureDimension, TextureFormat, TextureUsages, TextureView,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::view::ViewTarget;
use bevy::render::{RenderApp, RenderSystems};
use paragon_gui::player::wgpu;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

/// The bytes per pixel of the RGBA8 readback, in either render path.
const PIXEL_BYTES: usize = 4;

const MAP_PENDING: u8 = 0;
const MAP_OK: u8 = 1;
const MAP_ERR: u8 = 2;

pub(crate) const THUMBNAIL_BLIT_SHADER: &str = r"
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

const CROP_ASPECT: f32 = 436.0 / 256.0;
const OUT_SIZE: vec2<f32> = vec2<f32>(1024.0, 512.0);

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

fn srgb_rgb(rgb: vec3<f32>) -> vec3<f32> {
    let clamped = saturate(rgb);
    return select(1.055 * pow(clamped, vec3<f32>(1.0 / 2.4)) - 0.055, clamped * 12.92,
                  clamped <= vec3<f32>(0.0031308));
}

fn linear_rgb(rgb: vec3<f32>) -> vec3<f32> {
    let clamped = saturate(rgb);
    return select(pow((clamped + 0.055) / 1.055, vec3<f32>(2.4)), clamped / 12.92,
                  clamped <= vec3<f32>(0.04045));
}

fn crop_uv_bounds() -> vec4<f32> {
    let dims = vec2<f32>(textureDimensions(source, 0));
    let src_aspect = dims.x / max(dims.y, 1.0);
    var span: vec2<f32>;
    if (src_aspect > CROP_ASPECT) {
        span = vec2<f32>(CROP_ASPECT / src_aspect, 1.0);
    } else {
        span = vec2<f32>(1.0, src_aspect / CROP_ASPECT);
    }
    let min_uv = (vec2<f32>(1.0) - span) * 0.5;
    return vec4<f32>(min_uv, span);
}

fn sample_box_linear(pos: vec2<f32>, decode_srgb: bool) -> vec3<f32> {
    let bounds = crop_uv_bounds();
    let min_uv = bounds.xy;
    let span = bounds.zw;
    let cell = span / OUT_SIZE;
    let base_uv = min_uv + (pos - vec2<f32>(0.5)) * cell;
    var sum = vec3<f32>(0.0);
    for (var y: i32 = 0; y < 4; y = y + 1) {
        for (var x: i32 = 0; x < 4; x = x + 1) {
            let offset = (vec2<f32>(f32(x), f32(y)) + vec2<f32>(0.5)) * 0.25;
            let uv = base_uv + offset * cell;
            var rgb = saturate(textureSampleLevel(source, samp, uv, 0.0).rgb);
            if (decode_srgb) {
                rgb = linear_rgb(rgb);
            }
            sum = sum + rgb;
        }
    }
    return sum * (1.0 / 16.0);
}

@fragment
fn downsample_linear(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(srgb_rgb(sample_box_linear(pos.xy, false)), 1.0);
}

@fragment
fn downsample_srgb(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(srgb_rgb(sample_box_linear(pos.xy, true)), 1.0);
}
";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThumbnailSource {
    /// Hardware-decoded linear samples (`Rgba16Float`, `Rgba8UnormSrgb`).
    Linear,
    /// Raw sRGB bytes stored in a UNORM texture (`Rgba8Unorm`).
    Srgb,
}

impl ThumbnailSource {
    fn for_format(format: TextureFormat) -> Option<Self> {
        match format {
            TextureFormat::Rgba16Float | TextureFormat::Rgba8UnormSrgb => Some(Self::Linear),
            TextureFormat::Rgba8Unorm => Some(Self::Srgb),
            _ => None,
        }
    }
}

/// GPU center-crop and 4x4 box-filter downsampler writing `1024x512` sRGB save thumbnails.
struct ThumbnailBlit {
    linear_pipeline: wgpu::RenderPipeline,
    srgb_pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    target: Texture,
    target_view: TextureView,
}

impl ThumbnailBlit {
    fn new(device: &RenderDevice) -> Self {
        let raw = device.wgpu_device();
        let label = Some("paragon save picture downsample");
        let module = raw.create_shader_module(wgpu::ShaderModuleDescriptor {
            label,
            source: wgpu::ShaderSource::Wgsl(THUMBNAIL_BLIT_SHADER.into()),
        });
        let layout = raw.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label,
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = raw.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let make_pipeline = |entry_point: &str| {
            raw.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label,
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: TextureFormat::Rgba8Unorm,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let sampler = raw.create_sampler(&wgpu::SamplerDescriptor {
            label,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let target = device.create_texture(&TextureDescriptor {
            label: Some("paragon save picture sRGB"),
            size: Extent3d {
                width: SAVE_THUMBNAIL_WIDTH,
                height: SAVE_THUMBNAIL_HEIGHT,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target_view = target.create_view(&Default::default());
        Self {
            linear_pipeline: make_pipeline("downsample_linear"),
            srgb_pipeline: make_pipeline("downsample_srgb"),
            layout,
            sampler,
            target,
            target_view,
        }
    }

    fn draw(&self, ctx: &mut RenderContext, source_view: &wgpu::TextureView, mode: ThumbnailSource) {
        let label = Some("paragon save picture downsample");
        let group = ctx
            .render_device()
            .wgpu_device()
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label,
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(source_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
        let pipeline = match mode {
            ThumbnailSource::Linear => &self.linear_pipeline,
            ThumbnailSource::Srgb => &self.srgb_pipeline,
        };
        let mut pass = ctx.command_encoder().begin_render_pass(&wgpu::RenderPassDescriptor {
            label,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// Where a picture's DDS goes.
pub(crate) type Destination = Arc<Mutex<Option<Vec<u8>>>>;

/// Maximum wall-clock time to keep a deferred direct-save slot thumbnail request waiting before dropping it
/// (e.g. headless runs without a 3D renderer).
const MAX_FOLDER_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

/// The picture's frame, shared by the main and the render world.
#[derive(Resource, Clone, Default)]
pub(crate) struct Picture(Arc<Mutex<State>>);

struct State {
    /// Asked for, not yet copied out of a ready frame.
    asked: Vec<Destination>,
    /// Copied into a buffer in the frame being submitted.
    copied: Option<FrameCopy>,
    /// The buffer being mapped for reading.
    mapping: Option<(FrameCopy, Arc<AtomicU8>)>,
    /// Whether the main world's 3D scene is fully loaded, compiled, and visible for capture this frame.
    ready: bool,
    /// Direct save folders awaiting asynchronous `screen.dds` writeback once a ready frame completes.
    pending_folders: Vec<(std::path::PathBuf, Destination, std::time::Instant)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            asked: Vec::new(),
            copied: None,
            mapping: None,
            ready: true,
            pending_folders: Vec::new(),
        }
    }
}

/// The frame copied into a buffer to be read back, and where its DDS goes.
struct FrameCopy {
    buffer: Buffer,
    width: u32,
    height: u32,
    row: u32,
    destinations: Vec<Destination>,
}

impl Picture {
    /// The next ready frame's picture without the interface is put in `destination`.
    pub(crate) fn ask(&self, destination: Destination) {
        self.0.lock().unwrap().asked.push(destination);
    }

    /// Captures the next ready frame and writes `screen.dds` into `folder` once GPU readback completes.
    #[cfg(feature = "remote")]
    pub(crate) fn ask_to_folder(&self, folder: std::path::PathBuf) {
        let destination = Destination::default();
        let mut state = self.0.lock().unwrap();
        state.asked.push(destination.clone());
        state
            .pending_folders
            .push((folder, destination, std::time::Instant::now()));
    }

    /// Whether the 3D scene is currently ready to capture a save screenshot.
    pub(crate) fn is_ready(&self) -> bool {
        self.0.lock().unwrap().ready
    }

    /// Updates whether the 3D scene is ready to capture on the current frame.
    #[cfg(test)]
    pub(crate) fn set_ready(&self, ready: bool) {
        self.0.lock().unwrap().ready = ready;
    }

    /// Whether a requested screenshot is still awaiting capture or GPU readback.
    pub(crate) fn is_pending(&self) -> bool {
        let state = self.0.lock().unwrap();
        !state.asked.is_empty() || state.copied.is_some() || state.mapping.is_some()
    }

    #[cfg(test)]
    pub(crate) fn complete_pending_for_test(&self, dds: Vec<u8>) {
        let asked = std::mem::take(&mut self.0.lock().unwrap().asked);
        for dest in asked {
            *dest.lock().unwrap() = Some(dds.clone());
        }
    }
}

pub(crate) fn register(app: &mut App) {
    let picture = Picture::default();
    app.init_resource::<crate::render::screenshot::FrameCaptureReadiness>()
        .insert_resource(picture.clone())
        .add_systems(
            Last,
            sync_capture_readiness
                .after(crate::render::screenshot::sync_frame_capture_readiness)
                .in_set(crate::frame::LastPhase::Screenshot),
        );
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render.insert_resource(picture).add_systems(
            Core3d,
            capture
                .after(Core3dSystems::PostProcess)
                .after(bevy::ui_render::ui_pass)
                .before(crate::ui::gui::frame::interface_over_frame),
        );
        render.add_systems(bevy::render::Render, read_back.in_set(RenderSystems::Cleanup));
    }
}

/// Propagates the shared [`FrameCaptureReadiness`] gate to `Picture` for `RenderApp` extraction
/// and flushes any completed direct-save folder thumbnails to disk.
fn sync_capture_readiness(picture: Res<Picture>, readiness: Res<crate::render::screenshot::FrameCaptureReadiness>) {
    let ready = readiness.world_settled;
    let completed = {
        let mut state = picture.0.lock().unwrap();
        state.ready = ready;
        let mut done = Vec::new();
        state.pending_folders.retain(|(folder, dest, since)| {
            if let Some(dds) = dest.lock().unwrap().take() {
                done.push((folder.clone(), dds));
                false
            } else {
                since.elapsed() < MAX_FOLDER_WAIT
            }
        });
        done
    };
    for (folder, dds) in completed {
        paragon_data::save::savewrite::write_thumbnail(&folder, &dds);
    }
}

/// The game view's frame as it is before the movies are laid over it, center-cropped and
/// box-filtered into a `1024x512` sRGB readback buffer once the scene is loaded and ready.
fn capture(
    view: ViewQuery<&ViewTarget, With<crate::render::frame::GameFrameEffects>>,
    picture: Res<Picture>,
    mut ctx: RenderContext,
    mut blit: Local<Option<ThumbnailBlit>>,
) {
    let mut state = picture.0.lock().unwrap();
    if !state.ready || state.copied.is_some() || state.asked.is_empty() {
        return;
    }
    let target = view.into_inner();
    let Some(mode) = ThumbnailSource::for_format(target.main_texture().format()) else {
        return;
    };
    let destinations = std::mem::take(&mut state.asked);
    state.copied = Some(copy_frame(
        &mut ctx,
        &mut blit,
        target.main_texture_view(),
        mode,
        destinations,
    ));
}

fn copy_frame(
    ctx: &mut RenderContext,
    blit: &mut Option<ThumbnailBlit>,
    frame_view: &TextureView,
    mode: ThumbnailSource,
    destinations: Vec<Destination>,
) -> FrameCopy {
    let blit = blit.get_or_insert_with(|| ThumbnailBlit::new(ctx.render_device()));
    blit.draw(ctx, frame_view, mode);
    let size = Extent3d {
        width: SAVE_THUMBNAIL_WIDTH,
        height: SAVE_THUMBNAIL_HEIGHT,
        depth_or_array_layers: 1,
    };
    let row = RenderDevice::align_copy_bytes_per_row(size.width as usize * PIXEL_BYTES) as u32;
    let buffer = ctx.render_device().create_buffer(&BufferDescriptor {
        label: Some("paragon save picture"),
        size: u64::from(row) * u64::from(size.height),
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    ctx.command_encoder().copy_texture_to_buffer(
        blit.target.as_image_copy(),
        TexelCopyBufferInfo {
            buffer: &buffer,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        },
        size,
    );
    FrameCopy {
        buffer,
        width: size.width,
        height: size.height,
        row,
        destinations,
    }
}

/// After the frame is submitted: the copy's buffer asked to map, and read once it has (Bevy polls the device each
/// frame).
fn read_back(picture: Res<Picture>) {
    let mut state = picture.0.lock().unwrap();
    if let Some(copy) = state.copied.take() {
        let ready = Arc::new(AtomicU8::new(MAP_PENDING));
        let flag = ready.clone();
        copy.buffer.slice(..).map_async(MapMode::Read, move |result| {
            flag.store(if result.is_ok() { MAP_OK } else { MAP_ERR }, Ordering::Release);
        });
        state.mapping = Some((copy, ready));
        return;
    }
    let status = state
        .mapping
        .as_ref()
        .map_or(MAP_PENDING, |(_, ready)| ready.load(Ordering::Acquire));
    if status == MAP_ERR {
        state.mapping = None;
        return;
    }
    if status == MAP_OK {
        let Some((copy, _)) = state.mapping.take() else { return };
        let dds = {
            let Ok(mapped) = copy.buffer.slice(..).get_mapped_range() else {
                return;
            };
            crate::ui::saves::dds_from_rgba_rows(copy.width, copy.height, copy.row as usize, &mapped)
        };
        copy.buffer.unmap();
        for destination in copy.destinations {
            *destination.lock().unwrap() = dds.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::gui::frame::tests::{submit, test_device, texture};
    use bevy::ecs::system::RunSystemOnce;

    fn run_capture(device: &RenderDevice, queue: &wgpu::Queue, frame: &wgpu::Texture) -> Vec<u8> {
        let format = frame.format();
        let picture = Picture::default();
        let destination = Destination::default();
        let captured = picture.clone();
        let output = destination.clone();
        let view = TextureView::from(frame.create_view(&Default::default()));
        let mut schedule = Schedule::default();
        schedule.add_systems(move |mut ctx: RenderContext| {
            captured.0.lock().unwrap().copied = Some(copy_frame(
                &mut ctx,
                &mut None,
                &view,
                ThumbnailSource::for_format(format).unwrap(),
                vec![output.clone()],
            ));
        });
        let mut world = submit(device, queue, schedule);
        world.insert_resource(picture);
        world.run_system_once(read_back).unwrap();
        device.wgpu_device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
        world.run_system_once(read_back).unwrap();
        destination.lock().unwrap().take().unwrap()
    }

    #[test]
    fn captures_matching_dds_colors_from_hdr_and_srgb_frames() {
        let Some((device, queue)) = test_device() else { return };
        let srgb = [137, 188, 255, 64];
        // Linear half floats (0.25, 0.5, 1.0, 0.25), representing the already tonemapped frame.
        let hdr = [0x3400u16, 0x3800, 0x3c00, 0x3400].map(u16::to_le_bytes);
        for (format, pixels) in [
            (TextureFormat::Rgba16Float, hdr.as_flattened()),
            (TextureFormat::Rgba8Unorm, srgb.as_slice()),
            (TextureFormat::Rgba8UnormSrgb, srgb.as_slice()),
        ] {
            let frame = texture(&device, format, 1);
            queue.write_texture(
                frame.as_image_copy(),
                pixels,
                wgpu::TexelCopyBufferLayout::default(),
                frame.size(),
            );
            let dds = run_capture(&device, &queue, &frame);
            assert_eq!(&dds[..4], b"DDS ");
            assert_eq!(
                u32::from_le_bytes(dds[12..16].try_into().unwrap()),
                SAVE_THUMBNAIL_HEIGHT
            );
            assert_eq!(
                u32::from_le_bytes(dds[16..20].try_into().unwrap()),
                SAVE_THUMBNAIL_WIDTH
            );
            assert_eq!(
                dds.len(),
                128 + (SAVE_THUMBNAIL_WIDTH * SAVE_THUMBNAIL_HEIGHT * 4) as usize
            );
            assert_eq!(&dds[128..132], &[255, 188, 137, 255], "{format:?}");
        }
    }

    #[test]
    fn crops_to_vanilla_aspect_and_box_filters_downscale() {
        let Some((device, queue)) = test_device() else { return };
        // Ultrawide 4096x1024 (aspect 4.0 > 436/256): vanilla crops horizontally to the centered 1744px strip
        // and downscales 1024 rows to 512 (exact 2:1 vertical downscale). Paint the outer margins pure red and
        // the cropped center with alternating 1px black/white rows so nearest-neighbor would alias to 0 while
        // linear box filtering averages every output row to 0.5 linear (~188 sRGB).
        let (src_w, src_h) = (4096u32, 1024u32);
        let frame = device.wgpu_device().create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: Extent3d {
                width: src_w,
                height: src_h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8UnormSrgb,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let crop_half = (src_h as f32 * (436.0 / 256.0) * 0.5) as u32; // 872px half-width around x = 2048
        let left = src_w / 2 - crop_half;
        let right = src_w / 2 + crop_half;
        let mut pixels = vec![0u8; (src_w * src_h * 4) as usize];
        for y in 0..src_h {
            let row_color = if y % 2 == 0 {
                [0, 0, 0, 255]
            } else {
                [255, 255, 255, 255]
            };
            for x in 0..src_w {
                let o = ((y * src_w + x) * 4) as usize;
                let color = if x + 2 < left || x >= right + 2 {
                    [255, 0, 0, 255]
                } else {
                    row_color
                };
                pixels[o..o + 4].copy_from_slice(&color);
            }
        }
        queue.write_texture(
            frame.as_image_copy(),
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(src_w * 4),
                rows_per_image: Some(src_h),
            },
            frame.size(),
        );

        let dds = run_capture(&device, &queue, &frame);
        let row = SAVE_THUMBNAIL_WIDTH as usize * 4;
        // Center pixel: exact 50% linear average of 0.0 and 1.0 -> sRGB 188 (not aliased 0 or 255).
        let mid = 128 + (SAVE_THUMBNAIL_HEIGHT as usize / 2) * row + (SAVE_THUMBNAIL_WIDTH as usize / 2) * 4;
        let mid_bgra = &dds[mid..mid + 4];
        assert!(
            (184..=192).contains(&mid_bgra[0]) && mid_bgra[0] == mid_bgra[1] && mid_bgra[1] == mid_bgra[2],
            "expected filtered mid-gray (~188) at center, got BGRA {mid_bgra:?}"
        );
        // Far-left and far-right thumbnail pixels (inside the 436:256 crop) must exclude the red outer margins.
        for x in [2usize, SAVE_THUMBNAIL_WIDTH as usize - 3] {
            let off = 128 + (SAVE_THUMBNAIL_HEIGHT as usize / 2) * row + x * 4;
            let px = &dds[off..off + 4];
            assert_eq!(px[0], px[2], "red outer margin leaked into thumbnail x={x}: {px:?}");
        }
    }

    #[test]
    fn readiness_gates_capture_until_load_screen_and_swap_clear() {
        let mut world = World::new();
        world.init_resource::<crate::render::screenshot::FrameCaptureReadiness>();
        world.init_resource::<Picture>();
        world.init_resource::<crate::ui::loadscreen::LoadScreen>();
        world.init_resource::<crate::ui::loadscreen::Compiling>();
        world.init_resource::<crate::world::transition::WorldSwappedThisFrame>();
        let sync = |world: &mut World| {
            world
                .run_system_once(crate::render::screenshot::sync_frame_capture_readiness)
                .unwrap();
            world.run_system_once(sync_capture_readiness).unwrap();
        };
        // No LevelRoot / Mesh3d yet -> not ready.
        sync(&mut world);
        assert!(!world.resource::<Picture>().is_ready());

        world.spawn(crate::world::level::LevelRoot);
        world.spawn(Mesh3d::default());
        sync(&mut world);
        assert!(world.resource::<Picture>().is_ready());

        // Active load screen before outro blocks capture.
        world.resource_mut::<crate::ui::loadscreen::LoadScreen>().up = true;
        sync(&mut world);
        assert!(!world.resource::<Picture>().is_ready());

        // Once outro completes and load screen drops, capture is ready again.
        world.resource_mut::<crate::ui::loadscreen::LoadScreen>().up = false;
        sync(&mut world);
        assert!(world.resource::<Picture>().is_ready());

        // World swap on this frame blocks capture.
        world
            .resource_mut::<crate::world::transition::WorldSwappedThisFrame>()
            .0 = true;
        sync(&mut world);
        assert!(!world.resource::<Picture>().is_ready());
    }

    #[cfg(feature = "remote")]
    #[test]
    fn direct_save_delivers_the_thumbnail_inside_the_slot() {
        let slot = std::env::temp_dir().join(format!("paragon-picture-{}", std::process::id()));
        std::fs::create_dir(&slot).unwrap();
        let mut world = World::new();
        world.init_resource::<crate::render::screenshot::FrameCaptureReadiness>();
        let picture = Picture::default();
        world.insert_resource(picture.clone());
        picture.ask_to_folder(slot.clone());
        picture.complete_pending_for_test(b"DDS test".to_vec());
        world.run_system_once(sync_capture_readiness).unwrap();
        let bytes = std::fs::read(slot.join("screen.dds"));
        std::fs::remove_dir_all(slot).unwrap();
        assert_eq!(bytes.unwrap(), b"DDS test");
    }

    #[test]
    fn coalesces_multiple_destinations_into_one_capture() {
        let picture = Picture::default();
        let a = Destination::default();
        let b = Destination::default();
        picture.ask(a.clone());
        picture.ask(b.clone());
        assert!(picture.is_pending());
        picture.complete_pending_for_test(b"DDS test".to_vec());
        assert!(!picture.is_pending());
        assert_eq!(a.lock().unwrap().as_deref(), Some(b"DDS test".as_slice()));
        assert_eq!(b.lock().unwrap().as_deref(), Some(b"DDS test".as_slice()));
    }
}
