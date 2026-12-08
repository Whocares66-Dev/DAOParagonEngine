//! The mouse cursor's shapes (#338), the game's own `.cur` files chosen as the exe chooses them, read in the GOG exe:
//!
//! - **The load** (`Eclipse::PlatformWin32::LoadCursors` 0x004158C0, from the platform's start-up 0x00416760): 69
//!   names, each loaded by 0x00415740 from the alias `CURSORS:` (packages/core/data/cursors) with
//!   `LoadImageW(.., IMAGE_CURSOR, 0, 0, LR_LOADFROMFILE)`, at the file's own size, into a map by name. The install's
//!   files are 32 x 32, 8 bits a pixel with an AND mask, each with its hotspot.
//! - **The set** (`PlatformWin32` slot 15, 0x00415490, reached through `GUISystem` slot 0x110, 0x00523960): the name
//!   given, ".cur" put on, its handle from the map, `SetCursor` only when it differs from the last; nothing while the
//!   orbit holds the cursor (+0x5E, camera.rs) or the pointer is outside the client area (+0x9C). An empty name is the
//!   interface's own cursor, `GUISystem` +0x104, which its constructor makes "standard" (0x00524379) and
//!   `ScaleformManager::Update` (0x00516760) writes each frame through slot 0x114 (`SetDefaultCursorName` 0x005239B0,
//!   `DragonAgeGUISystem`'s 0x0060BBC0): [`interface_default`].
//! - **The modes' own**: the base `GameMode::UpdateCursorShape` (0x00694800: the loading, GUI, character creation,
//!   party picker, fixed, fly-camera, dead and start-menu modes) asks for the empty name; a conversation, a cutscene
//!   and a movie (0x0068CD50) have the idle cursor ([`Idle`], 0x00694880).
//! - **The choice**, each frame (`GameModeExplore` slot 0x70, 0x0070F600, which `GameModeCombat` inherits), over what
//!   `UpdateCursor` (0x0070F270) left (controls.rs `UnderCursor`):
//!   1. The middle button held (input 0x10 `CameraPanMode`) with the camera controller's slot 0x44 true
//!      (`CameraControllerExplore` 0x0076EF50: its +0x20 is 1): "panning" when its slot 0x48 (0x0076EF60: its +0x70,
//!      +0x74 not both 0x80000000) is true, else "panning1".
//!   2. The pointer over the interface with no cursor object: "" (the interface's default cursor,
//!      [`interface_default`]: what the movie under the pointer asked for through its `SetCursor` fscommand), or
//!      "standard_targeting" while an ability is aimed. A portrait's party member is a cursor object, so it takes
//!      branch 4, not the movie's.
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
//!   EFFECT_FLAG_DISABLE_COMBAT, of the party's common effect flags, 0x0062FFC0, is set: `test bl, 4` at 0x0070CE4A), 3
//!   "converse" (or "examine" with the creature's byte +0xC94), 8 "chest", -1 "invalid" (unless the creature's +0x4F8),
//!   else "standard". A placeable (type byte 10) whose +0x42C (interactive) is set: `placeable_interactions`
//!   (table 100) at its action (slot 0x100: Action0, or Action1 with input 0x32 held), column `CursorID`, or
//!   `Disabledcursorid` where 0x006A8860 says the controlled creature cannot (only an Action0 of 3, Unlock: a placeable
//!   not needing its key (+0x5E4) whose lock is under 10000 (+0x5E0) with a creature that has ability 4020
//!   HIDDEN_ROGUE, else the key (+0x574's tag) in the creature's backpack, +0xBF0). Anything else "standard". Then, but
//!   for "standard", "_pressed" is put on while the act button is held (input 0x49 `Pre_PerformAction`, bound to button
//!   0xD at 0x006E6A38).
//!
//! Input 0x32 (`ShowSecondaryInteraction`) is Shift alone (bound at 0x006E6B6C, input/tables.rs). INFERRED (#169): the
//! the statue byte +0xC94 and the party byte +0x4F8 are read); 0x0071BEC0 taken as "has the ability" and
//! 0x007613A0 as "a backpack item of that tag"; the controller's +0x20 == 1 taken as the tactical view and the slot
//! 0x48 as the middle button's grab being under way (camera.rs); the hit list's topmost movie taken as the last of the
//! movies drawn that the pointer is over (`over`, ui/gui.rs), the capture as one holding a button; the interface's
//! `GUI.Dragging` (hand2) set from the interface's external drag (StartDraggingMessage 0x0060F3D0, ui/gui.rs).

use crate::input::controls::UnderCursor;
use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::{CursorIcon, CustomCursor, CustomCursorImage, PrimaryWindow};
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::input::InputState;
use paragon_core::input::cursor::{Early, Idle, ModeCursor, Picked, early, explore_pick, update_cursor_shape};
use paragon_core::input::cursor::{STANDARD, set_cursor};
use paragon_core::world::WorldState;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;
use std::collections::HashMap;

/// The names `LoadCursors` (0x004158C0) loads, in its order and as the exe spells them (the strings at 0x00AE0744,
/// pushed at 0x004158ED, down to 0x00AE0238, at 0x00416707; each with its ".cur", which the map's names leave off).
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

/// The loaded cursors by their lower-case names without the ".cur" (Windows' file names are not case-sensitive), and
/// the one last set (the platform's +0x90, the handle `SetCursor` was last given; none at first, 0x00416969).
#[derive(Resource, Default)]
struct Cursors {
    by_name: HashMap<String, CustomCursorImage>,
    current: String,
    lowercase: String,
}

/// The cursor files' extension, put on a name not already ending in it (the string at 0x00AE0218, compared with the
/// name's last four characters at 0x004154FB and appended at 0x0041552E).
const CUR: &str = ".cur";

impl Cursors {
    /// `Eclipse::PlatformWin32::SetCursorByName` 0x00415490 (`PlatformWin32` slot 15): nothing unless the pointer is in
    /// the window's client area (`in_client`, +0x9C) and the orbit does not hold the cursor (`held`, +0x5E). The name
    /// is lower-cased (0x004C3970), ".cur" put on unless its last four characters are already ".cur" (0x004C0E80 is
    /// "differs"), and its cursor looked up among those loaded; one not loaded is the map's default, a null handle
    /// (`NamedWStringMap`'s +0x28, 0 from the constructor at 0x00416964), which is passed over, as is the cursor last
    /// set. Any other is set and remembered: the cursor to give the window.
    fn set_cursor_by_name(&mut self, name: &str, in_client: bool, held: bool) -> Option<CustomCursorImage> {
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
        let image = self.by_name.get(key)?.clone();
        self.current.clear();
        self.current.push_str(key);
        Some(image)
    }
}

/// `GameModeExplore::ClearCursorLookTarget` (0x0070BF00), which on forgetting a remembered look target sets the GUI
/// system's cursor to "standard" (`GUISystem::SetCursor` through the slot at 0x110, with the string L"standard" built
/// at 0x0070BF64), before the mode's own ask.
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

/// `LoadCursors` (0x004158C0): each name's `.cur` from the install's cursors folder; one that is missing or unreadable
/// is left out, as `LoadImageW`'s failure leaves a null handle that the set passes over.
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

#[derive(SystemParam)]
struct CursorWindow<'w, 's> {
    commands: Commands<'w, 's>,
    cursors: ResMut<'w, Cursors>,
    windows: Query<'w, 's, (Entity, &'static Window), With<PrimaryWindow>>,
}

impl CursorWindow<'_, '_> {
    fn apply(&mut self, name: &str, in_client: bool, held: bool) {
        let Some(image) = self.cursors.set_cursor_by_name(name, in_client, held) else {
            return;
        };
        debug!("cursor {name}");
        for (window, _) in &self.windows {
            self.commands
                .entity(window)
                .insert(CursorIcon::Custom(CustomCursor::Image(image.clone())));
        }
    }
}

/// What the cursor reads from the input, the current mode and the pointer.
#[derive(SystemParam)]
struct ChooseFrame<'w, 's> {
    window: CursorWindow<'w, 's>,
    time: Res<'w, Time>,
    idle: Local<'s, Idle>,
    under: Res<'w, UnderCursor>,
    over: ResMut<'w, crate::ui::hud::PointerOverGui>,
    buttons: Res<'w, crate::input::controls::MouseButtons>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    inputs: Res<'w, crate::input::Inputs>,
    camera: Option<Res<'w, crate::camera::GameCamera>>,
    install: Res<'w, crate::world::level::Install>,
    mode: Res<'w, GameModeController>,
    input: ResMut<'w, InputState>,
    _state: Res<'w, WorldState>,
    table: Res<'w, Objects>,
    objects: Query<'w, 's, &'static Object>,
    resets: MessageReader<'w, 's, ResetCursor>,
    switches: MessageReader<'w, 's, StateTransitionEvent<paragon_core::gui::GameMode>>,
}

/// What the explore and combat modes' choice (0x0070F600) reads of the inputs and the pointer.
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

/// The frame's cursor (0x0070F600), set on the window whenever the requested image changes (0x00415490).
fn choose(frame: Option<ChooseFrame>) {
    use paragon_core::input::tables::NumberedInput;

    let Some(mut f) = frame else { return };
    let shape = update_cursor_shape(f.mode.mode());
    let entered = f
        .switches
        .read()
        .filter(|switch| switch.entered.is_some_and(paragon_core::gui::GameMode::has_enter))
        .count();
    let at = f.inputs.axis_pair(NumberedInput::CursorPosition);
    if entered > 0 {
        f.idle.enter(at);
    }
    let in_client = f
        .window
        .windows
        .iter()
        .any(|(_, window)| window.cursor_position().is_some());
    let held = f.camera.as_ref().is_some_and(|c| c.cursor_held);
    let ended = f.input.aim.take_ended_cursor();
    let interface = &f.over.cursor;
    for name in ended.into_iter().chain(f.resets.read().map(|_| STANDARD)) {
        f.window.apply(set_cursor(name, interface), in_client, held);
    }
    let over = &mut *f.over;
    for name in over.asked.drain(..) {
        f.window.apply(set_cursor(&name, &over.cursor), in_client, held);
    }

    let inputs = PickInputs {
        under: *f.under,
        over_gui: f.over.over,
        portrait: f.over.targeted_player,
        panning: panning(&f.inputs, f.camera.as_deref()),
        selecting: f.inputs.is_down(NumberedInput::PreSelection),
        pressed: f.inputs.is_down(NumberedInput::PrePerformAbility),
        secondary: f.inputs.is_down(NumberedInput::ShowSecondaryInteraction),
        act_down: f.mouse.pressed(f.buttons.act),
    };
    let request = match shape {
        ModeCursor::Pick => pick_cursor(&f, &inputs),
        ModeCursor::Idle => f.idle.step(at, f.time.delta_secs()).map(CursorRequest::Name),
        _ => Some(CursorRequest::Name("")),
    };
    match request {
        Some(CursorRequest::Object(id)) => {
            let install = f.install.0.clone();
            f.window.commands.queue(move |world: &mut World| {
                // The action rule also refreshes placeable labels (0x006A8860).
                let rules = paragon_core::world::World::from_ecs_mut(world);
                let host = CursorActionHost {
                    data: crate::scripting::install_data::InstallData::new(&install, None),
                    talker: paragon_core::conversation::asking::conversation_resref(rules, id).map(|_| id),
                };
                let name = paragon_core::gui::explore_actions::get_object_cursor_name(
                    rules,
                    &host,
                    id,
                    inputs.secondary,
                    inputs.act_down,
                );
                let _ = world.run_system_cached_with(apply_resolved_cursor, (name, in_client, held));
            });
        }
        Some(CursorRequest::Aim { aim, portrait }) if in_client && !held => {
            f.window.commands.queue(move |world: &mut World| {
                let name = crate::input::aim::cursor_name(
                    paragon_core::world::World::from_ecs(world),
                    &aim,
                    &inputs.under,
                    portrait,
                    inputs.pressed,
                );
                let _ = world.run_system_cached_with(apply_resolved_cursor, (name, in_client, held));
            });
        }
        Some(CursorRequest::Name(name)) => f.window.apply(set_cursor(name, &f.over.cursor), in_client, held),
        _ => {}
    }
}

enum CursorRequest {
    Name(&'static str),
    Object(u32),
    Aim {
        aim: paragon_core::input::aim::Aim,
        portrait: Option<u32>,
    },
}

struct CursorActionHost<'a> {
    data: crate::scripting::install_data::InstallData<'a>,
    talker: Option<u32>,
}

impl paragon_core::gui::explore_actions::ActionHost for CursorActionHost<'_> {
    fn data(&self) -> Option<&dyn paragon_core::world::game::Data> {
        Some(&self.data)
    }

    fn has_conversation(&self, creature: u32) -> bool {
        self.talker == Some(creature)
    }
}

fn pick_cursor(f: &ChooseFrame, inputs: &PickInputs) -> Option<CursorRequest> {
    let object = |id| f.table.entity(id).and_then(|entity| f.objects.get(entity).ok());
    let aim = f.input.aim.aim();
    match early(
        inputs.panning,
        inputs.over_gui,
        inputs.under.object().is_some(),
        aim.is_some(),
    ) {
        Early::Name(name) => Some(CursorRequest::Name(name)),
        Early::Interface => Some(CursorRequest::Name("")),
        Early::Pick => {
            if let Some(aim) = aim.filter(|_| !inputs.selecting) {
                return Some(CursorRequest::Aim {
                    aim: aim.clone(),
                    portrait: inputs.portrait.filter(|id| object(*id).is_some()),
                });
            }
            match explore_pick(
                inputs.selecting,
                inputs.under.object().map(|id| (id, object(id).is_some())),
                inputs.under.walkable_ground(),
                f.input.explore.move_armed(),
            ) {
                Picked::Name(name) => Some(CursorRequest::Name(name)),
                Picked::Object(id) => match object(id).map(|o| o.kind) {
                    Some(ObjectType::Creature | ObjectType::Placeable) => Some(CursorRequest::Object(id)),
                    _ => Some(CursorRequest::Name(STANDARD)),
                },
                Picked::Nothing => None,
            }
        }
    }
}

fn apply_resolved_cursor(
    In((name, in_client, held)): In<(String, bool, bool)>,
    mut window: CursorWindow,
    over: Res<crate::ui::hud::PointerOverGui>,
) {
    window.apply(set_cursor(&name, &over.cursor), in_client, held);
}

/// 0x0070F600's pan test: input 0x10 `CameraPanMode` down (the pan's button, through the groups' gate, 0x0070F651) with
/// the tactical camera (slot 0x44), and whether its grab is under way (slot 0x48); none when the pan's branch is not
/// taken.
pub(crate) fn panning(inputs: &crate::input::Inputs, camera: Option<&crate::camera::GameCamera>) -> Option<bool> {
    let down = inputs.is_down(paragon_core::input::tables::NumberedInput::CameraPanMode);
    (down && camera.is_some_and(|c| c.is_on() && c.is_tactical_view()))
        .then(|| camera.is_some_and(crate::camera::GameCamera::grabbing))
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

    /// The hotspot of the cursor `SetCursorByName` sets for `name` in the client area with the cursor free; None for
    /// none.
    fn set(cursors: &mut Cursors, name: &str) -> Option<(u16, u16)> {
        cursors.set_cursor_by_name(name, true, false).map(|c| c.hotspot)
    }

    /// 0x00415490: with the pointer outside the client area (+0x9C clear, 0x004154C3), or while the orbit holds the
    /// cursor (+0x5E, 0x004154D4), nothing is set and the last cursor stays, so setting it again inside is still passed
    /// over.
    #[test]
    fn set_cursor_by_name_0x00415490_sets_nothing_outside_the_client_area_or_while_the_orbit_holds_the_cursor() {
        for (in_client, held) in [(false, false), (true, true)] {
            let mut cursors = two_cursors();
            assert_eq!(set(&mut cursors, STANDARD), Some((1, 1)));
            assert!(cursors.set_cursor_by_name("hand", in_client, held).is_none());
            assert_eq!(set(&mut cursors, STANDARD), None);
            assert_eq!(set(&mut cursors, "hand"), Some((2, 2)));
        }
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

    /// 0x00415490: a name not loaded finds the map's null default (0x006003E0, +0x28 zeroed at 0x00416964): nothing
    /// set, the last cursor kept.
    #[test]
    fn set_cursor_by_name_0x00415490_passes_over_a_name_with_no_cursor() {
        let mut cursors = two_cursors();
        assert_eq!(set(&mut cursors, "hand"), Some((2, 2)));
        assert_eq!(set(&mut cursors, "invalid_move"), None);
        assert_eq!(set(&mut cursors, ""), None);
        assert_eq!(set(&mut cursors, "hand"), None);
    }

    /// 0x00415490 compares the cursor found with the last set (+0x90, 0x00415546), not the names: the same cursor
    /// written otherwise is passed over.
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

    /// `GUISystem::SetCursor` 0x00523960 into 0x00415490: the empty name is the interface's cursor, set as that name;
    /// an interface cursor left empty reaches the set as the empty name, which no cursor has.
    #[test]
    fn set_cursor_by_name_0x00415490_sets_the_interface_cursor_for_the_empty_name() {
        let mut cursors = two_cursors();
        assert_eq!(set(&mut cursors, set_cursor("", "Hand")), Some((2, 2)));
        assert_eq!(set(&mut cursors, set_cursor("", "")), None);
        assert_eq!(set(&mut cursors, set_cursor("", STANDARD)), Some((1, 1)));
    }

    /// `GUISystem::SetDefaultCursorName` 0x005239B0 copies the name it is given whole into +0x104, over whatever was
    /// there: the next empty name `GUISystem::SetCursor` 0x00523960 is given hands on exactly that name.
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

    /// `GUISystem`'s constructor makes +0x104 "standard" (0x00524379): before the interface sets one, the empty name
    /// sets "standard".
    #[test]
    fn set_cursor_0x00523960_gives_standard_before_the_interface_sets_its_cursor() {
        let over = crate::ui::hud::PointerOverGui::default();
        assert_eq!(over.cursor, STANDARD);
        assert_eq!(set_cursor("", &over.cursor), "standard");
    }

    /// A game folder of its own for the test `tag`, its cursors folder made.
    fn game_folder(tag: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let game = std::env::temp_dir().join(format!("paragon-cursor-{tag}-{}", std::process::id()));
        let folder = game.join("packages").join("core").join("data").join("cursors");
        std::fs::create_dir_all(&folder).unwrap();
        (game, folder)
    }

    /// The cursors' plugin over the game folder `game`, its start-up not yet run.
    fn cursor_app(game: &std::path::Path) -> App {
        let mut app = App::new();
        app.init_resource::<Assets<Image>>()
            .insert_resource(crate::world::level::GameDir(game.to_owned()))
            .add_plugins(CursorPlugin);
        app
    }

    /// `CreateMainWindow` (0x00416760) loads the cursor set (`LoadCursors` 0x004158C0, at 0x004168B5) as the window is
    /// made, at start-up: before any frame's update, the install's cursors are in the map by their lower-case names,
    /// and a name whose file is missing is left out.
    #[test]
    fn the_cursors_are_loaded_at_start_up() {
        let (game, folder) = game_folder("test");
        std::fs::write(folder.join("standard.cur"), two_by_two_cur()).unwrap();
        std::fs::write(folder.join("target_creatureLock.cur"), two_by_two_cur()).unwrap();
        let mut app = cursor_app(&game);
        assert!(app.world().resource::<Cursors>().by_name.is_empty());
        app.world_mut().run_schedule(Startup);
        let cursors = app.world().resource::<Cursors>();
        let _ = std::fs::remove_dir_all(&game);
        let mut names: Vec<&str> = cursors.by_name.keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(names, ["standard", "target_creaturelock"]);
        assert_eq!(cursors.by_name["standard"].hotspot, (1, 0));
    }

    /// An app whose game folder holds `files` (name, bytes) in the cursors folder, its start-up run: the cursors
    /// loaded.
    fn loaded_from(tag: &str, files: &[(&str, Vec<u8>)]) -> App {
        let (game, folder) = game_folder(tag);
        for (name, bytes) in files {
            std::fs::write(folder.join(name), bytes).unwrap();
        }
        let mut app = cursor_app(&game);
        app.world_mut().run_schedule(Startup);
        let _ = std::fs::remove_dir_all(&game);
        app
    }

    /// 0x00415740 reads the file from the alias `CURSORS:` (0x00AE0224, packages/core/data/cursors): a file of a
    /// cursor's name elsewhere in the game folder is not loaded.
    #[test]
    fn load_cursor_file_0x00415740_reads_from_the_cursors_folder() {
        let (game, folder) = game_folder("folder");
        let data = folder.parent().expect("the data folder");
        std::fs::write(data.join("hand.cur"), two_by_two_cur()).unwrap();
        std::fs::write(game.join("standard.cur"), two_by_two_cur()).unwrap();
        std::fs::write(folder.join("attack.cur"), two_by_two_cur()).unwrap();
        let mut app = cursor_app(&game);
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

    /// 0x00415740 loads with `LoadImageW(.., IMAGE_CURSOR, 0, 0, LR_LOADFROMFILE)` (0x00415827): the cursor is the
    /// file's own size, 2 x 2 here, with the file's own hotspot (1, 0).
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

    /// Every file of `LoadCursors`' list, readable, plus `extra`.
    fn every_cursor_file_and(extra: &[(&str, Vec<u8>)]) -> Vec<(String, Vec<u8>)> {
        let mut files: Vec<(String, Vec<u8>)> = NAMES.iter().map(|n| (format!("{n}{CUR}"), two_by_two_cur())).collect();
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
        let mut want: Vec<String> = NAMES.iter().map(|n| n.to_ascii_lowercase()).collect();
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
