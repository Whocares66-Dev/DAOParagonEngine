//! The rules that choose which of the gate's groups are on: the movies' commands ([`ContextCommand`], DAOLib
//! dev/GUI.md's fscommand table), each game mode's group ([`mode_group`]), the tutorial's ([`training_group`]) and the
//! cursor's ([`explore_update_input_context`] in the explore and combat modes, [`update_input_context`] in the others).
//! The mode switch and the frame apply them (explore.rs); the app hands in the movies' commands and what the pick
//! found.

mod commands;
mod cursor;
mod game_mode;

pub use commands::{ContextCommand, apply, filter_keyboard_input, set_keyboard_filter};
pub use cursor::{
    CursorContext, ExploreCursor, explore_update_input_context, is_cursor_party_member, update_input_context,
};
pub use game_mode::{mode_group, training_group};
