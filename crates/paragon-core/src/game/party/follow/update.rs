//! Timed follow planning, catch-up speeds and regrouping after conversations.

use super::{
    FollowState, Ground, SLOTS, issue_move, leader_perceives, reset_catch_up, set_catch_up, should_move, slot_of,
    slot_raw, would_be, would_be_location,
};
use crate::game::Game;
use crate::game::combat::perception::distance_2d;
use crate::game::combat::{is_creature, perception};
use crate::game::commands::{Location, MOVE_TO_LOCATION};
use crate::game::party::follower_info::for_script_get_follow_party_leader;
use crate::game::party::membership::members;
use crate::game::party::selection::controlled;
use crate::math::Vec3;
use crate::world::World;

/// The follow is planned again this often, seconds (0x00B05774).
pub(super) const PERIOD: f32 = 0.5;
/// The sides swap at most this often, seconds (0x00C1CED0).
const FLIP_EVERY: f32 = 0.26;
/// A spot this near the follower isn't issued (0x00ADDC94).
const NEAR: f32 = 1.0;

/// `PartyFollow::Update` (0x00760DC0), one plan of the follow: nothing for a dead controlled creature; else the
/// catch-up reset, and in explore or combat each active member, then each non-party follower, other than the controlled
/// creature is looked at on the slot it counts behind it. One that follows, with the party not holding, that should
/// move ([`should_move`]), on a slot under 11 and more than 1 m on the ground from its walking slot is sent there:
/// perceived by the leader, its catch-up set and its move under way retargeted in place (the two vectors, flags 3 and 1
/// set, flag 6 cleared, nothing else written), a finished move left alone, anything else replaced by a new running
/// move; not perceived, its commands cleared, turned as the leader and jumped to its arrival slot.
///
/// Left:
/// - 0x00760F38, the appearance record's test (+0x7B0 not null): the record lives as long as the creature does
///   (`per_space`'s +0x7B0), so the kind is all that is tested.
/// - 0x00760FB5, the signed slot test, which lets a negative slot through: `GetFollowerSlot` counts one only for the
///   head member behind a controlled creature outside the active party, which the game does not make (`ShouldMove`
///   would read its slot lengths out of range at 0x00760A87); [`slot_of`] gives none and the follower is passed over.
pub(crate) fn follow_update(game: &mut Game<'_>, ground: Option<Ground>) {
    let leader = controlled(game.world.party_state());
    let Some(l) = game.world.place(leader) else { return };
    let (area, leader_orientation) = (l.area, l.orientation);
    if game.world.creature_dead(leader) {
        return;
    }
    // `ResetCatchUp` (0x00760C60), after the leader's tests and before the mode's (0x00760E2E).
    reset_catch_up(game.world);
    if !game.world.game_mode_controller().mode().is_explore_or_combat() || game.world.party_state().hold {
        return;
    }
    // Follow orders and jumps queue their events, so the membership lists stay in place during this pass.
    // Borrow each id briefly so issuing its order can mutate the world.
    let membership = &game.world.party_state().membership;
    let (active, non_party) = (membership.active().len(), membership.non_party().len());
    for index in 0..active {
        let follower = game.world.party_state().membership.active()[index];
        follow_member(game, ground, leader, follower, area, leader_orientation);
    }
    for index in 0..non_party {
        let membership = &game.world.party_state().membership;
        let follower = membership.non_party()[index];
        if !membership.active().contains(&follower) {
            follow_member(game, ground, leader, follower, area, leader_orientation);
        }
    }
}

fn follow_member(
    game: &mut Game<'_>,
    ground: Option<Ground>,
    leader: u32,
    follower: u32,
    area: u32,
    leader_orientation: Vec3,
) {
    // A creature with its appearance record (0x00760F32, 0x00760F3F: +0x7B0 not null), the leader left out
    // (0x00760F53). The record lives as long as the creature does (`per_space`'s +0x7B0), so the test is the kind's
    // alone: whether the member is active is not asked.
    if follower == leader || !is_creature(game.world, follower) {
        return;
    }
    let Some(slot) = slot_of(game.world, follower, leader) else {
        return;
    };
    // Its follow flag (`ForScript_GetFollowPartyLeader` 0x00632A80): TRUE for one with no follower-map entry.
    if !for_script_get_follow_party_leader(game.world, follower)
        || slot >= SLOTS
        || !should_move(game.world, game.tables, follower, leader, slot)
    {
        return;
    }
    let Some(spot) = would_be_location(game, follower, leader, slot as i32, false, ground) else {
        return;
    };
    let here = game.world.place(follower).map_or(spot, |o| o.position);
    // CALL 0x0067A000 at 0x00760FFF.
    if distance_2d(spot, here) <= NEAR {
        return;
    }
    if leader_perceives(game.world, leader, follower) {
        // `SetCatchUp` first (0x00761031), before the command's tests: a finished move gets its catch-up too.
        set_catch_up(game.world, leader, follower);
        // The walk's second test (0x0076104B, after the type test at 0x00761038; DAOLib 7713a03 PARTY.md): a
        // current move with no sub-action left (its walk done, waiting for its step's end, `World::finished`) is
        // left alone, neither retargeted nor replaced. The type test reads the command begun alone:
        // `GetCurrentCommandType` (0x0073C600) takes it from the current record (`[+0x2DC]`, which
        // `CSCommandHandler::Start` fills at 0x00742DCD and `Commands::EndShared` empties at 0x007469DF), not from
        // the queue (+0x2CC) that `StartNextCommand` (0x0073C7D0) pops. So a move queued and not yet begun is no
        // move here: it goes the other way (0x007610A4), replaced by a new one.
        let finished_move = game.world.finished(follower)
            && game
                .world
                .orders(follower)
                .and_then(|o| o.current.as_ref())
                .is_some_and(|c| c.kind == MOVE_TO_LOCATION);
        if finished_move {
            return;
        }
        let at = Location {
            area,
            position: spot,
            facing: 0.0,
            orientation: None,
        };
        issue_move(game, follower, at, true, false, 0);
        return;
    }
    // Far behind: its commands cleared, turned to the leader's orientation vector normalized in 3-D (0x00761111
    // `Vector3::Normalized`, `CCObject::SetOrientation` at 0x0076111C: a tilted leader's tilt kept), and a jump to
    // its slot of the arrival formation in the leader's area. WouldBeLocation's SlotLocation with arrival 1
    // (0x00760810 to 0x007605B0): for a follower in an area, the walk test to the leader's place (+0x120,
    // 0x00760846) and the safe place about it where there is none.
    let Some(spot) = would_be_location(game, follower, leader, slot as i32, true, ground) else {
        return;
    };
    // The turn is kept on the object, not `place`d: the host would put the follower back where
    // it stood after carrying out the jump. (The host shows the jump, not the turn.)
    // `ForScript_ClearAllCommands(1, 0)` (0x007610F7-0x00761102): hard, a static command kept.
    let tables = game.tables;
    game.world.clear_all_commands_hard(tables, follower);
    if let Some(o) = game.world.place_mut(follower) {
        o.orientation = leader_orientation.normalized();
    }
    // `QueueJumpToLocation` (0x0073D080) with (spot, area, 1, 1, 0): reachable, in front, the follower's own facing
    // the jump's second vector.
    let tables = game.tables;
    game.world
        .queue_jump_to_location(tables, follower, spot, area, true, true, false);
}

/// The sides swapped (0x0062EB50), at most once in 0.26 s, the next plan put off a second.
pub fn flip_sides(world: &mut World) {
    flip_formation(&mut world.party_state_mut().follow);
}

/// Flip the formation in the party's follow record when its cooldown has elapsed.
pub fn flip_formation(state: &mut FollowState) {
    if state.since_flip > FLIP_EVERY {
        state.swapped = !state.swapped;
        state.timer = -PERIOD;
        state.since_flip = 0.0;
    }
}

/// The next frame plans the follow (`CCParty::ForceReplan` 0x0062EB90): the drive's alone (0x007A8E1F, 0x007A8F6D). A
/// click or a script's move leaves the 0.5 s clock's phase as it is: the follow's first plan after a new move comes at
/// the clock's next turn.
pub fn replan(world: &mut World) {
    world.party_state_mut().follow.timer = PERIOD;
}

/// `CCParty::CatchUpMembers` (0x006326C0), run at a conversation's end (GameModeDialog's leave): unless the party
/// holds, every member of the active list but the controlled creature (no slot limit, 0x006326E7) that the controlled
/// creature is no longer perceived by, by the member's own perception range and the ray between their eyes
/// (`IsStillPerceived` with its third argument 0, 0x0063279B; `view` and `ray` are as
/// [`crate::game::combat::perception::still_perceived_in_own_range`]'s), is set on its walking slot at once
/// (GetFollowerWouldBeLocation, then `CCObject::SetPosition(spot, 0)`, 0x006327DA:
/// [`crate::world::placement::set_position`], so the member is snapped to the ground and out of an overlap there, and
/// its regions and the areas of effect it carries follow it).
pub fn party_after_conversation(
    game: &mut crate::game::Game<'_>,
    ground: Option<Ground>,
    view: &dyn Fn(&World, u32, u32) -> bool,
    ray: &dyn Fn(&World, u32, u32) -> bool,
) {
    let (world, tables) = (&mut *game.world, game.tables);
    if world.party_state().hold {
        return;
    }
    let leader = controlled(world.party_state());
    for member in members(world) {
        if member == leader
            || world.get(member).is_none()
            || perception::still_perceived_in_own_range(world, member, leader, view, ray)
        {
            continue;
        }
        // The slot past the table is the leader's own place here (GetSafeLocation within 4 m in the exe: 0x00632640's
        // note).
        let spot = match usize::try_from(slot_raw(world, member, leader)) {
            Ok(slot) if slot < SLOTS => would_be(world, leader, slot, false, ground),
            _ => world.place(leader).map(|l| l.position),
        };
        let Some(spot) = spot else { continue };
        crate::world::placement::set_position(world, tables, member, spot, false); // CALL 0x00695540 at 0x006327DA
    }
}
