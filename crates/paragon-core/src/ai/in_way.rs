//! A creature in a walker's way (#213, #169), as the move update 0x007A9130 handles it, read in the exe 2026-10-25
//! (paragon-agent-2's helper; the reading handed to lib-agent for DAOLib dev/PATHFINDING.md, the names to the address
//! library):
//!
//! - **Who is in the way** (0x0073F230): from the walker's place a probe at most 0.25 m toward its next waypoint; the
//!   creatures near it whose stamp disc the stretch from the walker to the probe (and its own radius beyond) crosses,
//!   widened by its radius on each side for a walker wider than 0.2 m, or that it already overlaps ([`in_the_way`]).
//! - **What is done with them** out of combat (0x007A3810): a party member in the way is pushed aside where it can be
//!   (a front-queued move to a safe spot beside the walker's line, 0x006AC0A0); a follow move (flag 12) whose way the
//!   controlled creature blocks ends as done; anything else blocks ([`judge`]). In combat the list goes straight to the
//!   reaction (0x007A8FF0).
//! - **The reaction** (0x007A3A20): the walker waits 200 to 399 ms or searches its way again, by a roll or, between two
//!   active party members, by control and formation slot ([`react`]); its clock is the creature's movement tick
//!   (CCCreature::vfunction69 0x006BB890, [`Blocked::tick`]). A ghost (+0xC90, SetCreatureIsGhost) neither is in
//!   anyone's way nor minds anyone in its own.

use std::cell::Cell;
use std::ops::{Deref, DerefMut};

use crate::ai::movement::creature_stamps::is_ghost;
use crate::ai::pathfinding::placement::SafeLocationAsk;
use crate::game::Game;
use crate::game::combat::attack::reach;
use crate::game::commands::{Location, PLAY_ANIMATION, WAIT};
use crate::game::creature_update;
use crate::game::party::membership;
use crate::game::party::selection;
use crate::math::Vec3;
use crate::tables::apr_base;
use crate::world::World;
use crate::world::area::creature_tree;
use crate::world::game::Data;
use crate::world::placement;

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
/// MoveToLocation's flag 9, which the push's move sets (`CCCreature::PushAside` 0x006AC0A0, its `QueueMoveToLocation`
/// call at 0x006AC1F0). Nothing reads it: every `CDataArrays::GetFlag` call of the move's handlers pushes another index
/// (0 to 8, 0xA at 0x00745772, 0xC at 0x007A39F4, 0xD to 0xF), so it only marks the move (no reader through 0x00A5A280
/// was found).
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
    /// 4: waiting for its ms; the move update answers 0 at its head (0x007A9190: no search, no walk, no standing
    /// count).
    Waiting(i32),
}

impl Blocked {
    /// The creature's movement tick (0x006BB890, for the living), `ms` its frame's milliseconds (dt x 1000.0 truncated
    /// by `_ftol2_sse`, [`crate::ai::movement::controller_ms`], 0x006BB8B0): a wait run out asks a search, a settling
    /// run out clears. Answers whether the walker is to stand now: a wait with time left drops its walk each tick
    /// (0x006A2A20: the path's data zeroed, 0x00A62F30, and the movement state 0, 0x00A63800(0), when it is moving).
    pub fn tick(&mut self, ms: i32) -> bool {
        match *self {
            Self::Waiting(t) if t < 1 => {
                *self = Self::Repath;
                false
            }
            Self::Waiting(t) => {
                *self = Self::Waiting(t - ms);
                true
            }
            Self::Settling(t) if t < 1 => {
                *self = Self::Clear;
                false
            }
            Self::Settling(t) => {
                *self = Self::Settling(t - ms);
                false
            }
            Self::Clear | Self::Repath => false,
        }
    }

    /// The state number the exe keeps (`[creature+0xA40]` +0): 0 nothing, 2 search again, 3 settling, 4 waiting.
    pub fn state(&self) -> i32 {
        match self {
            Self::Clear => 0,
            Self::Repath => 2,      // MoveUpdate 0x007A9130 tests state 2
            Self::Settling(_) => 3, // MoveUpdate 0x007A9130 sets state 3
            Self::Waiting(_) => 4,  // 0x007A3B90 sets state 4
        }
    }

    /// Part of `KeepWalkerOutOfConversation` (0x007A3B90) holds a walker: state 4 with the timer 0x7FFFFFFF.
    pub fn keep(&mut self) {
        *self = Self::Waiting(crate::conversation::keep_out::KEPT_TIMER);
    }

    /// Part of `GameModeDialog::Leave` (0x006910D0) writes 0 into the timer of each walker it kept (`Movement()` +4),
    /// whatever the state has become; a state with no timer (nothing, search again) has nothing to set.
    pub fn release(&mut self) {
        match self {
            Self::Settling(t) | Self::Waiting(t) => *t = 0,
            Self::Clear | Self::Repath => {}
        }
    }

    /// A fresh search by the move update (flag 3, or state 2): state 3 for [`SETTLE_MS`] (0x007A92A1).
    pub fn searched(&mut self) {
        *self = Self::Settling(SETTLE_MS);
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
    let t = if len2 == 0.0 {
        len2
    } else {
        // p - a by SUBPS (0x004EE6BF).
        let (apx, apy, apz) = (px - ax, py - ay, pz - az);
        // The products and sums kept on the x87 stack, the dot stored as a float (0x004EE6DD), then divided
        // (0x004EE6E5) and stored (0x004EE6E9).
        let dot = (wide(apy) * wide(aby) + wide(abx) * wide(apx) + wide(abz) * wide(apz)) as f32;
        dot / len2
    };
    // Each t * (b - a) stored as a float (0x004EE700-0x004EE710), added to `a` by ADDPS (0x004EE719).
    Vec3::new(ax + t * abx, ay + t * aby, az + t * abz)
}

/// `v`'s length in x and y, z ignored: `Vector3::Length2D` (0x00679FB0). The squares and their sum kept on the x87
/// stack (wider than a float, done in f64 here), the sum stored as a float (0x00679FDF), so one past a float's range is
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

thread_local! {
    /// Reused buffer for sphere query and in-the-way filtering so per-frame checks avoid heap allocations.
    static SCRATCH_IDS: Cell<Vec<u32>> = const { Cell::new(Vec::new()) };
}

/// Panic- and re-entrancy-safe borrow of a reusable `Vec<u32>` from [`SCRATCH_IDS`].
struct ScratchIds(Vec<u32>);

impl ScratchIds {
    fn take() -> Self {
        let mut buf = SCRATCH_IDS.with(Cell::take);
        buf.clear();
        Self(buf)
    }
}

impl Deref for ScratchIds {
    type Target = Vec<u32>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for ScratchIds {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl Drop for ScratchIds {
    fn drop(&mut self) {
        let mut buf = std::mem::take(&mut self.0);
        buf.clear();
        SCRATCH_IDS.with(|cell| {
            let current = cell.take();
            cell.set(if buf.capacity() >= current.capacity() {
                buf
            } else {
                current
            });
        });
    }
}

/// Precomputed geometry for testing candidate creatures against a walker's probe stretch.
struct ProbeStretch {
    at: Vec3,
    probe: Vec3,
    dir: Vec3,
    end: Vec3,
    is_wide: bool,
    left_at: Vec3,
    left_end: Vec3,
    right_at: Vec3,
    right_end: Vec3,
}

impl ProbeStretch {
    fn new(at: Vec3, r: f32, probe: Vec3) -> Self {
        let dir = (probe - at).normalized();
        let side = Vec3::new(r * dir.y, -dir.x * r, 0.0);
        let end = probe + dir * r;
        Self {
            at,
            probe,
            dir,
            end,
            is_wide: f64::from(r) > NARROW,
            left_at: at + side,
            left_end: end + side,
            right_at: at - side,
            right_end: end - side,
        }
    }

    fn blocks(&self, blocker_at: Vec3, blocker_radius: f32) -> bool {
        let wide = f64::from;
        // The offset by SUBPS (0x0073F37E); the dot's products and sums kept on the x87 stack, y first, stored as a
        // float (0x0073F398-0x0073F3BD).
        let m = blocker_at - self.at;
        let ahead =
            ((wide(m.y) * wide(self.dir.y) + wide(m.x) * wide(self.dir.x)) + wide(m.z) * wide(self.dir.z)) as f32;
        // Ahead (a NaN goes the behind way: the JP at 0x0073F3D0): the stretch's centre line, then, for a walker
        // wider than 0.2 m (a NaN radius is narrow: the JNZ at 0x0073F425), its sides.
        if ahead >= 0.0
            && (segment_meets_sphere(blocker_at, blocker_radius, self.at, self.end) > 0
                || self.is_wide
                    && (segment_meets_sphere(blocker_at, blocker_radius, self.left_at, self.left_end) > 0
                        || segment_meets_sphere(blocker_at, blocker_radius, self.right_at, self.right_end) > 0))
        {
            return true;
        }
        // The near test (0x0073F4F2), in x and y: kept while the walker or the probe is on its disc. Each offset by
        // SUBPS, its squares summed on the x87 stack, y first, then stored as a float (0x0073F545, 0x0073F56A); the
        // radius squared stored as a float (0x0073F504).
        let flat = |p: Vec3| {
            let d = blocker_at - p;
            (wide(d.y) * wide(d.y) + wide(d.x) * wide(d.x)) as f32
        };
        let r2 = blocker_radius * blocker_radius;
        !(r2 < flat(self.at) && r2 < flat(self.probe))
    }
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
    if near.is_empty() {
        return Vec::new();
    }
    let stretch = ProbeStretch::new(at, r, probe);
    near.iter()
        .filter(|b| stretch.blocks(b.at, b.radius))
        .map(|b| b.id)
        .collect()
}

/// Whether a nearby candidate creature passes the 0x0073F0E0 filters (alive, visible, placed), yielding its position and
/// stamp radius.
fn near_candidate(
    world: &World,
    tables: &dyn Data,
    mover: u32,
    id: u32,
    view: &dyn Fn(&World, u32, u32) -> bool,
) -> Option<(Vec3, f32)> {
    world.get(id)?;
    if world
        .script_state(id)?
        .locals
        .ints
        .get(crate::game::effects::death::SPAWN_DEAD)
        .is_some_and(|d| *d >= 1)
        || !view(world, mover, id)
    {
        return None;
    }
    Some((world.place(id)?.position, placement::movement_radius(world, tables, id)))
}

/// Populates `out` with the raw sphere query results for `mover` (with `mover` itself removed), returning false if the
/// walker is not placed or not in a room.
fn query_near_ids(
    world: &World,
    tables: &dyn Data,
    mover: u32,
    view: &dyn Fn(&World, u32, u32) -> bool,
    out: &mut Vec<u32>,
) -> bool {
    let Some((area, centre)) = world.place(mover).map(|o| (o.area, o.position)) else {
        return false;
    };
    if !view(world, mover, mover) {
        return false;
    }
    let reach = reach::per_space(world, tables, mover) + NEAR_PAD;
    // The query is made with the mask of the room at the mover's place (`RoomAt` of +0x120, its +0x278, 0x0073F156).
    let query = tables
        .rooms_seen(world, mover)
        .unwrap_or(crate::world::rooms::RoomMask::ALL);
    creature_tree::creatures_near_into(world, area, query, centre, reach, out);
    out.retain(|&id| id != mover);
    true
}

/// The creatures near a walker that 0x0073F0E0 hands 0x0073F230 (DAOLib 1e13674, PATHFINDING.md "A creature in the
/// walker's way"): none for a walker in no room (CCArea::RoomAt); else the area query's (SpatialQuerySphere, as DAOLib
/// dev/COMBAT.md's candidates: a room seen from the walker's, `view`, and a room of their own) within a 3-D centre
/// distance of its personal space and 1 m, inclusive, itself left out and any whose local CREATURE_SPAWN_DEAD is 1 or
/// more (0x0073F0E0, read whole, the call passing 0 for its party filter at 0x007A38CC and 0x007A9101). The query's
/// entries are the creatures `CCArea::RebuildCreatureTree` (0x00686C10, each world update) keeps: those of the area's
/// list with a room (+0x41C), flagged by `KDCreatureNode::SetCreature` (0x0067A2F0) dead (`CCCreature::IsDead`
/// 0x006A3660, left out by 0x00685B50), party byte and active (`CCObject::IsActive`, required). The entries and their
/// order are the tree walk's ([`crate::world::area::creature_tree::creatures_near`], `SpatialQueryNode` 0x00685B50 over
/// the tree `BuildCreatureTreeNode` 0x00685D20 made): the creatures alive and active, in their places, as the frame's
/// rebuild saw them, the nearer side of each branch first; the sphere is centred on the mover's own position (+0x120,
/// `MOVSS` of `param_1 + 0x120` into the sphere, 0x0073F0E0) and has the radius the caller gives (`param_2`); the party
/// filter (0x0073F0E0's third argument) is 0.
pub fn near(world: &World, tables: &dyn Data, mover: u32, view: &dyn Fn(&World, u32, u32) -> bool) -> Vec<Near> {
    let mut ids = ScratchIds::take();
    if !query_near_ids(world, tables, mover, view, &mut ids) || ids.is_empty() {
        return Vec::new();
    }
    ids.iter()
        .filter_map(|&id| {
            let (at, radius) = near_candidate(world, tables, mover, id, view)?;
            Some(Near { id, at, radius })
        })
        .collect()
}

/// apr_base's `BumpLevel` of a creature's appearance (the appearance entry's +0xA4, filled at 0x00748443 from the
/// column hash 0x744DFB70).
fn bump_level(world: &World, tables: &dyn Data, o: u32) -> i32 {
    apr_base::bump_level(tables, world.model_state(o).map_or(0, |o| o.appearance))
}

/// Whether a creature can be pushed aside (0x006A8D10): one whose party byte is set (+0xC95,
/// `creature_update::party_byte`: an active party member or a non-party follower, as its last update made it) with no
/// command queued (+0x2D4) whose current command is none, a Wait or a PlayAnimation, unless it is the controlled
/// creature in combat.
pub fn pushable(world: &World, b: u32, in_combat: &dyn Fn(&World, u32) -> bool) -> bool {
    if b == selection::controlled(world.party_state()) && in_combat(world, b) {
        return false;
    }
    if !creature_update::party_byte(world, b) {
        return false;
    }
    world.orders(b).is_some_and(|o| {
        o.commands.is_empty()
            && o.current
                .as_ref()
                .is_none_or(|c| c.kind == WAIT || c.kind == PLAY_ANIMATION)
    })
}

/// The push (0x006AC0A0): `b` gets a move to a safe spot beside the walker's line, at both personal spaces from the
/// projection of its place on the line through the walker and the probe (0x004EE610, t not clamped), looked for within
/// 5 of its personal spaces (GetSafeLocation 0x0073E370: reachable 0, on the ground, no creature check). Queued in
/// front with a hard clear (override 2), running, flag 6 clear, flag 9 set, player-issued (QueueNewCommand's fifth
/// argument 1, which raises EVENT_TYPE_PLAYER_COMMAND_ADDED in QueueCommand 0x0073CD10 and nothing else) (0x0069EF30
/// from 0x006AC20B). Answers whether it was pushed.
fn push(
    game: &mut Game<'_>,
    mover: u32,
    at: Vec3,
    probe: Vec3,
    b: u32,
    in_combat: &dyn Fn(&World, u32) -> bool,
) -> bool {
    if !pushable(game.world, b, in_combat) {
        return false;
    }
    let Some((there, area, facing)) = game.world.place(b).map(|o| (o.position, o.area, o.facing())) else {
        return false;
    };
    let p = project_on_line(at, probe, there);
    let away = ((there - p).normalized() + (there - at).normalized()).normalized();
    let b_space = reach::per_space(game.world, game.tables, b);
    let spaces = reach::per_space(game.world, game.tables, mover) + b_space;
    let spot = p + (away * spaces);
    let reach = PUSH_REACH * b_space;
    let probe_b = placement::safe_probe(game.world, game.tables, b, false);
    let grid = game.world.area_grids().get(area);
    // GetSafeLocation for the pushed creature's mover within five of its personal spaces, reachable 0, snap 1, no
    // creature check, from radius 0; only its answer 1 moves it.
    let ask = SafeLocationAsk {
        min_radius: 0.0,
        max_radius: reach,
        reachable: false,
        snap: true,
    };
    let Some(placement::SafeSearch::Found(found)) = game.tables.get_safe_location(grid, spot, ask, &probe_b) else {
        return false;
    };
    // QueueMoveToLocation (CALL 0x006AC20B, its arguments pushed at 0x006AC1EC-0x006AC202): run 1, distance 0, flag 6
    // clear, delay 0, front 1, static 0, player issued 1, override 2, flag 9 set, flag 12 clear. QueueNewCommand raises
    // PLAYER_COMMAND_ADDED on the pushed creature's script ahead of the clear, as for any player's command.
    crate::game::party::follow::queue_move_to_location(
        game,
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

/// 0x007A3810's loop out of combat over the creatures in the way (`list`, 0x0073F230's order): who blocks, who is
/// pushed aside, and the follow move's end. `follow` is the walker's command's flag 12. Party is the party byte of each
/// (`InPartyByte` 0x0069F140 at 0x007A38EC and 0x007A3954, [`crate::game::creature_update::party_byte`]): a non-party
/// follower counts, and a creature whose update has not set it does not.
pub fn judge(
    game: &mut Game<'_>,
    mover: u32,
    at: Vec3,
    probe: Vec3,
    list: &[u32],
    follow: bool,
    in_combat: &dyn Fn(&World, u32) -> bool,
) -> Verdict {
    if list.is_empty() {
        return Verdict::Clear;
    }
    let mover_in_party = creature_update::party_byte(game.world, mover);
    let mover_bump = (!mover_in_party).then(|| bump_level(game.world, game.tables, mover));
    let controlled = selection::controlled(game.world.party_state());
    let mut blocked = false;
    for &b in list {
        if is_ghost(game.world, b) {
            continue;
        }
        let b_in_party = creature_update::party_byte(game.world, b);
        let pushed = if let Some(mover_bump) = mover_bump {
            b_in_party
                && bump_level(game.world, game.tables, b) <= mover_bump
                && push(game, mover, at, probe, b, in_combat)
        } else if !b_in_party {
            false
        } else if b != controlled {
            push(game, mover, at, probe, b, in_combat)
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
    if is_ghost(world, mover) || is_ghost(world, b) || *blocked != Blocked::Clear {
        return;
    }
    let wait = |world: &mut World| Blocked::Waiting(world.random_mut().random_wait_ms());
    if membership::in_party(world, mover) && membership::in_party(world, b) {
        let controlled = selection::controlled(world.party_state());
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
    let roll = world.random_mut().random_below(REPATH_ROLL_RANGE) as i32; // RandomBelow 0x0053DF70
    *blocked = if roll <= REPATH_CHANCE - (n - 1) * REPATH_LESS_EACH {
        Blocked::Repath
    } else {
        wait(world)
    };
}

/// One run of the move update's in-the-way step for a walker at `at` whose next waypoint is `delta` away: out of combat
/// 0x007A3810 (a ghost walker minds no one) then, on 1, 0x007A3A20; in combat 0x007A8FF0, with no ghost test of its
/// own, the list straight to the reaction (whose own tests leave a ghost alone). `in_combat` is 0x006A2580 of any
/// creature; `view` whether a creature's room is seen from another's (and, of itself, that it is in a room).
pub fn step(
    game: &mut Game<'_>,
    mover: u32,
    at: Vec3,
    delta: Vec3,
    follow: bool,
    fighting: bool,
    blocked: &mut Blocked,
    in_combat: &dyn Fn(&World, u32) -> bool,
    view: &dyn Fn(&World, u32, u32) -> bool,
) -> Verdict {
    if !fighting && is_ghost(game.world, mover) {
        return Verdict::Clear;
    }
    let mut list = ScratchIds::take();
    let probe = ahead_into(game, mover, at, delta, view, &mut list);
    if fighting {
        react(game.world, blocked, mover, &list);
        return if list.is_empty() {
            Verdict::Clear
        } else {
            Verdict::Blocked
        };
    }
    let verdict = judge(game, mover, at, probe, &list, follow, in_combat);
    if verdict == Verdict::Blocked {
        react(game.world, blocked, mover, &list);
    }
    verdict
}

/// The keys' drive's call (`CSSubActionHandler::Drive` 0x007A8C20 at 0x007A8F3A): 0x007A3810 over the creatures in the
/// way of the drive's direction (its probe a quarter metre ahead, the unit direction having a 2-D length of 1), every
/// frame the drive runs, so a party member in the way is pushed aside as it is for a move's walk. The drive ignores the
/// answer: it neither waits nor searches (the reaction 0x007A3A20 is the move update's, 0x007A95DF), a creature that
/// cannot be pushed aside is left to the controller's capsule.
pub fn drive(
    game: &mut Game<'_>,
    mover: u32,
    at: Vec3,
    direction: Vec3,
    in_combat: &dyn Fn(&World, u32) -> bool,
    view: &dyn Fn(&World, u32, u32) -> bool,
) {
    if is_ghost(game.world, mover) {
        return;
    }
    let mut list = ScratchIds::take();
    let probe = ahead_into(game, mover, at, direction, view, &mut list);
    judge(game, mover, at, probe, &list, false, in_combat);
}

/// The probe toward `delta` and the creatures in the way of it filled in place into `out` (0x007A3810's head, then
/// 0x0073F230 over 0x0073F0E0's list).
fn ahead_into(
    game: &Game<'_>,
    mover: u32,
    at: Vec3,
    delta: Vec3,
    view: &dyn Fn(&World, u32, u32) -> bool,
    out: &mut Vec<u32>,
) -> Vec3 {
    let probe = probe(at, delta);
    let world: &World = game.world;
    let tables = game.tables;
    if !query_near_ids(world, tables, mover, view, out) || out.is_empty() {
        return probe;
    }
    let stretch = ProbeStretch::new(at, placement::movement_radius(world, tables, mover), probe);
    out.retain(|&id| {
        near_candidate(world, tables, mover, id, view)
            .is_some_and(|(blocker_at, blocker_radius)| stretch.blocks(blocker_at, blocker_radius))
    });
    probe
}
