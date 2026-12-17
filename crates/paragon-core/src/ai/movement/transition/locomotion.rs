use crate::math::Vec3;

/// The stop clip's row as the chooser gives it to `EnterStop` (`GetTransitionClipId` 0x00A69BA0 with argument 1): the
/// last one event 25 named, none for none or the pause. s_startStopEnabled (0x00C1CFAC) is on and the strafing byte
/// (+0x6F) off.
pub fn stop_row(named: i32) -> Option<i32> {
    let id = get_transition_clip_id(true, false, true, 0, 0, named);
    (id != 0).then_some(id)
}

/// The least a stop's travel is scaled to, and the part of it the stop band counts from (double 0x00AE7FE8).
const STOP_TRAVEL_FLOOR: f32 = 0.25;

/// Part of `MovementAnimController::StopTriggerGuard` (0x00A6ACF0): a quarter (the double 0x00AE7FE8,
/// [`STOP_TRAVEL_FLOOR`]) of the length of `end`, the end translation (the clip node's +0x20..+0x28) of the clip `GetTransitionClipId`
/// (0x00A69BA0, argument
/// 0) names; 0 with no such clip (`GetNodeById` 0x00A5E390 answering none, 0x00A6AD09). The squares are summed x, y
/// then z on the x87 stack and rounded to a float once (0x00A6AD24), the root rounded to a float (0x00A6AD2F) before
/// the quarter is taken.
pub fn stop_trigger_guard(end: Option<Vec3>) -> f32 {
    end.map_or(0.0, |end| {
        let (x, y, z) = (f64::from(end.x), f64::from(end.y), f64::from(end.z));
        let squared = (x * x + y * y + z * z) as f32;
        let length = f64::from(squared).sqrt() as f32;
        STOP_TRAVEL_FLOOR * length
    })
}

/// The stop clip's translation scale (`EnterStop` 0x00A6AD50): with nothing less than 0 left (`0 > remaining` or NaN
/// jumps past it, 0x00A6AD90: exactly 0 left is scaled), its travel made the distance left (the division is unguarded,
/// 0x00A6ADD3), a quarter of it at least (the double 0x00AE7FE8: a ratio under it is raised to it, 0x00A6ADE4; a NaN
/// ratio is kept), with no upper bound; 1 with less than 0 left. A clip that moves nothing is never given
/// (`transition_clip` in walk.rs: no stop clip), so the division by a travel of 0 is not met.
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
/// and the facing (`Vector::AngleBetween`), `left` its side (the turn bit 4) and `running` the target speed at the
/// run's (`IsRunSpeed` 0x00A69C70): under 45 degrees (0x00B59A6C) the straight start, 84 `pauserunf` or 85
/// `pausewalkf`; to 157.5 (0x00B59A70) the 90-degree ones, 91/92 run right/left, 93/94 walk, the clip's turn scaled by
/// angle / 90; beyond, the 180-degree ones, 87/88 and 89/90, by angle / 180. A start backwards is
/// [`START_BACKWARD_ROW`] ([`crate::ai::movement::movement_controller::MovementController::start_clip`] chooses it by
/// the move flags first).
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

/// The start of a move backwards (`EnterStart` 0x00A6AE30, the move flags' bit 2: 0x56 `pausewalkb`), its turn
/// unscaled.
pub const START_BACKWARD_ROW: i32 = 86;
/// A clip's turn or travel as it is: the scale 1 `EnterStart` begins with (0x00A6AE36).
pub const UNSCALED: f32 = 1.0;

/// The most of its clip a start may have played, milliseconds, and still be begun again for a run (`UpdateMotion`
/// 0x00A6BD80 compares the clip's time with 0xFA at 0x00A6BDC2, `JGE` past the restart).
const START_RESTART_MS: i32 = 250;

/// Part of `MovementAnimController::UpdateMotion` (0x00A6BD80) (the restart's test) in mode 4, a start clip held
/// (+0x5C): the start is begun again (`SetMode(4, 0)` 0x00A6BC40 at 0x00A6BDF5, so `OnEnterStartMode` 0x00A6B710 and
/// `EnterStart` 0x00A6AE30, which now takes the run's clip) where the clip has played less than [`START_RESTART_MS`]
/// (`played_ms`, [`crate::animation::animation_time_ms`]) and the target speed the anim controller's input holds has
/// become a run speed: last frame's (+0xD8, which `SetInput` 0x00A6B180 keeps of +0x138 as the next input comes,
/// 0x00A6B1DB) not one (0x00A6BDDC) and this frame's (+0x138) one (0x00A6BDEF), each by `IsRunSpeed` (0x00A69C70,
/// [`crate::ai::movement::is_run_speed`]) against the run speed (+0x34).
pub fn restarts_start(played_ms: i32, previous_target: f32, target: f32, run_speed: f32) -> bool {
    played_ms < START_RESTART_MS
        && !crate::ai::movement::is_run_speed(previous_target, run_speed)
        && crate::ai::movement::is_run_speed(target, run_speed)
}

/// `MovementAnimController::UpdateMotion`'s head (0x00A6BD88..0x00A6BD98), in every mode: the stop clip named (+0x60)
/// is forgotten where the move flags' backward bit (2) differs from the flags `Update` (0x00A6BF00) kept last frame
/// (+0x44).
pub fn forgets_stop_row(flags: &crate::ai::movement::MoveFlags, kept: &crate::ai::movement::MoveFlags) -> bool {
    flags.backward != kept.backward
}

/// The start clip's translation scale (`EnterStart`): its travel shortened to the distance left when that is less,
/// never lengthened.
pub fn start_translation_scale(remaining: f32, travel: f32) -> f32 {
    if remaining > 0.0 && remaining < travel {
        remaining / travel
    } else {
        1.0
    }
}

/// The anim controller's mode while a stop clip plays (`MovementAnimController` +0x54 against 8, `GetTransitionClipId`
/// 0x00A69BA0).
pub const ANIM_MODE_STOP: i32 = 8;

/// anim_base's `pause` row: a clip id of 1 is answered as none (`GetTransitionClipId` 0x00A69BC8).
const PAUSE_CLIP_ID: i32 = 1;

/// `MovementAnimController::GetTransitionClipId` (0x00A69BA0): the transition clip the controller names, 0 for none.
/// `enabled` is the global s_startStopEnabled (0x00C1CFAC) and `strafing` the byte at +0x6F, either of which (off, set)
/// answers none (0x00A69BA8, 0x00A69BAD). With `entering` (the stack argument, nonzero: `EnterStop` passes 1) the
/// answer is `named`, the id the last anim event 0x19 gave (+0x60); with it 0 (`StopClipTravelLeft`,
/// `StopTriggerGuard`) and the controller in mode 8 with a clip playing (`playing`, +0x5C, nonzero) it is that clip
/// (0x00A69BB9, 0x00A69BBB, 0x00A69BC0). The pause becomes none (0x00A69BC8).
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

/// Part of `MovementController::StopClipTravelLeft` (0x00A636B0): the travel a stop or start clip has left, the
/// distance from
/// the clip's gob translation at its playhead (`AnimClip::GetGobTranslation`; the clip's start, time 0, for the clip
/// the anim controller names by id, `GetTransitionClipId` 0x00A69BA0, else the held clip's own time when the controller
/// is stopping, state 3) to its end translation (the clip node's +0x20, the gob translation at its length), a 4-vector
/// distance with w 0, so metres. `end` and `at` are those two translations; `at` is `None` where the clip has no gob
/// track (the call fails). It is 0 when the controller has no anim controller (+0x74 0), its speed (+0xE0) is not above
/// 0 (a stopping controller's is 0 at once, state 3), there is no clip (no id and not stopping, or none held), or the
/// clip has no gob track. The controller picks the clip and the playhead
/// ([`crate::ai::movement::movement_controller::MovementController::stop_clip_travel_left`]); the approach tests
/// (ApproachGoalMoved 0x007A50F0, FollowPath 0x00A64350 through [`crate::ai::movement`]'s stop band) take this in place
/// of 0. The speed test is `0 < speed` (0x00A636CE `FCOMP`, `TEST AH,5; JP` past on equal, under or unordered), so a
/// NaN speed is 0 too.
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
mod tests;
