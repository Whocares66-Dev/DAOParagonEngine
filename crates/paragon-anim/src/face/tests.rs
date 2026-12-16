//! Contract tests for [`FacePose`], `FacialAnimationPlayer::Update` / `ApplyPose` / `StopAnimation` / `PlayAnimation`,
//! and `Object::ResetHeadBaseNodeToRest`.

use paragon_math::math::{Quat, Vec3};

use super::*;

fn moved(x: f32, y: f32, z: f32) -> HandedBone {
    HandedBone {
        turn: REST_TURN,
        moved: Vec3::new(x, y, z),
    }
}

fn frame<'a>(bones: &'a [HandedBone], emotions: &'a [f32; EMOTIONS]) -> FaceFrame<'a> {
    FaceFrame { bones, emotions }
}

fn near(a: Vec3, b: Vec3) -> bool {
    (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6 && (a.z - b.z).abs() < 1e-6
}

/// A face that runs its length takes the snapshot and begins the fade on that frame (`ApplyPose`'s tail,
/// 0x008507A0, with `Update`'s tick == 2), the face put on whole that frame; the frames after put the rest with the
/// snapshot at 1 - 0.5 d (`Update`'s fade-only branch, 0x008510A1).
#[test]
fn a_finished_face_eases_to_rest_too() {
    let mut pose = FacePose::new([Some(0)]);
    pose.play_animation(false, 0);
    let face = [moved(1.0, 0.0, 0.0)];
    assert_eq!(pose.update(5.0, true), (Update::Face, 0.0));
    pose.apply_pose(true, 5.0, 0.0, Some(frame(&face, &[0.0; EMOTIONS])), true);
    assert_eq!(pose.bones()[0].last, face[0], "the finishing frame: the face at full");
    assert_eq!(pose.fade_since(), Some(5.0));
    assert_eq!(pose.update(6.0, false), (Update::Fade, 0.5));
    pose.apply_pose(true, 6.0, 0.5, None, false);
    assert!(near(pose.bones()[0].last.moved, Vec3::new(0.5, 0.0, 0.0)));
    assert_eq!(
        pose.update(7.0, false),
        (Update::Nothing, 0.0),
        "2 s on: nothing is put on"
    );
    assert!(
        near(pose.bones()[0].last.moved, Vec3::new(0.5, 0.0, 0.0)),
        "the node keeps what it was last handed"
    );
}

/// #470: a face played over a fading one is put on with the old one's snapshot at the fade's weight (`ApplyPose`,
/// 0x0085041A to 0x00850590): the move added times w, the turn times Slerp(no turn, the snapshot's, w); the new
/// face's `PlayAnimation` (0x0084EEF0) stops the old one first, which snapshots it and begins the fade, and does
/// not end it.
#[test]
fn a_face_played_over_a_fade_is_put_on_with_its_snapshot() {
    let mut pose = FacePose::new([Some(0)]);
    pose.play_animation(false, 0);
    let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let old = [HandedBone {
        turn: quarter,
        moved: Vec3::new(1.0, 0.0, 0.0),
    }];
    pose.update(1.0, true);
    pose.apply_pose(true, 1.0, 0.0, Some(frame(&old, &[0.0; EMOTIONS])), false);
    // The next line's face: StopAnimation(0, 1) on the playing face, then the new one.
    pose.play_animation(true, 0);
    assert_eq!(
        pose.fade_since(),
        Some(1.0),
        "the fade begins at the last update (+0x68 = +0x70)"
    );
    let new = [HandedBone {
        turn: Quat::IDENTITY,
        moved: Vec3::new(0.0, 2.0, 0.0),
    }];
    let (what, w) = pose.update(1.5, true);
    assert_eq!((what, w), (Update::Face, 0.75));
    pose.apply_pose(true, 1.5, w, Some(frame(&new, &[0.0; EMOTIONS])), false);
    let last = pose.bones()[0].last;
    assert!(near(last.moved, Vec3::new(0.75, 2.0, 0.0)), "{:?}", last.moved);
    assert_eq!(last.turn, Quat::IDENTITY * Quat::IDENTITY.slerp(quarter, 0.75));
    assert!((last.turn.z.atan2(last.turn.w) * 2.0 - 0.75 * std::f32::consts::FRAC_PI_2).abs() < 1e-3);
    assert_eq!(pose.fade_since(), Some(1.0), "the new face does not end the fade");
}

/// `StopAnimation` (0x0084EC40) snapshots what the bones were last handed, the snapshot under the face included,
/// and of a face no longer playing (one that ran its length) it changes nothing: its fade goes on from its start.
#[test]
fn a_stop_snapshots_what_was_handed_and_a_finished_face_keeps_its_fade() {
    let mut pose = FacePose::new([Some(0)]);
    pose.play_animation(false, 0);
    let (old, new) = ([moved(1.0, 0.0, 0.0)], [moved(0.0, 2.0, 0.0)]);
    pose.update(1.0, true);
    pose.apply_pose(true, 1.0, 0.0, Some(frame(&old, &[0.0; EMOTIONS])), false);
    pose.play_animation(true, 0);
    pose.update(1.5, true);
    pose.apply_pose(true, 1.5, 0.75, Some(frame(&new, &[0.0; EMOTIONS])), false);
    pose.stop_animation(true, false);
    assert_eq!(pose.fade_since(), Some(1.5));
    assert!(
        near(pose.bones()[0].snapshot.moved, Vec3::new(0.75, 2.0, 0.0)),
        "the composed pose, not the new face's alone"
    );
    let mut finished = FacePose::new([Some(0)]);
    finished.play_animation(false, 0);
    finished.update(3.0, true);
    finished.apply_pose(true, 3.0, 0.0, Some(frame(&old, &[0.0; EMOTIONS])), true);
    let before = finished.clone();
    finished.stop_animation(false, false);
    assert_eq!(
        finished, before,
        "a stopped instance is left as it is (StopAnimation's early return)"
    );
}

/// A pose whose face has been put on once at `now`: bone 0 turned a quarter and moved, bone 1 moved, the emotions
/// set.
fn handed_at(now: f64) -> (FacePose, [HandedBone; 2], [f32; EMOTIONS]) {
    let mut pose = FacePose::new([Some(0), Some(0)]);
    pose.play_animation(false, 0);
    let face = [
        HandedBone {
            turn: Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
            moved: Vec3::new(1.0, 2.0, 3.0),
        },
        moved(0.0, 0.0, 4.0),
    ];
    let mut emotions = [0.0; EMOTIONS];
    emotions[1] = 0.6;
    emotions[6] = 0.2;
    pose.update(now, true);
    pose.apply_pose(true, now, 0.0, Some(frame(&face, &emotions)), false);
    (pose, face, emotions)
}

/// `StopAnimation` 0x0084EC40 keeps its first argument (+0x7D at 0x0084EC4C) before it asks whether the instance
/// plays, so a stop for rest of a face not playing still puts the rest on at the next update.
#[test]
fn stop_animation_0x0084ec40_keeps_the_rest_flag_of_a_face_not_playing() {
    let (mut pose, ..) = handed_at(1.0);
    assert!(!pose.stop_animation(false, true));
    assert_eq!(pose.update(1.5, false), (Update::Rest, 0.0));
    let (mut playing, ..) = handed_at(1.0);
    assert!(playing.stop_animation(true, true));
    assert_eq!(playing.update(1.5, false).0, Update::Rest);
}

/// `StopAnimation` 0x0084EC40 of an instance not playing (none, or state 2) returns at 0x0084EE33: no fade begun,
/// no snapshot taken, and false returned, so no voice is stopped.
#[test]
fn stop_animation_0x0084ec40_of_a_face_not_playing_changes_nothing() {
    let (mut pose, ..) = handed_at(1.0);
    pose.update(2.0, false);
    let before = pose.clone();
    assert!(!pose.stop_animation(false, false));
    assert_eq!(pose, before);
    assert_eq!(pose.fade_since(), None);
    assert!(pose.bones().iter().all(|b| b.snapshot == HandedBone::UNSET));
}

/// `StopAnimation` 0x0084EC40 of a playing face begins the fade at the last update's time (+0x68 = +0x70,
/// 0x0084EC67).
#[test]
fn stop_animation_0x0084ec40_begins_the_fade_at_the_last_update() {
    let (mut pose, ..) = handed_at(1.25);
    assert!(pose.stop_animation(true, false));
    assert_eq!(pose.fade_since(), Some(1.25));
    assert_eq!(pose.update(2.25, false), (Update::Fade, 1.0 - FADE_PER_SECOND));
}

/// `StopAnimation` 0x0084EC40 snapshots the emotion weights last written to the material (+0x48 from +0x28, +0x58
/// from +0x38): the fade then puts them on at its weight.
#[test]
fn stop_animation_0x0084ec40_snapshots_the_emotions_last_written() {
    let (mut pose, _, emotions) = handed_at(1.0);
    pose.stop_animation(true, false);
    let (what, w) = pose.update(2.0, false);
    assert_eq!((what, w), (Update::Fade, 0.5));
    pose.apply_pose(true, 2.0, w, None, false);
    for (got, was) in pose.emotions().iter().zip(emotions) {
        assert!((got - was * 0.5).abs() < 1e-6, "{got} against {was}");
    }
}

/// `StopAnimation` 0x0084EC40 copies every bone's last-handed turn and move into its snapshot (the loop 0x0084EC90
/// to 0x0084EE09 over each 0x58-byte record).
#[test]
fn stop_animation_0x0084ec40_snapshots_every_bone_last_handed() {
    let (mut pose, face, _) = handed_at(1.0);
    pose.stop_animation(true, false);
    let snapshots: Vec<HandedBone> = pose.bones().iter().map(|b| b.snapshot).collect();
    assert_eq!(snapshots, face);
    assert_eq!(pose.bones()[0].last, face[0], "what was handed is kept");
}

/// `StopAnimation` 0x0084EC40's second argument stops the voice of a playing face (0x0084EE21); `PlayAnimation`
/// passes 1, so a face played over a playing one says its voice is stopped, and over one not playing it does not.
#[test]
fn stop_animation_0x0084ec40_from_play_animation_stops_a_playing_faces_voice() {
    let (mut pose, ..) = handed_at(1.0);
    assert!(pose.play_animation(true, 1), "the playing face's voice is stopped");
    assert_eq!(pose.level(), 1);
    let (mut quiet, ..) = handed_at(1.0);
    assert!(!quiet.play_animation(false, 0), "a stopped face has no voice to stop");
}

/// `StopAnimation` 0x0084EC40 lets the voice go (+0x10 = 0 at 0x0084EE26) and the face is stopped, so a second stop
/// stops no voice and keeps the fade the first began.
#[test]
fn stop_animation_0x0084ec40_twice_stops_the_voice_once() {
    let (mut pose, ..) = handed_at(1.0);
    assert!(pose.stop_animation(true, false));
    pose.update(1.5, false);
    assert!(!pose.stop_animation(false, false));
    assert_eq!(pose.fade_since(), Some(1.0));
}

/// `StopAnimation` 0x0084EC40 answers true for a playing face it stopped (AL = 1 at 0x0084EE2D), whichever its
/// first argument, and false for one not playing (AL = 0 at 0x0084EE33).
#[test]
fn stop_animation_0x0084ec40_answers_whether_a_playing_face_was_stopped() {
    for rest in [false, true] {
        let (mut pose, ..) = handed_at(1.0);
        assert!(pose.stop_animation(true, rest));
        let (mut pose, ..) = handed_at(1.0);
        assert!(!pose.stop_animation(false, rest));
    }
}

/// `PlayAnimation` 0x0084EEF0 stops the player first (`StopAnimation(0, 1)`, slot 0x1C at 0x0084EF23): a playing
/// face is snapshotted and its fade begins at the last update; a fade already running goes on under the new face.
#[test]
fn play_animation_0x0084eef0_stops_the_face_before_and_keeps_its_fade() {
    let (mut pose, face, _) = handed_at(2.0);
    pose.play_animation(true, 0);
    assert_eq!(pose.fade_since(), Some(2.0));
    assert_eq!(pose.bones()[0].snapshot, face[0]);
    pose.update(2.5, true);
    pose.play_animation(false, 0);
    assert_eq!(pose.fade_since(), Some(2.0), "a face over a fade does not end it");
    assert_eq!(pose.update(3.0, true), (Update::Face, 0.5));
}

/// `PlayAnimation` 0x0084EEF0's stop has its second argument set: the voice of a face still playing is stopped
/// (true), a face not playing has none to stop.
#[test]
fn play_animation_0x0084eef0_stops_the_voice_of_a_playing_face_only() {
    let (mut pose, ..) = handed_at(1.0);
    assert!(pose.play_animation(true, 0));
    assert!(!pose.play_animation(false, 0));
}

/// `PlayAnimation` 0x0084EEF0 clears the rest flag (+0x7D, 0x0084EF58): a stop for rest before it puts no rest on.
#[test]
fn play_animation_0x0084eef0_clears_a_stop_for_rest() {
    let (mut pose, ..) = handed_at(1.0);
    pose.stop_animation(true, true);
    pose.play_animation(false, 0);
    assert_eq!(pose.update(1.5, true).0, Update::Face);
}

/// `PlayAnimation` 0x0084EEF0 keeps the face's level (+0x80, 0x0084EF5B): a bone bound below it is not put on.
#[test]
fn play_animation_0x0084eef0_keeps_the_level_the_face_is_put_on_at() {
    let mut pose = FacePose::new([Some(0), Some(1)]);
    assert_eq!(pose.level(), CONSTRUCTED_LEVEL);
    pose.play_animation(false, 1);
    assert_eq!(pose.level(), 1);
    let face = [moved(1.0, 0.0, 0.0), moved(2.0, 0.0, 0.0)];
    pose.update(1.0, true);
    pose.apply_pose(true, 1.0, 0.0, Some(frame(&face, &[0.0; EMOTIONS])), false);
    assert_eq!(
        pose.bones()[0].last,
        HandedBone::UNSET,
        "bound at 0, under the face's 1"
    );
    assert_eq!(pose.bones()[1].last, face[1]);
}

/// `PlayAnimation` 0x0084EEF0 whose `PlayAnim` fails (no such animation in the set, 0x0084F02D) has stopped the
/// face and kept the level already: nothing plays, and the stopped face's snapshot eases out.
#[test]
fn play_animation_0x0084eef0_without_the_animation_still_stops_the_face() {
    let (mut pose, face, _) = handed_at(1.0);
    assert!(pose.play_animation(true, 1));
    assert_eq!(pose.level(), 1);
    let (what, w) = pose.update(2.0, false);
    assert_eq!((what, w), (Update::Fade, 0.5));
    pose.apply_pose(true, 2.0, w, None, false);
    assert_eq!(
        pose.bones()[0].last,
        face[0],
        "bound at 0, under the level kept: it keeps what it was handed"
    );
    assert_eq!(pose.bones()[0].snapshot, face[0]);
    assert_eq!(pose.fade_since(), Some(1.0));
}

/// The level gates (0x0084FAC6, 0x00850456): a bone bound below the player's level is not put on and keeps what it
/// was handed; the snapshot goes on only the bones at or above the level it was taken at; an unbound bone is never
/// put on.
#[test]
fn the_levels_gate_the_face_and_the_snapshot() {
    let mut pose = FacePose::new([Some(0), Some(1), None]);
    assert_eq!(pose.level(), CONSTRUCTED_LEVEL);
    pose.play_animation(false, 1);
    let face = [moved(1.0, 0.0, 0.0), moved(2.0, 0.0, 0.0), moved(3.0, 0.0, 0.0)];
    pose.update(1.0, true);
    pose.apply_pose(true, 1.0, 0.0, Some(frame(&face, &[0.0; EMOTIONS])), true);
    assert_eq!(pose.bones()[0].last, HandedBone::UNSET, "level 0 under a face at 1");
    assert_eq!(pose.bones()[1].last, face[1]);
    assert_eq!(pose.bones()[2].last, HandedBone::UNSET, "no node bound");
    // A line's face at level 0 over that fade: bone 0 takes the face alone (below the snapshot's level 1), bone 1
    // both.
    pose.play_animation(false, 0);
    let next = [moved(0.0, 1.0, 0.0), moved(0.0, 1.0, 0.0), moved(0.0, 1.0, 0.0)];
    let (_, w) = pose.update(2.0, true);
    assert_eq!(w, 0.5);
    pose.apply_pose(true, 2.0, w, Some(frame(&next, &[0.0; EMOTIONS])), false);
    assert_eq!(pose.bones()[0].last, next[0]);
    assert!(near(pose.bones()[1].last.moved, Vec3::new(1.0, 1.0, 0.0)));
    assert_eq!(pose.bones()[2].last, HandedBone::UNSET);
}

/// `CancelFadeOut` (0x0084E790) ends the fade: `Update` puts nothing on and the nodes keep their last pose. A stop
/// asking for the rest (+0x7D) puts the rest on once, the face not ticked, then the update goes on as before
/// (0x00851044).
#[test]
fn a_cancelled_fade_puts_nothing_on_and_a_stop_for_rest_puts_the_rest_once() {
    let mut pose = FacePose::new([Some(0)]);
    pose.play_animation(false, 0);
    let face = [moved(1.0, 0.0, 0.0)];
    pose.update(1.0, true);
    pose.apply_pose(true, 1.0, 0.0, Some(frame(&face, &[0.0; EMOTIONS])), false);
    pose.stop_animation(true, false);
    pose.cancel_fade_out();
    assert_eq!(pose.update(1.5, false), (Update::Nothing, 0.0));
    assert_eq!(pose.bones()[0].last, face[0]);
    pose.stop_animation(false, true);
    assert_eq!(pose.update(1.6, false), (Update::Rest, 0.0));
    pose.apply_pose(true, 0.0, 0.0, None, false);
    assert_eq!(pose.bones()[0].last, HandedBone::REST);
    assert_eq!(pose.update(1.7, false), (Update::Nothing, 0.0), "once");
    pose.stop_animation(false, true);
    pose.play_animation(false, 0);
    assert_eq!(
        pose.update(1.8, true).0,
        Update::Face,
        "PlayAnimation clears the rest flag"
    );
}

/// The emotion weights fade with the snapshot (0x0084F70C to 0x0084F96A): the face's plus w times the snapshot's,
/// and the material keeps the last weights while nothing is put on.
#[test]
fn the_emotion_weights_fade_with_the_snapshot() {
    let mut pose = FacePose::new([Some(0)]);
    pose.play_animation(false, 0);
    let mut smile = [0.0; EMOTIONS];
    smile[3] = 0.8;
    pose.update(1.0, true);
    pose.apply_pose(true, 1.0, 0.0, Some(frame(&[], &smile)), false);
    assert_eq!(pose.emotions(), smile);
    pose.stop_animation(true, false);
    let (what, w) = pose.update(2.0, false);
    assert_eq!((what, w), (Update::Fade, 0.5));
    pose.apply_pose(true, 2.0, w, None, false);
    assert!((pose.emotions()[3] - 0.4).abs() < 1e-6);
    let mut frown = [0.0; EMOTIONS];
    frown[5] = 1.0;
    pose.play_animation(false, 0);
    let (_, w) = pose.update(2.5, true);
    pose.apply_pose(true, 2.5, w, Some(frame(&[], &frown)), false);
    assert!((pose.emotions()[3] - 0.8 * 0.25).abs() < 1e-6 && pose.emotions()[5] == 1.0);
}

/// FacialAnimationPlayer::Update 0x00850FB0: the fade weighs 1 - 0.5 d between 0 and 2 s after it began, 0 at d <=
/// 0 and from 2 s on (0x00851005 to 0x0085102A); with no fade begun (-1.0) the weight is 0, and a stopped face with
/// none puts nothing on.
#[test]
fn facial_animation_player_update_0x00850fb0_fades_over_two_seconds() {
    assert_eq!(fade_weight(9.0, 10.0), 0.0, "a fade not begun");
    assert_eq!(fade_weight(10.0, 10.0), 0.0);
    assert_eq!(fade_weight(11.0, 10.0), 0.5);
    assert_eq!(fade_weight(12.0, 10.0), 0.0, "d = 2.0 and over: 0 (0x0085102A)");
    assert_eq!(fade_weight(13.0, 10.0), 0.0);
    let mut pose = FacePose::new([Some(0)]);
    assert_eq!(pose.update(5.0, false), (Update::Nothing, 0.0));
    assert_eq!(pose.update(5.0, true), (Update::Face, 0.0));
    pose.stop_animation(true, false);
    assert_eq!(
        pose.update(6.0, false),
        (Update::Fade, 0.5),
        "from the last update's 5.0"
    );
}

/// FacialAnimationPlayer::Update 0x00850FB0 keeps its frame time (+0x70, 0x00850FF2): a stop after it begins the
/// fade there.
#[test]
fn facial_animation_player_update_0x00850fb0_keeps_the_frame_time() {
    let mut pose = FacePose::new([Some(0)]);
    pose.update(3.0, true);
    pose.update(3.25, true);
    pose.stop_animation(true, false);
    assert_eq!(pose.fade_since(), Some(3.25));
}

/// FacialAnimationPlayer::Update 0x00850FB0 weighs the fade 1 - 0.5 d only for a start of 0 or more and d in (0,
/// 2.0) (0x00851005 to 0x00851036): a start at 0 counts, and no fade (-1.0, `CancelFadeOut`) weighs 0.
#[test]
fn facial_animation_player_update_0x00850fb0_weighs_the_fade_from_a_start_of_zero_or_more() {
    assert_eq!(fade_weight(1.0, 0.0), 1.0 - FADE_PER_SECOND);
    assert_eq!(fade_weight(1.5, 0.0), 0.25);
    assert_eq!(fade_weight(-1.0, 0.0), 0.0, "before its start");
    assert_eq!(fade_weight(f64::from(FADE) - 0.5, 0.0), 0.25);
    assert_eq!(fade_weight(f64::from(FADE), 0.0), 0.0, "from 2 s on");
    let (mut pose, ..) = handed_at(1.0);
    pose.stop_animation(true, false);
    pose.cancel_fade_out();
    assert_eq!(pose.update(1.5, false), (Update::Nothing, 0.0));
}

/// FacialAnimationPlayer::Update 0x00850FB0 with the rest flag (+0x7D): the rest pose at the fade's weight, the
/// face not ticked, the flag cleared (0x0085103E to 0x0085106E), so the next update ticks the face again.
#[test]
fn facial_animation_player_update_0x00850fb0_puts_the_rest_on_once() {
    let (mut pose, ..) = handed_at(1.0);
    pose.stop_animation(true, true);
    assert_eq!(
        pose.update(2.0, true),
        (Update::Rest, 0.5),
        "a playing face is not ticked"
    );
    pose.apply_pose(true, 0.0, 0.5, None, false);
    assert_eq!(pose.update(2.5, true), (Update::Face, 0.25));
}

/// FacialAnimationPlayer::Update 0x00850FB0 puts a playing face on at the fade's weight (0x00851197 to 0x008511B3):
/// the snapshot of the face before goes on under it.
#[test]
fn facial_animation_player_update_0x00850fb0_puts_a_playing_face_on_with_the_fade() {
    let (mut pose, face, _) = handed_at(1.0);
    pose.play_animation(true, 0);
    let (what, w) = pose.update(2.0, true);
    assert_eq!((what, w), (Update::Face, 0.5));
    let next = [moved(0.0, 0.0, 0.0), moved(0.0, 0.0, 0.0)];
    pose.apply_pose(true, 2.0, w, Some(frame(&next, &[0.0; EMOTIONS])), false);
    assert!(near(pose.bones()[1].last.moved, face[1].moved * 0.5));
}

/// FacialAnimationPlayer::Update 0x00850FB0 hands ApplyPose `tick == 2` (0x0085119B): the tick that finishes the
/// face snapshots what it puts on and begins the fade there, so it eases out over 2 s.
#[test]
fn facial_animation_player_update_0x00850fb0_a_finishing_tick_begins_the_fade() {
    let mut instance = Instance::play(0.0, 1.0);
    let mut pose = FacePose::new([Some(0)]);
    pose.play_animation(false, 0);
    assert_eq!(instance.tick(10.0, -1.0), Tick::NotStarted);
    let tick = instance.tick(11.0, -1.0);
    assert_eq!(tick, Tick::Finished);
    let face = [moved(2.0, 0.0, 0.0)];
    let (_, w) = pose.update(11.0, true);
    pose.apply_pose(
        true,
        11.0,
        w,
        Some(frame(&face, &[0.0; EMOTIONS])),
        tick == Tick::Finished,
    );
    assert_eq!(pose.fade_since(), Some(11.0));
    assert_eq!(pose.bones()[0].snapshot, face[0]);
    assert_eq!(pose.update(12.0, instance.is_playing()), (Update::Fade, 0.5));
}

/// FacialAnimationPlayer::Update 0x00850FB0 ticks at the sound's position where it has one and the ignore flag is
/// clear, else -1 (0x008510DE to 0x00851146); the first tick at local time 0 or more starts the attached voice
/// (0x00851188).
#[test]
fn facial_animation_player_update_0x00850fb0_ticks_at_the_voice_and_starts_it() {
    assert_eq!(clock_position(Some(1.5), true, false), Some(1.5));
    assert_eq!(clock_position(Some(1.5), true, true), None);
    assert_eq!(clock_position(None, true, false), None);
    let mut heard = Instance::play(0.0, 4.0);
    let tick = heard.tick(10.0, 1.5);
    assert_eq!((tick, heard.local_time()), (Tick::NotStarted, 1.5));
    assert!(step(tick, true, false, true).voice_start);
    let mut led = Instance::play(-0.5, 4.0);
    assert_eq!(led.tick(10.0, -1.0), Tick::Running, "the lead runs first");
    let tick = led.tick(10.5, -1.0);
    assert_eq!(tick, Tick::NotStarted);
    assert!(step(tick, true, false, true).voice_start);
    assert!(!step(led.tick(10.6, -1.0), true, false, true).voice_start, "once");
}

/// FacialAnimationPlayer::Update 0x00850FB0 reads the position of the sound attached to its own player (+0x10,
/// `GetPlaybackPositionMs` 0x005B65C0), which it has not started before the face's first tick past 0: the voice of
/// the line before, still sounding 5.2 s in when a 4 s face begins, is not its clock. Taken as the clock it finished
/// the face on its first tick, before the tick that starts the voice: the line was never heard.
#[test]
fn facial_animation_player_update_0x00850fb0_a_face_not_yet_heard_is_not_ticked_at_the_voice_before() {
    let before = Some(5.2);
    assert_eq!(clock_position(before, false, false), None);
    let mut face = Instance::play(0.0, 4.0);
    let tick = face.tick(10.0, clock_position(before, false, false).unwrap_or(-1.0));
    assert_eq!((tick, face.local_time()), (Tick::NotStarted, 0.0));
    assert!(step(tick, true, false, true).voice_start);
    assert!(face.is_playing());
    // Its own voice, once started, is its clock.
    assert_eq!(clock_position(Some(0.5), true, false), Some(0.5));
    assert_eq!(face.tick(10.6, 0.5), Tick::Running);
    assert_eq!(face.local_time(), 0.5);
}

/// FacialAnimationPlayer::Update 0x00850FB0: a looping face that finishes stops its voice and plays again
/// (`PlayAnim`, 0x00851272), not `PlayAnimation`: the player is not stopped, so the fade the finish began goes on
/// under it.
#[test]
fn facial_animation_player_update_0x00850fb0_a_looping_face_plays_again_under_its_fade() {
    let mut instance = Instance::play(0.0, 1.0);
    let mut pose = FacePose::new([Some(0)]);
    pose.play_animation(false, 0);
    instance.tick(10.0, -1.0);
    let tick = instance.tick(11.0, -1.0);
    assert!(step(tick, true, true, true).restart);
    assert!(!step(tick, true, false, true).restart);
    let (_, w) = pose.update(11.0, true);
    pose.apply_pose(
        true,
        11.0,
        w,
        Some(frame(&[moved(1.0, 0.0, 0.0)], &[0.0; EMOTIONS])),
        true,
    );
    let again = Instance::play(0.0, 1.0);
    assert!(again.is_playing());
    assert_eq!(pose.update(11.5, again.is_playing()), (Update::Face, 0.75));
    assert_eq!(pose.fade_since(), Some(11.0));
}

/// FacialAnimationPlayer::Update 0x00850FB0 with the instance stopped: the rest with the snapshot while the weight
/// is above 0 (0x008510B1 to 0x008510D4), then nothing, the nodes keeping what they were last handed.
#[test]
fn facial_animation_player_update_0x00850fb0_a_stopped_face_fades_then_puts_nothing_on() {
    let (mut pose, face, _) = handed_at(1.0);
    pose.stop_animation(true, false);
    let (what, w) = pose.update(2.5, false);
    assert_eq!((what, w), (Update::Fade, 0.25));
    pose.apply_pose(true, 2.5, w, None, false);
    assert!(near(pose.bones()[1].last.moved, face[1].moved * 0.25));
    let kept = pose.bones()[1].last;
    assert_eq!(pose.update(3.0, false), (Update::Nothing, 0.0));
    assert_eq!(pose.bones()[1].last, kept);
}

/// Two bones bound at levels 0 and 1, each with a snapshot (moved 1 along x, moved 1 along y) and the emotion
/// snapshot `emotions`, the snapshot's level 1 and the player's 0.
fn leveled() -> (FacePose, [HandedBone; 2], [f32; EMOTIONS]) {
    let mut pose = FacePose::new([Some(0), Some(1)]);
    pose.play_animation(false, 0);
    let face = [moved(1.0, 0.0, 0.0), moved(0.0, 1.0, 0.0)];
    let mut emotions = [0.0; EMOTIONS];
    emotions[2] = 0.8;
    pose.apply_pose(true, 1.0, 0.0, Some(frame(&face, &emotions)), true);
    pose.play_animation(false, 1);
    pose.apply_pose(false, 1.0, 0.0, None, true);
    pose.play_animation(false, 0);
    (pose, face, emotions)
}

/// `ApplyPose` 0x0084F550 asks its animatable first (0x0084F56D, `Object::MarkDirtyIfShown` 0x00542980) and jumps
/// past the material and the bones for an object not shown (0x0084F571): nothing of the pose changes.
#[test]
fn apply_pose_0x0084f550_of_an_object_not_shown_leaves_the_material_and_the_bones() {
    let (mut pose, ..) = handed_at(1.0);
    pose.stop_animation(true, false);
    let before = pose.clone();
    let other = [moved(9.0, 9.0, 9.0), moved(8.0, 8.0, 8.0)];
    pose.apply_pose(false, 2.0, 0.5, Some(frame(&other, &[0.5; EMOTIONS])), false);
    assert_eq!(pose, before, "a face");
    pose.apply_pose(false, 2.0, 0.5, None, false);
    assert_eq!(pose, before, "the rest");
}

/// The tail (0x0085078D to 0x008507A3) is after the gate's jump: a face that finishes on an object not shown begins
/// its fade at the time given and takes the player's level for the snapshot's, with the snapshot it had.
#[test]
fn apply_pose_0x0084f550_finishing_not_shown_still_begins_the_fade() {
    let (mut pose, face, emotions) = handed_at(1.0);
    pose.apply_pose(
        false,
        3.0,
        0.0,
        Some(frame(&[moved(9.0, 9.0, 9.0); 2], &[0.5; EMOTIONS])),
        true,
    );
    assert_eq!(pose.fade_since(), Some(3.0));
    assert_eq!(pose.emotions(), emotions);
    for (bone, was) in pose.bones().iter().zip(face) {
        assert_eq!(bone.last, was);
        assert_eq!(bone.snapshot, HandedBone::UNSET, "nothing handed becomes the snapshot");
    }
    // The snapshot's level is the player's (1 in `leveled`): the bone bound at 0 takes no snapshot after.
    let (mut pose, ..) = leveled();
    pose.apply_pose(true, 2.0, 0.5, None, false);
    assert_eq!(pose.bones()[0].last, HandedBone::REST);
    assert!(near(pose.bones()[1].last.moved, Vec3::new(0.0, 0.5, 0.0)));
}

/// With its last argument clear the tail writes nothing (0x00850791): the fade's start and the snapshot's level
/// stay.
#[test]
fn apply_pose_0x0084f550_without_the_snapshot_argument_keeps_the_fade_start_and_level() {
    let (mut pose, ..) = handed_at(1.0);
    pose.apply_pose(true, 5.0, 0.0, None, false);
    pose.apply_pose(false, 6.0, 0.0, None, false);
    assert_eq!(pose.fade_since(), None);
    pose.stop_animation(true, false);
    pose.apply_pose(true, 7.0, 0.5, None, false);
    pose.apply_pose(false, 8.0, 0.5, None, false);
    assert_eq!(pose.fade_since(), Some(1.0));
    // The snapshot's level stays 1 though the player's is 0: the bone bound at 0 still takes no snapshot.
    let (mut pose, ..) = leveled();
    pose.apply_pose(true, 2.0, 0.5, None, false);
    pose.apply_pose(true, 2.5, 0.5, None, false);
    assert_eq!(pose.bones()[0].last, HandedBone::REST);
}

/// The emotion weights (0x0084F5DC to 0x0084F9B9): the face's, or zeros at rest, plus w times the snapshot's where
/// w is above 0 (0x0084F706: 0, less or NaN adds nothing).
#[test]
fn apply_pose_0x0084f550_gives_the_material_the_faces_emotions_and_the_snapshots_at_w() {
    let (mut pose, _, emotions) = handed_at(1.0);
    pose.stop_animation(true, false);
    let mut frown = [0.0; EMOTIONS];
    frown[1] = 0.25;
    frown[4] = 0.5;
    pose.apply_pose(true, 2.0, 0.5, Some(frame(&[], &frown)), false);
    for ((got, face), was) in pose.emotions().iter().zip(frown).zip(emotions) {
        assert!(
            (got - (face + 0.5 * was)).abs() < 1e-6,
            "{got} against {face} and {was}"
        );
    }
    for w in [0.0, -1.0, f32::NAN] {
        pose.apply_pose(true, 2.0, w, Some(frame(&[], &frown)), false);
        assert_eq!(pose.emotions(), frown, "w {w}");
    }
    pose.apply_pose(true, 2.0, 0.0, None, false);
    assert_eq!(pose.emotions(), [0.0; EMOTIONS], "the rest");
    pose.apply_pose(true, 2.0, 0.5, None, false);
    for (got, was) in pose.emotions().iter().zip(emotions) {
        assert!((got - 0.5 * was).abs() < 1e-6, "{got} against {was}");
    }
}

/// With the last argument set the weights just given become the emotion snapshot (0x0084F9BE to 0x0084FA0F); with
/// it clear the snapshot is kept.
#[test]
fn apply_pose_0x0084f550_snapshots_the_emotions_it_gave_when_asked() {
    let mut pose = FacePose::new([None]);
    pose.play_animation(false, 0);
    let (mut smile, mut frown) = ([0.0; EMOTIONS], [0.0; EMOTIONS]);
    smile[0] = 0.5;
    frown[7] = 1.0;
    pose.apply_pose(true, 1.0, 0.0, Some(frame(&[], &smile)), true);
    pose.apply_pose(true, 1.5, 0.0, Some(frame(&[], &frown)), false);
    pose.apply_pose(true, 2.0, 0.5, None, false);
    let mut half = [0.0; EMOTIONS];
    half[0] = 0.25;
    assert_eq!(pose.emotions(), half);
}

/// A bone with no node bound (0x0084FA85) or bound below the player's level (0x0084FACC) is passed: its last and
/// its snapshot stay; one bound at the level or above is handed.
#[test]
fn apply_pose_0x0084f550_hands_only_the_bones_bound_at_or_above_the_level() {
    let mut pose = FacePose::new([None, Some(0), Some(1), Some(2)]);
    pose.play_animation(false, 1);
    let face = [moved(1.0, 0.0, 0.0); 4];
    pose.apply_pose(true, 1.0, 0.0, Some(frame(&face, &[0.0; EMOTIONS])), true);
    let bones = pose.bones();
    for i in [0, 1] {
        assert_eq!(bones[i].last, HandedBone::UNSET, "{i}");
        assert_eq!(bones[i].snapshot, HandedBone::UNSET, "{i}");
    }
    for i in [2, 3] {
        assert_eq!(bones[i].last, face[i], "{i}");
    }
}

/// A bone handed takes the face's turn and move, or with the rest argument its reference's (0x0084FAF4 on), which
/// the hand-over makes [`REST_TURN`] and no move.
#[test]
fn apply_pose_0x0084f550_hands_the_faces_pose_or_the_rest() {
    let (mut pose, face, _) = handed_at(1.0);
    assert_eq!(pose.bones()[0].last, face[0]);
    assert_eq!(pose.bones()[1].last, face[1]);
    pose.apply_pose(true, 2.0, 0.0, None, false);
    for bone in pose.bones() {
        assert_eq!(bone.last, HandedBone::REST);
        assert_eq!(bone.last.turn, REST_TURN);
        assert_eq!(bone.last.moved, Vec3::ZERO);
    }
}

/// The snapshot term (0x0085040A to 0x0085058E): where w is above 0 and the bone is bound at or above the
/// snapshot's level (+0x78, 0x00850456), the move takes w times the snapshot's and the turn is multiplied by the
/// slerp from no turn to the snapshot's at w; a bone bound below that level, or a w of 0, less or NaN, takes none.
#[test]
fn apply_pose_0x0084f550_adds_the_snapshot_at_w_to_bones_at_the_snapshots_level() {
    let (mut pose, face, _) = handed_at(1.0);
    pose.stop_animation(true, false);
    let new = [
        HandedBone {
            turn: Quat::IDENTITY,
            moved: Vec3::new(0.0, 0.0, 1.0),
        },
        moved(1.0, 0.0, 0.0),
    ];
    pose.apply_pose(true, 2.0, 0.5, Some(frame(&new, &[0.0; EMOTIONS])), false);
    let last = pose.bones()[0].last;
    assert!(near(last.moved, Vec3::new(0.5, 1.0, 2.5)), "{:?}", last.moved);
    assert_eq!(last.turn, Quat::IDENTITY * Quat::IDENTITY.slerp(face[0].turn, 0.5));
    assert!((last.turn.z.atan2(last.turn.w) * 2.0 - 0.5 * std::f32::consts::FRAC_PI_2).abs() < 1e-3);
    assert!(near(pose.bones()[1].last.moved, Vec3::new(1.0, 0.0, 2.0)));
    for w in [0.0, -1.0, f32::NAN] {
        pose.apply_pose(true, 2.0, w, Some(frame(&new, &[0.0; EMOTIONS])), false);
        assert_eq!(pose.bones()[0].last, new[0], "w {w}");
        assert_eq!(pose.bones()[1].last, new[1], "w {w}");
    }
    // The snapshot's level 1, the player's 0: the bone bound at 0 is handed the face alone, the one at 1 with the
    // snapshot.
    let (mut pose, ..) = leveled();
    let up = [moved(0.0, 0.0, 2.0); 2];
    pose.apply_pose(true, 2.0, 0.5, Some(frame(&up, &[0.0; EMOTIONS])), false);
    assert_eq!(pose.bones()[0].last, up[0]);
    assert!(near(pose.bones()[1].last.moved, Vec3::new(0.0, 0.5, 2.0)));
}

/// What a bone is handed is kept as its last (0x008505E4 to 0x00850697), the snapshot's part included, until it is
/// handed another: a call for an object not shown hands none.
#[test]
fn apply_pose_0x0084f550_keeps_what_each_bone_was_handed() {
    let (mut pose, ..) = handed_at(1.0);
    pose.stop_animation(true, false);
    pose.apply_pose(
        true,
        2.0,
        0.5,
        Some(frame(&[moved(0.0, 0.0, 1.0); 2], &[0.0; EMOTIONS])),
        false,
    );
    let handed: Vec<HandedBone> = pose.bones().iter().map(|b| b.last).collect();
    assert!(near(handed[1].moved, Vec3::new(0.0, 0.0, 3.0)));
    pose.apply_pose(false, 3.0, 0.25, None, false);
    let after: Vec<HandedBone> = pose.bones().iter().map(|b| b.last).collect();
    assert_eq!(after, handed);
}

/// With the last argument set each bone handed in the call has that pose made its snapshot (0x0085069A to
/// 0x0085077C); a bone not handed keeps its snapshot, and with the argument clear every snapshot stays.
#[test]
fn apply_pose_0x0084f550_snapshots_the_bones_it_handed_when_asked() {
    let mut pose = FacePose::new([Some(0), Some(1)]);
    pose.play_animation(false, 0);
    let first = [moved(1.0, 0.0, 0.0), moved(0.0, 1.0, 0.0)];
    pose.apply_pose(true, 1.0, 0.0, Some(frame(&first, &[0.0; EMOTIONS])), true);
    assert_eq!(pose.bones()[0].snapshot, first[0]);
    assert_eq!(pose.bones()[1].snapshot, first[1]);
    pose.play_animation(false, 1);
    let second = [moved(0.0, 0.0, 5.0); 2];
    pose.apply_pose(true, 2.0, 0.0, Some(frame(&second, &[0.0; EMOTIONS])), true);
    assert_eq!(pose.bones()[0].snapshot, first[0], "bound below the level: not handed");
    assert_eq!(pose.bones()[1].snapshot, second[1]);
    pose.apply_pose(true, 3.0, 0.0, Some(frame(&first, &[0.0; EMOTIONS])), false);
    assert_eq!(pose.bones()[1].snapshot, second[1], "the argument clear");
    assert_eq!(pose.bones()[1].last, first[1]);
}

/// Fixture: a skeleton with a face: a root, the neck, the head under it, then a brow and `headBase` under the head,
/// and a jaw, `mouthBase` and a lip in a line under `headBase`.
fn head() -> ([&'static str; 8], [Option<usize>; 8]) {
    let [neck, head_base, mouth_base] = BIND_ROOTS;
    (
        ["root", neck, "head", "brow", head_base, "jaw", mouth_base, "lip"],
        [None, Some(0), Some(1), Some(2), Some(2), Some(4), Some(5), Some(6)],
    )
}

/// Fixture: the bones of [`head`] the face binds: the head and all under it.
const BOUND: std::ops::Range<usize> = 2..8;
/// Fixture: the bones of [`head`] at or under `headBase`.
const UNDER_HEAD_BASE: std::ops::Range<usize> = 4..8;
/// Fixture: the brow of [`head`], under the head beside `headBase`.
const BROW: usize = 3;

/// A pose of [`head`]'s nodes as bones, each handed its own move by a face at level 0.
fn handed_head() -> (FacePose, Vec<HandedBone>, Vec<bool>) {
    let (names, parents) = head();
    let levels = bind_levels(&names, &parents).expect("a neck");
    let mut pose = FacePose::new(levels);
    pose.play_animation(false, 0);
    let face: Vec<HandedBone> = (1..=names.len()).map(|i| moved(i as f32, 0.0, 0.0)).collect();
    pose.update(1.0, true);
    pose.apply_pose(true, 1.0, 0.0, Some(frame(&face, &[0.0; EMOTIONS])), false);
    (pose, face, head_base_subtree(&names, &parents))
}

/// `Actor::Reset`'s tail (0x007D8AFA, `ResetModelAnimation` 0x007CE600 to `Object::ResetHeadBaseNodeToRest`
/// 0x00543410): `headBase` and every node under it have the FaceFX turn made the unit w (0x0055E1C7 to 0x0055E1FC)
/// and the move zero (0x0055E1CD), `ResetToRestPose` 0x0055E160 calling itself on each child.
#[test]
fn reset_head_base_node_to_rest_0x00543410_clears_the_face_of_head_base_and_all_under_it() {
    let (mut pose, face, under) = handed_head();
    for i in UNDER_HEAD_BASE {
        assert_eq!(pose.bones()[i].node, face[i], "handed before the reset");
    }
    pose.reset_head_base_node_to_rest(&under);
    for i in UNDER_HEAD_BASE {
        assert_eq!(
            pose.bones()[i].node.turn,
            Quat::from_xyzw(0.0, 0.0, 0.0, 1.0),
            "node {i}"
        );
        assert_eq!(pose.bones()[i].node.moved, Vec3::ZERO, "node {i}");
    }
}

/// `ResetToRestPose` (0x0055E160) starts at the node found (0x0054342A) and goes down only: a face bone under the
/// neck but not under `headBase` keeps the turn and move it was handed.
#[test]
fn reset_head_base_node_to_rest_0x00543410_leaves_the_nodes_outside_head_base() {
    let (mut pose, face, under) = handed_head();
    pose.reset_head_base_node_to_rest(&under);
    assert_eq!(pose.bones()[BROW].node, face[BROW]);
    assert_eq!(under, [false, false, false, false, true, true, true, true]);
}

/// 0x00543428: with no node of the name `ResetToRestPose` is not called, so nothing is reset.
#[test]
fn reset_head_base_node_to_rest_0x00543410_resets_nothing_without_a_head_base() {
    let names = ["root", BIND_ROOTS[0], "jaw", BIND_ROOTS[2]];
    let parents = [None, Some(0), Some(1), Some(2)];
    let under = head_base_subtree(&names, &parents);
    assert_eq!(under, [false; 4]);
    let mut pose = FacePose::new(bind_levels(&names, &parents).expect("a neck"));
    pose.play_animation(false, 0);
    let face = [moved(1.0, 0.0, 0.0); 4];
    pose.apply_pose(true, 1.0, 0.0, Some(frame(&face, &[0.0; EMOTIONS])), false);
    let before = pose.clone();
    pose.reset_head_base_node_to_rest(&under);
    assert_eq!(pose, before);
}

/// 0x0055E160 writes the node only (+0xE0, +0xF0, +0x120, +0x130): the player's record of what it handed stands, so
/// the stop that follows in the teardown (`StopAnimation` 0x0084EC40 from the actions' destructors, after
/// `Actor::Reset` 0x007D8920 in `Teardown` 0x007E10A0) snapshots the pose the bones last had and begins its fade as
/// without a reset.
#[test]
fn reset_head_base_node_to_rest_0x00543410_leaves_the_players_record_snapshot_and_fade() {
    let (mut pose, face, under) = handed_head();
    let mut plain = pose.clone();
    pose.reset_head_base_node_to_rest(&under);
    for i in BOUND {
        assert_eq!(pose.bones()[i].last, face[i], "bone {i}: the record of what was handed");
    }
    assert_eq!(pose.fade_since(), None);
    assert!(pose.stop_animation(true, false));
    assert!(plain.stop_animation(true, false));
    for i in BOUND {
        assert_eq!(pose.bones()[i].snapshot, face[i], "bone {i}");
        assert_eq!(pose.bones()[i].snapshot, plain.bones()[i].snapshot);
    }
    assert_eq!(pose.fade_since(), plain.fade_since());
}

/// The reset keeps nothing: the next pose handed (`SetFaceFXTransform` 0x0055E000 from `ApplyPose` 0x0084F550, here
/// the fade the teardown's stop began) writes the node's turn and move anew, on the reset bones as on the others.
#[test]
fn reset_head_base_node_to_rest_0x00543410_is_undone_by_the_next_pose_handed() {
    let (mut pose, face, under) = handed_head();
    pose.reset_head_base_node_to_rest(&under);
    pose.stop_animation(true, false);
    let (what, w) = pose.update(2.0, false);
    assert_eq!((what, w), (Update::Fade, 0.5));
    pose.apply_pose(true, 2.0, w, None, false);
    for i in BOUND {
        assert!(near(pose.bones()[i].node.moved, face[i].moved * 0.5), "bone {i}");
        assert_eq!(pose.bones()[i].node, pose.bones()[i].last);
    }
}
