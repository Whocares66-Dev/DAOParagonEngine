//! script.ldf's `EVENT_TYPE_HEARTBEAT2`: a creature's heartbeat interval passed, queued to it by its world update.

use crate::game::data_arrays::Float;

/// Its type number (0x51).
pub const KIND: i32 = 81;

/// The seconds summed since the last beat (+0xC9C, `SetFloat(0, ..)` at 0x006BE918).
pub const SECONDS: Float = Float::at(0);
