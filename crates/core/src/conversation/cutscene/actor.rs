//! `EC::Cutscene::Actor`: what is live at a time, the step times, the crossings, its place on the stage.

use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::actor_realign::SEEK_NEAR;
use crate::math::Quat;
use crate::math::Vec3;

/// Whether an action is live at a time, as `Actor::Advance` (0x007DA1E0) tests it before its update: its start no later
/// than the time plus the double [`SEEK_NEAR`] (`FADD double ptr [0x00B10B98]` at 0x007DA388, `FCOMPP`, the C0 test at
/// 0x007DA392) and its stop no earlier than the time less it (`FSUB` at 0x007DA3C8, `TEST AH, 0x41` at 0x007DA3D2: equal
/// counts). The sums are the x87's, of a float and a double, not the float's: a time a hair past the edge in float
/// arithmetic is out. A NaN anywhere is not live (both compares unordered).
pub fn live(start: f32, stop: f32, t: f32) -> bool {
    let t = f64::from(t);
    f64::from(start) <= t + SEEK_NEAR && t - SEEK_NEAR <= f64::from(stop)
}

/// Whether an actor's recorded clip is live at a time: from its start up to, not including, its end. The actor drops each clip
/// with `time < start || end <= time` (`RemoveAnimationsNotCovering` 0x007D6080).
pub fn covers(start: f32, stop: f32, t: f32) -> bool {
    start <= t && t < stop
}

/// The substep (1/30 s) the step-time gatherer adds in: the double at 0x00B231B8 holds the float 1/30, 0.033333335.
const SUBSTEP: f64 = 0.033_333_335_f32 as f64;
/// The substep grid's scale (the double 30.0 at 0x00AF7068) and the rounding half (0.5 at 0x00AE70F8) `Actor::CollectStepTimes`
/// (0x007D8B00) starts it from: `ftol(prev * 30 + 0.5) / 30` (0x007D8D9A..0x007D8DBC).
const SUBSTEP_RATE: f64 = 30.0;
const SUBSTEP_ROUND: f64 = 0.5; // 0x00AE70F8

/// `ActionHeadtracking::WantsSubsteps` (0x007CD310): false only where the player's byte +0x118 is set and +0x11E is clear
/// (`CMP` at 0x007CD319, the +0x11E test's `CMP` at 0x007CD322, its `JNZ` at 0x007CD329); the other actions' base answer (0x005C5E80) is false. Both bytes are written by the
/// player's constructors alone (0x007E2844, 0x007E285E; DAOLib dev/CUTSCENES.md), so a head tracking always wants them.
pub fn wants_substeps(player_118: bool, player_11e: bool) -> bool {
    !(player_118 && !player_11e)
}

/// The times `Actor::CollectStepTimes` (0x007D8B00, 0x007D8D9A..0x007D8E8A) adds for one action that wants substeps while the
/// player is seeking (state 5): from `prev` rounded to the 1/30 s grid (stepped up while still below `prev`), each time below
/// `time`, each added to the step's times where not there already (the caller's test). A cut's first step, whose window is its time
/// alone ([`step_window_start`]), has none: no grid time on or after `prev` is below `time`. `prev` is always a number in play
/// (`t - dt`); one that is not gives none here, where the exe's loop would not end.
pub fn seek_substeps(prev: f32, time: f32) -> Vec<f32> {
    let mut out = Vec::new();
    if !prev.is_finite() {
        return out;
    }
    let mut t = ((f64::from(prev) * SUBSTEP_RATE + SUBSTEP_ROUND).trunc() / SUBSTEP_RATE) as f32;
    while t < prev {
        t = (f64::from(t) + SUBSTEP) as f32;
    }
    while t < time {
        out.push(t);
        t = (f64::from(t) + SUBSTEP) as f32;
    }
    out
}

/// The follower pose's end `Actor::CollectStepTimes` (0x007D8B00, 0x007D8CED..0x007D8D0B) adds as a step time: its start (+0x4D8,
/// [`PoseTimer::start`]) plus its length (+0x4D0, the transition clip's, [`PoseTimer::length`]), for an actor that has a pose
/// (+0x450) and a length above 0.
pub fn follower_pose_end(has_pose: bool, length: f32, start: f32) -> Option<f32> {
    (has_pose && 0.0 < length).then_some(start + length)
}

/// `Actor::TraceGroundHeight` (0x007D8EB0): a ray from `range` above the point straight down (to -100000), the highest hit that
/// does not carry the ignore flag (bit 24 of the hit's flags) gives the height; none where nothing qualifies, and the point is
/// left. `hits` are the ray's hits as (height, ignored). The two ranges the exe tries (2.0, then 100000.0: `SnapToWalkmesh`
/// 0x007DA4F0, the calls at 0x007DA503 and 0x007DA520) are the caller's.
pub fn trace_ground_height(hits: &[(f32, bool)]) -> Option<f32> {
    hits.iter().filter(|h| !h.1).map(|h| h.0).reduce(f32::max)
}

/// `Actor::GetStageLocalPosition` (0x007CF640): the world position less the stage's, turned back by the stage's orientation.
pub fn get_stage_local_position(world: Vec3, stage_position: Vec3, stage_orientation: Quat) -> Vec3 {
    stage_orientation.conjugate().rotate(world - stage_position)
}

/// `Actor::SetStagePlace` (0x007D0660): the world place of a stage-local one, the stage's place plus the local place turned
/// by the stage's orientation (`RotateVector` CALL 0x007D0683, `ADDPS` at 0x007D069D), which the caller hands on as the
/// model's place (`SetModelPlace` 0x007CF450, [`step::set_model_place`]).
pub fn set_stage_place(local: Vec3, stage_position: Vec3, stage_orientation: Quat) -> Vec3 {
    stage_position + stage_orientation.rotate(local)
}

/// `Actor::GetStageLocalOrientation` (0x007CF6F0): `conj(stage orientation) x world orientation`.
pub fn get_stage_local_orientation(world: Quat, stage_orientation: Quat) -> Quat {
    stage_orientation.conjugate() * world
}

/// `Actor::DispatchMappedCreatureAnimationSounds` (0x007CE560): a mapped creature's clip events are dispatched, sounds only,
/// while the player's flag +0x11B is set ([`load_fires_clip_events`]).
pub fn dispatch_mapped_sounds(mapped: bool, player_flag: bool) -> bool {
    mapped && player_flag
}

/// The category the crossing of the gads is made above (`UpdateBetweenCategories` 0x007D8610, `CMP EDI, 0x14` at 0x007D861F and
/// `CMP [EBP + 0xC], 0x14` at 0x007D862A): from 20 or below to over 20.
pub const CROSS_GAD_CATEGORY: i32 = 0x14;
/// The category the camera target's and the conversation offset's crossing is made at (`UpdateBetweenCategories` 0x007D8610, `CMP EDI, 0x32` at 0x007D8724 and
/// `CMP [EBP + 0xC], 0x32` at 0x007D872D): from below 50 to 50 or over.
pub const CROSS_OFFSET_CATEGORY: i32 = 0x32;
/// The `from` the first action is entered from (`local_2c = 0xffffffff`, the store at 0x007DA222).
pub const BEFORE_FIRST: i32 = -1;
/// The `to` the last is left to (`Advance` 0x007DA1E0, `PUSH 0x7fffffff` at 0x007DA4D4: the largest int).
pub const AFTER_LAST: i32 = i32::MAX;

/// Which crossings `UpdateBetweenCategories` makes between one action's category and the next's: (the gads' at 20, the offset's at
/// 50). `Advance` (0x007DA1E0) calls it before each action of the actor's list in the file's order, live or not, and once after
/// the last, so an unsorted list crosses more than once or not at all.
pub fn crossings(from: i32, to: i32) -> (bool, bool) {
    (
        from <= CROSS_GAD_CATEGORY && to > CROSS_GAD_CATEGORY,
        from < CROSS_OFFSET_CATEGORY && to >= CROSS_OFFSET_CATEGORY,
    )
}

/// The kinds whose action answers true to slot 0x18 (`Action::SkipWhenSeeking`: the base's vtable 0x00B231C8 answers false; these
/// four vtables, 0x00B232E0, 0x00B23608, 0x00B231F0 and 0x00B232B8, hold the function that answers true): `Advance` leaves their
/// Update out when it is called with its flag clear (0x007DA40F).
pub fn skips_when_seeking(kind: u8) -> bool {
    [
        ActionKind::AnimateFace,
        ActionKind::PlayMovie,
        ActionKind::Sound,
        ActionKind::SpeakLine,
    ]
    .iter()
    .any(|k| *k as u8 == kind)
}

/// Part of `Actor::UpdateBetweenCategories` (0x007D8610): category 50's re-aim of an actor at its camera target (0x007D8740..0x007D87F0): the unit
/// vector from the actor to the target in the stage's frame, its yaw (`Vector3::ToAngle`) and pitch (`Vector3::Elevation`), the roll
/// kept from the actor's own stage-local turn (`Quaternion::Roll`), all through `FromYawPitchRoll`. A target at the actor's place has
/// no direction (`Vector3::Normalized` of zero), which the angle functions read as they are.
pub fn camera_target_turn(own_local: Vec3, target_local: Vec3, turn_local: Quat) -> Quat {
    let Vec3 { x: ox, y: oy, z: oz } = own_local;
    let Vec3 { x: tx, y: ty, z: tz } = target_local;
    let way = Vec3::new(tx - ox, ty - oy, tz - oz).normalized();
    Quat::from_yaw_pitch_roll(way.to_angle(), way.elevation(), turn_local.roll())
}

/// What the look-at lifts count an actor's height from (the double at 0x00AF7EF0): the same 1.75 `GetHeight` (0x007CE5E0)
/// answers for an actor with no appearance record ([`DEFAULT_HEIGHT`], a float of its own).
pub const LOOK_AT_HEIGHT: f32 = 1.75;

/// An actor's height with no appearance record (the float at 0x00B0F44C, loaded by `GetHeight` at 0x007CE5ED).
pub const DEFAULT_HEIGHT: f32 = 1.75;

/// `EC::Cutscene::Actor::GetHeight` (0x007CE5E0): the height of the actor's appearance record (+0x64, 0x007CE5E9) where
/// `GetAppearanceRecord` (0x007CE5A0) finds one, else [`DEFAULT_HEIGHT`].
pub fn get_height(record_height: Option<f32>) -> f32 {
    record_height.unwrap_or(DEFAULT_HEIGHT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::cutscene::cut_player::step_times;
    use crate::conversation::cutscene::tests_support::PREV;
    use crate::conversation::cutscene::tests_support::TIME;
    use crate::conversation::cutscene::tests_support::near;
    use crate::conversation::cutscene::tests_support::near_turn;

    /// `GetStageLocalOrientation` (0x007CF6F0): conj(stage) x world, the conjugate the first operand of `Multiply`.
    #[test]
    fn stage_local_orientation_is_conjugate_times_world() {
        let stage = Quat::from_yaw_pitch_roll(40.0, 10.0, -5.0);
        let world = Quat::from_yaw_pitch_roll(-30.0, 20.0, 15.0);
        assert_eq!(get_stage_local_orientation(world, stage), stage.conjugate() * world);
    }

    #[test]
    fn stage_local_orientation_conjugate_is_left_operand() {
        let stage = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let world = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let local = get_stage_local_orientation(world, stage);
        assert!(near_turn(local, stage.conjugate() * world), "{local:?}");
        assert!(!near_turn(local, world * stage.conjugate()), "{local:?}");
    }

    #[test]
    fn stage_local_orientation_identity_either_side() {
        let world = Quat::from_yaw_pitch_roll(-30.0, 20.0, 15.0);
        assert!(near_turn(get_stage_local_orientation(world, Quat::IDENTITY), world));
        let stage = Quat::from_yaw_pitch_roll(40.0, 10.0, -5.0);
        assert!(near_turn(get_stage_local_orientation(stage, stage), Quat::IDENTITY));
    }

    /// The inverse of `SetStageLocalOrientation` (0x007CF6B0, stage x local), both ways.
    #[test]
    fn stage_local_orientation_undoes_set() {
        let stage = Quat::from_yaw_pitch_roll(70.0, -20.0, 10.0);
        let local = Quat::from_yaw_pitch_roll(30.0, 15.0, 5.0);
        assert!(near_turn(get_stage_local_orientation(stage * local, stage), local));
        let world = Quat::from_yaw_pitch_roll(-60.0, 5.0, 25.0);
        assert!(near_turn(stage * get_stage_local_orientation(world, stage), world));
    }

    /// `Quaternion::Conjugate` (0x004CBCB0) only negates x, y and z: a stage turn that is not unit is not inverted, and
    /// scales the result by its squared length.
    #[test]
    fn stage_local_orientation_uses_conjugate_not_inverse() {
        let stage = Quat::from_xyzw(0.0, 0.0, 0.0, 2.0);
        let world = Quat::from_yaw_pitch_roll(-30.0, 20.0, 15.0);
        let local = get_stage_local_orientation(world, stage);
        let doubled = Quat::from_xyzw(world.x * 2.0, world.y * 2.0, world.z * 2.0, world.w * 2.0);
        assert!(near_turn(local, doubled), "{local:?}");
    }

    /// `SetStagePlace` (0x007D0660): the stage's place plus the local place turned by the stage's orientation.
    #[test]
    fn set_stage_place_is_stage_plus_turned_local() {
        let stage = Vec3::new(1.0, -2.0, 3.0);
        let turn = Quat::from_yaw_pitch_roll(40.0, 10.0, -5.0);
        let local = Vec3::new(2.0, 0.5, -1.0);
        assert_eq!(set_stage_place(local, stage, turn), stage + turn.rotate(local));
        assert_eq!(set_stage_place(local, stage, Quat::IDENTITY), Vec3::new(3.0, -1.5, 2.0));
    }

    /// The local place is turned and the stage's place added after, untouched by the turn.
    #[test]
    fn set_stage_place_turns_local_then_adds_stage() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let stage = Vec3::new(1.0, 0.0, 0.0);
        let world = set_stage_place(Vec3::new(2.0, 0.0, 0.0), stage, quarter);
        assert!(near(world, Vec3::new(1.0, 2.0, 0.0)), "{world:?}");
        assert!(!near(world, quarter.rotate(Vec3::new(3.0, 0.0, 0.0))), "{world:?}");
    }

    /// The inverse of `GetStageLocalPosition` (0x007CF640), both ways.
    #[test]
    fn set_stage_place_undoes_get_stage_local_position() {
        let stage = Vec3::new(10.0, -4.0, 2.5);
        let turn = Quat::from_yaw_pitch_roll(70.0, -20.0, 10.0);
        let world = Vec3::new(3.0, 7.0, -1.0);
        assert!(near(
            set_stage_place(get_stage_local_position(world, stage, turn), stage, turn),
            world
        ));
        let local = Vec3::new(-2.0, 1.0, 4.0);
        assert!(near(
            get_stage_local_position(set_stage_place(local, stage, turn), stage, turn),
            local
        ));
    }

    #[test]
    fn stage_local_position_unturned_stage_is_world_less_stage() {
        let local = get_stage_local_position(Vec3::new(5.0, -2.0, 7.0), Vec3::new(1.0, 3.0, 2.0), Quat::IDENTITY);
        assert_eq!(local, Vec3::new(4.0, -5.0, 5.0));
    }

    #[test]
    fn stage_local_position_at_stage_is_origin_whatever_turn() {
        let stage = Vec3::new(10.0, -4.0, 2.5);
        for turn in [
            Quat::IDENTITY,
            Quat::from_rotation_z(1.0),
            Quat::from_yaw_pitch_roll(30.0, 20.0, 10.0),
        ] {
            assert!(near(get_stage_local_position(stage, stage, turn), Vec3::ZERO));
        }
    }

    #[test]
    fn stage_local_position_turns_back_by_stage_orientation() {
        // A stage turned a quarter about Z: what lies along its local +X lies along world +Y, so +Y comes back as +X.
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let local = get_stage_local_position(Vec3::new(0.0, 2.0, 0.0), Vec3::ZERO, quarter);
        assert!(near(local, Vec3::new(2.0, 0.0, 0.0)), "{local:?}");
        // Not turned forward: the conjugate, not the stage's own turn (that would give -X).
        assert!(!near(local, quarter.rotate(Vec3::new(0.0, 2.0, 0.0))));
    }

    #[test]
    fn stage_local_position_subtracts_before_turning() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let stage = Vec3::new(1.0, 0.0, 0.0);
        let world = Vec3::new(1.0, 3.0, 4.0);
        let local = get_stage_local_position(world, stage, quarter);
        assert!(near(local, Vec3::new(3.0, 0.0, 4.0)), "{local:?}");
        // The stage's place turned back on gives the world place again.
        assert!(near(stage + quarter.rotate(local), world));
        // Turning first and subtracting after would give another place.
        assert!(!near(local, quarter.conjugate().rotate(world) - stage));
    }

    /// `Actor::Advance` 0x007DA388..0x007DA395: the start must be no later than the time plus the double at 0x00B10B98,
    /// summed as the x87 does: 1.0001 as a float is past 1.0 + 1e-4, though the float sum would let it in.
    #[test]
    fn actor_advance_0x007da1e0_a_start_past_the_time_and_its_margin_is_not_live() {
        assert!(live(1.0, 5.0, 1.0), "a start at the time");
        assert!(live(1.000_09, 5.0, 1.0), "a start inside the margin");
        assert!(!live(1.0001, 5.0, 1.0), "the float 1.0001 is past 1.0 + 1e-4");
        assert!(!live(1.0, 5.0, 0.9999), "the float 0.9999 plus 1e-4 falls short of 1.0");
        assert!(f64::from(1.0001f32) > 1.0 + SEEK_NEAR);
    }

    /// `Actor::Advance` 0x007DA3C2..0x007DA3D5: the stop must be no earlier than the time less the double 1e-4, equality
    /// counting: at the stop and a hair past it the action is live, at the float 1.0001 past a stop of 1 it is not.
    #[test]
    fn actor_advance_0x007da1e0_a_stop_is_live_up_to_the_time_less_its_margin() {
        assert!(live(0.0, 1.0, 1.0), "at the stop");
        assert!(live(0.0, 1.0, 1.000_09), "inside the margin past it");
        assert!(!live(0.0, 1.0, 1.0001), "the float 1.0001 less 1e-4 is past 1.0");
        assert!(!live(0.0, 1.0, 1.01));
        // Equality counts (C3 alone set, the JP at 0x007DA3D5 not taken): at 1e30 the margin is lost in the double's
        // rounding, so the time less it is the stop itself.
        let far = 1e30f32;
        assert_eq!(f64::from(far) - SEEK_NEAR, f64::from(far));
        assert!(live(0.0, far, far), "the time less the margin equal to the stop");
    }

    /// `Actor::Advance` 0x007DA392 and 0x007DA3D5: a NaN anywhere makes both compares unordered, and the action is not live.
    #[test]
    fn actor_advance_0x007da1e0_a_nan_is_not_live() {
        assert!(!live(f32::NAN, 1.0, 0.5));
        assert!(!live(0.0, f32::NAN, 0.5));
        assert!(!live(0.0, 1.0, f32::NAN));
    }

    /// `Actor::CollectStepTimes` (0x007D8B00) and `ActionHeadtracking::WantsSubsteps` (0x007CD310): a seeking step's head
    /// tracking adds the 1/30 s grid.
    #[test]
    fn collect_step_times_0x007d8b00_adds_the_seek_substeps_of_a_head_tracking() {
        // 0x007D8B00's seek substeps: the 1/30 s grid from the rounded `prev` up to below `t`.
        let sub = seek_substeps(0.1, 0.2);
        assert_eq!(sub.len(), 3, "{sub:?}");
        assert!((sub[0] - 0.1).abs() < 1e-6 && (sub[2] - 0.1667).abs() < 1e-3);
        assert!(seek_substeps(f32::NEG_INFINITY, 1.0).is_empty());
        assert!(wants_substeps(false, false) && wants_substeps(true, true));
        assert!(!wants_substeps(true, false), "0x007CD329");
    }

    /// 0x007D8CF4, 0x007D8D03, 0x007D8D23, 0x007D8D2F: no pose, a length of 0 or less or not a number, or an end outside
    /// [prev, time], adds no pose end.
    #[test]
    fn collect_step_times_0x007d8b00_adds_no_pose_end_without_a_pose_and_a_length() {
        assert_eq!(follower_pose_end(false, 0.5, 1.0), None);
        assert_eq!(follower_pose_end(true, 0.0, 1.0), None);
        assert_eq!(follower_pose_end(true, -0.5, 1.0), None);
        assert_eq!(follower_pose_end(true, f32::NAN, 1.0), None);
        assert_eq!(
            step_times([], follower_pose_end(true, 0.25, 0.25), &[], PREV, TIME),
            [TIME]
        );
        assert_eq!(
            step_times([], follower_pose_end(true, 2.0, 1.0), &[], PREV, TIME),
            [TIME]
        );
    }

    /// 0x007D8D9A..0x007D8DEA: the grid starts at `trunc(prev * 30 + 0.5) / 30`, the nearest 1/30 s, and steps up by 1/30
    /// while still below prev; each next time is the last plus the float 1/30 (the double at 0x00B231B8).
    #[test]
    fn collect_step_times_0x007d8b00_starts_the_substeps_at_the_grid_on_or_after_prev() {
        let third = |n: f32| ((f64::from(n)) / 30.0) as f32;
        // 0.12 * 30 + 0.5 = 4.1: 4/30, already past prev.
        assert_eq!(seek_substeps(0.12, 0.2)[0], third(4.0));
        // 0.11 * 30 + 0.5 = 3.8: 3/30 is below prev, so it is stepped up once.
        let first = seek_substeps(0.11, 0.2)[0];
        assert!((first - third(4.0)).abs() < 1e-6, "{first}");
        assert!(first >= 0.11);
        // On the grid: prev itself.
        assert_eq!(seek_substeps(third(3.0), 0.2)[0], third(3.0));
        let sub = seek_substeps(0.1, 1.0);
        for pair in sub.windows(2) {
            assert_eq!(pair[1], (f64::from(pair[0]) + f64::from(0.033_333_335_f32)) as f32);
        }
    }

    /// 0x007D8DF0..0x007D8E8A: the substeps run below time, never to it: entered only where the first is below time, and
    /// stepped while the next stays below it.
    #[test]
    fn collect_step_times_0x007d8b00_stops_the_substeps_below_time() {
        let sub = seek_substeps(0.1, 0.2);
        assert!(sub.iter().all(|&t| t < 0.2), "{sub:?}");
        assert!(seek_substeps(0.1, 0.1).is_empty(), "no time below time");
        assert_eq!(seek_substeps(0.0, 0.01), [0.0]);
    }

    /// 0x007D8FC7..0x007D8FDF, 0x007D9008: of the accepted hits the highest gives the height (`best < h` keeps the larger).
    #[test]
    fn trace_ground_height_0x007d8eb0_takes_the_highest_accepted_hit() {
        assert_eq!(
            trace_ground_height(&[(1.0, false), (3.0, false), (2.0, false)]),
            Some(3.0)
        );
        assert_eq!(
            trace_ground_height(&[(-4.0, false)]),
            Some(-4.0),
            "a single hit below zero"
        );
    }

    /// 0x007D8F9F..0x007D8FA7: a hit with the ignore flag (bit 24 of its flags) is skipped, even the highest.
    #[test]
    fn trace_ground_height_0x007d8eb0_skips_an_ignored_hit_even_the_highest() {
        assert_eq!(trace_ground_height(&[(9.0, true), (2.0, false)]), Some(2.0));
        assert_eq!(
            trace_ground_height(&[(2.0, false), (9.0, true), (1.0, false)]),
            Some(2.0)
        );
    }

    /// 0x007D8FFA..0x007D8FFF: with no hit, or only ignored ones, the found byte stays 0: no height.
    #[test]
    fn trace_ground_height_0x007d8eb0_gives_none_without_an_accepted_hit() {
        assert_eq!(trace_ground_height(&[]), None);
        assert_eq!(trace_ground_height(&[(5.0, true), (6.0, true)]), None);
    }

    /// The loop over the hits (0x007D8F86..0x007D8FF8): wherever the highest accepted hit comes, it wins, and hits of
    /// equal height give that height.
    #[test]
    fn trace_ground_height_0x007d8eb0_does_not_depend_on_the_hits_order() {
        let hits = [(1.0, false), (4.0, false), (7.0, true), (2.5, false)];
        for k in 0..hits.len() {
            let mut turned = hits;
            turned.rotate_left(k);
            assert_eq!(trace_ground_height(&turned), Some(4.0), "{turned:?}");
        }
        assert_eq!(trace_ground_height(&[(2.0, false), (2.0, false)]), Some(2.0));
    }

    /// ActionHeadtracking::WantsSubsteps 0x007CD310: +0x118 clear takes JZ at 0x007CD320 to the 1, whatever +0x11E holds.
    #[test]
    fn wants_substeps_with_the_118_byte_clear() {
        assert!(wants_substeps(false, false));
        assert!(wants_substeps(false, true));
    }

    /// ActionHeadtracking::WantsSubsteps 0x007CD310: +0x118 and +0x11E both set take JNZ at 0x007CD329 to the 1.
    #[test]
    fn wants_substeps_with_both_bytes_set() {
        assert!(wants_substeps(true, true));
    }

    /// ActionHeadtracking::WantsSubsteps 0x007CD310: +0x118 set and +0x11E clear fall to the 0 at 0x007CD32B.
    #[test]
    fn wants_no_substeps_with_118_set_and_11e_clear() {
        assert!(!wants_substeps(true, false));
    }

    /// With the bytes as the player's constructor writes them (0 at 0x007E2844 and 0x007E285E), a head tracking wants
    /// substeps, so a seeking step gets the 1/30 s grid (Actor::CollectStepTimes 0x007D8D8D) from the rounded start to below t.
    #[test]
    fn a_head_tracking_with_the_constructed_bytes_adds_the_seek_grid() {
        assert!(wants_substeps(false, false));
        let grid = seek_substeps(0.1, 0.2);
        assert_eq!(grid.len(), 3, "{grid:?}");
        assert!(grid.iter().all(|&s| (0.09..0.2).contains(&s)), "{grid:?}");
    }
}

/// Contracts of the cutscene player, through core's public API (the exe's address in each name).
#[cfg(test)]
mod cutscene_tests {
    use crate::math::Vec3;

    /// Actor::Advance 0x007DA1E0 calls UpdateBetweenCategories (0x007D8610) before each action with the category of the action before it
    /// (-1 for the first, 0x007DA2FF) and once after the last with 0x7FFFFFFF (0x007DA314): the gads' crossing is made going from 20
    /// or below to above 20 (`CMP [EBP + 0xc], 0x14` at 0x007D862A), the offset's from 49 or below to above 49 (`CMP [EBP + 0xc], 0x32` at 0x007D872D).
    #[test]
    fn actor_advance_crosses_the_gads_at_20_and_the_offset_at_50() {
        use crate::conversation::cutscene::actor::AFTER_LAST;
        use crate::conversation::cutscene::actor::BEFORE_FIRST;
        use crate::conversation::cutscene::actor::crossings;
        assert_eq!(crossings(BEFORE_FIRST, 20), (false, false));
        assert_eq!(crossings(20, 21), (true, false));
        assert_eq!(crossings(BEFORE_FIRST, 30), (true, false));
        assert_eq!(crossings(49, 50), (false, true));
        assert_eq!(crossings(10, 60), (true, true));
        assert_eq!(crossings(60, 70), (false, false));
        assert_eq!(crossings(20, AFTER_LAST), (true, true));
        assert_eq!(crossings(50, AFTER_LAST), (false, false), "past both already");
        // A list that runs back down crosses again (0x007DA354: every entry, live or not).
        assert_eq!(crossings(60, 10), (false, false));
        assert_eq!(crossings(10, 30), (true, false));
    }

    /// UpdateBetweenCategories 0x007D8740..0x007D87F0: an actor with a camera target is turned to face it in the stage's frame, yaw
    /// and pitch from the direction, its roll kept.
    #[test]
    fn update_between_categories_turns_an_actor_toward_its_camera_target() {
        use crate::conversation::cutscene::actor::camera_target_turn;
        use crate::math::Quat;
        // Along +y: no yaw, no pitch.
        let turn = camera_target_turn(Vec3::ZERO, Vec3::new(0.0, 5.0, 0.0), Quat::IDENTITY);
        assert!(turn.rotate(Vec3::new(0.0, 1.0, 0.0)).y > 0.9999);
        // To -x the yaw is 90 degrees (the game's yaw 0 is +y, increasing toward -x).
        let turn = camera_target_turn(Vec3::new(1.0, 1.0, 1.0), Vec3::new(-4.0, 1.0, 1.0), Quat::IDENTITY);
        let forward = turn.rotate(Vec3::new(0.0, 1.0, 0.0));
        assert!(forward.x < -0.9999, "{forward:?}");
        // Up and away: the elevation of the direction, the roll of the old turn kept.
        let rolled = Quat::from_yaw_pitch_roll(0.0, 0.0, 30.0);
        let turn = camera_target_turn(Vec3::ZERO, Vec3::new(0.0, 1.0, 1.0), rolled);
        assert!((turn.pitch() - 45.0).abs() < 1e-3, "{}", turn.pitch());
        assert!((turn.roll() - 30.0).abs() < 1e-3, "{}", turn.roll());
    }

    /// GetHeight 0x007CE5E0 (FLD [EAX+0x64] at 0x007CE5E9): an actor with an appearance record has the record's height, as
    /// it is, whether above, below or at the default.
    #[test]
    fn get_height_0x007ce5e0_is_the_records_height() {
        use crate::conversation::cutscene::actor::get_height;
        for h in [2.25, 1.0, 1.75, 0.0] {
            assert_eq!(get_height(Some(h)), h);
        }
    }

    /// GetHeight 0x007CE5E0 (FLD [0x00B0F44C] at 0x007CE5ED): an actor with no appearance record is 1.75 tall.
    #[test]
    fn get_height_0x007ce5e0_without_a_record_is_the_default() {
        use crate::conversation::cutscene::actor::DEFAULT_HEIGHT;
        use crate::conversation::cutscene::actor::get_height;
        assert_eq!(DEFAULT_HEIGHT, 1.75);
        assert_eq!(get_height(None), DEFAULT_HEIGHT);
    }

    /// ApplyLookAtPitch 0x007DE220 scales the camera's height over its A place by the A actor's GetHeight over 1.75: an actor
    /// with no record scales it by one, so the camera rises by A's ground delta alone; one with a record of 3.5 doubles it.
    #[test]
    fn get_height_0x007ce5e0_an_actor_with_no_record_leaves_the_pitch_cameras_height_unscaled() {
        use crate::conversation::cutscene::actions::PitchPlaces;
        use crate::conversation::cutscene::actions::apply_look_at_pitch;
        use crate::conversation::cutscene::actor::get_height;
        use crate::math::{Quat, Vec3};
        let places = |record| PitchPlaces {
            height_a: get_height(record),
            ground_delta_a: 0.25,
            ground_delta_b: 0.0,
            height_b: get_height(None),
            place_a: Vec3::new(0.0, 0.0, 1.0),
            place_b: Vec3::new(0.0, 4.0, 1.0),
        };
        let at = Vec3::new(0.0, 0.0, 3.0);
        let (bare, _) = apply_look_at_pitch(at, Quat::IDENTITY, &places(None));
        assert!((bare.z - 3.25).abs() < 1e-6);
        let (tall, _) = apply_look_at_pitch(at, Quat::IDENTITY, &places(Some(3.5)));
        assert!((tall.z - 5.25).abs() < 1e-6);
    }
}

#[cfg(test)]
mod euler_tests {
    use super::*;

    /// `DispatchMappedCreatureAnimationSounds` (0x007CE560) dispatches a creature's clip sounds only for an actor mapped to
    /// one (+0x1C0 not -1 and `GetMappedCreature` non-null); a figure's are never heard.
    #[test]
    fn only_a_mapped_creatures_clip_sounds_are_dispatched() {
        assert!(dispatch_mapped_sounds(true, true));
        assert!(!dispatch_mapped_sounds(false, true));
    }

    /// The cut's player's +0x11B gates the dispatch: unset, even a mapped creature's clip sounds are not dispatched.
    #[test]
    fn the_players_flag_gates_the_dispatch() {
        assert!(!dispatch_mapped_sounds(true, false));
        assert!(!dispatch_mapped_sounds(false, false));
    }
}
