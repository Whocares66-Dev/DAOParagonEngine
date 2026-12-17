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
    RulesWorld::from_ecs_mut(app.world_mut()).set_paused(true, false);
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
        // The one `PlayMovie` port ran (0x006DC680): its ducking cue was played (0x006DC6FD), once, and the mode's
        // own queue holds no name (`PlayMovie("")`, 0x006DC835).
        let cues: Vec<_> = world
            .told_iter::<paragon_core::gui::sound::SoundRequest>()
            .cloned()
            .collect();
        assert_eq!(
            cues,
            [paragon_core::gui::sound::SoundRequest::Engine(
                paragon_core::audio::ducking::ON_MOVIE
            )]
        );
        assert!(world.interface().movies.is_empty());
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

#[test]
fn decode_does_not_block_when_audio_output_is_unavailable() {
    use paragon_assets::{Decoded, VideoInfo};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    let info = VideoInfo {
        width: 2,
        height: 2,
        fps: 30.0,
        duration: 5.0,
        audio_rate: 1000,
        audio_channels: 2,
    };
    let (tx, rx) = mpsc::sync_channel(16);
    let stream = Arc::new(stream::Stream {
        samples: Mutex::new(VecDeque::new()),
        skip_to: Mutex::new(0.0),
        done: AtomicBool::new(false),
        cancelled: AtomicBool::new(false),
        audio_available: AtomicBool::new(false),
        rate: info.audio_rate,
        channels: info.audio_channels as u16,
    });
    let failed = Arc::new(Mutex::new(None));
    let thread_stream = stream.clone();
    let thread_failed = failed.clone();

    // Emit 4 seconds of audio (well past SOUND_AHEAD = 1.5 s) interleaved with 8 video frames.
    let mut seq = 0u32;
    let handle = std::thread::spawn(move || {
        stream::decode_loop(
            info,
            || {
                let idx = seq;
                seq += 1;
                if idx >= 16 {
                    Ok(Decoded::End)
                } else if idx.is_multiple_of(2) {
                    Ok(Decoded::Audio {
                        time: f64::from(idx / 2) * 0.5,
                        samples: vec![0.25; 1000], // 0.5 s stereo at 1000 Hz
                    })
                } else {
                    Ok(Decoded::Frame {
                        time: f64::from(idx / 2) * 0.5,
                        rgba: vec![idx as u8; 16],
                    })
                }
            },
            tx,
            thread_stream,
            thread_failed,
        );
    });

    let mut received = 0;
    while let Ok(frame) = rx.recv_timeout(Duration::from_secs(2)) {
        received += 1;
        assert_eq!(frame.number, received);
    }
    handle.join().expect("decoder thread finished");
    assert_eq!(received, 8);
    assert!(stream.done.load(Ordering::Relaxed));
    assert!(stream.samples.lock().unwrap().is_empty());
    assert!(failed.lock().unwrap().is_none());
}

#[test]
fn decode_unblocks_when_audio_output_is_lost_mid_movie() {
    use paragon_assets::{Decoded, VideoInfo};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    let info = VideoInfo {
        width: 1,
        height: 1,
        fps: 30.0,
        duration: 4.0,
        audio_rate: 1000,
        audio_channels: 1,
    };
    let (tx, rx) = mpsc::sync_channel(8);
    let stream = Arc::new(stream::Stream {
        samples: Mutex::new(VecDeque::new()),
        skip_to: Mutex::new(0.0),
        done: AtomicBool::new(false),
        cancelled: AtomicBool::new(false),
        audio_available: AtomicBool::new(true),
        rate: info.audio_rate,
        channels: 1,
    });
    let failed = Arc::new(Mutex::new(None));
    let thread_stream = stream.clone();
    let thread_failed = failed.clone();

    let mut step_idx = 0u32;
    let handle = std::thread::spawn(move || {
        stream::decode_loop(
            info,
            || {
                let i = step_idx;
                step_idx += 1;
                match i {
                    0 => Ok(Decoded::Audio {
                        time: 0.0,
                        samples: vec![0.5; 2000], // > 1.5 s ahead -> next audio blocks
                    }),
                    1 => Ok(Decoded::Audio {
                        time: 2.0,
                        samples: vec![0.5; 500],
                    }),
                    2 => Ok(Decoded::Frame {
                        time: 2.0,
                        rgba: vec![9, 8, 7, 255],
                    }),
                    _ => Ok(Decoded::End),
                }
            },
            tx,
            thread_stream,
            thread_failed,
        );
    });

    // Wait briefly until the first audio chunk is buffered, then simulate losing the audio device.
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while stream.samples.lock().unwrap().is_empty() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
    }
    stream.audio_available.store(false, Ordering::Relaxed);

    let frame = rx
        .recv_timeout(Duration::from_secs(2))
        .expect("video frame must arrive once audio output drops");
    assert_eq!(frame.rgba, vec![9, 8, 7, 255]);
    handle.join().expect("decoder finishes cleanly");
    assert!(stream.done.load(Ordering::Relaxed));
    assert!(stream.samples.lock().unwrap().is_empty());
    assert!(failed.lock().unwrap().is_none());
}

fn present_app() -> App {
    let mut app = App::new();
    app.init_resource::<Time<Real>>()
        .init_resource::<Movies>()
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<MovieSound>>()
        .init_resource::<crate::conversation::cutscene::Cutscenes>()
        .add_systems(Update, playback::present);
    app
}

fn blank_test_image(app: &mut App) -> Handle<Image> {
    app.world_mut().resource_mut::<Assets<Image>>().add(Image::new_fill(
        bevy::render::render_resource::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        &[0, 0, 0, 255],
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        default(),
    ))
}

#[test]
fn short_movie_with_unconsumed_audio_ends_when_audio_output_is_unavailable() {
    use paragon_assets::VideoInfo;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    let mut app = present_app();
    let image = blank_test_image(&mut app);
    let node = app.world_mut().spawn(Node::default()).id();
    let picture = app.world_mut().spawn(Node::default()).id();
    let (tx, rx) = mpsc::sync_channel(4);
    tx.send(stream::Frame {
        time: 0.0,
        number: 1,
        rgba: vec![10, 20, 30, 255],
    })
    .unwrap();
    drop(tx);

    let stream = Arc::new(stream::Stream {
        samples: Mutex::new(VecDeque::from(vec![0.5f32; 500])),
        skip_to: Mutex::new(0.0),
        done: AtomicBool::new(true),
        cancelled: AtomicBool::new(false),
        audio_available: AtomicBool::new(false),
        rate: 44100,
        channels: 2,
    });
    let info = VideoInfo {
        width: 1,
        height: 1,
        fps: 10.0,
        duration: 0.1,
        audio_rate: 44100,
        audio_channels: 2,
    };
    app.world_mut().resource_mut::<Movies>().active = Some(Active::for_test(
        info,
        rx,
        Some(stream.clone()),
        image.clone(),
        node,
        picture,
    ));

    // Tick 1 shows frame 1 at clock 0.0 and clears unconsumed samples.
    app.update();
    assert!(!app.world().resource::<Movies>().active.as_ref().unwrap().ended());
    assert!(stream.samples.lock().unwrap().is_empty());
    assert_eq!(
        app.world()
            .resource::<Assets<Image>>()
            .get(&image)
            .unwrap()
            .data
            .as_deref(),
        Some([10, 20, 30, 255].as_slice())
    );

    // Tick 2 advances clock past the frame step (0.1 s); movie must end even with no audio output.
    app.world_mut()
        .resource_mut::<Time<Real>>()
        .advance_by(Duration::from_millis(150));
    app.update();
    assert!(app.world().resource::<Movies>().active.as_ref().unwrap().ended());
    assert!(!stream.audio_available.load(Ordering::Relaxed));
}

#[test]
fn eof_probe_preserves_newly_arrived_video_frame_instead_of_dropping_it() {
    use paragon_assets::VideoInfo;
    use std::sync::mpsc;

    let mut app = present_app();
    let image = blank_test_image(&mut app);
    let node = app.world_mut().spawn(Node::default()).id();
    let picture = app.world_mut().spawn(Node::default()).id();
    let (tx, rx) = mpsc::sync_channel(4);
    let info = VideoInfo {
        width: 1,
        height: 1,
        fps: 30.0,
        duration: 0.1,
        audio_rate: 0,
        audio_channels: 0,
    };
    let mut active = Active::for_test(info, rx, None, image, node, picture);

    // Probing an empty live channel leaves ahead empty and does not disconnect.
    active.poll_frame();
    assert_eq!(active.ahead_number(), None);
    assert!(!active.is_disconnected());

    // A frame arriving before the EOF probe must be kept in `ahead`, never dropped.
    tx.send(stream::Frame {
        time: 0.05,
        number: 2,
        rgba: vec![42, 43, 44, 255],
    })
    .unwrap();
    active.poll_frame();
    assert_eq!(active.ahead_number(), Some(2));
    assert!(!active.is_disconnected());

    // Dropping the sender while `ahead` still holds frame 2 does not discard frame 2.
    drop(tx);
    active.poll_frame();
    assert_eq!(active.ahead_number(), Some(2));
}

#[test]
fn movie_reaching_eof_before_first_picture_ends_immediately() {
    use paragon_assets::VideoInfo;
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex, mpsc};

    let mut app = present_app();
    let image = blank_test_image(&mut app);
    let node = app.world_mut().spawn(Node::default()).id();
    let picture = app.world_mut().spawn(Node::default()).id();
    let (tx, rx) = mpsc::sync_channel::<stream::Frame>(4);
    // Decoder hits EOF without emitting any video frame.
    drop(tx);

    let stream = Arc::new(stream::Stream {
        samples: Mutex::new(VecDeque::from(vec![0.1f32; 64])),
        skip_to: Mutex::new(0.0),
        done: AtomicBool::new(true),
        cancelled: AtomicBool::new(false),
        audio_available: AtomicBool::new(true),
        rate: 44100,
        channels: 2,
    });
    let info = VideoInfo {
        width: 16,
        height: 16,
        fps: 30.0,
        duration: 1.0,
        audio_rate: 44100,
        audio_channels: 2,
    };
    app.world_mut().resource_mut::<Movies>().active =
        Some(Active::for_test(info, rx, Some(stream), image, node, picture));

    app.update();
    assert!(
        app.world().resource::<Movies>().active.as_ref().unwrap().ended(),
        "EOF before first picture must terminate the movie"
    );
}

#[test]
fn space_skips_active_script_movie_in_one_preupdate() {
    use bevy::input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    };
    use bevy::window::WindowEvent;
    use paragon_core::input::{InputState, modes::Slot, tables::Group};
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default(), VideoPlugin));
    crate::input::bindings::test_bindings(&mut app);
    let world = app.world_mut();
    world
        .resource_mut::<InputState>()
        .modes
        .activate(Slot::GameMode, Group::GameModeMovie);
    let mut active = Active::for_test(
        paragon_assets::VideoInfo {
            width: 1,
            height: 1,
            fps: 10.0,
            duration: 1.0,
            audio_rate: 44100,
            audio_channels: 2,
        },
        std::sync::mpsc::channel().1,
        None,
        default(),
        Entity::PLACEHOLDER,
        Entity::PLACEHOLDER,
    );
    active.request.origin = Origin::Script;
    world.insert_resource(Movies {
        active: Some(active),
        first_run: Some(false),
        ..default()
    });
    world.write_message(WindowEvent::KeyboardInput(KeyboardInput {
        key_code: KeyCode::Space,
        logical_key: Key::Space,
        state: ButtonState::Pressed,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    }));
    world.run_schedule(PreUpdate);
    assert!(
        world
            .resource::<Messages<crate::input::KeyMessage>>()
            .iter_current_update_messages()
            .any(|m| *m == crate::input::KeyMessage::SkipMovie)
    );
    assert!(world.resource::<Movies>().skip);
}
