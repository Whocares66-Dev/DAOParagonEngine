//! The movies' frames in the render world: Bevy's device shared, each frame copied to its node's image or drawn
//! over the game's frame.

use crate::ui::gui::movies::MovieNode;
use crate::ui::gui::{InterfaceFrame, Shared};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::renderer::{RenderAdapter, RenderContext, RenderDevice, RenderInstance, RenderQueue, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::ViewTarget;
use bevy::window::PrimaryWindow;
use paragon_gui::layers::Layer;
use paragon_gui::player::Device;

/// In the render world: Bevy's GPU handles, once, for the main world's players.
pub(super) fn share_device(
    shared: Res<Shared>,
    device: Option<Res<RenderDevice>>,
    queue: Option<Res<RenderQueue>>,
    adapter: Option<Res<RenderAdapter>>,
    instance: Option<Res<RenderInstance>>,
) {
    let mut slot = shared.0.device.lock().unwrap();
    if slot.is_some() {
        return;
    }
    if let (Some(device), Some(queue), Some(adapter), Some(instance)) = (device, queue, adapter, instance) {
        *slot = Some(Device {
            instance: (**instance).clone(),
            adapter: (**adapter).clone(),
            device: device.wgpu_device().clone(),
            queue: (**queue).clone(),
        });
    }
}

/// In the render world: each movie's frame into the image of its UI node (the formats differ only by sRGB).
pub(super) fn copy_frames(
    shared: Res<Shared>,
    images: Res<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let frames = shared.0.frames.lock().unwrap().clone();
    let mut encoder = None;
    for (source, id) in frames.into_iter().flatten() {
        let Some(target) = images.get(id) else { continue };
        let size = source.size();
        if target.texture.size() != size {
            continue;
        }
        encoder
            .get_or_insert_with(|| device.create_command_encoder(&Default::default()))
            .copy_texture_to_texture(source.as_image_copy(), target.texture.as_image_copy(), size);
    }
    if let Some(encoder) = encoder {
        queue.submit([encoder.finish()]);
    }
}

/// At extraction: the movies' frames recorded this frame, for the render world (layers.rs).
pub(super) fn extract_layers(shared: Res<Shared>) {
    shared.0.layers.extract();
}

/// After the frame is submitted: the movies' frames handed on are done, their staging belts free again.
pub(super) fn finish_layers(shared: Res<Shared>) {
    shared.0.layers.finish_frame();
}

/// Whether the movies are drawn over the game's frame this frame (#179): with the vanilla path's view up, whose frame
/// is the game's 8-bit gamma back buffer (frame_space.rs). Else (no view) each movie is laid over the frame by its
/// node.
pub(super) fn over_frame(
    shared: Res<Shared>,
    views: Query<&Camera, With<crate::render::frame::GameFrameEffects>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    load: Option<ResMut<crate::ui::loadscreen::LoadScreen>>,
    pillarbox: Res<crate::render::pillarbox::Pillarbox>,
    mut frame: ResMut<InterfaceFrame>,
    mut nodes: Query<(&mut ImageNode, &mut Node), With<MovieNode>>,
) {
    let Some(device) = shared.0.device.lock().unwrap().clone() else {
        return;
    };
    let Ok(window) = windows.single() else { return };
    let size = (window.physical_width(), window.physical_height());
    let on = views.iter().any(|camera| camera.is_active);
    let blank = load.as_ref().is_some_and(|l| l.world_hidden());
    if let Some(mut load) = load
        && load.over_frame != on
    {
        load.over_frame = on;
    }
    let (x, view) = pillarbox.interface(size);
    shared.0.layers.set(on, blank, &device.device, view, x);
    if frame.on != on {
        frame.on = on;
        for (mut node, _) in &mut nodes {
            node.color = if on { Color::NONE } else { Color::WHITE };
        }
    }
    // A movie with a picture of its own (not drawn over the frame) lies in the interface's rectangle too.
    let left = Val::Percent(x as f32 / size.0.max(1) as f32 * 100.0);
    let width = Val::Percent(view.0 as f32 / size.0.max(1) as f32 * 100.0);
    for (_, mut node) in &mut nodes {
        if node.left != left || node.width != width {
            node.left = left;
            node.width = width;
        }
    }
}

/// In the vanilla view, after its frame effects and grade: the movies drawn over the frame, in their order, as the
/// engine's GUI pass draws each movie's view into the back buffer (paragon-gui's layers.rs). The frame is copied into
/// the movies' picture (black while a loading screen keeps the world from being drawn), their command buffers follow,
/// and the picture is copied back into the frame, which Bevy's last blit then takes to the window as it is.
pub(crate) fn interface_over_frame(
    view: ViewQuery<&ViewTarget, With<crate::render::frame::GameFrameEffects>>,
    shared: Res<Shared>,
    mut ctx: RenderContext,
) {
    use paragon_gui::player::wgpu;
    let target = view.into_inner();
    let Some(over) = shared.0.layers.take() else { return };
    let frame: &wgpu::Texture = target.main_texture();
    let size = over.picture.size();
    if over.origin + size.width > frame.width()
        || size.height > frame.height()
        || frame.format() != wgpu::TextureFormat::Rgba8Unorm
    {
        return;
    }
    // The kept pictures' command buffers draw into their movies' own textures, nothing of the picture: all go first, so
    // that the blends after them share one encoder (a command buffer costs its finish and its place in the submission).
    let mut over = over;
    for (_, layer) in &mut over.buffers {
        if let Layer::Kept { buffer, .. } = layer
            && let Some(buffer) = buffer.take()
        {
            ctx.add_command_buffer(buffer);
        }
    }
    // The interface's rectangle of the frame: all of it unless pillarboxed (0x005273B0).
    let mut place = frame.as_image_copy();
    place.origin.x = over.origin;
    let encoder = ctx.command_encoder();
    if over.blank {
        let view = over.picture.create_view(&Default::default());
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("paragon interface: black under the loading screen"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
    } else {
        encoder.copy_texture_to_texture(place, over.picture.as_image_copy(), size);
    }
    for (_, layer) in over.buffers {
        match layer {
            Layer::Replay(buffer) => ctx.add_command_buffer(buffer),
            Layer::Kept { picture, .. } => over.blend.lay(ctx.command_encoder(), &over.picture, &picture),
        }
    }
    let encoder = ctx.command_encoder();
    encoder.copy_texture_to_texture(over.picture.as_image_copy(), place, size);
}
