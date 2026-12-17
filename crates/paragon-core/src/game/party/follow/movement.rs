//! Creation and retargeting of the party's move commands.

use crate::game::Game;
use crate::game::carry_out::SubAction;
use crate::game::commands::queue;
use crate::game::commands::{CommandData, FLAG_PLAYER, FLAG_REGOAL, FLAG_RUN, Location, MOVE_TO_LOCATION};
use crate::game::data_arrays::put;
use crate::math::Vec3;

/// `QueueMoveToLocation` stores the start delay in milliseconds in int 0 (0x0069EFC8).
pub const MOVE_DELAY: usize = 0;

/// Gives a creature a move to `spot`, as the follow (0x0069EF30) and a click (0x006ADF70) do: a
/// move under way retargeted in place (no COMMAND_COMPLETE), else a new one queued after a hard clear
/// (commands.gda row 20), its start put off `delay_ms`. Only the follow first removes the command
/// numbered 20 ([`FOLLOW_REMOVED_COMMAND`]). `run` its flag 1, `player` its flag 6.
pub fn issue_move(game: &mut Game<'_>, o: u32, spot: Location, run: bool, player: bool, delay_ms: i32) {
    // The move's float 0: the click's own distance (0, `MoveGroupTo`'s FLDZ at 0x00638A73 and 0x00638CBD), the follow's
    // 1e-6.
    let distance = if player { 0.0 } else { FOLLOW_MOVE_DISTANCE };
    let Some(obj) = game.world.orders_mut(o) else { return };
    // A move under way retargeted in place (0x006ADF70; the follow's own at 0x00761042): the click's also sets the
    // command's player flag to 1 (its +0x10), the follow's writes flag 6 = 0.
    if let Some(c) = obj.current.as_mut().filter(|c| c.kind == MOVE_TO_LOCATION) {
        // The new goal in vector 0 alone, the command's vector 1 kept: the click's writes the command's (0x006ADF70, its
        // last `SetVector(0, ..)`), the follow's its sub-action's, which the walk here reads off the command.
        put(&mut c.vectors, 0, Vec3::ZERO, spot.position);
        c.set_flag(FLAG_RUN, run);
        c.set_flag(FLAG_PLAYER, player);
        if player {
            // The click takes ownership (+0x10 = 1, 0x006ADF95) and replaces the start delay and distance
            // (SetInteger at 0x006AE030, SetFloat at 0x006ADFFF). A follow keeps both (0x00761042-0x0076109C).
            c.player_issued = true;
            c.set_int(MOVE_DELAY, delay_ms);
            put(&mut c.floats, 0, 0.0, distance);
        }
        // Both retargets set the sub-action's flag 3 (0x006ADF70, 0x00761042): the move update searches afresh.
        c.set_flag(FLAG_REGOAL, true);
        // A restored walk can still hold the old destination, even while waiting to start.
        // Use the new order for the next search and keep the live record's other fields intact.
        for step in obj.sub_actions.entries_mut() {
            let SubAction::MoveToLocation(walk) = &mut step.action else {
                continue;
            };
            walk.place = None;
            if player {
                walk.range.0 = distance;
            }
            if step.record.kind != 0 {
                let data = &mut step.record.data;
                data.set_vector(0, spot.position);
                data.set_vector(1, spot.position);
                data.set_flag(FLAG_RUN, i32::from(run));
                data.set_flag(FLAG_PLAYER, i32::from(player));
                data.set_flag(FLAG_REGOAL, 1);
                if player {
                    data.set_int(MOVE_DELAY, delay_ms);
                    data.set_float(0, distance);
                }
            }
            break;
        }
        return;
    }
    if !player {
        // The follow's `ForScript_RemoveCommand(0x14)` first (0x007610A4-0x007610A8).
        let tables = game.tables;
        game.world.for_script_remove_command(tables, o, FOLLOW_REMOVED_COMMAND);
    }
    // The click's (`006ae063`-`006ae08b`: its distance, flag 6 its own argument, the delay, front 0, static 0, player
    // issued 1, override -1, flags 9 and 12 clear) and the follow's (`007610ad`-`007610d0`: distance 1e-6, flag 6
    // clear, delay 0, front 0, static 0, player issued 0, override -1, flag 9 clear, flag 12 set) calls. Flag 12's only
    // reader is 0x007A3810 (0x007A39F4, DAOLib 4a63d23 PARTY.md): a party mover whose way is blocked by the controlled
    // creature has 0x006A9430(1) called and the step answers 2, so the follow move ends as done, not blocked
    // (`in_way::judge`). With override -1 QueueCommand takes commands.gda's row 20, whose 2 in both columns is a hard
    // clear (ClearAllCommands(1, 0), DAOLib 4a63d23 COMBAT.md "Queuing it clears the queue"): the queued non-static
    // commands freed, a current non-static one ended -2 whatever its sub-action; a static one (an effect's 32) stays
    // current and the move waits behind it. Only the click's is the player's, raising PLAYER_COMMAND_ADDED.
    queue_move_to_location(
        game,
        o,
        spot,
        QueuedMove {
            run,
            distance,
            player,
            delay_ms,
            front: false,
            is_static: false,
            player_issued: player,
            behaviour: -1,
            pushed: false,
            follow: !player,
        },
    );
}

/// What `PartyFollow::Update` hands `CCObject::ForScript_RemoveCommand` before it queues a follower's new move (`PUSH
/// 0x14` at 0x007610A4). It is the move's type, 20, but `ForScript_RemoveCommand` (0x0073C9E0) compares it with a
/// command's sequence number (the word +0, as `ScriptCommand::REMOVECOMMAND` passes it at 0x0066EB74; the type is the
/// byte +2, `GetCurrentCommandType` 0x0073C600): the follower's command numbered 20 is what goes, whatever its type.
/// The move that follows clears the rest by commands.gda's row, so all the call adds is a static command numbered 20
/// taken out of the queue.
const FOLLOW_REMOVED_COMMAND: u64 = 20;

/// The distance the party's follow gives its new moves (`QueueMoveToLocation`'s float 0, the float 1e-6 at 0x00B1CE64,
/// loaded at 0x007610AD).
const FOLLOW_MOVE_DISTANCE: f32 = 1e-6;

/// What `CCCreature::QueueMoveToLocation` (0x0069EF30) is given beside the creature and the place, each where it puts
/// it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QueuedMove {
    /// The data's flag 1 (`0069ef81 PUSH 0x1`).
    pub run: bool,
    /// The data's float 0 (`0069ef9a PUSH 0x0`).
    pub distance: f32,
    /// The data's flag 6 (`0069efb6 PUSH 0x6`), [`FLAG_PLAYER`].
    pub player: bool,
    /// The data's int 0 (`0069efc4 PUSH 0x0`), the start's delay in milliseconds: here [`MOVE_DELAY`].
    pub delay_ms: i32,
    /// QueueNewCommand's front argument.
    pub front: bool,
    /// QueueNewCommand's static argument (the record's +0xC).
    pub is_static: bool,
    /// QueueNewCommand's player argument (the record's +0x10), which raises PLAYER_COMMAND_ADDED.
    pub player_issued: bool,
    /// QueueNewCommand's override: the add behaviour, -1 for commands.gda's row.
    pub behaviour: i32,
    /// The data's flag 9 (`0069efd2 PUSH 0x9`), the push's mark.
    pub pushed: bool,
    /// The data's flag 12 (`0069efe0 PUSH 0xc`), the follow's ([`crate::ai::in_way::FLAG_FOLLOW`]).
    pub follow: bool,
}

/// `CCCreature::QueueMoveToLocation` (0x0069EF30): a new move to `spot` (vector 0 alone, `SetVector(0, ..)`) with
/// the data `m` gives, filed by `QueueNewCommand(20, data, front, static, player issued, override)` (0x0073D000,
/// [`crate::game::commands::queue::queue_new_command`]). The exe answers 1 whatever comes of it; false here only where
/// there is no such object.
pub fn queue_move_to_location(game: &mut Game<'_>, o: u32, spot: Location, m: QueuedMove) -> bool {
    let mut flags = vec![false; crate::ai::in_way::FLAG_FOLLOW + 1];
    flags[FLAG_RUN] = m.run;
    flags[FLAG_PLAYER] = m.player;
    flags[crate::ai::in_way::FLAG_PUSHED] = m.pushed;
    flags[crate::ai::in_way::FLAG_FOLLOW] = m.follow;
    queue::queue_new_command(
        game,
        o,
        CommandData {
            kind: MOVE_TO_LOCATION,
            ints: vec![m.delay_ms],
            floats: vec![m.distance],
            vectors: vec![spot.position],
            flags,
            is_static: m.is_static,
            player_issued: m.player_issued,
            ..CommandData::default()
        },
        m.behaviour,
        m.front,
    )
}
