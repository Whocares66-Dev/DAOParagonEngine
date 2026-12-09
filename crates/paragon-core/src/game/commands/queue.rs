//! An object's command queue: commands added by their behaviour, started, stepped, completed, cleared and restored.

mod clearing;
mod completion;
mod enqueue;
mod lifecycle;
mod orders;

#[cfg(test)]
pub(crate) use enqueue::{ADD_HARD_CLEAR, CommandsGda};
pub(crate) use enqueue::{clear, queue_command_back, queue_script_command};
pub use enqueue::{queue_command_front, queue_new_command, queue_player_command};
pub use orders::{Orders, PLAY_INTERRUPTIBLE_FLAG};
pub(crate) use orders::{filter_move_result, move_blocked_by_hold_position, queue_index};

#[cfg(test)]
mod tests;
