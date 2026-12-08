//! Stage-local placement, ground snapping, and room and light-subset updates.

use crate::math::angle::degrees_to_radians;
use crate::math::{Quat, Vec3};
use crate::rendering::lights::subset::NO_CELL_SUBSET;

use super::super::{
    actions::{ActionKind, jump_applies_at_bind},
    actor::{get_stage_local_orientation, get_stage_local_position, set_stage_place},
    curve::slope_at,
    euler, heading_degrees,
};
use super::{Action, Actor, ActorState, Ctx, JumpPose};

pub(super) const JUMP_TO_PLACE: u8 = ActionKind::JumpToPlace as u8;

/// The range `SnapToWalkmesh` (0x007DA4F0) casts its ray down from first: 2.0 above the place (the float at 0x00AE1998,
/// `FLD` at 0x007DA4F0), then from [`SNAP_FAR_RANGE`] if that met nothing.
pub const SNAP_NEAR_RANGE: f32 = 2.0;
/// The second range of `SnapToWalkmesh` (0x007DA4F0): 100000.0 above the place (the float at 0x00B23304, `FLD` at
/// 0x007DA513), tried only when the near ray found no ground.
pub const SNAP_FAR_RANGE: f32 = 100_000.0;

/// `Actor::SnapToWalkmesh` (0x007DA4F0): the place with its z the highest accepted hit of the physics scene's ray down
/// from 2.0 above it (the first `TraceGroundHeight` at 0x007DA503, the second from 100000.0 after it; `trace` here),
/// else from 100000.0 above; none where neither ray meets anything accepted, and the place is then left as it is.
pub fn snap_to_walkmesh(place: Vec3, trace: impl Fn(Vec3, f32) -> Option<f32>) -> Option<Vec3> {
    [SNAP_NEAR_RANGE, SNAP_FAR_RANGE]
        .into_iter()
        .find_map(|range| trace(place, range))
        .map(|z| Vec3::new(place.x, place.y, z))
}

/// `Action::GetGroundDelta` (0x007DC890): how far [`snap_to_walkmesh`] moves a stage place's world position in z (the
/// snapped z less the place's, 0x007DC913), 0 where it meets no ground (0x007DC927). The world position is the stage's
/// position plus the stage-local place turned by the stage's orientation (`RotateVector` 0x007DC8D0, `ADDPS`
/// 0x007DC8DB).
pub fn get_ground_delta(local: Vec3, stage: (Vec3, Quat), trace: impl Fn(Vec3, f32) -> Option<f32>) -> f32 {
    let at = set_stage_place(local, stage.0, stage.1);
    snap_to_walkmesh(at, trace).map_or(0.0, |snapped| snapped.z - at.z)
}

/// `Actor::SetModelPlace` (0x007CF450), its light subset: what the actions that call it do after they put the actor's
/// place in its state (the callers: `SetStagePlace` 0x007D0660 at 0x007D06A8, `ActionLinkToActor::Update` 0x007D3F7F,
/// `ActionJumpToPlace::Update` 0x007DC863, `ActionJumpToCamera::Update` 0x007DF46A). The cell is the walk grid's under
/// the place (`GetCellData` 0x00A46870 finds one where the area has a grid; a cell without a subset reads -1,
/// `GetLightSubset` 0x00A49010).
pub fn set_model_place(ctx: &Ctx, a: usize, state: &mut ActorState) {
    let Some(place) = state.position else { return };
    let cell = ctx.grid.map(|g| {
        g.light_subset(place.xy())
            .and_then(|s| i32::try_from(s).ok())
            .unwrap_or(NO_CELL_SUBSET)
    });
    state.subset.set_model_place(ctx.mapped[a], ctx.light_occlusion, cell);
}

pub(super) fn set_place(ctx: &Ctx, a: usize, state: &mut ActorState, place: Vec3, store_base: bool) {
    state.position = Some(place);
    set_model_place(ctx, a, state);
    if store_base {
        state.base = place;
    }
}

pub(super) fn add_stage_delta(ctx: &Ctx, a: usize, state: &mut ActorState, delta: Vec3) {
    let (s, q) = ctx.stage;
    let (place, _) = standing(ctx, a, state);
    let local = get_stage_local_position(place, s, q);
    set_place(ctx, a, state, set_stage_place(local + delta, s, q), false);
}

pub(super) fn mul_stage_turn(ctx: &Ctx, a: usize, state: &mut ActorState, turn: Quat) {
    let q = ctx.stage.1;
    let (_, cur) = standing(ctx, a, state);
    state.orientation = Some(q * (get_stage_local_orientation(cur, q) * turn));
}

/// Where a position track puts its actor (`SetStagePlace` 0x007D0660): S.p + R(S.q)(O.p + R(O.q) c), `c` its three
/// curves' values, O the actor's origin and S the stage.
pub fn track_position(actor: &Actor, c: Vec3, stage: (Vec3, Quat)) -> Vec3 {
    let local = actor.origin_position + actor.origin_orientation.rotate(c);
    set_stage_place(local, stage.0, stage.1)
}

/// How an orientation track turns its actor (`SetStageLocalOrientation` 0x007CF6B0): S.q O.q and the yaw, pitch and
/// roll of its three curves in degrees ([`euler`], 0x004EE200).
pub fn track_orientation(actor: &Actor, angles: Vec3, stage: (Vec3, Quat)) -> Quat {
    stage.1 * actor.origin_orientation * euler(angles.x, angles.y, angles.z)
}

/// The velocity a position track (MoveSpline) stores on its actor (0x007D32F0, actor +0x70): its three curves' slopes
/// at the cut's time.
pub fn track_velocity(track: &Action, time: f32) -> Vec3 {
    let slope = |i: usize| track.curves.get(i).map_or(0.0, |c| slope_at(c, time));
    Vec3::new(slope(0), slope(1), slope(2))
}

/// The turn an orientation-follows-curve action gives: `Vector3::ToAngle` (0x004EE570, degrees, 0 along +y,
/// counter-clockwise) of the velocity the actor's position track stored (zero before one has, a yaw of 0), in the
/// stage's frame.
pub fn heading_turn(velocity: Vec3, stage: (Vec3, Quat)) -> Quat {
    stage.1 * euler(heading_degrees(velocity.xy()), 0.0, 0.0)
}

/// Where `ActionJumpToPlace::Update` (0x007DC720) puts its actor, the stage at `s` turned by `q`. The constructor
/// leaves the place at the origin and the orientation the identity (0x007DC580). With the stage's file (its buffer
/// checked at 0x007DC74B..0x007DC76E): the `tag` place's pose where it's found (`GetPlacePose` 0x007D1D40, its
/// quaternion as the file stores it, copied at 0x007D1DDA..0x007D1DF2 and never normalised), and where a `look_at`
/// place is named and found, the orientation is replaced by the yaw of the stage-local offset from the place to it
/// (`SUBPS` at 0x007DC7E6, `ToAngle`, `FromAxisAngle` about z), even for no offset; then, place found or not (the jump
/// at 0x007DC78A), the place is turned by the stage, moved to it and snapped (`RotateVector`, `SnapToWalkmesh`).
/// Without the file the stored pose stands untransformed. The orientation is stage-local either way, turned by the
/// stage as it's set (`SetStageLocalOrientation` 0x007CF6B0: `q * orientation`).
pub fn jump_to_place_pose(
    has_file: bool,
    place: impl Fn(&str) -> Option<(Vec3, Quat)>,
    tag: &str,
    look_at: &str,
    s: Vec3,
    q: Quat,
    snap: impl Fn(Vec3) -> Vec3,
) -> (Vec3, Quat) {
    if !has_file {
        return (Vec3::ZERO, q);
    }
    let found = place(tag);
    let (at, mut turn) = found.unwrap_or((Vec3::ZERO, Quat::IDENTITY));
    if found.is_some()
        && !look_at.is_empty()
        && let Some((look, _)) = place(look_at)
    {
        let yaw = degrees_to_radians((look - at).to_angle());
        turn = Quat::from_rotation_z(yaw);
    }
    (snap(s + q.rotate(at)), q * turn)
}

/// Where an actor stands and how it is turned, as its model's place and orientation read them (`Actor::GetPosition`
/// 0x007CDD30 under `GetStageLocalPosition` 0x007CF640, and `GetStageLocalOrientation` 0x007CF6F0): what a track or an
/// action last set, else a bound creature's place and turn when it was bound, else where its origin drew a figure (the
/// stage's place and turn of its origin).
pub(super) fn standing(ctx: &Ctx, a: usize, state: &ActorState) -> (Vec3, Quat) {
    standing_from(ctx, a, state.position, state.orientation)
}

/// [`standing`] of actor `a` from the place and turn the step last set for it (`position`, `orientation`), for an actor
/// whose state is not at hand (a camera target, of which the step has the place alone).
pub(super) fn standing_from(ctx: &Ctx, a: usize, position: Option<Vec3>, orientation: Option<Quat>) -> (Vec3, Quat) {
    let (s, q) = ctx.stage;
    let actor = &ctx.actors[a];
    let bound = ctx.bound_at[a];
    (
        position
            .or(bound.map(|b| b.0))
            .unwrap_or_else(|| s + q.rotate(actor.origin_position)),
        orientation
            .or(bound.map(|b| b.1))
            .unwrap_or_else(|| q * actor.origin_orientation),
    )
}

/// How far an actor has to move along an axis in a step for the step to find its room again: the float 0.001 at
/// 0x00AE7110, which `CutscenePlayer::Step` loads at 0x007DD82B.
pub const ROOM_MOVE_EPSILON: f32 = 0.001;

/// `EC::Cutscene::Actor::GetPosition` (0x007CDD30) as `CutscenePlayer::Step` (0x007DD4C0) asks it of each actor before
/// its times (the CALL at 0x007DD593, kept at the actor's +0xD0) and after them (0x007DD80C): where the actor stands
/// ([`standing`]).
pub fn get_position(ctx: &Ctx, a: usize, state: &ActorState) -> Vec3 {
    standing(ctx, a, state).0
}

/// Whether the end of `CutscenePlayer::Step` (0x007DD4C0, 0x007DD7B2..0x007DD882) finds an actor's room again. It does
/// for one with no room yet (+0x20 is -1, 0x007DD7B2), and for one that the step moved by more than
/// [`ROOM_MOVE_EPSILON`] along every one of the three axes, `before` being its place before the step's times (+0xD0)
/// and `after` its place now. A move within the epsilon along any one axis skips it (the three compares at 0x007DD831,
/// 0x007DD856 and 0x007DD875 each leave for the next actor unless the difference is strictly greater), so an actor that
/// crosses level ground keeps the room it had.
pub fn step_updates_room(room: Option<i32>, before: Vec3, after: Vec3) -> bool {
    let moved = |from: f32, to: f32| (from - to).abs() > ROOM_MOVE_EPSILON;
    room.is_none() || (moved(before.x, after.x) && moved(before.y, after.y) && moved(before.z, after.z))
}

/// `EC::Cutscene::Actor::UpdateRoom` (0x007D06C0): the room at the actor's place (`CCArea::RoomAt` 0x0067B3A0 of
/// `GetPosition`, 0x007D0702 and 0x007D070A; `room_at` here) becomes its model's (`GraphicsStructures::Object::SetRoom`
/// 0x00548D50, the entity's slot +0x3C or the plain model's +0x94, 0x007D072F), which is the room its meshes' lights
/// are chosen by, and its id the actor's own (+0x20, 0x007D0738). `drawn` is whether the actor has an entity or a model
/// (`GetEntity` 0x007CF410, `GetModelHandle` 0x007D0640): one with neither is left (0x007D06F1).
///
/// Left: the area with no layout (`RoomAt` answers null, 0x0067B3C4), where the model's room is cleared and the
/// actor's id kept: `room_at` answers none only where the host has no ground, and nothing is lit by rooms there.
pub fn update_room(drawn: bool, place: Vec3, room_at: impl FnOnce(Vec3) -> Option<i32>, state: &mut ActorState) {
    if !drawn {
        return;
    }
    if let Some(room) = room_at(place) {
        state.room = Some(room);
    }
}

/// The end of `CutscenePlayer::Step` (0x007DD4C0, the loop at 0x007DD770) for one actor: [`update_room`] where
/// [`step_updates_room`] asks for it, at the place the step left the actor ([`get_position`], the CALL at 0x007DD80C).
/// `before` is that place as it was before the step's times.
pub fn step_update_room(
    ctx: &Ctx,
    a: usize,
    before: Vec3,
    drawn: bool,
    room_at: impl FnOnce(Vec3) -> Option<i32>,
    state: &mut ActorState,
) {
    let after = get_position(ctx, a, state);
    if step_updates_room(state.room, before, after) {
        update_room(drawn, after, room_at, state);
    }
}

/// `ActionJumpToPlace::Update` (0x007DC720): the pose is found once (the done byte +0x48), every update putting the
/// actor there again (`SetModelPlace` and `SetStageLocalOrientation` at the end). [`jump_to_place_pose`] has the rule.
/// Neither of its times is read, so the step's update and the bind's ([`action_jump_to_place_on_bind`]) do the same.
pub fn action_jump_to_place_update(ctx: &Ctx, a: usize, n: usize, state: &mut ActorState) {
    let x = &ctx.actors[a].actions[n];
    let (s, q) = ctx.stage;
    let pose = *state.jumps.entry(n).or_insert_with(|| {
        let (position, orientation) = jump_to_place_pose(
            ctx.host.has_stage_file(),
            |tag| ctx.host.stage_place(tag),
            &x.tag,
            &x.look_at,
            s,
            q,
            |at| snap_to_walkmesh(at, |p, range| ctx.host.trace_ground_height(p, range)).unwrap_or(at),
        );
        JumpPose {
            position,
            orientation,
            fov: None,
        }
    });
    set_place(ctx, a, state, pose.position, true); // ActionJumpToPlace::Update CALL 0x007DC863, storeBase 1
    state.orientation = Some(pose.orientation);
}

/// `EC::Cutscene::Actor::ActionJumpToPlace::OnBind` (0x007CD3C0), the action's slot +0x20, which `Actor::Bind`
/// (0x007E36B0) calls on each of the actor's actions (+0x51C, the loop at 0x007E3A35) once it is bound: a JumpToPlace
/// that starts at or before 0 ([`jump_applies_at_bind`]) is updated at once (`Update(0, 0)` through
/// slot +0x4, CALL 0x007CD3DB, [`action_jump_to_place_update`]), so the actor stands at its place and its turn before
/// the first step. A jump that starts later is left to the step; an action of another kind is not this slot's (its own
/// class's +0x20), and nothing is done for it here.
pub fn action_jump_to_place_on_bind(ctx: &Ctx, a: usize, n: usize, state: &mut ActorState) {
    let x = &ctx.actors[a].actions[n];
    if x.kind_type == JUMP_TO_PLACE && jump_applies_at_bind(x.start) {
        action_jump_to_place_update(ctx, a, n, state);
    }
}
