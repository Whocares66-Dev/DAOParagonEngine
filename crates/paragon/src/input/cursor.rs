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
//!   3. The select button held (input 0x4B `Pre_Selection`, bound to button 0xC at 0x006E6344): "standard_pressed",
//!      before the aim is asked (the aim's groups do not let the input through, input/tables.rs).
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
use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::{CursorIcon, CustomCursor, CustomCursorImage, PrimaryWindow};
use paragon_core::input::cursor::{Early, Idle, ModeCursor, Picked, early, explore_pick, update_cursor_shape};
use paragon_core::input::cursor::{STANDARD, set_cursor};
use std::collections::HashMap;

/// The names `LoadCursors` (0x004158C0) loads, in its order (the strings at 0x00AE0744 down to 0x00AE0238, each
/// with its ".cur", which the map's names leave off).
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

/// What `GUISystem::SetCursor` (0x00523960) is given: a name, or the empty name, which is the interface's default cursor.
#[derive(Debug, PartialEq, Eq)]
enum Request {
    Name(String),
    Interface,
}

/// What the cursor's choice reads of the app and sets on the window, and the idle cursor it keeps between its runs.
#[derive(SystemParam)]
struct ChooseFrame<'w, 's> {
    commands: Commands<'w, 's>,
    cursors: ResMut<'w, Cursors>,
    windows: Query<'w, 's, (Entity, &'static Window), With<PrimaryWindow>>,
    time: Res<'w, Time>,
    idle: Local<'s, Idle>,
    under: Res<'w, UnderCursor>,
    over: ResMut<'w, crate::ui::hud::PointerOverGui>,
    buttons: Res<'w, crate::input::controls::MouseButtons>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    inputs: Res<'w, crate::input::Inputs>,
    camera: Option<Res<'w, crate::camera::GameCamera>>,
    install: Res<'w, crate::world::level::Install>,
    resets: MessageReader<'w, 's, ResetCursor>,
    switches: MessageReader<'w, 's, StateTransitionEvent<paragon_core::gui::GameMode>>,
}

/// What the explore and combat modes' choice (0x0070F600) reads of the inputs and the pointer, taken before it runs over
/// the rules.
struct PickInputs {
    under: UnderCursor,
    over_gui: bool,
    portrait: Option<u32>,
    panning: Option<bool>,
    selecting: bool,
    pressed: bool,
    secondary: bool,
    act_down: bool,
}

/// The frame's cursor (0x0070F600) set on the window when it changes (0x00415490 sets it only then too). Exclusive: the
/// hovered placeable's labels the choice rewrites are the rules' objects' own.
fn choose(world: &mut World, frame: &mut SystemState<ChooseFrame>) {
    if !crate::scripting::rules::has_rules(world) {
        return;
    }
    // What the mode gives `GUISystem::SetCursor` (None: nothing this frame).
    let shape = update_cursor_shape(crate::scripting::rules::rules(world).game_mode_controller.mode());
    let (inputs, idle_request, install) = {
        let Ok(mut f) = frame.get_mut(world) else {
            return;
        };
        // Each mode entered seeds its idle cursor (`GameMode::Enter` 0x00694AE0: 0x00694BD6 to 0x00694C08), the pointer
        // where it is then (`Input::AxisPair(CursorPosition)`, 0x00694C02): for each switch into a mode published since the
        // last frame (`GameMode::has_enter`, crate::modes). Every message is read, so none is seen again.
        let entered = f
            .switches
            .read()
            .filter(|switch| switch.entered.is_some_and(paragon_core::gui::GameMode::has_enter))
            .count();
        // The point is `Input::AxisPair(CursorPosition)` (0x00892670, input 0x2B at 0x006948B0), through the groups' gate.
        let at = f
            .inputs
            .axis_pair(paragon_core::input::tables::NumberedInput::CursorPosition);
        if entered > 0 {
            f.idle.enter(at);
        }
        // 0x0068CD50: the idle cursor, set directly. Each mode entered seeded its own (`GameMode::Enter` 0x00694AE0, above).
        let dt = f.time.delta_secs();
        let idle_request = if shape == ModeCursor::Idle {
            f.idle.step(at, dt).map(|name| Request::Name(name.to_owned()))
        } else {
            None
        };
        // The function's three buttons are numbered inputs, read through the groups' gate (`Input::IsDown` 0x00892340).
        use paragon_core::input::tables::NumberedInput;
        let inputs = PickInputs {
            under: *f.under,
            over_gui: f.over.over,
            portrait: f.over.targeted_player,
            panning: panning(&f.inputs, f.camera.as_deref()),
            // 0x0070F7CA: the select button's test comes before the aim's.
            selecting: f.inputs.is_down(NumberedInput::PreSelection),
            // 0x4A `Pre_PerformAbility`, which the groups let through over a valid target alone.
            pressed: f.inputs.is_down(NumberedInput::PrePerformAbility),
            secondary: f.inputs.is_down(NumberedInput::ShowSecondaryInteraction),
            act_down: f.mouse.pressed(f.buttons.act),
        };
        (inputs, idle_request, f.install.0.clone())
    };
    // `CanPerformPlaceableAction` (0x006A8860) rewrites the hovered placeable's label texts as the pointer asks, which nothing
    // else watches: it is not a change of the world.
    let (ended, request) = crate::scripting::rules::with_rules_unmarked(world, |w| {
        // An aim ended since the last frame (`EndTargeting` 0x007113F0) set "standard" then, before this frame's ask.
        let ended = w.input.aim.take_ended_cursor();
        let aim = w.input.aim.aim().cloned();
        let request: Option<Request> = if shape == ModeCursor::Pick {
            // Explore and combat choose the cursor by what is under it (0x0070F600, `GameModeCombat` inheriting it).
            let object = matches!(inputs.under, UnderCursor::Object(_));
            match early(inputs.panning, inputs.over_gui, object, aim.is_some()) {
                Early::Name(name) => Some(Request::Name(name.to_owned())),
                Early::Interface => Some(Request::Interface),
                Early::Pick => {
                    if let Some(aim) = aim.as_ref().filter(|_| !inputs.selecting) {
                        let portrait = inputs.portrait.filter(|id| w.get(*id).is_some());
                        let name = crate::input::aim::cursor_name(w, aim, &inputs.under, portrait, inputs.pressed);
                        Some(Request::Name(name))
                    } else {
                        let object = match inputs.under {
                            UnderCursor::Object(id) => Some((id, w.get(id).is_some())),
                            _ => None,
                        };
                        let walkable = matches!(inputs.under, UnderCursor::Ground { walkable: true, .. });
                        match explore_pick(inputs.selecting, object, walkable, w.input.explore.move_armed()) {
                            Picked::Name(name) => Some(Request::Name(name.to_owned())),
                            Picked::Object(id) => {
                                let dialog = paragon_core::conversation::asking::conversation_resref(w, id).is_some();
                                // The creature's conversation byte (+0x860) the click's kind asks for.
                                let talkers = if dialog { vec![id] } else { Vec::new() };
                                let host = crate::input::controls::ClickHost::new(&install, talkers);
                                // 0x0070CDA0, core's `get_object_cursor_name`.
                                Some(Request::Name(
                                    paragon_core::gui::explore_actions::get_object_cursor_name(
                                        w,
                                        &host,
                                        id,
                                        inputs.secondary,
                                        inputs.act_down,
                                    ),
                                ))
                            }
                            Picked::Nothing => None,
                        }
                    }
                }
            }
        } else if shape == ModeCursor::Idle {
            idle_request
        } else {
            // `GameMode::UpdateCursorShape` (0x00694800), the other modes': the empty name.
            Some(Request::Interface)
        };
        (ended, request)
    });
    let Ok(mut f) = frame.get_mut(world) else {
        return;
    };
    // The movies' `SetCursorMessage`s (0x00523940 -> `SetCursor`) were handled as they were sent, before the mode's own ask.
    let asked = std::mem::take(&mut f.over.asked).into_iter().map(|name| {
        if name.is_empty() {
            Request::Interface
        } else {
            Request::Name(name)
        }
    });
    // The look target cleared before the mode's ask (`ClearCursorLookTarget` 0x0070BF00, from the explore mode's update, enter and leave).
    let reset: Vec<Request> = ended
        .into_iter()
        .chain(f.resets.read().map(|_| STANDARD))
        .map(|name| Request::Name(name.to_owned()))
        .collect();
    // The platform's +0x9C: the pointer is in the window's client area (set on its WM_SETCURSOR over the client,
    // 0x00414AA4, cleared on WM_MOUSELEAVE, 0x00414FC6). Its +0x5E: the orbit holds the cursor (0x00414630).
    let in_client = f.windows.iter().any(|(_, window)| window.cursor_position().is_some());
    let held = f.camera.as_ref().is_some_and(|c| c.cursor_held);
    for request in reset.into_iter().chain(asked).chain(request) {
        let name = match request {
            Request::Name(name) => set_cursor(&name, &f.over.cursor).to_owned(),
            Request::Interface => set_cursor("", &f.over.cursor).to_owned(),
        };
        let Some(image) = f.cursors.set_cursor_by_name(&name, in_client, held) else {
            continue;
        };
        debug!("cursor {name}");
        for (window, _) in &f.windows {
            f.commands
                .entity(window)
                .insert(CursorIcon::Custom(CustomCursor::Image(image.clone())));
        }
    }
    frame.apply(world);
}

/// 0x0070F600's pan test: input 0x10 `CameraPanMode` down (the pan's button, through the groups' gate, 0x0070F651) with the
/// tactical camera (slot 0x44), and whether its grab is under way (slot 0x48); none when the pan's branch is not taken.
pub(crate) fn panning(inputs: &crate::input::Inputs, camera: Option<&crate::camera::GameCamera>) -> Option<bool> {
    let down = inputs.is_down(paragon_core::input::tables::NumberedInput::CameraPanMode);
    (down && camera.is_some_and(|c| c.is_on() && c.is_tactical_view())).then(|| camera.is_some_and(|c| c.grabbing()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::input::cursor::interface_default;

    fn s(v: &str) -> String {
        v.to_owned()
    }

    // The fixture of core's `input::cursor` tests, for the files written here.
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

    /// An app whose game folder holds `files` (name, bytes) in the cursors folder, its start-up run: the cursors loaded.
    fn loaded_from(tag: &str, files: &[(&str, Vec<u8>)]) -> App {
        let game = std::env::temp_dir().join(format!("paragon-cursor-{tag}-{}", std::process::id()));
        let folder = game.join("packages").join("core").join("data").join("cursors");
        std::fs::create_dir_all(&folder).unwrap();
        for (name, bytes) in files {
            std::fs::write(folder.join(name), bytes).unwrap();
        }
        let mut app = App::new();
        app.init_resource::<Assets<Image>>()
            .insert_resource(crate::world::level::GameDir(game.clone()))
            .add_plugins(CursorPlugin);
        app.world_mut().run_schedule(Startup);
        let _ = std::fs::remove_dir_all(&game);
        app
    }

    /// 0x00415740 reads the file from the alias `CURSORS:` (0x00AE0224, packages/core/data/cursors): a file of a
    /// cursor's name elsewhere in the game folder is not loaded.
    #[test]
    fn load_cursor_file_0x00415740_reads_from_the_cursors_folder() {
        let game = std::env::temp_dir().join(format!("paragon-cursor-folder-{}", std::process::id()));
        let data = game.join("packages").join("core").join("data");
        std::fs::create_dir_all(data.join("cursors")).unwrap();
        std::fs::write(data.join("hand.cur"), two_by_two_cur()).unwrap();
        std::fs::write(game.join("standard.cur"), two_by_two_cur()).unwrap();
        std::fs::write(data.join("cursors").join("attack.cur"), two_by_two_cur()).unwrap();
        let mut app = App::new();
        app.init_resource::<Assets<Image>>()
            .insert_resource(crate::world::level::GameDir(game.clone()))
            .add_plugins(CursorPlugin);
        app.world_mut().run_schedule(Startup);
        let _ = std::fs::remove_dir_all(&game);
        let names: Vec<&str> = app
            .world()
            .resource::<Cursors>()
            .by_name
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(names, ["attack"]);
    }

    /// 0x00415740 loads with `LoadImageW(.., IMAGE_CURSOR, 0, 0, LR_LOADFROMFILE)` (0x00415827): the cursor is the file's
    /// own size, 2 x 2 here, with the file's own hotspot (1, 0).
    #[test]
    fn load_cursor_file_0x00415740_keeps_the_files_size_and_hotspot() {
        let app = loaded_from("size", &[("standard.cur", two_by_two_cur())]);
        let cursor = &app.world().resource::<Cursors>().by_name[STANDARD];
        assert_eq!(cursor.hotspot, (1, 0));
        let image = app.world().resource::<Assets<Image>>().get(&cursor.handle).unwrap();
        assert_eq!((image.width(), image.height()), (2, 2));
    }

    /// 0x00415740 puts the cursor in the map under the name lower-cased (0x004C3970 at 0x0041584D, insert at
    /// 0x00415863), so `SetCursorByName` 0x00415490 finds it by the name in any case.
    #[test]
    fn load_cursor_file_0x00415740_maps_the_cursor_by_its_lower_case_name() {
        let mut app = loaded_from("case", &[("target_creatureLock.cur", two_by_two_cur())]);
        let mut cursors = app.world_mut().remove_resource::<Cursors>().unwrap();
        assert!(cursors.by_name.contains_key("target_creaturelock"));
        assert_eq!(set(&mut cursors, "TARGET_CREATURELOCK"), Some((1, 0)));
    }

    /// 0x00415740: a file `LoadImageW` cannot read gives a null handle (0x0041583A), which `SetCursorByName` 0x00415490
    /// passes over, keeping the last cursor; the other names still load.
    #[test]
    fn load_cursor_file_0x00415740_leaves_an_unreadable_file_without_a_cursor() {
        let mut app = loaded_from(
            "bad",
            &[("standard.cur", two_by_two_cur()), ("hand.cur", vec![1, 2, 3, 4])],
        );
        let mut cursors = app.world_mut().remove_resource::<Cursors>().unwrap();
        assert_eq!(set(&mut cursors, STANDARD), Some((1, 0)));
        assert_eq!(set(&mut cursors, "hand"), None);
        assert_eq!(set(&mut cursors, "attack"), None);
        assert_eq!(set(&mut cursors, STANDARD), None);
    }

    /// The 69 file names 0x004158C0 gives 0x00415740, as the exe spells them, in its order: the strings pushed from
    /// 0x00AE0744 (at 0x004158ED) down to 0x00AE0238 (at 0x00416707).
    const EXE_FILES: [&str; 69] = [
        "area_transition.cur",
        "area_transition_pressed.cur",
        "attack.cur",
        "attack_pressed.cur",
        "chest.cur",
        "chest_pressed.cur",
        "close.cur",
        "close_pressed.cur",
        "converse.cur",
        "converse_pressed.cur",
        "destroy.cur",
        "destroy_pressed.cur",
        "dialog.cur",
        "dialog_pressed.cur",
        "disabled_unlock.cur",
        "disabled_unlock_pressed.cur",
        "disarm.cur",
        "disarm_pressed.cur",
        "door.cur",
        "door_pressed.cur",
        "dragging.cur",
        "examine.cur",
        "examine_pressed.cur",
        "flip_cover.cur",
        "flip_cover_pressed.cur",
        "hand.cur",
        "hand2.cur",
        "ibeam.cur",
        "ibeam_pressed.cur",
        "invalid.cur",
        "invalid_pressed.cur",
        "invalid_move.cur",
        "open.cur",
        "open_inventory.cur",
        "open_inventory_pressed.cur",
        "open_pressed.cur",
        "panning.cur",
        "panning1.cur",
        "panning1_h.cur",
        "panning1_v.cur",
        "panning_h.cur",
        "panning_v.cur",
        "party_member.cur",
        "standard.cur",
        "standard_pressed.cur",
        "standard_targeting.cur",
        "standard_targeting_pressed.cur",
        "target_circle.cur",
        "target_circle_invalid.cur",
        "target_circle_pressed.cur",
        "target_cone.cur",
        "target_cone_invalid.cur",
        "target_cone_pressed.cur",
        "target_creature.cur",
        "target_creatureLock.cur",
        "target_creatureLock_pressed.cur",
        "target_creature_invalid.cur",
        "target_creature_pressed.cur",
        "target_inactive.cur",
        "target_pressed.cur",
        "topple.cur",
        "topple_pressed.cur",
        "trigger_trap.cur",
        "trigger_trap_pressed.cur",
        "unlock.cur",
        "unlock_pressed.cur",
        "use.cur",
        "use_pressed.cur",
        "hidden_cursor.cur",
    ];

    /// Every file of `LoadCursors`' list, readable, plus `extra`.
    fn every_cursor_file_and(extra: &[(&str, Vec<u8>)]) -> Vec<(String, Vec<u8>)> {
        let mut files: Vec<(String, Vec<u8>)> = EXE_FILES.iter().map(|n| (n.to_string(), two_by_two_cur())).collect();
        files.extend(extra.iter().map(|(n, b)| (n.to_string(), b.clone())));
        files
    }

    /// The sorted names of the cursors loaded at start-up from a cursors folder holding `files`.
    fn loaded_names(tag: &str, files: &[(String, Vec<u8>)]) -> Vec<String> {
        let files: Vec<(&str, Vec<u8>)> = files.iter().map(|(n, b)| (n.as_str(), b.clone())).collect();
        let app = loaded_from(tag, &files);
        let mut names: Vec<String> = app.world().resource::<Cursors>().by_name.keys().cloned().collect();
        names.sort_unstable();
        names
    }

    /// 0x004158C0 loads exactly its 69 names (0x00AE0744 down to 0x00AE0238), each through 0x00415740: a `.cur` in the
    /// folder that is not on the list is not loaded.
    #[test]
    fn load_cursors_0x004158c0_loads_exactly_its_list() {
        let files = every_cursor_file_and(&[("extra.cur", two_by_two_cur())]);
        let names = loaded_names("list", &files);
        let mut want: Vec<String> = EXE_FILES
            .iter()
            .map(|n| n.trim_end_matches(".cur").to_ascii_lowercase())
            .collect();
        want.sort_unstable();
        assert_eq!(names.len(), 69);
        assert_eq!(names, want);
    }

    /// 0x004158C0 calls 0x00415740 for each name whatever the last did: a missing file and an unreadable one leave only
    /// their own names out.
    #[test]
    fn load_cursors_0x004158c0_goes_on_past_a_file_that_fails() {
        let mut files = every_cursor_file_and(&[]);
        files.retain(|(n, _)| n != "dragging.cur");
        files[0].1 = vec![1, 2, 3];
        let names = loaded_names("fail", &files);
        assert_eq!(names.len(), 67);
        assert!(!names.iter().any(|n| n == "dragging" || n == "area_transition"));
        assert!(names.iter().any(|n| n == "area_transition_pressed"));
        assert!(names.iter().any(|n| n == "hidden_cursor"));
    }

    /// 0x004158C0's mixed-case names (target_creatureLock 0x00AE0354, target_creatureLock_pressed 0x00AE0334) go into
    /// the map lower-cased by 0x00415740, so `SetCursorByName` 0x00415490 finds them by any case.
    #[test]
    fn load_cursors_0x004158c0_maps_its_mixed_case_names_lower_cased() {
        let files: Vec<(&str, Vec<u8>)> = vec![
            ("target_creatureLock.cur", two_by_two_cur()),
            ("target_creatureLock_pressed.cur", two_by_two_cur()),
        ];
        let mut app = loaded_from("mixed", &files);
        let mut cursors = app.world_mut().remove_resource::<Cursors>().unwrap();
        let mut names: Vec<&str> = cursors.by_name.keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(names, ["target_creaturelock", "target_creaturelock_pressed"]);
        assert_eq!(set(&mut cursors, "target_creatureLock_pressed"), Some((1, 0)));
        assert_eq!(set(&mut cursors, "TARGET_CREATURELOCK"), Some((1, 0)));
    }
}
