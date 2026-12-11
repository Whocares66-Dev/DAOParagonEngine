use super::{LINK_KEY_STEP, Started, animation_weight, is_finished, linked_clip_time, starts};
use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::step;
use crate::math::{Quat, Vec3};
use std::collections::HashSet;

fn action(kind: ActionKind, start: f32, stop: f32) -> step::Action {
    step::Action {
        kind_type: kind as u8,
        start,
        stop,
        text: 7,
        ..Default::default()
    }
}

fn actor(actions: Vec<step::Action>) -> step::Actor {
    step::Actor {
        id: 1,
        origin_position: Vec3::ZERO,
        origin_orientation: Quat::IDENTITY,
        pose: None,
        previous_pose: None,
        camera_target: None,
        actions,
    }
}

fn run_starts(
    actors: &[step::Actor],
    times: &[f32],
    before: f32,
    play_all: bool,
    started: &mut HashSet<(usize, usize)>,
) -> Vec<Started> {
    let order: Vec<usize> = (0..actors.len()).collect();
    starts(actors, &order, times, before, play_all, started)
}

/// `ActionSound::Update` (0x007D3100): the first run while the action is live, the instance not playing and the
/// started byte (+0x48) clear (0x007D3230..0x007D324D), starts the sound (`Start` at 0x007D32CB) and sets the byte
/// (0x007D32D1).
#[test]
fn action_sound_update_0x007d3100_the_first_live_run_starts_the_sound() {
    let actors = [actor(vec![action(ActionKind::Sound, 1.0, 5.0)])];
    let mut started = HashSet::new();
    assert!(
        run_starts(&actors, &[0.9], 0.8, true, &mut started).is_empty(),
        "not yet live"
    );
    assert_eq!(
        run_starts(&actors, &[1.0], 0.9, true, &mut started),
        [Started::Sound(0, 0)]
    );
    assert!(started.contains(&(0, 0)));
}

/// 0x007D325C: outside the player's state 5 (never entered) `Start` is called with no position: a sound first run
/// late in its action, as in the frame's step after a seek's landing, begins at its event's beginning (no
/// `SetPlaybackPositionMs`, 0x007D32B7); a spoken line first run there, past its window, does not sound.
#[test]
fn action_sound_update_0x007d3100_a_late_start_begins_at_the_events_beginning() {
    let actors = [actor(vec![
        action(ActionKind::Sound, 1.0, 5.0),
        action(ActionKind::SpeakLine, 1.0, 5.0),
    ])];
    let mut started = HashSet::new();
    assert_eq!(
        run_starts(&actors, &[3.0], 3.0, true, &mut started),
        [Started::Sound(0, 0)]
    );
}

/// `Actor::Advance` (0x007DA1E0) leaves the update out of a step whose `playAll` is clear (0x007DA40F: the sound's
/// slot 0x18 answers true), a seek's (0x007E4379) or the cut's first (0x007E43F3): nothing starts in it and the
/// byte stays clear, and the next step with `playAll` set, at the same time shown, starts the sound.
#[test]
fn action_sound_update_0x007d3100_is_not_run_by_a_step_without_play_all() {
    let actors = [actor(vec![action(ActionKind::Sound, 0.0, 5.0)])];
    let mut started = HashSet::new();
    assert!(run_starts(&actors, &[0.0], 0.0, false, &mut started).is_empty());
    assert!(started.is_empty());
    assert_eq!(
        run_starts(&actors, &[0.0], 0.0, true, &mut started),
        [Started::Sound(0, 0)]
    );
}

/// `Actor::Advance` (0x007DA40F): a step with `playAll` clear (the cut's first, a jump's) runs none of the four
/// sounding kinds, so a line, a face or a movie at the step's time starts nothing; at the next step its first run
/// is past the window and it never starts, as a jump passes it over.
#[test]
fn a_step_without_play_all_starts_no_line_face_or_movie() {
    let actors = [actor(vec![
        action(ActionKind::SpeakLine, 3.0, 4.0),
        action(ActionKind::AnimateFace, 3.0, 1e10),
        action(ActionKind::PlayMovie, 3.0, 4.0),
    ])];
    let mut started = HashSet::new();
    assert!(run_starts(&actors, &[3.0], 3.0, false, &mut started).is_empty());
    assert!(started.is_empty());
    assert!(
        run_starts(&actors, &[3.033], 3.0, true, &mut started).is_empty(),
        "past the window"
    );
}

/// The update runs at each of the step's times while the action is live (0x007DA1E0 over `step_times`): a sound
/// action that begins and ends within one frame's step starts, though the frame's last time is past its stop.
#[test]
fn action_sound_update_0x007d3100_starts_at_any_of_the_steps_times() {
    let actors = [actor(vec![action(ActionKind::Sound, 1.0, 1.01)])];
    let mut started = HashSet::new();
    assert_eq!(
        run_starts(&actors, &[1.0, 1.01, 1.033], 0.967, true, &mut started),
        [Started::Sound(0, 0)]
    );
    // A step whose times all miss the action starts nothing.
    let mut started = HashSet::new();
    assert!(run_starts(&actors, &[1.033], 1.0101, true, &mut started).is_empty());
}

/// 0x007D324D: the started byte set, later runs start nothing, at a later time of the same step or a later step,
/// even once the event has ended and no longer plays.
#[test]
fn action_sound_update_0x007d3100_starts_a_sound_once() {
    let actors = [actor(vec![action(ActionKind::Sound, 1.0, 5.0)])];
    let mut started = HashSet::new();
    assert_eq!(
        run_starts(&actors, &[1.0, 2.0], 0.9, true, &mut started),
        [Started::Sound(0, 0)]
    );
    assert!(run_starts(&actors, &[3.0], 2.0, true, &mut started).is_empty());
    assert!(run_starts(&actors, &[4.9], 4.8, true, &mut started).is_empty());
}

/// A seek's `ResetActions` runs `ActionSound::Stop` (0x007CD2D0), which clears the started byte (0x007CD2E1). The
/// seek's own step (`playAll` clear, 0x007E4379) runs no update of the sound; the frame's step after it starts the
/// sound again, from its beginning; another action's stop leaves it begun.
#[test]
fn action_sound_stop_0x007cd2d0_lets_the_next_live_run_start_the_sound_again() {
    let actors = [actor(vec![
        action(ActionKind::Sound, 1.0, 5.0),
        action(ActionKind::Sound, 1.0, 5.0),
    ])];
    let mut started = HashSet::new();
    assert_eq!(
        run_starts(&actors, &[1.0], 0.9, true, &mut started),
        [Started::Sound(0, 0), Started::Sound(0, 1)]
    );
    crate::conversation::cutscene::actions::action_sound_stop(&mut started, (0, 0));
    assert!(
        run_starts(&actors, &[3.0], 3.0, false, &mut started).is_empty(),
        "the seek's own step"
    );
    assert_eq!(
        run_starts(&actors, &[3.033], 3.0, true, &mut started),
        [Started::Sound(0, 0)]
    );
}

/// `ActionSpeakLine::Update` (0x007CF840): +0x48, set at 0x007CF8C5 by the first run in the window, ends every
/// later run at 0x007CF8BB: the line is begun once, even by a second run still inside its window.
#[test]
fn action_speak_line_update_0x007cf840_begins_a_line_once() {
    let actors = [actor(vec![action(ActionKind::SpeakLine, 1.0, 5.0)])];
    let mut started = HashSet::new();
    assert_eq!(
        run_starts(&actors, &[1.0], 0.9, true, &mut started),
        [Started::Line(0, 0)]
    );
    assert!(run_starts(&actors, &[1.0], 0.9, true, &mut started).is_empty());
    assert!(run_starts(&actors, &[1.0005], 1.0, true, &mut started).is_empty());
}

/// `ActionSpeakLine::Update` (0x007CF840): a line whose first run is past its window (0x007CF887, 0x007CF89B) takes
/// the path at 0x007CFB50, which neither begins the voice nor sets the subtitle: no `Started::Line`, so the
/// subtitle is untouched.
#[test]
fn action_speak_line_update_0x007cf840_a_line_first_run_late_neither_sounds_nor_shows() {
    let actors = [actor(vec![action(ActionKind::SpeakLine, 1.0, 5.0)])];
    let mut started = HashSet::new();
    assert!(run_starts(&actors, &[2.0], 2.0, true, &mut started).is_empty());
    assert!(run_starts(&actors, &[1.5, 3.0], 0.0, true, &mut started).is_empty());
    assert!(started.is_empty());
}

/// `ActionPlayMovie::Update` (0x007CE740): the first run in its window starts the movie (0x007CE795, 0x007CE7AA), a
/// run at or past its length stops it (0x007CE85E). It asks only that the player is not in state 5, so a line's cut
/// plays its movies as a script's does (five of the install's line cuts hold one: the origins' intros,
/// `bed100cs_intro`'s dalish_elf_intro, `pre100cs_intro`'s prelude_map).
#[test]
fn a_movie_starts_in_its_first_run_and_stops_at_its_length() {
    let actors = [actor(vec![action(ActionKind::PlayMovie, 1.0, 3.0)])];
    let mut started = HashSet::new();
    assert_eq!(
        run_starts(&actors, &[1.0], 0.9, true, &mut started),
        [Started::Movie(0, 0)]
    );
    assert!(run_starts(&actors, &[2.0], 1.0, true, &mut started).is_empty());
    assert_eq!(
        run_starts(&actors, &[3.0], 2.0, true, &mut started),
        [Started::MovieStopped(0, 0)]
    );
    assert!(started.is_empty(), "the stop clears the started flag");
}

/// `ActionPlayMovie::Update` (0x007CE740): the start sets the started flag (+0x44, 0x007CE809), so a later run
/// inside the window does not start the movie again.
#[test]
fn a_started_movie_is_not_started_again_in_its_window() {
    let actors = [actor(vec![action(ActionKind::PlayMovie, 1.0, 3.0)])];
    let mut started = HashSet::new();
    assert_eq!(
        run_starts(&actors, &[1.0], 0.9, true, &mut started),
        [Started::Movie(0, 0)]
    );
    assert!(started.contains(&(0, 0)));
    assert!(run_starts(&actors, &[1.0], 1.0, true, &mut started).is_empty());
}

/// `ActionPlayMovie::Stop` (0x007CE880) clears the started byte (+0x44 = 0, 0x007CE909): after the stop at the
/// length, a run in the start window again (the cut's clock back at the action's start; Update's test at
/// 0x007CE77C) starts the movie again.
#[test]
fn a_stopped_movie_starts_again_in_a_later_window() {
    let actors = [actor(vec![action(ActionKind::PlayMovie, 1.0, 3.0)])];
    let mut started = HashSet::new();
    run_starts(&actors, &[1.0], 0.9, true, &mut started);
    assert_eq!(
        run_starts(&actors, &[3.0], 2.0, true, &mut started),
        [Started::MovieStopped(0, 0)]
    );
    assert_eq!(
        run_starts(&actors, &[1.0], 0.9, true, &mut started),
        [Started::Movie(0, 0)]
    );
}

/// `ActionPlayMovie::Update` (0x007CE740): a run past the window (`tLocal - dt > 0`, 0x007CE7AA) does not start the
/// movie, so one whose start a step passed over never starts, and an unstarted movie is not stopped at its length.
#[test]
fn a_movie_whose_window_was_passed_over_never_starts() {
    let actors = [actor(vec![action(ActionKind::PlayMovie, 1.0, 3.0)])];
    let mut started = HashSet::new();
    assert!(run_starts(&actors, &[1.5], 1.4, true, &mut started).is_empty());
    assert!(run_starts(&actors, &[3.0], 1.5, true, &mut started).is_empty());
    assert!(started.is_empty());
}

/// `ActionAnimateFace::Update` (0x007CE9A0): the face is asked for at each run in its first-run window until the
/// host marks it begun.
#[test]
fn a_face_is_asked_for_in_its_first_run_window_until_it_plays() {
    let actors = [actor(vec![action(ActionKind::AnimateFace, 1.0, 1e10)])];
    let mut started = HashSet::new();
    let asked = run_starts(&actors, &[1.0], 0.9, true, &mut started);
    assert_eq!(asked, [Started::Face(0, 0)]);
    assert!(started.is_empty(), "the host marks it begun, once it plays");
    started.insert((0, 0));
    assert!(run_starts(&actors, &[1.0], 0.9, true, &mut started).is_empty());
}

/// `ActionAnimateFace::Update` (0x007CE9A0): a face whose first run is past its window (0x007CE9B3) takes the seek
/// path, which acts only in the player's state 5 (0x007CEA56), never entered: a seek over its start never asks for
/// it.
#[test]
fn a_face_first_run_late_is_never_asked_for() {
    let actors = [actor(vec![action(ActionKind::AnimateFace, 1.0, 1e10)])];
    let mut started = HashSet::new();
    assert!(run_starts(&actors, &[3.0], 3.0, true, &mut started).is_empty());
    assert!(run_starts(&actors, &[3.5], 3.0, true, &mut started).is_empty());
    assert!(started.is_empty());
}

/// `ActionAnimateFace::Update` (0x007CE9A0): the clock's warm-up runs the start twice with no time between
/// (`Clock::update`'s first updates step by zero); each such run is in the window (`local - dt` zero, 0x007CE9C8),
/// so a face not begun is asked for at both; a step whose run before was already past the action's start asks for
/// nothing.
#[test]
fn a_face_is_asked_for_at_each_zero_step_run_at_its_start() {
    let actors = [actor(vec![action(ActionKind::AnimateFace, 1.0, 1e10)])];
    let mut started = HashSet::new();
    assert_eq!(
        run_starts(&actors, &[1.0], 1.0, true, &mut started),
        [Started::Face(0, 0)]
    );
    assert_eq!(
        run_starts(&actors, &[1.0], 1.0, true, &mut started),
        [Started::Face(0, 0)],
        "not yet begun: asked again"
    );
    assert!(
        run_starts(&actors, &[1.0005], 1.0002, true, &mut started).is_empty(),
        "the run before was inside the action"
    );
}

/// `ActionAnimateFace::Update` (0x007CE9A0): a begun face (+0x60) skips the start (0x007CE9E0); its clear when the
/// face finishes (0x007CEACA) only matters at a later run in the window, which the forward-only clock never brings:
/// once begun, no later run asks for it.
#[test]
fn a_begun_face_is_never_asked_for_again() {
    let actors = [actor(vec![action(ActionKind::AnimateFace, 1.0, 1e10)])];
    let mut started = HashSet::from([(0, 0)]);
    for (before, t) in [(1.0, 1.0), (1.0, 2.0), (2.0, 50.0)] {
        assert!(run_starts(&actors, &[t], before, true, &mut started).is_empty());
    }
    let mut clock = crate::conversation::cutscene::clock::Clock::new(30.0, 10.0);
    let mut last = clock.time();
    for _ in 0..40 {
        clock.update(0.1);
        assert!(clock.time() >= last, "the clock never goes back");
        last = clock.time();
    }
}

/// `CutscenePlayer::Step` (0x007DD4C0) walks substep `times` outer and sorted `order` inner: a later substep's line
/// always comes after an earlier substep's regardless of file order, and simultaneous lines follow `order` so the
/// later actor's subtitle stands.
#[test]
fn starts_walks_times_outer_and_sorted_actor_order_inner() {
    let actors = [
        actor(vec![
            action(ActionKind::SpeakLine, 2.0, 1e10),
            action(ActionKind::SpeakLine, 3.0, 1e10),
        ]),
        actor(vec![
            action(ActionKind::SpeakLine, 1.0, 1e10),
            action(ActionKind::SpeakLine, 3.0, 1e10),
        ]),
    ];
    let mut started = HashSet::new();
    // Order is [1, 0]: at t=1.0 actor 1 speaks, at t=2.0 actor 0 speaks, and at t=3.0 both speak with actor 0 last.
    assert_eq!(
        starts(&actors, &[1, 0], &[1.0, 2.0, 3.0], 0.9, true, &mut started),
        [
            Started::Line(1, 0),
            Started::Line(0, 0),
            Started::Line(1, 1),
            Started::Line(0, 1),
        ]
    );
}

/// `CutscenePlayer::IsFinished` (0x007CD290): a cut that waits on its voice is not finished while a line speaks: a
/// begun line's voice holds the speaking count (`ActionSpeakLine::Update` 0x007CF840: +0xE8, ADD at 0x007CFA05)
/// until it is over (0x007CFC07).
#[test]
fn is_finished_0x007cd290_waits_on_the_voice_only_for_a_play_until_vo_cut() {
    assert!(!is_finished(false, false, false));
    assert!(is_finished(true, false, true));
    assert!(!is_finished(true, true, true));
    assert!(is_finished(true, true, false));
}

/// An animation's clip time is capped a millisecond before its length, and its weight is its curve over 100, within
/// 0 and 1; an action not covering the time plays nothing.
#[test]
fn an_animation_is_weighed_by_its_curve_and_capped_before_its_length() {
    let none = (0.0, &[][..]);
    assert_eq!(animation_weight(1.0, 3.0, 2.0, 0.5, none, 50.0, 2.0), Some((0.5, 2.5)));
    assert_eq!(animation_weight(1.0, 3.0, 1.0, 0.0, none, 250.0, 1.0), Some((1.0, 0.0)));
    assert_eq!(animation_weight(1.0, 3.0, 1.0, 0.0, none, 50.0, 3.0), None);
    assert_eq!(animation_weight(1.0, 3.0, 1.0, 0.0, none, 50.0, 0.5), None);
}

/// `ActionPlayAnimation::Update` (0x007DB400, 0x007DB5AD-0x007DB642): an action linked to movement takes its clip
/// time from the distance keys, one each 1/30 s: `link * ((1 - f) * key[i] + f * key[i + 1]) + offset`, `i` the
/// action's own time over 1/30 cut toward zero and `f` the seconds past that key (not a fraction of the step). The
/// speed and the cap before the length play no part.
#[test]
fn a_clip_linked_to_movement_0x007db400_takes_its_time_from_the_distance_keys() {
    /// Fixture: three keys, metres moved by each 1/30 s.
    const KEYS: [f32; 3] = [0.0, 0.1, 0.3];
    let link = 2.0;
    let offset = 0.25;
    // At the action's start: the first key alone.
    assert_eq!(
        linked_clip_time(0.0, link, &KEYS, offset),
        Some(link * KEYS[0] + offset)
    );
    // 0.01 s past key 1: f is 0.01, the seconds past it.
    let past = (1.0 / 30.0 + 0.01) as f32;
    let f = 0.01;
    let want = link * ((1.0 - f) * KEYS[1] + f * KEYS[2]) + offset;
    let time = linked_clip_time(past, link, &KEYS, offset).unwrap();
    assert!((time - want).abs() < 1e-4, "{time} {want}");
    // Through the weight rule, the clock's time (speed times the capped time) gives way to it.
    let (_, through) = animation_weight(1.0, 3.0, 9.0, offset, (link, &KEYS), 100.0, 1.0 + past).unwrap();
    assert!((through - want).abs() < 1e-4, "{through}");
}

/// Where an animation action is linked to movement, its distance key shall be the action's time over the double at
/// 0x00B23438, the float 0.033333 widened, cut toward zero: at 0.033333 s the second key is reached, where a
/// thirtieth of a second would still give the first. [ActionPlayAnimation::Update 0x007DB400:
/// 0x007DB5C6-0x007DB5CC]
#[test]
fn a_linked_clips_keys_are_the_float_0_033333_apart() {
    /// Fixture: three keys far apart, so the key taken shows.
    const KEYS: [f32; 3] = [0.0, 1.0, 5.0];
    assert_eq!(LINK_KEY_STEP.to_bits(), 0x3FA1_1105_E000_0000);
    assert_eq!(linked_clip_time(0.033_333, 1.0, &KEYS, 0.0), Some(1.0));
    assert_eq!(
        linked_clip_time(0.033_332, 1.0, &KEYS, 0.0).map(|t| t < 0.1),
        Some(true)
    );
}

/// `ActionPlayAnimation::Update` (0x007DB400): no link above 0 (0, negative, NaN: the `FCOMP` at 0x007DB5AF) leaves
/// the clock's time; Paragon also keeps it for an empty list, and takes the last key past the list's end (the exe
/// reads past it unchecked).
#[test]
fn a_clip_without_a_link_keeps_the_clocks_time_and_a_short_list_holds_its_last_key() {
    /// Fixture: two keys.
    const KEYS: [f32; 2] = [0.5, 0.75];
    for link in [0.0, -1.0, f32::NAN] {
        assert_eq!(linked_clip_time(0.5, link, &KEYS, 0.0), None);
    }
    assert_eq!(linked_clip_time(0.5, 1.0, &[], 0.0), None);
    assert_eq!(
        animation_weight(1.0, 3.0, 2.0, 0.5, (0.0, &KEYS), 50.0, 2.0),
        Some((0.5, 2.5))
    );
    let late = linked_clip_time(1.0, 1.0, &KEYS, 0.0).unwrap();
    assert!((late - KEYS[1]).abs() < 1e-6, "{late}");
}
