//! A save's picture: the world without the interface. The engine asks for it as a deferred screenshot with the
//! hide-the-interface flag (`IGraphicsInternal::RequestScreenshot` 0x00527F90, from `GameModeLoading::Worker`
//! 0x006C6520's state 10 at 0x006C6BC0: `SaveLoadProxy::ScreenshotPath` 0x006CB7A0's `screen.dds`), and
//! `IGraphicsInternal::EndFrame` 0x00528BB0 takes it in the GUI pass after the scene and the vignette and before
//! `DisplayMovies` 0x00528640 and `DrawGuiMovies` 0x005287B0, clearing the flag (+0x154) so that the movies are drawn
//! on the frame that follows it. Here the frame the vanilla view has made (frame_space.rs steps 1 to 4, the 8-bit gamma
//! values the game's back buffer holds, before the Gamma ramp, which the game applies in hardware) is copied out ahead
//! of the interface's movies ([`capture`], before `interface_over_frame`), read back once the frame is submitted
//! ([`read_back`]) and made a DDS ([`crate::ui::saves::dds_of`]).

use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::render_resource::{
    Buffer, BufferDescriptor, BufferUsages, Extent3d, MapMode, TexelCopyBufferInfo, TexelCopyBufferLayout,
    TextureFormat,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::view::ViewTarget;
use bevy::render::{RenderApp, RenderSystems};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The bytes of a pixel of the frame: A8R8G8B8, the format of the back buffer `EndFrame` (0x00528BB0) takes the
/// screenshot of.
const PIXEL_BYTES: usize = 4;

/// Where a picture's DDS goes.
pub(crate) type Destination = Arc<Mutex<Option<Vec<u8>>>>;

/// The picture's frame, shared by the main and the render world.
#[derive(Resource, Clone, Default)]
pub(crate) struct Picture(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    /// Asked for, not yet copied out of a frame.
    asked: Option<Destination>,
    /// Copied into a buffer in the frame being submitted.
    copied: Option<FrameCopy>,
    /// The buffer being mapped for reading.
    mapping: Option<(FrameCopy, Arc<AtomicBool>)>,
}

/// The frame copied into a buffer to be read back, and where its DDS goes.
struct FrameCopy {
    buffer: Buffer,
    width: u32,
    height: u32,
    row: u32,
    destination: Destination,
}

impl Picture {
    /// The next frame's picture without the interface is put in `destination`.
    pub(crate) fn ask(&self, destination: Destination) {
        self.0.lock().unwrap().asked = Some(destination);
    }
}

pub struct PicturePlugin;

impl Plugin for PicturePlugin {
    fn build(&self, app: &mut App) {
        let picture = Picture::default();
        app.insert_resource(picture.clone());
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
}

/// The vanilla view's frame as it is before the movies are laid over it, copied into a buffer.
fn capture(
    view: ViewQuery<&ViewTarget, With<crate::render::frame::GameFrameEffects>>,
    picture: Res<Picture>,
    mut ctx: RenderContext,
) {
    let mut state = picture.0.lock().unwrap();
    let Some(destination) = state.asked.take() else { return };
    let frame = view.into_inner().main_texture();
    if frame.format() != TextureFormat::Rgba8Unorm {
        return;
    }
    let (width, height) = (frame.width(), frame.height());
    let row = RenderDevice::align_copy_bytes_per_row(width as usize * PIXEL_BYTES) as u32;
    let buffer = ctx.render_device().create_buffer(&BufferDescriptor {
        label: Some("paragon save picture"),
        size: u64::from(row) * u64::from(height),
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    ctx.command_encoder().copy_texture_to_buffer(
        frame.as_image_copy(),
        TexelCopyBufferInfo {
            buffer: &buffer,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        },
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    state.copied = Some(FrameCopy {
        buffer,
        width,
        height,
        row,
        destination,
    });
}

/// After the frame is submitted: the copy's buffer asked to map, and read once it has (Bevy polls the device each
/// frame).
fn read_back(picture: Res<Picture>) {
    let mut state = picture.0.lock().unwrap();
    if let Some(copy) = state.copied.take() {
        let ready = Arc::new(AtomicBool::new(false));
        let flag = ready.clone();
        copy.buffer.slice(..).map_async(MapMode::Read, move |result| {
            flag.store(result.is_ok(), Ordering::Release);
        });
        state.mapping = Some((copy, ready));
        return;
    }
    if state
        .mapping
        .as_ref()
        .is_some_and(|(_, ready)| ready.load(Ordering::Acquire))
    {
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
            bevy::render::render_resource::TextureDimension::D2,
            bytes,
            TextureFormat::Rgba8UnormSrgb,
            bevy::asset::RenderAssetUsages::default(),
        );
        *copy.destination.lock().unwrap() = crate::ui::saves::dds_of(&image);
    }
}
