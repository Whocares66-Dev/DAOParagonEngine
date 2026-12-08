use super::pose::HACKED_POSE_RATE;
use super::*;
use crate::conversation::cutscene::actor_realign::Realign;

/// A pose timer with a transition from pose 2 to pose 4, starting at `start`, of `length`, `rate` and `offset`.
fn transition_timer(start: f32, length: f32, rate: f32, offset: f32) -> PoseTimer {
    PoseTimer {
        pose: Some(4),
        previous: Some(2),
        start,
        length,
        rate,
        offset,
        entering: true,
        transition: true,
        stripped: false,
    }
}

/// Fixture: a pose timer mid-transition, every field set.
fn posed_timer() -> PoseTimer {
    PoseTimer {
        pose: Some(4),
        previous: Some(2),
        start: 1.5,
        length: 2.0,
        rate: 0.5,
        offset: 3.0,
        entering: true,
        transition: true,
        stripped: false,
    }
}

/// `UpdateFollowerAniHack` (0x007D6140): before the transition's start the entering clip at `t + offset`; through
/// its first half second the entering clip fades out by twice the time since the start as the transition clip fades
/// in at that time; past 0.5 the entering clip is gone (at exactly 0.5 it is still weighted, at 0); once the
/// transition's length has run, the loop at `((t - length) - start) * rate`, its offset zeroed by the entering
/// clip. Each weight is out of `1 - blend`.
#[test]
fn update_follower_ani_hack_0x007d6140_plays_entering_transition_then_loop() {
    let timer = transition_timer(1.0, 2.0, 2.0, 7.0);
    assert_eq!(
        follower_pose_step(0.5, &timer, 0.25),
        PoseStep::Before { enter: (0.75, 7.5) }
    );
    match follower_pose_step(1.25, &timer, 0.0) {
        PoseStep::Crossfade {
            enter: Some((w, at)),
            transition: (p, d),
        } => {
            assert!((w - 0.5).abs() < 1e-6 && (p - 0.5).abs() < 1e-6, "{w} {p}");
            assert_eq!((at, d), (8.25, 0.25));
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        follower_pose_step(1.5, &timer, 0.0),
        PoseStep::Crossfade {
            enter: Some((0.0, _)),
            transition: (1.0, _)
        }
    ));
    assert!(matches!(
        follower_pose_step(2.0, &timer, 0.0),
        PoseStep::Crossfade {
            enter: None,
            transition: (1.0, _)
        }
    ));
    assert_eq!(
        follower_pose_step(5.0, &timer, 0.25),
        PoseStep::Idle { idle: (0.75, 4.0) },
        "(t - length - start) * rate, the entering clip zeroing the offset"
    );
    // With no transition the loop plays at once, its offset kept, the blend's rest clamped at 0.
    let still = PoseTimer {
        transition: false,
        entering: false,
        ..timer
    };
    assert_eq!(
        follower_pose_step(1.5, &still, 1.5),
        PoseStep::Idle { idle: (0.0, 4.0) }
    );
}

/// `UpdatePoseTransition` (0x007CE490): the participant's record gives the pose before and the loop's offset and
/// takes this actor's pose; another pose before names the entering and transition clips and zeroes the record's
/// time; the same one, or none, zeroes the transition's start; a stripped follower (+0x4DF) keeps the record's part
/// only.
#[test]
fn update_pose_transition_0x007ce490_carries_the_pose_from_line_to_line() {
    /// Fixture: the poses.
    const POSE: i32 = 4;
    const BEFORE: i32 = 2;
    let constructed = PoseTimer::constructed(Some(POSE), None, 1.5, 0.75);
    let mut record = PoseRecord {
        pose: BEFORE,
        time: 3.25,
    };
    let mut timer = constructed;
    timer.update_pose_transition(Some(&mut record));
    assert_eq!((timer.previous, timer.offset, timer.start), (Some(BEFORE), 3.25, 1.5));
    assert!(timer.entering && timer.transition);
    assert_eq!(timer.entering_clip().as_deref(), Some("pose_2"));
    assert_eq!(timer.transition_clip().as_deref(), Some("transition_2_4"));
    assert_eq!(record, PoseRecord { pose: POSE, time: 0.0 });
    // The next line in the same pose: no transition, the start zeroed, the record's time kept as the offset.
    record.time = 6.0;
    let mut same = constructed;
    same.update_pose_transition(Some(&mut record));
    assert_eq!((same.previous, same.offset, same.start), (Some(POSE), 6.0, 0.0));
    assert!(!same.entering && !same.transition && same.transition_clip().is_none());
    assert_eq!(record.time, 6.0);
    // No record and no pose before (a script's cut): the start zeroed, nothing named.
    let mut alone = constructed;
    alone.update_pose_transition(None);
    assert_eq!((alone.previous, alone.start, alone.offset), (None, 0.0, 0.0));
    assert!(!alone.transition);
    // A record of -1 leaves the file's pose before.
    let mut fresh = PoseRecord::default();
    let mut from_file = PoseTimer::constructed(Some(POSE), Some(BEFORE), 1.5, 0.75);
    from_file.update_pose_transition(Some(&mut fresh));
    assert_eq!((from_file.previous, from_file.transition), (Some(BEFORE), true));
    // Stripped: the record's part only.
    let mut record = PoseRecord {
        pose: BEFORE,
        time: 2.0,
    };
    let mut stripped = constructed;
    stripped.strip();
    stripped.update_pose_transition(Some(&mut record));
    assert_eq!(
        (stripped.previous, stripped.offset, stripped.rate, stripped.start),
        (Some(BEFORE), 2.0, 1.0, 0.0)
    );
    assert!(!stripped.transition && !stripped.entering && stripped.pose.is_none());
    assert_eq!(record, PoseRecord { pose: -1, time: 2.0 });
}

/// `UpdateFollowerAniHack` (0x007D6140): the loop's first play sets +0x15E and +0x161 and later ones clear them;
/// that first play resets the look-at to neutral (and sets +0x15F) only with no transition named, another pose
/// before and a look-at; the transition sets +0x15E; before it nothing is touched.
#[test]
fn update_follower_ani_hack_0x007d6140_leaves_the_look_at_flags() {
    let still = PoseTimer {
        pose: Some(4),
        previous: Some(2),
        rate: 1.0,
        ..PoseTimer::default()
    };
    let mut r = Realign::default();
    assert!(follower_realign(0.0, &still, false, true, &mut r));
    assert!(r.offset && r.start && r.skip_test);
    let mut r = Realign {
        offset: true,
        start: true,
        ..Realign::default()
    };
    assert!(!follower_realign(0.5, &still, true, true, &mut r));
    assert!(!r.offset && !r.start && !r.skip_test);
    let same = PoseTimer {
        previous: Some(4),
        ..still
    };
    assert!(!follower_realign(0.0, &same, false, true, &mut Realign::default()));
    assert!(!follower_realign(0.0, &still, false, false, &mut Realign::default()));
    let timer = transition_timer(1.0, 2.0, 1.0, 0.0);
    let mut r = Realign::default();
    assert!(!follower_realign(0.5, &timer, false, true, &mut r));
    assert_eq!(r, Realign::default());
    assert!(!follower_realign(1.5, &timer, false, true, &mut r));
    assert!(r.offset && !r.start);
}

/// `ApplyFollowerAniHack` (0x007E33C0): a stripped actor has no pose and none before (+0x454, +0x458 = -1,
/// 0x007E360C, 0x007E3612), and its entering and transition clips are emptied (0x007E366B, 0x007E367B).
#[test]
fn apply_follower_ani_hack_0x007e33c0_clears_the_poses_and_the_clips() {
    let mut timer = posed_timer();
    timer.strip();
    assert_eq!((timer.pose, timer.previous), (None, None));
    assert_eq!((timer.entering_clip(), timer.transition_clip()), (None, None));
}

/// `ApplyFollowerAniHack` (0x007E33C0): the length (+0x4D0) and start (+0x4D8) are 0 and the rate (+0x4D4) 1.0,
/// whatever the file's PoseSpeed (0x007E3680-0x007E3690).
#[test]
fn apply_follower_ani_hack_0x007e33c0_zeroes_the_length_and_start_and_plays_at_rate_one() {
    let mut timer = posed_timer();
    timer.strip();
    assert_eq!((timer.length, timer.start, timer.rate), (0.0, 0.0, HACKED_POSE_RATE));
}

/// `ApplyFollowerAniHack` (0x007E33C0) sets +0x4DF (0x007E345C), so the bind's `UpdatePoseTransition` (0x007CE490,
/// the test at 0x007CE4E4) names no entering or transition clip and leaves the length, the start and the record's
/// time, even where the record's pose differs.
#[test]
fn apply_follower_ani_hack_0x007e33c0_marks_the_actor_so_the_bind_names_no_transition() {
    let mut timer = posed_timer();
    timer.strip();
    assert!(timer.stripped);
    let mut record = PoseRecord { pose: 7, time: 5.0 };
    timer.update_pose_transition(Some(&mut record));
    assert!(!timer.entering && !timer.transition);
    assert_eq!((timer.length, timer.start), (0.0, 0.0));
    assert_eq!(record, PoseRecord { pose: -1, time: 5.0 });
}

/// `ApplyFollowerAniHack` (0x007E33C0) does not write the loop's offset (+0x4CC): the participant's last loop time
/// stands.
#[test]
fn apply_follower_ani_hack_0x007e33c0_keeps_the_loop_offset() {
    let mut timer = posed_timer();
    timer.strip();
    assert_eq!(timer.offset, 3.0);
}

/// `ReapplyCurrentAnimation` (0x00A5FDA0) after the ambient choice (`test al, 1` at 0x007F298A): a release that
/// made the pause current reapplies the pause; one that handed the creature to its ambient behaviour reapplies the
/// row it had (the row it plays now where that is not known); `ReplayEffectAnimation`'s row follows either way.
#[test]
fn a_release_reapplies_the_pause_or_the_row_it_had() {
    use crate::conversation::scene_objects::ReleaseShown;
    let pause_row = crate::game::performing::PAUSE_ROW;
    let pause = ReleaseShown {
        pause: true,
        replay: Some(3),
    };
    let ambient = ReleaseShown {
        pause: false,
        replay: None,
    };
    assert_eq!(release_rows(pause, Some(640), 7), [pause_row, 3]);
    assert_eq!(release_rows(ambient, Some(640), 7), [640]);
    assert_eq!(release_rows(ambient, None, 7), [7]);
}
