//! What the interface's movies are told of the mouse, and when: the engine's `ScaleformManager` rules, with no player
//! behind them so each can be tested alone (the host, `paragon/src/ui/gui.rs`, applies the calls these give).
//!
//! What was taken from where (addresses are the GOG exe's; DAOLib dev/GUI.md for the scene flags):
//! - `MouseToViewport` 0x00510850: [`mouse_to_viewport`].
//! - `MouseOverInterface` 0x00511420: [`Pointer::over_interface`].
//! - `GuiMovie::SendMouseMove` 0x00518860: [`mouse_move_target`].
//! - `SendMouseMoves` 0x00515680: [`Pointer::send_mouse_moves`], with `GuiMovie::SyncButtons` 0x00518BD0:
//!   [`sync_buttons`].
//! - `StopMovie` 0x00511940: [`stop_movie`], with `GuiMovie::FinishSceneFromGame` 0x00518CD0: [`finish_scene`].
//! - `DeliverAllTokens` 0x00511CA0, `GuiMovie::DeliverTokens` 0x00519B00 and `MovieRecord::Step` 0x0051ADA0:
//!   [`runs_in_load`].
//! - `HasViewportChanged` 0x00523A80: [`ViewportCache::changed`], with the cache's start from `GUISystem::GUISystem`
//!   0x00524240: [`ViewportCache::gui_system`].
//! - `MessageRegistry::DeliverPosted` 0x004D8380: [`next_posted`].
//! - `GUIScene::OnNotified` 0x00A55A70: [`gui_scene_on_notified`].
//!
//! Containers: the hit list (+0x80), the drag list (+0x90) and the capture (+0xA0) are vectors of movie records in the
//! exe; here they hold the host's movie indexes. The hit list's order is seen (the walk is front to back and the front
//! is the last), so it keeps the order the host gives; the drag list's order is seen only in the order of the moves,
//! which is kept. The exe's bounds-checked accesses answer a default element for an index out of range; every index
//! here is in range by construction.

mod buttons;
mod routing;
mod scenes;
mod viewport;

#[cfg(test)]
mod scene_tests;
#[cfg(test)]
mod tests;

pub use buttons::{ButtonCall, DOUBLE_CLICK, after_mouse_up, held_mask, mouse_up, sync_buttons};
pub use routing::{Call, MovieInfo, Pointer};
pub use scenes::{
    CloseCall, FLAG_LOADING, FLAG_MODAL, HIDE_INSIDE, HIDE_POINT, HIDE_STEP, HideCall, SCENE_B_BOOK, SCENE_B_CLICK,
    SCENE_B_OUTRO, SCENE_B_WORLD_OFF, STATE_FINISHED, STATE_SHOWN, SceneCache, StopCall, close_screen, finish_scene,
    finish_scene_from_game, gui_scene_on_notified, hide_movie, in_layer_order, next_posted, runs_in_load, scene_b,
    scene_flags, scene_layer, stop_movie,
};
pub use viewport::{OFF_SCREEN, OUTSIDE, Viewport, ViewportCache, mouse_move_target, mouse_to_viewport};
