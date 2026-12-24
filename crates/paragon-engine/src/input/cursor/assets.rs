//! Cursor `.cur` loading (`LoadCursors` 0x004158C0) and platform cursor application (`SetCursorByName` 0x00415490).

use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::{CursorIcon, CustomCursor, CustomCursorImage, PrimaryWindow};
use paragon_data::cursor_file::{CursorImage, pick_cur_image, read_cur_images};
use std::collections::HashMap;

/// Vanilla `.cur` files are 32×32 logical pixels.
const BASE_CURSOR_PX: f32 = 32.0;

/// The names `LoadCursors` (0x004158C0) loads, in its order and as the exe spells them (the strings at 0x00AE0744,
/// pushed at 0x004158ED, down to 0x00AE0238, at 0x00416707; each with its ".cur", which the map's names leave off).
pub(super) const NAMES: [&str; 69] = [
    "area_transition",
    "area_transition_pressed",
    "attack",
    "attack_pressed",
    "chest",
    "chest_pressed",
    "close",
    "close_pressed",
    "converse",
    "converse_pressed",
    "destroy",
    "destroy_pressed",
    "dialog",
    "dialog_pressed",
    "disabled_unlock",
    "disabled_unlock_pressed",
    "disarm",
    "disarm_pressed",
    "door",
    "door_pressed",
    "dragging",
    "examine",
    "examine_pressed",
    "flip_cover",
    "flip_cover_pressed",
    "hand",
    "hand2",
    "ibeam",
    "ibeam_pressed",
    "invalid",
    "invalid_pressed",
    "invalid_move",
    "open",
    "open_inventory",
    "open_inventory_pressed",
    "open_pressed",
    "panning",
    "panning1",
    "panning1_h",
    "panning1_v",
    "panning_h",
    "panning_v",
    "party_member",
    "standard",
    "standard_pressed",
    "standard_targeting",
    "standard_targeting_pressed",
    "target_circle",
    "target_circle_invalid",
    "target_circle_pressed",
    "target_cone",
    "target_cone_invalid",
    "target_cone_pressed",
    "target_creature",
    "target_creatureLock",
    "target_creatureLock_pressed",
    "target_creature_invalid",
    "target_creature_pressed",
    "target_inactive",
    "target_pressed",
    "topple",
    "topple_pressed",
    "trigger_trap",
    "trigger_trap_pressed",
    "unlock",
    "unlock_pressed",
    "use",
    "use_pressed",
    "hidden_cursor",
];

/// The cursor files' extension, put on a name not already ending in it (the string at 0x00AE0218, compared with the
/// name's last four characters at 0x004154FB and appended at 0x0041552E).
pub(super) const CUR: &str = ".cur";

/// The loaded cursors by their lower-case names without the ".cur" (Windows' file names are not case-sensitive), and
/// the one last set (the platform's +0x90, the handle `SetCursor` was last given; none at first, 0x00416969).
#[derive(Resource)]
pub(super) struct Cursors {
    pub(super) by_name: HashMap<String, CustomCursorImage>,
    sources: HashMap<String, Vec<CursorImage>>,
    built_scale: f32,
    current: String,
    lowercase: String,
}

impl Default for Cursors {
    fn default() -> Self {
        Self {
            by_name: HashMap::new(),
            sources: HashMap::new(),
            built_scale: 1.0,
            current: String::new(),
            lowercase: String::new(),
        }
    }
}

/// On macOS, winit sizes `NSCursor` in logical points and the OS scales for Retina. On Windows and Linux, winit
/// creates raw physical-pixel cursors, so we scale by the window's DPI `scale_factor`.
fn platform_cursor_scale(window_scale_factor: f32) -> f32 {
    if cfg!(target_os = "macos") || !window_scale_factor.is_finite() || window_scale_factor <= 1.0 {
        1.0
    } else {
        window_scale_factor
    }
}

/// Premultiplied-alpha bilinear resize of a top-down RGBA8 cursor image and its hotspot.
pub(super) fn scale_cursor(
    rgba: &[u8],
    size: (u32, u32),
    hotspot: (u16, u16),
    scale: f32,
) -> (Vec<u8>, (u32, u32), (u16, u16)) {
    let (sw, sh) = size;
    let dw = (sw as f32 * scale).round().max(1.0) as u32;
    let dh = (sh as f32 * scale).round().max(1.0) as u32;
    if dw == sw && dh == sh {
        let hx = hotspot.0.min(sw.saturating_sub(1) as u16);
        let hy = hotspot.1.min(sh.saturating_sub(1) as u16);
        return (rgba.to_vec(), size, (hx, hy));
    }
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    let sample = |x: u32, y: u32| -> [f32; 4] {
        let o = ((y * sw + x) * 4) as usize;
        let a = f32::from(rgba[o + 3]) / 255.0;
        [
            f32::from(rgba[o]) * a,
            f32::from(rgba[o + 1]) * a,
            f32::from(rgba[o + 2]) * a,
            a,
        ]
    };
    let sx_scale = sw as f32 / dw as f32;
    let sy_scale = sh as f32 / dh as f32;
    for oy in 0..dh {
        let sy = ((oy as f32 + 0.5) * sy_scale - 0.5).clamp(0.0, (sh - 1) as f32);
        let y0 = sy.floor() as u32;
        let y1 = (y0 + 1).min(sh - 1);
        let fy = sy - y0 as f32;
        for ox in 0..dw {
            let sx = ((ox as f32 + 0.5) * sx_scale - 0.5).clamp(0.0, (sw - 1) as f32);
            let x0 = sx.floor() as u32;
            let x1 = (x0 + 1).min(sw - 1);
            let fx = sx - x0 as f32;
            let p00 = sample(x0, y0);
            let p10 = sample(x1, y0);
            let p01 = sample(x0, y1);
            let p11 = sample(x1, y1);
            let w00 = (1.0 - fx) * (1.0 - fy);
            let w10 = fx * (1.0 - fy);
            let w01 = (1.0 - fx) * fy;
            let w11 = fx * fy;
            let mut acc = [0.0f32; 4];
            for i in 0..4 {
                acc[i] = p00[i] * w00 + p10[i] * w10 + p01[i] * w01 + p11[i] * w11;
            }
            if acc[3] > 1e-4 {
                let o = ((oy * dw + ox) * 4) as usize;
                out[o] = (acc[0] / acc[3]).round().clamp(0.0, 255.0) as u8;
                out[o + 1] = (acc[1] / acc[3]).round().clamp(0.0, 255.0) as u8;
                out[o + 2] = (acc[2] / acc[3]).round().clamp(0.0, 255.0) as u8;
                out[o + 3] = (acc[3] * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    let hx = ((f32::from(hotspot.0) * (dw as f32 / sw as f32)).round() as u32).min(dw - 1) as u16;
    let hy = ((f32::from(hotspot.1) * (dh as f32 / sh as f32)).round() as u32).min(dh - 1) as u16;
    (out, (dw, dh), (hx, hy))
}

/// Picks the best entry from `entries` for `scale` and upscales only up to `32 * scale` so modded HD cursors (e.g.
/// 64×64) are neither shrunk nor double-scaled.
pub(super) fn build_cursor_image(
    entries: &[CursorImage],
    scale: f32,
    images: &mut Assets<Image>,
) -> Option<CustomCursorImage> {
    let target = (BASE_CURSOR_PX * scale).round().max(1.0) as u32;
    let entry = pick_cur_image(entries, target)?;
    let max_dim = entry.size.0.max(entry.size.1).max(1) as f32;
    let effective = if scale > 1.0 {
        (BASE_CURSOR_PX * scale / max_dim).clamp(1.0, scale)
    } else {
        1.0
    };
    let (rgba, size, hotspot) = scale_cursor(&entry.rgba, entry.size, entry.hotspot, effective);
    let image = Image::new(
        Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD,
    );
    Some(CustomCursorImage {
        handle: images.add(image),
        hotspot,
        ..default()
    })
}

fn strip_cur_suffix(name: &str) -> &str {
    if name.len() >= CUR.len() && name.as_bytes()[name.len() - CUR.len()..].eq_ignore_ascii_case(CUR.as_bytes()) {
        &name[..name.len() - CUR.len()]
    } else {
        name
    }
}

impl Cursors {
    /// Whether `name` resolves to the cursor already active, avoiding mutable resource access on steady frames.
    fn is_unchanged(&self, name: &str) -> bool {
        strip_cur_suffix(name).eq_ignore_ascii_case(&self.current)
    }

    /// Rebuilds every loaded cursor for a new DPI `scale`, replacing image handles so `bevy_winit` regenerates the
    /// OS cursor, and returns the previously active cursor name so it can be re-applied.
    pub(super) fn rebuild_for_scale(&mut self, scale: f32, images: &mut Assets<Image>) -> String {
        for old in self.by_name.values() {
            images.remove(&old.handle);
        }
        self.by_name.clear();
        for (key, entries) in &self.sources {
            if let Some(cursor) = build_cursor_image(entries, scale, images) {
                self.by_name.insert(key.clone(), cursor);
            }
        }
        self.built_scale = scale;
        std::mem::take(&mut self.current)
    }

    /// `Eclipse::PlatformWin32::SetCursorByName` 0x00415490 (`PlatformWin32` slot 15): nothing unless the pointer is in
    /// the window's client area (`in_client`, +0x9C) and the orbit does not hold the cursor (`held`, +0x5E). The name
    /// is lower-cased (0x004C3970), ".cur" put on unless its last four characters are already ".cur" (0x004C0E80 is
    /// "differs"), and its cursor looked up among those loaded; one not loaded is the map's default, a null handle
    /// (`NamedWStringMap`'s +0x28, 0 from the constructor at 0x00416964), which is passed over, as is the cursor last
    /// set. Any other is set and remembered: the cursor to give the window.
    pub(super) fn set_cursor_by_name(&mut self, name: &str, in_client: bool, held: bool) -> Option<&CustomCursorImage> {
        if !in_client || held {
            return None;
        }
        let name = if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
            self.lowercase.clear();
            self.lowercase.push_str(name);
            self.lowercase.make_ascii_lowercase();
            &self.lowercase
        } else {
            name
        };
        let key = name.strip_suffix(CUR).unwrap_or(name);
        if key == self.current {
            return None;
        }
        if !self.by_name.contains_key(key) {
            return None;
        }
        self.current.clear();
        self.current.push_str(key);
        self.by_name.get(&self.current)
    }
}

/// `LoadCursors` (0x004158C0): each name's `.cur` from the install's cursors folder; one that is missing or unreadable
/// is left out, as `LoadImageW`'s failure leaves a null handle that the set passes over.
pub(super) fn load_cursors(
    game: Option<Res<crate::world::level::GameDir>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut cursors: ResMut<Cursors>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(game) = game else { return };
    let scale = windows
        .iter()
        .next()
        .map_or(1.0, |w| platform_cursor_scale(w.scale_factor()));
    cursors.built_scale = scale;
    let folder = game.0.join("packages").join("core").join("data").join("cursors");
    for name in NAMES {
        let path = folder.join(format!("{name}.cur"));
        let entries = std::fs::read(&path)
            .ok()
            .map_or_default(|b| read_cur_images(&b));
        let Some(cursor) = build_cursor_image(&entries, scale, &mut images) else {
            warn!("cursor {} not read", path.display());
            continue;
        };
        let key = name.to_ascii_lowercase();
        cursors.sources.insert(key.clone(), entries);
        cursors.by_name.insert(key, cursor);
    }
    info!("{} cursors loaded (scale {scale:.2}x)", cursors.by_name.len());
}

#[derive(SystemParam)]
pub(super) struct CursorWindow<'w, 's> {
    pub(super) commands: Commands<'w, 's>,
    cursors: ResMut<'w, Cursors>,
    images: Option<ResMut<'w, Assets<Image>>>,
    pub(super) windows: Query<'w, 's, (Entity, &'static Window), With<PrimaryWindow>>,
}

impl CursorWindow<'_, '_> {
    /// Rebuilds loaded cursors whenever the primary window's DPI scale changes (e.g. after winit creates the window
    /// on a 4K display, or when moving between monitors of different DPI on Windows/Linux).
    pub(super) fn sync_scale(&mut self, in_client: bool, held: bool) {
        let Some((_, window)) = self.windows.iter().next() else {
            return;
        };
        let scale = platform_cursor_scale(window.scale_factor());
        if (scale - self.cursors.built_scale).abs() <= 0.01 || self.cursors.sources.is_empty() {
            return;
        }
        let Some(images) = self.images.as_deref_mut() else {
            return;
        };
        let previous = self.cursors.rebuild_for_scale(scale, images);
        if !previous.is_empty() {
            self.apply(&previous, in_client, held);
        }
    }

    pub(super) fn apply(&mut self, name: &str, in_client: bool, held: bool) {
        if !in_client || held || self.cursors.is_unchanged(name) {
            return;
        }
        let Some(image) = self
            .cursors
            .bypass_change_detection()
            .set_cursor_by_name(name, in_client, held)
        else {
            return;
        };
        debug!("cursor {name}");
        for (window, _) in &self.windows {
            self.commands
                .entity(window)
                .insert(CursorIcon::Custom(CustomCursor::Image(image.clone())));
        }
        self.cursors.set_changed();
    }
}
