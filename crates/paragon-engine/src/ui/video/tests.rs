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
    use std::sync::atomic::Ordering;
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
    let stream = Arc::new(stream::Stream::new(info.audio_rate, info.audio_channels as u16, false));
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
    use std::sync::atomic::Ordering;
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
    let stream = Arc::new(stream::Stream::new(info.audio_rate, 1, true));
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

/// The samples at `places` of a movie's sound, each one more than its place so that none is silence's 0.
fn sound(places: std::ops::Range<u16>) -> impl Iterator<Item = f32> {
    places.map(|place| f32::from(place) + 1.0)
}

/// The sound stays at the movie's clock through an underrun: the device takes samples at the clock's pace, so the
/// sample it is given is the one of that place in the movie's sound, before the silence and after it. The frames the
/// silence was given for are dropped when they come, not played late for the rest of the movie.
#[test]
fn sound_late_after_an_underrun_is_dropped_to_the_clocks_place() {
    use bevy::audio::Decodable;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    let stream = Arc::new(stream::Stream::new(1000, 2, true));
    let mut device = MovieSound(stream.clone()).decoder();
    stream.samples.lock().unwrap().extend(sound(0..4));
    let mut given: Vec<f32> = device.by_ref().take(4).collect();
    // The decoder falls behind: three frames are asked for before any more is decoded.
    given.extend(device.by_ref().take(6));
    assert_eq!(given[4..], [0.0; 6], "silence, in whole frames");
    assert_eq!(
        stream.late.load(Ordering::Relaxed),
        3,
        "a frame owed for each of silence"
    );
    // It catches up, with the frames the silence was given for first.
    stream.samples.lock().unwrap().extend(sound(4..24));
    given.extend(device.by_ref().take(6));
    assert_eq!(
        stream.late.load(Ordering::Relaxed),
        0,
        "nothing owed once the late frames are dropped"
    );
    let due: Vec<f32> = sound(0..16).collect();
    assert_eq!(given[..4], due[..4]);
    assert_eq!(
        given[10..],
        due[10..],
        "each sample after the silence is the one due at its place"
    );
}

/// Sound that comes short of the silence given for it is all late: it is dropped, the rest stays owed, and the device
/// goes on with whole frames of silence until the sound due comes.
#[test]
fn sound_shorter_than_the_silence_given_leaves_the_rest_owed() {
    use bevy::audio::Decodable;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    let stream = Arc::new(stream::Stream::new(1000, 2, true));
    let mut device = MovieSound(stream.clone()).decoder();
    // Five samples asked for with nothing decoded: the third frame of silence is begun.
    assert_eq!(device.by_ref().take(5).collect::<Vec<_>>(), [0.0; 5]);
    assert_eq!(stream.late.load(Ordering::Relaxed), 3);
    // Two frames come. The frame of silence begun is finished first; the two, both late, are dropped for a fourth.
    stream.samples.lock().unwrap().extend(sound(0..4));
    assert_eq!(device.by_ref().take(3).collect::<Vec<_>>(), [0.0; 3]);
    assert!(stream.samples.lock().unwrap().is_empty());
    assert_eq!(stream.late.load(Ordering::Relaxed), 2, "frames 2 and 3 are still owed");
    // The rest comes: the fifth frame is the next given, as the fifth asked for.
    stream.samples.lock().unwrap().extend(sound(4..12));
    assert_eq!(
        device.by_ref().take(4).collect::<Vec<_>>(),
        sound(8..12).collect::<Vec<_>>()
    );
    assert_eq!(stream.late.load(Ordering::Relaxed), 0);
}

/// The sound is over once the decoder is done and what it left is all late: the frames owed for silence are dropped
/// and nothing more is given, so the movie's end does not wait on them.
#[test]
fn sound_ends_when_what_is_left_is_all_late() {
    use bevy::audio::Decodable;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    let stream = Arc::new(stream::Stream::new(1000, 1, true));
    let mut device = MovieSound(stream.clone()).decoder();
    assert_eq!(device.by_ref().take(4).collect::<Vec<_>>(), [0.0; 4]);
    stream.samples.lock().unwrap().extend(sound(0..3));
    stream.done.store(true, Ordering::Relaxed);
    assert_eq!(device.next(), None);
    assert!(stream.samples.lock().unwrap().is_empty());
}

/// A jump to a key frame (`BinkGoto` at 0x0046874A) moves the sound with the picture. The queue's head is as far
/// behind the clock as silence was given for, so the jump drops that as well as the sound between the clock and the
/// key frame, owes nothing after, and keeps the sound decoded after from before the key frame out of the queue.
#[test]
fn a_jump_drops_the_sound_before_the_key_frame_and_what_was_owed() {
    use bevy::audio::Decodable;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    let stream = Arc::new(stream::Stream::new(1000, 1, true));
    let mut device = MovieSound(stream.clone()).decoder();
    // Two frames of silence, then the sound from the place the silence began at.
    assert_eq!(device.by_ref().take(2).collect::<Vec<_>>(), [0.0; 2]);
    stream.samples.lock().unwrap().extend(sound(0..600));
    // Half a second on at 1000 frames a second is 500 frames, and the 2 owed.
    stream.jump(1.0, 1.5);
    assert_eq!(stream.late.load(Ordering::Relaxed), 0);
    assert_eq!(*stream.skip_to.lock().unwrap(), 1.5);
    assert_eq!(device.next(), sound(502..503).next());
}

/// An output lost or found again starts the sound at the movie's clock: nothing stays queued, nothing is owed for the
/// silence given before, and the time decoded sound is kept from never goes back.
#[test]
fn the_sound_starts_again_at_the_clock_with_nothing_queued_or_owed() {
    use bevy::audio::Decodable;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    let stream = Arc::new(stream::Stream::new(1000, 1, true));
    let mut device = MovieSound(stream.clone()).decoder();
    assert_eq!(device.by_ref().take(3).collect::<Vec<_>>(), [0.0; 3]);
    stream.samples.lock().unwrap().extend(sound(0..8));
    stream.restart_at(2.0);
    assert!(stream.samples.lock().unwrap().is_empty());
    assert_eq!(stream.late.load(Ordering::Relaxed), 0);
    assert_eq!(*stream.skip_to.lock().unwrap(), 2.0);
    stream.restart_at(1.0);
    assert_eq!(
        *stream.skip_to.lock().unwrap(),
        2.0,
        "a key frame's jump past the clock stays"
    );
    // What is decoded next is played from its first sample: none of it is dropped for the old silence.
    stream.samples.lock().unwrap().extend(sound(20..24));
    assert_eq!(device.next(), sound(20..21).next());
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
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, mpsc};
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

    let stream = Arc::new(stream::Stream::new(44100, 2, false));
    stream.samples.lock().unwrap().extend([0.5f32; 500]);
    stream.done.store(true, Ordering::Relaxed);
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
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, mpsc};

    let mut app = present_app();
    let image = blank_test_image(&mut app);
    let node = app.world_mut().spawn(Node::default()).id();
    let picture = app.world_mut().spawn(Node::default()).id();
    let (tx, rx) = mpsc::sync_channel::<stream::Frame>(4);
    // Decoder hits EOF without emitting any video frame.
    drop(tx);

    let stream = Arc::new(stream::Stream::new(44100, 2, true));
    stream.samples.lock().unwrap().extend([0.1f32; 64]);
    stream.done.store(true, Ordering::Relaxed);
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
