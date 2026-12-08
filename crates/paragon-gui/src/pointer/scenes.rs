//! Scene metadata, layer ordering, movie stop/hide/close sequences, loading-task gates, scene caching notifications,
//! and posted message delivery.

use super::buttons::{ButtonCall, first_held_button};
use super::viewport::mouse_move_target;
use std::sync::Mutex;

/// `GuiMovie+0x38` when the scene has been told to finish (set by `FinishSceneFromGame` 0x00518CD0).
pub const STATE_FINISHED: u8 = 1;
/// `GuiMovie+0x38` when the movie is shown (`IsShown` 0x005184D0).
pub const STATE_SHOWN: u8 = 2;
/// The record flags and the behaviour bits, as core's scene table defines them.
pub use paragon_core::gui::scenes::{
    FLAG_LOADING, FLAG_MODAL, SCENE_B_BOOK, SCENE_B_CLICK, SCENE_B_OUTRO, SCENE_B_WORLD_OFF,
};

/// The flags a movie's record is opened with (the scene's +0xA4, the record's +0x24), by the scene's movie, from the
/// constructor's table ([`paragon_core::gui::scenes::SCENES`]); 0 for a movie that is no scene's.
pub fn scene_flags(movie: &str) -> u8 {
    paragon_core::gui::scenes::by_movie(movie).map_or(0, |s| s.flags.bits())
}

/// A scene's behaviour mask (`GUIScene` +0xA0, which its show and close read), by the scene's movie; 0 for a movie that
/// is no scene's.
pub fn scene_b(movie: &str) -> u8 {
    paragon_core::gui::scenes::by_movie(movie).map_or(0, |s| s.behaviour.bits())
}

/// A scene's layer (the scene's +0x9C, the movie record's +0x2C), by the scene's movie; 0 (the floaty layer's) for a
/// movie that is no scene's.
pub fn scene_layer(movie: &str) -> u8 {
    paragon_core::gui::scenes::by_movie(movie).map_or(0, |s| s.layer)
}

/// The movies in the manager's set's order (`GuiMovieSet`, sorted by `LayerLess` 0x00510900: the layer compared with
/// `<`), which is the order they are drawn in and the hit list's (front last). `GuiMovieSet::Insert` (0x005145C0) puts
/// a movie after those of its layer already in the set, so within a layer the one opened last is in front: the sort is
/// stable, and the host's list gives each layer's movies in the order they open (the HUD's at the game's start, a
/// screen's when it is shown, and of two screens of a layer the one pushed over the other later: the load screen after
/// the Escape menu).
pub fn in_layer_order(movies: &mut [String]) {
    movies.sort_by_key(|m| scene_layer(m));
}

/// `StopMovie` 0x00511940 on a movie it has found: the buttons it holds are released (`SyncButtons` with all three up),
/// then `FinishSceneFromGame` 0x00518CD0 sends the move at (0, 0) with `inside` false, so to `OFF_SCREEN`, before it
/// invokes `_root.FinishSceneFromGame` and sets the state to `STATE_FINISHED`.
///
/// The buttons are released at 0x0051196E, before the move, and of several held only the first in `SyncButtons`' order
/// (left, middle, right) is: `SyncButtons` reads the held mask (+0x34) anew for each button (0x00518BF1, 0x00518C1A,
/// 0x00518C48) and `GuiMovie::MouseUp` 0x00518A50 clears the whole mask, the other buttons' bits too (0x00518B24,
/// 0x00518BAC), so after one release no other button is held.
pub fn finish_scene(held_mask: u8) -> (Vec<ButtonCall>, (i32, i32)) {
    let ups = first_held_button(held_mask).map_or_else(Vec::new, |button| vec![ButtonCall::Up(button)]);
    (ups, mouse_move_target((0, 0), false, STATE_SHOWN))
}

/// `GuiMovie::FinishSceneFromGame` 0x00518CD0's last writes, [`StopCall::Finished`] applied to a movie: its outro byte
/// (+0x101) cleared (0x00518D00) and its state set to `STATE_FINISHED` (0x00518D06), whatever either was. `finished` is
/// the host's flag for the state being `STATE_FINISHED`.
pub fn finish_scene_from_game(outro_played: &mut bool, finished: &mut bool) {
    *outro_played = false;
    *finished = true;
}

/// A call `ScaleformManager::StopMovie` 0x00511940 makes on the movie it stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopCall {
    /// The release of a held button at this point (`GuiMovie::MouseUp` 0x00518A50, from `SyncButtons` 0x00518BD0).
    Up { button: u8, at: (i32, i32) },
    /// A mouse move to this point (`SendMouseMove` 0x00518860, from `FinishSceneFromGame` 0x00518CD0).
    Move((i32, i32)),
    /// `_root.FinishSceneFromGame`, with no argument, invoked on the movie.
    Invoke,
    /// The movie's outro byte (+0x101, which `PlayOutro` 0x005119F0 sets) is cleared (0x00518D00) and its state set to
    /// `STATE_FINISHED` (0x00518D06): a later outro is played anew.
    Finished,
}

/// `GUI::ScaleformManager::StopMovie` 0x00511940: the calls it makes, in its order. `found` is whether `FindMovie`
/// 0x00511730 answered a movie for the name; with none nothing is done (0x00511952). `at` is the pointer in the
/// viewport, `MouseToViewport` 0x00510850's answer (0x00511959), `OUTSIDE` too.
///
/// On a movie found: the first held button, in the order left, middle, right, is released at `at` (`SyncButtons` with
/// all three up, 0x0051196E: the point's address is the PUSH EDX at 0x00511965) and that release clears the movie's
/// whole held mask, so no second button is released ([`finish_scene`]); then `FinishSceneFromGame` (0x00511975): the
/// move off the movie, the invoke and the state set to finished.
///
/// Not here: the name on the stack and `RET 0x4` (0x0051197E), the 8-byte local `MouseToViewport` writes (0x00511944),
/// its cdecl pop (0x0051195E) and the saved ESI (0x00511947) are the exe's calling convention; the host gives the point
/// and the movie.
pub fn stop_movie(found: bool, held_mask: u8, at: (i32, i32)) -> Vec<StopCall> {
    if !found {
        return Vec::new();
    }
    let up = first_held_button(held_mask);
    let mut calls = Vec::with_capacity(3 + usize::from(up.is_some()));
    if let Some(button) = up {
        calls.push(StopCall::Up { button, at });
    }
    calls.push(StopCall::Move(mouse_move_target((0, 0), false, STATE_SHOWN)));
    calls.push(StopCall::Invoke);
    calls.push(StopCall::Finished);
    calls
}

/// A call `ScaleformManager::HideMovie` 0x00511990 makes on the movie it hides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HideCall {
    /// A mouse move to this point (`GuiMovie::SendMouseMove` 0x00518860, the call at 0x005119BD).
    Move((i32, i32)),
    /// One step of this many seconds (`MovieRecord::Step` 0x0051ADA0, the call at 0x005119D2).
    Step(f32),
    /// The movie is made inactive (`GuiMovie::SetActive(false)` 0x00518CB0, the call at 0x005119DB): from here it is
    /// neither stepped (0x0051ADC9) nor under the pointer (0x005155D7), and it stays loaded.
    Inactive,
}

/// The point `HideMovie` gives `SendMouseMove`: both coordinates 0 (0x005119AD, 0x005119B5).
pub const HIDE_POINT: (i32, i32) = (0, 0);
/// The `inside` flag `HideMovie` gives `SendMouseMove`: 0 (the PUSH at 0x005119A4).
pub const HIDE_INSIDE: bool = false;
/// The time `HideMovie` gives `Step`, as both of its candidates: 0 (the FLDZ at 0x005119C2, stored at 0x005119C9 and
/// 0x005119CF).
pub const HIDE_STEP: f32 = 0.0;

/// `GUI::ScaleformManager::HideMovie` 0x00511990: the calls it makes, in its order. `found` is whether `FindMovie`
/// 0x00511730 answered a movie for the name; with none nothing is done (0x005119A2).
///
/// On a movie found: the move at `HIDE_POINT` with `HIDE_INSIDE`, which `SendMouseMove` sends to `OFF_SCREEN` so every
/// rollover lets go; one step of `HIDE_STEP` seconds for the roll-outs to land; then the movie is made inactive. The
/// step is given 0 for the loading task's flag (the PUSH at 0x005119C4), so it is made for every scene, a load running
/// or not (the gate at 0x0051ADD3 passes).
///
/// Not here: `RemoveFromRenderer` 0x005187F0, which `SetActive(false)` calls at 0x00518CBB (the byte +0x29 and the call
/// through `g_graphics`' slot +0xD0 take the view out of the renderer's list). Paragon has no such list: the host gives
/// an inactive movie no frame.
pub fn hide_movie(found: bool) -> Vec<HideCall> {
    if !found {
        return Vec::new();
    }
    vec![
        HideCall::Move(mouse_move_target(HIDE_POINT, HIDE_INSIDE, STATE_SHOWN)),
        HideCall::Step(HIDE_STEP),
        HideCall::Inactive,
    ]
}

/// `GuiMovie::DeliverTokens` 0x00519B00 (called for each movie by `DeliverAllTokens` 0x00511CA0) and
/// `MovieRecord::Step` 0x0051ADA0: while the loading task runs (the flag the update is given: 1 from
/// `UpdateAndRenderLoadingGUITask::Execute` 0x00528940, 0 from `UpdateGUI` 0x005D5460) only a movie whose scene has the
/// loading flag (+0x24 bit 0x10) is stepped and given its tokens; the others keep theirs pending.
///
/// (The call is made for every movie at 0x00511CF7 with the flag; the gate is at 0x00519B38.)
pub fn runs_in_load(loading_task: bool, scene_flags: u8) -> bool {
    !loading_task || scene_flags & FLAG_LOADING != 0
}

/// `MessageRegistry::DeliverPosted` 0x004D8380: the next posted message, the oldest first, taken from the queue; none
/// when it is empty. The exe tests the count again after each delivery, so a message posted while one is delivered is
/// delivered in the same pass: the caller loops until this answers none. (The ring buffer's blocks, head and wrap are
/// its own layout: only the order is seen.)
pub fn next_posted<T>(queue: &Mutex<Vec<T>>) -> Option<T> {
    let mut queue = queue.lock().unwrap();
    if queue.is_empty() { None } else { Some(queue.remove(0)) }
}

/// What `GUIScene::OnNotified` 0x00A55A70 asks of the scene's GUI system (scene +0xB8) with the scene's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneCache {
    /// `GUISystem::CacheScene` 0x00524140, the system's slot 0x50 (the call at 0x00A55AAB).
    Cache(i32),
    /// `GUISystem::UncacheScene` 0x00524070, the system's slot 0x54 (the call at 0x00A55AB6).
    Uncache(i32),
}

/// `GUI::GUIScene::OnNotified` 0x00A55A70: a scene told that one of the attributes it observes changed. `own_cached` is
/// whether the attribute is the scene's own "Cached" (scene +0xA8, the compare at 0x00A55A7A): any other is left alone,
/// with no lookup. For "Cached" the scene's id is asked of the GUI system by the scene's name (`scene_id_by_name`: slot
/// 0x30, `SceneIdByName` 0x00523ED0, the call at 0x00A55A90), once and before the attribute is read (`cached`: its byte
/// at +0xC, 0x00A55A96), and the system is to cache the scene when the attribute is set and to uncache it when it is
/// clear. The id goes on as the lookup gave it, the -1 of a name the system does not know with the rest (the callee
/// tests it, not this).
///
/// The host applies neither call: both decide only when a movie's definition is read and let go, and the host holds
/// every definition for the run (`CONVERTED` in `paragon/src/ui/gui.rs`, whose doc gives the reason).
pub fn gui_scene_on_notified(
    own_cached: bool,
    cached: impl FnOnce() -> bool,
    scene_id_by_name: impl FnOnce() -> i32,
) -> Option<SceneCache> {
    if !own_cached {
        return None;
    }
    let id = scene_id_by_name();
    Some(if cached() {
        SceneCache::Cache(id)
    } else {
        SceneCache::Uncache(id)
    })
}

/// A call `GUISystem::CloseScreen` 0x00523FF0 makes on the closed scene's movie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseCall {
    /// `ScaleformManager::StopMovie` 0x00511940 by the scene's movie name (scene +0x74), the call at 0x0052402D.
    Stop,
    /// `ScaleformManager::RemoveMovie` 0x005151C0, the call at 0x00524059: the movie's view goes, and its definition
    /// too when `erase_definition`.
    Remove { erase_definition: bool },
}

/// `GUI::GUISystem::CloseScreen` 0x00523FF0: the calls it makes on a scene's movie. `scene_found` is whether `Scene`
/// (slot 0x60, 0x00523FD0) answered a scene for the id `SceneIdByName` (slot 0x30, 0x00523ED0) gave the name;
/// `has_manager` whether the system has its `ScaleformManager` (+0x120); with either missing nothing is done
/// (0x00524012, 0x0052401D). `cached` is whether that id is in the system's cached scenes (+0x6C, `VectorContains`
/// 0x008663A0 at 0x0052403F), read only once the movie is stopped: a cached scene keeps its definition (0x00524048).
///
/// The host holds every definition for the run, as though every scene were cached (`CONVERTED` in
/// `paragon/src/ui/gui.rs`, whose doc gives the reason).
pub fn close_screen(scene_found: bool, has_manager: bool, cached: impl FnOnce() -> bool) -> Vec<CloseCall> {
    if !scene_found || !has_manager {
        return Vec::new();
    }
    vec![
        CloseCall::Stop,
        CloseCall::Remove {
            erase_definition: !cached(),
        },
    ]
}
