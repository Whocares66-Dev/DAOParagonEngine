//! First-class Bevy UI integration for Paragon mods: pointer blocking, reliable hover/click
//! handling (even with Bevy picking disabled), live creature portrait textures (square and
//! circularly masked), and authentic Dragon Age: Origins UI atlas sprites & fonts.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy_asset::{Handle, RenderAssetUsages};
use bevy_ecs::component::Component;
use bevy_ecs::resource::Resource;
use bevy_image::Image;
use bevy_text::Font;
use paragon_math::math::Vec2;

/// Marker for any Bevy UI node spawned by a mod that should block Paragon's 3D world picking and
/// click-to-move/attack when the pointer hovers or clicks it.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlocksWorldPointer;

/// Lightweight interactive state updated every frame by the host mod runtime for any Bevy UI node
/// carrying this component. Works reliably alongside Scaleform even when Bevy's built-in picking
/// backend is disabled.
///
/// Nodes with [`ModInteractive`] automatically block world pointer clicks too.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModInteractive {
    pub hovered: bool,
    pub pressed: bool,
    pub just_clicked: bool,
    pub just_right_clicked: bool,
}

/// Live UI pointer & input-focus snapshot maintained by the host.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct ModUiState {
    /// Current logical cursor coordinates inside the primary window, if present.
    pub cursor_logical: Option<Vec2>,
    /// True when the pointer is over a vanilla Scaleform movie.
    pub over_vanilla_gui: bool,
    /// True when the pointer is over any visible mod [`BlocksWorldPointer`] / [`ModInteractive`] node.
    pub over_mod_ui: bool,
    /// True when a text input field (e.g. character name, save description) has keyboard focus.
    /// Mods should ignore single-key hotkeys while this is true.
    pub text_input_focused: bool,
}

impl ModUiState {
    pub fn over_any_ui(&self) -> bool {
        self.over_vanilla_gui || self.over_mod_ui
    }
}

/// Read-only snapshot of which native Dragon Age full-screen UI panels are currently open,
/// letting mods integrate seamlessly with the Options screen (Game / Controls tabs) and Tactics
/// book without conflicting hotkeys or standalone overlays.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModScreenState {
    /// Active tab index of `optionsmenu` when Options is open (`Some(0)` = Game, `Some(1)` = Online,
    /// `Some(2)` = Controls, `Some(3)` = Audio, `Some(4)` = Video; `None` when closed).
    pub options_tab: Option<i32>,
    /// Object ID of the party member currently inspected in the `Tactics` screen (`None` when closed).
    pub tactics_creature: Option<u32>,
}

/// Raw 8-bit sRGB RGBA pixel data for a UI sprite extracted from the game's texture atlases.
#[derive(Clone, Debug)]
pub struct SpritePixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Builds a Bevy `Image` directly from 8-bit sRGB RGBA bytes without requiring `wgpu` imports.
pub fn rgba_image(width: u32, height: u32, rgba: Vec<u8>) -> Image {
    Image::new(
        wgpu_types::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        wgpu_types::TextureDimension::D2,
        rgba,
        wgpu_types::TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Applies a smooth anti-aliased circular alpha mask to an RGBA image buffer (ideal for Dragon Age
/// circular portrait medallions).
pub fn mask_circle_rgba(width: u32, height: u32, rgba: &[u8], radius_frac: f32) -> Vec<u8> {
    let mut out = rgba.to_vec();
    let cx = (width as f32 - 1.0) * 0.5;
    let cy = (height as f32 - 1.0) * 0.5;
    let r = (width.min(height) as f32 * 0.5) * radius_frac.clamp(0.1, 1.0);
    let feather = 1.5_f32;
    for y in 0..height {
        for x in 0..width {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let dist = dx.hypot(dy);
            let idx = ((y * width + x) * 4) as usize;
            if idx + 3 >= out.len() {
                continue;
            }
            if dist >= r {
                out[idx + 3] = 0;
            } else if dist > r - feather {
                let k = ((r - dist) / feather).clamp(0.0, 1.0);
                out[idx + 3] = ((f32::from(out[idx + 3])) * k).round() as u8;
            }
        }
    }
    out
}

/// Access to Dragon Age: Origins' native UI texture atlas sprites (e.g. `"Portraits_I3C"`,
/// `"Portraits_I60"`, `"inventory_I2EC"`, `"CharacterRecord_I114"`) and authentic game fonts
/// (`nogard.ttf` / `nogard_text.ttf`) directly as Bevy `Handle<Image>` and `Handle<Font>`.
#[derive(Resource, Default, Debug)]
pub struct ModUiArt {
    requested: HashSet<String>,
    sprites: HashMap<String, Handle<Image>>,
    pixels: HashMap<String, Arc<SpritePixels>>,
    missing: HashSet<String>,
    font_heading: Option<Handle<Font>>,
    font_body: Option<Handle<Font>>,
}

impl ModUiArt {
    /// Queues a DAO UI atlas sprite by name (e.g. `"Portraits_I3C"`).
    pub fn request_sprite(&mut self, name: &str) {
        if !self.sprites.contains_key(name) && !self.missing.contains(name) {
            self.requested.insert(name.to_owned());
        }
    }

    /// Returns the Bevy image handle for a loaded DAO UI sprite.
    pub fn sprite(&self, name: &str) -> Option<Handle<Image>> {
        self.sprites.get(name).cloned()
    }

    /// Returns the raw RGBA pixel buffer for a loaded DAO UI sprite (useful for radial masks/arcs).
    pub fn sprite_pixels(&self, name: &str) -> Option<Arc<SpritePixels>> {
        self.pixels.get(name).cloned()
    }

    /// Returns all pending sprite names waiting for host atlas extraction.
    pub fn pending_sprites(&self) -> Vec<String> {
        self.requested.iter().cloned().collect()
    }

    /// Stores an extracted atlas sprite (called by the host mod runtime).
    pub fn insert_sprite(&mut self, name: String, handle: Handle<Image>, pixels: SpritePixels) {
        self.requested.remove(&name);
        self.sprites.insert(name.clone(), handle);
        self.pixels.insert(name, Arc::new(pixels));
    }

    /// Marks a sprite name as unavailable so the host does not retry every frame.
    pub fn mark_missing(&mut self, name: &str) {
        self.requested.remove(name);
        self.missing.insert(name.to_owned());
    }

    /// Authentic Dragon Age heading font (`nogard.ttf`), once loaded.
    pub fn font_heading(&self) -> Option<Handle<Font>> {
        self.font_heading.clone()
    }

    /// Authentic Dragon Age body font (`nogard_text.ttf`), once loaded.
    pub fn font_body(&self) -> Option<Handle<Font>> {
        self.font_body.clone()
    }

    /// Builds a Bevy [`bevy_text::TextFont`] using `nogard.ttf` (or default font if not yet loaded).
    pub fn heading_text_font(&self, size: f32) -> bevy_text::TextFont {
        Self::make_text_font(self.font_heading.as_ref(), size)
    }

    /// Builds a Bevy [`bevy_text::TextFont`] using `nogard_text.ttf` (falling back to heading or default).
    pub fn body_text_font(&self, size: f32) -> bevy_text::TextFont {
        match self.font_body.as_ref().or(self.font_heading.as_ref()) {
            Some(f) => bevy_text::TextFont {
                font: bevy_text::FontSource::Handle(f.clone()),
                font_size: bevy_text::FontSize::Px(size),
                ..Default::default()
            },
            None => bevy_text::TextFont::from_font_size(size),
        }
    }

    /// Helper to build a Bevy [`bevy_text::TextFont`] from an optional `Handle<Font>`.
    pub fn make_text_font(handle: Option<&Handle<Font>>, size: f32) -> bevy_text::TextFont {
        match handle {
            Some(f) => bevy_text::TextFont {
                font: bevy_text::FontSource::Handle(f.clone()),
                font_size: bevy_text::FontSize::Px(size),
                ..Default::default()
            },
            None => bevy_text::TextFont::from_font_size(size),
        }
    }

    /// Sets the game font handles (called once by the host mod runtime).
    pub fn set_fonts(&mut self, heading: Option<Handle<Font>>, body: Option<Handle<Font>>) {
        self.font_heading = heading;
        self.font_body = body;
    }

    pub fn has_fonts(&self) -> bool {
        self.font_heading.is_some() || self.font_body.is_some()
    }
}

/// Requests and caches live Bevy `Handle<Image>` portraits for **any** creature (party members,
/// allies, or enemies), reusing Paragon's built-in 146x146 `PortraitPlugin` studio and static
/// `portraits.gda` override textures.
#[derive(Resource, Default, Debug)]
pub struct ModPortraits {
    requested: HashSet<u32>,
    images: HashMap<u32, Handle<Image>>,
    circular: HashMap<u32, Handle<Image>>,
}

impl ModPortraits {
    /// Ensures a portrait is queued or cached for `creature_id`.
    pub fn request(&mut self, creature_id: u32) {
        if !self.images.contains_key(&creature_id) {
            self.requested.insert(creature_id);
        }
    }

    /// Returns the cached square Bevy image handle for `creature_id`, if ready.
    pub fn image(&self, creature_id: u32) -> Option<Handle<Image>> {
        self.images.get(&creature_id).cloned()
    }

    /// Returns the circularly alpha-masked Bevy image handle for `creature_id` (ready to sit inside
    /// `Portraits_I3C` gold medallions).
    pub fn circular_image(&self, creature_id: u32) -> Option<Handle<Image>> {
        self.circular
            .get(&creature_id)
            .or_else(|| self.images.get(&creature_id))
            .cloned()
    }

    /// Returns all pending portrait creature IDs requested by mods.
    pub fn pending(&self) -> impl Iterator<Item = u32> + '_ {
        self.requested.iter().copied()
    }

    /// Stores a completed square portrait image handle.
    pub fn insert_image(&mut self, creature_id: u32, handle: Handle<Image>) {
        self.requested.remove(&creature_id);
        self.images.insert(creature_id, handle);
    }

    /// Stores both square and circularly-masked portrait handles.
    pub fn insert_pair(&mut self, creature_id: u32, square: Handle<Image>, circular: Handle<Image>) {
        self.requested.remove(&creature_id);
        self.images.insert(creature_id, square);
        self.circular.insert(creature_id, circular);
    }

    /// Clears cached handles (e.g. on game load / area unload).
    pub fn clear(&mut self) {
        self.requested.clear();
        self.images.clear();
        self.circular.clear();
    }
}
