use crate::conversation::cutscene::tests_support::{acting, blank_actor, cut_of, play, timed};
use bevy::prelude::*;
use paragon_formats::cutscene::{Actor, Cutscene, Kind};

/// Fixture: a sound action's start and stop.
const SOUND_START: f32 = 1.0;
const SOUND_STOP: f32 = 10.0;

/// Fixture: a cut of one actor of id 1 with a sound action of `event` from [`SOUND_START`] to [`SOUND_STOP`], after
/// `before` actors with nothing to do.
fn sound_cut(event: &str, before: usize) -> Cutscene {
    let mut actors: Vec<Actor> = (0..before).map(|_| blank_actor()).collect();
    actors.push(Actor {
        id: 1,
        ..acting(vec![timed(
            Kind::Sound { event: event.into() },
            SOUND_START,
            SOUND_STOP,
        )])
    });
    cut_of(0.0, actors)
}

use super::super::*;

/// `ActionSound::Update` (0x007D3100): a sound started past its action's start begins at its event's beginning, as
/// one started at its start does (`SetPlaybackPositionMs` at 0x007D32B7 is only on the path of the player's state
/// 5, `CMP [ECX + 0x94], 5` at 0x007D325C, never entered).
#[test]
fn action_sound_update_0x007d3100_starts_a_late_sound_at_its_beginning() {
    /// Fixture: how far past its start the cut is when the sound starts.
    const LATE: f32 = 0.75;
    for start in [SOUND_START + LATE, SOUND_START] {
        let mut playing = play(sound_cut("fx/door", 0));
        playing.start_actions(true, start, start);
        assert_eq!(playing.sound_requests, [("fx/door".to_string(), 0)], "{start}");
    }
}

/// `ActionSound::ActionSound` (0x007DA670): an action whose event path (field 5670) is empty builds no instance
/// (the `JZ 0x007DA7D4` past `CMP [ESI+0x40], 0`), so its start sounds nothing.
#[test]
fn action_sound_0x007da670_with_an_empty_path_plays_nothing() {
    let mut playing = play(sound_cut("", 0));
    playing.start_actions(true, SOUND_START, SOUND_START);
    assert!(playing.sound_requests.is_empty());
}

/// `ActionSound::ActionSound` (0x007DA670): the instance is attached to its own actor's emitter (`AttachInstance`
/// on the actor's +0x3F0 at 0x007DA7C1): a sound action of the second actor names that actor, not the first.
#[test]
fn action_sound_0x007da670_attaches_to_its_own_actors_emitter() {
    let mut playing = play(sound_cut("fx/bell", 1));
    playing.start_actions(true, SOUND_START, SOUND_START);
    assert_eq!(playing.sound_requests, [("fx/bell".to_string(), 1)]);
    // Until the actor is placed its emitter is at the origin (`SoundEmitter::SoundEmitter` 0x005B8AA0).
    assert_eq!(playing.emitter_position(1), Vec3::ZERO);
}

/// `ActionPlayMovie::Update` (0x007CE740): the step at the action's start starts the movie and plays the OnMovie
/// ducking event (0x007CE7F3); a step at its length stops it (0x007CE85E).
#[test]
fn a_cut_movie_starts_with_its_ducking_and_stops_at_its_length() {
    /// Fixture: the movie action's start.
    const MOVIE_START: f32 = 1.0;
    /// Fixture: its stop.
    const MOVIE_STOP: f32 = 3.0;
    /// Fixture: a time before the start.
    const BEFORE: f32 = 0.5;
    /// Fixture: a time between start and stop.
    const MIDDLE: f32 = 2.0;
    /// Fixture: a time past the stop.
    const AFTER: f32 = 4.0;
    let movie = Kind::PlayMovie {
        movie: "cin_test".into(),
    };
    let actor = Actor {
        id: 1,
        ..acting(vec![timed(movie, MOVIE_START, MOVIE_STOP)])
    };
    let mut playing = play(cut_of(0.0, vec![actor]));
    playing.start_actions(true, BEFORE, MIDDLE);
    assert_eq!(playing.movie_requests.len(), 1);
    assert_eq!(playing.movie_requests[0].name, "cin_test.bik");
    assert_eq!(playing.engine_sounds, [ON_MOVIE_DUCKING]);
    assert!(playing.movie_stops.is_empty());
    playing.start_actions(true, MIDDLE, AFTER);
    assert_eq!(playing.movie_stops.len(), 1, "stopped at its length");
    assert_eq!(playing.movie_requests.len(), 1, "not started again");
}
