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
//! (0x00712830's case 4) is gui/explore_actions.rs's `perform_action_on_target`.
//!
//! Departures, each the host's to give later: the walk's free-cell cleanup is the host's walk
//! grid (`Ground`, the spot stepped back toward the leader to walkable ground with a straight
//! line to it), not the follower's own MovementController's IsFree and its search within 2 m;
//! a slot past 10 (GetSafeLocation within 4 m, `would_be_location`) is the leader's own place where the
//! host has no walk grid (only GetFollowerWouldBeLocation asks it, as the update skips such a slot).

use crate::game::combat::perception::distance_2d;
use crate::game::commands::{
    CommandData, DEATHBLOW, FLAG_PLAYER, FLAG_REGOAL, FLAG_RUN, Location, MOVE_TO_LOCATION, PLAY_ANIMATION,
};

use crate::game::Game;
use crate::game::combat::attack::reach;
use crate::game::combat::is_creature;
use crate::game::combat::perception;
use crate::game::commands::queue;
use crate::game::creature_update;
use crate::game::party::follower_info::for_script_get_follow_party_leader;
use crate::game::party::membership::members;
use crate::game::party::selection;
use crate::game::party::selection::controlled;
use crate::gui::explore_actions;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::delivery;
use crate::scripting::delivery::through_functions;
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects::placeables;
use crate::world::placement;
use crate::world::state::object::ObjectType;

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
/// The party's follow state: its 0.5 s accumulator (party +0x224), the time since the sides last
/// swapped (+0x228) and whether they are swapped (the byte +0x450 being 0); and each creature's
/// last move order as its own steering keeps it (`PlayerSteering`'s `lastMoveTick` and
/// `lastMovePoint`, 0x00764020), by the creature steered.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FollowState {
    pub timer: f32,
    pub since_flip: f32,
    pub swapped: bool,
    pub last_orders: std::collections::HashMap<u32, LastOrder>,
}

/// A steering's last kept move order (`PlayerSteering::MoveToPoint` 0x00764020, the stores at 0x00764131): the real
/// clock's reading in whole milliseconds as `GetTickCount` gives it (`CALL 0x0041E870` at 0x00764040, a 32-bit count
/// that wraps), and the point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LastOrder {
    pub tick: u32,
    pub point: Vec3,
}

/// How a creature moves, as the host's mover has it: where its path ends (the movement
/// controller's +0x30), and its way, a unit vector in x and y (+0xAB0). Kept in
/// `PartyData::motion` only while it walks a path; a creature not in it stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    pub destination: Vec3,
    pub direction: Vec2,
}

/// Where the ground is free nearest a spot (the first argument) back toward the leader (the
/// second), the host's walk grid's: the engine's IsFree and its search for a free cell within 2 m
/// back toward the leader (0x0073E7F0); `None` keeps the spot as it is.
pub type Ground<'a> = &'a dyn Fn(Vec3, Vec3) -> Option<Vec3>;

/// The length of a slot past the walking formation's last (0x00AE7308).
const SLOT_LENGTH_PAST: f32 = 5.0;

/// `PartyFollow::GetSlotLength` (0x00760520): a slot's length, its walking offset's in x and y (the square root of
/// x² + y², 0x00760577-0x00760595), the start distance's part; a slot past the formation's last is 5 m long.
pub(crate) fn slot_length(slot: usize) -> f32 {
    WALKING
        .get(slot)
        .map_or(SLOT_LENGTH_PAST, |(x, y)| (x * x + y * y).sqrt())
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

/// `PartyFollow::SlotOffsetLocation` (0x00A38A40): `at` plus a slot's `offset` (x to the right, y ahead) turned by the
/// bearing of `dir` alone (`Vector3::ToAngle` 0x004EE570 at 0x00A38A9B, then `Quaternion::FromYawPitchRoll(yaw, 0,
/// 0)`): the direction's length and its z count for nothing, and the offset has no z, so the spot keeps `at`'s height.
///
/// The exe turns the offset as a unit vector (`Vector3::Normalized` 0x00451A30 at 0x00A38A85,
/// `Quaternion::RotateVector` 0x004CB6D0 at 0x00A38AB6) and scales it back by its length (`_CIsqrt` at 0x00A38AF6): the
/// turn about z written out here. Left: the offset's third float (0x00A38A7E), which a turn about z would add to the
/// height as it stands, as the formation tables are held as (x, y) pairs ([`WALKING`], [`ARRIVAL`]); and the `ADDPS` at
/// 0x00A38B35 adding the quaternion's w to the out vector's fourth float, a lane `Vec3` has not and no caller reads.
pub(crate) fn slot_offset_location(offset: (f32, f32), at: Vec3, dir: Vec3) -> Vec3 {
    let (x, y) = offset;
    let way = forward(dir.to_angle());
    Vec3::new(at.x + x * way.y + y * way.x, at.y - x * way.x + y * way.y, at.z)
}

/// A facing (the game's degrees, as `GetFacing`) as a way in x and y: a model looks along its +y at
/// 0, turned anticlockwise (Paragon's walk.rs).
pub fn forward(facing: f32) -> Vec2 {
    Vec3::from_angle(facing).xy() // `Vector3::FromAngle` 0x004EAE30
}

/// A follower's slot behind `leader` as the exe counts it (0x00631D90, checked by lib-agent-2): with i its index in the
/// active party, i - 1, the one at index 0 taking the leader's (L - 1, L -1 for a leader outside it); one not in the
/// party count - 1 + j, j its index among the non-party followers' list (+0x260) as it stands, every id in it counted,
/// one naming no creature too (`VectorIndexOf` 0x0063C4B0 at 0x00631DDD); -1 in neither (0x00631DE4 `JL` on that index,
/// then `OR EAX, -1`). Negative is past the table, as the exe's unsigned compare takes it. A creature in both lists
/// (the exe would count it by its party index, 0x00631DAF and 0x00631DBA returning before the search) is not a case
/// here: the list takes no pool member (`add_non_party_follower`, 0x006342E0) and one in it is no party member
/// ([`crate::game::party::membership::in_party`]).
pub(crate) fn slot_raw(world: &World, follower: u32, leader: u32) -> i32 {
    let party = members(world);
    let index = |list: &[u32], o: u32| list.iter().position(|&m| m == o).map_or(-1, |i| i as i32);
    // 0x00631DAF: index 0 takes the leader's; 0x00631DBA: a positive index less one.
    match index(&party, follower) {
        0 => index(&party, leader) - 1,
        i if i > 0 => i - 1,
        _ => match index(world.party_state().membership.non_party(), follower) {
            j if j < 0 => -1,
            j => party.len() as i32 - 1 + j,
        },
    }
}

/// A follower's slot behind `leader` (0x00631D90): its index in the active party less one, the one
/// at the head taking the leader's place; a non-party follower after the party; none where the exe's
/// count is negative ([`slot_raw`]: one in neither list, the head behind itself or behind a leader outside the party).
pub fn slot_of(world: &World, follower: u32, leader: u32) -> Option<usize> {
    usize::try_from(slot_raw(world, follower, leader)).ok()
}

/// GetFollowerWouldBeLocation's answer (0x00632640 to 0x00760810(..., arrival 0)): [`would_be_location`] of the slot
/// the exe counts for `o` behind `leader`, whoever it is (`slot_raw`). None for the leader itself: the exe answers
/// false for `param_1 == param_2` (0x00632640's `param_1 != param_2` test,
/// `CCParty::GetFollowerFormationPositionForControlled` 0x00632BB0 passing the controlled creature).
pub fn get_follower_would_be_location(
    game: &mut Game<'_>,
    o: u32,
    leader: u32,
    ground: Option<Ground>,
) -> Option<Vec3> {
    if o == leader {
        return None;
    }
    let slot = slot_raw(game.world, o, leader); // CALL 0x00631D90 at 0x0063265A
    would_be_location(game, o, leader, slot, false, ground) // CALL 0x00760810 at 0x00632691
}

/// How far about the leader `PartyFollow::WouldBeLocation` looks for a safe place for a slot past the formation's last,
/// metres (the float 0x00ADEF1C, loaded at 0x00760911).
const PAST_SLOTS_SAFE_REACH: f32 = 4.0;

/// `PartyFollow::WouldBeLocation` (0x00760810): where `follower`'s slot `slot` (as `GetFollowerSlot` counts it,
/// compared unsigned with 10 at 0x00760819, so a negative one is past it) puts it about `leader`.
///
/// A slot of the table: `PartyFollow::SlotLocation` (0x007605B0 at 0x007608E9) about the leader's place (+0x120),
/// turned by its movement direction (+0xAB0), or by its orientation (+0x130) where that direction's length is under
/// 0.99 (0x007608A1, [`would_be`]); for a follower in an area (its slot 0xA0 at 0x007608D6) on free ground (`ground`),
/// and for an arrival slot then [`arrival_reach`]. A slot past it: `CCArea::GetSafeLocation` (0x0073E370 at 0x0076092B)
/// in the leader's area (its slot 0xA0 at 0x00760927) about the leader's place, out to 4 m, for the follower's mover
/// (`Movement` 0x006A2570 at 0x0076090C), reachable 1, snap 0, creatureCheck 1, from radius 0: the point it writes,
/// else the leader's place, which `out` was given first (0x00760826-0x0076083D). None for no leader.
///
/// Left:
/// - 0x00760888, the direction's z in the length test: the host's `Motion::direction` is the way in x and y alone, so
///   the z term is 0.
/// - 0x00760927, the search's area: the exe asks the leader's area, and the probe here lists the creatures of the
///   follower's ([`crate::world::placement::safe_probe`]). They differ only for a creature in another area than the
///   controlled one, on a slot past the table: `PartyFollow::Update` (0x00760DC0) asks for no slot past 10, so only a
///   script's GetFollowerWouldBeLocation (0x00666650) of a creature in neither list could, and the party travels
///   together.
/// - 0x0076090C, `Movement` of a null follower (an id naming no creature given to GetFollowerWouldBeLocation,
///   0x00632640 passing `GetCreatureById`'s answer on): the exe reads +0xA40 of a null pointer there.
/// - `CCParty::CatchUpMembers` (0x006326C0, [`party_after_conversation`]) reaches this through 0x00632640 and keeps
///   its own call of [`would_be`]: it asks for active members only, whose slots are of the table, and holds no host.
pub(crate) fn would_be_location(
    game: &mut Game<'_>,
    follower: u32,
    leader: u32,
    slot: i32,
    arrival: bool,
    ground: Option<Ground>,
) -> Option<Vec3> {
    let leader_at = game.world.place(leader)?.position;
    match usize::try_from(slot) {
        Ok(slot) if slot < SLOTS => {
            let ground = ground.filter(|_| in_area(game.world, follower)); // `movement` tested at 0x0076068E
            let spot = would_be(game.world, leader, slot, arrival, ground)?;
            Some(match area_grid(game.world, game.tables(), follower) {
                Some(data) if arrival => arrival_reach(game, data, leader, follower, spot, leader_at),
                _ => spot,
            })
        }
        _ => Some(
            area_grid(game.world, game.tables(), leader)
                .and_then(|data| safe_place(game, data, follower, leader_at, 0.0, PAST_SLOTS_SAFE_REACH))
                .unwrap_or(leader_at),
        ),
    }
}

/// The non-party followers (AddNonPartyFollower; `CCParty::IsNonPartyFollower` 0x00631870), those in the party left
/// out.
fn non_party(world: &World) -> Vec<u32> {
    let party = members(world);
    world
        .party_state()
        .membership
        .non_party()
        .iter()
        .copied()
        .filter(|&f| !party.contains(&f) && is_creature(world, f))
        .collect()
}

/// Where a follower's slot is about `leader` (0x00760810; the offset turned by the leader's yaw and added to its place
/// is `PartyFollow::SlotOffsetLocation`, 0x00A38A40): the leader's place plus the slot's offset, turned by its way
/// while it moves, by its facing when it stands; the sides as the party has them; on free ground where the host has it.
pub(crate) fn would_be(world: &World, leader: u32, slot: usize, arrival: bool, ground: Option<Ground>) -> Option<Vec3> {
    let l = world.place(leader)?;
    let moving = world.party_state().motion.get(&leader).map(|m| m.direction);
    let way = moving
        .filter(|d| d.x.hypot(d.y) >= UNIT)
        .unwrap_or_else(|| forward(l.facing()));
    let offset = slot_offset(slot, arrival, world.party_state().follow.swapped);
    let spot = slot_offset_location(offset, l.position, Vec3::new(way.x, way.y, 0.0));
    Some(ground.and_then(|g| g(spot, l.position)).unwrap_or(spot))
}

/// `CSSubActionHandler::JumpToObject` (sub-action 32, 0x007A3C80, 0x007A3D26-0x007A3EDF): where
/// `CommandJumpToObject(target)` puts `mover` before the safe-location search, by the target's type byte (+0x14,
/// 0x007A3D40), and the orientation it is given there (none: it keeps its own). DAOLib dev/LOAD_EVENTS.md "Jumping to
/// the leader mid-area", dev/PATHFINDING.md section 8B.
/// - A creature: a party member (its party byte set) sent to the controlled creature takes its slot of the arrival
///   formation about it and keeps its orientation; any other mover a random way (`RandomSymmetric(360)` degrees, unit x
///   turned about z) at both personal spaces from it, facing it.
/// - A placeable: its use point nearest its place, facing it
///   ([`crate::world::objects::placeables::jump_point_of_placeable`]).
/// - A waypoint: its place and its orientation.
/// - Anything else: the mover's personal space out along the target's orientation, facing it.
///
/// The host then asks GetSafeLocation within 5 m of the answer.
pub fn jump_spot(game: &mut Game<'_>, mover: u32, target: u32) -> Option<(Vec3, Option<Vec3>)> {
    let t = game.world.get(target)?;
    let t_place = game.world.place(target)?;
    let (kind, at, orientation) = (t.kind, t_place.position, t_place.orientation);
    // Where the jump lands, the way to the target from there made unit (`Vector3::Normalized` 0x00451A30, CALL at
    // 0x007A3ED2): the facing the creature is given (`CCObject::SetOrientation` 0x00694CE0 at 0x007A3F8C).
    let facing_target = |spot: Vec3| (spot, Some((at - spot).normalized()));
    match kind {
        ObjectType::Creature => {}
        // The placeable's branch (0x007A3DA6): its use point nearest its place, facing the placeable.
        ObjectType::Placeable => {
            return placeables::jump_point_of_placeable(game.world, target).map(|(s, way)| (s, Some(way)));
        }
        // Type byte 13, the waypoint's (0x007A3D8E): its own place, and its orientation (+0x130) taken as it is.
        ObjectType::Waypoint => return Some((at, Some(orientation))),
        // Any other object (0x007A3D57): the mover's personal space (its slot 0x9C, CALL at 0x007A3D61) along the
        // target's orientation (+0x130, `Vector3::Scale3` 0x008D8B00 at 0x007A3D73) from its place, facing it.
        _ => {
            return Some(facing_target(
                at + orientation * reach::per_space(game.world, game.tables(), mover),
            ));
        }
    }
    // The target the controlled creature (`IsControlled` at 0x007A3E00) and the mover's party byte set (`InPartyByte`
    // at 0x007A3E0B): its place in the formation (CALL 0x006AA440 at 0x007A3E1C), the target's own place where that
    // answers false (the mover the controlled creature itself). The mover keeps its own orientation (+0x130,
    // 0x007A3E21).
    if target == controlled(game.world.party_state()) && creature_update::party_byte(game.world, mover) {
        return Some((place_in_party_formation(game, mover, target).unwrap_or(at), None)); // CALL 0x006AA440 at 0x007A3E1C
    }
    // `RandomSymmetric(360)` (0x0073D540 at 0x007A3E32): the stream the fan search shares, from -360 to 359, in degrees
    // made radians by the double at 0x00AF14C0 (`FMUL` at 0x007A3E3F) and rounded to a float (0x007A3E45).
    let degrees = game.world.random_mut().symmetric(360);
    let radians = (f64::from(degrees) * crate::math::angle::RADIANS_PER_DEGREE) as f32;
    // Unit x turned about unit z by it (`Vector3::RotateAboutAxis` 0x0053DFA0 at 0x007A3E61).
    let way = Vec3::X.rotate_about_axis(Vec3::Z, radians);
    // Both personal spaces (slot 0x9C of the target at 0x007A3E73, then the mover's at 0x007A3E83, `FADD` at
    // 0x007A3E85).
    let away = reach::per_space(game.world, game.tables(), target) + reach::per_space(game.world, game.tables(), mover);
    // `Vector3::Scale3` (0x008D8B00 at 0x007A3E9F) added to the target's place (`ADDPS` at 0x007A3EB5).
    Some(facing_target(way * away + at))
}

/// The squared distance in x and y from the controlled creature under which the callers of
/// `CCCreature::PlaceInPartyFormation` (`ScriptCommand::SETPOSITION` 0x006554B0, `CSSubActionHandler::JumpToLocation`
/// 0x007A4100) ask it for a party member's formation slot instead of the spot given.
const NEAR_CONTROLLED_SQUARED: f32 = 0.01;

/// The gate `ScriptCommand::SETPOSITION` (0x006554B0, at 0x006555F9) and `CSSubActionHandler::JumpToLocation`
/// (0x007A4100, at 0x007A426A) both put before `CCCreature::PlaceInPartyFormation`: a creature whose party byte is set
/// (`InPartyByte` 0x0069F140), not the controlled creature (`IsControlled` 0x006A7D30), asked for a spot whose squared
/// distance in x and y from the controlled creature is under 0.01, takes its place in the formation
/// ([`place_in_party_formation`]); any other creature or spot, the spot given. The exe then asks GetSafeLocation about
/// the answer, as the callers here do.
pub fn place_near_controlled_in_formation(game: &mut Game<'_>, creature: u32, at: Vec3) -> Vec3 {
    let leader = controlled(game.world.party_state());
    let Some(l) = game.world.place(leader) else { return at };
    let near = at.xy().distance_squared(l.position.xy()) < NEAR_CONTROLLED_SQUARED;
    if near && creature_update::party_byte(game.world, creature) && creature != leader {
        return place_in_party_formation(game, creature, leader).unwrap_or(at);
    }
    at
}

/// How far about the controlled creature `PartyFollow::SlotLocation` looks for a safe place for an arrival slot it has
/// no straight walk from, metres (the float 0x00AE7308, loaded at 0x007607B8).
const ARRIVAL_SAFE_REACH: f32 = 5.0;

/// `CCCreature::PlaceInPartyFormation` (0x006AA440): `creature`'s place in the arrival formation about `controlled`, or
/// None (the exe's false, its `out` left as it was) for a creature whose party byte is clear (`InPartyByte` 0x0069F140)
/// or that is the controlled creature (`IsControlled` 0x006A7D30).
///
/// The slot is `CCParty::GetFollowerSlot` (0x00631D90, [`slot_raw`]) of the creature behind `controlled`, and the place
/// `PartyFollow::SlotLocation` (0x007605B0, arrival 1): the slot's offset of the arrival table (0x00C0D2F0) on the
/// sides the party has, turned by the bearing of the controlled creature's orientation vector (+0x130,
/// `SlotOffsetLocation` 0x00A38A40) and added to its place (+0x120). Where the creature is in an area (its slot 0xA0,
/// `GetArea` 0x00695CD0) the walk grid's steps follow: a spot not free moved to the nearest free one back toward the
/// controlled creature (`IsFree` 0x00A62A90, `NearestFree` 0x0073E7F0); then, with no straight walk from it to the
/// controlled creature (`MovementPath::Direct(1, 1)` 0x00A626F0), GetSafeLocation (0x0073E370) about the controlled
/// creature, from both personal spaces out to 5 m, whose point is taken where it writes one.
pub fn place_in_party_formation(game: &mut Game<'_>, creature: u32, controlled: u32) -> Option<Vec3> {
    let world = &*game.world;
    if !creature_update::party_byte(world, creature) || creature == selection::controlled(world.party_state()) {
        return None;
    }
    let (leader_at, orientation) = world.place(controlled).map(|l| (l.position, l.orientation))?;
    // A slot outside the table (none counted, -1) takes the table's last, as `slot_offset` does past it.
    let slot = usize::try_from(slot_raw(world, creature, controlled)).unwrap_or(SLOTS); // CALL 0x00631D90 at 0x006AA47B
    let offset = slot_offset(slot, true, world.party_state().follow.swapped);
    let mut spot = slot_offset_location(offset, leader_at, orientation);
    let Some(data) = area_grid(world, game.tables(), creature) else {
        return Some(spot); // slot 0xA0 at 0x006AA49C
    };
    if let Some(free) = data.free_formation_spot(spot, leader_at) {
        spot = free; // CALL 0x00A62A90 at 0x007606BC, 0x0073E7F0 at 0x00760703
    }
    Some(arrival_reach(game, data, controlled, creature, spot, leader_at))
}

/// `PartyFollow::SlotLocation` (0x007605B0)'s `movement` (tested at 0x0076068E): the host's walk grid for a follower in
/// an area (its slot 0xA0, `GetArea` 0x00695CD0, as `WouldBeLocation` passes it at 0x007608D6 and
/// `PlaceInPartyFormation` at 0x006AA49C). None for a follower in no area, or a host with no grid: the slot's spot then
/// stays where its offset puts it (`JZ 0x007607D2` at 0x00760699).
fn area_grid<'t>(world: &World, tables: &'t dyn Data, follower: u32) -> Option<&'t dyn Data> {
    in_area(world, follower).then_some(tables)
}

/// Whether `o` stands in an area (its slot 0xA0, `GetArea` 0x00695CD0, answering an area that exists).
fn in_area(world: &World, o: u32) -> bool {
    world.place(o).is_some_and(|p| world.get(p.area).is_some())
}

/// `CCArea::GetSafeLocation` (0x0073E370) about `at` in `data`'s grid for `follower`'s mover (reachable 1, snap 0,
/// creatureCheck 1), from radius `min` out to `max`: the point it writes, found or where the search stopped; none where
/// it writes nothing.
fn safe_place(game: &Game<'_>, data: &dyn Data, follower: u32, at: Vec3, min: f32, max: f32) -> Option<Vec3> {
    let probe = placement::safe_probe(game.world, game.tables(), follower, true);
    match data.safe_search_beyond(at, min, max, &probe)? {
        placement::SafeSearch::Found(p) | placement::SafeSearch::Stopped(p) => Some(p),
        _ => None,
    }
}

/// `PartyFollow::SlotLocation` (0x007605B0)'s last step for an arrival slot (arrival 1, 0x00760708), the slot's spot on
/// free ground already: with no straight walk from `spot` to the leader's place (`MovementPath::Direct(1, 1)`
/// 0x00A626F0 at 0x00760766, the follower's mover, start `spot` and goal `leader_at`), GetSafeLocation (0x0073E370 at
/// 0x007607CD) about the leader's place, from both personal spaces (slot 0x9C of the leader at 0x00760792 and of the
/// follower at 0x007607A4) out to 5 m, whose point is taken where it writes one; else `spot` as it is. `data` is the
/// follower's [`area_grid`].
///
/// The function's other steps stand where its callers make them: the slot's side and table ([`slot_offset`]), its turn
/// about the leader ([`slot_offset_location`]) and the free ground (`Data::free_formation_spot`, the [`Ground`] of
/// [`would_be`]).
///
/// Left:
/// - 0x00760786, the minimum radius 0 for a leader `GetCreatureById` (0x005D58C0) does not find: `WouldBeLocation` and
///   `PlaceInPartyFormation` hold the leader's creature, so only `PlaceParty` (0x006C73C0) with nobody controlled could
///   give it, and that caller's step is not made (below).
/// - 0x0076061A, `g_debugPartyFollowFormation` (0x00C371B0): a walking slot's table by a debug switch (the tight tables
///   0x00C0D3A0, 0x00C0D450 and 0x00C0D500, or the arrival's). It is 0, the walking table (`JA 0x00760667`), and
///   nothing in the game writes it.
/// - 0x007606BC and 0x00760703, the free ground's mover: `IsFree` and `NearestFree` take the follower's own movement
///   path, whose radius is half its controller's +4 (0x00A62AA5). The host's search (`Data::free_formation_spot`,
///   [`Ground`]) is handed no creature and asks with `Mover::default`'s radius, the callback being the one
///   `WouldBeLocation`'s, `MoveGroupTo`'s and `CatchUpMembers`' ports share.
/// - `PlaceParty`'s call (0x006C75BF, arrival 1): `crate::world::transition::place_party` takes the arrival slot's
///   offset alone and neither the free ground nor this step; it holds the world and its host's GetSafeLocation, no walk
///   grid.
pub fn arrival_reach(
    game: &mut Game<'_>,
    data: &dyn Data,
    leader: u32,
    follower: u32,
    spot: Vec3,
    leader_at: Vec3,
) -> Vec3 {
    // `MovementPath::Direct(1, 1)` judges the walk by the pathfinder's mover as the last search left it, not the
    // follower's own (`Pathfinding::World::CanWalkStraight` 0x00A46710 reads +0xC4 and +0xC0).
    if data.walk_straight(spot, leader_at, game.world.pathfinder_mover()) != Some(false) {
        return spot; // JNZ 0x007607D2 at 0x0076076D
    }
    let away =
        reach::per_space(game.world, game.tables(), leader) + reach::per_space(game.world, game.tables(), follower);
    safe_place(game, data, follower, leader_at, away, ARRIVAL_SAFE_REACH).unwrap_or(spot)
}

impl crate::game::commands::queue::Orders {
    /// What a follower is doing as `PartyFollow::ShouldMove` (0x00760980) reads it: its command under way
    /// (`GetCurrentCommandType` 0x0073C600) or, with none, its queue's first (the list at +0x2CC, read by the caller
    /// itself where the type came back 0); none for idle.
    fn doing(&self) -> Option<&CommandData> {
        self.current.as_ref().or(self.commands.front())
    }
}

/// `PartyFollow::LeaderPerceives` (0x00760940): whether `leader` perceives `follower`, the follower's id in the
/// leader's perception set (+0xC18); with either missing (a null pointer, 0x00760945-0x0076094F; the two are creatures,
/// so an object that is no creature is one missing) it is taken as perceived.
pub(crate) fn leader_perceives(world: &World, leader: u32, follower: u32) -> bool {
    match (world.creature(leader), world.creature(follower)) {
        (Some(l), Some(_)) => l.perception.perceives(follower),
        _ => true,
    }
}

/// Whether a follower is to be moved (0x00760980): past its start distance, and idle, playing an
/// animation or on a move not the player's, out of a fight; or else out of the leader's
/// perception with neither in combat (then jumped).
///
/// The start distance is measured on the ground from the leader's path's end while it walks a path of more than one
/// point, undriven, its state neither idle nor turning (0x00760A06-0x00760A2F: the host's `Motion`), else from where it
/// stands; it is the follower's personal space, the slot's length and 2 m, and 2 m more while the leader's state is
/// idle or turning (0x00760A8A-0x00760AA7, the host leaving such a leader out of `motion`). Exactly at the distance
/// moves (0x00760ABD `TEST AH, 0x41`).
pub(crate) fn should_move(world: &World, tables: &dyn Data, follower: u32, leader: u32, slot: usize) -> bool {
    if world.get(follower).is_none() || world.get(leader).is_none() {
        return false;
    }
    let (Some(o_place), Some(l_place)) = (world.place(follower), world.place(leader)) else {
        return false;
    };
    // `PartyFollow::ShouldMove` (0x00760980) is given the two creatures.
    let (Some(oc), Some(lc)) = (world.creature(follower), world.creature(leader)) else {
        return false;
    };
    let motion = world.party_state().motion.get(&leader);
    let reference = motion.map_or(l_place.position, |m| m.destination);
    let standing = motion.is_none();
    let start =
        reach::per_space(world, tables, follower) + slot_length(slot) + MARGIN + if standing { MARGIN } else { 0.0 };
    // Measured in line as `Distance2D` (0x0067A000) measures it (0x00760A33-0x00760A68: the sum, then its root, each
    // stored as a float).
    if distance_2d(o_place.position, reference) < start {
        return false;
    }
    // The leader's command under way (`GetCurrentCommandType` 0x0073C600 at 0x00760AFC, which reads the current record
    // alone): a Deathblow queued, with none begun or behind another command, does not hold the party.
    if crate::game::commands::current_command_type(world, leader) == DEATHBLOW {
        return false;
    }
    // Another area, dead, or fighting: its combat data's state (`[+0xC60]`) set, or its attack target (`[+0xC60]+4`)
    // not -1 (0x00760B93-0x00760BA6), as a click's attack leaves it
    // ([`crate::game::combat::CreatureData::attack_target`]) until combat is left or the target is gone, whether its
    // Attack command is still there or not. The test before them, an active party member's follower state being ACTIVE
    // or LOCKEDACTIVE (0x00760B32-0x00760B70), holds of every creature the update asks of, so it is not made here: the
    // active members are those of state ACTIVE or LOCKEDACTIVE (`members`), the hero too, which joins the pool's
    // follower map by its state like any other (`CCParty::AddToPool` 0x0063A020, its SetHero branch), and the followers
    // outside the party are not IsInParty's.
    if o_place.area == l_place.area
        && !world.creature_dead(follower)
        && oc.combat.state().is_out()
        && oc.combat.attack_target().is_none()
    {
        match world
            .orders(follower)
            .and_then(crate::game::commands::queue::Orders::doing)
        {
            None => return true,
            // A move's player flag (6) is read from the current command while it has sub-actions left, else from the
            // queue's first (0x00760BC1-0x00760BF8): a finished player's move with nothing queued holds the follower
            // no longer.
            Some(c) if c.kind == MOVE_TO_LOCATION => {
                let read = world
                    .under_way(follower)
                    .or(world.orders(follower).and_then(|q| q.commands.front()));
                if read.is_none_or(|c| !c.flag(FLAG_PLAYER)) {
                    return true;
                }
            }
            Some(c) if c.kind == PLAY_ANIMATION => return true,
            _ => {}
        }
    }
    !lc.combat.state().is_in_combat()
        && !oc.combat.state().is_in_combat()
        && !world.creature_dead(follower)
        && !leader_perceives(world, leader, follower)
}

/// `PartyFollow::ResetCatchUp` (0x00760C60): the catch-up of every creature in the active party (+0x234) and in the
/// non-party followers' list (+0x260) is made 0 (0x00760D5F-0x00760D61); an id that is no creature (`GetCreatureById`
/// 0x005D58C0 null, 0x00760D5D) is passed over, and a creature in neither list keeps its catch-up.
pub fn reset_catch_up(world: &mut World) {
    let listed: Vec<u32> = members(world)
        .into_iter()
        .chain(world.party_state().membership.non_party().iter().copied())
        .filter(|&o| is_creature(world, o))
        .collect();
    for o in listed {
        world.party_state_mut().catch_up.remove(&o);
    }
}

/// `PartyFollow::SetCatchUp` (0x00760460): a follower out of combat (its combat state 0) more than 2 m from the leader,
/// in 3-D, and not on the screen (`IsObjectOnScreen` 0x007C4D20) runs (distance - 2) / 2.5 m/s faster than its run
/// speed until the next plan (0x00AE1998, 0x00AE7108, 0x0076050B).
pub(crate) fn set_catch_up(world: &mut World, leader: u32, follower: u32) {
    let (Some(l), Some(_), Some(o_place)) = (world.place(leader), world.get(follower), world.place(follower)) else {
        return;
    };
    // The follower is a creature (`PartyFollow::SetCatchUp` 0x00760460 reads its combat data, +0xC60).
    if !world.creature(follower).is_some_and(|c| c.combat.state().is_out()) {
        return;
    }
    // The difference in single precision (`SUBPS`, 0x00760491), its squares summed on the x87 stack unrounded, x² + y²
    // then + z² (0x007604A5-0x007604B3), the sum stored as a float (0x007604B5) before its root (`_CIsqrt` 0x008E6240),
    // itself stored as a float (0x007604C2), as `distance_2d` takes its two.
    let [dx, dy, dz] = (l.position - o_place.position).to_array().map(f64::from);
    let sum = (dx * dx + dy * dy + dz * dz) as f32;
    let d = f64::from(sum).sqrt() as f32;
    if d > CATCH_UP_FROM && !world.party_state().on_screen.contains(&follower) {
        world
            .party_state_mut()
            .catch_up
            .insert(follower, (d - CATCH_UP_FROM) / CATCH_UP_PER);
    }
}

/// The int a move keeps its start's delay in, milliseconds (the click's move's int 0, 0x006ADF70;
/// here after CommandMoveToLocation's run and bDeactivateAtEnd): the host starts the walk then.
pub const MOVE_DELAY: usize = 2;

/// Gives a creature a move to `spot`, as the follow (0x0069EF30) and a click (0x006ADF70) do: a
/// move under way retargeted in place (no COMMAND_COMPLETE), else a new one queued after a hard clear
/// (commands.gda row 20), its start put off `delay_ms`; before it the click's drops the queue's moves and
/// the follow's the command numbered 20 ([`FOLLOW_REMOVED_COMMAND`]). `run` its flag 1, `player` its flag 6.
pub fn issue_move(game: &mut Game<'_>, o: u32, spot: Location, run: bool, player: bool, delay_ms: i32) {
    let spot = spot.unoriented();
    // The move's float 0: the click's own distance (0, `MoveGroupTo`'s FLDZ at 0x00638A73 and 0x00638CBD), the follow's
    // 1e-6.
    let distance = if player { 0.0 } else { FOLLOW_MOVE_DISTANCE };
    let Some(obj) = game.world.orders_mut(o) else { return };
    // A move under way retargeted in place (0x006ADF70; the follow's own at 0x00761042): the click's also sets the
    // command's player flag to 1 (its +0x10), the follow's writes flag 6 = 0.
    if let Some(c) = obj.current.as_mut().filter(|c| c.kind == MOVE_TO_LOCATION) {
        c.location = Some(spot);
        if c.ints.is_empty() {
            c.ints.push(0);
        }
        c.ints[0] = run.into();
        // The click's retarget also gives the move sub-action its new start delay, SetInteger(0, delay) (0x006AE030),
        // where the host reads it ([`MOVE_DELAY`]): a group move's member whose move is not yet under way takes the new
        // delay. The follow's writes the sub-action's two vectors and flags 3, 1 and 6, and no int
        // (0x00761042-0x0076109C), so the delay is kept.
        if player {
            if c.ints.len() <= MOVE_DELAY {
                c.ints.resize(MOVE_DELAY + 1, 0);
            }
            c.ints[MOVE_DELAY] = delay_ms;
        }
        c.set_flag(FLAG_RUN, run);
        c.set_flag(FLAG_PLAYER, player);
        if player {
            // The click's retarget makes the command the player's (+0x10 = 1, 0x006ADF95); the follow's leaves it.
            c.player_issued = true;
            // And its distance, SetFloat(0, distance) (0x006ADFFF): a follow's move the click takes over drops the
            // follow's 1e-6. (The follow's retarget writes no float, 0x00761042-0x0076109C.)
            if c.floats.is_empty() {
                c.floats.push(distance);
            }
            c.floats[0] = distance;
        }
        // Both retargets set the sub-action's flag 3 (0x006ADF70, 0x00761042): the move update searches afresh.
        c.set_flag(FLAG_REGOAL, true);
        return;
    }
    if player {
        // The click's, as it stood: the queue's moves dropped (`MoveToLocation` 0x006ADF70 itself goes straight to
        // `QueueMoveToLocation`, 0x006AE063; its port's to rule).
        obj.commands.retain(|c| c.kind != MOVE_TO_LOCATION);
    } else {
        // The follow's `ForScript_RemoveCommand(0x14)` first (0x007610A4-0x007610A8).
        let tables = game.tables();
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
    /// The data's flag 1 (`0069ef81 PUSH 0x1`), here int 0 too ([`crate::game::performing::run_flag`]).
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

/// `CCCreature::QueueMoveToLocation` (0x0069EF30): a new move to `spot` (vector 0 alone: [`Location::unoriented`]) with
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
            ints: vec![m.run.into(), 0, m.delay_ms],
            floats: vec![m.distance],
            location: Some(spot.unoriented()),
            flags,
            is_static: m.is_static,
            player_issued: m.player_issued,
            ..CommandData::default()
        },
        m.behaviour,
        m.front,
    )
}

/// The party's follow, its clock moved on by `seconds` (the party update 0x00630F60): planned every
/// 0.5 s while the party has another member or a non-party follower.
///
/// The party update is run by the controlled creature's own update (`CCCreature::Update` 0x006BE4B0 at 0x006BE85A, in
/// the statue block, `this` the controlled creature), with that update's seconds (`ObjectTimer` +8): it waits for the
/// creature's turn in the time slice (`World_Update` 0x0064B010): the host calls it at that turn, between the rings and
/// the heartbeat.
pub fn party_follow(game: &mut Game<'_>, seconds: f32, ground: Option<Ground>) {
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
    if members(game.world).len() > 1 || !game.world.party_state().membership.non_party().is_empty() {
        follow_update(game, ground);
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
    let mut followers = members(game.world);
    followers.extend(non_party(game.world));
    for follower in followers {
        // A creature with its appearance record (0x00760F32, 0x00760F3F: +0x7B0 not null), the leader left out
        // (0x00760F53). The record lives as long as the creature does (`per_space`'s +0x7B0), so the test is the kind's
        // alone: whether the member is active is not asked.
        let creature = is_creature(game.world, follower);
        if follower == leader || !creature {
            continue;
        }
        let Some(slot) = slot_of(game.world, follower, leader) else {
            continue;
        };
        // Its follow flag (`ForScript_GetFollowPartyLeader` 0x00632A80): TRUE for one with no follower-map entry.
        if !for_script_get_follow_party_leader(game.world, follower)
            || slot >= SLOTS
            || !should_move(game.world, game.tables(), follower, leader, slot)
        {
            continue;
        }
        let Some(spot) = would_be_location(game, follower, leader, slot as i32, false, ground) else {
            continue;
        };
        let here = game.world.place(follower).map_or(spot, |o| o.position);
        // CALL 0x0067A000 at 0x00760FFF.
        if distance_2d(spot, here) <= NEAR {
            continue;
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
                continue;
            }
            let at = Location {
                area,
                position: spot,
                facing: 0.0,
                orientation: None,
            };
            issue_move(game, follower, at, true, false, 0);
            continue;
        }
        // Far behind: its commands cleared, turned to the leader's orientation vector normalized in 3-D (0x00761111
        // `Vector3::Normalized`, `CCObject::SetOrientation` at 0x0076111C: a tilted leader's tilt kept), and a jump to
        // its slot of the arrival formation in the leader's area. WouldBeLocation's SlotLocation with arrival 1
        // (0x00760810 to 0x007605B0): for a follower in an area, the walk test to the leader's place (+0x120,
        // 0x00760846) and the safe place about it where there is none.
        let Some(spot) = would_be_location(game, follower, leader, slot as i32, true, ground) else {
            continue;
        };
        // The turn is kept on the object, not `place`d: the host would put the follower back where
        // it stood after carrying out the jump. (The host shows the jump, not the turn.)
        // `ForScript_ClearAllCommands(1, 0)` (0x007610F7-0x00761102): hard, a static command kept.
        let tables = game.tables();
        game.world.clear_all_commands_hard(tables, follower);
        if let Some(o) = game.world.place_mut(follower) {
            o.orientation = leader_orientation.normalized();
        }
        // `QueueJumpToLocation` (0x0073D080) with (spot, area, 1, 1, 0): reachable, in front, the follower's own facing
        // the jump's second vector.
        let tables = game.tables();
        game.world
            .queue_jump_to_location(tables, follower, spot, area, true, true, false);
    }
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

/// How long a click's same point is ignored, in the real clock's milliseconds, and how near is the same, metres squared
/// (0x00764020: 1000 ms, `0076404a CMP EAX,0x3e8`; 0.01 squared, the float at 0x00AF7498).
const REPEAT_WITHIN_MS: u32 = 1000;
const SAME_POINT: f32 = 0.01;
/// The microseconds of a millisecond, by which the real clock's reading is made `GetTickCount`'s unit.
const MICROSECONDS_PER_MS: i64 = 1000;
/// A point this near the controlled creature's own move's end gives no new order (0x00764020).
const SAME_DESTINATION: f32 = 0.1;
/// Each mover's start put off by this much more than the last's, milliseconds (0x006389F0).
const STAGGER_MS: i32 = 300;
/// The effects flags that leave a selected creature out of a group move (`00638a3a PUSH 0x81` for
/// `GetSelectionFiltered` at 0x00638A48): `EFFECT_FLAG_DISABLE_MOVEMENT` and `EFFECT_FLAG_DISABLE_INPUT`.
const IMMOBILE: i32 =
    crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED | crate::game::effects::FLAG_DISABLE_INPUT;

/// The move click (`HandleMessage_MoveCharacterToLocationMessage` 0x0070C9A0, read 2026-11-06), once the controlled
/// creature is alive (`0070ca4a CALL EDX (slot 0x1D0) / JNZ 0x0070cab5`) and the ground under the cursor walkable
/// (`0070ca50 CMP byte ptr [ESI+0xd4],AL / JZ 0x0070cab5`): `GameModeExplore::MoveTo` (`0070ca62 PUSH -0x1 / ... / CALL
/// 0x0070be80`): the steering's move ([`group_move`], `0070becd CALL 0x00764020`), then
/// `Orders::OrderReceived(creature, -1)` (`0070bed7 CALL 0x007f6370`, event 90, run at once); then, where the module
/// has its tutorial control (`0070ca8f CMP dword ptr [EAX+0x498],0x0 / JZ 0x0070cab5`),
/// `TutorialControl::SendEvent(0x431, 0)` (`0070caab PUSH 0x431 / CALL 0x00693290`), the training mode's "moved" step
/// (EVENT_TYPE_TRAINING_MOVE, 1073). Both whether or not the steering took the click.
///
/// `PlayerSteering::MoveToPoint` (0x00764020) asks `CCParty::MoveGroupTo` with run 1, a literal (`00764122 PUSH 0x1`):
/// a click runs the party whatever its run/walk toggle (+0x4A8), which only the steering's own input reads (`ReadInput`
/// 0x00763A00).
pub fn move_click(game: &mut Game<'_>, point: Vec3, ground: Option<Ground>) {
    let leader = controlled(game.world.party_state());
    if game.world.get(leader).is_none() || game.world.creature_dead(leader) {
        return;
    }
    group_move(game, point, true, ground); // CALL 0x006389F0 at 0x0076412C, run 1 pushed at 0x00764122
    through_functions(game, |f| {
        explore_actions::order_received(f, leader, crate::scripting::value::OBJECT_INVALID);
    });
    through_functions(game, |f| f.send_training_event(TRAINING_MOVE, None));
}

/// The pre-move byte `s_movePressed` (0x00C35E77), which `HandleMessage_MoveCharacterToLocationMessage` (0x0070C9A0)
/// tests. It is set by `PreMoveCharacterToLocationMessage` (0x0070AAF0) on the act button's press, and cleared by the
/// release's handler (0x0070CA18) and by `GameModeExplore::UpdateInputContext` (0x00710120).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MovePressed(bool);

impl MovePressed {
    /// `PreMoveCharacterToLocationMessage` (0x0070AAF0): `s_movePressed = 1`.
    pub fn press(&mut self) {
        self.0 = true;
    }

    /// Whether a press has armed the move.
    pub fn armed(self) -> bool {
        self.0
    }

    /// `s_movePressed = 0`, as `UpdateInputContext` (0x00710120) writes it.
    pub fn disarm(&mut self) {
        self.0 = false;
    }

    /// The release's test of the byte in `HandleMessage_MoveCharacterToLocationMessage` (0x0070C9A0). Unarmed
    /// (`0070c9c7 CMP byte ptr [0x00c35e77],0 / JNZ`), the handler plays the interface's [`CLICK_SOUND`] at row
    /// [`CLICK_SOUND_INDEX`] and does nothing else: the answer is false. Armed, it clears the byte (`0070ca18`) and
    /// goes on to the move: the answer is true.
    pub fn release(&mut self) -> bool {
        std::mem::take(&mut self.0)
    }
}

/// The interface sound row an unarmed move release plays (`0070c9f6 PUSH 0x3` for the GUI system's slot 0x124 call at
/// 0x0070CA00).
pub const CLICK_SOUND_INDEX: i32 = 3;
/// The name played with it (the wide string at 0x00B05DAC, pushed at 0x0070C9D0).
pub const CLICK_SOUND: &str = "Click";

/// The armed release's ground test in `HandleMessage_MoveCharacterToLocationMessage` (0x0070C9A0). The move goes to the
/// pick's ground point only where `CanMoveTo` judged it walkable (the explore's +0xD4, `0070ca50 CMP byte ptr
/// [ESI+0xd4],AL / JZ`). With no ground picked (+0xD0 null, `0070ca5e TEST EAX,EAX / JZ`) the caller has no point to
/// pass. Where there is a point, [`move_click`] does the move.
pub fn move_destination<P>(at: P, walkable: bool) -> Option<P> {
    walkable.then_some(at)
}

/// The training mode's step a move click answers (`SendEvent(0x431, 0)` at the end of 0x0070C9A0).
const TRAINING_MOVE: i32 = 0x431;

/// A player's move order (the steering's 0x00764020, then the group move 0x006389F0, DAOLib dev/PARTY.md, "Orders to
/// the selected"): the same point again within a second, or one within 0.1 m of the controlled creature's walk's goal,
/// does nothing. The movers are the selected creatures whose effects disable neither their movement nor their input;
/// with none, nothing more. Else the controlled creature to `point`, and each other mover to its walking slot about it
/// (`slot_of` from the controlled creature; the party's sides), turned the way from the controlled creature to it; all
/// player's orders (flag 6), run as `run` says: 1 from the steering, its one caller in the exe (`00764122 PUSH 0x1`),
/// not the party's run/walk toggle (+0x4A8). Each other mover's start is put off min(slot + 1, movers) x 300 ms, each
/// 300 ms more where the controlled creature is farther from the point than the last mover, a fifth of that while the
/// controlled creature's combat state is 1. A point behind the controlled creature swaps the sides.
///
/// Left: a mover whose slot is outside the walking table (negative, or past 10) is given no order. The exe reads
/// `s_walkFormation + slot * 0x10` unbounded there (0x00760667-0x00760671: the arrival table for 11 to 21, other data
/// beyond), but the game selects only party members behind a controlled party member (`Party::Select` 0x00639E50, the
/// drag's list 0x007121E0, 0x006377E0 for a controlled creature leaving), whose slots are their party indices less one.
pub fn group_move(game: &mut Game<'_>, point: Vec3, run: bool, ground: Option<Ground>) {
    let leader = controlled(game.world.party_state());
    let (Some(_), Some(l_place)) = (game.world.get(leader), game.world.place(leader)) else {
        return;
    };
    let (area, from, orientation) = (l_place.area, l_place.position, l_place.orientation);
    // The real clock, not the world's (`GetTickCount`, 0x00764040): a second passes while the game is paused. The count
    // is 32 bits and the difference is taken unsigned (`SUB / CMP EAX,0x3e8 / JNC`), so it wraps as the exe's does.
    let now = game.world.slice().now_us().div_euclid(MICROSECONDS_PER_MS) as u32;
    // The repeat, against the steered creature's own last order (the steering is each creature's, so another creature's
    // click is no repeat of this one's): strictly under 0.01 squared on the ground (z taken as 0, `00764061 FLDZ / FMUL
    // ST0`), within the second (`0076404a CMP EAX,0x3e8 / JNC 0x00764080`); `0076406f FCOMP [0x00af7498] / TEST AH,0x5
    // / JNP 0x0076413b` leaves before the keep, so neither the point nor the tick is kept then. A creature never
    // ordered has the constructor's tick 0 and the origin (0x00763650), which a machine up over a second never repeats:
    // none here.
    if let Some(last) = game.world.party_state().follow.last_orders.get(&leader)
        && now.wrapping_sub(last.tick) < REPEAT_WITHIN_MS
        && {
            let (dx, dy) = (last.point.x - point.x, last.point.y - point.y);
            dx * dx + dy * dy < SAME_POINT
        }
    {
        return;
    }
    // Kept whether or not the group move follows (0x00764131).
    game.world
        .party_state_mut()
        .follow
        .last_orders
        .insert(leader, LastOrder { tick: now, point });
    // The walk's own goal (the path object B's +0x30, `[[creature+0xA40]+0x30]`, which every stop zeroes, 0x00A62F30;
    // DAOLib dev/PATHFINDING.md): a click strictly within 0.1 m of it, in three dimensions (`007640af FLD [EAX+0x30]`
    // .. `00764108 FCOMP double ptr [0x00ae7d70] / TEST AH,0x1 / JNZ 0x00764131`), orders nothing. Not the creature's
    // own place: a click where an idle creature stands is a move all the same. B's goal is the host's mover's path end
    // (`PartyData::motion`, kept while the creature walks a path, as `MovementPath::SetGoal` 0x00A629C0 writes +0x30 at
    // `00a629d2 MOVAPS [ECX+0x30],XMM0`); a creature standing has none, B+0x30 zeroed by `MovementPath::Clear`
    // (`00a62f30 FLDZ / ... / FST float ptr [ESI+0x30]`), so the click is measured from the origin.
    let goal = game
        .world
        .party_state()
        .motion
        .get(&leader)
        .map_or(Vec3::ZERO, |m| m.destination);
    if goal.distance(point) < SAME_DESTINATION {
        return;
    }
    // The movers: the selection in its order less each creature whose effects disable its movement or its input
    // (`GetSelectionFiltered(0x81)` at 0x00638A48). With none left nobody is ordered, the controlled creature neither
    // (0x00638A53, 0x00638A62); with any left the controlled creature is ordered all the same, left out or not
    // (0x00638A86), and the count and the last creature below are the filtered list's.
    let movers = selection::selection_filtered(game.world, game.tables(), IMMOBILE);
    if movers.is_empty() {
        return;
    }
    // The way from the controlled creature to the point in 3-D, its orientation vector (+0x130) where the point is
    // exactly where it stands (0x00638A9F-0x00638AC0), else made a unit vector by `Vector3::Normalized` (0x00451A30 at
    // 0x00638AD5), which answers (1, 0, 0) for a way a millimetre long or under; the sides swap only for a way strictly
    // behind it (0x00638B0D `TEST AH, 0x41`), so a click on its own spot swaps nothing. The slots are turned by the
    // way's bearing alone (`SlotOffsetLocation` 0x00A38A40, `Vector3::ToAngle`).
    let way = point - from;
    let way = if way == Vec3::ZERO {
        orientation
    } else {
        way.normalized()
    };
    if orientation.dot(way) < 0.0 {
        flip_sides(game.world);
    }
    let at = |position| Location {
        area,
        position,
        facing: 0.0,
        orientation: None,
    };
    issue_move(game, leader, at(point), run, true, 0);
    let swapped = game.world.party_state().follow.swapped;
    let count = movers.len() as i32;
    // Every mover's start is put off 300 ms more when the controlled creature is farther from the point on the ground
    // than the movers' last creature is (0x00638B4B-0x00638BDE: strictly, the squared distances, z counted as 0), else
    // none's. Each difference is single precision (`SUBPS`), its squares summed on the x87 stack and the sum stored as
    // a float (0x00638B80, 0x00638BC1) before the compare, as `distance_2d` takes its sum.
    let ground_off = |at: Vec3| {
        let (dx, dy) = (f64::from(at.x - point.x), f64::from(at.y - point.y));
        (dx * dx + dy * dy) as f32
    };
    let leader_off = ground_off(from);
    let last_off = movers
        .last()
        .and_then(|&m| game.world.place(m))
        .map_or(0.0, |o| ground_off(o.position));
    let extra = if leader_off > last_off { STAGGER_MS } else { 0 };
    let fighting = game
        .world
        .creature(leader)
        .is_some_and(|l| l.combat.state().is_in_combat());
    for member in movers {
        if member == leader {
            continue;
        }
        let Some(slot) = slot_of(game.world, member, leader).filter(|s| *s < SLOTS) else {
            continue;
        };
        let spot = slot_offset_location(WALKING[if swapped { swap(slot) } else { slot }], point, way);
        let spot = ground.and_then(|g| g(spot, point)).unwrap_or(spot);
        let mut delay = (slot as i32 + 1).min(count) * STAGGER_MS + extra;
        if fighting {
            delay /= 5;
        }
        issue_move(game, member, at(spot), run, true, delay);
    }
}

/// A conversation's end (`CCParty::CatchUpMembers` 0x006326C0, from GameModeDialog's leave): unless the party holds,
/// every member of the active list but the controlled creature (no slot limit, 0x006326E7) that the controlled creature
/// is no longer perceived by, by the member's own perception range and the ray between their eyes (`IsStillPerceived`
/// with its third argument 0, 0x0063279B; `view` and `ray` are as
/// [`crate::game::combat::perception::still_perceived_in_own_range`]'s), is set on its walking slot at once
/// (GetFollowerWouldBeLocation, then `SetPosition` with no area, 0x006327DA).
pub fn party_after_conversation(
    world: &mut World,
    ground: Option<Ground>,
    view: &dyn Fn(&World, u32, u32) -> bool,
    ray: &dyn Fn(&World, u32, u32) -> bool,
) {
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
        if let Some(o) = world.place_mut(member) {
            o.position = spot;
        }
        world.after_set_location(member);
    }
}
