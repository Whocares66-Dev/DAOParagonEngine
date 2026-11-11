//! The face player's contracts, through core's public API. Each test is named for the exe function whose behaviour it holds.

use paragon_core::animation::face::{Instance, Tick, face_time, face_weight, fade_done, fade_weight, step};

/// FxActorInstance::Tick 0x00A0BAF0: the local time begins at the animation's negative start (the lead) and the tick that first
/// reaches 0 says not begun, once (0x00A0BDD2): the face starts the voice at its lead.
#[test]
fn fx_actor_instance_tick_0x00a0baf0_starts_the_voice_at_its_lead() {
    let mut face = Instance::play(-0.25, 2.0);
    assert_eq!(face.tick(10.0, -1.0), Tick::Running);
    assert_eq!(face.local_time(), -0.25);
    assert_eq!(face.tick(10.125, -1.0), Tick::Running);
    assert_eq!(face.tick(10.25, -1.0), Tick::NotStarted);
    assert_eq!(face.tick(10.5, -1.0), Tick::Running);
}

/// FxActorInstance::Tick 0x00A0BAF0: the animation's end is reached when the local time, lead included, does (0x00A0BD73).
#[test]
fn fx_actor_instance_tick_0x00a0baf0_finishes_at_the_end_plus_the_lead() {
    let mut face = Instance::play(-0.25, 2.0);
    face.tick(10.0, -1.0);
    assert_eq!(face.tick(10.25, -1.0), Tick::NotStarted);
    assert_eq!(
        face.tick(12.0, -1.0),
        Tick::Running,
        "the clock since the start is 2.0, the local time 1.75"
    );
    assert_eq!(face.tick(12.25, -1.0), Tick::Finished);
    assert!(!face.is_playing());
}

/// FxActorInstance::Tick 0x00A0BAF0: the sound's position, once it is 0 or more, is the local time (0x00A0BCC8).
#[test]
fn fx_actor_instance_tick_0x00a0baf0_follows_the_sounds_position() {
    let mut face = Instance::play(-0.25, 10.0);
    face.tick(1.0, -1.0);
    assert_eq!(face.tick(1.5, 0.75), Tick::NotStarted);
    assert_eq!(face.local_time(), 0.75);
    assert_eq!(face.tick(2.0, -1.0), Tick::Running);
    assert!((face.local_time() - 1.25).abs() < 1e-6);
}

/// FxActorInstance::Tick 0x00A0BAF0: with no negative start there is no lead (0x00A0BC91) and the first tick begins the voice.
#[test]
fn fx_actor_instance_tick_0x00a0baf0_has_no_lead_for_a_start_after_zero() {
    assert_eq!(Instance::play(0.0, 2.0).tick(5.0, -1.0), Tick::NotStarted);
    assert_eq!(Instance::play(0.4, 2.0).tick(5.0, -1.0), Tick::NotStarted);
}

/// FacialAnimationPlayer::Update 0x00850FB0: the face starts the voice it has attached on tick 0 (0x00851184), and a finished
/// looping face stops it and plays again (0x008511D2).
#[test]
fn facial_animation_player_update_0x00850fb0_starts_and_restarts_the_voice() {
    assert!(step(Tick::NotStarted, true, false, true).voice_start);
    assert!(!step(Tick::NotStarted, true, false, false).voice_start);
    assert!(!step(Tick::NotStarted, false, false, true).voice_start);
    assert!(!step(Tick::Running, true, false, true).voice_start);
    assert!(step(Tick::Finished, true, true, true).restart);
    assert!(!step(Tick::Finished, true, false, true).restart);
}

/// FacialAnimationPlayer::Update 0x00850FB0: the fade weighs 1 - 0.5 d between 0 and 2 s after it began, 0 at d <= 0 and from 2 s on
/// (0x00851005 to 0x0085102A); the finishing frame itself shows the current face at full.
#[test]
fn facial_animation_player_update_0x00850fb0_fades_over_two_seconds() {
    assert_eq!(fade_weight(10.0, 10.0), 0.0);
    assert_eq!(fade_weight(11.0, 10.0), 0.5);
    assert_eq!(fade_weight(12.0, 10.0), 0.0);
    assert!(!fade_done(11.9, 10.0) && fade_done(12.0, 10.0));
    assert_eq!(face_weight(5.0, None), 1.0);
    assert_eq!(face_weight(5.0, Some(5.0)), 1.0);
    assert_eq!(face_weight(6.0, Some(5.0)), 0.5);
}

/// FxActorInstance::Tick 0x00A0BAF0: the curves are evaluated at the local time, before 0 during the lead, held at the end.
#[test]
fn fx_actor_instance_tick_0x00a0baf0_evaluates_curves_at_the_local_time() {
    assert_eq!(face_time(-0.25, 4.0), -0.25);
    assert_eq!(face_time(7.0, 4.0), 4.0);
}

/// FacialAnimationPlayer::SeekAnimation 0x00850BB0 (PlayAnimAt 0x00A0C370 over PlayAnim 0x00A0C0A0): the pose is put at `to` plus
/// the animation's start, and the instance is left playing with its clock unset, so it goes on from the animation's start, not
/// from `to`, and tells its voice's start again at local time 0.
#[test]
fn facial_animation_player_seek_animation_0x00850bb0_plays_on_from_the_animations_start() {
    let (mut face, at) = Instance::seek_animation_instance(Some((-0.25, 4.0)), 1.5);
    assert!((at - 1.25).abs() < 1e-6);
    assert!(face.is_playing());
    assert_eq!(face.tick(7.0, -1.0), Tick::Running);
    assert_eq!(face.local_time(), -0.25);
    assert_eq!(face.tick(7.25, -1.0), Tick::NotStarted);
}

/// PlayAnimAt 0x00A0C370 with no animation (0x00A0C56E to 0x00A0C5AC): the instance is stopped and the pose time is `to`.
#[test]
fn facial_animation_player_seek_animation_0x00850bb0_without_the_animation_stops() {
    let (face, at) = Instance::seek_animation_instance(None, 1.5);
    assert!(!face.is_playing());
    assert_eq!(at, 1.5);
}
