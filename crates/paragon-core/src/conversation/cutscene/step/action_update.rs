//! Dispatch for live actions and updates to the actor and player state.

use crate::math::{Quat, Vec3};

use super::super::{
    actions::{self, ActionKind, link_attached, link_offset},
    actor::{get_stage_local_orientation, get_stage_local_position, set_stage_place},
    euler, shake as shake_noise,
};
use super::placement::{JUMP_TO_PLACE, add_stage_delta, mul_stage_turn, set_place, standing};
use super::{
    Action, ActorState, Ctx, JumpPose, Link, PlayerState, action_jump_to_place_update, animation_update, heading_turn,
    snap_to_walkmesh, track_orientation, track_position, track_velocity,
};

const ANIMATION: u8 = ActionKind::PlayAnimation as u8;
const ACTIVE_CAMERA: u8 = ActionKind::MakeActiveCamera as u8;
const CAMERA_FOV: u8 = ActionKind::CameraFov as u8;
const POSITION: u8 = ActionKind::MoveSpline as u8;
const ORIENTATION: u8 = ActionKind::Rotate as u8;

const JUMP_TO_CAMERA: u8 = ActionKind::JumpToCamera as u8;
pub(super) const HEADTRACKING: u8 = ActionKind::Headtracking as u8;
const AUTO_ADJUST_HEIGHT: u8 = ActionKind::AutoAdjustHeight as u8;
const CHANGE_VISIBILITY: u8 = ActionKind::ChangeVisibility as u8;
const DRAW_WEAPON: u8 = ActionKind::DrawWeapon as u8;
const LINK_TO_ACTOR: u8 = ActionKind::LinkToActor as u8;
const SHAKE: u8 = ActionKind::Shake as u8;
const LIGHT_RADIUS: u8 = ActionKind::LightRadius as u8;
const LIGHT_INTENSITY: u8 = ActionKind::LightIntensity as u8;
const LIGHT_COLOUR: u8 = ActionKind::LightColor as u8;
const SNAP_TO_WALKMESH: u8 = ActionKind::SnapToWalkmesh as u8;
const SET_GORE: u8 = ActionKind::SetGore as u8;
const TOGGLE_PHYSICS: u8 = ActionKind::TogglePhysics as u8;
const SET_FOG: u8 = ActionKind::SetFog as u8;
const ORIENTATION_FOLLOWS_CURVE: u8 = ActionKind::OrientationFollowsCurve as u8;

/// A shake that turns its actor (`ActionShake::Update` 0x007D0ED0's type 1).
pub(super) const SHAKE_TURNS: u8 = 1;
/// A shake that moves its actor (0x007D0ED0's type 2).
pub(super) const SHAKE_MOVES: u8 = 2;

/// The field of view a stage camera that is not found leaves its actor: the one the action's constructor stores
/// (`ActionJumpToCamera::ActionJumpToCamera` 0x007DC450, its +0x58).
pub(super) const STAGE_CAMERA_DEFAULT_FOV: f32 = 60.0;

/// A shake's update (`ActionShake::Update` 0x007D0ED0): only while tLocal <= stop - start, for a type 1 (a turn: the
/// noise's three values as yaw, pitch and roll in degrees, multiplied onto the actor's orientation) or a type 2 (a
/// move: added to its place in the stage's frame), with three tables, the one at `trunc(tLocal / 0.01)`. On top of what
/// the tracks left, not touching a stored base pose (storeBase 0, `PUSH 0x0` at 0x007D0FDB and 0x007D107B), so a shake
/// over no track accumulates. Both start from where the actor stands ([`standing`]: the model's turn and place as
/// `GetStageLocalOrientation` CALL 0x007D1009 and `GetStageLocalPosition` CALL 0x007D106B read them), so one no track
/// has placed yet shakes from its bound or drawn pose. The turn is the stage-local turn times `FromYawPitchRoll(v)`
/// (`Multiply` CALL 0x007D1014, the local turn first) set back stage-local (`SetStageLocalOrientation` CALL
/// 0x007D1020); the move is `v` added to the stage-local place (`ADDPS` at 0x007D1081) set back by `SetStagePlace`
/// (CALL 0x007D108A).
pub fn shake(ctx: &Ctx, a: usize, n: usize, t: f32, state: &mut ActorState, player: &mut PlayerState) {
    let x = &ctx.actors[a].actions[n];
    let tables = state.shakes.entry(n).or_insert_with(|| ctx.host.shake_tables(a, n));
    let local = t - x.start;
    if local > x.stop - x.start {
        return;
    }
    let Some(v) = shake_noise::sample(tables, local) else {
        return;
    };
    match x.shake_type {
        SHAKE_TURNS => {
            mul_stage_turn(ctx, a, state, euler(v.x, v.y, v.z));
            // The active camera actor of a line's cut also adds the turn to the conversation's offset
            // (0x007D1025..0x007D104F), which the crossing of category 50 has just reset where the shake's category is
            // below 50.
            if ctx.conversation && player.camera_id == Some(ctx.actors[a].id) {
                player.offset += v;
            }
        }
        SHAKE_MOVES => add_stage_delta(ctx, a, state, v), // SetStagePlace CALL 0x007D108A, then SetModelPlace
        _ => {}
    }
}

/// `EC::Cutscene::Actor::ActionTogglePhysics::Update` (0x007CFC90): every live update, the action's switch (the byte at
/// +0x28) handed to `Actor::SetClothPhysics` (0x007CF800), which turns the simulation of every cloth node in the tree
/// of the actor's model on or off (`Object::SetClothSimulationInTree` 0x005429E0, through
/// `ObjectNodeCloth::EnableSimulation` 0x00563570 and `DisableSimulation` 0x00563590). The model is the one
/// `Actor::GetEntity` (0x007CF410) gives, a mapped actor's creature's or the figure made from its creature template
/// (+0x1E0), through its slot 0x30 (0x007CF814); else the plain model made from its model's name (+0x154, made by
/// `Actor::Bind` at 0x007E38B5 and 0x007E38F7; the model handle `GetModelHandle` 0x007D0640 answers), through that
/// object's slot 0x134 with the same switch (0x007CF82E). The host puts the switch on the cloth of whichever the actor
/// draws.
pub fn action_toggle_physics_update(x: &Action, state: &mut ActorState) {
    state.cloth_physics = Some(x.cloth_physics);
}

/// An action's `Update` at a time, for what it does to its actor's state and the player's.
pub fn update_action(ctx: &Ctx, a: usize, n: usize, t: f32, state: &mut ActorState, player: &mut PlayerState) {
    let actor = &ctx.actors[a];
    let x = &actor.actions[n];
    let (s, q) = ctx.stage;
    let three = |ctx: &Ctx| Vec3::new(ctx.sample(a, n, 0, t), ctx.sample(a, n, 1, t), ctx.sample(a, n, 2, t));
    match x.kind_type {
        // MoveSpline (0x007D32F0): the place absolutely, and the curves' slopes stored as the actor's velocity.
        POSITION => {
            let place = track_position(actor, three(ctx), ctx.stage);
            set_place(ctx, a, state, place, true); // MoveSpline's SetStagePlace CALL 0x007D3388, storeBase 1
            state.velocity = track_velocity(x, t);
        }
        // ActionRotate::Update (0x007D3460): yaw, pitch and roll from curves 0 to 2, turned by the actor's base.
        ORIENTATION => state.orientation = Some(track_orientation(actor, three(ctx), ctx.stage)),
        // ActionCameraFOV::Update (0x007D3500): the camera's field of view is curve 0.
        CAMERA_FOV => state.fov = Some(ctx.sample(a, n, 0, t)),
        // The heading of the velocity a track stored, kept as the actor's turn (storeBase 1; 0x007CFD60).
        ORIENTATION_FOLLOWS_CURVE => state.orientation = Some(heading_turn(state.velocity, ctx.stage)),
        // AutoAdjustHeight (0x007D1280): each live update the place goes up by the lift, from wherever the actor stands
        // (the place read by the CALL at 0x007D1294 and set back by the one at 0x007D12B2): one no track or place has
        // set yet is lifted from its own place, a bound creature's where it was bound, a figure's where its origin drew
        // it. The lift is added to the stage-local place (`ADDPS` at 0x007D12AA), so it goes up the stage's z.
        AUTO_ADJUST_HEIGHT => add_stage_delta(ctx, a, state, Vec3::Z * ctx.auto_lift),
        JUMP_TO_PLACE => action_jump_to_place_update(ctx, a, n, state),
        // A stage camera (`ActionJumpToCamera::Update` 0x007DF2F0): the .stg's camera the action names, placed by the
        // host (`PlaceStageCamera`, the CALL at 0x007DF458), its field of view the camera's. Where none is found the
        // engine's pose stays its constructor's: the world's origin, unturned, a field of view of 60, outside the
        // stage. Found by the first update (+0x46), applied again by each.
        JUMP_TO_CAMERA => {
            let pose = *state.jumps.entry(n).or_insert_with(|| {
                ctx.host.stage_camera(a, n).unwrap_or(JumpPose {
                    position: Vec3::ZERO,
                    orientation: Quat::IDENTITY,
                    fov: Some(STAGE_CAMERA_DEFAULT_FOV),
                })
            });
            set_place(ctx, a, state, pose.position, true); // ActionJumpToCamera::Update CALL 0x007DF46A, storeBase 1
            state.orientation = Some(pose.orientation);
            state.fov = pose.fov;
        }
        ACTIVE_CAMERA if x.actor != -1 => {
            // -1 keeps the active camera; another id takes that actor's, or none (0x007D11E8).
            let id = x.actor.cast_unsigned();
            player.camera_id = ctx.actors.iter().any(|a| a.id == id).then_some(id);
        }
        // ActionChangeVisibility (0x007D44C0): every live update, nothing restoring it until the release.
        CHANGE_VISIBILITY => {
            state.hidden = !x.visible;
            state.set_visible_calls.push(x.visible);
        }
        ANIMATION => animation_update(ctx, a, n, t, state),
        SHAKE => shake(ctx, a, n, t, state, player),
        // ActionSnapToWalkmesh::Update (0x007DCD50): each live update, the place on the ground (where the area has
        // one). The trace's ranges 2.0 then 100000.0 and the place moved by the snapped delta, from the `JZ` at
        // 0x007DCD78 on. The world delta is added to the stage-local place (`ADDPS` at 0x007DCDE7) and `SetStagePlace`
        // turns it by the stage, so on a stage turned off the vertical the actor moves along the stage's z, not the
        // world's. The place snapped is where the actor stands (`GetPosition` CALL 0x007DCD64: one no track has placed
        // yet snaps from its bound or drawn place). The base place (+0x90, a world place) takes the delta as a
        // stage-local one and is put first, with storeBase (`PUSH 0x1` at 0x007DCDC6), so the model passes through it,
        // its light subset with it; the stage-local place moved by the delta is put after, without (`PUSH 0x0` at
        // 0x007DCDEF), and is where it stays.
        SNAP_TO_WALKMESH => {
            let (p, _) = standing(ctx, a, state);
            let snapped = snap_to_walkmesh(p, |at, range| ctx.host.trace_ground_height(at, range));
            let local = get_stage_local_position(p, s, q);
            if let Some((base, local)) = actions::snap_to_walkmesh(p, snapped, state.base, local) {
                set_place(ctx, a, state, set_stage_place(base, s, q), true); // SnapToWalkmesh CALL 0x007DCDDD
                set_place(ctx, a, state, set_stage_place(local, s, q), false); // SnapToWalkmesh CALL 0x007DCDFB
            }
        }
        SET_GORE => state.gore = Some(x.gore),
        TOGGLE_PHYSICS => action_toggle_physics_update(x, state),
        // The light actions, each `Actor::SetLight*` on the point lights of the actor's model every live update: the
        // radius (update 0x007D3520), the intensity (0x007D3550), the colour (0x007D3580).
        LIGHT_RADIUS => state.light.radius = Some(ctx.sample(a, n, 0, t)),
        LIGHT_INTENSITY => state.light.intensity = Some(ctx.sample(a, n, 0, t)),
        LIGHT_COLOUR => state.light.colour = Some(three(ctx).to_array()),
        SET_FOG => player.fog = x.fog.then_some((a, n)),
        // ActionLinkToActor::Update (0x007D3CF0): the model on the target's node, every live update until its length.
        LINK_TO_ACTOR => {
            if link_attached(x.start, x.stop, t - x.start) {
                // The actor's place and turn as `GetStageLocalPosition` (0x007CF640) and `GetStageLocalOrientation`
                // (0x007CF6F0) read them off its model: where it stands. Left: the engine reads the model itself
                // (`GetPosition` 0x007CDD30, `GetOrientation` 0x007CDEA0), which the link's dependency has moved onto
                // the node since the last update (0x00568DB0). A place or turn no track sets again before this update
                // is then read off the node, not from where the actor stood; that needs the model's drawn pose a frame
                // on, which the step does not hold.
                let offset = x.link_use_offset.then(|| {
                    let (world, world_turn) = standing(ctx, a, state);
                    let local = get_stage_local_position(world, s, q);
                    let turn = get_stage_local_orientation(world_turn, q);
                    link_offset(local, turn, actor.origin_position, actor.origin_orientation)
                });
                state.link = Some(Link {
                    target: x.actor,
                    node: x.node,
                    crust: x.link_is_target_crust,
                    offset,
                });
            }
        }
        // ActionDrawWeapon (0x007D1210): each hand's weapon on its drawn or sheathed node, every live update.
        DRAW_WEAPON => state.weapons = Some((x.draw_main, x.draw_off)),
        // `ActionHeadtracking::Update` (0x007D0D00), for what the actor's look-at flags take of it: with a look-at, its
        // first update with RealignStart sets the flags and realigns at once (0x007D0D7B to 0x007D0DB4); the look then
        // takes its own steps of a frame's length up to the action's time, each setting the applied flag (the store at
        // 0x007D0DF2) and handing `LookAt::Apply` its length (0x007D0E9A), which the host's look-at applies
        // ([`ActorState::head_steps`]).
        HEADTRACKING if ctx.has_look_at[a] => {
            if !state.updated.contains(&n) && x.realign_start {
                state.realign.update();
                state.realign_due = true;
            }
            let step = 1.0 / ctx.fps;
            let applied = state.head_applied.entry(n).or_insert(0.0);
            while *applied + step <= t - x.start {
                // Inclusive, as the substep test is (0x007D0EBF).
                *applied += step;
                state.head_steps.push(step); // LookAt::Apply(step, 0) CALL 0x007D0E9A
                state.realign.applied = true;
            }
        }
        _ => {}
    }
}
