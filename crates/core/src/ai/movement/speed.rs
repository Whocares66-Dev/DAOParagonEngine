//! The movement controller's speed: the speed a mover wants (`GetSpeed`), how it eases there (`UpdateSpeed`),
//! how far a frame of it steps (`StepLength`, `SlopeFactor`), and the rate the anim controller's cycles play at
//! for it (`ComputePlayRate`, `IsRunSpeed`).

use crate::ai::ai_slice::SECONDS_PER_MS;
use crate::math::Vec3;
use crate::tables::apr_base;
use crate::world::World;
use crate::world::game::Data;
use std::cmp::Ordering;

/// How fast a mover's speed eases toward the speed it wants, metres a second a second (0x00A635D0:
/// the frame's milliseconds times 0.001 times 8, up or down).
pub const ACCELERATION: f32 = 8.0;

/// How near the run speed the walk speed may be for `ComputePlayRate` (0x00A6AA70) to take the two as one, the run's rate
/// alone: the float 1e-6 at 0x00B59AB8, compared with |run - walk| at 0x00A6AAF6.
const PLAY_RATE_SPAN_EPSILON: f32 = 1e-6;

/// The rate every leaf of the movement tree plays at for a speed (animmove, 0xA6AA70): below the walk
/// speed over what the walk cycle covers, between the walk and run speeds a line from walk speed over
/// walk cover to run speed over run cover, above the run speed over what the run covers. Each pair
/// is a speed and the speed its cycle was authored at.
///
/// `ComputePlayRate` (0x00A6AA70) as `UpdatePlayRate` (0x00A6B5D0) asks it of the input's speed (+0x134): equal speeds
/// (|run - walk| at most [`PLAY_RATE_SPAN_EPSILON`], 0x00A6AAFE) take the run's rate, as a combat tree's pairs (both its
/// combat speeds) always do. Above the run's threshold ([`is_run_speed`]'s own: `FSUB double` 0x00A6AB0F) the run's rate;
/// under the walk speed less [`RUN_SPEED_EPSILON`] (0x00A6AB45) the walk's; at it or between, the line. What the exe keeps
/// in the FPU's register is taken as a double, as `IsRunSpeed`'s difference is, and what it stores as a float is a float:
/// the two rates (0x00A6AB7B, 0x00A6AB85) and the speed's fraction of the span (0x00A6AB9F) are stored; the span, the
/// rates' difference (0x00A6AB93), the product (0x00A6ABA7) and the sum (0x00A6ABA9) are not, until the answer is.
///
/// Not ported: the multiplier at +0x48 the rate is scaled by (0x00A6AB30), only ever the constructor's 1 (0x00A69F25, the
/// field's one store); the exe's bare division by the authored speeds (0x00A6AACA), floored here at 0.01 for a walker whose
/// appearance gave none (apr_base's are above it); `UpdatePlayRate`'s keeping of the last rate for a negative or NaN one
/// (0x00A6B5F7), which a speed of 0 or more over a floored divisor never gives, and its skip of a rate equal to the last
/// (0x00A6B609), a saving: walk.rs gives the leaves it holds the rate each frame, where the exe walks the tree's leaf names
/// (0x00A6B651).
pub fn move_rate(speed: f32, walk: (f32, f32), run: (f32, f32)) -> f32 {
    let ((game_walk, anim_walk), (game_run, anim_run)) = (walk, run);
    let (kw, kr) = (game_walk / anim_walk.max(0.01), game_run / anim_run.max(0.01));
    let span = game_run - game_walk;
    if span.abs() <= PLAY_RATE_SPAN_EPSILON || is_run_speed(speed, game_run) {
        speed / anim_run.max(0.01)
    } else if f64::from(speed) < f64::from(game_walk) - RUN_SPEED_EPSILON {
        speed / anim_walk.max(0.01)
    } else {
        let span = f64::from(game_run) - f64::from(game_walk);
        let along = ((f64::from(speed) - f64::from(game_walk)) / span) as f32;
        (f64::from(kw) + (f64::from(kr) - f64::from(kw)) * f64::from(along)) as f32
    }
}

/// The movement controller's frame time as a whole number of milliseconds (`CCCreature::UpdateMovement` 0x006BB890: the
/// frame's seconds, all the time since the creature's last passing update, through `_ftol2_sse`, which truncates). Nothing
/// carries the fraction over: a 16.67 ms frame steps 16 ms, one under a millisecond steps 0. `StepLength` 0x00A63100,
/// `UpdateSpeed` 0x00A635D0 and `TurnTowardMovement` 0x00A63B20 all take this integer. The seconds of the frame at the
/// source (the engine's `WorldTimer::Update` 0x00A358F0, a microsecond clock) are fractional, so the loss is real: 4 percent
/// of the speed at 60 Hz, 14 at 144 Hz.
pub fn controller_ms(seconds: f32) -> i32 {
    // 0x006BB890 at 0x006BB8B3: FMUL double [0x00AEBC00] (1000.0) on the float loaded, the product not rounded to a float,
    // then `_ftol2_sse` (0x008E34F0). A float's product by 1000 is exact in a double.
    (f64::from(seconds) * f64::from(crate::ai::ai_slice::MS_PER_SECOND)) as i32
}

/// `MovementController::StepLength` (0x00A63100): the speed (+0xE0) times the frame's whole milliseconds (`FIMUL`) times
/// the double 0.001 at 0x00AE7118 (`ai_slice::SECONDS_PER_MS`, `FMUL double`), all on the x87 stack, rounded to a float once
/// (`FSTP float` at 0x00A63110).
pub fn step_length(speed: f32, ms: i32) -> f32 {
    (f64::from(speed) * f64::from(ms) * SECONDS_PER_MS) as f32
}

/// The seconds of `ms` as the controller takes them: `ms` x 0.001 (the double 0x00AE7118, 0.001f).
pub fn ms_seconds(ms: i32) -> f32 {
    // 0x00A63100 (`StepLength`) and 0x00A635D0 (`UpdateSpeed`) multiply by the double [0x00AE7118] (0.001f).
    (f64::from(ms) * SECONDS_PER_MS) as f32
}

/// The apr_base column `MovementController::GetSpeed` (0x00A63120) reads the speed a mover wants from, chosen by the
/// controller's combat flag (+0xF9, `SetCombatSpeed` 0x00A631D0, set with the combat trees by `CCCreature::SetCombatTrees`
/// 0x006A7F30), its move target (hasMoveTarget +0xF8) and, out of combat, its state (+0xF0: 1 walking, 2 running).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedColumn {
    /// `Game_WalkSpeed`: the combat flag clear and state 1 (`CMP ECX, 1` at 0x00A63153, the hash at 0x00A63158).
    Walk,
    /// `Game_RunSpeed`: the combat flag clear and any other state (the hash at 0x00A6315F), a run's state 2 the one asked.
    Run,
    /// `Game_CbtSpeed`: the combat flag set and no move target (the `SBB` mask 0 at 0x00A63145, the hash added at 0x00A6314C).
    Combat,
    /// `Game_CbtStrFSpeed`: the combat flag set and a move target (the mask's 0xF55474A2 at 0x00A63147 plus 0x0DC3EBB2 at
    /// 0x00A6314C, 0x03186054), whatever the state: a strafe's walk and run go at one speed.
    Strafe,
}

impl SpeedColumn {
    /// The column for a controller whose move `running` (state 2, else 1), with the combat flag `combat_speed` and a move
    /// target or none (`has_move_target`): the combat flag decides first (`CMP byte [ESI+0xF9], 0` at 0x00A6312E), then the
    /// move target in combat (0x00A6313D) or the state out of it (0x00A63153).
    pub fn of(running: bool, combat_speed: bool, has_move_target: bool) -> Self {
        match (combat_speed, has_move_target, running) {
            (true, true, _) => SpeedColumn::Strafe,
            (true, false, _) => SpeedColumn::Combat,
            (false, _, false) => SpeedColumn::Walk,
            (false, _, true) => SpeedColumn::Run,
        }
    }

    /// The table part of `GetSpeed` (0x00A63120) in its moving states: the column's cell of `appearance`'s apr_base row
    /// (the controller's +0xEC, `CRules::GetFloat` 0x00A2CC80 of table 2 at 0x00A6318A, the `PUSH 0x2` at 0x00A63188), or
    /// [`GET_SPEED_PRESET`] where the row or the cell is absent: `GetFloat` then answers false and writes nothing.
    pub fn table_speed(self, tables: &dyn Data, appearance: i32) -> f32 {
        let kept = |cell: Option<f32>| cell.unwrap_or(GET_SPEED_PRESET);
        match self {
            SpeedColumn::Walk => kept(apr_base::game_walk_speed(tables, appearance)),
            SpeedColumn::Run => kept(apr_base::game_run_speed(tables, appearance)),
            SpeedColumn::Combat => kept(apr_base::game_cbt_speed(tables, appearance)),
            // The column's one exe reader is this one, so its declaration holds the preset itself.
            SpeedColumn::Strafe => apr_base::game_cbt_str_f_speed(tables, appearance),
        }
    }
}

/// The speed `GetSpeed` (0x00A63120) holds before its read (`FLD float [0x00AE7308]`, 5.0, stored to its local at
/// 0x00A6312A), which `GetFloat` leaves where the appearance's row lacks the column's cell: such a mover wants 5 m/s.
/// (`LoadAppearance` 0x00A6B2B0 presets the same columns to 1 for the anim controller's own copies,
/// [`load_appearance`](super::load_appearance).)
pub const GET_SPEED_PRESET: f32 = 5.0;

/// `MovementController::GetSpeed` (0x00A63120): the speed `creature`'s controller wants, which `UpdateSpeed`
/// (0x00A635D0, its one caller) writes as the target speed and eases toward. In the moving states (1 and 2, the jump
/// table's entries at 0x00A63174) it is [`SpeedColumn::table_speed`] of the creature's appearance for `column`
/// ([`SpeedColumn::of`] the controller's flags,
/// [`MovementController::speed_column`](super::movement_controller::MovementController::speed_column)) plus the speed
/// offset (+0xDC, the followers' catch-up: `FADD` at 0x00A63195), times the speed multiplier (+0xD4: `FLD` at
/// 0x00A6319D, `FMUL` at 0x00A631A4), the product of the creature's movement rate effects
/// (`CCCreature::SetMovementSpeedMultiplier` 0x006A3700 from `ApplyMovementRate` 0x007A0610 and `RemoveMovementRate`
/// 0x007A0690).
///
/// Its other branches are never reached, so they have no port: states 0, 3 and 4 (the entries at 0x00A63170) want 0 and
/// a state over 4 (`JA` at 0x00A63167) the preset 5, each times the multiplier, but `UpdateSpeed`'s callers,
/// `FollowPath` (0x00A64350, which calls it before its own `SetState(3)`) and `StepPosition` (0x00A63D50), run only in
/// states 1 and 2 (`MovementController::Update` 0x00A644E0 turns in 3 and 4 and does nothing in 0).
pub fn get_speed(world: &World, tables: &dyn Data, creature: u32, column: SpeedColumn) -> f32 {
    // A creature of the world has its appearance row; an id of none has no row, and `GetFloat` leaves the preset.
    let table = world
        .model_state(creature)
        .map_or(GET_SPEED_PRESET, |o| column.table_speed(tables, o.appearance));
    let offset = world.party_state().catch_up.get(&creature).copied().unwrap_or(0.0);
    let multiplier = world
        .creature(creature)
        .and_then(|o| o.speed_multiplier)
        .unwrap_or(SPEED_MULTIPLIER_INITIAL);
    (table + offset) * multiplier
}

/// The movement controller's speed multiplier (+0xD4) before any movement rate effect writes it (movement-sheets: the
/// controller's field starts at 1.0).
pub const SPEED_MULTIPLIER_INITIAL: f32 = 1.0;

/// `MovementController::UpdateSpeed` (0x00A635D0): the speed after a frame of `ms`, toward the speed wanted (`target`,
/// `GetSpeed` 0x00A63120). While the anim controller plays a start clip (its mode 4) it is the target at once. A target
/// at or below the speed is taken at once where `alignment` (the dot of the move direction, +0x80, with the desired facing,
/// +0x90) is under 0 (0x00B190A4): a creature facing against its way of moving stops dead; else the speed goes down by
/// `ms` x 0.001 x 8 (0x00B1B7C8) to no lower than the target. A target above it is climbed to by the same step. The drive
/// and the path follower both set the move direction and the desired facing to one vector, so for them the alignment is 1
/// and the rule never fires; only a move target (strafing) or a facing set apart gives a negative one.
pub fn update_speed(speed: f32, target: f32, ms: i32, start_clip: bool, alignment: f32) -> f32 {
    if start_clip {
        return target;
    }
    // 0x00A635D8: `ms` x [0x00AE7118] (0.001), stored as a float (0x00A635DE), then x [0x00B1B7C8] (8.0, `ACCELERATION`),
    // which is exact. The sum and difference with a float speed round to the same float in f32 as in the FPU's wider
    // registers, and the comparisons below give the same choice either side of that rounding.
    let step = ms_seconds(ms) * ACCELERATION;
    // The comparisons follow the flags the exe tests, so an unordered one (a NaN) goes where the exe sends it: the speed not
    // under the target takes the alignment branch (0x00A63611), and a step is kept unless it passes the target (0x00A6362A,
    // 0x00A6369A).
    if speed.partial_cmp(&target) != Some(Ordering::Less) {
        if alignment < 0.0 {
            return target;
        }
        let lowered = speed - step;
        if lowered < target { target } else { lowered }
    } else {
        let raised = step + speed;
        if raised > target { target } else { raised }
    }
}

/// How far under the run speed a speed still counts as a run: the double 1e-6 at 0x00AE09B0, which `IsRunSpeed` subtracts
/// at 0x00A69C79 (`FSUB double`).
pub const RUN_SPEED_EPSILON: f64 = 1e-6;

/// `MovementAnimController::IsRunSpeed` (0x00A69C70): a speed above the appearance's run speed (+0x34) less
/// [`RUN_SPEED_EPSILON`]. The lean's gate (`ComputeRunLean` 0x00A6A9A0) and the start and stop choice take it of the
/// animation's speed. The difference is taken in the FPU's register and not stored (the `FSUB double` at 0x00A69C79), so
/// it is taken here as a double; what that gives a run speed of 32 or more, whose float step is wider than the epsilon,
/// rests on the FPU's width and is pinned by no test. The test is `FCOMPP`,
/// `TEST AH, 5`, `JNP` (0x00A69C7F-0x00A69C88): true only where the difference is less than the speed, so a NaN is not a run.
pub fn is_run_speed(speed: f32, run_speed: f32) -> bool {
    f64::from(speed) > f64::from(run_speed) - RUN_SPEED_EPSILON
}

/// How much of the slope against a run comes off its step: the double at 0x00B596D8 `SlopeFactor` multiplies by (0x00A6349E).
pub const SLOPE_CUT: f64 = 0.65;

/// The factor `MovementController::SlopeFactor` (0x00A63450) finds in state 2 out of combat (0x00A63472..0x00A634E7;
/// the controller's own part is
/// [`MovementController::slope_factor`](super::movement_controller::MovementController::slope_factor)): `d = -(normal .
/// heading) * 0.65` ([`SLOPE_CUT`]), none cut where `d` is not above 0 (level ground, downhill, a NaN: `TEST AH,0x41`
/// at 0x00A634B4), else `1 - d`, and 0 where that is not above 0 (0x00A634C6). The heading is taken as given, not
/// normalised: `FollowPath` (0x00A64350) passes the creature's forward vector (+0x130, the input's +0x10),
/// `StepPosition` (0x00A63D50) the desired direction (+0x80). The normal is the creature's cached ground
/// (`RefreshGroundCache` 0x006954C0, +0x1B0, the controller's +0xB0). Running straight up a slope of 30 degrees takes
/// 0.675 of the step.
pub fn slope_factor(normal: Vec3, heading: Vec3) -> f32 {
    // y, then x, then z, in the FPU (0x00A63476..0x00A63492), stored as a float (0x00A63494); the products of floats are exact
    // in f64.
    let (n, h) = (normal, heading);
    let dot =
        (f64::from(n.y) * f64::from(h.y) + f64::from(n.x) * f64::from(h.x) + f64::from(n.z) * f64::from(h.z)) as f32;
    // Negated and times the double, stored as a float (0x00A634A4).
    let d = (-f64::from(dot) * SLOPE_CUT) as f32;
    if d.partial_cmp(&0.0) != Some(Ordering::Greater) {
        return 1.0;
    }
    let cut = 1.0 - d;
    if cut > 0.0 { cut } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `IsRunSpeed` (0x00A69C79-0x00A69C88): a speed above the run speed less [`RUN_SPEED_EPSILON`] is a run, so the run
    /// speed itself and a speed within the epsilon under it count.
    #[test]
    fn is_run_speed_0x00a69c70_is_true_above_the_run_speed_less_the_epsilon() {
        assert!(is_run_speed(3.5, 3.5));
        assert!(is_run_speed(4.0, 3.5));
        assert!(
            is_run_speed(1.0 - 2e-7, 1.0),
            "within the epsilon under the run speed it is a run"
        );
    }

    /// `IsRunSpeed` (0x00A69C85-0x00A69C8A): at or under the run speed less [`RUN_SPEED_EPSILON`] is not a run, so the
    /// slope's cut speed is not a run's.
    #[test]
    fn is_run_speed_0x00a69c70_is_false_at_or_under_the_run_speed_less_the_epsilon() {
        assert!(!is_run_speed(1.0 - 2e-6, 1.0));
        assert!(!is_run_speed(0.0, 1.0));
        assert!(!is_run_speed(1.0, 2.0));
        assert!(!is_run_speed(3.4, 3.5));
        assert!(!is_run_speed(3.5 * 0.675, 3.5));
    }

    /// `IsRunSpeed` (0x00A69C70-0x00A69C8C) reads the speed passed and the run speed (+0x34) and stores nothing: the same
    /// speed is a run or not by the run speed alone, and asking again answers the same.
    #[test]
    fn is_run_speed_0x00a69c70_answers_from_the_speed_and_the_run_speed_alone() {
        assert!(is_run_speed(3.0, 2.5));
        assert!(!is_run_speed(3.0, 3.5));
        assert!(is_run_speed(3.0, 2.5));
        assert!(!is_run_speed(2.0, 2.5));
    }

    /// `IsRunSpeed` (0x00A69C88): an unordered compare sets C0 and C2, so a NaN on either side is not a run.
    #[test]
    fn is_run_speed_0x00a69c70_is_false_for_a_nan() {
        assert!(!is_run_speed(f32::NAN, 3.5));
        assert!(!is_run_speed(3.5, f32::NAN));
        assert!(!is_run_speed(f32::NAN, f32::NAN));
    }

    /// The walk and run cycles' rate: below, between and above the two speeds.
    #[test]
    fn the_move_rate_follows_the_cycles() {
        let (walk, run) = ((1.5, 1.5), (3.5, 3.0));
        assert!((move_rate(0.75, walk, run) - 0.5).abs() < 1e-6);
        assert!((move_rate(1.5, walk, run) - 1.0).abs() < 1e-6);
        assert!((move_rate(3.5, walk, run) - 3.5 / 3.0).abs() < 1e-6);
        assert!((move_rate(7.0, walk, run) - 7.0 / 3.0).abs() < 1e-6);
    }

    /// `ComputePlayRate` 0x00A6AA70 from `UpdatePlayRate` 0x00A6B5D0, 0x00A6AB07..0x00A6AB1A: above the run speed less the
    /// double 1e-6 (0x00AE09B0, subtracted in the FPU's register) the run's rate. Two floats under 4.5 is above 4.499999 as a
    /// double, though not above the float that difference rounds to.
    #[test]
    fn update_play_rate_0x00a6b5d0_above_the_run_speed_less_the_epsilon_takes_the_runs_rate() {
        let (walk, run) = ((1.5, 1.5), (4.5, 3.0));
        assert_eq!(move_rate(6.0, walk, run), 2.0);
        assert_eq!(move_rate(4.5, walk, run), 1.5);
        let near = f32::from_bits(4.5f32.to_bits() - 2);
        assert!(f64::from(near) > 4.5 - RUN_SPEED_EPSILON);
        assert_eq!(move_rate(near, walk, run), near / 3.0);
    }

    /// 0x00A6AB45..0x00A6AB58: under the walk speed less the epsilon the walk's rate, speed / Anim_WalkSpeed.
    #[test]
    fn update_play_rate_0x00a6b5d0_under_the_walk_speed_takes_the_walks_rate() {
        let (walk, run) = ((2.0, 4.0), (6.0, 3.0));
        assert_eq!(move_rate(1.0, walk, run), 0.25);
        assert_eq!(move_rate(0.0, walk, run), 0.0);
        assert_eq!(move_rate(1.9, walk, run), 1.9 / 4.0);
    }

    /// 0x00A6AB75..0x00A6ABA9: at the walk speed or between, the line from walk / Anim_WalkSpeed to run / Anim_RunSpeed, the
    /// speed's fraction of the span taken first and stored as a float (0x00A6AB9F), then times the stored rates' difference
    /// and added to the walk's rate, neither stored until the answer is (0x00A6ABAB).
    #[test]
    fn update_play_rate_0x00a6b5d0_between_takes_the_line_fraction_first() {
        let (walk, run) = ((1.7f32, 1.3f32), (5.9f32, 3.7f32));
        let (kw, kr) = (1.7f32 / 1.3, 5.9f32 / 3.7);
        assert_eq!(move_rate(1.7, walk, run), kw);
        let span = f64::from(5.9f32) - f64::from(1.7f32);
        for speed in [2.3f32, 3.1, 4.4, 5.8] {
            let along = ((f64::from(speed) - f64::from(1.7f32)) / span) as f32;
            let rate = (f64::from(kw) + (f64::from(kr) - f64::from(kw)) * f64::from(along)) as f32;
            assert_eq!(move_rate(speed, walk, run), rate, "{speed}");
            assert!(kw < rate && rate < kr, "{speed}");
        }
        // Halfway along a line whose values are exact: rates 1 and 2, the rate 1.5.
        assert_eq!(move_rate(3.0, (2.0, 2.0), (4.0, 2.0)), 1.5);
    }

    /// 0x00A6AAF6..0x00A6AB01: walk and run speeds within [`PLAY_RATE_SPAN_EPSILON`] (float 0x00B59AB8) of each other take the
    /// run's rate whatever the speed, a speed under the walk's too.
    #[test]
    fn update_play_rate_0x00a6b5d0_equal_speeds_take_the_runs_rate() {
        assert_eq!(PLAY_RATE_SPAN_EPSILON, 1e-6);
        let walk_speed = 3.0f32;
        let run_speed = f32::from_bits(walk_speed.to_bits() + 1);
        assert!(run_speed - walk_speed <= PLAY_RATE_SPAN_EPSILON);
        let (walk, run) = ((walk_speed, 1.0), (run_speed, 2.0));
        assert_eq!(move_rate(1.0, walk, run), 0.5);
        assert_eq!(move_rate(3.0, walk, run), 1.5);
        assert_eq!(move_rate(8.0, walk, run), 4.0);
    }

    /// 0x00A6AA73..0x00A6AA98: in combat with no strafe both pairs are the combat speed (+0x38) and Anim_CbtSpeed (+0x2C), so
    /// the rate is speed / Anim_CbtSpeed at any speed.
    #[test]
    fn update_play_rate_0x00a6b5d0_in_combat_is_speed_over_the_combat_clip_speed() {
        let combat = (5.0, 4.0);
        for speed in [0.0f32, 1.0, 5.0, 9.0] {
            assert_eq!(move_rate(speed, combat, combat), speed / 4.0);
        }
    }

    /// 0x00A6AA79..0x00A6AA7F: strafing (+0x6F) the leaves play at the input's speed / Anim_CbtStrFSpeed (+0x28), the pair's
    /// game speed playing no part.
    #[test]
    fn update_play_rate_0x00a6b5d0_strafing_is_speed_over_the_strafe_clip_speed() {
        for game_speed in [2.0f32, 3.5] {
            let strafe = (game_speed, 2.5);
            assert_eq!(move_rate(1.25, strafe, strafe), 0.5);
            assert_eq!(move_rate(5.0, strafe, strafe), 2.0);
        }
    }
}
