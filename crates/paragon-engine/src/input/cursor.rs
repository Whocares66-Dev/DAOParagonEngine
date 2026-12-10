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
//!   `DragonAgeGUISystem`'s 0x0060BBC0): `paragon_core::input::cursor::interface_default`.
//! - **The modes' own**: the base `GameMode::UpdateCursorShape` (0x00694800: the loading, GUI, character creation,
//!   party picker, fixed, fly-camera, dead and start-menu modes) asks for the empty name; a conversation, a cutscene
//!   and a movie (0x0068CD50) have the idle cursor (`paragon_core::input::cursor::Idle`, 0x00694880).
//! - **The choice**, each frame (`GameModeExplore` slot 0x70, 0x0070F600, which `GameModeCombat` inherits), over what
//!   `UpdateCursor` (0x0070F270) left (controls.rs `UnderCursor`):
//!   1. The middle button held (input 0x10 `CameraPanMode`) with the camera controller's slot 0x44 true
//!      (`CameraControllerExplore` 0x0076EF50: its +0x20 is 1): "panning" when its slot 0x48 (0x0076EF60: its +0x70,
//!      +0x74 not both 0x80000000) is true, else "panning1".
//!   2. The pointer over the interface with no cursor object: "" (the interface's default cursor,
//!      `interface_default`: what the movie under the pointer asked for through its `SetCursor` fscommand), or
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

mod assets;
mod choose;
#[cfg(test)]
mod tests;

use bevy::prelude::*;

pub(crate) use choose::panning;

/// `GameModeExplore::ClearCursorLookTarget` (0x0070BF00), which on forgetting a remembered look target sets the GUI
/// system's cursor to "standard" (`GUISystem::SetCursor` through the slot at 0x110, with the string L"standard" built
/// at 0x0070BF64), before the mode's own ask.
#[derive(Message, Clone, Copy, Debug)]
pub struct ResetCursor;

pub struct CursorPlugin;

impl Plugin for CursorPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ResetCursor>()
            .add_message::<bevy::window::WindowFocused>()
            .add_message::<bevy::window::WindowMoved>()
            .add_message::<bevy::window::WindowResized>()
            .init_resource::<assets::Cursors>()
            .add_systems(Startup, assets::load_cursors)
            .add_systems(
                PreUpdate,
                choose::choose
                    .after(bevy::input::InputSystems)
                    .after(crate::input::controls::update_cursor),
            );
    }
}
