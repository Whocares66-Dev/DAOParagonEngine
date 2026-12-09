use super::*;
use crate::scripting::rules;

/// The constructor 0x00468D00 clears the playing byte +0x45 (0x00468D74): a new player plays nothing (IsPlaying
/// 0x00468480 false) and has nothing waiting.
#[test]
fn a_new_player_plays_nothing() {
    let movies = Movies::default();
    assert!(!movies.playing());
    assert!(!movies.busy());
    assert!(movies.status().is_none());
}

/// The constructor 0x00468D00 enables the sound (+0x54 = 1) at Bink's full volume (+0x50 = 0x8000), which
/// ApplyVolume 0x00468270 sets: a movie's sound plays unmuted, unpaused, at volume 1.
#[test]
fn a_new_players_sound_is_on_at_full_volume() {
    let settings = movie_playback(true);
    assert!(!settings.muted);
    assert!(!settings.paused);
    assert_eq!(settings.volume, bevy::audio::Volume::Linear(1.0));
}

/// ApplyVolume 0x00468270 with the sound off (+0x54 clear, the sound effects disabled or at 0): the movie is
/// silent.
#[test]
fn a_movie_opened_with_the_sound_off_is_silent() {
    assert!(movie_playback(false).muted);
}

/// `OpenMovie` 0x00469120's layout by the window's and the movie's sizes: the picture's size, and the bar on each
/// side of it (across, then above and below); each row named by the rule it holds to.
#[test]
fn open_movie_0x00469120_fits_the_picture_with_bars() {
    for (rule, window, movie, picture) in [
        // The constructor 0x00468D00 clears +0x44: a new player fits, bars at the sides of a wider window and above
        // and below in a narrower one.
        (
            "a square movie in a wide window",
            (200.0, 100.0),
            (100, 100),
            (100.0, 100.0),
        ),
        (
            "a square movie in a tall window",
            (100.0, 200.0),
            (100, 100),
            (100.0, 100.0),
        ),
        // The buffer wider than the movie (r = 1.5) and no crop: the buffer's height tall, the height times the
        // movie's aspect wide (+0x30 = W/mw/r, +0x34 = H/mh), the bars at the sides each (W - W/r)/2 (+0x38).
        (
            "a wider window gives bars at the sides",
            (300.0, 100.0),
            (200, 100),
            (200.0, 100.0),
        ),
        // The buffer narrower than the movie (r = 0.5) and no crop: full width, the width over the movie's aspect
        // tall (+0x30 = W/mw, +0x34 = H/mh*r), the bars above and below each (H - H*r)/2 (+0x3C).
        (
            "a narrower window gives bars above and below",
            (100.0, 100.0),
            (200, 100),
            (100.0, 50.0),
        ),
        // The aspects equal: neither branch's condition holds (0x0046925D, 0x00469270), the else branch's full
        // window.
        ("equal aspects fill the window", (160.0, 90.0), (16, 9), (160.0, 90.0)),
    ] {
        assert_eq!(quad(window, movie), picture, "{rule}");
    }
    let bars = |window: (f32, f32), picture: (f32, f32)| ((window.0 - picture.0) / 2.0, (window.1 - picture.1) / 2.0);
    assert_eq!(
        bars((300.0, 100.0), quad((300.0, 100.0), (200, 100))),
        (50.0, 0.0),
        "each side's bar"
    );
    assert_eq!(
        bars((100.0, 100.0), quad((100.0, 100.0), (200, 100))),
        (0.0, 25.0),
        "each bar above and below"
    );
}

fn app() -> App {
    let mut app = App::new();
    app.init_resource::<Movies>();
    rules::rules_into(app.world_mut(), paragon_core::world::World::default());
    app
}

/// With no start-up list (`PlayStartupMovies` 0x006DC730 answers false: nothing queued) the game goes straight to
/// the start menu (`PlayStartupMoviesOrReturnToStartMenu` 0x005DD5A0, the CALL at 0x005DD5EA):
/// `ReturnToStartMenu(0)` 0x005DD310, unpaused first (`SetPaused(0, 0)` at 0x005DD34A), then GM_PREGAME filed
/// unforced with the scene -1, no credits (0x005DD4F4), and no movie mode asked for.
#[test]
fn no_list_goes_to_the_start_menu_unpaused() {
    let mut app = app();
    RulesWorld::from_ecs_mut(app.world_mut()).set_paused(true);
    let before = rules::rules(app.world()).game_mode_controller().mode();
    start_with(app.world_mut(), Vec::new());
    {
        let world = rules::rules(app.world());
        assert!(!world.paused(), "unpaused before the request");
        let data = world
            .game_mode_controller()
            .requests()
            .front()
            .and_then(|r| match &r.data {
                Some(paragon_core::gui::ModeData::Pregame(data)) => Some(data.scene),
                _ => None,
            });
        assert_eq!(data, Some(-1), "the request carries the data, no scene");
        assert_eq!(
            world.game_mode_controller().mode(),
            before,
            "filed, not switched (0x005DD51F)"
        );
        assert_eq!(world.game_mode_controller().requests().len(), 1);
        assert_eq!(world.game_mode_controller().requests()[0].mode, GameMode::Pregame);
        assert!(!world.game_mode_controller().requests()[0].force);
        assert!(!world.interface().movie.active);
    }
    assert!(app.world().resource::<Movies>().queue.is_empty());
    assert!(!rules::rules(app.world()).interface().movie.return_to_start_menu);
    // The controller's update takes it (0x00641F9A).
    RulesWorld::from_ecs_mut(app.world_mut()).tick(0.0);
    let world = rules::rules(app.world());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
    assert!(!world.paused());
}

/// The list is played in the movie mode (mode 10 asked for at the start) and ends at the start menu, once
/// (`GameModeMovie::Finish` 0x006DC040 clears +0x14 as it calls `ReturnToStartMenu(0)`).
/// `PlayStartupMoviesOrReturnToStartMenu` (0x005DD5A0) returns with no start menu asked for when
/// `PlayStartupMovies` answers true (the JNZ at 0x005DD5E4): the names queued in their order (0x006DC7E7) and mode
/// 10 filed (`ForScript_PlayMovie`, 0x006DC835), not GM_PREGAME.
#[test]
fn the_list_is_asked_in_mode_ten_and_marks_its_end_for_the_start_menu() {
    let mut app = app();
    start_with(app.world_mut(), vec!["a.bik".into(), "b.bik".into()]);
    {
        let world = rules::rules(app.world());
        assert!(
            world
                .game_mode_controller()
                .requests()
                .iter()
                .all(|r| r.mode == GameMode::Movie),
            "PlayStartupMovies answering true skips ReturnToStartMenu (JNZ 0x005DD5E4)"
        );
        assert_eq!(world.game_mode_controller().requests().len(), 1);
        assert!(world.interface().movie.active, "+0x84 set (0x006DC713)");
    }
    // Filed (0x006DC6D0); the controller's update takes it (0x00641F9A).
    RulesWorld::from_ecs_mut(app.world_mut()).tick(0.0);
    assert_eq!(rules::rules(app.world()).game_mode_controller().mode(), GameMode::Movie);
    let movies = app.world().resource::<Movies>();
    let names: Vec<&str> = movies.queue.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["a.bik", "b.bik"]);
    assert!(movies.queue.iter().all(|r| r.origin == Origin::Startup));
    assert!(rules::rules(app.world()).interface().movie.return_to_start_menu);
}
