//! The party following its controlled creature while exploring (#34): the engine's, not the
//! scripts' (ai_main_h_2.nss:750-757 leaves a follower out of combat alone "as [commands](crate::game::commands) will
//! conflict with the engine follow commands"). As lib-agent-2 read the exe (2026-10-18, the party
//! update 0x00630F60 and the follow update 0x00760DC0, ShouldMove 0x00760980, WouldBeLocation
//! 0x00760810; not seen in play):
//!
//! - every 0.5 s, in GM_EXPLORE or GM_COMBAT, for each active member then each non-party follower
//!   other than the controlled creature: one MoveToLocation, always run, to its slot of the walking
//!   formation (0x00C0D240), or the one it has retargeted in place;
//! - the slot is its place in the active party less one, the controlled creature skipped, the
//!   non-party followers after the party; slot 11 and up doesn't follow;
//! - the formation uses the leader's last movement direction, falling back to its facing before the first step. The
//!   sides swap with the party's byte +0x450 (a steering turn past 90 degrees, a click behind);
//! - it sets off past its personal space + the slot's length + 2 m from the leader's path's end
//!   while it moves, + 2 m more from a standing leader; a spot within 1 m isn't issued;
//! - not with the follow flag off (SetFollowPartyLeader) or HoldPositions; a player's order (a
//!   click's move), a fight (combat state, an attack) and anything else but idling, an animation or
//!   a follow move are left alone, unless the leader no longer perceives the follower (60 m, another
//!   area): then its commands are cleared and it jumps (JumpToLocation) to its slot of the arrival
//!   formation (0x00C0D2F0);
//! - in a conversation nobody follows (the mode); at its end, the members out of reach are put on
//!   their slots (0x006326C0).
//!
//! The leader is the controlled creature (party.rs's `controlled`), not `GetPartyLeader`'s. The host
//! gives the creatures' movement (`Motion`) and its walk grid's NearestFree (`Data::nearest_free`, which a slot's
//! free ground asks for the follower's own mover), and carries out the commands as any others.
//!
//! The player's orders to the selection (DAOLib dev/PARTY.md, "Orders to the selected"): a move
//! (`group_move`, 0x006389F0) sends the controlled creature to the point and each other selected
//! creature to its walking slot about it, each start put off 300 ms more than the last's; an attack
//! (0x00712830's case 4) is gui/explore_actions.rs's `perform_action_on_target`.
//!
//! A slot past 10 (GetSafeLocation within 4 m, `would_be_location`) is the leader's own place where the host has no
//! walk grid (only GetFollowerWouldBeLocation asks it, as the update skips such a slot).

mod eligibility;
mod formation;
mod movement;
mod player_orders;
mod update;

use crate::game::Game;
use crate::game::party::selection::controlled;
use crate::math::{Vec2, Vec3};
use crate::scripting::delivery;

pub use eligibility::reset_catch_up;
pub(crate) use eligibility::{leader_perceives, set_catch_up, should_move};
#[cfg(test)]
pub(crate) use formation::slot_offset_location;
pub use formation::{
    forward, get_follower_would_be_location, jump_spot, place_in_party_formation, place_near_controlled_in_formation,
    slot_of, slot_offset,
};
pub(crate) use formation::{slot_length, slot_location, slot_raw, would_be_location};
pub use movement::{MOVE_DELAY, QueuedMove, issue_move, queue_move_to_location};
pub use player_orders::{CLICK_SOUND, CLICK_SOUND_INDEX, MovePressed, group_move, move_click, move_destination};
use update::PERIOD;
pub(crate) use update::follow_update;
pub use update::{flip_formation, flip_sides, party_after_conversation, replan};

/// The party's follow state: its 0.5 s accumulator (party +0x224), the time since the sides last
/// swapped (+0x228) and whether they are swapped (the byte +0x450 being 0).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FollowState {
    pub timer: f32,
    pub since_flip: f32,
    pub swapped: bool,
}

/// Installed once on first use and retained through changes of control and party membership.
#[derive(bevy_ecs::component::Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct LastMoveOrder(pub LastOrder);

/// A steering's last kept move order (`PlayerSteering::MoveToPoint` 0x00764020, the stores at 0x00764131): the real
/// clock's reading in whole milliseconds as `GetTickCount` gives it (`CALL 0x0041E870` at 0x00764040, a 32-bit count
/// that wraps), and the point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LastOrder {
    pub tick: u32,
    pub point: Vec3,
}

/// The leader's movement direction (+0xAB0) survives a stop or a turn in place.
/// Only a moving leader has a destination for ShouldMove (0x00760A06).
#[derive(bevy_ecs::component::Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    /// Reference for the formation distance, absent when standing.
    pub destination: Option<Vec3>,
    /// MovementPath +0x30, used by MoveToPoint even before the first waypoint is ready.
    pub path_goal: Vec3,
    pub direction: Vec2,
}

impl Motion {
    /// What the follow reads of a creature's own movement (`PartyFollow::ShouldMove` 0x00760980, `WouldBeLocation`
    /// 0x00760810): it stands while its controller's state (+0xB20) is idle or turning in place (0 or 4); else it moves,
    /// and the start distance is measured from the stored goal (`MovementPath` +0x30) only when the path has more than
    /// one waypoint and the creature is not driven (+0xB24), else from its own place (0x00760A06..0x00760A33).
    /// WouldBeLocation reads the heading stored by FollowPath (0x00A64484) or Drive even after SetState(0)
    /// (0x00A6383F) clears the drive. It uses the leader's facing when no such heading exists.
    pub fn of<N>(walker: &crate::ai::movement::movement_controller::MovementController<N>, at: Vec3) -> Option<Self> {
        use crate::ai::movement::Motion as State;
        let direction = walker.move_dir;
        let follows_path = !walker.driven && walker.path.len() > 1;
        let path_goal = match &walker.search {
            Some(search) => search.goal(),
            // A complete route supplied directly by the host has no incremental search.
            None if follows_path => walker.path[walker.path.len() - 1],
            None => Vec3::ZERO,
        };
        let destination = match walker.motion {
            State::Idle | State::Turning if direction == Vec2::ZERO && path_goal == Vec3::ZERO => return None,
            State::Idle | State::Turning => None,
            State::Moving | State::Stopping => Some(if follows_path { path_goal } else { at }),
        };
        Some(Self {
            destination,
            path_goal,
            direction,
        })
    }
}

/// The walking formation (0x00C0D240): each slot's offset from the leader, metres, x to its right
/// and y ahead.
pub const WALKING: [(f32, f32); 11] = [
    (-1.5, -1.0),
    (1.5, -1.0),
    (0.0, -2.5),
    (-1.5, -4.0),
    (1.5, -4.0),
    (-3.0, -2.0),
    (3.0, -2.0),
    (-1.0, -3.0),
    (1.0, -3.0),
    (-3.5, -1.0),
    (3.5, -1.0),
];

/// The arrival formation (0x00C0D2F0), a jump's and an area's arrival's.
pub(crate) const ARRIVAL: [(f32, f32); 11] = [
    (-1.0, -0.5),
    (1.0, -0.5),
    (0.0, -1.0),
    (-2.0, -1.0),
    (2.0, -1.0),
    (-3.0, -1.0),
    (3.0, -1.0),
    (-1.0, -2.0),
    (1.0, -2.0),
    (-3.0, -2.0),
    (3.0, -2.0),
];

/// How many slots follow.
pub const SLOTS: usize = 11;

/// The host projects a game position only when SetCatchUp needs it.
pub type OnScreen<'a> = dyn FnMut(&crate::world::World, Vec3) -> bool + 'a;

/// The party's follow, its clock moved on by `seconds` (the party update 0x00630F60): planned every
/// 0.5 s while the party has another member or a non-party follower.
///
/// The party update is run by the controlled creature's own update (`CCCreature::Update` 0x006BE4B0 at 0x006BE85A, in
/// the statue block, `this` the controlled creature), with that update's seconds (`ObjectTimer` +8): it waits for the
/// creature's turn in the time slice (`World_Update` 0x0064B010): the host calls it at that turn, between the rings and
/// the heartbeat.
pub fn party_follow(game: &mut Game<'_>, seconds: f32, on_screen: &mut OnScreen<'_>) {
    // Called from the controlled creature's statue block, which its turn runs (`Turn::party_update`).
    let leader = controlled(game.world.party_state());
    // The update's seconds are its `ObjectTimer` milliseconds times the double at 0x00AE7118 (0x006BE5B8,
    // `[ESP+0x28]`), which `CCParty::Update` adds raw to both clocks at its head: `update_secs`, all the time since the
    // creature's last update. The call is the statue block's (0x006BE85F the controlled flag, 0x006BE876), so only an
    // update that runs it counts.
    let seconds = game.world.update_secs(leader, seconds);
    let state = &mut game.world.party_state_mut().follow;
    state.timer += seconds;
    state.since_flip += seconds;
    if state.timer <= PERIOD {
        return;
    }
    state.timer = 0.0;
    // The party's size (`GETPARTYSIZE` 0x0062F9D0, the member list's length) or the non-party list (+0x260) as it
    // stands, any id in it, with no test of what it names (0x00630FD2-0x00630FEA): a list holding only a party member
    // or a gone creature still plans the follow, which then finds no one to move.
    let membership = &game.world.party_state().membership;
    if membership.active().len() > 1 || !membership.non_party().is_empty() {
        follow_update(game, on_screen);
    }
    inventory_full(game);
}

/// The pack found full (+0x4A9, 0x00630FF8) is taken at the party update's half-second step, after the follow: the flag
/// cleared (0x00631005) and EVENT_TYPE_INVENTORY_FULL delivered at once to the module (`GetModule` 0x005D4FC0, its id
/// the event's creator, the entry's caller and its receiver; `DeliverNow` CALL 0x00631084). The target field is not
/// written (the creator at 0x0063106C alone), and the module's handler sets none, so its script reads -1.
fn inventory_full(game: &mut Game<'_>) {
    if !std::mem::take(&mut game.world.party_state_mut().inventory_full) {
        return;
    }
    let module = game.world.module();
    if game.world.get(module).is_none() {
        return;
    }
    let e = crate::scripting::event_types::inventory_full::party_update(module);
    if let Err(error) = delivery::run_on_object(game, module, e) {
        game.print(format!("INVENTORY_FULL: {error}"));
    }
}
