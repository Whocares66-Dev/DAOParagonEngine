//! World time, pausing, and game-mode changes.

use crate::world::World;

/// The world timer's reading, as a save writes it (`EC::WorldTimer::Save` 0x00A35FD0 writes `WorldTime` 0x00A35AF0):
/// the day and the milliseconds into it.
pub(super) fn clock(w: &World) -> (i32, i32) {
    w.world_timer()
}

/// The world timer as the app makes it at its start (`EC::WorldTimer::WorldTimer` 0x00A35F30), the machine's clock
/// reading `clock_us` microseconds at that moment.
pub(super) fn made_timer(w: &mut World, clock_us: i64) {
    crate::world::state::timer::world_timer(w.clock_mut(), clock_us);
}

/// The world timer and the time played set as a save's load sets them (`EC::WorldTimer::Load` 0x00A36010,
/// `CCPlayer::ResetPlayTime` 0x0069D2B0).
pub(super) fn loaded_clock(w: &mut World, day: i32, ms: i32, played: f64) {
    w.set_clocks(day, ms, played);
}

/// The seconds played, as GetPlayTime reads them (0x0069D340).
pub(super) fn played(w: &World) -> f64 {
    w.play_time()
}

/// A cutscene's hold of the world taken or let go (`GameModeCutscene::Enter` 0x00692980 at 0x00692B17, `Leave`
/// 0x00692450 at 0x006925F5).
pub(super) fn hold(w: &mut World, on: bool) {
    w.set_held(on);
}

/// The game paused or not (`CClientExoApp::SetPaused` 0x005D6740); whether it is now as asked.
pub(super) fn pause(w: &mut World, on: bool) -> bool {
    w.set_paused(on, false)
}

/// Whether the game is paused.
pub(super) fn paused(w: &World) -> bool {
    w.paused()
}

/// `CClientExoApp::SetWorldClocksStopped` (0x005D5540) asked directly.
pub(super) fn stop_clocks(w: &mut World, on: bool) {
    w.clock_mut().set_world_clocks_stopped(on);
}

/// Whether the animation manager is paused, as the stop of the clocks tells it (slot 0x14 at 0x005D55AD).
pub(super) fn animation_paused(w: &World) -> bool {
    w.clock().animation_pause.paused()
}

/// The animation manager paused or unpaused by a direct call, as a cutscene's enter unpauses it (0x00692B29).
pub(super) fn set_animation_paused(w: &mut World, on: bool) {
    w.clock_mut().animation_pause.set_paused(on);
}

/// The tutorial control's training mode (+0x88), as a tutorial's script sets it.
pub(super) fn training(w: &mut World, mode: i32) {
    w.interface_mut().training_mode = mode;
}

/// The tutorial control's pause byte (+0x84), set as a tutorial's popup sets it, or read.
pub(super) fn set_tutorial_paused(w: &mut World, on: bool) {
    w.interface_mut().tutorials.paused = on;
}

/// The tutorial control's pause byte (+0x84).
pub(super) fn tutorial_paused(w: &World) -> bool {
    w.interface().tutorials.paused
}

/// `mode` asked for and entered by the controller's update (`SetGameMode` 0x006414A0, `TakeRequest` 0x00640C60,
/// `SwitchMode` 0x00641D30). A base mode asked for ends the mode under way first (a conversation's or a cut's
/// `MarkFinished`, the picker's closing step): none of those gives way to a request before it is finished.
pub(super) fn switch_mode(w: &mut World, mode: crate::gui::GameMode) {
    if mode.is_base() {
        w.mark_dialogue_finished();
        w.mark_cutscene_finished();
        w.finish_party_picker();
    }
    w.ask_and_take(mode, true);
}

/// The game mode as the controller holds it, with no switch made (a test's starting mode).
pub(super) fn in_mode(w: &mut World, mode: crate::gui::GameMode) {
    w.game_mode_controller_mut().set_mode_for_test(mode);
}

/// The game mode now.
pub(super) fn mode(w: &World) -> crate::gui::GameMode {
    w.game_mode_controller().mode()
}

/// Whether the world is held by a cutscene.
pub(super) fn world_held(w: &World) -> bool {
    w.world_held()
}

/// The cutscene's end as the host gives it (`GameModeCutscene::Leave` 0x00692450).
pub(super) fn end_cutscene(w: &mut World) {
    w.leave_cutscene();
}

/// A conversation asked for, waiting for the controller's next update (`SetGameMode(4, ..)` 0x006414A0).
pub(super) fn ask_conversation(w: &mut World) {
    crate::world::state::tests_support::ask_conversation(w);
}

/// The tutorial control (the module's +0x498), as the interface reads it.
pub(super) fn tutorial_control(w: &World) -> &crate::gui::tutorials::TutorialControl {
    &w.interface().tutorials
}

/// A game mode asked for, made at the controller's next update (`GameModeController::SetGameMode` 0x006414A0).
pub(super) fn ask_mode(w: &mut World, mode: crate::gui::GameMode) {
    w.set_game_mode(mode, false);
}

/// The party picker's end as its screen gives it, the mode left at the controller's next update.
pub(super) fn finish_party_picker(w: &mut World) {
    w.finish_party_picker();
}
