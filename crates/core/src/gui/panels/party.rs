//! The party picker's screen (#147): what it shows (`PartyPicker.*`) and when the mode controller takes its request.
//! Moved from the app's ui/party.rs (#392); the open and close rules are [`crate::game_modes::screens`].

mod camera;
mod clone;
mod entries;
mod marks;
mod picking;
mod screen;

pub use camera::{
    StagePan, handle_message_pan_camera_left_message, handle_message_pan_camera_right_message, set_stage_camera,
};
pub use clone::{StageClone, create_stage_clone, stage_clone_look_slots};
pub use entries::{
    BuiltEntries, ENTRY_ADD_ANIMATION_COLUMN, ENTRY_ADD_SOUND_COLUMN, ENTRY_REMOVE_ANIMATION_COLUMN,
    ENTRY_REMOVE_SOUND_COLUMN, ENTRY_TAG_COLUMN, EntryRow, PickerStageEntry, STAGE_BLEND_TREE_COLUMN,
    STAGE_DEFAULT_STATURE, STAGE_KEY_COLUMN, STAGE_STATURE_COLUMN, STAGE_VFX_COLUMN, build_entries, read_entry_rows,
};
pub use marks::{StageEntry, StageMark, StageMarks, sort_and_place_entries};
pub use picking::{StageHit, pick_entry_under_cursor};
pub use screen::{
    PickerView, fade_message, gui_fade_to_black_loading_on_show, handle_message_exit_party_picker_message,
    kept_pause_lifted, make_stage_current, message,
};
