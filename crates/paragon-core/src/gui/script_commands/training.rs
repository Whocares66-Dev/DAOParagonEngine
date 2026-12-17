use crate::game::Game;
use crate::gui::{GUI_HIGHLIGHTS, GameMode};
use crate::input::tables::Group;
use crate::scripting::event_types::training;

/// `TutorialControl::ForScript_SetTrainingMode` (0x00692E90) on the module's tutorial control (DAOLib dev/CAMERA.md
/// and dev/script_commands/inventory.md, read again here for the details):
/// - a session is dropped (0) when `ShowTutorials` is off, above 32, or its bit is set in `CompletedTraining`
///   (0x00692EBF..0x00692EF8);
/// - a change from the session under way marks that one completed (its bit, 0x00692F30..0x00692F4F; the options are
///   then saved, the host's) and resets the step and expected event;
/// - a session begun pauses in explore or combat (game mode 0 or 1: `SetPaused(1, 0)`, 0x00692F7B..0x00692F9B), is
///   kept, and raises EVENT_TYPE_TRAINING_BEGIN (0x423, 1059) with the session as int 0, delivered at once to the
///   controlled creature (0x00692FD6..0x0069304D: GetControlledCreature then DeliverEventScript; none, nothing),
///   the script engineevents.gda names (genev_tutorial);
/// - 0 ends the session: kept 0, the GUI highlights cleared (0x0060EAE0, only here), the tutorial's input mode
///   popped, then by the game mode: explore or combat unpaused (`SetPaused(0, 0)`, 0x00693140); the
///   full-screen GUI mode (3) forgets the pause it kept as it was entered (+0x94 cleared, 0x006930E6), and so does
///   character creation (0xB, +0x85, 0x00693109), so their leaves unpause; in the party picker's (0xC) its scene
///   does (`GUIPartyPicker` +0xC0, 0x0069312F: scene 0x1B of the GUI system, slot +0x60,
///   [`crate::gui::Interface::picker_was_paused`]), so its `Close` puts no pause back.
///
/// Either way, last, the GUI system's `OnGameModeChanged` (0x0060BC60, called at 0x0069316A after every change:
/// [`crate::gui::Interface::on_game_mode_changed`]) sets the HUD for the mode as it now stands.
///
/// The pause is the game's (`CClientExoApp::SetPaused` 0x005D6740, [`crate::world::World::set_paused`]): the begin
/// pauses before the session is kept (0x00692F9B, 0x00692FD0) and the ending unpauses after it is cleared
/// (0x00693064, 0x00693140), so the training's refusal of an unpause never meets its own ending.
pub(crate) fn set_training_mode(game: &mut Game<'_>, requested: i32) {
    // GetGameMode (CALL 0x005D5E70 at 0x006930BE), read before the interface is borrowed: nothing below changes it.
    let game_mode = game.world.game_mode_controller().mode();
    let ui = game.world.interface_mut();
    let mut mode = requested;
    if mode != 0 {
        let bit = if ui.tutorials.show && mode <= 32 {
            (mode.wrapping_sub(1) & 31) as u32
        } else {
            mode = 0;
            31
        };
        // With the option off the bit tested is 31 (a shift by -1): a set one only drops a session already 0.
        if ui.completed_training & (1u32 << bit) != 0 {
            mode = 0;
        }
    }
    if mode == ui.training_mode {
        return;
    }
    // A change resets the step and the event waited for (0x00692F18).
    ui.tutorials.waiting = crate::gui::tutorials::Waiting::default();
    let old = ui.training_mode;
    if old != 0 {
        // SHL by CL = old - 1 (0x00692F3E): the CPU masks the count to five bits.
        ui.completed_training |= 1u32 << (old.wrapping_sub(1) & 31);
    }
    if mode == 0 {
        // The ending clears every GUI highlight (0x0069307B, 0x0060EAE0), then works by the game mode (0x006930BE).
        ui.training_mode = 0; // 0x00693064
        ui.gui_highlights = [None; GUI_HIGHLIGHTS];
        game.world.input_mut().modes.pop(Group::TrainingTutorialMode); // 0x006930A2
        match game_mode {
            GameMode::Explore | GameMode::Combat => {
                game.world.set_paused(false, false); // `SetPaused(0, 0)`, 0x00693140
            }
            GameMode::Gui => game.world.interface_mut().gui_was_paused = false, // GameModeGUI +0x94, 0x006930E6
            GameMode::CharGen => game.world.interface_mut().chargen.was_paused = false, // GameModeCharGen +0x85, 0x00693109
            GameMode::PartyPicker => game.world.interface_mut().picker_was_paused = false, // GUIPartyPicker +0xC0, 0x0069312F
            _ => {}
        }
    } else {
        if game_mode.is_explore_or_combat() {
            game.world.set_paused(true, false); // `SetPaused(1, 0)`, 0x00692F9B
            game.world.input_mut().modes.push(Group::TrainingTutorialMode); // 0x00692FBE
        }
        game.world.interface_mut().training_mode = mode; // 0x00692FD0
        crate::gui::tutorials::deliver_training_event(game, training::send(training::BEGIN, mode));
    }
    let current = game.world.game_mode_controller().mode();
    game.world.interface_mut().on_game_mode_changed(current);
}

#[cfg(test)]
mod tests;
