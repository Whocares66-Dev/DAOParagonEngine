use super::FAR_FROM_FOCUS;
use crate::math::{Vec2, Vec3};

/// `ApproachGoalMoved`'s near range (`s_approachRepathNearRange`, the float at 0x00C0F6BC): a walker no farther than
/// this from where it was sent re-goals on any move of the goal ([`goal_moved`]).
pub(super) const REPATH_NEAR: f32 = 4.0;
/// `ApproachGoalMoved`'s tolerance beyond the near range (`s_approachRepathFarTolerance`, 0x00C0F6C0).
pub(super) const REPATH_FAR_TOLERANCE: f32 = 1.5;
/// `ApproachGoalMoved`'s floor on the walker's distance (the float at 0x00B21168): at the place itself nothing
/// re-goals.
pub(super) const REPATH_EPSILON: f32 = 1e-6;

/// `CSSubActionHandler::ApproachGoalMoved` (0x007A50F0, read whole), the re-goal test of `ApproachRanged` (0x007AA200,
/// each later run unless flag 5) and of `ApproachMelee` to a creature (0x007AA560, at 0x007AA90C): whether the goal now
/// at `now` (vector 0: the target's place, or the ring place given this run) has moved from `sent`, where the walk was
/// last sent (vector 3: the target's place, or the ring place, when the goal was last chosen; none yet: moved). `d` is
/// the walker's flat distance to `sent` less `stop_left`, the stop clip's travel still to come
/// (`MovementController::StopClipTravelLeft` 0x00A636B0, 0 unless a transition clip or the stop plays). At most 1e-6
/// nothing has moved; up to 4 m any move does (the band's own 0.05 m slack, `WithinBand` 0x007A3090 with most 0);
/// beyond, a move of more than 1.55 m. So a walker near its goal re-goals on every update its target moves, and far off
/// once each 1.55 m.
///
/// The exe's arithmetic: the differences are floats (`SUBPS`), their squares summed on the x87 and stored as a float,
/// the root stored as a float, and `stop_left` taken off it as a float; the sum is kept in `f64` here, which rounds to
/// the same float. A NaN distance moves nothing (`FCOM` unordered, `TEST AH, 0x41` at 0x007A5184).
pub(crate) fn goal_moved(sent: Option<Vec2>, here: Vec2, now: Vec2, stop_left: f32) -> bool {
    let Some(sent) = sent else {
        return true;
    };
    let (dx, dy) = (f64::from(here.x - sent.x), f64::from(here.y - sent.y));
    let squared = (dx * dx + dy * dy) as f32;
    let d = f64::from(squared).sqrt() as f32 - stop_left;
    if d.is_nan() || d <= REPATH_EPSILON {
        return false;
    }
    let tolerance = if d > REPATH_NEAR { REPATH_FAR_TOLERANCE } else { 0.0 };
    !crate::game::combat::melee_ring::within_band(sent, now, tolerance, 0.0)
}

/// The time a melee approach's look-ahead may spend: 0.003 s (the float at 0x00B211B0, `LookAheadApproach`'s fourth
/// argument, the same budget a path search has).
pub(crate) const LOOK_AHEAD_BUDGET: f32 = 0.003;

/// `MovementPath::LookAheadApproach` (0x00A62C90, called only by `ApproachMelee` 0x007AA560 at 0x007AA9FB): a melee
/// approach's path cut short once a waypoint has a clear line to the target. From the last waypoint down to the next
/// one to walk to (`next`), each waypoint is tried by `can_walk(waypoint, target)`
/// (`Pathfinding::World::CanWalkStraightInArea` with flags 1, 1: stamps ignored) until one is blocked or `elapsed()`
/// has reached `budget` (the timer is started at the call: the caller's, since the exe's is the pathfinding world's);
/// the earliest of the unbroken run from the end is the one the path joins the target from. When that is the next
/// waypoint itself and the creature's own place `start` also has a clear line to the target, the waypoint becomes the
/// target and what follows is dropped (the creature walks straight); otherwise the target takes the place after the
/// run's earliest waypoint (`Path::SetWaypointAndTruncate` 0x00A483A0: set it, or add it past the end, and drop the
/// rest). Answers whether the path was rewritten. A path whose last waypoint is blocked, or with none left to walk to,
/// is left as it is. The exe also leaves a path whose search is under way (B+0x18 = 2) alone; nothing sets that state
/// in the exe's movement code (see [`crate::ai::multi_move`]), so it is not asked here.
pub(crate) fn look_ahead_approach(
    path: &mut Vec<Vec3>,
    next: usize,
    start: Vec3,
    target: Vec3,
    budget: f32,
    mut can_walk: impl FnMut(Vec3, Vec3) -> bool,
    mut elapsed: impl FnMut() -> f32,
) -> bool {
    let Some(last) = path.len().checked_sub(1).filter(|last| next <= *last) else {
        return false;
    };
    let mut best = None;
    for i in (next..=last).rev() {
        if !can_walk(path[i], target) {
            break;
        }
        best = Some(i);
        if elapsed() >= budget {
            break;
        }
    }
    let Some(best) = best else {
        return false;
    };
    let at = if best == next && can_walk(start, target) {
        next
    } else {
        best + 1
    };
    if at < path.len() {
        path[at] = target;
        path.truncate(at + 1);
    } else {
        path.push(target);
    }
    true
}

/// `MovementPath::IsGoalFarFromCameraFocus` (0x007C4B80, called by `MovementPath::Step` 0x00A62640 each time the search
/// steps, which stores it in the path's byte +0x8C): the walk's goal is farther in the plane than `FAR_FROM_FOCUS` from
/// the camera rig's focus
/// ([`crate::interface::mode_effects::distance_to_focus_2d`](crate::gui::mode_effects::distance_to_focus_2d),
/// `GameModes::DistanceToFocus2D` 0x007C4A10) while the mover's parameter word +0xC (`MovementController` +0x2C, -1
/// from `MovementParameters`' constructor 0x00A62845) is above 2 (0x007C4B8F). Its readers: the leg's corner commit
/// (0x00A4D4A5: a leg commits part of its path only where the byte is clear), the driver's choice of the window and
/// corner passes, and `IsSmoothingDone` (0x00A4C4A0: a done path with the byte set is settled). The word is the
/// creature's model level of detail when its model was built or it was placed (`CCCreature::SetupMovementPath`
/// 0x006A2A40 writes the model holder's slot 0x64 there at 0x006A2AB5, called from `CCCreature::BuildModel` 0x006BDC70
/// and `CCCreature::SetLocation` 0x006B6BC0), so `level` is that level, 3 the farthest.
pub(crate) fn goal_far_from_camera_focus(level: i32, goal: Vec3, focus: Option<Vec3>) -> bool {
    level > 2 && crate::gui::mode_effects::distance_to_focus_2d(goal, focus) > FAR_FROM_FOCUS
}

/// Whether the move update decides run or walk again (`SetMoving`, 0x007A935F): where the path's next waypoint index is
/// 0, as on a path given afresh (`fresh_path`), or the controller is not `moving` (`MovementController::IsMoving`
/// 0x00A630E0, [`crate::ai::movement::movement_controller::MovementController::is_moving`]).
pub(crate) fn decides_run_or_walk(fresh_path: bool, moving: bool) -> bool {
    fresh_path || !moving
}

/// RequestPath's time limit for each A* call of its slice, in seconds (0x0073EDEA-0x0073EE44): a factor of 1, or over
/// AI level 3 `level - 3 + 1.0` (the double at 0x00ADE218) at most 2.0 (the double at 0x00AE7108), times the scale at
/// 0x00C0C6A0 (1.0; RequestPath alone reads it) and 0.003 (the double at 0x00B1B7E0).
pub(crate) fn search_limit(level: i32) -> f32 {
    const SCALE: f32 = 1.0;
    // The double at 0x00B1B7E0.
    const SLICE_S: f32 = 0.003;
    // `CMP EAX, 0x3` in RequestPath (0x0073EA80, at 0x0073EDF2).
    let factor = if level > 3 {
        // `ADD EAX, -0x3` in RequestPath 0x0073EA80 (at 0x0073EDFB), the cap the double at 0x00AE7108.
        ((level - 3) as f32 + 1.0).min(2.0)
    } else {
        1.0
    };
    SCALE * factor * SLICE_S
}
