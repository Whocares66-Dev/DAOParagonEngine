use super::super::action_update::{SHAKE_MOVES, SHAKE_TURNS};
use super::super::{Actor, ActorState, Ctx, PlayerState, shake};
use super::{Noisy, action, actor, assert_at, placed, same_turn};
use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::euler;
use crate::conversation::cutscene::tests_support::UNTURNED;
use crate::conversation::cutscene::tests_support::cut;
use crate::math::{Quat, Vec3};
use crate::rendering::lights::subset::NO_CELL_SUBSET;
use std::f32::consts::FRAC_PI_2;

/// Fixture: the shaking actor's id.
const SHAKER: u32 = 7;

/// A shake of `kind` from 0 to 1 s on actor [`SHAKER`], its origin at `origin`.
fn shaker(kind: u8, origin: Vec3) -> Actor {
    let mut x = action(ActionKind::Shake, 60, 0.0, 1.0);
    x.shake_type = kind;
    let mut a = actor(SHAKER, vec![x]);
    a.origin_position = origin;
    a
}

/// Tables that hold the same three values all along.
fn steady(v: Vec3) -> Noisy {
    Noisy(vec![vec![v.x; 200], vec![v.y; 200], vec![v.z; 200]])
}

/// Where a shake is run: the stage, where the actor was bound, whether the cut is a line's.
#[derive(Clone, Copy)]
struct Scene {
    stage: (Vec3, Quat),
    bound: Option<(Vec3, Quat)>,
    conversation: bool,
}

/// A scene on `stage`, its actor not bound, outside a conversation.
fn on(stage: (Vec3, Quat)) -> Scene {
    Scene {
        stage,
        bound: None,
        conversation: false,
    }
}

/// An unturned stage, its actor bound where `bound` says.
fn bound_on(bound: Option<(Vec3, Quat)>) -> Scene {
    Scene { bound, ..on(UNTURNED) }
}

/// An unturned stage in a line's cut.
fn talking() -> Scene {
    Scene {
        conversation: true,
        ..on(UNTURNED)
    }
}

/// `ActionShake::Update` (0x007D0ED0) of the one actor at `t`, in `scene`.
fn shake_at(actor: &Actor, host: &Noisy, scene: Scene, t: f32, state: &mut ActorState, player: &mut PlayerState) {
    let Scene {
        stage,
        bound,
        conversation,
    } = scene;
    let actors = std::slice::from_ref(actor);
    let ctx = Ctx {
        stage,
        conversation,
        mapped: &[bound.is_some()],
        bound_at: &[bound],
        ..cut(actors, host)
    };
    shake(&ctx, 0, 0, t, state, player);
}

/// 0x007D0EEF..0x007D0EF6: live while tLocal <= stop - start, the end included; past it nothing.
#[test]
fn a_shake_acts_up_to_and_at_its_length() {
    let a = shaker(SHAKE_MOVES, Vec3::ZERO);
    let host = steady(Vec3::new(1.0, 0.0, 0.0));
    let mut player = PlayerState::default();
    let mut at_end = placed(Vec3::ZERO, Quat::IDENTITY);
    shake_at(&a, &host, on(UNTURNED), 1.0, &mut at_end, &mut player);
    assert_eq!(at_end.position, Some(Vec3::new(1.0, 0.0, 0.0)));
    let mut past = placed(Vec3::ZERO, Quat::IDENTITY);
    shake_at(&a, &host, on(UNTURNED), 1.001, &mut past, &mut player);
    assert_eq!(past.position, Some(Vec3::ZERO));
}

/// 0x007D0F35..0x007D0FC5: each table read at trunc(tLocal / 0.01), the first x, the second y, the third z.
#[test]
fn a_shake_reads_each_table_at_the_truncated_hundredth() {
    let a = shaker(SHAKE_MOVES, Vec3::ZERO);
    let ramp = |k: f32| (0..200).map(|i| i as f32 * k).collect::<Vec<_>>();
    let host = Noisy(vec![ramp(1.0), ramp(10.0), ramp(100.0)]);
    let mut state = placed(Vec3::ZERO, Quat::IDENTITY);
    let mut player = PlayerState::default();
    shake_at(&a, &host, on(UNTURNED), 0.257, &mut state, &mut player);
    assert_eq!(state.position, Some(Vec3::new(25.0, 250.0, 2500.0)));
}

/// 0x007D0FF8..0x007D1020: a type 1 turn is the stage-local turn times FromYawPitchRoll of the values, set back
/// through the stage: the old world turn times the shake's, on the right.
#[test]
fn a_turning_shake_multiplies_its_turn_on_the_right() {
    let a = shaker(SHAKE_TURNS, Vec3::ZERO);
    let host = steady(Vec3::new(10.0, 20.0, 5.0));
    let stage = (Vec3::new(3.0, 1.0, 0.0), Quat::from_yaw_pitch_roll(30.0, 10.0, 0.0));
    let old = Quat::from_yaw_pitch_roll(-40.0, 0.0, 15.0);
    let mut state = placed(Vec3::ZERO, old);
    let mut player = PlayerState::default();
    shake_at(&a, &host, on(stage), 0.5, &mut state, &mut player);
    let turn = state.orientation.unwrap();
    let shaken = euler(10.0, 20.0, 5.0);
    assert!(same_turn(turn, old * shaken), "{turn:?}");
    assert!(!same_turn(turn, shaken * old), "{turn:?}");
    assert_eq!(state.position, Some(Vec3::ZERO), "a turn leaves the place");
}

/// 0x007D1063..0x007D108A: a type 2 move adds the values to the stage-local place, so the world move is them turned
/// by the stage.
#[test]
fn a_moving_shake_moves_in_the_stages_frame() {
    let a = shaker(SHAKE_MOVES, Vec3::ZERO);
    let host = steady(Vec3::new(1.0, 0.0, 0.0));
    let stage = (Vec3::new(5.0, 0.0, 0.0), Quat::from_rotation_z(FRAC_PI_2));
    let mut state = placed(Vec3::new(2.0, 3.0, 4.0), Quat::IDENTITY);
    let mut player = PlayerState::default();
    shake_at(&a, &host, on(stage), 0.5, &mut state, &mut player);
    assert_at(state.position, Vec3::new(2.0, 4.0, 4.0));
    assert_eq!(state.orientation, Some(Quat::IDENTITY), "a move leaves the turn");
}

/// 0x007D1009 and 0x007D106B read the model: an actor no track has placed shakes from its bound pose, else from its
/// origin drawn on the stage.
#[test]
fn a_shake_starts_from_where_the_actor_stands() {
    let host = steady(Vec3::new(1.0, 0.0, 0.0));
    let mut player = PlayerState::default();
    let moves = shaker(SHAKE_MOVES, Vec3::new(2.0, 0.0, 0.0));
    let bound = Some((Vec3::new(4.0, 5.0, 6.0), Quat::from_rotation_z(0.5)));
    let mut state = ActorState::default();
    shake_at(&moves, &host, bound_on(bound), 0.5, &mut state, &mut player);
    assert_at(state.position, Vec3::new(5.0, 5.0, 6.0));
    let mut drawn = ActorState::default();
    let stage = (Vec3::new(10.0, 0.0, 0.0), Quat::IDENTITY);
    shake_at(&moves, &host, on(stage), 0.5, &mut drawn, &mut player);
    assert_at(drawn.position, Vec3::new(13.0, 0.0, 0.0));
    let turns = shaker(SHAKE_TURNS, Vec3::ZERO);
    let yaw = steady(Vec3::new(10.0, 0.0, 0.0));
    let mut turned = ActorState::default();
    shake_at(&turns, &yaw, bound_on(bound), 0.5, &mut turned, &mut player);
    let expect = Quat::from_rotation_z(0.5) * euler(10.0, 0.0, 0.0);
    assert!(
        same_turn(turned.orientation.unwrap(), expect),
        "{:?}",
        turned.orientation
    );
}

/// storeBase 0 (0x007D0FDB, 0x007D107B): with nothing setting the pose afresh, each update shakes from the last.
#[test]
fn a_shake_over_no_track_accumulates() {
    let host = steady(Vec3::new(1.0, 2.0, 0.0));
    let mut player = PlayerState::default();
    let moves = shaker(SHAKE_MOVES, Vec3::ZERO);
    let mut state = placed(Vec3::ZERO, Quat::IDENTITY);
    shake_at(&moves, &host, on(UNTURNED), 0.5, &mut state, &mut player);
    shake_at(&moves, &host, on(UNTURNED), 0.6, &mut state, &mut player);
    assert_at(state.position, Vec3::new(2.0, 4.0, 0.0));
    let turns = shaker(SHAKE_TURNS, Vec3::ZERO);
    let yaw = steady(Vec3::new(10.0, 0.0, 0.0));
    let mut turned = placed(Vec3::ZERO, Quat::IDENTITY);
    shake_at(&turns, &yaw, on(UNTURNED), 0.5, &mut turned, &mut player);
    shake_at(&turns, &yaw, on(UNTURNED), 0.6, &mut turned, &mut player);
    let twice = euler(10.0, 0.0, 0.0) * euler(10.0, 0.0, 0.0);
    assert!(
        same_turn(turned.orientation.unwrap(), twice),
        "{:?}",
        turned.orientation
    );
}

/// 0x007D1025..0x007D104F: only the active camera actor of a line's cut adds a turning shake's values to the
/// conversation's offset.
#[test]
fn a_turning_shake_adds_to_the_offset_only_on_the_conversations_camera() {
    let a = shaker(SHAKE_TURNS, Vec3::ZERO);
    let v = Vec3::new(10.0, 20.0, 5.0);
    let host = steady(v);
    let camera = |id: u32| PlayerState {
        camera_id: Some(id),
        offset: Vec3::new(1.0, 1.0, 1.0),
        ..PlayerState::default()
    };
    let mut player = camera(SHAKER);
    let mut state = placed(Vec3::ZERO, Quat::IDENTITY);
    shake_at(&a, &host, talking(), 0.5, &mut state, &mut player);
    assert_eq!(player.offset, Vec3::new(11.0, 21.0, 6.0));
    let mut other = camera(SHAKER + 1);
    shake_at(&a, &host, talking(), 0.5, &mut state, &mut other);
    assert_eq!(other.offset, Vec3::new(1.0, 1.0, 1.0));
    let mut outside = camera(SHAKER);
    shake_at(&a, &host, on(UNTURNED), 0.5, &mut state, &mut outside);
    assert_eq!(outside.offset, Vec3::new(1.0, 1.0, 1.0));
    // A moving shake never touches it.
    let mut moved = camera(SHAKER);
    let moves = shaker(SHAKE_MOVES, Vec3::ZERO);
    shake_at(&moves, &host, talking(), 0.5, &mut state, &mut moved);
    assert_eq!(moved.offset, Vec3::new(1.0, 1.0, 1.0));
}

/// 0x007D0EFF..0x007D0F05: a type other than 1 or 2 does nothing.
#[test]
fn a_shake_of_another_type_does_nothing() {
    let a = shaker(SHAKE_MOVES + 1, Vec3::ZERO);
    let host = steady(Vec3::new(1.0, 2.0, 3.0));
    let mut state = placed(Vec3::new(1.0, 1.0, 1.0), Quat::IDENTITY);
    let mut player = PlayerState::default();
    shake_at(&a, &host, on(UNTURNED), 0.5, &mut state, &mut player);
    assert_eq!(state.position, Some(Vec3::new(1.0, 1.0, 1.0)));
    assert_eq!(state.orientation, Some(Quat::IDENTITY));
}

/// 0x007D0F2C: fewer than three tables, nothing.
#[test]
fn a_shake_with_fewer_than_three_tables_does_nothing() {
    let a = shaker(SHAKE_MOVES, Vec3::ZERO);
    let host = Noisy(vec![vec![1.0; 200], vec![2.0; 200]]);
    let mut state = placed(Vec3::new(1.0, 1.0, 1.0), Quat::IDENTITY);
    let mut player = PlayerState::default();
    shake_at(&a, &host, on(UNTURNED), 0.5, &mut state, &mut player);
    assert_eq!(state.position, Some(Vec3::new(1.0, 1.0, 1.0)));
}

/// 0x007D108A: a type 2 move goes through `SetStagePlace` to `SetModelPlace` (CALL 0x007D06A8), which gives a bound
/// creature's model the subset under its place where the cut occludes lights (-1 with no cell found); a type 1 turn
/// places nothing.
#[test]
fn a_moving_shake_places_the_model_and_a_turning_one_does_not() {
    let host = steady(Vec3::new(1.0, 0.0, 0.0));
    let shaken = |kind: u8| {
        let actors = [shaker(kind, Vec3::ZERO)];
        let ctx = Ctx {
            light_occlusion: true,
            mapped: &[true],
            bound_at: &[Some(UNTURNED)],
            ..cut(&actors, &host)
        };
        let (mut state, mut player) = (ActorState::default(), PlayerState::default());
        shake(&ctx, 0, 0, 0.5, &mut state, &mut player);
        state.subset.held
    };
    assert_eq!(shaken(SHAKE_MOVES), Some(NO_CELL_SUBSET));
    assert_eq!(shaken(SHAKE_TURNS), None);
}
