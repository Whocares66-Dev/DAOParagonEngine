//! A creature in a walker's way (#213, #169), as the move update 0x007A9130 handles it, read in the exe 2026-10-25
//! (paragon-agent-2's helper; the reading handed to lib-agent for DAOLib dev/PATHFINDING.md, the names to the address
//! library):
//!
//! - **Who is in the way** (0x0073F230): from the walker's place a probe at most 0.25 m toward its next waypoint; the
//!   creatures near it whose stamp disc the stretch from the walker to the probe (and its own radius beyond) crosses,
//!   widened by its radius on each side for a walker wider than 0.2 m, or that it already overlaps ([`in_the_way`]).
//! - **What is done with them** out of combat (0x007A3810): a party member in the way is pushed aside where it can be (a
//!   front-queued move to a safe spot beside the walker's line, 0x006AC0A0); a follow move (flag 12) whose way the
//!   controlled creature blocks ends as done; anything else blocks ([`judge`]). In combat the list goes straight to the
//!   reaction (0x007A8FF0).
//! - **The reaction** (0x007A3A20): the walker waits 200 to 399 ms or searches its way again, by a roll or, between two
//!   active party members, by control and formation slot ([`react`]); its clock is the creature's movement tick
//!   (CCCreature::vfunction69 0x006BB890, [`Blocked::tick`]).

use crate::game::commands::{Location, PLAY_ANIMATION, WAIT};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::world::World;

/// The farthest the probe goes toward the next waypoint (the float 0x00C0F69C, 0x007A3869).
pub const PROBE_REACH: f32 = 0.25;
/// A walker this wide or narrower tests its stretch's centre line alone (the double 0x00AF7608, `FCOMP double` at
/// 0x0073F415): the float radius is compared with the double 0.2, which the float nearest 0.2 is above.
const NARROW: f64 = 0.2;
/// The near creatures asked for: within the walker's personal space and this (the double 0x00ADE218, 0x0073F2D7).
const NEAR_PAD: f32 = 1.0;
/// The re-path roll: at most this out of 100 for one creature in the way (0x00C0F6A0), this less for each more
/// (0x00C0F6A4).
const REPATH_CHANCE: i32 = 50;
/// The roll's range, the argument `ReactToCreatureInTheWay` 0x007A3A20 gives `RandomBelow` 0x0053DF70.
const REPATH_ROLL_RANGE: u32 = 100;
const REPATH_LESS_EACH: i32 = 20;
/// The settling after every fresh search (0x007A92A7, while the byte 0x00C0F6C4 is set; it is 1).
pub const SETTLE_MS: i32 = 200;
/// A pushed creature's safe spot is looked for within this many of its personal spaces (the double 0x00B02CD0).
const PUSH_REACH: f32 = 5.0;
/// MoveToLocation's flag 9, which the push's move sets (`CCCreature::PushAside` 0x006AC0A0, its `QueueMoveToLocation` call at
/// 0x006AC1F0). Nothing reads it: every `CDataArrays::GetFlag` call of the move's handlers pushes another index (0 to 8, 0xA at
/// 0x00745772, 0xC at 0x007A39F4, 0xD to 0xF), so it only marks the move (no reader
/// through 0x00A5A280 was found).
pub(crate) const FLAG_PUSHED: usize = 9;
/// A follow move's flag 12 (0x0069EFE4): its only reader is 0x007A3810 (0x007A39F4).
pub const FLAG_FOLLOW: usize = 12;
/// The discriminant's 4 in b² - 4ac (the double 0x00AF0C88, 0x004EE809).
const DISCRIMINANT_FOUR: f64 = 4.0;
/// commands.gda's add behaviour 2, a hard clear: the push's override (0x006AC1F2).
const HARD_CLEAR: i32 = 2;

/// The movement controller's blocked state (`[creature+0xA40]`'s +0, its timer at +4 in ms).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Blocked {
    /// 0: nothing pending.
    #[default]
    Clear,
    /// 2: the move update searches its way again on its next run (0x007A9190 forces flag 3), the standing count kept
    /// (0x007A9250 resets it only for a state other than 2).
    Repath,
    /// 3: a fresh search was just made; the reaction does nothing for its ms.
    Settling(i32),
    /// 4: waiting for its ms; the move update answers 0 at its head (0x007A9190: no search, no walk, no standing count).
    Waiting(i32),
}

impl Blocked {
    /// The creature's movement tick (0x006BB890, for the living), `ms` its frame's milliseconds (dt x 1000.0 truncated by `_ftol2_sse`, [`crate::ai::movement::controller_ms`],
    /// 0x006BB8B0): a wait run out asks a search, a settling run out clears. Answers whether the walker is to stand now:
    /// a wait with time left drops its walk each tick (0x006A2A20: the path's data zeroed, 0x00A62F30, and the movement
    /// state 0, 0x00A63800(0), when it is moving).
    pub fn tick(&mut self, ms: i32) -> bool {
        match *self {
            Blocked::Waiting(t) if t < 1 => {
                *self = Blocked::Repath;
                false
            }
            Blocked::Waiting(t) => {
                *self = Blocked::Waiting(t - ms);
                true
            }
            Blocked::Settling(t) if t < 1 => {
                *self = Blocked::Clear;
                false
            }
            Blocked::Settling(t) => {
                *self = Blocked::Settling(t - ms);
                false
            }
            Blocked::Clear | Blocked::Repath => false,
        }
    }

    /// The state number the exe keeps (`[creature+0xA40]` +0): 0 nothing, 2 search again, 3 settling, 4 waiting.
    pub fn state(&self) -> i32 {
        match self {
            Blocked::Clear => 0,
            Blocked::Repath => 2,      // MoveUpdate 0x007A9130 tests state 2
            Blocked::Settling(_) => 3, // MoveUpdate 0x007A9130 sets state 3
            Blocked::Waiting(_) => 4,  // 0x007A3B90 sets state 4
        }
    }

    /// `KeepWalkerOutOfConversation` (0x007A3B90) holds a walker: state 4 with the timer 0x7FFFFFFF.
    pub fn keep(&mut self) {
        *self = Blocked::Waiting(crate::conversation::keep_out::KEPT_TIMER);
    }

    /// `GameModeDialog::Leave` (0x006910D0) writes 0 into the timer of each walker it kept (`Movement()` +4), whatever the state
    /// has become; a state with no timer (nothing, search again) has nothing to set.
    pub fn release(&mut self) {
        match self {
            Blocked::Settling(t) | Blocked::Waiting(t) => *t = 0,
            Blocked::Clear | Blocked::Repath => {}
        }
    }

    /// A fresh search by the move update (flag 3, or state 2): state 3 for [`SETTLE_MS`] (0x007A92A1).
    pub fn searched(&mut self) {
        *self = Blocked::Settling(SETTLE_MS);
    }
}

/// What the move update makes of the creatures in its way this run (0x007A3810's answer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// 0: none blocks (none there, or all pushed aside).
    Clear,
    /// 1: one blocks; the reaction has run ([`react`]).
    Blocked,
    /// 2: a follow move met the controlled creature: the walker stops (0x006A9430(1)) and the move is done (the move
    /// update answers 0x007A3190(creature, 1)).
    Done,
}

/// A creature's stamp radius, what 0x0073F230 reads at `[[c+0xA40]+0x10]+4`: max(0.6 x PerSpace, 0.1) (0x00A62730).
fn radius(f: &Functions<'_>, o: u32) -> f32 {
    (0.6 * crate::game::combat::attack::reach::per_space(f.game.world, f.game.tables(), o)).max(0.1)
}

/// The point of the line through `a` and `b` nearest `p`: `Geometry::ProjectOnLine` (0x004EE610), t not clamped.
/// `a` + t * (`b` - `a`) with t = (`p` - `a`) . (`b` - `a`) / |`b` - `a`|², 0 where that length is 0 (the `FUCOM` at
/// 0x004EE6AE; a NaN divides).
pub fn project_on_line(a: Vec3, b: Vec3, p: Vec3) -> Vec3 {
    let (Vec3 { x: ax, y: ay, z: az }, Vec3 { x: bx, y: by, z: bz }, Vec3 { x: px, y: py, z: pz }) = (a, b, p);
    // b - a by SUBPS (0x004EE654).
    let (abx, aby, abz) = (bx - ax, by - ay, bz - az);
    let wide = |v: f32| f64::from(v);
    // Each square stored as a float (0x004EE67C, 0x004EE68A, 0x004EE69A), summed y² + x² then + z² on the x87 stack and
    // stored (0x004EE6A6): the sums wider than a float, done in f64 here.
    let square = |v: f32| wide(v * v);
    let len2 = ((square(aby) + square(abx)) + square(abz)) as f32;
    let t = if len2 != 0.0 {
        // p - a by SUBPS (0x004EE6BF).
        let (apx, apy, apz) = (px - ax, py - ay, pz - az);
        // The products and sums kept on the x87 stack, the dot stored as a float (0x004EE6DD), then divided (0x004EE6E5)
        // and stored (0x004EE6E9).
        let dot = (wide(apy) * wide(aby) + wide(abx) * wide(apx) + wide(abz) * wide(apz)) as f32;
        dot / len2
    } else {
        len2
    };
    // Each t * (b - a) stored as a float (0x004EE700-0x004EE710), added to `a` by ADDPS (0x004EE719).
    Vec3::new(ax + t * abx, ay + t * aby, az + t * abz)
}

/// `v`'s length in x and y, z ignored: `Vector3::Length2D` (0x00679FB0). The squares and their sum kept on the x87 stack
/// (wider than a float, done in f64 here), the sum stored as a float (0x00679FDF), so one past a float's range is
/// infinite, then its root stored as a float (0x00679FEC). A NaN in x or y gives NaN.
pub fn length_2d(v: Vec3) -> f32 {
    let wide = |c: f32| f64::from(c);
    ((wide(v.y) * wide(v.y) + wide(v.x) * wide(v.x)) as f32).sqrt()
}

/// The probe (0x007A3810's head, 0x007A3854-0x007A38C7): the walker's place moved along `delta`'s 3-D direction by
/// its length in x and y (0x00679FB0), at most [`PROBE_REACH`]; so the probe's z moves too (DAOLib 1e13674). Only a
/// length above the reach is cut (the `FCOM` at 0x007A3876 keeps the length on less, equal or unordered): a NaN length
/// stays NaN.
pub fn probe(at: Vec3, delta: Vec3) -> Vec3 {
    let length = length_2d(delta);
    let d = if length > PROBE_REACH { PROBE_REACH } else { length };
    at + (delta.normalized() * d)
}

/// How many points of the segment `a`-`b` lie on the sphere about `centre`: `Geometry::SegmentSphereIntersections`
/// (0x004EE730), the roots t of |`a` + t (`b` - `a`) - `centre`|² = r² with t in [0, 1] (a NaN in neither). A
/// discriminant of exactly 0 counts its one root once; one under 0, or NaN, none. The points it writes are not kept:
/// its one caller (`CCArea::CreaturesInTheWay` 0x0073F230) reads only the count.
pub fn segment_meets_sphere(centre: Vec3, r: f32, a: Vec3, b: Vec3) -> usize {
    let wide = |v: f32| f64::from(v);
    // b - a and a - centre by SUBPS (0x004EE74D, 0x004EE762).
    let Vec3 { x: dx, y: dy, z: dz } = b - a;
    let Vec3 { x: mx, y: my, z: mz } = a - centre;
    // Each product and sum kept on the x87 stack (the sums wider than a float, done in f64 here), each dot stored as a
    // float: d.d (0x004EE796), m.d (0x004EE7BA), m.m (0x004EE7E7).
    let qa = ((wide(dy) * wide(dy) + wide(dx) * wide(dx)) + wide(dz) * wide(dz)) as f32;
    let md = ((wide(my) * wide(dy) + wide(mx) * wide(dx)) + wide(mz) * wide(dz)) as f32;
    let qb = md + md;
    let mm = ((wide(my) * wide(my) + wide(mx) * wide(mx)) + wide(mz) * wide(mz)) as f32;
    // m.m - r², r² unrounded (0x004EE7F3), stored (0x004EE7F7).
    let qc = (wide(mm) - wide(r) * wide(r)) as f32;
    // b² - (a c) 4, b² unrounded, stored (0x004EE813).
    let disc = (wide(qb) * wide(qb) - wide(qa) * wide(qc) * DISCRIMINANT_FOUR) as f32;
    let two_qa = wide(qa) + wide(qa);
    let within = |t: f32| (0.0..=1.0).contains(&t);
    if disc == 0.0 {
        // -b / 2a stored (0x004EE83A).
        usize::from(within((-wide(qb) / two_qa) as f32))
    } else if disc > 0.0 {
        // _CIsqrt's root stored as a float (0x004EE8B1); each root's numerator unrounded, the root stored (0x004EE8CD,
        // 0x004EE930).
        let s = wide(disc.sqrt());
        let far = ((s - wide(qb)) / two_qa) as f32;
        let near = ((-wide(qb) - s) / two_qa) as f32;
        usize::from(within(far)) + usize::from(within(near))
    } else {
        0
    }
}

/// A creature near the walker: its id, place and stamp radius.
#[derive(Clone, Copy, Debug)]
pub struct Near {
    pub id: u32,
    pub at: Vec3,
    pub radius: f32,
}

/// Which of `near` are in the way of a walker at `at` of stamp radius `r` toward `probe`: `CCArea::CreaturesInTheWay`
/// (0x0073F230)'s test over the list 0x0073F0E0 gave it ([`near`]), in the list's order, those not in the way taken out
/// in place (0x0073F582).
///
/// Not ported, as the game cannot reach them: the `ECDynArray` default entry for an index past the end (0x0073F35B; the
/// loop's bound is the vector's own size, read again each pass at 0x0073F59F, the index lowered after each removal at
/// 0x0073F587) and the skip of a null entry (0x0073F368; 0x0073F0E0 pushes only creatures it has, its test at
/// 0x0073F1E3). The side offset's z is the radius times the double 0.0 at 0x00ADE210 (0x0073F2C8), written as 0.0.
pub fn in_the_way(at: Vec3, r: f32, probe: Vec3, near: &[Near]) -> Vec<u32> {
    let dir = (probe - at).normalized();
    let side = Vec3::new(r * dir.y, -dir.x * r, 0.0);
    let end = probe + dir * r;
    let wide = |v: f32| f64::from(v);
    near.iter()
        .filter(|b| {
            // The offset by SUBPS (0x0073F37E); the dot's products and sums kept on the x87 stack, y first, stored as a
            // float (0x0073F398-0x0073F3BD).
            let m = b.at - at;
            let ahead = ((wide(m.y) * wide(dir.y) + wide(m.x) * wide(dir.x)) + wide(m.z) * wide(dir.z)) as f32;
            // Ahead (a NaN goes the behind way: the JP at 0x0073F3D0): the stretch's centre line, then, for a walker
            // wider than 0.2 m (a NaN radius is narrow: the JNZ at 0x0073F425), its sides.
            if ahead >= 0.0
                && (segment_meets_sphere(b.at, b.radius, at, end) > 0
                    || wide(r) > NARROW
                        && (segment_meets_sphere(b.at, b.radius, at + side, end + side) > 0
                            || segment_meets_sphere(b.at, b.radius, at - side, end - side) > 0))
            {
                return true;
            }
            // The near test (0x0073F4F2), in x and y: kept while the walker or the probe is on its disc. Each offset by SUBPS,
            // its squares summed on the x87 stack, y first, then stored as a float (0x0073F545, 0x0073F56A); the radius
            // squared stored as a float (0x0073F504).
            let flat = |p: Vec3| {
                let d = b.at - p;
                (wide(d.y) * wide(d.y) + wide(d.x) * wide(d.x)) as f32
            };
            let r2 = b.radius * b.radius;
            !(r2 < flat(at) && r2 < flat(probe))
        })
        .map(|b| b.id)
        .collect()
}

/// The creatures near a walker that 0x0073F0E0 hands 0x0073F230 (DAOLib 1e13674, PATHFINDING.md "A creature in the
/// walker's way"): none for a walker in no room (CCArea::RoomAt); else the area query's (SpatialQuerySphere, as
/// DAOLib dev/COMBAT.md's candidates: a room seen from the walker's, `view`, and a room of their own) within a 3-D centre
/// distance of its personal space and 1 m, inclusive, itself left out and any whose local CREATURE_SPAWN_DEAD is 1 or
/// more (0x0073F0E0, read whole, the call passing 0 for its party filter at 0x007A38CC and 0x007A9101). The query's entries
/// are the creatures `CCArea::RebuildCreatureTree` (0x00686C10, each world update) keeps: those of the area's list with a
/// room (+0x41C), flagged by `KDCreatureNode::SetCreature` (0x0067A2F0) dead (`CCCreature::IsDead` 0x006A3660, left out by
/// 0x00685B50), party byte and active (`CCObject::IsActive`, required).
/// The entries and their order are the tree walk's ([`crate::world::area::creature_tree::creatures_near`], `SpatialQueryNode`
/// 0x00685B50 over the tree `BuildCreatureTreeNode` 0x00685D20 made): the creatures alive and active, in their places, as the
/// frame's rebuild saw them, the nearer side of each branch first; the sphere is centred on the mover's own position (+0x120,
/// `MOVSS` of `param_1 + 0x120` into the sphere, 0x0073F0E0) and has the radius the caller gives (`param_2`); the party filter (0x0073F0E0's third argument) is 0.
pub fn near(f: &Functions<'_>, mover: u32, view: &dyn Fn(&World, u32, u32) -> bool) -> Vec<Near> {
    let Some((area, centre)) = f.game.world.get(mover).map(|o| (o.area, o.position)) else {
        return Vec::new();
    };
    if !view(f.game.world, mover, mover) {
        return Vec::new();
    }
    let reach = crate::game::combat::attack::reach::per_space(f.game.world, f.game.tables(), mover) + NEAR_PAD;
    // The query is made with the mask of the room at the mover's place (`RoomAt` of +0x120, its +0x278, 0x0073F156).
    let query = f
        .game
        .tables
        .and_then(|d| d.rooms_seen(f.game.world, mover))
        .unwrap_or(crate::world::rooms::RoomMask::ALL);
    crate::world::area::creature_tree::creatures_near(f.game.world, area, query, centre, reach)
        .into_iter()
        .filter(|&id| id != mover)
        .filter_map(|id| {
            let o = f.game.world.get(id)?;
            if o.locals
                .ints
                .get(crate::game::effects::death::SPAWN_DEAD)
                .is_some_and(|d| *d >= 1)
                || !view(f.game.world, mover, id)
            {
                return None;
            }
            Some(Near {
                id,
                at: o.position,
                radius: radius(f, id),
            })
        })
        .collect()
}

/// A creature's ghost flag (+0xC90, SetCreatureIsGhost): a ghost neither is in anyone's way nor minds anyone in its own.
fn ghost(world: &World, o: u32) -> bool {
    world.get(o).is_some_and(|o| o.creature.controller.is_ghost())
}

/// apr_base's `BumpLevel` of a creature's appearance (the appearance entry's +0xA4, filled at 0x00748443 from the column
/// hash 0x744DFB70); 0 where the table has none.
fn bump_level(f: &Functions<'_>, o: u32) -> i32 {
    let appearance = f.game.world.get(o).map_or(0, |o| o.appearance);
    f.game
        .tables
        .and_then(|d| {
            d.m2da_int(
                crate::game::combat::attack::TABLE_APPEARANCE,
                "BumpLevel",
                appearance,
                "",
            )
        })
        .unwrap_or(0)
}

/// Whether a creature can be pushed aside (0x006A8D10): one whose party byte is set (+0xC95, `creature_update::party_byte`:
/// an active party member or a non-party follower, as its last update made it) with no command queued (+0x2D4)
/// whose current command is none, a Wait or a PlayAnimation, unless it is the controlled creature in combat.
pub fn pushable(f: &Functions<'_>, b: u32, in_combat: &dyn Fn(&World, u32) -> bool) -> bool {
    if b == crate::game::party::selection::controlled(f.game.world) && in_combat(f.game.world, b) {
        return false;
    }
    if !crate::game::creature_update::party_byte(f.game.world, b) {
        return false;
    }
    f.game.world.get(b).is_some_and(|o| {
        o.commands.is_empty()
            && o.current
                .as_ref()
                .is_none_or(|c| c.kind == WAIT || c.kind == PLAY_ANIMATION)
    })
}

/// The push (0x006AC0A0): `b` gets a move to a safe spot beside the walker's line, at both personal spaces from the
/// projection of its place on the line through the walker and the probe (0x004EE610, t not clamped), looked for within
/// 5 of its personal spaces (GetSafeLocation 0x0073E370: reachable 0, on the ground, no creature check). Queued in front
/// with a hard clear (override 2), running, flag 6 clear, flag 9 set, player-issued (QueueNewCommand's fifth argument 1,
/// which raises EVENT_TYPE_PLAYER_COMMAND_ADDED in QueueCommand 0x0073CD10 and nothing else) (0x0069EF30 from
/// 0x006AC20B). Answers whether it was pushed.
fn push(
    f: &mut Functions<'_>,
    mover: u32,
    at: Vec3,
    probe: Vec3,
    b: u32,
    in_combat: &dyn Fn(&World, u32) -> bool,
) -> bool {
    if !pushable(f, b, in_combat) {
        return false;
    }
    let Some((there, area, facing)) = f.game.world.get(b).map(|o| (o.position, o.area, o.facing())) else {
        return false;
    };
    let p = project_on_line(at, probe, there);
    let away = ((there - p).normalized() + (there - at).normalized()).normalized();
    let spaces = crate::game::combat::attack::reach::per_space(f.game.world, f.game.tables(), mover)
        + crate::game::combat::attack::reach::per_space(f.game.world, f.game.tables(), b);
    let spot = p + (away * spaces);
    let reach = PUSH_REACH * crate::game::combat::attack::reach::per_space(f.game.world, f.game.tables(), b);
    let probe_b = f.safe_probe(b, false);
    let Some(Some(found)) = f.game.tables.and_then(|d| d.snap_location(spot, reach, None, &probe_b)) else {
        return false;
    };
    // QueueMoveToLocation (CALL 0x006AC20B, its arguments pushed at 0x006AC1EC-0x006AC202): run 1, distance 0, flag 6 clear,
    // delay 0, front 1, static 0, player issued 1, override 2, flag 9 set, flag 12 clear. QueueNewCommand raises
    // PLAYER_COMMAND_ADDED on the pushed creature's script ahead of the clear, as for any player's command.
    crate::game::party::follow::queue_move_to_location(
        &mut f.game,
        b,
        Location {
            area,
            position: found,
            facing,
            orientation: None,
        },
        crate::game::party::follow::QueuedMove {
            run: true,
            distance: 0.0,
            player: false,
            delay_ms: 0,
            front: true,
            is_static: false,
            player_issued: true,
            behaviour: HARD_CLEAR,
            pushed: true,
            follow: false,
        },
    )
}

/// 0x007A3810's loop out of combat over the creatures in the way (`list`, 0x0073F230's order): who blocks, who is pushed
/// aside, and the follow move's end. `follow` is the walker's command's flag 12. Party is the party byte of each
/// (`InPartyByte` 0x0069F140 at 0x007A38EC and 0x007A3954, [`crate::game::creature_update::party_byte`]): a non-party follower
/// counts, and a creature whose update has not set it does not.
pub fn judge(
    f: &mut Functions<'_>,
    mover: u32,
    at: Vec3,
    probe: Vec3,
    list: &[u32],
    follow: bool,
    in_combat: &dyn Fn(&World, u32) -> bool,
) -> Verdict {
    let mover_in_party = crate::game::creature_update::party_byte(f.game.world, mover);
    let mover_bump = bump_level(f, mover);
    let controlled = crate::game::party::selection::controlled(f.game.world);
    let mut blocked = false;
    for &b in list {
        if ghost(f.game.world, b) {
            continue;
        }
        let b_in_party = crate::game::creature_update::party_byte(f.game.world, b);
        let pushed = if !mover_in_party {
            b_in_party && bump_level(f, b) <= mover_bump && push(f, mover, at, probe, b, in_combat)
        } else if !b_in_party {
            false
        } else if b != controlled {
            push(f, mover, at, probe, b, in_combat)
        } else if follow {
            return Verdict::Done;
        } else {
            false
        };
        blocked |= !pushed;
    }
    if blocked { Verdict::Blocked } else { Verdict::Clear }
}

/// The reaction (0x007A3A20) to `list` (the whole of 0x0073F230's, the pushed ones still in it; its first entry is the
/// one minded): only from state 0, the walker and that creature not ghosts. Two active party members: the controlled
/// one searches again, a walker meeting the controlled one waits, else the lower formation slot (0x00631D90 against the
/// controlled creature) searches again and the other waits. Otherwise a roll of 100 (0x0053DF70) at most
/// 50 - 20 (n - 1) searches again, else a wait of 200 to 399 ms (0x00A62AE0). The roll is drawn from the shared stream
/// (0x00C31994, [`crate::random::Randoms::random_below`]) and the wait from its own (0x00C4C364,
/// [`crate::random::Randoms::random_wait_ms`]), as the exe's two LCGs.
pub fn react(world: &mut World, blocked: &mut Blocked, mover: u32, list: &[u32]) {
    let Some(&b) = list.first() else {
        return;
    };
    if ghost(world, mover) || ghost(world, b) || *blocked != Blocked::Clear {
        return;
    }
    let wait = |world: &mut World| Blocked::Waiting(world.random.random_wait_ms());
    if crate::game::party::membership::in_party(world, mover) && crate::game::party::membership::in_party(world, b) {
        let controlled = crate::game::party::selection::controlled(world);
        *blocked = if mover == controlled {
            Blocked::Repath
        } else if b == controlled {
            wait(world)
        } else if crate::game::party::follow::slot_raw(world, mover, controlled)
            < crate::game::party::follow::slot_raw(world, b, controlled)
        {
            Blocked::Repath
        } else {
            wait(world)
        };
        return;
    }
    let n = list.len() as i32;
    let roll = world.random.random_below(REPATH_ROLL_RANGE) as i32; // RandomBelow 0x0053DF70
    *blocked = if roll <= REPATH_CHANCE - (n - 1) * REPATH_LESS_EACH {
        Blocked::Repath
    } else {
        wait(world)
    };
}

/// One run of the move update's in-the-way step for a walker at `at` whose next waypoint is `delta` away: out of combat
/// 0x007A3810 (a ghost walker minds no one) then, on 1, 0x007A3A20; in combat 0x007A8FF0, with no ghost test of its own,
/// the list straight to the reaction (whose own tests leave a ghost alone). `in_combat` is 0x006A2580 of any creature;
/// `view` whether a creature's room is seen from another's (and, of itself, that it is in a room).
pub fn step(
    f: &mut Functions<'_>,
    mover: u32,
    at: Vec3,
    delta: Vec3,
    follow: bool,
    fighting: bool,
    blocked: &mut Blocked,
    in_combat: &dyn Fn(&World, u32) -> bool,
    view: &dyn Fn(&World, u32, u32) -> bool,
) -> Verdict {
    if !fighting && ghost(f.game.world, mover) {
        return Verdict::Clear;
    }
    let probe = probe(at, delta);
    let near = near(f, mover, view);
    let list = in_the_way(at, radius(f, mover), probe, &near);
    if fighting {
        react(f.game.world, blocked, mover, &list);
        return if list.is_empty() {
            Verdict::Clear
        } else {
            Verdict::Blocked
        };
    }
    let verdict = judge(f, mover, at, probe, &list, follow, in_combat);
    if verdict == Verdict::Blocked {
        react(f.game.world, blocked, mover, &list);
    }
    verdict
}

/// The keys' drive's call (`CSSubActionHandler::Drive` 0x007A8C20 at 0x007A8F3A): 0x007A3810 over the creatures in the way
/// of the drive's direction (its probe a quarter metre ahead, the unit direction having a 2-D length of 1), every frame the
/// drive runs, so a party member in the way is pushed aside as it is for a move's walk. The drive ignores the answer: it
/// neither waits nor searches (the reaction 0x007A3A20 is the move update's, 0x007A95DF), a creature that cannot be pushed
/// aside is left to the controller's capsule.
pub fn drive(
    f: &mut Functions<'_>,
    mover: u32,
    at: Vec3,
    direction: Vec3,
    in_combat: &dyn Fn(&World, u32) -> bool,
    view: &dyn Fn(&World, u32, u32) -> bool,
) {
    if ghost(f.game.world, mover) {
        return;
    }
    let probe = probe(at, direction);
    let near = near(f, mover, view);
    let list = in_the_way(at, radius(f, mover), probe, &near);
    judge(f, mover, at, probe, &list, false, in_combat);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::commands::{CommandData, FLAG_RUN, MOVE_TO_LOCATION};
    use crate::math::Vec2;
    use crate::world::state::object::ObjectType;

    fn disc(id: u32, at: Vec3, radius: f32) -> Near {
        Near { id, at, radius }
    }

    #[test]
    fn the_probe_goes_a_quarter_metre_at_most() {
        assert_eq!(probe(Vec3::ZERO, Vec3::new(0.0, 3.0, 0.0)), Vec3::new(0.0, 0.25, 0.0));
        // The step is the xy length's, the direction 3-D: a waypoint 0.1 m away and 0.1 m up moves the probe 0.1 m along
        // the slope.
        let p = probe(Vec3::ZERO, Vec3::new(0.1, 0.0, 0.1));
        assert!(
            (p.x - 0.1 / 2f32.sqrt()).abs() < 1e-6 && (p.z - 0.1 / 2f32.sqrt()).abs() < 1e-6,
            "{p:?}"
        );
        // On the waypoint: Normalized's (1, 0, 0), a step of 0.
        assert_eq!(probe(Vec3::new(1.0, 2.0, 0.0), Vec3::ZERO), Vec3::new(1.0, 2.0, 0.0));
        assert_eq!(Vec3::new(0.0, 0.0005, 0.0).normalized(), Vec3::new(1.0, 0.0, 0.0));
        let p = probe(Vec3::new(1.0, 1.0, 0.0), Vec3::new(0.1, 0.0, 0.0));
        assert!((p.x - 1.1).abs() < 1e-6 && p.y == 1.0);
    }

    #[test]
    fn a_creature_on_the_stretch_ahead_is_in_the_way() {
        let at = Vec3::ZERO;
        let p = probe(at, Vec3::new(0.0, 2.0, 0.0));
        // The stretch runs to the probe and the walker's radius beyond, 0.25 + 0.21 = 0.46; a human's disc of 0.21 meets
        // it from 0.6 m, not from 0.8 m.
        let list = in_the_way(
            at,
            0.21,
            p,
            &[
                disc(5, Vec3::new(0.0, 0.6, 0.0), 0.21),
                disc(6, Vec3::new(0.0, 0.8, 0.0), 0.21),
            ],
        );
        assert_eq!(list, vec![5]);
    }

    /// 0x0073F230: a walker wider than 0.2 m tests a line to each side of its stretch too (0x0073F481, 0x0073F4DC), so a
    /// creature only a side line meets is in its way, on either side.
    #[test]
    fn creatures_in_the_way_0x0073f230_a_wide_walker_minds_both_sides() {
        let at = Vec3::ZERO;
        let p = probe(at, Vec3::new(0.0, 2.0, 0.0));
        // 0.3 m off the line, its disc 0.15: the centre line misses it; the side lines, 0.21 off, meet it.
        let right = disc(5, Vec3::new(0.3, 0.3, 0.0), 0.15);
        let left = disc(6, Vec3::new(-0.3, 0.3, 0.0), 0.15);
        assert_eq!(in_the_way(at, 0.21, p, &[right, left]), vec![5, 6]);
    }

    /// 0x0073F230: the radius is compared with the double 0.2 (`FCOMP double` 0x00AF7608 at 0x0073F415, the `JNZ` at
    /// 0x0073F425 taking less and equal). The float nearest 0.2 is above it, so that walker minds its sides; the float
    /// next below tests its centre line alone.
    #[test]
    fn creatures_in_the_way_0x0073f230_a_narrow_walker_tests_its_centre_line_alone() {
        let at = Vec3::ZERO;
        let p = probe(at, Vec3::new(0.0, 2.0, 0.0));
        let off = disc(5, Vec3::new(0.3, 0.3, 0.0), 0.15);
        let nearest = NARROW as f32;
        assert_eq!(in_the_way(at, nearest, p, &[off]), vec![5]);
        let below = f32::from_bits(nearest.to_bits() - 1);
        assert!(in_the_way(at, below, p, &[off]).is_empty());
    }

    /// 0x0073F230: a creature no line meets is kept while the probe is on its disc in x and y (0x0073F556-0x0073F579), z
    /// not counted; the test is of the probe, not of the stretch's end a radius past it.
    #[test]
    fn creatures_in_the_way_0x0073f230_the_probe_on_a_disc_keeps_it_whatever_its_height() {
        let at = Vec3::ZERO;
        let p = probe(at, Vec3::new(0.0, 2.0, 0.0));
        // 5 m overhead, so no line meets its sphere; over the probe, the walker 0.25 m off its 0.2 m disc.
        assert_eq!(
            in_the_way(at, 0.21, p, &[disc(5, Vec3::new(0.0, 0.25, 5.0), 0.2)]),
            vec![5]
        );
        // Over the stretch's end, 0.21 m past the probe: neither the walker nor the probe is on its disc.
        assert!(in_the_way(at, 0.21, p, &[disc(5, Vec3::new(0.0, 0.46, 5.0), 0.2)]).is_empty());
    }

    /// `CCArea::CreaturesInTheWay` (0x0073F230): the list keeps 0x0073F0E0's order, those not in the way taken out in place
    /// (0x0073F582), not sorted by id.
    #[test]
    fn creatures_in_the_way_0x0073f230_keeps_the_near_lists_order() {
        let at = Vec3::ZERO;
        let p = probe(at, Vec3::new(0.0, 2.0, 0.0));
        let list = in_the_way(
            at,
            0.21,
            p,
            &[
                disc(9, Vec3::new(0.0, 0.6, 0.0), 0.21),
                disc(7, Vec3::new(0.0, -0.5, 0.0), 0.21),
                disc(3, Vec3::new(0.0, 0.3, 0.0), 0.21),
            ],
        );
        assert_eq!(list, vec![9, 3]);
    }

    /// 0x0073F230: a creature square beside the walker (a dot of exactly 0) goes the ahead way (`TEST AH, 0x41` / `JP` at
    /// 0x0073F3CD), so a wide walker's side line meeting it keeps it; a hair behind, only an overlap would.
    #[test]
    fn creatures_in_the_way_0x0073f230_a_dot_of_zero_is_ahead() {
        let at = Vec3::ZERO;
        let p = probe(at, Vec3::new(0.0, 2.0, 0.0));
        // 0.3 m to the side, its disc 0.15: off the walker's place; the side line 0.21 off meets it.
        assert_eq!(
            in_the_way(at, 0.21, p, &[disc(5, Vec3::new(0.3, 0.0, 0.0), 0.15)]),
            vec![5]
        );
        assert!(in_the_way(at, 0.21, p, &[disc(5, Vec3::new(0.3, -0.01, 0.0), 0.15)]).is_empty());
    }

    /// 0x0073F230: the overlap test is inclusive: the walker on the rim of the disc keeps it (`JNZ` at 0x0073F554 takes
    /// equal).
    #[test]
    fn creatures_in_the_way_0x0073f230_the_walker_on_the_rim_keeps_it() {
        let at = Vec3::ZERO;
        let p = probe(at, Vec3::new(0.0, 2.0, 0.0));
        assert_eq!(
            in_the_way(at, 0.21, p, &[disc(5, Vec3::new(0.0, -0.2, 0.0), 0.2)]),
            vec![5]
        );
        assert!(in_the_way(at, 0.21, p, &[disc(5, Vec3::new(0.0, -0.2, 0.0), 0.19)]).is_empty());
    }

    /// 0x0073F230: the ahead dot is summed y, x, z with each product whole (the x87 stack, 0x0073F398-0x0073F3BD) and
    /// rounded once: where each product rounded to a float first would sum to 0 (ahead) but the whole sum is under 0, the
    /// creature is behind, and a side line meeting its disc does not keep it.
    #[test]
    fn creatures_in_the_way_0x0073f230_the_dot_is_rounded_once() {
        let at = Vec3::ZERO;
        let p = probe(at, Vec3::new(3.0, 4.0, 0.0));
        let dir = (p - at).normalized();
        let wide = |v: f32| f64::from(v);
        // A creature almost square beside the walker, 0.3 m off to its right, nudged a float at a time about that place
        // until the per-product float dot is not negative while the whole one is.
        let side = Vec3::new(dir.y, -dir.x, 0.0) * 0.3;
        let nudge = |v: f32, k: i32| f32::from_bits(v.to_bits().wrapping_add_signed(k));
        let m = (-200..=200)
            .flat_map(|i| (-200..=200).map(move |j| (i, j)))
            .map(|(i, j)| Vec3::new(nudge(side.x, i), nudge(side.y, j), 0.0))
            .find(|m| {
                let narrow = m.y * dir.y + m.x * dir.x;
                let whole = (wide(m.y) * wide(dir.y) + wide(m.x) * wide(dir.x)) as f32;
                narrow >= 0.0 && whole < 0.0
            })
            .expect("a dot that rounding each product would flip");
        // Behind: neither the walker nor the probe is on its disc, and the side line that meets it is not tried.
        assert!(in_the_way(at, 0.21, p, &[disc(5, m, 0.15)]).is_empty());
    }

    /// 0x0073F230: the overlap's flat distance is y² + x² summed whole and rounded once to a float (0x0073F545), against
    /// the radius squared rounded to a float (0x0073F504). Where that distance and the sum of the squares each rounded to
    /// a float differ, a disc whose radius squared is the lesser of the two tells them apart: the creature is kept (the
    /// walker on its rim) when the once-rounded distance is the lesser, taken out when it is the greater.
    #[test]
    fn creatures_in_the_way_0x0073f230_the_flat_distance_is_rounded_once() {
        let at = Vec3::ZERO;
        let p = probe(at, Vec3::new(0.0, 2.0, 0.0));
        let wide = |v: f32| f64::from(v);
        // Behind the walker (only the overlap test), about 0.2 m away, the probe well off its disc.
        let y = -0.17f32;
        let mut x = 0.1f32;
        let mut found = None;
        for _ in 0..100_000 {
            x = f32::from_bits(x.to_bits() + 1);
            let each = x * x + y * y;
            let whole = (wide(y) * wide(y) + wide(x) * wide(x)) as f32;
            if whole == each {
                continue;
            }
            // A radius whose float square is the lesser of the two.
            let lesser = whole.min(each);
            let r = lesser.sqrt();
            if r * r == lesser {
                found = Some((Vec3::new(x, y, 0.0), r, whole == lesser));
                break;
            }
        }
        let (b, r, kept) = found.expect("a flat distance whose two roundings differ about a float square");
        let list = in_the_way(at, 0.21, p, &[disc(5, b, r)]);
        assert_eq!(list, if kept { vec![5] } else { Vec::new() });
    }

    #[test]
    fn behind_only_an_overlap_counts() {
        let at = Vec3::ZERO;
        let p = probe(at, Vec3::new(0.0, 2.0, 0.0));
        assert!(in_the_way(at, 0.21, p, &[disc(5, Vec3::new(0.0, -0.5, 0.0), 0.21)]).is_empty());
        assert_eq!(
            in_the_way(at, 0.21, p, &[disc(5, Vec3::new(0.0, -0.1, 0.0), 0.21)]),
            vec![5]
        );
    }

    #[test]
    fn the_clock_waits_then_asks_a_search_and_settles_then_clears() {
        let mut b = Blocked::Waiting(30);
        assert!(b.tick(16));
        assert!(b.tick(16));
        assert_eq!(b, Blocked::Waiting(-2));
        assert!(!b.tick(16));
        assert_eq!(b, Blocked::Repath);
        b.searched();
        assert_eq!(b, Blocked::Settling(SETTLE_MS));
        for _ in 0..13 {
            b.tick(16);
        }
        assert_eq!(b, Blocked::Settling(SETTLE_MS - 13 * 16));
        b.tick(16);
        b.tick(16);
        assert_eq!(b, Blocked::Clear);
    }

    /// `CCCreature::UpdateMovement` (0x006BB8D0..0x006BB8D9): a wait with its timer at 1 or more counts it down by the tick's
    /// milliseconds, to below 0 if the tick is longer, and answers that the walk is to stand (DropWalk 0x006A2A20).
    #[test]
    fn update_movement_counts_a_wait_with_time_left_down_by_the_ticks_milliseconds() {
        let mut b = Blocked::Waiting(1);
        assert!(b.tick(16));
        assert_eq!(b, Blocked::Waiting(-15));
        let mut b = Blocked::Waiting(399);
        assert!(b.tick(0));
        assert_eq!(b, Blocked::Waiting(399));
    }

    /// `CCCreature::UpdateMovement` (0x006BB8EE): a wait whose timer is under 1 turns to state 2 without counting down, and
    /// asks no drop of the walk.
    #[test]
    fn update_movement_turns_a_run_out_wait_to_a_search() {
        for t in [0, -1, -400] {
            let mut b = Blocked::Waiting(t);
            assert!(!b.tick(16), "{t}");
            assert_eq!(b, Blocked::Repath);
            assert_eq!(b.state(), 2);
        }
    }

    /// `CCCreature::UpdateMovement` (0x006BB8DC): the drop of the walk is asked on every tick of a wait with time left, not
    /// once; the countdown goes on whether the walk is dropped or not.
    #[test]
    fn update_movement_asks_the_walk_dropped_every_tick_of_a_wait() {
        let mut b = Blocked::Waiting(50);
        let asked: Vec<bool> = (0..5).map(|_| b.tick(16)).collect();
        assert_eq!(asked, vec![true, true, true, true, false]);
        assert_eq!(b, Blocked::Repath);
    }

    /// `CCCreature::UpdateMovement` (0x006BB8F6..0x006BB909): a settling with time left counts down, one under 1 clears; neither
    /// asks a drop. States 0 and 2 are not touched.
    #[test]
    fn update_movement_counts_a_settling_down_then_clears_and_leaves_the_rest() {
        let mut b = Blocked::Settling(1);
        assert!(!b.tick(16));
        assert_eq!(b, Blocked::Settling(-15));
        assert!(!b.tick(16));
        assert_eq!(b, Blocked::Clear);
        assert_eq!(b.state(), 0);
        let mut b = Blocked::Settling(0);
        assert!(!b.tick(16));
        assert_eq!(b, Blocked::Clear);
        for other in [Blocked::Clear, Blocked::Repath] {
            let mut b = other;
            assert!(!b.tick(16));
            assert_eq!(b, other);
        }
    }

    fn creature(world: &mut World, at: Vec3) -> u32 {
        let o = world.add(ObjectType::Creature, "c", "c", 1, at);
        world.get_mut(o).unwrap().active = true;
        o
    }

    fn member(world: &mut World, at: Vec3) -> u32 {
        let o = creature(world, at);
        crate::game::party::membership::set_follower_state(world, o, 1);
        // Its party byte (+0xC95), as its update makes it.
        crate::game::creature_update::refresh_party_byte(world, o);
        o
    }

    #[test]
    fn strangers_roll_to_wait_or_search_again_by_how_many_are_in_the_way() {
        let mut world = World::default();
        let [a, b, c, d, e] = [(); 5].map(|_| creature(&mut world, Vec3::ZERO));
        // Four or more in the way: 50 - 60 < 0, never a re-path.
        for _ in 0..50 {
            let mut blocked = Blocked::Clear;
            react(&mut world, &mut blocked, a, &[b, c, d, e]);
            assert!(
                matches!(blocked, Blocked::Waiting(t) if (200..400).contains(&t)),
                "{blocked:?}"
            );
        }
        // One: 51 out of 100.
        let repaths = (0..400)
            .filter(|_| {
                let mut blocked = Blocked::Clear;
                react(&mut world, &mut blocked, a, &[b]);
                blocked == Blocked::Repath
            })
            .count();
        assert!((140..270).contains(&repaths), "{repaths}");
        // Only from state 0.
        let mut settling = Blocked::Settling(100);
        react(&mut world, &mut settling, a, &[b]);
        assert_eq!(settling, Blocked::Settling(100));
    }

    #[test]
    fn a_ghost_neither_minds_nor_is_minded() {
        let mut world = World::default();
        let (a, b) = (creature(&mut world, Vec3::ZERO), creature(&mut world, Vec3::ZERO));
        world.get_mut(b).unwrap().creature.controller.ghost = 1;
        let mut blocked = Blocked::Clear;
        react(&mut world, &mut blocked, a, &[b]);
        assert_eq!(blocked, Blocked::Clear);
        let mut f = crate::scripting::delivery::functions(&mut world);
        assert_eq!(
            judge(
                &mut f,
                a,
                Vec3::ZERO,
                Vec3::new(0.0, 0.25, 0.0),
                &[b],
                false,
                &|_, _| false
            ),
            Verdict::Clear
        );
    }

    /// `MoveUpdate` 0x007A9130's walk part (0x007A959B-0x007A95F6): out of combat `HandleCreaturesInTheWay` 0x007A3810 minds
    /// no one for a ghost walker; in combat the creatures in the way go straight to `CreaturesInTheWayInCombat` 0x007A8FF0,
    /// which has no ghost test of its own.
    #[test]
    fn move_update_0x007a9130_a_ghost_walker_minds_its_way_only_in_combat() {
        let mut world = World::default();
        let walker = creature(&mut world, Vec3::ZERO);
        world.party_state.selection.put(&[walker]);
        world.get_mut(walker).unwrap().creature.controller.ghost = 1;
        let _ahead = creature(&mut world, Vec3::new(0.0, 0.5, 0.0));
        crate::world::area::creature_tree::rebuild_creature_trees(&mut world, &|_, _, _| true, &|_, _| {
            crate::world::rooms::RoomMask::ALL
        });
        let mut f = crate::scripting::delivery::functions(&mut world);
        let delta = Vec3::new(0.0, 1.0, 0.0);
        let mut blocked = Blocked::Clear;
        let out_of_combat = step(
            &mut f,
            walker,
            Vec3::ZERO,
            delta,
            false,
            false,
            &mut blocked,
            &|_, _| false,
            &|_, _, _| true,
        );
        assert_eq!(out_of_combat, Verdict::Clear);
        assert_eq!(blocked, Blocked::Clear);
        let in_combat = step(
            &mut f,
            walker,
            Vec3::ZERO,
            delta,
            false,
            true,
            &mut blocked,
            &|_, _| true,
            &|_, _, _| true,
        );
        assert_eq!(in_combat, Verdict::Blocked);
        // The reaction's own ghost test leaves the walker's state alone.
        assert_eq!(blocked, Blocked::Clear);
    }

    #[test]
    fn a_stranger_blocks_and_a_follow_move_meeting_the_controlled_one_is_done() {
        let mut world = World::default();
        let hero = world.hero();
        let follower = member(&mut world, Vec3::ZERO);
        let stranger = creature(&mut world, Vec3::new(0.0, 0.5, 0.0));
        crate::game::party::selection::restore_selected(&mut world, hero, hero);
        crate::game::creature_update::refresh_party_byte(&mut world, hero);
        let mut f = crate::scripting::delivery::functions(&mut world);
        let (at, p) = (Vec3::ZERO, Vec3::new(0.0, 0.25, 0.0));
        assert_eq!(
            judge(&mut f, follower, at, p, &[stranger], true, &|_, _| false),
            Verdict::Blocked
        );
        assert_eq!(
            judge(&mut f, follower, at, p, &[hero], true, &|_, _| false),
            Verdict::Done
        );
        // Not a follow move: the controlled one blocks.
        assert_eq!(
            judge(&mut f, follower, at, p, &[hero], false, &|_, _| false),
            Verdict::Blocked
        );
        // A stranger walking into the hero (BumpLevel 0 to 0 here): pushed only where a safe spot is found; with no data
        // none is, and it blocks.
        assert_eq!(
            judge(&mut f, stranger, at, p, &[hero], false, &|_, _| false),
            Verdict::Blocked
        );
    }

    #[test]
    fn between_party_members_control_then_slot_decide() {
        let mut world = World::default();
        let hero = world.hero();
        let one = member(&mut world, Vec3::ZERO);
        let two = member(&mut world, Vec3::ZERO);
        crate::game::party::selection::restore_selected(&mut world, hero, hero);
        let mut blocked = Blocked::Clear;
        react(&mut world, &mut blocked, hero, &[one]);
        assert_eq!(blocked, Blocked::Repath);
        let mut blocked = Blocked::Clear;
        react(&mut world, &mut blocked, one, &[hero]);
        assert!(matches!(blocked, Blocked::Waiting(_)));
        // The lower slot searches again, the higher waits.
        let (low, high) = if crate::game::party::follow::slot_raw(&world, one, hero)
            < crate::game::party::follow::slot_raw(&world, two, hero)
        {
            (one, two)
        } else {
            (two, one)
        };
        let mut blocked = Blocked::Clear;
        react(&mut world, &mut blocked, low, &[high]);
        assert_eq!(blocked, Blocked::Repath);
        let mut blocked = Blocked::Clear;
        react(&mut world, &mut blocked, high, &[low]);
        assert!(matches!(blocked, Blocked::Waiting(_)));
    }

    /// Tables with every PerSpace 0.35 and the BumpLevel by appearance (1: 100, 2: 120); the safe spot is the one asked
    /// for, the reach noted.
    struct Tables(std::cell::Cell<f32>);

    impl crate::world::game::Data for Tables {
        fn m2da_int(&self, _: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (column == "BumpLevel").then_some(if row == 2 { 120 } else { 100 })
        }
        fn m2da_float(&self, _: i32, column: &str, _: i32, _: &str) -> Option<f32> {
            (column == "PerSpace").then_some(0.35)
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn snap_location(
            &self,
            at: Vec3,
            reach: f32,
            toward: Option<Vec2>,
            _: &crate::world::placement::SafeProbe,
        ) -> Option<Option<Vec3>> {
            assert!(toward.is_none());
            self.0.set(reach);
            Some(Some(at))
        }
    }

    #[test]
    fn a_party_member_in_the_way_is_pushed_aside_to_a_safe_spot() {
        let mut world = World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().active = true;
        let one = member(&mut world, Vec3::new(0.1, 0.5, 0.0));
        crate::game::party::selection::restore_selected(&mut world, hero, hero);
        crate::game::creature_update::refresh_party_byte(&mut world, hero);
        let tables = Tables(std::cell::Cell::new(0.0));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        let (at, p) = (Vec3::ZERO, Vec3::new(0.0, 0.25, 0.0));
        // The controlled hero walking into an idle member: pushed, so nothing blocks.
        assert_eq!(judge(&mut f, hero, at, p, &[one], false, &|_, _| false), Verdict::Clear);
        assert!((tables.0.get() - 5.0 * 0.35).abs() < 1e-6);
        let o = world.get(one).unwrap();
        let moved = o.commands.front().expect("the push's move");
        assert_eq!(moved.kind, MOVE_TO_LOCATION);
        assert!(moved.flag(FLAG_RUN) && moved.flag(FLAG_PUSHED) && !moved.flag(crate::game::commands::FLAG_PLAYER));
        assert!(!moved.flag(FLAG_FOLLOW));
        // At both personal spaces (0.7) from its projection P = (0, 0.5), along the sum of the ways from P and from the
        // walker to it: (1, 0) + (0.196, 0.981), normalized.
        let spot = moved.location.unwrap().position;
        let away = [1.0 + 0.1 / 0.26f32.sqrt(), 0.5 / 0.26f32.sqrt()];
        let l = away[0].hypot(away[1]);
        let want = [0.7 * away[0] / l, 0.5 + 0.7 * away[1] / l];
        assert!(
            (spot.x - want[0]).abs() < 1e-5 && (spot.y - want[1]).abs() < 1e-5,
            "{spot:?} {want:?}"
        );
    }

    /// The push's `QueueMoveToLocation` (0x0069EF30 from 0x006AC20B, its arguments pushed at 0x006AC1EC-0x006AC202): run 1,
    /// distance 0 (FLDZ), flag 6 clear, delay 0, front 1, static 0, player issued 1 (PLAYER_COMMAND_ADDED on the pushed
    /// creature), flag 9 set, flag 12 clear, the place vector 0 alone.
    #[test]
    fn queue_move_to_location_0x0069ef30_takes_the_push_asides_arguments() {
        let mut world = World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().active = true;
        let one = member(&mut world, Vec3::new(0.1, 0.5, 0.0));
        crate::game::party::selection::restore_selected(&mut world, hero, hero);
        let tables = Tables(std::cell::Cell::new(0.0));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        let (at, p) = (Vec3::ZERO, Vec3::new(0.0, 0.25, 0.0));
        assert_eq!(judge(&mut f, hero, at, p, &[one], false, &|_, _| false), Verdict::Clear);
        let moved = world
            .get(one)
            .unwrap()
            .commands
            .front()
            .cloned()
            .expect("the push's move");
        assert_eq!(moved.kind, MOVE_TO_LOCATION);
        assert!(moved.player_issued && !moved.is_static);
        assert!(moved.flag(FLAG_RUN) && moved.flag(FLAG_PUSHED));
        assert!(!moved.flag(crate::game::commands::FLAG_PLAYER) && !moved.flag(FLAG_FOLLOW));
        assert_eq!(moved.floats.first(), Some(&0.0));
        assert_eq!(moved.ints[crate::game::party::follow::MOVE_DELAY], 0);
        assert_eq!(moved.to_saved().data.vectors().len(), 1);
        let raised: Vec<(u32, i32)> = std::iter::from_fn(|| world.next_given())
            .map(|q| (q.event.target, q.event.kind))
            .collect();
        assert!(raised.contains(&(one, crate::game::commands::PLAYER_COMMAND_ADDED)));
    }

    #[test]
    fn a_point_projects_to_the_foot_of_its_perpendicular_on_the_line() {
        assert_eq!(
            project_on_line(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0), Vec3::new(1.0, 3.0, 0.0)),
            Vec3::new(1.0, 0.0, 0.0)
        );
        assert_eq!(
            project_on_line(
                Vec3::new(1.0, 1.0, 1.0),
                Vec3::new(1.0, 1.0, 3.0),
                Vec3::new(4.0, 5.0, 2.0)
            ),
            Vec3::new(1.0, 1.0, 2.0)
        );
        // A point on the line comes back as itself.
        assert_eq!(
            project_on_line(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0), Vec3::new(0.5, 0.0, 0.0)),
            Vec3::new(0.5, 0.0, 0.0)
        );
    }

    #[test]
    fn the_projection_runs_past_either_end_of_the_segment() {
        assert_eq!(
            project_on_line(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0), Vec3::new(5.0, 1.0, 0.0)),
            Vec3::new(5.0, 0.0, 0.0)
        );
        assert_eq!(
            project_on_line(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0), Vec3::new(-3.0, 2.0, 0.0)),
            Vec3::new(-3.0, 0.0, 0.0)
        );
    }

    #[test]
    fn a_line_of_no_length_projects_everything_onto_its_start() {
        assert_eq!(
            project_on_line(
                Vec3::new(1.0, 2.0, 3.0),
                Vec3::new(1.0, 2.0, 3.0),
                Vec3::new(7.0, 8.0, 9.0)
            ),
            Vec3::new(1.0, 2.0, 3.0)
        );
    }

    #[test]
    fn a_nan_length_divides_rather_than_falling_back_to_the_start() {
        // |b - a|² is NaN: the zero test fails, t = NaN, and x (whose direction is 1) is NaN, not a's 0.
        let p = project_on_line(Vec3::ZERO, Vec3::new(1.0, f32::NAN, 0.0), Vec3::new(1.0, 0.0, 0.0));
        assert!(p.x.is_nan(), "{p:?}");
    }

    #[test]
    fn the_2d_length_is_x_and_y_alone() {
        assert_eq!(length_2d(Vec3::new(3.0, 4.0, 0.0)), 5.0);
        assert_eq!(length_2d(Vec3::new(3.0, 4.0, 100.0)), 5.0);
        assert_eq!(length_2d(Vec3::new(3.0, 4.0, f32::NAN)), 5.0);
    }

    #[test]
    fn the_2d_length_ignores_signs() {
        assert_eq!(length_2d(Vec3::new(-3.0, -4.0, 0.0)), 5.0);
        assert_eq!(length_2d(Vec3::new(3.0, -4.0, 0.0)), 5.0);
    }

    #[test]
    fn the_zero_vector_has_no_2d_length() {
        assert_eq!(length_2d(Vec3::ZERO), 0.0);
    }

    #[test]
    fn a_sum_of_squares_past_a_float_is_infinite() {
        // 4e38 is past f32::MAX: the sum is stored as a float before the root.
        assert_eq!(length_2d(Vec3::new(2e19, 0.0, 0.0)), f32::INFINITY);
        assert_eq!(length_2d(Vec3::new(0.0, -2e19, 0.0)), f32::INFINITY);
    }

    #[test]
    fn a_nan_in_x_or_y_is_a_nan_length_even_beside_an_infinity() {
        assert!(length_2d(Vec3::new(f32::NAN, 1.0, 0.0)).is_nan());
        assert!(length_2d(Vec3::new(1.0, f32::NAN, 0.0)).is_nan());
        assert!(length_2d(Vec3::new(f32::INFINITY, f32::NAN, 0.0)).is_nan());
    }

    const O: Vec3 = Vec3::ZERO;

    #[test]
    fn a_segment_through_the_sphere_meets_it_twice() {
        assert_eq!(
            segment_meets_sphere(O, 1.0, Vec3::new(-2.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)),
            2
        );
    }

    #[test]
    fn a_segment_from_inside_to_outside_meets_it_once_either_way() {
        assert_eq!(segment_meets_sphere(O, 1.0, Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0)), 1);
        assert_eq!(segment_meets_sphere(O, 1.0, Vec3::new(2.0, 0.0, 0.0), Vec3::ZERO), 1);
    }

    #[test]
    fn roots_off_the_segment_do_not_count() {
        // Wholly inside.
        assert_eq!(
            segment_meets_sphere(O, 1.0, Vec3::new(-0.5, 0.0, 0.0), Vec3::new(0.5, 0.0, 0.0)),
            0
        );
        // The line crosses only before a, or only beyond b.
        assert_eq!(
            segment_meets_sphere(O, 1.0, Vec3::new(2.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0)),
            0
        );
        assert_eq!(
            segment_meets_sphere(O, 1.0, Vec3::new(-3.0, 0.0, 0.0), Vec3::new(-2.0, 0.0, 0.0)),
            0
        );
    }

    #[test]
    fn a_line_that_misses_meets_it_nowhere() {
        assert_eq!(
            segment_meets_sphere(O, 1.0, Vec3::new(-2.0, 2.0, 0.0), Vec3::new(2.0, 2.0, 0.0)),
            0
        );
    }

    #[test]
    fn a_tangent_counts_once_where_its_touch_is_on_the_segment() {
        assert_eq!(
            segment_meets_sphere(O, 1.0, Vec3::new(-2.0, 1.0, 0.0), Vec3::new(2.0, 1.0, 0.0)),
            1
        );
        // The touch at t = -1, before a.
        assert_eq!(
            segment_meets_sphere(O, 1.0, Vec3::new(1.0, 1.0, 0.0), Vec3::new(2.0, 1.0, 0.0)),
            0
        );
    }

    #[test]
    fn the_segment_ends_are_on_it() {
        // a on the sphere: t = 0 counts (the other root, t = -2, does not).
        assert_eq!(
            segment_meets_sphere(O, 1.0, Vec3::new(1.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0)),
            1
        );
        // b on the sphere: t = 1 counts (the other, t = 2, does not).
        assert_eq!(
            segment_meets_sphere(O, 1.0, Vec3::new(3.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)),
            1
        );
        // Both: t = 0 and t = 1.
        assert_eq!(
            segment_meets_sphere(O, 1.0, Vec3::new(-1.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)),
            2
        );
    }

    #[test]
    fn a_segment_of_no_length_meets_nothing_even_on_or_in_the_sphere() {
        assert_eq!(segment_meets_sphere(O, 1.0, Vec3::ZERO, Vec3::ZERO), 0);
        assert_eq!(
            segment_meets_sphere(O, 1.0, Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)),
            0
        );
    }

    #[test]
    fn a_nan_discriminant_meets_nothing() {
        assert_eq!(
            segment_meets_sphere(O, f32::NAN, Vec3::new(-2.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)),
            0
        );
    }

    #[test]
    fn a_push_on_a_walker_whose_probe_is_its_place_goes_straight_away_from_the_walker() {
        let mut world = World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().active = true;
        let one = member(&mut world, Vec3::new(0.3, 0.4, 0.0));
        crate::game::party::selection::restore_selected(&mut world, hero, hero);
        let tables = Tables(std::cell::Cell::new(0.0));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        // The line has no length: the projection is the walker's place, and the spot both personal spaces (0.7) from it
        // along (0.6, 0.8).
        let at = Vec3::ZERO;
        assert_eq!(
            judge(&mut f, hero, at, at, &[one], false, &|_, _| false),
            Verdict::Clear
        );
        let spot = world
            .get(one)
            .unwrap()
            .commands
            .front()
            .unwrap()
            .location
            .unwrap()
            .position;
        assert!(
            (spot.x - 0.42).abs() < 1e-5 && (spot.y - 0.56).abs() < 1e-5 && spot.z == 0.0,
            "{spot:?}"
        );
    }

    /// The drive's call pushes an idle member in its way aside, as a move's walk does, and leaves the rest to the capsule.
    #[test]
    fn the_drive_pushes_a_member_in_its_way_aside() {
        let mut world = World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().active = true;
        let one = member(&mut world, Vec3::new(0.0, 0.5, 0.0));
        crate::game::party::selection::restore_selected(&mut world, hero, hero);
        let tables = Tables(std::cell::Cell::new(0.0));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        // The member stands in the hero's near list: the drive's own search is the world's, so the list is given to `judge`
        // as `drive` makes it; the push is the same call.
        let p = probe(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(p, Vec3::new(0.0, 0.25, 0.0));
        assert_eq!(
            judge(&mut f, hero, Vec3::ZERO, p, &[one], false, &|_, _| false),
            Verdict::Clear
        );
        assert_eq!(
            world.get(one).unwrap().commands.front().map(|c| c.kind),
            Some(MOVE_TO_LOCATION)
        );
    }

    #[test]
    fn a_stranger_pushes_a_member_only_from_an_equal_or_higher_bump_level() {
        let mut world = World::default();
        let hero = world.hero();
        let one = member(&mut world, Vec3::new(0.1, 0.5, 0.0));
        let ogre = creature(&mut world, Vec3::ZERO);
        world.get_mut(ogre).unwrap().appearance = 2;
        world.get_mut(one).unwrap().appearance = 1;
        let wolf = creature(&mut world, Vec3::ZERO);
        world.get_mut(wolf).unwrap().appearance = 1;
        crate::game::party::selection::restore_selected(&mut world, hero, hero);
        let tables = Tables(std::cell::Cell::new(0.0));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        let (at, p) = (Vec3::ZERO, Vec3::new(0.0, 0.25, 0.0));
        assert_eq!(judge(&mut f, ogre, at, p, &[one], false, &|_, _| false), Verdict::Clear);
        // Pushed once: a member with a move queued is no longer pushable, and blocks the next.
        assert_eq!(
            judge(&mut f, wolf, at, p, &[one], false, &|_, _| false),
            Verdict::Blocked
        );
        let mut world2 = World::default();
        let hero2 = world2.hero();
        let member2 = member(&mut world2, Vec3::new(0.1, 0.5, 0.0));
        world2.get_mut(member2).unwrap().appearance = 2;
        let man = creature(&mut world2, Vec3::ZERO);
        world2.get_mut(man).unwrap().appearance = 1;
        crate::game::party::selection::restore_selected(&mut world2, hero2, hero2);
        let mut f = crate::scripting::delivery::functions(&mut world2);
        f.game.tables = Some(&tables);
        // A lower bump level does not push.
        assert_eq!(
            judge(&mut f, man, at, p, &[member2], false, &|_, _| false),
            Verdict::Blocked
        );
    }

    /// A world whose controlled creature, the walker, stands at the origin (its area's tree is the one World_Update
    /// rebuilds, 0x00686C31).
    fn walker_world() -> (World, u32) {
        let mut world = World::default();
        let a = creature(&mut world, Vec3::ZERO);
        world.party_state.selection.put(&[a]);
        (world, a)
    }

    /// The area's tree as the frame's rebuild makes it, every room seen.
    fn rebuild(world: &mut World) {
        crate::world::area::creature_tree::rebuild_creature_trees(world, &|_, _, _| true, &|_, _| {
            crate::world::rooms::RoomMask::ALL
        });
    }

    fn near_ids(f: &Functions<'_>, a: u32, view: &dyn Fn(&World, u32, u32) -> bool) -> Vec<u32> {
        near(f, a, view).iter().map(|n| n.id).collect()
    }

    /// `CCArea::ObjectsNearCreature` (0x0073F0E0): a walker in no room (`RoomAt` null, 0x0073F14B) has no one near.
    #[test]
    fn objects_near_creature_0x0073f0e0_a_walker_in_no_room_has_none() {
        let (mut world, a) = walker_world();
        let b = creature(&mut world, Vec3::new(0.0, 0.5, 0.0));
        rebuild(&mut world);
        let f = crate::scripting::delivery::functions(&mut world);
        assert_eq!(near_ids(&f, a, &|_, _, _| true), vec![b]);
        // Its own room unseen: no room at its place.
        assert!(near_ids(&f, a, &|_, w, o| w != o).is_empty());
    }

    /// 0x0073F0E0: the sphere is centred on the walker's position (+0x120) with the radius its caller gives (the walker's
    /// personal space and 1 m, 0x0073F2D7), inclusive: a creature at exactly that distance is near, one past it is not.
    #[test]
    fn objects_near_creature_0x0073f0e0_the_sphere_is_the_walkers_reach_inclusive() {
        let (mut world, a) = walker_world();
        let reach = crate::game::combat::attack::reach::per_space_of(&crate::game::NoTables, 0) + NEAR_PAD;
        let edge = creature(&mut world, Vec3::new(0.0, reach, 0.0));
        let past = creature(&mut world, Vec3::new(0.0, -(reach + 0.01), 0.0));
        // 3-D: the height counts.
        let above = creature(&mut world, Vec3::new(0.0, 0.0, reach + 0.01));
        rebuild(&mut world);
        let f = crate::scripting::delivery::functions(&mut world);
        let ids = near_ids(&f, a, &|_, _, _| true);
        assert_eq!(ids, vec![edge]);
        assert!(!ids.contains(&past) && !ids.contains(&above));
    }

    /// 0x0073F0E0: the walker itself is never in its own list (the object ids compared, 0x0073F1FC).
    #[test]
    fn objects_near_creature_0x0073f0e0_leaves_the_walker_out() {
        let (mut world, a) = walker_world();
        rebuild(&mut world);
        let f = crate::scripting::delivery::functions(&mut world);
        assert!(near_ids(&f, a, &|_, _, _| true).is_empty());
    }

    /// 0x0073F0E0: one whose CREATURE_SPAWN_DEAD is 1 or more is left out (`JG` at 0x0073F1E1); 0, below 0 or unset is kept.
    #[test]
    fn objects_near_creature_0x0073f0e0_leaves_out_spawn_dead_of_1_or_more() {
        let (mut world, a) = walker_world();
        let mut kept = Vec::new();
        let mut out = Vec::new();
        for (i, value) in [None, Some(0), Some(-1), Some(1), Some(2)].into_iter().enumerate() {
            let c = creature(&mut world, Vec3::new(0.1 * i as f32, 0.2, 0.0));
            if let Some(v) = value {
                world
                    .get_mut(c)
                    .unwrap()
                    .locals
                    .ints
                    .insert(crate::game::effects::death::SPAWN_DEAD.into(), v);
            }
            if value.unwrap_or(0) >= 1 {
                out.push(c);
            } else {
                kept.push(c);
            }
        }
        rebuild(&mut world);
        let f = crate::scripting::delivery::functions(&mut world);
        let mut ids = near_ids(&f, a, &|_, _, _| true);
        ids.sort_unstable();
        assert_eq!(ids, kept);
        assert!(out.iter().all(|o| !ids.contains(o)));
    }

    /// 0x0073F0E0: only creatures in a room the walker's room sees are met (the query mask, the room's +0x278, 0x0073F156;
    /// each leaf's room tested by `SpatialQueryNode` 0x00685B50).
    #[test]
    fn objects_near_creature_0x0073f0e0_only_creatures_in_a_seen_room() {
        let (mut world, a) = walker_world();
        let seen = creature(&mut world, Vec3::new(0.5, 0.0, 0.0));
        let hidden = creature(&mut world, Vec3::new(-0.5, 0.0, 0.0));
        rebuild(&mut world);
        let f = crate::scripting::delivery::functions(&mut world);
        assert_eq!(near_ids(&f, a, &|_, _, o| o != hidden), vec![seen]);
    }

    /// A world whose hero is the controlled creature with its party byte set, and an idle party member.
    fn pushing_world() -> (World, u32, u32) {
        let mut world = World::default();
        let hero = world.hero();
        let one = member(&mut world, Vec3::ZERO);
        crate::game::party::selection::restore_selected(&mut world, hero, hero);
        crate::game::creature_update::refresh_party_byte(&mut world, hero);
        (world, hero, one)
    }

    fn command(kind: i32) -> CommandData {
        CommandData {
            kind,
            ..CommandData::default()
        }
    }

    #[test]
    fn can_be_pushed_aside_not_the_controlled_one_in_combat() {
        let (mut world, hero, _) = pushing_world();
        let f = crate::scripting::delivery::functions(&mut world);
        assert!(!pushable(&f, hero, &|_, _| true));
    }

    #[test]
    fn can_be_pushed_aside_the_controlled_one_out_of_combat_like_any_other() {
        let (mut world, hero, _) = pushing_world();
        let f = crate::scripting::delivery::functions(&mut world);
        assert!(pushable(&f, hero, &|_, _| false));
    }

    #[test]
    fn can_be_pushed_aside_one_not_controlled_even_in_combat() {
        let (mut world, hero, one) = pushing_world();
        let f = crate::scripting::delivery::functions(&mut world);
        // IsInCombat is asked of the controlled creature only.
        let in_combat = |_: &World, id: u32| id != hero;
        assert!(pushable(&f, one, &in_combat));
    }

    #[test]
    fn can_be_pushed_aside_not_with_the_party_byte_clear() {
        let (mut world, _, _) = pushing_world();
        let stranger = creature(&mut world, Vec3::ZERO);
        crate::game::creature_update::refresh_party_byte(&mut world, stranger);
        let escort = creature(&mut world, Vec3::ZERO);
        crate::game::party::membership::add_non_party_follower(&mut world, escort);
        crate::game::creature_update::refresh_party_byte(&mut world, escort);
        let f = crate::scripting::delivery::functions(&mut world);
        assert!(!pushable(&f, stranger, &|_, _| false));
        assert!(
            pushable(&f, escort, &|_, _| false),
            "a non-party follower's party byte is set"
        );
    }

    #[test]
    fn can_be_pushed_aside_not_with_a_command_queued() {
        let (mut world, _, one) = pushing_world();
        world.get_mut(one).unwrap().commands.push_back(command(WAIT));
        {
            let f = crate::scripting::delivery::functions(&mut world);
            assert!(!pushable(&f, one, &|_, _| false), "with none under way");
        }
        world.get_mut(one).unwrap().current = Some(command(WAIT));
        let f = crate::scripting::delivery::functions(&mut world);
        assert!(!pushable(&f, one, &|_, _| false), "with a Wait under way");
    }

    #[test]
    fn can_be_pushed_aside_an_idle_member_with_no_command() {
        let (mut world, _, one) = pushing_world();
        let f = crate::scripting::delivery::functions(&mut world);
        assert!(pushable(&f, one, &|_, _| false));
    }

    #[test]
    fn can_be_pushed_aside_with_a_wait_or_a_play_animation_under_way() {
        for kind in [WAIT, PLAY_ANIMATION] {
            let (mut world, _, one) = pushing_world();
            world.get_mut(one).unwrap().current = Some(command(kind));
            let f = crate::scripting::delivery::functions(&mut world);
            assert!(pushable(&f, one, &|_, _| false), "kind {kind}");
        }
    }

    #[test]
    fn can_be_pushed_aside_not_with_any_other_command_under_way() {
        for kind in [
            MOVE_TO_LOCATION,
            crate::game::commands::ATTACK,
            crate::game::commands::USE_ABILITY,
        ] {
            let (mut world, _, one) = pushing_world();
            world.get_mut(one).unwrap().current = Some(command(kind));
            let f = crate::scripting::delivery::functions(&mut world);
            assert!(!pushable(&f, one, &|_, _| false), "kind {kind}");
        }
    }

    /// Tables for the push: PerSpace by appearance (2: 0.5, else 0.2), every BumpLevel equal. The safe-spot search records
    /// the spot and the reach it was asked for and answers `found` (None: no safe spot).
    struct PushTables {
        asked: std::cell::Cell<Option<(Vec3, f32)>>,
        found: Option<Vec3>,
    }

    impl crate::world::game::Data for PushTables {
        fn m2da_int(&self, _: i32, column: &str, _: i32, _: &str) -> Option<i32> {
            (column == "BumpLevel").then_some(100)
        }
        fn m2da_float(&self, _: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            (column == "PerSpace").then_some(if row == 2 { 0.5 } else { 0.2 })
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn snap_location(
            &self,
            at: Vec3,
            reach: f32,
            _: Option<Vec2>,
            _: &crate::world::placement::SafeProbe,
        ) -> Option<Option<Vec3>> {
            self.asked.set(Some((at, reach)));
            Some(self.found)
        }
    }

    /// The controlled hero (appearance 1, personal space 0.2) and an idle member (appearance 2, 0.5) at `there`.
    fn hero_and_member(world: &mut World, there: Vec3) -> (u32, u32) {
        let hero = world.hero();
        world.get_mut(hero).unwrap().active = true;
        world.get_mut(hero).unwrap().appearance = 1;
        let one = member(world, there);
        world.get_mut(one).unwrap().appearance = 2;
        crate::game::party::selection::restore_selected(world, hero, hero);
        crate::game::creature_update::refresh_party_byte(world, hero);
        (hero, one)
    }

    /// `CCCreature::PushAside` (0x006AC0C5): a creature `CanBePushedAside` (0x006A8D10) refuses, here a member with a move
    /// under way, is not pushed: nothing is asked of the safe-spot search, nothing is queued, and it blocks.
    #[test]
    fn push_aside_0x006ac0a0_a_creature_that_cannot_be_pushed_gets_nothing() {
        let mut world = World::default();
        let (hero, one) = hero_and_member(&mut world, Vec3::new(0.0, 0.5, 0.0));
        world.get_mut(one).unwrap().current = Some(CommandData {
            kind: MOVE_TO_LOCATION,
            ..CommandData::default()
        });
        let tables = PushTables {
            asked: std::cell::Cell::new(None),
            found: Some(Vec3::new(9.0, 9.0, 0.0)),
        };
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        let (at, p) = (Vec3::ZERO, Vec3::new(0.0, 0.25, 0.0));
        assert_eq!(
            judge(&mut f, hero, at, p, &[one], false, &|_, _| false),
            Verdict::Blocked
        );
        assert!(tables.asked.get().is_none());
        assert!(world.get(one).unwrap().commands.is_empty());
    }

    /// `CCCreature::PushAside` (0x006AC0CB-0x006AC188): the spot is the projection plus the normalized sum of the unit ways
    /// from it and from the walker to the pushed creature, times the walker's personal space plus the pushed one's.
    #[test]
    fn push_aside_0x006ac0a0_the_spot_is_both_personal_spaces_from_the_projection() {
        let mut world = World::default();
        let (hero, one) = hero_and_member(&mut world, Vec3::new(0.3, 0.4, 0.0));
        let tables = PushTables {
            asked: std::cell::Cell::new(None),
            found: Some(Vec3::ZERO),
        };
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        // A line of no length: the projection is the walker's place, both ways are (0.6, 0.8), the spaces 0.2 + 0.5.
        assert_eq!(
            judge(&mut f, hero, Vec3::ZERO, Vec3::ZERO, &[one], false, &|_, _| false),
            Verdict::Clear
        );
        let (spot, _) = tables.asked.get().expect("a safe spot asked for");
        assert!(
            (spot.x - 0.42).abs() < 1e-5 && (spot.y - 0.56).abs() < 1e-5 && spot.z == 0.0,
            "{spot:?}"
        );
        // Off the line: the walker at the origin heading along y, the member at (0.3, 0.4) projects to P = (0, 0.4); the
        // ways are (1, 0) and (0.6, 0.8), their sum (1.6, 0.8).
        let mut world = World::default();
        let (hero, one) = hero_and_member(&mut world, Vec3::new(0.3, 0.4, 0.0));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        assert_eq!(
            judge(
                &mut f,
                hero,
                Vec3::ZERO,
                Vec3::new(0.0, 0.25, 0.0),
                &[one],
                false,
                &|_, _| false
            ),
            Verdict::Clear
        );
        let (spot, _) = tables.asked.get().unwrap();
        let l = 1.6f32.hypot(0.8);
        let want = Vec3::new(0.7 * 1.6 / l, 0.4 + 0.7 * 0.8 / l, 0.0);
        assert!(
            (spot.x - want.x).abs() < 1e-5 && (spot.y - want.y).abs() < 1e-5,
            "{spot:?} {want:?}"
        );
    }

    /// `CCCreature::PushAside` (0x006AC1CA, 0x006AC1EA): the safe spot is looked for within `PUSH_REACH` of the pushed
    /// creature's own personal spaces, not the walker's; where none is found it is not pushed and nothing is queued.
    #[test]
    fn push_aside_0x006ac0a0_looks_within_five_of_the_pushed_ones_spaces_and_fails_without_a_spot() {
        let mut world = World::default();
        let (hero, one) = hero_and_member(&mut world, Vec3::new(0.1, 0.5, 0.0));
        let tables = PushTables {
            asked: std::cell::Cell::new(None),
            found: None,
        };
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        let (at, p) = (Vec3::ZERO, Vec3::new(0.0, 0.25, 0.0));
        assert_eq!(
            judge(&mut f, hero, at, p, &[one], false, &|_, _| false),
            Verdict::Blocked
        );
        let (_, reach) = tables.asked.get().expect("a safe spot asked for");
        assert!((reach - PUSH_REACH * 0.5).abs() < 1e-6, "{reach}");
        assert!(world.get(one).unwrap().commands.is_empty());
    }

    /// `CCCreature::PushAside` (0x006AC1EC-0x006AC210): the pushed creature gets a MoveToLocation to the spot the search
    /// found (not the one asked for), in front, running, flag 9 set, flag 6 clear, player-issued; it answers pushed.
    #[test]
    fn push_aside_0x006ac0a0_queues_a_running_player_move_to_the_found_spot_in_front() {
        let mut world = World::default();
        let (hero, one) = hero_and_member(&mut world, Vec3::new(0.1, 0.5, 0.0));
        let area = world.get(one).unwrap().area;
        let found = Vec3::new(4.0, 5.0, 1.0);
        let tables = PushTables {
            asked: std::cell::Cell::new(None),
            found: Some(found),
        };
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        let (at, p) = (Vec3::ZERO, Vec3::new(0.0, 0.25, 0.0));
        assert_eq!(judge(&mut f, hero, at, p, &[one], false, &|_, _| false), Verdict::Clear);
        let o = world.get(one).unwrap();
        assert_eq!(o.commands.len(), 1);
        let moved = o.commands.front().unwrap();
        assert_eq!(moved.kind, MOVE_TO_LOCATION);
        let location = moved.location.unwrap();
        assert_eq!(location.position, found);
        assert_eq!(location.area, area);
        assert!(moved.flag(FLAG_RUN) && moved.flag(FLAG_PUSHED));
        assert!(!moved.flag(crate::game::commands::FLAG_PLAYER));
        assert!(!moved.flag(FLAG_FOLLOW));
        assert!(moved.player_issued);
    }

    /// `CCCreature::PushAside` (0x006AC0B6, 0x006AC1A5): no creature to push, or no area to search a safe spot in (no data
    /// here), answers not pushed and queues nothing.
    #[test]
    fn push_aside_0x006ac0a0_without_a_creature_or_an_area_pushes_nothing() {
        let mut world = World::default();
        let (hero, one) = hero_and_member(&mut world, Vec3::new(0.1, 0.5, 0.0));
        let mut f = crate::scripting::delivery::functions(&mut world);
        let (at, p) = (Vec3::ZERO, Vec3::new(0.0, 0.25, 0.0));
        assert_eq!(
            judge(&mut f, hero, at, p, &[one], false, &|_, _| false),
            Verdict::Blocked
        );
        assert_eq!(
            judge(&mut f, hero, at, p, &[9999], false, &|_, _| false),
            Verdict::Blocked
        );
        assert!(world.get(one).unwrap().commands.is_empty());
        assert!(world.get(9999).is_none());
    }

    /// `HandleCreaturesInTheWay` (0x007A3828): a ghost walker answers 0 out of combat, an idle member right ahead of it
    /// not pushed.
    #[test]
    fn handle_creatures_in_the_way_0x007a3810_a_ghost_walker_answers_clear_and_pushes_no_one() {
        let mut world = World::default();
        let walker = creature(&mut world, Vec3::ZERO);
        world.party_state.selection.put(&[walker]);
        world.get_mut(walker).unwrap().creature.controller.ghost = 1;
        let ahead = member(&mut world, Vec3::new(0.0, 0.3, 0.0));
        crate::world::area::creature_tree::rebuild_creature_trees(&mut world, &|_, _, _| true, &|_, _| {
            crate::world::rooms::RoomMask::ALL
        });
        let tables = Tables(std::cell::Cell::new(0.0));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        let mut blocked = Blocked::Clear;
        let verdict = step(
            &mut f,
            walker,
            Vec3::ZERO,
            Vec3::new(0.0, 1.0, 0.0),
            false,
            false,
            &mut blocked,
            &|_, _| false,
            &|_, _, _| true,
        );
        assert_eq!(verdict, Verdict::Clear);
        assert_eq!(blocked, Blocked::Clear);
        assert!(world.get(ahead).unwrap().commands.is_empty());
    }

    /// `HandleCreaturesInTheWay` (0x007A3876): only a 2-D length above `PROBE_REACH` is cut; one equal to it is kept, and
    /// a NaN length is kept (the unordered compare keeps the length), so the probe is NaN rather than a quarter metre on.
    #[test]
    fn handle_creatures_in_the_way_0x007a3810_the_probe_cuts_only_a_longer_length() {
        assert_eq!(
            probe(Vec3::ZERO, Vec3::new(PROBE_REACH, 0.0, 0.0)),
            Vec3::new(PROBE_REACH, 0.0, 0.0)
        );
        assert_eq!(
            probe(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0)),
            Vec3::new(PROBE_REACH, 0.0, 0.0)
        );
        let p = probe(Vec3::ZERO, Vec3::new(f32::NAN, 0.0, 0.0));
        assert!(p.x.is_nan(), "{p:?}");
        // The step is the x-y length, the direction 3-D: (0, 3, 4) goes 0.25 along (0, 0.6, 0.8).
        let p = probe(Vec3::ZERO, Vec3::new(0.0, 3.0, 4.0));
        assert!((p.y - 0.15).abs() < 1e-6 && (p.z - 0.2).abs() < 1e-6, "{p:?}");
    }

    /// `HandleCreaturesInTheWay` (0x007A3954, 0x007A39E1): party is the party byte (+0xC95). A non-party follower, which
    /// has the byte, is pushed by the controlled hero; a member whose byte is not set blocks it and is not pushed.
    #[test]
    fn handle_creatures_in_the_way_0x007a3810_party_is_the_party_byte() {
        let mut world = World::default();
        let (hero, _) = hero_and_member(&mut world, Vec3::new(5.0, 5.0, 0.0));
        let escort = creature(&mut world, Vec3::new(0.1, 0.5, 0.0));
        crate::game::party::membership::add_non_party_follower(&mut world, escort);
        crate::game::creature_update::refresh_party_byte(&mut world, escort);
        let unset = member(&mut world, Vec3::new(-0.1, 0.5, 0.0));
        world.get_mut(unset).unwrap().creature.timers.party_byte = false;
        let tables = Tables(std::cell::Cell::new(0.0));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        let (at, p) = (Vec3::ZERO, Vec3::new(0.0, 0.25, 0.0));
        assert_eq!(
            judge(&mut f, hero, at, p, &[escort], false, &|_, _| false),
            Verdict::Clear
        );
        assert_eq!(
            judge(&mut f, hero, at, p, &[unset], false, &|_, _| false),
            Verdict::Blocked
        );
        assert_eq!(
            world.get(escort).unwrap().commands.front().map(|c| c.kind),
            Some(MOVE_TO_LOCATION)
        );
        assert!(world.get(unset).unwrap().commands.is_empty());
    }

    /// `HandleCreaturesInTheWay` (0x007A3960-0x007A3983): a walker without the party byte pushes a creature with it whose
    /// BumpLevel is equal to its own, and is blocked by one without the byte.
    #[test]
    fn handle_creatures_in_the_way_0x007a3810_a_stranger_pushes_an_equal_bump_member_and_minds_strangers() {
        let mut world = World::default();
        let hero = world.hero();
        let one = member(&mut world, Vec3::new(0.1, 0.5, 0.0));
        world.get_mut(one).unwrap().appearance = 1;
        let walker = creature(&mut world, Vec3::ZERO);
        world.get_mut(walker).unwrap().appearance = 1;
        let other = creature(&mut world, Vec3::new(-0.1, 0.5, 0.0));
        let tall = member(&mut world, Vec3::new(0.2, 0.5, 0.0));
        world.get_mut(tall).unwrap().appearance = 2;
        crate::game::party::selection::restore_selected(&mut world, hero, hero);
        let tables = Tables(std::cell::Cell::new(0.0));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        let (at, p) = (Vec3::ZERO, Vec3::new(0.0, 0.25, 0.0));
        assert_eq!(
            judge(&mut f, walker, at, p, &[other], false, &|_, _| false),
            Verdict::Blocked
        );
        assert_eq!(
            judge(&mut f, walker, at, p, &[one], false, &|_, _| false),
            Verdict::Clear
        );
        // A member whose BumpLevel (120) is above the walker's (100) blocks and is not pushed (the `JL` at 0x007A3983).
        assert_eq!(
            judge(&mut f, walker, at, p, &[tall], false, &|_, _| false),
            Verdict::Blocked
        );
        assert!(world.get(one).unwrap().commands.front().is_some());
        assert!(world.get(other).unwrap().commands.is_empty());
        assert!(world.get(tall).unwrap().commands.is_empty());
    }

    /// `HandleCreaturesInTheWay` (0x007A39E1-0x007A39EC): a walker with the party byte pushes a party member that is not
    /// the controlled one, and a creature without the byte blocks it.
    #[test]
    fn handle_creatures_in_the_way_0x007a3810_a_party_walker_pushes_members_and_minds_strangers() {
        let mut world = World::default();
        let (hero, one) = hero_and_member(&mut world, Vec3::new(5.0, 5.0, 0.0));
        let walker = member(&mut world, Vec3::ZERO);
        world.get_mut(one).unwrap().position = Vec3::new(0.1, 0.5, 0.0);
        let stranger = creature(&mut world, Vec3::new(-0.1, 0.5, 0.0));
        let tables = Tables(std::cell::Cell::new(0.0));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        let (at, p) = (Vec3::ZERO, Vec3::new(0.0, 0.25, 0.0));
        assert_eq!(
            judge(&mut f, walker, at, p, &[stranger], false, &|_, _| false),
            Verdict::Blocked
        );
        assert_eq!(
            judge(&mut f, walker, at, p, &[one], false, &|_, _| false),
            Verdict::Clear
        );
        assert!(world.get(one).unwrap().commands.front().is_some());
        assert!(world.get(stranger).unwrap().commands.is_empty());
        assert!(world.get(hero).unwrap().commands.is_empty());
    }

    /// `HandleCreaturesInTheWay` (0x007A39F4-0x007A3A08): a follow move meeting the controlled creature answers 2 at once:
    /// a member after it in the list is not pushed. Without flag 12 the controlled creature blocks and the member after it
    /// is still pushed.
    #[test]
    fn handle_creatures_in_the_way_0x007a3810_a_follow_move_meeting_the_controlled_one_is_done_at_once() {
        let mut world = World::default();
        let (hero, one) = hero_and_member(&mut world, Vec3::new(0.1, 0.5, 0.0));
        let walker = member(&mut world, Vec3::ZERO);
        let tables = Tables(std::cell::Cell::new(0.0));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        let (at, p) = (Vec3::ZERO, Vec3::new(0.0, 0.25, 0.0));
        assert_eq!(
            judge(&mut f, walker, at, p, &[hero, one], true, &|_, _| false),
            Verdict::Done
        );
        assert!(f.game.world.get(one).unwrap().commands.is_empty());
        assert_eq!(
            judge(&mut f, walker, at, p, &[hero, one], false, &|_, _| false),
            Verdict::Blocked
        );
        assert!(world.get(one).unwrap().commands.front().is_some());
    }

    /// `HandleCreaturesInTheWay` (0x007A39B6-0x007A39CD): every entry is gone through; one blocking does not stop the pushes
    /// after it, and the answer is 1 when any blocked, 0 when all were pushed.
    #[test]
    fn handle_creatures_in_the_way_0x007a3810_answers_blocked_if_any_blocks_after_pushing_the_rest() {
        let mut world = World::default();
        let (hero, one) = hero_and_member(&mut world, Vec3::new(0.1, 0.5, 0.0));
        let two = member(&mut world, Vec3::new(-0.1, 0.5, 0.0));
        let stranger = creature(&mut world, Vec3::new(0.0, 0.5, 0.0));
        let tables = Tables(std::cell::Cell::new(0.0));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        let (at, p) = (Vec3::ZERO, Vec3::new(0.0, 0.25, 0.0));
        assert_eq!(
            judge(&mut f, hero, at, p, &[stranger, one], false, &|_, _| false),
            Verdict::Blocked
        );
        assert!(f.game.world.get(one).unwrap().commands.front().is_some());
        assert_eq!(judge(&mut f, hero, at, p, &[two], false, &|_, _| false), Verdict::Clear);
        // An empty list answers 0 (0x007A391A).
        assert_eq!(judge(&mut f, hero, at, p, &[], false, &|_, _| false), Verdict::Clear);
        assert!(world.get(two).unwrap().commands.front().is_some());
    }

    /// `HandleCreaturesInTheWay` (0x007A3949): a ghost in the list is passed over. A ghost stranger does not block, and an
    /// idle ghost member, which would be pushed, is not; a stranger after them still blocks.
    #[test]
    fn handle_creatures_in_the_way_0x007a3810_a_ghost_in_the_list_neither_blocks_nor_is_pushed() {
        let mut world = World::default();
        let (hero, one) = hero_and_member(&mut world, Vec3::new(0.1, 0.5, 0.0));
        let stranger = creature(&mut world, Vec3::new(-0.1, 0.5, 0.0));
        let solid = creature(&mut world, Vec3::new(0.0, 0.6, 0.0));
        for ghost in [one, stranger] {
            world.get_mut(ghost).unwrap().creature.controller.ghost = 1;
        }
        let tables = Tables(std::cell::Cell::new(0.0));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        let (at, p) = (Vec3::ZERO, Vec3::new(0.0, 0.25, 0.0));
        assert_eq!(
            judge(&mut f, hero, at, p, &[stranger, one], false, &|_, _| false),
            Verdict::Clear
        );
        assert_eq!(
            judge(&mut f, hero, at, p, &[stranger, one, solid], false, &|_, _| false),
            Verdict::Blocked
        );
        assert!(world.get(one).unwrap().commands.is_empty());
    }

    /// `HandleCreaturesInTheWay` (0x007A3985-0x007A39B6): the push is `PushAside` with the entry's place projected on the
    /// line through the walker's place and the probe; an entry `PushAside` does not push (no safe spot) blocks.
    #[test]
    fn handle_creatures_in_the_way_0x007a3810_pushes_from_the_projection_on_the_probes_line_and_a_failed_push_blocks() {
        let mut world = World::default();
        let (hero, one) = hero_and_member(&mut world, Vec3::new(0.4, 0.3, 0.0));
        let tables = PushTables {
            asked: std::cell::Cell::new(None),
            found: Some(Vec3::new(3.0, 3.0, 0.0)),
        };
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        // The line along x: the member at (0.4, 0.3) projects to (0.4, 0); the ways from it and from the walker are (0, 1)
        // and (0.8, 0.6), their sum (0.8, 1.6); the spaces 0.2 + 0.5.
        let (at, p) = (Vec3::ZERO, Vec3::new(0.25, 0.0, 0.0));
        assert_eq!(judge(&mut f, hero, at, p, &[one], false, &|_, _| false), Verdict::Clear);
        let (spot, _) = tables.asked.get().expect("a safe spot asked for");
        let l = 0.8f32.hypot(1.6);
        let want = Vec3::new(0.4 + 0.7 * 0.8 / l, 0.7 * 1.6 / l, 0.0);
        assert!(
            (spot.x - want.x).abs() < 1e-5 && (spot.y - want.y).abs() < 1e-5,
            "{spot:?} {want:?}"
        );
        let mut world = World::default();
        let (hero, one) = hero_and_member(&mut world, Vec3::new(0.4, 0.3, 0.0));
        let tables = PushTables {
            asked: std::cell::Cell::new(None),
            found: None,
        };
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        assert_eq!(
            judge(&mut f, hero, at, p, &[one], false, &|_, _| false),
            Verdict::Blocked
        );
        assert!(world.get(one).unwrap().commands.is_empty());
    }

    /// `HandleCreaturesInTheWay` (0x007A38CC): the list is `CCArea::CreaturesInTheWay`'s about the probe with a party filter
    /// of 0, so a creature of no party ahead of a party walker is in it and blocks, and an idle member ahead is pushed.
    #[test]
    fn handle_creatures_in_the_way_0x007a3810_judges_the_areas_list_strangers_and_all() {
        let run = |stranger_too: bool| {
            let mut world = World::default();
            // The controlled hero far off; the walker a member, the one ahead of it another.
            hero_and_member(&mut world, Vec3::new(50.0, 50.0, 0.0));
            let walker = member(&mut world, Vec3::ZERO);
            let one = member(&mut world, Vec3::new(0.05, 0.35, 0.0));
            // The area's tree is the controlled creature's area's (0x00686C31): the hero stands in the walker's, far off.
            let (hero, area) = (world.hero(), world.get(walker).unwrap().area);
            let o = world.get_mut(hero).unwrap();
            (o.area, o.position) = (area, Vec3::new(50.0, 50.0, 0.0));
            if stranger_too {
                creature(&mut world, Vec3::new(-0.05, 0.3, 0.0));
            }
            crate::world::area::creature_tree::rebuild_creature_trees(&mut world, &|_, _, _| true, &|_, _| {
                crate::world::rooms::RoomMask::ALL
            });
            let tables = Tables(std::cell::Cell::new(0.0));
            let mut f = crate::scripting::delivery::functions(&mut world);
            f.game.tables = Some(&tables);
            let mut blocked = Blocked::Clear;
            let verdict = step(
                &mut f,
                walker,
                Vec3::ZERO,
                Vec3::new(0.0, 1.0, 0.0),
                false,
                false,
                &mut blocked,
                &|_, _| false,
                &|_, _, _| true,
            );
            (verdict, world.get(one).unwrap().commands.front().map(|c| c.kind))
        };
        assert_eq!(run(false), (Verdict::Clear, Some(MOVE_TO_LOCATION)));
        assert_eq!(run(true), (Verdict::Blocked, Some(MOVE_TO_LOCATION)));
    }

    /// What `ReactToCreatureInTheWay`'s roll path (0x007A3B43-0x007A3B7A) makes of `n` creatures in the way from the
    /// world's streams as they stand: the roll of `REPATH_ROLL_RANGE`, then on a miss the wait; and the streams after.
    fn rolled(world: &World, n: i32) -> (Blocked, crate::random::Randoms) {
        let mut r = world.random;
        let roll = r.random_below(REPATH_ROLL_RANGE) as i32;
        let b = if roll <= REPATH_CHANCE - (n - 1) * REPATH_LESS_EACH {
            Blocked::Repath
        } else {
            Blocked::Waiting(r.random_wait_ms())
        };
        (b, r)
    }

    /// `ReactToCreatureInTheWay` (0x007A3A3B, 0x007A3A49, 0x007A3A6C, 0x007A3A8B, 0x007A3AA2): a ghost walker, an empty
    /// list, a ghost first entry or a state not 0 leave the state as it was and draw nothing from either stream.
    #[test]
    fn react_to_creature_in_the_way_0x007a3a20_leaves_all_alone_unless_clear_and_minded() {
        let mut world = World::default();
        let (a, b, ghost_one) = (
            creature(&mut world, Vec3::ZERO),
            creature(&mut world, Vec3::ZERO),
            creature(&mut world, Vec3::ZERO),
        );
        world.get_mut(ghost_one).unwrap().creature.controller.ghost = 1;
        let streams = world.random;
        for state in [Blocked::Settling(100), Blocked::Waiting(50), Blocked::Repath] {
            let mut blocked = state;
            react(&mut world, &mut blocked, a, &[b]);
            assert_eq!(blocked, state);
        }
        let mut blocked = Blocked::Clear;
        react(&mut world, &mut blocked, a, &[]);
        react(&mut world, &mut blocked, a, &[ghost_one, b]);
        assert_eq!(blocked, Blocked::Clear);
        world.get_mut(a).unwrap().creature.controller.ghost = 1;
        react(&mut world, &mut blocked, a, &[b]);
        assert_eq!(blocked, Blocked::Clear);
        assert_eq!(world.random, streams);
    }

    /// `ReactToCreatureInTheWay` (0x007A3AE3-0x007A3AF6): between two active party members the controlled walker
    /// searches again, without a roll or a wait drawn.
    #[test]
    fn react_to_creature_in_the_way_0x007a3a20_the_controlled_walker_searches_again_without_a_roll() {
        let mut world = World::default();
        let hero = world.hero();
        let one = member(&mut world, Vec3::ZERO);
        crate::game::party::selection::restore_selected(&mut world, hero, hero);
        let streams = world.random;
        let mut blocked = Blocked::Clear;
        react(&mut world, &mut blocked, hero, &[one]);
        assert_eq!(blocked, Blocked::Repath);
        assert_eq!(world.random, streams);
    }

    /// `ReactToCreatureInTheWay` (0x007A3B01, 0x007A3B2B-0x007A3B3C): a member meeting the controlled creature waits the
    /// wait stream's next time, no roll drawn.
    #[test]
    fn react_to_creature_in_the_way_0x007a3a20_a_member_meeting_the_controlled_one_waits() {
        let mut world = World::default();
        let hero = world.hero();
        let one = member(&mut world, Vec3::ZERO);
        crate::game::party::selection::restore_selected(&mut world, hero, hero);
        let mut streams = world.random;
        let wait = streams.random_wait_ms();
        let mut blocked = Blocked::Clear;
        react(&mut world, &mut blocked, one, &[hero]);
        assert_eq!(blocked, Blocked::Waiting(wait));
        assert!((200..400).contains(&wait));
        assert_eq!(world.random, streams);
    }

    /// `ReactToCreatureInTheWay` (0x007A3B03-0x007A3B2B): between two members neither controlled, the lower follower slot
    /// against the controlled creature searches again, the other waits; neither draws a roll.
    #[test]
    fn react_to_creature_in_the_way_0x007a3a20_the_lower_follower_slot_searches_again() {
        let mut world = World::default();
        let hero = world.hero();
        let one = member(&mut world, Vec3::ZERO);
        let two = member(&mut world, Vec3::ZERO);
        crate::game::party::selection::restore_selected(&mut world, hero, hero);
        let (s1, s2) = (
            crate::game::party::follow::slot_raw(&world, one, hero),
            crate::game::party::follow::slot_raw(&world, two, hero),
        );
        let (low, high) = if s1 < s2 { (one, two) } else { (two, one) };
        let streams = world.random;
        let mut blocked = Blocked::Clear;
        react(&mut world, &mut blocked, low, &[high]);
        if s1 == s2 {
            // Equal slots: not lower, so it waits (JGE 0x007A3B19).
            let mut after = streams;
            assert_eq!(blocked, Blocked::Waiting(after.random_wait_ms()));
            assert_eq!(world.random, after);
            return;
        }
        assert_eq!(blocked, Blocked::Repath);
        assert_eq!(world.random, streams);
        let mut after = streams;
        let wait = after.random_wait_ms();
        let mut blocked = Blocked::Clear;
        react(&mut world, &mut blocked, high, &[low]);
        assert_eq!(blocked, Blocked::Waiting(wait));
        assert_eq!(world.random, after);
    }

    /// `ReactToCreatureInTheWay` (0x007A3B43-0x007A3B7A): with only one of the two an active party member (here the
    /// controlled hero meeting a stranger, and meeting a non-party follower, which is not one), the roll decides by the
    /// whole list's length; from four creatures it always waits.
    #[test]
    fn react_to_creature_in_the_way_0x007a3a20_otherwise_a_roll_by_the_list_length_decides() {
        let mut world = World::default();
        let hero = world.hero();
        let stranger = creature(&mut world, Vec3::ZERO);
        // A non-party follower given ACTIVE after: in the pool, not in the active party (`Add` 0x006375AB refuses it).
        let escort = creature(&mut world, Vec3::ZERO);
        crate::game::party::membership::add_non_party_follower(&mut world, escort);
        crate::game::party::membership::set_follower_state(&mut world, escort, 1);
        crate::game::creature_update::refresh_party_byte(&mut world, escort);
        let others = [(); 3].map(|_| creature(&mut world, Vec3::ZERO));
        crate::game::party::selection::restore_selected(&mut world, hero, hero);
        assert!(!crate::game::party::membership::in_party(&world, escort));
        for b in [stranger, escort] {
            for n in 1..=4 {
                for _ in 0..20 {
                    let mut list = vec![b];
                    list.extend_from_slice(&others[..n - 1]);
                    let (want, streams) = rolled(&world, n as i32);
                    let mut blocked = Blocked::Clear;
                    react(&mut world, &mut blocked, hero, &list);
                    assert_eq!(blocked, want, "{b} {n}");
                    assert_eq!(world.random, streams);
                    if n == 4 {
                        assert!(matches!(blocked, Blocked::Waiting(_)));
                    }
                }
            }
        }
    }

    /// `ReactToCreatureInTheWay` (0x007A3A75): only the first entry is minded. A stranger first and the controlled hero
    /// after it is a roll over the two; a member first and a ghost after it is the members' rule.
    #[test]
    fn react_to_creature_in_the_way_0x007a3a20_minds_only_the_first_entry() {
        let mut world = World::default();
        let hero = world.hero();
        let one = member(&mut world, Vec3::ZERO);
        let stranger = creature(&mut world, Vec3::ZERO);
        let ghost_one = creature(&mut world, Vec3::ZERO);
        world.get_mut(ghost_one).unwrap().creature.controller.ghost = 1;
        crate::game::party::selection::restore_selected(&mut world, hero, hero);
        for _ in 0..20 {
            let (want, streams) = rolled(&world, 2);
            let mut blocked = Blocked::Clear;
            react(&mut world, &mut blocked, one, &[stranger, hero]);
            assert_eq!(blocked, want);
            assert_eq!(world.random, streams);
        }
        let streams = world.random;
        let mut blocked = Blocked::Clear;
        react(&mut world, &mut blocked, hero, &[one, ghost_one]);
        assert_eq!(blocked, Blocked::Repath);
        assert_eq!(world.random, streams);
    }

    /// Two members in one area, the first the controlled walker at the origin, the second idle just ahead of it on y; the
    /// creature trees rebuilt.
    fn walker_and_member_ahead(world: &mut World) -> (u32, u32) {
        let walker = member(world, Vec3::ZERO);
        world.party_state.selection.put(&[walker]);
        let ahead = member(world, Vec3::new(0.0, 0.3, 0.0));
        crate::world::area::creature_tree::rebuild_creature_trees(world, &|_, _, _| true, &|_, _| {
            crate::world::rooms::RoomMask::ALL
        });
        (walker, ahead)
    }

    /// `CreaturesInTheWayInCombat` (0x007A910C): in combat the list goes straight to the reaction, so an idle member in
    /// the walker's way is not pushed aside and the walker reacts; out of combat the same member is pushed.
    #[test]
    fn creatures_in_the_way_in_combat_0x007a8ff0_pushes_no_one() {
        let tables = Tables(std::cell::Cell::new(0.0));
        let delta = Vec3::new(0.0, 1.0, 0.0);
        let mut world = World::default();
        let (walker, ahead) = walker_and_member_ahead(&mut world);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        let mut blocked = Blocked::Clear;
        let verdict = step(
            &mut f,
            walker,
            Vec3::ZERO,
            delta,
            false,
            true,
            &mut blocked,
            &|_, _| true,
            &|_, _, _| true,
        );
        assert_eq!(verdict, Verdict::Blocked);
        assert_ne!(blocked, Blocked::Clear);
        assert!(world.get(ahead).unwrap().commands.is_empty());
        let mut world = World::default();
        let (walker, ahead) = walker_and_member_ahead(&mut world);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&tables);
        let mut blocked = Blocked::Clear;
        let verdict = step(
            &mut f,
            walker,
            Vec3::ZERO,
            delta,
            false,
            false,
            &mut blocked,
            &|_, _| false,
            &|_, _, _| true,
        );
        assert_eq!(verdict, Verdict::Clear);
        assert_eq!(blocked, Blocked::Clear);
        assert!(world.get(ahead).unwrap().commands.front().is_some());
    }

    /// `CreaturesInTheWayInCombat` (0x007A90F0): a walker in no area (here in no room) looks for no one and does not
    /// react: its state and the streams are as they were.
    #[test]
    fn creatures_in_the_way_in_combat_0x007a8ff0_a_walker_in_no_area_does_nothing() {
        let mut world = World::default();
        let (walker, _) = walker_and_member_ahead(&mut world);
        let streams = world.random;
        let mut f = crate::scripting::delivery::functions(&mut world);
        let mut blocked = Blocked::Clear;
        let verdict = step(
            &mut f,
            walker,
            Vec3::ZERO,
            Vec3::new(0.0, 1.0, 0.0),
            false,
            true,
            &mut blocked,
            &|_, _| true,
            &|_, a, b| a != b,
        );
        assert_eq!(verdict, Verdict::Clear);
        assert_eq!(blocked, Blocked::Clear);
        assert_eq!(world.random, streams);
    }

    /// `CreaturesInTheWayInCombat` (0x007A910C): a stranger walking into a stranger in combat gets the reaction's roll
    /// over the list: a search again or a wait, as the streams decide.
    #[test]
    fn creatures_in_the_way_in_combat_0x007a8ff0_a_stranger_reacts_by_the_roll() {
        let mut world = World::default();
        let walker = creature(&mut world, Vec3::ZERO);
        world.party_state.selection.put(&[walker]);
        let _ahead = creature(&mut world, Vec3::new(0.0, 0.3, 0.0));
        crate::world::area::creature_tree::rebuild_creature_trees(&mut world, &|_, _, _| true, &|_, _| {
            crate::world::rooms::RoomMask::ALL
        });
        let (want, streams) = rolled(&world, 1);
        let mut f = crate::scripting::delivery::functions(&mut world);
        let mut blocked = Blocked::Clear;
        let verdict = step(
            &mut f,
            walker,
            Vec3::ZERO,
            Vec3::new(0.0, 1.0, 0.0),
            false,
            true,
            &mut blocked,
            &|_, _| true,
            &|_, _, _| true,
        );
        assert_eq!(verdict, Verdict::Blocked);
        assert_eq!(blocked, want);
        assert_eq!(world.random, streams);
    }
}
