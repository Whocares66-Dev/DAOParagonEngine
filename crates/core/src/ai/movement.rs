//! Movement's rules as plain data (issue #392): what the exe's movement controller, move update and root motion decide, with
//! positions as arrays (x, y, z in the game's own space, z up) and no engine, physics or clock in them. The app crate
//! (`paragon`, movement/walk.rs, scripting/approach.rs, creature/root_motion.rs) reads its components, calls these and writes
//! the answer back; what comes from PhysX or the walk grid (a sweep's hit, a path) comes in as values it fills.

use crate::math::Quat;
use crate::math::Vec2;
use crate::math::Vec3;
pub mod controller;
pub mod motion;
pub mod movement_controller;
pub mod path_search;
pub mod root_motion;
pub mod transition;
pub mod walkgrid;
pub mod walksmooth;

use crate::ai::ai_slice::SECONDS_PER_MS;
use crate::animation::clip_set::WeightTween;
use crate::scripting::functions::Functions;
use crate::world::ObjectType;
use std::cmp::Ordering;
use std::collections::HashMap;

/// How fast a mover's speed eases toward the speed it wants, metres a second a second (0x00A635D0:
/// the frame's milliseconds times 0.001 times 8, up or down).
pub const ACCELERATION: f32 = 8.0;

/// A mover's speed after a frame of `dt` seconds (`UpdateSpeed` 0x00A635D0): toward the speed it wants by at most
/// [`ACCELERATION`] x `dt`, never past it. The set-off of a run with no start clip (a fight, or a row with no node) is this
/// alone: 0 to a human's run speed in about 0.44 s; a start clip's, which the rule below skips, is its root motion's.
pub fn eased_speed(speed: f32, pace: f32, dt: f32) -> f32 {
    let change = ACCELERATION * dt;
    speed + (pace - speed).clamp(-change, change)
}

/// How near the run speed the walk speed may be for `ComputePlayRate` (0x00A6AA70) to take the two as one, the run's rate
/// alone: the float 1e-6 at 0x00B59AB8, compared with |run - walk| at 0x00A6AAF6.
pub const PLAY_RATE_SPAN_EPSILON: f32 = 1e-6;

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

/// What a frame of `MovementController::StepPosition` (0x00A63D50) did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SteppedPosition {
    /// The frame's target (the frame's position, written back at 0x00A63DD1).
    pub position: Vec2,
    /// The desired facing `SetDesiredFacing` (0x00A638B0, [`desired_facing_along`]) keeps (+0x90) of the direction to the
    /// move target, zero where it keeps none; none where the controller has no move target (+0xF8 clear, 0x00A63DDB) and the
    /// desired facing is left.
    pub desired_facing: Option<Vec2>,
}

/// `MovementController::StepPosition` (0x00A63D50), a frame of a driven controller: the position moves along the move
/// direction (+0x80, `direction`) by `step`, `SlopeFactor`'s (0x00A63450) answer for `StepLength` (0x00A63100) of the speed
/// `UpdateSpeed` (0x00A635D0) has just set: each lane the factor times the direction rounded to a float (`FSTP float` at
/// 0x00A63DB5..0x00A63DC5), then added as floats (`ADDPS` at 0x00A63DCE). No waypoint is reached. With a move target
/// (+0xF8), `DirectionToTarget` (0x00A63770) from the position just stepped to, which `target_direction` answers, is given
/// to `SetDesiredFacing` (0x00A638B0): its standing turn comes only from state 0, never a stepping controller's, so only
/// the desired facing it keeps comes of it.
///
/// Left to the caller: `UpdateSpeed` (0x00A63D75), `StepLength` (0x00A63D80) and `SlopeFactor` (0x00A63D9D), whose answer
/// is `step`; the ground normal copied to +0xB0 (0x00A63D96) for `SlopeFactor`; and `TurnTowardMovement` (0x00A63DF7), run
/// after it whatever happened.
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
    (ms as f64 * 0.001_f32 as f64) as f32
}

/// A clip's root motion step in whole milliseconds (`RootMotion::Update` 0x00A65ED0 at its entry: `ftol(ms x [+0x30] x [+0x6C])`
/// of the integer `ms` `ApplyRootMotion` (0x006A3150, `ftol(dt x 1000)`) gave it, the play rate and the second rate `rate`
/// is the product of). Under 1 the update does nothing; the clip's time (+0x3C, an integer) goes on by this.
pub fn root_step_ms(ms: i32, rate: f32) -> i32 {
    (ms as f32 * rate) as i32
}

/// What one `RootMotion::Update` (0x00A65ED0) takes of its integer `ms`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RootUpdate {
    /// The clip's time goes on by this: `ftol(ms x rate)` ([`root_step_ms`], 0x00A65F0F).
    pub step_ms: i32,
    /// The numerator of the lerps' share (`FIDIV` at 0x00A65F4C): the `ms` as given, which the x87 stack still holds after the
    /// `ftol` took the scaled step off its top (0x00A65EF0 `FLD ST0`, 0x00A65EF8 `FMULP`, 0x00A65F0D `FXCH`, 0x00A65F0F), not the
    /// step: a rate under or over 1 does not change how fast a placement is eased to its target.
    pub lerp_ms: i32,
}

/// The update's step and the lerps' ms, or none for a step under 1, which returns at once (0x00A65F16).
pub fn root_motion_update(ms: i32, rate: f32) -> Option<RootUpdate> {
    let step_ms = root_step_ms(ms, rate);
    (step_ms >= 1).then_some(RootUpdate { step_ms, lerp_ms: ms })
}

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

/// The step length a frame's blend counts in (`AdvanceAlongPath` 0x00A63F40, the double at 0x00AF70B8, divided into the step
/// at 0x00A63FDA).
pub const BLEND_STEP: f64 = 0.075;

/// What is kept of the last heading per [`BLEND_STEP`] of the step (`AdvanceAlongPath` 0x00A63F40, the float at 0x00AF91D0,
/// raised to the count by `std::_Pow_int<float>` at 0x00A6400B).
pub const BLEND_KEEP: f32 = 0.9;

/// The weight of a frame's new heading in the follower's move direction (`AdvanceAlongPath` 0x00A63F40):
/// `1 - 0.9^ceil(step / 0.075)` ([`BLEND_KEEP`], [`BLEND_STEP`]; `s_blendAdvanceStep`, 1, switches it on, else 1). The
/// quotient is the float step over the double, rounded to a float (0x00A63FE0), then `ceil` and `_ftol2_sse`'s truncation;
/// `_Pow_int` squares and multiplies in floats as `powi` does. The heading of a path is a moving average of the directions to
/// its waypoints with a time constant of a few frames.
pub fn heading_blend(step: f32) -> f32 {
    let n = ((f64::from(step) / BLEND_STEP) as f32).ceil() as i32;
    1.0 - BLEND_KEEP.powi(n)
}

/// How near a waypoint that is not the last the follower looks past it, at the next one (`AdvanceAlongPath` 0x00A63F40 tests
/// the distance against [0x00AE7104], 0.5).
pub const LOOK_PAST: f32 = 0.5;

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

/// apr_base's `MovementTree` column, as `LoadAppearance` gives its hash to `CRules::GetString` (`PUSH` at 0x00A6B394).
pub const MOVEMENT_TREE_COLUMN: u32 = 0xEB48_D02A;
/// apr_base's `CombatMoveTree` column (`PUSH` at 0x00A6B3B0).
pub const COMBAT_MOVE_TREE_COLUMN: u32 = 0x75F4_92EC;
/// apr_base's `Anim_WalkSpeed` column, read into +0x20 (`PUSH` at 0x00A6B533).
pub const ANIM_WALK_SPEED_COLUMN: u32 = 0xCD9C_C343;
/// apr_base's `Anim_RunSpeed` column, read into +0x24 (`PUSH` at 0x00A6B554).
pub const ANIM_RUN_SPEED_COLUMN: u32 = 0xBD6D_4446;
/// apr_base's `Anim_CbtStrFSpeed` column, read into +0x28 (`PUSH` at 0x00A6B4F6).
pub const ANIM_STRAFE_SPEED_COLUMN: u32 = 0x7FB8_C4E9;
/// apr_base's `Anim_CbtSpeed` column, read into +0x2C (`PUSH` at 0x00A6B521).
pub const ANIM_COMBAT_SPEED_COLUMN: u32 = 0x1072_7878;
/// apr_base's `Game_WalkSpeed` column, read into +0x30 (`PUSH` at 0x00A6B56F; `GetSpeed` 0x00A63120 takes the same hash for
/// a walk, 0x00A63158).
pub const GAME_WALK_SPEED_COLUMN: u32 = 0x958F_23C8;
/// apr_base's `Game_RunSpeed` column, read into +0x34 (`PUSH` at 0x00A6B584; `GetSpeed`'s for a run, 0x00A6315F).
pub const GAME_RUN_SPEED_COLUMN: u32 = 0xA0DC_D78C;
/// apr_base's `Game_CbtSpeed` column, read into +0x38 (`PUSH` at 0x00A6B5A5; `GetSpeed`'s in combat with no move target,
/// 0x00A6314C).
pub const GAME_COMBAT_SPEED_COLUMN: u32 = 0x0DC3_EBB2;

/// What a female's tree is named past its stem where the install has it (the wide strings at 0x00B0F400, `_fem.anb`, and
/// 0x00B59AD4, `_fem`).
const FEMALE_TREE_SUFFIX: &str = "_fem";
/// A blend tree's extension, the four characters `LoadAppearance` cuts off each name (`resize(length - 4)`, 0x00A6B3D7 and
/// 0x00A6B3EC).
const TREE_EXTENSION: &str = ".anb";
/// The gender whose trees are the `_fem` ones (`CMP byte ptr [ESP + 0x60], 0x2` at 0x00A6B403).
const FEMALE: i32 = 2;

/// What `MovementAnimController::LoadAppearance` (0x00A6B2B0) keeps of an appearance's apr_base row: its two movement trees
/// and its seven speeds.
#[derive(Clone, Debug, PartialEq)]
pub struct AppearanceMovement {
    /// The exploring movement tree (+0x140): the `MovementTree` cell less its extension, with `_fem` for a female whose
    /// install has that tree. Empty where the row has none.
    pub movement_tree: String,
    /// The combat movement tree (+0x15C), the `CombatMoveTree` cell the same way: the one `SetCombat` (0x00A6BE40) swaps in
    /// and the strafe leaves are of.
    pub combat_move_tree: String,
    /// The speed the walk cycle covers at its own rate (+0x20, `Anim_WalkSpeed`; `ComputePlayRate` 0x00A6AA70 out of combat,
    /// 0x00A6AAA2).
    pub anim_walk_speed: f32,
    /// The speed the run cycle covers (+0x24, `Anim_RunSpeed`; 0x00A6AAA9).
    pub anim_run_speed: f32,
    /// The speed the strafe leaves cover (+0x28, `Anim_CbtStrFSpeed`; `ComputePlayRate` in combat with the strafe byte
    /// +0x6F set, 0x00A6AA7F).
    pub anim_strafe_speed: f32,
    /// The speed the combat move covers (+0x2C, `Anim_CbtSpeed`; in combat with the strafe byte clear, 0x00A6AA84).
    pub anim_combat_speed: f32,
    /// The walk speed (+0x30, `Game_WalkSpeed`).
    pub walk_speed: f32,
    /// The run speed (+0x34, `Game_RunSpeed`; [`is_run_speed`]).
    pub run_speed: f32,
    /// The combat speed (+0x38, `Game_CbtSpeed`).
    pub combat_speed: f32,
}

impl AppearanceMovement {
    /// The combat movement tree's file (the name with the extension `LoadAppearance` cut off), none where the row has no
    /// such tree.
    pub fn combat_move_tree_file(&self) -> Option<String> {
        (!self.combat_move_tree.is_empty()).then(|| format!("{}{TREE_EXTENSION}", self.combat_move_tree))
    }
}

/// `MovementAnimController::LoadAppearance` (0x00A6B2B0): the movement trees and speeds of the apr_base row `appearance`
/// (table 2) for a creature of `gender`, read by the columns' hashes as the exe gives them to `CRules`.
/// - The trees: `MovementTree` into +0x140, then, only where that was found, `CombatMoveTree` into +0x15C (0x00A6B3A3 skips
///   the second read). Each name that is not empty loses its last four characters, the extension (0x00A6B3D7, 0x00A6B3EC),
///   whether or not both were found. Where both were found and the gender is 2, each takes `_fem` where the install has
///   `<name>_fem.anb` (`ECResMan::ResMan::HasResource` 0x004C5E40, `has_resource`), one tree apart from the other.
/// - The speeds: all seven start at 1 (`FLD1` at 0x00A6B4C6, copied to +0x20..+0x38 by the `MOVSD.REP` at 0x00A6B4FB) and
///   each is then read from its column (`CRules::GetFloat` 0x00A2CC80); a cell the table lacks leaves the 1. Nothing is
///   tested of the value read: a zero or a negative cell is kept.
///
/// Left to the caller, or not Paragon's:
/// - The head's test (0x00A6B2DE): the row already loaded does nothing. This reads the same row to the same answer, so a
///   caller that loads again loses nothing but the combat byte's clear (+0x6C, 0x00A6B502), which Paragon's figure starts
///   with (its exploring stance).
/// - The lean and incline controllers (+0x14, +0x18) deleted and, where the row is in the table (`CRules::FindRow`
///   0x00A2CD40), made anew (`LeanController` 0x00A6DE80, `InclineController` 0x00A6DD60): the walker's lean is the
///   controller's own field, reset where a figure is built again.
/// - The movement tree's own weight sent to 0 at 4 a second (slot +0x88 of the model's animation at +0x10, with the current
///   tree's name +0x178; `ActivateTree` 0x00A69CC0 is the same slot with weight 1): Paragon keeps no weight of the tree
///   itself, only its leaves' ([`movement_controller::MovementController::weights`]).
/// - A row loaded over another whose tree column is not found keeps the earlier row's name, cut by four characters again:
///   here a column not found is an empty name, the first load's.
pub fn load_appearance(
    data: &dyn crate::world::game::Data,
    appearance: i32,
    gender: i32,
    has_resource: &dyn Fn(&str) -> bool,
) -> AppearanceMovement {
    let table = crate::TABLE_APPEARANCE;
    let tree = |column: u32| data.m2da_string_hashed(table, column as i32, appearance);
    let movement = tree(MOVEMENT_TREE_COLUMN);
    let combat = movement.as_ref().and_then(|_| tree(COMBAT_MOVE_TREE_COLUMN));
    let both = combat.is_some();
    let named = |cell: Option<String>| {
        let cell = cell.unwrap_or_default();
        let kept = cell.chars().count().saturating_sub(TREE_EXTENSION.len());
        let mut name: String = cell.chars().take(kept).collect();
        if both && gender == FEMALE && has_resource(&format!("{name}{FEMALE_TREE_SUFFIX}{TREE_EXTENSION}")) {
            name.push_str(FEMALE_TREE_SUFFIX);
        }
        name
    };
    let speed = |column: u32| data.m2da_float_hashed(table, column as i32, appearance).unwrap_or(1.0);
    AppearanceMovement {
        movement_tree: named(movement),
        combat_move_tree: named(combat),
        anim_walk_speed: speed(ANIM_WALK_SPEED_COLUMN),
        anim_run_speed: speed(ANIM_RUN_SPEED_COLUMN),
        anim_strafe_speed: speed(ANIM_STRAFE_SPEED_COLUMN),
        anim_combat_speed: speed(ANIM_COMBAT_SPEED_COLUMN),
        walk_speed: speed(GAME_WALK_SPEED_COLUMN),
        run_speed: speed(GAME_RUN_SPEED_COLUMN),
        combat_speed: speed(GAME_COMBAT_SPEED_COLUMN),
    }
}

/// The walker's next waypoint once a search under way has grown its path (RequestPath 0x0073EA80 answering 2, 3 or 7 to the
/// move update 0x007A9130, which then goes on at 0x007A935F with `MovementPath::NextWaypoint` 0x00A625E0 as it stands). The
/// driver writes the path in place (the legs append, the passes rewrite from the follower's index on: `Smoother::follow`, W.44),
/// and nothing in RequestPath or the move update sets the path's index (+0x88), so the walker keeps heading for the waypoint
/// index it had. Only `AdvanceWaypoint` (0x00A63E10) moves it. Clamped to the path, which still holds its start at 0.
pub fn grown_path_next(next: usize, len: usize) -> usize {
    next.clamp(1, len.saturating_sub(1).max(1))
}

/// `MovementController::AdvanceWaypoint` (0x00A63E10): the index the path's next waypoint moves to when the path has `len`
/// points, none when it is refused. It advances only while the index is under the count less one (`JGE` at 0x00A63E4A), so
/// the index never passes the last waypoint, and a path with no points (0x00A63E3E `JLE`) refuses.
pub fn advance_waypoint(next: usize, len: usize) -> Option<usize> {
    (len > 0 && next + 1 < len).then_some(next + 1)
}

/// What a frame of the path follower did (`MovementController::AdvanceAlongPath` 0x00A63F40, from `FollowPath` 0x00A64350,
/// which `MoveUpdate` 0x007A9130 calls with the creature's position before `SetPosition` moves it there by its controller).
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

/// The direction the follower aims in before it is blended and the position it steps to: from `here`, with `path` the
/// waypoints (the creature's start is the first, so `next` is 1 when it sets out) and `step` the frame's distance.
/// - A waypoint no farther than the step is the target and passed at once, whatever the controller then does with the
///   step; the aim is at the waypoint after it (the last one stays the last). So a waypoint the controller holds a few
///   centimetres short of (a wall's skin at a corner) is left behind and the next frame aims at the one after.
/// - A farther one is stepped toward. Within [`LOOK_PAST`] of it, if it is not the last, the aim is at the one after it.
/// - At the last waypoint under the path's stop radius (`MovementPath` +0x90; the test is `radius <= distance` for the
///   normal step) the waypoint is taken as reached at once, the creature set on it, the path done, the aim unchanged. No
///   writer of the field was found (MovementPath::Reset 0x00A62890, the constructor 0x00A62B20, `SetStart`, `SetGoal`,
///   `RequestPath` 0x0073EA80, `MoveUpdate` 0x007A9130, `ChooseAwayGoal`, `ApproachMelee`, the controller's constructor
///   0x00A632D0), and the 0xA0-byte object is `operator new`'d without a clear, so the callers pass 0: the first branch,
///   always.
///
/// - A waypoint farther than the step but at no distance (a step below 0) is neither stepped toward nor passed: the creature
///   stays and the aim is `previous` (0x00A641FB, `0 < distance` failing, to 0x00A642D9).
/// - `next` past the last waypoint steps nothing and aims at `previous`; the path is done only at exactly one past it
///   (0x00A63F99: `NextWaypoint == count`), or when it has no points (0x00A63F84).
///
/// The distance is the squared ground length rounded to a float and its root (0x00A640B9 to 0x00A640F9), and every
/// direction `Vector3::Normalized` (0x00451A30): (1, 0) for one too short ([`crate::math::NO_DIRECTION_SQUARED`]). Distances
/// and the aims past a waypoint are across the ground: the exe's aims are three-dimensional with the path's points on the
/// creature's ground, which Paragon's grid heights are not.
pub fn aim_along_path(here: Vec2, path: &[Vec2], next: usize, stop_radius: f32, step: f32, previous: Vec2) -> Advance {
    let n = path.len();
    if n == 0 || next >= n {
        return Advance {
            position: here,
            direction: previous,
            passed: false,
            done: n == 0 || next == n,
        };
    }
    let wp = path[next];
    let to = wp - here;
    let squared = f64::from(to.x) * f64::from(to.x) + f64::from(to.y) * f64::from(to.y);
    let distance = (squared as f32).sqrt();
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
            direction: toward(path[advanced.unwrap_or(next)]),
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
    let aim = if distance < LOOK_PAST && !last {
        path[next + 1]
    } else {
        wp
    };
    Advance {
        position,
        direction: toward(aim),
        passed: false,
        done: false,
    }
}

/// [`aim_along_path`] with its heading blended into the controller's last one (`previous`, +0x7C): the move direction is
/// `normalize((1 - a) previous + a aim)` for `a` = [`heading_blend`] of the step, or 1 on the first call of a path
/// (`fresh`: `NextWaypoint` 0 with the flag at +8 clear, which skips the start point and takes the aim whole). On that first
/// call the aim `aim_along_path` keeps where it neither steps nor looks on (the stop radius, a step below 0) is not
/// `previous` but `Normalized(waypoint - previous)` (0x00A64064..0x00A6409E: the controller's direction taken from the
/// waypoint as though it were a position). A path with no points writes no direction (0x00A63F84 returns before the blend):
/// `previous` comes back as it is.
pub fn advance_along_path(
    here: Vec2,
    path: &[Vec2],
    next: usize,
    stop_radius: f32,
    step: f32,
    previous: Vec2,
    fresh: bool,
) -> Advance {
    let fresh_point = path.get(next).filter(|_| fresh);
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

/// The tolerance the stop's band adds to the stop clip's travel left: the double at 0x00AE09B0, added at 0x00A643D5.
pub const STOP_BAND_EPSILON: f64 = 1e-6;

/// What a frame of `MovementController::FollowPath` (0x00A64350) is given: the controller's values, and its anim
/// controller's, as they stand where the function reads them.
#[derive(Clone, Copy, Debug)]
pub struct FollowPathInput<'a> {
    /// `DistanceToEnd` (0x00A63E80), which the function keeps at +0xE8 (0x00A64373).
    pub remaining: f32,
    /// `MovementAnimController::StopTriggerGuard` (0x00A6ACF0); none where the controller has no anim controller (+0x74
    /// clear, 0x00A6436B).
    pub guard: Option<f32>,
    /// `StopClipTravelLeft` (0x00A636B0) as it stands before `UpdateSpeed` (0x00A635D0) runs, so of the speed the last frame
    /// left; counted only where the guard is under the distance left.
    pub travel_left: f32,
    /// The creature's position (the controller input's +0).
    pub here: Vec2,
    /// The path's points over the ground, as [`advance_along_path`] takes them.
    pub path: &'a [Vec2],
    /// The path's next waypoint.
    pub next: usize,
    /// The path's stop radius (+0x90).
    pub stop_radius: f32,
    /// `StepLength` (0x00A63100, [`step_length`]) of the speed `UpdateSpeed` has just set.
    pub step: f32,
    /// The factor `SlopeFactor` (0x00A63450, [`slope_factor`]) finds while the controller is in state 2 out of combat, 1
    /// otherwise.
    pub slope: f32,
    /// The move direction (+0x80) the follower blends its aim into.
    pub previous: Vec2,
    /// The path is new to the follower ([`advance_along_path`]).
    pub fresh: bool,
    /// `DirectionToTarget` (0x00A63770) where the controller has a move target (+0xF8).
    pub target_direction: Option<Vec3>,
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
    /// The desired facing `SetDesiredFacing` (0x00A638B0, [`desired_facing_along`]) keeps (+0x90) of the direction to the
    /// move target where the controller has one, else of the follower's direction: zero where it keeps none.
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
    /// The step; none where the distance left is not above 0 (0x00A643F8): nothing moves, the move direction, the desired
    /// facing and the slope factor stay, and the path stays new to the follower.
    pub step: Option<Followed>,
}

/// `MovementController::FollowPath` (0x00A64350), a frame of a controller that follows a path:
/// - the stop clip's travel left is counted only with an anim controller whose `StopTriggerGuard` is under the distance
///   left (0x00A6438D: a guard equal, over or NaN counts none), else it is 0; the controller stops (state 3) where the
///   distance left is under that travel plus [`STOP_BAND_EPSILON`] (0x00A643D5..0x00A643E6), and the frame goes on;
/// - only with a distance left above 0 (0x00A643EB..0x00A643F8: not 0, not NaN) does it step: `AdvanceAlongPath`
///   (0x00A63F40) by the step times the slope factor, which `SlopeFactor` (0x00A63450) finds only in state 2, so it is 1
///   on the frame the band has just stopped the controller (0x00A6345F); the position is the frame's target; the move
///   direction is the follower's direction normalised again (0x00A64479); the desired facing is `SetDesiredFacing`'s of
///   the direction to the move target, or of the follower's direction (0x00A6448B..0x00A644AF); and a path the follower
///   answers done stops the controller too (0x00A644B4).
///
/// Left to the caller: `UpdateSpeed` (0x00A643B7) and `StepLength` (0x00A643C2), whose result is `step`; the ground normal
/// copied to +0xB0 (0x00A6442F) for `SlopeFactor`, whose factor is `slope`; what `SetState(3)` does (0x00A63800);
/// `SetDesiredFacing`'s state 4, which it enters only from state 0, never a follower's; and `TurnTowardMovement`
/// (0x00A644C4), run after it whatever happened. The follower's output is the stack copy of the input's facing
/// (0x00A64453), which a path with no points would leave as the move direction: such a path has no distance left, so
/// it does not step.
pub fn follow_path(input: FollowPathInput<'_>) -> FollowPath {
    let remaining = input.remaining;
    let counted = match input.guard {
        Some(guard) if guard < remaining => input.travel_left,
        _ => 0.0,
    };
    let banded = f64::from(remaining) < f64::from(counted) + STOP_BAND_EPSILON;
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
        desired_facing_along(input.target_direction.unwrap_or(Vec3::new(dx, dy, 0.0))).unwrap_or(Vec3::ZERO);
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

/// How fast a movement tree node's weight goes to the one set, per second (`MovementAnimController` +0x50, 4.0 at 0x00ADEF1C once
/// any mode has been entered: the `blend` of every `SetNodeWeight(name, weight, blend, 0)` of `UpdateMotionWeights` 0x00A6B7A0 and
/// `SetRunLeanWeights` 0x00A69BD0). The tree's tween (`ModelAnimationTree` 0x00815130, DAOLib dev/ANIMATION.md, "The weight tween")
/// is linear from the value now to the target at `blend / |target - value|` a second, begun afresh by each call; and the movement
/// controller calls it each frame, so a weight moves toward its target by at most 4 a second.
pub const WEIGHT_RATE: f32 = 4.0;

/// The movement tree's four weights the controller sets (`UpdateMotionWeights`): the run's share of the walk and run cycles
/// (`paramRun`; `paramWalk` is the rest), and the lean group's `runf` (`straight`), `runleanl` and `runleanr`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveWeights {
    pub run: f32,
    pub straight: f32,
    pub left: f32,
    pub right: f32,
}

/// The movement tree's four weights as the tree holds them: each its entry's `WeightTween`, which the controller sets
/// (`SetNodeWeight(name, weight, `[`WEIGHT_RATE`]`, 0)` of `UpdateMotionWeights` 0x00A6B7A0 and `SetRunLeanWeights`
/// 0x00A69BD0: `ModelAnimationTree::SetWeight` 0x00813740, `SetLinear` 0x00815130) and the tree steps once a frame by its
/// owner's frame delta (`UpdateWeights` 0x00814340, [`crate::rendering::scene_object::frame_delta`]), whether or not the controller ran.
/// A weight the controller does not set in a frame (`runf` on a move not forward, the lean in combat) goes on to the target
/// it was last given.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveTweens {
    run: WeightTween,
    straight: WeightTween,
    left: WeightTween,
    right: WeightTween,
}

impl MoveTweens {
    /// The weights standing at `w`, going nowhere (`SetImmediate` 0x00815100 of each).
    pub fn at(w: MoveWeights) -> Self {
        Self {
            run: WeightTween::at(w.run),
            straight: WeightTween::at(w.straight),
            left: WeightTween::at(w.left),
            right: WeightTween::at(w.right),
        }
    }

    /// The controller's `SetNodeWeight`s of a frame at [`WEIGHT_RATE`]: `paramRun` always, `runf` where the move is forward
    /// (`straight`) and the lean pair where the lean is set (`lean`); each fade begun afresh from the weight it has.
    pub fn set(&mut self, run: f32, straight: Option<f32>, lean: Option<(f32, f32)>) {
        self.run.set_weight(run, WEIGHT_RATE);
        if let Some(straight) = straight {
            self.straight.set_weight(straight, WEIGHT_RATE);
        }
        if let Some((left, right)) = lean {
            self.left.set_weight(left, WEIGHT_RATE);
            self.right.set_weight(right, WEIGHT_RATE);
        }
    }

    /// `UpdateWeights` (0x00814340): each tween a frame on by `dt`, the owner's frame delta (`WeightTween::Update` 0x008151F0
    /// at 0x008143A7).
    pub fn update(&mut self, dt: f32) -> MoveWeights {
        self.run.update(dt);
        self.straight.update(dt);
        self.left.update(dt);
        self.right.update(dt);
        self.weights()
    }

    /// The weights the tweens have now.
    pub fn weights(&self) -> MoveWeights {
        MoveWeights {
            run: self.run.weight(),
            straight: self.straight.weight(),
            left: self.left.weight(),
            right: self.right.weight(),
        }
    }
}

/// Which of the movement tree's weights a cycle's share is made of, as the app weighs the cycles against one another (its
/// blend is by ratio; the exe's tree multiplies down its groups): the walk the rest of the run's (or all, where walk and run
/// are not blended), the run the run's, each times `runf`; a lean side its weight times the run's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveShare {
    Walk { blended: bool },
    Run,
    LeanLeft,
    LeanRight,
}

impl MoveShare {
    /// The share these weights give.
    pub fn of(self, w: MoveWeights) -> f32 {
        match self {
            MoveShare::Walk { blended } => (if blended { 1.0 - w.run } else { 1.0 }) * w.straight,
            MoveShare::Run => w.run * w.straight,
            MoveShare::LeanLeft => w.left * w.run,
            MoveShare::LeanRight => w.right * w.run,
        }
    }
}

/// What the anim controller's input holds when it reads its flags (`MovementAnimController::SetInput` 0x00A6B180, filled by
/// `MovementController::PushAnimInput` 0x00A63520): this frame's and the last frame's position heights (+0xE8 and +0x88, the
/// z of the input's position and of the input `SetInput` kept), the move direction (+0xF0, the controller's +0x80), the
/// desired facing (+0x100, +0x90), the creature's facing (+0x110, +0xA0), the speed (+0x134, the controller's speed times its
/// slope factor) and whether the combat strafe reads it (+0x6F: the anim controller's +0x6C with the controller's move
/// target, +0xF8).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveInput {
    pub move_direction: Vec3,
    pub desired_facing: Vec3,
    pub facing: Vec3,
    pub speed: f32,
    pub z: f32,
    pub previous_z: f32,
    pub strafing: bool,
}

/// How far the input's height must move between two frames for bit 0x40 (the float at 0x00B59AB8, compared at 0x00A6A287).
pub const HEIGHT_CHANGE: f32 = 1e-6;

/// The anim controller's flags (`MovementAnimController::ComputeMoveFlags` 0x00A6A0B0, its +0x40 for `Update` 0x00A6BF00,
/// which moves on bits 1, 2, 0x10 and 0x20) and the strafe's weight it leaves at +0x4C.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveFlags {
    /// Bit 1: moving forward. Without the strafe the move direction against the desired facing is above 0; with it the angle
    /// between the move direction and the facing is under 89 degrees.
    pub forward: bool,
    /// Bit 2: moving backward. Without the strafe that dot is not above 0 (`walkb` and `pausewalkb`, row 86, which Paragon
    /// has no tree node for); with it the angle is over 91 degrees.
    pub backward: bool,
    /// Bit 4: the desired facing is not the facing (their dot under 1.0) and lies counter-clockwise of it (the z of
    /// facing x desired above 0).
    pub turn_left: bool,
    /// Bit 8: the desired facing is not the facing and that z is not above 0.
    pub turn_right: bool,
    /// Bit 0x10: strafing between 1 and 179 degrees with the z of move direction x facing under 0.
    pub strafe_left: bool,
    /// Bit 0x20: the same with that z not under 0.
    pub strafe_right: bool,
    /// Bit 0x40: moving without the strafe, the input's height moved more than [`HEIGHT_CHANGE`] since the last input.
    pub height_changed: bool,
    /// +0x4C: the strafe's forward or backward leaf weight (`s`, [`crate::ai::strafe::strafe`]); 1 unless the strafe set it.
    pub strafe_weight: f32,
}

impl MoveFlags {
    /// No bit: `Update`'s flags in the controller's states 0 and 3 (0x00A6BF22), and the constructor's +0x40 and +0x44
    /// (0x00A69F22, 0x00A69F28). The strafe's weight is kept apart (+0x4C) and is not part of the flags; it is
    /// `ComputeMoveFlags`'s 1 here.
    pub const NONE: MoveFlags = MoveFlags {
        forward: false,
        backward: false,
        turn_left: false,
        turn_right: false,
        strafe_left: false,
        strafe_right: false,
        height_changed: false,
        strafe_weight: 1.0,
    };

    /// Either turn bit (4 or 8): the run's lean is asked only while one is set, and its controller reset while none is
    /// (0x00A6B7A0, 0x00A69BD0).
    pub fn turning(&self) -> bool {
        self.turn_left || self.turn_right
    }

    /// Any of bits 1, 2, 0x10 and 0x20 (`Update` 0x00A6BF00 tests the flags against 0x33 at 0x00A6BF29): with one the
    /// anim controller runs `UpdateMotion` (0x00A6BD80), with none `UpdateNoMotion` (0x00A6BCC0). The turn bits and the
    /// height bit alone are no motion.
    pub fn moves(&self) -> bool {
        self.forward || self.backward || self.strafe_left || self.strafe_right
    }

    /// The strafe's reading as `UpdateStrafeWeights` (0x00A6B9B0, [`crate::ai::strafe::weights`]) takes it.
    pub fn strafe(&self) -> crate::ai::strafe::Strafe {
        crate::ai::strafe::Strafe {
            forward: self.forward,
            backward: self.backward,
            s: self.strafe_weight,
            left: self.strafe_left,
            right: self.strafe_right,
        }
    }
}

/// `MovementAnimController::ComputeMoveFlags` (0x00A6A0B0):
/// - The turn bits whatever the speed: where the dot of the facing and the desired facing (y, x, then z) is under 1.0, bit 4
///   for a z of facing x desired above 0, else bit 8 (0x00A6A0BD..0x00A6A127). The strafe's weight is set to 1 (0x00A6A12E).
/// - Nothing more unless the speed is above 0 (0x00A6A131, so not for a NaN).
/// - Without the strafe: bit 1 where the move direction's dot with the desired facing is above 0, else bit 2; and bit 0x40
///   where the height moved (0x00A6A22A..0x00A6A294).
/// - With it: the angle between the move direction and the facing (`Vector3::AngleBetween` 0x004D4C90) and the z of their
///   cross product (`Vector3::Cross` 0x00451AF0) read by [`crate::ai::strafe::strafe`] (0x00A6A14C..0x00A6A21C).
pub fn compute_move_flags(input: &MoveInput) -> MoveFlags {
    let mut flags = MoveFlags {
        forward: false,
        backward: false,
        turn_left: false,
        turn_right: false,
        strafe_left: false,
        strafe_right: false,
        height_changed: false,
        strafe_weight: 1.0,
    };
    if input.facing.dot(input.desired_facing) < 1.0 {
        let Vec3 { x: _, y: _, z: turn_z } = input.facing.cross(input.desired_facing);
        if turn_z > 0.0 {
            flags.turn_left = true;
        } else {
            flags.turn_right = true;
        }
    }
    if input.speed.partial_cmp(&0.0) != Some(Ordering::Greater) {
        return flags;
    }
    if input.strafing {
        let angle = input.move_direction.angle_between(input.facing);
        let Vec3 { x: _, y: _, z: side_z } = input.move_direction.cross(input.facing);
        let st = crate::ai::strafe::strafe(angle, side_z);
        flags.forward = st.forward;
        flags.backward = st.backward;
        flags.strafe_weight = st.s;
        flags.strafe_left = st.left;
        flags.strafe_right = st.right;
    } else {
        if 0.0 < input.move_direction.dot(input.desired_facing) {
            flags.forward = true;
        } else {
            flags.backward = true;
        }
        flags.height_changed = (input.previous_z - input.z).abs() > HEIGHT_CHANGE;
    }
    flags
}

/// The flags `MovementAnimController::Update` (0x00A6BF00) acts on: none while the controller stands or stops (the anim
/// controller's +0x13C, the state `MovementController::SetState` 0x00A63800 tells it through
/// `MovementAnimController::SetState` 0x00A69C90, is 0 or 3: 0x00A6BF09..0x00A6BF22), else [`compute_move_flags`]'s. The
/// same flags are kept at +0x44 at the end of the update (0x00A6BF59) for the next frame's compare.
pub fn anim_move_flags(motion: Motion, input: &MoveInput) -> MoveFlags {
    match motion {
        Motion::Idle | Motion::Stopping => MoveFlags::NONE,
        Motion::Moving | Motion::Turning => compute_move_flags(input),
    }
}

/// The angle, degrees, a desired facing must be off the facing for a standing turn to begin (`SetDesiredFacing` 0x00A638B0's
/// compare at 0x00A6395B with the double at 0x00B596E0, 0.9999989867210388: the float 0.999999 widened).
pub const TURN_ANGLE: f32 = 0.999_999;

/// What `MovementController::SetDesiredFacing` (0x00A638B0) did with a direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DesiredFacing {
    /// The direction was too short (squared length 1e-6 or less, 0x00A638EA): the desired facing cleared to zero (0x00A63999),
    /// the state left.
    Cleared,
    /// The desired facing set (+0x90) and the facing already along it, to within [`TURN_ANGLE`] (0x00A63969): the state left.
    Faced(Vec3),
    /// The desired facing set and the controller idle and free (0x00A6396B..0x00A63987): `SetState(4)`, a standing turn.
    Turn(Vec3),
    /// The desired facing set, the state left: the controller not idle (0x00A63972), or drawn with a root-motion clip held
    /// (0x00A63987).
    Held(Vec3),
}

impl DesiredFacing {
    /// The desired facing the controller keeps (+0x90): zero where cleared.
    pub fn desired(self) -> Vec3 {
        match self {
            DesiredFacing::Cleared => Vec3::ZERO,
            DesiredFacing::Faced(d) | DesiredFacing::Turn(d) | DesiredFacing::Held(d) => d,
        }
    }
}

/// The desired facing `MovementController::SetDesiredFacing` (0x00A638B0) keeps for a direction: none where its squared
/// length in 3-D (z*z + (x*x + y*y), 0x00A638BF..0x00A638DF) is 1e-6 (the float at 0x00B596B8) or less, or NaN (`TEST AH,
/// 0x41` / `JNZ` at 0x00A638EA takes the unordered compare too); else the direction on the ground normalised
/// (`Vector3::Normalized` 0x00451A30 of (x, y, 0), 0x00A6390D), so one straight up or down is (1, 0, 0).
pub fn desired_facing_along(direction: Vec3) -> Option<Vec3> {
    let Vec3 { x, y, z: _ } = direction;
    let long = direction.length_squared() > crate::math::NO_DIRECTION_SQUARED;
    long.then(|| Vec3::new(x, y, 0.0).normalized()) // CALL 0x00451A30
}

/// `MovementController::SetDesiredFacing` (0x00A638B0): a `direction` with no desired facing ([`desired_facing_along`])
/// clears it (0x00A63999); else that is stored (+0x90, 0x00A6391B). With the controller's `facing` (+0xA0) not at or under
/// the 1e-6 squared length (the `JNP` at 0x00A63952 takes only less or equal, so a NaN one is measured too) and
/// `Vector3::AngleBetween` (0x004D4C90) of the two not over [`TURN_ANGLE`] (`JNZ` at 0x00A63969 on less, equal or unordered:
/// a NaN angle also ends here), nothing more. Else the controller in state 0 (+0xF0) is set to state 4 (`SetState`
/// 0x00A63800) unless its byte +0x74 (`drawn`, what `CCCreature::SetVisible` stores) is set and its animation set's +0xC0
/// holds a root-motion clip (`root_clip_held`, `CCObject::IsRootMotionClipHeld` 0x00695670's test).
///
/// Left: the `MOVAPS` at 0x00A6391B also stores `Normalized`'s fourth lane at +0x9C, the vector's padding, which nothing
/// reads.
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

/// How much of the slope against a run comes off its step: the double at 0x00B596D8 `SlopeFactor` multiplies by (0x00A6349E).
pub const SLOPE_CUT: f64 = 0.65;

/// The factor `MovementController::SlopeFactor` (0x00A63450) finds in state 2 out of combat (0x00A63472..0x00A634E7; the
/// controller's own part is [`movement_controller::MovementController::slope_factor`]): `d = -(normal . heading) * 0.65`
/// ([`SLOPE_CUT`]), none cut where `d` is not above 0 (level ground, downhill, a NaN: `TEST AH,0x41` at 0x00A634B4), else
/// `1 - d`, and 0 where that is not above 0 (0x00A634C6). The heading is taken as given, not normalised: `FollowPath`
/// (0x00A64350) passes the creature's forward vector (+0x130, the input's +0x10), `StepPosition` (0x00A63D50) the desired
/// direction (+0x80). The normal is the creature's cached ground (`RefreshGroundCache` 0x006954C0, +0x1B0, the controller's
/// +0xB0). Running straight up a slope of 30 degrees takes 0.675 of the step.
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

/// Whether two physics actors may collide (`Physics::PhysicsActorPairFiltering::onActorPairs`, 0x00821A40, the game's
/// `NxUserActorPairFiltering`): `group_a` and `group_b` are the actors' group ids (vtable +0x58). A pair collides when one is
/// in the table {4, 1, 6} (0x00B270E8: 4 the creatures' controllers, COLLISION.md; 1 and 6 the effects' physics particles' groups, COLLISION.md section 7, EFFECTS.md) and
/// neither is in group 3; every other pair gets the filtered byte set. Controller against controller is not this test
/// but the interaction count's ([`obstacles`], `Controller::move` of nxcharacter.dll), so Paragon's creature-versus-creature
/// bump does not call it: in PhysX 5 (the engine Paragon's controller scene runs on, `PxControllerManager`) the rule would be
/// the simulation filter shader's `PxFilterFlag::eSUPPRESS` on a pair, and Paragon's scene simulates nothing (no dynamic
/// actors), so there is no pair to filter.
pub fn actors_collide(group_a: i16, group_b: i16) -> bool {
    const TABLE: [i16; 3] = [4, 1, 6];
    TABLE.iter().any(|&g| group_a == g || group_b == g) && group_a != 3 && group_b != 3
}

/// What the move update's search block (`if (bVar9)`, 0x007A9240) does on an update that searches: `chosen` is flag 3 (the
/// goal chosen this update), `repath` state 2. With either the block runs whether or not a search is under way (flag 4): a
/// new search from call 1 (`MovementPath::Free` 0x00A625B0, `Reset` 0x00A62890), the walker stopped
/// (`CCCreature::StopMovement(!flag 0)` 0x006A9430) and, with `s_reactToBlockersInCombat` (1), the 200 ms settling filed
/// (0x007A92A1); the standing count restarts (`int 1 = 0; flag 8 = 1`) unless the state is 2 (0x007A924C). A search under
/// way asked again without either (flag 4), or one made by the path's end alone, only cancels the path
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

/// What is left at or under which `RootMotion::Update` (0x00A65ED0) eases no further: the float 1e-6 at 0x00B59720,
/// compared with the distance left to the target place at 0x00A65F92 (metres) and with the turn left to the target yaw at
/// 0x00A66072 (degrees).
pub const ROOT_EASE_EPSILON: f32 = 1e-6;

/// One update's lerp of a place toward its target (`RootMotion::Update` 0x00A65ED0 with the place flag +0x68): while the
/// time is before the end, the share of what is left that this step's `ms` is of the time left, at most 1 (0x00A65F4C-
/// 0x00A65F67). The distance left is `Vector3::Magnitude` (0x00451990) of the target less the place; at or under
/// [`ROOT_EASE_EPSILON`] (or NaN: `TEST AH, 5` / `JP` at 0x00A65FA1) the place stays, else it goes along the difference's
/// `Vector3::Normalized` (0x00451A30) by the distance times the share (0x00A65FB5-0x00A65FFB). A difference whose squared
/// length is 1e-6 or less normalizes to (1, 0, 0), so a place within a millimetre of its target is stepped along +x.
pub fn lerp_toward(from: Vec3, target: Vec3, ms: i32, time_ms: i32, end_ms: i32) -> Vec3 {
    if time_ms >= end_ms {
        return from;
    }
    let share = (ms as f32 / (end_ms - time_ms) as f32).min(1.0);
    let left = target - from;
    let distance = left.length();
    if distance.is_nan() || distance <= ROOT_EASE_EPSILON {
        return from;
    }
    from + left.normalized() * (distance * share)
}

/// The same for the turn (`RootMotion::Update` 0x00A65ED0 with the yaw flag +0x69): the root motion's orientation `from`
/// (+0x10) eased toward the target yaw `target` (+0x60, degrees) by the share. The turn left is `Quaternion::Yaw`
/// (0x004EE310) of `FromYawPitchRoll(target)` times `from`'s conjugate (`Quaternion::Multiply` 0x004CB640, `Conjugate`), the
/// shorter way; at or under [`ROOT_EASE_EPSILON`] degrees (0x00A66072) `from` stays, else it is made `FromYawPitchRoll` (0x004EE200) of `from`'s yaw plus
/// that share of the turn left, its pitch and roll dropped.
pub fn lerp_yaw(from: Quat, target: f32, ms: i32, time_ms: i32, end_ms: i32) -> Quat {
    if time_ms >= end_ms {
        return from;
    }
    let share = (ms as f32 / (end_ms - time_ms) as f32).min(1.0);
    let left = (Quat::from_yaw_pitch_roll(target, 0.0, 0.0) * from.conjugate()).yaw();
    if left.abs() <= ROOT_EASE_EPSILON {
        return from;
    }
    Quat::from_yaw_pitch_roll(left * share + from.yaw(), 0.0, 0.0)
}

/// `CCObject::SetPosition` without the controller (0x006A3150's `+0x420` set branch): the root motion's x and y at the ground's z,
/// whatever z the clip's translation gives (the new z is the ground under the place before the step).
pub fn plain_placement(place: Vec3, ground_z: f32) -> Vec3 {
    Vec3::new(place.x, place.y, ground_z)
}

/// The state key of a creature's controller interaction count (sub-action 53, `SetControllerInteractionCount` 0x0069EBB0):
/// 0 or less is EXCLUDE, so no other creature's sweep meets it (0x0069EB60: INCLUDE while the count is above 0).
pub const INTERACTION_COUNT: &str = "interaction_count";

/// `MovementController::OnAnimEvent` (0x00A631F0), reached from `CCCreature::ForwardAnimationEventToMovementController`
/// (0x006A05B0): whether a clip event of the creature reaches its anim controller (`MovementAnimController::OnAnimEvent`
/// 0x00A6BFA0, the JMP at 0x00A631FA). Only while the byte +0x74 is set (`CMP byte ptr [ECX+0x74]` / `JZ` at 0x00A631F2): the one
/// `CCCreature::SetVisible` (0x006AA890) stores at 0x006AA8E2 ([`crate::game::party::controller_drawn`]), as the walk's
/// `SetDesiredFacing` reads it. A creature not drawn, or gone, drops the event: a hidden one from the hide itself, its fade
/// still running. `XOR AL, AL` (0x00A631F0) only makes the zero the byte is compared with: the function returns nothing.
pub fn on_anim_event(world: &crate::world::World, creature: u32) -> bool {
    crate::game::party::controller_drawn(world, creature)
}

/// The state key of the physics controller's interaction flag as last applied (`CCCreature::ApplyControllerInteraction` 0x0069EB60):
/// 1 for INCLUDE, 0 for EXCLUDE. The exe writes it into the NxController only when the function runs (from
/// `SetControllerInteractionCount` 0x0069EBB0, `AdjustControllerInteractionCount` 0x006A0E30 and `RefreshControllerInteraction`
/// 0x0069EBD0, which `SetVisible` 0x006AA890 calls at 0x006AA8DD and the controller's creation at 0x006B21A4), so a later change
/// of the visible byte does not move it until the next call. Absent until the first call: the controller's creation's, which
/// reads the state as it stands ([`controller_included`]).
pub const CONTROLLER_INCLUDED: &str = "controller_included";

/// `CCCreature::ApplyControllerInteraction` (0x0069EB60): INCLUDE where the byte argument is not 0 (0x0069EB6E) and the visible
/// byte (+0x1AC, 0x0069EB77) is set, else EXCLUDE; stored as the controller's flag. The argument is the caller's:
/// `SetControllerInteractionCount` passes the count's low byte, `RefreshControllerInteraction` and
/// `AdjustControllerInteractionCount` whether the count is above 0.
pub fn apply_controller_interaction(world: &mut crate::world::World, creature: u32, argument: u8) {
    if let Some(o) = world
        .get_mut(creature)
        .filter(|o| o.kind == crate::world::ObjectType::Creature)
    {
        let include = argument != 0 && o.scene.shown();
        o.state.insert(CONTROLLER_INCLUDED, i32::from(include));
    }
}

/// `CCCreature::SetControllerInteractionCount` (0x0069EBB0): the count's low byte written (+0x778, `MOVZX EDX, AL` at 0x0069EBB4)
/// and passed on to [`apply_controller_interaction`].
pub fn set_controller_interaction_count(world: &mut crate::world::World, creature: u32, count: i32) {
    let low = count as u8;
    if let Some(o) = world.get_mut(creature) {
        o.state.insert(INTERACTION_COUNT, i32::from(low));
    }
    apply_controller_interaction(world, creature, low);
}

/// `CCCreature::RefreshControllerInteraction` (0x0069EBD0): [`apply_controller_interaction`] with whether the count is above 0
/// (`SETG` at 0x0069EBD7).
pub fn refresh_controller_interaction(world: &mut crate::world::World, creature: u32) {
    let Some(o) = world.get(creature) else { return };
    let above = interaction_count(o) > 0;
    apply_controller_interaction(world, creature, u8::from(above));
}

/// The interaction count's value before any is written: the constructor's 1 (0x006BA3A4).
pub const INITIAL_INTERACTION_COUNT: i32 = 1;

/// The creature's interaction count (+0x778), the constructor's [`INITIAL_INTERACTION_COUNT`] before any is written.
pub fn interaction_count(o: &crate::world::Object) -> i32 {
    o.state
        .get(INTERACTION_COUNT)
        .copied()
        .unwrap_or(INITIAL_INTERACTION_COUNT)
}

/// What the controller's creation applies (`RefreshControllerInteraction` 0x0069EBD0 at 0x006B21A4): the count above 0 and the
/// creature shown (+0x1AC, 0x0069EB77).
fn controller_included_now(o: &crate::world::Object) -> bool {
    interaction_count(o) > 0 && o.scene.shown()
}

/// The controller's flag as last applied ([`CONTROLLER_INCLUDED`]), or, before any call, what the controller's creation applies
/// (`RefreshControllerInteraction` at 0x006B21A4).
pub fn controller_included(o: &crate::world::Object) -> bool {
    o.state
        .get(CONTROLLER_INCLUDED)
        .map_or_else(|| controller_included_now(o), |v| *v != 0)
}

/// The state key of a creature's manual placement flag (`CCCreature` +0x420): while it is set `ApplyRootMotion` (0x006A3150) places
/// the creature by a plain `CCObject::SetPosition` ([`plain_placement`]) instead of stepping its controller.
pub const MANUAL_PLACEMENT: &str = "manual_placement";

impl crate::world::World {
    /// `CCCreature::EndManualPlacement` (0x006BA870, the creature's slot +0x178): where +0x420 is set it is cleared and the creature
    /// snapped to the ground (`SnapToGround(0)`), which the host's pass asks of the walk grid ([`World::placement_snaps`],
    /// `Functions::snap_ended_placements`).
    pub fn end_manual_placement(&mut self, creature: u32) {
        let Some(o) = self.get_mut(creature) else { return };
        if o.state.remove(MANUAL_PLACEMENT).is_some_and(|v| v != 0) && !self.placement_snaps.contains(&creature) {
            self.placement_snaps.push(creature);
        }
    }
}

impl crate::scripting::functions::Functions<'_> {
    /// The snaps the ended manual placements asked for (`SnapToGround(0)` in `EndManualPlacement` 0x006BA870): each creature put on
    /// the ground under it where that is elsewhere.
    pub fn snap_ended_placements(&mut self) {
        for creature in std::mem::take(&mut self.world.placement_snaps) {
            let Some(at) = self.world.get(creature).map(|o| o.position) else {
                continue;
            };
            let snapped = self.snap_placement(creature, at);
            if snapped != at {
                if let Some(o) = self.world.get_mut(creature) {
                    o.position = snapped;
                }
                self.world.place(creature);
            }
        }
    }
}

/// `CCCreature::DisableControllerCollision` (0x006A0DF0), from the animation event 0x23 (`OnAnimationEvent` 0x006C0BF0, a death
/// clip's) and from the `Fly` sub-action: `SetControllerInteractionCount(this, 0)` (0x0069EBB0: the count to 0, the controller
/// EXCLUDEd from every other's sweep, [`INTERACTION_COUNT`]) and the manual placement flag set (0x006A0E07, [`MANUAL_PLACEMENT`]).
/// Before them the animation base's (+0x154) byte +0xEA is set to 1 (0x006A0DFB): the root motion's no-clip byte
/// (+0x6A), which `IsRootMotionLunging` (0x006A3CB0) reads ([`crate::game::combat::CreatureData::lunging`]). Nothing for an object
/// that is no creature.
pub fn disable_controller_collision(world: &mut crate::world::World, creature: u32) {
    let Some(o) = world
        .get_mut(creature)
        .filter(|o| o.kind == crate::world::ObjectType::Creature)
    else {
        return;
    };
    o.creature.lunging = true;
    o.state.insert(MANUAL_PLACEMENT, 1);
    set_controller_interaction_count(world, creature, 0);
}

/// The clip event that turns a creature's controller back on: 36, case 0x24 of `CCCreature::OnAnimationEvent` (0x006C0BF0; the
/// byte table at 0x006C0DB0 sends it to 0x006C0CCF, the CALL of `EnableControllerCollision` 0x006A0E10). A flight clip's
/// impact, which `CSSubActionHandler::Fly` (0x007A2B60) reads the time of (0x007A2F9D).
pub const CONTROLLER_ON_EVENT: u32 = 0x24;

/// `CCCreature::EnableControllerCollision` (0x006A0E10), from the animation event 0x24 ([`CONTROLLER_ON_EVENT`]) and from
/// `Commands::FlyEnd` (0x00747330): `SetControllerInteractionCount(this, 1)` (0x0069EBB0 at 0x006A0E15: the count to 1, whatever
/// it was) and the creature's slot +0x178 (`EndManualPlacement` 0x006BA870, the JMP at 0x006A0E25), which gives back what
/// [`disable_controller_collision`] took. The function is a CCCreature's: nothing for an object that is no creature.
pub fn enable_controller_collision(world: &mut crate::world::World, creature: u32) {
    if world
        .get(creature)
        .is_none_or(|o| o.kind != crate::world::ObjectType::Creature)
    {
        return;
    }
    set_controller_interaction_count(world, creature, 1);
    world.end_manual_placement(creature);
}

/// Whether a dead creature's root motion places it plainly, by `CCObject::SetPosition` ([`plain_placement`]), instead of stepping
/// a capsule: its manual placement flag is set ([`MANUAL_PLACEMENT`], +0x420, by [`disable_controller_collision`]), or it has no
/// capsule. `CreatePhysicsController` (0x006B1ED0) builds one unless the creature is not active (slot 0x6C, 0x006B1F11), is
/// dead with a `DecayBehaviour` other than 2 (`IsDead` slot 0x1D0 at 0x006B1F29, `CMP EAX, 2` at 0x006B1F36 keeping the
/// refusal), holds `SimulateDeath` (0x006B1F49), has script local int 11 set (0x006B1F5F, 0x006B1F6E), has no area (0x006B1F94) or
/// has its ghost byte +0xC90 set (0x006B1FBE, the `ghost` state). `Functions::has_controller` is that test, and a
/// creature without a capsule is moved by `UpdateController` (0x006B6880) through `CCObject::SetPosition`. A creature that is
/// not dead is never placed plainly here.
pub fn plain_placed(
    world: &mut crate::world::World,
    data: Option<&dyn crate::world::game::Data>,
    creature: u32,
) -> bool {
    // `ApplyRootMotion` (0x006A3150) tests +0x420 alone (CMP byte ptr [ESI + 0x420], 0 at 0x006A3492, the JNZ at 0x006A349D to the
    // plain `SetPosition`): a creature that is not dead too, a deathblow's attacker (`DeathblowStart` sets it, 0x007463D9) among them.
    if world
        .get(creature)
        .is_some_and(|o| o.state.get(MANUAL_PLACEMENT).is_some_and(|v| *v != 0))
    {
        return true;
    }
    if !world.creature_dead(creature) {
        return false;
    }
    let mut f = crate::scripting::functions::Functions::new(world);
    f.data = data;
    !f.has_controller(creature)
}

/// How far from a step's target another creature can be and still be met by the controller's sweep (its fall is
/// straight down): the most a frame's slide adds (20 m/s for a frame of a tenth of a second), two of the widest capsules
/// (a bronto's 0.9 m) and the skin, with room to spare.
pub const OBSTACLE_REACH: f32 = 6.0;

/// The other creatures' controllers a walker's moves meet (PhysX's `Controller::move` takes every other controller its
/// filter keeps; the game's keeps those whose interaction flag is not EXCLUDE, DAOLib dev/PATHFINDING.md, "The
/// controller's descriptor and its move"): the creatures of its area, at their places this frame, with
/// their capsules. A creature's flag is INCLUDE while its `+0x778` count is above 0 and its `+0x1AC` byte is set
/// (`ApplyControllerInteraction` 0x0069EB60; the count starts at 1, 0x006BA3A4), else EXCLUDE. The `+0x1AC` byte is the
/// visible byte `CCObject::SetVisible` (vfunction 80, 0x0069A950) writes at 0x0069A985 ([`crate::game::party::Scene::shown`]),
/// which `SetActive` 0x00698CD0 sets through it, not the active flag; and nothing reads health here: a dead creature is
/// EXCLUDEd by the count's drop to 0 (`DisableControllerCollision` 0x006A0DF0, from the animation event 0x23 in
/// `OnAnimationEvent` 0x006C0BF0, [`disable_controller_collision`]), which its death clip reaches. The count's other changes (sub-actions 37 and
/// 51, the CCCreature vfunctions 29 and 30, SetObjectProperty and 0x0069EBB0's other callers; DAOLib dev/PATHFINDING.md,
/// "The controller's descriptor and its move") are not modelled; nor are the two sub-actions that take the count down while
/// they play (`AdjustControllerInteractionCount` 0x006A0E30, read from `PlayAnimation` 0x007A4390 at 0x007A462F/0x007A467E when
/// its flag 5 is set, and from `ExecuteEffect` 0x007AAC10 at 0x007AAFEB, 0x007AB2B7 and 0x007AB7AE for an effect's animation
/// with its flag set: the creature then blocks no other controller until the animation ends). The rule itself, that each
/// controller whose flag is not EXCLUDE is an obstacle of every other's sweep and no other test (no group, no team), is
/// `Controller::move` 0x10005FC0's in nxcharacter.dll (DAOLib dev/PATHFINDING.md), read. The creatures farther than
/// [`OBSTACLE_REACH`] from the step's target are left out: the sweep cannot reach them.
pub fn obstacles(
    f: &Functions,
    object: u32,
    positions: &HashMap<u32, Vec3>,
    toward: Vec2,
) -> Vec<(Vec3, crate::world::placement::Controller)> {
    let Some(area) = f.world.get(object).map(|o| o.area) else {
        return Vec::new();
    };
    // The area's scene's creatures as the frame's rebuild found them (perception.rs's `SceneCreatures`), not a walk over the
    // world: `Controller::move` meets the controllers of the mover's own scene.
    f.world
        .scene_creatures
        .of(area)
        .iter()
        .copied()
        .filter(|&id| id != object)
        .filter_map(|id| {
            let o = f.world.get(id)?;
            // The controller's flag as last applied (ApplyControllerInteraction 0x0069EB60), not the creature's state now: an
            // EXCLUDEd controller (a count with a low byte of 0, or hidden when applied) is met by no sweep.
            if o.kind != ObjectType::Creature || o.area != area || !controller_included(o) {
                return None;
            }
            let feet = positions.get(&id).copied().unwrap_or(o.position);
            ((feet.x - toward.x).hypot(feet.y - toward.y) <= OBSTACLE_REACH).then(|| (feet, f.controller_of(id)))
        })
        .collect()
}

/// Where the walk and run loops next restart: a clip's event 26 (`MvmtSetOffset`) leaves a frame's phase (`OnAnimEvent`
/// 0x00A6BFA0 case 0x1A: the text's integer over 30, in seconds, replacing any before it), and `StartLeafClips` (0x00A69AD0)
/// restarts the loops at it and forgets it. The run's start clips name where their cycle picks up. The value is in seconds
/// (the tree's `ForwardClipGroup40` 0x00A5F010 starts the loops that far into the clip; `StartLeafClips`' argument is 0 at every
/// site read, so the phase is all there is), and the mode-4 enter (0x00A6B710, [`LeafPhase::clear`]) zeroes it first. Only
/// three vanilla clips carry the event (mh_m.mov_p_l180_rf "34", mov_p_l90_rf "21", mov_p_r90_rf "4"); it does not shift the
/// clip that carries it, only the loops at the next mode-2 enter.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LeafPhase(f32);

impl LeafPhase {
    /// Event 26's text (`ForScript_StringToInt`: no number is 0).
    pub fn set_from_text(&mut self, text: &str) {
        let frames = crate::conversation::cutscene::string_to_int(text);
        self.0 = (frames as f64 / 30.0) as f32;
    }

    /// The mode-4 enter (0x00A6B710) sets the phase to 0.0 before the start clip plays.
    pub fn clear(&mut self) {
        self.0 = 0.0;
    }

    /// `StartLeafClips`: with the loops armed (running) and the `Motion` weight at 0.01 or more they stay as they are (None);
    /// otherwise they restart `arg` plus the phase in, which is cleared.
    pub fn restart(&mut self, armed: bool, motion_weight: f32, arg: f32) -> Option<f32> {
        if armed && motion_weight >= 0.01 {
            return None;
        }
        Some(arg + std::mem::take(&mut self.0))
    }
}

/// The movement controller's state (`MovementController` +0xF0, `SetState` 0x00A63800).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    /// 0: standing.
    #[default]
    Idle,
    /// 1 or 2: following its path.
    Moving,
    /// 3: its path done, its stop clip (if any) carrying it the rest of the way.
    Stopping,
    /// 4: a standing turn toward its desired facing.
    Turning,
}

/// The yaw (degrees) at or under which a clip does not turn: the float at 0x00B58C98 `HasGobYaw` compares against (0x00A3953A).
pub const GOB_YAW_EPSILON: f32 = 1e-6;

/// The comparison of `HasGobYaw` on a sampled rotation (x, y, z, w): its yaw's absolute value above the epsilon (0x00A39540).
pub fn rotation_turns(rotation: crate::math::Quat) -> bool {
    rotation.yaw().abs() > GOB_YAW_EPSILON
}

/// The anim controller's mode while a stop clip plays (`MovementAnimController` +0x54 against 8, `GetTransitionClipId` 0x00A69BA0).
pub const ANIM_MODE_STOP: i32 = 8;

/// anim_base's `pause` row: a clip id of 1 is answered as none (`GetTransitionClipId` 0x00A69BC8).
pub const PAUSE_CLIP_ID: i32 = 1;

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

    /// The appearance row the `load_appearance` tests read.
    const ROW: i32 = 7;

    /// An apr_base whose row [`ROW`] has the cells given, found by their columns' hashes as the exe asks; every string
    /// lookup's hash is written down.
    #[derive(Default)]
    struct AppearanceRow {
        strings: Vec<(u32, &'static str)>,
        floats: Vec<(u32, f32)>,
        asked: std::cell::RefCell<Vec<u32>>,
    }

    impl crate::world::game::Data for AppearanceRow {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
            (table == crate::TABLE_APPEARANCE && row == ROW)
                .then(|| self.floats.iter().find(|c| c.0 == column_hash as u32).map(|c| c.1))
                .flatten()
        }
        fn m2da_string_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<String> {
            self.asked.borrow_mut().push(column_hash as u32);
            (table == crate::TABLE_APPEARANCE && row == ROW)
                .then(|| {
                    self.strings
                        .iter()
                        .find(|c| c.0 == column_hash as u32)
                        .map(|c| c.1.to_owned())
                })
                .flatten()
        }
    }

    /// A row with both trees: `mh.anb` to move and `cmh.anb` to move in combat.
    fn two_trees() -> AppearanceRow {
        AppearanceRow {
            strings: vec![(MOVEMENT_TREE_COLUMN, "mh.anb"), (COMBAT_MOVE_TREE_COLUMN, "cmh.anb")],
            ..Default::default()
        }
    }

    /// The hash the exe finds a column by: the CRC-32 of its name lowered, each character two bytes.
    fn column_hash(name: &str) -> u32 {
        let lowered: Vec<u16> = name.to_ascii_lowercase().encode_utf16().collect();
        crate::world::pool::crc_32_wide(&lowered)
    }

    /// 0x00A6B4C6..0x00A6B4FB: the seven speeds are 1 before any is read, and `GetFloat` leaves a cell not found alone.
    #[test]
    fn load_appearance_0x00a6b2b0_a_speed_whose_cell_is_missing_is_1() {
        let loaded = load_appearance(&AppearanceRow::default(), ROW, 1, &|_| false);
        assert_eq!(
            [
                loaded.anim_walk_speed,
                loaded.anim_run_speed,
                loaded.anim_strafe_speed,
                loaded.anim_combat_speed,
                loaded.walk_speed,
                loaded.run_speed,
                loaded.combat_speed,
            ],
            [1.0; 7]
        );
        // Another row's cells are not this row's.
        let other = AppearanceRow {
            floats: vec![(GAME_WALK_SPEED_COLUMN, 3.0)],
            ..Default::default()
        };
        assert_eq!(load_appearance(&other, ROW + 1, 1, &|_| false).walk_speed, 1.0);
    }

    /// 0x00A6B4F6..0x00A6B5AD: each field from its own column, +0x28 0x7FB8C4E9, +0x2C 0x10727878, +0x20 0xCD9CC343, +0x24
    /// 0xBD6D4446, +0x30 0x958F23C8, +0x34 0xA0DCD78C, +0x38 0x0DC3EBB2; the hashes are those of apr_base's column names.
    #[test]
    fn load_appearance_0x00a6b2b0_reads_each_speed_from_its_own_column() {
        let row = AppearanceRow {
            floats: vec![
                (0xCD9C_C343, 2.0),
                (0xBD6D_4446, 3.0),
                (0x7FB8_C4E9, 4.0),
                (0x1072_7878, 5.0),
                (0x958F_23C8, 6.0),
                (0xA0DC_D78C, 7.0),
                (0x0DC3_EBB2, 8.0),
            ],
            ..Default::default()
        };
        let loaded = load_appearance(&row, ROW, 1, &|_| false);
        assert_eq!(loaded.anim_walk_speed, 2.0);
        assert_eq!(loaded.anim_run_speed, 3.0);
        assert_eq!(loaded.anim_strafe_speed, 4.0);
        assert_eq!(loaded.anim_combat_speed, 5.0);
        assert_eq!(loaded.walk_speed, 6.0);
        assert_eq!(loaded.run_speed, 7.0);
        assert_eq!(loaded.combat_speed, 8.0);
        for (name, hash) in [
            ("Anim_WalkSpeed", ANIM_WALK_SPEED_COLUMN),
            ("Anim_RunSpeed", ANIM_RUN_SPEED_COLUMN),
            ("Anim_CbtStrFSpeed", ANIM_STRAFE_SPEED_COLUMN),
            ("Anim_CbtSpeed", ANIM_COMBAT_SPEED_COLUMN),
            ("Game_WalkSpeed", GAME_WALK_SPEED_COLUMN),
            ("Game_RunSpeed", GAME_RUN_SPEED_COLUMN),
            ("Game_CbtSpeed", GAME_COMBAT_SPEED_COLUMN),
            ("MovementTree", MOVEMENT_TREE_COLUMN),
            ("CombatMoveTree", COMBAT_MOVE_TREE_COLUMN),
        ] {
            assert_eq!(column_hash(name), hash, "{name}");
        }
    }

    /// Nothing follows a `GetFloat` but the next one (0x00A6B513..0x00A6B5B2): a zero or a negative cell stays.
    #[test]
    fn load_appearance_0x00a6b2b0_keeps_a_zero_or_negative_speed_as_read() {
        let row = AppearanceRow {
            floats: vec![
                (GAME_RUN_SPEED_COLUMN, 0.0),
                (ANIM_RUN_SPEED_COLUMN, -2.0),
                (GAME_WALK_SPEED_COLUMN, 1.5),
            ],
            ..Default::default()
        };
        let loaded = load_appearance(&row, ROW, 1, &|_| false);
        assert_eq!(loaded.run_speed, 0.0);
        assert_eq!(loaded.anim_run_speed, -2.0);
        assert_eq!(loaded.walk_speed, 1.5);
        // The run speed it keeps is the one `IsRunSpeed` (0x00A69C70) reads at +0x34: any speed forward is a run.
        assert!(is_run_speed(0.5, loaded.run_speed));
    }

    /// 0x00A6B3D7, 0x00A6B3EC: each name is cut to its length less four.
    #[test]
    fn load_appearance_0x00a6b2b0_names_the_trees_without_their_extension() {
        let loaded = load_appearance(&two_trees(), ROW, 1, &|_| true);
        assert_eq!(loaded.movement_tree, "mh");
        assert_eq!(loaded.combat_move_tree, "cmh");
    }

    /// 0x00A6B3A3: `MovementTree` not found jumps past the read of `CombatMoveTree`.
    #[test]
    fn load_appearance_0x00a6b2b0_reads_no_combat_tree_without_a_movement_tree() {
        let row = AppearanceRow {
            strings: vec![(COMBAT_MOVE_TREE_COLUMN, "cmh.anb")],
            ..Default::default()
        };
        let loaded = load_appearance(&row, ROW, 2, &|_| true);
        assert_eq!(loaded.movement_tree, "");
        assert_eq!(loaded.combat_move_tree, "");
        assert_eq!(*row.asked.borrow(), [MOVEMENT_TREE_COLUMN]);
    }

    /// 0x00A6B42F and 0x00A6B47A: `HasResource` of each name with `_fem.anb`, and `_fem` appended to the one that has it.
    #[test]
    fn load_appearance_0x00a6b2b0_gives_a_female_each_fem_tree_the_install_has() {
        let both = load_appearance(&two_trees(), ROW, 2, &|_| true);
        assert_eq!(
            (both.movement_tree.as_str(), both.combat_move_tree.as_str()),
            ("mh_fem", "cmh_fem")
        );
        let only_combat = load_appearance(&two_trees(), ROW, 2, &|name| name == "cmh_fem.anb");
        assert_eq!(
            (
                only_combat.movement_tree.as_str(),
                only_combat.combat_move_tree.as_str()
            ),
            ("mh", "cmh_fem")
        );
        let only_movement = load_appearance(&two_trees(), ROW, 2, &|name| name == "mh_fem.anb");
        assert_eq!(
            (
                only_movement.movement_tree.as_str(),
                only_movement.combat_move_tree.as_str()
            ),
            ("mh_fem", "cmh")
        );
    }

    /// 0x00A6B403: a gender that is not 2 jumps past both `HasResource` calls.
    #[test]
    fn load_appearance_0x00a6b2b0_gives_no_fem_tree_to_another_gender() {
        for gender in [0, 1, 3] {
            let asked = std::cell::Cell::new(false);
            let loaded = load_appearance(&two_trees(), ROW, gender, &|_| {
                asked.set(true);
                true
            });
            assert_eq!(loaded.movement_tree, "mh", "gender {gender}");
            assert_eq!(loaded.combat_move_tree, "cmh", "gender {gender}");
            assert!(!asked.get(), "gender {gender}");
        }
    }

    /// 0x00A6B3CB, 0x00A6B3FB: with `CombatMoveTree` not found the female block is skipped, after the cut at 0x00A6B3D7.
    #[test]
    fn load_appearance_0x00a6b2b0_gives_no_fem_tree_where_only_the_movement_tree_is_found() {
        let row = AppearanceRow {
            strings: vec![(MOVEMENT_TREE_COLUMN, "mh.anb")],
            ..Default::default()
        };
        let loaded = load_appearance(&row, ROW, 2, &|_| true);
        assert_eq!(loaded.movement_tree, "mh");
        assert_eq!(loaded.combat_move_tree, "");
    }

    /// The tree the strafe leaves are looked up in is the name with its extension back; a row with no combat movement
    /// tree has none (`SetCombat` 0x00A6BE40 does nothing for an empty name, 0x00A6BE5E).
    #[test]
    fn load_appearance_0x00a6b2b0_combat_move_tree_file_is_the_name_with_its_extension() {
        let female = load_appearance(&two_trees(), ROW, 2, &|_| true);
        assert_eq!(female.combat_move_tree_file().as_deref(), Some("cmh_fem.anb"));
        let male = load_appearance(&two_trees(), ROW, 1, &|_| true);
        assert_eq!(male.combat_move_tree_file().as_deref(), Some("cmh.anb"));
        let none = load_appearance(&AppearanceRow::default(), ROW, 2, &|_| true);
        assert_eq!(none.combat_move_tree_file(), None);
    }

    /// A world with its hero controlled and a creature beside it in the hero's area.
    fn world_with_creature() -> (crate::world::World, u32) {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let c = w.add(crate::world::ObjectType::Creature, "c", "", here, Vec3::ZERO);
        (w, c)
    }

    /// Hides a creature and lets its fade run out (`CCCreature::SetVisible(0)` 0x006AA890 storing 0 at +0xAA4, 0x006AA8E2).
    fn hide(w: &mut crate::world::World, c: u32) {
        crate::game::party::set_visible(w, c, false, 0.0, 0.0);
        crate::game::party::tick_scene(w, 1.0, 1.0);
        crate::game::party::tick_scene(w, 1.0, 1.0);
    }

    /// `MovementController::OnAnimEvent` (0x00A631F0): a creature drawn (+0x74 set) has its clip events reach its anim
    /// controller (the JMP to 0x00A6BFA0 at 0x00A631FA).
    #[test]
    fn on_anim_event_0x00a631f0_forwards_for_a_creature_drawn() {
        let (mut w, c) = world_with_creature();
        crate::game::party::set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(crate::game::party::controller_drawn(&w, c));
        assert!(on_anim_event(&w, c));
    }

    /// A creature not drawn (+0x74 clear) drops the event (the JZ at 0x00A631F5 to the RET); so does one gone from the world.
    #[test]
    fn on_anim_event_0x00a631f0_drops_the_event_of_a_creature_not_drawn() {
        let (mut w, c) = world_with_creature();
        hide(&mut w, c);
        assert!(!crate::game::party::controller_drawn(&w, c), "hidden");
        assert!(!on_anim_event(&w, c));
        w.destroy(c);
        assert!(!on_anim_event(&w, c), "gone");
    }

    /// The gate follows the byte as `SetVisible` last stored it: hidden and shown again, the creature's events reach its anim
    /// controller again.
    #[test]
    fn on_anim_event_0x00a631f0_forwards_again_once_shown_again() {
        let (mut w, c) = world_with_creature();
        hide(&mut w, c);
        assert!(!on_anim_event(&w, c));
        crate::game::party::set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(on_anim_event(&w, c));
    }

    /// A unit vector on the ground `degrees` counterclockwise from +y.
    fn from_north(degrees: f32) -> Vec3 {
        let (s, c) = degrees.to_radians().sin_cos();
        Vec3::new(-s, c, 0.0)
    }

    const NORTH: Vec3 = Vec3::new(0.0, 1.0, 0.0);
    const EAST: Vec3 = Vec3::new(1.0, 0.0, 0.0);

    /// `SetDesiredFacing` (0x00A638B0): a direction of 3-D squared length 1e-6 or less clears the desired facing to zero
    /// (0x00A63999) and sets no state, even for an idle controller facing elsewhere.
    #[test]
    fn set_desired_facing_clears_for_a_short_direction() {
        let short = Vec3::new(0.0005, 0.0005, 0.0005); // squared 7.5e-7
        let r = set_desired_facing(short, NORTH, true, false, false);
        assert_eq!(r, DesiredFacing::Cleared);
        assert_eq!(r.desired(), Vec3::ZERO);
        assert_eq!(
            set_desired_facing(Vec3::ZERO, EAST, true, false, false),
            DesiredFacing::Cleared
        );
    }

    /// The length test is in 3-D, the desired facing on the ground: (3, 4, 12) is (0.6, 0.8, 0); a direction straight up long
    /// enough to pass the test is `Normalized`'s fallback (1, 0, 0) (0x00451A30 of (0, 0, 0)).
    #[test]
    fn set_desired_facing_drops_z_and_a_vertical_direction_is_east() {
        let d = set_desired_facing(Vec3::new(3.0, 4.0, 12.0), NORTH, true, false, false).desired();
        assert!(
            (d.x - 0.6).abs() < 1e-6 && (d.y - 0.8).abs() < 1e-6 && d.z == 0.0,
            "{d:?}"
        );
        let up = Vec3::new(0.0, 0.0, 0.002); // squared 4e-6, over 1e-6
        assert_eq!(
            set_desired_facing(up, NORTH, true, false, false),
            DesiredFacing::Turn(EAST)
        );
        // A vertical direction asked of a creature already facing east turns nothing.
        assert_eq!(
            set_desired_facing(up, EAST, true, false, false),
            DesiredFacing::Faced(EAST)
        );
    }

    /// A facing within [`TURN_ANGLE`] of the desired one keeps the state (0x00A63969), idle and free as the controller is; the
    /// desired facing is still stored.
    #[test]
    fn set_desired_facing_within_the_turn_angle_sets_no_state() {
        let r = set_desired_facing(from_north(0.5), NORTH, true, false, false);
        assert!(matches!(r, DesiredFacing::Faced(_)), "{r:?}");
        let d = r.desired();
        assert!((d.x - from_north(0.5).x).abs() < 1e-6 && (d.y - from_north(0.5).y).abs() < 1e-6);
        assert!(matches!(
            set_desired_facing(NORTH, NORTH, true, false, false),
            DesiredFacing::Faced(_)
        ));
    }

    /// The angle compare (0x00A6395B, `JNZ` on less or equal): an angle at or under [`TURN_ANGLE`] faces, one over it turns.
    /// The two cases straddle it on either side, as `angle_between` gives them.
    #[test]
    fn set_desired_facing_turns_only_over_the_turn_angle() {
        let under = from_north(TURN_ANGLE - 0.01);
        let over = from_north(TURN_ANGLE + 0.01);
        assert!(under.angle_between(NORTH) <= TURN_ANGLE);
        assert!(over.angle_between(NORTH) > TURN_ANGLE);
        assert!(matches!(
            set_desired_facing(under, NORTH, true, false, false),
            DesiredFacing::Faced(_)
        ));
        assert!(matches!(
            set_desired_facing(over, NORTH, true, false, false),
            DesiredFacing::Turn(_)
        ));
    }

    /// A facing of squared length 1e-6 or less skips the angle test (`JNP` at 0x00A63952 jumps to the state test on less or
    /// equal): the state test alone decides, even for a direction along `Normalized`'s (1, 0, 0) of that facing.
    #[test]
    fn set_desired_facing_with_no_facing_goes_to_the_state_test() {
        assert_eq!(
            set_desired_facing(EAST, Vec3::ZERO, true, false, false),
            DesiredFacing::Turn(EAST)
        );
        assert_eq!(
            set_desired_facing(EAST, Vec3::ZERO, false, false, false),
            DesiredFacing::Held(EAST)
        );
    }

    /// A NaN facing is measured (the `JNP` at 0x00A63952 does not take the unordered compare) and its NaN angle leaves the
    /// state (`JNZ` at 0x00A63969 takes the unordered compare): an idle, free controller does not turn, the desired facing
    /// stored.
    #[test]
    fn set_desired_facing_with_a_nan_facing_sets_no_state() {
        let r = set_desired_facing(EAST, Vec3::new(f32::NAN, f32::NAN, f32::NAN), true, false, false);
        assert_eq!(r, DesiredFacing::Faced(EAST));
        assert_eq!(r.desired(), EAST);
    }

    /// A direction whose squared length is NaN clears the desired facing as a short one does (`TEST AH, 0x41` / `JNZ` at
    /// 0x00A638EA takes the unordered compare), the state left; [`desired_facing_along`], the script apply's reading of the
    /// same test, has none for it.
    #[test]
    fn set_desired_facing_clears_for_a_nan_direction() {
        for d in [
            Vec3::new(f32::NAN, 0.0, 0.0),
            Vec3::new(0.0, 1.0, f32::NAN),
            Vec3::new(f32::NAN, f32::NAN, f32::NAN),
        ] {
            assert_eq!(
                set_desired_facing(d, NORTH, true, false, false),
                DesiredFacing::Cleared,
                "{d:?}"
            );
            assert_eq!(desired_facing_along(d), None, "{d:?}");
        }
    }

    /// The desired facing of a direction alone is what the whole call stores: none for a short one, (x, y, 0) normalised for
    /// a longer one, (1, 0, 0) for a vertical one past the 3-D length test.
    #[test]
    fn desired_facing_along_is_what_set_desired_facing_stores() {
        assert_eq!(desired_facing_along(Vec3::new(0.0005, 0.0005, 0.0005)), None);
        assert_eq!(desired_facing_along(Vec3::new(0.0, 0.0, 0.002)), Some(EAST));
        for d in [
            Vec3::new(3.0, 4.0, 12.0),
            Vec3::new(-2.0, 0.5, 0.0),
            Vec3::new(0.0, 0.0, -7.0),
        ] {
            let whole = set_desired_facing(d, NORTH, false, true, true);
            assert_eq!(desired_facing_along(d), Some(whole.desired()), "{d:?}");
        }
    }

    /// Idle and not drawn (+0x74 clear, 0x00A63978): state 4, whether a root-motion clip is held or not.
    #[test]
    fn set_desired_facing_idle_and_not_drawn_turns() {
        assert_eq!(
            set_desired_facing(EAST, NORTH, true, false, false),
            DesiredFacing::Turn(EAST)
        );
        assert_eq!(
            set_desired_facing(EAST, NORTH, true, false, true),
            DesiredFacing::Turn(EAST)
        );
    }

    /// Idle, drawn and no root-motion clip held (the animation set's +0xC0 zero, 0x00A63980): state 4.
    #[test]
    fn set_desired_facing_idle_drawn_with_no_clip_turns() {
        assert_eq!(
            set_desired_facing(EAST, NORTH, true, true, false),
            DesiredFacing::Turn(EAST)
        );
    }

    /// Idle, drawn and a root-motion clip held (0x00A63987): the state is kept, the desired facing stored.
    #[test]
    fn set_desired_facing_drawn_with_a_clip_held_keeps_the_state() {
        let r = set_desired_facing(EAST, NORTH, true, true, true);
        assert_eq!(r, DesiredFacing::Held(EAST));
        assert_eq!(r.desired(), EAST);
    }

    /// Not idle (+0xF0 not 0, 0x00A63972): the state is kept whatever the angle and the gate; the desired facing stored.
    #[test]
    fn set_desired_facing_not_idle_keeps_the_state() {
        for (drawn, held) in [(false, false), (true, false), (true, true)] {
            assert_eq!(
                set_desired_facing(EAST, NORTH, false, drawn, held),
                DesiredFacing::Held(EAST)
            );
        }
        // Within the turn angle it is faced, not held, whatever the state.
        assert!(matches!(
            set_desired_facing(NORTH, NORTH, false, true, true),
            DesiredFacing::Faced(_)
        ));
    }

    /// 0x00A6349E: straight into a wall's face with a unit heading d is 0.65 (0x00B596D8), the most a unit heading is cut: the
    /// factor is 1 - 0.65, never 0.
    #[test]
    fn slope_factor_0x00a63450_unit_heading_is_cut_by_at_most_the_slope_cut() {
        let factor = slope_factor(Vec3::new(0.0, -1.0, 0.0), Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(factor, 1.0 - SLOPE_CUT as f32);
        assert!(factor > 0.0);
    }

    /// 0x00821A40: group 4 (table entry 0, 0x00B270E8) on either side, neither in 3, collides.
    #[test]
    fn a_pair_with_a_controller_group_collides() {
        assert!(actors_collide(4, 4));
        assert!(actors_collide(4, 5));
        assert!(actors_collide(0, 4));
    }

    /// 0x00821A40: groups 1 and 6 (table entries 1 and 2) collide from either side of the pair.
    #[test]
    fn a_pair_with_a_particle_group_collides_from_either_side() {
        assert!(actors_collide(1, 5));
        assert!(actors_collide(5, 1));
        assert!(actors_collide(6, 0));
        assert!(actors_collide(0, 6));
        assert!(actors_collide(1, 6));
    }

    /// 0x00821A40: the loop runs out (0x00821A9B) when neither group is in {4, 1, 6}: the pair is filtered.
    #[test]
    fn a_pair_with_no_group_in_the_table_is_filtered() {
        assert!(!actors_collide(5, 5));
        assert!(!actors_collide(0, 2));
        assert!(!actors_collide(0, 0));
        assert!(!actors_collide(7, 2));
    }

    /// 0x00821A40: group 3 on either side filters the pair, whatever the other is (0x00821A82, 0x00821A88).
    #[test]
    fn group_three_on_either_side_filters_the_pair() {
        assert!(!actors_collide(4, 3));
        assert!(!actors_collide(3, 4));
        assert!(!actors_collide(3, 1));
        assert!(!actors_collide(6, 3));
        assert!(!actors_collide(3, 3));
    }

    /// 0x00821A40: the groups compare as 16-bit words (MOVZX AX, CMP SI/DX): 0xFFFF is no table entry.
    #[test]
    fn groups_compare_as_sixteen_bit_words() {
        assert!(!actors_collide(-1, -1));
        assert!(actors_collide(-1, 4));
        assert!(!actors_collide(-1, 3));
    }

    /// A drive steps along its desired direction by the speed times the frame, with no waypoint to reach or stop at (a one-metre
    /// path's step was cut at the metre and ended at a cell not walkable).
    #[test]
    fn a_drive_steps_along_its_direction_with_no_end() {
        let mut at = Vec2::new(3.0, 4.0);
        for _ in 0..1000 {
            at = step_position(at, Vec2::new(1.0, 0.0), 3.5 * 0.01, |_| None).position;
        }
        assert!((at.x - 38.0).abs() < 1e-2 && (at.y - 4.0).abs() < 1e-2, "{at:?}");
    }

    /// `StepPosition` (0x00A63D50): the position goes on along the move direction by the step, x and y each.
    #[test]
    fn step_position_0x00a63d50_moves_along_the_direction_by_the_step() {
        let stepped = step_position(Vec2::new(3.0, 4.0), Vec2::new(0.6, 0.8), 2.0, |_| None);
        assert_eq!(stepped.position, Vec2::new(3.0 + 2.0 * 0.6, 4.0 + 2.0 * 0.8));
    }

    /// The step is `SlopeFactor`'s answer (0x00A63D9D) for `StepLength` (0x00A63D80) of the speed `UpdateSpeed` (0x00A63D75)
    /// has just set.
    #[test]
    fn step_position_0x00a63d50_steps_by_the_slope_factor_of_the_step_length_of_the_new_speed() {
        let ms = 16;
        let speed = update_speed(0.0, 3.5, ms, false, 1.0);
        let mut controller = movement_controller::MovementController::<()> {
            motion: Motion::Moving,
            running: true,
            speed,
            ..Default::default()
        };
        let direction = Vec2::new(1.0, 0.0);
        let normal = Vec3::new(-0.5, 0.0, 0.866);
        let step = controller.slope_factor(step_length(speed, ms), normal, direction.extend(0.0), false);
        let factor = slope_factor(normal, direction.extend(0.0));
        assert_eq!(step, step_length(speed, ms) * factor);
        let stepped = step_position(Vec2::new(0.0, 0.0), direction, step, |_| None);
        assert_eq!(stepped.position, Vec2::new(step_length(speed, ms) * factor, 0.0));
    }

    /// Each lane's offset is the step times the direction rounded to a float (0x00A63DB5..0x00A63DC5), added as a float
    /// (`ADDPS` 0x00A63DCE).
    #[test]
    fn step_position_0x00a63d50_rounds_the_offset_then_adds_as_floats() {
        let (here, step, direction) = (Vec2::new(1.1, -7.3), 0.123_456_f32, Vec2::new(0.3, 0.9539));
        let stepped = step_position(here, direction, step, |_| None);
        let x = here.x + (step * direction.x);
        let y = here.y + (step * direction.y);
        assert_eq!(stepped.position.x.to_bits(), x.to_bits());
        assert_eq!(stepped.position.y.to_bits(), y.to_bits());
    }

    /// `SlopeFactor` is given the move direction (+0x80) as its heading: climbing along it cuts the step though the facing
    /// runs across the slope.
    #[test]
    fn step_position_0x00a63d50_slope_heading_is_the_move_direction() {
        let mut controller = movement_controller::MovementController::<()> {
            motion: Motion::Moving,
            running: true,
            orientation: Vec3::Y,
            ..Default::default()
        };
        let normal = Vec3::new(-0.5, 0.0, 0.866);
        let direction = Vec2::new(1.0, 0.0);
        let step = controller.slope_factor(1.0, normal, direction.extend(0.0), false);
        assert_eq!(step, slope_factor(normal, direction.extend(0.0)));
        assert!(step < 1.0);
        assert_eq!(slope_factor(normal, controller.orientation), 1.0);
    }

    /// With a move target, the desired facing is `SetDesiredFacing`'s of the direction to the target from the position
    /// just stepped to (the frame passed at 0x00A63DDD after it was written at 0x00A63DD1).
    #[test]
    fn step_position_0x00a63d50_faces_the_target_from_the_position_stepped_to() {
        let target = Vec2::new(1.0, 5.0);
        let mut asked_from = None;
        let stepped = step_position(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), 1.0, |from| {
            asked_from = Some(from);
            Some(Vec3::new(target.x - from.x, target.y - from.y, 0.0))
        });
        assert_eq!(asked_from, Some(Vec2::new(1.0, 0.0)));
        assert_eq!(stepped.desired_facing, Some(Vec2::new(0.0, 1.0)));
    }

    /// A direction to the target too short to have a facing clears the desired facing to zero (0x00A63999).
    #[test]
    fn step_position_0x00a63d50_too_short_a_target_direction_clears_the_facing() {
        for toward in [
            Vec3::ZERO,
            Vec3::new(crate::math::NO_DIRECTION_SQUARED.sqrt() * 0.5, 0.0, 0.0),
        ] {
            let stepped = step_position(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), 1.0, |_| Some(toward));
            assert_eq!(stepped.desired_facing, Some(Vec2::ZERO), "{toward:?}");
        }
    }

    /// With no move target (0x00A63DDB) the desired facing is left: none is answered.
    #[test]
    fn step_position_0x00a63d50_no_move_target_leaves_the_facing() {
        let stepped = step_position(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), 1.0, |_| None);
        assert_eq!(stepped.desired_facing, None);
    }

    /// `SetDesiredFacing` from a stepping controller (not idle, 0x00A63972) keeps the facing and begins no standing turn,
    /// however far off it is.
    #[test]
    fn step_position_0x00a63d50_set_desired_facing_begins_no_standing_turn() {
        let set = set_desired_facing(Vec3::new(-1.0, 0.0, 0.0), Vec3::Y, false, false, false);
        assert_eq!(set, DesiredFacing::Held(Vec3::new(-1.0, 0.0, 0.0)));
    }

    /// A step of zero (a slope factor of 0) leaves the position; the facing toward a move target is still set.
    #[test]
    fn step_position_0x00a63d50_zero_step_stays_and_still_faces_the_target() {
        let here = Vec2::new(2.0, 3.0);
        let stepped = step_position(here, Vec2::new(1.0, 0.0), 0.0, |_| Some(Vec3::new(0.0, -2.0, 0.0)));
        assert_eq!(stepped.position, here);
        assert_eq!(stepped.desired_facing, Some(Vec2::new(0.0, -1.0)));
    }

    /// `TurnTowardMovement` (0x00A63DF7) runs after the step, toward the desired facing the step set.
    #[test]
    fn step_position_0x00a63d50_turn_follows_the_facing_the_step_set() {
        let stepped = step_position(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), 1.0, |_| {
            Some(Vec3::new(0.0, 3.0, 0.0))
        });
        let mut controller = movement_controller::MovementController::<()> {
            motion: Motion::Moving,
            desired_facing: Vec3::new(1.0, 0.0, 0.0),
            ..Default::default()
        };
        if let Some(facing) = stepped.desired_facing {
            controller.desired_facing = facing.extend(0.0);
        }
        assert_eq!(controller.turn_target(None), Some(Vec3::new(0.0, 1.0, 0.0)));
    }

    /// `TurnTowardMovement` is given the frame the step wrote (0x00A63DD1, pushed at 0x00A63DF4): with a move target it turns
    /// toward the target from the position stepped to, not the one stepped from.
    #[test]
    fn step_position_0x00a63d50_turn_aims_at_the_target_from_the_position_stepped_to() {
        let target = Vec3::new(1.0, 5.0, 0.0);
        let here = Vec2::new(0.0, 0.0);
        let stepped = step_position(here, Vec2::new(1.0, 0.0), 1.0, |from| {
            Some(crate::ai::strafe::direction_to_target(from.extend(0.0), target))
        });
        let controller = movement_controller::MovementController::<()> {
            motion: Motion::Moving,
            desired_facing: Vec3::new(1.0, 0.0, 0.0),
            ..Default::default()
        };
        let aim = crate::ai::strafe::direction_to_target(stepped.position.extend(0.0), target);
        assert_eq!(aim, Vec3::new(0.0, 1.0, 0.0));
        assert_ne!(aim, crate::ai::strafe::direction_to_target(here.extend(0.0), target));
        assert_eq!(controller.turn_target(Some(aim)), Some(Vec3::new(0.0, 1.0, 0.0)));
    }

    /// The speed eases at 8 m/s a second (`UpdateSpeed`): from rest to a 3.5 m/s run in 0.44 s, covering 0.77 m, not 3.5 m/s
    /// at once; and it never passes the speed wanted, up or down.
    #[test]
    fn the_set_off_eases_at_eight_metres_a_second_squared() {
        let dt = 1.0 / 100.0;
        let (mut speed, mut covered) = (0.0_f32, 0.0_f32);
        for frame in 1..=20 {
            speed = eased_speed(speed, 3.5, dt);
            covered += speed * dt;
            if frame == 10 {
                assert!((speed - 0.8).abs() < 1e-5, "{speed}");
            }
        }
        assert!((speed - 1.6).abs() < 1e-5 && covered < 0.2, "{speed} {covered}");
        for _ in 0..100 {
            speed = eased_speed(speed, 3.5, dt);
        }
        assert_eq!(speed, 3.5);
        assert_eq!(eased_speed(0.2, 0.0, 1.0), 0.0);
        assert!((eased_speed(3.5, 0.0, dt) - 3.42).abs() < 1e-5);
    }

    /// 0x00A63F84: a path with no points answers done and writes neither the position nor the direction.
    #[test]
    fn a_path_with_no_points_is_done_and_writes_nothing() {
        let a = advance_along_path(Vec2::new(1.0, 2.0), &[], 0, 0.0, 0.1, Vec2::new(0.3, 0.2), false);
        assert!(a.done && !a.passed);
        assert_eq!(a.position, Vec2::new(1.0, 2.0));
        assert_eq!(
            a.direction,
            Vec2::new(0.3, 0.2),
            "not normalised: no direction is written"
        );
    }

    /// 0x00A63F99, 0x00A64034: an index at the count or past it steps nothing and blends the old direction with itself; done
    /// only at the count exactly.
    #[test]
    fn an_index_past_the_path_steps_nothing_and_is_done_only_at_the_count() {
        let path = [Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0)];
        let at = advance_along_path(Vec2::new(0.5, 0.5), &path, 2, 0.0, 0.1, Vec2::new(0.0, 2.0), false);
        assert!(at.done && !at.passed);
        assert_eq!(at.position, Vec2::new(0.5, 0.5));
        assert!(
            at.direction.x == 0.0 && (at.direction.y - 1.0).abs() < 1e-6,
            "the old direction, normalised"
        );
        let past = advance_along_path(Vec2::new(0.5, 0.5), &path, 3, 0.0, 0.1, Vec2::new(0.0, 2.0), false);
        assert!(!past.done && !past.passed);
        assert_eq!(past.position, Vec2::new(0.5, 0.5));
        assert!(past.direction.x == 0.0 && (past.direction.y - 1.0).abs() < 1e-6);
    }

    /// 0x00A642E8..0x00A6433F: a waypoint no farther than the step is taken: the position on it, the index moved on, the aim
    /// at the next waypoint from the old position; at the last, `AdvanceWaypoint` refuses, the aim is at it and the path done.
    #[test]
    fn a_waypoint_within_the_step_is_taken_and_aimed_past() {
        let path = [Vec2::new(0.0, 0.0), Vec2::new(1.1, 1.0), Vec2::new(5.0, 1.0)];
        let near = aim_along_path(Vec2::new(1.0, 1.0), &path, 1, 0.0, 0.2, Vec2::new(0.0, 1.0));
        assert_eq!(near.position, Vec2::new(1.1, 1.0));
        assert!(near.passed && !near.done);
        assert_eq!(near.direction, Vec2::new(1.0, 0.0));
        // A step exactly the distance takes it (`step < distance` fails).
        let exact = aim_along_path(
            Vec2::new(0.0, 0.0),
            &[Vec2::new(0.0, 0.0), Vec2::new(3.0, 4.0), Vec2::new(3.0, 5.0)],
            1,
            0.0,
            5.0,
            Vec2::new(1.0, 0.0),
        );
        assert!(exact.passed && !exact.done);
        assert_eq!(exact.position, Vec2::new(3.0, 4.0));
        let last = aim_along_path(
            Vec2::new(0.95, 0.05),
            &[Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0)],
            1,
            0.0,
            0.1,
            Vec2::new(0.0, 1.0),
        );
        assert_eq!(last.position, Vec2::new(1.0, 0.0));
        assert!(last.passed && last.done);
        let Vec3 { x, y, z: _ } = Vec3::new(1.0 - 0.95, 0.0 - 0.05, 0.0).normalized();
        assert_eq!(
            last.direction,
            Vec2::new(x, y),
            "at the last the aim is at the waypoint itself"
        );
    }

    /// 0x00A6420A..0x00A64247: a farther waypoint is stepped toward by the step along its unit ground direction; the index
    /// does not move and the path is not done.
    #[test]
    fn a_farther_waypoint_is_stepped_toward_by_the_step() {
        let far = aim_along_path(
            Vec2::new(0.0, 0.0),
            &[Vec2::new(0.0, 0.0), Vec2::new(3.0, 4.0)],
            1,
            0.0,
            1.0,
            Vec2::new(0.0, 1.0),
        );
        assert!(!far.passed && !far.done);
        let Vec3 { x, y, z: _ } = Vec3::new(3.0, 4.0, 0.0).normalized();
        assert_eq!(far.position, Vec2::new(x * 1.0, y * 1.0));
        assert_eq!(far.direction, Vec2::new(x, y));
    }

    /// 0x00A63F40: within half a metre of a waypoint that is not the last, the aim is at the one after (the step still goes
    /// toward the current one); at the last, or farther, at the current.
    #[test]
    fn the_follower_looks_past_a_waypoint_within_half_a_metre() {
        let path = [Vec2::new(0.0, 0.0), Vec2::new(0.4, 0.0), Vec2::new(0.4, 5.0)];
        let a = aim_along_path(Vec2::new(0.0, 0.0), &path, 1, 0.0, 0.05, Vec2::new(1.0, 0.0));
        assert!((a.position.x - 0.05).abs() < 1e-6 && a.position.y.abs() < 1e-6);
        assert!(
            (a.direction.x - 0.4 / (0.4_f32.hypot(5.0))).abs() < 1e-6,
            "{:?}",
            a.direction
        );
        assert!(!a.passed);
        let far = aim_along_path(Vec2::new(-1.0, 0.0), &path, 1, 0.0, 0.05, Vec2::new(1.0, 0.0));
        assert_eq!(far.direction, Vec2::new(1.0, 0.0));
        let last = aim_along_path(Vec2::new(0.4, 4.8), &path, 2, 0.0, 0.05, Vec2::new(1.0, 0.0));
        assert_eq!(last.direction, Vec2::new(0.0, 1.0));
        // At exactly [`LOOK_PAST`] the aim stays on the waypoint (the test is strictly under, 0x00A6424E).
        let edge = [
            Vec2::new(0.0, 0.0),
            Vec2::new(LOOK_PAST, 0.0),
            Vec2::new(LOOK_PAST, 5.0),
        ];
        let at_edge = aim_along_path(Vec2::new(0.0, 0.0), &edge, 1, 0.0, 0.05, Vec2::new(0.0, 1.0));
        assert_eq!(at_edge.direction, Vec2::new(1.0, 0.0));
    }

    /// 0x00A64128..0x00A64157: at the last waypoint a stop radius above the distance takes it at once: the creature set on
    /// it, the path done, the aim the kept one. Not at a radius equal to the distance, nor at a waypoint that is not the last.
    #[test]
    fn the_stop_radius_takes_the_last_waypoint_early() {
        let path = [Vec2::new(0.0, 0.0), Vec2::new(3.0, 0.0)];
        let early = aim_along_path(Vec2::new(2.8, 0.0), &path, 1, 0.5, 0.01, Vec2::new(0.0, 1.0));
        assert_eq!(early.position, Vec2::new(3.0, 0.0));
        assert!(early.passed && early.done);
        assert_eq!(
            early.direction,
            Vec2::new(0.0, 1.0),
            "the kept aim, not toward the waypoint"
        );
        let none = aim_along_path(Vec2::new(2.8, 0.0), &path, 1, 0.0, 0.01, Vec2::new(1.0, 0.0));
        assert!(!none.passed && !none.done);
        let equal = aim_along_path(Vec2::new(2.5, 0.0), &path, 1, 0.5, 0.01, Vec2::new(0.0, 1.0));
        assert!(!equal.passed && !equal.done);
        let not_last = aim_along_path(
            Vec2::new(2.8, 0.0),
            &[Vec2::new(0.0, 0.0), Vec2::new(3.0, 0.0), Vec2::new(6.0, 0.0)],
            1,
            0.5,
            0.01,
            Vec2::new(0.0, 1.0),
        );
        assert!(!not_last.passed && !not_last.done);
    }

    /// 0x00A641FB, 0x00A642D9: a step below 0 with the waypoint at no distance neither steps nor takes it: the creature stays
    /// and the aim is the kept one. With the waypoint away, a step below 0 goes backward along its direction.
    #[test]
    fn a_negative_step_at_the_waypoint_stays_and_keeps_the_aim() {
        let path = [Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0), Vec2::new(2.0, 1.0)];
        let on = aim_along_path(Vec2::new(1.0, 1.0), &path, 1, 0.0, -0.1, Vec2::new(0.0, 1.0));
        assert_eq!(on.position, Vec2::new(1.0, 1.0));
        assert_eq!(on.direction, Vec2::new(0.0, 1.0));
        assert!(!on.passed && !on.done);
        let away = aim_along_path(
            Vec2::new(0.0, 0.0),
            &[Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0)],
            1,
            0.0,
            -0.1,
            Vec2::new(0.0, 1.0),
        );
        assert_eq!(away.position, Vec2::new(-0.1, 0.0));
        assert!(!away.passed && !away.done);
    }

    /// 0x00A640B9..0x00A640F9: the distance is the root of the squared ground length rounded to a float; a step of exactly it
    /// takes the waypoint, a step one float under it steps toward it.
    #[test]
    fn the_distance_is_the_root_of_the_float_squared_ground_length() {
        let to = Vec2::new(0.1_f32, 0.2_f32);
        let d = ((f64::from(to.x) * f64::from(to.x) + f64::from(to.y) * f64::from(to.y)) as f32).sqrt();
        let path = [Vec2::new(0.0, 0.0), to, Vec2::new(1.0, 1.0)];
        assert!(aim_along_path(Vec2::new(0.0, 0.0), &path, 1, 0.0, d, Vec2::new(1.0, 0.0)).passed);
        let under = f32::from_bits(d.to_bits() - 1);
        assert!(!aim_along_path(Vec2::new(0.0, 0.0), &path, 1, 0.0, under, Vec2::new(1.0, 0.0)).passed);
    }

    /// 0x00A63FD7..0x00A6401E, 0x00A64161..0x00A641E0: the move direction is `Normalized((1 - a) old + a aim)`, `a` being
    /// `1 - 0.9^ceil(step / 0.075)`.
    #[test]
    fn the_heading_is_blended_into_the_last_one() {
        // A step of 0.05 is one unit, 0.1 two, 0 none.
        assert_eq!(heading_blend(0.05), 1.0 - BLEND_KEEP);
        assert_eq!(heading_blend(0.075), 1.0 - BLEND_KEEP);
        assert_eq!(heading_blend(0.1), 1.0 - BLEND_KEEP * BLEND_KEEP);
        assert_eq!(heading_blend(0.0), 0.0);
        let path = [Vec2::new(0.0, 0.0), Vec2::new(0.0, 10.0)];
        let blended = advance_along_path(Vec2::new(0.0, 0.0), &path, 1, 0.0, 0.05, Vec2::new(1.0, 0.0), false);
        let a = heading_blend(0.05);
        let Vec3 { x, y, z: _ } = Vec3::new((1.0 - a) * 1.0 + a * 0.0, (1.0 - a) * 0.0 + a * 1.0, 0.0).normalized();
        assert_eq!(blended.direction, Vec2::new(x, y));
        // A direction already along the aim stays.
        let held = advance_along_path(Vec2::new(0.0, 0.0), &path, 1, 0.0, 0.05, Vec2::new(0.0, 1.0), false);
        assert!((held.direction.y - 1.0).abs() < 1e-6 && held.direction.x.abs() < 1e-6);
    }

    /// 0x00A64045..0x00A6409E: a path's first call takes the aim whole, and the aim kept for the branches that neither step
    /// nor look on is `Normalized(waypoint - old direction)`.
    #[test]
    fn a_paths_first_call_takes_the_aim_whole() {
        let path = [Vec2::new(0.0, 0.0), Vec2::new(0.0, 10.0)];
        let fresh = advance_along_path(Vec2::new(0.0, 0.0), &path, 1, 0.0, 0.05, Vec2::new(1.0, 0.0), true);
        assert_eq!(fresh.direction, Vec2::new(0.0, 1.0));
        let stop = [Vec2::new(0.0, 0.0), Vec2::new(3.0, 0.0)];
        let early = advance_along_path(Vec2::new(2.8, 0.0), &stop, 1, 0.5, 0.01, Vec2::new(0.0, 1.0), true);
        assert!(early.done);
        let kept = Vec3::new(3.0 - 0.0, 0.0 - 1.0, 0.0).normalized();
        let Vec3 { x, y, z: _ } = kept.normalized();
        assert_eq!(early.direction, Vec2::new(x, y));
    }

    /// 0x00451A30 through the follower: a direction too short is (1, 0): standing on the last waypoint aims along x, and a
    /// blend that sums to nothing (no old direction, no weight on the aim) is x.
    #[test]
    fn a_direction_too_short_is_along_x() {
        let on = aim_along_path(
            Vec2::new(1.0, 1.0),
            &[Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)],
            1,
            0.0,
            0.1,
            Vec2::new(0.0, 1.0),
        );
        assert!(on.done);
        assert_eq!(on.direction, Vec2::new(1.0, 0.0));
        let none = advance_along_path(
            Vec2::new(0.0, 0.0),
            &[Vec2::new(0.0, 0.0), Vec2::new(0.0, 5.0)],
            1,
            0.0,
            0.0,
            Vec2::new(0.0, 0.0),
            false,
        );
        assert_eq!(none.direction, Vec2::new(1.0, 0.0));
    }

    const STRAIGHT: [Vec2; 2] = [Vec2::new(0.0, 0.0), Vec2::new(0.0, 10.0)];

    /// A frame of `FollowPath` on `path` from the origin with `remaining` left: no anim controller, a step of 0.1 uncut,
    /// heading +y, no move target.
    fn follow_input(path: &[Vec2], remaining: f32) -> FollowPathInput<'_> {
        FollowPathInput {
            remaining,
            guard: None,
            travel_left: 0.0,
            here: Vec2::new(0.0, 0.0),
            path,
            next: 1,
            stop_radius: 0.0,
            step: 0.1,
            slope: 1.0,
            previous: Vec2::new(0.0, 1.0),
            fresh: false,
            target_direction: None,
        }
    }

    fn near(a: Vec2, b: Vec2) -> bool {
        (a.x - b.x).abs() < 1e-5 && (a.y - b.y).abs() < 1e-5
    }

    /// 0x00A6436B, 0x00A6438D: the travel left counts only with an anim controller whose guard is under the distance left.
    #[test]
    fn the_travel_counts_only_under_an_anim_controllers_guard() {
        let band = |guard: Option<f32>| {
            follow_path(FollowPathInput {
                guard,
                travel_left: 0.1,
                ..follow_input(&STRAIGHT, 0.05)
            })
            .stop
        };
        assert!(band(Some(0.02)));
        assert!(!band(None), "no anim controller");
        assert!(!band(Some(0.05)), "a guard equal to the distance");
        assert!(!band(Some(0.06)), "a guard over it");
        assert!(!band(Some(f32::NAN)), "a NaN guard");
    }

    /// 0x00A643D5: under the counted travel plus 1e-6 the controller stops; at or over it, or NaN, not by the band.
    #[test]
    fn the_band_stops_under_the_travel_left_plus_a_millionth() {
        let at = |remaining: f32| {
            follow_path(FollowPathInput {
                guard: Some(0.01),
                travel_left: 0.1,
                ..follow_input(&STRAIGHT, remaining)
            })
            .stop
        };
        assert!(at(0.09));
        assert!(at(0.1), "0.1 is under 0.1 + 1e-6");
        assert!(!at(0.100_002));
        assert!(!at(0.2));
        assert!(!at(f32::NAN));
        // Nothing counted: only a distance under the tolerance itself.
        assert!(follow_path(follow_input(&STRAIGHT, (STOP_BAND_EPSILON / 2.0) as f32)).stop);
        assert!(!follow_path(follow_input(&STRAIGHT, (STOP_BAND_EPSILON * 2.0) as f32)).stop);
    }

    /// 0x00A643F8: with no distance left above 0 nothing steps; the band's stop still applies.
    #[test]
    fn no_distance_left_steps_nothing() {
        let zero = follow_path(follow_input(&STRAIGHT, 0.0));
        assert_eq!(zero.step, None);
        assert!(zero.stop);
        let behind = follow_path(follow_input(&STRAIGHT, -1.0));
        assert_eq!(behind.step, None);
        assert!(behind.stop);
        let nan = follow_path(follow_input(&STRAIGHT, f32::NAN));
        assert_eq!(nan.step, None);
        assert!(!nan.stop);
        assert!(follow_path(follow_input(&STRAIGHT, 0.001)).step.is_some());
    }

    /// 0x00A63100, 0x00A64441: the follower steps by StepLength (speed x whole ms x 0.001) times the slope factor, which is
    /// the factor kept.
    #[test]
    fn the_follower_steps_by_the_step_length_times_the_slope() {
        assert!((step_length(3.5, 16) - 0.056).abs() < 1e-7);
        assert_eq!(step_length(3.5, 0), 0.0);
        let f = follow_path(FollowPathInput {
            step: step_length(2.0, 50),
            slope: 0.5,
            ..follow_input(&STRAIGHT, 10.0)
        });
        let step = f.step.unwrap();
        assert!(near(step.position, Vec2::new(0.0, 0.05)), "{:?}", step.position);
        assert_eq!(step.slope, 0.5);
        assert!(!f.stop);
    }

    /// 0x00A63100..0x00A63114: the speed times the whole ms times the double 0.001 at 0x00AE7118, rounded to a float
    /// once. 1.875 x 1000 is 1.875 by the double; by the float 0.001 (0.0010000000475) it would be 1.87500009, over half a
    /// float's step at 1.875, so a float factor would give the next float up.
    #[test]
    fn step_length_0x00a63100_multiplies_by_the_double_thousandth_and_rounds_once() {
        assert_eq!(step_length(1.875, 1000), 1.875);
        assert_ne!((1.875_f64 * 1000.0 * f64::from(0.001_f32)) as f32, 1.875);
        assert_eq!(step_length(2.0, 50), 0.1);
        assert_eq!(step_length(1.0, 1), 0.001);
    }

    /// 0x00A63106 `FIMUL dword`: the ms are a signed whole number taken as given; 0 steps nothing, a negative count steps
    /// backward.
    #[test]
    fn step_length_0x00a63100_takes_the_ms_as_a_signed_integer() {
        assert_eq!(step_length(3.5, 0), 0.0);
        assert_eq!(step_length(2.0, -50), -0.1);
        assert_eq!(step_length(2.0, 50), -step_length(2.0, -50));
    }

    /// 0x00A63100: only the speed (+0xE0) is read, its sign and size as they are: no clamp, no absolute value.
    #[test]
    fn step_length_0x00a63100_scales_the_speed_unclamped() {
        assert_eq!(step_length(-2.0, 50), -0.1);
        assert_eq!(step_length(1000.0, 1000), 1000.0);
        assert_eq!(step_length(0.0, 1000), 0.0);
    }

    /// 0x00A6345F: the band's stop comes before SlopeFactor, which finds state 3: the step is not cut and the factor is 1.
    #[test]
    fn the_band_frame_steps_uncut_by_the_slope() {
        let f = follow_path(FollowPathInput {
            guard: Some(0.0),
            travel_left: 1.0,
            slope: 0.5,
            ..follow_input(&STRAIGHT, 0.5)
        });
        assert!(f.stop);
        let step = f.step.unwrap();
        assert!(near(step.position, Vec2::new(0.0, 0.1)), "{:?}", step.position);
        assert_eq!(step.slope, 1.0);
    }

    /// 0x00A64476: the frame's target and the waypoint passed are the follower's.
    #[test]
    fn the_frames_target_is_the_followers() {
        let path = [Vec2::new(0.0, 0.0), Vec2::new(3.0, 4.0), Vec2::new(6.0, 4.0)];
        let f = follow_path(FollowPathInput {
            step: 1.0,
            previous: Vec2::new(1.0, 0.0),
            ..follow_input(&path, 7.0)
        });
        let a = advance_along_path(Vec2::new(0.0, 0.0), &path, 1, 0.0, 1.0, Vec2::new(1.0, 0.0), false);
        let step = f.step.unwrap();
        assert_eq!(step.position, a.position);
        assert_eq!(step.passed, a.passed);
        assert!(near(step.position, Vec2::new(0.6, 0.8)), "{:?}", step.position);
        assert!(!f.stop);
    }

    /// 0x00A64479..0x00A64484: the move direction is Normalized of the follower's answer, a move target or not.
    #[test]
    fn the_move_direction_is_the_followers_answer_normalised() {
        let input = FollowPathInput {
            previous: Vec2::new(1.0, 0.0),
            ..follow_input(&STRAIGHT, 10.0)
        };
        let a = advance_along_path(Vec2::new(0.0, 0.0), &STRAIGHT, 1, 0.0, 0.1, Vec2::new(1.0, 0.0), false);
        let unit = a.direction.extend(0.0).normalized().xy();
        let own = follow_path(input).step.unwrap();
        assert_eq!(own.move_dir, unit);
        assert!((own.move_dir.x.hypot(own.move_dir.y) - 1.0).abs() < 1e-6);
        assert!(
            own.move_dir.x > 0.0 && own.move_dir.y > 0.0,
            "blended: {:?}",
            own.move_dir
        );
        let aimed = follow_path(FollowPathInput {
            target_direction: Some(Vec3::new(-1.0, 0.0, 0.0)),
            ..input
        });
        assert_eq!(aimed.step.unwrap().move_dir, own.move_dir);
    }

    /// 0x00A6448B..0x00A644AF: the desired facing is SetDesiredFacing's of the move target's direction, else of the follower's.
    #[test]
    fn the_desired_facing_is_set_desired_facings_of_the_target_or_the_follower() {
        let own = follow_path(follow_input(&STRAIGHT, 10.0)).step.unwrap();
        assert!(
            near(own.desired_facing, Vec2::new(0.0, 1.0)),
            "{:?}",
            own.desired_facing
        );
        let facing = |target: Vec3| {
            follow_path(FollowPathInput {
                target_direction: Some(target),
                ..follow_input(&STRAIGHT, 10.0)
            })
            .step
            .unwrap()
            .desired_facing
        };
        assert!(near(facing(Vec3::new(-1.0, 0.0, 0.0)), Vec2::new(-1.0, 0.0)));
        // A target higher up: the ground part, normalised.
        let half = 0.5_f32.sqrt();
        assert!(near(facing(Vec3::new(0.6, -0.6, 0.53)), Vec2::new(half, -half)));
        // Straight up: Normalized of a zero ground part is +x.
        assert_eq!(facing(Vec3::new(0.0, 0.0, 1.0)), Vec2::new(1.0, 0.0));
        // Too short in 3-D: cleared.
        assert_eq!(facing(Vec3::new(0.0, 0.0, 0.0)), Vec2::new(0.0, 0.0));
    }

    /// 0x00A644B4..0x00A644BC: the follower's done stops the controller, the band apart, a waypoint passed or not.
    #[test]
    fn a_path_answered_done_stops_the_controller() {
        let path = [Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0)];
        let at = |next: usize| {
            follow_path(FollowPathInput {
                here: Vec2::new(0.95, 0.0),
                next,
                previous: Vec2::new(1.0, 0.0),
                ..follow_input(&path, 0.05)
            })
        };
        let reached = at(1);
        assert!(reached.stop && reached.step.unwrap().passed);
        let at_count = at(2);
        assert!(at_count.stop && !at_count.step.unwrap().passed);
        let going = follow_path(follow_input(&STRAIGHT, 10.0));
        assert!(!going.stop && going.step.is_some());
    }

    /// 0x00A63602 -> 0x00A63676: while a start clip plays the speed is the target at once, up or down, whatever the
    /// alignment.
    #[test]
    fn a_start_clip_takes_the_target_speed_at_once() {
        assert_eq!(update_speed(0.0, 3.5, 16, true, 1.0), 3.5);
        assert_eq!(update_speed(3.5, 1.5, 16, true, 1.0), 1.5);
        assert_eq!(update_speed(3.5, 1.5, 16, true, -1.0), 1.5);
        assert_eq!(update_speed(1.0, 3.5, 16, true, -1.0), 3.5);
    }

    /// 0x00A63613-0x00A6362E: a target above the speed is climbed by `ms` x 0.001 x 8 and never passed; a step that would
    /// pass it lands on it.
    #[test]
    fn a_higher_target_is_climbed_by_the_acceleration_and_not_passed() {
        let step = ms_seconds(16) * ACCELERATION;
        assert_eq!(update_speed(1.0, 3.5, 16, false, 1.0), 1.0 + step);
        assert_eq!(update_speed(0.0, 3.5, 16, false, 1.0), step);
        assert_eq!(update_speed(3.4, 3.5, 100, false, 1.0), 3.5);
    }

    /// 0x00A63681-0x00A636A4: a target at or below the speed, the alignment not negative, is come down to by the same step
    /// and not passed; a target equal to the speed leaves it.
    #[test]
    fn a_lower_target_is_come_down_to_by_the_acceleration_and_not_passed() {
        let step = ms_seconds(16) * ACCELERATION;
        assert_eq!(update_speed(3.5, 1.5, 16, false, 1.0), 3.5 - step);
        assert_eq!(update_speed(1.6, 1.5, 100, false, 1.0), 1.5);
        assert_eq!(update_speed(3.5, 3.5, 16, false, 1.0), 3.5);
    }

    /// 0x00A63669-0x00A63676: a target at or below the speed is taken at once where the alignment is under 0
    /// (0x00B190A4); an alignment of exactly 0 ramps, and a climb ramps whatever the alignment.
    #[test]
    fn a_negative_alignment_snaps_only_a_lower_target() {
        let step = ms_seconds(16) * ACCELERATION;
        assert_eq!(update_speed(3.5, 1.5, 16, false, -0.5), 1.5);
        assert_eq!(update_speed(3.5, 3.5, 16, false, -1.0), 3.5);
        assert_eq!(update_speed(3.5, 1.5, 16, false, 0.0), 3.5 - step);
        assert_eq!(update_speed(1.0, 3.5, 16, false, -1.0), 1.0 + step);
    }

    /// 0x00A635D1: the step counts the frame's whole milliseconds: 0 ms leaves the speed, and the step grows with `ms`.
    #[test]
    fn the_speed_step_counts_whole_milliseconds() {
        assert_eq!(update_speed(2.0, 3.5, 0, false, 1.0), 2.0);
        assert_eq!(update_speed(2.0, 1.5, 0, false, 1.0), 2.0);
        assert_eq!(
            update_speed(0.0, 10.0, 32, false, 1.0),
            2.0 * update_speed(0.0, 10.0, 16, false, 1.0)
        );
        assert_eq!(update_speed(0.0, 10.0, 16, false, 1.0), ms_seconds(16) * ACCELERATION);
    }

    /// 0x006BB890 and 0x00A65ED0 truncate, and keep no remainder.
    #[test]
    fn the_frame_time_is_truncated_to_whole_milliseconds() {
        assert_eq!(controller_ms(1.0 / 60.0), 16);
        assert_eq!(controller_ms(1.0 / 144.0), 6);
        assert_eq!(controller_ms(0.0009), 0);
        assert!((ms_seconds(16) - 0.016).abs() < 1e-7);
        assert_eq!(root_step_ms(16, 1.0), 16);
        assert_eq!(root_step_ms(16, 0.5), 8);
        assert_eq!(root_step_ms(1, 0.9), 0);
    }

    /// `CCCreature::UpdateMovement` (0x006BB890, 0x006BB8B0..0x006BB8B9): the float seconds times the double 1000.0 (0x00AEBC00),
    /// taken as a double, then truncated toward zero by `_ftol2_sse`; no rounding of the product to a float first.
    #[test]
    fn update_movement_truncates_the_double_product_of_the_seconds_and_1000() {
        assert_eq!(controller_ms(0.0), 0);
        assert_eq!(controller_ms(0.0169), 16);
        assert_eq!(controller_ms(0.999_9), 999);
        // Every float from 0 to a quarter second (by steps of 61 bits' units): the double's truncation.
        let mut bits = 0u32;
        while f32::from_bits(bits) < 0.25 {
            let s = f32::from_bits(bits);
            assert_eq!(controller_ms(s), (f64::from(s) * 1000.0).trunc() as i32, "{s:e}");
            bits += 61;
        }
        // Just under a whole millisecond the double's product stays under it.
        for n in 1..200 {
            let s = f32::from_bits((n as f32 / 1000.0).to_bits() - 1);
            assert_eq!(controller_ms(s), (f64::from(s) * 1000.0).trunc() as i32, "{s:e}");
        }
    }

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

    /// The tree's weights go to their targets at 4 a second, not at once (`SetNodeWeight` with blend 4.0: `SetLinear`
    /// 0x00815130 takes it as units a second), stepped by the frame's delta (`UpdateWeights` 0x00814340).
    #[test]
    fn the_movement_weights_go_at_four_a_second() {
        /// Fixture: a 60 Hz frame, a step of 1/15 of a unit.
        const FRAME: f32 = 1.0 / 60.0;
        let mut w = MoveTweens::at(MoveWeights {
            run: 1.0,
            straight: 1.0,
            left: 0.0,
            right: 0.0,
        });
        w.set(0.0, Some(0.5), Some((0.5, 0.0)));
        let now = w.update(FRAME);
        assert!((now.run - (1.0 - WEIGHT_RATE * FRAME)).abs() < 1e-6, "{}", now.run);
        assert!((now.straight - (1.0 - WEIGHT_RATE * FRAME)).abs() < 1e-6);
        assert!((now.left - WEIGHT_RATE * FRAME).abs() < 1e-6);
        assert_eq!(now.right, 0.0);
        // A quarter of a second takes a full unit; none passes its target.
        for _ in 0..15 {
            w.set(0.0, Some(0.5), Some((0.5, 0.0)));
            w.update(FRAME);
        }
        let now = w.weights();
        assert_eq!((now.run, now.straight, now.left), (0.0, 0.5, 0.5));
    }

    /// The tree steps its tweens every frame whether or not the controller set them (`UpdateWeights` 0x00814340 runs from the
    /// animation's update, the controller's `SetNodeWeight`s from the creature's): a weight set once goes on to its target on
    /// the frames after, and one the controller leaves unset (`runf` on a move not forward, the lean in combat) goes on to the
    /// target it last had, not held where it stood.
    #[test]
    fn the_movement_weights_go_on_between_the_controllers_sets() {
        /// Fixture: a tenth of a second, four tenths of a unit.
        const TENTH: f32 = 0.1;
        let mut w = MoveTweens::at(MoveWeights {
            run: 0.0,
            straight: 1.0,
            left: 0.0,
            right: 0.0,
        });
        w.set(1.0, Some(0.0), Some((1.0, 0.0)));
        w.update(TENTH);
        // The controller sets only the run from here (a move not forward, in combat).
        w.set(1.0, None, None);
        let now = w.update(TENTH);
        assert!(
            (now.straight - 0.2).abs() < 1e-6,
            "runf goes on toward its 0: {}",
            now.straight
        );
        assert!(
            (now.left - 0.8).abs() < 1e-6,
            "the lean goes on toward its 1: {}",
            now.left
        );
        // No set at all (a throttled frame, a stop): the tree's step alone ends the fades.
        let now = w.update(TENTH);
        assert_eq!((now.run, now.straight, now.left), (1.0, 0.0, 1.0));
        // A frame of no time (the game paused) moves nothing.
        w.set(0.0, Some(1.0), Some((0.0, 1.0)));
        assert_eq!(w.update(0.0), w.weights());
        assert_eq!(w.weights().run, 1.0);
    }

    /// A cycle's share is made of the tree's weights: the walk the rest of the run's times `runf` (all of `runf` where walk
    /// and run are not blended), the run the run's times `runf`, a lean side its weight times the run's.
    #[test]
    fn the_cycles_shares_are_made_of_the_tree_weights() {
        let w = MoveWeights {
            run: 0.75,
            straight: 0.5,
            left: 0.25,
            right: 0.5,
        };
        assert_eq!(MoveShare::Walk { blended: true }.of(w), 0.125);
        assert_eq!(MoveShare::Walk { blended: false }.of(w), 0.5);
        assert_eq!(MoveShare::Run.of(w), 0.375);
        assert_eq!(MoveShare::LeanLeft.of(w), 0.1875);
        assert_eq!(MoveShare::LeanRight.of(w), 0.375);
    }

    fn move_input(m: Vec3, d: Vec3, f: Vec3, speed: f32, strafing: bool) -> MoveInput {
        MoveInput {
            move_direction: m,
            desired_facing: d,
            facing: f,
            speed,
            strafing,
            ..MoveInput::default()
        }
    }

    const UP: Vec3 = Vec3::new(0.0, 1.0, 0.0);

    /// 0x00A6A0BD..0x00A6A127: a desired facing off the facing (their dot under 1.0) sets bit 4 for a z of facing x desired
    /// above 0, else bit 8; at the facing, or a NaN, neither; whatever the speed.
    #[test]
    fn the_turn_bits_read_the_side_of_the_desired_facing_whatever_the_speed() {
        for speed in [3.5, 0.0] {
            let left = compute_move_flags(&move_input(UP, Vec3::new(-1.0, 0.0, 0.0), UP, speed, false));
            assert!(left.turn_left && !left.turn_right && left.turning());
            let right = compute_move_flags(&move_input(UP, Vec3::new(1.0, 0.0, 0.0), UP, speed, false));
            assert!(right.turn_right && !right.turn_left);
        }
        // Straight behind: the z is 0, not above it: bit 8.
        let behind = compute_move_flags(&move_input(UP, Vec3::new(0.0, -1.0, 0.0), UP, 1.0, false));
        assert!(behind.turn_right && !behind.turn_left);
        let faced = compute_move_flags(&move_input(UP, UP, UP, 1.0, false));
        assert!(!faced.turning());
        let nan = compute_move_flags(&move_input(UP, Vec3::new(f32::NAN, 0.0, 0.0), UP, 1.0, false));
        assert!(!nan.turning());
    }

    /// `MovementAnimController::Update` 0x00A6BF00: no flags while the controller stands or stops (0x00A6BF22), even with a
    /// speed and a desired facing off the facing; `ComputeMoveFlags`'s while it moves or turns.
    #[test]
    fn update_0x00a6bf00_gives_no_flags_standing_or_stopping() {
        let input = move_input(UP, Vec3::new(-1.0, 0.0, 0.0), UP, 3.0, false);
        for motion in [Motion::Idle, Motion::Stopping] {
            assert_eq!(anim_move_flags(motion, &input), MoveFlags::NONE, "{motion:?}");
        }
        for motion in [Motion::Moving, Motion::Turning] {
            assert_eq!(
                anim_move_flags(motion, &input),
                compute_move_flags(&input),
                "{motion:?}"
            );
        }
    }

    /// 0x00A6BF29: bits 1, 2, 0x10 and 0x20 are motion (`UpdateMotion`); the turn bits and the height bit alone are not
    /// (`UpdateNoMotion`).
    #[test]
    fn update_0x00a6bf00_moves_on_the_way_and_strafe_bits_alone() {
        let none = MoveFlags::NONE;
        assert!(!none.moves());
        let mut motions = [none; 4];
        motions[0].forward = true;
        motions[1].backward = true;
        motions[2].strafe_left = true;
        motions[3].strafe_right = true;
        for motion in motions {
            assert!(motion.moves(), "{motion:?}");
        }
        let mut stills = [none; 3];
        stills[0].turn_left = true;
        stills[1].turn_right = true;
        stills[2].height_changed = true;
        for still in stills {
            assert!(!still.moves(), "{still:?}");
        }
    }

    /// 0x00A6A12E: the strafe's weight is 1 unless the strafe sets it, a call with no speed included.
    #[test]
    fn the_strafe_weight_is_one_unless_the_strafe_sets_it() {
        assert_eq!(
            compute_move_flags(&move_input(UP, UP, UP, 3.0, false)).strafe_weight,
            1.0
        );
        assert_eq!(
            compute_move_flags(&move_input(Vec3::new(1.0, 0.0, 0.0), UP, UP, 0.0, true)).strafe_weight,
            1.0
        );
        assert_eq!(
            compute_move_flags(&move_input(Vec3::new(1.0, 0.0, 0.0), UP, UP, 3.0, true)).strafe_weight,
            0.0
        );
    }

    /// 0x00A6A131: with no speed above 0 (none, under 0, NaN) only the turn bits are read.
    #[test]
    fn without_a_speed_only_the_turn_bits_are_set() {
        for speed in [0.0, -1.0, f32::NAN] {
            for strafing in [false, true] {
                let mut input = move_input(Vec3::new(1.0, 1.0, 0.0), Vec3::new(1.0, 0.0, 0.0), UP, speed, strafing);
                input.previous_z = 5.0;
                let f = compute_move_flags(&input);
                assert!(f.turn_right, "{speed} {strafing}");
                assert!(!f.forward && !f.backward && !f.strafe_left && !f.strafe_right && !f.height_changed);
                assert_eq!(f.strafe_weight, 1.0);
            }
        }
    }

    /// 0x00A6A22A..0x00A6A266: without the strafe, bit 1 where the move direction's dot with the desired facing is above 0,
    /// else bit 2 (a dot of 0 or a NaN too).
    #[test]
    fn without_the_strafe_forward_and_backward_are_the_way_against_the_desired_facing() {
        let ahead = compute_move_flags(&move_input(UP, UP, UP, 1.0, false));
        assert!(ahead.forward && !ahead.backward);
        let across = compute_move_flags(&move_input(Vec3::new(1.0, 0.0, 0.0), UP, UP, 1.0, false));
        assert!(across.backward && !across.forward, "a dot of 0 is backward");
        let back = compute_move_flags(&move_input(Vec3::new(0.0, -1.0, 0.0), UP, UP, 1.0, false));
        assert!(back.backward);
        let nan = compute_move_flags(&move_input(Vec3::new(f32::NAN, 0.0, 0.0), UP, UP, 1.0, false));
        assert!(nan.backward && !nan.forward);
    }

    /// 0x00A6A269..0x00A6A294: without the strafe, bit 0x40 where the height moved more than [`HEIGHT_CHANGE`] since the last
    /// input; exactly that much does not.
    #[test]
    fn a_height_moved_past_the_tolerance_sets_bit_0x40() {
        let at = |previous_z: f32| {
            let mut input = move_input(UP, UP, UP, 1.0, false);
            input.previous_z = previous_z;
            compute_move_flags(&input).height_changed
        };
        assert!(at(2e-6));
        assert!(at(-0.5));
        assert!(!at(HEIGHT_CHANGE));
        assert!(!at(0.0));
    }

    /// The weight the exe stores for a strafe `angle` on its ramps: the difference from the right angle over it, taken in
    /// double and rounded to a float once (0x00A6A19B..0x00A6A1D0).
    fn ramp(angle: f32) -> f32 {
        use crate::ai::strafe::STRAFE_RIGHT_ANGLE;
        ((STRAFE_RIGHT_ANGLE - f64::from(angle)).abs() / STRAFE_RIGHT_ANGLE) as f32
    }

    /// 0x00A6A163..0x00A6A19F: with the strafe an angle under 89 degrees between the move direction and the facing is bit 1
    /// alone of the two; the weight 1 under 1 degree, (90 - angle) / 90 from 1 degree (itself on the ramp).
    #[test]
    fn a_strafe_under_89_degrees_is_forward_with_the_forward_ramp() {
        use crate::ai::strafe::{STRAFE_FORWARD_UNDER, strafe};
        let ahead = compute_move_flags(&move_input(UP, UP, UP, 1.0, true));
        assert!(ahead.forward && !ahead.backward);
        assert_eq!(ahead.strafe_weight, 1.0);
        let slant = compute_move_flags(&move_input(Vec3::new(1.0, 1.0, 0.0), UP, UP, 1.0, true));
        let angle = Vec3::new(1.0, 1.0, 0.0).angle_between(UP);
        assert!(slant.forward && !slant.backward);
        assert_eq!(slant.strafe_weight, ramp(angle));
        assert!((slant.strafe_weight - 0.5).abs() < 1e-4);
        assert_eq!(strafe(0.5, 1.0).s, 1.0);
        assert_eq!(strafe(1.0, 1.0).s, ramp(1.0));
        assert_eq!(strafe(45.0, 1.0).s, 0.5);
        // One float past 1 degree: the difference is not rounded before the division.
        let past = f32::from_bits(1.0f32.to_bits() + 1);
        assert_eq!(strafe(past, 1.0).s, ramp(past));
        assert!(strafe(88.9, 1.0).forward && !strafe(STRAFE_FORWARD_UNDER, 1.0).forward);
    }

    /// 0x00A6A17F, 0x00A6A1A1..0x00A6A1AE, 0x00A6A1CE: from 89 to 91 degrees, or an angle that is not a number, neither bit 1
    /// nor bit 2, the weight 0.
    #[test]
    fn a_strafe_from_89_to_91_degrees_or_nan_is_neither_way_with_no_weight() {
        use crate::ai::strafe::{STRAFE_BACKWARD_OVER, STRAFE_FORWARD_UNDER, strafe};
        let side = compute_move_flags(&move_input(Vec3::new(1.0, 0.0, 0.0), UP, UP, 1.0, true));
        assert!(!side.forward && !side.backward);
        assert_eq!(side.strafe_weight, 0.0);
        for angle in [STRAFE_FORWARD_UNDER, 90.0, STRAFE_BACKWARD_OVER, f32::NAN] {
            let st = strafe(angle, 1.0);
            assert!(!st.forward && !st.backward && st.s == 0.0, "{angle}");
        }
    }

    /// 0x00A6A1B0..0x00A6A1CC: over 91 degrees bit 2 alone of the two; the weight (angle - 90) / 90 up to 179 degrees
    /// (itself on the ramp), 1 above.
    #[test]
    fn a_strafe_over_91_degrees_is_backward_with_the_backward_ramp() {
        use crate::ai::strafe::{STRAFE_BACK_FULL, strafe};
        let back = compute_move_flags(&move_input(Vec3::new(0.0, -1.0, 0.0), UP, UP, 1.0, true));
        assert!(back.backward && !back.forward);
        assert_eq!(back.strafe_weight, 1.0);
        let slant = compute_move_flags(&move_input(Vec3::new(1.0, -1.0, 0.0), UP, UP, 1.0, true));
        let angle = Vec3::new(1.0, -1.0, 0.0).angle_between(UP);
        assert!(slant.backward && !slant.forward);
        assert_eq!(slant.strafe_weight, ramp(angle));
        assert!((slant.strafe_weight - 0.5).abs() < 1e-4);
        assert!(strafe(91.1, 1.0).backward && !strafe(91.1, 1.0).forward);
        assert_eq!(strafe(135.0, 1.0).s, 0.5);
        assert_eq!(strafe(STRAFE_BACK_FULL, 1.0).s, ramp(STRAFE_BACK_FULL));
        assert_eq!(strafe(179.5, 1.0).s, 1.0);
    }

    /// 0x00A6A1D3..0x00A6A21C: strictly between 1 and 179 degrees the side is bit 0x10 for a z of way x facing under 0, else
    /// bit 0x20 (a z of 0 or a NaN too); at the ends, past them, or for a NaN angle, none.
    #[test]
    fn the_strafe_side_is_the_cross_products_sign_inside_the_ends() {
        use crate::ai::strafe::{STRAFE_BACK_FULL, strafe};
        let right = compute_move_flags(&move_input(Vec3::new(1.0, 1.0, 0.0), UP, UP, 1.0, true));
        assert!(right.strafe_right && !right.strafe_left);
        let left = compute_move_flags(&move_input(Vec3::new(-1.0, 1.0, 0.0), UP, UP, 1.0, true));
        assert!(left.strafe_left && !left.strafe_right);
        let back_left = compute_move_flags(&move_input(Vec3::new(-1.0, -1.0, 0.0), UP, UP, 1.0, true));
        assert!(back_left.strafe_left && !back_left.strafe_right && back_left.backward);
        let ahead = compute_move_flags(&move_input(UP, UP, UP, 1.0, true));
        assert!(!ahead.strafe_left && !ahead.strafe_right);
        let side = |angle: f32, z: f32| {
            let st = strafe(angle, z);
            (st.left, st.right)
        };
        assert_eq!(side(90.0, -0.1), (true, false));
        assert_eq!(side(90.0, 0.0), (false, true));
        assert_eq!(side(90.0, f32::NAN), (false, true));
        assert_eq!(side(1.0, -1.0), (false, false));
        assert_eq!(side(STRAFE_BACK_FULL, 1.0), (false, false));
        assert_eq!(side(179.5, 1.0), (false, false));
        assert_eq!(side(f32::NAN, 1.0), (false, false));
    }

    /// 0x00A6A146: the strafe reads neither the desired facing for forward and backward nor the height.
    #[test]
    fn the_strafe_reads_neither_the_desired_facing_nor_the_height() {
        let mut input = move_input(UP, Vec3::new(0.0, -1.0, 0.0), UP, 1.0, true);
        input.previous_z = 3.0;
        let f = compute_move_flags(&input);
        assert!(f.forward && !f.backward && !f.height_changed);
    }

    /// `Vector3::AngleBetween` (0x004D4C90) takes both vectors over the ground: a move direction with a z strafes by its
    /// ground part alone, while the dots of the turn and of the unstrafed way take the z in (0x00A6A0DC, 0x00A6A244).
    #[test]
    fn the_strafe_angle_is_over_the_ground_and_the_dots_take_the_height_in() {
        let climbing = compute_move_flags(&move_input(Vec3::new(0.0, 1.0, 5.0), UP, UP, 1.0, true));
        assert!(climbing.forward && !climbing.strafe_left && !climbing.strafe_right);
        assert_eq!(climbing.strafe_weight, 1.0);
        // The z products decide the dots: a turn dot brought to 1 by them is no turn, a way dot brought under 0 is backward.
        let level = compute_move_flags(&move_input(
            UP,
            Vec3::new(0.0, 0.5, 1.0),
            Vec3::new(0.0, 0.0, 1.0),
            1.0,
            false,
        ));
        assert!(!level.turning());
        let sinking = compute_move_flags(&move_input(
            Vec3::new(0.0, 1.0, -2.0),
            Vec3::new(0.0, 1.0, 1.0),
            UP,
            1.0,
            false,
        ));
        assert!(sinking.backward && !sinking.forward);
    }

    /// `UpdateStrafeWeights` (0x00A6B9B0) takes the bits and the weight as they come: straight ahead all on `walkf`, a pure
    /// sidestep to the right all on `walkfr`, a backward slant to the left shared by `walkb` and `walkbl`.
    #[test]
    fn the_strafe_leaves_take_the_flags_and_the_weight() {
        use crate::ai::strafe::weights;
        let ahead = compute_move_flags(&move_input(UP, UP, UP, 1.0, true));
        assert_eq!(weights(ahead.strafe()), [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let side = compute_move_flags(&move_input(Vec3::new(1.0, 0.0, 0.0), UP, UP, 1.0, true));
        assert_eq!(weights(side.strafe()), [0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
        let slant = compute_move_flags(&move_input(Vec3::new(-1.0, -1.0, 0.0), UP, UP, 1.0, true));
        let s = slant.strafe_weight;
        assert_eq!(weights(slant.strafe()), [0.0, 0.0, 0.0, s, 1.0 - s, 0.0]);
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

    /// MoveUpdate 0x007A9130: the search block's settling and count restart (see [`search_block`]).
    #[test]
    fn a_search_by_the_path_end_alone_neither_settles_nor_restarts_the_count() {
        // Flag 3: both, a search under way or not (a target that keeps moving restarts the search each update, 0x007A9240).
        // State 2: the settling, the count kept. The path's end alone, or a search under way asked again: neither.
        let block = |settles, restarts| SearchBlock { settles, restarts };
        assert_eq!(search_block(true, false), block(true, true));
        assert_eq!(search_block(false, true), block(true, false));
        assert_eq!(search_block(true, true), block(true, false));
        assert_eq!(search_block(false, false), block(false, false));
    }

    /// A corpse is placed plainly (ApplyRootMotion 0x006A3150, +0x420 set): the clip's x and y, the ground's z, never a z
    /// the clip or a table under it gives.
    #[test]
    fn a_dead_creatures_root_motion_is_a_plain_placement_at_the_ground() {
        assert_eq!(
            plain_placement(Vec3::new(-1.5, -3.3, 0.83), 0.0),
            Vec3::new(-1.5, -3.3, 0.0)
        );
    }

    /// Fixture: a frame's whole milliseconds.
    const FRAME_MS: i32 = 16;
    /// Fixture: a play rate of one half.
    const HALF_RATE: f32 = 0.5;
    /// Fixture: the milliseconds a frame of [`FRAME_MS`] makes at [`HALF_RATE`].
    const HALF_RATE_STEP_MS: i32 = 8;
    /// Fixture: the plain play rate.
    const PLAIN_RATE: f32 = 1.0;
    /// Fixture: a frame too short to step at a rate under 1 (a millisecond at nine tenths is under 1).
    const SHORT_FRAME_MS: i32 = 1;
    /// Fixture: nine tenths.
    const SLOW_RATE: f32 = 0.9;

    #[test]
    fn root_motion_update_0x00a65ed0_eases_by_the_ms_not_the_scaled_step() {
        // At a rate of one half a frame advances the clip half its ms, and the lerps' share is the whole ms over what is left (0x00A65F4C).
        assert_eq!(
            root_motion_update(FRAME_MS, HALF_RATE),
            Some(RootUpdate {
                step_ms: HALF_RATE_STEP_MS,
                lerp_ms: FRAME_MS
            })
        );
        assert_eq!(
            root_motion_update(FRAME_MS, PLAIN_RATE),
            Some(RootUpdate {
                step_ms: FRAME_MS,
                lerp_ms: FRAME_MS
            })
        );
        // A step under 1 returns before anything is eased (0x00A65F16).
        assert_eq!(root_motion_update(SHORT_FRAME_MS, SLOW_RATE), None);
    }

    #[test]
    fn the_lerp_closes_on_its_target_by_the_end_time() {
        let (from, target) = (Vec3::ZERO, Vec3::new(3.0, 0.0, 0.0));
        // A step of 17 ms with 341 ms left covers a twentieth of the way; the last step, all that is left.
        let p = lerp_toward(from, target, 17, 17, 341);
        assert!((p.x - 3.0 * 17.0 / 324.0).abs() < 1e-5, "{p:?}");
        let last = lerp_toward(from, target, 400, 17, 341);
        assert!(last.distance(target) < 1e-5, "a share capped at 1: {last:?}");
        // Past the end it holds.
        assert_eq!(
            lerp_toward(Vec3::new(1.0, 0.0, 0.0), target, 17, 341, 341),
            Vec3::new(1.0, 0.0, 0.0)
        );
        // Frames of 17 ms reach the target at the end.
        let (mut at, mut ms) = (from, 0);
        while ms < 341 {
            ms += 17;
            at = lerp_toward(at, target, 17, ms, 341);
        }
        assert!((at.x - target.x).abs() < 1e-4, "{at:?}");
    }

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

    /// `RootMotion::Update` (0x00A65ED0, 0x00A65F92-0x00A65FA4): a place at or within [`ROOT_EASE_EPSILON`] of its target is
    /// left where it is, whatever the share.
    #[test]
    fn root_motion_update_0x00a65ed0_leaves_a_place_on_its_target() {
        let from = Vec3::new(1.0, 2.0, 0.0);
        let target = from + Vec3::new(ROOT_EASE_EPSILON / 2.0, 0.0, 0.0);
        assert_eq!(lerp_toward(from, target, 100, 0, 100), from);
    }

    /// `RootMotion::Update` (0x00A65ED0, 0x00A65FB0): the place goes along `Vector3::Normalized` (0x00451A30) of what is left,
    /// which is (1, 0, 0) for a squared length of 1e-6 or less: half a millimetre short along +y, the whole share steps it half
    /// a millimetre along +x.
    #[test]
    fn root_motion_update_0x00a65ed0_steps_a_place_within_a_millimetre_along_x() {
        let target = Vec3::new(0.0, 0.0005, 0.0);
        let p = lerp_toward(Vec3::ZERO, target, 100, 0, 100);
        assert!((p.x - 0.0005).abs() < 1e-8 && p.y == 0.0 && p.z == 0.0, "{p:?}");
    }

    #[test]
    fn the_yaw_takes_the_shortest_way() {
        // 0x00A65ED0: from 170 to -170 degrees is 20 to the left across the half turn, not 340 to the right; half the
        // share is half of it.
        let from = Quat::from_yaw_pitch_roll(170.0, 0.0, 0.0);
        let half = lerp_yaw(from, -170.0, 25, 50, 100);
        assert!(
            (half.yaw() + 180.0).abs() < 1e-3 || (half.yaw() - 180.0).abs() < 1e-3,
            "{}",
            half.yaw()
        );
        let whole = lerp_yaw(from, -170.0, 50, 50, 100);
        assert!((whole.yaw() + 170.0).abs() < 1e-3, "{}", whole.yaw());
    }

    /// 0x00A65ED0: at or past the end the orientation stays; a turn left of 1e-6 degrees or less leaves it as it is.
    #[test]
    fn root_motion_update_0x00a65ed0_eases_nothing_past_the_end_or_when_faced() {
        let from = Quat::from_yaw_pitch_roll(40.0, 0.0, 0.0);
        assert_eq!(lerp_yaw(from, -90.0, 10, 100, 100), from);
        assert_eq!(lerp_yaw(from, 40.0, 10, 0, 100), from);
    }

    /// The loops take up where the last event 26 said, once; loops already running are left alone (0x00A69AD0).
    #[test]
    fn the_loops_restart_at_the_phase_a_clip_left_once() {
        let mut p = LeafPhase::default();
        p.set_from_text(" 15 ");
        assert_eq!(p.restart(true, 1.0, 0.0), None);
        assert_eq!(p.restart(true, 0.0, 0.0), Some(0.5));
        assert_eq!(p.restart(false, 0.0, 0.0), Some(0.0));
    }

    /// The travel left is the distance from the playhead to the clip's end, 0 without an anim controller, speed, clip or track.
    #[test]
    fn the_stop_clips_travel_left_is_the_distance_to_its_end() {
        let end = Vec3::new(0.0, 0.8, 0.0);
        assert!((stop_clip_travel_left(true, 3.0, Some((end, Some(Vec3::new(0.0, 0.0, 0.0))))) - 0.8).abs() < 1e-6);
        assert!((stop_clip_travel_left(true, 3.0, Some((end, Some(Vec3::new(0.0, 0.5, 0.0))))) - 0.3).abs() < 1e-6);
        assert_eq!(stop_clip_travel_left(false, 3.0, Some((end, Some(Vec3::ZERO)))), 0.0);
        assert_eq!(stop_clip_travel_left(true, 0.0, Some((end, Some(Vec3::ZERO)))), 0.0);
        assert_eq!(stop_clip_travel_left(true, 3.0, Some((end, None))), 0.0);
        assert_eq!(stop_clip_travel_left(true, 3.0, None), 0.0);
    }

    /// `StopClipTravelLeft` (0x00A636B0): no anim controller (+0x74 clear, 0x00A636C8; or none at +0x70's +0x10, 0x00A636E3)
    /// is 0 whatever the clip.
    #[test]
    fn stop_clip_travel_left_is_0_with_no_anim_controller() {
        assert_eq!(
            stop_clip_travel_left(false, 3.0, Some((Vec3::new(0.0, 0.8, 0.0), Some(Vec3::ZERO)))),
            0.0
        );
    }

    /// `StopClipTravelLeft` (0x00A636B0): the speed must be strictly above 0 (0x00A636CE `FCOMP`, `TEST AH,5; JP`): 0, under 0
    /// and NaN are 0.
    #[test]
    fn stop_clip_travel_left_is_0_unless_the_speed_is_above_0() {
        let clip = Some((Vec3::new(0.0, 0.8, 0.0), Some(Vec3::ZERO)));
        assert_eq!(stop_clip_travel_left(true, 0.0, clip), 0.0);
        assert_eq!(stop_clip_travel_left(true, -1.0, clip), 0.0);
        assert_eq!(stop_clip_travel_left(true, f32::NAN, clip), 0.0);
        assert!(stop_clip_travel_left(true, 0.01, clip) > 0.0);
    }

    /// `StopClipTravelLeft` (0x00A636B0): a clip read at its start (time 0, 0x00A636E5) leaves its whole travel, and one
    /// read further on (the held clip's own time, 0x00A6370C) leaves less.
    #[test]
    fn stop_clip_travel_left_is_the_whole_travel_at_the_start_and_less_further_on() {
        let end = Vec3::new(0.0, 0.8, 0.0);
        assert_eq!(stop_clip_travel_left(true, 3.0, Some((end, Some(Vec3::ZERO)))), 0.8);
        assert!((stop_clip_travel_left(true, 3.0, Some((end, Some(Vec3::new(0.0, 0.6, 0.0))))) - 0.2).abs() < 1e-6);
    }

    /// `StopClipTravelLeft` (0x00A636B0): no clip (no id and not stopping, 0x00A63704; or no node, 0x00A63714) is 0, and so is
    /// a clip with no gob translation track (0x00A63733).
    #[test]
    fn stop_clip_travel_left_is_0_with_no_clip_or_no_gob_track() {
        assert_eq!(stop_clip_travel_left(true, 3.0, None), 0.0);
        assert_eq!(
            stop_clip_travel_left(true, 3.0, Some((Vec3::new(0.0, 0.8, 0.0), None))),
            0.0
        );
    }

    /// `StopClipTravelLeft` (0x00A636B0) measures with `Vector4f::Distance` (0x004519D0): x, y and z, so height counts.
    #[test]
    fn stop_clip_travel_left_is_a_3d_distance() {
        assert_eq!(
            stop_clip_travel_left(true, 3.0, Some((Vec3::new(3.0, 0.0, 4.0), Some(Vec3::ZERO)))),
            5.0
        );
    }

    /// The text is `wcstol` base 0 over 30 (seconds), and a new start zeroes what an earlier clip left.
    #[test]
    fn the_phase_is_frames_at_30_and_a_start_clears_it() {
        let mut p = LeafPhase::default();
        for (text, secs) in [
            ("34", 34.0 / 30.0),
            ("4", 4.0 / 30.0),
            ("0x1E", 1.0),
            ("012", 10.0 / 30.0),
            ("x", 0.0),
        ] {
            p.set_from_text(text);
            assert_eq!(p.restart(false, 0.0, 0.0), Some(secs as f32), "{text}");
        }
        p.set_from_text("21");
        p.clear();
        assert_eq!(p.restart(false, 0.0, 0.0), Some(0.0));
    }

    /// `AdvanceWaypoint` (0x00A63E10): an index under the count less one moves on by exactly one (`SetNextWaypoint`
    /// 0x00A625F0 of `NextWaypoint` + 1), and the answer is true.
    #[test]
    fn advance_waypoint_moves_an_index_short_of_the_last_on_by_one() {
        assert_eq!(advance_waypoint(0, 4), Some(1));
        assert_eq!(advance_waypoint(1, 4), Some(2));
        assert_eq!(advance_waypoint(2, 4), Some(3));
        assert_eq!(advance_waypoint(0, 2), Some(1));
    }

    /// `AdvanceWaypoint` (0x00A63E10): at the last waypoint, or past it, the index is kept and the answer is false (the
    /// signed `JGE` at 0x00A63E4A).
    #[test]
    fn advance_waypoint_refuses_at_the_last_waypoint() {
        assert_eq!(advance_waypoint(3, 4), None);
        assert_eq!(advance_waypoint(4, 4), None);
        assert_eq!(advance_waypoint(7, 4), None);
    }

    /// `AdvanceWaypoint` (0x00A63E10): a path with no points refuses (`JLE` at 0x00A63E3E), whatever its index; one with a
    /// single point has no waypoint after it and refuses too.
    #[test]
    fn advance_waypoint_refuses_on_an_empty_or_single_point_path() {
        assert_eq!(advance_waypoint(0, 0), None);
        assert_eq!(advance_waypoint(1, 0), None);
        assert_eq!(advance_waypoint(0, 1), None);
    }

    /// `HasGobYaw` (0x00A394F0): a rotation sampled at the clip's length that is not a yaw (identity, or a pitch alone) is no turn;
    /// a quarter turn about z is one, whatever the first key was.
    #[test]
    fn has_gob_yaw_tests_the_absolute_rotation_at_the_length() {
        let half = std::f32::consts::FRAC_PI_4.sin_cos();
        assert!(!rotation_turns(crate::math::Quat::IDENTITY));
        assert!(
            !rotation_turns(crate::math::Quat::from_xyzw(half.0, 0.0, 0.0, half.1)),
            "a pitch about x is not a yaw"
        );
        assert!(rotation_turns(crate::math::Quat::from_xyzw(0.0, 0.0, half.0, half.1)));
    }
}

#[cfg(test)]
// A creature's controller turned off (`CCCreature::DisableControllerCollision` 0x006A0DF0).
mod controller_tests {
    use crate::ai::movement::{
        CONTROLLER_ON_EVENT, INTERACTION_COUNT, MANUAL_PLACEMENT, apply_controller_interaction, controller_included,
        disable_controller_collision, enable_controller_collision, obstacles, plain_placed,
        refresh_controller_interaction, set_controller_interaction_count,
    };
    use crate::math::Vec2;
    use crate::math::Vec3;
    use crate::test_support::{creature, world};
    use crate::{scripting::functions::Functions, world::ObjectType};
    use std::collections::HashMap;

    /// `Controller::move` (0x10005FC0) meets the controllers of the mover's own scene: the area's creatures (`SceneCreatures`,
    /// kept by the frame's rebuild and joined by a creature made since), and no other object of the world.
    #[test]
    fn obstacles_are_the_scenes_creatures() {
        let (mut w, area) = world();
        let walker = creature(&mut w, area, 0, Vec3::ZERO);
        let met = |w: &mut crate::world::World| {
            let f = Functions::new(w);
            obstacles(&f, walker, &HashMap::new(), Vec2::new(1.0, 0.0))
                .iter()
                .map(|(at, _)| *at)
                .collect::<Vec<_>>()
        };
        // A creature made in the area is in its scene at once, before any rebuild.
        creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        assert!(met(&mut w).contains(&Vec3::new(1.0, 0.0, 0.0)));
        // A placeable beside it is no creature of the scene.
        /// Fixture: where the placeable stands, within the walker's reach.
        const PLACEABLE_AT: Vec3 = Vec3::new(1.5, 0.0, 0.0);
        w.add(crate::world::ObjectType::Placeable, "p", "p", area, PLACEABLE_AT);
        crate::game::combat::perception::rebuild_creature_trees(&mut w, &|_, _, _| true, &|_, _| {
            crate::world::rooms::RoomMask::ALL
        });
        let after = met(&mut w);
        assert!(after.contains(&Vec3::new(1.0, 0.0, 0.0)));
        assert!(!after.contains(&PLACEABLE_AT));
    }

    /// The death clip's event 0x23 (and `Fly`) set the interaction count to 0 (0x0069EBB0: the controller is EXCLUDEd) and the
    /// manual placement flag (0x006A0E07): the creature is no obstacle in another's sweep, and is placed plainly.
    #[test]
    fn disable_controller_collision_0x006a0df0_takes_the_creature_out_of_the_others_sweeps() {
        let (mut w, area) = world();
        let walker = creature(&mut w, area, 0, Vec3::ZERO);
        let other = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let blocking = |w: &mut crate::world::World| {
            crate::game::combat::perception::rebuild_creature_trees(w, &|_, _, _| true, &|_, _| {
                crate::world::rooms::RoomMask::ALL
            });
            let f = Functions::new(w);
            obstacles(&f, walker, &HashMap::new(), Vec2::new(1.0, 0.0)).len()
        };
        crate::test_support::set_health(&mut w, other, 10.0);
        // The world's own hero is shown and has a controller too (nothing reads health: only the visible byte and the count).
        let before = blocking(&mut w);
        assert_eq!(before, 2);
        assert!(!w.get(other).unwrap().state.contains_key(MANUAL_PLACEMENT));
        disable_controller_collision(&mut w, other);
        assert_eq!(w.get(other).unwrap().state[INTERACTION_COUNT], 0);
        assert_eq!(w.get(other).unwrap().state[MANUAL_PLACEMENT], 1);
        assert_eq!(blocking(&mut w), before - 1);
        // A placeable has no controller: nothing is set.
        let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::new(2.0, 0.0, 0.0));
        disable_controller_collision(&mut w, door);
        assert!(!w.get(door).unwrap().state.contains_key(MANUAL_PLACEMENT));
    }

    /// The function is a CCCreature's (its callers, `OnAnimationEvent` 0x006C0BF0 and `Fly` 0x007A2B60, pass one): an object
    /// that is no creature keeps its state, with no no-clip byte, no count and no manual placement.
    #[test]
    fn disable_controller_collision_0x006a0df0_does_nothing_for_an_object_that_is_no_creature() {
        let (mut w, area) = world();
        let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::new(2.0, 0.0, 0.0));
        disable_controller_collision(&mut w, door);
        let o = w.get(door).unwrap();
        assert!(!o.creature.lunging);
        assert!(!o.state.contains_key(INTERACTION_COUNT));
        assert!(!o.state.contains_key(MANUAL_PLACEMENT));
    }

    /// 0x006A0DFB: the animation base's +0xEA, the root motion's no-clip byte `IsRootMotionLunging` (0x006A3CB0) reads, set to 1.
    #[test]
    fn disable_controller_collision_0x006a0df0_sets_the_root_motions_no_clip_byte() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert!(!w.get(c).unwrap().creature.lunging);
        disable_controller_collision(&mut w, c);
        assert!(w.get(c).unwrap().creature.lunging);
    }

    /// 0x006A0E07: the manual placement byte (+0x420) set to 1, so `ApplyRootMotion` places the creature plainly.
    #[test]
    fn disable_controller_collision_0x006a0df0_sets_manual_placement() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        crate::test_support::set_health(&mut w, c, 10.0);
        disable_controller_collision(&mut w, c);
        assert_eq!(w.get(c).unwrap().state[MANUAL_PLACEMENT], 1);
        assert!(
            plain_placed(&mut w, None, c),
            "+0x420 alone places it plainly, alive or not"
        );
    }

    /// `SetControllerInteractionCount(0)` (CALL at 0x006A0E02) sets the count, not a decrement: a count of 2 goes to 0 and the
    /// controller is EXCLUDEd.
    #[test]
    fn disable_controller_collision_0x006a0df0_sets_the_count_to_zero_whatever_it_was() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_controller_interaction_count(&mut w, c, 2);
        assert!(controller_included(w.get(c).unwrap()));
        disable_controller_collision(&mut w, c);
        assert_eq!(w.get(c).unwrap().state[INTERACTION_COUNT], 0);
        assert!(!controller_included(w.get(c).unwrap()));
    }

    /// `CCCreature::OnAnimationEvent` 0x006C0BF0, case 0x24 (CALL 0x006A0E10 at 0x006C0CCF): `SetControllerInteractionCount(1)`
    /// (0x006A0E15) puts the count at exactly 1, from 0 as from 2, and the controller is INCLUDEd again.
    #[test]
    fn on_animation_event_0x006c0bf0_case_0x24_sets_the_count_to_one_whatever_it_was() {
        for before in [0, 2] {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            set_controller_interaction_count(&mut w, c, before);
            enable_controller_collision(&mut w, c);
            let o = w.get(c).unwrap();
            assert_eq!(o.state.get(INTERACTION_COUNT), Some(&1), "{before}");
            assert!(controller_included(o), "{before}");
        }
    }

    /// Case 0x24 after case 0x23: the JMP to slot +0x178 (0x006A0E25, `EndManualPlacement` 0x006BA870) clears the manual
    /// placement `DisableControllerCollision` set and asks one snap to the ground.
    #[test]
    fn on_animation_event_0x006c0bf0_case_0x24_ends_the_manual_placement_of_case_0x23() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        disable_controller_collision(&mut w, c);
        assert_eq!(w.get(c).unwrap().state[MANUAL_PLACEMENT], 1);
        enable_controller_collision(&mut w, c);
        let o = w.get(c).unwrap();
        assert!(!o.state.contains_key(MANUAL_PLACEMENT));
        assert_eq!(o.state.get(INTERACTION_COUNT), Some(&1));
        assert_eq!(w.placement_snaps, [c]);
        // A second event finds +0x420 clear: no second snap.
        enable_controller_collision(&mut w, c);
        assert_eq!(w.placement_snaps, [c]);
    }

    /// Case 0x24 on a creature with no manual placement: the count goes to 1 and `EndManualPlacement` (0x006BA870), which
    /// acts only where +0x420 is set, asks no snap.
    #[test]
    fn on_animation_event_0x006c0bf0_case_0x24_snaps_nothing_without_a_manual_placement() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_controller_interaction_count(&mut w, c, 0);
        enable_controller_collision(&mut w, c);
        assert_eq!(w.get(c).unwrap().state.get(INTERACTION_COUNT), Some(&1));
        assert!(w.placement_snaps.is_empty());
    }

    /// The handler is a CCCreature's (`MOV ESI, ECX` at 0x006C0C16, the CALL at 0x006C0CCF on it): an object that is no creature
    /// keeps its state, with no count and no manual placement written and no snap asked.
    #[test]
    fn on_animation_event_0x006c0bf0_case_0x24_does_nothing_for_an_object_that_is_no_creature() {
        let (mut w, area) = world();
        let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::new(2.0, 0.0, 0.0));
        w.get_mut(door).unwrap().state.insert(MANUAL_PLACEMENT, 1);
        enable_controller_collision(&mut w, door);
        let o = w.get(door).unwrap();
        assert!(!o.state.contains_key(INTERACTION_COUNT));
        assert_eq!(o.state.get(MANUAL_PLACEMENT), Some(&1));
        assert!(w.placement_snaps.is_empty());
    }

    /// The switch is on the id less one (`ADD EAX, -0x1` at 0x006C0C29, bound by `CMP EAX, 0x27`): id 0x24 (36) is the one
    /// sent to `EnableControllerCollision` (0x006C0CCF), the id after 0x23's `DisableControllerCollision` (0x006C0CC6).
    #[test]
    fn on_animation_event_0x006c0bf0_controller_on_is_event_0x24() {
        assert_eq!(CONTROLLER_ON_EVENT, 0x24);
        assert_eq!(CONTROLLER_ON_EVENT, 36);
    }

    /// `CCCreature::ApplyControllerInteraction` (0x0069EB60): INCLUDE where the count's low byte is not 0 (the byte
    /// `SetControllerInteractionCount` 0x0069EBB0 passes, tested at 0x0069EB6E) and the creature is shown (+0x1AC, 0x0069EB77),
    /// applied when the count is set and when `SetVisible` refreshes it (0x006AA8DD); each sweep reads the flag so applied.
    #[test]
    fn apply_controller_interaction_0x0069eb60_takes_the_counts_low_byte_and_the_shown_byte_when_applied() {
        /// Fixture: a count whose low byte is 0.
        const LOW_BYTE_ZERO: i32 = 0x100;
        /// Fixture: a count below 0, whose low byte is 0xFF.
        const NEGATIVE: i32 = -1;
        let (mut w, area) = world();
        let walker = creature(&mut w, area, 0, Vec3::ZERO);
        let other = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let meets_other = |w: &mut crate::world::World| {
            let f = Functions::new(w);
            let at = f.world.get(other).unwrap().position;
            obstacles(&f, walker, &HashMap::new(), Vec2::new(1.0, 0.0))
                .iter()
                .any(|(feet, _)| *feet == at)
        };
        assert!(meets_other(&mut w));
        set_controller_interaction_count(&mut w, other, LOW_BYTE_ZERO);
        assert!(!meets_other(&mut w));
        set_controller_interaction_count(&mut w, other, NEGATIVE);
        assert!(meets_other(&mut w));
        // Hidden through SetVisible, the flag is applied again: EXCLUDE; shown again, INCLUDE.
        crate::game::party::set_visible(&mut w, other, false, 0.0, 0.0);
        assert!(!meets_other(&mut w));
        crate::game::party::set_visible(&mut w, other, true, 0.0, 0.0);
        assert!(meets_other(&mut w));
    }

    /// A shown creature (with its controller flag as applied, as each test below reads it).
    fn shown_creature() -> (crate::world::World, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert!(w.get(c).unwrap().scene.shown());
        (w, c)
    }

    fn included(w: &crate::world::World, c: u32) -> bool {
        crate::ai::movement::controller_included(w.get(c).unwrap())
    }

    /// 0x0069EB70/0x0069EB84: a non-zero argument and the visible byte set call slot +0x2c with 0, INCLUDE.
    #[test]
    fn apply_controller_interaction_0x0069eb60_includes_a_shown_creature_given_a_non_zero_byte() {
        let (mut w, c) = shown_creature();
        apply_controller_interaction(&mut w, c, 0);
        apply_controller_interaction(&mut w, c, 1);
        assert!(included(&w, c));
        apply_controller_interaction(&mut w, c, 0);
        apply_controller_interaction(&mut w, c, 0xFF);
        assert!(included(&w, c));
    }

    /// The JZ at 0x0069EB6E: a zero argument goes to the call with 1 (0x0069EB99), EXCLUDE, the creature shown or not.
    #[test]
    fn apply_controller_interaction_0x0069eb60_excludes_on_a_zero_byte_though_shown() {
        let (mut w, c) = shown_creature();
        apply_controller_interaction(&mut w, c, 1);
        apply_controller_interaction(&mut w, c, 0);
        assert!(!included(&w, c));
    }

    /// The JZ at 0x0069EB77: the visible byte (+0x1AC) clear goes to the call with 1, EXCLUDE, whatever the argument.
    #[test]
    fn apply_controller_interaction_0x0069eb60_excludes_a_hidden_creature_whatever_the_byte() {
        let (mut w, c) = shown_creature();
        crate::game::party::set_visibility_target(&mut w, c, false);
        apply_controller_interaction(&mut w, c, 1);
        assert!(!included(&w, c));
    }

    /// `SetControllerInteractionCount` (0x0069EBB0) stores and passes the count's low byte (`MOVZX` at 0x0069EBB4), and the
    /// test at 0x0069EB69 reads that byte alone: a count of 256 is 0, EXCLUDE; -1 is 255, INCLUDE.
    #[test]
    fn set_controller_interaction_count_0x0069ebb0_applies_and_keeps_only_the_counts_low_byte() {
        let (mut w, c) = shown_creature();
        set_controller_interaction_count(&mut w, c, 256);
        assert_eq!(w.get(c).unwrap().state[INTERACTION_COUNT], 0);
        assert!(!included(&w, c));
        set_controller_interaction_count(&mut w, c, -1);
        assert_eq!(w.get(c).unwrap().state[INTERACTION_COUNT], 255);
        assert!(included(&w, c));
    }

    /// `SetControllerInteractionCount` (0x0069EBB0) ends in `ApplyControllerInteraction` (JMP at 0x0069EBC1): the flag is applied by
    /// the set itself, from the byte just stored.
    #[test]
    fn set_controller_interaction_count_0x0069ebb0_applies_the_flag_from_the_byte_it_stores() {
        let (mut w, c) = shown_creature();
        apply_controller_interaction(&mut w, c, 0);
        set_controller_interaction_count(&mut w, c, 2);
        assert_eq!(w.get(c).unwrap().state[INTERACTION_COUNT], 2);
        assert!(included(&w, c));
    }

    /// A count of 0 switches the controller off (EXCLUDE) and 1 switches it on again (INCLUDE), as sub-action 53 and the
    /// interact end handler (0x007472E0) use it.
    #[test]
    fn set_controller_interaction_count_0x0069ebb0_zero_excludes_and_one_includes_again() {
        let (mut w, c) = shown_creature();
        set_controller_interaction_count(&mut w, c, 0);
        assert_eq!(w.get(c).unwrap().state[INTERACTION_COUNT], 0);
        assert!(!included(&w, c));
        set_controller_interaction_count(&mut w, c, 1);
        assert_eq!(w.get(c).unwrap().state[INTERACTION_COUNT], 1);
        assert!(included(&w, c));
    }

    /// A hidden creature (+0x1AC clear, 0x0069EB77) is EXCLUDEd by a count of 1, which is stored all the same.
    #[test]
    fn set_controller_interaction_count_0x0069ebb0_stores_but_excludes_a_hidden_creature() {
        let (mut w, c) = shown_creature();
        crate::game::party::set_visibility_target(&mut w, c, false);
        set_controller_interaction_count(&mut w, c, 1);
        assert_eq!(w.get(c).unwrap().state[INTERACTION_COUNT], 1);
        assert!(!included(&w, c));
    }

    /// The flag is written only when the function runs: a later hide leaves it INCLUDE until the next call.
    #[test]
    fn apply_controller_interaction_0x0069eb60_flag_stays_until_the_next_call() {
        let (mut w, c) = shown_creature();
        apply_controller_interaction(&mut w, c, 1);
        crate::game::party::set_visibility_target(&mut w, c, false);
        assert!(included(&w, c));
        apply_controller_interaction(&mut w, c, 1);
        assert!(!included(&w, c));
    }

    /// `RefreshControllerInteraction` (0x0069EBD0) passes whether the whole count is above 0 (`SETG` at 0x0069EBD7), not its low
    /// byte: a count of -1 (written whole by `AdjustControllerInteractionCount`, 0x006A0E4D) is EXCLUDE.
    #[test]
    fn refresh_controller_interaction_0x0069ebd0_passes_the_count_above_zero() {
        let (mut w, c) = shown_creature();
        w.get_mut(c).unwrap().state.insert(INTERACTION_COUNT, -1);
        apply_controller_interaction(&mut w, c, 1);
        refresh_controller_interaction(&mut w, c);
        assert!(!included(&w, c));
        w.get_mut(c).unwrap().state.insert(INTERACTION_COUNT, 2);
        refresh_controller_interaction(&mut w, c);
        assert!(included(&w, c));
    }

    /// A count above 0 on a shown creature: `SETG` (0x0069EBD7) gives 1, INCLUDE.
    #[test]
    fn refresh_controller_interaction_0x0069ebd0_includes_a_shown_creature_with_a_count_above_zero() {
        let (mut w, c) = shown_creature();
        w.get_mut(c).unwrap().state.insert(INTERACTION_COUNT, 1);
        apply_controller_interaction(&mut w, c, 0);
        refresh_controller_interaction(&mut w, c);
        assert!(included(&w, c));
    }

    /// The whole dword is compared (CMP dword at 0x0069EBD0): a count of 256, whose low byte is 0, is INCLUDE; 0 is EXCLUDE.
    #[test]
    fn refresh_controller_interaction_0x0069ebd0_compares_the_whole_count_not_its_low_byte() {
        let (mut w, c) = shown_creature();
        w.get_mut(c).unwrap().state.insert(INTERACTION_COUNT, 256);
        apply_controller_interaction(&mut w, c, 0);
        refresh_controller_interaction(&mut w, c);
        assert!(included(&w, c));
        w.get_mut(c).unwrap().state.insert(INTERACTION_COUNT, 0);
        refresh_controller_interaction(&mut w, c);
        assert!(!included(&w, c));
    }

    /// A hidden creature (+0x1AC clear, 0x0069EB77 inside the call) is EXCLUDE whatever its count.
    #[test]
    fn refresh_controller_interaction_0x0069ebd0_excludes_a_hidden_creature() {
        let (mut w, c) = shown_creature();
        w.get_mut(c).unwrap().state.insert(INTERACTION_COUNT, 3);
        apply_controller_interaction(&mut w, c, 1);
        crate::game::party::set_visibility_target(&mut w, c, false);
        refresh_controller_interaction(&mut w, c);
        assert!(!included(&w, c));
    }

    /// The count is read, never written (0x0069EBD0 only CMPs it).
    #[test]
    fn refresh_controller_interaction_0x0069ebd0_leaves_the_count_as_it_is() {
        let (mut w, c) = shown_creature();
        w.get_mut(c).unwrap().state.insert(INTERACTION_COUNT, -3);
        refresh_controller_interaction(&mut w, c);
        assert_eq!(w.get(c).unwrap().state[INTERACTION_COUNT], -3);
        w.get_mut(c).unwrap().state.insert(INTERACTION_COUNT, 300);
        refresh_controller_interaction(&mut w, c);
        assert_eq!(w.get(c).unwrap().state[INTERACTION_COUNT], 300);
    }

    /// `SetVisible` (0x006AA890) refreshes through it (CALL at 0x006AA8DD): a hide is EXCLUDE; a show is INCLUDE for a count above
    /// 0, and EXCLUDE still for a count of -1 (the signed compare, not the low byte 0xFF).
    #[test]
    fn set_visible_refreshes_controller_interaction_0x0069ebd0_from_the_count_as_it_stands() {
        let (mut w, c) = shown_creature();
        w.get_mut(c).unwrap().state.insert(INTERACTION_COUNT, 1);
        crate::game::party::set_visible(&mut w, c, false, 0.0, 0.0);
        assert!(!included(&w, c));
        crate::game::party::set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(included(&w, c));
        w.get_mut(c).unwrap().state.insert(INTERACTION_COUNT, -1);
        crate::game::party::set_visible(&mut w, c, false, 0.0, 0.0);
        crate::game::party::set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(!included(&w, c));
    }

    /// `AdjustControllerInteractionCount` (0x006A0E30) writes the count whole and applies whether it is above 0, only where that
    /// changed (the JZ at 0x006A0E5D): 1 to 0 applies EXCLUDE; 0 to -1 applies nothing; back up to 1 applies INCLUDE; 1 to 2
    /// applies nothing.
    #[test]
    fn adjust_controller_interaction_count_0x006a0e30_applies_only_when_the_count_crosses_zero() {
        use crate::game::combat::deathblow::adjust_controller_interaction_count;
        let (mut w, c) = shown_creature();
        adjust_controller_interaction_count(&mut w, c, false);
        assert_eq!(w.get(c).unwrap().state[INTERACTION_COUNT], 0);
        assert!(!included(&w, c));
        // A flag forced to INCLUDE shows whether the next adjust applies.
        apply_controller_interaction(&mut w, c, 1);
        adjust_controller_interaction_count(&mut w, c, false);
        assert_eq!(w.get(c).unwrap().state[INTERACTION_COUNT], -1);
        assert!(included(&w, c), "0 to -1 does not cross: nothing applied");
        apply_controller_interaction(&mut w, c, 0);
        adjust_controller_interaction_count(&mut w, c, true);
        adjust_controller_interaction_count(&mut w, c, true);
        assert_eq!(w.get(c).unwrap().state[INTERACTION_COUNT], 1);
        assert!(included(&w, c));
        apply_controller_interaction(&mut w, c, 0);
        adjust_controller_interaction_count(&mut w, c, true);
        assert!(!included(&w, c), "1 to 2 does not cross: nothing applied");
    }

    /// apr_base rows for the decay behaviour of an appearance: 2 for appearance 2, else 0.
    struct Decay;

    impl crate::world::game::Data for Decay {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn decay_behaviour(&self, appearance: i32) -> Option<i32> {
            Some(if appearance == 2 { 2 } else { 0 })
        }
    }

    /// A dead creature is placed plainly where `CreatePhysicsController` builds no capsule (0x006B1ED0: dead with a decay behaviour
    /// other than 2, `CMP EAX, 2` at 0x006B1F36) or once its event set the manual placement flag (0x006A0E02); one of decay behaviour 2
    /// keeps its capsule until then, and one alive is never placed plainly.
    #[test]
    fn plain_placed_follows_the_capsule_condition_0x006b1f36() {
        let (mut w, area) = world();
        let corpse = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        let kept = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
        let alive = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
        for c in [corpse, kept, alive] {
            crate::test_support::set_health(&mut w, c, if c == alive { 10.0 } else { 0.0 });
        }
        w.get_mut(kept).unwrap().appearance = 2;
        let d = Decay;
        assert!(crate::ai::movement::plain_placed(&mut w, Some(&d), corpse));
        assert!(
            !crate::ai::movement::plain_placed(&mut w, Some(&d), kept),
            "decay 2: the capsule stays"
        );
        assert!(!crate::ai::movement::plain_placed(&mut w, Some(&d), alive));
        disable_controller_collision(&mut w, kept);
        assert!(crate::ai::movement::plain_placed(&mut w, Some(&d), kept), "+0x420 set");
    }
}
