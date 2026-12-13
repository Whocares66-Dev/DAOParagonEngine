//! script.ldf's `EVENT_TYPE_COMMAND_COMPLETE`: a command finished or was cleared (`EndShared` 0x00746900).

use crate::game::commands::{SUCCESSFUL, WAIT};
use crate::game::data_arrays::{Int, Object};
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;

/// Its type number.
pub const KIND: i32 = 36;

/// The command's type (`SetInteger(0, ..)`).
pub const COMMAND: Int = Int::at(0);
/// The command's completion status (`SetInteger(1, ..)`).
pub const STATUS: Int = Int::at(1);
/// The command's third integer payload (`SetInteger(2, ..)`).
pub const EXTRA: Int = Int::at(2);
/// The command's owner (`SetObject(0, ..)`).
pub const OWNER: Object = Object::at(0);
/// The command's first object parameter, or `OBJECT_INVALID` (`SetObject(1, ..)`).
pub const FIRST_OBJECT: Object = Object::at(1);
/// The path blocker object on `PATH_ACTION_REQUIRED`, else `OBJECT_INVALID` (`SetObject(2, ..)`).
pub const BLOCKER: Object = Object::at(2);

/// `EndShared` (0x00746900): creator and target the owner, ints `(kind, status, extra)`, objects
/// `(owner, first_object, third_object)`.
pub fn end_shared(object: u32, kind: i32, status: i32, extra: i32, first_object: u32, third_object: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = object;
    e.target = object;
    e.data.set(COMMAND, kind);
    e.data.set(STATUS, status);
    e.data.set(EXTRA, extra);
    e.data.set(OWNER, object);
    e.data.set(FIRST_OBJECT, first_object);
    e.data.set(BLOCKER, third_object);
    e
}

/// Wake an idle AI with the same payload as a completed WAIT without a target.
pub fn successful_wait(owner: u32) -> EventData {
    end_shared(owner, WAIT, SUCCESSFUL, 0, OBJECT_INVALID, OBJECT_INVALID)
}
