//! The cutscene's contract (the area's page, part 5): one test per property a script, a player or a save can observe, at
//! core's boundary. Each is marked exact (an integer, a threshold, an order) or to a tolerance (a continuous value).

use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::actor_list::step_times;
use crate::conversation::cutscene::cutscene_mode::CutsceneMode;
use crate::conversation::cutscene::cutscene_mode::CutsceneSkip;
use crate::conversation::cutscene::cutscene_player::BindRecord;
use crate::conversation::cutscene::cutscene_player::CutHeader;
use crate::conversation::cutscene::cutscene_player::CutscenePlayer;
use crate::conversation::cutscene::cutscene_player::EndPlace;
use crate::conversation::cutscene::cutscene_player::Holder;
use crate::conversation::cutscene::cutscene_player::PlayerUpdate;
use crate::conversation::cutscene::cutscene_player::loads;
use crate::conversation::cutscene::player::Henchmen;
use crate::conversation::cutscene::player::Paired;
use crate::conversation::cutscene::player::bind_object_id_to_actor_by_tag;
use crate::conversation::cutscene::player::bound_object;
use crate::conversation::cutscene::player::get_camera_view;
use crate::conversation::cutscene::player::starts;
use crate::conversation::cutscene::step;
use crate::conversation::cutscene::tests_support::near;
use crate::conversation::cutscene::tests_support::near_turn;
use crate::game_modes::game_mode_controller::FrameHost;
use crate::game_modes::game_mode_controller::NoHost;
use crate::gui::GameMode;
use crate::math::Quat;
use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::ObjectType;
use std::collections::HashSet;

/// Fixture: the frames a second of the contract's cuts.
const FPS: u32 = 30;
/// Fixture: an unturned stage at the origin.
const NO_STAGE: (Vec3, Quat) = (Vec3::ZERO, Quat::IDENTITY);

fn cut(holder: Holder, run_time: f32, markers: Vec<f32>) -> CutscenePlayer {
    let header = CutHeader {
        fps: FPS,
        run_time,
        end_script: "cut_end".into(),
        ..Default::default()
    };
    let mut player = CutscenePlayer::new("cut".into(), header, holder, NO_STAGE, markers);
    player.start();
    player
}

/// A world in explore, its events taken, with an area.
fn exploring() -> (World, u32) {
    let mut w = World::default();
    let module = w.module();
    let area = w.add(ObjectType::Area, "area", "area", module, Vec3::ZERO);
    w.ask_and_take(GameMode::Explore, true);
    while w.next_given_to().is_some() {}
    (w, area)
}

/// A script's cut loaded and its mode entered by the controller's update.
fn in_cutscene() -> World {
    let (mut w, _) = exploring();
    w.load_cutscene("cut".into(), Vec::new());
    w.update_game_mode(&mut NoHost);
    w
}

/// Property 1, loading (0x007E26E0, 0x007E1910, 0x00692150; exact): a cut that is missing, not a GFF V4.0 file, or requires an
/// area when none is current loads no player, so nothing is filed; one that loads files mode 5 with the cut as its data,
/// and the mode plays it with no further command.
#[test]
fn a_cut_that_does_not_load_changes_nothing_and_one_that_loads_enters_mode_5() {
    let mut good = b"GFF V4.0".to_vec();
    good.resize(0x40, 0);
    let mut bad = b"GFF V4.1".to_vec();
    bad.resize(0x40, 0);
    assert!(!loads(None, || false, true));
    assert!(!loads(Some(bad.as_slice()), || false, true));
    assert!(!loads(Some(good.as_slice()), || true, false));
    assert!(loads(Some(good.as_slice()), || true, true));

    let (mut w, _) = exploring();
    w.load_cutscene("cut".into(), vec![("ACTOR".into(), 7)]);
    assert_eq!(
        w.game_mode_controller().mode(),
        GameMode::Explore,
        "filed, taken at the update"
    );
    w.update_game_mode(&mut NoHost);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Cutscene);
    let request = w
        .conversation_state_mut()
        .cutscene_mode
        .take_request()
        .expect("the cut handed to the mode");
    assert_eq!(
        (request.name.as_str(), request.pairs.as_slice()),
        ("cut", &[("ACTOR".to_owned(), 7)][..])
    );
}

/// Property 2, the clock (0x007E3D30, 0x007E1B27; exact): the cut shows time 0 for its first two updates and from the third
/// `ftol((dt3 + ...) * fps + 0.5) / fps`; it ends at frame `ftol(fps * run time)`, where a script's cut answers over in the
/// same update and a line's holds and runs on. The seconds are the ones handed in: the world held or paused does not stop
/// them (the mode hands the frame clock's, 0x00692C60).
#[test]
fn the_clock_shows_the_nearest_frame_of_the_seconds_from_the_third_update() {
    let (mut w, _) = exploring();
    w.set_held(true);
    let mut script = cut(Holder::Script, 0.5, Vec::new());
    let mut line = cut(
        Holder::Line {
            stage_at_speaker: false,
        },
        0.5,
        Vec::new(),
    );
    for p in [&mut script, &mut line] {
        p.update(0.05, &mut w);
        p.update(0.05, &mut w);
        assert_eq!(p.time(), 0.0, "the first two updates show 0");
        p.update(0.04, &mut w);
        assert_eq!(p.time(), 1.0 / 30.0, "ftol(0.04 * 30 + 0.5) = 1");
        p.update(0.07, &mut w);
        assert_eq!(p.time(), 3.0 / 30.0, "ftol(0.11 * 30 + 0.5) = 3");
    }
    assert!(
        matches!(script.update(0.4, &mut w), PlayerUpdate::Step { over: true, .. }),
        "frame 15: over at once"
    );
    assert_eq!(script.time(), 0.5);
    assert!(matches!(
        line.update(0.4, &mut w),
        PlayerUpdate::Step { over: false, .. }
    ));
    line.update(0.5, &mut w);
    assert!(
        line.time() > 0.5 && line.clock().has_ended(),
        "a line's cut holds and its time runs on"
    );
}

/// A host whose curve 0 reads the cut's time and whose other curves read 0: no files, no ground.
struct Timed;

impl step::Host for Timed {
    fn value(&self, _: usize, _: usize, curve: usize, time: f32) -> f32 {
        if curve == 0 { time } else { 0.0 }
    }
    fn travel_at(&self, _: usize, _: usize, _: f32) -> (Option<Vec3>, Option<Quat>) {
        (None, None)
    }
    fn travel_last_keys(&self, _: usize, _: usize) -> (Option<Vec3>, Option<Quat>) {
        (None, None)
    }
    fn shake_tables(&self, _: usize, _: usize) -> Vec<Vec<f32>> {
        Vec::new()
    }
    fn trace_ground_height(&self, _: Vec3, _: f32) -> Option<f32> {
        None
    }
    fn has_stage_file(&self) -> bool {
        false
    }
    fn stage_place(&self, _: &str) -> Option<(Vec3, Quat)> {
        None
    }
    fn stage_camera(&self, _: usize, _: usize) -> Option<step::JumpPose> {
        None
    }
    fn clip_is_overlay(&self, _: usize, _: usize) -> bool {
        false
    }
}

fn action(kind: ActionKind, start: f32, stop: f32) -> step::Action {
    step::Action {
        kind_type: kind as u8,
        start,
        stop,
        text: u32::MAX,
        actor: -1,
        ..Default::default()
    }
}

fn actor(id: u32, origin: (Vec3, Quat), actions: Vec<step::Action>) -> step::Actor {
    step::Actor {
        id,
        origin_position: origin.0,
        origin_orientation: origin.1,
        pose: None,
        previous_pose: None,
        camera_target: None,
        actions,
    }
}

/// A step from `before` to `t` over `actors` (each actor in list order at each of the step's times), on `stage`.
fn step_over(
    actors: &[step::Actor],
    stage: (Vec3, Quat),
    before: f32,
    t: f32,
    states: &mut [step::ActorState],
    player: &mut step::PlayerState,
) {
    let n = actors.len();
    let (look, mapped, clips, bound) = (vec![false; n], vec![false; n], vec![None; n], vec![None; n]);
    let ctx = step::Ctx {
        actors,
        stage,
        henchman: None,
        auto_lift: 0.0,
        conversation: false,
        incoming: Vec3::ZERO,
        fps: FPS as f32,
        grid: None,
        light_occlusion: false,
        has_look_at: &look,
        mapped: &mapped,
        transition_clip: &clips,
        bound_at: &bound,
        host: &Timed,
    };
    let intervals = actors.iter().flat_map(|a| &a.actions).map(|x| (x.start, x.stop));
    for time in step_times(intervals, [], before, t) {
        for a in 0..n {
            let positions: Vec<Option<Vec3>> = states.iter().map(|s| s.position).collect();
            step::advance(&ctx, a, time, true, &positions, &mut states[a], player);
        }
    }
}

/// Property 3, every time is visited (0x007DD4C0, 0x007DA1E0; exact): each start and stop inside a step is stepped at, in time order,
/// so an action whose start equals its stop runs once, and what a stopped track last set stays: its value at its stop.
#[test]
fn a_step_visits_every_start_and_stop_inside_it() {
    let actors = [
        actor(1, NO_STAGE, vec![action(ActionKind::MoveSpline, 0.0, 0.55)]),
        actor(
            2,
            NO_STAGE,
            vec![{
                let mut cut = action(ActionKind::MakeActiveCamera, 0.5, 0.5);
                cut.actor = 2;
                cut
            }],
        ),
    ];
    assert_eq!(step_times([(0.0, 0.55), (0.5, 0.5)], [], 0.4, 0.6), [0.5, 0.55, 0.6]);
    let mut states = vec![step::ActorState::default(); 2];
    let mut player = step::PlayerState::default();
    step_over(&actors, NO_STAGE, 0.4, 0.6, &mut states, &mut player);
    assert_eq!(player.camera_id, Some(2), "the cut at 0.5, inside the step, ran");
    let x = states[0].position.expect("placed").x;
    assert!((x - 0.55).abs() < 1e-6, "the track last set at its stop: {x}");
}

/// Property 4, placement (0x007D32F0, 0x007D3460, 0x007D0660; to a tolerance): a place track puts its actor at
/// `S.p + R(S.q) * (O.p + R(O.q) * c)` and a turn track turns it `S.q * O.q * YawPitchRoll(a)`.
#[test]
fn a_track_places_its_actor_through_its_origin_and_the_stage() {
    let quarter = Quat::from_axis_angle(Vec3::Z, std::f32::consts::FRAC_PI_2);
    let stage = (Vec3::new(10.0, 20.0, 1.0), quarter);
    let origin = (Vec3::new(1.0, 0.0, 0.0), quarter);
    let actors = [actor(
        1,
        origin,
        vec![
            action(ActionKind::MoveSpline, 0.0, 5.0),
            action(ActionKind::Rotate, 0.0, 5.0),
        ],
    )];
    let mut states = vec![step::ActorState::default()];
    step_over(&actors, stage, 2.0, 2.0, &mut states, &mut step::PlayerState::default());
    // c = (2, 0, 0): O.p + R(O.q) c = (1, 2, 0); turned by the stage a quarter about z: (-2, 1, 0).
    assert!(
        near(states[0].position.unwrap(), Vec3::new(8.0, 21.0, 1.0)),
        "{:?}",
        states[0].position
    );
    let turn = quarter * quarter * crate::conversation::cutscene::euler(2.0, 0.0, 0.0);
    assert!(near_turn(states[0].orientation.unwrap(), turn));
}

/// Property 5, the camera (0x007D11E0, 0x007D3500, 0x007CDC90; exact for the actor, to a tolerance for the field of view): after
/// `MakeActiveCamera` the view is that actor's place, turn and the field of view its `CameraFOV` gave, a hard cut; the rig
/// is given the field of view over the screen's aspect.
#[test]
fn the_view_is_the_active_camera_actors_with_its_field_of_view_over_the_aspect() {
    let mut camera = action(ActionKind::MakeActiveCamera, 0.0, 0.0);
    camera.actor = 2;
    let actors = [
        actor(1, NO_STAGE, vec![camera]),
        actor(
            2,
            NO_STAGE,
            vec![
                action(ActionKind::MoveSpline, 0.0, 5.0),
                action(ActionKind::CameraFov, 0.0, 5.0),
            ],
        ),
    ];
    let mut states = vec![step::ActorState::default(); 2];
    let mut player = step::PlayerState::default();
    step_over(&actors, NO_STAGE, 0.0, 1.5, &mut states, &mut player);
    assert_eq!(player.camera_id, Some(2));
    let eye = &states[1];
    assert!(
        near(eye.position.unwrap(), Vec3::new(1.5, 0.0, 0.0)),
        "the camera actor's place, no easing"
    );
    let (_, _, fov) = get_camera_view((eye.position.unwrap(), Quat::IDENTITY, eye.fov.unwrap()), 1.5);
    assert!((fov - 1.0).abs() < 1e-6, "{fov}");
}

/// Property 6, binding (0x007E3390, 0x007E30B0, 0x007E36B0; exact): LoadCutscene's pair binds the actor named by its tag, a creature
/// as its mapped object; anything but a creature or a placeable leaves the null model; a tag's object is bound to one
/// actor of the cut only.
#[test]
fn a_pair_binds_its_actor_and_an_object_is_bound_once() {
    let (mut w, area) = exploring();
    let creature = w.add(ObjectType::Creature, "guard", "guard", area, Vec3::ZERO);
    let item = w.add(ObjectType::Item, "cup", "cup", area, Vec3::ZERO);
    let mut paired = vec![Paired::default(); 2];
    assert!(bind_object_id_to_actor_by_tag(
        &w,
        &["first", "second"],
        "second",
        creature,
        &mut paired
    ));
    assert_eq!(paired[1].creature, Some(creature));
    assert!(bind_object_id_to_actor_by_tag(
        &w,
        &["first", "second"],
        "first",
        item,
        &mut paired
    ));
    assert!(
        paired[0].null_model && paired[0].object().is_none(),
        "an item leaves tools_null"
    );
    let owner = [("OWNER".to_owned(), creature)];
    let mut taken = Henchmen::default();
    assert_eq!(bound_object(&w, "OWNER", &owner, &mut taken), Some(creature));
    assert_eq!(bound_object(&w, "OWNER", &owner, &mut taken), None, "each object once");
}

/// Property 7, what is held (0x00692980, 0x005D5540, vtable 0x00B0E76C slots 10 and 12; exact): in mode 5 the world's clocks stand,
/// saving is off and no other mode's request is taken until the cut is over.
#[test]
fn mode_5_holds_the_world_turns_saving_off_and_takes_no_request() {
    let mut w = in_cutscene();
    assert!(w.world_held());
    assert!(!w.interface().saving_flag);
    w.set_game_mode(GameMode::Gui, false);
    w.update_game_mode(&mut NoHost);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Cutscene, "the screen waits");
    assert!(!w.takes_request_now(), "nor any other request");
}

/// Property 8, the end's placement (0x007E13CB..0x007E1553, 0x007E36B0; exact): a script's cut puts each creature back where it was
/// bound; a line's cut sends a creature still exactly where it was bound to its final place on the stage, leaves one a script
/// moved where it stands, and puts its staged leader back; a placeable always goes back.
#[test]
fn the_end_puts_each_bound_object_where_its_cut_says() {
    let (mut w, area) = exploring();
    let unmoved = w.add(ObjectType::Creature, "a", "a", area, Vec3::new(1.0, 0.0, 0.0));
    let moved = w.add(ObjectType::Creature, "b", "b", area, Vec3::new(2.0, 0.0, 0.0));
    let placeable = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(3.0, 0.0, 0.0));
    let record = |w: &World, cut: &CutscenePlayer, object: u32| {
        let o = w.place(object).unwrap();
        BindRecord {
            object,
            position: o.position,
            facing: o.facing(),
            final_position: Vec3::new(5.0, 5.0, 0.0),
            final_orientation: Quat::IDENTITY,
            put_back: cut.puts_back(unmoved, object),
        }
    };
    let script = cut(Holder::Script, 1.0, Vec::new());
    let line = cut(Holder::Line { stage_at_speaker: true }, 1.0, Vec::new());
    let records: Vec<_> = [unmoved, moved, placeable]
        .iter()
        .map(|&o| (record(&w, &script, o), record(&w, &line, o)))
        .collect();
    w.place_mut(moved).unwrap().position = Vec3::new(9.0, 9.0, 0.0);
    for (in_script, _) in &records {
        assert_eq!(script.end_place(&w, in_script), Some(EndPlace::Bound));
    }
    assert_eq!(
        line.end_place(&w, &records[0].1),
        Some(EndPlace::Bound),
        "the staged leader"
    );
    let other = BindRecord {
        put_back: false,
        ..records[0].1
    };
    assert_eq!(
        line.end_place(&w, &other),
        Some(EndPlace::Stage {
            position: Vec3::new(5.0, 5.0, 0.0),
            facing: 0.0
        })
    );
    assert_eq!(
        line.end_place(&w, &records[1].1),
        Some(EndPlace::Current),
        "moved by a script"
    );
    assert_eq!(line.end_place(&w, &records[2].1), Some(EndPlace::Bound), "a placeable");
}

/// The host's end of a script's cut, as the leave calls it: what it saw.
#[derive(Default)]
struct Ending {
    seen: Vec<(GameMode, bool)>,
}

impl FrameHost for Ending {
    fn end_cutscene(&mut self, world: &mut World) {
        self.seen
            .push((world.game_mode_controller().mode(), world.world_held()));
    }
}

/// Property 9, the end script (0x00692450; exact): a script's cut is torn down and its end script run inside the mode's leave, once,
/// with the mode still 5 and the world still held; then the world is let go and the next mode entered. A line's cut has
/// no end script.
#[test]
fn the_end_script_runs_in_the_leave_with_the_mode_still_5_and_the_world_held() {
    let mut w = in_cutscene();
    let mut host = Ending::default();
    assert!(w.mark_cutscene_finished());
    assert!(host.seen.is_empty(), "marked, not left: the leave is the next update's");
    assert_eq!(w.game_mode_controller().mode(), GameMode::Cutscene);
    w.update_game_mode(&mut host);
    assert_eq!(host.seen, [(GameMode::Cutscene, true)], "inside the leave, once");
    assert_eq!(w.game_mode_controller().mode(), GameMode::Explore);
    assert!(!w.world_held());
    assert_eq!(cut(Holder::Script, 1.0, Vec::new()).end_script(), Some("cut_end"));
    assert_eq!(
        cut(
            Holder::Line {
                stage_at_speaker: false
            },
            1.0,
            Vec::new()
        )
        .end_script(),
        None
    );
}

/// Property 10, skip (0x00691D60, 0x007CF2E0, 0x007E3D30; exact): with a skip marker ahead the next update shows the marker's time,
/// steps with `playAll` clear (so no line, face, sound or movie between starts), and the cut goes on; with none left the cut
/// is over at the next update, with no step, and its sounds stop as it is let go.
#[test]
fn a_skip_jumps_to_the_next_marker_and_with_none_left_ends_the_cut() {
    let mut w = World::default();
    let mut p = cut(Holder::Script, 10.0, vec![4.0]);
    p.update(0.1, &mut w);
    p.update(0.1, &mut w);
    assert_eq!(CutsceneMode::skip(&mut p), CutsceneSkip::ToMarker);
    let PlayerUpdate::Step { step, over } = p.update(0.1, &mut w) else {
        panic!("a step")
    };
    assert!(step.jumped && !step.play_all && !over);
    assert_eq!(p.time(), 4.0);
    let line = step::Actor {
        actions: vec![action(ActionKind::SpeakLine, 2.0, 3.0)],
        ..actor(1, NO_STAGE, Vec::new())
    };
    assert!(starts(&[line], &[4.0], 4.0, 4.0, false, step.play_all, &mut HashSet::new()).is_empty());
    assert_eq!(CutsceneMode::skip(&mut p), CutsceneSkip::ToEnd);
    assert!(p.skipped_to_end());
    assert_eq!(p.update(0.1, &mut w), PlayerUpdate::Over, "over, no step");
    assert_eq!(p.time(), 4.0);
}

/// When a cut whose run time is above 0 is loaded, the player shall keep a skip marker only where its start is before the
/// run time, so a skip with nothing but a marker at or past the run time ahead ends the cut at once; a cut whose run time
/// is 0 keeps every marker. [ActionSkipMarker::ActionSkipMarker 0x007DCC60: 0x007DCC9A-0x007DCCC7; CutscenePlayer::Load
/// 0x007E1910 reads the run time before the actors are made]
#[test]
fn a_skip_marker_at_or_past_the_run_time_is_not_the_players() {
    let mut late = cut(Holder::Script, 10.0, vec![10.0, 12.0]);
    assert_eq!(
        CutsceneMode::skip(&mut late),
        CutsceneSkip::ToEnd,
        "neither marker is before the run time"
    );
    let mut before = cut(Holder::Script, 10.0, vec![12.0, 9.5]);
    assert_eq!(
        CutsceneMode::skip(&mut before),
        CutsceneSkip::ToMarker,
        "the one before the run time is kept"
    );
    let mut unset = cut(Holder::Script, 0.0, vec![12.0]);
    assert_eq!(
        CutsceneMode::skip(&mut unset),
        CutsceneSkip::ToMarker,
        "a run time of 0 keeps every marker"
    );
}

/// Property 11, lines (0x00691FF0, 0x006920B0, 0x007CD290; exact): in mode 5 a line's subtitle is its text, or nothing for a voiced
/// line with the subtitles option below 1; its voice's end clears only its own; a line's cut that plays until its voice
/// completes is finished only once no line still speaks.
#[test]
fn a_lines_subtitle_shows_by_the_option_and_its_voice_ends_it() {
    let mut w = in_cutscene();
    let subtitle = w.conversation_state_mut().cutscene_mode.subtitle_mut();
    subtitle.set(Some(7), true);
    assert_eq!((subtitle.shown(0), subtitle.shown(1)), (None, Some(7)));
    subtitle.clear(Some(8));
    assert_eq!(subtitle.shown(1), Some(7));
    subtitle.clear(Some(7));
    assert_eq!(subtitle.shown(1), None);

    let mut p = CutscenePlayer::new(
        "line".into(),
        CutHeader {
            fps: FPS,
            run_time: 0.0,
            play_until_voice: true,
            ..Default::default()
        },
        Holder::Line {
            stage_at_speaker: false,
        },
        NO_STAGE,
        Vec::new(),
    );
    p.start();
    p.update(0.0, &mut w);
    p.update(0.0, &mut w);
    assert!(!p.is_finished(true), "ended, a line still speaking");
    assert!(p.is_finished(false));
}
