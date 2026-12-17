//! Formation slots, offsets and ground placement for walking and jumps.

use super::{ARRIVAL, Ground, SLOTS, WALKING};
use crate::game::Game;
use crate::game::combat::attack::reach;
use crate::game::creature_update;
use crate::game::party::selection::{self, controlled};
use crate::math::{Vec2, Vec3};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects::placeables;
use crate::world::placement;
use crate::world::state::object::ObjectType;

/// A movement direction shorter than this is none: the facing turns the formation (0x00B1CE68).
const UNIT: f32 = 0.99;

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
    let table = if arrival { &ARRIVAL } else { &WALKING };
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
    let membership = &world.party_state().membership;
    let party = membership.active();
    let index = |list: &[u32], o: u32| list.iter().position(|&m| m == o).map_or(-1, |i| i as i32);
    // 0x00631DAF: index 0 takes the leader's; 0x00631DBA: a positive index less one.
    match index(party, follower) {
        0 => index(party, leader) - 1,
        i if i > 0 => i - 1,
        _ => match index(membership.non_party(), follower) {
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
/// - `CCParty::CatchUpMembers` (0x006326C0, [`super::party_after_conversation`]) reaches this through 0x00632640 and
///   keeps its own call of [`would_be`]: it asks for active members only, whose slots are of the table, and holds no
///   host.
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
            Some(match area_grid(game.world, game.tables, follower) {
                Some((_, area)) if arrival => arrival_reach(game, leader, follower, area, spot, leader_at),
                _ => spot,
            })
        }
        _ => Some(
            area_grid(game.world, game.tables, leader)
                .and_then(|(data, area)| safe_place(game, data, area, follower, leader_at, 0.0, PAST_SLOTS_SAFE_REACH))
                .unwrap_or(leader_at),
        ),
    }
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
    let grid = world.area_grids().get(l.area);
    Some(ground.and_then(|g| g(grid, spot, l.position)).unwrap_or(spot))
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
                at + orientation * reach::per_space(game.world, game.tables, mover),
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
    let away = reach::per_space(game.world, game.tables, target) + reach::per_space(game.world, game.tables, mover);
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
/// or that is the controlled creature (`IsControlled` 0x006A7D30); else its [`arrival_slot_location`] behind
/// `controlled`, about its place (+0x120) and orientation vector (+0x130), in the creature's own area (its slot 0xA0,
/// `GetArea` 0x00695CD0 at 0x006AA49C).
pub fn place_in_party_formation(game: &mut Game<'_>, creature: u32, controlled: u32) -> Option<Vec3> {
    let world = &*game.world;
    if !creature_update::party_byte(world, creature) || creature == selection::controlled(world.party_state()) {
        return None;
    }
    let (at, dir) = world.place(controlled).map(|l| (l.position, l.orientation))?;
    let area = world.place(creature).map_or(OBJECT_INVALID, |p| p.area);
    Some(arrival_slot_location(game, controlled, at, dir, creature, area))
}

/// `PartyFollow::SlotLocation` (0x007605B0) with its arrival flag set, as `PlaceInPartyFormation` (0x006AA440) and
/// `GameModeLoading::PlaceParty` (0x006C73C0, CALL at 0x006C75BF) call it, each with the slot `CCParty::GetFollowerSlot`
/// (0x00631D90, [`slot_raw`]) counts for `follower` behind `leader` (one outside the table, -1, takes the table's last,
/// as [`slot_offset`] does past it): the slot's offset of the arrival table (0x00C0D2F0) on the sides the party has,
/// turned by the bearing of `dir` and added to `at` ([`slot_offset_location`], `SlotOffsetLocation` 0x00A38A40). With `area` an area, the walk grid's steps follow: a
/// spot not free moved to the nearest free one back toward the leader (`IsFree` 0x00A62A90, `NearestFree` 0x0073E7F0
/// within 2 m), then [`arrival_reach`]. No area: the offset's spot as it is (`JZ 0x007607D2` at 0x00760699).
///
/// Left: the exe's `IsFree` asks the follower's own area id (+0x254 at 0x007606A6), which for `PlaceParty` is still
/// the area the follower leaves; the grid of `area`, the one arrived in, is asked here.
pub fn arrival_slot_location(game: &mut Game<'_>, leader: u32, at: Vec3, dir: Vec3, follower: u32, area: u32) -> Vec3 {
    let slot = usize::try_from(slot_raw(game.world, follower, leader)).unwrap_or(SLOTS); // CALL 0x00631D90
    let offset = slot_offset(slot, true, game.world.party_state().follow.swapped);
    let mut spot = slot_offset_location(offset, at, dir);
    if game.world.get(area).is_none() {
        return spot;
    }
    let data = game.tables;
    if let Some(free) = data.free_formation_spot(game.world.area_grids().get(area), spot, at) {
        spot = free; // CALL 0x00A62A90 at 0x007606BC, 0x0073E7F0 at 0x00760703
    }
    arrival_reach(game, leader, follower, area, spot, at)
}

/// Part of `PartyFollow::SlotLocation` (0x007605B0), its `movement` (tested at 0x0076068E): the host's walk grid for a follower in
/// an area (its slot 0xA0, `GetArea` 0x00695CD0, as `WouldBeLocation` passes it at 0x007608D6 and
/// `PlaceInPartyFormation` at 0x006AA49C). None for a follower in no area, or a host with no grid: the slot's spot then
/// stays where its offset puts it (`JZ 0x007607D2` at 0x00760699).
fn area_grid<'t>(world: &World, tables: &'t dyn Data, follower: u32) -> Option<(&'t dyn Data, u32)> {
    world
        .place(follower)
        .filter(|p| world.get(p.area).is_some())
        .map(|p| (tables, p.area))
}

/// Whether `o` stands in an area (its slot 0xA0, `GetArea` 0x00695CD0, answering an area that exists).
fn in_area(world: &World, o: u32) -> bool {
    world.place(o).is_some_and(|p| world.get(p.area).is_some())
}

/// `CCArea::GetSafeLocation` (0x0073E370) about `at` in `data`'s grid for `follower`'s mover (reachable 1, snap 0,
/// creatureCheck 1), from radius `min` out to `max`: the point it writes, found or where the search stopped; none where
/// it writes nothing.
fn safe_place(
    game: &Game<'_>,
    data: &dyn Data,
    area: u32,
    follower: u32,
    at: Vec3,
    min: f32,
    max: f32,
) -> Option<Vec3> {
    let probe = placement::safe_probe(game.world, game.tables, follower, true);
    match data.safe_search_beyond(game.world.area_grids().get(area), at, min, max, &probe)? {
        placement::SafeSearch::Found(p) | placement::SafeSearch::Stopped(p) => Some(p),
        _ => None,
    }
}

/// Part of `PartyFollow::SlotLocation` (0x007605B0), its last step for an arrival slot (arrival 1, 0x00760708), the
/// slot's spot on free ground already: the follower's path made to walk from `spot` to the leader, the leader its
/// target (`targetId` := the leader's id, 0x0076074F, which the safe search's creature check passes over), then with no
/// straight walk (`MovementPath::Direct(1, 1)` 0x00A626F0 at 0x00760766, the follower's mover) GetSafeLocation
/// (0x0073E370 at 0x007607CD) about the leader's place in `area`, from both personal spaces (slot 0x9C of the leader
/// at 0x00760792 and of the follower at 0x007607A4) out to 5 m, whose point is taken where it writes one; else `spot`
/// as it is.
///
/// Left:
/// - The path's start, goal and mover written for the test (0x0076071C..0x00760749): the host's straight-walk test is
///   handed them.
/// - 0x00760786, the minimum radius 0 for a leader `GetCreatureById` (0x005D58C0) does not find: every caller holds
///   the leader's creature.
/// - 0x0076061A, `g_debugPartyFollowFormation` (0x00C371B0): a walking slot's table by a debug switch (the tight tables
///   0x00C0D3A0, 0x00C0D450 and 0x00C0D500, or the arrival's). It is 0, the walking table (`JA 0x00760667`), and
///   nothing in the game writes it.
/// - 0x007606BC and 0x00760703, the free ground's mover: `IsFree` and `NearestFree` take the follower's own movement
///   path, whose radius is half its controller's +4 (0x00A62AA5). The host's search (`Data::free_formation_spot`,
///   [`Ground`]) is handed no creature and asks with `Mover::default`'s radius, the callback being the one
///   `WouldBeLocation`'s, `MoveGroupTo`'s and `CatchUpMembers`' ports share.
fn arrival_reach(game: &mut Game<'_>, leader: u32, follower: u32, area: u32, spot: Vec3, leader_at: Vec3) -> Vec3 {
    game.world.insert_path_target(follower, leader); // 0x0076074F
    let grid = game.world.area_grids().get(area);
    // `MovementPath::Direct(1, 1)` judges the walk by the pathfinder's mover as the last search left it, not the
    // follower's own (`Pathfinding::World::CanWalkStraight` 0x00A46710 reads +0xC4 and +0xC0).
    let data = game.tables;
    if data.walk_straight(grid, spot, leader_at, game.world.pathfinder_mover()) != Some(false) {
        return spot; // JNZ 0x007607D2 at 0x0076076D
    }
    let away = reach::per_space(game.world, game.tables, leader) + reach::per_space(game.world, game.tables, follower);
    safe_place(game, data, area, follower, leader_at, away, ARRIVAL_SAFE_REACH).unwrap_or(spot)
}
