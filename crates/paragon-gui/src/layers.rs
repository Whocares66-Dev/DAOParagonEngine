//! The movies drawn in turn over the game's frame (#179), as the game draws them.
//!
//! The engine draws its interface after the scene, straight into the back buffer (DAOElgaraShaders' Graphics.cpp, read
//! in the device's calls: the depth pass, the scene, its effects and the interface all go to the 8-bit back buffer).
//! Its frame (`IGraphicsInternal` slot 23, 0x00528BB0) renders the scenes' views (each with its frame effects) and then
//! the GUI pass (0x00528640), which for each movie of the renderer's map, in layer order (DAOLib dev/GUI.md,
//! "Stacking"), binds that target as render target 0 (0x00455DA0) and calls the view's `Display` (vtable +0x7C). So a
//! movie's blend modes are Scaleform's hardware blends against what is already there: the graded scene and the movies
//! under it. The death screen's blood is placed with multiply and tints the scene red; drawn over nothing it is pale
//! art (#155, #175).
//!
//! Here each movie's player records its frame on the main thread as before, but over a backdrop (the fork's
//! `RenderTarget::backdrop`: the frame starts as the picture's content, not a clear) and into one picture shared by all
//! the movies; the command buffers are not submitted but kept (`submits_later`), taken at extraction, and submitted by
//! the render world after the vanilla view's frame effects and grade, in the movies' order, with the frame copied into
//! the picture first and the picture copied back into the frame after. A movie's staging belt is held until the render
//! world says its frame was submitted.
//!
//! A movie whose frame blends with nothing under it (no blend mode but normal: the fork's
//! `RenderTarget::frame_needs_backdrop`) is not replayed: it is drawn into a texture of its own, over transparent, only
//! when it has changed, and that picture is kept and laid over the picture in its place with the same premultiplied
//! blend the replay's draws give, as Scaleform's surfaces persist. A movie whose blend modes act on the scene (the
//! death screen's blood) is replayed each frame as before. PARAGON_GUI_REPLAY=1 replays them all.

use ruffle_render_wgpu::target::{RenderTarget, RenderTargetFrame};
use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

fn replay_all() -> bool {
    static REPLAY_ALL: OnceLock<bool> = OnceLock::new();
    *REPLAY_ALL.get_or_init(|| std::env::var_os("PARAGON_GUI_REPLAY").is_some())
}

/// What the movies' players and the render world share: whether the movies are drawn over the frame, the picture they
/// are drawn into, and their command buffers on their way to the render world.
#[derive(Clone, Default)]
pub struct Layers(Arc<Mutex<Inner>>);

impl fmt::Debug for Layers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Layers")
    }
}

#[derive(Default)]
struct Inner {
    /// The movies are drawn over the frame this frame (there is a view whose frame is the game's); else each into a
    /// texture of its own, laid over the frame by the engine's interface.
    on: bool,
    /// The frame under the movies is black, not the scene: the engine does not render the world while a loading screen
    /// is up (the scene's flag 1, DAOLib dev/GUI.md), and the back buffer is then its clear (inferred).
    blank: bool,
    /// Suppress compositing recorded movies onto `picture` this frame while still allowing `Layer::Kept` command
    /// buffers to execute into each movie's own off-screen texture so Ruffle's `needs_render()` state stays in sync.
    hide_movies: bool,
    /// The picture the movies are drawn into in turn: Rgba8Unorm, gamma as the vanilla frame is, the interface's size:
    /// the window's, or the pillarbox's.
    picture: Option<wgpu::Texture>,
    /// Where in the frame the picture sits, from the left.
    origin: u32,
    /// This frame's command buffers, by the movie's place in the order (main world), with the player's id.
    recorded: Vec<Option<(u64, Layer)>>,
    /// The last frame's, taken at extraction: the picture, whether it starts black, the buffers in the movies' order
    /// with their places.
    extracted: Option<Extracted>,
    /// The blend that lays a kept picture over the picture.
    blend: Option<Arc<Blend>>,
    /// The players' frames handed on, extracted, not yet submitted or dropped.
    in_flight: Vec<u64>,
    /// By player: frames handed on that have since been submitted or dropped, for its staging belts.
    done: HashMap<u64, usize>,
    /// Monotonic counter bumped whenever any `Layer::Kept` texture is redrawn, so the render world can
    /// reuse a cached composite of `picture` when no kept layer changed (even across dropped frames).
    kept_generation: u64,
}

struct Extracted {
    picture: Option<wgpu::Texture>,
    origin: u32,
    blank: bool,
    hide_movies: bool,
    kept_generation: u64,
    buffers: Vec<(usize, Layer)>,
}

/// A movie's part of the frame: its command buffer to replay over the picture, or its kept picture to lay over it.
pub enum Layer {
    Replay(wgpu::CommandBuffer),
    /// The picture kept (with the command buffer that drew it, when the movie changed this frame).
    Kept {
        buffer: Option<wgpu::CommandBuffer>,
        picture: Kept,
    },
}

/// A movie's kept picture: its texture and the bind group the blend reads it by.
#[derive(Clone, Debug)]
pub struct Kept {
    texture: wgpu::Texture,
    group: wgpu::BindGroup,
}

impl Kept {
    /// The movie's off-screen texture laid over the shared frame picture.
    pub fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }
}

/// What the render world draws after a frame: the picture, whether it starts black (else as the frame), and the movies'
/// command buffers in order, each with its movie's place (for what the engine draws between two movies).
pub struct Over {
    pub picture: wgpu::Texture,
    /// Where in the frame the picture sits, from the left.
    pub origin: u32,
    pub blank: bool,
    pub hide_movies: bool,
    /// Monotonic counter incremented whenever any kept layer's off-screen texture was redrawn.
    pub kept_generation: u64,
    pub buffers: Vec<(usize, Layer)>,
    pub blend: Option<Arc<Blend>>,
}

impl Layers {
    /// The main world's choice for this frame, before the movies draw: over the frame or not, a black frame under them,
    /// and the picture made again when the interface's size has changed; `origin` is where it sits in the frame.
    pub fn set(&self, on: bool, blank: bool, device: &wgpu::Device, size: (u32, u32), origin: u32) {
        let mut inner = self.0.lock().unwrap();
        inner.on = on;
        inner.blank = blank;
        inner.hide_movies = false;
        inner.origin = origin;
        let fits = inner.picture.as_ref().is_some_and(|p| (p.width(), p.height()) == size);
        if on && !fits && size.0 > 0 && size.1 > 0 {
            inner.picture = Some(device.create_texture(&wgpu::TextureDescriptor {
                label: Some("paragon interface over the frame"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            }));
        }
    }

    pub fn is_on(&self) -> bool {
        self.0.lock().unwrap().on
    }

    /// Updates whether the frame under the recorded movies is cleared to black without disturbing
    /// movies already recorded for this frame (used by the end-of-frame transition gate when a
    /// world-hiding state activates after `over_frame` ran).
    pub fn set_blank(&self, blank: bool) {
        self.0.lock().unwrap().blank = blank;
    }

    /// Marks this frame's backdrop black and hides all recorded movies from the presented frame, while
    /// preserving any `Layer::Kept` command buffers that update a movie's own off-screen texture (so
    /// e.g. `popuplayer` closing a dialog on the same frame as Exit to Main Menu still clears its kept
    /// texture instead of leaving the closed dialog frozen forever). Dropped `Layer::Replay` buffers
    /// return their staging-belt completion counts immediately.
    pub fn blank_frame(&self) {
        let mut inner = self.0.lock().unwrap();
        let inner = &mut *inner;
        inner.blank = true;
        inner.hide_movies = true;
        for recorded in &mut inner.recorded {
            let keep_offscreen_update = matches!(recorded, Some((_, Layer::Kept { buffer: Some(_), .. })));
            if keep_offscreen_update {
                continue;
            }
            if let Some((player, layer)) = recorded.take()
                && matches!(layer, Layer::Replay(_))
            {
                *inner.done.entry(player).or_default() += 1;
            }
        }
    }

    /// The blend for the kept pictures, made with the device once.
    fn blend(&self, device: &wgpu::Device) -> Arc<Blend> {
        self.0
            .lock()
            .unwrap()
            .blend
            .get_or_insert_with(|| Arc::new(Blend::new(device)))
            .clone()
    }

    /// The picture a movie of `size` draws over this frame, when the movies are drawn over the frame.
    fn picture_for(&self, size: wgpu::Extent3d) -> Option<wgpu::Texture> {
        let inner = self.0.lock().unwrap();
        inner.picture.clone().filter(|p| inner.on && p.size() == size)
    }

    /// A player's frame, recorded: kept for the render world, in its movie's place. One the render world has not
    /// taken yet is dropped (counted as done).
    fn record(
        &self,
        place: usize,
        player: u64,
        kept: Option<&Kept>,
        buffers: impl IntoIterator<Item = wgpu::CommandBuffer>,
    ) {
        let mut inner = self.0.lock().unwrap();
        if inner.recorded.len() <= place {
            inner.recorded.resize_with(place + 1, || None);
        }
        let mut buffers = buffers.into_iter();
        let Some(buffer) = buffers.next() else {
            *inner.done.entry(player).or_default() += 1;
            return;
        };
        // `submit_for_target` hands one buffer.
        debug_assert!(buffers.next().is_none());
        let layer = match kept {
            Some(picture) => {
                inner.kept_generation = inner.kept_generation.wrapping_add(1);
                Layer::Kept {
                    buffer: Some(buffer),
                    picture: picture.clone(),
                }
            }
            None => Layer::Replay(buffer),
        };
        if let Some((old, old_layer)) = inner.recorded[place].replace((player, layer))
            && !matches!(old_layer, Layer::Kept { buffer: None, .. })
        {
            *inner.done.entry(old).or_default() += 1;
        }
    }

    /// A movie's kept picture is laid over this frame in its place, whether or not it was drawn again (then its
    /// command buffer, recorded just before, goes with it).
    fn show(&self, place: usize, player: u64, kept: &Kept) {
        let mut inner = self.0.lock().unwrap();
        if inner.recorded.len() <= place {
            inner.recorded.resize_with(place + 1, || None);
        }
        if inner.recorded[place].is_none() {
            inner.recorded[place] = Some((
                player,
                Layer::Kept {
                    buffer: None,
                    picture: kept.clone(),
                },
            ));
        }
    }

    /// The player's frames handed on since asked last that have been submitted or dropped.
    fn take_done(&self, player: u64) -> usize {
        self.0.lock().unwrap().done.remove(&player).unwrap_or(0)
    }

    /// At extraction (the main world stopped): this frame's buffers, in the movies' order, for the render world.
    pub fn extract(&self) {
        let mut inner = self.0.lock().unwrap();
        let inner = &mut *inner;
        let mut buffers = Vec::new();
        for (place, recorded) in inner.recorded.iter_mut().enumerate() {
            let Some((player, buffer)) = recorded.take() else {
                continue;
            };
            // A kept picture shown again has no frame handed on: nothing to give back.
            if !matches!(buffer, Layer::Kept { buffer: None, .. }) {
                inner.in_flight.push(player);
            }
            buffers.push((place, buffer));
        }
        let (picture, blank, hide_movies) = (
            inner.picture.clone().filter(|_| inner.on),
            inner.blank && inner.on,
            inner.hide_movies && inner.on,
        );
        let origin = inner.origin;
        let kept_generation = inner.kept_generation;
        inner.extracted = Some(Extracted {
            picture,
            origin,
            blank,
            hide_movies,
            kept_generation,
            buffers,
        });
    }

    /// In the render world, after the frame's effects: what to draw over it, if anything.
    pub fn take(&self) -> Option<Over> {
        let mut inner = self.0.lock().unwrap();
        let Extracted {
            picture,
            origin,
            blank,
            hide_movies,
            kept_generation,
            buffers,
        } = inner.extracted.take()?;
        let picture = picture?;
        let blend = inner.blend.clone();
        if buffers.is_empty() && !blank {
            return None;
        }
        Some(Over {
            picture,
            origin,
            blank,
            hide_movies,
            kept_generation,
            buffers,
            blend,
        })
    }

    /// Drains any `Layer::Kept` off-screen texture update command buffers still sitting in `extracted` when
    /// `interface_over_frame` did not run this frame (e.g. minimized window or inactive 3D camera), so Ruffle's
    /// `needs_render()` state can never desync from a movie's kept texture.
    pub fn take_unsubmitted_kept_buffers(&self) -> Vec<wgpu::CommandBuffer> {
        let mut inner = self.0.lock().unwrap();
        let Some(extracted) = inner.extracted.as_mut() else {
            return Vec::new();
        };
        extracted
            .buffers
            .iter_mut()
            .filter_map(|(_, layer)| match layer {
                Layer::Kept { buffer, .. } => buffer.take(),
                Layer::Replay(_) => None,
            })
            .collect()
    }

    /// In the render world, after the frame is submitted: the frames handed on are done (what was not taken is
    /// dropped), so the players can use their belts again.
    pub fn finish_frame(&self) {
        let mut inner = self.0.lock().unwrap();
        let inner = &mut *inner;
        inner.extracted = None;
        for player in inner.in_flight.drain(..) {
            *inner.done.entry(player).or_default() += 1;
        }
    }
}

/// What lays a kept picture over the movies' picture: a triangle over the whole of it, the kept picture's texel at each
/// pixel (the two are the same size), premultiplied alpha over, as the replayed draws are blended (Ruffle's frame is
/// premultiplied; both are gamma 8-bit, Rgba8Unorm).
#[derive(Debug)]
pub struct Blend {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
}

const BLEND_SHADER: &str = "
@group(0) @binding(0) var kept: texture_2d<f32>;
@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}
@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    return textureLoad(kept, vec2<i32>(at.xy), 0);
}
";

impl Blend {
    fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("paragon interface: kept pictures"),
            source: wgpu::ShaderSource::Wgsl(BLEND_SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("paragon interface: kept picture"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("paragon interface: kept pictures"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let over = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("paragon interface: kept pictures"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState {
                        color: over,
                        alpha: over,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline, layout }
    }

    fn kept(&self, device: &wgpu::Device, texture: &wgpu::Texture) -> Kept {
        let view = texture.create_view(&Default::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("paragon interface: kept picture"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        Kept {
            texture: texture.clone(),
            group,
        }
    }

    /// Lays the kept picture over `picture`.
    pub fn lay(&self, encoder: &mut wgpu::CommandEncoder, picture: &wgpu::Texture, layer: &Kept) {
        if layer.texture.size() != picture.size() {
            return;
        }
        let view = picture.create_view(&Default::default());
        self.lay_many(encoder, picture.size(), &view, std::iter::once(layer));
    }

    /// Lays multiple consecutive kept pictures over `target_view` inside a single `RenderPass`.
    pub fn lay_many<'a>(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        picture_size: wgpu::Extent3d,
        target_view: &wgpu::TextureView,
        layers: impl IntoIterator<Item = &'a Kept>,
    ) {
        self.lay_many_with_load(encoder, picture_size, target_view, wgpu::LoadOp::Load, layers);
    }

    /// Clears `target_view` to `clear` and lays multiple kept pictures over it in a single `RenderPass`.
    pub fn lay_many_cleared<'a>(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        picture_size: wgpu::Extent3d,
        target_view: &wgpu::TextureView,
        clear: wgpu::Color,
        layers: impl IntoIterator<Item = &'a Kept>,
    ) {
        self.lay_many_with_load(encoder, picture_size, target_view, wgpu::LoadOp::Clear(clear), layers);
    }

    fn lay_many_with_load<'a>(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        picture_size: wgpu::Extent3d,
        target_view: &wgpu::TextureView,
        load: wgpu::LoadOp<wgpu::Color>,
        layers: impl IntoIterator<Item = &'a Kept>,
    ) {
        let mut iter = layers
            .into_iter()
            .filter(|layer| layer.texture.size() == picture_size)
            .peekable();
        if iter.peek().is_none() && matches!(load, wgpu::LoadOp::Load) {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("paragon interface: kept pictures"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        for layer in iter {
            pass.set_bind_group(0, &layer.group, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

/// A movie's target: a texture of its own, cleared for each frame and submitted at once; or, while the movies are drawn
/// over the frame, the shared picture, drawn over and kept for the render world.
#[derive(Debug)]
pub struct MovieTarget {
    texture: wgpu::Texture,
    layers: Layers,
    /// The movie's place in the order the movies are drawn.
    place: AtomicUsize,
    /// This player's id, for its frames in flight.
    player: u64,
    /// The picture this frame is drawn over and into, when it is the shared one.
    over: Option<wgpu::Texture>,
    /// This frame blends with what is under it (told before it is drawn).
    needs_backdrop: bool,
    /// When set, the movie's non-normal blend modes act only on its own opaque art (e.g., `minimap`'s `CameraIcon`
    /// `Overlay` inside the opaque minimap disc), so it can keep its own texture instead of replaying over the 3D scene
    /// every frame.
    keep_own_blends: AtomicBool,
    /// The movie's own texture as a kept picture, once one is: this frame is drawn into it, and it is laid over the
    /// picture until the movie is drawn again.
    kept: Option<Kept>,
    /// The last frame was drawn to be kept.
    keeping: bool,
    device: wgpu::Device,
    blend: Arc<Blend>,
}

#[derive(Debug)]
pub struct MovieFrame(wgpu::TextureView);

impl RenderTargetFrame for MovieFrame {
    fn into_view(self) -> wgpu::TextureView {
        self.0
    }

    fn view(&self) -> &wgpu::TextureView {
        &self.0
    }
}

fn own_texture(device: &wgpu::Device, (width, height): (u32, u32)) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("paragon movie"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

impl MovieTarget {
    pub fn new(device: &wgpu::Device, size: (u32, u32), layers: Layers, place: usize) -> Self {
        static PLAYERS: AtomicU64 = AtomicU64::new(0);
        let blend = layers.blend(device);
        Self {
            texture: own_texture(device, size),
            layers,
            place: AtomicUsize::new(place),
            player: PLAYERS.fetch_add(1, Ordering::Relaxed),
            over: None,
            needs_backdrop: true,
            keep_own_blends: AtomicBool::new(false),
            kept: None,
            keeping: false,
            device: device.clone(),
            blend,
        }
    }

    /// Updates this movie's place in the over-the-frame layer order when another movie is inserted ahead of it.
    pub fn set_place(&self, place: usize) {
        self.place.store(place, Ordering::Relaxed);
    }

    /// Returns this movie's current place in the over-the-frame layer order.
    pub fn place(&self) -> usize {
        self.place.load(Ordering::Relaxed)
    }

    /// Keep the movie's own texture even when it uses non-normal blend modes (because those blends only act on the
    /// movie's own opaque art, never on the 3D scene underneath).
    pub fn set_keep_own_blends(&self, keep: bool) {
        self.keep_own_blends.store(keep, Ordering::Relaxed);
    }

    /// Whether the last frame was drawn over the frame to be replayed each frame (its blends act on the scene).
    pub fn replays(&self) -> bool {
        self.over.is_some()
    }

    /// The movie's kept picture is laid over this frame in its place, drawn again or not. False when the last frame was
    /// not drawn to be kept (it was replayed, or drawn into the texture of its own for a node).
    pub fn show_kept(&self) -> bool {
        match &self.kept {
            Some(kept) if self.keeping && self.layers.picture_for(self.texture.size()).is_some() => {
                self.layers.show(self.place.load(Ordering::Relaxed), self.player, kept);
                true
            }
            _ => false,
        }
    }

    /// The texture the movie draws into when it is not drawn over the frame.
    pub fn texture(&self) -> wgpu::Texture {
        self.texture.clone()
    }

    /// The frames handed on that have been submitted since asked last.
    pub fn take_done(&self) -> usize {
        self.layers.take_done(self.player)
    }
}

impl RenderTarget for MovieTarget {
    type Frame = MovieFrame;

    fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        self.texture = own_texture(device, (width, height));
        self.kept = None;
        self.keeping = false;
    }

    fn format(&self) -> wgpu::TextureFormat {
        wgpu::TextureFormat::Rgba8Unorm
    }

    fn width(&self) -> u32 {
        self.texture.width()
    }

    fn height(&self) -> u32 {
        self.texture.height()
    }

    fn get_next_texture(&mut self) -> Option<Self::Frame> {
        // Over the frame: replayed if the frame blends with the scene (or all are replayed), else drawn into the
        // texture of its own to be kept; with the movies not over the frame, into the texture of its own for its node.
        let over = self.layers.picture_for(self.texture.size());
        self.over = None;
        self.keeping = false;
        if over.is_some() {
            let needs_scene = self.needs_backdrop && !self.keep_own_blends.load(Ordering::Relaxed);
            if needs_scene || replay_all() {
                self.over = over;
            } else {
                self.keeping = true;
                if self.kept.is_none() {
                    self.kept = Some(self.blend.kept(&self.device, &self.texture));
                }
            }
        }
        let texture = self.over.as_ref().unwrap_or(&self.texture);
        Some(MovieFrame(texture.create_view(&Default::default())))
    }

    fn frame_needs_backdrop(&mut self, needs: bool) {
        self.needs_backdrop = needs;
    }

    fn keeps_frame(&self) -> bool {
        // The last frame was kept, its texture is intact and the movies are still drawn over the frame.
        self.keeping && self.kept.is_some() && self.layers.picture_for(self.texture.size()).is_some()
    }

    fn submit<I: IntoIterator<Item = wgpu::CommandBuffer>>(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        command_buffers: I,
        _frame: Self::Frame,
    ) -> Option<wgpu::SubmissionIndex> {
        if self.over.is_some() || self.keeping {
            // Nothing is submitted now, so there is no index (an empty submission for one ran the device's maintenance
            // for every movie every frame, #333).
            let kept = self.kept.as_ref().filter(|_| self.keeping);
            self.layers
                .record(self.place.load(Ordering::Relaxed), self.player, kept, command_buffers);
            None
        } else {
            Some(queue.submit(command_buffers))
        }
    }

    fn backdrop(&self) -> Option<wgpu::Texture> {
        self.over.clone()
    }

    fn submits_later(&self) -> bool {
        self.over.is_some() || self.keeping
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The end-of-frame gate in frame.rs can hide the world alone or suppress
    /// movies too. The render world must still submit off-screen texture updates.
    #[test]
    fn blanking_the_world_or_the_whole_frame_preserves_required_buffers() {
        // The GPU tests' one device, under their lock (`bitmap_tests::device`): an instance and a device of this
        // test's own were made and dropped on its thread while theirs was in use on another.
        let (shared, _drawing) = crate::player::bitmap_tests::device();
        let device = shared.device;
        let layers = Layers::default();
        layers.set(true, false, &device, (16, 16), 0);
        let blend = layers.blend(&device);
        let tex = own_texture(&device, (16, 16));
        let kept = blend.kept(&device, &tex);

        for blank in [true, false] {
            layers.record(
                0,
                1,
                None,
                [device.create_command_encoder(&Default::default()).finish()],
            );
            layers.set_blank(blank);
            layers.extract();
            let over = layers.take().expect("recorded movie survives set_blank");
            assert_eq!(over.blank, blank);
            assert!(!over.hide_movies);
            assert!(matches!(over.buffers.as_slice(), [(0, Layer::Replay(_))]));
            assert_eq!(layers.take_done(1), 0);
            layers.finish_frame();
            assert_eq!(layers.take_done(1), 1);
        }

        // Place 0: Replay with command buffer (player 1) -> dropped, must increment done[1].
        let buf1 = device.create_command_encoder(&Default::default()).finish();
        layers.record(0, 1, None, [buf1]);
        // Place 1: Kept with command buffer (player 2) -> preserved for off-screen texture sync,
        // returned via finish_frame() after extract/take rather than dropped immediately.
        let buf2 = device.create_command_encoder(&Default::default()).finish();
        layers.record(1, 2, Some(&kept), [buf2]);
        // Place 2: Kept without command buffer (player 3) -> dropped, must NOT increment done[3].
        layers.show(2, 3, &kept);

        layers.blank_frame();
        assert_eq!(layers.take_done(1), 1);
        assert_eq!(layers.take_done(2), 0);
        assert_eq!(layers.take_done(3), 0);

        layers.extract();
        let over = layers.take().expect("blank frame extracts Over");
        assert!(over.blank);
        assert!(over.hide_movies);
        assert_eq!(over.buffers.len(), 1);
        assert!(matches!(over.buffers[0], (1, Layer::Kept { buffer: Some(_), .. })));
        layers.finish_frame();
        assert_eq!(layers.take_done(2), 1);
    }
}
