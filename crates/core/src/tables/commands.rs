//! commands (m2da_base 94, Commands): one row a command type, as `CCObject::QueueCommand` 0x0073CD10 and the hold
//! position read it.

use super::table;

table! { commands = 94 {
    /// The clear a command of the row's type makes as it is queued with the override -1, where the command under way is
    /// of another type; 0, no clear, where absent: `CCObject::QueueCommand` 0x0073CD10 stores 0 before its read
    /// (0x0073CDF5).
    add_behavior: Int "AddBehavior" 0xED36668A, absent 0;
    /// The same, where the command under way is of the row's type (`GetCurrentCommandType`, 0x0073CE08); 0 where
    /// absent, as `add_behavior`.
    add_behavior_self: Int "AddBehaviorSelf" 0x7569547A, absent 0;
    /// Whether a party member's own command of the row's type is held by the party's HoldPositions; false where absent:
    /// `Command::RespectsHoldPosition` 0x007420F0 reads into a byte it set to 0 first.
    respect_hold_position: Bool "RespectHoldPosition" 0x60BA01ED, absent false;
} }
