//! The party following its controlled creature while exploring (#34): the engine's, not the
//! scripts' (ai_main_h_2.nss:750-757 leaves a follower out of combat alone "as [commands] will
//! conflict with the engine follow commands"). As lib-agent-2 read the exe (2026-10-18, the party
//! update 0x00630F60 and the follow update 0x00760DC0, ShouldMove 0x00760980, WouldBeLocation
//! 0x00760810; not seen in play):
//!
//! - every 0.5 s, in GM_EXPLORE or GM_COMBAT, for each active member then each non-party follower
//!   other than the controlled creature: one MoveToLocation, always run, to its slot of the walking
//!   formation (0x00C0D240), or the one it has retargeted in place;
//! - the slot is its place in the active party less one, the controlled creature skipped, the
//!   non-party followers after the party; slot 11 and up doesn't follow;
//! - the formation is turned by the leader's way while it moves, by its facing when it stands; the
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
//! gives the creatures' movement (`Motion`) and where the ground is free (`Ground`), and carries out
//! the commands as any others.
//!
//! The player's orders to the selection (DAOLib dev/PARTY.md, "Orders to the selected"): a move
//! (`group_move`, 0x006389F0) sends the controlled creature to the point and each other selected
//! creature to its walking slot about it, each start put off 300 ms more than the last's; an attack
//! (`party_attack`, 0x00712830's case 4) sends every selected creature at the same target.
//!
//! Departures, each the host's to give later: the walk's free-cell cleanup is the host's walk
//! grid (`Ground`, the spot stepped back toward the leader to walkable ground with a straight
//! line to it), not the follower's own MovementController's IsFree and its search within 2 m;
//! the arrival's GetSafeLocation is not made; a slot past 10 (GetSafeLocation within 4 m) is the
//! leader's own place (`would_be_location`, only GetFollowerWouldBeLocation asks it, as the
//! update skips such a slot); the catch-up value (+0xB0C) has no reader and is not kept; the
//! creature's +0x7B0 record test is taken as "a creature, active"; the attack target a click
//! leaves in a member's combat data (+0xC60 +4, which ShouldMove reads) is not kept, its Attack
//! command alone keeping the follow off; the movers whose effects disable input or movement (mask
//! 0x81) are not left out, those effect flags not being kept.

use crate::combat::attack::per_space;
use crate::commands::{
    ATTACK, CommandData, DEATHBLOW, FLAG_PLAYER, FLAG_RUN, Location, MOVE_TO_LOCATION, PLAY_ANIMATION,
};
use crate::party::{controlled, members_in_order, pool};
use crate::vm::functions::Functions;
use crate::world::{ObjectType, World};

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
pub const ARRIVAL: [(f32, f32); 11] = [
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

/// A follower this far from the leader catches up (0x00AE1998, the double 0x00AE7108), the offset a metre farther
/// adding 1 / 2.5 m/s (0x00760500..).
const CATCH_UP_FROM: f32 = 2.0;
const CATCH_UP_PER: f32 = 2.5;
/// The follow is planned again this often, seconds (0x00B05774).
const PERIOD: f32 = 0.5;
/// The sides swap at most this often, seconds (0x00C1CED0).
const FLIP_EVERY: f32 = 0.26;
/// What the start distance adds to a slot's length (0x00C0D230), and adds again for a standing
/// leader (0x00AE7108).
const MARGIN: f32 = 2.0;
/// A spot this near the follower isn't issued (0x00ADDC94).
const NEAR: f32 = 1.0;
/// A movement direction shorter than this is none: the facing turns the formation (0x00B1CE68).
const UNIT: f32 = 0.99;
/// How far a member stays reachable after a conversation (0x006A8D60's kept range, 2D).
const KEPT: f32 = crate::combat::perception::KEEP_RANGE;
/// The party's follow state: its 0.5 s accumulator (party +0x224), the time since the sides last
/// swapped (+0x228) and whether they are swapped (the byte +0x450 being 0); and the last move
/// order's time and point (the steering's, 0x00764020).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FollowState {
    pub timer: f32,
    pub since_flip: f32,
    pub swapped: bool,
    pub last_order: Option<(f64, [f32; 3])>,
}

/// How a creature moves, as the host's mover has it: where its path ends (the movement
/// controller's +0x30), and its way, a unit vector in x and y (+0xAB0). Kept in
/// `PartyData::motion` only while it walks a path; a creature not in it stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    pub destination: [f32; 3],
    pub direction: [f32; 2],
}

/// Where the ground is free nearest a spot (the first argument) back toward the leader (the
/// second), the host's walk grid's: the engine's IsFree and its search for a free cell within 2 m
/// back toward the leader (0x0073E7F0); `None` keeps the spot as it is.
pub type Ground<'a> = &'a dyn Fn([f32; 3], [f32; 3]) -> Option<[f32; 3]>;

/// A slot's length, its walking offset's (0x00760520): the start distance's part.
pub fn slot_length(slot: usize) -> f32 {
    WALKING.get(slot).map_or(5.0, |(x, y)| x.hypot(*y))
}

/// A slot with the sides swapped (0x007605E2-0x00760611): 0 and 1, then 3 and 4, 5 and 6, ...
fn swap(slot: usize) -> usize {
    match slot {
        0 => 1,
        1 => 0,
        2 => 2,
        s if s % 2 == 1 => s + 1,
        s => s - 1,
    }
}

/// A slot's offset about the leader, x to its right and y ahead, metres (SlotLocation 0x007605B0 and on): the walking
/// formation's, or the arrival's (0x00C0D2F0), the slot taking its neighbour's side while the party's sides are swapped
/// (the byte +0x450 being 0). A slot past the table takes the last.
pub fn slot_offset(slot: usize, arrival: bool, swapped: bool) -> (f32, f32) {
    let slot = if swapped { swap(slot) } else { slot };
    let table = if arrival { ARRIVAL } else { WALKING };
    table[slot.min(SLOTS - 1)]
}

/// A facing (the game's degrees, as `GetFacing`) as a way in x and y: a model looks along its +y at
/// 0, turned anticlockwise (Paragon's walk.rs).
pub fn forward(facing: f32) -> [f32; 2] {
    let r = facing.to_radians();
    [-r.sin(), r.cos()]
}

fn distance_2d(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// A follower's slot behind `leader` as the exe counts it (0x00631D90, checked by lib-agent-2):
/// with i its index in the active party, i - 1, the one at index 0 taking the leader's (L - 1, L
/// -1 for a leader outside it); one not in the party count - 1 + j, j its index among the
/// non-party followers, -1 in neither (so a creature in neither gets count - 2). Negative is past
/// the table, as the exe's unsigned compare takes it.
pub(crate) fn slot_raw(world: &World, follower: u32, leader: u32) -> i32 {
    let party = members_in_order(world);
    let index = |list: &[u32], o: u32| list.iter().position(|&m| m == o).map_or(-1, |i| i as i32);
    match index(&party, follower) {
        0 => index(&party, leader) - 1,
        i if i > 0 => i - 1,
        _ => party.len() as i32 - 1 + index(&non_party(world), follower),
    }
}

/// A follower's slot behind `leader` (0x00631D90): its index in the active party less one, the one
/// at the head taking the leader's place; a non-party follower after the party; none for one past
/// the count.
pub fn slot_of(world: &World, follower: u32, leader: u32) -> Option<usize> {
    if !members_in_order(world).contains(&follower) && !non_party(world).contains(&follower) {
        return None;
    }
    usize::try_from(slot_raw(world, follower, leader)).ok()
}

/// GetFollowerWouldBeLocation's answer (0x00632640 to 0x00760810(..., arrival 0)): the walking
/// slot about `leader` of the slot the exe counts for `o`, whoever it is (`slot_raw`); a slot past
/// 10 is a safe place within 4 m of the leader (GetSafeLocation 0x0073E370), here the leader's own.
pub fn would_be_location(world: &World, o: u32, leader: u32) -> Option<[f32; 3]> {
    let slot = slot_raw(world, o, leader);
    match usize::try_from(slot) {
        Ok(slot) if slot < SLOTS => would_be(world, leader, slot, false, None),
        _ => world.get(leader).map(|l| l.position),
    }
}

/// The non-party followers (AddNonPartyFollower; `CCParty::IsNonPartyFollower` 0x00631870), those in the party left out.
fn non_party(world: &World) -> Vec<u32> {
    let party = members_in_order(world);
    world
        .party_state
        .non_party
        .iter()
        .copied()
        .filter(|f| !party.contains(f) && world.get(*f).is_some_and(|o| o.kind == ObjectType::Creature))
        .collect()
}

/// Where a follower's slot is about `leader` (0x00760810; the offset turned by the leader's yaw and added to its place is
/// `PartyFollow::SlotOffsetLocation`, 0x00A38A40): the leader's place plus the slot's
/// offset, turned by its way while it moves, by its facing when it stands; the sides as the party
/// has them; on free ground where the host has it.
pub fn would_be(world: &World, leader: u32, slot: usize, arrival: bool, ground: Option<Ground>) -> Option<[f32; 3]> {
    let l = world.get(leader)?;
    let moving = world.party_state.motion.get(&leader).map(|m| m.direction);
    let way = moving
        .filter(|d| d[0].hypot(d[1]) >= UNIT)
        .unwrap_or_else(|| forward(l.facing));
    let (x, y) = slot_offset(slot, arrival, world.party_state.follow.swapped);
    let right = [way[1], -way[0]];
    let spot = [
        l.position[0] + x * right[0] + y * way[0],
        l.position[1] + x * right[1] + y * way[1],
        l.position[2],
    ];
    Some(ground.and_then(|g| g(spot, l.position)).unwrap_or(spot))
}

/// `CSSubActionHandler::JumpToObject` (sub-action 32, 0x007A3C80), its creature branch: where `CommandJumpToObject(target)` puts `mover` before the safe-location search (0x007A3D?? to 0x006AA440, DAOLib
/// dev/LOAD_EVENTS.md "Jumping to the leader mid-area", dev/PATHFINDING.md section 8B): a party member that is not the
/// controlled creature, sent to the controlled creature, takes its slot of the arrival formation about it; any other
/// creature target gives a random angle (`RandomSymmetric`) at both personal spaces' distance from it; a target that is not a creature,
/// its own place. The facing is not given here. The host then asks GetSafeLocation within 5 m of the answer.
pub fn jump_spot(f: &mut Functions<'_>, mover: u32, target: u32) -> Option<[f32; 3]> {
    let t = f.world.get(target)?;
    let (kind, at) = (t.kind, t.position);
    if kind != ObjectType::Creature {
        return Some(at);
    }
    let leader = controlled(f.world);
    if target == leader
        && mover != leader
        && let Some(slot) = slot_of(f.world, mover, leader).filter(|s| *s < SLOTS)
    {
        return would_be(f.world, leader, slot, true, None);
    }
    let away = per_space(f, mover) + per_space(f, target);
    // `RandomSymmetric(360)` degrees (0x0073D540 at 0x007A3E32): the stream the fan search shares, from -360 to 359.
    let angle = f.world.random.symmetric(360) as f32;
    let [x, y] = forward(angle);
    Some([at[0] + x * away, at[1] + y * away, at[2]])
}

/// What a creature is doing as the follow reads it: its current command, else its queue's first
/// (0x0073C600); none for idle.
fn doing(world: &World, o: u32) -> Option<&CommandData> {
    world.get(o).and_then(|o| o.current.as_ref().or(o.commands.front()))
}

fn combat_state(world: &World, o: u32) -> i32 {
    world
        .get(o)
        .and_then(|o| o.state.get("combat_state"))
        .copied()
        .unwrap_or(0)
}

/// Whether `leader` perceives `follower` (0x00760940: in its perception list).
fn perceives(world: &World, leader: u32, follower: u32) -> bool {
    world
        .get(leader)
        .is_some_and(|l| l.creature.perceived.contains(&follower))
}

/// Whether a follower is to be moved (0x00760980): past its start distance, and idle, playing an
/// animation or on a move not the player's, out of a fight; or else out of the leader's
/// perception with neither in combat (then jumped).
pub fn should_move(f: &Functions<'_>, follower: u32, leader: u32, slot: usize) -> bool {
    let world = &*f.world;
    let (Some(o), Some(l)) = (world.get(follower), world.get(leader)) else {
        return false;
    };
    let motion = world.party_state.motion.get(&leader);
    let reference = motion.map_or(l.position, |m| m.destination);
    let standing = motion.is_none();
    let start = per_space(f, follower) + slot_length(slot) + MARGIN + if standing { MARGIN } else { 0.0 };
    if distance_2d(o.position, reference) < start {
        return false;
    }
    if doing(world, leader).is_some_and(|c| c.kind == DEATHBLOW) {
        return false;
    }
    // Another area, dead, or fighting (combat state set; an attack is "anything else" below).
    if o.area == l.area && !world.creature_dead(follower) && combat_state(world, follower) == 0 {
        match doing(world, follower) {
            None => return true,
            Some(c) if c.kind == MOVE_TO_LOCATION && !c.flag(FLAG_PLAYER) => return true,
            Some(c) if c.kind == PLAY_ANIMATION => return true,
            _ => {}
        }
    }
    combat_state(world, leader) != 1
        && combat_state(world, follower) != 1
        && !world.creature_dead(follower)
        && !perceives(world, leader, follower)
}

/// `PartyFollow::SetCatchUp` (0x00760460): a follower out of combat (its combat state 0) more than 2 m from the leader, in 3-D,
/// and not on the screen (`IsObjectOnScreen` 0x007C4D20) runs (distance - 2) / 2.5 m/s faster than its run speed until the
/// next plan (0x00AE1998, 0x00AE7108, 0x0076050B).
pub fn set_catch_up(world: &mut World, leader: u32, follower: u32) {
    let (Some(l), Some(o)) = (world.get(leader), world.get(follower)) else {
        return;
    };
    if combat_state(world, follower) != 0 {
        return;
    }
    let d = ((l.position[0] - o.position[0]).powi(2)
        + (l.position[1] - o.position[1]).powi(2)
        + (l.position[2] - o.position[2]).powi(2))
    .sqrt();
    if d > CATCH_UP_FROM && !world.party_state.on_screen.contains(&follower) {
        world
            .party_state
            .catch_up
            .insert(follower, (d - CATCH_UP_FROM) / CATCH_UP_PER);
    }
}

/// Whether a follower follows: its follow flag (SetFollowPartyLeader; a follower-map entry's,
/// made 1, so one in the pool as set, else 1, a non-party follower's always).
fn follows(world: &World, o: u32) -> bool {
    if !pool(world).contains(&o) {
        return true;
    }
    world
        .get(o)
        .and_then(|o| o.state.get("follow_party_leader"))
        .is_none_or(|f| *f != 0)
}

/// The int a move keeps its start's delay in, milliseconds (the click's move's int 0, 0x006ADF70;
/// here after CommandMoveToLocation's run and bDeactivateAtEnd): the host starts the walk then.
pub const MOVE_DELAY: usize = 2;

/// Gives a creature a move to `spot`, as the follow (0x0069EF30) and a click (0x006ADF70) do: a
/// move under way retargeted in place (no COMMAND_COMPLETE), else the queue's moves dropped and a
/// new one queued after a hard clear (commands.gda row 20), its start put off `delay_ms`. `run` its
/// flag 1, `player` its flag 6.
pub fn issue_move(world: &mut World, o: u32, spot: Location, run: bool, player: bool, delay_ms: i32) {
    let spot = spot.unoriented();
    let Some(obj) = world.get_mut(o) else { return };
    // A move under way retargeted in place (0x006ADF70; the follow's own at 0x00761042): the click's also sets the
    // command's player flag to 1 (its +0x10), the follow's writes flag 6 = 0.
    if let Some(c) = obj.current.as_mut().filter(|c| c.kind == MOVE_TO_LOCATION) {
        c.location = Some(spot);
        if c.ints.is_empty() {
            c.ints.push(0);
        }
        c.ints[0] = run.into();
        c.set_flag(FLAG_RUN, run);
        c.set_flag(FLAG_PLAYER, player);
        return;
    }
    // The follow's RemoveCommand(20) first (0x007610A8, 0x0073C9E0).
    obj.commands.retain(|c| c.kind != MOVE_TO_LOCATION);
    // The follow's new move (0x0069EF30's parameters) also has flag 12 set. Its only reader is 0x007A3810 (0x007A39F4,
    // DAOLib 4a63d23 PARTY.md): a party mover whose way is blocked by the controlled creature has 0x006A9430(1) called
    // and the step answers 2, so the follow move ends as done, not blocked (`in_way::judge`). A third maker of moves,
    // 0x006AC20B (front 1, override 2, flag 9 set), is the push of a party member out of a walker's way (`in_way`).
    let mut flags = vec![false; 13];
    (flags[FLAG_RUN], flags[FLAG_PLAYER], flags[crate::in_way::FLAG_FOLLOW]) = (run, player, !player);
    // QueueNewCommand(20, front 0, static 0, player issued, override -1) for both the follow (0x007610B3-0x007610D0)
    // and a click (0x006ADF70): with override -1 QueueCommand takes the row's AddBehaviorSelf when the current command
    // is of the same type, else its AddBehavior (0x0073CDD8-0x0073CDEA); neither the owner nor the player flag chooses.
    // Row 20 has 2 in both, a hard clear (ClearAllCommands(1, 0), DAOLib 4a63d23 COMBAT.md "Queuing it clears the
    // queue"): the queued non-static commands freed, a current non-static one ended -2 whatever its sub-action (an
    // animation, a Wait the scripts gave); a static one (an effect's 32) stays current and the move waits behind it.
    let same = world
        .get(o)
        .and_then(|o| o.current.as_ref())
        .is_some_and(|c| c.kind == MOVE_TO_LOCATION);
    let behaviour = if same {
        MOVE_ADD_BEHAVIOUR_SELF
    } else {
        MOVE_ADD_BEHAVIOUR
    };
    crate::commands::queue::queue_command_back(
        world,
        o,
        CommandData {
            kind: MOVE_TO_LOCATION,
            ints: vec![run.into(), 0, delay_ms],
            location: Some(spot),
            flags,
            ..CommandData::default()
        },
        behaviour,
    );
}

/// commands.gda's (table 94) row 20, Move To Point: its AddBehavior and its AddBehaviorSelf, both 2, a hard clear. The
/// exe passes override -1, so the table's; here the table's values, as `World` carries no tables.
const MOVE_ADD_BEHAVIOUR: i32 = 2;
const MOVE_ADD_BEHAVIOUR_SELF: i32 = 2;

/// The party's follow, its clock moved on by `seconds` (the party update 0x00630F60): planned every
/// 0.5 s while the party has another member or a non-party follower.
///
/// The party update is run by the controlled creature's own update (`CCCreature::Update` 0x006BE4B0 at 0x006BE85A, in the
/// statue block, `this` the controlled creature), with that update's seconds (`ObjectTimer` +8): it waits for the creature's
/// turn in the time slice (`World_Update` 0x0064B010) and is charged to it ([`crate::ai_slice::SliceState::time`]).
pub fn party_follow(f: &mut Functions<'_>, seconds: f32, ground: Option<Ground>) {
    let leader = controlled(f.world);
    if !crate::creature_update::updates_free(f.world, leader) {
        return;
    }
    let _timed = f.world.slice.time(leader);
    let seconds = f.world.update_secs(leader, seconds);
    let state = &mut f.world.party_state.follow;
    state.timer += seconds;
    state.since_flip += seconds;
    if state.timer <= PERIOD {
        return;
    }
    state.timer = 0.0;
    if members_in_order(f.world).len() > 1 || !non_party(f.world).is_empty() {
        follow_update(f, ground);
    }
}

/// One plan of the follow (0x00760DC0).
pub fn follow_update(f: &mut Functions<'_>, ground: Option<Ground>) {
    let leader = controlled(f.world);
    let Some(l) = f.world.get(leader) else { return };
    let (area, facing) = (l.area, l.facing);
    if f.world.creature_dead(leader) {
        return;
    }
    // `ResetCatchUp` (0x00760C60), after the leader's tests and before the mode's (0x00760E2E).
    f.world.party_state.catch_up.clear();
    if !f.world.interface.game_mode.is_explore_or_combat() || f.world.party_state.hold {
        return;
    }
    let mut followers = members_in_order(f.world);
    followers.extend(non_party(f.world));
    for follower in followers {
        if follower == leader || !f.world.get(follower).is_some_and(|o| o.active) {
            continue;
        }
        let Some(slot) = slot_of(f.world, follower, leader) else {
            continue;
        };
        if !follows(f.world, follower) || slot >= SLOTS || !should_move(f, follower, leader, slot) {
            continue;
        }
        let Some(spot) = would_be(f.world, leader, slot, false, ground) else {
            continue;
        };
        let here = f.world.get(follower).map_or(spot, |o| o.position);
        if distance_2d(here, spot) <= NEAR {
            continue;
        }
        if perceives(f.world, leader, follower) {
            // The walk's second test (0x0076104B, after the type test at 0x00761038; DAOLib 7713a03 PARTY.md): a current
            // move with no sub-action left (its walk done, waiting for its step's end, `World::finished`) is left alone,
            // neither retargeted nor replaced.
            let finished_move = f.world.finished(follower)
                && f.world
                    .get(follower)
                    .and_then(|o| o.current.as_ref())
                    .is_some_and(|c| c.kind == MOVE_TO_LOCATION);
            if finished_move {
                continue;
            }
            set_catch_up(f.world, leader, follower);
            let at = Location {
                area,
                position: spot,
                facing: 0.0,
                orientation: None,
            };
            issue_move(f.world, follower, at, true, false, 0);
            continue;
        }
        // Far behind: its commands cleared, turned to the leader's facing, and a jump to its slot
        // of the arrival formation in the leader's area.
        let Some(spot) = would_be(f.world, leader, slot, true, ground) else {
            continue;
        };
        // The turn is kept on the object, not `place`d: the host would put the follower back where
        // it stood after carrying out the jump. (The host shows the jump, not the turn.)
        f.world.clear_all_commands(follower);
        if let Some(o) = f.world.get_mut(follower) {
            o.facing = facing;
        }
        // `QueueJumpToLocation` (0x0073D080) with (spot, area, 1, 1, 0): reachable, in front, the follower's own facing the
        // jump's second vector.
        f.world.queue_jump_to_location(follower, spot, area, true, true);
    }
}

/// The sides swapped (0x0062EB50), at most once in 0.26 s, the next plan put off a second.
pub fn flip_sides(world: &mut World) {
    let state = &mut world.party_state.follow;
    if state.since_flip > FLIP_EVERY {
        state.swapped = !state.swapped;
        state.timer = -PERIOD;
        state.since_flip = 0.0;
    }
}

/// The next frame plans the follow (0x0062EB90, the steering's).
pub fn replan(world: &mut World) {
    world.party_state.follow.timer = PERIOD;
}

/// How long a click's same point is ignored, seconds, and how near is the same, metres squared
/// (0x00764020: 1000 ms, 0.01 squared, 0x00AF7498).
const REPEAT_WITHIN: f64 = 1.0;
const SAME_POINT: f32 = 0.01;
/// A point this near the controlled creature's own move's end gives no new order (0x00764020).
const SAME_DESTINATION: f32 = 0.1;
/// Each mover's start put off by this much more than the last's, milliseconds (0x006389F0).
const STAGGER_MS: i32 = 300;

/// A player's move order (the steering's 0x00764020, then the group move 0x006389F0, DAOLib
/// dev/PARTY.md, "Orders to the selected"): the same point again within a second, or one within
/// 0.1 m of the controlled creature's own move's end, does nothing. Else the controlled creature
/// to `point`, and each other selected creature to its walking slot about it (`slot_of` from the
/// controlled creature; the party's sides), turned the way from the controlled creature to it;
/// all player's orders (flag 6), run as `run` (the party's run/walk toggle, +0x4A8) says. Each
/// other mover's start is put off min(slot + 1, movers) x 300 ms, 300 ms more where the controlled
/// creature is farther from the point than it (inferred: the reading has "than the last mover"),
/// a fifth of that while the controlled creature's combat state is 1. A point behind the
/// controlled creature swaps the sides.
pub fn group_move(world: &mut World, point: [f32; 3], run: bool, ground: Option<Ground>) {
    let leader = controlled(world);
    let Some(l) = world.get(leader) else { return };
    let (area, from, facing) = (l.area, l.position, l.facing);
    let now = world.now;
    if let Some((at, last)) = world.party_state.follow.last_order
        && now - at < REPEAT_WITHIN
        && (last[0] - point[0]).powi(2) + (last[1] - point[1]).powi(2) <= SAME_POINT
    {
        return;
    }
    if doing(world, leader)
        .filter(|c| c.kind == MOVE_TO_LOCATION)
        .and_then(|c| c.location)
        .is_some_and(|to| distance_2d(to.position, point) <= SAME_DESTINATION)
    {
        return;
    }
    world.party_state.follow.last_order = Some((now, point));
    let way = [point[0] - from[0], point[1] - from[1]];
    let ahead = forward(facing);
    if ahead[0] * way[0] + ahead[1] * way[1] <= 0.0 {
        flip_sides(world);
    }
    let length = way[0].hypot(way[1]);
    let way = if length > 1e-3 {
        [way[0] / length, way[1] / length]
    } else {
        ahead
    };
    let at = |position| Location {
        area,
        position,
        facing: 0.0,
        orientation: None,
    };
    issue_move(world, leader, at(point), run, true, 0);
    let swapped = world.party_state.follow.swapped;
    let movers = crate::party::selection(world);
    let count = movers.len() as i32;
    let leader_off = distance_2d(from, point);
    let fighting = combat_state(world, leader) == 1;
    for member in movers {
        if member == leader {
            continue;
        }
        let Some(slot) = slot_of(world, member, leader).filter(|s| *s < SLOTS) else {
            continue;
        };
        let (x, y) = WALKING[if swapped { swap(slot) } else { slot }];
        let spot = [
            point[0] + x * way[1] + y * way[0],
            point[1] - x * way[0] + y * way[1],
            point[2],
        ];
        let spot = ground.and_then(|g| g(spot, point)).unwrap_or(spot);
        let off = world.get(member).map_or(0.0, |o| distance_2d(o.position, point));
        let mut delay = (slot as i32 + 1).min(count) * STAGGER_MS;
        if leader_off > off {
            delay += STAGGER_MS;
        }
        if fighting {
            delay /= 5;
        }
        issue_move(world, member, at(spot), run, true, delay);
    }
}

/// A click's attack (the primary click 0x00712830, case 4, `Orders::Attack` 0x007F6410): every
/// selected creature alive is given an attack on the same target, the player's order, what it was
/// doing given up (the order goes to the front of its queue; the host's player's orders clear the
/// queue, as a click's move does).
pub fn party_attack(world: &mut World, target: u32) {
    for member in crate::party::selection(world) {
        if world.get(member).is_none() || world.creature_dead(member) || member == target {
            continue;
        }
        world.clear_all_commands(member);
        // The order writes the target into each member's combat data +4 itself (0x00712C05).
        if let Some(o) = world.get_mut(member) {
            o.creature.attack_target = Some(target);
        }
        let mut flags = vec![false; FLAG_PLAYER + 1];
        flags[FLAG_PLAYER] = true;
        world.add_command(
            member,
            CommandData {
                kind: ATTACK,
                ints: vec![0],
                objects: vec![target],
                flags,
                ..CommandData::default()
            },
        );
    }
}

/// A conversation's end (0x006326C0, from GameModeDialog's leave): unless the party holds, each
/// active member but the controlled creature out of its reach (another area, past 60 m) is set on
/// its walking slot at once.
pub fn party_after_conversation(world: &mut World, ground: Option<Ground>) {
    if world.party_state.hold {
        return;
    }
    let leader = controlled(world);
    let Some(l) = world.get(leader) else { return };
    let (area, there) = (l.area, l.position);
    for member in members_in_order(world) {
        let Some(o) = world.get(member) else { continue };
        if member == leader || (o.area == area && distance_2d(o.position, there) <= KEPT) {
            continue;
        }
        let Some(slot) = slot_of(world, member, leader).filter(|s| *s < SLOTS) else {
            continue;
        };
        let Some(spot) = would_be(world, leader, slot, false, ground) else {
            continue;
        };
        if let Some(o) = world.get_mut(member) {
            o.area = area;
            o.position = spot;
        }
        world.place(member);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::JUMP_TO_LOCATION;
    use crate::interface::GameMode;
    use crate::party::set_selection;

    const ACTIVE: i32 = 1;

    /// A world with the hero at the origin facing +y (facing 0), exploring, and `n` followers in its
    /// party, each perceived by it, at `at`.
    fn party(n: usize, at: [f32; 3]) -> (World, Vec<u32>) {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "area", "", w.module(), [0.0; 3]);
        w.get_mut(hero).unwrap().area = area;
        let mut followers = Vec::new();
        for i in 0..n {
            let f = w.add(ObjectType::Creature, &format!("f{i}"), "", area, at);
            w.get_mut(f).unwrap().state.insert("follower_state", ACTIVE);
            w.get_mut(hero).unwrap().creature.perceived.push(f);
            followers.push(f);
        }
        (w, followers)
    }

    fn follow(w: &mut World, seconds: f32) {
        let mut f = Functions::new(w);
        party_follow(&mut f, seconds, None);
    }

    fn goal(w: &World, o: u32) -> Option<(i32, [f32; 3], bool)> {
        let o = w.get(o)?;
        let c = o.current.as_ref().or(o.commands.front())?;
        Some((c.kind, c.location?.position, c.ints.first() == Some(&1)))
    }

    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4)
    }

    #[test]
    fn a_jump_to_the_leader_lands_on_the_followers_arrival_slot() {
        let (mut w, f) = party(2, [0.0, -20.0, 0.0]);
        let hero = w.hero();
        let mut fns = Functions::new(&mut w);
        // Facing 0, standing: slot 0 is behind and to the left, slot 1 to the right (the arrival table).
        assert!(near(jump_spot(&mut fns, f[0], hero).unwrap(), [-1.0, -0.5, 0.0]));
        assert!(near(jump_spot(&mut fns, f[1], hero).unwrap(), [1.0, -0.5, 0.0]));
        // The controlled creature itself, and a target that is not a creature: the target's place.
        let spot = jump_spot(&mut fns, hero, f[0]).unwrap();
        let away = (spot[0] - 0.0).hypot(spot[1] + 20.0);
        let want = per_space(&fns, hero) + per_space(&fns, f[0]);
        assert!((away - want).abs() < 1e-3, "{away} vs {want}");
    }

    /// The catch-up (0x00760460): a follower out of combat more than 2 m from the leader and off the screen runs
    /// (distance - 2) / 2.5 m/s faster; none on the screen, within 2 m, or in combat; and a plan clears them (0x00760C60).
    #[test]
    fn a_follower_off_the_screen_catches_up_by_its_distance() {
        let (mut w, f) = party(2, [0.0, -12.0, 0.0]);
        let hero = w.hero();
        set_catch_up(&mut w, hero, f[0]);
        assert!((w.party_state.catch_up[&f[0]] - (12.0 - 2.0) / 2.5).abs() < 1e-5);
        w.party_state.catch_up.clear();
        w.party_state.on_screen.insert(f[0]);
        set_catch_up(&mut w, hero, f[0]);
        assert!(w.party_state.catch_up.is_empty(), "on the screen");
        w.get_mut(f[1]).unwrap().position = [0.0, -1.9, 0.0];
        set_catch_up(&mut w, hero, f[1]);
        assert!(w.party_state.catch_up.is_empty(), "within 2 m");
    }

    /// The party update is the controlled creature's own update's (`CCCreature::Update` 0x006BE4B0, its statue block,
    /// 0x006BE85A): while that update does not run, the follow's clock stands and nobody is told to follow.
    #[test]
    fn the_follow_runs_in_the_controlled_creatures_update() {
        let (mut w, f) = party(1, [0.0, -20.0, 0.0]);
        let hero = w.hero();
        w.get_mut(hero).unwrap().state.insert("statue", 1);
        follow(&mut w, 0.6);
        assert_eq!(w.party_state.follow.timer, 0.0);
        assert!(goal(&w, f[0]).is_none());
        w.get_mut(hero).unwrap().state.insert("statue", 0);
        follow(&mut w, 0.6);
        assert!(
            goal(&w, f[0]).is_some(),
            "its update runs: the follower is told to follow"
        );
    }

    #[test]
    fn slots_go_by_party_order_skipping_the_controlled() {
        let (mut w, f) = party(3, [0.0, -20.0, 0.0]);
        let hero = w.hero();
        let mouse = w.add(ObjectType::Creature, "mouse", "", w.module(), [0.0; 3]);
        w.party_state.non_party.push(mouse);
        assert_eq!(slot_of(&w, f[0], hero), Some(0));
        assert_eq!(slot_of(&w, f[2], hero), Some(2));
        assert_eq!(slot_of(&w, mouse, hero), Some(3));
        // Another in control: the hero at the head takes its place.
        set_selection(&mut w, f[1]);
        assert_eq!(slot_of(&w, hero, f[1]), Some(1));
        assert_eq!(slot_of(&w, f[0], f[1]), Some(0));
        assert_eq!(slot_of(&w, f[2], f[1]), Some(2));
        assert!((slot_length(0) - 1.803).abs() < 1e-3 && (slot_length(3) - 4.272).abs() < 1e-3);
    }

    #[test]
    fn a_camp_member_in_the_pool_takes_no_slot() {
        // A save's camp companions are AVAILABLE (2), in the pool but not in the party: those before the active
        // followers by id (the pool is by id) leave them their slots 0 and 1.
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "area", "", w.module(), [0.0; 3]);
        w.get_mut(hero).unwrap().area = area;
        let camp = w.add(ObjectType::Creature, "camp", "", area, [50.0, 0.0, 0.0]);
        w.get_mut(camp).unwrap().state.insert("follower_state", 2);
        let a = w.add(ObjectType::Creature, "a", "", area, [0.0, -20.0, 0.0]);
        let b = w.add(ObjectType::Creature, "b", "", area, [0.0, -20.0, 0.0]);
        for f in [a, b] {
            w.get_mut(f).unwrap().state.insert("follower_state", ACTIVE);
        }
        assert_eq!(slot_of(&w, a, hero), Some(0));
        assert_eq!(slot_of(&w, b, hero), Some(1));
        assert_eq!(slot_of(&w, camp, hero), None);
    }

    #[test]
    fn the_formation_turns_with_the_leader_and_swaps_sides() {
        let (mut w, _) = party(1, [0.0; 3]);
        let hero = w.hero();
        // Standing, facing +y (0): slot 0 behind and to the left.
        let at = would_be(&w, hero, 0, false, None).unwrap();
        assert!(near(at, [-1.5, -1.0, 0.0]), "{at:?}");
        // Facing 90 (toward -x): ahead is -x, its right +y.
        w.get_mut(hero).unwrap().facing = 90.0;
        let at = would_be(&w, hero, 2, false, None).unwrap();
        assert!(near(at, [2.5, 0.0, 0.0]), "{at:?}");
        // Moving along +x, whatever its facing: the way turns it.
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: [10.0, 0.0, 0.0],
                direction: [1.0, 0.0],
            },
        );
        let at = would_be(&w, hero, 0, false, None).unwrap();
        assert!(near(at, [-1.0, 1.5, 0.0]), "{at:?}");
        // The sides swapped: slot 0 takes slot 1's offset; the arrival table its own.
        w.party_state.follow.since_flip = 1.0;
        flip_sides(&mut w);
        assert!(w.party_state.follow.swapped);
        let at = would_be(&w, hero, 0, false, None).unwrap();
        assert!(near(at, [-1.0, -1.5, 0.0]), "{at:?}");
        let at = would_be(&w, hero, 3, true, None).unwrap();
        assert!(near(at, [-1.0, -2.0, 0.0]), "{at:?}");
        // At most once in 0.26 s.
        flip_sides(&mut w);
        assert!(w.party_state.follow.swapped);
    }

    #[test]
    fn a_slots_offset_takes_the_sides_the_party_has() {
        // PlaceParty's arrival (0x006C73C0 -> SlotLocation 0x007605B0): slot 0 on the left, slot 1 on the right; swapped
        // (the byte +0x450 being 0) they trade, as do 3 and 4; the middle slot stays; past the table the last slot.
        assert_eq!(slot_offset(0, true, false), (-1.0, -0.5));
        assert_eq!(slot_offset(0, true, true), (1.0, -0.5));
        assert_eq!(slot_offset(1, true, true), (-1.0, -0.5));
        assert_eq!(slot_offset(2, true, true), (0.0, -1.0));
        assert_eq!(slot_offset(3, true, true), slot_offset(4, true, false));
        assert_eq!(slot_offset(0, false, false), WALKING[0]);
        assert_eq!(slot_offset(40, true, false), ARRIVAL[SLOTS - 1]);
    }

    #[test]
    fn the_start_distance() {
        // Slot 0, a humanoid (0.35): 6.15 m from a standing leader, 4.15 from a moving one's end.
        let (mut w, f) = party(1, [0.0, -6.1, 0.0]);
        let hero = w.hero();
        assert!(!should_move(&Functions::new(&mut w), f[0], hero, 0));
        w.get_mut(f[0]).unwrap().position = [0.0, -6.2, 0.0];
        assert!(should_move(&Functions::new(&mut w), f[0], hero, 0));
        w.get_mut(f[0]).unwrap().position = [0.0, 0.0, 0.0];
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: [0.0, 4.1, 0.0],
                direction: [0.0, 1.0],
            },
        );
        assert!(!should_move(&Functions::new(&mut w), f[0], hero, 0));
        w.party_state.motion.get_mut(&hero).unwrap().destination = [0.0, 4.2, 0.0];
        assert!(should_move(&Functions::new(&mut w), f[0], hero, 0));
    }

    #[test]
    fn followers_run_to_their_slots_every_half_second_and_are_retargeted() {
        let (mut w, f) = party(2, [0.0, -20.0, 0.0]);
        let hero = w.hero();
        follow(&mut w, 0.3);
        assert_eq!(goal(&w, f[0]), None, "not before 0.5 s");
        follow(&mut w, 0.3);
        assert_eq!(goal(&w, f[0]), Some((MOVE_TO_LOCATION, [-1.5, -1.0, 0.0], true)));
        assert_eq!(goal(&w, f[1]), Some((MOVE_TO_LOCATION, [1.5, -1.0, 0.0], true)));
        // Under way, it is retargeted in place as the leader moves on: the same command.
        w.start_next(f[0]);
        let id = w.get(f[0]).unwrap().current.as_ref().unwrap().id;
        w.get_mut(hero).unwrap().position = [0.0, 10.0, 0.0];
        follow(&mut w, 0.6);
        let c = w.get(f[0]).unwrap().current.clone().unwrap();
        assert_eq!((c.id, c.location.unwrap().position), (id, [-1.5, 9.0, 0.0]));
        assert!(w.get(f[0]).unwrap().commands.is_empty());
        // Its walk done (the move finished, not yet ended by its next step): neither retargeted nor replaced
        // (0x0076104B).
        w.complete(f[0], crate::commands::SUCCESSFUL);
        w.get_mut(hero).unwrap().position = [0.0, 20.0, 0.0];
        follow(&mut w, 0.6);
        let c = w.get(f[0]).unwrap().current.clone().unwrap();
        assert_eq!((c.id, c.location.unwrap().position), (id, [-1.5, 9.0, 0.0]));
        assert!(w.finished(f[0]) && w.get(f[0]).unwrap().commands.is_empty());
        // Ended at its next step, the next plan gives it a new move.
        w.advance_step();
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]), Some((MOVE_TO_LOCATION, [-1.5, 19.0, 0.0], true)));
        w.get_mut(f[0]).unwrap().commands.clear();
        w.get_mut(hero).unwrap().position = [0.0, 10.0, 0.0];
        // Within its start distance it is left to finish; a spot within 1 m isn't issued either.
        w.get_mut(f[0]).unwrap().position = [-1.5, 8.5, 0.0];
        w.get_mut(f[0]).unwrap().current = None;
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]), None);
    }

    #[test]
    fn a_new_move_hard_clears_what_the_creature_was_doing() {
        // QueueNewCommand(20, ..., override -1): commands.gda row 20's AddBehavior 2 (0x007610B7, 0x006ADF70).
        let (mut w, f) = party(1, [0.0, -20.0, 0.0]);
        let hero = w.hero();
        // A follower playing an animation (ShouldMove lets it be moved): the animation ends -2, the move takes over.
        w.add_command(
            f[0],
            CommandData {
                kind: PLAY_ANIMATION,
                ..CommandData::default()
            },
        );
        w.start_next(f[0]);
        follow(&mut w, 0.6);
        let o = w.get(f[0]).unwrap();
        assert!(o.current.is_none(), "the animation cleared");
        assert_eq!(goal(&w, f[0]), Some((MOVE_TO_LOCATION, [-1.5, -1.0, 0.0], true)));
        // The controlled creature waiting (the scripts' AI_SetPartyAllowedToAttack Wait) and a Wait queued behind:
        // a click's move clears both and is the only command left.
        for _ in 0..2 {
            w.add_command(
                hero,
                CommandData {
                    kind: crate::commands::WAIT,
                    floats: vec![1.0],
                    ..CommandData::default()
                },
            );
        }
        w.start_next(hero);
        set_selection(&mut w, hero);
        group_move(&mut w, [0.0, 30.0, 0.0], true, None);
        let o = w.get(hero).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.commands.len(), 1);
        assert_eq!(o.commands[0].kind, MOVE_TO_LOCATION);
        // A static command stays.
        w.get_mut(hero).unwrap().commands.clear();
        w.add_command(
            hero,
            CommandData {
                kind: crate::commands::WAIT,
                is_static: true,
                ..CommandData::default()
            },
        );
        w.party_state.follow.last_order = None;
        group_move(&mut w, [5.0, 30.0, 0.0], true, None);
        let kinds: Vec<i32> = w.get(hero).unwrap().commands.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, vec![crate::commands::WAIT, MOVE_TO_LOCATION]);
    }

    #[test]
    fn far_behind_it_jumps_to_its_arrival_slot() {
        let (mut w, f) = party(1, [0.0, -80.0, 0.0]);
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perceived.clear();
        w.get_mut(hero).unwrap().facing = 30.0;
        let wait = CommandData {
            kind: crate::commands::WAIT,
            ..CommandData::default()
        };
        w.add_command(f[0], wait);
        w.start_next(f[0]);
        follow(&mut w, 0.6);
        let o = w.get(f[0]).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.facing, 30.0);
        let c = o.commands.front().unwrap();
        assert_eq!(c.kind, JUMP_TO_LOCATION);
        assert!(
            c.flag(0),
            "the jump asks its safe spot reachable (QueueJumpToLocation's flag)"
        );
        let expected = would_be(&w, hero, 0, true, None).unwrap();
        assert!(near(c.location.unwrap().position, expected));
    }

    #[test]
    fn what_stops_the_follow() {
        let far = [0.0, -20.0, 0.0];
        // The follow flag off; HoldPositions; a conversation (mode 4).
        let (mut w, f) = party(1, far);
        w.get_mut(f[0]).unwrap().state.insert("follow_party_leader", 0);
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]), None);
        let (mut w, f) = party(1, far);
        w.party_state.hold = true;
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]), None);
        let (mut w, f) = party(1, far);
        w.interface.game_mode = GameMode::Dialog;
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]), None);
        // Fighting (combat state), or on a player's order, it is left alone while perceived.
        let (mut w, f) = party(1, far);
        w.get_mut(f[0]).unwrap().state.insert("combat_state", 1);
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]), None);
        let (mut w, f) = party(1, far);
        let mut order = CommandData {
            kind: MOVE_TO_LOCATION,
            ints: vec![0, 0],
            location: Some(Location::default()),
            flags: vec![false, false, false, false, false, false, true],
            ..CommandData::default()
        };
        w.add_command(f[0], order.clone());
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]).unwrap().1, [0.0; 3]);
        // A script's move is retargeted.
        let (mut w, f) = party(1, far);
        order.set_flag(FLAG_PLAYER, false);
        w.add_command(f[0], order);
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]).unwrap().1, [-1.5, -1.0, 0.0]);
        // Out of perception and fighting: not jumped either.
        let (mut w, f) = party(1, [0.0, -80.0, 0.0]);
        w.get_mut(w.hero()).unwrap().creature.perceived.clear();
        w.get_mut(f[0]).unwrap().state.insert("combat_state", 1);
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]), None);
    }

    #[test]
    fn a_non_party_follower_follows_after_the_party() {
        let (mut w, f) = party(1, [0.0, -20.0, 0.0]);
        let mouse = w.add(
            ObjectType::Creature,
            "mouse",
            "",
            w.get(f[0]).unwrap().area,
            [0.0, -20.0, 0.0],
        );
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perceived.push(mouse);
        w.party_state.non_party.push(mouse);
        // SetFollowPartyLeader can't stop it: it has no follower entry.
        w.get_mut(mouse).unwrap().state.insert("follow_party_leader", 0);
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, mouse).unwrap().1, [1.5, -1.0, 0.0]);
    }

    #[test]
    fn a_group_move_and_the_conversation_end() {
        let (mut w, f) = party(2, [0.0, -100.0, 0.0]);
        let hero = w.hero();
        // Only the controlled creature is selected: one order, the player's.
        group_move(&mut w, [0.0, 10.0, 0.0], true, None);
        let c = w.get(hero).unwrap().commands.front().unwrap().clone();
        assert!(c.flag(FLAG_PLAYER) && c.flag(FLAG_RUN) && c.ints[0] == 1);
        assert_eq!(goal(&w, f[0]), None);
        // The same point again within a second: nothing; another, all selected: each to its slot
        // about it, 300 ms more apart each.
        crate::party::select_all(&mut w);
        group_move(&mut w, [0.0, 10.0, 0.0], false, None);
        assert_eq!(goal(&w, f[1]), None);
        group_move(&mut w, [0.0, 12.0, 0.0], false, None);
        assert_eq!(goal(&w, f[1]), Some((MOVE_TO_LOCATION, [1.5, 11.0, 0.0], false)));
        let delay = |w: &World, o: u32| w.get(o).unwrap().commands.front().unwrap().ints[MOVE_DELAY];
        assert_eq!((delay(&w, f[0]), delay(&w, f[1])), (300, 600));
        // The conversation's end puts those past 60 m on their slots.
        party_after_conversation(&mut w, None);
        assert!(near(w.get(f[0]).unwrap().position, [-1.5, -1.0, 0.0]));
        assert!(w.placed.contains(&f[0]));
    }

    #[test]
    fn a_group_move_s_delays_and_the_party_attack() {
        let (mut w, f) = party(2, [0.0, 2.0, 0.0]);
        let hero = w.hero();
        crate::party::select_all(&mut w);
        // The members nearer the point than the controlled creature: 300 ms more each; in a fight
        // a fifth of it.
        w.get_mut(hero).unwrap().state.insert("combat_state", 1);
        group_move(&mut w, [0.0, 10.0, 0.0], true, None);
        let delay = |w: &World, o: u32| w.get(o).unwrap().commands.front().unwrap().ints[MOVE_DELAY];
        assert_eq!((delay(&w, f[0]), delay(&w, f[1])), (120, 180));
        // A point within 0.1 m of the controlled creature's own move's end: nothing new.
        w.now = 5.0;
        w.get_mut(f[0]).unwrap().commands.clear();
        group_move(&mut w, [0.05, 10.0, 0.0], true, None);
        assert_eq!(goal(&w, f[0]), None);
        // The attack: every selected one at the target, the player's order.
        let foe = w.add(ObjectType::Creature, "foe", "", w.module(), [0.0, 30.0, 0.0]);
        party_attack(&mut w, foe);
        for o in [hero, f[0], f[1]] {
            let c = w.get(o).unwrap().commands.front().unwrap().clone();
            assert_eq!(
                (c.kind, c.objects.clone(), c.flag(FLAG_PLAYER)),
                (ATTACK, vec![foe], true)
            );
        }
    }
}
