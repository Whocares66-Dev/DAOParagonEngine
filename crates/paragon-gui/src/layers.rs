//! The movies drawn in turn over the game's frame (#179), as the game draws them.
//!
//! The engine draws its interface after the scene, straight into the back buffer (DAOElgaraShaders' Graphics.cpp, read in
//! the device's calls: the depth pass, the scene, its effects and the interface all go to the 8-bit back buffer). Its
//! frame (`IGraphicsInternal` slot 23, 0x00528BB0) renders the scenes' views (each with its frame effects) and then the
//! GUI pass (0x00528640), which for each movie of the renderer's map, in layer order (DAOLib dev/GUI.md, "Stacking"),
//! binds that target as render target 0 (0x00455DA0) and calls the view's `Display` (vtable +0x7C). So a movie's blend
//! modes are Scaleform's hardware blends against what is already there: the graded scene and the movies under it. The
//! death screen's blood is placed with multiply and tints the scene red; drawn over nothing it is pale art (#155, #175).
//!
//! Here each movie's player records its frame on the main thread as before, but over a backdrop (the fork's
//! `RenderTarget::backdrop`: the frame starts as the picture's content, not a clear) and into one picture shared by all
//! the movies; the command buffers are not submitted but kept (`submits_later`), taken at extraction, and submitted by
//! the render world after the vanilla view's frame effects and grade, in the movies' order, with the frame copied into
//! the picture first and the picture copied back into the frame after. A movie's staging belt is held until the render
//! world says its frame was submitted.

use ruffle_render_wgpu::target::{RenderTarget, RenderTargetFrame};
use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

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
    /// The picture the movies are drawn into in turn: Rgba8Unorm, gamma as the vanilla frame is, the interface's size:
    /// the window's, or the pillarbox's.
    picture: Option<wgpu::Texture>,
    /// Where in the frame the picture sits, from the left.
    origin: u32,
    /// This frame's command buffers, by the movie's place in the order (main world), with the player's id.
    recorded: Vec<Option<(u64, wgpu::CommandBuffer)>>,
    /// The last frame's, taken at extraction: the picture, whether it starts black, the buffers in the movies' order
    /// with their places.
    extracted: Option<Extracted>,
    /// The players' frames handed on, extracted, not yet submitted or dropped.
    in_flight: Vec<u64>,
    /// By player: frames handed on that have since been submitted or dropped, for its staging belts.
    done: HashMap<u64, usize>,
}

struct Extracted {
    picture: Option<wgpu::Texture>,
    origin: u32,
    blank: bool,
    buffers: Vec<(usize, wgpu::CommandBuffer)>,
}

/// What the render world draws after a frame: the picture, whether it starts black (else as the frame), and the movies'
/// command buffers in order, each with its movie's place (for what the engine draws between two movies).
pub struct Over {
    pub picture: wgpu::Texture,
    /// Where in the frame the picture sits, from the left.
    pub origin: u32,
    pub blank: bool,
    pub buffers: Vec<(usize, wgpu::CommandBuffer)>,
}

impl Layers {
    /// The main world's choice for this frame, before the movies draw: over the frame or not, a black frame under them,
    /// and the picture made again when the interface's size has changed; `origin` is where it sits in the frame.
    pub fn set(&self, on: bool, blank: bool, device: &wgpu::Device, size: (u32, u32), origin: u32) {
        let mut inner = self.0.lock().unwrap();
        inner.on = on;
        inner.blank = blank;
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

    /// The picture a movie of `size` draws over this frame, when the movies are drawn over the frame.
    fn picture_for(&self, size: wgpu::Extent3d) -> Option<wgpu::Texture> {
        let inner = self.0.lock().unwrap();
        inner.picture.clone().filter(|p| inner.on && p.size() == size)
    }

    /// A player's frame, recorded: kept for the render world, in its movie's place. One the render world has not
    /// taken yet is dropped (counted as done).
    fn record(&self, place: usize, player: u64, buffers: impl IntoIterator<Item = wgpu::CommandBuffer>) {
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
        if let Some((old, _)) = inner.recorded[place].replace((player, buffer)) {
            *inner.done.entry(old).or_default() += 1;
        }
    }

    /// The player's frames handed on since asked last that have been submitted or dropped.
    fn take_done(&self, player: u64) -> usize {
        self.0.lock().unwrap().done.remove(&player).unwrap_or(0)
    }

    /// At extraction (the main world stopped): this frame's buffers, in the movies' order, for the render world.
    pub fn extract(&self) {
        let mut inner = self.0.lock().unwrap();
        let mut buffers = Vec::new();
        let mut players = Vec::new();
        for (place, (player, buffer)) in inner
            .recorded
            .iter_mut()
            .enumerate()
            .filter_map(|(place, recorded)| recorded.take().map(|r| (place, r)))
        {
            players.push(player);
            buffers.push((place, buffer));
        }
        inner.in_flight.extend(players);
        let (picture, blank) = (inner.picture.clone().filter(|_| inner.on), inner.blank && inner.on);
        let origin = inner.origin;
        inner.extracted = Some(Extracted {
            picture,
            origin,
            blank,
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
            buffers,
        } = inner.extracted.take()?;
        let picture = picture?;
        if buffers.is_empty() && !blank {
            return None;
        }
        Some(Over {
            picture,
            origin,
            blank,
            buffers,
        })
    }

    /// In the render world, after the frame is submitted: the frames handed on are done (what was not taken is
    /// dropped), so the players can use their belts again.
    pub fn finish_frame(&self) {
        let mut inner = self.0.lock().unwrap();
        inner.extracted = None;
        for player in std::mem::take(&mut inner.in_flight) {
            *inner.done.entry(player).or_default() += 1;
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
    place: usize,
    /// This player's id, for its frames in flight.
    player: u64,
    /// The picture this frame is drawn over and into, when it is the shared one.
    over: Option<wgpu::Texture>,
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
        Self {
            texture: own_texture(device, size),
            layers,
            place,
            player: PLAYERS.fetch_add(1, Ordering::Relaxed),
            over: None,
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
        self.over = self.layers.picture_for(self.texture.size());
        let texture = self.over.as_ref().unwrap_or(&self.texture);
        Some(MovieFrame(texture.create_view(&Default::default())))
    }

    fn submit<I: IntoIterator<Item = wgpu::CommandBuffer>>(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        command_buffers: I,
        _frame: Self::Frame,
    ) -> Option<wgpu::SubmissionIndex> {
        if self.over.is_some() {
            // Nothing is submitted now, so there is no index (an empty submission for one ran the device's maintenance
            // for every movie every frame, #333).
            self.layers.record(self.place, self.player, command_buffers);
            None
        } else {
            Some(queue.submit(command_buffers))
        }
    }

    fn backdrop(&self) -> Option<wgpu::Texture> {
        self.over.clone()
    }

    fn submits_later(&self) -> bool {
        self.over.is_some()
    }
}
