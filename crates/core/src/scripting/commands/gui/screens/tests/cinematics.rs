use crate::gui::GameMode;
use crate::gui::sound::SoundRequest;
use crate::scripting::commands::gui::tests_support::tests::{run_one_argument, run_one_argument_in};
use crate::scripting::commands::names::{PLAY_CUTSCENE, PLAY_MOVIE};
use crate::scripting::value::Value;
use crate::scripting::value::Value::Int as I;
use crate::world::World;

/// PlayCutscene's popped object is never used (only EAX, the pop's result, is read from 0x00651258): no cutscene,
/// no GUI, nothing pushed, the interface as it was.
#[test]
fn play_cutscene_0x00651240_changes_nothing() {
    let (mut w, _) = crate::test_support::world();
    let hero = w.hero();
    let before = format!("{:?}", w.interface());
    assert_eq!(
        crate::test_support::call(&mut w, hero, PLAY_CUTSCENE, &[Value::Object(hero)]),
        []
    );
    assert_eq!(format!("{:?}", w.interface()), before);
}

/// PlayCutscene: a failed pop (EAX 0) gives `NEG`/`SBB`/`AND`/`ADD` at 0x00651258-0x00651261 the value -0x27F
/// (-639), so the script fails; a pop that succeeds gives 0 and the script goes on.
#[test]
fn play_cutscene_0x00651240_fails_the_script_on_an_empty_stack() {
    let (result, _) = run_one_argument(PLAY_CUTSCENE, &[]);
    assert!(result.is_err());
    let (result, stack) = run_one_argument(PLAY_CUTSCENE, &[Value::Object(7)]);
    assert!(result.is_ok());
    assert_eq!(stack, []);
}

/// PlayMovie (0x0065ECB0): the popped name passed as given to ForScript_PlayMovie (CALL 0x006DC680 at 0x0065ED44),
/// which queues a non-empty name (0x006DC6B3) and files mode 10 unforced (0x006DC6D0), not switched in the call.
#[test]
fn play_movie_0x0065ecb0_queues_the_name_and_files_the_movie_mode() {
    let mut w = World::default();
    let before = w.game_mode_controller().mode();
    let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[Value::Resource("Intro.bik".into())]);
    assert!(result.is_ok());
    assert_eq!(w.interface().movies, ["Intro.bik"]);
    assert_eq!(w.game_mode_controller().mode(), before);
    assert!(w.game_mode_controller().request_waiting());
    assert!(w.interface().movie.active);
    w.tick(1.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Movie);
}

/// An empty name queues nothing (`JBE` at 0x006DC6B7) but still files mode 10 (0x006DC6D0).
#[test]
fn play_movie_0x0065ecb0_files_the_mode_for_an_empty_name() {
    let mut w = World::default();
    let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[Value::Resource("".into())]);
    assert!(result.is_ok());
    assert!(w.interface().movies.is_empty());
    assert!(w.game_mode_controller().request_waiting());
    w.tick(1.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Movie);
}

/// `GameModeMovie::QueueMovie` (0x006DC660): each name is appended behind the ones before (push_back, 0x006DC674),
/// exactly as given, so movies a script queues one after another keep its order; an empty name (length +0x14 of 0,
/// `JBE` at 0x006DC668) is dropped, the list already queued left as it was, and a later name still goes behind it.
#[test]
fn queue_movie_0x006dc660_appends_each_name_as_given_in_order() {
    for (names, queued) in [
        (
            &["Intro.bik", "second", "Third.BIK"][..],
            &["Intro.bik", "second", "Third.BIK"][..],
        ),
        (&["a", "", "b"][..], &["a", "b"][..]),
    ] {
        let mut w = World::default();
        for name in names {
            let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[Value::Resource((*name).into())]);
            assert!(result.is_ok());
        }
        assert_eq!(w.interface().movies, queued);
    }
}

/// `ForScript_PlayMovie` (0x006DC680): each call plays `audio_categories/ducking/OnMovie` once, with no object and
/// no place (`ForScript_PlaySound(path, 0, 0, 0)`, the CALL at 0x006DC6FD), an empty name's call too; a pop that
/// fails (0x0065ED02) ends PlayMovie before ForScript_PlayMovie, so no event is played.
#[test]
fn play_movie_0x006dc680_plays_the_on_movie_event_once_per_call() {
    let mut w = World::default();
    w.forget_told::<SoundRequest>();
    for name in ["Intro.bik", ""] {
        let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[Value::Resource(name.into())]);
        assert!(result.is_ok());
    }
    assert_eq!(
        w.told::<SoundRequest>(),
        [
            SoundRequest::Engine(crate::audio::ducking::ON_MOVIE),
            SoundRequest::Engine(crate::audio::ducking::ON_MOVIE)
        ]
    );
    let mut w = World::default();
    w.forget_told::<SoundRequest>();
    let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[I(1)]);
    assert!(result.is_err());
    assert!(w.told::<SoundRequest>().is_empty(), "no event without the call");
}

/// `ForScript_PlayMovie` (0x006DC680): the not-finished byte (+0x84) is set (0x006DC713), so the movie mode, once
/// taken, is not finished until its `Finish` clears the byte.
#[test]
fn play_movie_0x006dc680_sets_the_not_finished_byte() {
    let mut w = World::default();
    assert!(!w.interface().movie.active, "fixture: no movie asked for");
    let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[Value::Resource("Intro.bik".into())]);
    assert!(result.is_ok());
    assert!(w.interface().movie.active);
    w.tick(1.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Movie);
    assert!(w.interface().movie.active, "still playing: only Finish clears it");
    w.interface_mut().movie.finish();
    assert!(!w.interface().movie.active);
}

/// `ForScript_PlayMovie` (0x006DC680): past the name's queueing (0x006DC6BA) the mode is asked for (0x006DC6D0),
/// then the event played (0x006DC6FD), then the byte set (0x006DC713), one after the other in the one call: the
/// request made for a caller with no name of its own (`PlayStartupMovies`, the CALL at 0x006DC835) does all three,
/// queues no name, and its event goes behind the sounds already asked for.
#[test]
fn play_movie_0x006dc680_files_the_mode_then_plays_the_event_then_sets_the_byte() {
    let mut w = World::default();
    let earlier = SoundRequest::Stop {
        event: "earlier".into(),
    };
    w.tell(earlier.clone());
    let before = w.game_mode_controller().mode();
    w.play_movie("");
    assert!(w.interface().movies.is_empty());
    assert!(w.game_mode_controller().request_waiting());
    assert_eq!(w.game_mode_controller().mode(), before, "filed, not switched");
    assert_eq!(
        w.told::<SoundRequest>(),
        [earlier, SoundRequest::Engine(crate::audio::ducking::ON_MOVIE)]
    );
    assert!(w.interface().movie.active);
    w.tick(1.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Movie);
}

/// `ForScript_PlayMovie` (0x006DC680, the `JNZ` at 0x006DC6AD): with the movie mode's no-movies byte set (+0x99,
/// the constructor's copy of `[DebugOptions] DisableMovies`, 0x006DC62D) nothing is done: no name queued, no mode
/// asked for, no ducking event, the byte +0x84 left clear.
#[test]
fn play_movie_0x006dc680_does_nothing_with_the_no_movies_byte_set() {
    let mut w = World::default();
    w.interface_mut().movie.disabled = true;
    w.play_movie("intro.bik");
    assert!(w.interface().movies.is_empty());
    assert!(!w.game_mode_controller().request_waiting());
    assert!(w.told::<SoundRequest>().is_empty());
    assert!(!w.interface().movie.active);
}

/// `GameModeMovie::PlayStartupMovies` (0x006DC730): with a list and the no-movies byte clear the list's end is to
/// go to the start menu (+0x98) and the mode is asked for with no name (the CALL at 0x006DC835); with the byte set,
/// or no list, nothing, and the answer false (0x006DC861).
#[test]
fn play_startup_movies_0x006dc730_asks_for_the_list_unless_the_no_movies_byte_is_set() {
    let list = ["a.bik".to_owned()];
    let mut w = World::default();
    assert!(w.play_startup_movies(&list));
    assert!(w.interface().movie.return_to_start_menu);
    assert!(
        w.interface().movies.is_empty(),
        "the list is the host's, no name of its own queued"
    );
    assert!(w.game_mode_controller().request_waiting());
    for (disabled, names) in [(true, &list[..]), (false, &[][..])] {
        let mut w = World::default();
        w.interface_mut().movie.disabled = disabled;
        assert!(!w.play_startup_movies(names));
        assert!(!w.interface().movie.return_to_start_menu);
        assert!(!w.game_mode_controller().request_waiting());
    }
}
