use super::super::action_update::SHAKE_MOVES;
use super::super::{
    Actor, ActorState, Ctx, Host, Link, PlayerState, StepPositions, advance, remove_animations_not_covering,
    step_substeps, update_between_categories,
};
use super::{FLAT, Noisy, Still, Travel, action, actor, gad_clip, near, placed, same_turn};
use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::actor::{camera_target_turn, get_stage_local_orientation, get_stage_local_position};
use crate::conversation::cutscene::actor_gads::Extended;
use crate::conversation::cutscene::actor_realign::Realign;
use crate::conversation::cutscene::follower_ani_hack::PoseTimer;
use crate::conversation::cutscene::tests_support::{FakeHost, NOWHERE, cut};
use crate::conversation::cutscene::{OFFSET_FADE, euler};
use crate::math::{Quat, Vec3};

/// 0x007D8610 at 0x007D863B and 0x007D624C: the first crossing of 20 takes the pose clip's length, and a clip of no
/// length empties the pose.
#[test]
fn update_follower_ani_hack_0x007d6140_takes_the_transition_clips_length_at_the_first_crossing() {
    /// Fixture: a pose row, and the one before it.
    const POSE: i32 = 4;
    const BEFORE: i32 = 2;
    let posed = |pose| Actor {
        pose,
        ..actor(7, Vec::new())
    };
    let run = |actor: Actor, transition_clip: Option<f32>, timer: PoseTimer| {
        let actors = [actor];
        let clips = [transition_clip];
        let ctx = Ctx {
            transition_clip: &clips,
            ..cut(&actors, &FLAT)
        };
        let mut state = ActorState {
            pose: timer,
            ..ActorState::default()
        };
        advance(&ctx, 0, 0.0, true, &[None], &mut state, &mut PlayerState::default());
        state
    };
    let mut transition = PoseTimer::constructed(Some(POSE), Some(BEFORE), 1.0, 1.0);
    transition.update_pose_transition(None);
    // The transition clip's length is taken (0x007D622C).
    let state = run(posed(Some(POSE)), Some(2.5), transition);
    assert_eq!((state.pose.length, state.pose.transition), (2.5, true));
    // A clip of no length, or none in the tree, empties the name (0x007D6259): the loop takes over.
    let state = run(posed(Some(POSE)), Some(0.0), transition);
    assert_eq!((state.pose.length, state.pose.transition), (0.0, false));
    // Without the tree nothing is looked up (+0x470, 0x007D6196); without a pose the update does nothing (+0x450,
    // 0x007D616B).
    assert_eq!(run(posed(Some(POSE)), None, transition).pose, transition);
    assert_eq!(run(posed(None), Some(2.5), transition).pose, transition);
    // Before the transition's start the entering clip plays and the loop has not begun.
    assert!(!run(posed(Some(POSE)), Some(2.5), transition).pose_loop_begun);
    // With no transition the loop plays from the first crossing.
    let still = PoseTimer::constructed(Some(POSE), None, 0.0, 1.0);
    assert!(run(posed(Some(POSE)), Some(2.5), still).pose_loop_begun);
}

/// An actor placed at the origin, unturned, with one direct extended entry that moves it by +x.
fn with_direct_entry() -> ActorState {
    ActorState {
        extended: vec![Extended {
            position: Vec3::new(1.0, 0.0, 0.0),
            orientation: Quat::IDENTITY,
            weight: None,
            future: false,
        }],
        ..placed(Vec3::ZERO, Quat::IDENTITY)
    }
}

/// The conversation camera actor's player state, its offset at a value no crossing makes.
fn camera_player() -> PlayerState {
    PlayerState {
        camera_id: Some(7),
        offset: Vec3::new(9.0, 9.0, 9.0),
        ..PlayerState::default()
    }
}

/// `CMP EDI,0x14` / `JG` at 0x007D861F and `CMP [EBP+0xC],0x14` / `JLE` at 0x007D862A: the gads are applied only
/// going from 20 or below to over 20.
#[test]
fn update_between_categories_0x007d8610_crosses_the_gads_from_20_or_below_to_over_20() {
    let actors = [actor(7, vec![])];
    for (from_to, moved) in [((20, 21), true), ((-1, 30), true), ((10, 20), false), ((21, 30), false)] {
        let mut state = with_direct_entry();
        let mut player = PlayerState::default();
        update_between_categories(&cut(&actors, &Still), 0, from_to, 1.0, &[None], &mut state, &mut player);
        let at = if moved { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::ZERO };
        assert_eq!(state.position, Some(at), "{from_to:?}");
    }
}

/// `CMP EDI,0x32` / `JGE` at 0x007D8724 and `CMP [EBP+0xC],0x32` / `JL` at 0x007D872D: the offset is made only
/// going from under 50 to 50 or over; from under 20 to over 50 both crossings are made.
#[test]
fn update_between_categories_0x007d8610_crosses_the_offset_from_under_50_to_50_or_over() {
    let actors = [actor(7, vec![])];
    let scene = Ctx {
        conversation: true,
        incoming: Vec3::new(30.0, 0.0, 0.0),
        ..cut(&actors, &Still)
    };
    for (from_to, offset) in [((49, 50), true), ((10, 60), true), ((50, 60), false), ((10, 49), false)] {
        let mut state = placed(Vec3::ZERO, Quat::IDENTITY);
        let mut player = camera_player();
        update_between_categories(&scene, 0, from_to, 0.0, &[None], &mut state, &mut player);
        let expected = if offset {
            Vec3::new(30.0, 0.0, 0.0)
        } else {
            Vec3::new(9.0, 9.0, 9.0)
        };
        assert_eq!(player.offset, expected, "{from_to:?}");
    }
    let mut state = with_direct_entry();
    let mut player = camera_player();
    update_between_categories(&scene, 0, (10, 60), 0.0, &[None], &mut state, &mut player);
    assert_eq!(state.position, Some(Vec3::new(1.0, 0.0, 0.0)), "the gads' crossing too");
    assert_eq!(player.offset, Vec3::new(30.0, 0.0, 0.0));
}

/// `ApplyExtendedGads` (CALL 0x007D8642) before `ApplyBlendGads` (CALL 0x007D8649): a direct entry turns the actor
/// first and the blend turns it from there, so the turn is the blend's times the entry's.
#[test]
fn update_between_categories_0x007d8610_applies_the_extended_gads_before_the_blends() {
    let actors = [actor(7, vec![])];
    let entry = Quat::from_rotation_x(0.5);
    let blended = Quat::from_rotation_z(0.5);
    let mut state = ActorState {
        extended: vec![Extended {
            position: Vec3::ZERO,
            orientation: entry,
            weight: None,
            future: false,
        }],
        blend: vec![(1.0, Vec3::ZERO, blended)],
        ..placed(Vec3::ZERO, Quat::IDENTITY)
    };
    let mut player = PlayerState::default();
    update_between_categories(
        &cut(&actors, &Still),
        0,
        (20, 21),
        1.0,
        &[None],
        &mut state,
        &mut player,
    );
    let turn = state.orientation.expect("turned");
    assert!(same_turn(turn, blended * entry), "{turn:?}");
    assert!(!same_turn(turn, entry * blended), "{turn:?}");
    assert!(state.blend.is_empty());
}

/// `ResetClipGads` (CALL 0x007D8650, each clip record's `ResetAppliedGad` 0x007CD360): after the crossing of 20 a
/// clip that stops covering the time takes nothing back when `RemoveAnimationsNotCovering` drops it; before it, the
/// undo takes its travel back.
#[test]
fn update_between_categories_0x007d8610_resets_every_clip_records_applied_travel() {
    let actors = [actor(7, vec![gad_clip(0.0, 2.0, true, false, false)])];
    let recorded = || ActorState {
        recorded: vec![0],
        applied: [(0, (Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY))].into_iter().collect(),
        ..placed(Vec3::new(5.0, 0.0, 0.0), Quat::IDENTITY)
    };
    let mut crossed = recorded();
    let mut player = PlayerState::default();
    update_between_categories(
        &cut(&actors, &Still),
        0,
        (20, 21),
        1.0,
        &[None],
        &mut crossed,
        &mut player,
    );
    assert!(crossed.applied.is_empty());
    assert_eq!(crossed.recorded, [0], "the records stay");
    remove_animations_not_covering(&cut(&actors, &Still), 0, &mut crossed, 3.0);
    assert_eq!(crossed.position, Some(Vec3::new(5.0, 0.0, 0.0)));
    assert!(crossed.recorded.is_empty());
    let mut uncrossed = recorded();
    remove_animations_not_covering(&cut(&actors, &Still), 0, &mut uncrossed, 3.0);
    assert_eq!(uncrossed.position, Some(Vec3::new(4.0, 0.0, 0.0)));
}

/// 0x007D8664..0x007D86B1: an actor with a look-at, no pose and a previous pose, at a time under 1e-4, is reset to
/// neutral and its offset, skip and realign flags set, with no head tracking; a pose of its own, no previous pose
/// or a time over the double 1e-4 leave it. The float nearest 1e-4 is under the double (`FCOMP double ptr` at
/// 0x007D867C), so it still resets.
#[test]
fn update_between_categories_0x007d8610_resets_to_neutral_from_a_previous_pose_at_the_start() {
    let actors = [actor(7, vec![])];
    let scene = Ctx {
        has_look_at: &[true],
        ..cut(&actors, &Still)
    };
    let posed = |pose, previous| {
        let mut state = ActorState::default();
        state.pose.pose = pose;
        state.pose.previous = previous;
        state
    };
    let mut state = posed(None, Some(3));
    let mut player = PlayerState::default();
    update_between_categories(&scene, 0, (20, 21), 0.0, &[None], &mut state, &mut player);
    assert!(state.reset_to_neutral_due);
    assert!(state.realign.offset && state.realign.skip_test && state.realign.start);
    assert!(!state.realign_due, "no head tracking: no realign");
    let under = crate::conversation::cutscene::actor_realign::SEEK_NEAR as f32;
    assert!(f64::from(under) < crate::conversation::cutscene::actor_realign::SEEK_NEAR);
    let mut state = posed(None, Some(3));
    update_between_categories(&scene, 0, (20, 21), under, &[None], &mut state, &mut player);
    assert!(state.reset_to_neutral_due, "the float 1e-4 is under the double");
    let over = 1.0001e-4;
    for (pose, previous, t) in [(Some(3), Some(3), 0.0), (None, None, 0.0), (None, Some(3), over)] {
        let mut state = posed(pose, previous);
        update_between_categories(&scene, 0, (20, 21), t, &[None], &mut state, &mut player);
        assert!(!state.reset_to_neutral_due, "{pose:?} {previous:?} {t}");
        assert_eq!(state.realign, Realign::default(), "{pose:?} {previous:?} {t}");
    }
}

/// 0x007D86C2..0x007D86E9: a head-tracking actor with a look-at sets the offset and realign flags at the start; the
/// skip is set only in the player's state 5 (0x007D86EF), which no caller enters, so not on the cut's first step
/// either.
#[test]
fn a_head_tracking_actor_sets_its_start_flags_and_no_skip() {
    let actors = [actor(7, vec![action(ActionKind::Headtracking, 30, 1.0, 5.0)])];
    let scene = Ctx {
        has_look_at: &[true],
        ..cut(&actors, &Still)
    };
    let mut state = ActorState::default();
    let mut player = PlayerState::default();
    update_between_categories(&scene, 0, (20, 21), 0.0, &[None], &mut state, &mut player);
    assert!(state.realign.offset && state.realign.start);
    assert!(!state.realign.skip_test);
    assert!(state.realign_due);
}

/// `HasRealignContAt` (0x007D8707, the store at 0x007D8710): a live RealignCont head tracking sets the offset at
/// any time, the start flag not; without it a later time sets neither.
#[test]
fn update_between_categories_0x007d8610_a_live_realign_cont_sets_the_offset() {
    for cont in [true, false] {
        let mut tracking = action(ActionKind::Headtracking, 30, 1.0, 5.0);
        tracking.realign_continue = cont;
        let actors = [actor(7, vec![tracking])];
        let scene = Ctx {
            has_look_at: &[true],
            ..cut(&actors, &Still)
        };
        let mut state = ActorState::default();
        let mut player = PlayerState::default();
        update_between_categories(&scene, 0, (20, 21), 2.0, &[None], &mut state, &mut player);
        assert_eq!(state.realign.offset, cont);
        assert!(!state.realign.start);
    }
}

/// The CALL to `RealignOrientation` at 0x007D871F is made for every head-tracking actor with a look-at, at any
/// time; an actor with no look-at (`GetLookAt` null, JZ 0x007D865E) gets none of the look-at part.
#[test]
fn update_between_categories_0x007d8610_realigns_any_head_tracking_actor_with_a_look_at() {
    let actors = [actor(7, vec![action(ActionKind::Headtracking, 30, 1.0, 5.0)])];
    let mut state = ActorState::default();
    let mut player = PlayerState::default();
    let looking = Ctx {
        has_look_at: &[true],
        ..cut(&actors, &Still)
    };
    update_between_categories(&looking, 0, (20, 21), 9.0, &[None], &mut state, &mut player);
    assert!(state.realign_due);
    let mut blind = ActorState::default();
    blind.pose.previous = Some(3);
    update_between_categories(
        &cut(&actors, &Still),
        0,
        (20, 21),
        0.0,
        &[None],
        &mut blind,
        &mut player,
    );
    assert!(!blind.realign_due && !blind.reset_to_neutral_due);
    assert_eq!(blind.realign, Realign::default());
}

/// 0x007D876F..0x007D8811: an actor with a camera target is turned toward it in the stage's frame, the yaw and
/// pitch of the way from its stage-local place to the target's, the roll of its own stage-local turn.
#[test]
fn update_between_categories_0x007d8610_turns_an_actor_to_its_camera_target() {
    let aiming = Actor {
        camera_target: Some(8),
        ..actor(7, vec![])
    };
    let actors = [aiming, actor(8, vec![])];
    let stage = (Vec3::new(10.0, 0.0, 0.0), Quat::from_rotation_z(0.7));
    let scene = Ctx {
        stage,
        ..cut(&actors, &Still)
    };
    let own = Vec3::new(11.0, 2.0, 0.0);
    let target = Vec3::new(13.0, 5.0, 4.0);
    let rolled = stage.1 * euler(0.0, 0.0, 20.0);
    let mut state = placed(own, rolled);
    let mut player = PlayerState::default();
    update_between_categories(
        &scene,
        0,
        (49, 50),
        1.0,
        &[Some(own), Some(target)],
        &mut state,
        &mut player,
    );
    let local = |p: Vec3| get_stage_local_position(p, stage.0, stage.1);
    let expected =
        stage.1 * camera_target_turn(local(own), local(target), get_stage_local_orientation(rolled, stage.1));
    let turn = state.orientation.expect("turned");
    assert!(same_turn(turn, expected), "{turn:?} {expected:?}");
    let local_turn = get_stage_local_orientation(turn, stage.1);
    assert!((local_turn.roll() - 20.0).abs() < 1e-3, "{}", local_turn.roll());
}

/// `GetStageLocalPosition` (CALLs 0x007D8774, 0x007D8780) and `GetStageLocalOrientation` (CALL 0x007D87D3) read the
/// models: an actor no action has placed aims from where it was bound, at a target where its origin drew it.
#[test]
fn update_between_categories_0x007d8610_aims_an_unplaced_actor_at_an_unplaced_target() {
    let aiming = Actor {
        camera_target: Some(8),
        ..actor(7, vec![])
    };
    let drawn = Actor {
        origin_position: Vec3::new(1.0, 5.0, 0.0),
        ..actor(8, vec![])
    };
    let actors = [aiming, drawn];
    let bound = [Some((Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY)), None];
    let scene = Ctx {
        bound_at: &bound,
        ..cut(&actors, &Still)
    };
    let mut state = ActorState::default();
    let mut player = PlayerState::default();
    update_between_categories(&scene, 0, (49, 50), 1.0, &[None, None], &mut state, &mut player);
    let turn = state.orientation.expect("an unplaced actor is aimed all the same");
    let forward = turn.rotate(Vec3::new(0.0, 1.0, 0.0));
    assert!(forward.y > 0.9999, "toward +y: {forward:?}");
    // The target where its origin drew it at -x of the bound actor instead.
    let actors = [
        actors[0].clone(),
        Actor {
            origin_position: Vec3::new(-3.0, 0.0, 0.0),
            ..actor(8, vec![])
        },
    ];
    let scene = Ctx {
        actors: &actors,
        ..scene
    };
    let mut state = ActorState::default();
    update_between_categories(&scene, 0, (49, 50), 1.0, &[None, None], &mut state, &mut player);
    let forward = state.orientation.expect("aimed").rotate(Vec3::new(0.0, 1.0, 0.0));
    assert!(forward.x < -0.9999, "toward -x: {forward:?}");
}

/// `FindActorById` null (JZ 0x007D8769) and no target (+0x80 -1, JZ 0x007D8740) leave the turn as it is.
#[test]
fn update_between_categories_0x007d8610_a_missing_camera_target_leaves_the_turn() {
    let q = Quat::from_rotation_z(0.4);
    for target in [Some(99), None] {
        let actors = [
            Actor {
                camera_target: target,
                ..actor(7, vec![])
            },
            actor(8, vec![]),
        ];
        let mut state = placed(Vec3::ZERO, q);
        let mut player = PlayerState::default();
        update_between_categories(
            &cut(&actors, &Still),
            0,
            (49, 50),
            1.0,
            &[Some(Vec3::ZERO), Some(Vec3::new(5.0, 0.0, 0.0))],
            &mut state,
            &mut player,
        );
        assert_eq!(state.orientation, Some(q), "{target:?}");
    }
}

/// 0x007D8836..0x007D8904: the line cut's camera actor resets the conversation's offset, then, while t <= 3, turns
/// stage-locally by the incoming offset faded by 1 - t/3 (the local turn first) and adds that offset; at 3 the fade
/// is whole and the offset zero.
#[test]
fn update_between_categories_0x007d8610_fades_the_conversation_offset_onto_the_camera() {
    let actors = [actor(7, vec![])];
    let stage = (Vec3::ZERO, Quat::from_rotation_x(0.6));
    let scene = Ctx {
        stage,
        conversation: true,
        incoming: Vec3::new(30.0, 10.0, 0.0),
        ..cut(&actors, &Still)
    };
    let own = stage.1 * Quat::from_rotation_z(0.3);
    let mut state = placed(Vec3::ZERO, own);
    let mut player = camera_player();
    let half = OFFSET_FADE / 2.0;
    update_between_categories(&scene, 0, (49, 50), half, &[None], &mut state, &mut player);
    assert!(near(player.offset, Vec3::new(15.0, 5.0, 0.0)), "{:?}", player.offset);
    let expected = stage.1 * (Quat::from_rotation_z(0.3) * euler(15.0, 5.0, 0.0));
    let turn = state.orientation.expect("turned");
    assert!(same_turn(turn, expected), "{turn:?} {expected:?}");
    let mut state = placed(Vec3::ZERO, own);
    let mut player = camera_player();
    update_between_categories(&scene, 0, (49, 50), OFFSET_FADE, &[None], &mut state, &mut player);
    assert_eq!(player.offset, Vec3::ZERO);
    assert!(same_turn(state.orientation.expect("kept"), own));
    // An actor no action has turned yet is turned from where it was bound.
    let bound = [Some((Vec3::ZERO, own))];
    let unplaced = Ctx {
        bound_at: &bound,
        ..scene
    };
    let mut state = ActorState::default();
    let mut player = camera_player();
    update_between_categories(&unplaced, 0, (49, 50), half, &[None], &mut state, &mut player);
    let turn = state.orientation.expect("turned from the bound pose");
    assert!(same_turn(turn, expected), "{turn:?}");
}

/// JP 0x007D8862 to 0x007D8914: past 3 s, or at a NaN time, the offset is left at zero and the turn untouched.
#[test]
fn update_between_categories_0x007d8610_past_the_fade_zeroes_the_offset_alone() {
    let actors = [actor(7, vec![])];
    let scene = Ctx {
        conversation: true,
        incoming: Vec3::new(30.0, 10.0, 0.0),
        ..cut(&actors, &Still)
    };
    let q = Quat::from_rotation_z(0.3);
    for t in [OFFSET_FADE + 0.01, f32::NAN] {
        let mut state = placed(Vec3::ZERO, q);
        let mut player = camera_player();
        update_between_categories(&scene, 0, (49, 50), t, &[None], &mut state, &mut player);
        assert_eq!(player.offset, Vec3::ZERO, "{t}");
        assert_eq!(state.orientation, Some(q), "{t}");
    }
}

/// JNZ 0x007D8822 and JZ 0x007D8830: an actor that is not the active camera, or a cut with no conversation, leaves
/// the conversation's offset and the actor's turn.
#[test]
fn update_between_categories_0x007d8610_only_the_line_cuts_camera_touches_the_offset() {
    let actors = [actor(7, vec![])];
    let talking = Ctx {
        conversation: true,
        incoming: Vec3::new(30.0, 0.0, 0.0),
        ..cut(&actors, &Still)
    };
    let silent = Ctx {
        conversation: false,
        ..talking
    };
    let q = Quat::from_rotation_z(0.3);
    let other_camera = PlayerState {
        camera_id: Some(8),
        ..camera_player()
    };
    for (scene, player) in [(&talking, other_camera), (&silent, camera_player())] {
        let mut player = player;
        let mut state = placed(Vec3::ZERO, q);
        update_between_categories(scene, 0, (49, 50), 0.0, &[None], &mut state, &mut player);
        assert_eq!(player.offset, Vec3::new(9.0, 9.0, 9.0));
        assert_eq!(state.orientation, Some(q));
    }
}

/// The re-aim is stored (0x007D8811) before the offset reads the turn (0x007D88CE): a camera with a target faces it
/// and is then turned by the offset on top.
#[test]
fn update_between_categories_0x007d8610_turns_by_the_offset_after_the_re_aim() {
    let aiming = Actor {
        camera_target: Some(8),
        ..actor(7, vec![])
    };
    let actors = [aiming, actor(8, vec![])];
    let scene = Ctx {
        conversation: true,
        incoming: Vec3::new(30.0, 0.0, 0.0),
        ..cut(&actors, &Still)
    };
    let mut state = placed(Vec3::ZERO, Quat::IDENTITY);
    let mut player = camera_player();
    let target = Vec3::new(-4.0, 0.0, 0.0);
    update_between_categories(
        &scene,
        0,
        (49, 50),
        0.0,
        &[Some(Vec3::ZERO), Some(target)],
        &mut state,
        &mut player,
    );
    let aimed = camera_target_turn(Vec3::ZERO, target, Quat::IDENTITY);
    let expected = aimed * euler(30.0, 0.0, 0.0);
    let turn = state.orientation.expect("turned");
    assert!(same_turn(turn, expected), "{turn:?} {expected:?}");
}

/// `Actor::Advance` (0x007DA1E0) of actor 0 of `actors` at `t` over `host`, on an unturned stage with no look-ats,
/// `play_all` the step's flag.
fn advance_at(actors: &[Actor], host: &dyn Host, t: f32, play_all: bool, state: &mut ActorState) {
    advance(
        &cut(actors, host),
        0,
        t,
        play_all,
        &NOWHERE,
        state,
        &mut PlayerState::default(),
    );
}

/// A host whose every curve reads `value`, with no travel.
fn curves_at(value: f32) -> Travel {
    Travel {
        weight: value,
        position: Vec3::ZERO,
        orientation: Quat::IDENTITY,
    }
}

/// The stores at 0x007DA24E, 0x007DA255 and 0x007DA25C: the offset, skip and realign-start flags a step before left
/// are cleared, and nothing in this advance sets them again for an actor with no look-at.
#[test]
fn actor_advance_0x007da1e0_clears_the_look_at_flags_first() {
    let actors = [actor(7, vec![action(ActionKind::CameraFov, 10, 0.0, 5.0)])];
    let mut state = ActorState::default();
    state.realign.offset = true;
    state.realign.skip_test = true;
    state.realign.start = true;
    advance_at(&actors, &Still, 1.0, true, &mut state);
    assert!(!state.realign.offset && !state.realign.skip_test && !state.realign.start);
}

/// 0x007DA1F5..0x007DA23F: the link pose is released at each advance; with no LinkToActor live none holds after it.
#[test]
fn actor_advance_0x007da1e0_releases_the_link_each_time() {
    let actors = [actor(7, vec![action(ActionKind::CameraFov, 10, 0.0, 5.0)])];
    let mut state = ActorState {
        link: Some(Link {
            target: 8,
            node: -1,
            crust: false,
            offset: None,
        }),
        ..ActorState::default()
    };
    advance_at(&actors, &Still, 1.0, true, &mut state);
    assert_eq!(state.link, None);
}

/// The crossing before each action (CALL 0x007DA354, from -1 first) and the last one to 0x7FFFFFFF (CALL
/// 0x007DA4DC): a direct extended entry crosses 20 before a category-30 track sets the place, which the track then
/// replaces, but after a category-10 track, which it then moves on; an actor with no actions crosses all the same.
#[test]
fn actor_advance_0x007da1e0_crosses_between_the_actions_in_file_order() {
    let host = curves_at(2.0);
    let track = Vec3::new(2.0, 2.0, 2.0);
    for (category, expected) in [(30, track), (10, track + Vec3::new(1.0, 0.0, 0.0))] {
        let actors = [actor(7, vec![action(ActionKind::MoveSpline, category, 0.0, 5.0)])];
        let mut state = with_direct_entry();
        advance_at(&actors, &host, 1.0, true, &mut state);
        assert_eq!(state.position, Some(expected), "category {category}");
    }
    // A list that runs back below 20 crosses again: 30, 10, 30 crosses at the first and the third.
    let mut actors = [actor(
        7,
        vec![
            action(ActionKind::CameraFov, 30, 0.0, 5.0),
            action(ActionKind::CameraFov, 10, 0.0, 5.0),
            action(ActionKind::CameraFov, 30, 0.0, 5.0),
        ],
    )];
    let mut state = with_direct_entry();
    advance_at(&actors, &host, 1.0, true, &mut state);
    assert_eq!(state.position, Some(Vec3::new(2.0, 0.0, 0.0)), "two crossings of 20");
    // An unknown live action still crosses categories and consumes its first update.
    actors[0].actions[1].kind_type = u8::MAX;
    let mut unknown = with_direct_entry();
    advance_at(&actors, &host, 1.0, true, &mut unknown);
    assert_eq!(unknown.position, state.position);
    assert!(unknown.updated.contains(&1));

    let mut idle = with_direct_entry();
    advance_at(&[actor(7, vec![])], &host, 1.0, true, &mut idle);
    assert_eq!(
        idle.position,
        Some(Vec3::new(1.0, 0.0, 0.0)),
        "-1 to the end crosses 20"
    );
}

/// 0x007DA382..0x007DA395: an action whose start is past the time plus 1e-4 is not updated; at its start it is.
#[test]
fn actor_advance_0x007da1e0_updates_no_action_before_its_start() {
    let host = curves_at(45.0);
    for (start, updated) in [(1.0, true), (1.000_09, true), (1.0001, false), (2.0, false)] {
        let actors = [actor(7, vec![action(ActionKind::CameraFov, 10, start, 5.0)])];
        let mut state = ActorState::default();
        advance_at(&actors, &host, 1.0, true, &mut state);
        assert_eq!(state.fov.is_some(), updated, "start {start}");
    }
}

/// 0x007DA3C2..0x007DA3D5: an action is updated at its stop and within 1e-4 past it, not later.
#[test]
fn actor_advance_0x007da1e0_updates_an_action_up_to_its_stop() {
    let host = curves_at(45.0);
    let actors = [actor(7, vec![action(ActionKind::CameraFov, 10, 0.0, 1.0)])];
    for (t, updated) in [(1.0, true), (1.000_09, true), (1.0001, false), (1.5, false)] {
        let mut state = ActorState::default();
        advance_at(&actors, &host, t, true, &mut state);
        assert_eq!(state.fov.is_some(), updated, "t {t}");
    }
}

/// 0x007DA392 and 0x007DA3D5: a NaN start, stop or time is not live, so the action is not updated.
#[test]
fn actor_advance_0x007da1e0_updates_nothing_at_a_nan() {
    let host = curves_at(45.0);
    for (start, stop, t) in [(f32::NAN, 5.0, 1.0), (0.0, f32::NAN, 1.0), (0.0, 5.0, f32::NAN)] {
        let actors = [actor(7, vec![action(ActionKind::CameraFov, 10, start, stop)])];
        let mut state = ActorState::default();
        advance_at(&actors, &host, t, true, &mut state);
        assert_eq!(state.fov, None);
        assert!(state.updated.is_empty());
    }
}

/// 0x007DA3DB..0x007DA413: with the flag clear a Sound (slot 0x18 true) is left out and a CameraFov still updated;
/// with it set both are.
#[test]
fn actor_advance_0x007da1e0_a_seek_leaves_out_the_kinds_that_skip_when_seeking() {
    let host = curves_at(45.0);
    let actors = [actor(
        7,
        vec![
            action(ActionKind::Sound, 10, 0.0, 5.0),
            action(ActionKind::CameraFov, 10, 0.0, 5.0),
        ],
    )];
    let mut seek = ActorState::default();
    advance_at(&actors, &host, 1.0, false, &mut seek);
    assert_eq!(seek.updated, [1].into_iter().collect());
    assert_eq!(seek.fov, Some(45.0));
    let mut play = ActorState::default();
    advance_at(&actors, &host, 1.0, true, &mut play);
    assert_eq!(play.updated, [0, 1].into_iter().collect());
}

/// FSUB [EAX+0x4] at 0x007DA468: an update runs on its own time since its start. A shake from 1 reads its tables at
/// 0.5 s at the cut's 1.5 s, the 50th entry of a ramp, not the 150th.
#[test]
fn actor_advance_0x007da1e0_hands_each_update_its_time_since_its_start() {
    let mut x = action(ActionKind::Shake, 60, 1.0, 3.0);
    x.shake_type = SHAKE_MOVES;
    let actors = [actor(7, vec![x])];
    let ramp: Vec<f32> = (0..300u16).map(f32::from).collect();
    let host = Noisy(vec![ramp, vec![0.0; 300], vec![0.0; 300]]);
    let mut state = ActorState::default();
    advance_at(&actors, &host, 1.5, true, &mut state);
    let x = state.position.expect("shaken").x;
    assert!((49.0..=51.0).contains(&x), "{x}");
}

/// 0x007DA4AA: the first-update byte is cleared only for an action updated: one not live yet keeps it, and is first
/// updated at a later advance.
#[test]
fn actor_advance_0x007da1e0_marks_only_the_updated_actions() {
    let host = curves_at(45.0);
    let actors = [actor(
        7,
        vec![
            action(ActionKind::CameraFov, 10, 0.0, 5.0),
            action(ActionKind::CameraFov, 10, 3.0, 5.0),
        ],
    )];
    let mut state = ActorState::default();
    advance_at(&actors, &host, 1.0, true, &mut state);
    assert_eq!(state.updated, [0].into_iter().collect());
    advance_at(&actors, &host, 3.0, true, &mut state);
    assert_eq!(state.updated, [0, 1].into_iter().collect());
}

/// Multi-substep host: every curve returns `time`, and `room_at` encodes the integer X+Y+Z coordinate.
struct RampAndRooms;

impl FakeHost for RampAndRooms {
    fn value(&self, _actor: usize, _action: usize, curve: usize, time: f32) -> f32 {
        // Curve 0/1/2 = X/Y/Z. Use `time` for each axis; for actor 2's flat-Z test, handled by custom host below.
        let _ = curve;
        time
    }

    fn room_at(&self, place: Vec3) -> Option<i32> {
        Some((place.x.round() as i32) * 100 + (place.y.round() as i32) * 10 + (place.z.round() as i32))
    }
}

/// `CutscenePlayer::Step` (0x007DD4C0) over multiple substeps: actors run in `order`, the later actor's active camera
/// stands, and a later actor in the same substep observes an earlier actor's newly updated position.
#[test]
fn step_substeps_respects_actor_order_and_same_substep_position_visibility() {
    let mut cam_cut = action(ActionKind::MakeActiveCamera, 10, 2.0, 2.0);
    cam_cut.actor = 10;
    let mut target_cut = action(ActionKind::MakeActiveCamera, 10, 2.0, 2.0);
    target_cut.actor = 20;

    let camera = Actor {
        camera_target: Some(20),
        origin_position: Vec3::new(0.0, 0.0, 0.0),
        ..actor(10, vec![cam_cut])
    };
    let target = actor(20, vec![action(ActionKind::MoveSpline, 10, 0.0, 5.0), target_cut]);
    let actors = [camera, target];
    let ctx = cut(&actors, &RampAndRooms);

    // Order [1, 0]: target advances before camera in each substep, so camera wins MakeActiveCamera at t=2.0
    // and aims at target's t=2.0 position (2, 2, 2) within the same substep.
    let mut states_target_first = vec![ActorState::default(), ActorState::default()];
    let mut player_target_first = PlayerState::default();
    let mut positions = StepPositions::default();
    step_substeps(
        &ctx,
        &[1, 0],
        &[1.0, 2.0],
        true,
        &mut positions,
        &mut states_target_first,
        &mut player_target_first,
    );
    assert_eq!(player_target_first.camera_id, Some(10));
    let expected_at_2 = camera_target_turn(Vec3::ZERO, Vec3::new(2.0, 2.0, 2.0), Quat::IDENTITY);
    assert!(
        same_turn(states_target_first[0].orientation.expect("aimed"), expected_at_2),
        "camera after target sees target's new position at t=2.0"
    );

    // Order [0, 1]: camera advances before target, so target wins MakeActiveCamera at t=2.0 and camera at t=2.0
    // still sees target's position from the earlier substep t=1.0 (1, 1, 1).
    let mut states_cam_first = vec![ActorState::default(), ActorState::default()];
    let mut player_cam_first = PlayerState::default();
    step_substeps(
        &ctx,
        &[0, 1],
        &[1.0, 2.0],
        true,
        &mut positions,
        &mut states_cam_first,
        &mut player_cam_first,
    );
    assert_eq!(player_cam_first.camera_id, Some(20));
    let expected_at_1 = camera_target_turn(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), Quat::IDENTITY);
    assert!(
        same_turn(states_cam_first[0].orientation.expect("aimed"), expected_at_1),
        "camera before target sees target's previous-substep position at t=1.0"
    );
}

/// The room pass (0x007DD770) and pre-step realign reset in `step_substeps`:
/// - drawn actors with no room yet get their room even without moving;
/// - drawn actors with an existing room refresh it only when moved past `ROOM_MOVE_EPSILON` on all 3 axes;
/// - undrawn actors are never given a room;
/// - every actor's `realign.applied` flag is cleared at the start of the step.
#[test]
fn step_substeps_updates_rooms_for_drawn_actors_and_clears_realign_applied() {
    struct AxisMove;
    impl FakeHost for AxisMove {
        fn value(&self, actor: usize, _action: usize, curve: usize, time: f32) -> f32 {
            match actor {
                // Actor 1 moves along X, Y, Z to (2, 2, 2).
                1 => time,
                // Actor 2 moves along X and Y only (Z stays 0), so its room must stay unchanged.
                2 if curve < 2 => time,
                // Actor 3 (undrawn) moves along all axes, but stays without a room.
                3 => time,
                _ => 0.0,
            }
        }
        fn room_at(&self, place: Vec3) -> Option<i32> {
            Some((place.x.round() as i32) * 100 + (place.y.round() as i32) * 10 + (place.z.round() as i32))
        }
    }

    let actors = [
        Actor {
            origin_position: Vec3::new(1.0, 0.0, 0.0),
            ..actor(1, vec![])
        },
        actor(2, vec![action(ActionKind::MoveSpline, 10, 0.0, 5.0)]),
        actor(3, vec![action(ActionKind::MoveSpline, 10, 0.0, 5.0)]),
        actor(4, vec![action(ActionKind::MoveSpline, 10, 0.0, 5.0)]),
    ];
    let drawn = [true, true, true, false];
    let ctx = Ctx {
        drawn: &drawn,
        ..cut(&actors, &AxisMove)
    };
    let mut states = vec![
        ActorState {
            room: None,
            realign: Realign {
                applied: true,
                ..Realign::default()
            },
            ..ActorState::default()
        },
        ActorState {
            room: Some(7),
            ..ActorState::default()
        },
        ActorState {
            room: Some(9),
            ..ActorState::default()
        },
        ActorState {
            room: None,
            ..ActorState::default()
        },
    ];
    let mut player = PlayerState::default();
    let mut positions = StepPositions::default();
    step_substeps(
        &ctx,
        &[0, 1, 2, 3],
        &[1.0, 2.0],
        true,
        &mut positions,
        &mut states,
        &mut player,
    );

    assert!(!states[0].realign.applied, "pre-step realign.step() clears applied");
    assert_eq!(states[0].room, Some(100), "drawn actor with no room gets initial room");
    assert_eq!(
        states[1].room,
        Some(222),
        "drawn actor moving on all 3 axes refreshes room"
    );
    assert_eq!(
        states[2].room,
        Some(9),
        "drawn actor staying flat on Z keeps existing room"
    );
    assert_eq!(states[3].room, None, "undrawn actor is skipped by room pass");
}
