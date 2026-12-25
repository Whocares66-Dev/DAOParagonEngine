//! The movies' frames in the render world: Bevy's device shared, each frame copied to its node's image or drawn
//! over the game's frame.

use crate::render::pre_render::PreRenderEncoder;
use crate::ui::gui::movies::MovieNode;
use crate::ui::gui::{InterfaceFrame, Shared};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::renderer::{RenderAdapter, RenderContext, RenderDevice, RenderInstance, RenderQueue, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::ViewTarget;
use bevy::window::PrimaryWindow;
use paragon_gui::layers::Layer;
use paragon_gui::player::{Device, wgpu};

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
    mut pre_render: Option<ResMut<PreRenderEncoder>>,
) {
    let frames = shared.0.frames.lock().unwrap().clone();
    let mut fallback_encoder = None;
    for (source, id) in frames.into_iter().flatten() {
        let Some(target) = images.get(id) else { continue };
        let size = source.size();
        if target.texture.size() != size {
            continue;
        }
        let encoder = match pre_render.as_deref_mut() {
            Some(shared) => shared.encoder(&device),
            None => fallback_encoder.get_or_insert_with(|| device.create_command_encoder(&Default::default())),
        };
        encoder.copy_texture_to_texture(source.as_image_copy(), target.texture.as_image_copy(), size);
    }
    if let Some(encoder) = fallback_encoder {
        queue.submit([encoder.finish()]);
    }
}

/// At extraction: the movies' frames recorded this frame, for the render world (layers.rs).
pub(super) fn extract_layers(shared: Res<Shared>) {
    shared.0.layers.extract();
}

/// After the frame is submitted: submit any leftover `Layer::Kept` off-screen texture updates if
/// `interface_over_frame` did not run this frame (e.g. minimized window or inactive 3D camera), then
/// recall staging belts so Ruffle's `needs_render()` state can never desync from a movie's kept texture.
pub(super) fn finish_layers(shared: Res<Shared>, queue: Res<bevy::render::renderer::RenderQueue>) {
    let leftover = shared.0.layers.take_unsubmitted_kept_buffers();
    if !leftover.is_empty() {
        queue.submit(leftover);
    }
    shared.0.layers.finish_frame();
}

/// Whether the 3D scene behind the interface should be blanked to black for `front_end`:
/// `0` (`START_MENU`, where `char_stage` sits unloaded in the background behind `startmenu2`) and
/// `3` (pre-chargen intro/module start). Character creation (`1`) and gameplay (`2`) show the 3D scene.
fn front_end_world_hidden(front_end: u8) -> bool {
    matches!(front_end, 0 | 3)
}

/// Pure inputs to the centralized world-blanking presentation gate ([`decide_blank`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct BlankInputs {
    /// Whether any loading screen (`load_town`, `load_light`, or `worldmap`) is currently up.
    pub(super) load_up: bool,
    /// `LoadScreen::world_hidden()`: a world-off loading cover is active and not yet playing its Outro.
    pub(super) load_world_hidden: bool,
    /// `GUIBookback.ShowBlack`: set by `GameModeLoading::UseWorldMapAsScreen` (0x006C60D5) while the world map is
    /// serving as the loading screen and kept until `GUIWorldMap::Close` (0x0072EF61) so the newly loaded destination
    /// area stays hidden behind black while the travel animation finishes.
    pub(super) bookback_show_black: bool,
    /// `Tree::front_end`: `0` = Start Menu, `1` = Character Creation, `2` = In-Game, `3` = Pre-CharGen intro.
    pub(super) front_end: u8,
    /// Whether `ui::stage::Stage` has finished opening (`open_creation` ran) when `front_end == 1`.
    pub(super) chargen_stage_ready: bool,
    /// Whether `Tree::picker` is open.
    pub(super) picker_open: bool,
    /// Whether `PickerStage` has spawned/drawn its clones, activated `StageSet`, and placed its camera.
    pub(super) picker_stage_ready: bool,
    /// Whether `despawn_level` tore down and rebuilt the level during `Last` after `PostUpdate` already ran.
    pub(super) world_swapped_in_last: bool,
}

/// Presentation-gate decision for the 3D backdrop and recorded GUI layers this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BlankAction {
    /// Composite the GUI layers over the live 3D scene.
    ShowWorld,
    /// Clear the 3D backdrop to black while keeping this frame's recorded GUI layers (e.g. `load_town`, `startmenu2`,
    /// `worldmap`, or `partypicker` while its 3D stage settles).
    BlankWorldKeepMovies,
    /// Clear the 3D backdrop to black AND drop stale pre-swap GUI layers recorded earlier in `Update` (used when a
    /// `Last`-schedule transition such as Exit to Main Menu swaps the level without a loading screen up).
    BlankWorldDropMovies,
}

/// Single authoritative rule deciding whether the 3D scene must be hidden this frame.
pub(super) fn decide_blank(inputs: BlankInputs) -> BlankAction {
    if inputs.world_swapped_in_last {
        return if inputs.load_up {
            BlankAction::BlankWorldKeepMovies
        } else {
            BlankAction::BlankWorldDropMovies
        };
    }
    let hide_world = inputs.load_world_hidden
        || inputs.bookback_show_black
        || front_end_world_hidden(inputs.front_end)
        || (inputs.front_end == 1 && !inputs.chargen_stage_ready)
        || (inputs.picker_open && !inputs.picker_stage_ready);
    if hide_world {
        BlankAction::BlankWorldKeepMovies
    } else {
        BlankAction::ShowWorld
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct BlankQuery<'w, 's> {
    tree: Option<Res<'w, crate::ui::gui::SharedTree>>,
    stage: Option<Res<'w, crate::ui::stage::Stage>>,
    picker_stage: Option<Res<'w, crate::ui::picker_stage::PickerStage>>,
    picker_sitters:
        Query<'w, 's, &'static crate::world::level::figures::Sitter, With<crate::ui::picker_stage::PickerClone>>,
}

impl BlankQuery<'_, '_> {
    fn inputs(&self, load: Option<&crate::ui::loadscreen::LoadScreen>, world_swapped_in_last: bool) -> BlankInputs {
        let (front_end, picker_open, bookback_show_black) = self.tree.as_deref().map_or((2, false, false), |tree| {
            let t = tree.lock();
            let world_map_loading = t.up(paragon_core::gui::full_screen::Screen::WorldMap)
                && load.is_some_and(|l| l.up && l.kind == crate::ui::loadscreen::Kind::WorldMap);
            (
                t.front_end,
                t.picker.is_some(),
                t.bookback.show_black || world_map_loading,
            )
        });
        let chargen_stage_ready = self.stage.as_deref().is_none_or(crate::ui::stage::Stage::is_open);
        let picker_stage_ready = self
            .picker_stage
            .as_deref()
            .is_none_or(|stage| stage.is_ready() && self.picker_sitters.iter().all(|sitter| sitter.drawn));
        BlankInputs {
            load_up: load.is_some_and(|l| l.up),
            load_world_hidden: load.is_some_and(crate::ui::loadscreen::LoadScreen::world_hidden),
            bookback_show_black,
            front_end,
            chargen_stage_ready,
            picker_open,
            picker_stage_ready,
            world_swapped_in_last,
        }
    }
}

/// Whether the movies are drawn over the game's frame this frame (#179). With no active game view, each movie is
/// laid over the frame by its node.
#[expect(clippy::too_many_arguments, reason = "Bevy system parameters")]
pub(super) fn over_frame(
    shared: Res<Shared>,
    blank_query: BlankQuery,
    views: Query<&Camera, With<crate::render::frame::GameFrameEffects>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    render_resolution: Option<Res<crate::render::render_scale::RenderResolution>>,
    load: Option<ResMut<crate::ui::loadscreen::LoadScreen>>,
    pillarbox: Res<crate::render::pillarbox::Pillarbox>,
    mut frame: ResMut<InterfaceFrame>,
    mut images: ResMut<Assets<Image>>,
    mut movies: NonSendMut<crate::ui::gui::movies::Movies>,
    mut nodes: Query<(&mut ImageNode, &mut Node), With<MovieNode>>,
) {
    let Some(device) = shared.0.device.lock().unwrap().clone() else {
        return;
    };
    let Ok(window) = windows.single() else { return };
    let size = render_resolution.as_deref().map_or_else(
        || (window.physical_width(), window.physical_height()),
        |res| res.effective_size(window),
    );
    let on = views.iter().any(|camera| camera.is_active);
    let blank = decide_blank(blank_query.inputs(load.as_deref(), false)) != BlankAction::ShowWorld;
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
        if on {
            movies.release_all_images(&mut images, &mut nodes, &shared);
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

/// Authoritative end-of-frame presentation gate in `Last` (ordered after `run_jobs` and `WorldLoadSet`, immediately
/// before `ExtractSchedule`). Monotonically tightens blanking whenever a post-`over_frame` state transition or
/// `Last`-schedule level swap (`WorldSwappedThisFrame`) invalidated the 3D scene for this frame.
pub(super) fn sync_blank_frame(
    shared: Res<Shared>,
    blank_query: BlankQuery,
    load: Option<Res<crate::ui::loadscreen::LoadScreen>>,
    swapped: Option<Res<crate::world::transition::WorldSwappedThisFrame>>,
) {
    let world_swapped = swapped.is_some_and(|flag| flag.0);
    match decide_blank(blank_query.inputs(load.as_deref(), world_swapped)) {
        BlankAction::ShowWorld => {}
        BlankAction::BlankWorldKeepMovies => shared.0.layers.set_blank(true),
        BlankAction::BlankWorldDropMovies => shared.0.layers.blank_frame(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FrameEncoding {
    SrgbBytes,
    LinearHdr,
}

impl FrameEncoding {
    fn for_format(format: wgpu::TextureFormat) -> Option<Self> {
        match format {
            wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => Some(Self::SrgbBytes),
            wgpu::TextureFormat::Rgba16Float => Some(Self::LinearHdr),
            _ => None,
        }
    }
}

/// Whether the linear-float movie pass can keep the 3D scene out of Ruffle's 8-bit target and overlay the
/// premultiplied movie layer onto the float frame in a single pass (for both SDR and HDR `Rgba16Float` targets).
/// Disabled when the backdrop is blanked or whenever an active `Layer::Replay` movie blends against the 3D scene
/// (`BlendMode::Multiply` blood splatters in `notifications.gfx` and `gameover.gfx`), which requires an opaque
/// (`dst.a = 1.0`) encoded scene backdrop.
fn use_hdr_overlay(encoding: FrameEncoding, blank: bool, has_scene_blend: bool) -> bool {
    encoding == FrameEncoding::LinearHdr && !blank && !has_scene_blend
}

/// After tonemapping and Bevy UI, draw the movies in gamma space over the game's frame. Ruffle's replay and kept
/// layers both target the same Rgba8Unorm picture, preserving the game's blends with the scene. Bevy still owns the
/// final blit to the window, and the display gamma pass can still run after the movies.
#[derive(Default)]
pub(crate) struct CachedOverlayComposite {
    picture: Option<wgpu::Texture>,
    kept_generation: u64,
    layers: Vec<wgpu::Texture>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn interface_over_frame(
    view: ViewQuery<&ViewTarget, With<crate::render::frame::GameFrameEffects>>,
    shared: Res<Shared>,
    mut ctx: RenderContext,
    mut encode: Local<Option<SrgbBlit>>,
    mut copy_opaque: Local<Option<SrgbBlit>>,
    mut decode: Local<Option<SrgbBlit>>,
    mut overlay: Local<Option<SrgbBlit>>,
    mut picture_view: Local<Option<(wgpu::Texture, wgpu::TextureView)>>,
    mut cached_overlay: Local<CachedOverlayComposite>,
) {
    let target = view.into_inner();
    let Some(mut over) = shared.0.layers.take() else { return };
    // The kept pictures' command buffers draw into their movies' own off-screen textures, nothing of the
    // frame: submit ALL of them unconditionally BEFORE any early return so a resize/format mismatch can
    // never leave a kept texture stale while Ruffle's `needs_render()` is false.
    for (_, layer) in &mut over.buffers {
        if let Layer::Kept { buffer, .. } = layer
            && let Some(buffer) = buffer.take()
        {
            ctx.add_command_buffer(buffer);
        }
    }
    let frame: &wgpu::Texture = target.main_texture();
    let Some(encoding) = FrameEncoding::for_format(frame.format()) else {
        return;
    };
    // A pillarboxed conversation keeps its original layout through a resize. Clip the transfers
    // to the visible part of the movie, as ScaleformRenderer::BeginDisplay (0x00A20F10) does.
    let picture_size = over.picture.size();
    let size = wgpu::Extent3d {
        width: picture_size.width.min(frame.width().saturating_sub(over.origin)),
        height: picture_size.height.min(frame.height()),
        ..picture_size
    };
    if size.width == 0 || size.height == 0 {
        return;
    }
    let cached_picture_view = match &mut *picture_view {
        Some((tex, view)) if *tex == over.picture => view,
        slot => {
            let view = over.picture.create_view(&Default::default());
            &slot.insert((over.picture.clone(), view)).1
        }
    };
    // The interface's rectangle of the frame: all of it unless pillarboxed (0x005273B0).
    let mut place = frame.as_image_copy();
    place.origin.x = over.origin;
    // Keep the scene out of Ruffle's 8-bit target on linear-float frames (both SDR and HDR) unless the
    // backdrop is blanked or a replayed movie blends against the scene (`BlendMode::Multiply` blood splatters
    // in `notifications.gfx` / `gameover.gfx`). Only UI pixels go through sRGB blending, eliminating the
    // full-screen scene encode pass while preserving SDR translucent blending and HDR highlights above 1.0.
    // DisplayGamma applies the output reference white once, after this blend.
    let has_scene_blend = !over.hide_movies && over.buffers.iter().any(|(_, layer)| matches!(layer, Layer::Replay(_)));
    let use_overlay = use_hdr_overlay(encoding, over.blank, has_scene_blend);
    if use_overlay {
        if over.hide_movies {
            cached_overlay.picture = None;
            return;
        }
        let kept_run: Vec<_> = over
            .buffers
            .into_iter()
            .filter_map(|(_, layer)| match layer {
                Layer::Kept { picture, .. } => Some(picture),
                Layer::Replay(_) => None,
            })
            .collect();
        if kept_run.is_empty() {
            cached_overlay.picture = None;
            return;
        }
        let can_reuse = cached_overlay.picture.as_ref() == Some(&over.picture)
            && cached_overlay.kept_generation == over.kept_generation
            && cached_overlay.layers.len() == kept_run.len()
            && cached_overlay
                .layers
                .iter()
                .zip(&kept_run)
                .all(|(a, b)| a == b.texture());
        if !can_reuse {
            if let Some(blend) = &over.blend {
                blend.lay_many_cleared(
                    ctx.command_encoder(),
                    picture_size,
                    cached_picture_view,
                    wgpu::Color::TRANSPARENT,
                    &kept_run,
                );
            } else {
                ctx.command_encoder().begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("paragon interface: clear movie backdrop"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: cached_picture_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
            }
            cached_overlay.picture = Some(over.picture.clone());
            cached_overlay.kept_generation = over.kept_generation;
            cached_overlay.layers.clear();
            cached_overlay
                .layers
                .extend(kept_run.iter().map(|layer| layer.texture().clone()));
        }
        let post = target.post_process_write();
        overlay
            .get_or_insert_with(|| SrgbBlit::new(ctx.render_device(), BlitMode::Overlay))
            .draw_overlay(
                &mut ctx,
                cached_picture_view,
                post.source,
                post.destination,
                over.origin,
            );
        return;
    }
    cached_overlay.picture = None;
    if over.blank {
        ctx.command_encoder().begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("paragon interface: clear movie backdrop"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: cached_picture_view,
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
        // Seed the shared Ruffle backdrop with opaque alpha (`1.0`). The 3D scene framebuffer's alpha
        // channel holds per-pass scratch data (bloom/glow masks, cloud blend alpha, vista/static opacity,
        // DoF CoC), never transparency behind the game world. Leaving `dst.a < 1.0` causes Ruffle's
        // Porter-Duff complex blend shaders (`BlendMode::Multiply` on white-backed DXT1 blood splatters
        // in `notifications.gfx` and `gameover.gfx`) to add `src.rgb * (1 - dst.a)` over the sprite's
        // entire bounding rectangle.
        match frame.format() {
            wgpu::TextureFormat::Rgba8Unorm => {
                copy_opaque
                    .get_or_insert_with(|| SrgbBlit::copy_opaque(ctx.render_device()))
                    .draw(
                        &mut ctx,
                        target.main_texture_view(),
                        cached_picture_view,
                        over.origin,
                        size,
                    );
            }
            wgpu::TextureFormat::Rgba8UnormSrgb | wgpu::TextureFormat::Rgba16Float => {
                encode
                    .get_or_insert_with(|| SrgbBlit::encode(ctx.render_device()))
                    .draw(
                        &mut ctx,
                        target.main_texture_view(),
                        cached_picture_view,
                        over.origin,
                        size,
                    );
            }
            _ => {
                ctx.command_encoder()
                    .copy_texture_to_texture(place, over.picture.as_image_copy(), size);
            }
        }
    }
    if !over.hide_movies {
        let mut kept_run = Vec::new();
        for (_, layer) in over.buffers {
            match layer {
                Layer::Replay(buffer) => {
                    if !kept_run.is_empty() {
                        if let Some(blend) = &over.blend {
                            blend.lay_many(ctx.command_encoder(), picture_size, cached_picture_view, &kept_run);
                        }
                        kept_run.clear();
                    }
                    ctx.add_command_buffer(buffer);
                }
                Layer::Kept { picture, .. } => kept_run.push(picture),
            }
        }
        if !kept_run.is_empty()
            && let Some(blend) = &over.blend
        {
            blend.lay_many(ctx.command_encoder(), picture_size, cached_picture_view, &kept_run);
        }
    }
    match encoding {
        FrameEncoding::SrgbBytes => {
            ctx.command_encoder()
                .copy_texture_to_texture(over.picture.as_image_copy(), place, size);
        }
        FrameEncoding::LinearHdr => {
            decode
                .get_or_insert_with(|| SrgbBlit::decode(ctx.render_device()))
                .draw(
                    &mut ctx,
                    cached_picture_view,
                    target.main_texture_view(),
                    over.origin,
                    size,
                );
        }
    }
}

pub(crate) const SRGB_BLIT_SHADER: &str = r"
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var scene: texture_2d<f32>;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) origin_x: i32,
}

@vertex
fn vertex(@builtin(vertex_index) i: u32, @builtin(instance_index) origin_x: u32) -> VertexOutput {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return VertexOutput(vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0), i32(origin_x));
}

fn srgb_rgb(rgb: vec3<f32>) -> vec3<f32> {
    let clamped = saturate(rgb);
    return select(1.055 * pow(clamped, vec3<f32>(1.0 / 2.4)) - 0.055, clamped * 12.92,
                  clamped <= vec3<f32>(0.0031308));
}

@fragment
fn encode(in: VertexOutput) -> @location(0) vec4<f32> {
    let value = textureLoad(source, vec2<i32>(in.position.xy) + vec2<i32>(in.origin_x, 0), 0);
    return vec4<f32>(srgb_rgb(value.rgb), 1.0);
}

@fragment
fn copy_opaque(in: VertexOutput) -> @location(0) vec4<f32> {
    let value = textureLoad(source, vec2<i32>(in.position.xy) + vec2<i32>(in.origin_x, 0), 0);
    return vec4<f32>(value.rgb, 1.0);
}

fn linear_rgb(rgb: vec3<f32>) -> vec3<f32> {
    return select(pow((rgb + 0.055) / 1.055, vec3<f32>(2.4)), rgb / 12.92,
                  rgb <= vec3<f32>(0.04045));
}

@fragment
fn overlay(in: VertexOutput) -> @location(0) vec4<f32> {
    let px = vec2<i32>(in.position.xy);
    let bg = textureLoad(scene, px, 0);
    let ui_dims = vec2<i32>(textureDimensions(source, 0));
    let ui_px = px - vec2<i32>(in.origin_x, 0);
    if (ui_px.x < 0 || ui_px.x >= ui_dims.x || ui_px.y < 0 || ui_px.y >= ui_dims.y) {
        return bg;
    }
    let ui = textureLoad(source, ui_px, 0);
    if (ui.a <= 0.0) {
        return bg;
    }
    // Composite premultiplied sRGB UI in sRGB space against the SDR portion of the scene so
    // translucent panels (Options, HUD, tooltips) match SDR bit-for-bit, while preserving HDR
    // scene highlights above 1.0 attenuated by the equivalent sRGB transmittance.
    let blended_srgb = saturate(ui.rgb + srgb_rgb(bg.rgb) * (1.0 - ui.a));
    let hdr_excess = max(bg.rgb - vec3<f32>(1.0), vec3<f32>(0.0));
    let hdr_transmittance = pow(saturate(1.0 - ui.a), 2.2);
    return vec4<f32>(linear_rgb(blended_srgb) + hdr_excess * hdr_transmittance, 1.0);
}

@fragment
fn decode(in: VertexOutput) -> @location(0) vec4<f32> {
    let value = textureLoad(source, vec2<i32>(in.position.xy) - vec2<i32>(in.origin_x, 0), 0);
    return vec4<f32>(linear_rgb(value.rgb), 1.0);
}
";

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlitMode {
    Encode,
    CopyOpaque,
    Decode,
    Overlay,
}

/// Transfers between the post-tonemap frame and the opaque gamma backdrop used by Ruffle.
pub(crate) struct SrgbBlit {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    mode: BlitMode,
    /// Two-slot cache for Bevy's double-buffered `ViewTarget` textures.
    cached_groups: [Option<(wgpu::TextureView, Option<wgpu::TextureView>, wgpu::BindGroup)>; 2],
    next_slot: usize,
}

impl SrgbBlit {
    fn encode(device: &RenderDevice) -> Self {
        Self::new(device, BlitMode::Encode)
    }

    fn copy_opaque(device: &RenderDevice) -> Self {
        Self::new(device, BlitMode::CopyOpaque)
    }

    fn decode(device: &RenderDevice) -> Self {
        Self::new(device, BlitMode::Decode)
    }

    fn new(device: &RenderDevice, mode: BlitMode) -> Self {
        let device = device.wgpu_device();
        let label = Some("paragon interface sRGB transfer");
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label,
            source: wgpu::ShaderSource::Wgsl(SRGB_BLIT_SHADER.into()),
        });
        let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let mut entries = vec![tex_entry(0)];
        if mode == BlitMode::Overlay {
            entries.push(tex_entry(1));
        }
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label,
            entries: &entries,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let (entry_point, format) = match mode {
            BlitMode::Encode => ("encode", wgpu::TextureFormat::Rgba8Unorm),
            BlitMode::CopyOpaque => ("copy_opaque", wgpu::TextureFormat::Rgba8Unorm),
            BlitMode::Overlay => ("overlay", wgpu::TextureFormat::Rgba16Float),
            BlitMode::Decode => ("decode", wgpu::TextureFormat::Rgba16Float),
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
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
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline,
            layout,
            mode,
            cached_groups: [None, None],
            next_slot: 0,
        }
    }

    fn draw(
        &mut self,
        ctx: &mut RenderContext,
        source: &wgpu::TextureView,
        destination: &wgpu::TextureView,
        origin: u32,
        size: wgpu::Extent3d,
    ) {
        let label = Some("paragon interface sRGB transfer");
        let slot = if let Some(index) = self.cached_groups.iter().position(|entry| {
            entry
                .as_ref()
                .is_some_and(|(view, scene, _)| view == source && scene.is_none())
        }) {
            index
        } else {
            let group = ctx
                .render_device()
                .wgpu_device()
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label,
                    layout: &self.layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(source),
                    }],
                });
            let index = self.next_slot;
            self.cached_groups[index] = Some((source.clone(), None, group));
            self.next_slot = 1 - self.next_slot;
            index
        };
        let group = &self.cached_groups[slot].as_ref().expect("bind group cached").2;
        let is_decode = self.mode == BlitMode::Decode;
        let mut pass = ctx.command_encoder().begin_render_pass(&wgpu::RenderPassDescriptor {
            label,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: destination,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: if is_decode {
                        wgpu::LoadOp::Load
                    } else {
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                    },
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        // Only the scene has the pillarbox offset. The movie starts at (0, 0).
        pass.set_scissor_rect(if is_decode { origin } else { 0 }, 0, size.width, size.height);
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, group, &[]);
        // Pass the pillarbox offset to the shader as the first instance.
        pass.draw(0..3, origin..origin + 1);
    }

    fn draw_overlay(
        &mut self,
        ctx: &mut RenderContext,
        ui_source: &wgpu::TextureView,
        scene_source: &wgpu::TextureView,
        destination: &wgpu::TextureView,
        origin: u32,
    ) {
        let label = Some("paragon interface sRGB overlay");
        let slot = if let Some(index) = self.cached_groups.iter().position(|entry| {
            entry
                .as_ref()
                .is_some_and(|(ui, scene, _)| ui == ui_source && scene.as_ref() == Some(scene_source))
        }) {
            index
        } else {
            let group = ctx
                .render_device()
                .wgpu_device()
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label,
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(ui_source),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(scene_source),
                        },
                    ],
                });
            let index = self.next_slot;
            self.cached_groups[index] = Some((ui_source.clone(), Some(scene_source.clone()), group));
            self.next_slot = 1 - self.next_slot;
            index
        };
        let group = &self.cached_groups[slot].as_ref().expect("bind group cached").2;
        let mut pass = ctx.command_encoder().begin_render_pass(&wgpu::RenderPassDescriptor {
            label,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: destination,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, origin..origin + 1);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use bevy::render::renderer::PendingCommandBuffers;
    use bevy::tasks::{ComputeTaskPool, TaskPool, block_on};

    #[test]
    fn compositor_uses_gamma_bytes_for_rgba8_and_transfers_linear_hdr() {
        use wgpu::TextureFormat::*;
        assert_eq!(FrameEncoding::for_format(Rgba8Unorm), Some(FrameEncoding::SrgbBytes));
        assert_eq!(
            FrameEncoding::for_format(Rgba8UnormSrgb),
            Some(FrameEncoding::SrgbBytes)
        );
        assert_eq!(FrameEncoding::for_format(Rgba16Float), Some(FrameEncoding::LinearHdr));
        assert_eq!(FrameEncoding::for_format(Bgra8UnormSrgb), None);
    }

    pub(crate) fn test_device() -> Option<(RenderDevice, wgpu::Queue)> {
        let device = movie_device()?;
        Some((RenderDevice::new(device.device), device.queue))
    }

    pub(in crate::ui::gui) fn movie_device() -> Option<Device> {
        static DEVICE: std::sync::OnceLock<Option<Device>> = std::sync::OnceLock::new();
        DEVICE
            .get_or_init(|| {
                let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
                let Ok(adapter) = block_on(instance.request_adapter(&Default::default())) else {
                    eprintln!("Skipping GPU assertions because wgpu found no adapter");
                    return None;
                };
                // Ruffle picks its sample count from the adapter's format capabilities. Enable those counts
                // on the test device too, so an adapter advertising 8x MSAA can create the movie pipeline.
                let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                    required_features: adapter.features() & wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES,
                    ..default()
                }))
                .unwrap();
                Some(Device {
                    instance,
                    adapter,
                    device,
                    queue,
                })
            })
            .clone()
    }

    pub(crate) fn submit(device: &RenderDevice, queue: &wgpu::Queue, mut schedule: Schedule) -> World {
        ComputeTaskPool::get_or_init(TaskPool::new);
        let mut world = World::new();
        world.insert_resource(device.clone());
        world.init_resource::<PendingCommandBuffers>();
        schedule.run(&mut world);
        queue.submit(world.resource_mut::<PendingCommandBuffers>().finish());
        world
    }

    pub(crate) fn texture(device: &RenderDevice, format: wgpu::TextureFormat, width: u32) -> wgpu::Texture {
        device.wgpu_device().create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }

    #[test]
    fn hdr_overlay_seeds_opaque_backdrop_when_replayed_movie_blends_with_scene() {
        assert!(use_hdr_overlay(FrameEncoding::LinearHdr, false, false));
        assert!(!use_hdr_overlay(FrameEncoding::LinearHdr, false, true));
        assert!(!use_hdr_overlay(FrameEncoding::LinearHdr, true, false));
        assert!(!use_hdr_overlay(FrameEncoding::LinearHdr, true, true));
        assert!(!use_hdr_overlay(FrameEncoding::SrgbBytes, false, false));
    }

    #[test]
    fn hdr_overlay_preserves_transparent_highlights_and_decodes_reference_white() {
        let Some((device, queue)) = test_device() else { return };
        let frame = texture(&device, wgpu::TextureFormat::Rgba16Float, 4);
        let output = texture(&device, wgpu::TextureFormat::Rgba16Float, 4);
        let movie = texture(&device, wgpu::TextureFormat::Rgba8Unorm, 4);
        // Pixels 0..3: HDR (3.0, 2.0, 1.0); pixel 3 has SDR-range 0.5 in red (`0x3800`) to verify
        // translucent dark panels (like Options UI) match SDR sRGB-space blending exactly.
        let hdr_px = [0x4200u16, 0x4000, 0x3c00, 0x3c00];
        let sdr_px = [0x3800u16, 0x3800, 0x3800, 0x3c00];
        let scene: Vec<_> = [hdr_px, hdr_px, hdr_px, sdr_px]
            .into_iter()
            .flatten()
            .flat_map(u16::to_le_bytes)
            .collect();
        queue.write_texture(frame.as_image_copy(), &scene, default(), frame.size());
        queue.write_texture(
            movie.as_image_copy(),
            &[0, 0, 0, 0, 255, 255, 255, 255, 128, 128, 128, 255, 0, 0, 0, 178],
            default(),
            movie.size(),
        );
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 32,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let buffer = readback.clone();
        let mut schedule = Schedule::default();
        schedule.add_systems(move |mut ctx: RenderContext| {
            let mut overlay = SrgbBlit::new(ctx.render_device(), BlitMode::Overlay);
            overlay.draw_overlay(
                &mut ctx,
                &movie.create_view(&default()),
                &frame.create_view(&default()),
                &output.create_view(&default()),
                0,
            );
            ctx.command_encoder().copy_texture_to_buffer(
                output.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: default(),
                },
                output.size(),
            );
        });
        submit(&device, &queue, schedule);
        let slice = readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |result| result.unwrap());
        device.wgpu_device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let pixels = slice.get_mapped_range().unwrap();
        let red = |i: usize| half::f16::from_le_bytes([pixels[i * 8], pixels[i * 8 + 1]]).to_f32();
        assert_eq!(red(0), 3.0);
        assert_eq!(red(1), 1.0);
        assert!((red(2) - 0.21586).abs() < 0.001);
        // Translucent dark UI (0, 0, 0, 178/255) over linear 0.5 matches sRGB-space blending
        // `linear(srgb(0.5) * (1 - 178/255))` (~0.041) instead of linear blending (0.151).
        let srgb_bg = 1.055 * 0.5_f32.powf(1.0 / 2.4) - 0.055;
        let blended_srgb = srgb_bg * (1.0 - 178.0 / 255.0);
        let expected_sdr_blend = ((blended_srgb + 0.055) / 1.055).powf(2.4);
        assert!(
            (red(3) - expected_sdr_blend).abs() < 0.002,
            "got {}, expected sRGB-blended {expected_sdr_blend}",
            red(3)
        );
    }

    #[test]
    fn hdr_transfer_preserves_the_gamma_pixels_and_pillarbox() {
        let Some((device, queue)) = test_device() else { return };
        let frame = texture(&device, wgpu::TextureFormat::Rgba16Float, 3);
        let composited = texture(&device, wgpu::TextureFormat::Rgba16Float, 3);
        let movie = texture(&device, wgpu::TextureFormat::Rgba8Unorm, 1);
        let output = texture(&device, wgpu::TextureFormat::Rgba8Unorm, 3);
        // A blue pillar on each side of a linear RGBA (0.25, 0.5, 1.0, 0.25) pixel.
        let pillar = [0u16, 0, 0x3c00, 0x3c00];
        let middle = [0x3400u16, 0x3800, 0x3c00, 0x3400];
        let pixels: Vec<_> = [pillar, middle, pillar]
            .into_iter()
            .flatten()
            .flat_map(u16::to_le_bytes)
            .collect();
        queue.write_texture(
            frame.as_image_copy(),
            &pixels,
            wgpu::TexelCopyBufferLayout::default(),
            frame.size(),
        );
        let blue: Vec<_> = pillar.into_iter().flat_map(u16::to_le_bytes).collect();
        queue.write_texture(
            composited.as_image_copy(),
            &blue.repeat(3),
            Default::default(),
            composited.size(),
        );
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 12,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let buffer = readback.clone();
        let mut schedule = Schedule::default();
        schedule.add_systems(move |mut ctx: RenderContext| {
            let frame_view = frame.create_view(&Default::default());
            let composited_view = composited.create_view(&Default::default());
            let movie_view = movie.create_view(&Default::default());
            let output_view = output.create_view(&Default::default());
            let mut encode = SrgbBlit::encode(ctx.render_device());
            let mut decode = SrgbBlit::decode(ctx.render_device());
            encode.draw(&mut ctx, &frame_view, &movie_view, 1, movie.size());
            decode.draw(&mut ctx, &movie_view, &composited_view, 1, movie.size());
            encode.draw(&mut ctx, &composited_view, &output_view, 0, output.size());
            ctx.command_encoder().copy_texture_to_buffer(
                output.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: Default::default(),
                },
                output.size(),
            );
        });
        submit(&device, &queue, schedule);
        let slice = readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |result| result.unwrap());
        device.wgpu_device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
        // Scene alpha (0.25) is normalized to opaque 255 so Ruffle's Multiply/complex blends treat the
        // 3D frame as an opaque backdrop rather than adding `src.rgb * (1 - dst.a)` over sprite bounds.
        assert_eq!(
            &*slice.get_mapped_range().unwrap(),
            &[0, 0, 255, 255, 137, 188, 255, 255, 0, 0, 255, 255]
        );
    }

    #[test]
    fn srgb_bytes_transfer_forces_opaque_backdrop_alpha() {
        let Some((device, queue)) = test_device() else { return };
        for format in [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Rgba8UnormSrgb] {
            let frame = texture(&device, format, 1);
            let backdrop = texture(&device, wgpu::TextureFormat::Rgba8Unorm, 1);
            // Non-opaque 3D scene pixel (alpha = 64) such as glow/cloud/DoF leftover alpha.
            queue.write_texture(
                frame.as_image_copy(),
                &[137u8, 188, 255, 64],
                wgpu::TexelCopyBufferLayout::default(),
                frame.size(),
            );
            let readback = device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: 4,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let buffer = readback.clone();
            let mut schedule = Schedule::default();
            schedule.add_systems(move |mut ctx: RenderContext| {
                let frame_view = frame.create_view(&Default::default());
                let backdrop_view = backdrop.create_view(&Default::default());
                let mut blit = if format == wgpu::TextureFormat::Rgba8Unorm {
                    SrgbBlit::copy_opaque(ctx.render_device())
                } else {
                    SrgbBlit::encode(ctx.render_device())
                };
                blit.draw(&mut ctx, &frame_view, &backdrop_view, 0, backdrop.size());
                ctx.command_encoder().copy_texture_to_buffer(
                    backdrop.as_image_copy(),
                    wgpu::TexelCopyBufferInfo {
                        buffer: &buffer,
                        layout: Default::default(),
                    },
                    backdrop.size(),
                );
            });
            submit(&device, &queue, schedule);
            let slice = readback.slice(..);
            slice.map_async(wgpu::MapMode::Read, |result| result.unwrap());
            device.wgpu_device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
            assert_eq!(&*slice.get_mapped_range().unwrap(), &[137, 188, 255, 255], "{format:?}");
        }
    }

    #[test]
    fn front_end_world_hidden_blanks_start_menu_and_intro_only() {
        assert!(front_end_world_hidden(0), "start menu hides char_stage");
        assert!(!front_end_world_hidden(1), "character creation shows char_stage");
        assert!(!front_end_world_hidden(2), "in-game shows live world");
        assert!(front_end_world_hidden(3), "pre-chargen intro hides char_stage");
    }

    #[test]
    fn decide_blank_covers_front_end_stages_load_and_last_world_swaps() {
        let live_game = BlankInputs {
            front_end: 2,
            chargen_stage_ready: true,
            picker_stage_ready: true,
            ..Default::default()
        };
        assert_eq!(decide_blank(live_game), BlankAction::ShowWorld);

        // Start Menu and Pre-CharGen intro hide char_stage while keeping front-end movies visible.
        assert_eq!(
            decide_blank(BlankInputs {
                front_end: 0,
                ..live_game
            }),
            BlankAction::BlankWorldKeepMovies
        );
        assert_eq!(
            decide_blank(BlankInputs {
                front_end: 3,
                ..live_game
            }),
            BlankAction::BlankWorldKeepMovies
        );

        // CharGen hides the 3D scene until open_creation has initialized the stage, then shows it.
        assert_eq!(
            decide_blank(BlankInputs {
                front_end: 1,
                chargen_stage_ready: false,
                ..live_game
            }),
            BlankAction::BlankWorldKeepMovies
        );
        assert_eq!(
            decide_blank(BlankInputs {
                front_end: 1,
                chargen_stage_ready: true,
                ..live_game
            }),
            BlankAction::ShowWorld
        );

        // Party Picker hides the 3D scene until StageSet, clones, and camera are ready.
        assert_eq!(
            decide_blank(BlankInputs {
                picker_open: true,
                picker_stage_ready: false,
                ..live_game
            }),
            BlankAction::BlankWorldKeepMovies
        );
        assert_eq!(
            decide_blank(BlankInputs {
                picker_open: true,
                picker_stage_ready: true,
                ..live_game
            }),
            BlankAction::ShowWorld
        );

        // World map travel (`GUIBookback.ShowBlack`) keeps the 3D scene blanked to black until the world map closes.
        assert_eq!(
            decide_blank(BlankInputs {
                bookback_show_black: true,
                ..live_game
            }),
            BlankAction::BlankWorldKeepMovies
        );

        // Last-schedule swap with no loading screen (e.g. Exit to Main Menu) blanks AND drops stale pre-swap movies.
        assert_eq!(
            decide_blank(BlankInputs {
                world_swapped_in_last: true,
                load_up: false,
                ..live_game
            }),
            BlankAction::BlankWorldDropMovies
        );

        // Last-schedule swap while a loading screen (load_town / load_light / worldmap) is up keeps the loading movie.
        assert_eq!(
            decide_blank(BlankInputs {
                world_swapped_in_last: true,
                load_up: true,
                load_world_hidden: false,
                ..live_game
            }),
            BlankAction::BlankWorldKeepMovies
        );
    }
}
