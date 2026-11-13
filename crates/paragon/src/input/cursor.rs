//! The mouse cursor's shapes (#338), the game's own `.cur` files chosen as the exe chooses them, read in the GOG exe:
//!
//! - **The load** (`Eclipse::PlatformWin32::LoadCursors` 0x004158C0, from the platform's start-up 0x00416760): 69
//!   names, each loaded by 0x00415740 from the alias `CURSORS:` (packages/core/data/cursors) with
//!   `LoadImageW(.., IMAGE_CURSOR, 0, 0, LR_LOADFROMFILE)`, at the file's own size, into a map by name. The install's
//!   files are 32 x 32, 8 bits a pixel with an AND mask, each with its hotspot.
//! - **The set** (`PlatformWin32` slot 15, 0x00415490, reached through `GUISystem` slot 0x110, 0x00523960): the name
//!   given, ".cur" put on, its handle from the map, `SetCursor` only when it differs from the last; nothing while the
//!   orbit holds the cursor (+0x5E, camera.rs) or the pointer is outside the client area (+0x9C). An empty name is the interface's own cursor, `GUISystem` +0x104, which
//!   its constructor makes "standard" (0x00524379) and `ScaleformManager::Update` (0x00516760) writes each frame through
//!   slot 0x114 (`SetDefaultCursorName` 0x005239B0, `DragonAgeGUISystem`'s 0x0060BBC0): [`interface_default`].
//! - **The modes' own**: the base `GameMode::UpdateCursorShape` (0x00694800: the loading, GUI, character creation, party
//!   picker, fixed, fly-camera, dead and start-menu modes) asks for the empty name; a conversation, a cutscene and a movie
//!   (0x0068CD50) have the idle cursor ([`Idle`], 0x00694880).
//! - **The choice**, each frame (`GameModeExplore` slot 0x70, 0x0070F600, which `GameModeCombat` inherits), over what
//!   `UpdateCursor` (0x0070F270) left (controls.rs `UnderCursor`):
//!   1. The middle button held (input 0x10 `CameraPanMode`) with the camera controller's slot 0x44 true
//!      (`CameraControllerExplore` 0x0076EF50: its +0x20 is 1): "panning" when its slot 0x48 (0x0076EF60: its +0x70,
//!      +0x74 not both 0x80000000) is true, else "panning1".
//!   2. The pointer over the interface with no cursor object: "" (the interface's default cursor, [`interface_default`]:
//!      what the movie under the pointer asked for through its `SetCursor` fscommand), or "standard_targeting" while an
//!      ability is aimed. A portrait's party member is a cursor object, so it takes branch 4, not the movie's.
//!   3. The select button held (input 0x4B `Pre_Selection`, bound to button 0xC at 0x006E6344): "standard_pressed".
//!   4. An object: 0x0070CDA0's name for it (below).
//!   5. The ground: "invalid_move" where none was met or it cannot be walked to; else "standard", or
//!      "standard_pressed" while the pre-move byte (0x00C35E77, the act button's press) is armed.
//!
//!   While an ability is aimed (`g_abilityTargeting`) the target_* shapes are chosen instead (0x0070F7F0-0x007100E6;
//!   aim.rs `cursor_name`, #340), "standard_targeting" over the interface.
//! - **An object's name** (0x0070CDA0): a creature (type byte 6) by the click's kind (0x0070CAD0; with input 0x32
//!   `ShowSecondaryInteraction` held, the secondary's, 0x0070CC50): 4 "attack" (but "standard" while bit 4,
//!   EFFECT_FLAG_DISABLE_COMBAT, of the party's common effect flags, 0x0062FFC0, is set: `test bl, 4` at 0x0070CE4A), 3 "converse" (or "examine" with the creature's byte +0xC94), 8 "chest", -1
//!   "invalid" (unless the creature's +0x4F8), else "standard". A placeable (type byte 10) whose +0x42C (interactive)
//!   is set: `placeable_interactions` (table 100) at its action (slot 0x100: Action0, or Action1 with input 0x32
//!   held), column `CursorID`, or `Disabledcursorid` where 0x006A8860 says the controlled creature cannot (only an
//!   Action0 of 3, Unlock: a placeable not needing its key (+0x5E4) whose lock is under 10000 (+0x5E0) with a creature
//!   that has ability 4020 HIDDEN_ROGUE, else the key (+0x574's tag) in the creature's backpack, +0xBF0). Anything else
//!   "standard". Then, but for "standard", "_pressed" is put on while the act button is held (input 0x49
//!   `Pre_PerformAction`, bound to button 0xD at 0x006E6A38).
//!
//! Input 0x32 (`ShowSecondaryInteraction`) is Shift alone (bound at 0x006E6B6C, input/tables.rs). INFERRED (#169): the
//! the statue byte +0xC94 and the party byte +0x4F8 are read); 0x0071BEC0 taken as "has the ability" and
//! 0x007613A0 as "a backpack item of that tag"; the controller's +0x20 == 1 taken as the tactical view and the slot
//! 0x48 as the middle button's grab being under way (camera.rs); the hit list's topmost movie taken as the last of the
//! movies drawn that the pointer is over (`over`, ui/gui.rs), the capture as one holding a button; the interface's
//! `GUI.Dragging` (hand2) set from the interface's external drag (StartDraggingMessage 0x0060F3D0, ui/gui.rs).

use crate::input::controls::UnderCursor;
use crate::scripting::ScriptWorld;
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::{CursorIcon, CustomCursor, CustomCursorImage, PrimaryWindow};
use paragon_core::GameMode;
use std::collections::HashMap;

/// The names `LoadCursors` (0x004158C0) loads, in its order (the strings at 0x00AE0218..0x00AE0540).
const NAMES: [&str; 69] = [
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

/// The interface's own cursor (`GUISystem` +0x104, "standard" from its constructor, 0x00524379).
pub const STANDARD: &str = "standard";

/// The loaded cursors by their lower-case names without the ".cur" (Windows' file names are not case-sensitive), and the
/// one last set (the platform's +0x90, the handle `SetCursor` was last given; none at first, 0x00416969).
#[derive(Resource, Default)]
struct Cursors {
    by_name: HashMap<String, CustomCursorImage>,
    current: String,
}

/// The cursor files' extension, put on a name not already ending in it (the string at 0x00AE0218, compared with the
/// name's last four characters at 0x004154FB and appended at 0x0041552E).
const CUR: &str = ".cur";

impl Cursors {
    /// `Eclipse::PlatformWin32::SetCursorByName` 0x00415490 (`PlatformWin32` slot 15): nothing unless the pointer is in
    /// the window's client area (`in_client`, +0x9C) and the orbit does not hold the cursor (`held`, +0x5E). The name is
    /// lower-cased (0x004C3970), ".cur" put on unless its last four characters are already ".cur" (0x004C0E80 is
    /// "differs"), and its cursor looked up among those loaded; one not loaded is the map's default, a null handle
    /// (`NamedWStringMap`'s +0x28, 0 from the constructor at 0x00416964), which is passed over, as is the cursor last
    /// set. Any other is set and remembered: the cursor to give the window.
    fn set_cursor_by_name(&mut self, name: &str, in_client: bool, held: bool) -> Option<CustomCursorImage> {
        if !in_client || held {
            return None;
        }
        let lower = name.to_ascii_lowercase();
        let key = lower.strip_suffix(CUR).unwrap_or(&lower);
        let image = self.by_name.get(key)?.clone();
        if key == self.current {
            return None;
        }
        self.current = key.to_owned();
        Some(image)
    }
}

/// `GameModeExplore::ClearCursorLookTarget` (0x0070BF00), which on forgetting a remembered look target sets the GUI system's cursor to
/// "standard" (`GUISystem::SetCursor` through the slot at 0x110, with the string L"standard" built at 0x0070BF64), before the mode's own ask.
#[derive(Message, Clone, Copy, Debug)]
pub struct ResetCursor;

pub struct CursorPlugin;

impl Plugin for CursorPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ResetCursor>()
            .init_resource::<Cursors>()
            .add_systems(Startup, load_cursors)
            .add_systems(
                PreUpdate,
                choose
                    .after(bevy::input::InputSystems)
                    .after(crate::input::controls::update_cursor),
            );
    }
}

/// `LoadCursors` (0x004158C0): each name's `.cur` from the install's cursors folder; one that is missing or unreadable is
/// left out, as `LoadImageW`'s failure leaves a null handle that the set passes over.
fn load_cursors(
    game: Option<Res<crate::world::level::GameDir>>,
    mut cursors: ResMut<Cursors>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(game) = game else { return };
    let folder = game.0.join("packages").join("core").join("data").join("cursors");
    for name in NAMES {
        let path = folder.join(format!("{name}.cur"));
        let Some((rgba, size, hotspot)) = std::fs::read(&path).ok().and_then(|b| read_cur(&b)) else {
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

/// A `.cur` file's first image as RGBA, its size and its hotspot: the ICONDIR (type 2, a cursor), its first entry's
/// hotspot and offset, and there a BITMAPINFOHEADER of 1, 4, 8, 24 or 32 bits a pixel, the height counting the AND mask
/// below the colours, both bottom-up with rows padded to four bytes. A pixel the mask sets is transparent; a 32-bit
/// image's own alpha is taken where the mask leaves it. A PNG entry is not read.
fn read_cur(b: &[u8]) -> Option<(Vec<u8>, (u32, u32), (u16, u16))> {
    let u16_at = |o: usize| Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?));
    let u32_at = |o: usize| Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?));
    if u16_at(2)? != 2 || u16_at(4)? == 0 {
        return None;
    }
    let hotspot = (u16_at(10)?, u16_at(12)?);
    let at = u32_at(18)? as usize;
    let header = u32_at(at)? as usize;
    let width = u32_at(at + 4)?;
    let height = u32_at(at + 8)? / 2;
    let bits = u32::from(u16_at(at + 14)?);
    if u32_at(at + 16)? != 0 || width == 0 || height == 0 || width > 256 || height > 256 {
        return None;
    }
    let used = u32_at(at + 32)?;
    let colours = if bits <= 8 {
        if used == 0 { 1 << bits } else { used as usize }
    } else {
        0
    };
    let palette = at + header;
    let pixels = palette + colours * 4;
    let stride = (width * bits).div_ceil(32) as usize * 4;
    let mask_at = pixels + stride * height as usize;
    let mask_stride = width.div_ceil(32) as usize * 4;
    let (w, h) = (width as usize, height as usize);
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        // Bottom-up: the file's last row is the top.
        let row = pixels + (h - 1 - y) * stride;
        let mask_row = mask_at + (h - 1 - y) * mask_stride;
        for x in 0..w {
            let bgra = match bits {
                32 => b.get(row + x * 4..row + x * 4 + 4)?.try_into().ok()?,
                24 => {
                    let p = b.get(row + x * 3..row + x * 3 + 3)?;
                    [p[0], p[1], p[2], 255]
                }
                1 | 4 | 8 => {
                    let bit = x * bits as usize;
                    let byte = *b.get(row + bit / 8)?;
                    let shift = 8 - bits as usize - bit % 8;
                    let index = (usize::from(byte) >> shift) & ((1 << bits) - 1);
                    let p = b.get(palette + index * 4..palette + index * 4 + 3)?;
                    [p[0], p[1], p[2], 255]
                }
                _ => return None,
            };
            let masked = b.get(mask_row + x / 8).is_some_and(|m| m & (0x80 >> (x % 8)) != 0);
            let alpha = if masked {
                0
            } else if bits == 32 && bgra[3] != 0 {
                bgra[3]
            } else {
                255
            };
            let o = (y * w + x) * 4;
            rgba[o..o + 4].copy_from_slice(&[bgra[2], bgra[1], bgra[0], alpha]);
        }
    }
    Some((rgba, (width, height), hotspot))
}

/// What `GUISystem::SetCursor` (0x00523960) is given: a name, or the empty name, which is the interface's default cursor.
#[derive(Debug, PartialEq, Eq)]
enum Request {
    Name(String),
    Interface,
}

/// `GUISystem::SetCursor` 0x00523960: the name the platform's set (slot 0x3C, 0x00415490) is given for `name`. The empty
/// name (0x00ADEF14, compared exactly) is the interface's own cursor, `interface` (`GUISystem` +0x104), passed as it is,
/// itself empty included; any other name is passed unchanged.
pub fn set_cursor<'a>(name: &'a str, interface: &'a str) -> &'a str {
    if name.is_empty() { interface } else { name }
}

/// The interface's default cursor (`GUISystem` +0x104), as `ScaleformManager::Update` (0x00516760) sets it each frame through
/// the GUI system's slot 0x114 (`DragonAgeGUISystem::SetDefaultCursorName` 0x0060BBC0):
/// - with the pointer over no movie and no movie holding a button (`MouseOverInterface` 0x00511420): "standard";
/// - else the cursor its capture movie (the one that took a press, +0xA0) last asked for through `SetCursor` (0x0051C420),
///   or, where there is none, that of the topmost movie under the pointer (the back of the manager's hit list, +0x80);
///   with neither, the last one stays;
/// - while the interface is dragging (`GUI.Dragging`, the attribute at +0x194) whatever is asked is "hand2".
///
/// So a movie's own rollover cursor (the quickbar's "Hand", a text field's "ibeam") reaches the screen only where a mode asks
/// for the empty name: over the interface in explore and combat ([`early`]), and always in the modes of the base `GameMode`.
#[cfg_attr(not(feature = "gui"), allow(dead_code))] // the interface's (ui/gui.rs)
pub fn interface_default(
    under: bool,
    capture: Option<String>,
    topmost: Option<String>,
    dragging: bool,
    kept: String,
) -> String {
    let asked = if under || capture.is_some() {
        capture.or(topmost).unwrap_or(kept)
    } else {
        STANDARD.to_owned()
    };
    if dragging { "hand2".to_owned() } else { asked }
}

/// What the explore mode answers before it looks at an object (0x0070F600's first two branches).
#[derive(Debug, PartialEq, Eq)]
enum Early {
    Name(&'static str),
    Interface,
    /// The pick decides.
    Pick,
}

/// `panning` is the middle button's pan with the tactical camera: whether the grab is under way. `over` and `object` are the
/// pointer over the interface and the cursor object (+0xCC, a portrait's party member or the pick's creature) set.
fn early(panning: Option<bool>, over: bool, object: bool, aiming: bool) -> Early {
    if let Some(grabbing) = panning {
        return Early::Name(if grabbing { "panning" } else { "panning1" });
    }
    if over && !object {
        return if aiming {
            Early::Name("standard_targeting")
        } else {
            Early::Interface
        };
    }
    Early::Pick
}

/// `GameMode::UpdateIdleCursor` (0x00694880), the cursor of a conversation, a cutscene and a movie (their slot 0x70 is
/// `GameModeDialog`'s 0x0068CD50): "standard" on each frame the pointer is not where it was, "hidden_cursor" each frame
/// once it has not moved for over 3 s, set directly, not through the interface's default. Each mode's own (+0x74..+0x7C of its
/// GameMode), seeded as the mode is entered: idle for the 3 s already and the pointer where it is, so a still pointer is
/// hidden on the mode's first frame (the still path, 0x0069490E, over 3.0).
#[derive(Default)]
struct Idle {
    at: Option<(i32, i32)>,
    still: f32,
    /// The mode it was seeded for.
    mode: Option<GameMode>,
}

impl Idle {
    /// The state of a mode entered, `at` the pointer then.
    fn enter(&mut self, mode: GameMode, at: (i32, i32)) {
        *self = Self {
            at: Some(at),
            // The hide threshold, 3.0 (0x00B0EB34), read by the still path at 0x0069492B.
            still: 3.0,
            mode: Some(mode),
        };
    }

    fn step(&mut self, at: (i32, i32), dt: f32) -> Option<&'static str> {
        let moved = self.at != Some(at);
        self.at = Some(at);
        if moved {
            self.still = 0.0;
            return Some(STANDARD);
        }
        self.still += dt;
        (self.still > 3.0).then_some("hidden_cursor")
    }
}

/// The frame's cursor (0x0070F600) set on the window when it changes (0x00415490 sets it only then too).
#[allow(clippy::too_many_arguments)]
fn choose(
    mut commands: Commands,
    mut cursors: ResMut<Cursors>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    time: Res<Time>,
    mut idle: Local<Idle>,
    under: Res<UnderCursor>,
    mut over: ResMut<crate::ui::hud::PointerOverGui>,
    buttons: Res<crate::input::controls::MouseButtons>,
    mouse: Res<ButtonInput<MouseButton>>,
    inputs: Res<crate::input::Inputs>,
    orbit: Res<crate::input::controls::Orbit>,
    camera: Option<Res<crate::camera::GameCamera>>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    targeting: Res<crate::input::aim::AbilityTargeting>,
    mut resets: MessageReader<ResetCursor>,
) {
    // `CanPerformPlaceableAction` (0x006A8860) rewrites the hovered placeable's label texts as the pointer asks, which nothing
    // else watches: it is not a change of the world.
    let w = &mut world.bypass_change_detection().0;
    // What the mode gives `GUISystem::SetCursor` (None: nothing this frame).
    if !matches!(
        w.interface.game_mode,
        GameMode::Dialog | GameMode::Cutscene | GameMode::Movie
    ) {
        // Left: the next of these modes entered seeds its own.
        idle.mode = None;
    }
    let request: Option<Request> = if w.interface.game_mode.is_explore_or_combat() {
        // Explore and combat choose the cursor by what is under it (0x0070F600, `GameModeCombat` inheriting it).
        let panning = (mouse.pressed(MouseButton::Middle)
            && camera.as_ref().is_some_and(|c| c.is_on() && c.is_tactical_view()))
        .then(|| camera.as_ref().is_some_and(|c| c.grabbing()));
        let object = matches!(*under, UnderCursor::Object(_));
        Some(
            match early(panning, over.over, object, targeting.is_in_targeting_mode()) {
                Early::Name(name) => Request::Name(name.to_owned()),
                Early::Interface => Request::Interface,
                Early::Pick => Request::Name(if let Some(aim) = targeting.aim.as_ref() {
                    let portrait = over.targeted_player.filter(|id| w.get(*id).is_some());
                    crate::input::aim::cursor_name(w, aim, &under, portrait, mouse.pressed(buttons.select))
                } else if mouse.pressed(buttons.select) {
                    "standard_pressed".to_owned()
                } else {
                    match *under {
                        UnderCursor::Object(id) => {
                            let secondary = inputs.is_down(crate::input::NumberedInput::ShowSecondaryInteraction);
                            let dialog = paragon_core::conversation::conversation_resref(w, id).is_some();
                            let name = object_cursor(w, &install.0, id, secondary, dialog);
                            if name != STANDARD && mouse.pressed(buttons.act) {
                                format!("{name}_pressed")
                            } else {
                                name
                            }
                        }
                        UnderCursor::Ground { walkable: true, .. } => {
                            if orbit.armed() {
                                "standard_pressed".to_owned()
                            } else {
                                STANDARD.to_owned()
                            }
                        }
                        _ => "invalid_move".to_owned(),
                    }
                }),
            },
        )
    } else if matches!(
        w.interface.game_mode,
        GameMode::Dialog | GameMode::Cutscene | GameMode::Movie
    ) {
        // 0x0068CD50: the idle cursor, set directly.
        // The point is `Input::AxisPair(CursorPosition)` (0x00892670, input 0x2B at 0x006948B0), through the groups' gate.
        let at = inputs.axis_pair(crate::input::NumberedInput::CursorPosition);
        if idle.mode != Some(w.interface.game_mode) {
            idle.enter(w.interface.game_mode, at);
        }
        idle.step(at, time.delta_secs())
            .map(|name| Request::Name(name.to_owned()))
    } else {
        // `GameMode::UpdateCursorShape` (0x00694800), the other modes': the empty name.
        Some(Request::Interface)
    };
    // The movies' `SetCursorMessage`s (0x00523940 -> `SetCursor`) were handled as they were sent, before the mode's own ask.
    let asked = std::mem::take(&mut over.asked).into_iter().map(|name| {
        if name.is_empty() {
            Request::Interface
        } else {
            Request::Name(name)
        }
    });
    // The look target cleared before the mode's ask (`ClearCursorLookTarget` 0x0070BF00, from the explore mode's update, enter and leave).
    let reset = resets.read().map(|_| Request::Name(STANDARD.to_owned()));
    // The platform's +0x9C: the pointer is in the window's client area (set on its WM_SETCURSOR over the client,
    // 0x00414AA4, cleared on WM_MOUSELEAVE, 0x00414FC6). Its +0x5E: the orbit holds the cursor (0x00414630).
    let in_client = windows.iter().any(|(_, window)| window.cursor_position().is_some());
    let held = camera.as_ref().is_some_and(|c| c.cursor_held);
    for request in reset.chain(asked).chain(request) {
        let name = match request {
            Request::Name(name) => set_cursor(&name, &over.cursor).to_owned(),
            Request::Interface => set_cursor("", &over.cursor).to_owned(),
        };
        let Some(image) = cursors.set_cursor_by_name(&name, in_client, held) else {
            continue;
        };
        debug!("cursor {name}");
        for (window, _) in &windows {
            commands
                .entity(window)
                .insert(CursorIcon::Custom(CustomCursor::Image(image.clone())));
        }
    }
}

/// 0x0070CDA0's name for an object under the cursor: a creature's by the click's kind, an interactive placeable's by its
/// action's row of `placeable_interactions`, else "standard" (the "_pressed" is the caller's).
fn object_cursor(
    w: &mut paragon_core::World,
    install: &daolib_sys::Index,
    id: u32,
    secondary: bool,
    has_dialog: bool,
) -> String {
    let Some(o) = w.get(id) else {
        return STANDARD.to_owned();
    };
    match o.kind {
        paragon_core::ObjectType::Creature => {
            // The kind the click would carry out: the secondary's (0x0070CC50) with Shift held, else the primary's (0x0070CAD0).
            let host = crate::input::controls::ClickHost::new(install, if has_dialog { vec![id] } else { Vec::new() });
            let kind = if secondary {
                paragon_core::get_secondary_action_kind(w, &host, id)
            } else {
                paragon_core::get_primary_action_kind(w, &host, id)
            };
            // 0x0070CDA0's creature half, core's `creature_cursor_name`.
            let data = crate::scripting::install_data::InstallData::new(install, None);
            paragon_core::creature_cursor_name(w, Some(&data as &dyn paragon_core::Data), id, kind).to_owned()
        }
        paragon_core::ObjectType::Placeable => {
            if o.state.get("interactive").copied().unwrap_or(1) == 0 {
                return STANDARD.to_owned();
            }
            let action = crate::world::interact::placeable_action_of(install, o, u8::from(secondary));
            // With the secondary key held the mode never asks (0x0070CDA0 reads the secondary action and takes the enabled column);
            // else the controlled creature's `CanPerformPlaceableAction` (0x006A8860), which also refreshes the labels.
            let data = crate::scripting::install_data::InstallData::new(install, None);
            let controlled = paragon_core::controlled(w);
            let enabled = secondary
                || paragon_core::can_perform_placeable_action(
                    w,
                    Some(&data as &dyn paragon_core::Data),
                    controlled,
                    id,
                    action,
                );
            let column = if enabled { "CursorID" } else { "Disabledcursorid" };
            install
                .table_cell("placeable_interactions.gda", action, column)
                .ok()
                .and_then(|c| c.text().map(str::to_owned))
                .unwrap_or_default()
        }
        _ => STANDARD.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &str) -> String {
        v.to_owned()
    }

    /// Two loaded cursors, told apart by their hotspots: "standard" (1, 1) and "hand" (2, 2).
    fn two_cursors() -> Cursors {
        let mut cursors = Cursors::default();
        for (name, spot) in [(STANDARD, 1), ("hand", 2)] {
            cursors.by_name.insert(
                s(name),
                CustomCursorImage {
                    hotspot: (spot, spot),
                    ..default()
                },
            );
        }
        cursors
    }

    /// The hotspot of the cursor `SetCursorByName` sets for `name` in the client area with the cursor free; None for none.
    fn set(cursors: &mut Cursors, name: &str) -> Option<(u16, u16)> {
        cursors.set_cursor_by_name(name, true, false).map(|c| c.hotspot)
    }

    /// 0x00415490: with the pointer outside the client area (+0x9C clear, 0x004154C3) nothing is set and the last cursor
    /// stays, so setting it again inside is still passed over.
    #[test]
    fn set_cursor_by_name_0x00415490_sets_nothing_outside_the_client_area() {
        let mut cursors = two_cursors();
        assert_eq!(set(&mut cursors, STANDARD), Some((1, 1)));
        assert!(cursors.set_cursor_by_name("hand", false, false).is_none());
        assert_eq!(set(&mut cursors, STANDARD), None);
        assert_eq!(set(&mut cursors, "hand"), Some((2, 2)));
    }

    /// 0x00415490: while the orbit holds the cursor (+0x5E, 0x004154D4) nothing is set and the last cursor stays.
    #[test]
    fn set_cursor_by_name_0x00415490_sets_nothing_while_the_orbit_holds_the_cursor() {
        let mut cursors = two_cursors();
        assert_eq!(set(&mut cursors, STANDARD), Some((1, 1)));
        assert!(cursors.set_cursor_by_name("hand", true, true).is_none());
        assert_eq!(set(&mut cursors, STANDARD), None);
        assert_eq!(set(&mut cursors, "hand"), Some((2, 2)));
    }

    /// 0x00415490 lower-cases the name (0x004C3970) before its lookup.
    #[test]
    fn set_cursor_by_name_0x00415490_matches_the_name_in_any_case() {
        let mut cursors = two_cursors();
        assert_eq!(set(&mut cursors, "STANDARD"), Some((1, 1)));
        assert_eq!(set(&mut cursors, "HaNd"), Some((2, 2)));
    }

    /// 0x00415490 puts ".cur" (0x00AE0218) on only a name whose last four characters differ from it (0x004C0E80), so a
    /// name given with it, in any case, finds the same cursor.
    #[test]
    fn set_cursor_by_name_0x00415490_takes_a_name_ending_in_cur_as_it_is() {
        let mut cursors = two_cursors();
        assert_eq!(set(&mut cursors, &format!("hand{CUR}")), Some((2, 2)));
        assert_eq!(set(&mut cursors, "Standard.CUR"), Some((1, 1)));
        assert_eq!(set(&mut cursors, &format!("hand{CUR}{CUR}")), None);
    }

    /// 0x00415490: a name not loaded finds the map's null default (0x006003E0, +0x28 zeroed at 0x00416964): nothing set,
    /// the last cursor kept.
    #[test]
    fn set_cursor_by_name_0x00415490_passes_over_a_name_with_no_cursor() {
        let mut cursors = two_cursors();
        assert_eq!(set(&mut cursors, "hand"), Some((2, 2)));
        assert_eq!(set(&mut cursors, "invalid_move"), None);
        assert_eq!(set(&mut cursors, ""), None);
        assert_eq!(set(&mut cursors, "hand"), None);
    }

    /// 0x00415490 compares the cursor found with the last set (+0x90, 0x00415546), not the names: the same cursor written
    /// otherwise is passed over.
    #[test]
    fn set_cursor_by_name_0x00415490_passes_over_the_cursor_last_set() {
        let mut cursors = two_cursors();
        assert_eq!(set(&mut cursors, "hand"), Some((2, 2)));
        assert_eq!(set(&mut cursors, "hand"), None);
        assert_eq!(set(&mut cursors, "HAND"), None);
        assert_eq!(set(&mut cursors, "Hand.cur"), None);
    }

    /// 0x00415490 sets a loaded cursor differing from the last (0x0041554F) and remembers it (0x00415555).
    #[test]
    fn set_cursor_by_name_0x00415490_sets_and_remembers_a_different_cursor() {
        let mut cursors = two_cursors();
        assert_eq!(set(&mut cursors, "hand"), Some((2, 2)));
        assert_eq!(set(&mut cursors, STANDARD), Some((1, 1)));
        assert_eq!(set(&mut cursors, "hand"), Some((2, 2)));
        assert_eq!(set(&mut cursors, "hand"), None);
    }

    /// No cursor is set at first (+0x90 zeroed at 0x00416969): the first set of any loaded cursor applies.
    #[test]
    fn set_cursor_by_name_0x00415490_applies_the_first_cursor() {
        assert_eq!(set(&mut two_cursors(), STANDARD), Some((1, 1)));
        assert_eq!(set(&mut two_cursors(), "hand"), Some((2, 2)));
    }

    /// `GUISystem::SetCursor` 0x00523960 into 0x00415490: the empty name is the interface's cursor, set as that name; an
    /// interface cursor left empty reaches the set as the empty name, which no cursor has.
    #[test]
    fn set_cursor_by_name_0x00415490_sets_the_interface_cursor_for_the_empty_name() {
        let mut cursors = two_cursors();
        assert_eq!(set(&mut cursors, set_cursor("", "Hand")), Some((2, 2)));
        assert_eq!(set(&mut cursors, set_cursor("", "")), None);
        assert_eq!(set(&mut cursors, set_cursor("", STANDARD)), Some((1, 1)));
    }

    /// `GUISystem::SetCursor` 0x00523960 hands a name that is not empty to the platform's set as it was given (0x005239A6):
    /// its case and its spaces kept, whatever the interface's own cursor is.
    #[test]
    fn set_cursor_0x00523960_passes_a_name_unchanged() {
        assert_eq!(set_cursor("Hand2", "ibeam"), "Hand2");
        assert_eq!(set_cursor("pickup_pressed", STANDARD), "pickup_pressed");
        assert_eq!(set_cursor(" ", "ibeam"), " ");
        assert_eq!(set_cursor("standard", "Hand"), "standard");
    }

    /// `GUISystem::SetCursor` 0x00523960: the empty name (0x00ADEF14) is replaced by the interface's own cursor, +0x104
    /// (0x00523988), whatever that holds.
    #[test]
    fn set_cursor_0x00523960_gives_the_empty_name_the_interfaces_cursor() {
        assert_eq!(set_cursor("", "Hand"), "Hand");
        assert_eq!(set_cursor("", "ibeam"), "ibeam");
        assert_eq!(set_cursor("", STANDARD), STANDARD);
    }

    /// `GUISystem::SetCursor` 0x00523960 passes the interface's cursor as it is: when a movie's `SetCursor` (0x0051C420) left
    /// it empty, the platform is given the empty name, not "standard".
    #[test]
    fn set_cursor_0x00523960_passes_an_empty_interface_cursor_as_empty() {
        assert_eq!(set_cursor("", ""), "");
        // The interface's default as `ScaleformManager::Update` makes it from a topmost movie that asked for the empty name.
        let interface = interface_default(true, None, Some(s("")), false, s(STANDARD));
        assert_eq!(set_cursor("", &interface), "");
    }

    /// `GUISystem::SetDefaultCursorName` 0x005239B0 copies the name it is given whole into +0x104, over whatever was there:
    /// the next empty name `GUISystem::SetCursor` 0x00523960 is given hands on exactly that name.
    #[test]
    fn set_default_cursor_name_0x005239b0_replaces_the_interface_cursor_whole() {
        let mut over = crate::ui::hud::PointerOverGui::default();
        for name in ["Hand", "ibeam", " Hand2 ", STANDARD] {
            let kept = std::mem::take(&mut over.cursor);
            over.cursor = interface_default(true, None, Some(s(name)), false, kept);
            assert_eq!(set_cursor("", &over.cursor), name);
        }
    }

    /// `GUISystem::SetDefaultCursorName` 0x005239B0 stores an empty name as it is, with no fall back to "standard": the
    /// empty name `GUISystem::SetCursor` 0x00523960 is given then hands on the empty name.
    #[test]
    fn set_default_cursor_name_0x005239b0_stores_an_empty_name_as_empty() {
        let mut over = crate::ui::hud::PointerOverGui::default();
        let kept = std::mem::take(&mut over.cursor);
        over.cursor = interface_default(true, None, Some(s("")), false, kept);
        assert_eq!(over.cursor, "");
        assert_eq!(set_cursor("", &over.cursor), "");
    }

    /// `GUISystem`'s constructor makes +0x104 "standard" (0x00524379): before the interface sets one, the empty name sets
    /// "standard".
    #[test]
    fn set_cursor_0x00523960_gives_standard_before_the_interface_sets_its_cursor() {
        let over = crate::ui::hud::PointerOverGui::default();
        assert_eq!(over.cursor, STANDARD);
        assert_eq!(set_cursor("", &over.cursor), "standard");
    }

    /// While dragging, the interface's default is "hand2" (`interface_default`), and the empty name is given it through
    /// `GUISystem::SetCursor` 0x00523960; a name asked for is not.
    #[test]
    fn set_cursor_0x00523960_takes_the_dragging_hand_only_for_the_empty_name() {
        let interface = interface_default(true, None, Some(s("ibeam")), true, s(STANDARD));
        assert_eq!(set_cursor("", &interface), "hand2");
        assert_eq!(set_cursor("invalid_move", &interface), "invalid_move");
    }

    /// A movie's own rollover cursor (the quickbar's hand) is what the pointer shows over it: the explore mode asks for the
    /// interface's default there (0x0070F600), and `ScaleformManager::Update` (0x00516760) makes that default the topmost
    /// movie's cursor, the capture movie's while a button is held, and "standard" where no movie is under the pointer.
    #[test]
    fn a_movies_rollover_cursor_shows_over_the_interface_and_nowhere_else() {
        assert_eq!(early(None, true, false, false), Early::Interface);
        let hand = || Some(s("Hand"));
        assert_eq!(interface_default(true, None, hand(), false, s("standard")), "Hand");
        // The pointer left every movie: the movie's last request is no longer shown.
        assert_eq!(interface_default(false, None, None, false, s("Hand")), "standard");
        // A press taken by a movie keeps that movie's cursor wherever the pointer goes, and over the topmost one.
        assert_eq!(
            interface_default(true, Some(s("panning_h")), hand(), false, s("standard")),
            "panning_h"
        );
        assert_eq!(
            interface_default(false, Some(s("panning_h")), None, false, s("standard")),
            "panning_h"
        );
        // Under the pointer, with no movie of a hit list to ask: the last default stays.
        assert_eq!(interface_default(true, None, None, false, s("ibeam")), "ibeam");
    }

    /// While the interface drags something, every default it is given is the closed hand (`DragonAgeGUISystem`
    /// 0x0060BBC0).
    #[test]
    fn a_drag_in_the_interface_shows_the_closed_hand() {
        assert_eq!(
            interface_default(true, None, Some(s("Hand")), true, s("standard")),
            "hand2"
        );
        assert_eq!(interface_default(false, None, None, true, s("standard")), "hand2");
    }

    /// What outranks the interface's cursor in the explore mode: the middle button's pan, then an ability being aimed; and
    /// a cursor object (a party member under a portrait) sends the choice to the object's own cursor, not the movie's.
    #[test]
    fn the_pan_the_aim_and_a_portrait_outrank_the_interface_cursor() {
        assert_eq!(early(Some(true), true, false, true), Early::Name("panning"));
        assert_eq!(early(Some(false), false, false, false), Early::Name("panning1"));
        assert_eq!(early(None, true, false, true), Early::Name("standard_targeting"));
        assert_eq!(early(None, true, true, false), Early::Pick);
        assert_eq!(early(None, false, false, false), Early::Pick);
    }

    /// A conversation hides the cursor when it has not moved for three seconds, and shows it on the next move
    /// (`GameMode::UpdateIdleCursor` 0x00694880).
    #[test]
    fn a_still_pointer_in_a_conversation_is_hidden_after_three_seconds() {
        let mut idle = Idle::default();
        assert_eq!(idle.step((5, 5), 0.1), Some("standard"));
        assert_eq!(idle.step((5, 5), 1.0), None);
        assert_eq!(idle.step((5, 5), 1.0), None);
        assert_eq!(idle.step((5, 5), 1.5), Some("hidden_cursor"));
        assert_eq!(idle.step((6, 5), 0.1), Some("standard"));
        assert_eq!(idle.step((6, 5), 0.1), None);
        // A mode entered with the pointer still hides it on its first frame (0x0069490E).
        let at = idle.at.unwrap();
        idle.enter(GameMode::Dialog, at);
        assert_eq!(idle.step(at, 1.0), Some("hidden_cursor"));
    }

    /// A 2 x 2 8-bit cursor file: palette black and white, the top-left pixel masked, hotspot (1, 0).
    fn two_by_two_cur() -> Vec<u8> {
        let mut b = vec![0u8, 0, 2, 0, 1, 0];
        // The entry: 2 x 2, 0 colours, hotspot 1, 0, size, offset 22.
        b.extend([2, 2, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 22, 0, 0, 0]);
        // BITMAPINFOHEADER: 40, 2 wide, 4 high (two of colour), 1 plane, 8 bits, no compression, 2 colours used.
        let mut header = vec![0u8; 40];
        header[0] = 40;
        header[4] = 2;
        header[8] = 4;
        header[12] = 1;
        header[14] = 8;
        header[32] = 2;
        b.extend(header);
        b.extend([0, 0, 0, 0, 255, 255, 255, 0]);
        // The colours, bottom row first (white, black), then the top (black, white); rows padded to 4 bytes.
        b.extend([1, 0, 0, 0, 0, 1, 0, 0]);
        // The mask, bottom row first (none), then the top (the first pixel).
        b.extend([0, 0, 0, 0, 0x80, 0, 0, 0]);
        b
    }

    /// A 2 x 2 8-bit cursor: palette black and white, the top-left pixel masked, hotspot (1, 0).
    #[test]
    fn an_eight_bit_cursor_reads_its_mask_hotspot_and_rows_bottom_up() {
        let (rgba, size, hotspot) = read_cur(&two_by_two_cur()).unwrap();
        assert_eq!(size, (2, 2));
        assert_eq!(hotspot, (1, 0));
        assert_eq!(&rgba[0..4], &[0, 0, 0, 0]);
        assert_eq!(&rgba[4..8], &[255, 255, 255, 255]);
        assert_eq!(&rgba[8..12], &[255, 255, 255, 255]);
        assert_eq!(&rgba[12..16], &[0, 0, 0, 255]);
    }

    /// `CreateMainWindow` (0x00416760) loads the cursor set (`LoadCursors` 0x004158C0, at 0x004168B5) as the window is
    /// made, at start-up: before any frame's update, the install's cursors are in the map by their lower-case names, and
    /// a name whose file is missing is left out.
    #[test]
    fn the_cursors_are_loaded_at_start_up() {
        let game = std::env::temp_dir().join(format!("paragon-cursor-test-{}", std::process::id()));
        let folder = game.join("packages").join("core").join("data").join("cursors");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("standard.cur"), two_by_two_cur()).unwrap();
        std::fs::write(folder.join("target_creatureLock.cur"), two_by_two_cur()).unwrap();
        let mut app = App::new();
        app.init_resource::<Assets<Image>>()
            .insert_resource(crate::world::level::GameDir(game.clone()))
            .add_plugins(CursorPlugin);
        assert!(app.world().resource::<Cursors>().by_name.is_empty());
        app.world_mut().run_schedule(Startup);
        let cursors = app.world().resource::<Cursors>();
        let _ = std::fs::remove_dir_all(&game);
        let mut names: Vec<&str> = cursors.by_name.keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(names, ["standard", "target_creaturelock"]);
        assert_eq!(cursors.by_name["standard"].hotspot, (1, 0));
    }

    /// The install's own, where this machine has it: every name loads, 32 x 32.
    #[test]
    fn the_install_cursors_read() {
        let game = std::env::var("PARAGON_GAME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| {
                std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins")
            });
        let folder = game.join("packages").join("core").join("data").join("cursors");
        if !folder.exists() {
            return;
        }
        for name in NAMES {
            let b = std::fs::read(folder.join(format!("{name}.cur"))).unwrap();
            let (_, size, _) = read_cur(&b).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(size, (32, 32), "{name}");
        }
    }
}
