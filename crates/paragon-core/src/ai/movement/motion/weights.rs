use super::Lean;

/// The run blend (`ComputeRunBlend`, 0x00A69B50): 0 going backward, 1 in combat, else the speed over Game_RunSpeed once
/// it is past Game_WalkSpeed and 0 below (a NaN speed too: the unordered compare, 0x00A69B7C), not clamped. The divisor
/// is the run speed as it is (`FDIV [ECX + 0x34]`, 0x00A69B81), with no floor (the app loads no run speed of 0: it
/// falls to the walk speed). The x87 stack slot the answer passes through (0x00A69B54..0x00A69B90) is the compiler's,
/// not a rule.
pub fn run_blend(speed: f32, walk_speed: f32, run_speed: f32, combat: bool, backward: bool) -> f32 {
    if backward {
        0.0
    } else if combat {
        1.0
    } else if speed > walk_speed {
        speed / run_speed
    } else {
        0.0
    }
}

/// The weights `MovementAnimController::UpdateMotionWeights` (0x00A6B7A0) sets on the movement tree for one frame. A
/// name it does not set this frame is `None`: the tree keeps the weight it had.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionWeights {
    /// `walkb`: 1 while moving backward (the move flags' bit 2). Paragon loads no `walkb` for the exploring tree.
    pub walk_backward: Option<f32>,
    /// `walkf`: 1 - |lean| for a forward move out of combat.
    pub walk_forward: Option<f32>,
    /// `runf`: 1 - |lean| for a forward move out of combat, 1 in combat.
    pub run_forward: Option<f32>,
    /// `runleanl` and `runleanr` (`SetRunLeanWeights` 0x00A69BD0): for a forward move out of combat, the lean's
    /// negative and positive parts, both 0 while neither turn bit is set.
    pub run_lean: Option<(f32, f32)>,
    /// `SetRunLeanWeights` reset the lean controller (0x00A6E200): a forward move out of combat with neither turn bit.
    pub reset_lean: bool,
    /// `paramRun`: `ComputeRunBlend` (0x00A69B50) of the speed and the flags.
    pub run: f32,
    /// `paramWalk`: 1 - `paramRun`.
    pub walk: f32,
    /// `paramWalkForward`: 0 while moving backward, else 1.
    pub walk_forward_group: f32,
    /// `paramWalkBackward`: 1 while moving backward, else 0.
    pub walk_backward_group: f32,
}

/// `MovementAnimController::UpdateMotionWeights` (0x00A6B7A0), the weights it sets from the move flags
/// (`ComputeMoveFlags` 0x00A6A0B0), the combat flag (+0x6C) and the animation's speed (+0x134):
/// - backward (bit 2): `walkb` 1; else forward (bit 1): in combat `runf` 1, out of it `walkf` and `runf` 1 - |lean| and
///   the lean's sides (`SetRunLeanWeights` 0x00A69BD0), the lean `lean()` (`ComputeRunLean` 0x00A6A9A0) asked only
///   while a turn bit (4 or 8) is set, else 0 and the lean controller reset; neither bit sets none of these;
/// - always `paramRun` the run blend ([`run_blend`], 0 while backward), `paramWalk` the rest, and `paramWalkForward` /
///   `paramWalkBackward` 1 and 0 by the backward bit.
pub fn update_motion_weights(
    flags: &crate::ai::movement::MoveFlags,
    combat: bool,
    speed: f32,
    walk_speed: f32,
    run_speed: f32,
    lean: impl FnOnce() -> f32,
) -> MotionWeights {
    let mut weights = MotionWeights {
        walk_backward: None,
        walk_forward: None,
        run_forward: None,
        run_lean: None,
        reset_lean: false,
        run: 0.0,
        walk: 0.0,
        walk_forward_group: 0.0,
        walk_backward_group: 0.0,
    };
    if flags.backward {
        weights.walk_backward = Some(1.0);
    } else if flags.forward {
        if combat {
            weights.run_forward = Some(1.0);
        } else {
            let turning = flags.turning();
            let (straight, left, right) = if turning {
                Lean::weights(lean())
            } else {
                (1.0, 0.0, 0.0)
            };
            weights.walk_forward = Some(straight);
            weights.run_forward = Some(straight);
            // `SetRunLeanWeights`: reset with no turn bit; the sides 0 then (0x00A69BD8..0x00A69C13).
            weights.reset_lean = !turning;
            weights.run_lean = Some((left, right));
        }
    }
    let run = run_blend(speed, walk_speed, run_speed, combat, flags.backward);
    weights.run = run;
    weights.walk = 1.0 - run;
    (weights.walk_forward_group, weights.walk_backward_group) = if flags.backward { (0.0, 1.0) } else { (1.0, 0.0) };
    weights
}

#[cfg(test)]
mod tests;
