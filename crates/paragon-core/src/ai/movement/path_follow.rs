//! The movement controller's path following: a frame's step along the path (`FollowPath`, `AdvanceAlongPath`,
//! `AdvanceWaypoint`) or along a driven direction (`StepPosition`), the desired facing it keeps
//! (`SetDesiredFacing`), and what the move update's search block does.

use crate::math::{TOLERANCE, Vec2, Vec3};
use std::cmp::Ordering;

/// What a frame of `MovementController::StepPosition` (0x00A63D50) did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SteppedPosition {
    /// The frame's target (the frame's position, written back at 0x00A63DD1).
    pub position: Vec2,
    /// The desired facing `SetDesiredFacing` (0x00A638B0, [`desired_facing_along`]) keeps (+0x90) of the direction to
    /// the move target, zero where it keeps none; none where the controller has no move target (+0xF8 clear,
    /// 0x00A63DDB) and the desired facing is left.
    pub desired_facing: Option<Vec2>,
}

/// `MovementController::StepPosition` (0x00A63D50), a frame of a driven controller: the position moves along the move
/// direction (+0x80, `direction`) by `step`, `SlopeFactor`'s (0x00A63450) answer for `StepLength` (0x00A63100) of the
/// speed `UpdateSpeed` (0x00A635D0) has just set: each lane the factor times the direction rounded to a float (`FSTP
/// float` at 0x00A63DB5..0x00A63DC5), then added as floats (`ADDPS` at 0x00A63DCE). No waypoint is reached. With a move
/// target (+0xF8), `DirectionToTarget` (0x00A63770) from the position just stepped to, which `target_direction`
/// answers, is given to `SetDesiredFacing` (0x00A638B0): its standing turn comes only from state 0, never a stepping
/// controller's, so only the desired facing it keeps comes of it.
///
/// Left to the caller: `UpdateSpeed` (0x00A63D75), `StepLength` (0x00A63D80) and `SlopeFactor` (0x00A63D9D), whose
/// answer is `step`; the ground normal copied to +0xB0 (0x00A63D96) for `SlopeFactor`; and `TurnTowardMovement`
/// (0x00A63DF7), run after it whatever happened.
pub fn step_position(
    here: Vec2,
    direction: Vec2,
    step: f32,
    target_direction: impl FnOnce(Vec2) -> Option<Vec3>,
) -> SteppedPosition {
    let position = Vec2::new(here.x + step * direction.x, here.y + step * direction.y);
    let desired_facing = target_direction(position).map(|toward| {
        let Vec3 { x, y, z: _ } = desired_facing_along(toward).unwrap_or(Vec3::ZERO);
        Vec2::new(x, y)
    });
    SteppedPosition {
        position,
        desired_facing,
    }
}

/// The step length a frame's blend counts in (`AdvanceAlongPath` 0x00A63F40, the double at 0x00AF70B8, divided into the
/// step at 0x00A63FDA).
const BLEND_STEP: f32 = 0.075;

/// What is kept of the last heading per [`BLEND_STEP`] of the step (`AdvanceAlongPath` 0x00A63F40, the float at
/// 0x00AF91D0, raised to the count by `std::_Pow_int<float>` at 0x00A6400B).
const BLEND_KEEP: f32 = 0.9;

/// The weight of a frame's new heading in the follower's move direction (`AdvanceAlongPath` 0x00A63F40): `1 -
/// 0.9^ceil(step / 0.075)` ([`BLEND_KEEP`], [`BLEND_STEP`]; `s_blendAdvanceStep`, 1, switches it on, else 1). The
/// quotient is the float step over the double, rounded to a float (0x00A63FE0), then `ceil` and `_ftol2_sse`'s
/// truncation; `_Pow_int` squares and multiplies in floats as `powi` does. The heading of a path is a moving average of
/// the directions to its waypoints with a time constant of a few frames.
pub fn heading_blend(step: f32) -> f32 {
    let n = (step / BLEND_STEP).ceil() as i32;
    1.0 - BLEND_KEEP.powi(n)
}

/// How near a waypoint that is not the last the follower looks past it, at the next one (`AdvanceAlongPath` 0x00A63F40
/// tests the distance against \[0x00AE7104\], 0.5).
pub const LOOK_PAST: f32 = 0.5;

/// The walker's next waypoint once a search under way has grown its path (RequestPath 0x0073EA80 answering 2, 3 or 7 to
/// the move update 0x007A9130, which then goes on at 0x007A935F with `MovementPath::NextWaypoint` 0x00A625E0 as it
/// stands). The driver writes the path in place (the legs append, the passes rewrite from the follower's index on:
/// `Smoother::follow`, W.44), and nothing in RequestPath or the move update sets the path's index (+0x88), so the
/// walker keeps heading for the waypoint index it had. Only `AdvanceWaypoint` (0x00A63E10) moves it. Clamped to the
/// path, from `first`, the waypoint its follower heads for first (`PathSearch::first_waypoint`: the path still holds
/// its start at 0, which only a path that starts away from the mover is walked to).
pub fn grown_path_next(next: usize, len: usize, first: usize) -> usize {
    next.clamp(first, len.saturating_sub(1).max(first))
}

/// `MovementController::AdvanceWaypoint` (0x00A63E10): the index the path's next waypoint moves to when the path has
/// `len` points, none when it is refused. It advances only while the index is under the count less one (`JGE` at
/// 0x00A63E4A), so the index never passes the last waypoint, and a path with no points (0x00A63E3E `JLE`) refuses.
pub fn advance_waypoint(next: usize, len: usize) -> Option<usize> {
    (len > 0 && next + 1 < len).then_some(next + 1)
}

/// What a frame of the path follower did (`MovementController::AdvanceAlongPath` 0x00A63F40, from `FollowPath`
/// 0x00A64350, which `MoveUpdate` 0x007A9130 calls with the creature's position before `SetPosition` moves it there by
/// its controller).
#[derive(Debug, PartialEq)]
pub struct Advance {
    /// The frame's target.
    pub position: Vec2,
    /// The move direction (+0x80), a unit vector: `FollowPath` stores it and gives it to `SetDesiredFacing`.
    pub direction: Vec2,
    /// The waypoint was passed: `AdvanceWaypoint` (0x00A63E10) moves the index on, and at the last one is refused.
    pub passed: bool,
    /// The last waypoint was reached: the path is done (the answer `FollowPath` sets state 3 by).
    pub done: bool,
}

/// The stop radius of a walk's path (`MovementPath` +0x90): `CSSubActionHandler::MoveUpdate` (0x007A9130) stores its
/// `radius` argument there before it asks for the path (`FSTP [EBX+0x90]` at 0x007A92E8), and each of its five callers
/// (0x007A9BB9, 0x007A9E46, 0x007AA05D, 0x007AA546, 0x007AA7CC) passes the float 0.05 at 0x00AF88AC. Within it of the
/// last waypoint the follower takes the waypoint as reached ([`aim_along_path`]).
pub const STOP_RADIUS: f32 = 0.05;

/// A path waypoint whose horizontal `(x, y)` coordinates can be read directly without allocating a `Vec<Vec2>`.
pub trait PathPoint {
    fn xy(self) -> Vec2;
}

impl PathPoint for Vec2 {
    fn xy(self) -> Vec2 {
        self
    }
}

impl PathPoint for Vec3 {
    fn xy(self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }
}

/// The direction the follower aims in before it is blended and the position it steps to: from `here`, with `path` the
/// waypoints (the creature's start is the first, so `next` is 1 when it sets out) and `step` the frame's distance.
/// - A waypoint no farther than the step is the target and passed at once, whatever the controller then does with the
///   step; the aim is at the waypoint after it (the last one stays the last). So a waypoint the controller holds a few
///   centimetres short of (a wall's skin at a corner) is left behind and the next frame aims at the one after.
/// - A farther one is stepped toward. Within [`LOOK_PAST`] of it, if it is not the last, the aim is at the one after
///   it.
/// - At the last waypoint under the path's stop radius (`MovementPath` +0x90; the test is `radius <= distance` for the
///   normal step) the waypoint is taken as reached at once, the creature set on it, the path done, the aim unchanged
///   (the compare at 0x00A64131). The move update writes the radius before each path request ([`STOP_RADIUS`]).
///
/// - A waypoint farther than the step but at no distance (a step below 0) is neither stepped toward nor passed: the
///   creature stays and the aim is `previous` (0x00A641FB, `0 < distance` failing, to 0x00A642D9).
/// - `next` past the last waypoint steps nothing and aims at `previous`; the path is done only at exactly one past it
///   (0x00A63F99: `NextWaypoint == count`), or when it has no points (0x00A63F84).
///
/// The distance is the root of x*x + y*y (0x00A640B9 to 0x00A640F9), each step a float's by the game thread's 24-bit
/// x87 (device flags 0x00865610, see [`crate::ai::ai_slice::ms_of`]), and every direction `Vector3::Normalized`
/// (0x00451A30): (1, 0) for one too short ([`crate::math::NO_DIRECTION_SQUARED`]).
/// Distances and the aims past a waypoint are across the ground: the exe's aims are three-dimensional with the path's
/// points on the creature's ground, which Paragon's grid heights are not.
pub fn aim_along_path<P: PathPoint + Copy>(
    here: Vec2,
    path: &[P],
    next: usize,
    stop_radius: f32,
    step: f32,
    previous: Vec2,
) -> Advance {
    let n = path.len();
    if n == 0 || next >= n {
        return Advance {
            position: here,
            direction: previous,
            passed: false,
            done: n == 0 || next == n,
        };
    }
    let wp = path[next].xy();
    let to = wp - here;
    let distance = (to.x * to.x + to.y * to.y).sqrt();
    let last = next == n - 1;
    let toward = |p: Vec2| (Vec2::new(p.x - here.x, p.y - here.y)).normalized();
    if last && stop_radius > distance {
        return Advance {
            position: wp,
            direction: previous,
            passed: true,
            done: true,
        };
    }
    // 0x00A641EB: `step < distance` failing (a NaN step too) takes the waypoint.
    if step.partial_cmp(&distance) != Some(Ordering::Less) {
        let advanced = advance_waypoint(next, n);
        return Advance {
            position: wp,
            direction: toward(path[advanced.unwrap_or(next)].xy()),
            passed: true,
            done: advanced.is_none(),
        };
    }
    if distance.partial_cmp(&0.0) != Some(Ordering::Greater) {
        return Advance {
            position: here,
            direction: previous,
            passed: false,
            done: false,
        };
    }
    // 0x00A6420A..0x00A64247: the unit direction (`Normalized`) scaled by the step (`Scale3` 0x008D8B00), added.
    let way = to.normalized();
    let position = here + way * step;
    let direction = if distance < LOOK_PAST && !last {
        toward(path[next + 1].xy())
    } else {
        way
    };
    Advance {
        position,
        direction,
        passed: false,
        done: false,
    }
}

/// [`aim_along_path`] with its heading blended into the controller's last one (`previous`, +0x7C): the move direction
/// is `normalize((1 - a) previous + a aim)` for `a` = [`heading_blend`] of the step, or 1 on the first call of a path
/// (`fresh`: `NextWaypoint` 0 with the flag at +8 clear, which skips the start point and takes the aim whole). On that
/// first call the aim `aim_along_path` keeps where it neither steps nor looks on (the stop radius, a step below 0) is
/// not `previous` but `Normalized(waypoint - previous)` (0x00A64064..0x00A6409E: the controller's direction taken from
/// the waypoint as though it were a position). A path with no points writes no direction (0x00A63F84 returns before the
/// blend): `previous` comes back as it is.
pub fn advance_along_path<P: PathPoint + Copy>(
    here: Vec2,
    path: &[P],
    next: usize,
    stop_radius: f32,
    step: f32,
    previous: Vec2,
    fresh: bool,
) -> Advance {
    let fresh_point = path.get(next).filter(|_| fresh).copied().map(PathPoint::xy);
    let held = fresh_point.map_or(previous, |wp| {
        (Vec2::new(wp.x - previous.x, wp.y - previous.y)).normalized()
    });
    let mut advance = aim_along_path(here, path, next, stop_radius, step, held);
    if path.is_empty() {
        return advance;
    }
    let a = if fresh_point.is_some() {
        1.0
    } else {
        heading_blend(step)
    };
    let aim = advance.direction;
    advance.direction = Vec2::new((1.0 - a) * previous.x + a * aim.x, (1.0 - a) * previous.y + a * aim.y).normalized();
    advance
}

/// What a frame of `MovementController::FollowPath` (0x00A64350) is given: the controller's values, and its anim
/// controller's, as they stand where the function reads them.
#[derive(Clone, Copy)]
pub struct FollowPathInput<'a, P = Vec2> {
    /// `DistanceToEnd` (0x00A63E80), which the function keeps at +0xE8 (0x00A64373).
    pub remaining: f32,
    /// `MovementAnimController::StopTriggerGuard` (0x00A6ACF0); none where the controller has no anim controller (+0x74
    /// clear, 0x00A6436B).
    pub guard: Option<f32>,
    /// `StopClipTravelLeft` (0x00A636B0) as it stands before `UpdateSpeed` (0x00A635D0) runs, so of the speed the last
    /// frame left; counted only where the guard is under the distance left.
    pub travel_left: f32,
    /// The creature's position (the controller input's +0).
    pub here: Vec2,
    /// The path's points over the ground, as [`advance_along_path`] takes them.
    pub path: &'a [P],
    /// The path's next waypoint.
    pub next: usize,
    /// The path's stop radius (+0x90).
    pub stop_radius: f32,
    /// `StepLength` (0x00A63100, [`step_length`](super::step_length)) of the speed `UpdateSpeed` has just set.
    pub step: f32,
    /// The factor `SlopeFactor` (0x00A63450, [`slope_factor`](super::slope_factor)) finds while the controller is in
    /// state 2 out of combat, 1 otherwise.
    pub slope: f32,
    /// The move direction (+0x80) the follower blends its aim into.
    pub previous: Vec2,
    /// The path is new to the follower ([`advance_along_path`]).
    pub fresh: bool,
    /// `DirectionToTarget` (0x00A63770) from the advanced position, including the new height at a waypoint.
    pub target_direction: &'a dyn Fn(&Advance) -> Option<Vec3>,
}

/// The step a frame of `MovementController::FollowPath` (0x00A64350) took.
#[derive(Debug, PartialEq)]
pub struct Followed {
    /// The frame's target (the input's position, written back at 0x00A64476).
    pub position: Vec2,
    /// The waypoint was passed (`AdvanceAlongPath` moved the index on).
    pub passed: bool,
    /// The controller's move direction (+0x80): `Vector3::Normalized` of the follower's direction (0x00A64479).
    pub move_dir: Vec2,
    /// The desired facing `SetDesiredFacing` (0x00A638B0, [`desired_facing_along`]) keeps (+0x90) of the direction to
    /// the move target where the controller has one, else of the follower's direction: zero where it keeps none.
    pub desired_facing: Vec2,
    /// The slope factor `SlopeFactor` left at +0xD8: the input's, or 1 on the frame the band stopped the controller.
    pub slope: f32,
}

/// What a frame of `MovementController::FollowPath` (0x00A64350) did.
#[derive(Debug, PartialEq)]
pub struct FollowPath {
    /// `SetState(3)` was called: by the stop's band (0x00A643E6) or by the follower's answer that the path is done
    /// (0x00A644BC).
    pub stop: bool,
    /// The step; none where the distance left is not above 0 (0x00A643F8): nothing moves, the move direction, the
    /// desired facing and the slope factor stay, and the path stays new to the follower.
    pub step: Option<Followed>,
}

/// `MovementController::FollowPath` (0x00A64350), a frame of a controller that follows a path:
/// - the stop clip's travel left is counted only with an anim controller whose `StopTriggerGuard` is under the distance
///   left (0x00A6438D: a guard equal, over or NaN counts none), else it is 0; the controller stops (state 3) where the
///   distance left is under that travel plus [`TOLERANCE`] (the double at 0x00AE09B0 added at 0x00A643D5, compared
///   to 0x00A643E6), and the frame goes on;
/// - only with a distance left above 0 (0x00A643EB..0x00A643F8: not 0, not NaN) does it step: `AdvanceAlongPath`
///   (0x00A63F40) by the step times the slope factor, which `SlopeFactor` (0x00A63450) finds only in state 2, so it is
///   1 on the frame the band has just stopped the controller (0x00A6345F); the position is the frame's target; the move
///   direction is the follower's direction normalised again (0x00A64479); the desired facing is `SetDesiredFacing`'s of
///   the direction to the move target, or of the follower's direction (0x00A6448B..0x00A644AF); and a path the follower
///   answers done stops the controller too (0x00A644B4).
///
/// Left to the caller: `UpdateSpeed` (0x00A643B7) and `StepLength` (0x00A643C2), whose result is `step`; the ground
/// normal copied to +0xB0 (0x00A6442F) for `SlopeFactor`, whose factor is `slope`; what `SetState(3)` does
/// (0x00A63800); `SetDesiredFacing`'s state 4, which it enters only from state 0, never a follower's; and
/// `TurnTowardMovement` (0x00A644C4), run after it whatever happened. The follower's output is the stack copy of the
/// input's facing (0x00A64453), which a path with no points would leave as the move direction: such a path has no
/// distance left, so it does not step.
pub fn follow_path<P: PathPoint + Copy>(input: FollowPathInput<'_, P>) -> FollowPath {
    let remaining = input.remaining;
    let counted = match input.guard {
        Some(guard) if guard < remaining => input.travel_left,
        _ => 0.0,
    };
    let banded = remaining < counted + TOLERANCE;
    if remaining.partial_cmp(&0.0) != Some(Ordering::Greater) {
        return FollowPath {
            stop: banded,
            step: None,
        };
    }
    let slope = if banded { 1.0 } else { input.slope };
    let advance = advance_along_path(
        input.here,
        input.path,
        input.next,
        input.stop_radius,
        input.step * slope,
        input.previous,
        input.fresh,
    );
    let Vec2 { x: dx, y: dy } = advance.direction;
    let Vec3 { x: fx, y: fy, z: _ } =
        desired_facing_along((input.target_direction)(&advance).unwrap_or(Vec3::new(dx, dy, 0.0)))
            .unwrap_or(Vec3::ZERO);
    FollowPath {
        stop: banded || advance.done,
        step: Some(Followed {
            position: advance.position,
            passed: advance.passed,
            move_dir: advance.direction.normalized(),
            desired_facing: Vec2::new(fx, fy),
            slope,
        }),
    }
}

/// The angle, degrees, a desired facing must be off the facing for a standing turn to begin (`SetDesiredFacing`
/// 0x00A638B0's compare at 0x00A6395B with the double at 0x00B596E0, 0.9999989867210388: the float 0.999999 widened).
pub const TURN_ANGLE: f32 = 0.999_999;

/// What `MovementController::SetDesiredFacing` (0x00A638B0) did with a direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DesiredFacing {
    /// The direction was too short (squared length 1e-6 or less, 0x00A638EA): the desired facing cleared to zero
    /// (0x00A63999), the state left.
    Cleared,
    /// The desired facing set (+0x90) and the facing already along it, to within [`TURN_ANGLE`] (0x00A63969): the state
    /// left.
    Faced(Vec3),
    /// The desired facing set and the controller idle and free (0x00A6396B..0x00A63987): `SetState(4)`, a standing
    /// turn.
    Turn(Vec3),
    /// The desired facing set, the state left: the controller not idle (0x00A63972), or drawn with a root-motion clip
    /// held (0x00A63987).
    Held(Vec3),
}

impl DesiredFacing {
    /// The desired facing the controller keeps (+0x90): zero where cleared.
    pub fn desired(self) -> Vec3 {
        match self {
            Self::Cleared => Vec3::ZERO,
            Self::Faced(d) | Self::Turn(d) | Self::Held(d) => d,
        }
    }
}

/// The desired facing `MovementController::SetDesiredFacing` (0x00A638B0) keeps for a direction: none where its squared
/// length in 3-D (z*z + (x*x + y*y), 0x00A638BF..0x00A638DF) is 1e-6 (the float at 0x00B596B8) or less, or NaN (`TEST
/// AH, 0x41` / `JNZ` at 0x00A638EA takes the unordered compare too); else the direction on the ground normalised
/// (`Vector3::Normalized` 0x00451A30 of (x, y, 0), 0x00A6390D), so one straight up or down is (1, 0, 0).
pub fn desired_facing_along(direction: Vec3) -> Option<Vec3> {
    let Vec3 { x, y, z: _ } = direction;
    let long = direction.length_squared() > crate::math::NO_DIRECTION_SQUARED;
    long.then(|| Vec3::new(x, y, 0.0).normalized()) // CALL 0x00451A30
}

/// `MovementController::SetDesiredFacing` (0x00A638B0): a `direction` with no desired facing ([`desired_facing_along`])
/// clears it (0x00A63999); else that is stored (+0x90, 0x00A6391B). With the controller's `facing` (+0xA0) not at or
/// under the 1e-6 squared length (the `JNP` at 0x00A63952 takes only less or equal, so a NaN one is measured too) and
/// `Vector3::AngleBetween` (0x004D4C90) of the two not over [`TURN_ANGLE`] (`JNZ` at 0x00A63969 on less, equal or
/// unordered: a NaN angle also ends here), nothing more. Else the controller in state 0 (+0xF0) is set to state 4
/// (`SetState` 0x00A63800) unless its byte +0x74 (`drawn`, what `CCCreature::SetVisible` stores) is set and its
/// animation set's +0xC0 holds a root-motion clip (`root_clip_held`, `CCObject::IsRootMotionClipHeld` 0x00695670's
/// test).
///
/// Left: the `MOVAPS` at 0x00A6391B also stores `Normalized`'s fourth lane at +0x9C, the vector's padding, which
/// nothing reads.
pub fn set_desired_facing(
    direction: Vec3,
    facing: Vec3,
    idle: bool,
    drawn: bool,
    root_clip_held: bool,
) -> DesiredFacing {
    let Some(desired) = desired_facing_along(direction) else {
        return DesiredFacing::Cleared; // JNZ at 0x00A638EA
    };
    let Vec3 { x: fx, y: fy, z: fz } = facing;
    // Summed y, x, then z (0x00A63922..0x00A6393D).
    let facing_short = (fy * fy + fx * fx) + fz * fz <= crate::math::NO_DIRECTION_SQUARED;
    // Not over, so a NaN angle is faced as the exe's unordered compare is.
    if !facing_short && desired.angle_between(facing).partial_cmp(&TURN_ANGLE) != Some(std::cmp::Ordering::Greater) {
        return DesiredFacing::Faced(desired); // JNZ at 0x00A63969
    }
    if idle && (!drawn || !root_clip_held) {
        DesiredFacing::Turn(desired) // CALL 0x00A6398D, SetState(4)
    } else {
        DesiredFacing::Held(desired)
    }
}

/// What the move update's search block (`if (bVar9)`, 0x007A9240) does on an update that searches: `chosen` is flag 3
/// (the goal chosen this update), `repath` state 2. With either the block runs whether or not a search is under way
/// (flag 4): a new search from call 1 (`MovementPath::Free` 0x00A625B0, `Reset` 0x00A62890), the walker stopped
/// (`CCCreature::StopMovement(!flag 0)` 0x006A9430) and, with `s_reactToBlockersInCombat` (1), the 200 ms settling
/// filed (0x007A92A1); the standing count restarts (`int 1 = 0; flag 8 = 1`) unless the state is 2 (0x007A924C). A
/// search under way asked again without either (flag 4), or one made by the path's end alone, only cancels the path
/// (`MovementPath::Cancel` 0x00A62960) and does neither.
#[derive(Debug, PartialEq, Eq)]
pub struct SearchBlock {
    /// A new search from call 1, with the stop and the settling.
    pub settles: bool,
    pub restarts: bool,
}

pub fn search_block(chosen: bool, repath: bool) -> SearchBlock {
    let runs = chosen || repath;
    SearchBlock {
        settles: runs,
        restarts: runs && !repath,
    }
}
