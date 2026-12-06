//! The movement controller's transition rules (#353, #351): which start, stop and turn clip a move takes and how its root
//! motion is scaled, as `MovementController` and `MovementAnimController` choose them (DAOLib dev/ANIMATION.md, "Transition
//! clips"). The app's movement/transition.rs keeps the clips read from the install and the walker they are played on.

use crate::math::angle::{HALF_TURN, wrap_degrees};
use crate::math::{Quat, Vec3};

/// The stop clip's row as the chooser gives it to `EnterStop` (`GetTransitionClipId` 0x00A69BA0 with argument 1): the last one
/// event 25 named, none for none or the pause. s_startStopEnabled (0x00C1CFAC) is on and the strafing byte (+0x6F) off.
pub fn stop_row(named: i32) -> Option<i32> {
    let id = get_transition_clip_id(true, false, true, 0, 0, named);
    (id != 0).then_some(id)
}

/// The least a stop's travel is scaled to, and the part of it the stop band counts from (double 0x00AE7FE8).
const STOP_TRAVEL_FLOOR: f32 = 0.25;

/// `MovementAnimController::StopTriggerGuard` (0x00A6ACF0): a quarter (the double 0x00AE7FE8, [`STOP_TRAVEL_FLOOR`]) of the
/// length of `end`, the end translation (the clip node's +0x20..+0x28) of the clip `GetTransitionClipId` (0x00A69BA0, argument
/// 0) names; 0 with no such clip (`GetNodeById` 0x00A5E390 answering none, 0x00A6AD09). The squares are summed x, y then z on
/// the x87 stack and rounded to a float once (0x00A6AD24), the root rounded to a float (0x00A6AD2F) before the quarter is taken.
pub fn stop_trigger_guard(end: Option<Vec3>) -> f32 {
    end.map_or(0.0, |end| {
        let (x, y, z) = (f64::from(end.x), f64::from(end.y), f64::from(end.z));
        let squared = (x * x + y * y + z * z) as f32;
        let length = f64::from(squared).sqrt() as f32;
        STOP_TRAVEL_FLOOR * length
    })
}

/// The tolerance of the controller's comparisons (double 0x00AE09B0).
pub const EPSILON: f32 = 1e-6;

/// The stop clip's translation scale (`EnterStop` 0x00A6AD50): with nothing less than 0 left (`0 > remaining` or NaN
/// jumps past it, 0x00A6AD90: exactly 0 left is scaled), its travel made the distance left (the division is unguarded,
/// 0x00A6ADD3), a quarter of it at least (the double 0x00AE7FE8: a ratio under it is raised to it, 0x00A6ADE4; a NaN
/// ratio is kept), with no upper bound; 1 with less than 0 left. A clip that moves nothing is never given (`transition_clip`
/// in walk.rs: no stop clip), so the division by a travel of 0 is not met.
pub fn stop_translation_scale(remaining: f32, travel: f32) -> f32 {
    if remaining >= 0.0 {
        let ratio = remaining / travel;
        if ratio < STOP_TRAVEL_FLOOR {
            STOP_TRAVEL_FLOOR
        } else {
            ratio
        }
    } else {
        1.0
    }
}

/// The start's clip row and yaw scale (`EnterStart` 0x00A6AE30) for `angle`, the degrees between the move's direction
/// and the facing (`Vector::AngleBetween`), `left` its side (the turn bit 4) and `running` the target speed at the run's
/// (`IsRunSpeed` 0x00A69C70): under 45 degrees (0x00B59A6C) the straight start, 84 `pauserunf` or 85 `pausewalkf`; to
/// 157.5 (0x00B59A70) the 90-degree ones, 91/92 run right/left, 93/94 walk, the clip's turn scaled by angle / 90; beyond,
/// the 180-degree ones, 87/88 and 89/90, by angle / 180. A start backwards is [`START_BACKWARD_ROW`]
/// ([`super::movement_controller::MovementController::start_clip`] chooses it by the move flags first).
pub fn start_row(angle: f32, left: bool, running: bool) -> (i32, f32) {
    let side = i32::from(left);
    let walk = 2 * i32::from(!running);
    if angle < 45.0 {
        (if running { 84 } else { 85 }, 1.0)
    } else if angle < 157.5 {
        (91 + side + walk, angle / 90.0)
    } else {
        (87 + side + walk, angle / 180.0)
    }
}

/// The start of a move backwards (`EnterStart` 0x00A6AE30, the move flags' bit 2: 0x56 `pausewalkb`), its turn unscaled.
pub const START_BACKWARD_ROW: i32 = 86;
/// A clip's turn or travel as it is: the scale 1 `EnterStart` begins with (0x00A6AE36).
pub const UNSCALED: f32 = 1.0;

/// The most of its clip a start may have played, milliseconds, and still be begun again for a run (`UpdateMotion`
/// 0x00A6BD80 compares the clip's time with 0xFA at 0x00A6BDC2, `JGE` past the restart).
const START_RESTART_MS: i32 = 250;

/// `MovementAnimController::UpdateMotion` (0x00A6BD80) in mode 4, a start clip held (+0x5C): the start is begun again
/// (`SetMode(4, 0)` 0x00A6BC40 at 0x00A6BDF5, so `OnEnterStartMode` 0x00A6B710 and `EnterStart` 0x00A6AE30, which now
/// takes the run's clip) where the clip has played less than [`START_RESTART_MS`] (`played_ms`,
/// [`crate::animation::animation_time_ms`]) and the target speed the anim controller's input holds has become a run
/// speed: last frame's (+0xD8, which `SetInput` 0x00A6B180 keeps of +0x138 as the next input comes, 0x00A6B1DB) not one
/// (0x00A6BDDC) and this frame's (+0x138) one (0x00A6BDEF), each by `IsRunSpeed` (0x00A69C70,
/// [`crate::ai::movement::is_run_speed`]) against the run speed (+0x34).
pub fn restarts_start(played_ms: i32, previous_target: f32, target: f32, run_speed: f32) -> bool {
    played_ms < START_RESTART_MS
        && !crate::ai::movement::is_run_speed(previous_target, run_speed)
        && crate::ai::movement::is_run_speed(target, run_speed)
}

/// `MovementAnimController::UpdateMotion`'s head (0x00A6BD88..0x00A6BD98), in every mode: the stop clip named (+0x60) is
/// forgotten where the move flags' backward bit (2) differs from the flags `Update` (0x00A6BF00) kept last frame (+0x44).
pub fn forgets_stop_row(flags: &crate::ai::movement::MoveFlags, kept: &crate::ai::movement::MoveFlags) -> bool {
    flags.backward != kept.backward
}

/// The start clip's translation scale (`EnterStart`): its travel shortened to the distance left when that is less, never
/// lengthened.
pub fn start_translation_scale(remaining: f32, travel: f32) -> f32 {
    if remaining > 0.0 && remaining < travel {
        remaining / travel
    } else {
        1.0
    }
}

/// The weight the next animation must be over for `PlayTransition` (0x00A6A300) to take it as wholly in (the double at
/// 0x00B596E0, the float 0.999999 widened, compared at 0x00A6A3AE: a weight at it, under it or NaN is not).
const FULL_WEIGHT: f32 = 0.999_999;

/// The blend `PlayTransition` (0x00A6A300) hands `AnimBase::SetCurrentAnimation` (0x00A5FCC0) with the movement tree's row
/// 0 (the float at 0x00B03B08, pushed at 0x00A6A406, 0x00A6A63D and 0x00A6A733): a rate in weight a second, which
/// `AnimBase::PlayCurrentAnimation` (0x00A5F9C0) fades the animation left at (its `SetWeightById` at 0x00A5FBA9).
pub const LEFT_ANIMATION_RATE: f32 = 2.5;

/// The blend the animation a transition clip takes the tree from fades out over ([`play_transition`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftFade {
    /// The movement tree's blend (`MovementAnimController` +0x50), the one the transition clip comes in over.
    Tree,
    /// [`LEFT_ANIMATION_RATE`], the blend of the `SetCurrentAnimation` that left it.
    Animation,
}

/// What `PlayTransition` does to the animation base once its clip plays ([`play_transition`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handover {
    /// How many times the movement tree's row 0 is made the current animation (`AnimBase::SetCurrentAnimation` 0x00A5FCC0).
    pub records: u32,
    /// The blend the animation that was current fades out over.
    pub left: LeftFade,
}

/// `MovementAnimController::PlayTransition` (0x00A6A300) once its clip plays (0x00A6A39A on): how the tree is handed from
/// the animation that was current (`current`, AnimBase +0x13C) to the transition clip, by the weight (`next_weight`,
/// `AnimBase::GetWeightById` 0x00A5F810 at 0x00A6A3A9) of the next animation (`next`, +0x140, read at 0x00A6A3A0).
///
/// - With the next animation wholly in (over [`FULL_WEIGHT`]) row 0 is made current twice: at 0x00A6A417, whose
///   `PlayCurrentAnimation` (0x00A5F9C0) sets the animation left to 0 at [`LEFT_ANIMATION_RATE`] (0x00A5FBA9), and in the
///   tail at 0x00A6A744, which finds row 0 left and fades nothing (`SetWeightById` 0x00A5C840 does nothing for row 0,
///   0x00A5C84F). Between them the tail sets the next animation to 0 over the tree's blend (0x00A6A6CE), so an animation left
///   that is its own next one (a loop: the pause) goes out over the tree's blend.
/// - Else row 0 is made current once, in the tail, after the next animation is set to 0 over the tree's blend: the animation
///   left, the next one or not, goes out at [`LEFT_ANIMATION_RATE`].
/// - With row 0 already current no animation is left (0x00A5C84F): the movement tree's own clips go out with its `Motion`
///   weight, over the tree's blend (0x00A6A795).
///
/// Every path ends in the tail (0x00A6A6B9): the three `FindBlendCurve` (0x00A5F350) branches find no curve in the shipped
/// game, whose `.tbi` pairs are keyed by clip file names no tree holds (DAOLib dev/ANIMATION.md, "The .tbi files").
pub fn play_transition(current: i32, next: i32, next_weight: f32) -> Handover {
    let full = next_weight > FULL_WEIGHT;
    let left = if current == 0 || (full && next == current) {
        LeftFade::Tree
    } else {
        LeftFade::Animation
    };
    Handover {
        records: if full { 2 } else { 1 },
        left,
    }
}

/// The current animation id the movement controller records for its own clips (its cycles, starts and stops): 0, the
/// movement tree, which `MovementAnimController::OnEnterMotionMode` (at 0x00A6A90E) and `PlayTransition` (0x00A6A417,
/// 0x00A6A64E, 0x00A6A744) pass to `AnimBase::SetCurrentAnimation`, and which `EnterIdle` tests for (0x00A6AC25).
pub const MOVEMENT_ANIMATION: i32 = 0;

/// What `EnterIdle` does to the animation base over the movement tree ([`enter_idle`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdlePause {
    /// The row made the current animation and played over the tree's blend (+0x50): the `PUSH 0x1` at 0x00A6AC7F, the
    /// pause.
    pub row: i32,
    /// The row stored as the next animation (AnimBase +0x140) once the play is done (0x00A6ACA8).
    pub next: i32,
}

/// `MovementAnimController::EnterIdle` (0x00A6ABF0) on the animation base: where the current animation (`current`, AnimBase
/// +0x13C) is the movement tree's row 0 (0x00A6AC25), the pause (row 1) is played by `AnimBase::SetCurrentAnimation`
/// (0x00A5FCC0 at 0x00A6AC81) at speed 1 from its start over the tree's blend (+0x50), and then stored as the next
/// animation too (+0x140, 0x00A6ACA8), whatever the play itself made the next one. Any other current animation (a scripted
/// one, a cast: the `JNZ` at 0x00A6AC2C) is left with its previous and next: none.
///
/// The rest of the function is the controller's and the tree's: the lean reset (`LeanController::Reset` 0x00A6E200 at
/// 0x00A6AC1D, `MovementController::hard_stop` and the app's idle frames), the tree's weight to 0 over the blend (slot
/// 0x88 at 0x00A6ACD5) and `DeactivateWhenFaded` (0x00A69DF0, `MovementController::set_move_weights`).
pub fn enter_idle(current: i32) -> Option<IdlePause> {
    (current == MOVEMENT_ANIMATION).then_some(IdlePause {
        row: crate::game::performing::PAUSE_ROW,
        next: crate::game::performing::PAUSE_ROW,
    })
}

/// The standing turn's least angle for a clip, degrees (`EnterTurnInPlace` 0x00A6AFF0, the literal 30.0).
const TURN_CLIP_ANGLE: f32 = 30.0;

/// The standing turn's clip row (`EnterTurnInPlace`): none at 30 degrees or under; over, 61 `turnl90` to the left (turn
/// bit 4), 59 `turnr90` to the right, whatever the angle (the 180s, 58 and 60, are never used).
pub fn turn_row(angle: f32, left: bool) -> Option<i32> {
    (angle > TURN_CLIP_ANGLE).then_some(if left { 61 } else { 59 })
}

/// The degrees a turn clip's length is made to turn by a second out of combat (`EnterTurnInPlace`, the float at 0x00B59A78).
const TURN_DEGREES_PER_SECOND: f32 = 120.0;
/// The same with the anim controller's combat byte (+0x6C), the float at 0x00B59A7C.
const COMBAT_TURN_DEGREES_PER_SECOND: f32 = 240.0;
/// The most a turn clip plays at out of combat (the float at 0x00B59AD0).
const TURN_MOST_RATE: f32 = 1.3;
/// The same with the combat byte (the float at 0x00AE7130).
const COMBAT_TURN_MOST_RATE: f32 = 3.0;

/// The turn clip's play rate (`EnterTurnInPlace`, 0x00A6B068..0x00A6B0C2): the clip's whole milliseconds (`GetLengthMs`
/// 0x00A38ED0) times the double at 0x00AE7118 ([`SECONDS_PER_MS`](crate::ai::ai_slice::SECONDS_PER_MS), `FMUL` at
/// 0x00A6B0A7) times [`TURN_DEGREES_PER_SECOND`] over `angle`, so that it lasts
/// `angle` / 120 seconds, at most [`TURN_MOST_RATE`]; with the combat byte [`COMBAT_TURN_DEGREES_PER_SECOND`] and
/// [`COMBAT_TURN_MOST_RATE`]. The product is the FPU's, rounded to a float only as it is stored; the cap takes the rate
/// only where the most is below it (`FCOM`, `TEST AH, 5`, `JP` at 0x00A6B0B3..0x00A6B0BA), so a NaN rate is kept.
pub fn turn_rate(length_ms: i32, angle: f32, combat: bool) -> f32 {
    let (base, most) = if combat {
        (COMBAT_TURN_DEGREES_PER_SECOND, COMBAT_TURN_MOST_RATE)
    } else {
        (TURN_DEGREES_PER_SECOND, TURN_MOST_RATE)
    };
    let rate = f64::from(length_ms) * crate::ai::ai_slice::SECONDS_PER_MS * (f64::from(base) / f64::from(angle));
    if f64::from(most) < rate { most } else { rate as f32 }
}

/// A standing turn's clip as `EnterTurnInPlace` plays it: its play rate (`PlayTransition` 0x00A6A300) and the root motion's
/// yaw scale (`RootMotion::SetYawScale` 0x00A65D10).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TurnClip {
    pub rate: f32,
    pub yaw_scale: f32,
}

/// `MovementAnimController::EnterTurnInPlace` (0x00A6AFF0) for the clip found for the turn's row ([`turn_row`], then
/// `AnimBase::GetNodeById` 0x00A5E390; none found, or 30 degrees or under, or no turn bit, is `EndTransition` 0x00A6BF70, the
/// caller's): `angle` is `Vector3::AngleBetween` (0x004D4C90) of the anim input's facing and desired facing, `combat` the anim
/// controller's combat byte (+0x6C). The rate is [`turn_rate`] of the clip's whole milliseconds (`GetLengthMs`); the yaw
/// scale [`turn_yaw_scale`] of the yaw (`Quaternion::Yaw` 0x004EE310) of the clip's gob rotation at those milliseconds
/// (`AnimClip::GetGobRotation` 0x00A38F70, the identity where it has no track).
pub fn enter_turn_in_place(clip: &impl super::root_motion::GobClip, angle: f32, combat: bool) -> TurnClip {
    let length_ms = super::root_motion::length_ms(clip);
    let end_yaw = super::root_motion::rotation_ms(clip, length_ms).yaw();
    TurnClip {
        rate: turn_rate(length_ms, angle, combat),
        yaw_scale: turn_yaw_scale(angle, end_yaw),
    }
}

/// The turn clip's yaw scale (`EnterTurnInPlace`): its end turn made the angle, |angle / end yaw|; 0 for a clip with no
/// turn (0x00A6B10A).
pub fn turn_yaw_scale(angle: f32, end_yaw: f32) -> f32 {
    if end_yaw.abs() > EPSILON {
        (angle / end_yaw).abs()
    } else {
        0.0
    }
}

/// The run loops' Animations rows (the five dwords at 0x00B59A84, which the vector at 0x00C4C89C holds): a clip of one of
/// these raising event 25 names the stop only while the run weighs at least the walk ([`takes_set_transition`]).
pub const RUN_LOOP_ROWS: [i32; 5] = [70, 71, 72, 66, 65];

/// The walk loops' Animations rows (the eight dwords at 0x00B59A98, which the vector at 0x00C4C8AC holds): a clip of one of
/// these raising event 25 names the stop only while the walk weighs at least the run and the forward walk at least the
/// backward ([`takes_set_transition`]).
pub const WALK_LOOP_ROWS: [i32; 8] = [56, 79, 78, 57, 52, 55, 54, 53];

/// The movement tree's weights `OnAnimEvent` (0x00A6BFA0) reads by name (`AnimBase::GetWeight` 0x00A5EFA0): `paramRun`
/// (0x00C4C5D8), `paramWalk` (0x00C4C5F4), `paramWalkForward` (0x00C4C62C) and `paramWalkBackward` (0x00C4C610). A tree with
/// no weights answers 0 for each.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LoopWeights {
    pub run: f32,
    pub walk: f32,
    pub forward: f32,
    pub backward: f32,
}

/// `MovementAnimController::OnAnimEvent` (0x00A6BFA0) case 0x19 (`MvmtSetTransition`): whether the row the event's text names
/// (+0x1C) is stored as the stop to play next (+0x60), by the row of the clip raising it (`GetAnimId` 0x005CB780 of the
/// event's clip name, +0x18; `raising`):
/// - one of [`RUN_LOOP_ROWS`] (`VectorContains` 0x008663A0 at 0x00A6C0FF): only in the anim controller's mode 2 (+0x54, the
///   loops played: `moving_mode`) and with `paramWalk` not above `paramRun` (`FCOMP` / `TEST AH, 0x41` at 0x00A6C134..0x00A6C13D:
///   an unordered compare stores too);
/// - else one of [`WALK_LOOP_ROWS`] (0x00A6C152): only in mode 2, with `paramRun` not above `paramWalk` (0x00A6C187..0x00A6C190)
///   and `paramWalkBackward` not above `paramWalkForward` (0x00A6C1B8..0x00A6C1C1);
/// - any other clip's (a start's, a stop's) at once (0x00A6C1CB).
///
/// The branch for row 0x37 (0x00A6C1C8..0x00A6C233: the walk dominant and the backward walk at least the forward) is not
/// ported: 55 is in [`WALK_LOOP_ROWS`], whose test comes first, so no clip reaches it.
pub fn takes_set_transition(raising: i32, moving_mode: bool, w: LoopWeights) -> bool {
    // `FCOMP` sets C0 or C3 (the `TEST AH, 0x41`) for below, equal and unordered: all but above.
    let not_above = |a: f32, b: f32| a.partial_cmp(&b) != Some(std::cmp::Ordering::Greater);
    if RUN_LOOP_ROWS.contains(&raising) {
        moving_mode && not_above(w.walk, w.run)
    } else if WALK_LOOP_ROWS.contains(&raising) {
        moving_mode && not_above(w.run, w.walk) && not_above(w.backward, w.forward)
    } else {
        true
    }
}

/// Which transition a held clip is (the anim controller's mode while it plays: 4 a start, 8 a stop, 0x10 a turn).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Start,
    Stop,
    Turn,
}

/// The anim controller's mode (+0x54) a transition ends into ([`end_transition`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndsIn {
    /// Mode 2: the walk and run loops (`OnEnterMotionMode` 0x00A6A830).
    Motion,
    /// Mode 1: the pause (`OnEnterIdleMode` 0x00A6B6C0).
    Idle,
}

/// `MovementAnimController::EndTransition` (0x00A6BF70): the mode `SetMode` (0x00A6BC40) is given as a transition ends, by
/// the mode it ends in (+0x54, `kind`): a start (4) goes on to the loops (mode 2, 0x00A6BF8C), a stop (8) or a turn (0x10) to
/// the pause (mode 1, 0x00A6BF82). It ends a transition whose clip has run out (`OnAnimEvent` 0x00A6BFA0, 0x00A6C035) and
/// one with no clip to play (`PlayTransition` 0x00A6A300 at 0x00A6A390, and `EnterStart`, `EnterStop` and
/// `EnterTurnInPlace` with no node for the row).
///
/// In any other mode the function does nothing (the `JNZ` at 0x00A6BF80): that is no transition, which no [`Kind`] is, and
/// the app calls this only for a transition. `SetMode`'s second argument is 0 on both paths; only mode 2's handler reads it.
pub fn end_transition(kind: Kind) -> EndsIn {
    match kind {
        Kind::Start => EndsIn::Motion,
        Kind::Stop | Kind::Turn => EndsIn::Idle,
    }
}

/// The anim controller's mode (+0x54) as `UpdateNoMotion` (0x00A6BCC0) switches on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimMode {
    /// Mode 1: the pause.
    Idle,
    /// Mode 2: the walk and run loops.
    Motion,
    /// Mode 4, 8 or 0x10: a start, stop or turn clip ([`Kind`]).
    Transition(Kind),
}

/// What `UpdateNoMotion` (0x00A6BCC0) does in a frame whose move flags have no motion bit
/// ([`crate::ai::movement::MoveFlags::moves`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoMotion {
    /// Nothing.
    Stay,
    /// `SetMode(8, 0)`: the stop (`OnEnterStopMode` 0x00A6B760, from mode 2 or 4, plays `EnterStop` 0x00A6AD50).
    Stop,
    /// `SetMode(1, 0)`: the pause (`OnEnterIdleMode` 0x00A6B6C0: `EnterIdle` 0x00A6ABF0 and the clip held let go,
    /// `ClearTransition` 0x00A6A2B0).
    Idle,
    /// `SetMode(0x10, 0)`: the standing turn (`OnEnterTurnMode` 0x00A6B780, from mode 1, plays `EnterTurnInPlace` 0x00A6AFF0).
    Turn,
    /// `DeactivateWhenFaded` (0x00A69DF0, the tail jump at 0x00A6BD23): the tree's weights zeroed and the controller made
    /// inactive once the tree has faded.
    Fade,
}

/// `MovementAnimController::UpdateNoMotion` (0x00A6BCC0), by the anim controller's `mode` (+0x54) and the controller's `state`
/// it was told (+0x13C):
/// - the loops (2): in state 3 the stop (0x00A6BCCB), in any other the pause (0x00A6BD76);
/// - a start (4): the stop, unless the start clip has locked it (`start_locked`, +0x6E: its event 23 until its 24,
///   0x00A6BCE8);
/// - the pause (1): out of combat (`combat`, the combat byte +0x6C), with a turn bit in the flags (`turning`, `TEST [+0x40],
///   0xC` at 0x00A6BD08) and in state 4, the standing turn; else `DeactivateWhenFaded`;
/// - a stop (8) or a turn (0x10): the pause in state 0 (0x00A6BD50, 0x00A6BD6B), else nothing.
///
/// Mode 8 first stops the loops once the tree's `paramMotion` weight is under 1e-6 (`AnimBase::GetWeight` 0x00A5EFA0 against
/// the float at 0x00B59AB8, then `StopLeafClips` 0x00A69AA0), whatever the state: Paragon keeps no such weight, and the app
/// stops the loops as the creature leaves its walk (movement/walk.rs).
pub fn update_no_motion(
    mode: AnimMode,
    state: super::Motion,
    combat: bool,
    turning: bool,
    start_locked: bool,
) -> NoMotion {
    use super::Motion;
    match mode {
        AnimMode::Motion if state == Motion::Stopping => NoMotion::Stop,
        AnimMode::Motion => NoMotion::Idle,
        AnimMode::Transition(Kind::Start) if start_locked => NoMotion::Stay,
        AnimMode::Transition(Kind::Start) => NoMotion::Stop,
        AnimMode::Idle if !combat && turning && state == Motion::Turning => NoMotion::Turn,
        AnimMode::Idle => NoMotion::Fade,
        AnimMode::Transition(Kind::Stop | Kind::Turn) if state == Motion::Idle => NoMotion::Idle,
        AnimMode::Transition(Kind::Stop | Kind::Turn) => NoMotion::Stay,
    }
}

/// A transition clip under way: its kind, its anim_base row (`MovementAnimController` +0x5C) and `node`, where the app's
/// animation graph plays it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held<N = ()> {
    pub kind: Kind,
    pub row: i32,
    pub node: N,
}

/// The controller's fast turn (`MovementController::TurnTowardMovement` 0x00A63B20), run in every state but idle: the
/// creature's `orientation` (its frame's +0x10) turned toward the desired facing `toward`. A zero `toward` turns nothing
/// (0x00A63B6A..0x00A63B9C). The angle is `Angle::Wrap` (0x004EDD70, to -180 and 180) of the two's `Vector3::ToAngle`
/// (0x004EE570) bearings' difference; at or under 1e-6 (the float at 0x00B596B8) nothing turns. Else the turn is at most dt x
/// 180 degrees / (0.4 - 0.28 |angle| / 180) seconds ([`crate::game_modes::staging::turn_step`]), never past the angle, made by
/// `Quaternion::FromYawPitchRoll` (0x004EE200) of it, `RotateVector` (0x004CB6D0) of the orientation and `Vector3::Normalized`
/// (0x00451A30), which the frame keeps (0x00A63CC3..0x00A63CD1). `ms` is the frame's whole milliseconds (the frame's +0x30,
/// `FILD` at 0x00A63C1D), made seconds by the double 0.001 (0x00AE7118) and stored as a float (0x00A63C26):
/// [`crate::ai::movement::ms_seconds`].
pub fn fast_turn(orientation: Vec3, toward: Vec3, ms: i32) -> Vec3 {
    if toward == Vec3::ZERO {
        return orientation;
    }
    let angle = wrap_degrees(toward.to_angle() - orientation.to_angle(), -HALF_TURN, HALF_TURN);
    if angle.abs() <= EPSILON {
        return orientation;
    }
    let step = crate::game_modes::staging::turn_step(angle, crate::ai::movement::ms_seconds(ms));
    Quat::from_yaw_pitch_roll(step, 0.0, 0.0)
        .rotate(orientation)
        .normalized()
}

/// The side a transition turns to (`MovementAnimController::ComputeMoveFlags` 0x00A6A0B0, 0x00A6A0BD..0x00A6A127): to the
/// left, bit 4, where the z of `facing` x `toward` (`Vector3::Cross` 0x00451AF0) is above 0; else to the right, bit 8.
pub fn turns_left(facing: Vec3, toward: Vec3) -> bool {
    facing.cross(toward).z > 0.0
}

/// The anim controller's mode while a stop clip plays (`MovementAnimController` +0x54 against 8, `GetTransitionClipId` 0x00A69BA0).
pub const ANIM_MODE_STOP: i32 = 8;

/// anim_base's `pause` row: a clip id of 1 is answered as none (`GetTransitionClipId` 0x00A69BC8).
const PAUSE_CLIP_ID: i32 = 1;

/// `MovementAnimController::GetTransitionClipId` (0x00A69BA0): the transition clip the controller names, 0 for none.
/// `enabled` is the global s_startStopEnabled (0x00C1CFAC) and `strafing` the byte at +0x6F, either of which (off, set)
/// answers none (0x00A69BA8, 0x00A69BAD). With `entering` (the stack argument, nonzero: `EnterStop` passes 1) the answer
/// is `named`, the id the last anim event 0x19 gave (+0x60); with it 0 (`StopClipTravelLeft`, `StopTriggerGuard`) and the
/// controller in mode 8 with a clip playing (`playing`, +0x5C, nonzero) it is that clip (0x00A69BB9, 0x00A69BBB, 0x00A69BC0). The
/// pause becomes none (0x00A69BC8).
pub fn get_transition_clip_id(
    enabled: bool,
    strafing: bool,
    entering: bool,
    mode: i32,
    playing: i32,
    named: i32,
) -> i32 {
    if !enabled || strafing {
        return 0;
    }
    let id = if !entering && mode == ANIM_MODE_STOP && playing != 0 {
        playing
    } else {
        named
    };
    if id == PAUSE_CLIP_ID { 0 } else { id }
}

/// The travel a stop or start clip has left (`MovementController::StopClipTravelLeft` 0x00A636B0): the distance from the
/// clip's gob translation at its playhead (`AnimClip::GetGobTranslation`; the clip's start, time 0, for the clip
/// the anim controller names by id, `GetTransitionClipId` 0x00A69BA0, else the held clip's own time when the controller is
/// stopping, state 3) to its end translation (the clip node's +0x20, the gob translation at its length), a 4-vector
/// distance with w 0, so metres. `end` and `at` are those two translations; `at` is `None` where the clip has no gob track
/// (the call fails). It is 0 when the controller has no anim controller (+0x74 0), its speed (+0xE0) is not above 0 (a
/// stopping controller's is 0 at once, state 3), there is no clip (no id and not stopping, or none held), or the clip has no
/// gob track. The caller picks the clip and the playhead; the controller's approach tests (ApproachGoalMoved 0x007A50F0,
/// FollowPath 0x00A64350 through [`crate::ai::movement`]'s stop band) take this in place of 0. The speed test is `0 < speed`
/// (0x00A636CE `FCOMP`, `TEST AH,5; JP` past on equal, under or unordered), so a NaN speed is 0 too.
pub fn stop_clip_travel_left(has_anim: bool, speed: f32, clip: Option<(Vec3, Option<Vec3>)>) -> f32 {
    if !has_anim || speed.is_nan() || speed <= 0.0 {
        return 0.0;
    }
    let Some((end, Some(at))) = clip else {
        return 0.0;
    };
    let d = [end.x - at.x, end.y - at.y, end.z - at.z];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `StopTriggerGuard` (0x00A6ACF0): no node for the clip named (0x00A6AD09) leaves the 0 loaded at 0x00A6ACF1.
    #[test]
    fn stop_trigger_guard_0x00a6acf0_is_zero_with_no_clip() {
        assert_eq!(stop_trigger_guard(None), 0.0);
    }

    /// A quarter (0x00AE7FE8) of the end translation's length.
    #[test]
    fn stop_trigger_guard_0x00a6acf0_is_a_quarter_of_the_travel() {
        assert_eq!(
            stop_trigger_guard(Some(Vec3::new(0.0, 0.4, 0.0))),
            STOP_TRAVEL_FLOOR * 0.4
        );
        assert_eq!(stop_trigger_guard(Some(Vec3::new(0.0, 0.4, 0.0))), 0.1);
        assert_eq!(stop_trigger_guard(Some(Vec3::ZERO)), 0.0);
    }

    /// The length counts +0x28 (z) as well as x and y (0x00A6AD11, 0x00A6AD20).
    #[test]
    fn stop_trigger_guard_0x00a6acf0_counts_all_three_components() {
        assert_eq!(stop_trigger_guard(Some(Vec3::new(3.0, 0.0, 4.0))), 1.25);
        assert_eq!(stop_trigger_guard(Some(Vec3::new(0.0, 0.0, 2.0))), 0.5);
        assert_eq!(stop_trigger_guard(Some(Vec3::new(2.0, 3.0, 6.0))), 1.75);
    }

    /// Squared components: the sign of the travel does not matter, and the guard is never negative.
    #[test]
    fn stop_trigger_guard_0x00a6acf0_ignores_the_travels_sign() {
        assert_eq!(stop_trigger_guard(Some(Vec3::new(-3.0, -4.0, 0.0))), 1.25);
        assert_eq!(
            stop_trigger_guard(Some(Vec3::new(-3.0, -4.0, 0.0))),
            stop_trigger_guard(Some(Vec3::new(3.0, 4.0, 0.0)))
        );
        assert!(stop_trigger_guard(Some(Vec3::new(-0.1, -0.2, -0.3))) > 0.0);
    }

    /// The clip measured is `GetTransitionClipId`'s (0x00A69BA0) with argument 0 (0x00A6ACF3): the stop clip held in mode 8
    /// (+0x5C), else the one event 25 named (+0x60); the pause is none, so the guard is 0.
    #[test]
    fn stop_trigger_guard_0x00a6acf0_measures_the_clip_the_chooser_names() {
        assert_eq!(
            get_transition_clip_id(true, false, false, ANIM_MODE_STOP, 101, 102),
            101
        );
        assert_eq!(get_transition_clip_id(true, false, false, 4, 101, 102), 102);
        assert_eq!(get_transition_clip_id(true, false, false, ANIM_MODE_STOP, 0, 102), 102);
        let travels = |id: i32| match id {
            101 => Some(Vec3::new(0.0, 0.4, 0.0)),
            102 => Some(Vec3::new(0.0, 2.0, 0.0)),
            _ => None,
        };
        let guard = |mode, playing, named| {
            let id = get_transition_clip_id(true, false, false, mode, playing, named);
            stop_trigger_guard((id != 0).then(|| travels(id)).flatten())
        };
        assert_eq!(guard(ANIM_MODE_STOP, 101, 102), 0.1);
        assert_eq!(guard(4, 101, 102), 0.5);
        assert_eq!(guard(0, 0, PAUSE_CLIP_ID), 0.0);
    }

    #[test]
    fn the_start_clip_goes_by_the_angle() {
        assert_eq!(start_row(0.0, false, true), (84, 1.0));
        assert_eq!(start_row(44.9, true, true).0, 84);
        assert_eq!(start_row(10.0, false, false).0, 85);
        assert_eq!(start_row(45.0, false, true), (91, 0.5));
        assert_eq!(start_row(90.0, true, true), (92, 1.0));
        assert_eq!(start_row(90.0, false, false).0, 93);
        assert_eq!(start_row(90.0, true, false).0, 94);
        assert_eq!(start_row(157.4, false, true).0, 91);
        assert_eq!(start_row(157.5, false, true).0, 87);
        assert_eq!(start_row(180.0, true, true), (88, 1.0));
        assert_eq!(start_row(170.0, true, false).0, 90);
        assert!((start_row(135.0, false, true).1 - 1.5).abs() < 1e-6);
    }

    /// `EnterStart` 0x00A6AE30, 0x00A6AEBE: under 45 degrees (float 0x00B59A6C) the straight start, 84 at a run speed
    /// (`NEG`/`SBB` of `IsRunSpeed`, 0x00A6AEC0..0x00A6AEC6), 85 at a walk, either side, the yaw scale kept at 1.
    #[test]
    fn enter_start_0x00a6ae30_under_45_degrees_plays_the_straight_start() {
        for left in [false, true] {
            assert_eq!(start_row(0.0, left, true), (84, 1.0));
            assert_eq!(start_row(30.0, left, true), (84, 1.0));
            assert_eq!(start_row(44.99, left, false), (85, 1.0));
        }
    }

    /// 0x00A6AECD..0x00A6AF04: from 45 to under 157.5 (float 0x00B59A70) the 90-degree starts, 0x5B + left + 2 for a walk,
    /// the yaw scale angle / 90 (0x00A6AEDE).
    #[test]
    fn enter_start_0x00a6ae30_to_157_5_degrees_plays_a_90_degree_start() {
        assert_eq!(start_row(45.0, false, true), (91, 0.5));
        assert_eq!(start_row(45.0, true, true), (92, 0.5));
        assert_eq!(start_row(45.0, false, false), (93, 0.5));
        assert_eq!(start_row(45.0, true, false), (94, 0.5));
        assert_eq!(start_row(90.0, true, true), (92, 1.0));
        let (row, yaw) = start_row(157.4, false, false);
        assert_eq!(row, 93);
        assert!((yaw - 157.4 / 90.0).abs() < 1e-6, "{yaw}");
    }

    /// 0x00A6AF06..0x00A6AF2E: at 157.5 and over the 180-degree starts, 0x57 + left + 2 for a walk, the yaw scale angle / 180
    /// (0x00A6AF08).
    #[test]
    fn enter_start_0x00a6ae30_from_157_5_degrees_plays_a_180_degree_start() {
        assert_eq!(start_row(157.5, false, true), (87, 157.5 / 180.0));
        assert_eq!(start_row(180.0, true, true), (88, 1.0));
        assert_eq!(start_row(180.0, false, false), (89, 1.0));
        assert_eq!(start_row(180.0, true, false), (90, 1.0));
    }

    /// 0x00A6AEBE (`TEST AH, 5` / `JP`) and 0x00A6AEDA (`TEST AH, 0x41` / `JNZ`): a NaN angle is neither under 45 nor under
    /// 157.5, so it takes the 180-degree start, its yaw scale NaN.
    #[test]
    fn enter_start_0x00a6ae30_nan_angle_takes_the_180_degree_start() {
        let (row, yaw) = start_row(f32::NAN, false, true);
        assert_eq!(row, 87);
        assert!(yaw.is_nan());
        assert_eq!(start_row(f32::NAN, true, false).0, 90);
    }

    /// The side is the turn bit 4 (`ComputeMoveFlags` 0x00A6A0B0: z of facing x desired facing above 0), read at 0x00A6AE99;
    /// a right turn or no turn (z 0, the move straight ahead or straight behind) adds nothing.
    #[test]
    fn enter_start_0x00a6ae30_side_is_the_left_turn_bit() {
        let facing = Vec3::new(0.0, 1.0, 0.0);
        assert!(turns_left(facing, Vec3::new(-1.0, 0.0, 0.0)));
        assert!(!turns_left(facing, Vec3::new(1.0, 0.0, 0.0)));
        assert!(!turns_left(facing, Vec3::new(0.0, -1.0, 0.0)));
        assert!(!turns_left(facing, facing));
        assert_eq!(
            start_row(90.0, turns_left(facing, Vec3::new(-1.0, 0.0, 0.0)), true).0,
            92
        );
        assert_eq!(
            start_row(180.0, turns_left(facing, Vec3::new(0.0, -1.0, 0.0)), true).0,
            87
        );
    }

    /// 0x00A6AE90..0x00A6AEA4: run or walk is `IsRunSpeed` (0x00A69C70) of the input's target speed (+0x138), so a walk's
    /// pace a follower's catch-up lifts to the run speed takes the run's start, and one under the run speed less
    /// [`crate::ai::movement::RUN_SPEED_EPSILON`] the walk's.
    #[test]
    fn enter_start_0x00a6ae30_runs_by_the_target_speed() {
        let (walk, run, catch_up) = (2.0, 4.5, 3.0);
        let start = |target: f32| start_row(0.0, false, crate::ai::movement::is_run_speed(target, run)).0;
        assert_eq!(start(walk), 85);
        assert_eq!(start(walk + catch_up), 84);
        assert_eq!(start(run), 84);
        assert_eq!(start(4.4), 85);
        assert_eq!(start(f32::NAN), 85);
    }

    /// 0x00A6AF70..0x00A6AF9A: the travel shortened to the distance left only where 0 < remaining < travel; nothing or less
    /// left, a NaN distance, or the travel or more left keeps 1 (0x00A6AE3D).
    #[test]
    fn enter_start_0x00a6ae30_shortens_the_travel_to_the_distance_left() {
        assert_eq!(start_translation_scale(1.0, 2.0), 0.5);
        assert_eq!(start_translation_scale(0.5, 2.0), 0.25);
        assert_eq!(start_translation_scale(0.0, 2.0), 1.0);
        assert_eq!(start_translation_scale(-1.0, 2.0), 1.0);
        assert_eq!(start_translation_scale(f32::NAN, 2.0), 1.0);
        assert_eq!(start_translation_scale(2.0, 2.0), 1.0);
        assert_eq!(start_translation_scale(3.0, 2.0), 1.0);
    }

    /// `EnterStop` 0x00A6AD50 at 0x00A6AD90: exactly nothing left is scaled too, to the floor; only less than nothing keeps 1.
    #[test]
    fn enter_stop_scales_with_nothing_left() {
        assert_eq!(stop_translation_scale(0.0, FIXTURE_TRAVEL), STOP_TRAVEL_FLOOR);
        assert_eq!(stop_translation_scale(FIXTURE_BEHIND, FIXTURE_TRAVEL), 1.0);
    }

    /// 0x00A6ADD3: with distance left the scale is that distance over the clip's travel, with no upper bound.
    #[test]
    fn enter_stop_0x00a6ad50_scales_the_travel_to_the_distance_left() {
        assert_eq!(stop_translation_scale(1.5, 2.0), 0.75);
        assert_eq!(stop_translation_scale(2.0, 2.0), 1.0);
        assert_eq!(stop_translation_scale(10.0, 2.0), 5.0);
        assert_eq!(stop_translation_scale(1000.0, 0.5), 2000.0);
    }

    /// 0x00A6ADD7..0x00A6ADEC: a ratio under the floor (double 0x00AE7FE8) is raised to it; one at it or over it, or a NaN
    /// ratio (the unordered compare jumps to keep it), is kept.
    #[test]
    fn enter_stop_0x00a6ad50_raises_a_short_ratio_to_the_floor() {
        assert_eq!(STOP_TRAVEL_FLOOR, 0.25);
        assert_eq!(stop_translation_scale(0.1, 2.0), STOP_TRAVEL_FLOOR);
        assert_eq!(stop_translation_scale(0.5, 2.0), STOP_TRAVEL_FLOOR);
        assert_eq!(stop_translation_scale(0.6, 2.0), 0.3);
        assert!(stop_translation_scale(f32::INFINITY, f32::INFINITY).is_nan());
    }

    /// 0x00A6AD83..0x00A6AD90: with less than 0 left (the -1 of a stop asked from outside) or a NaN distance, the scale stays
    /// 1 (0x00A6AD7D): the jump at 0x00A6AD90 goes past the clip's lookup and the division to `PlayTransition` (0x00A6ADF0).
    #[test]
    fn enter_stop_0x00a6ad50_keeps_1_with_less_than_nothing_left() {
        assert_eq!(stop_translation_scale(-1.0, 2.0), 1.0);
        assert_eq!(stop_translation_scale(-0.0001, 2.0), 1.0);
        assert_eq!(stop_translation_scale(f32::NAN, 2.0), 1.0);
        assert_eq!(stop_translation_scale(-1.0, 0.0), 1.0);
    }

    #[test]
    fn the_scales() {
        // The start's travel shortened, never lengthened.
        assert_eq!(start_translation_scale(0.186, 0.372), 0.5);
        assert_eq!(start_translation_scale(5.0, 0.372), 1.0);
        assert_eq!(start_translation_scale(0.0, 0.372), 1.0);
        // The stop's made the distance left, at least a quarter, no upper bound.
        assert!((stop_translation_scale(0.0479, 0.0958) - 0.5).abs() < 1e-6);
        assert_eq!(stop_translation_scale(0.01, 0.0958), 0.25);
        assert!((stop_translation_scale(0.1916, 0.0958) - 2.0).abs() < 1e-5);
        // The chooser: the pause is none.
        assert_eq!(stop_row(1), None);
        assert_eq!(stop_row(0), None);
        assert_eq!(stop_row(74), Some(74));
    }

    /// A clip as `EnterTurnInPlace` reads it: its length and its gob rotation (none: no rotation track), the same at any time.
    struct TurnFixture {
        seconds: f32,
        rotation: Option<Quat>,
    }

    impl crate::ai::movement::root_motion::GobClip for TurnFixture {
        fn length(&self) -> f32 {
            self.seconds
        }
        fn translation_at(&self, _: f32) -> Option<Vec3> {
            None
        }
        fn rotation_at(&self, _: f32) -> Option<Quat> {
            self.rotation
        }
    }

    fn turning_clip(seconds: f32, end_yaw: f32) -> TurnFixture {
        TurnFixture {
            seconds,
            rotation: Some(Quat::from_yaw_pitch_roll(end_yaw, 0.0, 0.0)),
        }
    }

    /// 0x00A6B016..0x00A6B021: `angle > 30.0` or the transition ends; 30 itself and a NaN play no clip.
    #[test]
    fn enter_turn_in_place_0x00a6aff0_no_clip_at_30_degrees_or_under() {
        assert_eq!(turn_row(TURN_CLIP_ANGLE, true), None);
        assert_eq!(turn_row(TURN_CLIP_ANGLE, false), None);
        assert_eq!(turn_row(10.0, true), None);
        assert_eq!(turn_row(f32::NAN, true), None);
        assert!(turn_row(30.01, true).is_some());
    }

    /// 0x00A6B027..0x00A6B046: the left bit (4) takes 0x3D, the right (8) 0x3B, whatever the angle over 30.
    #[test]
    fn enter_turn_in_place_0x00a6aff0_left_is_row_61_right_row_59() {
        for angle in [31.0, 90.0, 179.0] {
            assert_eq!(turn_row(angle, true), Some(0x3D));
            assert_eq!(turn_row(angle, false), Some(0x3B));
        }
    }

    /// 0x00A6B09B..0x00A6B0AD: a 0.8 s clip is made to last angle / 120 seconds: 90 degrees at 0.8 / 0.75, 180 at 0.8 / 1.5.
    #[test]
    fn enter_turn_in_place_0x00a6aff0_rate_makes_the_clip_last_angle_over_120() {
        let clip = turning_clip(0.8, 90.0);
        let turn = enter_turn_in_place(&clip, 90.0, false);
        assert!((turn.rate - 0.8 / 0.75).abs() < 1e-5, "{turn:?}");
        let turn = enter_turn_in_place(&clip, 180.0, false);
        assert!((turn.rate - 0.8 / 1.5).abs() < 1e-5, "{turn:?}");
        assert!((turn_rate(800, 170.0, false) - 0.8 * TURN_DEGREES_PER_SECOND / 170.0).abs() < 1e-5);
    }

    /// 0x00A6B0AF..0x00A6B0C2: out of combat the rate is at most 1.3: a 0.8 s clip turned 45 degrees would be 2.13.
    #[test]
    fn enter_turn_in_place_0x00a6aff0_rate_is_at_most_1_3() {
        assert_eq!(
            enter_turn_in_place(&turning_clip(0.8, 90.0), 45.0, false).rate,
            TURN_MOST_RATE
        );
        assert_eq!(turn_rate(5000, 90.0, false), TURN_MOST_RATE);
    }

    /// 0x00A6B068..0x00A6B097: with the combat byte the base is 240 and the cap 3.0.
    #[test]
    fn enter_turn_in_place_0x00a6aff0_combat_takes_240_and_3() {
        let clip = turning_clip(0.8, 90.0);
        let turn = enter_turn_in_place(&clip, 180.0, true);
        assert!(
            (turn.rate - 0.8 * COMBAT_TURN_DEGREES_PER_SECOND / 180.0).abs() < 1e-5,
            "{turn:?}"
        );
        assert_eq!(enter_turn_in_place(&clip, 45.0, true).rate, COMBAT_TURN_MOST_RATE);
        // Out of combat the same turn is capped at 1.3.
        assert_eq!(enter_turn_in_place(&clip, 45.0, false).rate, TURN_MOST_RATE);
    }

    /// `GetLengthMs` (0x00A38ED0): the length is whole milliseconds, the fraction dropped: 0.9005 s is 900 ms.
    #[test]
    fn enter_turn_in_place_0x00a6aff0_takes_the_clips_whole_milliseconds() {
        let turn = enter_turn_in_place(&turning_clip(0.9005, 90.0), 90.0, false);
        assert!((turn.rate - 900.0 * 0.001 * 120.0 / 90.0).abs() < 1e-6, "{turn:?}");
        assert_eq!(turn.rate, turn_rate(900, 90.0, false));
    }

    /// 0x00A6B0F2..0x00A6B13F: the yaw scale is |angle / end yaw|, either side's yaw.
    #[test]
    fn enter_turn_in_place_0x00a6aff0_yaw_scale_makes_the_clips_turn_the_angle() {
        let turn = enter_turn_in_place(&turning_clip(0.8, 90.0), 45.0, false);
        assert!((turn.yaw_scale - 0.5).abs() < 1e-4, "{turn:?}");
        let turn = enter_turn_in_place(&turning_clip(0.8, -90.0), 135.0, false);
        assert!((turn.yaw_scale - 1.5).abs() < 1e-4, "{turn:?}");
        assert!((turn_yaw_scale(170.0, 90.0) - 170.0 / 90.0).abs() < 1e-6);
        assert!((turn_yaw_scale(45.0, -90.0) - 0.5).abs() < 1e-6);
    }

    /// 0x00A6B105..0x00A6B131: an end yaw within 1e-6 either way scales by 0; past it, either side, it does not.
    #[test]
    fn enter_turn_in_place_0x00a6aff0_no_end_yaw_scales_by_zero() {
        assert_eq!(enter_turn_in_place(&turning_clip(0.8, 0.0), 90.0, false).yaw_scale, 0.0);
        assert_eq!(turn_yaw_scale(90.0, 0.0), 0.0);
        assert_eq!(turn_yaw_scale(90.0, EPSILON), 0.0);
        assert_eq!(turn_yaw_scale(90.0, -EPSILON), 0.0);
        assert!(turn_yaw_scale(90.0, 0.001) > 0.0);
        assert!(turn_yaw_scale(90.0, -0.001) > 0.0);
    }

    /// 0x00A6B0D6..0x00A6B0F2: `GetGobRotation` leaves the caller's identity for a clip with no rotation track: its yaw
    /// is 0 and the scale 0, the rate still the clip's.
    #[test]
    fn enter_turn_in_place_0x00a6aff0_no_rotation_track_scales_by_zero() {
        let flat = TurnFixture {
            seconds: 0.8,
            rotation: None,
        };
        let turn = enter_turn_in_place(&flat, 90.0, false);
        assert_eq!(turn.yaw_scale, 0.0);
        assert_eq!(turn.rate, turn_rate(800, 90.0, false));
    }

    /// A clip whose gob yaw grows by 100 degrees a second.
    struct Winding(f32);

    impl crate::ai::movement::root_motion::GobClip for Winding {
        fn length(&self) -> f32 {
            self.0
        }
        fn translation_at(&self, _: f32) -> Option<Vec3> {
            None
        }
        fn rotation_at(&self, seconds: f32) -> Option<Quat> {
            Some(Quat::from_yaw_pitch_roll(seconds * 100.0, 0.0, 0.0))
        }
    }

    /// 0x00A6B0E9..0x00A6B0F2: the gob rotation is sampled at the clip's whole milliseconds (EBX, `GetLengthMs`): a
    /// 0.9005 s clip at 900 ms, where this one has turned 90 degrees, not at its start.
    #[test]
    fn enter_turn_in_place_0x00a6aff0_end_yaw_is_sampled_at_the_clips_whole_milliseconds() {
        let turn = enter_turn_in_place(&Winding(0.9005), 45.0, false);
        assert!((turn.yaw_scale - 0.5).abs() < 1e-4, "{turn:?}");
        let turn = enter_turn_in_place(&Winding(0.5), 90.0, false);
        assert!((turn.yaw_scale - 1.8).abs() < 1e-3, "{turn:?}");
    }

    #[test]
    fn the_fast_turn_never_overshoots() {
        // A 60 Hz frame as the controller takes it: 16 whole milliseconds.
        let ms = FIXTURE_FRAME_MS;
        // 90 degrees to the left: 692 degrees a second at first (0x00A63C04..0x00A63C81).
        let after = fast_turn(Vec3::Y, Vec3::from_angle(90.0), ms);
        let dt = crate::ai::movement::ms_seconds(ms);
        assert!((after.to_angle() - 692.3 * dt).abs() < 0.1, "{}", after.to_angle());
        let target = Vec3::from_angle(57.0);
        let mut o = Vec3::Y;
        for _ in 0..60 {
            o = fast_turn(o, target, ms);
        }
        assert!(o.angle_between(target) < 1e-3, "{o:?}");
    }

    /// 0x00A63B20: the turn is the orientation turned by `FromYawPitchRoll` and normalised (0x00451A30): it stays on the
    /// ground and unit, whichever way it turns.
    #[test]
    fn turn_toward_movement_0x00a63b20_keeps_the_orientation_unit_on_the_ground() {
        let ms = 2 * FIXTURE_FRAME_MS;
        for (from, to) in [(0.0, 170.0), (10.0, -150.0), (-179.0, 179.0)] {
            let o = fast_turn(Vec3::from_angle(from), Vec3::from_angle(to), ms);
            assert!((o.length() - 1.0).abs() < 1e-6, "{from} to {to}: {o:?}");
            assert!(o.z.abs() < 1e-6, "{o:?}");
        }
        // Across the half turn the shorter way: from -179 to 179 is 2 degrees to the right, not 358 to the left.
        let o = fast_turn(Vec3::from_angle(-179.0), Vec3::from_angle(179.0), ms);
        assert!(wrap_degrees(o.to_angle() + 179.0, -HALF_TURN, HALF_TURN) < 0.0);
    }

    /// 0x00A63B6A..0x00A63B9C: a desired facing of zero turns nothing; 0x00A63C17: within 1e-6 degrees, nothing either.
    #[test]
    fn turn_toward_movement_0x00a63b20_turns_nothing_toward_zero_or_along_the_facing() {
        let o = Vec3::from_angle(33.0);
        assert_eq!(fast_turn(o, Vec3::ZERO, FIXTURE_SECOND_MS), o);
        assert_eq!(fast_turn(o, o, FIXTURE_SECOND_MS), o);
    }

    /// 0x00A63C2A..0x00A63C81: the most a frame turns is dt x 180 / (0.4 - 0.28 |angle| / 180) degrees, in the angle's sign,
    /// and an angle under that is turned whole: a quarter turn over 16 ms is 0.016 x 180 / 0.26 degrees, either way.
    #[test]
    fn turn_toward_movement_0x00a63b20_turns_at_most_the_frames_step_in_the_angles_sign() {
        let dt = crate::ai::movement::ms_seconds(FIXTURE_FRAME_MS);
        let most = dt * 180.0 / (0.4 - 0.28 * 90.0 / 180.0);
        let left = fast_turn(Vec3::Y, Vec3::from_angle(90.0), FIXTURE_FRAME_MS);
        assert!((left.to_angle() - most).abs() < 1e-3, "{}", left.to_angle());
        let right = fast_turn(Vec3::Y, Vec3::from_angle(-90.0), FIXTURE_FRAME_MS);
        assert!((right.to_angle() + most).abs() < 1e-3, "{}", right.to_angle());
        // Two degrees is under the frame's most: turned whole, not past.
        let near = fast_turn(Vec3::Y, Vec3::from_angle(2.0), FIXTURE_FRAME_MS);
        assert!((near.to_angle() - 2.0).abs() < 1e-3, "{}", near.to_angle());
        let near = fast_turn(Vec3::Y, Vec3::from_angle(-2.0), FIXTURE_FRAME_MS);
        assert!((near.to_angle() + 2.0).abs() < 1e-3, "{}", near.to_angle());
    }

    /// 0x00A63C17: only an angle at or under 1e-6 degrees ([`EPSILON`], the float at 0x00B596B8) is not turned; a hundredth of
    /// a degree is turned whole.
    #[test]
    fn turn_toward_movement_0x00a63b20_turns_any_angle_over_the_epsilon() {
        let o = Vec3::from_angle(0.0);
        assert_eq!(fast_turn(o, o, FIXTURE_FRAME_MS), o);
        let turned = fast_turn(o, Vec3::from_angle(0.01), FIXTURE_FRAME_MS);
        assert!(turned.to_angle() > EPSILON, "{}", turned.to_angle());
        assert!((turned.to_angle() - 0.01).abs() < 1e-4, "{}", turned.to_angle());
    }

    /// 0x00A63C1D..0x00A63C26: the frame's time is its whole milliseconds times 0.001, so a turn over 16 ms is the turn of
    /// `ms_seconds(16)` seconds, and none at all over 0 ms.
    #[test]
    fn turn_toward_movement_0x00a63b20_takes_the_frames_whole_milliseconds() {
        let target = Vec3::from_angle(90.0);
        let turned = fast_turn(Vec3::Y, target, FIXTURE_FRAME_MS);
        let step = crate::game_modes::staging::turn_step(90.0, crate::ai::movement::ms_seconds(FIXTURE_FRAME_MS));
        assert!(
            (turned.to_angle() - step).abs() < 1e-3,
            "{} against {step}",
            turned.to_angle()
        );
        assert!(fast_turn(Vec3::Y, target, 0).to_angle().abs() < 1e-6);
    }

    /// 0x00A6A0BD..0x00A6A127: bit 4 (left) for a positive cross z, bit 8 otherwise, straight behind included.
    #[test]
    fn compute_move_flags_0x00a6a0b0_turns_left_for_a_positive_cross() {
        assert!(turns_left(Vec3::Y, Vec3::from_angle(30.0)));
        assert!(!turns_left(Vec3::Y, Vec3::from_angle(-30.0)));
        assert!(!turns_left(Vec3::Y, -Vec3::Y));
    }

    /// `UpdateMotion` 0x00A6BD80: the start is begun again only under 250 ms played (`JGE` at 0x00A6BDC7: 250 itself is past
    /// it), only from a target that is not a run's (0x00A6BDDC) to one that is (0x00A6BDEF).
    #[test]
    fn update_motion_0x00a6bd80_restarts_a_start_turned_to_a_run_in_its_first_quarter_second() {
        assert!(restarts_start(0, FIXTURE_WALK, FIXTURE_RUN, FIXTURE_RUN));
        assert!(restarts_start(
            START_RESTART_MS - 1,
            FIXTURE_WALK,
            FIXTURE_RUN,
            FIXTURE_RUN
        ));
        assert!(!restarts_start(
            START_RESTART_MS,
            FIXTURE_WALK,
            FIXTURE_RUN,
            FIXTURE_RUN
        ));
        assert!(
            !restarts_start(0, FIXTURE_RUN, FIXTURE_RUN, FIXTURE_RUN),
            "a run all along"
        );
        assert!(
            !restarts_start(0, FIXTURE_WALK, FIXTURE_WALK, FIXTURE_RUN),
            "a walk all along"
        );
        assert!(
            !restarts_start(0, FIXTURE_RUN, FIXTURE_WALK, FIXTURE_RUN),
            "a run turned to a walk"
        );
        // From standing (the target 0 of `SetState` 0 or 3) to a run is a restart too, where the mode is 4.
        assert!(restarts_start(0, 0.0, FIXTURE_RUN, FIXTURE_RUN));
    }

    /// 0x00A6BD88..0x00A6BD98: only the backward bit (2) is compared; the forward, turn, strafe and height bits are not.
    #[test]
    fn update_motion_0x00a6bd80_forgets_the_stop_row_on_the_backward_bit_alone() {
        let none = crate::ai::movement::MoveFlags::NONE;
        let mut backward = none;
        backward.backward = true;
        assert!(forgets_stop_row(&backward, &none));
        assert!(forgets_stop_row(&none, &backward));
        assert!(!forgets_stop_row(&backward, &backward));
        let mut others = [none; 6];
        others[0].forward = true;
        others[1].turn_left = true;
        others[2].turn_right = true;
        others[3].strafe_left = true;
        others[4].strafe_right = true;
        others[5].height_changed = true;
        for other in others {
            assert!(!forgets_stop_row(&other, &none), "{other:?}");
        }
    }

    /// Fixture: a walking speed (an appearance's Game_WalkSpeed), metres a second.
    const FIXTURE_WALK: f32 = 1.5;

    /// Fixture: a running speed (Game_RunSpeed).
    const FIXTURE_RUN: f32 = 4.5;

    /// Fixture: a run stop's travel, metres.
    const FIXTURE_TRAVEL: f32 = 0.0958;

    /// Fixture: a 60 Hz frame as the controller takes it, whole milliseconds.
    const FIXTURE_FRAME_MS: i32 = 16;

    /// Fixture: a second in whole milliseconds.
    const FIXTURE_SECOND_MS: i32 = 1000;

    /// Fixture: a distance left before the stop that is behind the creature, metres.
    const FIXTURE_BEHIND: f32 = -0.1;

    /// Fixture: a looping animation's row (the pause's), its own next animation.
    const FIXTURE_LOOP_ROW: i32 = 1;
    /// Fixture: a one-shot animation's row.
    const FIXTURE_ONE_SHOT_ROW: i32 = 103;

    /// `PlayTransition` 0x00A6A300 with the next animation over 0.999999 (0x00A6A3AE, not jumping at 0x00A6A3B9): row 0 is
    /// made current at 0x00A6A417 and again at 0x00A6A744. The animation left, its own next one, is set to 0 by the tail over
    /// the tree's blend (0x00A6A6CE) after the first call's fade.
    #[test]
    fn play_transition_0x00a6a300_records_row_0_twice_with_the_next_animation_wholly_in() {
        assert_eq!(
            play_transition(FIXTURE_LOOP_ROW, FIXTURE_LOOP_ROW, 1.0),
            Handover {
                records: 2,
                left: LeftFade::Tree
            }
        );
    }

    /// 0x00A6A3B9 (`TEST AH, 0x41; JNZ`): a weight at the double at 0x00B596E0, under it, or NaN is not wholly in. Row 0 is
    /// made current once, in the tail (0x00A6A744), whose `PlayCurrentAnimation` sets the animation left to 0 at 2.5
    /// (0x00A5FBA9) after the tail's own set.
    #[test]
    fn play_transition_0x00a6a300_records_row_0_once_with_the_next_animation_not_wholly_in() {
        let once = Handover {
            records: 1,
            left: LeftFade::Animation,
        };
        assert_eq!(play_transition(FIXTURE_LOOP_ROW, FIXTURE_LOOP_ROW, FULL_WEIGHT), once);
        assert_eq!(play_transition(FIXTURE_LOOP_ROW, FIXTURE_LOOP_ROW, 0.5), once);
        assert_eq!(play_transition(FIXTURE_LOOP_ROW, FIXTURE_LOOP_ROW, f32::NAN), once);
        assert_eq!(play_transition(FIXTURE_ONE_SHOT_ROW, 0, 0.0), once);
    }

    /// `EnterIdle` (0x00A6ABF0) over the movement tree (+0x13C 0, 0x00A6AC25) plays row 1, the pause (the `PUSH 0x1` at
    /// 0x00A6AC7F into `SetCurrentAnimation` at 0x00A6AC81).
    #[test]
    fn enter_idle_0x00a6abf0_plays_the_pause_over_the_movement_tree() {
        let idle = enter_idle(MOVEMENT_ANIMATION).expect("the pause is played over the movement tree");
        assert_eq!(idle.row, 1);
        assert_eq!(idle.row, crate::game::performing::PAUSE_ROW);
    }

    /// 0x00A6ACA8: after the play the next animation (+0x140) is stored as 1, the pause.
    #[test]
    fn enter_idle_0x00a6abf0_makes_the_pause_the_next_animation() {
        assert_eq!(enter_idle(MOVEMENT_ANIMATION).map(|idle| idle.next), Some(1));
    }

    /// 0x00A6AC2C: with any current animation but row 0 (the pause itself, a scripted one-shot, a row below 0) the `JNZ`
    /// skips the play and the store of the next animation.
    #[test]
    fn enter_idle_0x00a6abf0_leaves_another_animation_playing() {
        for current in [FIXTURE_LOOP_ROW, FIXTURE_ONE_SHOT_ROW, -1, i32::MAX] {
            assert_eq!(enter_idle(current), None, "{current}");
        }
    }

    /// The first `SetCurrentAnimation` (0x00A6A417) sets the animation left to 0 at 2.5 (0x00A5FBA9); the tail's set over the
    /// tree's blend (0x00A6A6CE) is of the next animation, so an animation left that is not the next one keeps the 2.5.
    #[test]
    fn play_transition_0x00a6a300_leaves_an_animation_that_is_not_the_next_one_at_its_own_rate() {
        assert_eq!(
            play_transition(FIXTURE_ONE_SHOT_ROW, FIXTURE_LOOP_ROW, 1.0),
            Handover {
                records: 2,
                left: LeftFade::Animation
            }
        );
    }

    /// With row 0 current no animation is left (`SetWeightById` 0x00A5C840 does nothing for row 0, 0x00A5C84F): the movement
    /// tree's clip goes out with its `Motion` weight, over the tree's blend (0x00A6A795), whatever the next animation weighs.
    #[test]
    fn play_transition_0x00a6a300_over_the_movement_tree_fades_over_the_trees_blend() {
        assert_eq!(play_transition(0, FIXTURE_LOOP_ROW, 0.0).left, LeftFade::Tree);
        assert_eq!(play_transition(0, FIXTURE_LOOP_ROW, 1.0).left, LeftFade::Tree);
        assert_eq!(play_transition(0, 0, 0.0).records, 1);
    }

    /// The blend handed to `SetCurrentAnimation` is the float at 0x00B03B08, 2.5, and the weight tested the float 0.999999.
    #[test]
    fn play_transition_0x00a6a300_constants() {
        assert_eq!(LEFT_ANIMATION_RATE, 2.5);
        assert_eq!(FULL_WEIGHT, 0.999_999);
    }

    /// `EndTransition` 0x00A6BF70: mode 4 (0x00A6BF76) pushes 2 to `SetMode` (0x00A6BF8E): a start goes on to the loops.
    #[test]
    fn end_transition_0x00a6bf70_a_start_ends_into_the_loops() {
        assert_eq!(end_transition(Kind::Start), EndsIn::Motion);
    }

    /// Mode 8 (0x00A6BF7B) pushes 1 to `SetMode` (0x00A6BF84): a stop goes to the pause.
    #[test]
    fn end_transition_0x00a6bf70_a_stop_ends_into_the_pause() {
        assert_eq!(end_transition(Kind::Stop), EndsIn::Idle);
    }

    /// Mode 0x10 (0x00A6BF7D, not jumping at 0x00A6BF80) takes the stop's path: a turn goes to the pause, not to the loops.
    #[test]
    fn end_transition_0x00a6bf70_a_turn_ends_into_the_pause() {
        assert_eq!(end_transition(Kind::Turn), EndsIn::Idle);
        assert_ne!(end_transition(Kind::Turn), end_transition(Kind::Start));
    }

    /// The tree's weights for `OnAnimEvent`'s event 25 test.
    fn weights(run: f32, walk: f32, forward: f32, backward: f32) -> LoopWeights {
        LoopWeights {
            run,
            walk,
            forward,
            backward,
        }
    }

    /// 0x00A6C108..0x00A6C13D: a run loop's event 25 is taken in mode 2 with paramWalk not above paramRun.
    #[test]
    fn on_anim_event_0x00a6bfa0_a_run_loop_names_the_stop_with_its_run_dominant() {
        for row in RUN_LOOP_ROWS {
            assert!(takes_set_transition(row, true, weights(0.8, 0.2, 1.0, 0.0)), "{row}");
        }
    }

    /// 0x00A6C10C, 0x00A6C143: a run loop's is dropped out of mode 2 (a transition held) or with its walk above its run.
    #[test]
    fn on_anim_event_0x00a6bfa0_a_run_loop_names_nothing_walk_dominant_or_out_of_mode_2() {
        for row in RUN_LOOP_ROWS {
            assert!(!takes_set_transition(row, true, weights(0.2, 0.8, 1.0, 0.0)), "{row}");
            assert!(!takes_set_transition(row, false, weights(0.8, 0.2, 1.0, 0.0)), "{row}");
        }
    }

    /// FCOMP / TEST AH, 0x41 (0x00A6C134..0x00A6C13D): equal weights store, and so does an unordered compare.
    #[test]
    fn on_anim_event_0x00a6bfa0_a_tie_of_run_and_walk_names_the_stop() {
        assert!(takes_set_transition(
            RUN_LOOP_ROWS[0],
            true,
            weights(0.5, 0.5, 1.0, 0.0)
        ));
        assert!(takes_set_transition(
            RUN_LOOP_ROWS[0],
            true,
            weights(f32::NAN, 0.5, 1.0, 0.0)
        ));
        assert!(takes_set_transition(
            WALK_LOOP_ROWS[0],
            true,
            weights(0.5, 0.5, 0.5, 0.5)
        ));
    }

    /// 0x00A6C15B..0x00A6C1C1: a walk loop's is taken in mode 2 with its walk not under its run and its forward walk not
    /// under its backward one.
    #[test]
    fn on_anim_event_0x00a6bfa0_a_walk_loop_names_the_stop_walking_forward() {
        for row in WALK_LOOP_ROWS {
            assert!(takes_set_transition(row, true, weights(0.2, 0.8, 1.0, 0.0)), "{row}");
        }
    }

    /// 0x00A6C15F, 0x00A6C190, 0x00A6C1C3: a walk loop's is dropped out of mode 2, with the run above the walk, or with the
    /// backward walk above the forward one.
    #[test]
    fn on_anim_event_0x00a6bfa0_a_walk_loop_names_nothing_running_backing_or_out_of_mode_2() {
        for row in WALK_LOOP_ROWS {
            assert!(!takes_set_transition(row, false, weights(0.2, 0.8, 1.0, 0.0)), "{row}");
            assert!(!takes_set_transition(row, true, weights(0.8, 0.2, 1.0, 0.0)), "{row}");
            assert!(!takes_set_transition(row, true, weights(0.2, 0.8, 0.0, 1.0)), "{row}");
        }
    }

    /// 0x00A6C1CB: any other clip's (a start's, a stop's, a clip of no row) is taken at once, whatever the mode and weights.
    #[test]
    fn on_anim_event_0x00a6bfa0_any_other_clip_names_the_stop_at_once() {
        for row in [0, 84, 74, 1] {
            assert!(takes_set_transition(row, false, weights(0.0, 1.0, 0.0, 1.0)), "{row}");
            assert!(takes_set_transition(row, true, weights(1.0, 0.0, 1.0, 0.0)), "{row}");
        }
    }

    /// 55 (0x37) is a walk loop: its walk-set test (0x00A6C152) comes before the 0x37 branch, so a backward walk dominant does
    /// not let it name the stop.
    #[test]
    fn on_anim_event_0x00a6bfa0_row_55_is_tested_as_a_walk_loop() {
        assert!(WALK_LOOP_ROWS.contains(&0x37));
        assert!(!takes_set_transition(0x37, true, weights(0.2, 0.8, 0.0, 1.0)));
        assert!(takes_set_transition(0x37, true, weights(0.2, 0.8, 1.0, 0.0)));
    }

    use crate::ai::movement::anim_controller::Mode;
    use crate::ai::movement::movement_controller::MovementController;
    use crate::ai::movement::{Motion, MoveFlags};

    const STATES: [Motion; 4] = [Motion::Idle, Motion::Moving, Motion::Stopping, Motion::Turning];

    /// 0x00A6BCCB..0x00A6BCDC: the loops in state 3 go to the stop (`SetMode(8, 0)`), whatever the combat byte, the turn
    /// bits or the start's lock.
    #[test]
    fn update_no_motion_0x00a6bcc0_the_loops_stop_in_state_3() {
        for (combat, turning, locked) in [(false, false, false), (true, true, true)] {
            assert_eq!(
                update_no_motion(AnimMode::Motion, Motion::Stopping, combat, turning, locked),
                NoMotion::Stop
            );
        }
    }

    /// 0x00A6BCD4 -> 0x00A6BD76: the loops in any other state go to the pause (`SetMode(1, 0)`).
    #[test]
    fn update_no_motion_0x00a6bcc0_the_loops_go_to_the_pause_in_any_other_state() {
        for state in [Motion::Idle, Motion::Moving, Motion::Turning] {
            assert_eq!(
                update_no_motion(AnimMode::Motion, state, false, true, false),
                NoMotion::Idle,
                "{state:?}"
            );
        }
    }

    /// 0x00A6BCE8..0x00A6BCF6: a start goes to the stop in every state unless locked (+0x6E), when nothing happens.
    #[test]
    fn update_no_motion_0x00a6bcc0_a_start_stops_unless_locked() {
        let start = AnimMode::Transition(Kind::Start);
        for state in STATES {
            assert_eq!(
                update_no_motion(start, state, false, false, false),
                NoMotion::Stop,
                "{state:?}"
            );
            assert_eq!(
                update_no_motion(start, state, true, true, false),
                NoMotion::Stop,
                "{state:?}"
            );
            assert_eq!(
                update_no_motion(start, state, false, false, true),
                NoMotion::Stay,
                "{state:?}"
            );
        }
    }

    /// 0x00A6BD02..0x00A6BD1B: the pause goes to the standing turn (`SetMode(0x10, 0)`) out of combat, with a turn bit, in
    /// state 4.
    #[test]
    fn update_no_motion_0x00a6bcc0_the_pause_turns_out_of_combat_in_state_4() {
        assert_eq!(
            update_no_motion(AnimMode::Idle, Motion::Turning, false, true, false),
            NoMotion::Turn
        );
        // Mode 1's branch loads +0x6C, +0x40 and +0x13C alone (0x00A6BD02, 0x00A6BD08, 0x00A6BD0E): the start's lock
        // (+0x6E) set changes nothing.
        assert_eq!(
            update_no_motion(AnimMode::Idle, Motion::Turning, false, true, true),
            NoMotion::Turn
        );
    }

    /// 0x00A6BD06, 0x00A6BD0C, 0x00A6BD15 -> 0x00A6BD23: in combat, with no turn bit, or in another state, the pause runs
    /// `DeactivateWhenFaded`.
    #[test]
    fn update_no_motion_0x00a6bcc0_the_pause_otherwise_fades() {
        let idle = AnimMode::Idle;
        assert_eq!(
            update_no_motion(idle, Motion::Turning, true, true, false),
            NoMotion::Fade
        );
        assert_eq!(
            update_no_motion(idle, Motion::Turning, false, false, false),
            NoMotion::Fade
        );
        for state in [Motion::Idle, Motion::Moving, Motion::Stopping] {
            assert_eq!(
                update_no_motion(idle, state, false, true, false),
                NoMotion::Fade,
                "{state:?}"
            );
        }
    }

    /// 0x00A6BD50..0x00A6BD5F: a stop goes to the pause in state 0 and stays in any other.
    #[test]
    fn update_no_motion_0x00a6bcc0_a_stop_goes_to_the_pause_in_state_0() {
        let stop = AnimMode::Transition(Kind::Stop);
        assert_eq!(update_no_motion(stop, Motion::Idle, true, true, true), NoMotion::Idle);
        for state in [Motion::Moving, Motion::Stopping, Motion::Turning] {
            assert_eq!(
                update_no_motion(stop, state, false, true, false),
                NoMotion::Stay,
                "{state:?}"
            );
        }
    }

    /// 0x00A6BD66..0x00A6BD78: a turn goes to the pause in state 0 and stays in any other. The branch
    /// loads the state (+0x13C, 0x00A6BD6B) alone: a turn bit set in the flags changes nothing.
    #[test]
    fn update_no_motion_0x00a6bcc0_a_turn_goes_to_the_pause_in_state_0() {
        let turn = AnimMode::Transition(Kind::Turn);
        assert_eq!(update_no_motion(turn, Motion::Idle, false, true, false), NoMotion::Idle);
        for state in [Motion::Moving, Motion::Stopping, Motion::Turning] {
            assert_eq!(
                update_no_motion(turn, state, false, true, false),
                NoMotion::Stay,
                "{state:?}"
            );
        }
    }

    fn holding(kind: Kind) -> MovementController {
        let mut c = MovementController::default();
        c.anim.set_mode(Mode::Transition(Held { kind, row: 1, node: () }));
        c
    }

    /// `CCCreature::DropWalk` (0x006A2A20) sets state 0 under a stop or turn clip: the anim controller's next frame lets it
    /// go for the pause; under a start not locked it drops to a stop, under a locked one it waits.
    #[test]
    fn update_no_motion_0x00a6bcc0_a_dropped_walk_ends_the_clip_held() {
        for kind in [Kind::Stop, Kind::Turn] {
            let mut w = holding(kind);
            w.set_state(Motion::Stopping);
            w.drop_walk();
            assert_eq!(w.update_no_motion(&MoveFlags::NONE), NoMotion::Idle, "{kind:?}");
        }
        let mut w = holding(Kind::Start);
        w.set_state(Motion::Moving);
        w.drop_walk();
        assert_eq!(w.update_no_motion(&MoveFlags::NONE), NoMotion::Stop);
        w.anim.start_locked = true;
        assert_eq!(w.update_no_motion(&MoveFlags::NONE), NoMotion::Stay);
    }

    /// A stop asked of the loops (`PlayerSteering::StopMoving` 0x00763810: state 3, no clip held) is mode 2 in state 3: the
    /// stop is entered; in the pause, the tree fades. The mode is the anim controller's own, whatever the state.
    #[test]
    fn update_no_motion_0x00a6bcc0_reads_the_controllers_mode_and_state() {
        let mut w = MovementController::<()>::default();
        assert_eq!(w.anim.mode().kind(), AnimMode::Idle);
        assert_eq!(w.update_no_motion(&MoveFlags::NONE), NoMotion::Fade);
        w.set_state(Motion::Moving);
        assert_eq!(w.anim.mode().kind(), AnimMode::Idle, "the state does not move the mode");
        w.anim.set_mode(Mode::Motion);
        w.stop_moving();
        assert_eq!(w.motion, Motion::Stopping);
        assert_eq!(w.update_no_motion(&MoveFlags::NONE), NoMotion::Stop);
        assert_eq!(holding(Kind::Turn).anim.mode().kind(), AnimMode::Transition(Kind::Turn));
    }

    /// 0x00A6BD08: either turn bit of the flags (`MoveFlags::turning`, 4 or 8) is the turn the pause enters in state 4; the
    /// height bit alone is not.
    #[test]
    fn update_no_motion_0x00a6bcc0_either_turn_bit_turns_the_pause() {
        let mut w = MovementController::<()>::default();
        w.set_state(Motion::Turning);
        let mut left = MoveFlags::NONE;
        left.turn_left = true;
        let mut right = MoveFlags::NONE;
        right.turn_right = true;
        let mut height = MoveFlags::NONE;
        height.height_changed = true;
        assert_eq!(w.update_no_motion(&left), NoMotion::Turn);
        assert_eq!(w.update_no_motion(&right), NoMotion::Turn);
        assert_eq!(w.update_no_motion(&height), NoMotion::Fade);
        w.anim.combat = true;
        assert_eq!(w.update_no_motion(&left), NoMotion::Fade);
    }
}

#[cfg(test)]
mod clip_id_tests {
    use super::*;

    /// `GetTransitionClipId` (0x00A69BA8, 0x00A69BAD): start/stop clips switched off, or the controller strafing, name no
    /// clip, whatever the argument, the mode or the ids.
    #[test]
    fn get_transition_clip_id_0x00a69ba0_names_none_switched_off_or_strafing() {
        for entering in [false, true] {
            assert_eq!(get_transition_clip_id(false, false, entering, ANIM_MODE_STOP, 7, 4), 0);
            assert_eq!(get_transition_clip_id(true, true, entering, ANIM_MODE_STOP, 7, 4), 0);
            assert_eq!(get_transition_clip_id(false, true, entering, 2, 0, 4), 0);
        }
    }

    /// `GetTransitionClipId` (0x00A69BB3 to 0x00A69BC2): `EnterStop`'s argument 1 takes the id anim event 0x19 named (+0x60),
    /// even in mode 8 with a stop clip playing.
    #[test]
    fn get_transition_clip_id_0x00a69ba0_entering_takes_the_named_id() {
        assert_eq!(get_transition_clip_id(true, false, true, ANIM_MODE_STOP, 7, 4), 4);
        assert_eq!(get_transition_clip_id(true, false, true, 2, 7, 4), 4);
        assert_eq!(get_transition_clip_id(true, false, true, ANIM_MODE_STOP, 0, 4), 4);
    }

    /// `GetTransitionClipId` (0x00A69BB5-0x00A69BC0): with the argument 0, mode 8 and a clip playing (+0x5C) name that clip,
    /// even with no id named; another mode, or nothing playing, names the id named.
    #[test]
    fn get_transition_clip_id_0x00a69ba0_travel_queries_take_the_playing_stop_clip() {
        assert_eq!(get_transition_clip_id(true, false, false, ANIM_MODE_STOP, 7, 4), 7);
        assert_eq!(get_transition_clip_id(true, false, false, ANIM_MODE_STOP, 7, 0), 7);
        assert_eq!(get_transition_clip_id(true, false, false, ANIM_MODE_STOP + 1, 7, 4), 4);
        assert_eq!(get_transition_clip_id(true, false, false, ANIM_MODE_STOP, 0, 4), 4);
        assert_eq!(get_transition_clip_id(true, false, false, ANIM_MODE_STOP, 0, 0), 0);
    }

    /// `GetTransitionClipId` (0x00A69BC5-0x00A69BCA): the pause's id is none, whether it was playing or named; only 1 is.
    #[test]
    fn get_transition_clip_id_0x00a69ba0_answers_the_pause_as_none() {
        assert_eq!(
            get_transition_clip_id(true, false, false, ANIM_MODE_STOP, PAUSE_CLIP_ID, 4),
            0
        );
        assert_eq!(
            get_transition_clip_id(true, false, true, ANIM_MODE_STOP, 7, PAUSE_CLIP_ID),
            0
        );
        assert_eq!(get_transition_clip_id(true, false, false, 2, 7, PAUSE_CLIP_ID), 0);
        assert_eq!(
            get_transition_clip_id(true, false, true, 2, 0, PAUSE_CLIP_ID + 1),
            PAUSE_CLIP_ID + 1
        );
    }
}
