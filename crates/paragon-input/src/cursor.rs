//! The mouse cursor's rules: which cursor a frame asks for (`SetCursorByName` 0x00415490, `SetCursor` 0x00523960) and
//! the pointer hidden when still in a conversation. The app's input/cursor.rs keeps the window's cursor and reads the
//! files (paragon-data's `cursor_file`).

mod idle;
mod interface;
mod picking;
mod shape;

pub use idle::{IDLE_HIDE_TIME, Idle};
pub use interface::{DRAG_CURSOR, STANDARD, interface_default, set_cursor, set_default_cursor_name};
pub use picking::{NO_POINTER, PICK_INTERVAL_SECONDS, PickCountdown, PickCountdowns, cast_cursor_ray};
pub use shape::{
    Early, HoverStep, INVALID_MOVE, ModeCursor, Picked, STANDARD_PRESSED, cursor_hover_step, early, explore_pick,
    update_cursor_shape,
};
