//! Cursor `.cur` loading (`LoadCursors` 0x004158C0) and platform cursor application (`SetCursorByName` 0x00415490).

use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::{CursorIcon, CustomCursor, CustomCursorImage, PrimaryWindow, SystemCursorIcon};
use std::collections::HashMap;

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

/// State machine for forcing `winit` to refresh macOS cursor rects after the OS resets `NSCursor` behind winit's back.
///
/// `bevy_winit` caches `winit::window::CustomCursor` (`Retained<NSCursor>`) by image handle, and `winit`'s macOS
/// `set_cursor` short-circuits when `view.cursor_icon() == cursor` without calling `invalidateCursorRectsForView`.
/// Re-inserting the same `CursorIcon::Custom` is therefore a no-op on macOS whenever AppKit has already reset the
/// displayed cursor to the system arrow (e.g. after camera-orbit ungrab/unhide, focus regain, pointer re-entry,
/// resize, or move). Bouncing through `SystemCursorIcon::Default` for one frame changes `view.cursor_icon()`, so the
/// next frame's `CursorIcon::Custom` write is guaranteed to invalidate cursor rects and restore the game cursor.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
enum Reapply {
    #[default]
    Idle,
    Bounce,
    BouncedThisFrame,
    Apply,
}

/// Cursor icon command emitted for the primary window.
#[derive(Clone, Debug)]
pub(super) enum CursorWrite<'a> {
    Custom(&'a CustomCursorImage),
    BounceSystem,
}

/// The loaded cursors by their lower-case names without the ".cur" (Windows' file names are not case-sensitive), and
/// the one last set (the platform's +0x90, the handle `SetCursor` was last given; none at first, 0x00416969).
#[derive(Resource, Default)]
pub(super) struct Cursors {
    pub(super) by_name: HashMap<String, CustomCursorImage>,
    current: String,
    lowercase: String,
    reapply: Reapply,
}

fn strip_cur_suffix(name: &str) -> &str {
    if name.len() >= CUR.len() && name.as_bytes()[name.len() - CUR.len()..].eq_ignore_ascii_case(CUR.as_bytes()) {
        &name[..name.len() - CUR.len()]
    } else {
        name
    }
}

impl Cursors {
    /// Advances a bounce emitted on an earlier frame so the custom cursor is restored this frame.
    pub(super) fn begin_frame(&mut self) {
        if self.reapply == Reapply::BouncedThisFrame {
            self.reapply = Reapply::Apply;
        }
    }

    pub(super) fn mark_stale(&mut self) {
        if self.reapply == Reapply::Idle && !self.current.is_empty() {
            self.reapply = Reapply::Bounce;
        }
    }

    /// Whether `name` resolves to the cursor already active, avoiding mutable resource access on steady frames.
    fn is_unchanged(&self, name: &str) -> bool {
        strip_cur_suffix(name).eq_ignore_ascii_case(&self.current)
    }

    /// `Eclipse::PlatformWin32::SetCursorByName` 0x00415490 (`PlatformWin32` slot 15): nothing unless the pointer is in
    /// the window's client area (`in_client`, +0x9C) and the orbit does not hold the cursor (`held`, +0x5E). The name
    /// is lower-cased (0x004C3970), ".cur" put on unless its last four characters are already ".cur" (0x004C0E80 is
    /// "differs"), and its cursor looked up among those loaded; one not loaded is the map's default, a null handle
    /// (`NamedWStringMap`'s +0x28, 0 from the constructor at 0x00416964), which is passed over, as is the cursor last
    /// set. Any other is set and remembered: the cursor to give the window.
    pub(super) fn set_cursor_by_name(&mut self, name: &str, in_client: bool, held: bool) -> Option<CursorWrite<'_>> {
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
        if !self.by_name.contains_key(key) {
            return None;
        }
        let unchanged = key == self.current;
        match (unchanged, self.reapply) {
            (true, Reapply::Idle | Reapply::BouncedThisFrame) => None,
            (true, Reapply::Bounce) => {
                self.reapply = Reapply::BouncedThisFrame;
                Some(CursorWrite::BounceSystem)
            }
            (true, Reapply::Apply) => {
                self.reapply = Reapply::Idle;
                self.by_name.get(&self.current).map(CursorWrite::Custom)
            }
            (false, Reapply::BouncedThisFrame) => {
                // Keep the system bounce intact for this frame; the next frame's `Apply` will install the new cursor.
                self.current.clear();
                self.current.push_str(key);
                None
            }
            (false, Reapply::Idle | Reapply::Bounce | Reapply::Apply) => {
                // Switching to a different cursor changes `WinitView::cursor_icon()`, so no bounce is needed.
                self.reapply = Reapply::Idle;
                self.current.clear();
                self.current.push_str(key);
                self.by_name.get(&self.current).map(CursorWrite::Custom)
            }
        }
    }
}

/// `LoadCursors` (0x004158C0): each name's `.cur` from the install's cursors folder; one that is missing or unreadable
/// is left out, as `LoadImageW`'s failure leaves a null handle that the set passes over.
pub(super) fn load_cursors(
    game: Option<Res<crate::world::level::GameDir>>,
    mut cursors: ResMut<Cursors>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(game) = game else { return };
    let folder = game.0.join("packages").join("core").join("data").join("cursors");
    for name in NAMES {
        let path = folder.join(format!("{name}.cur"));
        let Some((rgba, size, hotspot)) = std::fs::read(&path)
            .ok()
            .and_then(|b| paragon_data::cursor_file::read_cur(&b))
        else {
            warn!("cursor {} not read", path.display());
            continue;
        };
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
        cursors.by_name.insert(
            name.to_ascii_lowercase(),
            CustomCursorImage {
                handle: images.add(image),
                hotspot,
                ..default()
            },
        );
    }
    info!("{} cursors loaded", cursors.by_name.len());
}

#[derive(SystemParam)]
pub(super) struct CursorWindow<'w, 's> {
    pub(super) commands: Commands<'w, 's>,
    cursors: ResMut<'w, Cursors>,
    pub(super) windows: Query<'w, 's, (Entity, &'static Window), With<PrimaryWindow>>,
}

impl CursorWindow<'_, '_> {
    pub(super) fn begin_frame(&mut self) {
        if self.cursors.reapply == Reapply::BouncedThisFrame {
            self.cursors.bypass_change_detection().begin_frame();
        }
    }

    pub(super) fn mark_stale(&mut self) {
        if self.cursors.reapply == Reapply::Idle && !self.cursors.current.is_empty() {
            self.cursors.bypass_change_detection().mark_stale();
        }
    }

    fn write_icon(&mut self, icon: CursorIcon) {
        for (window, _) in &self.windows {
            self.commands.entity(window).insert(icon.clone());
        }
        self.cursors.set_changed();
    }

    pub(super) fn reapply_current(&mut self, in_client: bool, held: bool) {
        if !in_client || held || self.cursors.reapply == Reapply::Idle || self.cursors.current.is_empty() {
            return;
        }
        let current = self.cursors.current.clone();
        self.apply(&current, in_client, held);
    }

    pub(super) fn apply(&mut self, name: &str, in_client: bool, held: bool) {
        if !in_client || held || (self.cursors.reapply == Reapply::Idle && self.cursors.is_unchanged(name)) {
            return;
        }
        let icon = match self
            .cursors
            .bypass_change_detection()
            .set_cursor_by_name(name, in_client, held)
        {
            Some(CursorWrite::Custom(image)) => {
                debug!("cursor {name}");
                CursorIcon::Custom(CustomCursor::Image(image.clone()))
            }
            Some(CursorWrite::BounceSystem) => {
                debug!("cursor bounce before reapplying {name}");
                CursorIcon::System(SystemCursorIcon::Default)
            }
            None => return,
        };
        self.write_icon(icon);
    }
}
