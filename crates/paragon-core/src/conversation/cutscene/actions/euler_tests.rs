use super::*;

fn stop_on_movie() -> crate::gui::sound::SoundRequest {
    crate::gui::sound::SoundRequest::Stop {
        event: crate::audio::ducking::ON_MOVIE.into(),
    }
}

/// `ActionPlayMovie::Stop` (0x007CE880): `ForScript_StopSound("audio_categories/ducking/OnMovie")` (CALL 0x005BA100
/// at 0x007CE8F3), once for each call, after what was asked before it.
#[test]
fn action_play_movie_stop_0x007ce880_stops_the_on_movie_ducking() {
    let earlier = crate::gui::sound::SoundRequest::Stop { event: "a".into() };
    let mut sounds = vec![earlier.clone()];
    let mut started = std::collections::HashSet::from([(0, 0)]);
    action_play_movie_stop(&mut sounds, &mut started, (0, 0));
    assert_eq!(sounds, [earlier.clone(), stop_on_movie()]);
    action_play_movie_stop(&mut sounds, &mut started, (0, 0));
    assert_eq!(sounds, [earlier, stop_on_movie(), stop_on_movie()]);
}

/// `ActionPlayMovie::Stop` (0x007CE880) clears its own action's started byte (+0x44, 0x007CE909) and no other's.
#[test]
fn action_play_movie_stop_0x007ce880_clears_the_started_byte_of_its_action_only() {
    let mut started = std::collections::HashSet::from([(0, 0), (0, 1), (1, 0)]);
    action_play_movie_stop(&mut Vec::new(), &mut started, (0, 1));
    assert_eq!(started, std::collections::HashSet::from([(0, 0), (1, 0)]));
}

/// `ActionPlayMovie::Stop` (0x007CE880) never reads the started byte: on an action that never started (a seek's
/// `ResetActions` 0x007D0B20, the teardown's `Reset` 0x007CE920) the ducking is stopped all the same, the other
/// actions' bytes as they were.
#[test]
fn action_play_movie_stop_0x007ce880_acts_on_an_action_that_never_started() {
    let mut sounds = Vec::new();
    let mut started = std::collections::HashSet::from([(2, 3)]);
    action_play_movie_stop(&mut sounds, &mut started, (0, 0));
    assert_eq!(sounds, [stop_on_movie()]);
    assert_eq!(started, std::collections::HashSet::from([(2, 3)]));
}
