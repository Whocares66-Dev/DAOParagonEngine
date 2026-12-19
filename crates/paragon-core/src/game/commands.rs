//! Commands and locations (dev/plan.md, workstream 6). A command is one of the engine's
//! structures (script.ldf's ENGINE_STRUCTURE_2): what a creature is to do, made by a
//! constructor (`CommandPlayAnimation`, `CommandWait`, `CommandMoveToLocation`, ...) and given
//! with `AddCommand`. Each object keeps a queue and a current command; the host carries the
//! current one out (Paragon's animation and walking) and says how it ended, and the object's
//! script is sent `EVENT_TYPE_COMMAND_COMPLETE` with the command's type and status, as
//! `rules_core` reads it (its integers 0, 1 and 2: type, status, sub-command).
//!
//! A location is ENGINE_STRUCTURE_1: an area, a position and a facing.

use crate::game::data_arrays::{put, put_at};
use crate::math::{Quat, Vec2, Vec3};
use crate::world::World;
pub mod animation;
pub mod interact;
pub mod queue;
pub mod saved;
pub(crate) mod script_commands;

#[cfg(test)]
pub(crate) mod contract_tests;

use crate::scripting::value::OBJECT_INVALID;

/// The type byte of a location's handle and a command's (ENGINE_STRUCTURE_1 and 2, 0x10 up).
pub(crate) const LOCATION: u8 = 0x11;
pub(crate) const COMMAND: u8 = 0x12;

/// script.ldf's `COMMAND_TYPE_*` of the commands made here.
pub(crate) const JUMP_TO_OBJECT: i32 = 9;
pub const JUMP_TO_LOCATION: i32 = 10;
pub const WAIT: i32 = 13;
pub const PLAY_ANIMATION: i32 = 14;
pub const MOVE_TO_LOCATION: i32 = 20;
pub const MOVE_TO_OBJECT: i32 = 21;
/// More of commands.gda's rows, which script.ldf leaves unnamed.
pub const ATTACK: i32 = 1;
pub const START_CONVERSATION: i32 = 18;
pub(crate) const MOVE_TO_POINTS: i32 = 22;
pub const USE_ABILITY: i32 = 25;
pub const USE_OBJECT: i32 = 31;
pub const INTERACT: i32 = 37;
/// `CCObject::IsNotDeathblowing` (0x006953C0) is the current command's type not being this.
pub const DEATHBLOW: i32 = 38;
pub const SHEATHING: i32 = 39;
pub(crate) const SWITCH_WEAPON_SETS: i32 = 40;
pub(crate) const TURN: i32 = 41;
/// commands.gda's `Drive` (33, `CCObject::QueueDriveCommand` 0x006A21C0): its end is the move-to-object end
/// (0x00746DD0).
pub const DRIVE: i32 = 33;
pub(crate) const FLY: i32 = 42;
/// commands.gda's `ExecuteEffect` (32): the engine's own command that shows a creature's top effect, queued by the
/// effects' `CCObject::QueueEffectAnimation` (0x006977C0) through `CCObject::QueueExecuteEffect` (0x00695F20): at the
/// front, static. Its start (0x00742B70) adds sub-action 51 (`CSSubActionHandler::ExecuteEffect` 0x007AAC10) for a
/// creature alone; its end is `Commands::ExecuteEffectEnd` (0x00747250). The host carries the sub-action out (paragon's
/// performer).
pub const EXECUTE_EFFECT: i32 = 32;
/// script.ldf's COMMAND_TYPE_EQUIP_ITEM and UNEQUIP_ITEM.
pub(crate) const EQUIP_ITEM: i32 = 29;
pub(crate) const UNEQUIP_ITEM: i32 = 30;

/// script.ldf's `EVENT_TYPE_COMMAND_COMPLETE`.
pub const COMMAND_COMPLETE: i32 = crate::scripting::event_types::command_complete::KIND;
/// script.ldf's `COMMAND_FAILED_PATH_ACTION_REQUIRED`: the move's path search answered 6, a door in the way.
pub const PATH_ACTION_REQUIRED: i32 = -9;
/// script.ldf's `COMMAND_SUCCESSFUL`, `COMMAND_FAILED_COMMAND_CLEARED`.
pub const SUCCESSFUL: i32 = 1;
pub const CLEARED: i32 = -2;
/// What a command ends with when its start handler answered 0 and queued no sub-action (a deathblow's refused start,
/// `Commands::DeathblowStart` 0x00745E10 at 0x00745EAF and 0x00745F3D): `CSCommandHandler::Start` (0x00742DA0) marks
/// the command current and returns the handler's answer, which `StartNextCommand` (0x0073C7D0) drops; the command then
/// has no sub-action (+0x14 == 0), `RunCurrentCommand` (0x0073CB60) answers 1 and the next step's head ends it with
/// `ClearCurrentCommand(1, 1, 1, 0)` (`CCObject::StepCommands` 0x0073D320 at 0x0073D377): COMMAND_SUCCESSFUL, not a
/// failure.
pub(crate) const START_REFUSED_END: i32 = SUCCESSFUL;

/// The command types the start table has a handler for (`CSCommandHandler::Initialize` 0x00747480 fills a table of 43
/// slots, 0xAC bytes, zeroed first): every type from 1 to 0x2A but 0x22 and 0x23. The invalid type 0 has none.
const START_HANDLER_TYPES: std::ops::RangeInclusive<i32> = 1..=0x2A;
/// The two types inside the table with no start handler.
const NO_START_HANDLER: [i32; 2] = [0x22, 0x23];

/// Whether `CSCommandHandler::Start` (0x00742DA0) starts a command of this type: its slot of the start table is not
/// null (`CMP dword [EAX + EBP*4], 0; JE` at 0x00742DBD). A command of a type with none is popped off the queue by
/// `StartNextCommand` (0x0073C7D0) and then neither made current nor ended: it is gone with no COMMAND_COMPLETE. A type
/// past the table reads beyond it in the exe; it is taken as having none.
pub(crate) fn has_start_handler(kind: i32) -> bool {
    START_HANDLER_TYPES.contains(&kind) && !NO_START_HANDLER.contains(&kind)
}

/// A place: its area, its position in the game's axes, its facing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Location {
    pub area: u32,
    pub position: Vec3,
    pub facing: f32,
    /// The orientation vector where it is not the flat unit direction of `facing`, which is all a place made from a
    /// facing has (the exe's `CScriptLocation` holds a vector, DAOLib dev/script_commands/locations.md): `Some` for the
    /// default location's empty vector (0, 0, 0: `IsLocationValid` reads it, `GetOrientationFromLocation` gives it),
    /// for a normalized one with a z (`SetLocationOrientation`), for an object's own (`Location::of`) and for the
    /// script command Location's (0x0065ACE0: `FromAngle` of the script facing, y negated). Every writer of `facing`
    /// clears it.
    pub orientation: Option<Vec3>,
}

impl Location {
    /// The exe's default `CScriptLocation` (0x007ABD00): both vectors zero and the area OBJECT_INVALID; its empty
    /// orientation reads back as the facing -90 (the zero vector normalized is (1, 0, 0), locations.md).
    pub fn empty() -> Self {
        Self {
            area: OBJECT_INVALID,
            position: Vec3::ZERO,
            facing: -90.0,
            orientation: Some(Vec3::ZERO),
        }
    }

    /// Where an object is, as `GetLocation` (0x0065B2A0) copies it: its position, its orientation vector (+0x130) as it
    /// is and its area. The facing is the vector's as `GetFacingFromLocation` (0x0065B630) reads it: normalized first,
    /// so a vector of squared length 1e-6 or less is (1, 0, 0), -90.
    pub fn of(o: &crate::world::state::object::place::Place) -> Self {
        Self {
            area: o.area,
            position: o.position,
            ..Self::default()
        }
        .with_vector(o.orientation)
    }

    /// The same place with the orientation vector `v`, kept as it is.
    pub(crate) fn with_vector(self, v: Vec3) -> Self {
        Self {
            facing: v.normalized().to_angle(),
            orientation: Some(v),
            ..self
        }
    }

    /// Its orientation vector as the exe's `CScriptLocation` holds it (+0x10): the vector kept, else the flat unit
    /// direction of its facing (`Vector::FromAngle` 0x004EAE30, (-sin a, cos a, 0)). `SetLocation`, `CreateObject` and
    /// `JumpToLocation` copy it to an object raw (`CCObject::SetOrientation` 0x00694CE0 at 0x0065B4A3, 0x00669734,
    /// 0x007A4359), so a default location's (0, 0, 0) is stored as (0, 0, 0).
    pub fn vector(&self) -> Vec3 {
        self.orientation.unwrap_or_else(|| Vec3::from_angle(self.facing))
    }

    /// The way sub-action 42 turns to (`CSSubActionHandler::Turn` 0x007A6BA0: `TurnToward(owner, data, vector 0, -1,
    /// 1)` at 0x007A6BF4, its vector 0 the command's vector 1 that `MoveToLocationStart` 0x00745630 copies in,
    /// unfiltered): its orientation vector ([`Self::vector`]); none for one whose squared length in three dimensions is
    /// under [`crate::game::combat::attack::turn_toward::TURN_NO_WAY_SQUARED`], which `TurnToward` (0x007A51F0, the
    /// compare at 0x007A521F) answers 1 at once. One straight up has a length, so it turns: its ground direction (0, 0)
    /// normalized is (1, 0, 0), the engine's -90.
    pub fn turn(&self) -> Option<Vec3> {
        let v = self.vector();
        (v.length_squared() >= crate::game::combat::attack::turn_toward::TURN_NO_WAY_SQUARED).then_some(v)
    }

    /// Its position and orientation vector as a command's vectors 0 and 1, which `CommandMoveToLocation` (0x0066F080:
    /// `SetVector(1, ..)` at 0x0066F1D2 of the location's +0x10), `CommandFly` (0x0066F5C0), `CommandJumpToLocation`
    /// (0x00670010) and `CCObject::QueueJumpToLocation` (0x0073D080) set
    /// whatever the vector is, the zero one too.
    pub fn command_vectors(&self) -> Vec<Vec3> {
        vec![self.position, self.vector()]
    }
}

/// A sub-action of the command under way as a save keeps it (`SAC1`; the exe's sub-action record, 0x00744FC0): its
/// type, its two bytes, its elapsed and last elapsed milliseconds, its duration (0 untimed), the delay still to spend,
/// and its data's ints. Durations on the creature's own clock, not stamps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Subaction {
    pub kind: u32,
    pub flag: bool,
    pub interruptable: u8,
    pub elapsed_ms: i32,
    pub last_ms: i32,
    pub length_ms: i32,
    pub delay_ms: i32,
    /// The sub-action's data, the exe's `CDataArrays`: flag 0 is the handlers' "set up done" (DAOLib dev/SAVES.md :98);
    /// the lists the host's sub-actions do not use are kept as a save held them and written back as they are (an
    /// animation's four floats, a move's vectors).
    pub data: crate::game::data_arrays::DataArrays,
}

/// The sub-action types the host resumes (`CSSubActionHandler`'s numbers: DAOLib dev/script_commands/commands.md):
/// a wait (36) and an animation (37). Sub-action 50 is the ability's or attack's COMMAND_PENDING step.
pub const SUBACTION_WAIT: u32 = 36;
pub(crate) const SUBACTION_ANIMATION: u32 = 37;
/// The swing (1), the conjure (7) and the move through points (52).
pub(crate) const SUBACTION_SWING: u32 = 1;
pub(crate) const SUBACTION_CONJURE: u32 = 7;
/// An attack's shot (2, `ShotPending` 0x007A6490) and side turn attack (13, `AttackPendingTurn` 0x007A3440), as
/// `AttackPrepare` (0x007A6150) adds them.
pub(crate) const SUBACTION_SHOT: u32 = 2;
pub(crate) const SUBACTION_AIM_WAIT: u32 = 6;
pub(crate) const SUBACTION_TURN_ATTACK: u32 = 13;
/// The walks and the turns after them: to a melee ring or a use spot (4, `ApproachMelee` 0x007AA560), to within range
/// of an object (15, `ApproachRanged` 0x007AA200) or of a point (14, `MoveToLocation` 0x007A99B0); toward an object
/// (39) or a point (40). An ability's approach is made of them too (0x00743F50, DAOLib dev/ABILITIES.md).
pub(crate) const SUBACTION_APPROACH_MELEE: u32 = 4;
pub(crate) const SUBACTION_APPROACH_OBJECT: u32 = 15;
pub(crate) const SUBACTION_APPROACH_POINT: u32 = 14;
pub(crate) const SUBACTION_TURN_OBJECT: u32 = 39;
pub(crate) const SUBACTION_TURN_POINT: u32 = 40;
/// The ability's cast (ABILITY_CAST_START and the impact, `UseAbility` 0x007A7440).
pub(crate) const SUBACTION_CAST: u32 = 8;
pub const SUBACTION_MOVE_POINTS: u32 = 52;
pub(crate) const SUBACTION_PENDING: u32 = 50;
/// ExecuteEffect's, which shows a creature's top effect (0x007AAC10).
pub(crate) const SUBACTION_EXECUTE_EFFECT: u32 = 51;

/// `CCObject::GetCurrentCommandType` (0x0073C600): the type of the command the object is doing, 0 with none under way
/// (0x0073C60A) or no object. The exe reads the first word of the object's `CurrentActionQueue` (+0x2DC, two loads at
/// 0x0073C600 and 0x0073C606), which `CSCommandHandler::Start` (0x00742DA0) writes when the object's own step starts a
/// command (`StartNextCommand` 0x0073C7D0 from `StepCommands` 0x0073D320). The commands waiting are another list
/// (+0x2CC), which this function leaves alone: between `QueueCommand` (0x0073CD10) and the owner's next step a command
/// is queued, none is under way, and the answer is 0.
pub(crate) fn current_command_type(world: &World, o: u32) -> i32 {
    world.orders(o).and_then(|o| o.current.as_ref()).map_or(0, |c| c.kind)
}

/// A command: its type and its arguments, each kind by index as the constructor took them (an
/// animation's id, loops, play-next and blend-in; a wait's milliseconds; a move's place and run).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommandData {
    /// Which command this is, so `RemoveCommand` finds it in a queue: its sequence number, 1 to 65535
    /// (`World::next_command_id`), 0 for none.
    pub id: u64,
    pub kind: i32,
    pub ints: Vec<i32>,
    pub floats: Vec<f32>,
    pub objects: Vec<u32>,
    pub strings: Vec<String>,
    /// Its flags by index, as the exe's parameter block keeps them (`CDataArrays` +0xC: a move's
    /// run in flag 1, ...: DAOLib dev/script_commands/commands.md); none set where none is given.
    pub flags: Vec<bool>,
    /// A static command (the record's +0xC), which `RemoveCommand` does not clear while it is
    /// under way: `CommandFly`'s alone of the constructors (commands.md).
    pub is_static: bool,
    /// The player's command (the record's +0x10): `QueueNewCommand`'s player argument (0x0073D000), 1 from
    /// `QueuePlayerCommand` (0x0073D060), a click's move (`MoveToLocation`, CALL 0x006AE08B, and its retarget's store
    /// at 0x006ADF95) and a push aside (CALL 0x006AC20B); 0 from the party's follow (CALL 0x007610D0) and a script's.
    /// It raises PLAYER_COMMAND_ADDED, `GetCommandIsPlayerIssued` reads it, the hold position spares it, and a save
    /// keeps it (field 0x4156, read at 0x00744E6C). Not a move's data flag 6 ([`FLAG_PLAYER`]), which the click sets
    /// from its own argument.
    pub player_issued: bool,
    /// A command whose end raises no COMMAND_COMPLETE: the record's +8 clear (`Commands::EndShared` 0x00746900 tests it
    /// at 0x007469EA before `SendCommandComplete`). The constructor sets it (0x00741F1D, so every script's command
    /// sends one); `QueueNewCommand`'s last argument (0x0073D000, stored at 0x0073D03A) clears it for the engine's own
    /// idle commands: the idle twitch's PlayAnimations (0x006AB838, 0x006AB8C5) and the weapons' Sheathing of
    /// `RecheckWeaponsDrawn` (0x006A865E), `EnterCombat` (0x006ABB0F) and `LeaveCombat` (0x006ABD15). A copy keeps it
    /// (0x00741F30); a save does not (`Command::Read` 0x00744DF0 reads no +8), so a loaded command sends one.
    pub silent: bool,
    /// The data's vectors (`CDataArrays::SetVector` 0x00A5A9B0), each kept as set and a vector not set absent (a
    /// reader's `GetVector` 0x00A59F10 answers the zero vector there): a turn's direction ([`command_turn`]); a move's,
    /// a flight's and a jump's place, vector 0 its position and vector 1 its orientation ([`Location::command_vectors`]),
    /// where a move `QueueMoveToLocation` (0x0069EF30) builds has vector 0 alone ([`Self::location`]); an ability's
    /// point in vector 0; a move through places' places from vector [`POINTS_FIRST_VECTOR`] on ([`Self::points`]).
    pub vectors: Vec<Vec3>,
    /// The data's quaternions (`CDataArrays` +0x1C). No command's maker sets one (the class has no setter for the
    /// list), so they are a save's alone: read whole with the rest of the block (`CDataArrays::ReadFromSave`
    /// 0x00A5BAD0, the list `SavegameDataarrayQuaternion`), written back as they are (`WriteToSave` 0x00A5AA60), and
    /// the last list `CDataArrays::Equals` (0x00A5A3A0) compares.
    pub quaternions: Vec<Quat>,
}

/// The first of a move through places' places among its vectors: vector 5 + i is place i, its position alone
/// (`CommandMoveToMultiLocations` 0x00673280, `SetVector(i + 5, ..)`), the five before it never set.
const POINTS_FIRST_VECTOR: usize = 5;

/// A move through places' vectors: the places' positions from [`POINTS_FIRST_VECTOR`] on, the gap before them the
/// zero vector (the resize's fill).
pub(crate) fn points_vectors(places: impl IntoIterator<Item = Vec3>) -> Vec<Vec3> {
    std::iter::repeat_n(Vec3::ZERO, POINTS_FIRST_VECTOR)
        .chain(places)
        .collect()
}

/// The least product of seconds and 1000 that no int holds (2^31), from which `_ftol2_sse`'s CVTTSD2SI (0x008E3505)
/// answers the lowest int, as it does for a NaN.
const WAIT_MS_PAST_AN_INT: f32 = 2_147_483_648.0;

/// `ScriptCommand::COMMANDWAIT` (0x0066FDB0): keep whole milliseconds in int 0 (0x0066FE83).
/// Nonpositive seconds become zero. NaN survives the comparison (0x0066FE52) and, like an overflowing
/// product, gives the lowest int at the CVTTSD2SI (0x008E3505) after the x87's 24-bit multiply.
pub fn command_wait(seconds: f32) -> CommandData {
    let seconds = if seconds <= 0.0 { 0.0 } else { seconds };
    let product = seconds * paragon_math::time::MS_PER_SECOND;
    let ms = if product < WAIT_MS_PAST_AN_INT {
        product as i32
    } else {
        i32::MIN
    };
    CommandData {
        kind: WAIT,
        ints: vec![ms],
        ..CommandData::default()
    }
}

/// What `ScriptCommand::COMMANDTURN` (0x0066E9D0) multiplies the direction's y by (`FMUL double ptr [0x00AF0E48]` at
/// 0x0066EAA3): the script facing's mirror of the engine's `Vector3::FromAngle`.
const COMMAND_TURN_Y_SCALE: f32 = -1.0;

/// `ScriptCommand::COMMANDTURN` (0x0066E9D0): CommandTurn(fFacing)'s command, type 41 (`Command::SetType(0x29)` at
/// 0x0066EAC5), not static (+0xC zeroed at 0x0066EACA), its one datum vector 0, the script facing's direction:
/// `Vector3::FromAngle(fFacing)` (0x004EAE30, (-sin a, cos a, 0)) with its y times -1 (0x0066EAA3), so (-sin a, -cos a,
/// 0). No float is kept: GetCommandFloat of it answers 0.
pub fn command_turn(facing: f32) -> CommandData {
    let Vec2 { x, y } = Vec3::from_angle(facing).xy();
    CommandData {
        kind: TURN,
        vectors: vec![Vec3::new(x, y * COMMAND_TURN_Y_SCALE, 0.0)],
        ..CommandData::default()
    }
}

/// A facing as the exe reads one back from a location's orientation (`GetFacingFromLocation`,
/// `Vector::ToAngle` 0x004EE570: atan2(-x, y) in degrees, DAOLib dev/script_commands/
/// locations.md): from -180 to 180, 180 itself kept.
pub(crate) fn facing_from(facing: f32) -> f32 {
    let f = facing.rem_euclid(360.0);
    if f > 180.0 { f - 360.0 } else { f }
}

/// Between the engine angle an object and a location keep here (`Place::facing`, `Location::facing`: degrees,
/// orientation (-sin a, cos a), 0 along +y, the exe's `Vector::FromAngle`/`ToAngle` 0x004EAE30, 0x004EE570) and the
/// script facing (bMirrorYAxis TRUE, script.ldf's DIRECTION_*: orientation (-sin a, -cos a), 0 south): each is 180
/// minus the other, from -180 to 180 (DAOLib dev/script_commands/posorient.md, "Two angle conventions"; locations.md).
/// The map is its own inverse.
pub fn mirror_facing(facing: f32) -> f32 {
    facing_from(180.0 - facing)
}

/// What `GetFacingFromLocation` (0x0065B630) multiplies the unit orientation's y by (`FMUL double ptr [0x00AF0E48]` at
/// 0x0065B68C): the script facing's mirror of the engine's `Vector3::ToAngle`.
const FACING_FROM_LOCATION_Y_SCALE: f32 = -1.0;

/// `ScriptCommand::GETFACINGFROMLOCATION` (0x0065B630): the script facing of a location, read from its orientation
/// vector (+0x10, [`Location::vector`]). The vector is made unit (`Vector3::Normalized` 0x00451A30: (1, 0, 0) for one
/// of squared length 1e-6 or less, so the empty one reads -90), its y times [`FACING_FROM_LOCATION_Y_SCALE`], and its
/// angle taken (`Vector3::ToAngle` 0x004EE570, atan2(-x, y) in degrees): from -180 to 180. A tilt does not change it,
/// and (0, 1, 0) reads -180, its -x being -0.
pub(crate) fn get_facing_from_location(l: &Location) -> f32 {
    let v = l.vector().normalized();
    Vec3::new(v.x, v.y * FACING_FROM_LOCATION_Y_SCALE, v.z).to_angle()
}

/// #34: a move's flag 1, run.
pub const FLAG_RUN: usize = 1;
/// #34: a move's flag 6, given by the player: the click's move sets it (0x006ADF70, for the
/// controlled creature and each member moved with it), CommandMoveToLocation (559) never (it sets
/// flags 1 and 10 only); the engine's party follow (follow.rs) leaves such a move alone, where it
/// retargets its own or a script's (lib-agent-2's party-rules reading).
pub const FLAG_PLAYER: usize = 6;
/// A move's flag 3, the move sub-action's "goal chosen again": `MoveToLocation` (0x006ADF70) and `PartyFollow::Update`
/// (0x00761042) set it when they retarget a move under way in place (the new goal in vector 1), and `MoveUpdate`
/// (0x007A9130) takes it as the order to search a path afresh (`bVar9`, 0x007A9240: stop the walker, free the path,
/// `RequestPath`) and clears it right after the request (`SetFlag(3, 0)`, 0x007A9307). Whether the goal moved is not
/// asked: a retarget to the spot it already has searches again.
pub(crate) const FLAG_REGOAL: usize = 3;
/// script.ldf's `EVENT_TYPE_PLAYER_COMMAND_ADDED` (0x5E): a player's order queued (`World::add_command`).
pub const PLAYER_COMMAND_ADDED: i32 = crate::scripting::event_types::player_command_added::KIND;
/// CommandMoveToLocation's flag 10, bDeactivateAtEnd (0x0066F080, lib-agent-2's reading): popped only
/// when the call passes more than 2 arguments, which a compiled call always does here (the
/// machine checks each call's count against script.ldf's 3).
pub(crate) const FLAG_DEACTIVATE: usize = 10;

impl CommandData {
    /// Whether two commands are equal as the script's EQUAL finds them (`Command::operator==`, 0x007420A0): the same
    /// type, sequence number and static flag, then the same data in the exe's canonical layout ([`Self::to_saved`]) as
    /// `CDataArrays::Equals` (0x00A5A3A0) finds it, list by list ([`crate::game::data_arrays::script_lists_equal`]).
    pub(crate) fn script_equals(&self, other: &Self) -> bool {
        use crate::game::data_arrays::script_lists_equal as same;
        const PLAY_ANIM_FLAG_CLEAR: [bool; 5] = [false, false, false, false, false];
        const PLAY_ANIM_FLAG_SET: [bool; 5] = [false, false, false, false, true];
        const USE_ABILITY_DEFAULT_VECTORS: [Vec3; 1] = [Vec3::ZERO];

        fn saved_flags(c: &CommandData) -> &[bool] {
            if c.kind == PLAY_ANIMATION {
                if c.int(2) != 0 {
                    &PLAY_ANIM_FLAG_SET
                } else {
                    &PLAY_ANIM_FLAG_CLEAR
                }
            } else {
                &c.flags
            }
        }
        fn saved_vectors(c: &CommandData) -> &[Vec3] {
            if c.kind == USE_ABILITY && c.vectors.is_empty() {
                &USE_ABILITY_DEFAULT_VECTORS
            } else {
                &c.vectors
            }
        }
        self.kind == other.kind
            && self.id == other.id
            && self.is_static == other.is_static
            && same(saved_flags(self), saved_flags(other))
            && same(self.saved_floats(), other.saved_floats())
            && self.with_saved_ints(|a| other.with_saved_ints(|b| same(a, b)))
            && same(&self.objects, &other.objects)
            && same(&self.strings, &other.strings)
            && same(saved_vectors(self), saved_vectors(other))
            && same(&self.quaternions, &other.quaternions)
    }

    /// Its place, vector 0 the position and vector 1 the orientation vector as it is kept
    /// ([`Location::with_vector`]); none without vector 0. A command keeps no area: a jump's is its object 0
    /// ([`Self::object`]), so the place's is OBJECT_INVALID. A data with vector 0 alone (a move `QueueMoveToLocation`
    /// 0x0069EF30 builds: a click's, a follow's, a push aside's) reads the zero vector as vector 1 (`GetVector`
    /// 0x00A59F10's default, which `MoveToLocationStart` 0x00745630 copies), so it turns not at all, as a zero one set
    /// does; the two stay apart in the data and so in a save.
    pub fn location(&self) -> Option<Location> {
        let position = *self.vectors.first()?;
        let place = Location {
            area: OBJECT_INVALID,
            position,
            ..Location::default()
        };
        Some(place.with_vector(self.vectors.get(1).copied().unwrap_or(Vec3::ZERO)))
    }

    /// A move through places' places, vector [`POINTS_FIRST_VECTOR`] on (0x00673280).
    pub fn points(&self) -> &[Vec3] {
        self.vectors.get(POINTS_FIRST_VECTOR..).unwrap_or_default()
    }

    /// Its flag `index`, false where none is given.
    pub fn flag(&self, index: usize) -> bool {
        self.flags.get(index).copied().unwrap_or(false)
    }

    /// Its int `index` as held here, 0 where none is given (not the exe's layout: [`Self::get_integer`]).
    pub fn int(&self, index: usize) -> i32 {
        self.ints.get(index).copied().unwrap_or(0)
    }

    /// Sets its flag `index`, the flags before it kept or false.
    pub fn set_flag(&mut self, index: usize, value: bool) {
        put(&mut self.flags, index, false, value);
    }

    /// Its integer `index` as the exe's parameter block holds it (`CDataArrays::GetInteger` 0x00A5A220): the ints of
    /// [`Self::to_saved`]'s layout, where a wait keeps its whole milliseconds in int 0 (`CommandWait` 0x0066FDB0), an
    /// attack its forced result in int 2 (0x0066E710) and an animation its eight ints (0x0066FC20).
    /// `QueueMoveToLocation` keeps its delay in int 0 (0x0069EFC8). The script constructor (0x0066F080)
    /// sets no ints. `GetCommandInt` (0x0066EC70) reads 0 past the list.
    pub(crate) fn get_integer(&self, index: usize) -> i32 {
        self.with_saved_ints(|ints| ints.get(index).copied().unwrap_or(0))
    }

    /// Its float `index` as the exe's parameter block holds it (`CDataArrays::GetFloat` 0x00A5A250): the floats of
    /// [`Self::to_saved`]'s layout; 0.0 at or past the list's end, the index compared unsigned (`JNC` at 0x00A5A26C,
    /// `FLDZ` at 0x00A5A279). `GetCommandFloat` (0x0066EDB0) reads it.
    pub(crate) fn get_float(&self, index: usize) -> f32 {
        self.saved_floats().get(index).copied().unwrap_or(0.0)
    }

    /// SetCommandFloat writes a separate array even on waits and animations.
    pub(crate) fn set_float(&mut self, index: i32, value: f32) {
        put_at(&mut self.floats, index, 0.0, value);
    }

    /// Sets its integer `index` (`CDataArrays::SetInteger` 0x00A5B710), the integers before it kept or 0.
    pub fn set_int(&mut self, index: usize, value: i32) {
        put(&mut self.ints, index, 0, value);
    }

    /// Its object `index`, OBJECT_INVALID where none is given. A jump to a location's object 0 is its location's area:
    /// `CommandJumpToLocation` (`ScriptCommand::COMMANDJUMPTOLOCATION` 0x00670010) sets it (`CDataArrays::SetObject(0,
    /// ..)` at 0x0067012A, of the location's +0x20) and `CSSubActionHandler::JumpToLocation` (0x007A4100) reads its
    /// area back from it (`GetObject(0)`).
    pub fn object(&self, index: usize) -> u32 {
        self.objects.get(index).copied().unwrap_or(OBJECT_INVALID)
    }

    /// SetCommandObject writes the jump's area at object 0. Index -1 drops the whole list.
    pub(crate) fn set_object(&mut self, index: i32, value: u32) {
        put_at(&mut self.objects, index, 0, value);
    }
}

/// script.ldf's `COMMAND_LOOPING` and `COMMAND_FAILED_INVALID_DATA`.
pub(crate) const LOOPING: i32 = 2;
pub(crate) const INVALID_DATA: i32 = -3;

#[cfg(test)]
mod tests {
    use super::*;

    /// `Command::operator==` (0x007420A0) compares the exe's canonical `CDataArrays` layout: a freshly constructed
    /// `PLAY_ANIMATION` compares equal to its `to_saved`/`from_saved` round-trip and across non-1 truthy `useDefault`
    /// values, while distinct animation flags or `useDefault == 0` compare unequal.
    #[test]
    fn script_equals_compares_canonical_exe_layout() {
        let play = |anim: i32, opt: i32, flag: i32, use_default: i32| CommandData {
            kind: PLAY_ANIMATION,
            ints: vec![anim, opt, flag, use_default],
            ..CommandData::default()
        };

        for (flag, use_default) in [(0, 1), (1, 1), (0, 0), (1, 0)] {
            let fresh = play(640, 2, flag, use_default);
            let restored = CommandData::from_saved(&fresh.to_saved());
            assert!(
                fresh.script_equals(&restored),
                "round-trip mismatch for flag={flag} use_default={use_default}"
            );
        }

        assert!(play(640, 2, 0, 1).script_equals(&play(640, 2, 0, 2)));
        assert!(!play(640, 2, 0, 1).script_equals(&play(640, 2, 0, 0)));
        assert!(!play(640, 2, 0, 1).script_equals(&play(640, 2, 1, 1)));

        let bare_ability = CommandData {
            kind: USE_ABILITY,
            ..CommandData::default()
        };
        let restored_ability = CommandData::from_saved(&bare_ability.to_saved());
        assert!(bare_ability.script_equals(&restored_ability));
    }

    /// `Command::operator==` (0x007420A0) hands the two data blocks to `CDataArrays::Equals` (0x00A5A3A0), whose last
    /// list is the quaternions (+0x1C): a list one command has and the other lacks makes them unequal, two of one
    /// length are equal component by component, and two of different lengths are passed over as equal, as every list
    /// of the block is.
    #[test]
    fn script_equals_compares_the_quaternions_as_the_blocks_last_list() {
        let turned = |quaternions: &[[f32; 4]]| CommandData {
            kind: WAIT,
            quaternions: quaternions.iter().copied().map(Quat::from_array).collect(),
            ..CommandData::default()
        };
        let identity = [0.0, 0.0, 0.0, 1.0];
        let half_turn = [0.0, 0.0, 1.0, 0.0];
        assert!(turned(&[identity]).script_equals(&turned(&[identity])));
        assert!(
            !turned(&[identity]).script_equals(&turned(&[half_turn])),
            "the same length, another quaternion"
        );
        assert!(
            !turned(&[identity]).script_equals(&turned(&[])),
            "one has the list, the other none"
        );
        assert!(
            turned(&[identity]).script_equals(&turned(&[half_turn, identity])),
            "lists of different lengths are not compared"
        );
    }
}
