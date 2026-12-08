//! The creature's attack records (`AttackRecordList`, behind `CCCreature` +0xB54): each hand's result, target and
//! damage effect as `SetAttackResult` leaves them for the swing under way.

use crate::scripting::value::OBJECT_INVALID;

/// One hand's record of an attack, as `SetAttackResult` leaves it: the result (`COMBAT_RESULT_*`, 0 for no attack with
/// the hand), the target (the attack command's object 0), and the id of its damage effect (-1 for none: a miss keeps
/// the effect id the record held).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hand {
    pub result: i32,
    /// The target's object id; `AttackRecord::GetTarget` (0x006A0480) is the object by this id (none for no record),
    /// here `World::get`.
    pub target: u32,
    pub effect: i32,
}

impl Hand {
    /// A hand's record holding no attack: result 0, target and effect -1. `AttackRecordList::Get` (0x00697220) makes a
    /// record so on its first use (0x0069725B-0x00697261), and every command's end leaves both hands so
    /// (`Commands::EndShared` 0x00746900, 0x00746A97-0x00746AB5), so an impact that comes after raises nothing.
    pub const RESET: Self = Self {
        result: 0,
        target: OBJECT_INVALID,
        effect: -1,
    };
}

impl Default for Hand {
    /// The record as it is made on first use, the same as a command's end leaves it ([`Hand::RESET`]).
    fn default() -> Self {
        Self::RESET
    }
}

/// An attacker's two hand records (`GetMainHandAttackRecord` 0x006A0160 and `GetOffHandAttackRecord` 0x006A0170). The
/// times the scripts set and the kept damage effects are the combat record's
/// ([`crate::game::combat::combat_data::CombatData`]).
#[derive(Clone, Debug, Default)]
pub struct AttackRecord {
    pub hands: [Hand; 2],
}

/// What `COMMAND_PENDING` decided: each hand's record.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Swing {
    pub hands: [Hand; 2],
    /// The impact event's string has "|Left" in it
    /// ([`swing_is_main_hand`](crate::game::combat::attack::swing::swing_is_main_hand) false, `0x0069E690` testing the
    /// string at the event's +0x1C): its on-hit weapon is the off hand's item
    /// ([`crate::game::items::item_props::landed_blow`]).
    pub left: bool,
}

impl AttackRecord {
    /// The records a command's end leaves (`Commands::EndShared` 0x00746900, 0x00746A97-0x00746AB5): both hands reset.
    pub fn end_command(&mut self) {
        self.hands = [Hand::RESET; 2];
    }
}
