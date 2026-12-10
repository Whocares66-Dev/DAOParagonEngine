//! Snapshots of the running game for save capture.
pub(crate) mod audio_state;
pub(crate) mod looping;
pub(crate) mod save_slots;

pub use paragon_data::save::capture::{area_record, game_record, read, save_file, saves_dir, write};
