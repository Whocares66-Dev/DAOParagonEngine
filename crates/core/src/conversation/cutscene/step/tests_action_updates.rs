use super::super::{Action, Actor, ActorState, Ctx, Light, PlayerState, advance, update_action};
use super::{Curves, FLAT, Flat, action, actor, near, ran, run, same_turn};
use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::tests_support::{UNTURNED, cut};
use crate::math::{Quat, Vec3};
use std::f32::consts::FRAC_PI_2;

/// One action's update at the cut's time `t` over a [`Curves`] host, the stage at the origin unturned.
fn update_with_curves(actors: &[Actor], t: f32) -> ActorState {
    let ctx = cut(actors, &Curves);
    let (mut state, mut player) = (ActorState::default(), PlayerState::default());
    update_action(&ctx, 0, 0, t, &mut state, &mut player);
    state
}

/// 0x007D30B0: `EvalCurve(i, tLocal)` reads the action's own curve number i (0x007D30CD), so MoveSpline's three
/// calls (0, 1, 2) give x, y and z from three different curves.
#[test]
fn eval_curve_0x007d30b0_reads_the_curve_of_the_number_asked() {
    let actors = [actor(7, vec![action(ActionKind::MoveSpline, 10, 0.0, 4.0)])];
    let state = update_with_curves(&actors, 1.0);
    assert_eq!(state.position, Some(Vec3::new(1.0, 101.0, 201.0)));
}

/// 0x007D30B0: the curve is read at the action's start plus tLocal (0x007D30D7 to 0x007D30DB), so at the cut's
/// time, not at the time into the action: an action from 3 updated at the cut's 5 reads its curve at 5, not 2.
#[test]
fn eval_curve_0x007d30b0_reads_at_the_start_plus_the_local_time() {
    let actors = [actor(7, vec![action(ActionKind::CameraFov, 10, 3.0, 9.0)])];
    let state = update_with_curves(&actors, 5.0);
    assert_eq!(state.fov, Some(5.0));
    let actors = [actor(7, vec![action(ActionKind::LightRadius, 10, 3.0, 9.0)])];
    assert_eq!(update_with_curves(&actors, 5.0).light.radius, Some(5.0));
}

/// A light action of `kind` from `start` to 9 updated at the cut's time `t` over a [`Curves`] host, with frames of
/// 1 / `fps`.
fn light_update(kind: ActionKind, start: f32, t: f32, fps: f32, state: &mut ActorState) {
    let actors = [actor(7, vec![action(kind, 10, start, 9.0)])];
    let ctx = Ctx {
        fps,
        ..cut(&actors, &Curves)
    };
    update_action(&ctx, 0, 0, t, state, &mut PlayerState::default());
}

/// The light actions: the radius (update 0x007D3520, `SetLightRadius` 0x007D0B80), the intensity (0x007D3550,
/// `SetLightIntensity` 0x007D0C80) and the colour (0x007D3580, `SetLightColor` 0x007D0C00).
const LIGHTS: [ActionKind; 3] = [
    ActionKind::LightRadius,
    ActionKind::LightIntensity,
    ActionKind::LightColor,
];

/// What a light action of `kind` last wrote of `light`: the radius or the intensity, or the colour's red, green and
/// blue.
fn light_written(kind: ActionKind, light: &Light) -> Option<Vec<f32>> {
    match kind {
        ActionKind::LightRadius => light.radius.map(|r| vec![r]),
        ActionKind::LightIntensity => light.intensity.map(|i| vec![i]),
        _ => light.colour.map(|c| c.to_vec()),
    }
}

/// What a light action of `kind` reads over [`Curves`] at the cut's time `t`: curve 0, or for the colour curves 0,
/// 1 and 2 (100 c plus the time).
fn light_curves(kind: ActionKind, t: f32) -> Vec<f32> {
    let curves = if kind == ActionKind::LightColor { 3 } else { 1 };
    (0..curves).map(|c| 100.0 * c as f32 + t).collect()
}

/// The radius and the intensity are curve 0 (`PUSH 0x0` at 0x007D3529 and 0x007D3559), the colour curves 0, 1 and 2
/// as red, green and blue in that order (`PUSH 0x0` at 0x007D358C, `PUSH 0x1` at 0x007D35A1, `PUSH 0x2` at
/// 0x007D35C8), each through `EvalCurve` (0x007D30B0) at the action's start plus tLocal: an action from 3 updated
/// at the cut's 5 reads at 5, not at 2.
#[test]
fn the_light_actions_read_their_curves_at_the_cuts_time() {
    for kind in LIGHTS {
        for (start, t) in [(0.0, 2.0), (3.0, 5.0)] {
            let mut state = ActorState::default();
            light_update(kind, start, t, 30.0, &mut state);
            assert_eq!(
                light_written(kind, &state.light),
                Some(light_curves(kind, t)),
                "{kind:?} from {start}"
            );
        }
    }
}

/// Each hands `EvalCurve`'s values to its setter as they are (0x007D3532 to 0x007D3539, 0x007D3562 to 0x007D3569,
/// 0x007D3595 to 0x007D35E1): no clamp, a negative or a large curve value is what it writes.
#[test]
fn the_light_actions_pass_the_values_unchanged() {
    for kind in LIGHTS {
        let actors = [actor(7, vec![action(kind, 10, 0.0, 2.0)])];
        for value in [-3.0, 0.0, 1000.0] {
            let (state, _) = ran(&actors, &Flat { value, ..FLAT }, 1.0);
            let channels = light_curves(kind, 0.0).len();
            assert_eq!(
                light_written(kind, &state.light),
                Some(vec![value; channels]),
                "{kind:?}"
            );
        }
    }
}

/// None keeps a state of its own: each update writes again, the latest update's values the ones held, a later
/// update at an earlier time included.
#[test]
fn the_light_actions_write_again_every_update() {
    for kind in LIGHTS {
        let mut state = ActorState::default();
        for t in [4.0, 7.5, 5.0] {
            light_update(kind, 3.0, t, 30.0, &mut state);
            assert_eq!(
                light_written(kind, &state.light),
                Some(light_curves(kind, t)),
                "{kind:?} at {t}"
            );
        }
    }
}

/// Each calls its setter on the action's actor (`MOV ECX, [ESI + 0x10]` at 0x007D3533, 0x007D3563 and 0x007D35D5),
/// which writes its own part of the light alone: the other two are not written.
#[test]
fn the_light_actions_write_their_own_part_alone() {
    for kind in LIGHTS {
        let mut state = ActorState::default();
        light_update(kind, 0.0, 6.0, 30.0, &mut state);
        for other in LIGHTS.into_iter().filter(|&o| o != kind) {
            assert_eq!(light_written(other, &state.light), None, "{kind:?} wrote {other:?}");
        }
    }
}

/// Each loads only tLocal (`FLD [ESP + 0x8]` at 0x007D3520 and 0x007D3550; `FLD [ESP + 0x20]` at 0x007D3583, and
/// again at 0x007D3599 and 0x007D35C1), never dt: the frame's length does not change what is written.
#[test]
fn the_light_actions_do_not_read_the_frames_length() {
    for kind in LIGHTS {
        let (mut slow, mut fast) = (ActorState::default(), ActorState::default());
        light_update(kind, 1.0, 3.0, 15.0, &mut slow);
        light_update(kind, 1.0, 3.0, 60.0, &mut fast);
        assert_eq!(slow.light, fast.light, "{kind:?}");
        assert_eq!(
            light_written(kind, &slow.light),
            Some(light_curves(kind, 3.0)),
            "{kind:?}"
        );
    }
}

/// Fixture: the id of a link's target actor.
const TARGET: i32 = 5;

/// Fixture: a link's `weaponparts.gda` row.
const ROW: i32 = 3;

fn link_action(use_offset: bool, start: f32, stop: f32) -> Action {
    let mut x = action(ActionKind::LinkToActor, 60, start, stop);
    x.actor = TARGET;
    x.node = ROW;
    x.link_use_offset = use_offset;
    x
}

/// One actor's step at `t` on a stage, the actor bound where `bound` says.
fn run_on(actors: &[Actor], t: f32, stage: (Vec3, Quat), bound: Option<(Vec3, Quat)>) -> ActorState {
    let host = Flat { value: 2.0, ..FLAT };
    let ctx = Ctx {
        stage,
        mapped: &[bound.is_some()],
        bound_at: &[bound],
        ..cut(actors, &host)
    };
    let (mut state, mut player) = (ActorState::default(), PlayerState::default());
    advance(&ctx, 0, t, true, &[None], &mut state, &mut player);
    state
}

/// `ActionLinkToActor::Update` (0x007D3CF0): each update inside the link's length attaches the model to the
/// target's node; the update at or past its length (`stop - start <= tLocal`, 0x007D4015) detaches it again, so
/// nothing holds.
#[test]
fn action_link_to_actor_update_0x007d3cf0_holds_the_link_only_before_its_length() {
    let actors = [actor(7, vec![link_action(false, 1.0, 3.0)])];
    let at = |t| run_on(&actors, t, UNTURNED, None).link;
    let held = at(2.9).expect("inside its length the link holds");
    assert_eq!((held.target, held.node, held.crust), (TARGET, ROW, false));
    assert_eq!(at(1.0).map(|l| l.target), Some(TARGET), "from its first update");
    assert_eq!(at(3.0), None, "the update at its length detaches it");
    assert_eq!(at(0.5), None, "not before it starts");
}

/// 0x007D3D35: IsTargetCrust is carried to the node lookup, which then takes the target's crust hook of the id.
#[test]
fn action_link_to_actor_update_0x007d3cf0_carries_the_crust_flag() {
    let mut x = link_action(false, 0.0, 2.0);
    x.link_is_target_crust = true;
    let actors = [actor(7, vec![x])];
    let link = run_on(&actors, 1.0, UNTURNED, None).link.unwrap();
    assert!(link.crust);
    assert_eq!(link.node, ROW);
}

/// 0x007D3FEF: without UseOffset the model is attached with no offset (virtual +0x28 given null, null), on its
/// node.
#[test]
fn action_link_to_actor_update_0x007d3cf0_without_use_offset_gives_no_offset() {
    let actors = [actor(
        7,
        vec![
            action(ActionKind::MoveSpline, 10, 0.0, 2.0),
            link_action(false, 0.0, 2.0),
        ],
    )];
    let link = run_on(&actors, 1.0, (Vec3::new(3.0, 0.0, 0.0), Quat::IDENTITY), None)
        .link
        .unwrap();
    assert_eq!(link.offset, None);
}

/// 0x007D3E20..0x007D3EE4: with UseOffset the offset is the actor's stage-local place less its origin's, turned
/// back by the origin's orientation, and its stage-local turn turned back the same way. A track's place there is
/// the origin plus the origin's turn of the curves, so the offset is the curves' values; the turn no track set is
/// the one the origin drew (stage x origin), so the offset's rotation is none.
#[test]
fn action_link_to_actor_update_0x007d3cf0_offset_is_the_place_from_the_origin() {
    let quarter = Quat::from_rotation_z(FRAC_PI_2);
    let mut a = actor(
        7,
        vec![
            action(ActionKind::MoveSpline, 10, 0.0, 2.0),
            link_action(true, 0.0, 2.0),
        ],
    );
    a.origin_position = Vec3::new(1.0, 0.0, 0.0);
    a.origin_orientation = quarter;
    let stage = (Vec3::new(10.0, -4.0, 1.0), Quat::from_rotation_z(0.75));
    let state = run_on(&[a], 1.0, stage, None);
    let (p, o) = state.link.unwrap().offset.expect("UseOffset gives an offset");
    assert!(near(p, Vec3::new(2.0, 2.0, 2.0)), "{p:?}");
    assert!(same_turn(o, Quat::IDENTITY), "{o:?}");
}

/// GetStageLocalPosition (0x007CF640) and GetStageLocalOrientation (0x007CF6F0) read the actor where it stands: a
/// figure nothing has moved stands where its origin drew it, so its offset from the origin is none at all, whatever
/// the stage.
#[test]
fn action_link_to_actor_update_0x007d3cf0_a_figure_unmoved_has_no_offset() {
    let mut a = actor(7, vec![link_action(true, 0.0, 2.0)]);
    a.origin_position = Vec3::new(1.0, 2.0, 0.0);
    a.origin_orientation = Quat::from_rotation_z(0.5);
    let stage = (Vec3::new(10.0, -4.0, 1.0), Quat::from_rotation_z(0.75));
    let (p, o) = run_on(&[a], 1.0, stage, None).link.unwrap().offset.unwrap();
    assert!(near(p, Vec3::ZERO), "{p:?}");
    assert!(same_turn(o, Quat::IDENTITY), "{o:?}");
}

/// GetStageLocalPosition (0x007CF640) and GetStageLocalOrientation (0x007CF6F0) on a bound creature no track has
/// moved: its place and turn are where it stood when bound.
#[test]
fn action_link_to_actor_update_0x007d3cf0_a_bound_creature_offsets_from_where_it_stood() {
    let quarter = Quat::from_rotation_z(FRAC_PI_2);
    let actors = [actor(7, vec![link_action(true, 0.0, 2.0)])];
    let bound = (Vec3::new(4.0, 5.0, 6.0), quarter);
    let (p, o) = run_on(&actors, 1.0, UNTURNED, Some(bound))
        .link
        .unwrap()
        .offset
        .unwrap();
    assert!(near(p, bound.0), "{p:?}");
    assert!(same_turn(o, quarter), "{o:?}");
}

/// 0x007D3E2C: a place a track set this update is the one read, over where a bound creature stood; its turn, which
/// no track set, is still the bound one.
#[test]
fn action_link_to_actor_update_0x007d3cf0_a_tracks_place_is_read_over_the_bound_one() {
    let quarter = Quat::from_rotation_z(FRAC_PI_2);
    let actors = [actor(
        7,
        vec![
            action(ActionKind::MoveSpline, 10, 0.0, 2.0),
            link_action(true, 0.0, 2.0),
        ],
    )];
    let bound = (Vec3::new(4.0, 5.0, 6.0), quarter);
    let (p, o) = run_on(&actors, 1.0, UNTURNED, Some(bound))
        .link
        .unwrap()
        .offset
        .unwrap();
    assert!(near(p, Vec3::new(2.0, 2.0, 2.0)), "{p:?}");
    assert!(same_turn(o, quarter), "{o:?}");
}

/// 0x007D3D19: a target id that names no actor of the cut (`FindActorById` 0x007D0470 null) links nothing.
#[test]
fn action_link_to_actor_update_0x007d3cf0_a_target_not_in_the_cut_links_nothing() {
    let ids = [7, TARGET];
    assert_eq!(
        crate::conversation::cutscene::actor_list::find_actor_by_id(&ids, TARGET),
        Some(1)
    );
    assert_eq!(
        crate::conversation::cutscene::actor_list::find_actor_by_id(&ids, 9),
        None
    );
}

/// 0x007D11E8, 0x007D44C0, 0x007D1210: the player's and the actor's plain marks. A line among them sets no
/// subtitle: that is its first run's (`ActionSpeakLine::Update` 0x007CF840), begun by the host.
#[test]
fn the_instant_actions_set_their_marks() {
    let mut camera = action(ActionKind::MakeActiveCamera, 5, 0.0, 0.0);
    camera.actor = 9;
    let mut line = action(ActionKind::SpeakLine, 60, 0.0, 0.0);
    line.text = 321;
    let mut hide = action(ActionKind::ChangeVisibility, 60, 0.0, 0.0);
    hide.visible = false;
    let mut draw = action(ActionKind::DrawWeapon, 60, 0.0, 0.0);
    draw.draw_main = true;
    let mut fog = action(ActionKind::SetFog, 60, 0.0, 0.0);
    fog.fog = true;
    let actors = [actor(7, vec![camera, line, hide, draw, fog]), actor(9, Vec::new())];
    let (state, player) = ran(&actors, &FLAT, 0.0);
    assert_eq!(player.camera_id, Some(9));
    assert_eq!(player.fog, Some((0, 4)));
    assert!(state.hidden);
    assert_eq!(state.weapons, Some((true, false)));
}

/// `ActionMakeActiveCamera::Update` (0x007D11E0) through the step: the action's id names an actor of the cut, whose
/// id the player keeps as its camera (+0x1D8); -1 keeps it; an id no actor has clears it.
#[test]
fn make_active_camera_sets_the_players_camera() {
    let named = |id: i32| {
        let mut camera = action(ActionKind::MakeActiveCamera, 5, 0.0, 0.0);
        camera.actor = id;
        [actor(7, vec![camera]), actor(9, Vec::new())]
    };
    let mut player = PlayerState::default();
    let step = |id: i32, player: &mut PlayerState| run(&named(id), &FLAT, 0.0, &mut ActorState::default(), player);
    step(9, &mut player);
    assert_eq!(player.camera_id, Some(9));
    step(-1, &mut player);
    assert_eq!(player.camera_id, Some(9), "-1 keeps it");
    step(7, &mut player);
    assert_eq!(player.camera_id, Some(7), "the action's own actor is one of the cut's");
    step(42, &mut player);
    assert_eq!(player.camera_id, None);
}

/// Fixture: a ChangeVisibility action live from `start` to `stop`, asking `visible`.
fn change_visibility(start: f32, stop: f32, visible: bool) -> Action {
    let mut x = action(ActionKind::ChangeVisibility, 60, start, stop);
    x.visible = visible;
    x
}

/// Fixture: a TogglePhysics action live from `start` to `stop`, its switch `on`.
fn toggle_physics(start: f32, stop: f32, on: bool) -> Action {
    let mut x = action(ActionKind::TogglePhysics, 60, start, stop);
    x.cloth_physics = on;
    x
}

/// `ActionTogglePhysics::Update` (0x007CFC90): a live update hands the action's byte (+0x28, `MOVZX` at 0x007CFC90)
/// to `SetClothPhysics` on its actor (+0x10): the actor's switch is the action's, on or off.
#[test]
fn action_toggle_physics_update_0x007cfc90_a_live_update_gives_the_actor_its_switch() {
    for on in [false, true] {
        let actors = [actor(7, vec![toggle_physics(0.0, 2.0, on)])];
        let (state, _) = ran(&actors, &FLAT, 1.0);
        assert_eq!(state.cloth_physics, Some(on));
    }
}

/// `ActionTogglePhysics::Update` (0x007CFC90) reads neither dt nor tLocal (its five instructions read +0x28 and
/// +0x10 alone): the switch is the same at every time of its window.
#[test]
fn action_toggle_physics_update_0x007cfc90_the_time_does_not_change_the_switch() {
    let actors = [actor(7, vec![toggle_physics(0.0, 4.0, false)])];
    for t in [0.0, 1.0, 2.5, 4.0] {
        let (state, _) = ran(&actors, &FLAT, t);
        assert_eq!(state.cloth_physics, Some(false), "at {t}");
    }
}

/// `ActionTogglePhysics::Update` (0x007CFC90) runs only while its action is live: before its start the actor has no
/// switch from the cut, and its model's cloth keeps its own.
#[test]
fn action_toggle_physics_update_0x007cfc90_no_switch_before_its_first_update() {
    let actors = [actor(7, vec![toggle_physics(1.0, 2.0, false)])];
    let (state, _) = ran(&actors, &FLAT, 0.5);
    assert_eq!(state.cloth_physics, None);
}

/// `ActionTogglePhysics::Update` (0x007CFC90): each update writes the switch afresh, so of two updates the later
/// wins, in the order the step reaches them.
#[test]
fn action_toggle_physics_update_0x007cfc90_the_latest_update_wins() {
    let actors = [actor(
        7,
        vec![toggle_physics(0.0, 1.0, false), toggle_physics(1.0, 2.0, true)],
    )];
    let (mut state, mut player) = ran(&actors, &FLAT, 0.5);
    assert_eq!(state.cloth_physics, Some(false));
    run(&actors, &FLAT, 1.5, &mut state, &mut player);
    assert_eq!(state.cloth_physics, Some(true));
}

/// `ActionTogglePhysics::Update` (0x007CFC90) only sets the switch, and the action has no reset of its own: past
/// its stop the actor keeps what the latest update gave it.
#[test]
fn action_toggle_physics_update_0x007cfc90_the_switch_stands_after_its_stop() {
    let actors = [actor(7, vec![toggle_physics(1.0, 2.0, false)])];
    let (mut state, mut player) = ran(&actors, &FLAT, 1.5);
    run(&actors, &FLAT, 9.0, &mut state, &mut player);
    assert_eq!(state.cloth_physics, Some(false));
}

/// `ActionChangeVisibility::Update` (0x007D44C0): a live update calls `Actor::SetVisible` once (CALL at 0x007D44C8)
/// with the action's visible byte (+0x28): a hide asks false, a show true.
#[test]
fn change_visibility_0x007d44c0_a_live_update_calls_set_visible_with_its_byte() {
    for visible in [false, true] {
        let actors = [actor(7, vec![change_visibility(0.0, 2.0, visible)])];
        let (state, _) = ran(&actors, &FLAT, 1.0);
        assert_eq!(state.set_visible_calls, [visible]);
    }
}

/// `ActionChangeVisibility::Update` (0x007D44C0) is called only while its action is live (`Advance` 0x007DA1E0):
/// before its start and after its stop there is no `SetVisible` call.
#[test]
fn change_visibility_0x007d44c0_no_call_outside_its_window() {
    let actors = [actor(7, vec![change_visibility(1.0, 2.0, false)])];
    for t in [0.5, 3.0] {
        let (state, _) = ran(&actors, &FLAT, t);
        assert!(state.set_visible_calls.is_empty(), "at {t}");
    }
}

/// `ActionChangeVisibility::Update` (0x007D44C0): every live update calls `SetVisible`, in the order the updates
/// come, so a hide then a show within the same frame's step times each reach it.
#[test]
fn change_visibility_0x007d44c0_every_update_calls_in_order() {
    let actors = [actor(
        7,
        vec![change_visibility(0.0, 1.0, false), change_visibility(1.0, 2.0, true)],
    )];
    let (mut state, mut player) = ran(&actors, &FLAT, 0.5);
    run(&actors, &FLAT, 1.0, &mut state, &mut player);
    run(&actors, &FLAT, 1.5, &mut state, &mut player);
    // At 1.0 both are live (the window's ends are inclusive): the hide, then the show.
    assert_eq!(state.set_visible_calls, [false, false, true, true]);
    assert!(!state.hidden, "the latest asked is a show");
}

/// `ActionChangeVisibility::Update` (0x007D44C0) reads neither dt nor tLocal: the same action asks the same at any
/// time of its window.
#[test]
fn change_visibility_0x007d44c0_the_time_does_not_change_the_call() {
    let actors = [actor(7, vec![change_visibility(0.0, 4.0, false)])];
    let (mut state, mut player) = (ActorState::default(), PlayerState::default());
    for t in [0.0, 1.0, 2.5, 4.0] {
        run(&actors, &FLAT, t, &mut state, &mut player);
    }
    assert_eq!(state.set_visible_calls, [false; 4]);
}

/// `ActionChangeVisibility::Update` (0x007D44C0) only calls `SetVisible` (its five instructions restore nothing):
/// the actor stays as its latest update asked after the action's stop, hidden by a hide, shown again by a later
/// show.
#[test]
fn change_visibility_0x007d44c0_the_latest_ask_stands_after_its_stop() {
    let actors = [actor(
        7,
        vec![change_visibility(1.0, 2.0, false), change_visibility(5.0, 6.0, true)],
    )];
    let (mut state, mut player) = (ActorState::default(), PlayerState::default());
    for (t, hidden) in [(0.5, false), (1.5, true), (4.0, true), (5.5, false), (9.0, false)] {
        run(&actors, &FLAT, t, &mut state, &mut player);
        assert_eq!(state.hidden, hidden, "at {t}");
    }
    assert_eq!(state.set_visible_calls, [false, true]);
}

/// The draw action's step: one actor whose only action is a DrawWeapon live from 0 to 2, with these flags.
fn draw_weapon(main: bool, off: bool) -> [Actor; 1] {
    let mut draw = action(ActionKind::DrawWeapon, 60, 0.0, 2.0);
    draw.draw_main = main;
    draw.draw_off = off;
    [actor(7, vec![draw])]
}

/// `ActionDrawWeapon::Update` 0x007D1210 attaches both slots on every update it runs (no done flag), so a later
/// update asks the action's hands again over whatever was asked between.
#[test]
fn action_draw_weapon_update_0x007d1210_asks_again_every_live_update() {
    let actors = draw_weapon(true, true);
    let (mut state, mut player) = ran(&actors, &FLAT, 0.5);
    assert_eq!(state.weapons, Some((true, true)));
    state.weapons = Some((false, false));
    run(&actors, &FLAT, 1.0, &mut state, &mut player);
    assert_eq!(state.weapons, Some((true, true)));
}

/// 0x007D1210: the two bytes are read apart, so every pair is passed as it is (the off hand drawn, the main not):
/// slot 3, the main hand, follows +0x28 (`draw_main`) alone (0x007D1213; `AttachSlot(3, ..)`'s column is 0x48859B70
/// drawn, 0x7083F7D4 sheathed), and slot 4, the off hand, +0x29 (`draw_off`) alone (0x007D122C; `AttachSlot(4,
/// ..)`'s column is 0x9CC4A4AF drawn, 0xA4C2C80B sheathed).
#[test]
fn action_draw_weapon_update_0x007d1210_hands_are_independent() {
    for pair in [(false, false), (true, false), (false, true), (true, true)] {
        let (state, _) = ran(&draw_weapon(pair.0, pair.1), &FLAT, 0.5);
        assert_eq!(state.weapons, Some(pair));
    }
}

/// `ActionSetFog::Update` (0x007CE6F0): a live SetFog whose flag (+0x28) is set passes its own record to
/// `SetFogOverride` (the PUSH at 0x007CE722), so the override is that action's fog.
#[test]
fn action_set_fog_update_0x007ce6f0_puts_its_fog_on_while_its_flag_is_set() {
    let mut fog = action(ActionKind::SetFog, 60, 0.0, 2.0);
    fog.fog = true;
    let actors = [actor(7, vec![action(ActionKind::SpeakLine, 60, 0.0, 2.0), fog])];
    let (_, player) = ran(&actors, &FLAT, 1.0);
    assert_eq!(player.fog, Some((0, 1)));
}

/// `ActionSetFog::Update` (0x007CE6F0): with the flag clear the pointer is masked to null (NEG/SBB/AND at
/// 0x007CE70A..0x007CE720), and `SetFogOverride(null)` clears the override: a fog already on is taken off.
#[test]
fn action_set_fog_update_0x007ce6f0_clears_the_override_while_its_flag_is_clear() {
    let actors = [actor(7, vec![action(ActionKind::SetFog, 60, 0.0, 2.0)])];
    let mut state = ActorState::default();
    let mut player = PlayerState {
        fog: Some((3, 0)),
        ..PlayerState::default()
    };
    run(&actors, &FLAT, 1.0, &mut state, &mut player);
    assert_eq!(player.fog, None);
}

/// `ActionSetFog::Update` (0x007CE6F0) calls `SetFogOverride` afresh each live update, so the last live SetFog in
/// the list's order decides it: a later one with its flag clear takes off an earlier one's fog, a later one set
/// replaces it.
#[test]
fn action_set_fog_update_0x007ce6f0_the_last_live_set_fog_decides_the_override() {
    let mut on = action(ActionKind::SetFog, 60, 0.0, 2.0);
    on.fog = true;
    let off = action(ActionKind::SetFog, 60, 0.0, 2.0);
    let (mut state, mut player) = (ActorState::default(), PlayerState::default());
    run(
        &[actor(7, vec![on.clone(), off.clone()])],
        &FLAT,
        1.0,
        &mut state,
        &mut player,
    );
    assert_eq!(player.fog, None, "the later clear one nulls it");
    run(
        &[actor(7, vec![off, on.clone(), on])],
        &FLAT,
        1.0,
        &mut state,
        &mut player,
    );
    assert_eq!(player.fog, Some((0, 2)), "the later set one's record");
}

/// Only a live SetFog is updated (`Advance` 0x007DA1E0's liveness test); past its stop no call is made, so the fog
/// it put on stays (only `ActionSetFog::Reset` 0x007CD3F0 passes null at the teardown).
#[test]
fn a_set_fog_past_its_stop_leaves_its_fog_on() {
    let mut fog = action(ActionKind::SetFog, 60, 0.0, 2.0);
    fog.fog = true;
    let actors = [actor(7, vec![fog])];
    let (mut state, mut player) = ran(&actors, &FLAT, 1.0);
    run(&actors, &FLAT, 5.0, &mut state, &mut player);
    assert_eq!(player.fog, Some((0, 0)));
}
