use super::super::{
    Actor, ActorState, Ctx, PlayerState, ROOM_MOVE_EPSILON, get_position, set_model_place, step_update_room,
    step_updates_room, update_action, update_room,
};
use super::{
    Cameras, FLAT, Flat, action, actor, assert_at, jump_to_camera_at, near, ran, run, stage_camera_pose, step_placed,
    two_cell_grid,
};
use crate::ai::pathfinding::grid::WalkGrid;
use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::tests_support::{UNTURNED, cut};
use crate::math::{Quat, Vec3};
use crate::rendering::lights::subset::NO_CELL_SUBSET;
use std::f32::consts::FRAC_PI_2;

/// `set_model_place` for one actor at `place`, driving a creature or not, under the cut's occlusion, over `grid`.
fn model_placed(mapped: bool, occlusion: bool, grid: Option<&WalkGrid>, place: Vec3) -> ActorState {
    let actors = [actor(1, Vec::new())];
    let ctx = Ctx {
        grid,
        light_occlusion: occlusion,
        mapped: &[mapped],
        ..cut(&actors, &FLAT)
    };
    let mut state = ActorState {
        position: Some(place),
        ..ActorState::default()
    };
    set_model_place(&ctx, 0, &mut state);
    state
}

/// `GetCellData` (0x00A46870, out parameter from `GetLightSubset` 0x00A49010): the subset is the walk grid's under
/// the place; a found cell with no subset gives -1, and an area with no grid finds no cell (0x007CF4C5).
#[test]
fn set_model_place_takes_the_walk_grids_subset_under_the_place() {
    let grid = two_cell_grid();
    let at = |x: f32| Vec3::new(x, 0.5, 7.0);
    assert_eq!(model_placed(true, true, Some(&grid), at(0.5)).subset.held, Some(4));
    assert_eq!(
        model_placed(true, true, Some(&grid), at(1.5)).subset.held,
        Some(NO_CELL_SUBSET)
    );
    assert_eq!(model_placed(false, true, Some(&grid), at(0.5)).subset.held, Some(4));
    assert_eq!(
        model_placed(false, true, Some(&grid), at(1.5)).subset.held,
        Some(NO_CELL_SUBSET),
        "a found cell without a subset is a found cell: -1 differs from the start's cache"
    );
    assert_eq!(
        model_placed(true, true, None, at(0.5)).subset.held,
        Some(NO_CELL_SUBSET)
    );
    assert_eq!(
        model_placed(false, true, None, at(0.5)).subset.held,
        None,
        "no grid: a model's subset is left"
    );
    assert_eq!(
        model_placed(true, false, Some(&grid), at(0.5)).subset.held,
        None,
        "occlusion off"
    );
}

/// 0x007CF622: the actor's place is the one given, `SetModelPlace` leaving it as it is.
#[test]
fn set_model_place_keeps_the_place_it_is_given() {
    let place = Vec3::new(0.5, 0.5, 7.0);
    assert_eq!(
        model_placed(true, true, Some(&two_cell_grid()), place).position,
        Some(place)
    );
}

/// `MoveSpline` (0x007D32F0) through `SetStagePlace` (CALL 0x007D06A8): the track's place is the actor's, and its
/// model takes the subset of the cell under that place.
#[test]
fn a_position_track_places_the_actor_and_its_models_subset() {
    let grid = two_cell_grid();
    let actors = [actor(1, vec![action(ActionKind::MoveSpline, 0, 0.0, 1.0)])];
    let host = Flat { value: 0.5, ..FLAT };
    let ctx = Ctx {
        grid: Some(&grid),
        light_occlusion: true,
        ..cut(&actors, &host)
    };
    let (mut state, mut player) = (ActorState::default(), PlayerState::default());
    update_action(&ctx, 0, 0, 0.5, &mut state, &mut player);
    assert_eq!(state.position, Some(Vec3::new(0.5, 0.5, 0.5)));
    assert_eq!(state.subset.held, Some(4));
}

/// Fixture: the room an actor already has.
const ROOM_HAD: i32 = 3;

/// Fixture: the room found at the actor's place.
const ROOM_FOUND: i32 = 8;

/// Fixture: where an actor stood before a step's times.
const STOOD: Vec3 = Vec3::new(10.0, 20.0, 30.0);

/// The room pass of a step's end for one drawn actor with no action, origin and stage at the origin: it stood at
/// `before` when the step began, the step left it at `after`, and the room at any place is `found`. The actor's
/// room afterwards, and the place the room was asked at.
fn room_passed(
    room: Option<i32>,
    before: Vec3,
    after: Vec3,
    drawn: bool,
    found: Option<i32>,
) -> (Option<i32>, Option<Vec3>) {
    let actors = [actor(1, Vec::new())];
    let ctx = cut(&actors, &FLAT);
    let mut state = ActorState {
        position: Some(after),
        room,
        ..ActorState::default()
    };
    let mut asked = None;
    step_update_room(
        &ctx,
        0,
        before,
        drawn,
        |at| {
            asked = Some(at);
            found
        },
        &mut state,
    );
    (state.room, asked)
}

/// `CutscenePlayer::Step` 0x007DD593: the place kept before the times is `Actor::GetPosition` (0x007CDD30), what an
/// action last set, else where the actor's creature was bound, else where its origin draws it on the stage.
#[test]
fn step_0x007dd4c0_keeps_where_each_actor_stands_before_its_times() {
    let origin = Vec3::new(1.0, 2.0, 3.0);
    let stage = Vec3::new(100.0, 0.0, 0.0);
    let bound = Vec3::new(-4.0, -5.0, -6.0);
    let mut drawn = actor(1, Vec::new());
    drawn.origin_position = origin;
    let actors = [drawn];
    let at = |bound_at: Option<(Vec3, Quat)>, state: &ActorState| {
        let bound_at = [bound_at];
        let ctx = Ctx {
            stage: (stage, Quat::IDENTITY),
            bound_at: &bound_at,
            ..cut(&actors, &FLAT)
        };
        get_position(&ctx, 0, state)
    };
    let unplaced = ActorState::default();
    assert_eq!(at(None, &unplaced), stage + origin);
    assert_eq!(at(Some((bound, Quat::IDENTITY)), &unplaced), bound);
    let set = ActorState {
        position: Some(STOOD),
        ..ActorState::default()
    };
    assert_eq!(at(Some((bound, Quat::IDENTITY)), &set), STOOD);
}

/// 0x007DD7B2: an actor whose room is -1 has it found at the step's end though it has not moved at all.
#[test]
fn step_0x007dd4c0_finds_the_room_of_an_actor_with_none_though_it_stood_still() {
    assert!(step_updates_room(None, STOOD, STOOD));
    assert_eq!(
        room_passed(None, STOOD, STOOD, true, Some(ROOM_FOUND)).0,
        Some(ROOM_FOUND)
    );
}

/// 0x007DD831, 0x007DD856, 0x007DD875: an actor with a room has it found again where the step moved it by more than
/// 0.001 (0x00AE7110) along x, y and z, in either direction.
#[test]
fn step_0x007dd4c0_finds_the_room_again_of_an_actor_moved_along_all_three_axes() {
    let far = ROOM_MOVE_EPSILON * 2.0;
    for sign in [1.0, -1.0] {
        let after = STOOD + Vec3::new(far, far, far) * sign;
        assert!(step_updates_room(Some(ROOM_HAD), STOOD, after));
        assert_eq!(
            room_passed(Some(ROOM_HAD), STOOD, after, true, Some(ROOM_FOUND)).0,
            Some(ROOM_FOUND)
        );
    }
}

/// The same three compares: a move within 0.001 along any one axis leaves the room, however far the actor went
/// along the other two (across level ground, z the same, it keeps the room it had), and nothing is asked of the
/// area.
#[test]
fn step_0x007dd4c0_keeps_the_room_of_an_actor_still_along_any_one_axis() {
    let far = 50.0;
    for still in 0..3 {
        let mut moved = [far; 3];
        moved[still] = 0.0;
        let after = STOOD + Vec3::from_array(moved);
        assert!(!step_updates_room(Some(ROOM_HAD), STOOD, after), "axis {still}");
        assert_eq!(
            room_passed(Some(ROOM_HAD), STOOD, after, true, Some(ROOM_FOUND)),
            (Some(ROOM_HAD), None),
            "axis {still}"
        );
    }
}

/// The compares are strict (`TEST AH, 0x5; JP` at 0x007DD837, `TEST AH, 0x41; JNZ` at 0x007DD85A): a difference of
/// exactly the float 0.001 along an axis is not a move, the next float above it is.
#[test]
fn step_0x007dd4c0_takes_only_a_move_strictly_above_the_epsilon() {
    let far = Vec3::new(1.0, 1.0, 1.0);
    let above = f32::from_bits(ROOM_MOVE_EPSILON.to_bits() + 1);
    for axis in 0..3 {
        let (mut exact, mut over) = (far.to_array(), far.to_array());
        exact[axis] = ROOM_MOVE_EPSILON;
        over[axis] = above;
        assert!(
            !step_updates_room(Some(ROOM_HAD), Vec3::ZERO, Vec3::from_array(exact)),
            "axis {axis}"
        );
        assert!(
            step_updates_room(Some(ROOM_HAD), Vec3::ZERO, Vec3::from_array(over)),
            "axis {axis}"
        );
    }
}

/// 0x007DD59D against 0x007DD80C: the place compared is the one kept before the step's times, not one the actor
/// passed through. An actor back where it began keeps its room, whatever the times between did.
#[test]
fn step_0x007dd4c0_compares_with_the_place_before_the_whole_step() {
    assert_eq!(
        room_passed(Some(ROOM_HAD), STOOD, STOOD, true, Some(ROOM_FOUND)),
        (Some(ROOM_HAD), None)
    );
}

/// `Actor::UpdateRoom` 0x007D0702 and 0x007D070A: the room is the one at the actor's place after the step, and its
/// id becomes the actor's (0x007D0738).
#[test]
fn update_room_0x007d06c0_takes_the_room_at_the_place_the_step_left_the_actor() {
    let after = STOOD + Vec3::new(1.0, 2.0, 3.0);
    assert_eq!(
        room_passed(Some(ROOM_HAD), STOOD, after, true, Some(ROOM_FOUND)),
        (Some(ROOM_FOUND), Some(after))
    );
    let mut state = ActorState::default();
    update_room(true, after, |_| Some(ROOM_FOUND), &mut state);
    assert_eq!(state.room, Some(ROOM_FOUND));
}

/// 0x007D06F1: an actor with neither an entity nor a model is left, the area not asked; it still has no room, so
/// the next step tries it again (0x007DD7B2), and finds it once the actor is drawn.
#[test]
fn update_room_0x007d06c0_leaves_an_actor_with_no_model_to_be_tried_again() {
    assert_eq!(room_passed(None, STOOD, STOOD, false, Some(ROOM_FOUND)), (None, None));
    let mut state = ActorState::default();
    update_room(false, STOOD, |_| Some(ROOM_FOUND), &mut state);
    assert!(step_updates_room(state.room, STOOD, STOOD));
    update_room(true, STOOD, |_| Some(ROOM_FOUND), &mut state);
    assert_eq!(state.room, Some(ROOM_FOUND));
}

/// The loop at 0x007DD770 takes each actor on its own saved place and room: one that moved is found again and one
/// that did not keeps its room, in the same step.
#[test]
fn step_0x007dd4c0_passes_each_actors_room_on_its_own() {
    let moved = STOOD + Vec3::new(1.0, 1.0, 1.0);
    let rooms: Vec<Option<i32>> = [moved, STOOD]
        .into_iter()
        .map(|after| room_passed(Some(ROOM_HAD), STOOD, after, true, Some(ROOM_FOUND)).0)
        .collect();
    assert_eq!(rooms, [Some(ROOM_FOUND), Some(ROOM_HAD)]);
}

/// 0x007D1280: with nothing set yet a figure is lifted from where its origin puts it on the stage, and with no
/// track setting the place afresh it climbs by the lift on every live update (CALL 0x007D1294 reads the place the
/// last update's CALL 0x007D12B2 set).
#[test]
fn the_height_adjust_climbs_each_update_from_the_origin() {
    let mut figure = actor(7, vec![action(ActionKind::AutoAdjustHeight, 30, 0.0, 2.0)]);
    figure.origin_position = Vec3::new(1.0, 2.0, 3.0);
    let actors = [figure];
    let (mut state, mut player) = ran(&actors, &FLAT, 0.5);
    assert_eq!(state.position, Some(Vec3::new(1.0, 2.0, 3.25)));
    run(&actors, &FLAT, 1.0, &mut state, &mut player);
    assert_eq!(state.position, Some(Vec3::new(1.0, 2.0, 3.5)), "it climbs again");
}

/// 0x007D1280: the lift goes on the stage-local place (`ADDPS` at 0x007D12AA) and `SetStagePlace` (0x007D0660, CALL
/// 0x007D12B2) turns it by the stage: on a stage rolled a quarter about x the actor moves along the stage's z.
#[test]
fn the_height_adjust_lifts_along_the_stage_z() {
    let actors = [actor(7, vec![action(ActionKind::AutoAdjustHeight, 30, 0.0, 1.0)])];
    let q = Quat::from_rotation_x(FRAC_PI_2);
    let stage = (Vec3::new(1.0, 2.0, 3.0), q);
    let place = Vec3::new(4.0, 5.0, 6.0);
    let lifted = step_placed(&actors, &FLAT, stage, 0.25, place).position.unwrap();
    assert!(near(lifted, place + q.rotate(Vec3::new(0.0, 0.0, 0.25))), "{lifted:?}");
    assert!(!near(lifted, place + Vec3::new(0.0, 0.0, 0.25)), "{lifted:?}");
    // On an unturned stage it rises by the lift.
    let flat = step_placed(&actors, &FLAT, (Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY), 0.25, place);
    assert_at(flat.position, Vec3::new(4.0, 5.0, 6.25));
}

/// 0x007DCD50: the snapped world delta goes on the stage-local place (`ADDPS` at 0x007DCDE7) and `SetStagePlace`
/// (0x007D0660) turns it by the stage; on an unturned stage the actor lands on the ground.
#[test]
fn the_walkmesh_snap_moves_by_the_delta_turned_by_the_stage() {
    let actors = [actor(7, vec![action(ActionKind::SnapToWalkmesh, 60, 0.0, 1.0)])];
    let host = Flat {
        ground: Some(0.5),
        ..FLAT
    };
    let place = Vec3::new(1.0, 2.0, 9.0);
    let q = Quat::from_rotation_x(FRAC_PI_2);
    let snapped = step_placed(&actors, &host, (Vec3::new(3.0, 0.0, 1.0), q), 0.0, place)
        .position
        .unwrap();
    assert!(
        near(snapped, place + q.rotate(Vec3::new(0.0, 0.0, -8.5))),
        "{snapped:?}"
    );
    assert!(!near(snapped, Vec3::new(1.0, 2.0, 0.5)), "{snapped:?}");
    let flat = step_placed(&actors, &host, (Vec3::new(3.0, 0.0, 1.0), Quat::IDENTITY), 0.0, place);
    assert_at(flat.position, Vec3::new(1.0, 2.0, 0.5));
}

/// One `ActionSnapToWalkmesh::Update` (0x007DCD50) of the first action of actor 0 in `actors`, over a host whose
/// ground is at `ground`, on `stage`, over `grid` with the cut's light occlusion on where there is one, the actor
/// bound (and driving a creature) where `bound` says.
fn snap_once(
    actors: &[Actor],
    ground: Option<f32>,
    stage: (Vec3, Quat),
    grid: Option<&WalkGrid>,
    bound: Option<(Vec3, Quat)>,
    state: &mut ActorState,
) {
    let host = Flat { ground, ..FLAT };
    let ctx = Ctx {
        stage,
        grid,
        light_occlusion: grid.is_some(),
        mapped: &[bound.is_some()],
        bound_at: &[bound],
        ..cut(actors, &host)
    };
    update_action(&ctx, 0, 0, 0.5, state, &mut PlayerState::default());
}

fn snapper() -> [Actor; 1] {
    [actor(7, vec![action(ActionKind::SnapToWalkmesh, 60, 0.0, 1.0)])]
}

/// The `JZ` at 0x007DCD78: where `SnapToWalkmesh` (0x007DA4F0) finds no ground, neither `SetStagePlace` runs: the
/// place, the base and the model's light subset are all left.
#[test]
fn the_walkmesh_snap_without_ground_leaves_place_base_and_subset() {
    let grid = two_cell_grid();
    let mut state = ActorState {
        position: Some(Vec3::new(0.5, 0.5, 9.0)),
        base: Vec3::new(1.5, 0.5, 9.0),
        ..ActorState::default()
    };
    snap_once(&snapper(), None, UNTURNED, Some(&grid), None, &mut state);
    assert_eq!(state.position, Some(Vec3::new(0.5, 0.5, 9.0)));
    assert_eq!(state.base, Vec3::new(1.5, 0.5, 9.0));
    assert_eq!(state.subset.held, None);
}

/// `GetPosition` (CALL 0x007DCD64) reads where the actor stands: one no track has placed snaps from where it was
/// bound, a figure from where its origin draws it on the stage.
#[test]
fn the_walkmesh_snap_starts_from_where_an_unplaced_actor_stands() {
    let mut state = ActorState::default();
    let bound = (Vec3::new(2.0, 3.0, 9.0), Quat::IDENTITY);
    snap_once(&snapper(), Some(0.5), UNTURNED, None, Some(bound), &mut state);
    assert_eq!(state.position, Some(Vec3::new(2.0, 3.0, 0.5)));

    let mut figure = actor(7, vec![action(ActionKind::SnapToWalkmesh, 60, 0.0, 1.0)]);
    figure.origin_position = Vec3::new(1.0, 2.0, 3.0);
    let mut state = ActorState::default();
    let stage = (Vec3::new(10.0, 0.0, 0.0), Quat::IDENTITY);
    snap_once(&[figure], Some(0.5), stage, None, None, &mut state);
    assert_at(state.position, Vec3::new(11.0, 2.0, 0.5));
}

/// 0x007DCD81..0x007DCDDD: the base (+0x90) takes the delta as a stage-local place and the first `SetStagePlace`
/// (storeBase, `PUSH 0x1` at 0x007DCDC6) stores its stage place as the new base; the actor's own place is the
/// second call's (0x007DCDFB). The base being a world place, each update on a placed stage moves it by the stage
/// again.
#[test]
fn the_walkmesh_snap_moves_the_base_by_the_delta_through_the_stage() {
    let stage = (Vec3::new(10.0, 0.0, 0.0), Quat::IDENTITY);
    let mut state = ActorState {
        position: Some(Vec3::new(2.0, 3.0, 9.0)),
        base: Vec3::new(1.0, 1.0, 1.0),
        ..ActorState::default()
    };
    snap_once(&snapper(), Some(0.5), stage, None, None, &mut state);
    assert!(near(state.base, Vec3::new(11.0, 1.0, -7.5)), "{:?}", state.base);
    assert_at(state.position, Vec3::new(2.0, 3.0, 0.5));
    snap_once(&snapper(), Some(0.5), stage, None, None, &mut state);
    assert!(near(state.base, Vec3::new(21.0, 1.0, -7.5)), "{:?}", state.base);
    assert_at(state.position, Vec3::new(2.0, 3.0, 0.5));
}

/// Each live update snaps again: on a stage at the world's origin, unturned, an actor already on the ground stays,
/// and so does its base.
#[test]
fn the_walkmesh_snap_again_keeps_a_grounded_actor_and_its_base() {
    let mut state = ActorState {
        position: Some(Vec3::new(2.0, 3.0, 9.0)),
        base: Vec3::new(1.0, 1.0, 1.0),
        ..ActorState::default()
    };
    snap_once(&snapper(), Some(0.5), UNTURNED, None, None, &mut state);
    assert_eq!(state.base, Vec3::new(1.0, 1.0, -7.5));
    assert_eq!(state.position, Some(Vec3::new(2.0, 3.0, 0.5)));
    snap_once(&snapper(), Some(0.5), UNTURNED, None, None, &mut state);
    assert_eq!(state.base, Vec3::new(1.0, 1.0, -7.5));
    assert_eq!(state.position, Some(Vec3::new(2.0, 3.0, 0.5)));
}

/// The base is zero from the constructor (0x007DFC60), and the place `SetModelPlace` was last handed with
/// storeBase: MoveSpline's (`PUSH 0x1` at 0x007D3379), JumpToPlace's (0x007DC85D); AutoAdjustHeight (`PUSH 0x0`)
/// leaves it.
#[test]
fn the_base_is_the_place_last_put_with_store_base() {
    assert_eq!(ActorState::default().base, Vec3::ZERO);
    let mut state = ActorState {
        position: Some(Vec3::new(2.0, 3.0, 9.0)),
        ..ActorState::default()
    };
    snap_once(&snapper(), Some(0.5), UNTURNED, None, None, &mut state);
    assert_eq!(state.base, Vec3::new(0.0, 0.0, -8.5), "a zero base moved by the delta");

    let actors = [actor(
        7,
        vec![
            action(ActionKind::MoveSpline, 0, 0.0, 1.0),
            action(ActionKind::AutoAdjustHeight, 30, 0.0, 1.0),
            action(ActionKind::JumpToPlace, 10, 0.0, 1.0),
        ],
    )];
    let host = Flat { value: 0.5, ..FLAT };
    let ctx = Ctx {
        auto_lift: 0.25,
        ..cut(&actors, &host)
    };
    let (mut state, mut player) = (ActorState::default(), PlayerState::default());
    update_action(&ctx, 0, 0, 0.5, &mut state, &mut player);
    assert_eq!(state.base, Vec3::new(0.5, 0.5, 0.5), "MoveSpline stores its place");
    update_action(&ctx, 0, 1, 0.5, &mut state, &mut player);
    assert_eq!(state.position, Some(Vec3::new(0.5, 0.5, 0.75)));
    assert_eq!(state.base, Vec3::new(0.5, 0.5, 0.5), "AutoAdjustHeight leaves it");
    update_action(&ctx, 0, 2, 0.5, &mut state, &mut player);
    assert_eq!(
        state.base,
        Vec3::ZERO,
        "JumpToPlace with no stage file stores the origin"
    );
}

/// `ActionJumpToCamera::Update` (0x007DF2F0) hands `SetModelPlace` its camera's place with storeBase (`PUSH 0x1` at
/// 0x007DF464, CALL 0x007DF46A): the base is that world place, which a walkmesh snap after it then moves by the
/// delta.
#[test]
fn the_base_is_the_stage_cameras_place_after_a_jump_to_camera() {
    let host = Cameras {
        camera: Some(stage_camera_pose()),
        ..Cameras::default()
    };
    let mut state = ActorState::default();
    jump_to_camera_at(&host, 1.0, &mut state);
    assert_eq!(state.base, Vec3::new(1.0, 2.0, 3.0));
    snap_once(&snapper(), Some(0.5), UNTURNED, None, None, &mut state);
    assert_eq!(state.base, Vec3::new(1.0, 2.0, 0.5));
    assert_eq!(state.position, Some(Vec3::new(1.0, 2.0, 0.5)));
}

/// The first `SetStagePlace` (CALL 0x007DCDDD) puts the model at the base's place before the second puts it where
/// it stays: a model whose subset cache already holds the final cell's subset passes through the base's cell, so
/// the final cell's subset is handed to it again.
#[test]
fn the_walkmesh_snap_passes_the_model_through_the_base_place() {
    let grid = two_cell_grid();
    let mut state = ActorState {
        position: Some(Vec3::new(0.5, 0.5, 9.0)),
        base: Vec3::new(0.5, 0.5, 9.0),
        ..ActorState::default()
    };
    snap_once(&snapper(), Some(0.5), UNTURNED, Some(&grid), None, &mut state);
    assert_eq!(state.subset.held, Some(4));
    state.subset.held = None;
    snap_once(&snapper(), Some(0.5), UNTURNED, Some(&grid), None, &mut state);
    assert_eq!(
        state.subset.held, None,
        "both places in the cached cell: nothing handed"
    );
    state.base = Vec3::new(1.5, 0.5, 0.5);
    snap_once(&snapper(), Some(0.5), UNTURNED, Some(&grid), None, &mut state);
    assert_eq!(
        state.subset.held,
        Some(4),
        "through the base's cell (-1) and back to the subset of 4"
    );
    assert_eq!(state.position, Some(Vec3::new(0.5, 0.5, 0.5)));
}
