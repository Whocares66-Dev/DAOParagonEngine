//! A save's picture: the world without the interface. The engine asks for it as a deferred screenshot with the
//! hide-the-interface flag (`IGraphicsInternal::RequestScreenshot` 0x00527F90, from `GameModeLoading::Worker`
//! 0x006C6520's state 10 at 0x006C6BC0: `SaveLoadProxy::ScreenshotPath` 0x006CB7A0's `screen.dds`), and
//! `IGraphicsInternal::EndFrame` 0x00528BB0 takes it in the GUI pass after the scene and the vignette and before
//! `DisplayMovies` 0x00528640 and `DrawGuiMovies` 0x005287B0, clearing the flag (+0x154) so that the movies are drawn
//! on the frame that follows it. Here the frame is captured before the interface's movies and the display gamma ramp.
//! HDR frames are already tonemapped at that point. Both paths are read back as sRGB bytes and made into a DDS
//! ([`crate::ui::saves::dds_of`]).

use crate::ui::gui::frame::{FrameEncoding, SrgbBlit};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::render_resource::{
    Buffer, BufferDescriptor, BufferUsages, Extent3d, MapMode, TexelCopyBufferInfo, TexelCopyBufferLayout, Texture,
    TextureDescriptor, TextureDimension, TextureFormat, TextureUsages, TextureView,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::view::ViewTarget;
use bevy::render::{RenderApp, RenderSystems};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

/// The bytes per pixel of the RGBA8 readback, in either render path.
const PIXEL_BYTES: usize = 4;

const MAP_PENDING: u8 = 0;
const MAP_OK: u8 = 1;
const MAP_ERR: u8 = 2;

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

/// The game view's frame as it is before the movies are laid over it, copied into a buffer once
/// the scene is loaded and ready.
fn capture(
    view: ViewQuery<&ViewTarget, With<crate::render::frame::GameFrameEffects>>,
    picture: Res<Picture>,
    mut ctx: RenderContext,
    mut encode: Local<Option<SrgbBlit>>,
) {
    let mut state = picture.0.lock().unwrap();
    if !state.ready || state.copied.is_some() || state.asked.is_empty() {
        return;
    }
    let target = view.into_inner();
    let frame = target.main_texture();
    let Some(encoding) = FrameEncoding::for_format(frame.format()) else {
        return;
    };
    let destinations = std::mem::take(&mut state.asked);
    state.copied = Some(copy_frame(
        &mut ctx,
        &mut encode,
        frame,
        target.main_texture_view(),
        encoding,
        destinations,
    ));
}

fn copy_frame(
    ctx: &mut RenderContext,
    encode: &mut Option<SrgbBlit>,
    frame: &Texture,
    frame_view: &TextureView,
    encoding: FrameEncoding,
    destinations: Vec<Destination>,
) -> FrameCopy {
    let size = frame.size();
    let srgb = match encoding {
        FrameEncoding::SrgbBytes => None,
        FrameEncoding::LinearHdr => {
            let texture = ctx.render_device().create_texture(&TextureDescriptor {
                label: Some("paragon save picture sRGB"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let texture_view = texture.create_view(&Default::default());
            encode
                .get_or_insert_with(|| SrgbBlit::encode(ctx.render_device()))
                .draw(ctx, frame_view, &texture_view, 0, size);
            Some(texture)
        }
    };
    let source = srgb.as_ref().unwrap_or(frame);
    let row = RenderDevice::align_copy_bytes_per_row(size.width as usize * PIXEL_BYTES) as u32;
    let buffer = ctx.render_device().create_buffer(&BufferDescriptor {
        label: Some("paragon save picture"),
        size: u64::from(row) * u64::from(size.height),
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    ctx.command_encoder().copy_texture_to_buffer(
        source.as_image_copy(),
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
        let bytes = {
            let Ok(mapped) = copy.buffer.slice(..).get_mapped_range() else {
                return;
            };
            let mut rgba = Vec::with_capacity(copy.width as usize * copy.height as usize * PIXEL_BYTES);
            for y in 0..copy.height as usize {
                let from = y * copy.row as usize;
                rgba.extend_from_slice(&mapped[from..from + copy.width as usize * PIXEL_BYTES]);
            }
            rgba
        };
        copy.buffer.unmap();
        let image = Image::new(
            Extent3d {
                width: copy.width,
                height: copy.height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            bytes,
            TextureFormat::Rgba8UnormSrgb,
            bevy::asset::RenderAssetUsages::default(),
        );
        let dds = crate::ui::saves::dds_of(&image);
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
    use paragon_gui::player::wgpu;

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
            let picture = Picture::default();
            let destination = Destination::default();
            let captured = picture.clone();
            let output = destination.clone();
            let mut schedule = Schedule::default();
            schedule.add_systems(move |mut ctx: RenderContext| {
                captured.0.lock().unwrap().copied = Some(copy_frame(
                    &mut ctx,
                    &mut None,
                    &Texture::from(frame.clone()),
                    &TextureView::from(frame.create_view(&Default::default())),
                    FrameEncoding::for_format(format).unwrap(),
                    vec![output.clone()],
                ));
            });
            let mut world = submit(&device, &queue, schedule);
            world.insert_resource(picture);
            world.run_system_once(read_back).unwrap();
            device.wgpu_device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
            world.run_system_once(read_back).unwrap();
            let dds = destination.lock().unwrap().take().unwrap();
            assert_eq!(&dds[..4], b"DDS ");
            assert_eq!(&dds[128..132], &[255, 188, 137, 255], "{format:?}");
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
