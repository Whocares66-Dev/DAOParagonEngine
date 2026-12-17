use super::super::ms_seconds;
use super::*;
use std::sync::Arc;

/// A clip that walks along its own +y at `speed` metres a second and turns about z at `turn` degrees a second, for
/// `length` seconds.
struct Straight {
    length: f32,
    speed: f32,
    turn: f32,
}

impl GobClip for Straight {
    fn length(&self) -> f32 {
        self.length
    }
    fn translation_at(&self, seconds: f32) -> Option<Vec3> {
        Some(Vec3::new(0.0, self.speed * seconds, 0.0))
    }
    fn rotation_at(&self, seconds: f32) -> Option<Quat> {
        Some(Quat::from_yaw_pitch_roll(self.turn * seconds, 0.0, 0.0))
    }
}

/// Fixture: a clip's length, seconds.
const LENGTH: f32 = 1.0;
/// Fixture: a frame at 30 Hz in whole milliseconds.
const FRAME_MS: i32 = 33;

fn walking() -> Straight {
    Straight {
        length: LENGTH,
        speed: 1.0,
        turn: 0.0,
    }
}

fn near(a: Vec3, b: Vec3) -> bool {
    a.distance(b) < 1e-4
}

/// `ApplyRootMotion` (0x006A3150) gives the root motion `ftol(dt x 1000)` whole milliseconds
/// (0x006A327A-0x006A3283): a frame under a millisecond is 0, which updates nothing (no pose, the creature left
/// alone); a longer one is truncated, and each update moves the clip's time on.
#[test]
fn a_frame_is_its_whole_milliseconds_and_one_under_a_millisecond_updates_nothing() {
    assert_eq!(crate::ai::movement::controller_ms(0.0009), 0);
    assert_eq!(crate::ai::movement::controller_ms(0.0339), FRAME_MS);
    let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
    assert_eq!(motion.update(crate::ai::movement::controller_ms(0.0009)), None);
    let first = motion.update(FRAME_MS).and_then(|p| p.place).expect("a place");
    let second = motion.update(FRAME_MS).and_then(|p| p.place).expect("a place");
    assert!(
        second.distance(Vec3::ZERO) > first.distance(Vec3::ZERO),
        "{first:?} {second:?}"
    );
}

/// `ApplyRootMotion` (0x006A3150) sets the orientation with its z zeroed (0x006A34CF) and normalised
/// (`Vector3::Normalized` 0x00451A30 at 0x006A34E2): a tilted one is laid flat and made unit, and one straight up
/// faces (1, 0, 0).
#[test]
fn the_orientation_set_is_flat_and_unit() {
    assert!(near(
        applied_orientation(Vec3::new(3.0, 4.0, 5.0)),
        Vec3::new(0.6, 0.8, 0.0)
    ));
    assert!(near(applied_orientation(Vec3::new(0.0, 2.0, 0.0)), Vec3::Y));
    assert_eq!(applied_orientation(Vec3::Z), Vec3::X);
}

/// `GetRootTranslation` (0x00A39260): the clip's translation turned by the frame, the yaw of the creature's
/// orientation (`Start` 0x00A65BD0), from the place it started: a clip walking its +y, begun facing -x (a bearing
/// of 90), carries the creature along -x; its orientation stays the creature's.
#[test]
fn a_clip_carries_the_creature_along_its_facing() {
    let mut motion = RootMotion::start(walking(), Vec3::new(10.0, 0.0, 0.0), -Vec3::X, 1.0, 1.0, 1.0);
    let mut last = None;
    for _ in 0..40 {
        if let Some(pose) = motion.update(FRAME_MS) {
            last = Some(pose);
            if pose.ended {
                break;
            }
        }
    }
    let pose = last.expect("a pose");
    assert!(pose.ended);
    assert!(near(pose.place.expect("a place"), Vec3::new(9.0, 0.0, 0.0)), "{pose:?}");
    assert!(near(pose.orientation.expect("a turn"), -Vec3::X), "{pose:?}");
    assert!(!motion.is_root_motion_clip_held(), "reset at the end (0x00A65CF0)");
}

/// `RootMotion::Start` (0x00A65BD0, +0x40 = the clip at 0x00A65BF6): a clip with a gob track is held, and the root
/// motion runs.
#[test]
fn root_motion_start_0x00a65bd0_holds_a_clip_with_a_gob_track() {
    let motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
    assert!(motion.is_root_motion_clip_held());
    assert!(motion.runs());
}

/// `RootMotion::Start` (0x00A65BD0) case by case: where it starts, the orientation and the play rate given, and the
/// first update's place for a clip walking its +y.
#[test]
fn root_motion_start_0x00a65bd0_places_the_first_update() {
    let walked = ms_seconds(FRAME_MS);
    let from = Vec3::new(10.0, -4.0, 2.0);
    #[rustfmt::skip]
        let cases = [
            // +0x3C = 0 at 0x00A65BE2: the clip's clock starts at 0, so the first update's pose is the clip at that
            // update's milliseconds.
            ("the clock starts at 0", (Vec3::ZERO, Vec3::Y, 1.0), Vec3::new(0.0, walked, 0.0)),
            // +0x0 from the position at 0x00A65C0A-0x00A65C14: the clip's translation is measured from the place given.
            ("from the place given", (from, Vec3::Y, 1.0), from + Vec3::new(0.0, walked, 0.0)),
            // +0x20 = +0x10 at 0x00A65C48-0x00A65C5D: the frame is the base, so a clip walking its +y, begun facing +x
            // (a bearing of -90), carries the creature along +x.
            ("framed by the start's yaw", (Vec3::ZERO, Vec3::X, 1.0), Vec3::new(walked, 0.0, 0.0)),
            // +0x30 = the rate at 0x00A65C60: the clock goes on by `ftol(ms x rate)`; at a rate of 2 a frame's update
            // plays twice its milliseconds of the clip.
            ("at the play rate", (Vec3::ZERO, Vec3::Y, 2.0), Vec3::new(0.0, ms_seconds(2 * FRAME_MS), 0.0)),
        ];
    for (case, (at, orientation, rate), place) in cases {
        let mut motion = RootMotion::start(walking(), at, orientation, 1.0, 1.0, rate);
        let pose = motion.update(FRAME_MS).expect("a step");
        assert!(near(pose.place.expect("a place"), place), "{case}: {pose:?}");
    }
}

/// `RootMotion::Start` (0x00A65BD0, `Quaternion::Yaw` 0x004EE310 then `FromYawPitchRoll(yaw, 0, 0)` 0x004EE200):
/// the base is the yaw alone; an orientation tipped up out of the ground keeps only its bearing, so a clip that
/// does not turn answers a level orientation.
#[test]
fn root_motion_start_0x00a65bd0_keeps_only_the_yaw_of_the_orientation() {
    let tipped = Vec3::new(-1.0, 0.0, 1.0);
    let mut motion = RootMotion::start(walking(), Vec3::ZERO, tipped, 1.0, 1.0, 1.0);
    let pose = motion.update(FRAME_MS).expect("a step");
    assert!(near(pose.orientation.expect("a turn"), -Vec3::X), "{pose:?}");
}

/// `RootMotion::Start` (0x00A65BD0, +0x34 and +0x38 = 1.0 at 0x00A65C66-0x00A65C6B): with the scales left at 1 the
/// clip's translation and turn are its own, unscaled.
#[test]
fn root_motion_start_0x00a65bd0_sets_both_scales_to_one() {
    let clip = Straight {
        length: LENGTH,
        speed: 1.0,
        turn: 90.0,
    };
    let mut motion = RootMotion::start(clip, Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
    let pose = motion.update(FRAME_MS).expect("a step");
    let walked = ms_seconds(FRAME_MS);
    assert!(
        near(pose.place.expect("a place"), Vec3::new(0.0, walked, 0.0)),
        "{pose:?}"
    );
    let facing = pose.orientation.expect("a turn").to_angle();
    let expected = 90.0 * walked;
    assert!((facing - expected).abs() < 1e-2, "{facing} against {expected}");
}

/// `RootMotion::Update` (0x00A65ED0): a step under a millisecond does nothing, and the time is whole milliseconds
/// of the rate's share (0x00A65F0F).
#[test]
fn root_motion_update_0x00a65ed0_does_nothing_under_a_millisecond() {
    let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 0.5);
    assert_eq!(motion.update(1), None);
    let pose = motion.update(FRAME_MS).expect("a step");
    // 16 ms of the clip: 0.016 m along +y.
    assert!(
        near(pose.place.expect("a place"), Vec3::new(0.0, 0.016, 0.0)),
        "{pose:?}"
    );
}

/// `SetYawScale` (0x00A65D10): with a scale of 2, a clip turning 90 degrees over its length has its frame turned a
/// further 90, so a start that walks its +y sets off along the scaled way; its orientation turns by twice the
/// clip's.
#[test]
fn set_yaw_scale_0x00a65d10_turns_the_frame_by_the_scaled_end_turn() {
    let clip = Straight {
        length: LENGTH,
        speed: 1.0,
        turn: 90.0,
    };
    let mut motion = RootMotion::start(clip, Vec3::ZERO, Vec3::Y, 1.0, 2.0, 1.0);
    let pose = motion.update(FRAME_MS).expect("a step");
    // The frame is a quarter turn: +y becomes -x.
    let place = pose.place.expect("a place");
    assert!(place.x < 0.0 && place.y.abs() < 1e-4, "{place:?}");
    let facing = pose.orientation.expect("a turn").to_angle();
    let expected = 2.0 * 90.0 * ms_seconds(FRAME_MS);
    assert!((facing - expected).abs() < 1e-2, "{facing} against {expected}");
}

/// `UpdateMovement` (0x006BBA83, `AddRotation` 0x00A65E60): the controller's turn turns the base and the frame of a
/// clip with no turn of its own, and not one that turns by itself.
#[test]
fn the_controllers_turn_turns_only_a_clip_without_its_own() {
    let mut still = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
    still.turn_by(90.0);
    let pose = still.update(FRAME_MS).expect("a step");
    assert!(near(pose.orientation.expect("a turn"), -Vec3::X), "{pose:?}");
    let turning = Straight {
        length: LENGTH,
        speed: 0.0,
        turn: 90.0,
    };
    let mut own = RootMotion::start(turning, Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
    own.turn_by(90.0);
    let pose = own.update(FRAME_MS).expect("a step");
    assert!(pose.orientation.expect("a turn").to_angle() < 10.0, "{pose:?}");
}

/// `CCCreature::UpdateMovement` (0x006BBAF3..0x006BBB2A): the yaw handed to `FromYawPitchRoll` is the plain
/// difference of the two `ToAngle`s, not wrapped; a turn 360 degrees off is the same rotation of the base and the
/// frame.
#[test]
fn update_movement_turns_the_root_motion_alike_for_a_yaw_a_full_turn_off() {
    let mut short = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
    short.turn_by(90.0);
    let mut long = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
    long.turn_by(-270.0);
    let a = short.update(FRAME_MS).expect("a step");
    let b = long.update(FRAME_MS).expect("a step");
    assert!(
        near(a.orientation.expect("a turn"), b.orientation.expect("a turn")),
        "{a:?} {b:?}"
    );
    assert!(
        near(a.place.expect("a place"), b.place.expect("a place")),
        "{a:?} {b:?}"
    );
}

/// `CCCreature::UpdateMovement` (0x006BBB2A) adds the turn once, at the update after it is given: a second update
/// with no new turn turns no further.
#[test]
fn update_movement_turn_is_added_once() {
    let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
    motion.turn_by(90.0);
    let first = motion.update(FRAME_MS).expect("a step");
    let second = motion.update(FRAME_MS).expect("a step");
    assert!(near(first.orientation.expect("a turn"), -Vec3::X), "{first:?}");
    assert!(near(second.orientation.expect("a turn"), -Vec3::X), "{second:?}");
}

/// `RootMotion::Rebase` (0x00A661E0): the place moved so the clip's translation at its time, turned by the base,
/// ends at the place given.
#[test]
fn rebase_0x00a661e0_ends_the_clips_translation_at_the_place() {
    let mut motion = RootMotion::start(walking(), Vec3::ZERO, -Vec3::X, 1.0, 1.0, 1.0);
    motion.update(FRAME_MS);
    let at = Vec3::new(5.0, 5.0, 0.0);
    motion.rebase(at);
    let pose = motion.root_pose(motion.clip.as_ref().expect("a clip"));
    assert!(near(pose.0, at), "{pose:?}");
}

/// A lunge (`StartRootMotionLunge` 0x006A3C50): no clip, the place eased to the target by the share of the time
/// left, the orientation not given; its flags cleared (`EndShared`) it runs no more, and `Reset` (0x00A65CF0)
/// leaves it.
#[test]
fn a_lunge_eases_its_place_until_its_flags_are_cleared() {
    let target = Vec3::new(1.0, 0.0, 0.0);
    let mut lunge: RootMotion<Straight> = RootMotion::lunge(Vec3::ZERO, Vec3::Y, target, 100, 1.0);
    assert!(!lunge.is_root_motion_clip_held());
    lunge.reset();
    assert!(lunge.runs(), "Reset leaves a lunge");
    // Half the time: the share of what is left is 50 / (100 - 50), the whole way.
    let pose = lunge.update(50).expect("a step");
    assert!(near(pose.place.expect("a place"), target), "{pose:?}");
    assert_eq!(pose.orientation, None);
    lunge.clear_flags();
    assert!(!lunge.runs());
}

/// `StartRootMotionLunge` (0x006A3C50, the target at +0x50 by 0x006A3C90 and +0x68 set at 0x006A3C97): the place is
/// eased from where it started straight toward the place given, step by step.
#[test]
fn start_root_motion_lunge_0x006a3c50_eases_the_place_to_the_target() {
    let target = Vec3::new(2.0, 0.0, 0.0);
    let mut lunge: RootMotion<Straight> = RootMotion::lunge(
        Vec3::ZERO,
        Vec3::Y,
        target,
        crate::game::combat::attack::swing::LUNGE_MS,
        1.0,
    );
    let first = lunge.update(FRAME_MS).expect("a step").place.expect("a place");
    assert!(first.x > 0.0 && first.x < target.x && first.y == 0.0, "{first:?}");
    let second = lunge.update(FRAME_MS).expect("a step").place.expect("a place");
    assert!(second.x > first.x && second.x < target.x, "{second:?}");
}

/// `StartRootMotionLunge` (0x006A3C50, +0x6A set at 0x006A3C86): the lunge runs with no clip held.
#[test]
fn start_root_motion_lunge_0x006a3c50_runs_with_no_clip() {
    let lunge: RootMotion<Straight> = RootMotion::lunge(
        Vec3::ZERO,
        Vec3::Y,
        Vec3::X,
        crate::game::combat::attack::swing::LUNGE_MS,
        1.0,
    );
    assert!(lunge.runs());
    assert!(!lunge.is_root_motion_clip_held());
}

/// `StartRootMotionLunge` (0x006A3C50, +0x69 cleared at 0x006A3C7D): the yaw is not eased, so no update gives an
/// orientation, not even after the controller's turn.
#[test]
fn start_root_motion_lunge_0x006a3c50_eases_no_yaw() {
    let mut lunge: RootMotion<Straight> = RootMotion::lunge(
        Vec3::ZERO,
        Vec3::Y,
        Vec3::X,
        crate::game::combat::attack::swing::LUNGE_MS,
        1.0,
    );
    for turn in [0.0, 90.0] {
        lunge.turn_by(turn);
        let pose = lunge.update(FRAME_MS).expect("a step");
        assert_eq!(pose.orientation, None, "turn {turn}");
        assert!(pose.place.is_some());
    }
}

/// `StartRootMotionLunge` (0x006A3C50, +0x64 = 0x1F4 at 0x006A3C9E): the ease ends at
/// [`crate::game::combat::attack::swing::LUNGE_MS`]. In frames of a fifth of it, the share of what is left after
/// each step's time is 1/4, 1/3, 1/2, then all of it, so the place is three quarters of the way after three frames
/// and at the target after the fourth, where it stays.
#[test]
fn start_root_motion_lunge_0x006a3c50_reaches_the_target_by_its_500_ms_end() {
    let target = Vec3::new(4.0, 0.0, 0.0);
    let mut lunge: RootMotion<Straight> = RootMotion::lunge(
        Vec3::ZERO,
        Vec3::Y,
        target,
        crate::game::combat::attack::swing::LUNGE_MS,
        1.0,
    );
    assert_eq!(lunge.end_ms(), crate::game::combat::attack::swing::LUNGE_MS);
    let frame = crate::game::combat::attack::swing::LUNGE_MS / 5;
    let mut place = Vec3::ZERO;
    for _ in 0..3 {
        place = lunge.update(frame).expect("a step").place.expect("a place");
    }
    assert!(near(place, target * 0.75), "{place:?}");
    for _ in 0..3 {
        place = lunge.update(frame).expect("a step").place.expect("a place");
        assert!(near(place, target), "{place:?}");
    }
}

/// `CCCreature::ClearRootMotionFlags` (0x006A3CD0, 0x006A3CE1-0x006A3CED): the three flags +0x68..+0x6A zeroed, so
/// a lunge under way runs no more and gives no place.
#[test]
fn clear_root_motion_flags_0x006a3cd0_stops_a_lunge() {
    let target = Vec3::new(1.0, 0.0, 0.0);
    let mut lunge: RootMotion<Straight> = RootMotion::lunge(Vec3::ZERO, Vec3::Y, target, 100, 1.0);
    lunge.update(FRAME_MS);
    lunge.clear_root_motion_flags();
    assert!(!lunge.runs(), "the no-clip byte +0x6A is off");
    let pose = lunge.update(FRAME_MS).expect("a step");
    assert_eq!(pose.place, None, "no ease of the place (+0x68)");
    assert_eq!(pose.orientation, None);
}

/// `ClearRootMotionFlags` (0x006A3CF3): the placement's end time (+0xE4 of the animation, +0x64 here) is zeroed.
#[test]
fn clear_root_motion_flags_0x006a3cd0_zeroes_the_end_time() {
    let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).placed(
        Some(Vec3::new(2.0, 0.0, 0.0)),
        Some(90.0),
        500,
    );
    assert_eq!(motion.end_ms(), 500);
    motion.clear_root_motion_flags();
    assert_eq!(motion.end_ms(), 0);
}

/// `EndShared` (0x00746AD3-0x00746AE1) clears the flags alone: the end time stays, which only
/// `ClearRootMotionFlags` (0x006A3CD0, an attack's end) zeroes.
#[test]
fn end_shareds_clear_keeps_the_end_time() {
    let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).placed(None, Some(90.0), 500);
    motion.clear_flags();
    assert_eq!(motion.end_ms(), 500);
}

/// `ClearRootMotionFlags` (0x006A3CD0) makes only its four stores: the clip held, its time and the place stay, so
/// the clip's own root motion goes on from where it was, unplaced (its translation in the start's frame, not the
/// placement's yaw).
#[test]
fn clear_root_motion_flags_0x006a3cd0_keeps_the_clip_its_time_and_place() {
    let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).placed(None, Some(90.0), 101);
    motion.update(FRAME_MS);
    motion.clear_root_motion_flags();
    assert!(motion.is_root_motion_clip_held());
    assert!(motion.runs());
    let pose = motion.update(FRAME_MS).expect("a step");
    assert!(!pose.ended);
    // Two frames of the clip walking +y at 1 m/s, along +y: the time went on from the first frame.
    let place = pose.place.expect("a place");
    let walked = 2.0 * ms_seconds(FRAME_MS);
    assert!(place.x.abs() < 1e-4 && (place.y - walked).abs() < 1e-4, "{place:?}");
}

/// `SEffectsHolder_OnSyncEffectApplied` (0x006B9229..0x006B9237) clears the animation's +0xE8..+0xEA of the root
/// motion under way, before the effect's own clip is played: a placement so cleared no longer eases, and the clip
/// held goes on as an unplaced start of it does.
#[test]
fn cleared_flags_0x006b9237_leave_no_placement_for_the_effects_clip() {
    let mut placed = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).placed(
        Some(Vec3::new(5.0, 0.0, 0.0)),
        Some(90.0),
        101,
    );
    placed.clear_flags();
    let mut plain = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
    for _ in 0..10 {
        assert_eq!(placed.update(FRAME_MS), plain.update(FRAME_MS));
    }
}

/// `CCObject::IsRootMotionClipHeld` (0x00695670): the animation's +0xC0 set (`SETNZ` at 0x00695687) is a clip held;
/// a clip started is held until `Reset` (0x00A65CF0) clears it, and a lunge's root motion runs with no clip at
/// +0xC0, so none is held even while it runs. (With no animation, the `JZ` at 0x0069567D, none is held: the callers
/// ask through the creature's optional root motion.)
#[test]
fn is_root_motion_clip_held_0x00695670() {
    let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
    assert!(motion.is_root_motion_clip_held());
    motion.reset();
    assert!(!motion.is_root_motion_clip_held());
    let lunge: RootMotion<Straight> = RootMotion::lunge(Vec3::ZERO, Vec3::Y, Vec3::X, 100, 1.0);
    assert!(lunge.runs());
    assert!(!lunge.is_root_motion_clip_held());
}

/// `RootMotion::Update` (0x00A65ED0, the +0x69 branch): a placement's yaw eases the base, and the translation is in
/// the target yaw's frame.
#[test]
fn a_placement_eases_the_turn_and_frames_the_translation_by_its_yaw() {
    let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).placed(None, Some(90.0), 101);
    let mut pose = None;
    for _ in 0..10 {
        pose = motion.update(FRAME_MS).or(pose);
    }
    let pose = pose.expect("a pose");
    assert!(near(pose.orientation.expect("a turn"), -Vec3::X), "{pose:?}");
    let place = pose.place.expect("a place");
    assert!(place.x < 0.0 && place.y.abs() < 1e-4, "{place:?}");
}

/// `RootMotion::Update` (0x00A65ED0, `FIDIV` at 0x00A65F4C): the eases' share is the frame's ms as given over the
/// time left after the step, not the rate-scaled step: at half rate, 50 ms with the time gone to 25 of 100 is two
/// thirds of the way.
#[test]
fn root_motion_update_0x00a65ed0_eases_by_the_frames_ms_not_the_step() {
    let target = Vec3::new(3.0, 0.0, 0.0);
    let mut lunge: RootMotion<Straight> = RootMotion::lunge(Vec3::ZERO, Vec3::Y, target, 100, 0.5);
    let place = lunge.update(50).expect("a step").place.expect("a place");
    assert!(near(place, Vec3::new(2.0, 0.0, 0.0)), "{place:?}");
}

/// `RootMotion::Update` (0x00A65ED0): the place is eased (0x00A65F6B-0x00A65FFB) before the clip's pose is taken
/// from it (`GetRootTranslation` at 0x00A66151), so a frame's pose is the clip's translation from this frame's
/// eased place.
#[test]
fn root_motion_update_0x00a65ed0_takes_the_pose_from_the_place_eased_this_frame() {
    let target = Vec3::new(2.0, 0.0, 0.0);
    let mut motion =
        RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).placed(Some(target), None, 2 * FRAME_MS);
    let pose = motion.update(FRAME_MS).expect("a step");
    // The share is 33 / (66 - 33): the whole way, then the clip's 33 ms along +y.
    let walked = ms_seconds(FRAME_MS);
    assert!(
        near(pose.place.expect("a place"), Vec3::new(2.0, walked, 0.0)),
        "{pose:?}"
    );
}

/// `RootMotion::Update` (0x00A65ED0, `ADD [ESI+0x3C], EAX` at 0x00A65F25, before the test of the clip and of +0x6A
/// at 0x00A65F28-0x00A65F35): a root motion that does not run still has the step added to its time, and answers
/// false with neither a place nor an orientation.
#[test]
fn root_motion_update_0x00a65ed0_adds_the_step_to_the_time_of_one_that_does_not_run() {
    let mut lunge: RootMotion<Straight> = RootMotion::lunge(Vec3::ZERO, Vec3::Y, Vec3::X, 100, 1.0);
    lunge.clear_flags();
    let pose = lunge.update(40).expect("a step");
    assert_eq!((pose.place, pose.orientation, pose.ended), (None, None, false));
    assert_eq!(lunge.time_ms, 40);
}

/// `RootMotion::Update` (0x00A65ED0, `CMP ECX, EAX` / `JGE` at 0x00A65F3E): a time that reaches the end time
/// (+0x64) with this step eases nothing; the lunge answers the place where it was.
#[test]
fn root_motion_update_0x00a65ed0_eases_nothing_once_the_time_reaches_the_end() {
    let start = Vec3::new(1.0, 1.0, 0.0);
    let mut lunge: RootMotion<Straight> = RootMotion::lunge(start, Vec3::Y, Vec3::new(5.0, 1.0, 0.0), 100, 1.0);
    let pose = lunge.update(100).expect("a step");
    assert_eq!(pose.place, Some(start));
}

/// `RootMotion::Update` (0x00A65ED0, 0x00A65F75-0x00A65FFB): the place goes straight toward the target by the
/// distance left times the share: 20 ms with the time gone to 20 of 100 is a quarter of the way to (3, 4, 0); a
/// share over 1 is 1 (0x00A65F65) and lands on the target.
#[test]
fn root_motion_update_0x00a65ed0_moves_the_place_the_share_of_the_way_to_its_target() {
    let target = Vec3::new(3.0, 4.0, 0.0);
    let mut lunge: RootMotion<Straight> = RootMotion::lunge(Vec3::ZERO, Vec3::Y, target, 100, 1.0);
    let place = lunge.update(20).expect("a step").place.expect("a place");
    assert!(near(place, Vec3::new(0.75, 1.0, 0.0)), "{place:?}");
    // 70 ms with the time gone to 90: 70 / 10, held to 1.
    let place = lunge.update(70).expect("a step").place.expect("a place");
    assert!(near(place, target), "{place:?}");
}

/// `RootMotion::Update` (0x00A65ED0, `CMP [ESI+0x3C], EAX` / `JLE` at 0x00A660E0): a time equal to the clip's
/// length is not past it, so the clip is still held; one past it is held at the length (0x00A660ED) and the pose is
/// the clip's end.
#[test]
fn root_motion_update_0x00a65ed0_holds_the_time_at_the_clips_length() {
    let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
    let whole = length_ms(&walking());
    let pose = motion.update(whole).expect("a step");
    assert!(!pose.ended, "{pose:?}");
    assert!(motion.is_root_motion_clip_held());
    assert!(near(pose.place.expect("a place"), Vec3::new(0.0, 1.0, 0.0)), "{pose:?}");
    let pose = motion.update(FRAME_MS).expect("a step");
    assert!(pose.ended, "{pose:?}");
    assert!(near(pose.place.expect("a place"), Vec3::new(0.0, 1.0, 0.0)), "{pose:?}");
}

/// `RootMotion::Update` (0x00A65ED0, `GetRootRotation` at 0x00A6616D given +0x10 after the ease at
/// 0x00A66008-0x00A660CA): the orientation answered is from the base as eased this frame: a placement's yaw of 90
/// with the whole share turns a clip that does not turn to -x in its first frame.
#[test]
fn root_motion_update_0x00a65ed0_answers_the_orientation_of_the_base_eased_this_frame() {
    let mut motion =
        RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).placed(None, Some(90.0), 2 * FRAME_MS);
    let pose = motion.update(FRAME_MS).expect("a step");
    assert!(near(pose.orientation.expect("a turn"), -Vec3::X), "{pose:?}");
}

/// A play of a clip with no gob track holds no clip in the root motion (`RootMotion::Start` 0x00A65BD0 keeps the
/// clip only where `AnimClip::HasGobAnim` 0x00A38F20 says it has one), and a placement's yaw then given to it
/// (`ApplyAnimationPlacement` 0x007A3370) turns nothing: `RootMotion::Update` (0x00A65ED0) eases toward the targets
/// only while a clip is held or the no-clip byte is set. So a deathblow whose cast clip has no gob track (the
/// dual-wield cast row 305, `mh_c.dw_dblow_atk_v2`, whose `.gad` has AnimationHasGobAnim 0) leaves its attacker
/// facing as it stood, while one with a gob track (row 329, `mh_c.sw_decap_atk`) turns it toward its victim (#567).
#[test]
fn root_motion_start_0x00a65bd0_without_a_gob_clip_turns_nothing_for_a_placement() {
    let mut motion: RootMotion<Straight> = RootMotion::default();
    motion.play(None, Vec3::ZERO, Vec3::Y, 1.0);
    motion.place_toward(None, Some(90.0), 2 * FRAME_MS);
    assert!(!motion.runs());
    let pose = motion.update(FRAME_MS).expect("a step");
    assert_eq!((pose.place, pose.orientation, pose.ended), (None, None, false));
}

/// `RootMotion::Update` (0x00A65ED0, `Reset` 0x00A65CF0 called at 0x00A66178 after the two outputs are written):
/// the update whose time ran past the clip's length still answers its pose; the next one does not run and answers
/// nothing.
#[test]
fn root_motion_update_0x00a65ed0_resets_after_the_pose_of_a_clip_run_out() {
    let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
    let last = motion.update(length_ms(&walking()) + 1).expect("a step");
    assert!(
        last.ended && last.place.is_some() && last.orientation.is_some(),
        "{last:?}"
    );
    assert!(!motion.runs());
    let after = motion.update(FRAME_MS).expect("a step");
    assert_eq!((after.place, after.orientation, after.ended), (None, None, false));
}

/// `RootMotion::RootMotion` (0x00A65B70) stores the play rate 0.0, so a record no play started (`Start` 0x00A65BD0
/// gives the rate), with the no-clip byte and a placement's target, steps nothing (`Update` 0x00A65ED0: `ftol(ms x
/// 0)` is under 1) and eases nothing.
#[test]
fn root_motion_0x00a65b70_a_record_never_started_stands_still() {
    let mut motion: RootMotion<Straight> = RootMotion::default();
    motion.run_without_clip();
    motion.place_toward(Some(Vec3::new(1.0, 0.0, 0.0)), Some(90.0), 100);
    assert_eq!(motion.update(FRAME_MS), None);
    assert_eq!(motion.place, Vec3::ZERO);
}

/// `RootMotion::Update` (0x00A65ED0, 0x00A6618A-0x00A661D0), with no clip and the no-clip flag: the place is
/// answered only with the place flag (+0x68), the orientation, the eased base's y axis (`GetYAxis` 0x004CBD30),
/// only with the yaw flag (+0x69), and neither with neither (the answer false).
#[test]
fn root_motion_update_0x00a65ed0_answers_with_no_clip_only_what_its_flags_ease() {
    let target = Vec3::new(1.0, 0.0, 0.0);
    let mut place_only: RootMotion<Straight> = RootMotion::lunge(Vec3::ZERO, Vec3::Y, target, 100, 1.0);
    let pose = place_only.update(50).expect("a step");
    assert!(near(pose.place.expect("a place"), target), "{pose:?}");
    assert_eq!(pose.orientation, None);

    let mut yaw_only: RootMotion<Straight> = RootMotion::lunge(Vec3::ZERO, Vec3::Y, target, 100, 1.0);
    yaw_only.target = None;
    yaw_only.place_toward(None, Some(90.0), 100);
    let pose = yaw_only.update(50).expect("a step");
    assert_eq!(pose.place, None);
    assert!(near(pose.orientation.expect("a turn"), -Vec3::X), "{pose:?}");

    let mut neither: RootMotion<Straight> = RootMotion::lunge(Vec3::ZERO, Vec3::Y, target, 100, 1.0);
    neither.target = None;
    let pose = neither.update(50).expect("a step");
    assert_eq!((pose.place, pose.orientation), (None, None));
}

/// Fixture: a held clip's row, and its `AnimName` as the Animations table gives it (padded, as `LoadAnimNames`
/// trims).
const TURN_ROW: i32 = 59;
const TURN_NAME: &str = "turnr90";

/// The Animations table's names of [`TURN_ROW`] alone: [`TURN_NAME`] padded as the table gives it.
const NAMES: crate::test_support::Tables = crate::test_support::Tables {
    strings: &[(crate::tables::anim_base::ID, "AnimName", TURN_ROW, " turnr90	")],
    ..crate::test_support::Tables::NONE
};

/// `AnimBase::StopAnimation` (0x00A606B0): stopping the clip the root motion holds, by its row's name, resets it at
/// once (`RootMotion::Reset` 0x00A65CF0, called at 0x00A606E3): it no longer runs, so the clip's travel left is not
/// made.
#[test]
fn stop_animation_0x00a606b0_resets_the_root_motion_of_the_clip_stopped() {
    let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).of_row(TURN_ROW);
    motion.update(FRAME_MS);
    assert!(motion.stop_animation(&NAMES, TURN_NAME));
    assert!(!motion.is_root_motion_clip_held());
    assert!(!motion.runs(), "a reset root motion runs nothing");
}

/// `AnimBase::StopAnimation` (0x00A606B0): another clip stopped, or the held one's name in another case
/// (`std::operator==` 0x004C0DE0 compares with case), leaves the root motion running.
#[test]
fn stop_animation_0x00a606b0_leaves_the_root_motion_for_another_clip() {
    let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).of_row(TURN_ROW);
    assert!(!motion.stop_animation(&NAMES, "walkf"));
    assert!(!motion.stop_animation(&NAMES, "TurnR90"));
    assert!(motion.is_root_motion_clip_held());
    assert!(motion.runs());
}

/// `AnimBase::StopAnimation` (0x00A606B0, the test of +0xC0 at 0x00A606C1): a lunge holds no clip, so no stop
/// resets it.
#[test]
fn stop_animation_0x00a606b0_leaves_a_lunge() {
    let mut lunge: RootMotion<Straight> = RootMotion::lunge(Vec3::ZERO, Vec3::Y, Vec3::X, 100, 1.0).of_row(TURN_ROW);
    assert!(!lunge.stop_animation(&NAMES, TURN_NAME));
    assert!(lunge.runs());
}

/// `RootMotion::Reset` (0x00A65CF0, the `JZ` at 0x00A65CF5): with no clip held (a lunge), nothing changes: its
/// clock, end time and flags stay, and it goes on easing its place and yaw.
#[test]
fn reset_0x00a65cf0_leaves_a_root_motion_holding_no_clip() {
    let target = Vec3::new(4.0, 0.0, 0.0);
    let mut lunge: RootMotion<Straight> =
        RootMotion::lunge(Vec3::ZERO, Vec3::Y, target, 100, 1.0).placed(Some(target), Some(90.0), 100);
    lunge.update(20);
    lunge.reset();
    assert_eq!(lunge.end_ms(), 100);
    assert_eq!(lunge.time_ms, 20);
    assert!(lunge.runs(), "the no-clip flag +0x6A stays");
    let pose = lunge.update(20).expect("a step");
    assert!(pose.place.is_some(), "the place ease +0x68 stays");
    assert!(pose.orientation.is_some(), "the yaw ease +0x69 stays");
}

/// `RootMotion::Reset` (0x00A65CF0, 0x00A65CF7-0x00A65CFD): with a clip held, the clip is let go and the clock and
/// the end time go to 0.
#[test]
fn reset_0x00a65cf0_lets_the_clip_go_with_its_clock_and_end_time() {
    let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).placed(None, None, 500);
    motion.update(FRAME_MS);
    assert_eq!(motion.time_ms, FRAME_MS);
    motion.reset();
    assert!(!motion.is_root_motion_clip_held());
    assert_eq!(motion.time_ms, 0);
    assert_eq!(motion.end_ms(), 0);
}

/// `RootMotion::Reset` (0x00A65CF0, 0x00A65D00-0x00A65D06): with a clip held, the three flags go off with it, so
/// the root motion runs nothing after: its update gives neither a place nor an orientation, though the placement
/// eased both.
#[test]
fn reset_0x00a65cf0_clears_the_flags_so_nothing_runs() {
    let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).placed(
        Some(Vec3::new(2.0, 0.0, 0.0)),
        Some(90.0),
        500,
    );
    motion.update(FRAME_MS);
    motion.reset();
    assert!(!motion.runs());
    let pose = motion.update(FRAME_MS).expect("a step");
    assert_eq!((pose.place, pose.orientation, pose.ended), (None, None, false));
}

/// `RootMotion::Reset` (0x00A65CF0) makes only its six stores: the place (+0), the base (+0x10), the frame (+0x20),
/// the rate (+0x30) and the scales (+0x34, +0x38) stay as they were.
#[test]
fn reset_0x00a65cf0_leaves_the_place_turns_rate_and_scales() {
    let clip = Straight {
        length: LENGTH,
        speed: 1.0,
        turn: 90.0,
    };
    let mut motion = RootMotion::start(clip, Vec3::new(1.0, 2.0, 0.0), -Vec3::X, 0.5, 2.0, 0.75);
    motion.update(FRAME_MS);
    let (place, base, frame) = (motion.place, motion.base, motion.frame);
    motion.reset();
    assert_eq!((motion.place, motion.base, motion.frame), (place, base, frame));
    assert_eq!(
        (motion.rate, motion.translation_scale, motion.yaw_scale),
        (0.75, 0.5, 2.0)
    );
}

fn same_turn(a: Quat, b: Quat) -> bool {
    (a.x - b.x).abs() < 1e-5 && (a.y - b.y).abs() < 1e-5 && (a.z - b.z).abs() < 1e-5 && (a.w - b.w).abs() < 1e-5
}

/// A clip turning a quarter about z over its length.
fn quarter_turn() -> Straight {
    Straight {
        length: LENGTH,
        speed: 1.0,
        turn: 90.0,
    }
}

/// `RootMotion::SetYawScale` (0x00A65D10, `FST [ESI+0x38]` at 0x00A65D1A): the scale is kept as given in either
/// branch, one within the epsilon of 1 not made 1.
#[test]
fn set_yaw_scale_0x00a65d10_keeps_the_scale_given() {
    let near_one = 1.0 + crate::math::TOLERANCE as f32 / 2.0;
    for scale in [2.0, 0.5, near_one] {
        let motion = RootMotion::start(quarter_turn(), Vec3::ZERO, Vec3::Y, 1.0, scale, 1.0);
        assert_eq!(motion.yaw_scale, scale);
    }
}

/// `RootMotion::SetYawScale` (0x00A65D10, 0x00A65D35-0x00A65D40 then 0x00A65E40): a scale within the epsilon of 1
/// frames by the base, though the clip turns.
#[test]
fn set_yaw_scale_0x00a65d10_frames_by_the_base_within_the_epsilon_of_one() {
    let near_one = 1.0 + crate::math::TOLERANCE as f32 / 2.0;
    let motion = RootMotion::start(quarter_turn(), Vec3::ZERO, -Vec3::X, 1.0, near_one, 1.0);
    assert_eq!(motion.frame, motion.base);
}

/// `RootMotion::SetYawScale` (0x00A65D10, `TEST AH, 0x41` at 0x00A65D3D): a NaN scale is unordered against the
/// epsilon, which takes the base's branch: the frame is the base, not a NaN turn.
#[test]
fn set_yaw_scale_0x00a65d10_frames_a_nan_scale_by_the_base() {
    let motion = RootMotion::start(quarter_turn(), Vec3::ZERO, -Vec3::X, 1.0, f32::NAN, 1.0);
    assert_eq!(motion.frame, motion.base);
    assert!(motion.yaw_scale.is_nan());
}

/// `RootMotion::SetYawScale` (0x00A65D10, 0x00A65D6A-0x00A65E1A): the clip's rotation at its length in whole ms,
/// its yaw, pitch and roll each times (scale - 1), made a turn (`FromYawPitchRoll` 0x004EE200) and multiplied by
/// the base with that turn on the left (`Multiply` 0x004CB640 of (scaled, base)): a clip ending pitched 30 degrees,
/// with scale 2, begun facing -x, frames by the pitch then the base's yaw, not the other order.
#[test]
fn set_yaw_scale_0x00a65d10_turns_the_base_by_the_scaled_end_rotation_on_the_left() {
    let pitched = Quat::from_yaw_pitch_roll(0.0, 30.0, 0.0);
    let motion = RootMotion::start(keys(Quat::IDENTITY, Some(pitched)), Vec3::ZERO, -Vec3::X, 1.0, 2.0, 1.0);
    let scaled = Quat::from_yaw_pitch_roll(pitched.yaw(), pitched.pitch(), pitched.roll());
    assert!(same_turn(motion.frame, scaled * motion.base), "{:?}", motion.frame);
    assert!(!same_turn(motion.frame, motion.base * scaled));

    // Scale 3 doubles the clip's quarter turn: the frame is the base turned a further half turn.
    let motion = RootMotion::start(quarter_turn(), Vec3::ZERO, Vec3::Y, 1.0, 3.0, 1.0);
    assert!(near(motion.frame.y_axis(), -Vec3::Y), "{:?}", motion.frame.y_axis());
}

/// `RootMotion::SetYawScale` (0x00A65D10, the identity stored at 0x00A65D51-0x00A65D66 before `GetGobRotation`): a
/// clip with no rotation track leaves the identity, so the frame is the base whatever the scale.
#[test]
fn set_yaw_scale_0x00a65d10_frames_by_the_base_without_a_rotation_track() {
    let motion = RootMotion::start(keys(Quat::IDENTITY, None), Vec3::ZERO, -Vec3::X, 1.0, 2.0, 1.0);
    assert!(same_turn(motion.frame, motion.base), "{:?}", motion.frame);
}

/// `RootMotion::SetYawScale` (0x00A65D10) stores only the scale (+0x38) and the frame (+0x20): the base (+0x10)
/// stays the yaw of the orientation `Start` (0x00A65BD0) gave it, in the base's branch and in the clip's alike.
#[test]
fn set_yaw_scale_0x00a65d10_leaves_the_base() {
    let started = Quat::from_yaw_pitch_roll((-Vec3::X).to_angle(), 0.0, 0.0);
    for scale in [1.0, 2.0, f32::NAN] {
        let motion = RootMotion::start(quarter_turn(), Vec3::ZERO, -Vec3::X, 1.0, scale, 1.0);
        assert_eq!(motion.base, started, "scale {scale}");
    }
}

/// `RootMotion::SetYawScale` (0x00A65D10, the `JNZ` at 0x00A65D40 not taken): a scale past the epsilon of 1,
/// however near, takes the clip's branch: the frame is no longer the base where the clip turns.
#[test]
fn set_yaw_scale_0x00a65d10_turns_the_frame_past_the_epsilon_of_one() {
    let motion = RootMotion::start(quarter_turn(), Vec3::ZERO, -Vec3::X, 1.0, 1.01, 1.0);
    assert_ne!(motion.frame, motion.base);
    let added = Quat::from_yaw_pitch_roll(90.0 * (1.01 - 1.0), 0.0, 0.0);
    assert!(same_turn(motion.frame, added * motion.base), "{:?}", motion.frame);
}

/// `RootMotion::AddRotation` (0x00A65E60, `Multiply` 0x004CB640 at 0x00A65E76 of (turn, base)): the base becomes
/// the turn times the base; a clip with no turn, begun facing -x, turned a quarter left, has its base face -y.
#[test]
fn add_rotation_0x00a65e60_turns_the_base_on_the_left() {
    let mut motion = RootMotion::start(walking(), Vec3::ZERO, -Vec3::X, 1.0, 1.0, 1.0);
    let before = motion.base;
    motion.turn_by(90.0);
    motion.update(FRAME_MS);
    assert!(same_turn(motion.base, yawed(90.0) * before), "{:?}", motion.base);
    assert!(near(motion.base.y_axis(), -Vec3::Y), "{:?}", motion.base.y_axis());
}

/// `RootMotion::AddRotation` (0x00A65E60, `Multiply` at 0x00A65E9B of (turn, frame)): the frame becomes the turn
/// times the old frame, not the new base: a clip ending pitched (no yaw of its own, so the controller's turn is
/// added) with yaw scale 2 has its frame the pitch on the base (`SetYawScale` 0x00A65D10), and the turn goes on the
/// left of that, keeping the pitch.
#[test]
fn add_rotation_0x00a65e60_turns_the_old_frame_on_the_left() {
    let pitched = Quat::from_yaw_pitch_roll(0.0, 30.0, 0.0);
    let mut motion = RootMotion::start(keys(Quat::IDENTITY, Some(pitched)), Vec3::ZERO, Vec3::Y, 1.0, 2.0, 1.0);
    let before = motion.frame;
    assert!(
        !same_turn(before, motion.base),
        "the frame has the pitch beyond the base"
    );
    motion.turn_by(90.0);
    motion.update(FRAME_MS);
    let turn = yawed(90.0);
    assert!(same_turn(motion.frame, turn * before), "{:?}", motion.frame);
    assert!(!same_turn(motion.frame, before * turn));
    assert!(!same_turn(motion.frame, motion.base));
}

/// A clip whose rotation track has its first key `first` and its last `last` (none: no rotation track), and that
/// keeps the time it was last asked at.
struct Keys {
    length: f32,
    first: Quat,
    last: Option<Quat>,
    asked: std::cell::Cell<Option<f32>>,
}

impl GobClip for Keys {
    fn length(&self) -> f32 {
        self.length
    }
    fn translation_at(&self, _: f32) -> Option<Vec3> {
        None
    }
    fn rotation_at(&self, seconds: f32) -> Option<Quat> {
        self.asked.set(Some(seconds));
        let last = self.last?;
        Some(if seconds >= self.length { last } else { self.first })
    }
}

fn keys(first: Quat, last: Option<Quat>) -> Keys {
    Keys {
        length: LENGTH,
        first,
        last,
        asked: std::cell::Cell::new(None),
    }
}

fn yawed(degrees: f32) -> Quat {
    Quat::from_yaw_pitch_roll(degrees, 0.0, 0.0)
}

/// `AnimClip::GetRootRotation` (0x00A39300): the orientation is the y axis of `Multiply(gob, base)` (0x00A393F0 to
/// 0x00A393FC push the base as b and the scaled gob as a; `Quaternion::Multiply` 0x004CB640 is a*b): a gob track
/// that pitches, on a base yawed 90, gives gob × base, not base × gob.
#[test]
fn get_root_rotation_0x00a39300_multiplies_the_gob_by_the_base() {
    let pitched = Quat::from_yaw_pitch_roll(0.0, 30.0, 0.0);
    let motion = RootMotion::start(
        keys(pitched, Some(pitched)),
        Vec3::ZERO,
        Vec3::from_angle(90.0),
        1.0,
        1.0,
        1.0,
    );
    let (_, orientation) = motion.root_pose(motion.clip.as_ref().unwrap());
    assert_eq!(orientation, (pitched * motion.base).y_axis());
    assert_ne!(orientation, (motion.base * pitched).y_axis());
}

/// `AnimClip::HasGobYaw` (0x00A394F0, the `JZ` at 0x00A39521): with no rotation track, `GetGobRotation`
/// (0x00A38F70) answers false and so does `HasGobYaw`.
#[test]
fn has_gob_yaw_0x00a394f0_is_false_without_a_rotation_track() {
    assert!(!has_gob_yaw(&keys(yawed(90.0), None)));
}

/// `AnimClip::HasGobYaw` (0x00A394F0, `GetLengthMs` 0x00A38ED0 handed to `GetGobRotation` at 0x00A3951A): the
/// rotation is sampled at the clip's length in whole milliseconds, so a turn keyed only at the end decides it; a
/// length with a fraction of a millisecond is sampled at the whole milliseconds under it.
#[test]
fn has_gob_yaw_0x00a394f0_samples_the_rotation_at_the_length_in_whole_ms() {
    let end_turn = keys(Quat::IDENTITY, Some(yawed(90.0)));
    assert!(has_gob_yaw(&end_turn));
    assert_eq!(end_turn.asked.get(), Some(ms_seconds(length_ms(&end_turn))));

    let ragged = Keys {
        length: 1.0006,
        ..keys(Quat::IDENTITY, Some(yawed(90.0)))
    };
    assert_eq!(length_ms(&ragged), 1000);
    has_gob_yaw(&ragged);
    assert_eq!(ragged.asked.get(), Some(ms_seconds(1000)));
}

/// `AnimClip::HasGobYaw` (0x00A394F0, `FABS` at 0x00A3952D, `FCOMP` against [`GOB_YAW_EPSILON`] at
/// 0x00A3953A): a yaw above the epsilon in absolute value is a turn, either way.
#[test]
fn has_gob_yaw_0x00a394f0_is_true_for_a_turn_either_way() {
    for degrees in [90.0, -90.0, 0.5, -0.5] {
        assert!(has_gob_yaw(&keys(Quat::IDENTITY, Some(yawed(degrees)))), "{degrees}");
    }
}

/// `AnimClip::HasGobYaw` (0x00A394F0, `TEST AH, 0x41` / `JNZ` at 0x00A39542): a rotation with no yaw (the identity,
/// a pitch alone, a roll alone) is no turn.
#[test]
fn has_gob_yaw_0x00a394f0_is_false_for_a_rotation_with_no_yaw() {
    for last in [
        Quat::IDENTITY,
        Quat::from_yaw_pitch_roll(0.0, 30.0, 0.0),
        Quat::from_yaw_pitch_roll(0.0, 0.0, 30.0),
    ] {
        assert!(!has_gob_yaw(&keys(Quat::IDENTITY, Some(last))), "{last:?}");
    }
}

/// `AnimClip::HasGobYaw` (0x00A394F0, `Quaternion::Yaw` at 0x00A39528 of the rotation `GetGobRotation` wrote): the
/// yaw is the end rotation's own, with no first key taken off: a clip turned 90 from its first key to its last
/// turns, and one that ends at no yaw does not, whatever its first key.
#[test]
fn has_gob_yaw_0x00a394f0_takes_no_first_key_off() {
    assert!(has_gob_yaw(&keys(yawed(90.0), Some(yawed(90.0)))));
    assert!(!has_gob_yaw(&keys(yawed(90.0), Some(Quat::IDENTITY))));
}

/// A record holding a one-second clip with a gob track that walks along +y, for the tests of what lets a clip go.
pub(crate) fn holding_a_clip() -> Record {
    struct Walk;
    impl GobClip for Walk {
        fn length(&self) -> f32 {
            1.0
        }
        fn translation_at(&self, seconds: f32) -> Option<Vec3> {
            Some(Vec3::new(0.0, seconds, 0.0))
        }
        fn rotation_at(&self, _: f32) -> Option<Quat> {
            Some(Quat::IDENTITY)
        }
    }
    RootMotion::start(Clip(Arc::new(Walk)), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0)
}

/// StartRootMotionLunge 0x006A3C50 turns off the previous yaw ease.
#[test]
fn a_lunge_clears_the_placement_yaw() {
    let mut motion = Record::default().placed(None, Some(90.0), 300);
    motion.start_lunge(Vec3::X, 500);
    assert_eq!(motion.target_yaw, None);
}

/// `ApplyAnimationPlacement` (0x007A3370) sets the target place only where the placement gives one (0x007A3381) and the
/// yaw only where it gives one (0x007A3398): a lunge's place and an earlier placement's yaw stay under a placement that
/// gives the other.
#[test]
fn a_placement_leaves_the_targets_it_does_not_give() {
    let target = Vec3::new(1.0, 0.0, 0.0);
    let mut motion: RootMotion<Straight> = RootMotion::lunge(Vec3::ZERO, Vec3::Y, target, 100, 1.0);
    motion.place_toward(None, Some(90.0), 300);
    assert_eq!(
        (motion.target, motion.target_yaw, motion.end_ms()),
        (Some(target), Some(90.0), 300)
    );
    motion.place_toward(Some(Vec3::ZERO), None, 400);
    assert_eq!((motion.target, motion.target_yaw), (Some(Vec3::ZERO), Some(90.0)));
}
