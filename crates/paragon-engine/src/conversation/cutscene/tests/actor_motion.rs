use crate::conversation::cutscene::tests_support::{
    acting, action_of, base, blank_action, blank_actor, blank_animation, blank_cut, blank_kind, cut_of, look_at,
    orientation_keys, play, position_keys, timed, unturned,
};
use crate::vector::ToGlam;
use bevy::prelude::{Entity, Quat, Vec3};
use paragon_formats::cutscene::{Action, Actor, Curve, Cutscene, Headtracking, Kind, PlayAnimation};

use super::super::*;

/// ChangeVisibility (0x007D44C0): the latest begun action's value stands, after its stop too.
#[test]
fn an_actor_is_as_visible_as_its_latest_change() {
    let change = |start: f32, stop: f32, visible: bool| timed(Kind::ChangeVisibility { visible }, start, stop);
    let mut playing = play(cut_of(
        10.0,
        vec![acting(vec![change(1.0, 2.0, false), change(5.0, 6.0, true)])],
    ));
    for (t, hidden) in [(0.5, false), (1.5, true), (4.0, true), (5.5, false), (9.0, false)] {
        playing.run_to(t);
        assert_eq!(playing.actors[0].hidden, hidden, "at {t}");
    }
}

/// `CutscenePlayer::Update` (0x007E3D30, state 0 at 0x007E3DDF, `MoveCrustActorsToEnd` 0x007D80A0): an actor that
/// is a crust of another (field 5640 read, not -1) is bound after the others, whatever its place in the file.
#[test]
fn a_crust_actor_is_bound_after_the_others() {
    let actor = |id: u32, crust_target: Option<u32>| Actor {
        id,
        crust_target,
        ..blank_actor()
    };
    let playing = play(cut_of(1.0, vec![actor(1, None), actor(2, Some(3)), actor(3, None)]));
    assert_eq!(playing.bind_order, [0, 2, 1]);
}

/// `Actor::Advance` (0x007DA1E0), `UpdateBetweenCategories` (0x007D8610) and `ActionHeadtracking::Update`
/// (0x007D0D00): an actor with a look-at and a head tracking realigns with the offset at the cut's start
/// (0x007D86E3, 0x007D86E9) and, with the action's RealignStart, at its first update (0x007D0D84); at the steps
/// after, `Advance` has cleared the flags (0x007DA24E), so the call to `RealignOrientation` is made (0x007D871F)
/// with no offset asked for.
#[test]
fn head_tracking_realigns_at_the_start_and_then_asks_for_no_offset() {
    /// Fixture: a head tracking's start.
    const FIXTURE_START: f32 = 0.5;
    /// Fixture: the later step's time.
    const FIXTURE_LATER: f32 = 2.0;
    /// Fixture: the head tracking's stop.
    const FIXTURE_STOP: f32 = 3.0;
    /// Fixture: the actor's id.
    const FIXTURE_ID: u32 = 7;
    let actor = Actor {
        id: FIXTURE_ID,
        actions: vec![timed(
            Kind::Headtracking(Headtracking {
                realign_start: true,
                ..look_at(0)
            }),
            FIXTURE_START,
            FIXTURE_STOP,
        )],
        ..blank_actor()
    };
    let mut playing = play(cut_of(FIXTURE_STOP, vec![actor]));
    let entity = bevy::prelude::World::new().spawn_empty().id();
    playing.actors[0].entity = Some(entity);
    playing.run_to(0.0);
    let (realign, due) = playing.take_realign(entity).unwrap();
    assert!(due && realign.offset && realign.start, "the cut's start");
    playing.run_to(FIXTURE_START);
    let (realign, due) = playing.take_realign(entity).unwrap();
    assert!(
        due && realign.offset && realign.start && realign.skip_test,
        "the first update realigns"
    );
    playing.run_to(FIXTURE_LATER);
    let (realign, due) = playing.take_realign(entity).unwrap();
    assert!(due, "the call is made at each step");
    assert!(!realign.offset && !realign.start, "and asks for no offset");
    assert!(playing.take_realign(entity).is_some_and(|(_, due)| !due), "taken once");
}

/// A cut of two actors, ids 7 and 8, the first with a head tracking from 0.5 to 3 looking at `target` at speed 2,
/// at 4 frames a second, each actor drawn by its own entity.
fn head_tracking_cut(target: i32) -> (Playing, Entity, Entity) {
    let tracking = timed(
        Kind::Headtracking(Headtracking {
            speed: 2.0,
            ..look_at(target)
        }),
        0.5,
        3.0,
    );
    let cut = Cutscene {
        run_time: 3.0,
        fps: 4,
        actors: vec![
            Actor {
                id: 7,
                actions: vec![tracking],
                ..blank_actor()
            },
            Actor { id: 8, ..blank_actor() },
        ],
        ..blank_cut()
    };
    let mut playing = play(cut);
    let mut world = bevy::prelude::World::new();
    let (a, b) = (world.spawn_empty().id(), world.spawn_empty().id());
    playing.actors[0].entity = Some(a);
    playing.actors[1].entity = Some(b);
    (playing, a, b)
}

/// `ActionHeadtracking::Update` (0x007D0D00): the target is the actor the action names (`FindActorById` 0x007D0470,
/// CALL at 0x007D0D2D); naming the actor itself or no actor of the cut is no target (0x007D0D34-0x007D0D39), toward
/// neutral.
#[test]
fn action_headtracking_0x007d0d00_target_is_the_named_other_actor() {
    let (mut playing, a, b) = head_tracking_cut(8);
    playing.stepped = 1.0;
    let tracks = playing.headtracks();
    assert_eq!(tracks.len(), 1);
    assert_eq!((tracks[0].0, tracks[0].2), (a, Some(b)));
    for none in [7, 99, -1] {
        let (mut playing, a, _) = head_tracking_cut(none);
        playing.stepped = 1.0;
        let tracks = playing.headtracks();
        assert_eq!((tracks[0].0, tracks[0].2), (a, None), "{none}");
        assert_eq!(tracks[0].1.target_position, None, "{none}");
    }
}

/// `ActionHeadtracking::Update` (0x007D0D00 -> `Actor::GetModelPlacement` 0x007D07A0 -> `Actor::GetPosition`
/// 0x007CDD30): when the target actor exists in the cut without a drawn entity (e.g. a camera or empty point actor),
/// `headtracks` still reports its world position (or `Vec3::ZERO` if unpositioned) instead of resetting to neutral.
#[test]
fn action_headtracking_0x007d0d00_keeps_position_for_empty_target_actor() {
    let (mut playing, a, _) = head_tracking_cut(8);
    playing.stepped = 1.0;
    playing.actors[1].entity = None;
    playing.actors[1].position = Some(paragon_core::math::Vec3::new(3.0, 4.0, 5.0));
    let tracks = playing.headtracks();
    assert_eq!((tracks[0].0, tracks[0].2), (a, None));
    assert_eq!(
        tracks[0].1.target_position,
        Some(paragon_core::math::Vec3::new(3.0, 4.0, 5.0))
    );

    playing.actors[1].position = None;
    let tracks = playing.headtracks();
    assert_eq!(tracks[0].1.target_position, Some(paragon_core::math::Vec3::ZERO));
}

/// 0x007D0D48-0x007D0D56: the look-at's turn-speed multiplier is the action's speed (+0x2C), read from it.
#[test]
fn action_headtracking_0x007d0d00_sets_the_actions_speed() {
    let (mut playing, _, _) = head_tracking_cut(8);
    playing.stepped = 1.0;
    let tracks = playing.headtracks();
    assert_eq!(tracks[0].1.speed, 2.0);
    assert_eq!(tracks[0].1.start, 0.5);
}

/// `LookAt::Apply` (CALL 0x007D0E9A) is handed the cut's frames: the steps the step took reach the look-at once
/// each, in order, and a step with no new frame due hands it none, so the head does not turn.
#[test]
fn action_headtracking_0x007d0d00_steps_reach_the_look_at_once() {
    let (mut playing, a, b) = head_tracking_cut(8);
    playing.run_to(0.0);
    playing.run_to(1.0);
    assert_eq!(playing.take_head_steps(a), vec![0.25, 0.25]);
    assert!(playing.take_head_steps(a).is_empty(), "taken once");
    playing.run_to(1.1);
    assert!(playing.take_head_steps(a).is_empty(), "no frame due");
    playing.run_to(1.5);
    assert_eq!(playing.take_head_steps(a), vec![0.25, 0.25]);
    assert!(playing.take_head_steps(b).is_empty(), "the other actor tracks nothing");
}

/// Fixture: an [`unturned`] actor of `actions` alone in a script's cut of `run_time`, run to `at`: the actor as it
/// stands.
fn run_one(run_time: f32, actions: Vec<Action>, at: f32) -> Acted {
    let mut playing = play(cut_of(run_time, vec![unturned(actions)]));
    playing.run_to(at);
    playing.actors.swap_remove(0)
}

/// A clip's travel (0x007D92E0): added on the track's place while it is live, its last key left by ExtendGad after
/// it, the delta turned by the extended clips' orientations, over a track that sets the place absolutely at each
/// step.
#[test]
fn a_clips_travel_is_added_to_the_tracks_place_and_its_last_key_stays() {
    let track = Action {
        stop: 20.0,
        curves: vec![base(1.0), Curve::default(), Curve::default()],
        ..action_of(POSITION)
    };
    // Keys: (time, x, y, z). A turn of 90 degrees about z ends the first clip: (0, 0, sin 45, cos 45).
    let walk = |start: f32, stop: f32, extend: bool, ori: Vec<f32>| Action {
        start,
        stop,
        category: 20,
        ..blank_action(Kind::PlayAnimation(PlayAnimation {
            play_gad: true,
            extend_gad: extend,
            apply_future_gads: extend,
            gad_positions: position_keys(&[0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 4.0, 0.0]),
            gad_orientations: orientation_keys(&ori),
            ..blank_animation()
        }))
    };
    let s = std::f32::consts::FRAC_1_SQRT_2;
    let turn = vec![0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 0.0, 0.0, s, s];
    let actions = vec![
        track,
        timed(blank_kind(ORIENTATION), 0.0, 20.0),
        walk(1.0, 3.0, true, turn),
        walk(5.0, 7.0, false, Vec::new()),
    ];
    let mut playing = play(cut_of(20.0, vec![unturned(actions)]));
    let mut place_at = |t: f32| {
        playing.run_to(t);
        playing.actors[0].position.glam().unwrap()
    };
    // Before it: the track alone.
    assert!((place_at(0.5) - Vec3::new(1.0, 0.0, 0.0)).length() < 1e-5);
    // Halfway through the first clip (1 s of 2): half its travel, 2 m along +y.
    assert!((place_at(2.0) - Vec3::new(1.0, 2.0, 0.0)).length() < 1e-4);
    // After it: its last key stays, 4 m along +y, and its 90 degree turn.
    assert!((place_at(4.0) - Vec3::new(1.0, 4.0, 0.0)).length() < 1e-4);
    let facing = playing.actors[0].orientation.glam().unwrap_or(Quat::IDENTITY) * Vec3::Y;
    assert!((facing - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-4, "{facing:?}");
    // The second clip's delta is turned by that extended turn: 1 s of its 2 s is 2 m along the turned +y (-x).
    playing.run_to(6.0);
    assert!((playing.actors[0].position.glam().unwrap() - Vec3::new(1.0 - 2.0, 4.0, 0.0)).length() < 1e-4);
}

/// `RemoveAnimationsNotCovering` (0x007D6080) from a later clip's update (CALL 0x007DB4A7) takes back the last
/// direct step of a clip whose window it no longer covers (`UndoAppliedGad` 0x007D10B0): at the first clip's stop,
/// the second clip's update in the same step subtracts the travel the first just added.
#[test]
fn remove_animations_not_covering_0x007d6080_undoes_the_last_direct_step() {
    /// Fixture: the clips' category, the usual one of an animation (the crossing of 20 follows them).
    const CLIP_CATEGORY: u8 = 20;
    /// Fixture: the first clip's start.
    const START: f32 = 0.0;
    /// Fixture: the first clip's stop, the second's start.
    const STOP: f32 = 2.0;
    /// Fixture: the second clip's stop.
    const SECOND_STOP: f32 = 4.0;
    /// Fixture: the clip's travel keys (time, x, y, z): 4 m along +y at its stop.
    const KEYS: [f32; 8] = [0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 4.0, 0.0];
    /// Fixture: the travel at the first clip's last key.
    const LAST_KEY: Vec3 = Vec3::new(0.0, 4.0, 0.0);
    /// Fixture: the track's x.
    const TRACK_X: f32 = 1.0;
    /// Fixture: how long the track and the cut run.
    const RUN_TIME: f32 = 20.0;
    /// Fixture: how near two places must be.
    const NEAR_PLACE: f32 = 1e-4;
    let clip = |start: f32, stop: f32, play_gad: bool| Action {
        start,
        stop,
        category: CLIP_CATEGORY,
        ..blank_action(Kind::PlayAnimation(PlayAnimation {
            play_gad,
            gad_positions: position_keys(&KEYS),
            ..blank_animation()
        }))
    };
    // A track that sets the place afresh at each step, before the clips.
    let track = Action {
        stop: RUN_TIME,
        curves: vec![base(TRACK_X), Curve::default(), Curve::default()],
        ..action_of(POSITION)
    };
    let place = |clips: Vec<Action>| {
        let actions = std::iter::once(track.clone()).chain(clips).collect();
        run_one(RUN_TIME, actions, STOP).position.glam().expect("placed")
    };
    let alone = place(vec![clip(START, STOP, true)]);
    let followed = place(vec![clip(START, STOP, true), clip(STOP, SECOND_STOP, false)]);
    // The first clip's last key taken back.
    assert!(
        (alone - followed - LAST_KEY).length() < NEAR_PLACE,
        "{alone:?} {followed:?}"
    );
}

/// The three multiplication orders (0x007D93D1, 0x007D85B9, 0x007D8469): a live clip is `cur x gad`, an ended
/// direct clip `ext x cur`, a blend `slerp x cur`.
#[test]
fn a_clips_turn_multiplies_on_the_side_the_engine_does() {
    let s = std::f32::consts::FRAC_1_SQRT_2;
    let yaw = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let roll = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    let track = Action {
        stop: 20.0,
        curves: vec![base(90.0), Curve::default(), Curve::default()],
        ..action_of(ORIENTATION)
    };
    let clip = |extend: bool, blend: bool, weight: f32| Action {
        start: 0.0,
        stop: 2.0,
        category: 20,
        curves: vec![base(weight)],
        ..blank_action(Kind::PlayAnimation(PlayAnimation {
            play_gad: true,
            extend_gad: extend,
            blend_gad: blend,
            gad_orientations: orientation_keys(&[0.0, s, 0.0, 0.0, s, 10.0, s, 0.0, 0.0, s]),
            ..blank_animation()
        }))
    };
    let facing = |action: Action, at: f32| {
        run_one(20.0, vec![track.clone(), action], at)
            .orientation
            .glam()
            .expect("turned")
    };
    let same = |a: Quat, b: Quat| a.dot(b).abs() > 0.9999;
    // Live: the track's turn, then the clip's.
    assert!(same(facing(clip(false, false, 0.0), 1.0), yaw * roll));
    // Ended and left by ExtendGad: the clip's turn on the left.
    assert!(same(facing(clip(true, false, 0.0), 3.0), roll * yaw));
    // A lone blend clip applies whole at any weight above 1e-6, on the left: slerp(identity, q, 1) x cur.
    assert!(same(facing(clip(false, true, 0.1), 1.0), roll * yaw));
    // A weight of 0 changes nothing.
    assert!(same(facing(clip(false, true, 0.0), 1.0), yaw));
}

/// The blend list (0x007D8240): weights normalised by their sum, a lone clip whole, a clip of weight 0 nothing; a
/// clip with ExtendGad and BlendGad left at its end keeps the weight it had at its stop.
#[test]
fn blend_clips_share_the_place_by_their_weights() {
    let track = timed(blank_kind(POSITION), 0.0, 20.0);
    let blend = |position: [f32; 3], weight: f32, extend: bool| Action {
        start: 0.0,
        stop: 2.0,
        category: 20,
        curves: vec![base(weight)],
        ..blank_action(Kind::PlayAnimation(PlayAnimation {
            play_gad: true,
            blend_gad: true,
            extend_gad: extend,
            gad_positions: position_keys(&[
                0.0,
                position[0],
                position[1],
                position[2],
                10.0,
                position[0],
                position[1],
                position[2],
            ]),
            ..blank_animation()
        }))
    };
    let place = |actions: Vec<Action>, at: f32| {
        let actions = std::iter::once(track.clone()).chain(actions).collect();
        run_one(20.0, actions, at).position.glam().expect("placed")
    };
    let close = |a: Vec3, b: Vec3| (a - b).length() < 1e-4;
    let two = vec![
        blend([1.0, 0.0, 0.0], 30.0, false),
        blend([0.0, 10.0, 0.0], 70.0, false),
    ];
    assert!(close(place(two, 1.0), Vec3::new(0.3, 7.0, 0.0)));
    // A lone clip of a tiny weight (0.001 of 100) is applied whole; weight 0 is nothing.
    assert!(close(
        place(vec![blend([2.0, 0.0, 0.0], 0.1, false)], 1.0),
        Vec3::new(2.0, 0.0, 0.0)
    ));
    assert!(close(place(vec![blend([2.0, 0.0, 0.0], 0.0, false)], 1.0), Vec3::ZERO));
    // Left at its end, the clip stays with its weight (30 of 100 against nothing else: whole).
    assert!(close(
        place(vec![blend([2.0, 0.0, 0.0], 30.0, true)], 3.0),
        Vec3::new(2.0, 0.0, 0.0)
    ));
}

/// A turn clip that does not set ApplyFutureGads turns the actor but not the next clip's travel (OWNER's
/// `mh.dg_tn_90_r`).
#[test]
fn a_turn_without_apply_future_gads_does_not_turn_the_next_clip() {
    let s = std::f32::consts::FRAC_1_SQRT_2;
    let clip = |start: f32, stop: f32, future: bool, positions: Vec<f32>, orientations: Vec<f32>| Action {
        start,
        stop,
        category: 20,
        ..blank_action(Kind::PlayAnimation(PlayAnimation {
            play_gad: true,
            extend_gad: true,
            apply_future_gads: future,
            gad_positions: position_keys(&positions),
            gad_orientations: orientation_keys(&orientations),
            ..blank_animation()
        }))
    };
    let place = |future: bool| {
        let turn = vec![0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 0.0, 0.0, -s, s];
        let walk = vec![0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 6.0, 0.0];
        let actions = vec![
            timed(blank_kind(POSITION), 0.0, 100.0),
            timed(blank_kind(ORIENTATION), 0.0, 100.0),
            clip(1.0, 3.0, future, Vec::new(), turn),
            clip(10.0, 12.0, false, walk, Vec::new()),
        ];
        let a = run_one(30.0, actions, 13.0);
        (a.position.glam().unwrap(), a.orientation.glam().unwrap() * Vec3::Y)
    };
    let close = |a: Vec3, b: Vec3| (a - b).length() < 1e-4;
    // With the flag the 6 m (+y) is turned -90 degrees to +x; without it the travel stays on +y.
    let (with, facing) = place(true);
    assert!(close(with, Vec3::new(6.0, 0.0, 0.0)));
    // Either way the actor itself is turned: +y to +x.
    assert!(close(facing, Vec3::X));
    let (without, facing) = place(false);
    assert!(close(without, Vec3::new(0.0, 6.0, 0.0)));
    assert!(close(facing, Vec3::X));
}

/// jowan_attacks' OWNER (the shapes of #367's check): a turn clip ended with ExtendGad (-90 degrees), then a lone
/// blend clip whose keys walk and then jump far away and sink (the animation's own root motion,
/// cs_duncan.hn_frwll01.gad, has the same jump at 27.52 s of it). The clip applies whole, its keys turned by the
/// extended turn: the place is the track's plus the key rotated by -90 degrees (the turn clip sets ApplyFutureGads,
/// 0x007D3B65: without it the blend clip is not turned).
#[test]
fn a_blend_clips_jump_is_the_clips_own_and_turned_by_the_extended_turn() {
    let s = std::f32::consts::FRAC_1_SQRT_2;
    let track = timed(blank_kind(POSITION), 0.0, 100.0);
    // The turn clip: no travel, a -90 degree turn at its end.
    let turn = Action {
        start: 1.0,
        stop: 3.0,
        category: 20,
        ..blank_action(Kind::PlayAnimation(PlayAnimation {
            play_gad: true,
            extend_gad: true,
            apply_future_gads: true,
            gad_orientations: orientation_keys(&[0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 0.0, 0.0, -s, s]),
            ..blank_animation()
        }))
    };
    // Keys (time, x, y, z): a walk to (5, 3, 0) at 2.25 s, then (78.7, -30, -2.2) from 2.28 s, sinking to -3 by 3.2
    // s.
    let keys = vec![
        0.0, 0.0, 0.0, 0.0, 2.25, 5.0, 3.0, 0.0, 2.28, 78.7, -30.0, -2.19, 3.2, 78.7, -30.0, -3.0, 6.0, 78.7, -30.0,
        -3.0,
    ];
    let blend = Action {
        start: 10.0,
        stop: 16.0,
        category: 20,
        curves: vec![base(100.0)],
        ..blank_action(Kind::PlayAnimation(PlayAnimation {
            play_gad: true,
            blend_gad: true,
            extend_gad: true,
            gad_positions: position_keys(&keys),
            ..blank_animation()
        }))
    };
    let mut playing = play(cut_of(30.0, vec![unturned(vec![track, turn, blend])]));
    let close = |a: Vec3, b: Vec3| (a - b).length() < 1e-2;
    // 1.5 s into the blend clip: the walk, turned -90 degrees: (x, y) -> (y, -x).
    playing.run_to(10.0 + 2.25);
    assert!(close(
        playing.actors[0].position.glam().unwrap(),
        Vec3::new(3.0, -5.0, 0.0)
    ));
    // 2.4 s in: far away and under the floor, whole, whatever the weight (a lone clip's is normalised to 1).
    playing.run_to(10.0 + 3.2);
    assert!(close(
        playing.actors[0].position.glam().unwrap(),
        Vec3::new(-30.0, -78.7, -3.0)
    ));
    // Left at the end, its last key and weight stay.
    playing.run_to(20.0);
    assert!(close(
        playing.actors[0].position.glam().unwrap(),
        Vec3::new(-30.0, -78.7, -3.0)
    ));
}
