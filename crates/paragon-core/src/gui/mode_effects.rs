//! What the game modes do on entering, leaving and updating, beyond the controller's switch ([`super::game_mode`]): the
//! loading mode's kinds, phases, failure and acceptance, character creation's pause, the party picker's opening and
//! closing, the fly camera's clip planes, the screen set under the GUI mode. Read from the GOG exe for the exe ledger
//! (GameModes, #169): `GameModeLoading` 0x006C51E0 to 0x006C9680, `GameModeCharGen` 0x00719540/0x00719690,
//! `GameModePartyPicker::Update` 0x0076C720, `GameModeFlyCam` 0x0076D4A0/0x0076D560, `GameModeGUI::SetScreen`
//! 0x007183C0.
//!
//! The input groups each mode's enter and leave activate are the app's (`input/contexts.rs`); what the host does at
//! each step (the load's work, the screens) stays the host's. These are the rules it follows.

mod camera;
mod character_generation;
mod credits;
mod loading;
mod party_picker;
#[cfg(test)]
mod tests;

pub use camera::{
    distance_to_focus_2d, enter_clears_pull_in, fly_cam_clip, fly_cam_clip_change, leave_resets_camera,
    loading_enter_retargets_camera,
};
pub use character_generation::{CharGenEnter, CharGenMode, game_mode_char_gen_entered};
pub use credits::{
    BASE_CREDITS_ENTRY, CreditEntry, count_newlines, credits_file_name, handle_message_refresh_credit_entries_message,
    handle_message_show_credits_message, return_to_start_menu_credits_name,
};
pub use loading::{
    FAIL_BAD_SAVE, FAIL_CHARACTER, FAIL_LOAD_AREA, FAIL_NO_IFO, FAIL_POPUP_BUTTON, FAIL_POPUP_EVENT, FAIL_VERSION,
    LOAD_KIND_NO_ARRIVAL, LoadFailure, LoadKind, LoadPhase, LoadRequest, LoadingFlags, accepts_load_request, fail_load,
};
pub use party_picker::{PICKER_COVER_WAIT, PICKER_LEVEL_LABEL, PartyPickerPhase, PickerStep};
