use crate::conversation::cutscene::tests_support::{
    IDENTITY_TURN, acting, action_of, base, blank_action, blank_actor, blank_cut, blank_fog, blank_kind, blank_line,
    blank_shake, cut_of, fog_cut, play, play_line, snap_to_walkmesh, timed, unturned,
};
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::prelude::*;
use paragon_formats::cutscene::Cutscene;
use paragon_formats::cutscene::{Action, Actor, Curve, Fog, Kind, LinkToActor, Shake, SpeakLine};
use paragon_formats::plot::LocalisedString;

use super::super::*;

/// The conversation's camera offset (0x007D8816..0x007D8904): the active camera actor of a line's cut is turned by
/// the offset the cut began with, fading over 3 s, and a shake of kind 1 adds to it only from category 50.
#[test]
fn a_line_cuts_camera_is_turned_by_the_offset_it_began_with() {
    let shake = |category: u8| Action {
        stop: 10.0,
        category,
        curves: vec![base(1.0), base(1.0), base(1.0)],
        ..blank_action(Kind::Shake(Shake {
            kind: 1,
            seed: 1,
            frequency: 10.0,
            ..blank_shake()
        }))
    };
    let cut = |actions: Vec<Action>| {
        cut_of(
            10.0,
            vec![Actor {
                id: 5,
                actions: [
                    timed(Kind::MakeActiveCamera { camera: Some(5) }, 0.0, 10.0),
                    timed(blank_kind(ORIENTATION), 0.0, 10.0),
                ]
                .into_iter()
                .chain(actions)
                .collect(),
                origin_orientation: IDENTITY_TURN,
                ..blank_actor()
            }],
        )
    };
    let start = |actions: Vec<Action>| {
        let mut playing = play_line(cut(actions));
        playing.incoming = Vec3::new(30.0, 0.0, 0.0);
        playing.offset = playing.incoming;
        playing
    };
    // 1.5 s in: half of it, a yaw of 15 degrees, and the conversation's offset is that.
    let mut playing = start(Vec::new());
    playing.run_to(1.5);
    assert!((playing.offset - Vec3::new(15.0, 0.0, 0.0)).length() < 1e-4);
    let turned = playing.actors[0].orientation.glam().expect("turned");
    assert!(turned.dot(Quat::from_rotation_z(15.0f32.to_radians())).abs() > 0.9999);
    // Past 3 s: none.
    playing.run_to(4.0);
    assert_eq!(playing.offset, Vec3::ZERO);
    // A shake below category 50 is wiped by the crossing in its own step; from 50 it stays.
    let mut early = start(vec![shake(0)]);
    early.run_to(4.0);
    assert_eq!(early.offset, Vec3::ZERO);
    let mut late = start(vec![shake(60)]);
    late.run_to(4.0);
    assert_ne!(late.offset, Vec3::ZERO);
    // A script's cut has no conversation: nothing happens.
    let mut script = play(cut(Vec::new()));
    script.incoming = Vec3::new(30.0, 0.0, 0.0);
    script.run_to(1.5);
    assert_eq!(script.offset, Vec3::ZERO);
}

/// A shake (0x007D0ED0) turns or moves the actor on top of the pose, only while live, never past its stop.
#[test]
fn a_shake_moves_an_actor_by_its_noise_while_it_lasts() {
    let noise = |kind: u8| Shake {
        kind,
        seed: 7,
        frequency: 10.0,
        ..blank_shake()
    };
    let action = Action {
        start: 0.0,
        stop: 1.0,
        curves: vec![base(1.0), base(0.0), base(0.5)],
        ..blank_action(Kind::Shake(noise(2)))
    };
    let table =
        crate::conversation::shake::tables(&action, &mut paragon_core::random::Randoms::default()).swap_remove(0);
    let stage = (Vec3::ZERO, Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
    let track = |kind_type: u8, x: f32| Action {
        stop: 10.0,
        curves: vec![base(x), base(0.0), base(0.0)],
        ..action_of(kind_type)
    };
    let run = |shake: Action, at: f32| {
        let cut = cut_of(
            10.0,
            vec![unturned(vec![track(POSITION, 10.0), track(ORIENTATION, 0.0), shake])],
        );
        let mut playing = Playing::new("t".into(), cut, stage, None);
        playing.run_to(at);
        (
            playing.actors[0].position.glam().unwrap(),
            playing.actors[0].orientation.glam().unwrap(),
        )
    };
    // At 0.25 s: the sample 25, moved in the stage's frame (the track puts it at (0, 10, 0); x of the noise goes
    // along +y).
    let (p, _) = run(action.clone(), 0.25);
    assert!(p.x.abs() < 1e-4 && (p.y - 10.0 - table[25]).abs() < 1e-4, "{p:?}");
    // Past its stop it does nothing but the track.
    let (p, _) = run(action.clone(), 1.5);
    assert!((p - Vec3::new(0.0, 10.0, 0.0)).length() < 1e-4);
    // A turn multiplies the orientation.
    let turn = Action {
        kind: Kind::Shake(noise(1)),
        ..action
    };
    let (_, o) = run(turn, 0.5);
    assert!(o.dot(stage.1).abs() < 0.99999, "{o:?}");
}

/// SnapToWalkmesh puts the actor on the ground; a fog is the player's while its flag is set.
#[test]
fn a_snap_takes_the_grounds_height_and_a_fog_follows_its_flag() {
    assert_eq!(
        snap_to_walkmesh(Vec3::new(1.0, 2.0, 9.0), |at, _| Some(at[0] + at[1])),
        Some(Vec3::new(1.0, 2.0, 3.0))
    );
    // The far ray is tried only where the near one met nothing, and no hit leaves the place.
    let far = |at: [f32; 3], range: f32| (range > 1000.0).then_some(at[2] - 100.0);
    assert_eq!(
        snap_to_walkmesh(Vec3::new(1.0, 2.0, 9.0), far),
        Some(Vec3::new(1.0, 2.0, -91.0))
    );
    assert_eq!(snap_to_walkmesh(Vec3::ZERO, |_, _| None), None);
    let fog = |enabled| {
        timed(
            Kind::SetFog(Fog {
                enabled,
                intensity: 0.5,
                ..blank_fog()
            }),
            0.0,
            10.0,
        )
    };
    let cut = |action| cut_of(10.0, vec![acting(vec![action])]);
    let mut on = play(cut(fog(true)));
    on.run_to(1.0);
    assert_eq!(on.fog().map(|f| f.intensity), Some(0.5));
    let mut off = play(cut(fog(false)));
    off.run_to(1.0);
    assert!(off.fog().is_none());
}

/// A seek's `ResetActions` (0x007D0B20) calls each action's slot +0xC, not `ActionSetFog::Reset` (slot +0x8,
/// 0x007CD3F0): a skip to a marker leaves the SetFog's fog on the override.
#[test]
fn a_seek_does_not_clear_the_set_fog() {
    let mut playing = play(fog_cut());
    playing.run_to(1.0);
    assert!(playing.fog().is_some());
    assert!(
        playing
            .player
            .seek_to_next_skip_marker(&mut paragon_core::world::World::default()),
        "the marker at 5 s is ahead"
    );
    let sought = (0..3).any(|_| playing.step(0.1));
    assert!(sought, "an update goes to the marker");
    assert!(playing.player.time() >= 5.0);
    assert_eq!(playing.fog().map(|f| f.intensity), Some(0.5));
}

/// A cut of two movie actions (the first until 8 s, the second from 9 s) and a skip marker at 5 s.
fn movie_cut() -> Cutscene {
    let movie = |start, stop| {
        timed(
            Kind::PlayMovie {
                movie: "cin_test".into(),
            },
            start,
            stop,
        )
    };
    cut_of(
        10.0,
        vec![acting(vec![
            movie(1.0, 8.0),
            timed(blank_kind(SKIP_MARKER), 5.0, 0.0),
            movie(9.0, 10.0),
        ])],
    )
}

fn stop_on_movie() -> paragon_core::gui::sound::SoundRequest {
    paragon_core::gui::sound::SoundRequest::Stop {
        event: paragon_core::audio::ducking::ON_MOVIE.into(),
    }
}

/// A seek's `ResetActions` (0x007D0B20, CALLs at 0x007E4354 and 0x007E4365 in the player's state 3) calls each
/// action's slot +0xC, a movie's `ActionPlayMovie::Stop` (0x007CE880): the movie player and the OnMovie ducking are
/// stopped once for each movie action, started or not, and the started byte cleared; the movie the seek landed
/// inside is not begun again (its start window is passed).
#[test]
fn a_seek_to_a_marker_stops_the_cuts_movies() {
    let mut playing = play(movie_cut());
    playing.started.insert((0, 0));
    assert!(
        playing
            .player
            .seek_to_next_skip_marker(&mut paragon_core::world::World::default()),
        "the marker at 5 s is ahead"
    );
    let sought = (0..3).any(|_| playing.step(0.1));
    assert!(sought, "an update goes to the marker");
    assert_eq!(playing.movie_stops, [stop_on_movie(), stop_on_movie()]);
    assert!(!playing.started.contains(&(0, 0)));
    assert!(playing.movie_requests.is_empty(), "not started again at the marker");
}

/// The teardown's `Actor::Reset` (0x007D8920) runs `ActionPlayMovie::Reset` (0x007CE920) and so its Stop
/// (0x007CE880) on every movie action, whether its movie started or not: one ducking stop for each, their started
/// bytes cleared.
#[test]
fn every_movie_action_is_stopped_started_or_not() {
    let mut playing = play(movie_cut());
    playing.started.insert((0, 0));
    playing.stop_movies();
    assert_eq!(playing.movie_stops, [stop_on_movie(), stop_on_movie()]);
    assert!(playing.started.is_empty());
}

/// ShowLine's length for the line's timer (0x0068E250) and IsFinished (0x007CD290) for a line's cut.
#[test]
fn a_line_cuts_timer_and_finish() {
    let cut = |play_until_vo_completes| Cutscene {
        run_time: 5.0,
        play_until_vo_completes,
        ..blank_cut()
    };
    let mut waits = play_line(cut(true));
    assert!((waits.line_length() - 5.0).abs() < 1e-6);
    assert!(!waits.player.skipped_to_end());
    assert!(!paragon_core::conversation::line_rules::continue_waits_for_click(
        waits.no_voice,
        Some(waits.cut.play_until_vo_completes),
    ));
    // PlayUntilVo with a NoVOIngame line: 1.0, and "(Continue.)" waits without marking the player skipped.
    waits.no_voice = true;
    assert!((waits.line_length() - 1.0).abs() < 1e-6);
    assert!(!waits.player.skipped_to_end());
    assert!(paragon_core::conversation::line_rules::continue_waits_for_click(
        waits.no_voice,
        Some(waits.cut.play_until_vo_completes),
    ));
    // Not waiting on its voice: the run time, whatever the line.
    let mut runs_on = play_line(cut(false));
    runs_on.no_voice = true;
    assert!((runs_on.line_length() - 5.0).abs() < 1e-6);
    assert!(!runs_on.player.skipped_to_end());
    assert!(!paragon_core::conversation::line_rules::continue_waits_for_click(
        runs_on.no_voice,
        Some(runs_on.cut.play_until_vo_completes),
    ));
    // Finished: ended, and a PlayUntilVo cut also with no line speaking.
    assert!(!waits.finished(false));
    for _ in 0..3 {
        waits.step(5.0);
        runs_on.step(5.0);
    }
    assert!(waits.finished(false));
    assert!(!waits.finished(true));
    assert!(runs_on.finished(true));
}

/// A cut of one actor with a spoken line for each start and text of `lines`, each a second long.
fn cut_of_lines(lines: &[(f32, u32)]) -> Playing {
    let actions = lines
        .iter()
        .map(|&(start, text)| {
            timed(
                Kind::SpeakLine(SpeakLine {
                    text: Some(LocalisedString {
                        strref: text,
                        text: String::new(),
                    }),
                    ..blank_line()
                }),
                start,
                start + 1.0,
            )
        })
        .collect();
    let actor = Actor {
        id: 1,
        actions,
        ..blank_actor()
    };
    play(cut_of(0.0, vec![actor]))
}

/// `ActionSpeakLine::Update` (0x007CF840): a line's first run hands its text on as the step reaches it, and a line
/// whose first run the steps passed over hands nothing; a line with no string reference hands the empty text.
#[test]
fn a_lines_first_run_hands_its_text_on() {
    let mut playing = cut_of_lines(&[(1.0, 7), (5.0, 8), (9.0, u32::MAX)]);
    let texts = |p: &mut Playing| p.line_starts.drain(..).map(|l| l.text).collect::<Vec<_>>();
    playing.start_actions(true, 0.9, 1.0);
    assert_eq!(texts(&mut playing), [Some(7)]);
    playing.start_actions(true, 5.4, 5.5);
    assert!(texts(&mut playing).is_empty(), "the second line's window is past");
    playing.start_actions(true, 8.9, 9.0);
    assert_eq!(texts(&mut playing), [None]);
}

/// ActionDrawWeapon (0x007D1210): each live update asks for the hands' weapons drawn or sheathed, and the last
/// stands.
#[test]
fn a_draw_weapon_action_holds_its_hands_until_the_next() {
    let draw = |start: f32, stop: f32, main: bool, off: bool| timed(Kind::DrawWeapon { main, off }, start, stop);
    let mut playing = play(cut_of(
        10.0,
        vec![acting(vec![draw(1.0, 2.0, true, false), draw(5.0, 6.0, false, false)])],
    ));
    for (t, weapons) in [
        (0.5, None),
        (1.5, Some((true, false))),
        (4.0, Some((true, false))),
        (5.5, Some((false, false))),
    ] {
        playing.run_to(t);
        assert_eq!(playing.actors[0].weapons, weapons, "at {t}");
    }
}

/// ActionLinkToActor holds its link on the steps before its length and lets go at it (0x007D3CF0, detach
/// 0x007D4015).
#[test]
fn a_link_holds_until_its_length() {
    let link = timed(
        Kind::LinkToActor(LinkToActor {
            target: 7,
            node: 4,
            target_is_crust: true,
            use_offset: false,
        }),
        1.0,
        3.0,
    );
    let mut playing = play(cut_of(10.0, vec![unturned(vec![link])]));
    for (t, linked) in [(0.5, false), (1.5, true), (2.9, true), (3.5, false)] {
        playing.run_to(t);
        let link = playing.actors[0].link;
        assert_eq!(link.is_some(), linked, "at {t}");
        if let Some(l) = link {
            assert_eq!((l.target, l.node, l.crust, l.offset), (7, 4, true, None));
        }
    }
}

#[test]
fn auto_adjust_height_lifts_a_track_once_and_climbs_without_one() {
    let action = |kind_type: u8, curves: Vec<Curve>| Action {
        stop: 100.0,
        curves,
        ..action_of(kind_type)
    };
    let mut playing = play(cut_of(
        100.0,
        vec![
            unturned(vec![
                action(POSITION, vec![base(0.0), base(0.0), base(2.0)]),
                action(AUTO_ADJUST_HEIGHT, vec![]),
            ]),
            acting(vec![action(AUTO_ADJUST_HEIGHT, vec![])]),
        ],
    ));
    playing.auto_lift = Some(-0.15);
    playing.actors[1].position = Some(Vec3::Z).core();
    for _ in 0..2 {
        playing.run_to(0.0);
    }
    assert!((playing.actors[0].position.glam().unwrap().z - 1.85).abs() < 1e-5);
    assert!((playing.actors[1].position.glam().unwrap().z - 0.7).abs() < 1e-5);
}

/// `ActionAutoAdjustHeight::Update` (0x007D1280): an actor no track or place has set yet is lifted from where it
/// stands (`GetStageLocalPosition`, the CALL at 0x007D1294): a bound creature from where it was bound, one with
/// nothing bound from its origin on the stage.
#[test]
fn action_auto_adjust_height_update_0x007d1280_lifts_an_unplaced_actor_from_where_it_stands() {
    /// Fixture: the lift (the leader's height less 1.75).
    const LIFT: f32 = 0.5;
    /// Fixture: where the creature stood when bound.
    const BOUND: Vec3 = Vec3::new(3.0, 4.0, 5.0);
    /// Fixture: the second actor's origin on the stage.
    const ORIGIN: [f32; 3] = [1.0, 2.0, 0.0];
    /// Fixture: the cut's run time, the actions' stop.
    const RUN: f32 = 100.0;
    let action = || timed(blank_kind(AUTO_ADJUST_HEIGHT), 0.0, RUN);
    let mut playing = play(cut_of(
        RUN,
        vec![
            acting(vec![action()]),
            Actor {
                actions: vec![action()],
                origin_position: ORIGIN,
                origin_orientation: IDENTITY_TURN,
                ..blank_actor()
            },
        ],
    ));
    playing.auto_lift = Some(LIFT);
    playing.actors[0].bound_at = Some(Transform::from_translation(BOUND));
    playing.run_to(0.0);
    assert_eq!(playing.actors[0].position.glam(), Some(BOUND + Vec3::Z * LIFT));
    assert_eq!(
        playing.actors[1].position.glam(),
        Some(Vec3::from_array(ORIGIN) + Vec3::Z * LIFT)
    );
}

/// `ActionAnimateFace::Update` (0x007CE9A0): the face is asked for only at a run in its first-run window
/// (0x007CE9B3 to 0x007CE9DA) and is not marked begun (+0x60) by the asking: the drive marks it once the face plays
/// (0x007CEA3E), so one that cannot play is asked again while the window holds, and a face first run late is never
/// asked for.
#[test]
fn action_animate_face_update_0x007ce9a0_asks_for_the_face_in_its_first_run_window() {
    /// Fixture: the line the face is named for.
    const LINE: u32 = 5;
    /// Fixture: a time well past the action's start.
    const LATE: f32 = 0.5;
    /// Fixture: the time of the run before `LATE`.
    const BEFORE_LATE: f32 = 0.4;
    /// Fixture: the cut's run time, the action's stop.
    const RUN: f32 = 10.0;
    let mut playing = play(cut_of(
        RUN,
        vec![acting(vec![timed(
            Kind::AnimateFace(paragon_formats::cutscene::AnimateFace {
                text: Some(LocalisedString {
                    strref: LINE,
                    text: String::new(),
                }),
                face_level: 0,
            }),
            0.0,
            RUN,
        )])],
    ));
    playing.start_actions(true, 0.0, 0.0);
    assert_eq!(playing.face_requests, [(0, 0)]);
    assert!(!playing.started.contains(&(0, 0)), "not begun by the asking");
    playing.start_actions(true, 0.0, 0.0);
    assert_eq!(playing.face_requests, [(0, 0)], "asked again while the window holds");
    playing.start_actions(true, BEFORE_LATE, LATE);
    assert!(
        playing.face_requests.is_empty(),
        "a run outside the window asks for nothing"
    );
}

/// A script cut with no marker skipped early (Skip 0x007CD0F0 at 0x00691E3F, the time shown short of the run time)
/// leaves its skipped byte (+0x119) clear, so the release's face stop stops a voice still playing (0x007D992A); the
/// +0x1B4 the skip set still cancels the fade.
#[test]
fn a_script_cut_skipped_early_leaves_its_skipped_byte_clear() {
    let mut playing = play(cut_of(10.0, vec![]));
    assert!(!playing.player.played_through(), "Start clears +0x119 (0x007CD0E1)");
    let mut world = paragon_core::world::World::default();
    assert_eq!(
        paragon_core::conversation::cutscene::cutscene_mode::CutsceneMode::skip(&mut playing.player, &mut world),
        paragon_core::conversation::cutscene::cutscene_mode::CutsceneSkip::ToEnd
    );
    assert!(playing.player.is_over() && !playing.player.played_through());
    let stop = paragon_core::conversation::cutscene::actions::action_animate_face_destructor(
        playing.player.played_through(),
        playing.player.skipped_to_end(),
    );
    assert!(stop.stop_voice && stop.cancel_fade);
}

/// A script cut run to its end is skipped by its Update (+0x18 set, +0x110 clear: 0x007E441C), where the time shown
/// is the last frame's: its skipped byte set where that time has reached the run time, so a face's voice plays on.
#[test]
fn a_script_cut_run_to_its_end_is_skipped_by_its_update() {
    let mut playing = play(cut_of(1.0, vec![]));
    for _ in 0..10 {
        playing.step(0.5);
    }
    assert!(playing.player.is_over());
    assert!(
        playing.player.played_through(),
        "30 frames a second: the last frame is at the run time"
    );
    assert!(
        !paragon_core::conversation::cutscene::actions::action_animate_face_destructor(
            playing.player.played_through(),
            false
        )
        .stop_voice
    );
}

/// A line's cut is held at its end (+0x110): its Update never skips it (0x007E4418), so +0x119 stays as Start left
/// it, clear, and the release's face stop stops a voice still playing.
#[test]
fn a_line_cut_run_to_its_end_leaves_its_skipped_byte_clear() {
    let mut playing = play_line(cut_of(1.0, vec![]));
    for _ in 0..10 {
        playing.step(0.5);
    }
    assert!(playing.player.clock().has_ended() && !playing.player.played_through());
}

/// A jump to a skip marker stops the cut's voice inside the player's update (`CutscenePlayer::Update` 0x007E3D30 runs
/// `Actor::StopActions` 0x007D0B20 at 0x007E4354 before it steps), once.
#[test]
fn a_jump_stops_the_cut_voice_inside_the_player_update() {
    let mut playing = play(movie_cut());
    let mut world = paragon_core::world::World::default();
    world.ecs_mut().init_resource::<Messages<crate::audio::Hush>>();
    assert!(playing.player.seek_to_next_skip_marker(&mut world));
    for _ in 0..3 {
        playing.update(0.1, &mut world);
    }
    assert_eq!(world.ecs().resource::<Messages<crate::audio::Hush>>().len(), 1);
}

/// `ActionSpeakLine` (0x007DC0D0) and `ActionAnimateFace` (0x007DD1B0) both read field 5564 (`faHeadMove`) as a
/// three-level facial layer (0 = face, 1 = face + head, 2 = mouthBase), never truncated to a boolean.
#[test]
fn face_level_preserves_mouth_base_layer_for_speak_and_animate_face() {
    use paragon_formats::cutscene::AnimateFace;
    for level in [0_u8, 1, 2] {
        let speak = timed(
            Kind::SpeakLine(SpeakLine {
                text: Some(LocalisedString {
                    strref: 10,
                    text: String::new(),
                }),
                face_level: level,
                ..blank_line()
            }),
            0.0,
            1.0,
        );
        let animate = timed(
            Kind::AnimateFace(AnimateFace {
                text: Some(LocalisedString {
                    strref: 10,
                    text: String::new(),
                }),
                face_level: level,
            }),
            0.0,
            1.0,
        );
        assert_eq!(playing::face_level(&speak), i32::from(level));
        assert_eq!(playing::face_level(&animate), i32::from(level));
        let mut playing = play(cut_of(2.0, vec![acting(vec![speak])]));
        playing.start_actions(true, 0.0, 0.0);
        assert_eq!(playing.line_starts.len(), 1);
        assert_eq!(playing.line_starts[0].face_level, i32::from(level));
    }
}
