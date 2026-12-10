use super::super::animation::EXTEND_NEAR_END;
use super::super::{
    Action, Actor, ActorState, Ctx, PlayerState, WEIGHT_SCALE, cross_twenty, gad_update,
    remove_animations_not_covering, rotate_gad_delta,
};
use super::{
    FLAT, Flat, Still, Travel, action, actor, assert_at, assert_turned, gad_clip, near, run, same_turn, with_ctx,
};
use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::actor_gads::{Extended, Placed};
use crate::conversation::cutscene::tests_support::{FakeHost, UNTURNED, cut};
use crate::math::{Quat, Vec3};
use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;

/// `remove_animations_not_covering` at `t` over one actor of `actions`, the stage at the origin unturned.
fn not_covering(actions: Vec<Action>, state: &mut ActorState, t: f32) {
    let actors = [actor(7, actions)];
    let ctx = cut(&actors, &FLAT);
    remove_animations_not_covering(&ctx, 0, state, t);
}

/// 0x007D6080: a record whose window covers the time (start <= t < stop) is kept, the index moving on at
/// 0x007D6103, and its applied travel is left where it is.
#[test]
fn remove_animations_not_covering_0x007d6080_keeps_a_covering_record_and_its_travel() {
    let mut state = ActorState {
        position: Some(Vec3::new(5.0, 0.0, 0.0)),
        orientation: Some(Quat::IDENTITY),
        recorded: vec![0],
        applied: HashMap::from([(0, (Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY))]),
        ..ActorState::default()
    };
    not_covering(vec![gad_clip(1.0, 3.0, true, false, false)], &mut state, 2.0);
    assert_eq!(state.recorded, vec![0]);
    assert_eq!(state.position, Some(Vec3::new(5.0, 0.0, 0.0)));
    assert!(state.applied.contains_key(&0));
}

/// 0x007D6080 drops a record whose start is after the time (`time < start`, 0x007D60EC to 0x007D60F5), and keeps
/// one starting exactly at the time: the start is inclusive.
#[test]
fn remove_animations_not_covering_0x007d6080_drops_a_record_not_yet_started() {
    let actions = vec![
        gad_clip(2.5, 4.0, false, false, false),
        gad_clip(2.0, 4.0, false, false, false),
    ];
    let mut state = ActorState {
        recorded: vec![0, 1],
        ..ActorState::default()
    };
    not_covering(actions, &mut state, 2.0);
    assert_eq!(state.recorded, vec![1]);
}

/// 0x007D6080 drops a record whose stop is at or before the time (`stop <= time`, 0x007D60FA to 0x007D6101): the
/// end is exclusive, so a clip stopping exactly at the time goes.
#[test]
fn remove_animations_not_covering_0x007d6080_drops_a_record_at_or_past_its_stop() {
    let actions = vec![
        gad_clip(0.0, 2.0, false, false, false),
        gad_clip(0.0, 1.5, false, false, false),
        gad_clip(0.0, 2.5, false, false, false),
    ];
    let mut state = ActorState {
        recorded: vec![0, 1, 2],
        ..ActorState::default()
    };
    not_covering(actions, &mut state, 2.0);
    assert_eq!(state.recorded, vec![2]);
}

/// 0x007D6080 does not move its index past a removal (`RemoveAt` 0x007D6126, then back to 0x007D6093): records
/// leaving side by side are all dropped, and the kept ones stay in their order.
#[test]
fn remove_animations_not_covering_0x007d6080_drops_adjacent_records_and_keeps_the_order() {
    let actions = vec![
        gad_clip(0.0, 1.0, false, false, false),
        gad_clip(0.0, 9.0, false, false, false),
        gad_clip(0.0, 1.0, false, false, false),
        gad_clip(0.0, 1.0, false, false, false),
        gad_clip(0.0, 9.0, false, false, false),
        gad_clip(0.0, 1.0, false, false, false),
    ];
    let mut state = ActorState {
        recorded: vec![4, 0, 2, 3, 1, 5],
        ..ActorState::default()
    };
    not_covering(actions, &mut state, 5.0);
    assert_eq!(state.recorded, vec![4, 1]);
}

/// 0x007D6080 calls `UndoAppliedGad` (0x007D10B0, at 0x007D611E) for each dropped record: a PlayGad clip's last
/// direct step is taken back, the place less the delta and the turn times the conjugate of the applied turn.
#[test]
fn remove_animations_not_covering_0x007d6080_takes_back_a_dropped_clips_step() {
    let turn = Quat::from_rotation_z(0.4);
    let mut state = ActorState {
        position: Some(Vec3::new(5.0, 2.0, 1.0)),
        orientation: Some(Quat::from_rotation_z(1.0)),
        recorded: vec![0],
        applied: HashMap::from([(0, (Vec3::new(1.0, 2.0, 0.0), turn))]),
        ..ActorState::default()
    };
    not_covering(vec![gad_clip(0.0, 1.0, true, false, false)], &mut state, 1.0);
    assert!(state.recorded.is_empty());
    assert_at(state.position, Vec3::new(4.0, 0.0, 1.0));
    let got = state.orientation.unwrap().rotate(Vec3::new(1.0, 0.0, 0.0));
    assert!(
        near(got, Quat::from_rotation_z(0.6).rotate(Vec3::new(1.0, 0.0, 0.0))),
        "{got:?}"
    );
}

/// 0x007D6080's undo is `UndoAppliedGad`'s, which takes nothing back for a clip with ExtendGad (0x007D10D5): the
/// record goes, the place and the turn stay. (A clip with BlendGad never has a record: its step goes to the blend
/// list.)
#[test]
fn remove_animations_not_covering_0x007d6080_leaves_an_extended_clips_travel() {
    let mut state = ActorState {
        position: Some(Vec3::new(5.0, 0.0, 0.0)),
        orientation: Some(Quat::IDENTITY),
        recorded: vec![0],
        applied: HashMap::from([(0, (Vec3::new(1.0, 0.0, 0.0), Quat::from_rotation_z(0.5)))]),
        ..ActorState::default()
    };
    not_covering(vec![gad_clip(0.0, 1.0, true, false, true)], &mut state, 1.0);
    assert!(state.recorded.is_empty());
    assert_eq!(state.position, Some(Vec3::new(5.0, 0.0, 0.0)));
    assert_eq!(state.orientation, Some(Quat::IDENTITY));
}

/// 0x007D6080: the undo resets the action's applied travel (`ResetAppliedGad` CALL 0x007D113E), so a later pass
/// takes nothing back again, even with the record pushed anew.
#[test]
fn remove_animations_not_covering_0x007d6080_takes_a_step_back_once_only() {
    let mut state = ActorState {
        position: Some(Vec3::new(5.0, 0.0, 0.0)),
        orientation: Some(Quat::IDENTITY),
        recorded: vec![0],
        applied: HashMap::from([(0, (Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY))]),
        ..ActorState::default()
    };
    let clip = || vec![gad_clip(0.0, 1.0, true, false, false)];
    not_covering(clip(), &mut state, 1.0);
    assert_eq!(state.position, Some(Vec3::new(4.0, 0.0, 0.0)));
    assert!(!state.applied.contains_key(&0));
    state.recorded.push(0);
    not_covering(clip(), &mut state, 1.5);
    assert_eq!(state.position, Some(Vec3::new(4.0, 0.0, 0.0)));
}

/// `UndoAppliedGad` (0x007D10B0) from `RemoveAnimationsNotCovering` (0x007D6080): a clip left behind gives back the
/// travel it last applied directly, and the record is reset after (`ResetAppliedGad` CALL 0x007D113E), so a second
/// pass gives nothing back.
#[test]
fn undo_applied_gad_gives_the_travel_back_once() {
    let mut clip = action(ActionKind::PlayAnimation, 20, 0.0, 1.0);
    clip.play_gad = true;
    let actors = [actor(7, vec![clip])];
    let host = Flat {
        value: 0.0,
        ground: None,
    };
    let ctx = Ctx {
        actors: &actors,
        stage: (Vec3::ZERO, Quat::IDENTITY),
        henchman: None,
        auto_lift: 0.25,
        conversation: false,
        incoming: Vec3::ZERO,
        fps: 30.0,
        grid: None,
        light_occlusion: false,
        has_look_at: &[false],
        drawn: &[false],
        mapped: &[false],
        transition_clip: &[None],
        bound_at: &[None],
        host: &host,
    };
    let mut state = ActorState {
        position: Some(Vec3::new(3.0, 0.0, 0.0)),
        orientation: Some(Quat::IDENTITY),
        recorded: vec![0],
        ..ActorState::default()
    };
    state.applied.insert(0, (Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY));
    remove_animations_not_covering(&ctx, 0, &mut state, 2.0);
    assert_eq!(state.position, Some(Vec3::new(2.0, 0.0, 0.0)));
    assert!(state.applied.is_empty() && state.recorded.is_empty());
    state.recorded = vec![0];
    remove_animations_not_covering(&ctx, 0, &mut state, 2.0);
    assert_eq!(
        state.position,
        Some(Vec3::new(2.0, 0.0, 0.0)),
        "nothing given back twice"
    );
}

/// An extended GAD applied directly that turns the clips after it, of turn `orientation`.
fn future_gad(orientation: Quat) -> Extended {
    Extended {
        position: Vec3::ZERO,
        orientation,
        weight: None,
        future: true,
    }
}

/// `rotate_gad_delta` of `delta` for actor 0 of one, on a stage at the origin turned by `stage`, the henchman being
/// actor 0 or none, the actor bound standing turned `bound` (none for an unbound one).
fn gad_delta(henchman: bool, stage: Quat, bound: Option<Quat>, state: &ActorState, delta: Vec3) -> Vec3 {
    let actors = [actor(7, Vec::new())];
    let ctx = Ctx {
        stage: (Vec3::ZERO, stage),
        henchman: henchman.then_some(0),
        mapped: &[bound.is_some()],
        bound_at: &[bound.map(|q| (Vec3::ZERO, q))],
        ..cut(&actors, &FLAT)
    };
    rotate_gad_delta(&ctx, 0, state, delta)
}

/// 0x007D3C80: an actor that is not the henchman (the `JNZ` at 0x007D3C9F) has its delta turned by the extended
/// GADs' orientation alone (0x007D3CC9 to 0x007D3CE0), however it is itself turned.
#[test]
fn rotate_gad_delta_0x007d3c80_not_the_henchman_turns_by_the_extended_gads_alone() {
    let state = ActorState {
        orientation: Some(Quat::from_rotation_z(1.0)),
        extended: vec![future_gad(Quat::from_rotation_z(0.5))],
        ..ActorState::default()
    };
    let delta = Vec3::new(1.0, 2.0, 3.0);
    let got = gad_delta(false, Quat::IDENTITY, None, &state, delta);
    assert!(near(got, Quat::from_rotation_z(0.5).rotate(delta)), "{got:?}");
}

/// 0x007D3C80: with no extended GAD applied and the actor not the henchman, the delta comes back as it was.
#[test]
fn rotate_gad_delta_0x007d3c80_with_nothing_to_turn_by_keeps_the_delta() {
    let state = ActorState {
        orientation: Some(Quat::from_rotation_z(1.0)),
        ..ActorState::default()
    };
    let delta = Vec3::new(1.0, -2.0, 0.5);
    assert!(near(
        gad_delta(false, Quat::from_rotation_z(0.3), None, &state, delta),
        delta
    ));
}

/// 0x007D3C80: the henchman's delta is turned by its stage-local orientation, conj(stage) x its turn
/// (`GetStageLocalOrientation` 0x007CF6F0 at 0x007D3CA7): a henchman turned as the stage is has its delta unturned,
/// and one turned a quarter beyond the stage has it turned a quarter.
#[test]
fn rotate_gad_delta_0x007d3c80_turns_the_henchman_by_its_stage_local_orientation() {
    let stage = Quat::from_rotation_z(0.7);
    let delta = Vec3::new(1.0, 0.0, 0.0);
    let as_stage = ActorState {
        orientation: Some(stage),
        ..ActorState::default()
    };
    assert!(near(gad_delta(true, stage, None, &as_stage, delta), delta));
    let quarter = ActorState {
        orientation: Some(stage * Quat::from_rotation_z(FRAC_PI_2)),
        ..ActorState::default()
    };
    let got = gad_delta(true, stage, None, &quarter, delta);
    assert!(near(got, Vec3::new(0.0, 1.0, 0.0)), "{got:?}");
}

/// 0x007D3C80 turns the henchman's delta by its own turn first (stored at 0x007D3CBD) and then by the extended
/// GADs' (0x007D3CD4): a quarter about z then a quarter about x takes x to z, where the other order would give y.
#[test]
fn rotate_gad_delta_0x007d3c80_own_turn_comes_before_the_extended_gads() {
    let quarter = FRAC_PI_2;
    let state = ActorState {
        orientation: Some(Quat::from_rotation_z(quarter)),
        extended: vec![future_gad(Quat::from_rotation_x(quarter))],
        ..ActorState::default()
    };
    let got = gad_delta(true, Quat::IDENTITY, None, &state, Vec3::new(1.0, 0.0, 0.0));
    assert!(near(got, Vec3::new(0.0, 0.0, 1.0)), "{got:?}");
}

/// 0x007D3C80 reads the henchman's turn off its model (`GetOrientation` 0x007CDEA0 under 0x007CF6F0): with no track
/// or action having set its turn, a bound henchman is turned by how it stood when bound.
#[test]
fn rotate_gad_delta_0x007d3c80_a_henchman_no_track_has_turned_turns_by_where_it_stands() {
    let quarter = Quat::from_rotation_z(FRAC_PI_2);
    let got = gad_delta(
        true,
        Quat::IDENTITY,
        Some(quarter),
        &ActorState::default(),
        Vec3::new(1.0, 0.0, 0.0),
    );
    assert!(near(got, Vec3::new(0.0, 1.0, 0.0)), "{got:?}");
}

/// 0x007D3C80 reads the henchman's turn as its model has it now (`GetOrientation` 0x007CDEA0): once a track or
/// action has turned a bound henchman, that turn is the one used, not the one it was bound with.
#[test]
fn rotate_gad_delta_0x007d3c80_a_turn_set_since_binding_is_the_one_used() {
    let quarter = Quat::from_rotation_z(FRAC_PI_2);
    let state = ActorState {
        orientation: Some(quarter),
        ..ActorState::default()
    };
    let bound = Some(Quat::from_rotation_z(std::f32::consts::PI));
    let got = gad_delta(true, Quat::IDENTITY, bound, &state, Vec3::new(1.0, 0.0, 0.0));
    assert!(near(got, Vec3::new(0.0, 1.0, 0.0)), "{got:?}");
}

/// 0x007D3C80 only rotates (`Quaternion::RotateVector` 0x004CB6D0, twice): the delta keeps its length.
#[test]
fn rotate_gad_delta_0x007d3c80_keeps_the_deltas_length() {
    let state = ActorState {
        orientation: Some(Quat::from_yaw_pitch_roll(0.4, 1.1, -0.6)),
        extended: vec![future_gad(Quat::from_yaw_pitch_roll(-1.3, 0.2, 0.9))],
        ..ActorState::default()
    };
    let delta = Vec3::new(3.0, -4.0, 12.0);
    let got = gad_delta(true, Quat::from_rotation_z(0.3), None, &state, delta);
    assert!((got.length() - 13.0).abs() < 1e-4, "{got:?}");
}

/// 0x007DB400 and 0x007D6080: a live clip with PlayGad adds its key to a placed actor and records the clip; once
/// its window no longer covers the time the next animation's update drops the record.
#[test]
fn a_clips_travel_is_applied_and_its_record_dropped_when_its_window_is_left() {
    let mut first = action(ActionKind::PlayAnimation, 20, 0.0, 1.0);
    first.play_gad = true;
    let second = action(ActionKind::PlayAnimation, 20, 1.0, 2.0);
    let actors = [actor(7, vec![first, second])];
    let host = Flat { value: 100.0, ..FLAT };
    let mut state = ActorState {
        position: Some(Vec3::ZERO),
        orientation: Some(Quat::IDENTITY),
        ..ActorState::default()
    };
    let mut player = PlayerState::default();
    run(&actors, &host, 0.5, &mut state, &mut player);
    assert_eq!(state.position, Some(Vec3::new(1.0, 0.0, 0.0)));
    assert_eq!(state.recorded, vec![0]);
    // The crossing of 20 after the list reset the applied records (`ResetClipGads`), so leaving the window in a
    // later step drops the record without taking the travel back.
    run(&actors, &host, 1.5, &mut state, &mut player);
    assert_eq!(state.recorded, vec![1]);
    assert_eq!(state.position, Some(Vec3::new(1.0, 0.0, 0.0)));
}

/// A live BlendGad clip's update (`ApplyGadStep` 0x007D92E0 -> `AddBlendGad` 0x007D8180) at the cut's time 1 of a
/// clip from 0 to 2, over `host`, on a stage at the origin turned by `stage`, on `state`.
fn blend_step(host: &Travel, stage: Quat, state: &mut ActorState) {
    let actors = [actor(7, vec![gad_clip(0.0, 2.0, true, true, false)])];
    with_ctx(&actors, host, (Vec3::ZERO, stage), None, |ctx| {
        gad_update(ctx, 0, 0, 1.0, state);
    });
}

/// `ApplyBlendGads` 0x007D8240 reads the model's place and turn (`GetStageLocalPosition` CALL 0x007D842A,
/// `GetStageLocalOrientation` CALL 0x007D8456) and sets both (`SetStagePlace` 0x007D8448,
/// `SetStageLocalOrientation` 0x007D8474): an actor no track has placed moves from where it was bound; a list below
/// the minimum leaves it unset.
#[test]
fn apply_blend_gads_0x007d8240_starts_from_where_the_actor_stands() {
    let host = Still;
    let actors = [actor(7, vec![])];
    let bound = (Vec3::new(4.0, 5.0, 6.0), Quat::from_rotation_z(0.3));
    let q = Quat::from_rotation_x(0.5);
    let mut state = ActorState {
        blend: vec![(1.0, Vec3::new(1.0, 0.0, 0.0), q)],
        ..Default::default()
    };
    let capacity = state.blend.capacity();
    with_ctx(&actors, &host, UNTURNED, Some(bound), |ctx| {
        cross_twenty(ctx, 0, &mut state);
    });
    assert_at(state.position, Vec3::new(5.0, 5.0, 6.0));
    assert_turned(state.orientation, q * bound.1);
    assert!(state.blend.is_empty());
    assert_eq!(state.blend.capacity(), capacity);
    let mut state = ActorState {
        blend: vec![(0.0, Vec3::new(1.0, 0.0, 0.0), q)],
        ..Default::default()
    };
    let capacity = state.blend.capacity();
    with_ctx(&actors, &host, UNTURNED, Some(bound), |ctx| {
        cross_twenty(ctx, 0, &mut state);
    });
    assert_eq!(state.position, None);
    assert_eq!(state.orientation, None);
    assert!(state.blend.is_empty());
    assert_eq!(state.blend.capacity(), capacity);
}

/// `PUSH 0x0` at 0x007D8437 and 0x007D844D (storeBase 0): nothing sets the pose afresh, so a second crossing's list
/// moves the actor on from where the first left it, and no action's applied travel is recorded.
#[test]
fn apply_blend_gads_0x007d8240_adds_on_from_the_last_crossing() {
    let host = Still;
    let actors = [actor(7, vec![])];
    let bound = (Vec3::new(4.0, 5.0, 6.0), Quat::IDENTITY);
    let q = Quat::from_rotation_z(0.25);
    let mut state = ActorState::default();
    for _ in 0..2 {
        state.blend = vec![(1.0, Vec3::new(1.0, 0.0, 0.0), q)];
        with_ctx(&actors, &host, UNTURNED, Some(bound), |ctx| {
            cross_twenty(ctx, 0, &mut state);
        });
    }
    assert_at(state.position, Vec3::new(6.0, 5.0, 6.0));
    assert!(
        state
            .orientation
            .is_some_and(|o| same_turn(o, Quat::from_rotation_z(0.5))),
        "{:?}",
        state.orientation
    );
    assert!(state.applied.is_empty());
}

/// A direct step (`ApplyGadStep` 0x007D92E0, no BlendGad) at the cut's time 1 of a clip from 0 to 2 of the actor
/// `who`, over `host`, on the stage `stage`, the actor bound standing at `bound`.
fn direct_step(who: &Actor, host: &Travel, stage: (Vec3, Quat), bound: Option<(Vec3, Quat)>, state: &mut ActorState) {
    let actors = [Actor {
        actions: vec![gad_clip(0.0, 2.0, true, false, false)],
        ..who.clone()
    }];
    with_ctx(&actors, host, stage, bound, |ctx| gad_update(ctx, 0, 0, 1.0, state));
}

/// A host of curve 0 at 100 and travel `position` and `orientation`.
fn travel(position: Vec3, orientation: Quat) -> Travel {
    Travel {
        weight: 100.0,
        position,
        orientation,
    }
}

/// 0x007D9384: the sampled position is turned by `RotateGadDelta` (0x007D3C80) before either branch, so the blend
/// record and the direct move both carry the turned delta (here by an extended GAD applied directly, a quarter
/// about z).
#[test]
fn apply_gad_step_0x007d92e0_turns_the_delta_before_either_branch() {
    let quarter = Quat::from_rotation_z(FRAC_PI_2);
    let host = travel(Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY);
    let mut blended = ActorState {
        extended: vec![future_gad(quarter)],
        ..Default::default()
    };
    blend_step(&host, Quat::IDENTITY, &mut blended);
    assert!(
        near(blended.blend[0].1, Vec3::new(0.0, 1.0, 0.0)),
        "{:?}",
        blended.blend
    );
    let mut direct = ActorState {
        position: Some(Vec3::ZERO),
        orientation: Some(Quat::IDENTITY),
        extended: vec![future_gad(quarter)],
        ..Default::default()
    };
    direct_step(&actor(7, Vec::new()), &host, UNTURNED, None, &mut direct);
    assert_at(direct.position, Vec3::new(0.0, 1.0, 0.0));
}

/// 0x007D9389..0x007D9390, CALL 0x007D943C: with BlendGad (+0x81) the step only goes on the blend list, with the
/// caller's weight; the actor's place and turn are left and no applied record is written.
#[test]
fn apply_gad_step_0x007d92e0_with_blend_gad_only_adds_to_the_blend_list() {
    let host = Travel {
        weight: 40.0,
        position: Vec3::new(1.0, 2.0, 3.0),
        orientation: Quat::from_rotation_z(0.5),
    };
    let place = Vec3::new(5.0, 6.0, 7.0);
    let turn = Quat::from_rotation_x(0.2);
    let mut state = ActorState {
        position: Some(place),
        orientation: Some(turn),
        ..Default::default()
    };
    blend_step(&host, Quat::IDENTITY, &mut state);
    assert_eq!(state.position, Some(place));
    assert_eq!(state.orientation, Some(turn));
    assert!(state.applied.is_empty(), "no applied record");
    assert_eq!(state.blend.len(), 1);
    assert_eq!(state.blend[0].0, 40.0 / WEIGHT_SCALE);
}

/// 0x007D939E..0x007D93BD: without BlendGad the stage-local place gains the delta and is set back through
/// `SetStagePlace`, so in the world the place moves by the delta turned by the stage.
#[test]
fn apply_gad_step_0x007d92e0_moves_the_place_by_the_delta_in_the_stages_frame() {
    let stage = (Vec3::new(10.0, 0.0, 0.0), Quat::from_rotation_z(FRAC_PI_2));
    let host = travel(Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY);
    let mut state = ActorState {
        position: Some(Vec3::new(10.0, 0.0, 0.0)),
        orientation: Some(Quat::IDENTITY),
        ..Default::default()
    };
    direct_step(&actor(7, Vec::new()), &host, stage, None, &mut state);
    // (1, 0, 0) along the stage's x, which is the world's y.
    assert_at(state.position, Vec3::new(10.0, 1.0, 0.0));
}

/// 0x007D93D1..0x007D93E8: without BlendGad the stage-local turn is multiplied by the key, the local turn first,
/// and set back, so the world turn is the current one times the key on the right, on a turned stage too.
#[test]
fn apply_gad_step_0x007d92e0_turns_the_actor_by_the_key_on_the_right() {
    let stage = (Vec3::ZERO, Quat::from_rotation_z(1.0));
    let key = Quat::from_rotation_z(0.3);
    let current = Quat::from_rotation_x(0.7);
    let host = travel(Vec3::ZERO, key);
    let mut state = ActorState {
        position: Some(Vec3::ZERO),
        orientation: Some(current),
        ..Default::default()
    };
    direct_step(&actor(7, Vec::new()), &host, stage, None, &mut state);
    let turn = state.orientation.unwrap_or(Quat::IDENTITY);
    assert!(same_turn(turn, current * key), "{turn:?}");
    assert!(!same_turn(turn, key * current), "the key is on the right");
}

/// 0x007D939E, 0x007D93D1: the step reads the place and turn off the model, so an actor no track has placed travels
/// from where it stands: a figure from where its origin drew it on the stage, a bound creature from where it was
/// bound.
#[test]
fn apply_gad_step_0x007d92e0_an_unplaced_actor_travels_from_where_it_stands() {
    let key = Quat::from_rotation_z(0.3);
    let host = travel(Vec3::new(1.0, 0.0, 0.0), key);
    let stage = (Vec3::new(10.0, 0.0, 0.0), Quat::IDENTITY);
    let figure = Actor {
        origin_position: Vec3::new(2.0, 0.0, 0.0),
        ..actor(7, Vec::new())
    };
    let mut state = ActorState::default();
    direct_step(&figure, &host, stage, None, &mut state);
    assert_at(state.position, Vec3::new(13.0, 0.0, 0.0));
    assert_turned(state.orientation, key);

    let bound_turn = Quat::from_rotation_x(0.4);
    let mut state = ActorState::default();
    direct_step(
        &figure,
        &host,
        stage,
        Some((Vec3::new(5.0, 5.0, 0.0), bound_turn)),
        &mut state,
    );
    assert_at(state.position, Vec3::new(6.0, 5.0, 0.0));
    assert_turned(state.orientation, bound_turn * key);
}

/// `PUSH 0x0` at 0x007D93AB and 0x007D93C5 (storeBase 0): nothing resets the pose first, so each direct step adds
/// on what the actor has, and over no track the place climbs by the key at every update.
#[test]
fn apply_gad_step_0x007d92e0_steps_accumulate_over_no_track() {
    let host = travel(Vec3::new(1.0, 0.0, 0.0), Quat::from_rotation_z(0.25));
    let mut state = ActorState {
        position: Some(Vec3::ZERO),
        orientation: Some(Quat::IDENTITY),
        ..Default::default()
    };
    for _ in 0..3 {
        direct_step(&actor(7, Vec::new()), &host, UNTURNED, None, &mut state);
    }
    assert_at(state.position, Vec3::new(3.0, 0.0, 0.0));
    let turn = state.orientation.unwrap_or(Quat::IDENTITY);
    assert!(same_turn(turn, Quat::from_rotation_z(0.75)), "{turn:?}");
}

/// 0x007D93F6..0x007D941B: a direct step keeps its delta and key as the action's applied record, which
/// `UndoAppliedGad` (0x007D10B0) takes back when `RemoveAnimationsNotCovering` drops the clip at its stop.
#[test]
fn apply_gad_step_0x007d92e0_keeps_the_step_as_the_applied_record_an_undo_takes_back() {
    let key = Quat::from_rotation_z(0.3);
    let host = travel(Vec3::new(1.0, 2.0, 0.0), key);
    let start = Vec3::new(4.0, 0.0, 0.0);
    let mut state = ActorState {
        position: Some(start),
        orientation: Some(Quat::IDENTITY),
        recorded: vec![0],
        ..Default::default()
    };
    let actors = [actor(7, vec![gad_clip(0.0, 2.0, true, false, false)])];
    with_ctx(&actors, &host, UNTURNED, None, |ctx| {
        gad_update(ctx, 0, 0, 1.0, &mut state);
        let (moved, turn) = state.applied[&0];
        assert!(near(moved, Vec3::new(1.0, 2.0, 0.0)), "{moved:?}");
        assert!(same_turn(turn, key), "{turn:?}");
        // At its stop the clip no longer covers the time: the step is taken back.
        remove_animations_not_covering(ctx, 0, &mut state, 2.0);
    });
    assert_at(state.position, start);
    assert_turned(state.orientation, Quat::IDENTITY);
    assert!(state.applied.is_empty());
}

/// 0x007D9375..0x007D943C: the four floats `SampleRotationKeys` writes go as they are to `Multiply` (CALL
/// 0x007D93DC), to the applied record (+0xA0, 0x007D93FD..0x007D941B) and to `AddBlendGad` (CALL 0x007D943C): a key
/// of length 2 is not brought to length 1 on any of the three.
#[test]
fn apply_gad_step_0x007d92e0_uses_the_sampled_key_unnormalised() {
    let key = Quat::from_xyzw(0.0, 0.0, 0.0, 2.0);
    let host = travel(Vec3::ZERO, key);
    let mut direct = ActorState {
        position: Some(Vec3::ZERO),
        orientation: Some(Quat::IDENTITY),
        ..Default::default()
    };
    direct_step(&actor(7, Vec::new()), &host, UNTURNED, None, &mut direct);
    let turn = direct.orientation.unwrap_or(Quat::IDENTITY).to_array();
    assert!((turn[3] - 2.0).abs() < 1e-5, "{turn:?}");
    assert_eq!(direct.applied[&0].1, key);
    let mut blended = ActorState::default();
    blend_step(&host, Quat::IDENTITY, &mut blended);
    assert_eq!(blended.blend[0].2, key);
}

/// A host whose clip travel at a time is that time along x and that angle about z; curve 0 reads 100.
struct Clock;

impl FakeHost for Clock {
    fn value(&self, _: usize, _: usize, _: usize, _: f32) -> f32 {
        100.0
    }
    fn travel_at(&self, _: usize, _: usize, time: f32) -> (Option<Vec3>, Option<Quat>) {
        (Some(Vec3::new(time, 0.0, 0.0)), Some(Quat::from_rotation_z(time)))
    }
}

/// 0x007D9308, 0x007D934D: both lists are sampled at the one `tLocal` the caller passes (`FLD [EBP + 0x8]` twice),
/// the time of the update that runs the step: the host, which takes the clip's start off the cut's time, is asked
/// for the position and the orientation at the update's own time, not an earlier step's.
#[test]
fn apply_gad_step_0x007d92e0_samples_both_keys_at_the_updates_time() {
    let actors = [actor(7, vec![gad_clip(0.0, 2.0, true, false, false)])];
    for time in [0.5, 1.25] {
        let mut state = ActorState {
            position: Some(Vec3::ZERO),
            orientation: Some(Quat::IDENTITY),
            ..Default::default()
        };
        with_ctx(&actors, &Clock, UNTURNED, None, |ctx| {
            gad_update(ctx, 0, 0, time, &mut state);
        });
        assert_at(state.position, Vec3::new(time, 0.0, 0.0));
        assert!(
            state
                .orientation
                .is_some_and(|o| same_turn(o, Quat::from_rotation_z(time))),
            "{:?}",
            state.orientation
        );
    }
}

/// A host whose curve 0 reads `weight`, whose travel at any time is `live` and whose lists' last keys are `last`.
struct Ending {
    weight: f32,
    live: (Vec3, Quat),
    last: (Vec3, Quat),
}

impl FakeHost for Ending {
    fn value(&self, _: usize, _: usize, _: usize, _: f32) -> f32 {
        self.weight
    }
    fn travel_at(&self, _: usize, _: usize, _: f32) -> (Option<Vec3>, Option<Quat>) {
        (Some(self.live.0), Some(self.live.1))
    }
    fn travel_last_keys(&self, _: usize, _: usize) -> (Option<Vec3>, Option<Quat>) {
        (Some(self.last.0), Some(self.last.1))
    }
}

/// A host of curve 0 at 40, live travel far from the last keys `position` and `orientation`.
fn ending(position: Vec3, orientation: Quat) -> Ending {
    Ending {
        weight: 40.0,
        live: (Vec3::new(9.0, 9.0, 9.0), Quat::from_rotation_x(1.0)),
        last: (position, orientation),
    }
}

/// The update at the cut's time `t` of an ExtendGad clip from 0 to 2 with BlendGad and ApplyFutureGads as given,
/// over `host`, on a stage at the origin unturned (`AddExtendedGadAtEnd` 0x007D9450 once `t` is at its end).
fn end_step(host: &Ending, blend: bool, future: bool, t: f32, state: &mut ActorState) {
    let actors = [actor(
        7,
        vec![Action {
            apply_future_gads: future,
            ..gad_clip(0.0, 2.0, true, blend, true)
        }],
    )];
    with_ctx(&actors, host, UNTURNED, None, |ctx| gad_update(ctx, 0, 0, t, state));
}

/// 0x007D9485..0x007D94C0: the entry's position is the position list's last key, whatever its time and the step's:
/// at the stop, and at a step just short of it (within [`EXTEND_NEAR_END`]), not the travel sampled there.
#[test]
fn add_extended_gad_at_end_0x007d9450_stores_the_last_key_not_the_travel_at_the_time() {
    let host = ending(Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY);
    for t in [2.0, 2.0 - EXTEND_NEAR_END / 2.0] {
        let mut state = ActorState::default();
        end_step(&host, false, false, t, &mut state);
        assert_eq!(state.extended.len(), 1, "at {t}");
        assert!(
            near(state.extended[0].position, Vec3::new(1.0, 2.0, 3.0)),
            "{:?}",
            state.extended[0]
        );
    }
}

/// CALL 0x007D956D: the last key's position is turned by `RotateGadDelta` (0x007D3C80) before it is stored, here by
/// an earlier direct entry with ApplyFutureGads, a quarter about z.
#[test]
fn add_extended_gad_at_end_0x007d9450_turns_the_position_by_rotate_gad_delta() {
    let host = ending(Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY);
    let mut state = ActorState {
        extended: vec![future_gad(Quat::from_rotation_z(FRAC_PI_2))],
        ..Default::default()
    };
    end_step(&host, false, false, 2.0, &mut state);
    assert_eq!(state.extended.len(), 2);
    assert!(
        near(state.extended[1].position, Vec3::new(0.0, 1.0, 0.0)),
        "{:?}",
        state.extended[1]
    );
}

/// 0x007D9504..0x007D955A: the entry's orientation is the orientation list's last four floats as stored, neither
/// normalised nor turned.
#[test]
fn add_extended_gad_at_end_0x007d9450_keeps_the_last_orientation_as_stored() {
    let stored = Quat::from_xyzw(0.0, 0.0, 0.6, 0.9);
    let host = ending(Vec3::ZERO, stored);
    let mut state = ActorState {
        orientation: Some(Quat::from_rotation_z(1.0)),
        ..Default::default()
    };
    end_step(&host, false, false, 2.0, &mut state);
    assert_eq!(state.extended[0].orientation, stored);
}

/// 0x007D9572..0x007D9580: with BlendGad the entry's weight is the caller's (curve 0 over [`WEIGHT_SCALE`],
/// clamped); without it the weight is -1 (0x00AE2E00), here none: an entry added directly at the crossing.
#[test]
fn add_extended_gad_at_end_0x007d9450_weights_by_blend_gad() {
    let host = ending(Vec3::ZERO, Quat::IDENTITY);
    let mut blended = ActorState::default();
    end_step(&host, true, false, 2.0, &mut blended);
    assert_eq!(blended.extended[0].weight, Some(40.0 / WEIGHT_SCALE));
    let mut direct = ActorState::default();
    end_step(&host, false, false, 2.0, &mut direct);
    assert_eq!(direct.extended[0].weight, None);
}

/// 0x007D9586: the entry carries the action's ApplyFutureGads (+0x83).
#[test]
fn add_extended_gad_at_end_0x007d9450_carries_apply_future_gads() {
    let host = ending(Vec3::ZERO, Quat::IDENTITY);
    for future in [false, true] {
        let mut state = ActorState::default();
        end_step(&host, false, future, 2.0, &mut state);
        assert_eq!(state.extended[0].future, future);
    }
}

/// CALL 0x007D95A7 (`AddExtendedGad` 0x007D81E0, push_back CALL 0x007D6F50; the record as handed, 0x007D81EB to
/// 0x007D8233): the entry goes on the end of the extended list, after those there, and the actor's place and turn
/// are left (the entry is applied at the crossing of category 20). The caller makes it once (+0x84): a later update
/// at the end adds nothing more.
#[test]
fn add_extended_gad_at_end_0x007d9450_appends_once_and_leaves_the_pose() {
    let host = ending(Vec3::new(1.0, 0.0, 0.0), Quat::from_rotation_z(0.3));
    let entry = |z: f32, weight: Option<f32>, future: bool| Extended {
        position: Vec3::new(0.0, 0.0, z),
        orientation: Quat::from_rotation_y(z),
        weight,
        future,
    };
    let earlier = [entry(5.0, Some(0.5), false), entry(6.0, Some(0.25), true)];
    let place = Vec3::new(4.0, 0.0, 0.0);
    let turn = Quat::from_rotation_x(0.2);
    let mut state = ActorState {
        position: Some(place),
        orientation: Some(turn),
        extended: earlier.to_vec(),
        ..Default::default()
    };
    end_step(&host, false, false, 2.0, &mut state);
    assert_eq!(state.extended.len(), 3);
    // The entries already there stay as they were, in their order.
    for (kept, was) in state.extended.iter().zip(&earlier) {
        assert_eq!(kept.position, was.position);
        assert_eq!(kept.orientation, was.orientation);
        assert_eq!(kept.weight, was.weight);
        assert_eq!(kept.future, was.future);
    }
    assert!(
        near(state.extended[2].position, Vec3::new(1.0, 0.0, 0.0)),
        "the new one last"
    );
    assert_eq!(state.position, Some(place));
    assert_eq!(state.orientation, Some(turn));
    assert!(state.blend.is_empty() && state.applied.is_empty(), "no live step");
    end_step(&host, false, false, 2.0, &mut state);
    assert_eq!(state.extended.len(), 3, "made once");
}

/// 0x007D8187..0x007D818B: the record's weight (+0x0) is the one its caller passes, stored as it is; the caller's
/// weight is curve 0 over [`WEIGHT_SCALE`], and AddBlendGad neither clamps nor rescales it further.
#[test]
fn add_blend_gad_0x007d8180_keeps_the_weight_given() {
    let host = Travel {
        weight: 50.0,
        position: Vec3::new(1.0, 2.0, 3.0),
        orientation: Quat::IDENTITY,
    };
    let mut state = ActorState {
        position: Some(Vec3::new(4.0, 0.0, 0.0)),
        orientation: Some(Quat::IDENTITY),
        ..Default::default()
    };
    blend_step(&host, Quat::IDENTITY, &mut state);
    assert_eq!(state.blend.len(), 1);
    assert_eq!(state.blend[0].0, 50.0 / WEIGHT_SCALE);
    // The record only goes on the list: the place is not moved until the crossing of category 20.
    assert_eq!(state.position, Some(Vec3::new(4.0, 0.0, 0.0)));
    assert_eq!(state.orientation, Some(Quat::IDENTITY));
}

/// 0x007D81B8..0x007D81CC: the record's position (+0x4..+0xC) is the caller's x, y, z as given, not turned by the
/// stage: the stage's turn is applied when the list is resolved (`ApplyBlendGads` 0x007D8240).
#[test]
fn add_blend_gad_0x007d8180_keeps_the_position_unturned_by_the_stage() {
    let host = Travel {
        weight: 100.0,
        position: Vec3::new(1.0, 0.0, 0.0),
        orientation: Quat::IDENTITY,
    };
    let mut state = ActorState::default();
    blend_step(&host, Quat::from_rotation_z(FRAC_PI_2), &mut state);
    assert_eq!(state.blend.len(), 1);
    assert!(
        near(state.blend[0].1, Vec3::new(1.0, 0.0, 0.0)),
        "{:?}",
        state.blend[0].1
    );
}

/// 0x007D8194..0x007D81B4: the record's orientation (+0x10..+0x1C) is the caller's x, y, z, w as given.
#[test]
fn add_blend_gad_0x007d8180_keeps_the_orientation_given() {
    let turn = Quat::from_rotation_z(0.3);
    let host = Travel {
        weight: 100.0,
        position: Vec3::ZERO,
        orientation: turn,
    };
    let mut state = ActorState::default();
    blend_step(&host, Quat::IDENTITY, &mut state);
    assert_eq!(state.blend.len(), 1);
    assert!(same_turn(state.blend[0].2, turn), "{:?}", state.blend[0].2);
}

/// CALL 0x007D6F50 (`push_back` on this+0x538): the record goes on the end of the list, after the records already
/// there, which are kept as they were.
#[test]
fn add_blend_gad_0x007d8180_appends_after_the_records_already_there() {
    let earlier = (0.25, Vec3::new(9.0, 0.0, 0.0), Quat::from_rotation_x(0.1));
    let host = Travel {
        weight: 100.0,
        position: Vec3::new(0.0, 1.0, 0.0),
        orientation: Quat::IDENTITY,
    };
    let mut state = ActorState {
        blend: vec![earlier],
        ..Default::default()
    };
    blend_step(&host, Quat::IDENTITY, &mut state);
    assert_eq!(state.blend.len(), 2);
    assert_eq!(state.blend[0], earlier);
    assert_eq!(state.blend[1].0, 1.0);
    assert!(near(state.blend[1].1, Vec3::new(0.0, 1.0, 0.0)));
    // A second step adds a second record after them both.
    blend_step(&host, Quat::IDENTITY, &mut state);
    assert_eq!(state.blend.len(), 3);
    assert_eq!(state.blend[0], earlier);
}

/// `ApplyExtendedGads` 0x007D84A0 calls AddBlendGad for an extended entry with a weight of 0 or more, so it joins
/// the live clips' records on the list and the crossing (`ApplyBlendGads` 0x007D8240) shares the move by each
/// weight over their sum, every position turned by the stage there.
#[test]
fn add_blend_gad_0x007d8180_an_extended_entry_blends_with_the_live_records() {
    let quarter = Quat::from_rotation_z(FRAC_PI_2);
    let mut placed = Some(Placed {
        position: Vec3::ZERO,
        orientation: Quat::IDENTITY,
    });
    let extended = [Extended {
        position: Vec3::new(0.0, 4.0, 0.0),
        orientation: Quat::IDENTITY,
        weight: Some(1.0),
        future: false,
    }];
    let mut blend = vec![(3.0, Vec3::new(4.0, 0.0, 0.0), Quat::IDENTITY)];
    crate::conversation::cutscene::actor_gads::cross_twenty(&mut placed, quarter, &extended, &mut blend);
    // Live (4, 0, 0) at 3/4 and extended (0, 4, 0) at 1/4: (3, 1, 0), turned a quarter about z: (-1, 3, 0).
    let p = placed.map(|p| p.position);
    assert!(p.is_some_and(|p| near(p, Vec3::new(-1.0, 3.0, 0.0))), "{p:?}");
    assert!(blend.is_empty(), "the crossing clears the list");
}
