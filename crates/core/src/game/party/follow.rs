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
//! (0x00712830's case 4) is gui/explore_actions.rs's `perform_action_on_target`.
//!
//! Departures, each the host's to give later: the walk's free-cell cleanup is the host's walk
//! grid (`Ground`, the spot stepped back toward the leader to walkable ground with a straight
//! line to it), not the follower's own MovementController's IsFree and its search within 2 m;
//! a slot past 10 (GetSafeLocation within 4 m, `would_be_location`) is the leader's own place where the
//! host has no walk grid (only GetFollowerWouldBeLocation asks it, as the update skips such a slot).

use crate::game::combat::attack::reach::per_space;
use crate::game::combat::perception::distance_2d;
use crate::game::commands::{
    CommandData, DEATHBLOW, FLAG_PLAYER, FLAG_REGOAL, FLAG_RUN, Location, MOVE_TO_LOCATION, PLAY_ANIMATION,
};

use crate::game::party::follower_info::for_script_get_follow_party_leader;
use crate::game::party::membership::members;
use crate::game::party::selection::controlled;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::world::World;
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
/// The party's follow state: its 0.5 s accumulator (party +0x224), the time since the sides last
/// swapped (+0x228) and whether they are swapped (the byte +0x450 being 0); and the last move
/// order's time and point (the steering's, 0x00764020).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FollowState {
    pub timer: f32,
    pub since_flip: f32,
    pub swapped: bool,
    pub last_order: Option<(f64, Vec3)>,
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
pub fn slot_length(slot: usize) -> f32 {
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
/// bearing of `dir` alone (`Vector3::ToAngle` 0x004EE570 at 0x00A38A9B, then `Quaternion::FromYawPitchRoll(yaw, 0, 0)`):
/// the direction's length and its z count for nothing, and the offset has no z, so the spot keeps `at`'s height.
///
/// The exe turns the offset as a unit vector (`Vector3::Normalized` 0x00451A30 at 0x00A38A85, `Quaternion::RotateVector`
/// 0x004CB6D0 at 0x00A38AB6) and scales it back by its length (`_CIsqrt` at 0x00A38AF6): the turn about z written out
/// here. Left: the offset's third float (0x00A38A7E), which a turn about z would add to the height as it stands, as the
/// formation tables are held as (x, y) pairs ([`WALKING`], [`ARRIVAL`]); and the `ADDPS` at 0x00A38B35 adding the
/// quaternion's w to the out vector's fourth float, a lane `Vec3` has not and no caller reads.
pub fn slot_offset_location(offset: (f32, f32), at: Vec3, dir: Vec3) -> Vec3 {
    let (x, y) = offset;
    let way = forward(dir.to_angle());
    Vec3::new(at.x + x * way.y + y * way.x, at.y - x * way.x + y * way.y, at.z)
}

/// A facing (the game's degrees, as `GetFacing`) as a way in x and y: a model looks along its +y at
/// 0, turned anticlockwise (Paragon's walk.rs).
pub fn forward(facing: f32) -> Vec2 {
    Vec3::from_angle(facing).xy() // `Vector3::FromAngle` 0x004EAE30
}

/// A follower's slot behind `leader` as the exe counts it (0x00631D90, checked by lib-agent-2):
/// with i its index in the active party, i - 1, the one at index 0 taking the leader's (L - 1, L
/// -1 for a leader outside it); one not in the party count - 1 + j, j its index among the
/// non-party followers' list (+0x260) as it stands, every id in it counted, one naming no creature too
/// (`VectorIndexOf` 0x0063C4B0 at 0x00631DDD); -1 in neither (0x00631DE4 `JL` on that index, then `OR EAX, -1`).
/// Negative is past the table, as the exe's unsigned compare takes it. A creature in both lists (the exe would count it
/// by its party index, 0x00631DAF and 0x00631DBA returning before the search) is not a case here: the list takes no
/// pool member (`add_non_party_follower`, 0x006342E0) and one in it is no party member ([`crate::game::party::membership::in_party`]).
pub(crate) fn slot_raw(world: &World, follower: u32, leader: u32) -> i32 {
    let party = members(world);
    let index = |list: &[u32], o: u32| list.iter().position(|&m| m == o).map_or(-1, |i| i as i32);
    // 0x00631DAF: index 0 takes the leader's; 0x00631DBA: a positive index less one.
    match index(&party, follower) {
        0 => index(&party, leader) - 1,
        i if i > 0 => i - 1,
        _ => match index(world.party_state.membership.non_party(), follower) {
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

/// GetFollowerWouldBeLocation's answer (0x00632640 to 0x00760810(..., arrival 0)): [`would_be_location`] of the slot the exe
/// counts for `o` behind `leader`, whoever it is (`slot_raw`). None for the leader itself: the exe answers false for
/// `param_1 == param_2` (0x00632640's `param_1 != param_2` test, `CCParty::GetFollowerFormationPositionForControlled`
/// 0x00632BB0 passing the controlled creature).
pub fn get_follower_would_be_location(f: &Functions<'_>, o: u32, leader: u32, ground: Option<Ground>) -> Option<Vec3> {
    if o == leader {
        return None;
    }
    let slot = slot_raw(f.world, o, leader); // CALL 0x00631D90 at 0x0063265A
    would_be_location(f, o, leader, slot, false, ground) // CALL 0x00760810 at 0x00632691
}

/// How far about the leader `PartyFollow::WouldBeLocation` looks for a safe place for a slot past the formation's last,
/// metres (the float 0x00ADEF1C, loaded at 0x00760911).
const PAST_SLOTS_SAFE_REACH: f32 = 4.0;

/// `PartyFollow::WouldBeLocation` (0x00760810): where `follower`'s slot `slot` (as `GetFollowerSlot` counts it, compared
/// unsigned with 10 at 0x00760819, so a negative one is past it) puts it about `leader`.
///
/// A slot of the table: `PartyFollow::SlotLocation` (0x007605B0 at 0x007608E9) about the leader's place (+0x120), turned
/// by its movement direction (+0xAB0), or by its orientation (+0x130) where that direction's length is under 0.99
/// (0x007608A1, [`would_be`]); for a follower in an area (its slot 0xA0 at 0x007608D6) on free ground (`ground`), and for an
/// arrival slot then [`arrival_reach`]. A slot past it: `CCArea::GetSafeLocation` (0x0073E370 at 0x0076092B) in the leader's
/// area (its slot 0xA0 at 0x00760927) about the leader's place, out to 4 m, for the follower's mover (`Movement` 0x006A2570
/// at 0x0076090C), reachable 1, snap 0, creatureCheck 1, from radius 0: the point it writes, else the leader's place, which
/// `out` was given first (0x00760826-0x0076083D). None for no leader.
///
/// Left:
/// - 0x00760888, the direction's z in the length test: the host's `Motion::direction` is the way in x and y alone, so
///   the z term is 0.
/// - 0x00760927, the search's area: the exe asks the leader's area, and the probe here lists the creatures of the
///   follower's ([`Functions::safe_probe`]). They differ only for a creature in another area than the controlled one,
///   on a slot past the table: `PartyFollow::Update` (0x00760DC0) asks for no slot past 10, so only a script's
///   GetFollowerWouldBeLocation (0x00666650) of a creature in neither list could, and the party travels together.
/// - 0x0076090C, `Movement` of a null follower (an id naming no creature given to GetFollowerWouldBeLocation,
///   0x00632640 passing `GetCreatureById`'s answer on): the exe reads +0xA40 of a null pointer there.
/// - `CCParty::CatchUpMembers` (0x006326C0, [`party_after_conversation`]) reaches this through 0x00632640 and keeps
///   its own call of [`would_be`]: it asks for active members only, whose slots are of the table, and holds no host.
pub fn would_be_location(
    f: &Functions<'_>,
    follower: u32,
    leader: u32,
    slot: i32,
    arrival: bool,
    ground: Option<Ground>,
) -> Option<Vec3> {
    let leader_at = f.world.get(leader)?.position;
    let in_area = |o: u32| f.world.get(o).is_some_and(|o| f.world.get(o.area).is_some());
    match usize::try_from(slot) {
        Ok(slot) if slot < SLOTS => {
            let ground = ground.filter(|_| in_area(follower)); // `movement` tested at 0x0076068E
            let spot = would_be(f.world, leader, slot, arrival, ground)?;
            Some(match area_grid(f, follower) {
                Some(data) if arrival => arrival_reach(f, data, leader, follower, spot, leader_at),
                _ => spot,
            })
        }
        _ => {
            let data = f.data.filter(|_| in_area(leader));
            let probe = f.safe_probe(follower, true);
            match data.and_then(|d| d.safe_search_beyond(leader_at, 0.0, PAST_SLOTS_SAFE_REACH, &probe)) {
                Some(
                    crate::world::placement::SafeSearch::Found(p) | crate::world::placement::SafeSearch::Stopped(p),
                ) => Some(p),
                _ => Some(leader_at),
            }
        }
    }
}

/// The non-party followers (AddNonPartyFollower; `CCParty::IsNonPartyFollower` 0x00631870), those in the party left out.
fn non_party(world: &World) -> Vec<u32> {
    let party = members(world);
    world
        .party_state
        .membership
        .non_party()
        .iter()
        .copied()
        .filter(|f| !party.contains(f) && world.get(*f).is_some_and(|o| o.kind == ObjectType::Creature))
        .collect()
}

/// Where a follower's slot is about `leader` (0x00760810; the offset turned by the leader's yaw and added to its place is
/// `PartyFollow::SlotOffsetLocation`, 0x00A38A40): the leader's place plus the slot's
/// offset, turned by its way while it moves, by its facing when it stands; the sides as the party
/// has them; on free ground where the host has it.
pub fn would_be(world: &World, leader: u32, slot: usize, arrival: bool, ground: Option<Ground>) -> Option<Vec3> {
    let l = world.get(leader)?;
    let moving = world.party_state.motion.get(&leader).map(|m| m.direction);
    let way = moving
        .filter(|d| d.x.hypot(d.y) >= UNIT)
        .unwrap_or_else(|| forward(l.facing()));
    let offset = slot_offset(slot, arrival, world.party_state.follow.swapped);
    let spot = slot_offset_location(offset, l.position, Vec3::new(way.x, way.y, 0.0));
    Some(ground.and_then(|g| g(spot, l.position)).unwrap_or(spot))
}

/// `CSSubActionHandler::JumpToObject` (sub-action 32, 0x007A3C80, 0x007A3D26-0x007A3EDF): where `CommandJumpToObject(target)`
/// puts `mover` before the safe-location search, by the target's type byte (+0x14, 0x007A3D40), and the orientation it is given
/// there (none: it keeps its own). DAOLib dev/LOAD_EVENTS.md "Jumping to the leader mid-area", dev/PATHFINDING.md section 8B.
/// - A creature: a party member (its party byte set) sent to the controlled creature takes its slot of the arrival formation
///   about it and keeps its orientation; any other mover a random way (`RandomSymmetric(360)` degrees, unit x turned about z)
///   at both personal spaces from it, facing it.
/// - A placeable: its use point nearest its place, facing it ([`crate::world::objects::placeables::jump_point_of_placeable`]).
/// - A waypoint: its place and its orientation.
/// - Anything else: the mover's personal space out along the target's orientation, facing it.
///
/// The host then asks GetSafeLocation within 5 m of the answer.
pub fn jump_spot(f: &mut Functions<'_>, mover: u32, target: u32) -> Option<(Vec3, Option<Vec3>)> {
    let t = f.world.get(target)?;
    let (kind, at, orientation) = (t.kind, t.position, t.orientation);
    // Where the jump lands, the way to the target from there made unit (`Vector3::Normalized` 0x00451A30, CALL at 0x007A3ED2):
    // the facing the creature is given (`CCObject::SetOrientation` 0x00694CE0 at 0x007A3F8C).
    let facing_target = |spot: Vec3| (spot, Some((at - spot).normalized()));
    match kind {
        ObjectType::Creature => {}
        // The placeable's branch (0x007A3DA6): its use point nearest its place, facing the placeable.
        ObjectType::Placeable => {
            return crate::world::objects::placeables::jump_point_of_placeable(f.world, target)
                .map(|(s, way)| (s, Some(way)));
        }
        // Type byte 13, the waypoint's (0x007A3D8E): its own place, and its orientation (+0x130) taken as it is.
        ObjectType::Waypoint => return Some((at, Some(orientation))),
        // Any other object (0x007A3D57): the mover's personal space (its slot 0x9C, CALL at 0x007A3D61) along the target's
        // orientation (+0x130, `Vector3::Scale3` 0x008D8B00 at 0x007A3D73) from its place, facing it.
        _ => return Some(facing_target(at + orientation * per_space(f, mover))),
    }
    // The target the controlled creature (`IsControlled` at 0x007A3E00) and the mover's party byte set (`InPartyByte` at
    // 0x007A3E0B): its place in the formation (CALL 0x006AA440 at 0x007A3E1C), the target's own place where that answers
    // false (the mover the controlled creature itself). The mover keeps its own orientation (+0x130, 0x007A3E21).
    if target == controlled(f.world) && crate::game::creature_update::party_byte(f.world, mover) {
        return Some((place_in_party_formation(f, mover, target).unwrap_or(at), None)); // CALL 0x006AA440 at 0x007A3E1C
    }
    // `RandomSymmetric(360)` (0x0073D540 at 0x007A3E32): the stream the fan search shares, from -360 to 359, in degrees made
    // radians by the double at 0x00AF14C0 (`FMUL` at 0x007A3E3F) and rounded to a float (0x007A3E45).
    let degrees = f.world.random.symmetric(360);
    let radians = (f64::from(degrees) * crate::math::angle::RADIANS_PER_DEGREE) as f32;
    // Unit x turned about unit z by it (`Vector3::RotateAboutAxis` 0x0053DFA0 at 0x007A3E61).
    let way = Vec3::X.rotate_about_axis(Vec3::Z, radians);
    // Both personal spaces (slot 0x9C of the target at 0x007A3E73, then the mover's at 0x007A3E83, `FADD` at 0x007A3E85).
    let away = per_space(f, target) + per_space(f, mover);
    // `Vector3::Scale3` (0x008D8B00 at 0x007A3E9F) added to the target's place (`ADDPS` at 0x007A3EB5).
    Some(facing_target(way * away + at))
}

/// The squared distance in x and y from the controlled creature under which the callers of
/// `CCCreature::PlaceInPartyFormation` (`ScriptCommand::SETPOSITION` 0x006554B0, `CSSubActionHandler::JumpToLocation`
/// 0x007A4100) ask it for a party member's formation slot instead of the spot given.
const NEAR_CONTROLLED_SQUARED: f32 = 0.01;

/// The gate `ScriptCommand::SETPOSITION` (0x006554B0, at 0x006555F9) and `CSSubActionHandler::JumpToLocation` (0x007A4100, at
/// 0x007A426A) both put before `CCCreature::PlaceInPartyFormation`: a creature whose party byte is set (`InPartyByte`
/// 0x0069F140), not the controlled creature (`IsControlled` 0x006A7D30), asked for a spot whose squared distance in x and y
/// from the controlled creature is under 0.01, takes its place in the formation ([`place_in_party_formation`]); any other
/// creature or spot, the spot given. The exe then asks GetSafeLocation about the answer, as the callers here do.
pub fn place_near_controlled_in_formation(f: &Functions<'_>, creature: u32, at: Vec3) -> Vec3 {
    let leader = controlled(f.world);
    let Some(l) = f.world.get(leader) else { return at };
    let near = at.xy().distance_squared(l.position.xy()) < NEAR_CONTROLLED_SQUARED;
    if near && crate::game::creature_update::party_byte(f.world, creature) && creature != leader {
        return place_in_party_formation(f, creature, leader).unwrap_or(at);
    }
    at
}

/// How far about the controlled creature `PartyFollow::SlotLocation` looks for a safe place for an arrival slot it has no
/// straight walk from, metres (the float 0x00AE7308, loaded at 0x007607B8).
const ARRIVAL_SAFE_REACH: f32 = 5.0;

/// `CCCreature::PlaceInPartyFormation` (0x006AA440): `creature`'s place in the arrival formation about `controlled`, or None
/// (the exe's false, its `out` left as it was) for a creature whose party byte is clear (`InPartyByte` 0x0069F140) or that is
/// the controlled creature (`IsControlled` 0x006A7D30).
///
/// The slot is `CCParty::GetFollowerSlot` (0x00631D90, [`slot_raw`]) of the creature behind `controlled`, and the place
/// `PartyFollow::SlotLocation` (0x007605B0, arrival 1): the slot's offset of the arrival table (0x00C0D2F0) on the sides the
/// party has, turned by the bearing of the controlled creature's orientation vector (+0x130, `SlotOffsetLocation`
/// 0x00A38A40) and added to its place (+0x120). Where the creature is in an area (its slot 0xA0, `GetArea` 0x00695CD0) the
/// walk grid's steps follow: a spot not free moved to the nearest free one back toward the controlled creature (`IsFree`
/// 0x00A62A90, `NearestFree` 0x0073E7F0); then, with no straight walk from it to the controlled creature
/// (`MovementPath::Direct(1, 1)` 0x00A626F0), GetSafeLocation (0x0073E370) about the controlled creature, from both personal
/// spaces out to 5 m, whose point is taken where it writes one.
pub fn place_in_party_formation(f: &Functions<'_>, creature: u32, controlled: u32) -> Option<Vec3> {
    let world = &*f.world;
    if !crate::game::creature_update::party_byte(world, creature)
        || creature == crate::game::party::selection::controlled(world)
    {
        return None;
    }
    let (leader_at, orientation) = world.get(controlled).map(|l| (l.position, l.orientation))?;
    // A slot outside the table (none counted, -1) takes the table's last, as `slot_offset` does past it.
    let slot = usize::try_from(slot_raw(world, creature, controlled)).unwrap_or(SLOTS); // CALL 0x00631D90 at 0x006AA47B
    let offset = slot_offset(slot, true, world.party_state.follow.swapped);
    let mut spot = slot_offset_location(offset, leader_at, orientation);
    let Some(data) = area_grid(f, creature) else {
        return Some(spot); // slot 0xA0 at 0x006AA49C
    };
    if let Some(free) = data.free_formation_spot(spot, leader_at) {
        spot = free; // CALL 0x00A62A90 at 0x007606BC, 0x0073E7F0 at 0x00760703
    }
    Some(arrival_reach(f, data, controlled, creature, spot, leader_at))
}

/// `PartyFollow::SlotLocation` (0x007605B0)'s `movement` (tested at 0x0076068E): the host's walk grid for a follower in an
/// area (its slot 0xA0, `GetArea` 0x00695CD0, as `WouldBeLocation` passes it at 0x007608D6 and `PlaceInPartyFormation` at
/// 0x006AA49C). None for a follower in no area, or a host with no grid: the slot's spot then stays where its offset puts it
/// (`JZ 0x007607D2` at 0x00760699).
fn area_grid<'a>(f: &Functions<'a>, follower: u32) -> Option<&'a dyn crate::world::game::Data> {
    let in_area = f.world.get(follower).is_some_and(|o| f.world.get(o.area).is_some());
    f.data.filter(|_| in_area)
}

/// `PartyFollow::SlotLocation` (0x007605B0)'s last step for an arrival slot (arrival 1, 0x00760708), the slot's spot on free
/// ground already: with no straight walk from `spot` to the leader's place (`MovementPath::Direct(1, 1)` 0x00A626F0 at
/// 0x00760766, the follower's mover, start `spot` and goal `leader_at`), GetSafeLocation (0x0073E370 at 0x007607CD) about the
/// leader's place, from both personal spaces (slot 0x9C of the leader at 0x00760792 and of the follower at 0x007607A4) out
/// to 5 m, whose point is taken where it writes one; else `spot` as it is. `data` is the follower's [`area_grid`].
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
///   0x00C0D3A0, 0x00C0D450 and 0x00C0D500, or the arrival's). It is 0, the walking table (`JA 0x00760667`), and nothing
///   in the game writes it.
/// - 0x007606BC and 0x00760703, the free ground's mover: `IsFree` and `NearestFree` take the follower's own movement
///   path, whose radius is half its controller's +4 (0x00A62AA5). The host's search (`Data::free_formation_spot`,
///   [`Ground`]) is handed no creature and asks with `Mover::default`'s radius, the callback being the one
///   `WouldBeLocation`'s, `MoveGroupTo`'s and `CatchUpMembers`' ports share.
/// - `PlaceParty`'s call (0x006C75BF, arrival 1): `crate::world::transition::place_party` takes the arrival slot's offset alone
///   and neither the free ground nor this step; it holds the world and its host's GetSafeLocation, no walk grid.
pub fn arrival_reach(
    f: &Functions<'_>,
    data: &dyn crate::world::game::Data,
    leader: u32,
    follower: u32,
    spot: Vec3,
    leader_at: Vec3,
) -> Vec3 {
    let mover = crate::ai::move_update::mover_of(Some(data), f.world, follower);
    if data.walk_straight(spot, leader_at, mover) != Some(false) {
        return spot; // JNZ 0x007607D2 at 0x0076076D
    }
    let away = per_space(f, leader) + per_space(f, follower);
    let probe = f.safe_probe(follower, true);
    match data.safe_search_beyond(leader_at, away, ARRIVAL_SAFE_REACH, &probe) {
        Some(crate::world::placement::SafeSearch::Found(p) | crate::world::placement::SafeSearch::Stopped(p)) => p,
        _ => spot,
    }
}

/// What a follower is doing as `PartyFollow::ShouldMove` (0x00760980) reads it: its command under way
/// (`GetCurrentCommandType` 0x0073C600) or, with none, its queue's first (the list at +0x2CC, read by the caller itself
/// where the type came back 0); none for idle.
fn doing(world: &World, o: u32) -> Option<&CommandData> {
    world.get(o).and_then(|o| o.current.as_ref().or(o.commands.front()))
}

fn combat_state(world: &World, o: u32) -> crate::game::combat::combat_data::CombatState {
    world.get(o).map(|o| o.creature.combat.state()).unwrap_or_default()
}

/// `PartyFollow::LeaderPerceives` (0x00760940): whether `leader` perceives `follower`, the follower's id in the leader's
/// perception set (+0xC18); with either missing (a null pointer, 0x00760945-0x0076094F) it is taken as perceived.
pub fn leader_perceives(world: &World, leader: u32, follower: u32) -> bool {
    match (world.get(leader), world.get(follower)) {
        (Some(l), Some(_)) => l.creature.perception.perceives(follower),
        _ => true,
    }
}

/// Whether a follower is to be moved (0x00760980): past its start distance, and idle, playing an
/// animation or on a move not the player's, out of a fight; or else out of the leader's
/// perception with neither in combat (then jumped).
///
/// The start distance is measured on the ground from the leader's path's end while it walks a path of more than one
/// point, undriven, its state neither idle nor turning (0x00760A06-0x00760A2F: the host's `Motion`), else from where it
/// stands; it is the follower's personal space, the slot's length and 2 m, and 2 m more while the leader's state is idle
/// or turning (0x00760A8A-0x00760AA7, the host leaving such a leader out of `motion`). Exactly at the distance moves
/// (0x00760ABD `TEST AH, 0x41`).
pub fn should_move(f: &Functions<'_>, follower: u32, leader: u32, slot: usize) -> bool {
    let world = &*f.world;
    let (Some(o), Some(l)) = (world.get(follower), world.get(leader)) else {
        return false;
    };
    let motion = world.party_state.motion.get(&leader);
    let reference = motion.map_or(l.position, |m| m.destination);
    let standing = motion.is_none();
    let start = per_space(f, follower) + slot_length(slot) + MARGIN + if standing { MARGIN } else { 0.0 };
    // Measured in line as `Distance2D` (0x0067A000) measures it (0x00760A33-0x00760A68: the sum, then its root, each
    // stored as a float).
    if distance_2d(o.position, reference) < start {
        return false;
    }
    // The leader's command under way (`GetCurrentCommandType` 0x0073C600 at 0x00760AFC, which reads the current record
    // alone): a Deathblow queued, with none begun or behind another command, does not hold the party.
    if crate::game::commands::current_command_type(world, leader) == DEATHBLOW {
        return false;
    }
    // Another area, dead, or fighting: its combat data's state (`[+0xC60]`) set, or its attack target (`[+0xC60]+4`) not
    // -1 (0x00760B93-0x00760BA6), as a click's attack leaves it ([`crate::game::combat::CreatureData::attack_target`]) until combat
    // is left or the target is gone, whether its Attack command is still there or not. The test before them, an active
    // party member's follower state being ACTIVE or LOCKEDACTIVE (0x00760B32-0x00760B70), holds of every creature the
    // update asks of, so it is not made here: the active members are those of state ACTIVE or LOCKEDACTIVE (`members`),
    // the hero too, which joins the pool's follower map by its state like any other (`CCParty::AddToPool` 0x0063A020, its
    // SetHero branch), and the followers outside the party are not IsInParty's.
    if o.area == l.area
        && !world.creature_dead(follower)
        && combat_state(world, follower).is_out()
        && o.creature.combat.attack_target().is_none()
    {
        match doing(world, follower) {
            None => return true,
            // A move's player flag (6) is read from the current command while it has sub-actions left, else from the
            // queue's first (0x00760BC1-0x00760BF8): a finished player's move with nothing queued holds the follower
            // no longer.
            Some(c) if c.kind == MOVE_TO_LOCATION => {
                let read = world.under_way(follower).or(o.commands.front());
                if read.is_none_or(|c| !c.flag(FLAG_PLAYER)) {
                    return true;
                }
            }
            Some(c) if c.kind == PLAY_ANIMATION => return true,
            _ => {}
        }
    }
    !combat_state(world, leader).is_in_combat()
        && !combat_state(world, follower).is_in_combat()
        && !world.creature_dead(follower)
        && !leader_perceives(world, leader, follower)
}

/// `PartyFollow::ResetCatchUp` (0x00760C60): the catch-up of every creature in the active party (+0x234) and in the
/// non-party followers' list (+0x260) is made 0 (0x00760D5F-0x00760D61); an id that is no creature (`GetCreatureById`
/// 0x005D58C0 null, 0x00760D5D) is passed over, and a creature in neither list keeps its catch-up.
pub fn reset_catch_up(world: &mut World) {
    let listed: Vec<u32> = members(world)
        .into_iter()
        .chain(world.party_state.membership.non_party().iter().copied())
        .filter(|&o| world.get(o).is_some_and(|o| o.kind == ObjectType::Creature))
        .collect();
    for o in listed {
        world.party_state.catch_up.remove(&o);
    }
}

/// `PartyFollow::SetCatchUp` (0x00760460): a follower out of combat (its combat state 0) more than 2 m from the leader, in 3-D,
/// and not on the screen (`IsObjectOnScreen` 0x007C4D20) runs (distance - 2) / 2.5 m/s faster than its run speed until the
/// next plan (0x00AE1998, 0x00AE7108, 0x0076050B).
pub fn set_catch_up(world: &mut World, leader: u32, follower: u32) {
    let (Some(l), Some(o)) = (world.get(leader), world.get(follower)) else {
        return;
    };
    if !combat_state(world, follower).is_out() {
        return;
    }
    // The difference in single precision (`SUBPS`, 0x00760491), its squares summed on the x87 stack unrounded, x² + y²
    // then + z² (0x007604A5-0x007604B3), the sum stored as a float (0x007604B5) before its root (`_CIsqrt` 0x008E6240),
    // itself stored as a float (0x007604C2), as `distance_2d` takes its two.
    let [dx, dy, dz] = (l.position - o.position).to_array().map(f64::from);
    let sum = (dx * dx + dy * dy + dz * dz) as f32;
    let d = f64::from(sum).sqrt() as f32;
    if d > CATCH_UP_FROM && !world.party_state.on_screen.contains(&follower) {
        world
            .party_state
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
pub fn issue_move(f: &mut Functions<'_>, o: u32, spot: Location, run: bool, player: bool, delay_ms: i32) {
    let spot = spot.unoriented();
    // The move's float 0: the click's own distance (0, `MoveGroupTo`'s FLDZ at 0x00638A73 and 0x00638CBD), the follow's 1e-6.
    let distance = if player { 0.0 } else { FOLLOW_MOVE_DISTANCE };
    let Some(obj) = f.world.get_mut(o) else { return };
    // A move under way retargeted in place (0x006ADF70; the follow's own at 0x00761042): the click's also sets the
    // command's player flag to 1 (its +0x10), the follow's writes flag 6 = 0.
    if let Some(c) = obj.current.as_mut().filter(|c| c.kind == MOVE_TO_LOCATION) {
        c.location = Some(spot);
        if c.ints.is_empty() {
            c.ints.push(0);
        }
        c.ints[0] = run.into();
        // The click's retarget also gives the move sub-action its new start delay, SetInteger(0, delay) (0x006AE030), where the
        // host reads it ([`MOVE_DELAY`]): a group move's member whose move is not yet under way takes the new delay. The
        // follow's writes the sub-action's two vectors and flags 3, 1 and 6, and no int (0x00761042-0x0076109C), so the
        // delay is kept.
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
            // And its distance, SetFloat(0, distance) (0x006ADFFF): a follow's move the click takes over drops the follow's
            // 1e-6. (The follow's retarget writes no float, 0x00761042-0x0076109C.)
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
        f.world.for_script_remove_command(o, FOLLOW_REMOVED_COMMAND);
    }
    // The click's (`006ae063`-`006ae08b`: its distance, flag 6 its own argument, the delay, front 0, static 0, player issued 1,
    // override -1, flags 9 and 12 clear) and the follow's (`007610ad`-`007610d0`: distance 1e-6, flag 6 clear, delay 0, front
    // 0, static 0, player issued 0, override -1, flag 9 clear, flag 12 set) calls. Flag 12's only reader is 0x007A3810
    // (0x007A39F4, DAOLib 4a63d23 PARTY.md): a party mover whose way is blocked by the controlled creature has 0x006A9430(1)
    // called and the step answers 2, so the follow move ends as done, not blocked (`in_way::judge`). With override -1
    // QueueCommand takes commands.gda's row 20, whose 2 in both columns is a hard clear (ClearAllCommands(1, 0), DAOLib
    // 4a63d23 COMBAT.md "Queuing it clears the queue"): the queued non-static commands freed, a current non-static one ended
    // -2 whatever its sub-action; a static one (an effect's 32) stays current and the move waits behind it. Only the click's
    // is the player's, raising PLAYER_COMMAND_ADDED.
    queue_move_to_location(
        f,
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

/// What `PartyFollow::Update` hands `CCObject::ForScript_RemoveCommand` before it queues a follower's new move (`PUSH 0x14`
/// at 0x007610A4). It is the move's type, 20, but `ForScript_RemoveCommand` (0x0073C9E0) compares it with a command's
/// sequence number (the word +0, as `ScriptCommand::REMOVECOMMAND` passes it at 0x0066EB74; the type is the byte +2,
/// `GetCurrentCommandType` 0x0073C600): the follower's command numbered 20 is what goes, whatever its type. The move that
/// follows clears the rest by commands.gda's row, so all the call adds is a static command numbered 20 taken out of the
/// queue.
const FOLLOW_REMOVED_COMMAND: u64 = 20;

/// The distance the party's follow gives its new moves (`QueueMoveToLocation`'s float 0, the float 1e-6 at 0x00B1CE64,
/// loaded at 0x007610AD).
const FOLLOW_MOVE_DISTANCE: f32 = 1e-6;

/// What `CCCreature::QueueMoveToLocation` (0x0069EF30) is given beside the creature and the place, each where it puts it.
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

/// `CCCreature::QueueMoveToLocation` (0x0069EF30): a new move to `spot` (vector 0 alone: [`Location::unoriented`]) with the
/// data `m` gives, filed by `QueueNewCommand(20, data, front, static, player issued, override)` (0x0073D000,
/// [`crate::game::commands::queue::queue_new_command`]). The exe answers 1 whatever comes of it; false here only where there is no
/// such object.
pub fn queue_move_to_location(f: &mut Functions<'_>, o: u32, spot: Location, m: QueuedMove) -> bool {
    let mut flags = vec![false; crate::ai::in_way::FLAG_FOLLOW + 1];
    flags[FLAG_RUN] = m.run;
    flags[FLAG_PLAYER] = m.player;
    flags[crate::ai::in_way::FLAG_PUSHED] = m.pushed;
    flags[crate::ai::in_way::FLAG_FOLLOW] = m.follow;
    crate::game::commands::queue::queue_new_command(
        f,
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
/// The party update is run by the controlled creature's own update (`CCCreature::Update` 0x006BE4B0 at 0x006BE85A, in the
/// statue block, `this` the controlled creature), with that update's seconds (`ObjectTimer` +8): it waits for the creature's
/// turn in the time slice (`World_Update` 0x0064B010): the host calls it at that turn, between the rings and the heartbeat.
pub fn party_follow(f: &mut Functions<'_>, seconds: f32, ground: Option<Ground>) {
    // Called from the controlled creature's statue block, which its turn runs (`Turn::party_update`).
    let leader = controlled(f.world);
    // The update's seconds are its `ObjectTimer` milliseconds times the double at 0x00AE7118 (0x006BE5B8, `[ESP+0x28]`), which
    // `CCParty::Update` adds raw to both clocks at its head: `update_secs`, all the time since the creature's last update.
    // The call is the statue block's (0x006BE85F the controlled flag, 0x006BE876), so only an update that runs it counts.
    let seconds = f.world.update_secs(leader, seconds);
    let state = &mut f.world.party_state.follow;
    state.timer += seconds;
    state.since_flip += seconds;
    if state.timer <= PERIOD {
        return;
    }
    state.timer = 0.0;
    // The party's size (`GETPARTYSIZE` 0x0062F9D0, the member list's length) or the non-party list (+0x260) as it stands,
    // any id in it, with no test of what it names (0x00630FD2-0x00630FEA): a list holding only a party member or a
    // gone creature still plans the follow, which then finds no one to move.
    if members(f.world).len() > 1 || !f.world.party_state.membership.non_party().is_empty() {
        follow_update(f, ground);
    }
    inventory_full(f);
}

/// The pack found full (+0x4A9, 0x00630FF8) is taken at the party update's half-second step, after the follow: the flag
/// cleared (0x00631005) and EVENT_TYPE_INVENTORY_FULL delivered at once to the module (`GetModule` 0x005D4FC0, its id the
/// event's sender and receiver; `DeliverNow` CALL 0x00631084).
fn inventory_full(f: &mut Functions<'_>) {
    if !std::mem::take(&mut f.world.party_state.inventory_full) {
        return;
    }
    let module = f.world.module();
    if f.world.get(module).is_none() {
        return;
    }
    let mut e = crate::scripting::events::EventData::new(EVENT_INVENTORY_FULL);
    e.creator = module;
    e.target = module;
    if let Err(error) = f.run_on_object(module, e) {
        f.log.push(format!("INVENTORY_FULL: {error}"));
    }
}

/// script.ldf's `EVENT_TYPE_INVENTORY_FULL` (the type stored at 0x00631065).
const EVENT_INVENTORY_FULL: i32 = 85;

/// `PartyFollow::Update` (0x00760DC0), one plan of the follow: nothing for a dead controlled creature; else the catch-up
/// reset, and in explore or combat each active member, then each non-party follower, other than the controlled creature
/// is looked at on the slot it counts behind it. One that follows, with the party not holding, that should move
/// ([`should_move`]), on a slot under 11 and more than 1 m on the ground from its walking slot is sent there: perceived by
/// the leader, its catch-up set and its move under way retargeted in place (the two vectors, flags 3 and 1 set, flag 6
/// cleared, nothing else written), a finished move left alone, anything else replaced by a new running move; not
/// perceived, its commands cleared, turned as the leader and jumped to its arrival slot.
///
/// Left:
/// - 0x00760F38, the appearance record's test (+0x7B0 not null): the record lives as long as the creature does
///   (`per_space`'s +0x7B0), so the kind is all that is tested.
/// - 0x00760FB5, the signed slot test, which lets a negative slot through: `GetFollowerSlot` counts one only for the head
///   member behind a controlled creature outside the active party, which the game does not make (`ShouldMove` would read
///   its slot lengths out of range at 0x00760A87); [`slot_of`] gives none and the follower is passed over.
pub fn follow_update(f: &mut Functions<'_>, ground: Option<Ground>) {
    let leader = controlled(f.world);
    let Some(l) = f.world.get(leader) else { return };
    let (area, leader_orientation) = (l.area, l.orientation);
    if f.world.creature_dead(leader) {
        return;
    }
    // `ResetCatchUp` (0x00760C60), after the leader's tests and before the mode's (0x00760E2E).
    reset_catch_up(f.world);
    if !f.world.game_mode_controller.mode().is_explore_or_combat() || f.world.party_state.hold {
        return;
    }
    let mut followers = members(f.world);
    followers.extend(non_party(f.world));
    for follower in followers {
        // A creature with its appearance record (0x00760F32, 0x00760F3F: +0x7B0 not null), the leader left out
        // (0x00760F53). The record lives as long as the creature does (`per_space`'s +0x7B0), so the test is the kind's
        // alone: whether the member is active is not asked.
        let creature = f.world.get(follower).is_some_and(|o| o.kind == ObjectType::Creature);
        if follower == leader || !creature {
            continue;
        }
        let Some(slot) = slot_of(f.world, follower, leader) else {
            continue;
        };
        // Its follow flag (`ForScript_GetFollowPartyLeader` 0x00632A80): TRUE for one with no follower-map entry.
        if !for_script_get_follow_party_leader(f.world, follower)
            || slot >= SLOTS
            || !should_move(f, follower, leader, slot)
        {
            continue;
        }
        let Some(spot) = would_be_location(f, follower, leader, slot as i32, false, ground) else {
            continue;
        };
        let here = f.world.get(follower).map_or(spot, |o| o.position);
        // CALL 0x0067A000 at 0x00760FFF.
        if distance_2d(spot, here) <= NEAR {
            continue;
        }
        if leader_perceives(f.world, leader, follower) {
            // `SetCatchUp` first (0x00761031), before the command's tests: a finished move gets its catch-up too.
            set_catch_up(f.world, leader, follower);
            // The walk's second test (0x0076104B, after the type test at 0x00761038; DAOLib 7713a03 PARTY.md): a current
            // move with no sub-action left (its walk done, waiting for its step's end, `World::finished`) is left alone,
            // neither retargeted nor replaced. The type test reads the command begun alone: `GetCurrentCommandType`
            // (0x0073C600) takes it from the current record (`[+0x2DC]`, which `CSCommandHandler::Start` fills at
            // 0x00742DCD and `Commands::EndShared` empties at 0x007469DF), not from the queue (+0x2CC) that
            // `StartNextCommand` (0x0073C7D0) pops. So a move queued and not yet begun is no move here: it goes the other
            // way (0x007610A4), replaced by a new one.
            let finished_move = f.world.finished(follower)
                && f.world
                    .get(follower)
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
            issue_move(f, follower, at, true, false, 0);
            continue;
        }
        // Far behind: its commands cleared, turned to the leader's orientation vector normalized in 3-D (0x00761111
        // `Vector3::Normalized`, `CCObject::SetOrientation` at 0x0076111C: a tilted leader's tilt kept), and a jump to its
        // slot of the arrival formation in the leader's area.
        // WouldBeLocation's SlotLocation with arrival 1 (0x00760810 to 0x007605B0): for a follower in an area, the walk test
        // to the leader's place (+0x120, 0x00760846) and the safe place about it where there is none.
        let Some(spot) = would_be_location(f, follower, leader, slot as i32, true, ground) else {
            continue;
        };
        // The turn is kept on the object, not `place`d: the host would put the follower back where
        // it stood after carrying out the jump. (The host shows the jump, not the turn.)
        // `ForScript_ClearAllCommands(1, 0)` (0x007610F7-0x00761102): hard, a static command kept.
        f.world.clear_all_commands_hard(follower);
        if let Some(o) = f.world.get_mut(follower) {
            o.orientation = leader_orientation.normalized();
        }
        // `QueueJumpToLocation` (0x0073D080) with (spot, area, 1, 1, 0): reachable, in front, the follower's own facing the
        // jump's second vector.
        let data = f.data;
        f.world
            .queue_jump_to_location(data, follower, spot, area, true, true, false);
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

/// The next frame plans the follow (`CCParty::ForceReplan` 0x0062EB90): the drive's alone (0x007A8E1F, 0x007A8F6D). A click
/// or a script's move leaves the 0.5 s clock's phase as it is: the follow's first plan after a new move comes at the
/// clock's next turn.
pub fn replan(world: &mut World) {
    world.party_state.follow.timer = PERIOD;
}

/// How long a click's same point is ignored, seconds, and how near is the same, metres squared
/// (0x00764020: 1000 ms, `0076404a CMP EAX,0x3e8`; 0.01 squared, the float at 0x00AF7498).
const REPEAT_WITHIN: f64 = 1.0;
const SAME_POINT: f32 = 0.01;
/// A point this near the controlled creature's own move's end gives no new order (0x00764020).
const SAME_DESTINATION: f32 = 0.1;
/// Each mover's start put off by this much more than the last's, milliseconds (0x006389F0).
const STAGGER_MS: i32 = 300;
/// The effects flags that leave a selected creature out of a group move (`00638a3a PUSH 0x81` for `GetSelectionFiltered` at
/// 0x00638A48): `EFFECT_FLAG_DISABLE_MOVEMENT` and `EFFECT_FLAG_DISABLE_INPUT`.
const IMMOBILE: i32 =
    crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED | crate::game::effects::FLAG_DISABLE_INPUT;

/// The move click (`HandleMessage_MoveCharacterToLocationMessage` 0x0070C9A0, read 2026-11-06), once the controlled creature is
/// alive (`0070ca4a CALL EDX (slot 0x1D0) / JNZ 0x0070cab5`) and the ground under the cursor walkable (`0070ca50 CMP byte ptr
/// [ESI+0xd4],AL / JZ 0x0070cab5`): `GameModeExplore::MoveTo` (`0070ca62 PUSH -0x1 / ... / CALL 0x0070be80`): the steering's move
/// ([`group_move`], `0070becd CALL 0x00764020`), then `Orders::OrderReceived(creature, -1)` (`0070bed7 CALL 0x007f6370`, event
/// 90, run at once); then, where the module has its tutorial control (`0070ca8f CMP dword ptr [EAX+0x498],0x0 / JZ 0x0070cab5`),
/// `TutorialControl::SendEvent(0x431, 0)` (`0070caab PUSH 0x431 / CALL 0x00693290`), the training mode's "moved" step
/// (EVENT_TYPE_TRAINING_MOVE, 1073). Both whether or not the steering took the click.
///
/// `PlayerSteering::MoveToPoint` (0x00764020) asks `CCParty::MoveGroupTo` with run 1, a literal (`00764122 PUSH 0x1`): a click
/// runs the party whatever its run/walk toggle (+0x4A8), which only the steering's own input reads (`ReadInput` 0x00763A00).
pub fn move_click(f: &mut Functions<'_>, point: Vec3, ground: Option<Ground>) {
    let leader = controlled(f.world);
    if f.world.get(leader).is_none() || f.world.creature_dead(leader) {
        return;
    }
    group_move(f, point, true, ground); // CALL 0x006389F0 at 0x0076412C, run 1 pushed at 0x00764122
    crate::gui::explore_actions::order_received(f, leader, crate::scripting::value::OBJECT_INVALID);
    f.send_training_event(TRAINING_MOVE, None);
}

/// The pre-move byte `s_movePressed` (0x00C35E77), which `HandleMessage_MoveCharacterToLocationMessage` (0x0070C9A0) tests. It is
/// set by `PreMoveCharacterToLocationMessage` (0x0070AAF0) on the act button's press, and cleared by the release's handler
/// (0x0070CA18) and by `GameModeExplore::UpdateInputContext` (0x00710120).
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
    /// [`CLICK_SOUND_INDEX`] and does nothing else: the answer is false. Armed, it clears the byte (`0070ca18`) and goes on
    /// to the move: the answer is true.
    pub fn release(&mut self) -> bool {
        std::mem::take(&mut self.0)
    }
}

/// The interface sound row an unarmed move release plays (`0070c9f6 PUSH 0x3` for the GUI system's slot 0x124 call at 0x0070CA00).
pub const CLICK_SOUND_INDEX: i32 = 3;
/// The name played with it (the wide string at 0x00B05DAC, pushed at 0x0070C9D0).
pub const CLICK_SOUND: &str = "Click";

/// The armed release's ground test in `HandleMessage_MoveCharacterToLocationMessage` (0x0070C9A0). The move goes to the pick's
/// ground point only where `CanMoveTo` judged it walkable (the explore's +0xD4, `0070ca50 CMP byte ptr [ESI+0xd4],AL / JZ`).
/// With no ground picked (+0xD0 null, `0070ca5e TEST EAX,EAX / JZ`) the caller has no point to pass. Where there is a point,
/// [`move_click`] does the move.
pub fn move_destination<P>(at: P, walkable: bool) -> Option<P> {
    walkable.then_some(at)
}

/// The training mode's step a move click answers (`SendEvent(0x431, 0)` at the end of 0x0070C9A0).
const TRAINING_MOVE: i32 = 0x431;

/// A player's move order (the steering's 0x00764020, then the group move 0x006389F0, DAOLib
/// dev/PARTY.md, "Orders to the selected"): the same point again within a second, or one within
/// 0.1 m of the controlled creature's walk's goal, does nothing. The movers are the selected
/// creatures whose effects disable neither their movement nor their input; with none, nothing
/// more. Else the controlled creature to `point`, and each other mover to its walking slot about
/// it (`slot_of` from the controlled creature; the party's sides), turned the way from the
/// controlled creature to it; all player's orders (flag 6), run as `run` says: 1 from the
/// steering, its one caller in the exe (`00764122 PUSH 0x1`), not the party's run/walk toggle (+0x4A8). Each other mover's start is put off min(slot + 1, movers) x 300 ms, each
/// 300 ms more where the controlled creature is farther from the point than the last mover, a fifth of
/// that while the controlled creature's combat state is 1. A point behind the controlled creature
/// swaps the sides.
///
/// Left: a mover whose slot is outside the walking table (negative, or past 10) is given no order. The exe reads
/// `s_walkFormation + slot * 0x10` unbounded there (0x00760667-0x00760671: the arrival table for 11 to 21, other data
/// beyond), but the game selects only party members behind a controlled party member (`Party::Select` 0x00639E50, the
/// drag's list 0x007121E0, 0x006377E0 for a controlled creature leaving), whose slots are their party indices less one.
pub fn group_move(f: &mut Functions<'_>, point: Vec3, run: bool, ground: Option<Ground>) {
    let leader = controlled(f.world);
    let Some(l) = f.world.get(leader) else { return };
    let (area, from, orientation) = (l.area, l.position, l.orientation);
    let now = f.world.now;
    // The repeat: strictly under 0.01 squared on the ground (z taken as 0, `00764061 FLDZ / FMUL ST0`), within the second
    // (`0076404a CMP EAX,0x3e8 / JNC 0x00764080`); `0076406f FCOMP [0x00af7498] / TEST AH,0x5 / JNP 0x0076413b` leaves before
    // the keep, so neither the point nor the tick is kept then.
    if let Some((at, last)) = f.world.party_state.follow.last_order
        && now - at < REPEAT_WITHIN
        && {
            let (dx, dy) = (last.x - point.x, last.y - point.y);
            dx * dx + dy * dy < SAME_POINT
        }
    {
        return;
    }
    // Kept whether or not the group move follows (0x00764131).
    f.world.party_state.follow.last_order = Some((now, point));
    // The walk's own goal (the path object B's +0x30, `[[creature+0xA40]+0x30]`, which every stop zeroes, 0x00A62F30; DAOLib
    // dev/PATHFINDING.md): a click strictly within 0.1 m of it, in three dimensions (`007640af FLD [EAX+0x30]` ..
    // `00764108 FCOMP double ptr [0x00ae7d70] / TEST AH,0x1 / JNZ 0x00764131`), orders nothing.
    // Not the creature's own place: a click where an idle creature stands is a move all the same. B's goal is the host's mover's
    // path end (`PartyData::motion`, kept while the creature walks a path, as `MovementPath::SetGoal` 0x00A629C0 writes +0x30 at
    // `00a629d2 MOVAPS [ECX+0x30],XMM0`); a creature standing has none, B+0x30 zeroed by `MovementPath::Clear` (`00a62f30 FLDZ /
    // ... / FST float ptr [ESI+0x30]`), so the click is measured from the origin.
    let goal = f
        .world
        .party_state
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
    let movers = crate::game::party::selection::selection_filtered(f.world, f.data, IMMOBILE);
    if movers.is_empty() {
        return;
    }
    // The way from the controlled creature to the point in 3-D, its orientation vector (+0x130) where the point is exactly
    // where it stands (0x00638A9F-0x00638AC0), else made a unit vector by `Vector3::Normalized` (0x00451A30 at 0x00638AD5),
    // which answers (1, 0, 0) for a way a millimetre long or under; the sides swap only for a way strictly behind it
    // (0x00638B0D `TEST AH, 0x41`), so a click on its own spot swaps nothing. The slots are turned by the way's bearing
    // alone (`SlotOffsetLocation` 0x00A38A40, `Vector3::ToAngle`).
    let way = point - from;
    let way = if way == Vec3::ZERO {
        orientation
    } else {
        way.normalized()
    };
    if orientation.dot(way) < 0.0 {
        flip_sides(f.world);
    }
    let at = |position| Location {
        area,
        position,
        facing: 0.0,
        orientation: None,
    };
    issue_move(f, leader, at(point), run, true, 0);
    let swapped = f.world.party_state.follow.swapped;
    let count = movers.len() as i32;
    // Every mover's start is put off 300 ms more when the controlled creature is farther from the point on the ground
    // than the movers' last creature is (0x00638B4B-0x00638BDE: strictly, the squared distances, z counted as 0), else none's.
    // Each difference is single precision (`SUBPS`), its squares summed on the x87 stack and the sum stored as a float
    // (0x00638B80, 0x00638BC1) before the compare, as `distance_2d` takes its sum.
    let ground_off = |at: Vec3| {
        let (dx, dy) = (f64::from(at.x - point.x), f64::from(at.y - point.y));
        (dx * dx + dy * dy) as f32
    };
    let leader_off = ground_off(from);
    let last_off = movers
        .last()
        .and_then(|&m| f.world.get(m))
        .map_or(0.0, |o| ground_off(o.position));
    let extra = if leader_off > last_off { STAGGER_MS } else { 0 };
    let fighting = combat_state(f.world, leader).is_in_combat();
    for member in movers {
        if member == leader {
            continue;
        }
        let Some(slot) = slot_of(f.world, member, leader).filter(|s| *s < SLOTS) else {
            continue;
        };
        let spot = slot_offset_location(WALKING[if swapped { swap(slot) } else { slot }], point, way);
        let spot = ground.and_then(|g| g(spot, point)).unwrap_or(spot);
        let mut delay = (slot as i32 + 1).min(count) * STAGGER_MS + extra;
        if fighting {
            delay /= 5;
        }
        issue_move(f, member, at(spot), run, true, delay);
    }
}

/// A conversation's end (`CCParty::CatchUpMembers` 0x006326C0, from GameModeDialog's leave): unless the party holds, every
/// member of the active list but the controlled creature (no slot limit, 0x006326E7) that the controlled creature is no
/// longer perceived by, by the member's own perception range and the ray between their eyes (`IsStillPerceived` with its
/// third argument 0, 0x0063279B; `view` and `ray` are as [`crate::game::combat::perception::still_perceived_in_own_range`]'s),
/// is set on its walking slot at once (GetFollowerWouldBeLocation, then `SetPosition` with no area, 0x006327DA).
pub fn party_after_conversation(
    world: &mut World,
    ground: Option<Ground>,
    view: &dyn Fn(&World, u32, u32) -> bool,
    ray: &dyn Fn(&World, u32, u32) -> bool,
) {
    if world.party_state.hold {
        return;
    }
    let leader = controlled(world);
    for member in members(world) {
        if member == leader
            || world.get(member).is_none()
            || crate::game::combat::perception::still_perceived_in_own_range(world, member, leader, view, ray)
        {
            continue;
        }
        // The slot past the table is the leader's own place here (GetSafeLocation within 4 m in the exe: 0x00632640's note).
        let spot = match usize::try_from(slot_raw(world, member, leader)) {
            Ok(slot) if slot < SLOTS => would_be(world, leader, slot, false, ground),
            _ => world.get(leader).map(|l| l.position),
        };
        let Some(spot) = spot else { continue };
        if let Some(o) = world.get_mut(member) {
            o.position = spot;
        }
        world.place(member);
    }
}

#[cfg(test)]
// The party's contracts: a follower's slot behind its leader (`CCParty::GetFollowerSlot` 0x00631D90) and the place the
// party asks for it (`GetFollowerWouldBeLocation` 0x00632640); when a follower sets off (`PartyFollow::ShouldMove`
// 0x00760980, `PartyFollow::Update` 0x00760DC0); and a player's group move (`CCParty::MoveGroupTo` 0x006389F0).
mod party_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::commands::JUMP_TO_LOCATION;
    use crate::game::party::selection::set_selection;
    use crate::gui::GameMode;
    use crate::scripting::commands::names::SET_LOCAL_INT;

    const ACTIVE: i32 = 1;

    /// A world with the hero at the origin facing +y (facing 0), exploring, and `n` followers in its
    /// party, each perceived by it, at `at`.
    fn party(n: usize, at: Vec3) -> (World, Vec<u32>) {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
        w.put_in_area(hero, area);
        let mut followers = Vec::new();
        for i in 0..n {
            let f = w.add(ObjectType::Creature, &format!("f{i}"), "", area, at);
            crate::game::party::membership::set_follower_state(&mut w, f, ACTIVE);
            w.get_mut(hero).unwrap().creature.perception.insert(f);
            followers.push(f);
        }
        (w, followers)
    }

    /// The script functions with the install's commands.gda add behaviours.
    fn commands(w: &mut World) -> Functions<'_> {
        let mut f = Functions::new(w);
        f.data = Some(&crate::game::commands::queue::CommandsGda);
        f
    }

    /// The party's update where the controlled creature's turn runs it (`Turn::party_update`), as the world pass calls it.
    fn follow(w: &mut World, seconds: f32) {
        let leader = controlled(w);
        if !crate::frame::turn_of(w, leader).is_some_and(|t| t.party_update()) {
            return;
        }
        let mut f = Functions::new(w);
        f.data = Some(&crate::game::commands::queue::CommandsGda);
        party_follow(&mut f, seconds, None);
    }

    /// [`follow`] over a walk grid of the test's own.
    fn follow_with(w: &mut World, grid: &dyn crate::world::game::Data) {
        let mut f = Functions::new(w);
        f.data = Some(grid);
        party_follow(&mut f, 0.6, None);
    }

    fn goal(w: &World, o: u32) -> Option<(i32, Vec3, bool)> {
        let o = w.get(o)?;
        let c = o.current.as_ref().or(o.commands.front())?;
        Some((c.kind, c.location?.position, c.ints.first() == Some(&1)))
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).to_array().iter().all(|d| d.abs() < 1e-4)
    }

    /// `CCParty::GetFollowerWouldBeLocation` (0x00632640): the leader asked about itself answers false (0x00632652 `CMP EDI,
    /// EBX` / `JZ 0x006326AA`).
    #[test]
    fn get_follower_would_be_location_0x00632640_the_leader_itself_answers_none() {
        let (mut w, _) = party(1, Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(3.0, 4.0, 0.0);
        assert_eq!(would_be_of(&mut w, hero, hero, None), None);
    }

    /// `get_follower_would_be_location` with a host-less `Functions` over `w`.
    fn would_be_of(w: &mut World, o: u32, leader: u32, ground: Option<Ground>) -> Option<Vec3> {
        get_follower_would_be_location(&Functions::new(w), o, leader, ground)
    }

    /// `would_be_location` over `w` with `grid` as the host.
    fn would_be_with(
        w: &mut World,
        grid: &dyn crate::world::game::Data,
        follower: u32,
        slot: i32,
        arrival: bool,
        ground: Option<Ground>,
    ) -> Option<Vec3> {
        let leader = w.hero();
        let mut f = Functions::new(w);
        f.data = Some(grid);
        would_be_location(&f, follower, leader, slot, arrival, ground)
    }

    /// 0x00760846-0x0076086C: a slot of the table is the walking offset added to the leader's place (+0x120), turned by the
    /// leader's movement direction (+0xAB0) where that is a unit vector.
    #[test]
    fn would_be_location_0x00760810_turns_the_slot_by_the_leaders_movement_direction() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(10.0, 20.0, 1.0);
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: Vec3::new(30.0, 20.0, 0.0),
                direction: Vec2::new(1.0, 0.0),
            },
        );
        let at = would_be_with(&mut w, &crate::game::commands::queue::CommandsGda, f[0], 0, false, None).unwrap();
        // Walking along +x: right is -y.
        let want = slot_offset_location(WALKING[0], Vec3::new(10.0, 20.0, 1.0), Vec3::new(1.0, 0.0, 0.0));
        assert!(near(at, want), "{at:?} {want:?}");
        let (x, y) = WALKING[0];
        assert!(near(at, Vec3::new(10.0 + y, 20.0 - x, 1.0)), "{at:?}");
    }

    /// 0x007608A1: a movement direction shorter than 0.99 (the double 0x00B1CE68) gives way to the leader's orientation
    /// (+0x130, copied at 0x007608AE).
    #[test]
    fn would_be_location_0x007608a1_a_short_direction_turns_the_slot_by_the_orientation() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().orientation = Vec3::new(1.0, 0.0, 0.0);
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: Vec3::new(0.0, 30.0, 0.0),
                direction: Vec2::new(0.0, UNIT - 0.01),
            },
        );
        let at = would_be_with(&mut w, &crate::game::commands::queue::CommandsGda, f[0], 0, false, None).unwrap();
        let (x, y) = WALKING[0];
        assert!(near(at, Vec3::new(y, -x, 0.0)), "{at:?}");
        // A direction of length 0.99 turns it.
        w.party_state.motion.get_mut(&hero).unwrap().direction = Vec2::new(0.0, UNIT);
        let at = would_be_with(&mut w, &crate::game::commands::queue::CommandsGda, f[0], 0, false, None).unwrap();
        let want = slot_offset_location(WALKING[0], Vec3::ZERO, Vec3::new(0.0, UNIT, 0.0));
        assert!(near(at, want), "{at:?}");
    }

    /// `SlotLocation`'s `movement` (the follower's slot 0xA0, 0x007608D6, tested at 0x0076068E): the free ground is asked
    /// for a follower in an area only; one in no area keeps the offset's spot.
    #[test]
    fn would_be_location_0x007608d6_the_free_ground_is_for_a_follower_in_an_area() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let free = Vec3::new(7.0, -2.0, 0.0);
        let ground = |_: Vec3, _: Vec3| Some(free);
        let grid = crate::game::commands::queue::CommandsGda;
        assert_eq!(would_be_with(&mut w, &grid, f[0], 0, false, Some(&ground)), Some(free));
        w.put_in_area(f[0], crate::scripting::value::OBJECT_INVALID);
        let at = would_be_with(&mut w, &grid, f[0], 0, false, Some(&ground)).unwrap();
        assert!(near(at, Vec3::new(WALKING[0].0, WALKING[0].1, 0.0)), "{at:?}");
    }

    /// The arrival flag (pushed at 0x007608CC): the arrival formation (0x00C0D2F0); for a follower in an area with no
    /// straight walk to the leader, the safe place about it SlotLocation's GetSafeLocation writes (0x007607CD).
    #[test]
    fn would_be_location_0x007608e9_an_arrival_slot_takes_the_arrival_formation_and_its_reach() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let straight = SlotGrid::new(None, true, crate::world::placement::SafeSearch::Nothing);
        let at = would_be_with(&mut w, &straight, f[0], 0, true, None).unwrap();
        assert!(near(at, Vec3::new(ARRIVAL[0].0, ARRIVAL[0].1, 0.0)), "{at:?}");
        // The arrival slot is tested for a straight walk to the leader's place; the walking slot is not.
        assert_eq!(straight.walked.get().map(|(_, to)| to), Some(Vec3::ZERO));
        straight.walked.set(None);
        let _ = would_be_with(&mut w, &straight, f[0], 0, false, None);
        assert_eq!(straight.walked.get(), None);
        let safe = Vec3::new(0.0, 3.0, 0.0);
        let blocked = SlotGrid::new(None, false, crate::world::placement::SafeSearch::Found(safe));
        assert_eq!(would_be_with(&mut w, &blocked, f[0], 0, true, None), Some(safe));
        // A follower in no area: neither the walk test nor the safe place.
        w.put_in_area(f[0], crate::scripting::value::OBJECT_INVALID);
        let at = would_be_with(&mut w, &blocked, f[0], 0, true, None).unwrap();
        assert!(near(at, Vec3::new(ARRIVAL[0].0, ARRIVAL[0].1, 0.0)), "{at:?}");
    }

    /// 0x00760819 (`CMP slot, 0xa` / `JA`, unsigned): a slot past 10, or a negative one, is GetSafeLocation's point (0x0076092B)
    /// about the leader's place out to 4 m (0x00ADEF1C) from radius 0, whether it found it or stopped.
    #[test]
    fn would_be_location_0x0076092b_a_slot_past_the_table_is_a_safe_place_within_4_m_of_the_leader() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(2.0, 5.0, 0.0);
        let safe = Vec3::new(3.0, 6.0, 0.0);
        for slot in [SLOTS as i32, -1] {
            let grid = SlotGrid::new(None, true, crate::world::placement::SafeSearch::Found(safe));
            assert_eq!(would_be_with(&mut w, &grid, f[0], slot, false, None), Some(safe));
            assert_eq!(
                grid.asked.get(),
                Some((Vec3::new(2.0, 5.0, 0.0), 0.0, PAST_SLOTS_SAFE_REACH))
            );
        }
        let stopped = SlotGrid::new(None, true, crate::world::placement::SafeSearch::Stopped(safe));
        assert_eq!(
            would_be_with(&mut w, &stopped, f[0], SLOTS as i32, true, None),
            Some(safe)
        );
        // Slot 10 is still the table's.
        let grid = SlotGrid::new(None, true, crate::world::placement::SafeSearch::Found(safe));
        let at = would_be_with(&mut w, &grid, f[0], SLOTS as i32 - 1, false, None).unwrap();
        assert_ne!(at, safe);
        assert_eq!(grid.asked.get(), None);
    }

    /// 0x00760826-0x0076083D: `out` holds the leader's place before the search, so a slot past the table whose search
    /// writes nothing (or a host with no grid) is the leader's own place.
    #[test]
    fn would_be_location_0x00760826_a_search_that_writes_nothing_leaves_the_leaders_place() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(2.0, 5.0, 1.0);
        let nothing = SlotGrid::new(None, true, crate::world::placement::SafeSearch::Nothing);
        assert_eq!(
            would_be_with(&mut w, &nothing, f[0], SLOTS as i32, false, None),
            Some(Vec3::new(2.0, 5.0, 1.0))
        );
        assert_eq!(
            would_be_with(
                &mut w,
                &crate::game::commands::queue::CommandsGda,
                f[0],
                -1,
                false,
                None
            ),
            Some(Vec3::new(2.0, 5.0, 1.0))
        );
    }

    /// 0x00632640: the slot is GetFollowerSlot's (0x00631D90): an active member's index less one, the head member taking the
    /// leader's; the place is that walking slot about the leader.
    #[test]
    fn get_follower_would_be_location_0x00632640_takes_the_follower_slot_about_the_leader() {
        let (mut w, f) = party(2, Vec3::ZERO);
        let hero = w.hero();
        // The hero heads the party: f[0] slot 0, f[1] slot 1.
        assert_eq!(
            would_be_of(&mut w, f[0], hero, None),
            would_be(&w, hero, 0, false, None)
        );
        assert_eq!(
            would_be_of(&mut w, f[1], hero, None),
            would_be(&w, hero, 1, false, None)
        );
        let spot = would_be_of(&mut w, f[0], hero, None).unwrap();
        assert!(near(spot, Vec3::new(WALKING[0].0, WALKING[0].1, 0.0)), "{spot:?}");
        // The head member (the hero) about f[1], index 2 in the party: it takes f[1]'s slot, 2 - 1.
        assert_eq!(
            would_be_of(&mut w, hero, f[1], None),
            would_be(&w, f[1], 1, false, None)
        );
    }

    /// 0x00632640 passes arrival 0 (`PUSH 0x0` at 0x00632681): the walking formation (0x00C0D240), not the arrival one.
    #[test]
    fn get_follower_would_be_location_0x00632640_uses_the_walking_formation() {
        let slot = (0..SLOTS)
            .find(|&s| WALKING[s] != ARRIVAL[s])
            .expect("the two tables differ");
        let (mut w, f) = party(slot + 1, Vec3::ZERO);
        let hero = w.hero();
        let spot = would_be_of(&mut w, f[slot], hero, None).unwrap();
        assert!(near(spot, would_be(&w, hero, slot, false, None).unwrap()), "{spot:?}");
        assert!(!near(spot, would_be(&w, hero, slot, true, None).unwrap()), "{spot:?}");
    }

    /// 0x00632640 on a non-party follower: GetFollowerSlot gives it the slots after the active party's (count - 1 + j).
    #[test]
    fn get_follower_would_be_location_0x00632640_a_non_party_follower_follows_the_party() {
        let (mut w, _) = party(2, Vec3::ZERO);
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let dog = w.add(ObjectType::Creature, "dog", "", area, Vec3::ZERO);
        assert!(crate::game::party::membership::add_non_party_follower(&mut w, dog));
        // The party is the hero and two: the dog's slot is 3 - 1 + 0.
        assert_eq!(would_be_of(&mut w, dog, hero, None), would_be(&w, hero, 2, false, None));
    }

    /// 0x00632640 on a creature in neither list: slot -1, past the table by WouldBeLocation's unsigned compare (0x00760819):
    /// GetSafeLocation's point within 4 m of the leader (0x0076092B), the leader's own place where it writes none, and
    /// still an answer.
    #[test]
    fn get_follower_would_be_location_0x00632640_a_stranger_is_placed_safely_about_the_leader() {
        let (mut w, _) = party(1, Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(2.0, 5.0, 0.0);
        let area = w.get(hero).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "s", "", area, Vec3::ZERO);
        assert_eq!(
            would_be_of(&mut w, stranger, hero, None),
            Some(Vec3::new(2.0, 5.0, 0.0))
        );
        let safe = Vec3::new(4.0, 6.0, 0.0);
        let grid = SlotGrid::new(None, true, crate::world::placement::SafeSearch::Found(safe));
        let mut f = Functions::new(&mut w);
        f.data = Some(&grid);
        assert_eq!(get_follower_would_be_location(&f, stranger, hero, None), Some(safe));
        assert_eq!(
            grid.asked.get(),
            Some((Vec3::new(2.0, 5.0, 0.0), 0.0, PAST_SLOTS_SAFE_REACH))
        );
    }

    /// 0x00632640 answers the place WouldBeLocation gives after SlotLocation's free-ground cleanup (true, `MOV AL,0x1` at
    /// 0x0063269F).
    #[test]
    fn get_follower_would_be_location_0x00632640_answers_the_free_ground_spot() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let hero = w.hero();
        let free = Vec3::new(7.0, -2.0, 0.0);
        let ground = |_: Vec3, _: Vec3| Some(free);
        assert_eq!(would_be_of(&mut w, f[0], hero, Some(&ground)), Some(free));
    }

    /// The creature's party byte (+0xC95, `InPartyByte` 0x0069F140) set, as its update sets it for a party member.
    fn party_byte(w: &mut World, o: u32) {
        w.get_mut(o).unwrap().creature.timers.party_byte = true;
    }

    /// A walk grid as `SlotLocation` asks it: the free spot `free_formation_spot` gives, whether the straight walk passes,
    /// what GetSafeLocation writes, and what it was asked (the centre, minimum and maximum radius); and the straight walk's
    /// start and goal as it was asked.
    struct SlotGrid {
        free: Option<Vec3>,
        straight: bool,
        safe: crate::world::placement::SafeSearch,
        asked: std::cell::Cell<Option<(Vec3, f32, f32)>>,
        walked: std::cell::Cell<Option<(Vec3, Vec3)>>,
    }

    impl SlotGrid {
        fn new(free: Option<Vec3>, straight: bool, safe: crate::world::placement::SafeSearch) -> Self {
            Self {
                free,
                straight,
                safe,
                asked: std::cell::Cell::new(None),
                walked: std::cell::Cell::new(None),
            }
        }
    }

    impl crate::world::game::Data for SlotGrid {
        fn m2da_int(&self, table: i32, column: &str, row: i32, label: &str) -> Option<i32> {
            // commands.gda's add behaviours, as the follow's commands are queued with them.
            crate::world::game::Data::m2da_int(&crate::game::commands::queue::CommandsGda, table, column, row, label)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn free_formation_spot(&self, _: Vec3, _: Vec3) -> Option<Vec3> {
            self.free
        }
        fn walk_straight(&self, from: Vec3, to: Vec3, _: crate::ai::pathfinding::Mover) -> Option<bool> {
            self.walked.set(Some((from, to)));
            Some(self.straight)
        }
        fn safe_search_beyond(
            &self,
            at: Vec3,
            min: f32,
            max: f32,
            _: &crate::world::placement::SafeProbe,
        ) -> Option<crate::world::placement::SafeSearch> {
            self.asked.set(Some((at, min, max)));
            Some(self.safe)
        }
    }

    /// `PlaceInPartyFormation` (0x006AA440): a creature whose party byte is clear answers false (0x006AA44A), even an
    /// active party member.
    #[test]
    fn place_in_party_formation_0x006aa440_answers_none_for_a_creature_whose_party_byte_is_clear() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let fns = Functions::new(&mut w);
        assert_eq!(place_in_party_formation(&fns, f[0], hero), None);
    }

    /// `PlaceInPartyFormation` (0x006AA440): the controlled creature answers false (`IsControlled`, 0x006AA453), its party
    /// byte set or not.
    #[test]
    fn place_in_party_formation_0x006aa440_answers_none_for_the_controlled_creature() {
        let (mut w, _) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        party_byte(&mut w, hero);
        let fns = Functions::new(&mut w);
        assert_eq!(place_in_party_formation(&fns, hero, hero), None);
    }

    /// `PlaceInPartyFormation` (0x006AA440): a member's place is the controlled creature's plus its arrival slot's offset
    /// (0x00C0D2F0), the slot `GetFollowerSlot`'s (0x00631D90): the first follower slot 0, the second slot 1.
    #[test]
    fn place_in_party_formation_0x006aa440_puts_each_member_on_its_arrival_slot_about_the_controlled_creature() {
        let (mut w, f) = party(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(10.0, 20.0, 0.0);
        party_byte(&mut w, f[0]);
        party_byte(&mut w, f[1]);
        let fns = Functions::new(&mut w);
        let (x0, y0) = ARRIVAL[0];
        let (x1, y1) = ARRIVAL[1];
        assert!(near(
            place_in_party_formation(&fns, f[0], hero).unwrap(),
            Vec3::new(10.0 + x0, 20.0 + y0, 0.0)
        ));
        assert!(near(
            place_in_party_formation(&fns, f[1], hero).unwrap(),
            Vec3::new(10.0 + x1, 20.0 + y1, 0.0)
        ));
    }

    /// `SlotOffsetLocation` (0x00A38A40) as `PlaceInPartyFormation` asks it: the offset is turned by the bearing of the
    /// controlled creature's orientation vector (+0x130), and its walking direction counts for nothing.
    #[test]
    fn place_in_party_formation_0x006aa440_turns_the_slot_by_the_orientation_vector_not_the_walk() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        party_byte(&mut w, f[0]);
        // Facing +x: right is -y, so slot 0 (x -1 to the right, y -0.5 ahead) is at (-0.5, 1).
        w.get_mut(hero).unwrap().orientation = Vec3::new(1.0, 0.0, 0.0);
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: Vec3::new(0.0, 30.0, 0.0),
                direction: Vec2::new(0.0, 1.0),
            },
        );
        let fns = Functions::new(&mut w);
        let (x, y) = ARRIVAL[0];
        assert!(near(
            place_in_party_formation(&fns, f[0], hero).unwrap(),
            Vec3::new(y, -x, 0.0)
        ));
    }

    /// `SlotLocation` (0x007605E2..0x00760611): while the party's sides byte (+0x450) is 0 slot 0 takes slot 1's side.
    #[test]
    fn place_in_party_formation_0x006aa440_takes_the_neighbours_side_while_the_sides_are_swapped() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        party_byte(&mut w, f[0]);
        w.party_state.follow.swapped = true;
        let fns = Functions::new(&mut w);
        let (x, y) = ARRIVAL[1];
        assert!(near(
            place_in_party_formation(&fns, f[0], hero).unwrap(),
            Vec3::new(x, y, 0.0)
        ));
    }

    /// `SlotOffsetLocation` (0x00A38A40): the offset has no z, so the place keeps the controlled creature's height.
    #[test]
    fn place_in_party_formation_0x006aa440_keeps_the_controlled_creatures_z() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(0.0, 0.0, 3.0);
        party_byte(&mut w, f[0]);
        let fns = Functions::new(&mut w);
        assert_eq!(place_in_party_formation(&fns, f[0], hero).unwrap().z, 3.0);
    }

    /// `GetFollowerSlot` (0x00631DE8) as `PlaceInPartyFormation` asks it: a non-party follower with its party byte set takes
    /// slot (party size - 1 + its index among the non-party followers), here 3 - 1 + 0 = 2.
    #[test]
    fn place_in_party_formation_0x006aa440_puts_a_non_party_follower_after_the_party() {
        let (mut w, _) = party(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let dog = w.add(ObjectType::Creature, "dog", "", area, Vec3::new(5.0, 5.0, 0.0));
        crate::game::party::membership::add_non_party_follower(&mut w, dog);
        party_byte(&mut w, dog);
        let fns = Functions::new(&mut w);
        let (x, y) = ARRIVAL[2];
        assert!(near(
            place_in_party_formation(&fns, dog, hero).unwrap(),
            Vec3::new(x, y, 0.0)
        ));
    }

    /// `SlotLocation` (0x007606BC, 0x00760703): in an area, a place the grid finds not free is the free spot nearest it back
    /// toward the controlled creature; with a straight walk from there, GetSafeLocation is not asked.
    #[test]
    fn place_in_party_formation_0x006aa440_moves_a_blocked_place_to_free_ground() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        party_byte(&mut w, f[0]);
        let grid = SlotGrid::new(
            Some(Vec3::new(-0.5, -0.25, 0.0)),
            true,
            crate::world::placement::SafeSearch::Nothing,
        );
        let mut fns = Functions::new(&mut w);
        fns.data = Some(&grid);
        assert_eq!(
            place_in_party_formation(&fns, f[0], hero),
            Some(Vec3::new(-0.5, -0.25, 0.0))
        );
        assert_eq!(grid.asked.get(), None);
    }

    /// `SlotLocation` (0x00760766, 0x007607CD): with no straight walk to the controlled creature, GetSafeLocation is asked about
    /// the controlled creature, from both personal spaces out to 5 m, and the point it writes is the place, found or stopped;
    /// one that writes nothing leaves the place as it was.
    #[test]
    fn place_in_party_formation_0x006aa440_takes_a_safe_place_about_the_leader_with_no_straight_walk() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(4.0, 4.0, 0.0);
        party_byte(&mut w, f[0]);
        let spaces = 2.0 * crate::game::combat::attack::reach::APPEARANCE_RADIUS;
        let found = Vec3::new(6.0, 4.0, 0.0);
        for (safe, want) in [
            (crate::world::placement::SafeSearch::Found(found), found),
            (crate::world::placement::SafeSearch::Stopped(found), found),
            (
                crate::world::placement::SafeSearch::Nothing,
                Vec3::new(4.0 + ARRIVAL[0].0, 4.0 + ARRIVAL[0].1, 0.0),
            ),
        ] {
            let grid = SlotGrid::new(None, false, safe);
            let mut fns = Functions::new(&mut w);
            fns.data = Some(&grid);
            assert!(
                near(place_in_party_formation(&fns, f[0], hero).unwrap(), want),
                "{safe:?}"
            );
            let (at, min, max) = grid.asked.get().unwrap();
            assert_eq!(at, Vec3::new(4.0, 4.0, 0.0));
            assert!((min - spaces).abs() < 1e-6, "{min}");
            assert_eq!(max, ARRIVAL_SAFE_REACH);
        }
    }

    /// `SlotLocation` (0x00760699): a creature in no area (`GetArea` null) takes the slot's place, the grid not asked.
    #[test]
    fn place_in_party_formation_0x006aa440_asks_no_grid_for_a_creature_in_no_area() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        party_byte(&mut w, f[0]);
        w.put_in_area(f[0], crate::scripting::value::OBJECT_INVALID);
        let elsewhere = crate::world::placement::SafeSearch::Found(Vec3::new(7.0, 7.0, 0.0));
        let grid = SlotGrid::new(Some(Vec3::new(9.0, 9.0, 0.0)), false, elsewhere);
        let mut fns = Functions::new(&mut w);
        fns.data = Some(&grid);
        let (x, y) = ARRIVAL[0];
        assert!(near(
            place_in_party_formation(&fns, f[0], hero).unwrap(),
            Vec3::new(x, y, 0.0)
        ));
        assert_eq!(grid.asked.get(), None);
    }

    /// The callers' gate (`SETPOSITION` at 0x006555F9, `JumpToLocation` at 0x007A426A): only a spot under 0.01 squared from
    /// the controlled creature on the ground, for a creature whose party byte is set and that is not the controlled creature,
    /// is replaced by its formation place; any other spot stays as asked.
    #[test]
    fn place_near_controlled_in_formation_replaces_only_a_spot_on_the_controlled_creature() {
        let (mut w, f) = party(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        party_byte(&mut w, f[0]);
        party_byte(&mut w, hero);
        let fns = Functions::new(&mut w);
        let on = Vec3::new(0.05, 0.0, 7.0);
        let (x, y) = ARRIVAL[0];
        assert!(near(
            place_near_controlled_in_formation(&fns, f[0], on),
            Vec3::new(x, y, 0.0)
        ));
        let off = Vec3::new(0.1, 0.0, 0.0);
        assert_eq!(place_near_controlled_in_formation(&fns, f[0], off), off);
        assert_eq!(
            place_near_controlled_in_formation(&fns, f[1], on),
            on,
            "party byte clear"
        );
        assert_eq!(
            place_near_controlled_in_formation(&fns, hero, on),
            on,
            "the controlled creature"
        );
    }

    /// JumpToObject's creature branch (0x007A3E00..0x007A3E1C): a mover whose party byte is clear, sent to the controlled
    /// creature, takes no formation place but the spot at both personal spaces about it.
    #[test]
    fn a_jump_to_the_leader_without_the_party_byte_lands_at_both_personal_spaces() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let mut fns = Functions::new(&mut w);
        let (spot, _) = jump_spot(&mut fns, f[0], hero).unwrap();
        let want = per_space(&fns, hero) + per_space(&fns, f[0]);
        assert!((spot.x.hypot(spot.y) - want).abs() < 1e-3, "{spot:?}");
    }

    /// JumpToObject's formation branch (0x007A3E14-0x007A3E21): a party member sent to the controlled creature lands on its
    /// arrival slot and keeps its own orientation (no facing given).
    #[test]
    fn a_jump_to_the_leader_lands_on_the_followers_arrival_slot() {
        let (mut w, f) = party(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        party_byte(&mut w, f[0]);
        party_byte(&mut w, f[1]);
        let mut fns = Functions::new(&mut w);
        // Facing 0, standing: slot 0 is behind and to the left, slot 1 to the right (the arrival table).
        let (spot, facing) = jump_spot(&mut fns, f[0], hero).unwrap();
        assert!(near(spot, Vec3::new(-1.0, -0.5, 0.0)));
        assert_eq!(facing, None, "the mover keeps its own orientation");
        let (spot, facing) = jump_spot(&mut fns, f[1], hero).unwrap();
        assert!(near(spot, Vec3::new(1.0, -0.5, 0.0)));
        assert_eq!(facing, None);
        // The controlled creature sent to a member is no formation jump: both personal spaces from the member.
        let (spot, _) = jump_spot(&mut fns, hero, f[0]).unwrap();
        let away = (spot.x - 0.0).hypot(spot.y + 20.0);
        let want = per_space(&fns, hero) + per_space(&fns, f[0]);
        assert!((away - want).abs() < 1e-3, "{away} vs {want}");
    }

    /// JumpToObject's creature branch (0x007A3E2D-0x007A3ED2): `RandomSymmetric(360)` degrees (the symmetric stream) made
    /// radians, unit x turned about unit z by it, out both personal spaces (the target's plus the mover's) from the target, the
    /// mover turned to face the target. A draw of 0 lands on +x of the target, not +y.
    #[test]
    fn a_jump_to_a_creature_lands_a_random_way_at_both_personal_spaces_facing_it() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let area = w.get(f[0]).unwrap().area;
        let at = Vec3::new(3.0, 4.0, 1.0);
        let target = w.add(ObjectType::Creature, "t", "", area, at);
        let mut stream = w.random;
        let degrees = stream.symmetric(360);
        let mut fns = Functions::new(&mut w);
        let away = per_space(&fns, target) + per_space(&fns, f[0]);
        let (spot, facing) = jump_spot(&mut fns, f[0], target).unwrap();
        let radians = (f64::from(degrees) * crate::math::angle::RADIANS_PER_DEGREE) as f32;
        let way = Vec3::X.rotate_about_axis(Vec3::Z, radians);
        assert!(near(spot, way * away + at), "{spot:?}");
        assert_eq!(spot.z, at.z, "the way has no height");
        assert!(near(facing.unwrap(), (at - spot).normalized()));
        assert_eq!(fns.world.random, stream, "one draw of the symmetric stream");
        // The turn's start is unit x: with the angle 0 the way is +x.
        assert_eq!(Vec3::X.rotate_about_axis(Vec3::Z, 0.0), Vec3::X);
    }

    /// JumpToObject's placeable branch (0x007A3DA6-0x007A3DE2): its nearest use point, facing the placeable.
    #[test]
    fn a_jump_to_a_placeable_lands_on_its_use_point_facing_it() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let area = w.get(f[0]).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", area, Vec3::new(2.0, 0.0, 0.0));
        w.get_mut(p).unwrap().creature.use_points = vec![Vec3::new(2.0, 2.0, 0.0), Vec3::new(9.0, 0.0, 0.0)];
        let mut fns = Functions::new(&mut w);
        assert_eq!(
            jump_spot(&mut fns, f[0], p),
            Some((Vec3::new(2.0, 2.0, 0.0), Some(Vec3::new(0.0, -1.0, 0.0))))
        );
    }

    /// JumpToObject's waypoint branch (type byte 13, 0x007A3D8E-0x007A3D9A): the waypoint's own place and its orientation as
    /// it is; nothing is drawn.
    #[test]
    fn a_jump_to_a_waypoint_lands_on_it_with_its_orientation() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let area = w.get(f[0]).unwrap().area;
        let at = Vec3::new(-4.0, 6.0, 0.5);
        let wp = w.add(ObjectType::Waypoint, "wp", "", area, at);
        let turned = Vec3::new(0.6, -0.8, 0.0);
        w.get_mut(wp).unwrap().orientation = turned;
        let stream = w.random;
        let mut fns = Functions::new(&mut w);
        assert_eq!(jump_spot(&mut fns, f[0], wp), Some((at, Some(turned))));
        assert_eq!(fns.world.random, stream);
    }

    /// JumpToObject's branch for any other object (0x007A3D57-0x007A3D89, 0x007A3EB5-0x007A3ED2): the target's place plus its
    /// orientation scaled by the mover's personal space, facing back at the target.
    #[test]
    fn a_jump_to_another_object_lands_a_personal_space_along_its_orientation_facing_it() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let area = w.get(f[0]).unwrap().area;
        let at = Vec3::new(1.0, 1.0, 0.0);
        let item = w.add(ObjectType::Item, "i", "", area, at);
        w.get_mut(item).unwrap().orientation = Vec3::Y;
        let mut fns = Functions::new(&mut w);
        let space = per_space(&fns, f[0]);
        let (spot, facing) = jump_spot(&mut fns, f[0], item).unwrap();
        assert!(near(spot, Vec3::new(1.0, 1.0 + space, 0.0)), "{spot:?}");
        assert!(near(facing.unwrap(), Vec3::new(0.0, -1.0, 0.0)));
    }

    /// `SetCatchUp` (0x00760460, 0x007604F2-0x0076050A): a follower out of combat, more than 2 m from the leader and off
    /// the screen runs (distance - 2) / 2.5 m/s faster, the float stored over the catch-up it had; the leader need not
    /// stand at the origin.
    #[test]
    fn set_catch_up_0x00760460_gives_a_far_follower_off_the_screen_distance_less_2_over_2_5() {
        let (mut w, f) = party(1, Vec3::new(5.0, -7.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(5.0, 5.0, 0.0);
        w.party_state.catch_up.insert(f[0], 9.0);
        set_catch_up(&mut w, hero, f[0]);
        let want = (12.0 - CATCH_UP_FROM) / CATCH_UP_PER;
        assert_eq!(w.party_state.catch_up.get(&f[0]), Some(&want));
        assert_eq!(want, 4.0);
    }

    /// `SetCatchUp` (TEST EAX,EAX 0x00760473, JZ 0x00760475): a follower with no combat data is out of combat and
    /// catches up.
    #[test]
    fn set_catch_up_0x00760460_takes_a_follower_without_combat_data_as_out_of_combat() {
        let (mut w, f) = party(1, Vec3::new(0.0, -7.0, 0.0));
        let hero = w.hero();
        assert!(w.get(f[0]).unwrap().creature.combat.state().is_out());
        set_catch_up(&mut w, hero, f[0]);
        assert_eq!(w.party_state.catch_up.get(&f[0]), Some(&2.0));
    }

    /// `SetCatchUp` (FSTP 0x007604B5, FSTP 0x007604C2): the exact sum of the squares is rounded to a float once, then its
    /// root. Each coordinate is 2 + 1701 * 2^-22, whose square loses 1701² * 2^-44 as a float; the three lost parts make
    /// the sum one float higher (12 + 5104 * 2^-20), whose root is 14532442 * 2^-22, where squares and partial sums each
    /// rounded give 14532441 * 2^-22.
    #[test]
    fn set_catch_up_0x00760460_rounds_the_sum_of_the_squares_once_then_the_root() {
        let a = 2.0f32 + 1701.0 / 4_194_304.0;
        let (mut w, f) = party(1, Vec3::new(a, a, a));
        let hero = w.hero();
        set_catch_up(&mut w, hero, f[0]);
        let d = 14_532_442.0f32 / 4_194_304.0;
        let want = (d - CATCH_UP_FROM) / CATCH_UP_PER;
        assert_eq!(w.party_state.catch_up.get(&f[0]), Some(&want));
        let rounded_each = 14_532_441.0f32 / 4_194_304.0;
        assert_ne!(want, (rounded_each - CATCH_UP_FROM) / CATCH_UP_PER);
    }

    /// `SetCatchUp` (0x00760483-0x007604BD): the distance is 3-D, the height counting: 3, 0, 4 away is 5 m, not 3.
    #[test]
    fn set_catch_up_0x00760460_measures_the_distance_in_3d() {
        let (mut w, f) = party(1, Vec3::new(3.0, 0.0, 4.0));
        let hero = w.hero();
        set_catch_up(&mut w, hero, f[0]);
        assert!((w.party_state.catch_up[&f[0]] - (5.0 - 2.0) / 2.5).abs() < 1e-5);
        // Only the height apart: 3 m up is still more than 2 m.
        let (mut w, f) = party(1, Vec3::new(0.0, 0.0, 3.0));
        let hero = w.hero();
        set_catch_up(&mut w, hero, f[0]);
        assert!((w.party_state.catch_up[&f[0]] - (3.0 - 2.0) / 2.5).abs() < 1e-5);
    }

    /// `ResetCatchUp` (0x00760C60, the active list +0x234 at 0x00760C97, FSTP [EAX+0xB0C] at 0x00760D61): every creature
    /// of the active party has its catch-up made 0.
    #[test]
    fn reset_catch_up_0x00760c60_zeroes_the_active_partys() {
        let (mut w, f) = party(2, Vec3::new(0.0, -12.0, 0.0));
        let members = members(&w);
        assert!(f.iter().all(|o| members.contains(o)));
        for &o in &members {
            w.party_state.catch_up.insert(o, 3.0);
        }
        reset_catch_up(&mut w);
        for o in members {
            assert!(!w.party_state.catch_up.contains_key(&o), "{o}");
        }
    }

    /// `ResetCatchUp` (the list +0x260 at 0x00760CB5, walked at 0x00760DA0-0x00760DB3): a non-party follower's catch-up is
    /// made 0 too.
    #[test]
    fn reset_catch_up_0x00760c60_zeroes_the_non_party_followers() {
        let (mut w, _) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let area = w.get(w.hero()).unwrap().area;
        let dog = w.add(ObjectType::Creature, "dog", "", area, Vec3::new(3.0, 0.0, 0.0));
        crate::game::party::membership::add_non_party_follower(&mut w, dog);
        assert!(!members(&w).contains(&dog));
        w.party_state.catch_up.insert(dog, 2.0);
        reset_catch_up(&mut w);
        assert!(!w.party_state.catch_up.contains_key(&dog));
    }

    /// `ResetCatchUp` (only the two lists walked, the bound their counts' sum at 0x00760D00): a creature in neither keeps
    /// its catch-up, though the party's are reset.
    #[test]
    fn reset_catch_up_0x00760c60_leaves_a_creature_in_neither_list() {
        let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let area = w.get(w.hero()).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "stranger", "", area, Vec3::new(3.0, 0.0, 0.0));
        assert!(!members(&w).contains(&stranger) && !w.party_state.membership.non_party().contains(&stranger));
        w.party_state.catch_up.insert(stranger, 2.0);
        w.party_state.catch_up.insert(f[0], 2.0);
        reset_catch_up(&mut w);
        assert_eq!(w.party_state.catch_up.get(&stranger), Some(&2.0));
        assert!(!w.party_state.catch_up.contains_key(&f[0]));
    }

    /// `ResetCatchUp` (`GetCreatureById` 0x005D58C0 null, JZ 0x00760D5D): a listed id that names no creature (a
    /// non-party follower destroyed, which its destructor leaves in the list) is passed over; the creatures after it in the
    /// lists are still reset.
    #[test]
    fn reset_catch_up_0x00760c60_passes_over_an_id_that_is_no_creature() {
        let (mut w, _) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let area = w.get(w.hero()).unwrap().area;
        let gone = w.add(ObjectType::Creature, "gone", "", area, Vec3::new(3.0, 0.0, 0.0));
        let dog = w.add(ObjectType::Creature, "dog", "", area, Vec3::new(4.0, 0.0, 0.0));
        for o in [gone, dog] {
            crate::game::party::membership::add_non_party_follower(&mut w, o);
        }
        w.destroy(gone);
        for o in [gone, dog] {
            w.party_state.catch_up.insert(o, 2.0);
        }
        reset_catch_up(&mut w);
        assert_eq!(w.party_state.catch_up.get(&gone), Some(&2.0));
        assert!(!w.party_state.catch_up.contains_key(&dog));
    }

    /// `PartyFollow::Update` (0x00760DC0) resets the catch-up after the leader's tests and before the game mode's
    /// (0x00760E2E): out of explore and combat its plan stops, the party's catch-up reset all the same, a stranger's kept.
    #[test]
    fn follow_update_0x00760dc0_resets_the_catch_up_before_the_modes_test() {
        let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        set_selection(&mut w, hero, false);
        let area = w.get(hero).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "stranger", "", area, Vec3::new(3.0, 0.0, 0.0));
        w.party_state.catch_up.insert(f[0], 2.0);
        w.party_state.catch_up.insert(stranger, 2.0);
        w.game_mode_controller.set_mode_for_test(GameMode::Dialog);
        follow_update(&mut Functions::new(&mut w), None);
        assert!(!w.party_state.catch_up.contains_key(&f[0]));
        assert_eq!(w.party_state.catch_up.get(&stranger), Some(&2.0));
    }

    /// `CCParty::SetSelection` (0x006368F0, ResetCatchUp at 0x00636B91): a selection resets the party's catch-up and
    /// keeps a stranger's.
    #[test]
    fn set_selection_0x006368f0_resets_only_the_listed_catch_up() {
        let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let area = w.get(w.hero()).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "stranger", "", area, Vec3::new(3.0, 0.0, 0.0));
        w.party_state.catch_up.insert(f[0], 2.0);
        w.party_state.catch_up.insert(stranger, 2.0);
        set_selection(&mut w, f[0], false);
        assert!(!w.party_state.catch_up.contains_key(&f[0]));
        assert_eq!(w.party_state.catch_up.get(&stranger), Some(&2.0));
    }

    /// No object is ever given this id in these tests' worlds: a null pointer's.
    const MISSING: u32 = 999_999;

    /// `LeaderPerceives` (0x00760940, Contains 0x00760968; JNZ 0x0076096F): a follower in the leader's perception set
    /// is perceived.
    #[test]
    fn leader_perceives_0x00760940_a_follower_in_its_set() {
        let (w, f) = party(2, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        assert!(leader_perceives(&w, hero, f[0]));
        assert!(leader_perceives(&w, hero, f[1]));
    }

    /// `LeaderPerceives` (0x00760971: Contains' false returned): a follower out of the leader's set is not perceived.
    #[test]
    fn leader_perceives_0x00760940_not_a_follower_out_of_its_set() {
        let (mut w, f) = party(2, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perception.remove(f[0]);
        assert!(!leader_perceives(&w, hero, f[0]));
        assert!(leader_perceives(&w, hero, f[1]), "the other is still in it");
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        assert!(!leader_perceives(&w, hero, f[1]));
    }

    /// `LeaderPerceives` (LEA ECX,[ESI+0xC18], ESI the leader, 0x00760962): the leader's set is asked, not the
    /// follower's.
    #[test]
    fn leader_perceives_0x00760940_asks_the_leaders_set() {
        let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        w.get_mut(f[0]).unwrap().creature.perception.insert(hero);
        assert!(
            !leader_perceives(&w, hero, f[0]),
            "only the follower perceives the leader"
        );
        assert!(leader_perceives(&w, f[0], hero), "the other way round");
    }

    /// `LeaderPerceives` (TEST ESI,ESI; JZ 0x00760975): with no leader, the follower is taken as perceived.
    #[test]
    fn leader_perceives_0x00760940_with_no_leader_is_true() {
        let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        assert!(leader_perceives(&w, MISSING, f[0]));
    }

    /// `LeaderPerceives` (TEST EAX,EAX; JZ 0x00760975): with no follower, it is taken as perceived, though the leader's
    /// set does not have it.
    #[test]
    fn leader_perceives_0x00760940_with_no_follower_is_true() {
        let (w, _) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        assert!(!w.get(hero).unwrap().creature.perception.perceives(MISSING));
        assert!(leader_perceives(&w, hero, MISSING));
        assert!(leader_perceives(&w, MISSING, MISSING));
    }

    /// `GetSlotLength` (0x00760520, 0x00760577-0x00760595): a slot in the walking formation is as long as its offset,
    /// the root of x² + y².
    #[test]
    fn get_slot_length_0x00760520_is_the_walking_offsets_length() {
        for (slot, (x, y)) in WALKING.iter().enumerate() {
            assert_eq!(slot_length(slot), (x * x + y * y).sqrt(), "slot {slot}");
        }
        assert!((slot_length(0) - 1.802_775_6).abs() < 1e-6);
        assert_eq!(slot_length(2), 2.5);
        assert!((slot_length(3) - 4.272_001).abs() < 1e-5);
    }

    /// `GetSlotLength` (the third term 0 squared, 0x00760587-0x00760589): a slot's length is on the ground, the leader's
    /// distance to the offset's point at its own height.
    #[test]
    fn get_slot_length_0x00760520_is_a_ground_length() {
        for (slot, &(x, y)) in WALKING.iter().enumerate() {
            let ground = distance_2d(Vec3::ZERO, Vec3::new(x, y, 0.0));
            assert!((slot_length(slot) - ground).abs() < 1e-6, "slot {slot}");
            assert!(slot_length(slot) <= x.abs() + y.abs());
        }
    }

    /// `GetSlotLength` (CMP EAX,0xB; JGE 0x00760539, the float at 0x00AE7308): a slot past the formation's last is 5 m.
    #[test]
    fn get_slot_length_0x00760520_is_5_past_the_formation() {
        for slot in [SLOTS, SLOTS + 1, 100] {
            assert_eq!(slot_length(slot), SLOT_LENGTH_PAST, "slot {slot}");
            assert_eq!(slot_length(slot), 5.0);
        }
        assert_ne!(slot_length(SLOTS - 1), SLOT_LENGTH_PAST);
    }

    /// `SetCatchUp` (0x0076046D-0x0076047A): a follower whose combat state is non-zero, whatever its value, gets none.
    #[test]
    fn set_catch_up_0x00760460_gives_a_follower_in_combat_none() {
        for state in [1, 2, -1] {
            let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
            let hero = w.hero();
            w.get_mut(f[0])
                .unwrap()
                .creature
                .combat
                .set_state(crate::game::combat::combat_data::CombatState::from_script(state));
            set_catch_up(&mut w, hero, f[0]);
            assert!(w.party_state.catch_up.is_empty(), "combat state {state}");
        }
    }

    /// `SetCatchUp` (FCOMP 0x007604D4, TEST AH,5 0x007604DA, JP 0x007604DD): only more than 2 m catches up; exactly
    /// 2 m, nearer, or a distance that is no number gets none.
    #[test]
    fn set_catch_up_0x00760460_gives_a_follower_within_2_m_none() {
        for at in [
            Vec3::new(0.0, -CATCH_UP_FROM, 0.0),
            Vec3::new(0.0, 0.0, CATCH_UP_FROM),
            Vec3::new(0.0, -1.9, 0.0),
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(f32::NAN, 0.0, 0.0),
        ] {
            let (mut w, f) = party(1, at);
            let hero = w.hero();
            set_catch_up(&mut w, hero, f[0]);
            assert!(w.party_state.catch_up.is_empty(), "{at:?}");
        }
        let (mut w, f) = party(1, Vec3::new(0.0, -2.5, 0.0));
        let hero = w.hero();
        set_catch_up(&mut w, hero, f[0]);
        assert!((w.party_state.catch_up[&f[0]] - 0.5 / 2.5).abs() < 1e-5);
    }

    /// `SetCatchUp` (`IsObjectOnScreen` 0x007C4D20 called on the follower, JNZ 0x007604F0): a follower on the screen gets
    /// none; the leader's being on the screen does not matter.
    #[test]
    fn set_catch_up_0x00760460_asks_whether_the_follower_is_on_the_screen() {
        let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        w.party_state.on_screen.insert(f[0]);
        set_catch_up(&mut w, hero, f[0]);
        assert!(w.party_state.catch_up.is_empty(), "the follower on the screen");
        let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        w.party_state.on_screen.insert(hero);
        set_catch_up(&mut w, hero, f[0]);
        assert!(
            (w.party_state.catch_up[&f[0]] - 4.0).abs() < 1e-5,
            "only the leader on the screen"
        );
    }

    /// `SetCatchUp` (every early exit to 0x00760510): where it writes nothing, a catch-up the follower had is kept.
    #[test]
    fn set_catch_up_0x00760460_leaves_an_earlier_catch_up_where_it_gives_none() {
        let (mut w, f) = party(3, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        w.party_state.on_screen.insert(f[0]);
        w.get_mut(f[1]).unwrap().position = Vec3::new(0.0, -1.0, 0.0);
        w.get_mut(f[2])
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        for &o in &f {
            w.party_state.catch_up.insert(o, 7.0);
            set_catch_up(&mut w, hero, o);
            assert_eq!(w.party_state.catch_up[&o], 7.0);
        }
    }

    /// `SetCatchUp` (the leader's position alone read, 0x00760480-0x0076048A; the one store, [follower+0xB0C] at
    /// 0x0076050A): the leader's combat state does not matter, and its catch-up is left as it was.
    #[test]
    fn set_catch_up_0x00760460_writes_only_the_followers_catch_up() {
        let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero)
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        w.party_state.catch_up.insert(hero, 3.0);
        set_catch_up(&mut w, hero, f[0]);
        assert_eq!(w.party_state.catch_up[&hero], 3.0);
        assert!((w.party_state.catch_up[&f[0]] - 4.0).abs() < 1e-5);
        assert_eq!(w.party_state.catch_up.len(), 2);
    }

    /// The party update is the controlled creature's own update's (`CCCreature::Update` 0x006BE4B0, its statue block,
    /// 0x006BE85A): while that update does not run, the follow's clock stands and nobody is told to follow.
    #[test]
    fn the_follow_runs_in_the_controlled_creatures_update() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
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
        let (mut w, f) = party(3, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let mouse = w.add(ObjectType::Creature, "mouse", "", w.module(), Vec3::ZERO);
        crate::game::party::membership::add_non_party_follower(&mut w, mouse);
        assert_eq!(slot_of(&w, f[0], hero), Some(0));
        assert_eq!(slot_of(&w, f[2], hero), Some(2));
        assert_eq!(slot_of(&w, mouse, hero), Some(3));
        // Another in control: the hero at the head takes its place.
        set_selection(&mut w, f[1], false);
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
        let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
        w.put_in_area(hero, area);
        let camp = w.add(ObjectType::Creature, "camp", "", area, Vec3::new(50.0, 0.0, 0.0));
        crate::game::party::membership::set_follower_state(&mut w, camp, crate::game::party::membership::AVAILABLE);
        let a = w.add(ObjectType::Creature, "a", "", area, Vec3::new(0.0, -20.0, 0.0));
        let b = w.add(ObjectType::Creature, "b", "", area, Vec3::new(0.0, -20.0, 0.0));
        for f in [a, b] {
            crate::game::party::membership::set_follower_state(&mut w, f, ACTIVE);
        }
        assert_eq!(slot_of(&w, a, hero), Some(0));
        assert_eq!(slot_of(&w, b, hero), Some(1));
        assert_eq!(slot_of(&w, camp, hero), None);
    }

    #[test]
    fn the_formation_turns_with_the_leader_and_swaps_sides() {
        let (mut w, _) = party(1, Vec3::ZERO);
        let hero = w.hero();
        // Standing, facing +y (0): slot 0 behind and to the left.
        let at = would_be(&w, hero, 0, false, None).unwrap();
        assert!(near(at, Vec3::new(-1.5, -1.0, 0.0)), "{at:?}");
        // Facing 90 (toward -x): ahead is -x, its right +y.
        w.get_mut(hero).unwrap().set_facing(90.0);
        let at = would_be(&w, hero, 2, false, None).unwrap();
        assert!(near(at, Vec3::new(2.5, 0.0, 0.0)), "{at:?}");
        // Moving along +x, whatever its facing: the way turns it.
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: Vec3::new(10.0, 0.0, 0.0),
                direction: Vec2::new(1.0, 0.0),
            },
        );
        let at = would_be(&w, hero, 0, false, None).unwrap();
        assert!(near(at, Vec3::new(-1.0, 1.5, 0.0)), "{at:?}");
        // The sides swapped: slot 0 takes slot 1's offset; the arrival table its own.
        w.party_state.follow.since_flip = 1.0;
        flip_sides(&mut w);
        assert!(w.party_state.follow.swapped);
        let at = would_be(&w, hero, 0, false, None).unwrap();
        assert!(near(at, Vec3::new(-1.0, -1.5, 0.0)), "{at:?}");
        let at = would_be(&w, hero, 3, true, None).unwrap();
        assert!(near(at, Vec3::new(-1.0, -2.0, 0.0)), "{at:?}");
        // At most once in 0.26 s.
        flip_sides(&mut w);
        assert!(w.party_state.follow.swapped);
    }

    #[test]
    fn the_sides_flip_once_the_flip_timer_passes_its_minimum() {
        // 0x0062EB50: the timer +0x228 above 0x00C1CED0 turns the byte +0x450 over, either way.
        let mut w = World::default();
        w.party_state.follow.since_flip = FLIP_EVERY + 0.01;
        flip_sides(&mut w);
        assert!(w.party_state.follow.swapped);
        w.party_state.follow.since_flip = FLIP_EVERY + 0.01;
        flip_sides(&mut w);
        assert!(!w.party_state.follow.swapped);
    }

    #[test]
    fn a_flip_puts_the_next_plan_off_and_restarts_the_flip_timer() {
        // 0x0062EB72: +0x224 takes -0.5 (0x00AE7100); 0x0062EB7D: +0x228 takes 0.
        let mut w = World::default();
        w.party_state.follow.timer = 0.3;
        w.party_state.follow.since_flip = 1.0;
        flip_sides(&mut w);
        assert_eq!(w.party_state.follow.timer, -PERIOD);
        assert_eq!(w.party_state.follow.since_flip, 0.0);
    }

    #[test]
    fn no_flip_at_or_under_the_minimum() {
        // 0x0062EB63: the JP skips everything when the timer is not above the minimum, equal included.
        for since in [FLIP_EVERY, 0.1] {
            let mut w = World::default();
            w.party_state.follow.timer = 0.3;
            w.party_state.follow.since_flip = since;
            flip_sides(&mut w);
            assert!(!w.party_state.follow.swapped);
            assert_eq!(w.party_state.follow.timer, 0.3);
            assert_eq!(w.party_state.follow.since_flip, since);
        }
    }

    /// `IsStillPerceived`'s room and ray answers for `CatchUpMembers`: clear, or every ray blocked.
    fn clear(_: &World, _: u32, _: u32) -> bool {
        true
    }

    fn blocked(_: &World, _: u32, _: u32) -> bool {
        false
    }

    #[test]
    fn catch_up_members_0x006326c0_moves_nobody_while_the_party_holds() {
        let (mut w, f) = party(1, Vec3::new(0.0, -100.0, 0.0));
        w.party_state.hold = true;
        party_after_conversation(&mut w, None, &clear, &blocked);
        assert_eq!(w.get(f[0]).unwrap().position, Vec3::new(0.0, -100.0, 0.0));
        assert!(!w.placed.contains(&f[0]));
    }

    #[test]
    fn catch_up_members_0x006326c0_leaves_the_controlled_creature_where_it_is() {
        // f0 controlled, every ray blocked: the hero, a member, is put on its slot about f0; f0 itself is skipped
        // (0x00632747).
        let (mut w, f) = party(1, Vec3::new(0.0, -5.0, 0.0));
        let hero = w.hero();
        set_selection(&mut w, f[0], false);
        let want = would_be_of(&mut w, hero, f[0], None).unwrap();
        party_after_conversation(&mut w, None, &clear, &blocked);
        assert_eq!(w.get(f[0]).unwrap().position, Vec3::new(0.0, -5.0, 0.0));
        assert!(!w.placed.contains(&f[0]));
        assert!(near(w.get(hero).unwrap().position, want));
    }

    #[test]
    fn catch_up_members_0x006326c0_leaves_a_member_that_still_perceives_the_leader() {
        // In its own range (30 m for a creature with none), in the same area, the ray clear: not moved.
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        party_after_conversation(&mut w, None, &clear, &clear);
        assert_eq!(w.get(f[0]).unwrap().position, Vec3::new(0.0, -20.0, 0.0));
        assert!(!w.placed.contains(&f[0]));
        // Past its own range though within the fixed 60 m: moved.
        let (mut w, f) = party(1, Vec3::new(0.0, -40.0, 0.0));
        party_after_conversation(&mut w, None, &clear, &clear);
        assert_ne!(w.get(f[0]).unwrap().position, Vec3::new(0.0, -40.0, 0.0));
    }

    #[test]
    fn catch_up_members_0x006326c0_puts_a_member_out_of_sight_on_its_walking_slot() {
        let (mut w, f) = party(2, Vec3::new(0.0, -5.0, 0.0));
        let hero = w.hero();
        let area = w.get(f[0]).unwrap().area;
        let want: Vec<Vec3> = f.iter().map(|&o| would_be_of(&mut w, o, hero, None).unwrap()).collect();
        party_after_conversation(&mut w, None, &clear, &blocked);
        for (o, want) in f.iter().zip(want) {
            let o = w.get(*o).unwrap();
            assert!(near(o.position, want), "{:?} {want:?}", o.position);
            assert_eq!(o.area, area);
        }
        assert!(f.iter().all(|o| w.placed.contains(o)));
        assert_eq!(w.get(hero).unwrap().position, Vec3::ZERO);
    }

    #[test]
    fn catch_up_members_0x006326c0_visits_a_member_past_the_table_too() {
        // No slot limit on the loop (0x006326E7): the member at slot SLOTS is put on the leader's own place, as
        // GetFollowerWouldBeLocation answers past the table.
        let (mut w, f) = party(SLOTS + 1, Vec3::new(0.0, -5.0, 0.0));
        let last = f[SLOTS];
        assert_eq!(slot_of(&w, last, w.hero()), Some(SLOTS));
        party_after_conversation(&mut w, None, &clear, &blocked);
        assert_eq!(w.get(last).unwrap().position, Vec3::ZERO);
        assert!(w.placed.contains(&last));
    }

    #[test]
    fn get_follower_slot_0x00631d90_gives_a_later_member_its_index_less_one() {
        // The party [hero, f0, f1]: f0 and f1 at index 1 and 2, whoever leads.
        let (w, f) = party(2, Vec3::ZERO);
        let hero = w.hero();
        for leader in [hero, f[0], f[1]] {
            assert_eq!(slot_raw(&w, f[0], leader), 0);
            assert_eq!(slot_raw(&w, f[1], leader), 1);
        }
    }

    #[test]
    fn get_follower_slot_0x00631d90_gives_the_head_the_leaders_index_less_one() {
        let (w, f) = party(2, Vec3::ZERO);
        let hero = w.hero();
        assert_eq!(slot_raw(&w, hero, f[0]), 0);
        assert_eq!(slot_raw(&w, hero, f[1]), 1);
        assert_eq!(slot_raw(&w, hero, hero), -1);
    }

    #[test]
    fn get_follower_slot_0x00631d90_gives_the_head_minus_two_for_a_leader_outside_the_party() {
        // IndexOfActiveMember (0x00631850) of a leader not in +0x234 is -1; 0x00631DB3 takes one off it.
        let (mut w, _) = party(1, Vec3::ZERO);
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "stranger", "", area, Vec3::ZERO);
        assert_eq!(slot_raw(&w, hero, stranger), -2);
        assert_eq!(slot_of(&w, hero, stranger), None);
    }

    #[test]
    fn get_follower_slot_0x00631d90_counts_every_id_before_a_non_party_follower() {
        // The party [hero, f0] (size 2); the list at +0x260 [gone, dog]: the dog at index 1 has 2 - 1 + 1.
        let (mut w, _) = party(1, Vec3::ZERO);
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let gone = w.add(ObjectType::Creature, "gone", "", area, Vec3::ZERO);
        let dog = w.add(ObjectType::Creature, "dog", "", area, Vec3::ZERO);
        for o in [gone, dog] {
            crate::game::party::membership::add_non_party_follower(&mut w, o);
        }
        w.destroy(gone);
        assert_eq!(slot_raw(&w, dog, hero), 2);
        assert_eq!(slot_of(&w, dog, hero), Some(2));
        // The id that names no creature has its own index's slot all the same: the exe asks nothing of the id.
        assert_eq!(slot_of(&w, gone, hero), Some(1));
    }

    #[test]
    fn get_follower_slot_0x00631d90_gives_minus_one_in_neither_list() {
        let (mut w, _) = party(1, Vec3::ZERO);
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "stranger", "", area, Vec3::ZERO);
        assert_eq!(slot_raw(&w, stranger, hero), -1);
        assert_eq!(slot_of(&w, stranger, hero), None);
    }

    /// Scripts that have none: each event asked of one is logged as "no script {name} for event {kind} of {object}".
    struct NoScripts;

    impl crate::scripting::events::Scripts for NoScripts {
        fn load(&mut self, _: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
            None
        }
    }

    /// `CCParty::Update` (0x00630F60) run by `seconds`, the events it delivered as its log says.
    fn party_update(w: &mut World, seconds: f32) -> Vec<String> {
        let mut scripts = NoScripts;
        let mut f = Functions::new(w);
        f.scripts = Some(&mut scripts);
        party_follow(&mut f, seconds, None);
        f.log
    }

    /// A lone hero, controlled, its catch-up set, so a run of the follow update (its `ResetCatchUp`) shows.
    fn lone_hero() -> World {
        let (mut w, _) = party(0, Vec3::ZERO);
        let hero = w.hero();
        set_selection(&mut w, hero, false);
        w.party_state.catch_up.insert(hero, 2.0);
        w
    }

    #[test]
    fn party_update_0x00630f60_moves_both_clocks_on_by_its_seconds() {
        let mut w = lone_hero();
        w.party_state.follow.since_flip = 0.0;
        w.party_state.follow.timer = 0.0;
        party_update(&mut w, 0.25);
        party_update(&mut w, 0.125);
        assert_eq!(w.party_state.follow.timer, 0.375);
        assert_eq!(w.party_state.follow.since_flip, 0.375);
    }

    #[test]
    fn party_update_0x00630f60_plans_only_past_the_period() {
        // 0x00630FBA: at exactly 0.5 (0x00B05774) no plan; past it the timer goes back to 0, the flip clock runs on.
        let mut w = lone_hero();
        let gone = w.add(ObjectType::Creature, "gone", "", w.module(), Vec3::ZERO);
        crate::game::party::membership::add_non_party_follower(&mut w, gone);
        w.destroy(gone);
        w.party_state.follow.timer = 0.0;
        w.party_state.follow.since_flip = 0.0;
        party_update(&mut w, PERIOD);
        assert_eq!(w.party_state.follow.timer, PERIOD);
        assert!(
            w.party_state.catch_up.contains_key(&w.hero()),
            "no plan at the period itself"
        );
        party_update(&mut w, 0.25);
        assert_eq!(w.party_state.follow.timer, 0.0);
        assert_eq!(w.party_state.follow.since_flip, PERIOD + 0.25);
        assert!(!w.party_state.catch_up.contains_key(&w.hero()), "planned");
    }

    #[test]
    fn party_update_0x00630f60_does_not_run_the_follow_for_one_member_and_an_empty_list() {
        // 0x00630FDA, 0x00630FEA: the follow update is not run, its ResetCatchUp neither; the timer still goes back to 0.
        let mut w = lone_hero();
        let hero = w.hero();
        party_update(&mut w, 1.0);
        assert_eq!(w.party_state.catch_up.get(&hero), Some(&2.0));
        assert_eq!(w.party_state.follow.timer, 0.0);
    }

    #[test]
    fn party_update_0x00630f60_runs_the_follow_for_any_id_in_the_non_party_list() {
        // Any id in the list at +0x260 counts, whatever it names (0x00630FD2-0x00630FEA): a non-party follower since
        // destroyed (its destructor leaves the list) still plans the follow. The list holds nothing but creatures besides
        // (`AddNonPartyFollower` 0x006342E0 refuses any other object and a pool member).
        let mut w = lone_hero();
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let gone = w.add(ObjectType::Creature, "gone", "", area, Vec3::new(3.0, 0.0, 0.0));
        crate::game::party::membership::add_non_party_follower(&mut w, gone);
        w.destroy(gone);
        party_update(&mut w, 1.0);
        assert!(!w.party_state.catch_up.contains_key(&hero));
    }

    #[test]
    fn party_update_0x00630f60_runs_the_follow_for_a_second_member() {
        // GETPARTYSIZE (0x0062F9D0) above 1 (0x00630FCD), the non-party list empty. The party holds its positions, so the
        // follow update stops after its ResetCatchUp (0x00760E2E) and its SetCatchUp (0x00761031) gives no new one.
        let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        set_selection(&mut w, hero, false);
        w.party_state.hold = true;
        w.party_state.catch_up.insert(f[0], 2.0);
        party_update(&mut w, 1.0);
        assert!(!w.party_state.catch_up.contains_key(&f[0]));
    }

    #[test]
    fn party_update_0x00630f60_tells_the_module_once_that_the_inventory_is_full() {
        // 0x00631005 clears the flag; 0x00631065-0x00631084 deliver INVENTORY_FULL to the module, from it.
        let mut w = lone_hero();
        let module = w.module();
        w.get_mut(module).unwrap().script = "mod_core".into();
        w.party_state.inventory_full = true;
        let log = party_update(&mut w, 1.0);
        assert!(!w.party_state.inventory_full);
        assert_eq!(
            log,
            [format!(
                "no script mod_core for event {EVENT_INVENTORY_FULL} of {module}"
            )]
        );
        assert!(party_update(&mut w, 1.0).is_empty(), "once");
    }

    #[test]
    fn party_update_0x00630f60_keeps_the_inventory_full_flag_between_plans() {
        let mut w = lone_hero();
        let module = w.module();
        w.get_mut(module).unwrap().script = "mod_core".into();
        w.party_state.follow.timer = 0.0;
        w.party_state.inventory_full = true;
        assert!(party_update(&mut w, 0.25).is_empty());
        assert!(w.party_state.inventory_full);
    }

    #[test]
    fn a_replan_sets_the_follow_timer_to_its_period() {
        // 0x0062EB90: +0x224 takes 0.5 (0x00B05774), whatever it held, a flip's put-off too.
        for before in [-PERIOD, 0.0, 0.2] {
            let mut w = World::default();
            w.party_state.follow.timer = before;
            replan(&mut w);
            assert_eq!(w.party_state.follow.timer, PERIOD);
        }
    }

    #[test]
    fn a_replan_leaves_the_flip_timer_and_the_sides() {
        let mut w = World::default();
        w.party_state.follow.since_flip = 0.1;
        w.party_state.follow.swapped = true;
        replan(&mut w);
        assert_eq!(w.party_state.follow.since_flip, 0.1);
        assert!(w.party_state.follow.swapped);
    }

    /// `SlotLocation` (0x007605E2-0x00760611): with the party's byte +0x450 at 0 (sides swapped) slots 0 and 1 trade, slot 2
    /// keeps its own, and above 2 an odd slot takes the next and an even one the one before; unswapped each keeps its own.
    #[test]
    fn slot_location_0x007605b0_swaps_each_slot_with_its_neighbour_while_the_sides_are_swapped() {
        let swapped = [1, 0, 2, 4, 3, 6, 5, 8, 7, 10, 9];
        for arrival in [false, true] {
            let table = if arrival { ARRIVAL } else { WALKING };
            for (slot, &other) in swapped.iter().enumerate() {
                assert_eq!(slot_offset(slot, arrival, true), table[other], "slot {slot}");
                assert_eq!(slot_offset(slot, arrival, false), table[slot], "slot {slot}");
            }
        }
    }

    /// `SlotLocation` (0x00760614-0x00760680): arrival 0 reads the walking formation (0x00C0D240), arrival 1 the arrival
    /// formation (0x00C0D2F0).
    #[test]
    fn slot_location_0x007605b0_reads_the_walking_table_for_a_walk_and_the_arrival_table_for_an_arrival() {
        for slot in 0..SLOTS {
            assert_eq!(slot_offset(slot, false, false), WALKING[slot], "slot {slot}");
            assert_eq!(slot_offset(slot, true, false), ARRIVAL[slot], "slot {slot}");
        }
    }

    /// `SlotOffsetLocation` (0x00A38A40) as `SlotLocation` calls it: the offset is turned by the bearing of the leader's
    /// direction alone (`Vector3::ToAngle`, x and y only), a tilt and a length counting for nothing, and the spot keeps the
    /// leader's z.
    #[test]
    fn slot_location_0x007605b0_turns_by_the_bearing_alone_and_keeps_the_leaders_z() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        party_byte(&mut w, f[0]);
        w.get_mut(hero).unwrap().position = Vec3::new(2.0, 3.0, 4.0);
        // Ahead +x, tilted up and longer than a unit: its right is -y.
        w.get_mut(hero).unwrap().orientation = Vec3::new(3.0, 0.0, 2.0);
        let fns = Functions::new(&mut w);
        let (x, y) = ARRIVAL[0];
        let spot = place_in_party_formation(&fns, f[0], hero).unwrap();
        assert!(near(spot, Vec3::new(2.0 + y, 3.0 - x, 4.0)), "{spot:?}");
    }

    /// `SlotLocation` (0x00760708 `JZ 0x007607D2`): a walking slot (arrival 0) asks no straight walk and no safe place; the
    /// follow's move goes to the slot's spot.
    #[test]
    fn slot_location_0x007605b0_a_walking_slot_asks_no_walk_test_nor_safe_place() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let grid = SlotGrid::new(
            None,
            false,
            crate::world::placement::SafeSearch::Found(Vec3::new(9.0, 9.0, 0.0)),
        );
        follow_with(&mut w, &grid);
        let (kind, at, _) = goal(&w, f[0]).expect("a move to its slot");
        assert_eq!(kind, MOVE_TO_LOCATION);
        assert!(near(at, would_be(&w, hero, 0, false, None).unwrap()), "{at:?}");
        assert_eq!(grid.asked.get(), None);
    }

    /// `SlotLocation` (0x0076076D `JNZ 0x007607D2`): an arrival slot with a straight walk to the leader keeps its spot, and
    /// GetSafeLocation is not asked.
    #[test]
    fn slot_location_0x007605b0_an_arrival_slot_with_a_straight_walk_keeps_its_spot() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(4.0, 4.0, 0.0);
        party_byte(&mut w, f[0]);
        let grid = SlotGrid::new(
            None,
            true,
            crate::world::placement::SafeSearch::Found(Vec3::new(9.0, 9.0, 0.0)),
        );
        let mut fns = Functions::new(&mut w);
        fns.data = Some(&grid);
        let (x, y) = ARRIVAL[0];
        let spot = place_in_party_formation(&fns, f[0], hero).unwrap();
        assert!(near(spot, Vec3::new(4.0 + x, 4.0 + y, 0.0)), "{spot:?}");
        assert_eq!(grid.asked.get(), None);
    }

    /// WouldBeLocation's `SlotLocation` with arrival 1 (0x00760810), the follow's far-behind jump: with no straight walk from
    /// the arrival slot to the leader, the jump goes to GetSafeLocation's point about the leader, searched from both personal
    /// spaces out to 5 m.
    #[test]
    fn slot_location_0x007605b0_the_far_behind_jump_takes_a_safe_place_about_the_leader_with_no_straight_walk() {
        let (mut w, f) = party(1, Vec3::new(0.0, -80.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(4.0, 4.0, 0.0);
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        let safe = Vec3::new(6.0, 4.0, 0.0);
        let grid = SlotGrid::new(None, false, crate::world::placement::SafeSearch::Found(safe));
        follow_with(&mut w, &grid);
        let c = w.get(f[0]).unwrap().commands.front().expect("a jump");
        assert_eq!(c.kind, JUMP_TO_LOCATION);
        assert!(near(c.location.unwrap().position, safe));
        let (at, min, max) = grid.asked.get().unwrap();
        assert_eq!(at, Vec3::new(4.0, 4.0, 0.0));
        assert!(
            (min - 2.0 * crate::game::combat::attack::reach::APPEARANCE_RADIUS).abs() < 1e-6,
            "{min}"
        );
        assert_eq!(max, ARRIVAL_SAFE_REACH);
    }

    /// The far-behind jump with a straight walk to the leader: its arrival slot as WouldBeLocation gives it, no safe place
    /// asked.
    #[test]
    fn slot_location_0x007605b0_the_far_behind_jump_keeps_its_slot_with_a_straight_walk() {
        let (mut w, f) = party(1, Vec3::new(0.0, -80.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        let grid = SlotGrid::new(
            None,
            true,
            crate::world::placement::SafeSearch::Found(Vec3::new(9.0, 9.0, 0.0)),
        );
        follow_with(&mut w, &grid);
        let c = w.get(f[0]).unwrap().commands.front().expect("a jump");
        assert_eq!(c.kind, JUMP_TO_LOCATION);
        assert!(near(
            c.location.unwrap().position,
            would_be(&w, hero, 0, true, None).unwrap()
        ));
        assert_eq!(grid.asked.get(), None);
    }

    /// `SlotLocation` (0x00760727 `SetStart` of `out`, 0x00760741 `SetGoal` of the leader's place, after 0x00760703): the
    /// straight walk is asked from the spot as the free-ground cleanup left it, to the leader's place.
    #[test]
    fn slot_location_0x007605b0_the_walk_test_runs_from_the_freed_spot_to_the_leaders_place() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(4.0, 4.0, 0.0);
        party_byte(&mut w, f[0]);
        let free = Vec3::new(3.5, 3.75, 0.0);
        let grid = SlotGrid::new(Some(free), true, crate::world::placement::SafeSearch::Nothing);
        let mut fns = Functions::new(&mut w);
        fns.data = Some(&grid);
        assert_eq!(place_in_party_formation(&fns, f[0], hero), Some(free));
        assert_eq!(grid.walked.get(), Some((free, Vec3::new(4.0, 4.0, 0.0))));
    }

    /// WouldBeLocation's `SlotLocation` (0x007608D6 `GetArea`, 0x00760699 `JZ 0x007607D2`): the far-behind jump of a
    /// follower in no area goes to its arrival slot as the offset gives it, no straight walk and no safe place asked.
    #[test]
    fn slot_location_0x007605b0_the_far_behind_jump_of_a_follower_in_no_area_asks_no_grid() {
        let (mut w, f) = party(1, Vec3::new(0.0, -80.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        w.put_in_area(f[0], crate::scripting::value::OBJECT_INVALID);
        let grid = SlotGrid::new(
            None,
            false,
            crate::world::placement::SafeSearch::Found(Vec3::new(9.0, 9.0, 0.0)),
        );
        follow_with(&mut w, &grid);
        let c = w.get(f[0]).unwrap().commands.front().expect("a jump");
        assert_eq!(c.kind, JUMP_TO_LOCATION);
        let (x, y) = ARRIVAL[0];
        assert!(near(c.location.unwrap().position, Vec3::new(x, y, 0.0)));
        assert_eq!(grid.walked.get(), None);
        assert_eq!(grid.asked.get(), None);
    }

    #[test]
    fn the_start_distance() {
        // Slot 0, a humanoid (0.35): 6.15 m from a standing leader, 4.15 from a moving one's end.
        let (mut w, f) = party(1, Vec3::new(0.0, -6.1, 0.0));
        let hero = w.hero();
        assert!(!should_move(&crate::world::game::human_spaces(&mut w), f[0], hero, 0));
        w.get_mut(f[0]).unwrap().position = Vec3::new(0.0, -6.2, 0.0);
        assert!(should_move(&crate::world::game::human_spaces(&mut w), f[0], hero, 0));
        w.get_mut(f[0]).unwrap().position = Vec3::new(0.0, 0.0, 0.0);
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: Vec3::new(0.0, 4.1, 0.0),
                direction: Vec2::new(0.0, 1.0),
            },
        );
        assert!(!should_move(&crate::world::game::human_spaces(&mut w), f[0], hero, 0));
        w.party_state.motion.get_mut(&hero).unwrap().destination = Vec3::new(0.0, 4.2, 0.0);
        assert!(should_move(&crate::world::game::human_spaces(&mut w), f[0], hero, 0));
    }

    /// `PartyFollow::ShouldMove` (0x00760980) measures the start distance as `Distance2D` (0x0067A000) does, in line
    /// (0x00760A33-0x00760A68, the z term `FLDZ` squared at 0x00760A55): however far above or below, a follower under
    /// the distance on the ground is not moved.
    #[test]
    fn should_move_measures_the_start_distance_on_the_ground() {
        let (mut w, f) = party(1, Vec3::new(0.0, -6.1, 100.0));
        let hero = w.hero();
        assert!(!should_move(&crate::world::game::human_spaces(&mut w), f[0], hero, 0));
        w.get_mut(f[0]).unwrap().position = Vec3::new(0.0, -6.2, -100.0);
        assert!(should_move(&crate::world::game::human_spaces(&mut w), f[0], hero, 0));
    }

    /// Tables whose every appearance has this personal space (apr_base's `PerSpace`).
    fn spaces(space: f32) -> crate::test_support::TableRows {
        crate::test_support::TableRows::default().float(
            crate::TABLE_APPEARANCE,
            "PerSpace",
            crate::test_support::ANY,
            space,
        )
    }

    /// `should_move` with every personal space 0.5 m.
    fn moves_with_half_metre_spaces(w: &mut World, follower: u32, leader: u32, slot: usize) -> bool {
        let data = spaces(0.5);
        let mut f = Functions::new(w);
        f.data = Some(&data);
        should_move(&f, follower, leader, slot)
    }

    /// `should_move` with a humanoid's personal space (0.35 m).
    fn moves(w: &mut World, follower: u32) -> bool {
        let leader = w.hero();
        should_move(&crate::world::game::human_spaces(w), follower, leader, 0)
    }

    /// `ShouldMove` (0x00760A6C-0x00760AC2): the start distance is the follower's personal space (slot 0x9C), the slot's
    /// length (`GetSlotLength`), 2 m (0x00C0D230) and, for a standing leader, 2 m more (0x00AE7108); a follower nearer than
    /// that is not moved, even one the leader does not perceive.
    #[test]
    fn should_move_0x00760980_starts_past_its_personal_space_the_slots_length_and_two_margins() {
        // Slot 2's length is 2.5: standing 0.5 + 2.5 + 2 + 2 = 7, walking 0.5 + 2.5 + 2 = 5.
        assert_eq!(slot_length(2), 2.5);
        let standing = 0.5 + slot_length(2) + MARGIN + MARGIN;
        let (mut w, f) = party(1, Vec3::new(0.0, -(standing - 0.1), 0.0));
        let hero = w.hero();
        assert!(!moves_with_half_metre_spaces(&mut w, f[0], hero, 2));
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        assert!(
            !moves_with_half_metre_spaces(&mut w, f[0], hero, 2),
            "unperceived, but near"
        );
        w.get_mut(hero).unwrap().creature.perception.insert(f[0]);
        w.get_mut(f[0]).unwrap().position = Vec3::new(0.0, -(standing + 0.1), 0.0);
        assert!(moves_with_half_metre_spaces(&mut w, f[0], hero, 2));
        // A walking leader, its path ending where it stands: 2 m less.
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: Vec3::ZERO,
                direction: Vec2::new(0.0, 1.0),
            },
        );
        let walking = 0.5 + slot_length(2) + MARGIN;
        w.get_mut(f[0]).unwrap().position = Vec3::new(0.0, -(walking - 0.1), 0.0);
        assert!(!moves_with_half_metre_spaces(&mut w, f[0], hero, 2));
        w.get_mut(f[0]).unwrap().position = Vec3::new(0.0, -(walking + 0.1), 0.0);
        assert!(moves_with_half_metre_spaces(&mut w, f[0], hero, 2));
    }

    /// `ShouldMove` (0x00760ABD `TEST AH, 0x41`): a follower exactly at the start distance is past it.
    #[test]
    fn should_move_0x00760980_moves_exactly_at_the_start_distance() {
        let (mut w, f) = party(1, Vec3::new(0.0, -7.0, 0.0));
        let hero = w.hero();
        assert!(moves_with_half_metre_spaces(&mut w, f[0], hero, 2));
    }

    /// `ShouldMove` (0x00760AFC-0x00760B04): a leader on a Deathblow (0x26) moves no follower, not even one it does not
    /// perceive, idle and far.
    #[test]
    fn should_move_0x00760980_the_leaders_deathblow_holds_every_follower() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        assert!(moves(&mut w, f[0]));
        w.get_mut(hero).unwrap().current = Some(CommandData {
            kind: DEATHBLOW,
            ..CommandData::default()
        });
        assert!(!moves(&mut w, f[0]));
    }

    /// `ShouldMove` (0x00760BB2): an idle follower in the leader's area, alive and out of a fight, is moved, perceived or not.
    #[test]
    fn should_move_0x00760980_moves_an_idle_follower() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        assert!(moves(&mut w, f[0]));
    }

    /// `ShouldMove` (0x00760C53 `CMP EAX, 0xE`): a follower playing an animation, under way or queued with none begun, is
    /// moved while perceived.
    #[test]
    fn should_move_0x00760980_moves_a_follower_playing_an_animation() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let animation = CommandData {
            kind: PLAY_ANIMATION,
            ..CommandData::default()
        };
        w.get_mut(f[0]).unwrap().commands.push_back(animation.clone());
        assert!(moves(&mut w, f[0]), "queued");
        w.get_mut(f[0]).unwrap().commands.clear();
        w.get_mut(f[0]).unwrap().current = Some(animation);
        assert!(moves(&mut w, f[0]), "under way");
    }

    /// `ShouldMove` (0x00760BC1-0x00760C0A): a move holds the follower only with the player's flag (6), read from the current
    /// move while it has sub-actions left, else from the queue's first.
    #[test]
    fn should_move_0x00760980_reads_a_moves_player_flag_from_the_queue_once_its_walk_is_done() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let walk = |id: u64, player: bool| {
            let mut c = CommandData {
                id,
                kind: MOVE_TO_LOCATION,
                ..CommandData::default()
            };
            c.set_flag(FLAG_PLAYER, player);
            c
        };
        w.get_mut(f[0]).unwrap().current = Some(walk(1, false));
        assert!(moves(&mut w, f[0]), "not the player's");
        w.get_mut(f[0]).unwrap().current = Some(walk(1, true));
        w.get_mut(f[0]).unwrap().sub_actions = crate::game::carry_out::SubActionList::under_way(false);
        assert!(!moves(&mut w, f[0]), "the player's, under way");
        w.get_mut(f[0]).unwrap().sub_actions = Default::default();
        w.get_mut(f[0]).unwrap().commands.push_back(walk(2, true));
        assert!(!moves(&mut w, f[0]), "its walk done: the queue's first is the player's");
        w.get_mut(f[0]).unwrap().commands[0] = walk(2, false);
        assert!(
            moves(&mut w, f[0]),
            "its walk done: the queue's first is not the player's"
        );
    }

    /// `ShouldMove` (0x00760C58): a follower doing any other command is moved only as the far-behind tail says: not while the
    /// leader perceives it, yes once it does not.
    #[test]
    fn should_move_0x00760980_another_command_moves_only_far_behind() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(f[0]).unwrap().current = Some(CommandData {
            kind: crate::game::commands::WAIT,
            ..CommandData::default()
        });
        assert!(!moves(&mut w, f[0]));
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        assert!(moves(&mut w, f[0]));
    }

    /// `ShouldMove` (0x00760B93-0x00760BA6): a follower whose combat data's state is set, idle, is not moved while perceived;
    /// the tail asks only that neither is in combat (state 1), so a state of 2 is moved once out of perception.
    #[test]
    fn should_move_0x00760980_a_follower_with_combat_data_set_moves_only_far_behind() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(f[0])
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::from_script(2));
        assert!(!moves(&mut w, f[0]));
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        assert!(moves(&mut w, f[0]));
    }

    /// `ShouldMove` (0x00760C0C-0x00760C41): far behind, a follower is moved only with the leader out of combat
    /// (`IsInCombat` 0x006A2580, state 1), itself out of combat, and alive.
    #[test]
    fn should_move_0x00760980_far_behind_needs_neither_in_combat_and_the_follower_alive() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        w.get_mut(f[0]).unwrap().current = Some(CommandData {
            kind: crate::game::commands::WAIT,
            ..CommandData::default()
        });
        assert!(moves(&mut w, f[0]));
        w.get_mut(hero)
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        assert!(!moves(&mut w, f[0]), "the leader in combat");
        w.get_mut(hero)
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::Out);
        w.get_mut(f[0])
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        assert!(!moves(&mut w, f[0]), "the follower in combat");
        w.get_mut(f[0])
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::Out);
        w.set_dead_for_test(f[0], true);
        assert!(!moves(&mut w, f[0]), "the follower dead");
    }

    /// `ShouldMove` (0x00760B06-0x00760B12): a follower in another area than the leader, idle, is not moved while perceived,
    /// and is once it is not.
    #[test]
    fn should_move_0x00760980_a_follower_in_another_area_moves_only_far_behind() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let other = w.add(ObjectType::Area, "other", "", w.module(), Vec3::ZERO);
        w.put_in_area(f[0], other);
        assert!(!moves(&mut w, f[0]));
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        assert!(moves(&mut w, f[0]));
    }

    /// `PartyFollow::Update` (0x00760DC0) leaves a follower whose spot is at most `NEAR` away by `Distance2D` (CALL
    /// 0x0067A000 at 0x00760FFF), which is on the ground alone: one far above its spot is not sent, one farther on the
    /// ground is.
    #[test]
    fn update_leaves_a_follower_near_its_spot_on_the_ground() {
        // The leader walks along +y from the origin: slot 0 is at (-1.5, -1.0), far from the path's end.
        let moving = |at: Vec3| {
            let (mut w, f) = party(1, at);
            let hero = w.hero();
            w.party_state.motion.insert(
                hero,
                Motion {
                    destination: Vec3::new(0.0, 20.0, 0.0),
                    direction: Vec2::new(0.0, 1.0),
                },
            );
            follow(&mut w, 0.6);
            goal(&w, f[0]).map(|g| g.0)
        };
        assert_eq!(moving(Vec3::new(-1.5, -1.0 - NEAR + 0.1, 50.0)), None);
        assert_eq!(moving(Vec3::new(-1.5, -1.0 - NEAR - 0.5, 50.0)), Some(MOVE_TO_LOCATION));
    }

    #[test]
    fn followers_run_to_their_slots_every_half_second_and_are_retargeted() {
        let (mut w, f) = party(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        follow(&mut w, 0.3);
        assert_eq!(goal(&w, f[0]), None, "not before 0.5 s");
        follow(&mut w, 0.3);
        assert_eq!(
            goal(&w, f[0]),
            Some((MOVE_TO_LOCATION, Vec3::new(-1.5, -1.0, 0.0), true))
        );
        assert_eq!(
            goal(&w, f[1]),
            Some((MOVE_TO_LOCATION, Vec3::new(1.5, -1.0, 0.0), true))
        );
        // Under way, it is retargeted in place as the leader moves on: the same command.
        w.start_next(f[0], None);
        let id = w.get(f[0]).unwrap().current.as_ref().unwrap().id;
        w.get_mut(hero).unwrap().position = Vec3::new(0.0, 10.0, 0.0);
        follow(&mut w, 0.6);
        let c = w.get(f[0]).unwrap().current.clone().unwrap();
        assert_eq!((c.id, c.location.unwrap().position), (id, Vec3::new(-1.5, 9.0, 0.0)));
        assert!(w.get(f[0]).unwrap().commands.is_empty());
        // Its walk done (the move finished, not yet ended by its next step): neither retargeted nor replaced
        // (0x0076104B).
        w.complete(f[0], crate::game::commands::SUCCESSFUL);
        w.get_mut(hero).unwrap().position = Vec3::new(0.0, 20.0, 0.0);
        follow(&mut w, 0.6);
        let c = w.get(f[0]).unwrap().current.clone().unwrap();
        assert_eq!((c.id, c.location.unwrap().position), (id, Vec3::new(-1.5, 9.0, 0.0)));
        assert!(w.finished(f[0]) && w.get(f[0]).unwrap().commands.is_empty());
        // Ended at its next step, the next plan gives it a new move.
        w.advance_step();
        follow(&mut w, 0.6);
        assert_eq!(
            goal(&w, f[0]),
            Some((MOVE_TO_LOCATION, Vec3::new(-1.5, 19.0, 0.0), true))
        );
        w.get_mut(f[0]).unwrap().commands.clear();
        w.get_mut(hero).unwrap().position = Vec3::new(0.0, 10.0, 0.0);
        // Within its start distance it is left to finish; a spot within 1 m isn't issued either.
        w.get_mut(f[0]).unwrap().position = Vec3::new(-1.5, 8.5, 0.0);
        w.get_mut(f[0]).unwrap().current = None;
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]), None);
    }

    #[test]
    fn a_new_move_hard_clears_what_the_creature_was_doing() {
        // QueueNewCommand(20, ..., override -1): commands.gda row 20's AddBehavior 2 (0x007610B7, 0x006ADF70).
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        // A follower playing an animation (ShouldMove lets it be moved): the animation ends -2, the move takes over.
        w.add_command(
            f[0],
            CommandData {
                kind: PLAY_ANIMATION,
                ..CommandData::default()
            },
        );
        w.start_next(f[0], None);
        follow(&mut w, 0.6);
        let o = w.get(f[0]).unwrap();
        assert!(o.current.is_none(), "the animation cleared");
        assert_eq!(
            goal(&w, f[0]),
            Some((MOVE_TO_LOCATION, Vec3::new(-1.5, -1.0, 0.0), true))
        );
        // The controlled creature waiting (the scripts' AI_SetPartyAllowedToAttack Wait) and a Wait queued behind:
        // a click's move clears both and is the only command left.
        for _ in 0..2 {
            w.add_command(
                hero,
                CommandData {
                    kind: crate::game::commands::WAIT,
                    floats: vec![1.0],
                    ..CommandData::default()
                },
            );
        }
        w.start_next(hero, None);
        set_selection(&mut w, hero, false);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 30.0, 0.0), true, None);
        let o = w.get(hero).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.commands.len(), 1);
        assert_eq!(o.commands[0].kind, MOVE_TO_LOCATION);
        // A static command stays.
        w.get_mut(hero).unwrap().commands.clear();
        w.add_command(
            hero,
            CommandData {
                kind: crate::game::commands::WAIT,
                is_static: true,
                ..CommandData::default()
            },
        );
        w.party_state.follow.last_order = None;
        group_move(&mut commands(&mut w), Vec3::new(5.0, 30.0, 0.0), true, None);
        let kinds: Vec<i32> = w.get(hero).unwrap().commands.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, vec![crate::game::commands::WAIT, MOVE_TO_LOCATION]);
    }

    #[test]
    fn far_behind_it_jumps_to_its_arrival_slot() {
        let (mut w, f) = party(1, Vec3::new(0.0, -80.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        w.get_mut(hero).unwrap().set_facing(30.0);
        let wait = CommandData {
            kind: crate::game::commands::WAIT,
            ..CommandData::default()
        };
        w.add_command(f[0], wait);
        w.start_next(f[0], None);
        follow(&mut w, 0.6);
        let o = w.get(f[0]).unwrap();
        assert!(o.current.is_none());
        assert!((o.facing() - 30.0).abs() < 1e-3);
        let c = o.commands.front().unwrap();
        assert_eq!(c.kind, JUMP_TO_LOCATION);
        assert!(
            c.flag(0),
            "the jump asks its safe spot reachable (QueueJumpToLocation's flag)"
        );
        let expected = would_be(&w, hero, 0, true, None).unwrap();
        assert!(near(c.location.unwrap().position, expected));
    }

    /// `PartyFollow::Update` (0x00760DC0) asks `ForScript_GetFollowPartyLeader` (0x00632A80) of each member: the hero is in the
    /// pool with an entry, so with another member controlled its cleared flag keeps it where it is, and set it follows.
    #[test]
    fn get_follow_party_leader_0x00632a80_the_follow_update_reads_the_heros_flag() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(0.0, -20.0, 0.0);
        w.get_mut(f[0]).unwrap().creature.perception.insert(hero);
        set_selection(&mut w, f[0], false);
        assert_eq!(controlled(&w), f[0]);
        crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, hero, false);
        follow_update(&mut commands(&mut w), None);
        assert_eq!(goal(&w, hero), None);
        crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, hero, true);
        follow_update(&mut commands(&mut w), None);
        assert!(goal(&w, hero).is_some());
    }

    /// `PartyFollow::Update` (0x00760DC0): an active member whose flag a script cleared (SetFollowPartyLeader 0x00632A20)
    /// is not sent to its slot; set again, it is.
    #[test]
    fn get_follow_party_leader_0x00632a80_the_follow_update_leaves_a_member_with_it_cleared() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, f[0], false);
        follow_update(&mut commands(&mut w), None);
        assert_eq!(goal(&w, f[0]), None);
        crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, f[0], true);
        follow_update(&mut commands(&mut w), None);
        assert!(goal(&w, f[0]).is_some());
    }

    #[test]
    fn what_stops_the_follow() {
        let far = Vec3::new(0.0, -20.0, 0.0);
        // The follow flag off; HoldPositions; a conversation (mode 4).
        let (mut w, f) = party(1, far);
        crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, f[0], false);
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]), None);
        let (mut w, f) = party(1, far);
        w.party_state.hold = true;
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]), None);
        let (mut w, f) = party(1, far);
        w.game_mode_controller.set_mode_for_test(GameMode::Dialog);
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]), None);
        // Fighting (combat state), or on a player's order, it is left alone while perceived.
        let (mut w, f) = party(1, far);
        w.get_mut(f[0])
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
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
        assert_eq!(goal(&w, f[0]).unwrap().1, Vec3::ZERO);
        // A script's move under way is retargeted.
        let (mut w, f) = party(1, far);
        order.set_flag(FLAG_PLAYER, false);
        w.add_command(f[0], order);
        w.start_next(f[0], None);
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]).unwrap().1, Vec3::new(-1.5, -1.0, 0.0));
        // Out of perception and fighting: not jumped either.
        let (mut w, f) = party(1, Vec3::new(0.0, -80.0, 0.0));
        w.get_mut(w.hero()).unwrap().creature.perception.forget_all();
        w.get_mut(f[0])
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]), None);
    }

    /// `SlotOffsetLocation` (0x00A38A40): a direction along +y is bearing 0, the identity turn: the offset is added as it
    /// stands, x to the right (+x), y ahead (+y).
    #[test]
    fn slot_offset_location_0x00a38a40_along_y_adds_the_offset_as_it_stands() {
        let at = Vec3::new(10.0, 20.0, 3.0);
        let spot = slot_offset_location((1.5, -1.0), at, Vec3::new(0.0, 1.0, 0.0));
        assert!(near(spot, Vec3::new(11.5, 19.0, 3.0)), "{spot:?}");
    }

    /// `SlotOffsetLocation` (0x00A38A9B-0x00A38AB6): the offset turned by the direction's bearing: along +x an offset (x, y)
    /// lands at (y, -x), along -y at (-x, -y).
    #[test]
    fn slot_offset_location_0x00a38a40_turns_the_offset_by_the_bearing() {
        let at = Vec3::new(10.0, 20.0, 0.0);
        let (x, y) = (1.5, -1.0);
        let east = slot_offset_location((x, y), at, Vec3::new(1.0, 0.0, 0.0));
        assert!(near(east, Vec3::new(10.0 + y, 20.0 - x, 0.0)), "{east:?}");
        let south = slot_offset_location((x, y), at, Vec3::new(0.0, -1.0, 0.0));
        assert!(near(south, Vec3::new(10.0 - x, 20.0 - y, 0.0)), "{south:?}");
    }

    /// `SlotOffsetLocation` (`Vector3::ToAngle` 0x004EE570, atan2(-x, y)): only the direction's bearing counts, not its length
    /// nor its z.
    #[test]
    fn slot_offset_location_0x00a38a40_takes_the_bearing_alone() {
        let at = Vec3::new(10.0, 20.0, 0.0);
        let unit = slot_offset_location((1.5, -1.0), at, Vec3::new(1.0, 0.0, 0.0));
        for dir in [
            Vec3::new(5.0, 0.0, 0.0),
            Vec3::new(0.2, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 3.0),
        ] {
            let spot = slot_offset_location((1.5, -1.0), at, dir);
            assert!(near(spot, unit), "{dir:?}: {spot:?}");
        }
    }

    /// `SlotOffsetLocation` (0x00451A30 at 0x00A38A85, `_CIsqrt` at 0x00A38AF6): the offset is turned as a unit vector and
    /// scaled back by its length, so at any bearing the spot is that far from the point on the ground.
    #[test]
    fn slot_offset_location_0x00a38a40_keeps_the_offsets_length() {
        let at = Vec3::new(10.0, 20.0, 0.0);
        let (x, y) = (3.0, -4.0);
        for dir in [
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(-2.0, 0.5, 0.0),
            Vec3::new(0.3, -0.7, 0.0),
        ] {
            let spot = slot_offset_location((x, y), at, dir);
            let d = (spot.x - at.x).hypot(spot.y - at.y);
            assert!((d - 5.0).abs() < 1e-4, "{dir:?}: {d}");
        }
    }

    /// `SlotOffsetLocation` (0x00A38A65, 0x00A38B35): a yaw-only turn of an offset with no height: the spot keeps the point's
    /// z, whatever the direction's tilt.
    #[test]
    fn slot_offset_location_0x00a38a40_keeps_the_points_z() {
        let at = Vec3::new(10.0, 20.0, 7.0);
        let spot = slot_offset_location((1.5, -1.0), at, Vec3::new(0.0, 1.0, 5.0));
        assert_eq!(spot.z, 7.0);
    }

    /// `WouldBeLocation` (0x00760810) hands SlotOffsetLocation the leader's movement direction (+0xAB0) once it is 0.99 long or
    /// more; only its bearing turns the slot, so a direction a little short of a unit places the slot as a unit one does.
    #[test]
    fn would_be_0x00760810_turns_the_slot_by_a_short_directions_bearing_alone() {
        let (mut w, _) = party(1, Vec3::ZERO);
        let hero = w.hero();
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: Vec3::new(0.0, 20.0, 0.0),
                direction: Vec2::new(0.0, 0.995),
            },
        );
        let spot = would_be(&w, hero, 0, false, None).unwrap();
        assert!(near(spot, Vec3::new(WALKING[0].0, WALKING[0].1, 0.0)), "{spot:?}");
    }

    /// A move to a location, not the player's, to the origin.
    fn script_move() -> CommandData {
        CommandData {
            kind: MOVE_TO_LOCATION,
            ints: vec![0, 0],
            location: Some(Location::default()),
            ..CommandData::default()
        }
    }

    /// `PartyFollow::Update` (0x00760E05, 0x00760E19): with the controlled creature dead nothing happens, the catch-up reset
    /// (0x00760E2E) neither.
    #[test]
    fn follow_update_0x00760dc0_does_nothing_for_a_dead_leader() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.set_dead_for_test(hero, true);
        w.party_state.catch_up.insert(f[0], 2.0);
        follow_update(&mut commands(&mut w), None);
        assert_eq!(w.party_state.catch_up.get(&f[0]), Some(&2.0));
        assert_eq!(goal(&w, f[0]), None);
    }

    /// `PartyFollow::Update` (0x00760E61-0x00760F53): the active party in order, then the non-party followers, each on the
    /// slot it counts from the controlled creature, which itself is given nothing.
    #[test]
    fn follow_update_0x00760dc0_orders_the_party_then_the_non_party_followers_but_not_the_leader() {
        let (mut w, f) = party(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let mouse = w.add(ObjectType::Creature, "mouse", "", area, Vec3::new(0.0, -20.0, 0.0));
        w.get_mut(hero).unwrap().creature.perception.insert(mouse);
        crate::game::party::membership::add_non_party_follower(&mut w, mouse);
        follow_update(&mut commands(&mut w), None);
        let spot = |s: usize| Vec3::new(WALKING[s].0, WALKING[s].1, 0.0);
        assert_eq!(goal(&w, f[0]).map(|g| g.1), Some(spot(0)));
        assert_eq!(goal(&w, f[1]).map(|g| g.1), Some(spot(1)));
        assert_eq!(goal(&w, mouse).map(|g| g.1), Some(spot(2)));
        assert_eq!(goal(&w, hero), None);
    }

    /// `PartyFollow::Update` (0x00760FB5 `CMP EDI, 0xB / JGE`): slot 10 follows, slot 11 and past get nothing.
    #[test]
    fn follow_update_0x00760dc0_gives_slot_11_and_past_nothing() {
        let (mut w, _) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        // The party is the hero and one: the j-th non-party follower's slot is 1 + j.
        let mice: Vec<u32> = (0..SLOTS)
            .map(|j| {
                let m = w.add(
                    ObjectType::Creature,
                    &format!("m{j}"),
                    "",
                    area,
                    Vec3::new(0.0, -20.0, 0.0),
                );
                w.get_mut(hero).unwrap().creature.perception.insert(m);
                crate::game::party::membership::add_non_party_follower(&mut w, m);
                m
            })
            .collect();
        assert_eq!(slot_of(&w, mice[SLOTS - 2], hero), Some(SLOTS - 1));
        assert_eq!(slot_of(&w, mice[SLOTS - 1], hero), Some(SLOTS));
        follow_update(&mut commands(&mut w), None);
        assert_eq!(goal(&w, mice[SLOTS - 2]).map(|g| g.0), Some(MOVE_TO_LOCATION));
        assert_eq!(goal(&w, mice[SLOTS - 1]), None);
    }

    /// `PartyFollow::Update` (0x00761004 `FCOMP [0x00ADDC94]`, `TEST AH, 0x41`): a follower exactly 1 m from its slot gets
    /// nothing; one a little farther is sent.
    #[test]
    fn follow_update_0x00760dc0_leaves_a_follower_exactly_1_m_from_its_slot() {
        let at = |y: f32| {
            // The leader walks along +y to (0, 20): slot 0 is at (-1.5, -1).
            let (mut w, f) = party(1, Vec3::new(-1.5, y, 0.0));
            let hero = w.hero();
            w.party_state.motion.insert(
                hero,
                Motion {
                    destination: Vec3::new(0.0, 20.0, 0.0),
                    direction: Vec2::new(0.0, 1.0),
                },
            );
            follow_update(&mut commands(&mut w), None);
            goal(&w, f[0]).map(|g| g.0)
        };
        assert_eq!(at(-1.0 - NEAR), None);
        assert_eq!(at(-1.0 - NEAR - 0.01), Some(MOVE_TO_LOCATION));
    }

    /// `PartyFollow::Update` (0x00761055-0x0076109C): a perceived follower's move under way is retargeted in place: the same
    /// command to the slot, flag 3 (search afresh) and the run set, the player's flag cleared, nothing queued.
    #[test]
    fn follow_update_0x00760dc0_retargets_a_move_under_way_in_place() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        w.add_command(f[0], script_move());
        w.start_next(f[0], None);
        let id = w.get(f[0]).unwrap().current.as_ref().unwrap().id;
        follow_update(&mut commands(&mut w), None);
        let o = w.get(f[0]).unwrap();
        let c = o.current.as_ref().unwrap();
        assert_eq!(c.id, id);
        assert_eq!(c.location.unwrap().position, Vec3::new(WALKING[0].0, WALKING[0].1, 0.0));
        assert!(c.flag(FLAG_REGOAL) && c.flag(FLAG_RUN) && !c.flag(FLAG_PLAYER));
        assert!(o.commands.is_empty());
    }

    /// `PartyFollow::Update` (0x00761042-0x0076109C): the retarget writes vectors and flags, no int: the move's start delay
    /// is kept.
    #[test]
    fn follow_update_0x00760dc0_retarget_keeps_the_moves_start_delay() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let mut walk = script_move();
        walk.ints = vec![0, 0, 300];
        walk.floats = vec![0.5];
        w.add_command(f[0], walk);
        w.start_next(f[0], None);
        follow_update(&mut commands(&mut w), None);
        let c = w.get(f[0]).unwrap().current.clone().unwrap();
        assert_eq!(c.location.unwrap().position, Vec3::new(WALKING[0].0, WALKING[0].1, 0.0));
        assert_eq!(c.ints[MOVE_DELAY], 300);
        assert_eq!(c.floats, vec![0.5]);
    }

    /// A follower far behind a perceiving leader whose current move's walk is done, waiting for its step's end.
    fn with_a_finished_move() -> (World, u32, u64) {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        w.add_command(f[0], script_move());
        w.start_next(f[0], None);
        w.complete(f[0], crate::game::commands::SUCCESSFUL);
        assert!(w.finished(f[0]));
        let id = w.get(f[0]).unwrap().current.as_ref().unwrap().id;
        (w, f[0], id)
    }

    /// `PartyFollow::Update` (0x0076104B `CMP [ECX+8], 0` / `JZ 0x00761138`): a current move with no sub-action left is
    /// neither retargeted nor replaced.
    #[test]
    fn follow_update_0x00760dc0_leaves_a_finished_move_alone() {
        let (mut w, follower, id) = with_a_finished_move();
        follow_update(&mut commands(&mut w), None);
        let o = w.get(follower).unwrap();
        let c = o.current.as_ref().unwrap();
        assert_eq!(c.id, id);
        assert_eq!(c.location.unwrap().position, Vec3::ZERO);
        assert!(!c.flag(FLAG_REGOAL));
        assert!(o.commands.is_empty());
    }

    /// `PartyFollow::Update` (0x00761031, before the type test at 0x00761038): `SetCatchUp` is called for every perceived
    /// follower to be sent, one whose move is finished too: 20 m from the leader and off the screen it gets its catch-up.
    #[test]
    fn follow_update_0x00760dc0_sets_the_catch_up_before_the_commands_tests() {
        let (mut w, follower, _) = with_a_finished_move();
        follow_update(&mut commands(&mut w), None);
        assert_eq!(
            w.party_state.catch_up.get(&follower),
            Some(&((20.0 - CATCH_UP_FROM) / CATCH_UP_PER))
        );
    }

    /// `PartyFollow::Update` (0x00761038-0x00761040): the type test is `GetCurrentCommandType`'s (0x0073C600), which reads
    /// the command begun (`[+0x2DC]`), not the queue (+0x2CC). A move queued and not yet begun is no move under way: the
    /// follower goes the other way (0x007610A4), a new follow move in its place.
    #[test]
    fn follow_update_0x00760dc0_replaces_a_queued_move_not_yet_begun() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        w.add_command(f[0], script_move());
        let id = w.get(f[0]).unwrap().commands[0].id;
        follow_update(&mut commands(&mut w), None);
        let o = w.get(f[0]).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.commands.len(), 1);
        let c = &o.commands[0];
        assert_ne!(c.id, id);
        assert_eq!(c.location.unwrap().position, Vec3::new(WALKING[0].0, WALKING[0].1, 0.0));
        assert!(c.flag(crate::ai::in_way::FLAG_FOLLOW));
    }

    /// A follower far behind a perceiving leader, playing an animation, with a static wait numbered `number` queued behind
    /// it; the kinds of its queue after one plan.
    fn queue_after_a_plan_with_a_static_wait_numbered(number: u64) -> Vec<i32> {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let o = w.get_mut(f[0]).unwrap();
        o.current = Some(CommandData {
            id: 7,
            kind: PLAY_ANIMATION,
            ..CommandData::default()
        });
        o.commands.push_back(CommandData {
            id: number,
            kind: crate::game::commands::WAIT,
            is_static: true,
            ..CommandData::default()
        });
        follow_update(&mut commands(&mut w), None);
        let o = w.get(f[0]).unwrap();
        assert!(o.current.is_none(), "the new move's hard clear ends the animation");
        o.commands.iter().map(|c| c.kind).collect()
    }

    /// `PartyFollow::Update` (0x007610A4 `PUSH 0x14`, CALL 0x0073C9E0 at 0x007610A8): `ForScript_RemoveCommand` compares its
    /// argument with a command's sequence number (the word +0, 0x0073CA36), so before the new move the follower's command
    /// numbered 20 goes, here a static wait the move's own clear would keep; one numbered otherwise stays.
    #[test]
    fn follow_update_0x00760dc0_removes_the_command_numbered_20_before_the_new_move() {
        assert_eq!(
            queue_after_a_plan_with_a_static_wait_numbered(FOLLOW_REMOVED_COMMAND),
            vec![MOVE_TO_LOCATION]
        );
        assert_eq!(
            queue_after_a_plan_with_a_static_wait_numbered(21),
            vec![crate::game::commands::WAIT, MOVE_TO_LOCATION]
        );
    }

    /// `PartyFollow::Update` (0x00760F7A-0x00760F97): a follower whose follow flag is off gets nothing, and with the party
    /// holding position nobody does.
    #[test]
    fn follow_update_0x00760dc0_gives_nothing_with_the_follow_flag_off_or_the_party_holding() {
        let (mut w, f) = party(2, Vec3::new(0.0, -20.0, 0.0));
        crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, f[0], false);
        follow_update(&mut commands(&mut w), None);
        assert_eq!(goal(&w, f[0]), None);
        assert_eq!(goal(&w, f[1]).map(|g| g.0), Some(MOVE_TO_LOCATION));
        let (mut w, f) = party(2, Vec3::new(0.0, -20.0, 0.0));
        w.party_state.hold = true;
        follow_update(&mut commands(&mut w), None);
        assert_eq!((goal(&w, f[0]), goal(&w, f[1])), (None, None));
    }

    /// `PartyFollow::Update` (0x00760FA8-0x00760FAF): a follower `ShouldMove` refuses, here one fighting in the leader's
    /// sight, gets nothing; its fellow is sent.
    #[test]
    fn follow_update_0x00760dc0_gives_nothing_to_a_follower_that_should_not_move() {
        let (mut w, f) = party(2, Vec3::new(0.0, -20.0, 0.0));
        w.get_mut(f[0])
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        let hero = w.hero();
        assert!(!should_move(&commands(&mut w), f[0], hero, 0));
        follow_update(&mut commands(&mut w), None);
        assert_eq!(goal(&w, f[0]), None);
        assert_eq!(goal(&w, f[1]).map(|g| g.0), Some(MOVE_TO_LOCATION));
    }

    /// `PartyFollow::Update` (0x007610D7-0x00761133): a follower the leader does not perceive has its commands cleared hard
    /// (`ForScript_ClearAllCommands(1, 0)`: the one under way ended, a static one kept), is turned to the leader's
    /// orientation and is queued, in front, a jump to its arrival slot in the leader's area asking a reachable place; its
    /// catch-up is not set.
    #[test]
    fn follow_update_0x00760dc0_jumps_a_follower_out_of_perception_to_its_arrival_slot() {
        let (mut w, f) = party(1, Vec3::new(0.0, -80.0, 0.0));
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        w.get_mut(hero).unwrap().set_facing(30.0);
        let wait = |is_static| CommandData {
            kind: crate::game::commands::WAIT,
            is_static,
            ..CommandData::default()
        };
        w.add_command(f[0], wait(false));
        w.start_next(f[0], None);
        w.add_command(f[0], wait(false));
        w.add_command(f[0], wait(true));
        follow_update(&mut commands(&mut w), None);
        let leader_orientation = w.get(hero).unwrap().orientation;
        let o = w.get(f[0]).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.orientation, leader_orientation.normalized());
        let kinds: Vec<i32> = o.commands.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, vec![JUMP_TO_LOCATION, crate::game::commands::WAIT]);
        assert!(o.commands[1].is_static);
        let jump = &o.commands[0];
        assert!(jump.flag(0) && !jump.is_static && !jump.player_issued);
        let at = jump.location.unwrap();
        assert_eq!(at.area, area);
        assert!(near(at.position, would_be(&w, hero, 0, true, None).unwrap()));
        assert_eq!(w.party_state.catch_up.get(&f[0]), None);
    }

    /// `PartyFollow::Update` (0x007610A4-0x007610D0): an idle perceived follower is given a new move to its slot by
    /// `QueueMoveToLocation`: running, distance 1e-6 (0x00B1CE64), not the player's, the follow's flag 12 set.
    #[test]
    fn follow_update_0x00760dc0_queues_a_running_follow_move_for_an_idle_follower() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        follow_update(&mut commands(&mut w), None);
        let o = w.get(f[0]).unwrap();
        let c = o.current.as_ref().or(o.commands.front()).unwrap();
        assert_eq!(c.kind, MOVE_TO_LOCATION);
        assert_eq!(c.location.unwrap().position, Vec3::new(WALKING[0].0, WALKING[0].1, 0.0));
        assert_eq!(c.floats[0], FOLLOW_MOVE_DISTANCE);
        assert!(c.flag(FLAG_RUN) && !c.flag(FLAG_PLAYER) && c.flag(crate::ai::in_way::FLAG_FOLLOW));
        assert!(!c.player_issued);
    }

    #[test]
    fn a_non_party_follower_follows_after_the_party() {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let mouse = w.add(
            ObjectType::Creature,
            "mouse",
            "",
            w.get(f[0]).unwrap().area,
            Vec3::new(0.0, -20.0, 0.0),
        );
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perception.insert(mouse);
        crate::game::party::membership::add_non_party_follower(&mut w, mouse);
        // SetFollowPartyLeader can't stop it: it has no follower entry.
        crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, mouse, false);
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, mouse).unwrap().1, Vec3::new(1.5, -1.0, 0.0));
    }

    #[test]
    fn a_group_move_and_the_conversation_end() {
        let (mut w, f) = party(2, Vec3::new(0.0, -100.0, 0.0));
        let hero = w.hero();
        // Only the controlled creature is selected: one order, the player's.
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        let c = w.get(hero).unwrap().commands.front().unwrap().clone();
        assert!(c.flag(FLAG_PLAYER) && c.flag(FLAG_RUN) && c.ints[0] == 1);
        assert_eq!(goal(&w, f[0]), None);
        // The same point again within a second: nothing; another, all selected: each to its slot
        // about it, 300 ms more apart each.
        crate::game::party::selection::select_all(&mut w);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), false, None);
        assert_eq!(goal(&w, f[1]), None);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 12.0, 0.0), false, None);
        assert_eq!(
            goal(&w, f[1]),
            Some((MOVE_TO_LOCATION, Vec3::new(1.5, 11.0, 0.0), false))
        );
        let delay = |w: &World, o: u32| w.get(o).unwrap().commands.front().unwrap().ints[MOVE_DELAY];
        assert_eq!((delay(&w, f[0]), delay(&w, f[1])), (300, 600));
        // The conversation's end puts those past 60 m on their slots.
        party_after_conversation(&mut w, None, &|_, _, _| true, &|_, _, _| true);
        assert!(near(w.get(f[0]).unwrap().position, Vec3::new(-1.5, -1.0, 0.0)));
        assert!(w.placed.contains(&f[0]));
    }

    #[test]
    fn a_group_move_s_delays() {
        let (mut w, f) = party(2, Vec3::new(0.0, 2.0, 0.0));
        let hero = w.hero();
        crate::game::party::selection::select_all(&mut w);
        // The members nearer the point than the controlled creature: 300 ms more each; in a fight
        // a fifth of it.
        w.get_mut(hero)
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        let delay = |w: &World, o: u32| w.get(o).unwrap().commands.front().unwrap().ints[MOVE_DELAY];
        assert_eq!((delay(&w, f[0]), delay(&w, f[1])), (120, 180));
        // A point within 0.1 m of the controlled creature's walk's goal (its path's end, B+0x30): nothing new.
        w.now = 5.0;
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: Vec3::new(0.0, 10.0, 0.0),
                direction: Vec2::new(0.0, 1.0),
            },
        );
        w.get_mut(f[0]).unwrap().commands.clear();
        group_move(&mut commands(&mut w), Vec3::new(0.05, 10.0, 0.0), true, None);
        assert_eq!(goal(&w, f[0]), None);
    }

    /// A world from [`party`] with the hero's orientation along +y, all selected and the sides free to swap.
    fn group(n: usize, at: Vec3) -> (World, Vec<u32>) {
        let (mut w, f) = party(n, at);
        let hero = w.hero();
        w.get_mut(hero).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
        w.party_state.follow.since_flip = 1.0;
        crate::game::party::selection::select_all(&mut w);
        (w, f)
    }

    fn delay_of(w: &World, o: u32) -> Option<i32> {
        w.get(o).unwrap().commands.front().map(|c| c.ints[MOVE_DELAY])
    }

    /// `CCParty::MoveGroupTo` 0x00638A86: the controlled creature goes to the point itself, the player's order, at once, run
    /// as asked (MoveToLocation(point, run, 0.0, 1, 0)).
    #[test]
    fn move_group_to_0x006389f0_sends_the_controlled_creature_to_the_point_at_once() {
        let (mut w, _) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let point = Vec3::new(4.0, 10.0, 0.0);
        group_move(&mut commands(&mut w), point, false, None);
        let c = w.get(hero).unwrap().commands.front().unwrap().clone();
        assert_eq!(c.location.unwrap().position, point);
        assert!(c.flag(FLAG_PLAYER));
        assert!(!c.flag(FLAG_RUN));
        assert_eq!(c.ints[MOVE_DELAY], 0);
    }

    /// `CCParty::MoveGroupTo` 0x00638B0D (`TEST AH, 0x41`): the sides swap only for a way strictly behind the controlled
    /// creature; a point at a right angle to its orientation (a dot of 0) swaps nothing.
    #[test]
    fn move_group_to_0x006389f0_swaps_nothing_for_a_point_at_a_right_angle() {
        let (mut w, _) = group(1, Vec3::new(0.0, -20.0, 0.0));
        group_move(&mut commands(&mut w), Vec3::new(5.0, 0.0, 0.0), true, None);
        assert!(!w.party_state.follow.swapped);
    }

    /// `CCParty::MoveGroupTo` 0x00638C83 (SlotLocation, arrival 0): a mover's spot is its walking slot about the point, turned
    /// by the way from the controlled creature to the point, on the point's z: going east (+x) slot 0's left (-1.5, -1.0)
    /// is north of the point and a metre short of it.
    #[test]
    fn move_group_to_0x006389f0_turns_the_slots_by_the_way_to_the_point() {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        group_move(&mut commands(&mut w), Vec3::new(10.0, 0.0, 2.0), true, None);
        assert!(!w.party_state.follow.swapped);
        let (kind, spot, _) = goal(&w, f[0]).unwrap();
        assert_eq!(kind, MOVE_TO_LOCATION);
        assert!(near(spot, Vec3::new(9.0, 1.5, 2.0)), "{spot:?}");
        // MoveToLocation(spot, run, 0.0, 1, delay) at 0x00638CCE: the player's order, run as asked, distance 0.
        let c = w.get(f[0]).unwrap().commands.front().unwrap().clone();
        assert!(c.flag(FLAG_PLAYER) && c.flag(FLAG_RUN));
        assert_eq!(c.floats.first(), Some(&0.0));
    }

    /// `CCParty::MoveGroupTo` 0x00638B25 then 0x00638C83: a point behind the controlled creature swaps the sides first, and
    /// the slots are read with the sides swapped (slot 0 takes slot 1's right, `SlotLocation` 0x007605E2).
    #[test]
    fn move_group_to_0x006389f0_places_the_slots_on_the_sides_after_the_swap() {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        group_move(&mut commands(&mut w), Vec3::new(0.0, -10.0, 0.0), true, None);
        assert!(w.party_state.follow.swapped);
        // Going south, slot 1's (1.5, -1.0) is to the west and a metre short (north) of the point.
        let (_, spot, _) = goal(&w, f[0]).unwrap();
        assert!(near(spot, Vec3::new(-1.5, -9.0, 0.0)), "{spot:?}");
    }

    /// `CCParty::MoveGroupTo` 0x00638BD5 (`FCOMPP / TEST AH, 0x41`): the extra 300 ms only for the controlled creature strictly
    /// farther from the point than the movers' last; at the same distance none.
    #[test]
    fn move_group_to_0x006389f0_adds_no_extra_wait_at_the_same_distance() {
        let (mut w, f) = group(1, Vec3::new(0.0, 20.0, 0.0));
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        assert_eq!(delay_of(&w, f[0]), Some(STAGGER_MS));
    }

    /// `CCParty::MoveGroupTo` 0x00638B4B-0x00638BDE: the distances are on the ground (z counted as 0): a controlled creature as far on
    /// the ground as the last mover but far below the point gives no extra either.
    #[test]
    fn move_group_to_0x006389f0_measures_the_extra_wait_on_the_ground() {
        let (mut w, f) = group(1, Vec3::new(0.0, 20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(0.0, 0.0, -50.0);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        assert_eq!(delay_of(&w, f[0]), Some(STAGGER_MS));
    }

    /// `PartyFollow::SlotLocation` as `CCParty::MoveGroupTo` calls it (0x00638C83, leaderPos the point): a slot's spot not
    /// free goes to the free ground the walk grid gives back toward the point; where it gives none the spot stays.
    #[test]
    fn move_group_to_0x006389f0_puts_the_slots_on_free_ground_toward_the_point() {
        let (mut w, f) = group(2, Vec3::new(0.0, -20.0, 0.0));
        let point = Vec3::new(0.0, 10.0, 0.0);
        let asked = std::cell::RefCell::new(Vec::new());
        let ground = |spot: Vec3, toward: Vec3| {
            asked.borrow_mut().push((spot, toward));
            (spot.x < 0.0).then_some(Vec3::new(-0.5, 9.5, 0.0))
        };
        group_move(&mut commands(&mut w), point, true, Some(&ground));
        assert_eq!(goal(&w, f[0]).unwrap().1, Vec3::new(-0.5, 9.5, 0.0));
        let (x, y) = WALKING[1];
        assert!(near(goal(&w, f[1]).unwrap().1, Vec3::new(x, 10.0 + y, 0.0)));
        assert!(asked.borrow().iter().all(|&(_, toward)| toward == point));
        assert_eq!(asked.borrow().len(), 2);
    }

    /// An effect whose flags disable the creature's input: `GetSelectionFiltered(0x81)` leaves it out.
    fn disable_input(w: &mut World, o: u32) {
        w.get_mut(o).unwrap().effects.push(crate::game::effects::EffectData {
            flags: crate::game::effects::FLAG_DISABLE_INPUT,
            ..crate::game::effects::EffectData::default()
        });
    }

    /// `CCParty::MoveGroupTo` 0x00638A53, 0x00638A62: with every selected creature filtered out nobody is ordered, the
    /// controlled creature neither.
    #[test]
    fn move_group_to_0x006389f0_orders_nobody_with_no_mover_left() {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        disable_input(&mut w, hero);
        disable_input(&mut w, f[0]);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        assert!(w.get(hero).unwrap().commands.is_empty());
        assert_eq!(goal(&w, f[0]), None);
    }

    /// `CCParty::MoveGroupTo` 0x00638A86: with a mover left the controlled creature is ordered to the point though the
    /// filter left it out; the count is the filtered list's (one mover: min(0 + 1, 1) x 300).
    #[test]
    fn move_group_to_0x006389f0_orders_the_controlled_creature_though_it_is_filtered_out() {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        disable_input(&mut w, hero);
        let point = Vec3::new(0.0, 10.0, 0.0);
        group_move(&mut commands(&mut w), point, true, None);
        assert_eq!(goal(&w, hero).map(|g| g.1), Some(point));
        assert_eq!(delay_of(&w, f[0]), Some(STAGGER_MS));
    }

    /// `CCParty::MoveGroupTo` 0x00638AD5 (`Vector3::Normalized` 0x00451A30): a way a millimetre long or under, not exactly
    /// none, is (1, 0, 0): a controlled creature looking west has the point behind it (the sides swap) and the slots are
    /// turned east, whatever the way really was (here north).
    #[test]
    fn move_group_to_0x006389f0_takes_a_way_under_a_millimetre_as_east() {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(5.0, 5.0, 0.0);
        w.get_mut(hero).unwrap().orientation = Vec3::new(-1.0, 0.0, 0.0);
        let point = Vec3::new(5.0, 5.0005, 0.0);
        group_move(&mut commands(&mut w), point, true, None);
        assert!(w.party_state.follow.swapped);
        // Going east with the sides swapped, slot 1's (1.5, -1.0) is south of the point and a metre short (west) of it.
        let (_, spot, _) = goal(&w, f[0]).unwrap();
        assert!(near(spot, Vec3::new(point.x - 1.0, point.y - 1.5, 0.0)), "{spot:?}");
    }

    /// `CCParty::MoveGroupTo` 0x00638A9F-0x00638AC0: a point exactly where the controlled creature stands takes its
    /// orientation vector for the way: nothing swaps, and the slots are turned the way it looks (west).
    #[test]
    fn move_group_to_0x006389f0_takes_the_orientation_for_a_point_on_its_own_spot() {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let at = Vec3::new(5.0, 5.0, 0.0);
        w.get_mut(hero).unwrap().position = at;
        w.get_mut(hero).unwrap().orientation = Vec3::new(-1.0, 0.0, 0.0);
        group_move(&mut commands(&mut w), at, true, None);
        assert!(!w.party_state.follow.swapped);
        // Going west, slot 0's (-1.5, -1.0) is south of the point and a metre short (east) of it.
        let (_, spot, _) = goal(&w, f[0]).unwrap();
        assert!(near(spot, Vec3::new(6.0, 3.5, 0.0)), "{spot:?}");
    }

    /// `CCParty::MoveGroupTo` 0x00638C2E: the controlled creature is passed over in the loop: its one order is the point's.
    #[test]
    fn move_group_to_0x006389f0_gives_the_controlled_creature_no_slot_order() {
        let (mut w, _) = group(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let point = Vec3::new(0.0, 10.0, 0.0);
        group_move(&mut commands(&mut w), point, true, None);
        let orders = &w.get(hero).unwrap().commands;
        assert_eq!(orders.len(), 1);
        assert_eq!(orders[0].location.unwrap().position, point);
        assert_eq!(orders[0].ints[MOVE_DELAY], 0);
    }

    /// `CCParty::MoveGroupTo` 0x00638C88-0x00638C94: a mover's start is put off min(slot + 1, movers) x 300 ms: slots 0, 1
    /// and 2 of four movers 300, 600 and 900; slot 2 of two movers 600.
    #[test]
    fn move_group_to_0x006389f0_puts_each_start_off_by_its_slot_up_to_the_movers() {
        let (mut w, f) = group(3, Vec3::new(0.0, -20.0, 0.0));
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        let delays = [f[0], f[1], f[2]].map(|o| delay_of(&w, o));
        assert_eq!(delays, [Some(STAGGER_MS), Some(2 * STAGGER_MS), Some(3 * STAGGER_MS)]);

        let (mut w, f) = group(3, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        crate::game::party::selection::set_selection_list(&mut w, &[hero, f[2]], true);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        assert_eq!(delay_of(&w, f[2]), Some(2 * STAGGER_MS));
        assert_eq!(goal(&w, f[0]), None);
    }

    /// `CCParty::MoveGroupTo` 0x00638BD5-0x00638BDE: the controlled creature strictly farther from the point than the
    /// movers' last puts every start off 300 ms more.
    #[test]
    fn move_group_to_0x006389f0_adds_the_extra_wait_for_a_controlled_creature_farther_off() {
        let (mut w, f) = group(2, Vec3::new(0.0, 9.0, 0.0));
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        assert_eq!(delay_of(&w, f[0]), Some(2 * STAGGER_MS));
        assert_eq!(delay_of(&w, f[1]), Some(3 * STAGGER_MS));
    }

    /// `CCParty::MoveGroupTo` 0x00638BE8 (`IsInCombat` 0x006A2580), 0x00638CA7-0x00638CB7: while the controlled creature's
    /// combat state is 1 each delay is a fifth; a mover's own combat state does not count.
    #[test]
    fn move_group_to_0x006389f0_waits_a_fifth_while_the_controlled_creature_fights() {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        w.get_mut(f[0])
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        assert_eq!(delay_of(&w, f[0]), Some(STAGGER_MS));

        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero)
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        assert_eq!(delay_of(&w, f[0]), Some(STAGGER_MS / 5));
    }

    /// `QueueMoveToLocation`'s arguments with nothing set: walked, no distance, no delay, at the back, override 0 (no clear).
    fn plain_move() -> QueuedMove {
        QueuedMove {
            run: false,
            distance: 0.0,
            player: false,
            delay_ms: 0,
            front: false,
            is_static: false,
            player_issued: false,
            behaviour: 0,
            pushed: false,
            follow: false,
        }
    }

    /// A place 5 m east, facing 90 degrees.
    fn east(w: &World, o: u32) -> Location {
        Location {
            area: w.get(o).unwrap().area,
            position: Vec3::new(5.0, 0.0, 0.0),
            facing: 90.0,
            orientation: None,
        }
    }

    fn queued(w: &World, o: u32) -> Vec<CommandData> {
        w.get(o).unwrap().commands.iter().cloned().collect()
    }

    /// `CCCreature::QueueMoveToLocation` 0x0069EF30 (`0069f000 PUSH 0x14`): a MoveToLocation, to the place given.
    #[test]
    fn queue_move_to_location_0x0069ef30_queues_a_move_to_location() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let spot = east(&w, f[0]);
        queue_move_to_location(&mut commands(&mut w), f[0], spot, plain_move());
        let q = queued(&w, f[0]);
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].kind, MOVE_TO_LOCATION);
        assert_eq!(q[0].location.unwrap().position, Vec3::new(5.0, 0.0, 0.0));
    }

    /// 0x0069EFAC: the place is the data's vector 0 alone, whatever facing it came with: saved with no vector 1, and the
    /// arrival turns nowhere.
    #[test]
    fn queue_move_to_location_0x0069ef30_keeps_the_place_as_vector_0_alone() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let spot = east(&w, f[0]);
        queue_move_to_location(&mut commands(&mut w), f[0], spot, plain_move());
        let c = &queued(&w, f[0])[0];
        assert_eq!(c.to_saved().data.vectors, vec![Vec3::new(5.0, 0.0, 0.0)]);
        assert_eq!(c.location.unwrap().turn(), None);
    }

    /// 0x0069EF8D, 0x0069EF9E, 0x0069EFC8: flag 1 the run, float 0 the distance, the start delay where the host reads it.
    #[test]
    fn queue_move_to_location_0x0069ef30_keeps_the_run_the_distance_and_the_delay() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let spot = east(&w, f[0]);
        let m = QueuedMove {
            run: true,
            distance: 0.5,
            delay_ms: 250,
            ..plain_move()
        };
        queue_move_to_location(&mut commands(&mut w), f[0], spot, m);
        let c = &queued(&w, f[0])[0];
        assert!(c.flag(FLAG_RUN));
        assert_eq!(c.floats.first(), Some(&0.5));
        assert_eq!(c.ints[MOVE_DELAY], 250);
        let (mut w, f) = party(1, Vec3::ZERO);
        let spot = east(&w, f[0]);
        queue_move_to_location(&mut commands(&mut w), f[0], spot, plain_move());
        assert!(!queued(&w, f[0])[0].flag(FLAG_RUN));
    }

    /// 0x0069EFBA, 0x0069EFD6, 0x0069EFE4: flags 6, 9 and 12 are their arguments; no flag other than 1, 6, 9 and 12 is set.
    #[test]
    fn queue_move_to_location_0x0069ef30_sets_flags_6_9_and_12_from_their_arguments() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let spot = east(&w, f[0]);
        let m = QueuedMove {
            player: true,
            pushed: true,
            follow: true,
            ..plain_move()
        };
        queue_move_to_location(&mut commands(&mut w), f[0], spot, m);
        let c = &queued(&w, f[0])[0];
        let set: Vec<usize> = (0..c.flags.len()).filter(|&i| c.flag(i)).collect();
        assert_eq!(
            set,
            vec![
                FLAG_PLAYER,
                crate::ai::in_way::FLAG_PUSHED,
                crate::ai::in_way::FLAG_FOLLOW
            ]
        );
        let (mut w, f) = party(1, Vec3::ZERO);
        let spot = east(&w, f[0]);
        queue_move_to_location(&mut commands(&mut w), f[0], spot, plain_move());
        let c = &queued(&w, f[0])[0];
        assert!((0..c.flags.len()).all(|i| !c.flag(i)));
    }

    /// QueueNewCommand (0x0069F004): front puts the move ahead of what is queued, else behind it; the record keeps static and
    /// player issued, and a player's raises PLAYER_COMMAND_ADDED on the creature.
    #[test]
    fn queue_move_to_location_0x0069ef30_files_it_as_queuenewcommand_is_told() {
        let wait = CommandData {
            kind: crate::game::commands::WAIT,
            ..CommandData::default()
        };
        let (mut w, f) = party(1, Vec3::ZERO);
        w.add_command(f[0], wait.clone());
        let spot = east(&w, f[0]);
        let m = QueuedMove {
            front: true,
            is_static: true,
            player_issued: true,
            ..plain_move()
        };
        queue_move_to_location(&mut commands(&mut w), f[0], spot, m);
        let q = queued(&w, f[0]);
        assert_eq!(
            q.iter().map(|c| c.kind).collect::<Vec<_>>(),
            vec![MOVE_TO_LOCATION, crate::game::commands::WAIT]
        );
        assert!(q[0].is_static && q[0].player_issued);
        let raised: Vec<(u32, i32)> = std::iter::from_fn(|| w.next_given())
            .map(|q| (q.event.target, q.event.kind))
            .collect();
        assert!(raised.contains(&(f[0], crate::game::commands::PLAYER_COMMAND_ADDED)));
        // At the back, not the player's: no event.
        let (mut w, f) = party(1, Vec3::ZERO);
        w.add_command(f[0], wait);
        let spot = east(&w, f[0]);
        queue_move_to_location(&mut commands(&mut w), f[0], spot, plain_move());
        let q = queued(&w, f[0]);
        assert_eq!(
            q.iter().map(|c| c.kind).collect::<Vec<_>>(),
            vec![crate::game::commands::WAIT, MOVE_TO_LOCATION]
        );
        assert!(!q[1].is_static && !q[1].player_issued);
        assert!(
            !std::iter::from_fn(|| w.next_given()).any(|q| q.event.kind == crate::game::commands::PLAYER_COMMAND_ADDED)
        );
    }

    /// QueueCommand (0x0073CD10) through QueueNewCommand: override -1 takes commands.gda's row 20 (a hard clear), so a queued
    /// non-static command is dropped and a static one stays; an override given (the push's 2) is applied with no table.
    #[test]
    fn queue_move_to_location_0x0069ef30_clears_by_its_override() {
        let wait = |is_static| CommandData {
            kind: crate::game::commands::WAIT,
            is_static,
            ..CommandData::default()
        };
        let (mut w, f) = party(1, Vec3::ZERO);
        w.add_command(f[0], wait(false));
        w.add_command(f[0], wait(true));
        let spot = east(&w, f[0]);
        let m = QueuedMove {
            behaviour: -1,
            ..plain_move()
        };
        queue_move_to_location(&mut commands(&mut w), f[0], spot, m);
        let q = queued(&w, f[0]);
        assert_eq!(
            q.iter().map(|c| (c.kind, c.is_static)).collect::<Vec<_>>(),
            vec![(crate::game::commands::WAIT, true), (MOVE_TO_LOCATION, false)]
        );
        let (mut w, f) = party(1, Vec3::ZERO);
        w.add_command(f[0], wait(false));
        let spot = east(&w, f[0]);
        let m = QueuedMove {
            behaviour: 2,
            front: true,
            ..plain_move()
        };
        queue_move_to_location(&mut Functions::new(&mut w), f[0], spot, m);
        assert_eq!(
            queued(&w, f[0]).iter().map(|c| c.kind).collect::<Vec<_>>(),
            vec![MOVE_TO_LOCATION]
        );
    }

    /// The callers' arguments: the click's move (0x006AE063-0x006AE08B) is the player's, flag 6 set, distance 0, flag 12
    /// clear; the follow's (0x007610AD-0x007610D0) runs with distance 1e-6 (0x00B1CE64), flag 6 clear and flag 12 set, not the
    /// player's. Both at the back with commands.gda's row.
    #[test]
    fn queue_move_to_location_0x0069ef30_takes_the_clicks_and_the_follows_arguments() {
        let (mut w, f) = party(2, Vec3::ZERO);
        let spot = east(&w, f[0]);
        issue_move(&mut commands(&mut w), f[0], spot, true, true, 300);
        issue_move(&mut commands(&mut w), f[1], spot, true, false, 0);
        let click = &queued(&w, f[0])[0];
        assert!(click.player_issued && click.flag(FLAG_PLAYER) && !click.flag(crate::ai::in_way::FLAG_FOLLOW));
        assert_eq!((click.floats.first(), click.ints[MOVE_DELAY]), (Some(&0.0), 300));
        let follow = &queued(&w, f[1])[0];
        assert!(!follow.player_issued && !follow.flag(FLAG_PLAYER) && follow.flag(crate::ai::in_way::FLAG_FOLLOW));
        assert!(follow.flag(FLAG_RUN) && !follow.flag(crate::ai::in_way::FLAG_PUSHED));
        assert_eq!(follow.floats.first(), Some(&FOLLOW_MOVE_DISTANCE));
    }

    /// A follower whose current command is the follow's move to (1, 1): walked, distance 1e-6, start delay 300, not the
    /// player's, flags 3 and 6 clear. Every event raised so far taken off.
    fn following(w: &mut World, o: u32) -> u64 {
        let area = w.get(o).unwrap().area;
        let mut c = CommandData {
            kind: MOVE_TO_LOCATION,
            ints: vec![0, 0, 300],
            floats: vec![FOLLOW_MOVE_DISTANCE],
            location: Some(Location {
                area,
                position: Vec3::new(1.0, 1.0, 0.0),
                facing: 0.0,
                orientation: None,
            }),
            ..CommandData::default()
        };
        c.set_flag(crate::ai::in_way::FLAG_FOLLOW, true);
        w.add_command(o, c);
        w.start_next(o, None);
        while w.next_given().is_some() {}
        w.get(o).unwrap().current.as_ref().unwrap().id
    }

    /// The click's call as `MoveGroupTo` (0x006389F0) makes it: distance 0, playerIssued 1.
    fn click(w: &mut World, o: u32, spot: Location, run: bool, delay_ms: i32) {
        issue_move(&mut commands(w), o, spot, run, true, delay_ms);
    }

    fn current(w: &World, o: u32) -> CommandData {
        w.get(o).unwrap().current.clone().unwrap()
    }

    /// 0x006ADF84: a current move to a location is retargeted in place: the same command stays current, nothing is queued,
    /// and no event is raised (no COMMAND_COMPLETE for it, no PLAYER_COMMAND_ADDED).
    #[test]
    fn move_to_location_0x006adf70_retargets_a_current_move_in_place() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let id = following(&mut w, f[0]);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, true, 0);
        assert_eq!(current(&w, f[0]).id, id);
        assert_eq!(current(&w, f[0]).kind, MOVE_TO_LOCATION);
        assert!(queued(&w, f[0]).is_empty());
        assert!(w.next_given().is_none());
    }

    /// 0x006AE00C, 0x006AE048: the retargeted move's goal is the new point.
    #[test]
    fn move_to_location_0x006adf70_gives_the_move_the_new_point() {
        let (mut w, f) = party(1, Vec3::ZERO);
        following(&mut w, f[0]);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, true, 0);
        assert_eq!(
            current(&w, f[0]).location.map(|l| l.position),
            Some(Vec3::new(5.0, 0.0, 0.0))
        );
    }

    /// 0x006ADF95: the command is made the player's (+0x10 = 1), though the follow's was not.
    #[test]
    fn move_to_location_0x006adf70_makes_the_retargeted_command_the_players() {
        let (mut w, f) = party(1, Vec3::ZERO);
        following(&mut w, f[0]);
        assert!(!current(&w, f[0]).player_issued);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, false, 0);
        assert!(current(&w, f[0]).player_issued);
    }

    /// 0x006ADFEE: flag 1 takes the run argument, either way.
    #[test]
    fn move_to_location_0x006adf70_sets_the_run_flag_to_its_argument() {
        let (mut w, f) = party(1, Vec3::ZERO);
        following(&mut w, f[0]);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, true, 0);
        let c = current(&w, f[0]);
        assert!(c.flag(FLAG_RUN));
        assert_eq!(c.ints[0], 1);
        click(&mut w, f[0], spot, false, 0);
        let c = current(&w, f[0]);
        assert!(!c.flag(FLAG_RUN));
        assert_eq!(c.ints[0], 0);
    }

    /// 0x006ADFFF: float 0 takes the click's distance, 0, over the follow's 1e-6.
    #[test]
    fn move_to_location_0x006adf70_writes_the_distance_over_the_follows() {
        let (mut w, f) = party(1, Vec3::ZERO);
        following(&mut w, f[0]);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, true, 0);
        assert_eq!(current(&w, f[0]).floats.first(), Some(&0.0));
    }

    /// 0x006AE016: flag 3 is set, so the move searches again, even for the point it already had.
    #[test]
    fn move_to_location_0x006adf70_sets_flag_3_even_for_the_same_point() {
        let (mut w, f) = party(1, Vec3::ZERO);
        following(&mut w, f[0]);
        let same = current(&w, f[0]).location.unwrap();
        assert!(!current(&w, f[0]).flag(FLAG_REGOAL));
        click(&mut w, f[0], same, true, 0);
        assert!(current(&w, f[0]).flag(FLAG_REGOAL));
    }

    /// 0x006AE024, 0x006AE057: flag 6 takes playerIssued, 1 from the click, where the follow's move had it clear.
    #[test]
    fn move_to_location_0x006adf70_sets_flag_6_to_player_issued() {
        let (mut w, f) = party(1, Vec3::ZERO);
        following(&mut w, f[0]);
        assert!(!current(&w, f[0]).flag(FLAG_PLAYER));
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, true, 0);
        assert!(current(&w, f[0]).flag(FLAG_PLAYER));
    }

    /// 0x006AE032: the start delay (int 0, [`MOVE_DELAY`] here) is the new one, 300 replaced by 600, or by 0.
    #[test]
    fn move_to_location_0x006adf70_replaces_the_start_delay() {
        let (mut w, f) = party(1, Vec3::ZERO);
        following(&mut w, f[0]);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, true, 600);
        assert_eq!(current(&w, f[0]).ints[MOVE_DELAY], 600);
        click(&mut w, f[0], spot, true, 0);
        assert_eq!(current(&w, f[0]).ints[MOVE_DELAY], 0);
    }

    /// 0x006ADF7E, 0x006ADF88, 0x006AE08B: with no current command, or one that is no move to a location, a new move is
    /// queued at the back with the run, distance 0, flag 6 and the delay, not static, the player's; commands.gda row 20's
    /// hard clear ends the current non-static command and drops the queued one.
    #[test]
    fn move_to_location_0x006adf70_queues_a_new_move_otherwise() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, true, 600);
        let q = queued(&w, f[0]);
        assert_eq!(q.len(), 1);
        let m = &q[0];
        assert_eq!(m.kind, MOVE_TO_LOCATION);
        assert_eq!(m.location.map(|l| l.position), Some(Vec3::new(5.0, 0.0, 0.0)));
        assert!(m.flag(FLAG_RUN) && m.flag(FLAG_PLAYER) && !m.flag(crate::ai::in_way::FLAG_FOLLOW));
        assert_eq!((m.floats.first(), m.ints[MOVE_DELAY]), (Some(&0.0), 600));
        assert!(m.player_issued && !m.is_static);

        let wait = CommandData {
            kind: crate::game::commands::WAIT,
            floats: vec![1.0],
            ..CommandData::default()
        };
        let (mut w, f) = party(1, Vec3::ZERO);
        w.add_command(f[0], wait.clone());
        w.add_command(f[0], wait);
        w.start_next(f[0], None);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, false, 0);
        let o = w.get(f[0]).unwrap();
        assert!(o.current.is_none(), "the wait ended by the hard clear");
        assert_eq!(
            queued(&w, f[0]).iter().map(|c| c.kind).collect::<Vec<_>>(),
            vec![MOVE_TO_LOCATION]
        );
    }

    /// 0x006AE075: a queued move is the player's and raises PLAYER_COMMAND_ADDED on the creature; a retarget raises none.
    #[test]
    fn move_to_location_0x006adf70_raises_player_command_added_only_when_it_queues() {
        let (mut w, f) = party(1, Vec3::ZERO);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, true, 0);
        let raised: Vec<(u32, i32)> = std::iter::from_fn(|| w.next_given())
            .map(|q| (q.event.target, q.event.kind))
            .collect();
        assert!(raised.contains(&(f[0], crate::game::commands::PLAYER_COMMAND_ADDED)));
        let (mut w, f) = party(1, Vec3::ZERO);
        following(&mut w, f[0]);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, true, 0);
        assert!(
            !std::iter::from_fn(|| w.next_given()).any(|q| q.event.kind == crate::game::commands::PLAYER_COMMAND_ADDED)
        );
    }

    /// `MoveGroupTo` (0x006389F0) calling it: a controlled creature already walking a move has that move retargeted to the
    /// click's point (0x00638A86), made the player's, its distance 0, not a second move queued.
    #[test]
    fn move_to_location_0x006adf70_from_a_group_move_retargets_the_controlled_creatures_move() {
        let (mut w, _) = party(0, Vec3::ZERO);
        let hero = w.hero();
        let id = following(&mut w, hero);
        set_selection(&mut w, hero, false);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 30.0, 0.0), true, None);
        let c = current(&w, hero);
        assert_eq!(c.id, id);
        assert_eq!(c.location.map(|l| l.position), Some(Vec3::new(0.0, 30.0, 0.0)));
        assert!(c.player_issued && c.flag(FLAG_PLAYER) && c.flag(FLAG_REGOAL));
        assert_eq!(c.floats.first(), Some(&0.0));
        assert!(queued(&w, hero).is_empty());
    }

    /// The steering's own-goal filter is against the walk's goal (B+0x30), not where the creature stands (0x00764020): a click
    /// on an idle controlled creature's own spot still moves the party. Each move click answers a training step waiting for 1073
    /// (0x0070C9A0), whether the steering took it or not: genev_tutorial runs on the controlled creature at once.
    #[test]
    fn a_move_click_on_the_spot_still_moves_and_tells_the_training() {
        use crate::scripting::machine::{Op, Script};
        use crate::scripting::value::Value;
        use std::sync::Arc;
        struct Tutorial(Arc<Script>);
        impl crate::scripting::events::Scripts for Tutorial {
            fn load(&mut self, name: &str) -> Option<Arc<Script>> {
                (name == crate::gui::tutorials::TUTORIAL_EVENT_SCRIPT).then(|| self.0.clone())
            }
        }
        let (mut w, f) = party(1, Vec3::new(0.0, 2.0, 0.0));
        let hero = w.hero();
        crate::game::party::selection::select_all(&mut w);
        w.interface.training_mode = 2;
        w.interface.tutorials.waiting = Some(crate::gui::tutorials::Waiting {
            step: 1,
            kind: TRAINING_MOVE,
            event: None,
        });
        // An idle creature has no path goal (B+0x30 zero, 0x00A62F30): it stands away from the origin, and the click is there.
        w.get_mut(hero).unwrap().position = Vec3::new(3.0, 0.0, 0.0);
        let here = w.get(hero).unwrap().position;
        // SetLocalInt(hero, "moved", 1) (64): the tutorial script's mark.
        let mut scripts = Tutorial(Arc::new(Script::assemble(
            crate::gui::tutorials::TUTORIAL_EVENT_SCRIPT,
            vec![
                Op::Const(Value::Int(1)),
                Op::Const(Value::String("moved".into())),
                Op::Const(Value::Object(hero)),
                Op::Action {
                    command: SET_LOCAL_INT,
                    args: 3,
                },
                Op::Retn,
            ],
        )));
        let mut functions = commands(&mut w);
        functions.scripts = Some(&mut scripts);
        move_click(&mut functions, here, None);
        assert!(goal(&w, f[0]).is_some());
        assert_eq!(w.get(hero).unwrap().locals.ints.get("moved"), Some(&1));
        // MoveToPoint answers 1 whatever it did (0x0076413D): the same click again, which the steering drops, still tells
        // the training.
        w.get_mut(hero).unwrap().locals.ints.remove("moved");
        w.get_mut(hero).unwrap().commands.clear();
        w.interface.tutorials.waiting = Some(crate::gui::tutorials::Waiting {
            step: 1,
            kind: TRAINING_MOVE,
            event: None,
        });
        let mut functions = commands(&mut w);
        functions.scripts = Some(&mut scripts);
        move_click(&mut functions, here, None);
        assert!(w.get(hero).unwrap().commands.is_empty(), "the repeat ordered nothing");
        assert_eq!(w.get(hero).unwrap().locals.ints.get("moved"), Some(&1));
    }

    /// `HandleMessage_MoveCharacterToLocationMessage` (0x0070C9A0): with `s_movePressed` clear (`0070c9ce JNZ` not taken) the
    /// release only plays the Click and goes no further: no move.
    #[test]
    fn move_character_to_location_0x0070c9a0_an_unarmed_release_only_clicks() {
        let mut pressed = MovePressed::default();
        assert!(!pressed.release(), "unarmed: the Click, no move");
        assert!(!pressed.armed());
        // What it plays: `0070c9f6 PUSH 0x3` and the wide string at 0x00B05DAC.
        assert_eq!((CLICK_SOUND_INDEX, CLICK_SOUND), (3, "Click"));
    }

    /// 0x0070C9A0: an armed release clears the byte (`0070ca18 MOV byte ptr [0x00c35e77],0`) and goes on to the move; a second
    /// release with no press between finds it clear and only clicks.
    #[test]
    fn move_character_to_location_0x0070c9a0_the_armed_release_disarms() {
        let mut pressed = MovePressed::default();
        pressed.press();
        assert!(pressed.release(), "armed: on to the move");
        assert!(!pressed.armed());
        assert!(!pressed.release(), "the second release: the Click");
        pressed.press();
        pressed.disarm();
        assert!(!pressed.release(), "disarmed by the input context: the Click");
    }

    /// `PreMoveCharacterToLocationMessage` (0x0070AAF0): `MOV AL,0x1 / MOV [0x00c35e77],AL` stores 1 whatever the byte held,
    /// so a press arms the move and a second press leaves it armed; the next release goes on to the move.
    #[test]
    fn pre_move_character_to_location_0x0070aaf0_a_press_arms_whatever_the_byte_held() {
        let mut pressed = MovePressed::default();
        pressed.press();
        assert!(pressed.armed(), "a press from clear arms");
        pressed.press();
        assert!(pressed.armed(), "a press from armed stays armed");
        assert!(pressed.release(), "the release after: on to the move");
        assert!(!pressed.armed());
    }

    /// 0x0070AAF0 after `UpdateInputContext`'s clear (0x00710120): a press after the disarm arms again, and the release moves.
    #[test]
    fn pre_move_character_to_location_0x0070aaf0_a_press_after_a_disarm_arms() {
        let mut pressed = MovePressed::default();
        pressed.press();
        pressed.disarm();
        pressed.press();
        assert!(pressed.release(), "re-armed: on to the move");
    }

    /// 0x0070C9A0: the move goes to the picked ground only where it is walkable (`0070ca50 CMP byte ptr [ESI+0xd4],AL / JZ`).
    #[test]
    fn move_character_to_location_0x0070c9a0_unwalkable_ground_is_no_move() {
        let at = Vec3::new(1.0, 2.0, 3.0);
        assert_eq!(move_destination(at, false), None);
        assert_eq!(move_destination(at, true), Some(at));
    }

    /// 0x0070C9A0: a dead controlled creature (slot 0x1D0 nonzero, `0070ca4e JNZ 0x0070cab5`) skips the MoveTo and the tutorial's
    /// event both: a training step waiting for 1073 is not answered.
    #[test]
    fn move_character_to_location_0x0070c9a0_a_dead_creature_tells_the_training_nothing() {
        let (mut w, f) = party(1, Vec3::new(0.0, 2.0, 0.0));
        let hero = w.hero();
        crate::game::party::selection::select_all(&mut w);
        w.set_dead_for_test(hero, true);
        assert!(!click_tells_the_training(&mut w, Vec3::new(0.0, 10.0, 0.0)));
        assert_eq!(goal(&w, hero), None);
        assert_eq!(goal(&w, f[0]), None);
    }

    /// 0x0070C9A0: with no controlled creature (`0070ca26 TEST EDI,EDI`, the JNZ not taken) the handler leaves at once: no
    /// MoveTo and no tutorial event.
    #[test]
    fn move_character_to_location_0x0070c9a0_no_controlled_creature_does_nothing() {
        let (mut w, f) = party(1, Vec3::new(0.0, 2.0, 0.0));
        let hero = w.hero();
        w.party_state.selection.put(&[]);
        assert!(!click_tells_the_training(&mut w, Vec3::new(0.0, 10.0, 0.0)));
        assert_eq!(goal(&w, hero), None);
        assert_eq!(goal(&w, f[0]), None);
    }

    /// 0x0070C9A0: armed, alive and on walkable ground, the handler calls MoveTo (`0070ca70 CALL 0x0070be80`) and then sends the
    /// tutorial 1073 (`0070cab0 CALL 0x00693290`): the party is moved to the picked point and the waiting training step answered.
    #[test]
    fn move_character_to_location_0x0070c9a0_a_living_creature_moves_and_tells_the_training() {
        let (mut w, f) = party(1, Vec3::new(0.0, 2.0, 0.0));
        let hero = w.hero();
        crate::game::party::selection::select_all(&mut w);
        let at = move_destination(Vec3::new(0.0, 10.0, 0.0), true).expect("walkable ground is the destination");
        assert!(click_tells_the_training(&mut w, at));
        assert_eq!(goal(&w, hero).map(|g| g.1), Some(at));
        assert!(goal(&w, f[0]).is_some());
    }

    /// A move click at `point` with the training mode waiting for 1073 and the tutorial's script marking the hero's "moved":
    /// whether the tutorial's event ran.
    fn click_tells_the_training(w: &mut World, point: Vec3) -> bool {
        use crate::scripting::machine::{Op, Script};
        use crate::scripting::value::Value;
        use std::sync::Arc;
        struct Tutorial(Arc<Script>);
        impl crate::scripting::events::Scripts for Tutorial {
            fn load(&mut self, name: &str) -> Option<Arc<Script>> {
                (name == crate::gui::tutorials::TUTORIAL_EVENT_SCRIPT).then(|| self.0.clone())
            }
        }
        let hero = w.hero();
        w.interface.training_mode = 2;
        w.interface.tutorials.waiting = Some(crate::gui::tutorials::Waiting {
            step: 1,
            kind: TRAINING_MOVE,
            event: None,
        });
        let mut scripts = Tutorial(Arc::new(Script::assemble(
            crate::gui::tutorials::TUTORIAL_EVENT_SCRIPT,
            vec![
                Op::Const(Value::Int(1)),
                Op::Const(Value::String("moved".into())),
                Op::Const(Value::Object(hero)),
                Op::Action {
                    command: SET_LOCAL_INT,
                    args: 3,
                },
                Op::Retn,
            ],
        )));
        {
            let mut functions = commands(w);
            functions.scripts = Some(&mut scripts);
            move_click(&mut functions, point, None);
        }
        w.get(hero).unwrap().locals.ints.get("moved") == Some(&1)
    }

    /// The events a move click queued, as (kind, creator, target), in order (no scripts given: `order_received`'s event
    /// waits on the queue).
    fn click_events(w: &mut World, point: Vec3) -> Vec<(i32, u32, u32)> {
        w.take_due_for_test();
        move_click(&mut commands(w), point, None);
        w.take_due_for_test()
            .into_iter()
            .map(|(_, e)| (e.kind, e.creator, e.target))
            .collect()
    }

    /// `GameModeExplore::MoveTo` (0x0070BE80): no creature behind the id (`GetCreatureById` null, `0070beac JZ 0x0070beea`)
    /// is no move and no order received.
    #[test]
    fn move_to_0x0070be80_no_creature_does_nothing() {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        w.party_state.selection.put(&[]);
        let events = click_events(&mut w, Vec3::new(0.0, 10.0, 0.0));
        assert!(events.is_empty());
        assert_eq!(goal(&w, w.hero()), None);
        assert_eq!(goal(&w, f[0]), None);
    }

    /// `GameModeExplore::MoveTo` (0x0070BE80): a dead creature (slot 0x1D0 answering nonzero, `0070bebc JNZ 0x0070beea`) is
    /// given no move, nor any of the party, and no ORDER_RECEIVED runs.
    #[test]
    fn move_to_0x0070be80_a_dead_creature_does_nothing() {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.set_dead_for_test(hero, true);
        let events = click_events(&mut w, Vec3::new(0.0, 10.0, 0.0));
        assert!(events.is_empty());
        assert_eq!(goal(&w, hero), None);
        assert_eq!(goal(&w, f[0]), None);
    }

    /// `GameModeExplore::MoveTo` (0x0070BE80) -> `PlayerSteering::MoveToPoint` (`0070becd CALL 0x00764020`): a living
    /// controlled creature is ordered to the point, run 1 (0x00764122).
    #[test]
    fn move_to_0x0070be80_a_living_creature_is_moved_to_the_point_running() {
        let (mut w, _) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let p = Vec3::new(0.0, 10.0, 0.0);
        click_events(&mut w, p);
        let c = w.get(hero).unwrap().commands.front().unwrap().clone();
        assert_eq!(c.kind, MOVE_TO_LOCATION);
        assert_eq!(c.location.unwrap().position, p);
        assert!(c.flag(FLAG_PLAYER) && c.flag(FLAG_RUN));
    }

    /// `GameModeExplore::MoveTo` (0x0070BE80): `Orders::OrderReceived(creature, -1)` (`0070bed7 CALL 0x007f6370`) follows the
    /// steering's move whatever it answered: a repeat the steering drops (the same point within the second, 0x0076406F) still
    /// raises ORDER_RECEIVED, creator the creature, target none.
    #[test]
    fn move_to_0x0070be80_the_order_is_received_even_when_the_steering_drops_the_click() {
        use crate::gui::explore_actions::ORDER_RECEIVED;
        let (mut w, _) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let p = Vec3::new(0.0, 10.0, 0.0);
        let received = (ORDER_RECEIVED, hero, crate::scripting::value::OBJECT_INVALID);
        assert!(click_events(&mut w, p).contains(&received));
        w.get_mut(hero).unwrap().commands.clear();
        w.get_mut(hero).unwrap().current = None;
        let again = click_events(&mut w, p);
        assert_eq!(goal(&w, hero), None, "the repeat ordered nothing");
        assert_eq!(again, [received]);
    }

    /// `GameModeExplore::MoveTo` (0x0070BE80): the steering's move (`0070becd`) comes before the order received (`0070bed7`):
    /// the move's PLAYER_COMMAND_ADDED is raised ahead of ORDER_RECEIVED.
    #[test]
    fn move_to_0x0070be80_the_move_is_queued_before_the_order_is_received() {
        use crate::gui::explore_actions::ORDER_RECEIVED;
        let (mut w, _) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let kinds: Vec<i32> = click_events(&mut w, Vec3::new(0.0, 10.0, 0.0))
            .into_iter()
            .filter(|e| e.1 == hero || e.2 == hero)
            .map(|e| e.0)
            .collect();
        let added = kinds
            .iter()
            .position(|&k| k == crate::game::commands::PLAYER_COMMAND_ADDED);
        let received = kinds.iter().position(|&k| k == ORDER_RECEIVED);
        assert!(added.is_some() && received.is_some() && added < received, "{kinds:?}");
    }

    /// A click in a world of one follower, all selected, the hero standing at the origin: its order, if any.
    fn clicked(w: &mut World, point: Vec3) -> Option<(i32, Vec3, bool)> {
        let hero = w.hero();
        w.get_mut(hero).unwrap().commands.clear();
        move_click(&mut commands(w), point, None);
        goal(w, hero)
    }

    /// 0x0076404A (`CMP EAX,0x3e8 / JNC`) and 0x0076406F (`FCOMP [0x00af7498] / JNP 0x0076413b`): a point under 0.01 squared on
    /// the ground from the last kept one, within 1000 ms of it, orders nothing and keeps nothing; its z counts for nothing.
    #[test]
    fn move_to_point_0x0076406f_the_same_point_within_a_second_does_nothing() {
        let (mut w, _) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let p = Vec3::new(0.0, 10.0, 0.0);
        assert!(clicked(&mut w, p).is_some());
        w.now = REPEAT_WITHIN - 0.01;
        // 0.09 m off on the ground (0.0081 squared) and 5 m up: the same point.
        assert_eq!(clicked(&mut w, Vec3::new(0.09, 10.0, 5.0)), None);
        assert_eq!(w.party_state.follow.last_order, Some((0.0, p)));
    }

    /// 0x00764131-0x00764137: a point 0.01 squared or more from the last, or one 1000 ms or more after it, is kept with its
    /// time and ordered.
    #[test]
    fn move_to_point_0x00764131_a_new_point_or_a_second_later_is_kept_and_ordered() {
        let (mut w, _) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let p = Vec3::new(0.0, 10.0, 0.0);
        assert!(clicked(&mut w, p).is_some());
        // 0.2 m off within the second (0.04 squared, past the 0.01).
        w.now = 0.5;
        let q = Vec3::new(0.0, 10.2, 0.0);
        assert_eq!(clicked(&mut w, q).map(|g| g.1), Some(q));
        assert_eq!(w.party_state.follow.last_order, Some((0.5, q)));
        // The same point a second later.
        w.now = 0.5 + REPEAT_WITHIN;
        assert_eq!(clicked(&mut w, q).map(|g| g.1), Some(q));
        assert_eq!(w.party_state.follow.last_order, Some((0.5 + REPEAT_WITHIN, q)));
    }

    /// 0x00764108 (`FCOMP [0x00ae7d70] / TEST AH,0x1 / JNZ 0x00764131`): a point under 0.1 m in 3-D of the controlled
    /// creature's walk's goal orders nothing, and is kept all the same; one 0.1 m or more away, z counted, is ordered.
    #[test]
    fn move_to_point_0x00764108_a_point_at_the_walks_goal_orders_nothing_but_is_kept() {
        let (mut w, _) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let end = Vec3::new(0.0, 10.0, 0.0);
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: end,
                direction: Vec2::new(0.0, 1.0),
            },
        );
        let near_end = Vec3::new(0.05, 10.0, 0.05);
        assert_eq!(clicked(&mut w, near_end), None);
        assert_eq!(w.party_state.follow.last_order, Some((0.0, near_end)));
        // Up 0.2 m: in three dimensions, past the 0.1 m.
        w.now = REPEAT_WITHIN;
        let above = Vec3::new(0.0, 10.0, SAME_DESTINATION * 2.0);
        assert_eq!(clicked(&mut w, above).map(|g| g.1), Some(above));
    }

    /// 0x00764122 (`PUSH 0x1` for MoveGroupTo): a click runs the party whatever its run/walk toggle, the controlled
    /// creature and each mover.
    #[test]
    fn move_to_point_0x00764122_a_click_runs_whatever_the_toggle() {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.party_state.run = false;
        assert_eq!(clicked(&mut w, Vec3::new(0.0, 10.0, 0.0)).map(|g| g.2), Some(true));
        let c = w.get(hero).unwrap().commands.front().unwrap().clone();
        assert!(c.flag(FLAG_RUN));
        assert_eq!(goal(&w, f[0]).map(|g| g.2), Some(true));
    }
}
