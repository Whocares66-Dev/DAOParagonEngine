//! script.ldf's `EVENT_TYPE_COMMAND_COMPLETE`: a command finished or was cleared (`EndShared` 0x00746900).

use crate::game::commands::{PATH_ACTION_REQUIRED, SUCCESSFUL, USE_ABILITY, WAIT};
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
/// The path blocker object, there only on `PATH_ACTION_REQUIRED` (`SetObject(2, ..)`): any other result's event has no
/// object 2.
pub const BLOCKER: Object = Object::at(2);

/// `SendCommandComplete` (0x00743DD0): the owner is the creator and object 0. The event is
/// delivered to the owner immediately or queued with its target still unset. Int 2 is set for a UseAbility alone
/// (`CMP byte ptr [EDI + 0x2], 0x19` at 0x00743EA8) and object 2, the owner's path blocker (`blocker`), for the result
/// -9 alone (`CMP dword ptr [ESI + 0x50], -0x9` at 0x00743EC3, `SetObject(2, PathBlocker)` at 0x00743EE8).
///
/// Left: the exe sets object 2 only where the owner is a creature (its slot 0x10 at 0x00743ED4, the `JZ` at
/// 0x00743ED8), leaving another object's -9 with two objects. The caller hands `OBJECT_INVALID` for an owner with no
/// path blocker, which is set here as a creature's blocker of -1 is: a script reads -1 for object 2 either way.
pub fn end_shared(object: u32, kind: i32, status: i32, extra: i32, first_object: u32, blocker: u32) -> EventData {
    let mut e = EventData::from_creator(KIND, object);
    e.data.set(COMMAND, kind);
    e.data.set(STATUS, status);
    if kind == USE_ABILITY {
        e.data.set(EXTRA, extra);
    }
    e.data.set(OWNER, object);
    e.data.set(FIRST_OBJECT, first_object);
    if status == PATH_ACTION_REQUIRED {
        e.data.set(BLOCKER, blocker);
    }
    e
}

/// Wake an idle AI with the same payload as a completed WAIT without a target.
pub fn successful_wait(owner: u32) -> EventData {
    end_shared(owner, WAIT, SUCCESSFUL, 0, OBJECT_INVALID, OBJECT_INVALID)
}

#[cfg(test)]
mod tests {
    use super::{PATH_ACTION_REQUIRED, SUCCESSFUL, USE_ABILITY, WAIT, end_shared};
    use crate::scripting::value::OBJECT_INVALID;

    /// `CSCommandHandler::SendCommandComplete` (`0x00743DD0`) sets object 2 only for the result -9
    /// (`COMMAND_FAILED_PATH_ACTION_REQUIRED`, the `JNZ` at `0x00743ECB`): any other result's event holds the owner and
    /// the command's first object alone, whatever blocker the owner has.
    #[test]
    fn end_shared_sets_the_blocker_only_for_path_action_required() {
        const OWNER: u32 = 10;
        const TARGET: u32 = 20;
        const DOOR: u32 = 30;
        let done = end_shared(OWNER, WAIT, SUCCESSFUL, 0, TARGET, DOOR);
        assert_eq!(done.data.objects(), [OWNER, TARGET]);

        let barred = end_shared(OWNER, WAIT, PATH_ACTION_REQUIRED, 0, TARGET, DOOR);
        assert_eq!(barred.data.objects(), [OWNER, TARGET, DOOR]);

        let no_blocker = end_shared(OWNER, WAIT, PATH_ACTION_REQUIRED, 0, TARGET, OBJECT_INVALID);
        assert_eq!(no_blocker.data.objects(), [OWNER, TARGET, OBJECT_INVALID]);
    }

    /// `CSCommandHandler::SendCommandComplete` (`0x00743DD0`) sets int 2 only when `command->type == USE_ABILITY`.
    #[test]
    fn end_shared_sets_extra_int_only_for_use_ability() {
        let wait = end_shared(10, WAIT, SUCCESSFUL, 99, OBJECT_INVALID, OBJECT_INVALID);
        assert_eq!(wait.data.ints(), [WAIT, SUCCESSFUL]);

        let ability = end_shared(10, USE_ABILITY, SUCCESSFUL, 42, 20, OBJECT_INVALID);
        assert_eq!(ability.data.ints(), [USE_ABILITY, SUCCESSFUL, 42]);
    }
}
