//! The cutscene player's step over its actors (`CutscenePlayer::Step` 0x007DD4C0 down to each action's `Update`): which
//! action runs at a time, what it does to its actor's place, turn and the player's own state, and what the crossings
//! between the action categories do. The host (the app) owns what draws an actor and reads the files; it gives the step
//! the cut as plain data ([`Actor`], [`Action`]), answers its questions ([`Host`]: a curve's value, a clip's travel, the
//! stage file, the ground) and keeps each actor's [`ActorState`] beside its own handles.

use std::collections::{HashMap, HashSet};

use super::OFFSET_FADE;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::actions::AppliedGad;
use crate::conversation::cutscene::actor::AFTER_LAST;
use crate::conversation::cutscene::actor::BEFORE_FIRST;
use crate::conversation::cutscene::actor_gads::Extended;
use crate::conversation::cutscene::actor_gads::Placed;
use crate::conversation::cutscene::actor_realign::CrossingActor;
use crate::conversation::cutscene::actor_realign::Realign;
use crate::conversation::cutscene::curve::Vertex;
use crate::math::angle::degrees_to_radians;
use crate::math::{Quat, Vec3};
use crate::rendering::light_group::{CutActorSubset, NO_CELL_SUBSET};

const ANIMATION: u8 = ActionKind::PlayAnimation as u8;
const ACTIVE_CAMERA: u8 = ActionKind::MakeActiveCamera as u8;
const CAMERA_FOV: u8 = ActionKind::CameraFov as u8;
const POSITION: u8 = ActionKind::MoveSpline as u8;
const ORIENTATION: u8 = ActionKind::Rotate as u8;
const JUMP_TO_PLACE: u8 = ActionKind::JumpToPlace as u8;
const JUMP_TO_CAMERA: u8 = ActionKind::JumpToCamera as u8;
const HEADTRACKING: u8 = ActionKind::Headtracking as u8;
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
const SHAKE_TURNS: u8 = 1;
/// A shake that moves its actor (0x007D0ED0's type 2).
const SHAKE_MOVES: u8 = 2;

/// The field of view a stage camera that is not found leaves its actor: the one the action's constructor stores
/// (`ActionJumpToCamera::ActionJumpToCamera` 0x007DC450, its +0x58).
const STAGE_CAMERA_DEFAULT_FOV: f32 = 60.0;

/// How near its end (`tLocal > (stop - start) - 1e-5`, strict, 0x007DB77B) a clip with ExtendGad stores its last keys.
const EXTEND_NEAR_END: f32 = 1e-5;

/// What a weight curve's value is divided by (`clamp(curve 0 / 100, 0, 1)`: the double at 0x00AED110, `FDIV` at 0x007DB450,
/// clamped 0x007DB45A to 0x007DB486).
pub(super) const WEIGHT_SCALE: f32 = 100.0;

/// The range `SnapToWalkmesh` (0x007DA4F0) casts its ray down from first: 2.0 above the place (the float at 0x00AE1998,
/// `FLD` at 0x007DA4F0), then from [`SNAP_FAR_RANGE`] if that met nothing.
pub const SNAP_NEAR_RANGE: f32 = 2.0;
/// The second range of `SnapToWalkmesh` (0x007DA4F0): 100000.0 above the place (the float at 0x00B23304, `FLD` at
/// 0x007DA513), tried only when the near ray found no ground.
pub const SNAP_FAR_RANGE: f32 = 100_000.0;

/// An action as the step reads it: the fields of the cut's file its `Update` and the crossings use.
#[derive(Clone, Debug, Default)]
pub struct Action {
    pub kind_type: u8,
    pub category: u8,
    pub start: f32,
    pub stop: f32,
    /// Its curves' vertices, for a track's slope ([`crate::conversation::cutscene::curve::slope_at`]); a curve's value is the host's ([`Host::value`]).
    pub curves: Vec<Vec<Vertex>>,
    pub tag: String,
    pub look_at: String,
    /// A spoken line's string reference, `u32::MAX` for none.
    pub text: u32,
    pub visible: bool,
    pub draw_main: bool,
    pub draw_off: bool,
    /// The actor an action names (MakeActiveCamera's, LinkToActor's target).
    pub actor: i32,
    pub node: i32,
    pub realign_start: bool,
    pub realign_continue: bool,
    pub shake_type: u8,
    pub link_is_target_crust: bool,
    pub link_use_offset: bool,
    /// A TogglePhysics's switch (`ACTP`, the byte at the action's +0x28): cloth simulation on, or off.
    pub cloth_physics: bool,
    pub gore: f32,
    /// A SetFog whose fog is there and enabled.
    pub fog: bool,
    pub play_gad: bool,
    pub blend_gad: bool,
    pub extend_gad: bool,
    pub apply_future_gads: bool,
}

/// An actor as the step reads it.
#[derive(Clone, Debug)]
pub struct Actor {
    pub id: u32,
    pub origin_position: Vec3,
    /// Its origin's turn, made unit as it is read (`Quaternion::Normalize` 0x0068CB00).
    pub origin_orientation: Quat,
    pub pose: Option<i32>,
    pub previous_pose: Option<i32>,
    pub camera_target: Option<u32>,
    pub actions: Vec<Action>,
}

/// An ActionLinkToActor live before its end: the target actor's id, the node (a `weaponparts.gda` row, or a crust hook's id
/// when `crust`; -1 the target's default node), and the offset from the node when the action has UseOffset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Link {
    pub target: i32,
    pub node: i32,
    pub crust: bool,
    pub offset: Option<(Vec3, Quat)>,
}

/// A stage jump's pose, found by its first update (`+0x46`, `+0x60`) and applied again by every one after.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JumpPose {
    pub position: Vec3,
    pub orientation: Quat,
    pub fov: Option<f32>,
}

/// What an actor's light actions (33 to 35) last wrote: the radius, the intensity and the colour (red, green, blue).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Light {
    pub radius: Option<f32>,
    pub intensity: Option<f32>,
    pub colour: Option<[f32; 3]>,
}

/// An actor's state as the step leaves it, carried from step to step.
#[derive(Clone, Debug, Default)]
pub struct ActorState {
    pub position: Option<Vec3>,
    pub orientation: Option<Quat>,
    /// Its base place (`Actor` +0x90): zero from the constructor (0x007DFC60), the world place `SetModelPlace` (0x007CF450)
    /// was last handed with storeBase set (MoveSpline's `SetStagePlace` CALL 0x007D3388, `ActionJumpToPlace::Update`
    /// 0x007DC863, `ActionJumpToCamera::Update` 0x007DF46A, the walkmesh snap's first CALL 0x007DCDDD). Only the walkmesh
    /// snap (0x007DCD81) reads it.
    ///
    /// Left: `ActionLinkToActor::Update` (0x007D3CF0) also stores it (`PUSH 0x1` at 0x007D3F45, `SetModelPlace` CALL
    /// 0x007D3F7F) with the place it reads off the target's node. The step only records the link and the host puts the
    /// model on the node, so the step holds no such place: a walkmesh snap after a link moves the base the actor had
    /// before the link.
    pub base: Vec3,
    /// The light subset its model holds (`Actor::SetModelPlace` 0x007CF450).
    pub subset: CutActorSubset,
    /// The room it was last found in (`Actor` +0x20, the id of the room `Actor::UpdateRoom` 0x007D06C0 gave its model):
    /// none is the constructor's -1 (0x007DFCA6), until the first step that finds one ([`step_update_room`]).
    pub room: Option<i32>,
    /// Its field of view as a camera (degrees), from its CameraFOV.
    pub fov: Option<f32>,
    /// The velocity its position track last stored (actor +0x70), which OrientationFollowsCurve turns it by.
    pub velocity: Vec3,
    /// Hidden by its latest ChangeVisibility (32).
    pub hidden: bool,
    /// The `Actor::SetVisible` (0x007D4220) calls its ChangeVisibility updates made since the host last took them, in
    /// order: one for each live update, with the action's visible byte (`ActionChangeVisibility::Update` 0x007D44C0, the
    /// `MOVZX` of +0x28 at 0x007D44C0 and the CALL at 0x007D44C8). None before any is live, none after its stop.
    pub set_visible_calls: Vec<bool>,
    /// What its light actions (33 to 35) last wrote.
    pub light: Light,
    /// The link its live LinkToActor (27) holds it in this step, if any.
    pub link: Option<Link>,
    /// What its latest DrawWeapon (41) asks: the main hand's weapon drawn, the off hand's.
    pub weapons: Option<(bool, bool)>,
    /// Each stage jump's pose, found by its first update.
    pub jumps: HashMap<usize, JumpPose>,
    /// The clips that ended with ExtendGad, each leaving its last key on the actor, in the order they ended, and which
    /// have (`+0x548`).
    pub extended: Vec<Extended>,
    pub extended_done: HashSet<usize>,
    /// Its clip records (+0x528): the animation actions whose update added their clip, in the order they were added, each
    /// dropped once its window no longer covers the time (`RemoveAnimationsNotCovering` 0x007D6080).
    pub recorded: Vec<usize>,
    /// Each animation action's applied travel (the action's +0x90 the position, +0xA0 the orientation): reset at the start
    /// of each of its updates (`ResetAppliedGad` CALL 0x007DB437), set by a direct step (`ApplyGadStep` 0x007D92E0), here
    /// with the position turned by the stage as the actor's place is.
    pub applied: HashMap<usize, (Vec3, Quat)>,
    /// The blend list (+0x538): weight, delta and orientation of the clips with BlendGad, resolved after category 20.
    pub blend: Vec<(f32, Vec3, Quat)>,
    /// Each shake's noise tables (x, y, z), made by its first update.
    pub shakes: HashMap<usize, Vec<Vec<f32>>>,
    /// The gore level its latest SetGore (45) gave it (field 5750), none until the action has updated.
    pub gore: Option<f32>,
    /// The cloth switch its latest TogglePhysics (36) gave its model, none until the action has updated: whether the
    /// cloth nodes of its model simulate (`Actor::SetClothPhysics` 0x007CF800: the one `Actor::GetEntity` 0x007CF410
    /// gives, else its plain model at +0x154). Nothing sets it back (`SetClothPhysics` has no caller but the action's
    /// update), so the model keeps it after the cut.
    pub cloth_physics: Option<bool>,
    /// Its pose machinery (+0x450 to +0x4D8): the clips `UpdateFollowerAniHack` (0x007D6140) plays and their timing, as the
    /// constructor and the bind leave them ([`crate::conversation::cutscene::follower_ani_hack::PoseTimer`]), the transition's length taken at the actor's first crossing
    /// of category 20 (`UpdateBetweenCategories` 0x007D8610, 0x007D863B).
    pub pose: crate::conversation::cutscene::follower_ani_hack::PoseTimer,
    /// The pose loop has been played (+0x4DC, set by its first `PlayOrUpdateAnimation` 0x007CE330, at 0x007D6527).
    pub pose_loop_begun: bool,
    /// The look-at flags `RealignOrientation` keeps for it (`Actor` +0x15E to +0x162).
    pub realign: Realign,
    /// `RealignOrientation` (0x007D0850) ran at a step and its placement of the look-at is due: the host's look-at makes
    /// it, as the model's eye placement is its to read.
    pub realign_due: bool,
    /// The crossing reset its look-at to neutral (`ResetToNeutral` 0x006CAB90 and `ClearEyeOffsetRotation` 0x006CA130,
    /// called at 0x007D8692 and 0x007D86A0): the host's look-at makes it.
    pub reset_to_neutral_due: bool,
    /// The actions updated since the cut began (`Action` +0x14 cleared by `Advance`, 0x007DA4A5): a head tracking's first
    /// update is the first of these it is not in.
    pub updated: HashSet<usize>,
    /// Each head tracking's applied time (`ActionHeadtracking` +0x1C, 0 from its constructor 0x007DA820): the look's own
    /// steps of one frame's length, taken while they fall short of the action's time (0x007D0DBB to 0x007D0E00).
    pub head_applied: HashMap<usize, f32>,
    /// The look's steps taken since the host last applied them, in order: each the seconds `LookAt::Apply` is handed (the
    /// CALL at 0x007D0E9A, its dt the cut's frame length). The look-at of a bound actor turns by these alone (its own update
    /// is off, +0x16C clear): no step, no turn. The host drains them each frame, turned by or not: an `Apply` of a look-at
    /// that is off does nothing (0x006CA996).
    ///
    /// Left: 0x007D0E68, the step made the rest of the time (`t` less the applied time) where the player's +0x118 is set and
    /// +0x11E clear: both bytes are written by the player's constructors alone, as 0 (0x007E2844, 0x007E285E;
    /// [`crate::conversation::cutscene::actor::wants_substeps`]). 0x007D0DCF, the target's counter +0x164 raised and `GetModelPlacement`'s reset passed, with
    /// the player's +0x11E set: the same byte, never set.
    pub head_steps: Vec<f32>,
}

/// The player's own state the actions set: the active camera (+0x1D8), the SetFog whose fog is on the atmosphere's override
/// (its actor and action; the host has the fog's values), and the conversation's offset (+0x80) as the cut leaves it. The
/// subtitle is a line's first run's, not the step's ([`crate::conversation::cutscene::actions::action_speak_line_update`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerState {
    pub camera_id: Option<u32>,
    pub fog: Option<(usize, usize)>,
    pub offset: Vec3,
}

/// What the step asks of its host: the files' own samplers and the scene.
pub trait Host {
    /// An action's curve at the cut's time (`Curve::ValueAt` 0x007D2440); 0 for a curve it lacks.
    fn value(&self, actor: usize, action: usize, curve: usize, time: f32) -> f32;
    /// An animation action's clip's travel keys at the cut's time: the position and the orientation, each none where the
    /// clip has no such key.
    fn travel_at(&self, actor: usize, action: usize, time: f32) -> (Option<Vec3>, Option<Quat>);
    /// The last key of an animation action's travel, as `ActionPlayAnimation::AddExtendedGadAtEnd` (0x007D9450) reads
    /// it for the extend: the last three floats of the position list (the action's +0x9C) and the last four of the
    /// orientation list (+0xA4), whatever the keys' times; each none where its list is empty.
    fn travel_last_keys(&self, actor: usize, action: usize) -> (Option<Vec3>, Option<Quat>);
    /// A shake's noise tables, one for each of its curves ([`super::shake::action_shake`], 0x007DA990), made once by its first
    /// update.
    fn shake_tables(&self, actor: usize, action: usize) -> Vec<Vec<f32>>;
    /// `TraceGroundHeight` (0x007D8EB0): the highest accepted hit of the physics scene's ray down from `range` above the
    /// place; none where nothing accepted is met or the area has no scene.
    fn trace_ground_height(&self, place: Vec3, range: f32) -> Option<f32>;
    /// Whether the cut has a stage file (`ActionJumpToPlace::Update`'s buffer test, 0x007DC74B to 0x007DC76E).
    fn has_stage_file(&self) -> bool;
    /// A place of the stage file by its tag: its position and its turn as stored.
    fn stage_place(&self, tag: &str) -> Option<(Vec3, Quat)>;
    /// The stage camera a JumpToCamera action names, placed (`PlaceStageCamera`, the CALL at 0x007DF458), with its field
    /// of view; none where the file has no such camera.
    fn stage_camera(&self, actor: usize, action: usize) -> Option<JumpPose>;
    /// Whether an animation action's clip is an overlay (the action's +0x68, 0x007DB488).
    fn clip_is_overlay(&self, actor: usize, action: usize) -> bool;
}

/// What a step reads of the cut, apart from the actors' own state. The slices are by actor, in the cut's order.
pub struct Ctx<'a> {
    pub actors: &'a [Actor],
    pub stage: (Vec3, Quat),
    /// The actor the cut's CutsceneHenchmanTag names (the player's +0x22C).
    pub henchman: Option<usize>,
    /// The party leader's height less 1.75, for AutoAdjustHeight.
    pub auto_lift: f32,
    /// A line's cut: it has a conversation (+0x23C), and the offset it began with (+0x180).
    pub conversation: bool,
    pub incoming: Vec3,
    /// The player is seeking (state 5; the step's `playAll` clear), which `UpdateBetweenCategories` tests at 0x007D86EF.
    pub seeking: bool,
    /// The cut's frames a second (`CutscenePlayer` +4), whose reciprocal is the length of a head tracking's look steps
    /// (0x007D0DAA).
    pub fps: f32,
    /// The walk grid `GetCellData` (0x00A46870) reads, and the cut's light occlusion (the player's +0x28) `SetModelPlace`
    /// tests.
    pub grid: Option<&'a WalkGrid>,
    pub light_occlusion: bool,
    /// Whether each actor has a look-at (`GetLookAt` 0x007CF730: a creature or a figure drawn).
    pub has_look_at: &'a [bool],
    /// Whether each actor drives a creature of the area (its mapping tag found), not a figure of its own.
    pub mapped: &'a [bool],
    /// Each actor's transition clip's length where its model has an animation tree to find it in (`UpdateFollowerAniHack`
    /// 0x007D6140 looks only with the tree, +0x470, 0x007D6196), 0 where the tree has no such clip (`FindEntryIndex` 0x00812320
    /// answering -1 leaves the length 0); none without the tree.
    pub transition_clip: &'a [Option<f32>],
    /// Where and how each actor's creature stood when it was bound, none for one not bound.
    pub bound_at: &'a [Option<(Vec3, Quat)>],
    pub host: &'a dyn Host,
}

impl Ctx<'_> {
    fn sample(&self, a: usize, n: usize, curve: usize, t: f32) -> f32 {
        self.host.value(a, n, curve, t)
    }
}

/// `Actor::SnapToWalkmesh` (0x007DA4F0): the place with its z the highest accepted hit of the physics scene's ray down
/// from 2.0 above it (the first `TraceGroundHeight` at 0x007DA503, the second from 100000.0 after it; `trace` here), else
/// from 100000.0 above; none where neither ray meets anything accepted, and the place is then left as it is.
pub fn snap_to_walkmesh(place: Vec3, trace: impl Fn(Vec3, f32) -> Option<f32>) -> Option<Vec3> {
    [SNAP_NEAR_RANGE, SNAP_FAR_RANGE]
        .into_iter()
        .find_map(|range| trace(place, range))
        .map(|z| Vec3::new(place.x, place.y, z))
}

/// `Action::GetGroundDelta` (0x007DC890): how far [`snap_to_walkmesh`] moves a stage place's world position in z (the
/// snapped z less the place's, 0x007DC913), 0 where it meets no ground (0x007DC927). The world position is the stage's
/// position plus the stage-local place turned by the stage's orientation (`RotateVector` 0x007DC8D0, `ADDPS` 0x007DC8DB).
pub fn get_ground_delta(local: Vec3, stage: (Vec3, Quat), trace: impl Fn(Vec3, f32) -> Option<f32>) -> f32 {
    let at = crate::conversation::cutscene::actor::set_stage_place(local, stage.0, stage.1);
    snap_to_walkmesh(at, trace).map_or(0.0, |snapped| snapped.z - at.z)
}

/// `Actor::SetModelPlace` (0x007CF450), its light subset: what the actions that call it do after they put the actor's
/// place in its state (the callers: `SetStagePlace` 0x007D0660 at 0x007D06A8, `ActionLinkToActor::Update` 0x007D3F7F,
/// `ActionJumpToPlace::Update` 0x007DC863, `ActionJumpToCamera::Update` 0x007DF46A). The cell is the walk grid's under the
/// place (`GetCellData` 0x00A46870 finds one where the area has a grid; a cell without a subset reads -1,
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

/// Where a position track puts its actor (`SetStagePlace` 0x007D0660): S.p + R(S.q)(O.p + R(O.q) c), `c` its three
/// curves' values, O the actor's origin and S the stage.
pub fn track_position(actor: &Actor, c: Vec3, stage: (Vec3, Quat)) -> Vec3 {
    let local = actor.origin_position + actor.origin_orientation.rotate(c);
    crate::conversation::cutscene::actor::set_stage_place(local, stage.0, stage.1)
}

/// How an orientation track turns its actor (`SetStageLocalOrientation` 0x007CF6B0): S.q O.q and the yaw, pitch and roll
/// of its three curves in degrees ([`super::euler`], 0x004EE200).
pub fn track_orientation(actor: &Actor, angles: Vec3, stage: (Vec3, Quat)) -> Quat {
    stage.1 * actor.origin_orientation * super::euler(angles.x, angles.y, angles.z)
}

/// The velocity a position track (MoveSpline) stores on its actor (0x007D32F0, actor +0x70): its three curves' slopes at
/// the cut's time.
pub fn track_velocity(track: &Action, time: f32) -> Vec3 {
    let slope = |i: usize| {
        track
            .curves
            .get(i)
            .map_or(0.0, |c| crate::conversation::cutscene::curve::slope_at(c, time))
    };
    Vec3::new(slope(0), slope(1), slope(2))
}

/// The turn an orientation-follows-curve action gives: `Vector3::ToAngle` (0x004EE570, degrees, 0 along +y,
/// counter-clockwise) of the velocity the actor's position track stored (zero before one has, a yaw of 0), in the stage's
/// frame.
pub fn heading_turn(velocity: Vec3, stage: (Vec3, Quat)) -> Quat {
    stage.1 * super::euler(super::heading_degrees(velocity.xy()), 0.0, 0.0)
}

/// Where `ActionJumpToPlace::Update` (0x007DC720) puts its actor, the stage at `s` turned by `q`. The constructor leaves
/// the place at the origin and the orientation the identity (0x007DC580). With the stage's file (its buffer checked at
/// 0x007DC74B..0x007DC76E): the `tag` place's pose where it's found (`GetPlacePose` 0x007D1D40, its quaternion as the file
/// stores it, copied at 0x007D1DDA..0x007D1DF2 and never normalised), and where a `look_at` place is
/// named and found, the orientation is replaced by the yaw of the stage-local offset from the place to it (`SUBPS` at
/// 0x007DC7E6, `ToAngle`, `FromAxisAngle` about z), even for no offset; then, place found or not (the jump at
/// 0x007DC78A), the place is turned by the stage, moved to it and snapped (`RotateVector`, `SnapToWalkmesh`). Without the
/// file the stored pose stands untransformed. The orientation is stage-local either way, turned by the stage as it's set
/// (`SetStageLocalOrientation` 0x007CF6B0: `q * orientation`).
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

/// `Actor::Advance` (0x007DA1E0) at one time: every action in the actor's list in the file's order, each entered from the
/// category of the one before it (`UpdateBetweenCategories` 0x007D8610, called at 0x007DA354 before the liveness test, so
/// a live action or not), the live ones ([`crate::conversation::cutscene::actor::live`], the tests at 0x007DA382..0x007DA3D5) updated with their local
/// time (`t - start`, 0x007DA468, slot 1), and one last crossing to 0x7FFFFFFF after the list (0x007DA4DC). `play_all` is the step's flag: clear (a seek), it leaves
/// out the actions that answer true to slot 0x18 (the flag's nonzero test at 0x007DA3DF, the slot's call at 0x007DA40F,
/// [`crate::conversation::cutscene::actor::skips_when_seeking`]). Only the actions that set an actor's place, turn, look, camera, visibility or weapons
/// are updated here: sounds, voices and their subtitles, movies and faces are begun by the host, and an animation's clips
/// are the host's. `positions` are every actor's place as the step has it (for a camera target).
///
/// Not ported, of `Advance`:
/// - the crust's attach and show (0x007DA263..0x007DA2FD: the parent's model slots 0xDC and 0xD4 with the crust's model,
///   the crust's id pushed on the parent's +0x4F8, the crust's model shown through slot 0x9C): Paragon makes a crust no
///   model of its own (`player::bind_own_model`), the host draws it by its effects;
/// - the animation weight sum's zeroing (+0x4E4, 0x007DA1EF): the host sums its live clips' weights from zero each frame;
/// - the `dt` handed to each update (0x007DA481): no update here reads it, and the starts that do (a face, a movie) take
///   theirs from the step's times (`player::starts`);
/// - the first-update byte's store through the array's default entry (0x007DA4B6): the index is below the list's length
///   there, as it was at 0x007DA31C.
pub fn advance(
    ctx: &Ctx,
    a: usize,
    time: f32,
    play_all: bool,
    positions: &[Option<Vec3>],
    state: &mut ActorState,
    player: &mut PlayerState,
) {
    let actor = &ctx.actors[a];
    // A link holds only for the step it is updated in (it detaches at its length, and Reset detaches it).
    state.link = None;
    // `Advance` clears the offset, the skipped test and the realign flags first (0x007DA24E, 0x007DA255, 0x007DA25C).
    state.realign.advance();
    let mut from = BEFORE_FIRST;
    for (n, x) in actor.actions.iter().enumerate() {
        let to = i32::from(x.category);
        update_between_categories(ctx, a, (from, to), time, positions, state, player);
        from = to;
        if crate::conversation::cutscene::actor::live(x.start, x.stop, time)
            && (play_all || !crate::conversation::cutscene::actor::skips_when_seeking(x.kind_type))
        {
            update_action(ctx, a, n, time, state, player);
            // The update done, the action is no longer on its first (`Advance` stores 0 at +0x14, 0x007DA4AA).
            state.updated.insert(n);
        }
    }
    update_between_categories(ctx, a, (from, AFTER_LAST), time, positions, state, player);
}

/// `UpdateBetweenCategories` (0x007D8610) from one category to another: the crossing of 20 (the gads), then that of 50
/// (the camera target's re-aim and the conversation's offset).
pub fn update_between_categories(
    ctx: &Ctx,
    a: usize,
    (from, to): (i32, i32),
    t: f32,
    positions: &[Option<Vec3>],
    state: &mut ActorState,
    player: &mut PlayerState,
) {
    let (gads, offset) = crate::conversation::cutscene::actor::crossings(from, to);
    if gads {
        // `UpdateFollowerAniHack` (0x007D6140, called at 0x007D863B) for an actor with a pose (+0x450, the file's, as
        // [`crate::conversation::cutscene::actor::follower_pose_end`] reads it): with a transition clip named and no length yet it takes the clip's
        // (0x007D6179-0x007D622C), a clip of no length or none in the tree emptying the name, so the loop takes over at
        // once (0x007D6241-0x007D6259); it drops the clips not covering the time (`RemoveAnimationsNotCovering` CALL
        // 0x007D6279) and leaves its look-at flags ([`crate::conversation::cutscene::follower_ani_hack::follower_realign`]). The clips it plays are the host's
        // ([`crate::conversation::cutscene::follower_ani_hack::follower_pose_step`]).
        if ctx.actors[a].pose.is_some() {
            if state.pose.length == 0.0
                && state.pose.transition
                && let Some(length) = ctx.transition_clip[a]
            {
                state.pose.length = length;
                if length == 0.0 {
                    state.pose.transition = false;
                }
            }
            remove_animations_not_covering(ctx, a, state, t);
            let loop_now = !(state.pose.entering && t < state.pose.start)
                && (state.pose.start + state.pose.length <= t || !state.pose.transition);
            if loop_now && state.pose.entering {
                // The loop's offset zeroed once an entering clip is named (0x007D6460).
                state.pose.offset = 0.0;
            }
            let reset = crate::conversation::cutscene::follower_ani_hack::follower_realign(
                t,
                &state.pose,
                state.pose_loop_begun,
                ctx.has_look_at[a],
                &mut state.realign,
            );
            state.reset_to_neutral_due |= reset;
            state.pose_loop_begun |= loop_now;
        }
        cross_twenty(ctx, a, state);
        // `ResetClipGads` (CALL 0x007D8650): every clip record's applied travel reset, so only an undo in the step that
        // applied it takes anything back.
        state.applied.clear();
        // The look-at's part of the crossing (0x007D865E to 0x007D871F): for an actor with a look-at (a creature or a
        // figure), the neutral reset from a previous pose (0x007D866F to 0x007D86B7), then for a head tracking the flags
        // at the cut's start and by `RealignCont`, then `RealignOrientation`, whose placement is due.
        let actor = &ctx.actors[a];
        let kinds: Vec<u8> = actor.actions.iter().map(|x| x.kind_type).collect();
        let tracks: Vec<(bool, f32, f32)> = actor
            .actions
            .iter()
            .filter(|x| x.kind_type == HEADTRACKING)
            .map(|x| (x.realign_continue, x.start, x.stop))
            .collect();
        let crossed = state.realign.crossing(
            t,
            ctx.seeking,
            CrossingActor {
                has_look_at: ctx.has_look_at[a],
                has_headtracking: crate::conversation::cutscene::actor_realign::has_headtracking_action(&kinds),
                realign_cont_at: crate::conversation::cutscene::actor_realign::has_realign_cont_at(&tracks, t),
                // +0x454 and +0x458 as the bind left them (`UpdatePoseTransition` 0x007CE490, `ApplyFollowerAniHack`
                // 0x007E33C0).
                pose: state.pose.pose,
                previous_pose: state.pose.previous,
            },
        );
        state.reset_to_neutral_due |= crossed.reset_to_neutral;
        state.realign_due |= crossed.realign;
    }
    if offset {
        cross_fifty(ctx, a, t, positions, state, player);
    }
}

/// A clip's delta turned as the engine turns it before it is added or stored (`RotateGadDelta` 0x007D3C80): by the
/// actor's own orientation when it is the cut's henchman, then by the product of the extended GADs' orientations that
/// were applied directly ([`crate::conversation::cutscene::actor_gads::get_extended_gad_orientation`] 0x007D3A90). The henchman's own turn is
/// `GetStageLocalOrientation` applied to the vector first (0x007D3CA7), read off the model (`GetOrientation`
/// 0x007CDEA0): how the actor stands turned ([`standing`]), whether or not a track or action has set its turn yet. The
/// henchman is taken to be the actor the cut's CutsceneHenchmanTag names: that the player's +0x22C holds that actor is
/// not shown by 0x007D3C80 itself (#169, dev/inferences.csv).
pub fn rotate_gad_delta(ctx: &Ctx, a: usize, state: &ActorState, delta: Vec3) -> Vec3 {
    let mut delta = delta;
    if ctx.henchman == Some(a) {
        let (_, own) = standing(ctx, a, state);
        delta = crate::conversation::cutscene::actor::get_stage_local_orientation(own, ctx.stage.1).rotate(delta);
    }
    crate::conversation::cutscene::actor_gads::get_extended_gad_orientation(&state.extended).rotate(delta)
}

/// `ActionPlayAnimation::Update` (0x007DB400) as it bears on the actor's place: the action's applied travel reset (CALL
/// 0x007DB437); an action whose clip is no overlay (the action's +0x68 clear, 0x007DB488) drops the actor's clip records
/// its window no longer covers (`RemoveAnimationsNotCovering` CALL 0x007DB4A7), each taking back the travel its action
/// last applied directly (`UndoAppliedGad` 0x007D10B0, CALL 0x007D611E); its own clip recorded where it is not
/// (`VectorIndexOf` CALL 0x007DB6E5, the push CALL 0x007DB6F2); then the travel step ([`gad_update`]).
pub fn animation_update(ctx: &Ctx, a: usize, n: usize, t: f32, state: &mut ActorState) {
    state.applied.remove(&n);
    if !ctx.host.clip_is_overlay(a, n) {
        remove_animations_not_covering(ctx, a, state, t);
    }
    if !state.recorded.contains(&n) {
        state.recorded.push(n);
    }
    gad_update(ctx, a, n, t, state);
}

/// `Actor::RemoveAnimationsNotCovering` (0x007D6080): each clip record whose action's window does not cover `t` (`t <
/// start || stop <= t`) is dropped, in order, and its action's directly applied travel taken back (`UndoAppliedGad`
/// 0x007D10B0: only for a clip with PlayGad and neither BlendGad nor ExtendGad, 0x007D10C3..0x007D10D5; the place less
/// the delta, the turn times the conjugate, then `ResetAppliedGad` CALL 0x007D113E).
pub fn remove_animations_not_covering(ctx: &Ctx, a: usize, state: &mut ActorState, t: f32) {
    let actions = &ctx.actors[a].actions;
    let mut kept = Vec::with_capacity(state.recorded.len());
    for m in std::mem::take(&mut state.recorded) {
        let Some(y) = actions.get(m) else { continue };
        if crate::conversation::cutscene::actor::covers(y.start, y.stop, t) {
            kept.push(m);
            continue;
        }
        let Some((delta, turn)) = state.applied.remove(&m) else {
            continue;
        };
        let g = AppliedGad {
            play_gad: y.play_gad,
            blend_gad: y.blend_gad,
            extend_gad: y.extend_gad,
            position: delta,
            orientation: turn,
        };
        let place = state.position.unwrap_or(Vec3::ZERO);
        let orientation = state.orientation.unwrap_or(Quat::IDENTITY);
        if let Some((p, o)) = crate::conversation::cutscene::actions::undo_applied_gad(&g, place, orientation) {
            if state.position.is_some() {
                state.position = Some(p);
                set_model_place(ctx, a, state); // UndoAppliedGad's SetStagePlace
            }
            if state.orientation.is_some() {
                state.orientation = Some(o);
            }
        }
    }
    state.recorded = kept;
}

/// An animation action with PlayGad (`AnimatedAction::Update` 0x007DB400, normally category 20): the clip's travel.
///
/// While it is live the keys are sampled at the time since its start and the delta rotated by [`rotate_gad_delta`]
/// (`ApplyGadStep` 0x007D92E0). Without BlendGad the position goes on the actor's stage-local place and the orientation
/// is `cur x gad` (0x007D93D1); with BlendGad it goes on the actor's blend list with the weight `clamp(curve 0 at the
/// cut's time / 100, 0, 1)` (0x007DB45A..0x007DB486, `AddBlendGad` 0x007D8180), resolved after category 20.
///
/// The step adds the sampled key whole to the actor's stage-local place (`GetStageLocalPosition` + key, `SetStagePlace`,
/// 0x007D92E0): the keys are the clip's travel from its start, read at the time since its start (no StartOffset, no
/// speed), so over a track, which sets the place afresh each step, the sum is the track plus the key; with no track
/// under it the place climbs by the key at every update, as in the engine. Place and turn both start from where the
/// actor stands ([`standing`]: the model's, as `GetStageLocalPosition` CALL 0x007D939E and `GetStageLocalOrientation`
/// CALL 0x007D93D1 read them), so an actor no track has placed yet travels from its bound or drawn pose.
///
/// A clip with ExtendGad that has reached its end (`tLocal > (stop - start) - 1e-5`, strict, 0x007DB77B) does not run its
/// live step: once (the flag at +0x84) its last keys are stored on the actor's extended list (`AddExtendedGadAtEnd`
/// 0x007D9450), the position rotated as above and the orientation as stored, with that weight if it has BlendGad and
/// none (-1) if not, and its ApplyFutureGads (+0x83). The engine's
/// update runs only for `t <= stop + 1e-4`, so the entry is made if a step lands in (stop - 1e-5, stop + 1e-4]: every
/// action's stop is a step time (0x007DD4C0), so this one does, exactly at the stop.
pub fn gad_update(ctx: &Ctx, a: usize, n: usize, t: f32, state: &mut ActorState) {
    let x = &ctx.actors[a].actions[n];
    if !x.play_gad {
        return;
    }
    let weight = (ctx.sample(a, n, 0, t) / WEIGHT_SCALE).clamp(0.0, 1.0);
    if x.extend_gad && t - x.start > (x.stop - x.start) - EXTEND_NEAR_END {
        if state.extended_done.insert(n) {
            // `AddExtendedGadAtEnd` (0x007D9450, called at 0x007DB77B's branch): the lists' last keys themselves.
            let (position, orientation) = ctx.host.travel_last_keys(a, n);
            let position = rotate_gad_delta(ctx, a, state, position.unwrap_or(Vec3::ZERO));
            // The last four floats as they are stored (`ReadFloat` 0x004EBD30 at 0x007D950A..0x007D955A), not normalised.
            state.extended.push(Extended {
                position,
                orientation: orientation.unwrap_or(Quat::IDENTITY),
                weight: x.blend_gad.then_some(weight),
                future: x.apply_future_gads,
            });
        }
        return;
    }
    let (position, orientation) = ctx.host.travel_at(a, n, t);
    let delta = rotate_gad_delta(ctx, a, state, position.unwrap_or(Vec3::ZERO));
    // The sampled key as `SampleRotationKeys` (CALL 0x007D9375) gives it: handed on, multiplied in and kept as it is, not
    // normalised (no call between 0x007D9375 and its uses at 0x007D93DC, 0x007D93FD and 0x007D943C touches it).
    let orientation = orientation.unwrap_or(Quat::IDENTITY);
    if x.blend_gad {
        state.blend.push((weight, delta, orientation));
        return;
    }
    let (s, q) = ctx.stage;
    let moved = q.rotate(delta);
    let (place, turn) = standing(ctx, a, state);
    // GetStageLocalPosition (CALL 0x007D939E) plus the delta (`ADDPS` at 0x007D93B5), set back by SetStagePlace.
    let local_place = crate::conversation::cutscene::actor::get_stage_local_position(place, s, q);
    state.position = Some(crate::conversation::cutscene::actor::set_stage_place(
        local_place + delta,
        s,
        q,
    ));
    set_model_place(ctx, a, state); // ApplyGadStep's SetStagePlace CALL 0x007D93BD
    // GetStageLocalOrientation (CALL 0x007D93D1) times the key (`Multiply` CALL 0x007D93DC, the local turn first), set
    // back by SetStageLocalOrientation (CALL 0x007D93E8, storeBase 0).
    let local_turn = crate::conversation::cutscene::actor::get_stage_local_orientation(turn, q) * orientation;
    state.orientation = Some(q * local_turn);
    // The step's travel kept as the action's applied record (+0x90, +0xA0), which an undo takes back.
    state.applied.insert(n, (moved, orientation));
}

/// The crossing of category 20 (`UpdateBetweenCategories` 0x007D8610 -> `ApplyExtendedGads` 0x007D84A0 at 0x007D8642,
/// then `ApplyBlendGads` 0x007D8240 at 0x007D8649): [`crate::conversation::cutscene::actor_gads::cross_twenty`] over the actor's extended and blend lists.
/// Both start from where the actor stands ([`standing`]: the model's place and turn, as `GetStageLocalPosition` and
/// `GetStageLocalOrientation` read them, ApplyBlendGads' CALL 0x007D842A and 0x007D8456), and an entry applied sets both
/// (`SetStagePlace` and `SetStageLocalOrientation`), so an actor no track has placed yet moves from its bound or drawn pose.
pub fn cross_twenty(ctx: &Ctx, a: usize, state: &mut ActorState) {
    let mut blend = std::mem::take(&mut state.blend);
    let (position, orientation) = standing(ctx, a, state);
    let mut placed = Some(Placed { position, orientation });
    let moved =
        crate::conversation::cutscene::actor_gads::cross_twenty(&mut placed, ctx.stage.1, &state.extended, &mut blend);
    if moved && let Some(placed) = placed {
        state.position = Some(placed.position);
        set_model_place(ctx, a, state); // ApplyExtendedGads' SetStagePlace CALL 0x007D859C, ApplyBlendGads' 0x007D8448
        state.orientation = Some(placed.orientation);
    }
}

/// The crossing of category 50 (`UpdateBetweenCategories` 0x007D8610 from 0x007D8740, once per step per actor).
///
/// An actor with a camera target (+0x80) is turned toward it first (0x007D8740..0x007D87F0): the unit vector to the
/// target's place in the stage's frame gives its yaw and pitch, its roll kept from its own stage-local turn, and that is
/// its turn (`SetStageLocalOrientation`, [`crate::conversation::cutscene::actor::camera_target_turn`]), before the offset below turns it further (the
/// offset's multiply is after the re-aim's store, 0x007D8811). Both places and the turn are the models' ([`standing`]):
/// an actor or a target no action has placed yet stands where it was bound or drawn. A target id no actor has
/// (`FindActorById` null, 0x007D8769) leaves the turn.
///
/// Then for the active camera actor of a line's cut (0x007D8816..0x007D8904): the conversation's offset (+0x80) becomes
/// the offset the cut began with (the player's +0x180, copied from the conversation by `MakeLineCutscene`, 0x007F0B19)
/// faded by `1 - t / 3` while `t <= 3` (the cut's time), and the actor is turned by it, `cur x FromYawPitchRoll(v)`
/// (0x007D88BE); past 3 s it is 0. A shake of kind 1 adds to it after this only where its category is 50 or more.
pub fn cross_fifty(
    ctx: &Ctx,
    a: usize,
    t: f32,
    positions: &[Option<Vec3>],
    state: &mut ActorState,
    player: &mut PlayerState,
) {
    let (stage_at, stage_turn) = ctx.stage;
    // The target found by its id (`FindActorById` 0x007D0470, kept at +0x84): where it stands as the step has it.
    let target = ctx.actors[a]
        .camera_target
        .and_then(|id| ctx.actors.iter().position(|x| x.id == id))
        .map(|i| standing_from(ctx, i, positions[i], None).0);
    if let Some(target) = target {
        // Both places through `GetStageLocalPosition` (CALLs 0x007D8774 and 0x007D8780), the roll from the actor's own
        // stage-local turn (CALL 0x007D87D3): the model's, as [`standing`] reads them.
        let (own, current) = standing(ctx, a, state);
        let local =
            |world: Vec3| crate::conversation::cutscene::actor::get_stage_local_position(world, stage_at, stage_turn);
        let turn = crate::conversation::cutscene::actor::camera_target_turn(
            local(own),
            local(target),
            crate::conversation::cutscene::actor::get_stage_local_orientation(current, stage_turn),
        );
        state.orientation = Some(stage_turn * turn);
    }
    if !ctx.conversation || player.camera_id != Some(ctx.actors[a].id) {
        return;
    }
    player.offset = Vec3::ZERO;
    if t <= OFFSET_FADE {
        let v = super::faded_offset(ctx.incoming, t);
        // The stage-local turn (`GetStageLocalOrientation` CALL 0x007D88CE, the model's: [`standing`]) times the offset's
        // (`Multiply` CALL 0x007D88D9, the local turn first), set back by `SetStageLocalOrientation` (CALL 0x007D88E4).
        let (_, o) = standing(ctx, a, state);
        let local_turn = crate::conversation::cutscene::actor::get_stage_local_orientation(o, stage_turn)
            * super::euler(v.x, v.y, v.z);
        state.orientation = Some(stage_turn * local_turn);
        player.offset += v;
    }
}

/// A shake's update (`ActionShake::Update` 0x007D0ED0): only while tLocal <= stop - start, for a type 1 (a turn: the
/// noise's three values as yaw, pitch and roll in degrees, multiplied onto the actor's orientation) or a type 2 (a move:
/// added to its place in the stage's frame), with three tables, the one at `trunc(tLocal / 0.01)`. On top of what the
/// tracks left, not touching a stored base pose (storeBase 0, `PUSH 0x0` at 0x007D0FDB and 0x007D107B), so a shake over
/// no track accumulates. Both start from where the actor stands ([`standing`]: the model's turn and place as
/// `GetStageLocalOrientation` CALL 0x007D1009 and `GetStageLocalPosition` CALL 0x007D106B read them), so one no track has
/// placed yet shakes from its bound or drawn pose. The turn is the stage-local turn times `FromYawPitchRoll(v)`
/// (`Multiply` CALL 0x007D1014, the local turn first) set back stage-local (`SetStageLocalOrientation` CALL 0x007D1020);
/// the move is `v` added to the stage-local place (`ADDPS` at 0x007D1081) set back by `SetStagePlace` (CALL 0x007D108A).
pub fn shake(ctx: &Ctx, a: usize, n: usize, t: f32, state: &mut ActorState, player: &mut PlayerState) {
    let x = &ctx.actors[a].actions[n];
    let (s, q) = ctx.stage;
    let tables = state.shakes.entry(n).or_insert_with(|| ctx.host.shake_tables(a, n));
    let local = t - x.start;
    if local > x.stop - x.start {
        return;
    }
    let Some(v) = super::shake::sample(tables, local) else {
        return;
    };
    match x.shake_type {
        SHAKE_TURNS => {
            let (_, turn) = standing(ctx, a, state);
            let local_turn = crate::conversation::cutscene::actor::get_stage_local_orientation(turn, q)
                * super::euler(v.x, v.y, v.z);
            state.orientation = Some(q * local_turn);
            // The active camera actor of a line's cut also adds the turn to the conversation's offset
            // (0x007D1025..0x007D104F), which the crossing of category 50 has just reset where the shake's category is
            // below 50.
            if ctx.conversation && player.camera_id == Some(ctx.actors[a].id) {
                player.offset += v;
            }
        }
        SHAKE_MOVES => {
            let (place, _) = standing(ctx, a, state);
            let local_place = crate::conversation::cutscene::actor::get_stage_local_position(place, s, q);
            state.position = Some(crate::conversation::cutscene::actor::set_stage_place(
                local_place + v,
                s,
                q,
            ));
            set_model_place(ctx, a, state); // SetStagePlace CALL 0x007D108A, then SetModelPlace
        }
        _ => {}
    }
}

/// Where an actor stands and how it is turned, as its model's place and orientation read them (`Actor::GetPosition`
/// 0x007CDD30 under `GetStageLocalPosition` 0x007CF640, and `GetStageLocalOrientation` 0x007CF6F0): what a track or an action
/// last set, else a bound creature's place and turn when it was bound, else where its origin drew a figure (the stage's
/// place and turn of its origin).
fn standing(ctx: &Ctx, a: usize, state: &ActorState) -> (Vec3, Quat) {
    standing_from(ctx, a, state.position, state.orientation)
}

/// [`standing`] of actor `a` from the place and turn the step last set for it (`position`, `orientation`), for an actor
/// whose state is not at hand (a camera target, of which the step has the place alone).
fn standing_from(ctx: &Ctx, a: usize, position: Option<Vec3>, orientation: Option<Quat>) -> (Vec3, Quat) {
    let (s, q) = ctx.stage;
    let actor = &ctx.actors[a];
    let bound = ctx.bound_at[a];
    let drawn = (s + q.rotate(actor.origin_position), q * actor.origin_orientation);
    (
        position.or(bound.map(|b| b.0)).unwrap_or(drawn.0),
        orientation.or(bound.map(|b| b.1)).unwrap_or(drawn.1),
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

/// `EC::Cutscene::Actor::ActionTogglePhysics::Update` (0x007CFC90): every live update, the action's switch (the byte at
/// +0x28) handed to `Actor::SetClothPhysics` (0x007CF800), which turns the simulation of every cloth node in the tree of
/// the actor's model on or off (`Object::SetClothSimulationInTree` 0x005429E0, through
/// `ObjectNodeCloth::EnableSimulation` 0x00563570 and `DisableSimulation` 0x00563590). The model is the one
/// `Actor::GetEntity` (0x007CF410) gives, a mapped actor's creature's or the figure made from its creature template
/// (+0x1E0), through its slot 0x30 (0x007CF814); else the plain model made from its model's name (+0x154, made by
/// `Actor::Bind` at 0x007E38B5 and 0x007E38F7; the model handle `GetModelHandle` 0x007D0640 answers), through that
/// object's slot 0x134 with the same switch (0x007CF82E). The host puts the switch on the cloth of whichever the actor
/// draws.
pub fn action_toggle_physics_update(x: &Action, state: &mut ActorState) {
    state.cloth_physics = Some(x.cloth_physics);
}

/// `ActionJumpToPlace::Update` (0x007DC720): the pose is found once (the done byte +0x48), every update putting the actor
/// there again (`SetModelPlace` and `SetStageLocalOrientation` at the end). [`jump_to_place_pose`] has the rule. Neither
/// of its times is read, so the step's update and the bind's ([`action_jump_to_place_on_bind`]) do the same.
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
    state.position = Some(pose.position);
    set_model_place(ctx, a, state); // ActionJumpToPlace::Update CALL 0x007DC863
    state.base = pose.position; // storeBase, `PUSH 0x1` at 0x007DC85D
    state.orientation = Some(pose.orientation);
}

/// `EC::Cutscene::Actor::ActionJumpToPlace::OnBind` (0x007CD3C0), the action's slot +0x20, which `Actor::Bind`
/// (0x007E36B0) calls on each of the actor's actions (+0x51C, the loop at 0x007E3A35) once it is bound: a JumpToPlace
/// that starts at or before 0 ([`crate::conversation::cutscene::actions::jump_applies_at_bind`]) is updated at once (`Update(0, 0)` through slot +0x4,
/// CALL 0x007CD3DB, [`action_jump_to_place_update`]), so the actor stands at its place and its turn before the first
/// step. A jump that starts later is left to the step; an action of another kind is not this slot's (its own
/// class's +0x20), and nothing is done for it here.
pub fn action_jump_to_place_on_bind(ctx: &Ctx, a: usize, n: usize, state: &mut ActorState) {
    let x = &ctx.actors[a].actions[n];
    if x.kind_type == JUMP_TO_PLACE && crate::conversation::cutscene::actions::jump_applies_at_bind(x.start) {
        action_jump_to_place_update(ctx, a, n, state);
    }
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
            state.position = Some(place);
            set_model_place(ctx, a, state); // MoveSpline's SetStagePlace CALL 0x007D3388
            state.base = place; // storeBase, `PUSH 0x1` at 0x007D3379
            state.velocity = track_velocity(x, t);
        }
        // ActionRotate::Update (0x007D3460): yaw, pitch and roll from curves 0 to 2, turned by the actor's base.
        ORIENTATION => state.orientation = Some(track_orientation(actor, three(ctx), ctx.stage)),
        // ActionCameraFOV::Update (0x007D3500): the camera's field of view is curve 0.
        CAMERA_FOV => state.fov = Some(ctx.sample(a, n, 0, t)),
        // The heading of the velocity a track stored, kept as the actor's turn (storeBase 1; 0x007CFD60).
        ORIENTATION_FOLLOWS_CURVE => state.orientation = Some(heading_turn(state.velocity, ctx.stage)),
        // AutoAdjustHeight (0x007D1280): each live update the place goes up by the lift, from wherever the actor stands
        // (the place read by the CALL at 0x007D1294 and set back by the one at 0x007D12B2): one no track or place has set
        // yet is lifted from its own place, a bound creature's where it was bound, a figure's where its origin drew it.
        // The lift is added to the stage-local place (`ADDPS` at 0x007D12AA), so it goes up the stage's z.
        AUTO_ADJUST_HEIGHT => {
            let (standing, _) = standing(ctx, a, state);
            let local = crate::conversation::cutscene::actor::get_stage_local_position(standing, s, q);
            state.position = Some(crate::conversation::cutscene::actor::set_stage_place(
                local + Vec3::Z * ctx.auto_lift,
                s,
                q,
            ));
            set_model_place(ctx, a, state); // AutoAdjustHeight's SetStagePlace CALL 0x007D12B2
        }
        JUMP_TO_PLACE => action_jump_to_place_update(ctx, a, n, state),
        // A stage camera (`ActionJumpToCamera::Update` 0x007DF2F0): the .stg's camera the action names, placed by the
        // host (`PlaceStageCamera`, the CALL at 0x007DF458), its field of view the camera's. Where none is found the
        // engine's pose stays its constructor's: the world's origin, unturned, a field of view of 60, outside the stage.
        // Found by the first update (+0x46), applied again by each.
        JUMP_TO_CAMERA => {
            let pose = *state.jumps.entry(n).or_insert_with(|| {
                ctx.host.stage_camera(a, n).unwrap_or(JumpPose {
                    position: Vec3::ZERO,
                    orientation: Quat::IDENTITY,
                    fov: Some(STAGE_CAMERA_DEFAULT_FOV),
                })
            });
            state.position = Some(pose.position);
            set_model_place(ctx, a, state); // ActionJumpToCamera::Update CALL 0x007DF46A
            state.base = pose.position; // storeBase, `PUSH 0x1` at 0x007DF464
            state.orientation = Some(pose.orientation);
            state.fov = pose.fov;
        }
        ACTIVE_CAMERA => {
            // -1 keeps the active camera; another id takes that actor's, or none (0x007D11E8).
            let ids: Vec<i32> = ctx.actors.iter().map(|a| a.id.cast_signed()).collect();
            let current = player
                .camera_id
                .and_then(|id| ctx.actors.iter().position(|a| a.id == id));
            player.camera_id = crate::conversation::cutscene::actions::make_active_camera(current, &ids, x.actor)
                .map(|i| ctx.actors[i].id);
        }
        // ActionChangeVisibility (0x007D44C0): every live update, nothing restoring it until the release.
        CHANGE_VISIBILITY => {
            state.hidden = !x.visible;
            state.set_visible_calls.push(x.visible);
        }
        ANIMATION => animation_update(ctx, a, n, t, state),
        SHAKE => shake(ctx, a, n, t, state, player),
        // ActionSnapToWalkmesh::Update (0x007DCD50): each live update, the place on the ground (where the area has one).
        // The trace's ranges 2.0 then 100000.0 and the place moved by the snapped delta, from the `JZ` at 0x007DCD78 on.
        // The world delta is added to the stage-local place (`ADDPS` at 0x007DCDE7) and `SetStagePlace` turns it by the
        // stage, so on a stage turned off the vertical the actor moves along the stage's z, not the world's.
        // The place snapped is where the actor stands (`GetPosition` CALL 0x007DCD64: one no track has placed yet snaps
        // from its bound or drawn place). The base place (+0x90, a world place) takes the delta as a stage-local one and is
        // put first, with storeBase (`PUSH 0x1` at 0x007DCDC6), so the model passes through it, its light subset with it;
        // the stage-local place moved by the delta is put after, without (`PUSH 0x0` at 0x007DCDEF), and is where it stays.
        SNAP_TO_WALKMESH => {
            let (p, _) = standing(ctx, a, state);
            let snapped = snap_to_walkmesh(p, |at, range| ctx.host.trace_ground_height(at, range));
            let local = crate::conversation::cutscene::actor::get_stage_local_position(p, s, q);
            if let Some((base, local)) =
                crate::conversation::cutscene::actions::snap_to_walkmesh(p, snapped, state.base, local)
            {
                let base = crate::conversation::cutscene::actor::set_stage_place(base, s, q);
                state.position = Some(base);
                set_model_place(ctx, a, state); // SnapToWalkmesh's SetStagePlace CALL 0x007DCDDD
                state.base = base;
                state.position = Some(crate::conversation::cutscene::actor::set_stage_place(local, s, q));
                set_model_place(ctx, a, state); // SnapToWalkmesh's SetStagePlace CALL 0x007DCDFB
            }
        }
        SET_GORE => state.gore = Some(x.gore),
        TOGGLE_PHYSICS => action_toggle_physics_update(x, state),
        // The light actions, each `Actor::SetLight*` on the point lights of the actor's model every live update: the radius
        // (update 0x007D3520), the intensity (0x007D3550), the colour (0x007D3580).
        LIGHT_RADIUS => state.light.radius = Some(ctx.sample(a, n, 0, t)),
        LIGHT_INTENSITY => state.light.intensity = Some(ctx.sample(a, n, 0, t)),
        LIGHT_COLOUR => state.light.colour = Some(three(ctx).to_array()),
        SET_FOG => player.fog = x.fog.then_some((a, n)),
        // ActionLinkToActor::Update (0x007D3CF0): the model on the target's node, every live update until its length.
        LINK_TO_ACTOR => {
            if crate::conversation::cutscene::actions::link_attached(x.start, x.stop, t - x.start) {
                // The actor's place and turn as `GetStageLocalPosition` (0x007CF640) and `GetStageLocalOrientation`
                // (0x007CF6F0) read them off its model: where it stands.
                // Left: the engine reads the model itself (`GetPosition` 0x007CDD30, `GetOrientation` 0x007CDEA0), which
                // the link's dependency has moved onto the node since the last update (0x00568DB0). A place or turn no
                // track sets again before this update is then read off the node, not from where the actor stood; that
                // needs the model's drawn pose a frame on, which the step does not hold.
                let offset = x.link_use_offset.then(|| {
                    let (world, world_turn) = standing(ctx, a, state);
                    let local = crate::conversation::cutscene::actor::get_stage_local_position(world, s, q);
                    let turn = crate::conversation::cutscene::actor::get_stage_local_orientation(world_turn, q);
                    crate::conversation::cutscene::actions::link_offset(
                        local,
                        turn,
                        actor.origin_position,
                        actor.origin_orientation,
                    )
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
        // 0x007D0DF2) and handing `LookAt::Apply` its length (0x007D0E9A), which the host's look-at applies ([`ActorState::head_steps`]).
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the turn of `ActionOrientationFollowsCurve::Update` (0x007CFD60) for `velocity` on `stage` points the actor's
    /// forward (+y) and up (+z).
    fn follows(velocity: Vec3, stage: (Vec3, Quat)) -> (Vec3, Vec3) {
        let turn = heading_turn(velocity, stage);
        (
            turn.rotate(Vec3::new(0.0, 1.0, 0.0)),
            turn.rotate(Vec3::new(0.0, 0.0, 1.0)),
        )
    }

    /// 0x007CFD60 faces its actor along `ToAngle` (0x004EE570) of the stored velocity: atan2(-x, y) degrees, 0 along +y and
    /// counter-clockwise, so a velocity along +x is -90 degrees and the actor faces +x, one along -x +90, a diagonal 45.
    #[test]
    fn action_orientation_follows_curve_update_0x007cfd60_faces_the_actor_along_its_velocity() {
        assert!(near(
            follows(Vec3::new(1.0, 0.0, 0.0), UNTURNED).0,
            Vec3::new(1.0, 0.0, 0.0)
        ));
        assert!(near(
            follows(Vec3::new(-1.0, 0.0, 0.0), UNTURNED).0,
            Vec3::new(-1.0, 0.0, 0.0)
        ));
        assert!(near(
            follows(Vec3::new(0.0, -2.0, 0.0), UNTURNED).0,
            Vec3::new(0.0, -1.0, 0.0)
        ));
        let h = std::f32::consts::FRAC_1_SQRT_2;
        assert!(near(
            follows(Vec3::new(-1.0, 1.0, 0.0), UNTURNED).0,
            Vec3::new(-h, h, 0.0)
        ));
        let yaw_of_x = heading_turn(Vec3::new(1.0, 0.0, 0.0), UNTURNED);
        assert!(
            yaw_of_x.dot(super::super::euler(-90.0, 0.0, 0.0)).abs() > 1.0 - 1e-5,
            "a yaw of -90 degrees"
        );
    }

    /// 0x007CFD60 makes a yaw alone (`FromYawPitchRoll(yaw, 0, 0)` at 0x007CFD94), from the velocity's x and y: its z and its
    /// length change nothing, and the actor stays upright.
    #[test]
    fn action_orientation_follows_curve_update_0x007cfd60_turns_by_a_yaw_alone() {
        let (flat, up) = follows(Vec3::new(1.0, 0.0, 0.0), UNTURNED);
        let (climbing, climbing_up) = follows(Vec3::new(3.0, 0.0, 5.0), UNTURNED);
        assert!(near(flat, climbing), "z and length ignored");
        assert!(near(up, Vec3::new(0.0, 0.0, 1.0)));
        assert!(near(climbing_up, Vec3::new(0.0, 0.0, 1.0)), "no pitch, no roll");
    }

    /// 0x007CFD60 sets its turn through `SetStageLocalOrientation` (0x007CF6B0): the stage's orientation times it, so the
    /// heading is the stage's.
    #[test]
    fn action_orientation_follows_curve_update_0x007cfd60_turns_in_the_stages_frame() {
        let q = Quat::from_rotation_z(0.5);
        let stage = (Vec3::new(10.0, 20.0, 0.0), q);
        let (forward, up) = follows(Vec3::new(1.0, 0.0, 0.0), stage);
        assert!(near(forward, q.rotate(Vec3::new(1.0, 0.0, 0.0))));
        assert!(near(up, Vec3::new(0.0, 0.0, 1.0)));
    }

    /// A zero velocity (no position track has stored one) is `ToAngle` 0: the actor faces the stage's +y.
    #[test]
    fn action_orientation_follows_curve_update_0x007cfd60_a_zero_velocity_faces_the_stages_y() {
        assert!(near(follows(Vec3::ZERO, UNTURNED).0, Vec3::new(0.0, 1.0, 0.0)));
        let q = Quat::from_rotation_z(-1.2);
        assert!(near(
            follows(Vec3::ZERO, (Vec3::ZERO, q)).0,
            q.rotate(Vec3::new(0.0, 1.0, 0.0))
        ));
    }

    /// A host with no files and no scene, whose curves all read `value`.
    struct Flat {
        value: f32,
        ground: Option<f32>,
    }

    impl Host for Flat {
        fn value(&self, _: usize, _: usize, _: usize, _: f32) -> f32 {
            self.value
        }
        fn travel_at(&self, _: usize, _: usize, _: f32) -> (Option<Vec3>, Option<Quat>) {
            (Some(Vec3::new(1.0, 0.0, 0.0)), None)
        }
        fn travel_last_keys(&self, _: usize, _: usize) -> (Option<Vec3>, Option<Quat>) {
            (Some(Vec3::new(1.0, 0.0, 0.0)), None)
        }
        fn shake_tables(&self, _: usize, _: usize) -> Vec<Vec<f32>> {
            vec![vec![10.0], vec![0.0], vec![0.0]]
        }
        fn trace_ground_height(&self, _: Vec3, _: f32) -> Option<f32> {
            self.ground
        }
        fn has_stage_file(&self) -> bool {
            false
        }
        fn stage_place(&self, _: &str) -> Option<(Vec3, Quat)> {
            None
        }
        fn stage_camera(&self, _: usize, _: usize) -> Option<JumpPose> {
            None
        }
        fn clip_is_overlay(&self, _: usize, _: usize) -> bool {
            false
        }
    }

    fn actor(id: u32, actions: Vec<Action>) -> Actor {
        Actor {
            id,
            origin_position: Vec3::ZERO,
            origin_orientation: Quat::IDENTITY,
            pose: None,
            previous_pose: None,
            camera_target: None,
            actions,
        }
    }

    fn action(kind: ActionKind, category: u8, start: f32, stop: f32) -> Action {
        Action {
            kind_type: kind as u8,
            category,
            start,
            stop,
            text: u32::MAX,
            ..Action::default()
        }
    }

    /// One actor's step at `t` over `actors`, with the stage at the origin unturned.
    fn run(actors: &[Actor], host: &Flat, t: f32, state: &mut ActorState, player: &mut PlayerState) {
        let n = actors.len();
        let ctx = Ctx {
            actors,
            stage: (Vec3::ZERO, Quat::IDENTITY),
            henchman: None,
            auto_lift: 0.25,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid: None,
            light_occlusion: false,
            has_look_at: &vec![false; n],
            mapped: &vec![false; n],
            transition_clip: &vec![None; n],
            bound_at: &vec![None; n],
            host,
        };
        advance(&ctx, 0, t, true, &vec![None; n], state, player);
    }

    /// A camera actor (id 7) whose one JumpToCamera is live from 0 to 10, stepped at `t` over `host` (the counting
    /// stage-camera host `Cameras`, below).
    fn jump_to_camera_at(host: &Cameras, t: f32, state: &mut ActorState) {
        let actors = [actor(7, vec![action(ActionKind::JumpToCamera, 10, 0.0, 10.0)])];
        let ctx = Ctx {
            actors: &actors,
            stage: (Vec3::new(5.0, 0.0, 0.0), Quat::from_rotation_z(0.5)),
            henchman: None,
            auto_lift: 0.0,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid: None,
            light_occlusion: false,
            has_look_at: &[false],
            mapped: &[false],
            transition_clip: &[None],
            bound_at: &[None],
            host,
        };
        advance(&ctx, 0, t, true, &[None], state, &mut PlayerState::default());
    }

    /// Fixture: the pose the host's stage camera is placed at.
    fn stage_camera_pose() -> JumpPose {
        JumpPose {
            position: Vec3::new(1.0, 2.0, 3.0),
            orientation: Quat::from_rotation_z(1.0),
            fov: Some(35.0),
        }
    }

    /// 0x007DF318, 0x007DF45D: the camera is found by the action's first update alone (the done byte +0x46); every later
    /// one puts back that pose without asking for the stage camera again.
    #[test]
    fn action_jump_to_camera_update_0x007df2f0_finds_its_camera_once() {
        let host = Cameras {
            camera: Some(stage_camera_pose()),
            asked: std::cell::Cell::new(0),
        };
        let mut state = ActorState::default();
        jump_to_camera_at(&host, 1.0, &mut state);
        jump_to_camera_at(&host, 2.0, &mut state);
        jump_to_camera_at(&host, 3.0, &mut state);
        assert_eq!(host.asked.get(), 1);
        assert_eq!(state.position, Some(stage_camera_pose().position));
    }

    /// 0x007DF45D with no `PlaceStageCamera` placing anything: the pose stays the constructor's, the world's origin
    /// unturned (not the stage's place) with a field of view of [`STAGE_CAMERA_DEFAULT_FOV`], and it is not looked for again.
    #[test]
    fn action_jump_to_camera_update_0x007df2f0_without_a_camera_takes_the_constructors_pose() {
        let host = Cameras {
            camera: None,
            asked: std::cell::Cell::new(0),
        };
        let mut state = ActorState::default();
        jump_to_camera_at(&host, 1.0, &mut state);
        assert_eq!(state.position, Some(Vec3::ZERO));
        assert_eq!(state.orientation, Some(Quat::IDENTITY));
        assert_eq!(state.fov, Some(STAGE_CAMERA_DEFAULT_FOV));
        jump_to_camera_at(&host, 2.0, &mut state);
        assert_eq!(host.asked.get(), 1);
    }

    /// 0x007DF461..0x007DF483: each update sets the actor's place, its turn and its field of view (+0x64) from the pose,
    /// over whatever set them since.
    #[test]
    fn action_jump_to_camera_update_0x007df2f0_puts_the_pose_back_on_every_update() {
        let host = Cameras {
            camera: Some(stage_camera_pose()),
            asked: std::cell::Cell::new(0),
        };
        let mut state = ActorState::default();
        jump_to_camera_at(&host, 1.0, &mut state);
        state.position = Some(Vec3::new(9.0, 9.0, 9.0));
        state.orientation = Some(Quat::IDENTITY);
        state.fov = Some(90.0);
        jump_to_camera_at(&host, 2.0, &mut state);
        let pose = stage_camera_pose();
        assert_eq!(state.position, Some(pose.position));
        assert_eq!(state.orientation, Some(pose.orientation));
        assert_eq!(state.fov, pose.fov);
    }

    /// 0x007DA503..0x007DA510: the first trace is from [`SNAP_NEAR_RANGE`] above the place; when it meets ground that is
    /// the answer and the far trace is never cast.
    #[test]
    fn snap_to_walkmesh_0x007da4f0_a_near_hit_answers_without_the_far_trace() {
        let ranges = std::cell::RefCell::new(Vec::new());
        let snapped = snap_to_walkmesh(Vec3::new(1.0, 2.0, 3.0), |_, range| {
            ranges.borrow_mut().push(range);
            Some(0.5)
        });
        assert_eq!(snapped, Some(Vec3::new(1.0, 2.0, 0.5)));
        assert_eq!(ranges.into_inner(), vec![SNAP_NEAR_RANGE]);
    }

    /// The near ray wins over ground the far ray would meet higher up: over [`crate::conversation::cutscene::actor::trace_ground_height`] (the
    /// highest accepted hit below the ray's start), an actor under a floor 50 above it snaps to the ground 1 above it.
    #[test]
    fn snap_to_walkmesh_0x007da4f0_prefers_ground_within_the_near_range() {
        let ground = [(1.0, false), (50.0, false)];
        let trace = |at: Vec3, range: f32| {
            let below: Vec<(f32, bool)> = ground.iter().copied().filter(|h| h.0 <= at.z + range).collect();
            crate::conversation::cutscene::actor::trace_ground_height(&below)
        };
        assert_eq!(snap_to_walkmesh(Vec3::ZERO, trace), Some(Vec3::new(0.0, 0.0, 1.0)));
        // From well above both the far ray would have found the floor, as the near one does from there.
        assert_eq!(
            snap_to_walkmesh(Vec3::new(0.0, 0.0, 49.0), trace),
            Some(Vec3::new(0.0, 0.0, 50.0))
        );
    }

    /// 0x007DA513..0x007DA520: when the near trace meets nothing, a second is cast at the same place from
    /// [`SNAP_FAR_RANGE`], and its hit is the answer.
    #[test]
    fn snap_to_walkmesh_0x007da4f0_falls_back_to_the_far_trace_at_the_same_place() {
        let at = Vec3::new(1.0, 2.0, 3.0);
        let calls = std::cell::RefCell::new(Vec::new());
        let snapped = snap_to_walkmesh(at, |p, range| {
            calls.borrow_mut().push((p, range));
            (range == SNAP_FAR_RANGE).then_some(-4.0)
        });
        assert_eq!(snapped, Some(Vec3::new(1.0, 2.0, -4.0)));
        assert_eq!(calls.into_inner(), vec![(at, SNAP_NEAR_RANGE), (at, SNAP_FAR_RANGE)]);
    }

    /// 0x007DA525: with neither trace meeting ground the snap answers false, and the place is left as it is.
    #[test]
    fn snap_to_walkmesh_0x007da4f0_with_no_ground_answers_none() {
        assert_eq!(snap_to_walkmesh(Vec3::new(1.0, 2.0, 3.0), |_, _| None), None);
    }

    /// A snap changes only the height: x and y are the place's, z the ground's, whichever ray met it.
    #[test]
    fn snap_to_walkmesh_0x007da4f0_changes_only_the_height() {
        let at = Vec3::new(-7.0, 11.0, 3.0);
        for range in [SNAP_NEAR_RANGE, SNAP_FAR_RANGE] {
            let snapped = snap_to_walkmesh(at, |_, r| (r == range).then_some(8.0));
            assert_eq!(snapped, Some(Vec3::new(-7.0, 11.0, 8.0)), "the ray from {range}");
        }
    }

    /// 0x007DC890: the snapped z less the place's world z (0x007DC913), up where the ground is above and down where below.
    #[test]
    fn get_ground_delta_is_the_snapped_z_less_the_places_world_z() {
        let stage = (Vec3::new(10.0, 20.0, 5.0), Quat::IDENTITY);
        let local = Vec3::new(1.0, 2.0, 0.5);
        // The world place is at z 5.5.
        assert!((get_ground_delta(local, stage, |_, _| Some(7.0)) - 1.5).abs() < 1e-5);
        assert!((get_ground_delta(local, stage, |_, _| Some(3.0)) + 2.5).abs() < 1e-5);
        assert_eq!(get_ground_delta(local, stage, |_, _| Some(5.5)), 0.0);
    }

    /// 0x007DC8D0/0x007DC8DB: the place is turned by the stage's orientation and moved by its position before the snap, and
    /// the delta is against that world z, not the stage-local one.
    #[test]
    fn get_ground_delta_snaps_the_place_turned_and_moved_by_the_stage() {
        // A quarter turn about x lifts the local +y place to +z: (0, 2, 0) is (10, 0, 3) in the world.
        let stage = (
            Vec3::new(10.0, 0.0, 1.0),
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        );
        let ground = |p: Vec3, _: f32| near(p, Vec3::new(10.0, 0.0, 3.0)).then_some(4.0);
        assert!((get_ground_delta(Vec3::new(0.0, 2.0, 0.0), stage, ground) - 1.0).abs() < 1e-5);
        // A quarter turn about z moves the local +x place to +y: ground under (11, 0) is not under (10, 1).
        let turned = (
            Vec3::new(10.0, 0.0, 0.0),
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
        );
        let under = |p: Vec3, _: f32| near(p, Vec3::new(10.0, 1.0, 0.0)).then_some(2.0);
        assert!((get_ground_delta(Vec3::new(1.0, 0.0, 0.0), turned, under) - 2.0).abs() < 1e-5);
        let elsewhere = |p: Vec3, _: f32| near(p, Vec3::new(11.0, 0.0, 0.0)).then_some(2.0);
        assert_eq!(get_ground_delta(Vec3::new(1.0, 0.0, 0.0), turned, elsewhere), 0.0);
    }

    /// 0x007DC90D -> 0x007DC927: neither of `SnapToWalkmesh`'s rays meets ground, the delta is exactly 0, however far the
    /// place stands off the stage.
    #[test]
    fn get_ground_delta_is_zero_with_no_ground() {
        let stage = (Vec3::new(0.0, 0.0, 50.0), Quat::IDENTITY);
        assert_eq!(get_ground_delta(Vec3::new(3.0, 4.0, -7.0), stage, |_, _| None), 0.0);
    }

    /// 0x007D3600 under 0x007DC890: a place the stage lacks is the stage-local origin (the out vector zeroed), so the
    /// trace is asked at the stage's own position, however the stage is turned, and the delta is against the stage's z.
    #[test]
    fn get_ground_delta_of_a_place_the_stage_lacks_is_the_grounds_at_the_stage() {
        let stage = (
            Vec3::new(4.0, -6.0, 2.0),
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        );
        let ground = |p: Vec3, _: f32| near(p, Vec3::new(4.0, -6.0, 2.0)).then_some(2.75);
        assert!((get_ground_delta(Vec3::ZERO, stage, ground) - 0.75).abs() < 1e-5);
    }

    /// 0x007DA4F0 under 0x007DC890: the near ray (from [`SNAP_NEAR_RANGE`] above) wins over the far one; the far ray (from
    /// [`SNAP_FAR_RANGE`]) only counts where the near one meets nothing.
    #[test]
    fn get_ground_delta_takes_the_near_ray_before_the_far_one() {
        let ledge = |_: Vec3, range: f32| Some(if range == SNAP_NEAR_RANGE { 0.5 } else { 9.0 });
        assert!((get_ground_delta(Vec3::ZERO, UNTURNED, ledge) - 0.5).abs() < 1e-5);
        let far_only = |_: Vec3, range: f32| (range == SNAP_FAR_RANGE).then_some(9.0);
        assert!((get_ground_delta(Vec3::ZERO, UNTURNED, far_only) - 9.0).abs() < 1e-5);
    }

    /// 0x007DC720: with no stage file the pose is the constructor's, the origin unmoved and the stage's turn alone.
    #[test]
    fn a_jump_with_no_stage_file_stays_at_the_origin() {
        let q = Quat::from_rotation_z(0.5);
        let (at, turn) = jump_to_place_pose(false, |_| None, "a", "", Vec3::new(5.0, 0.0, 0.0), q, |p| p + Vec3::Z);
        assert_eq!((at, turn), (Vec3::ZERO, q));
    }

    /// 0x007DC720: a place found is turned by the stage, moved to it and snapped; a look-at place replaces its turn by
    /// the yaw toward it, and a place not found still goes through the stage and the snap from the origin.
    #[test]
    fn a_jump_places_through_the_stage_and_faces_its_look_at() {
        let places = |tag: &str| match tag {
            "a" => Some((Vec3::new(1.0, 0.0, 0.0), Quat::from_rotation_z(1.0))),
            "b" => Some((Vec3::new(1.0, 2.0, 0.0), Quat::IDENTITY)),
            _ => None,
        };
        let s = Vec3::new(10.0, 0.0, 0.0);
        let (at, turn) = jump_to_place_pose(true, places, "a", "", s, Quat::IDENTITY, |p| p + Vec3::Z);
        assert_eq!(at, Vec3::new(11.0, 0.0, 1.0));
        assert!((turn.yaw() - Quat::from_rotation_z(1.0).yaw()).abs() < 1e-3);
        // "b" is straight along +y from "a": a yaw of 0.
        let (_, facing) = jump_to_place_pose(true, places, "a", "b", s, Quat::IDENTITY, |p| p);
        assert!(facing.yaw().abs() < 1e-3);
        let (missing, unturned) = jump_to_place_pose(true, places, "none", "b", s, Quat::IDENTITY, |p| p);
        assert_eq!((missing, unturned), (s, Quat::IDENTITY));
    }

    /// A host with a stage file holding the place "a" at (0.5, 0.5, 0) turned a quarter about z, and ground at `ground`.
    struct Staged {
        ground: Option<f32>,
    }

    impl Host for Staged {
        fn value(&self, _: usize, _: usize, _: usize, _: f32) -> f32 {
            0.0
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
            self.ground
        }
        fn has_stage_file(&self) -> bool {
            true
        }
        fn stage_place(&self, tag: &str) -> Option<(Vec3, Quat)> {
            (tag == "a").then(|| {
                (
                    Vec3::new(0.5, 0.5, 0.0),
                    Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
                )
            })
        }
        fn stage_camera(&self, _: usize, _: usize) -> Option<JumpPose> {
            None
        }
        fn clip_is_overlay(&self, _: usize, _: usize) -> bool {
            false
        }
    }

    /// A JumpToPlace to the place "a", updated at `t` on `stage` over [`Staged`] and the two-cell grid, from `state`.
    fn jump_at(host: &Staged, stage: (Vec3, Quat), t: f32, state: &mut ActorState) {
        let mut x = action(ActionKind::JumpToPlace, 10, 0.0, 4.0);
        x.tag = "a".into();
        let actors = [actor(7, vec![x])];
        let grid = two_cell_grid();
        let ctx = Ctx {
            actors: &actors,
            stage,
            henchman: None,
            auto_lift: 0.0,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid: Some(&grid),
            light_occlusion: true,
            has_look_at: &[false],
            mapped: &[false],
            transition_clip: &[None],
            bound_at: &[None],
            host,
        };
        let mut player = PlayerState::default();
        update_action(&ctx, 0, 0, t, state, &mut player);
    }

    /// 0x007DC72D and 0x007DC856: the pose is found by the first update alone; a later one, with the stage moved and the
    /// ground changed, puts the actor at the stored pose again.
    #[test]
    fn action_jump_to_place_update_0x007dc720_finds_the_pose_once() {
        let mut state = ActorState::default();
        jump_at(
            &Staged { ground: Some(2.0) },
            (Vec3::ZERO, Quat::IDENTITY),
            1.0,
            &mut state,
        );
        let first = (state.position, state.orientation);
        assert_eq!(first.0, Some(Vec3::new(0.5, 0.5, 2.0)));
        jump_at(
            &Staged { ground: Some(7.0) },
            (Vec3::new(9.0, 0.0, 0.0), Quat::from_rotation_z(1.0)),
            2.0,
            &mut state,
        );
        assert_eq!((state.position, state.orientation), first);
    }

    /// A JumpToPlace to the place "a" of [`Staged`], starting at `start`.
    fn jump_from(start: f32) -> Action {
        let mut x = action(ActionKind::JumpToPlace, 10, start, 4.0);
        x.tag = "a".into();
        x
    }

    /// Each of `actions` of one actor told it is bound (`Actor::Bind`'s loop at 0x007E3A35, each action's slot +0x20), over
    /// `host`, an unturned stage at the origin and the two-cell grid.
    fn bound_with(host: &Staged, actions: Vec<Action>, state: &mut ActorState) {
        let actors = [actor(7, actions)];
        let grid = two_cell_grid();
        let ctx = Ctx {
            actors: &actors,
            stage: (Vec3::ZERO, Quat::IDENTITY),
            henchman: None,
            auto_lift: 0.0,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid: Some(&grid),
            light_occlusion: true,
            has_look_at: &[false],
            mapped: &[false],
            transition_clip: &[None],
            bound_at: &[None],
            host,
        };
        for n in 0..actors[0].actions.len() {
            action_jump_to_place_on_bind(&ctx, 0, n, state);
        }
    }

    /// Whether the actor stands at "a" as the jump puts it with ground at 2: its place on the ground, its base there, the
    /// place's quarter turn, and the pose recorded for action `n`.
    fn jumped_to_a(state: &ActorState, n: usize) -> bool {
        let at = Vec3::new(0.5, 0.5, 2.0);
        state.position == Some(at)
            && state.base == at
            && state
                .orientation
                .is_some_and(|q| same_turn(q, Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)))
            && state.jumps.contains_key(&n)
    }

    /// 0x007CD3C2..0x007CD3DB: a jump that starts at 0 (0 is not less than the start, C0 clear) is updated at bind, so its
    /// actor stands at its place, its base there and turned as the place, before any step.
    #[test]
    fn action_jump_to_place_on_bind_0x007cd3c0_jumps_a_start_of_zero() {
        let mut state = ActorState::default();
        bound_with(&Staged { ground: Some(2.0) }, vec![jump_from(0.0)], &mut state);
        assert!(jumped_to_a(&state, 0), "{:?} {:?}", state.position, state.orientation);
    }

    /// 0x007CD3C2..0x007CD3DB: a jump that starts before 0 is updated at bind the same way.
    #[test]
    fn action_jump_to_place_on_bind_0x007cd3c0_jumps_a_start_before_zero() {
        for start in [-1.0, -0.001] {
            let mut state = ActorState::default();
            bound_with(&Staged { ground: Some(2.0) }, vec![jump_from(start)], &mut state);
            assert!(jumped_to_a(&state, 0), "start {start}");
        }
    }

    /// The JNZ at 0x007CD3CA to the RET at 0x007CD3E0: a jump that starts after 0 does nothing at bind; the actor keeps the
    /// pose it was bound or drawn with, no pose is found, and the jump is the step's.
    #[test]
    fn action_jump_to_place_on_bind_0x007cd3c0_leaves_a_later_start_to_the_step() {
        for start in [0.5, 0.001, f32::MIN_POSITIVE] {
            let mut state = ActorState::default();
            bound_with(&Staged { ground: Some(2.0) }, vec![jump_from(start)], &mut state);
            assert_eq!(state.position, None, "start {start}");
            assert_eq!(state.orientation, None, "start {start}");
            assert!(state.jumps.is_empty(), "start {start}");
        }
    }

    /// FCOM at 0x007CD3C2 against a NaN start is unordered, which sets C0: the JNZ at 0x007CD3CA is taken and nothing is done.
    #[test]
    fn action_jump_to_place_on_bind_0x007cd3c0_does_nothing_for_a_nan_start() {
        let mut state = ActorState::default();
        bound_with(&Staged { ground: Some(2.0) }, vec![jump_from(f32::NAN)], &mut state);
        assert_eq!(state.position, None);
        assert_eq!(state.orientation, None);
        assert!(state.jumps.is_empty());
    }

    /// The bind's `Update` (CALL 0x007CD3DB) sets the action's done byte (+0x48, 0x007DC856): a later step's update of the
    /// same action puts the actor at the pose found at bind, though the ground has changed since.
    #[test]
    fn action_jump_to_place_on_bind_0x007cd3c0_the_pose_found_at_bind_stands_for_the_step() {
        let mut state = ActorState::default();
        bound_with(&Staged { ground: Some(2.0) }, vec![jump_from(0.0)], &mut state);
        let found = (state.position, state.orientation);
        state.position = Some(Vec3::new(9.0, 9.0, 9.0));
        jump_at(
            &Staged { ground: Some(7.0) },
            (Vec3::ZERO, Quat::IDENTITY),
            1.0,
            &mut state,
        );
        assert_eq!((state.position, state.orientation), found);
        assert_eq!(state.position, Some(Vec3::new(0.5, 0.5, 2.0)));
    }

    /// The slot +0x20 is ActionJumpToPlace's: actions of other kinds starting at 0 change nothing through it (a stage
    /// camera is not placed, a track does not move its actor), and a jump among them is recorded by its own index.
    #[test]
    fn action_jump_to_place_on_bind_0x007cd3c0_moves_nothing_for_another_kind() {
        let others = vec![
            action(ActionKind::MoveSpline, 10, 0.0, 4.0),
            action(ActionKind::Rotate, 10, 0.0, 4.0),
            action(ActionKind::JumpToCamera, 10, 0.0, 4.0),
            action(ActionKind::CameraFov, 10, 0.0, 4.0),
        ];
        let mut state = ActorState::default();
        bound_with(&Staged { ground: Some(2.0) }, others.clone(), &mut state);
        assert_eq!(state.position, None);
        assert_eq!(state.orientation, None);
        assert_eq!(state.fov, None);
        assert!(state.jumps.is_empty());
        let mut mixed = others;
        mixed.insert(1, jump_from(0.0));
        let mut state = ActorState::default();
        bound_with(&Staged { ground: Some(2.0) }, mixed, &mut state);
        assert!(jumped_to_a(&state, 1));
        assert_eq!(state.jumps.len(), 1);
        assert_eq!(state.fov, None);
    }

    /// 0x007DC851 (`SnapToWalkmesh` 0x007DA4F0): the place is put on the ground where a trace meets it, and left where it is
    /// where neither does.
    #[test]
    fn action_jump_to_place_update_0x007dc720_snaps_where_ground_is_met() {
        let mut snapped = ActorState::default();
        jump_at(
            &Staged { ground: Some(2.0) },
            (Vec3::ZERO, Quat::IDENTITY),
            1.0,
            &mut snapped,
        );
        assert_eq!(snapped.position, Some(Vec3::new(0.5, 0.5, 2.0)));
        let mut unsnapped = ActorState::default();
        jump_at(
            &Staged { ground: None },
            (Vec3::ZERO, Quat::IDENTITY),
            1.0,
            &mut unsnapped,
        );
        assert_eq!(unsnapped.position, Some(Vec3::new(0.5, 0.5, 0.0)));
    }

    /// 0x007DC863: each update puts the model at the place (`SetModelPlace` 0x007CF450), so its light subset is the cell's
    /// there, and the turn is the place's turned by the stage (0x007DC874).
    #[test]
    fn action_jump_to_place_update_0x007dc720_places_the_model_and_turns_it() {
        let mut state = ActorState::default();
        jump_at(&Staged { ground: None }, (Vec3::ZERO, Quat::IDENTITY), 1.0, &mut state);
        assert_eq!(state.subset.held, Some(4));
        let turn = state.orientation.expect("the jump turns the actor");
        assert!(
            same_turn(turn, Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),
            "{turn:?}"
        );
    }

    /// 0x007DC835..0x007DC847 and 0x007DC874: on a turned stage a place found is turned by the stage and moved by its
    /// place, and its turn has the stage's on the left; a place not found is the origin through the stage (the stage's
    /// place), its turn the stage's alone.
    #[test]
    fn action_jump_to_place_update_0x007dc720_places_through_a_turned_stage() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let own = Quat::from_rotation_x(0.5);
        let places = |tag: &str| (tag == "a").then_some((Vec3::new(1.0, 0.0, 0.0), own));
        let s = Vec3::new(10.0, 0.0, 3.0);
        let (at, turn) = jump_to_place_pose(true, places, "a", "", s, quarter, |p| p);
        assert!(near(at, Vec3::new(10.0, 1.0, 3.0)), "{at:?}");
        assert!(same_turn(turn, quarter * own), "{turn:?}");
        assert!(!same_turn(turn, own * quarter), "{turn:?}");
        let (missing, unturned) = jump_to_place_pose(true, places, "none", "", s, quarter, |p| p);
        assert_eq!(missing, s);
        assert!(same_turn(unturned, quarter), "{unturned:?}");
    }

    /// 0x007DC78A to 0x007DC851: a place not found skips the look-at (though one of that tag is there) and is still
    /// snapped, the snap asked at the stage's own place; a place found is snapped where the stage puts it, not where the
    /// file has it.
    #[test]
    fn action_jump_to_place_update_0x007dc720_snaps_the_world_place_found_or_not() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let places = |tag: &str| match tag {
            "a" => Some((Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY)),
            "b" => Some((Vec3::new(4.0, 0.0, 0.0), Quat::IDENTITY)),
            _ => None,
        };
        let s = Vec3::new(10.0, 0.0, 3.0);
        let lift = |p: Vec3| Vec3::new(p.x, p.y, p.z + p.x + 100.0 * p.y);
        let (missing, turn) = jump_to_place_pose(true, places, "none", "b", s, quarter, lift);
        assert!(near(missing, Vec3::new(10.0, 0.0, 13.0)), "{missing:?}");
        assert!(same_turn(turn, quarter), "{turn:?}");
        let (found, _) = jump_to_place_pose(true, places, "a", "", s, quarter, lift);
        assert!(near(found, Vec3::new(10.0, 1.0, 113.0)), "{found:?}");
    }

    /// `GetPlacePose` (0x007D1D40) copies the file's quaternion as it is (0x007D1DDA..0x007D1DF2) and the jump hands it on:
    /// a quaternion not of unit length is not normalised.
    #[test]
    fn action_jump_to_place_update_0x007dc720_takes_the_places_turn_as_stored() {
        let raw = Quat::from_xyzw(0.0, 0.0, 0.0, 2.0);
        let (_, turn) = jump_to_place_pose(
            true,
            |_| Some((Vec3::ZERO, raw)),
            "a",
            "",
            Vec3::ZERO,
            Quat::IDENTITY,
            |p| p,
        );
        assert_eq!(turn.to_array(), [0.0, 0.0, 0.0, 2.0]);
    }

    /// 0x007DC7E6..0x007DC81A: a look-at place found replaces the turn by the yaw about z of `ToAngle` (0x004EE570) of the
    /// look-at less the place, both as the file has them: along +x is -90 degrees. The stage then turns it on the left.
    #[test]
    fn action_jump_to_place_update_0x007dc720_faces_the_look_at_by_its_file_offset() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let places = |tag: &str| match tag {
            "a" => Some((Vec3::new(1.0, 1.0, 0.0), Quat::from_rotation_x(0.5))),
            "b" => Some((Vec3::new(4.0, 1.0, 0.0), Quat::IDENTITY)),
            _ => None,
        };
        let (_, turn) = jump_to_place_pose(true, places, "a", "b", Vec3::ZERO, quarter, |p| p);
        let yaw = Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2);
        assert!(same_turn(turn, quarter * yaw), "{turn:?}");
        assert!(
            near(turn.rotate(Vec3::Y), Vec3::Y),
            "the stage's quarter on the file's -90: {turn:?}"
        );
    }

    /// 0x007DC790 and 0x007DC7CC: a look-at named but not found, or none named, leaves the place's own turn.
    #[test]
    fn action_jump_to_place_update_0x007dc720_keeps_its_turn_without_a_look_at_found() {
        let own = Quat::from_rotation_z(1.0);
        let places = |tag: &str| (tag == "a").then_some((Vec3::ZERO, own));
        let (_, missing) = jump_to_place_pose(true, places, "a", "nowhere", Vec3::ZERO, Quat::IDENTITY, |p| p);
        assert!(same_turn(missing, own), "{missing:?}");
        let (_, none) = jump_to_place_pose(true, places, "a", "", Vec3::ZERO, Quat::IDENTITY, |p| p);
        assert!(same_turn(none, own), "{none:?}");
    }

    /// 0x007D32F0 and 0x007D1280: a track sets the place absolutely each update; AutoAdjustHeight adds its lift to
    /// wherever the actor stands at each update, in the file's order.
    #[test]
    fn a_track_sets_the_place_and_the_height_adjust_adds_to_it() {
        let actors = [actor(
            7,
            vec![
                action(ActionKind::MoveSpline, 10, 0.0, 2.0),
                action(ActionKind::AutoAdjustHeight, 30, 0.0, 2.0),
            ],
        )];
        let host = Flat {
            value: 2.0,
            ground: None,
        };
        let (mut state, mut player) = (ActorState::default(), PlayerState::default());
        run(&actors, &host, 1.0, &mut state, &mut player);
        assert_eq!(state.position, Some(Vec3::new(2.0, 2.0, 2.25)));
        run(&actors, &host, 1.5, &mut state, &mut player);
        assert_eq!(
            state.position,
            Some(Vec3::new(2.0, 2.0, 2.25)),
            "the track sets it afresh"
        );
    }

    /// A host whose curve number c reads, at a time, 100 c plus that time: the value tells which curve was read and when.
    struct Curves;

    impl Host for Curves {
        fn value(&self, _: usize, _: usize, curve: usize, time: f32) -> f32 {
            100.0 * curve as f32 + time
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
        fn stage_camera(&self, _: usize, _: usize) -> Option<JumpPose> {
            None
        }
        fn clip_is_overlay(&self, _: usize, _: usize) -> bool {
            false
        }
    }

    /// One action's update at the cut's time `t` over a [`Curves`] host, the stage at the origin unturned.
    fn update_with_curves(actors: &[Actor], t: f32) -> ActorState {
        let n = actors.len();
        let ctx = Ctx {
            actors,
            stage: (Vec3::ZERO, Quat::IDENTITY),
            henchman: None,
            auto_lift: 0.0,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid: None,
            light_occlusion: false,
            has_look_at: &vec![false; n],
            mapped: &vec![false; n],
            transition_clip: &vec![None; n],
            bound_at: &vec![None; n],
            host: &Curves,
        };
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

    /// A light-radius action from `start` to 9 updated at the cut's time `t` over a [`Curves`] host, with frames of
    /// 1 / `fps`.
    fn light_radius_update(start: f32, t: f32, fps: f32, state: &mut ActorState) {
        light_update(ActionKind::LightRadius, start, t, fps, state);
    }

    /// A light-intensity action from `start` to 9 updated at the cut's time `t` over a [`Curves`] host, with frames of
    /// 1 / `fps`.
    fn light_intensity_update(start: f32, t: f32, fps: f32, state: &mut ActorState) {
        light_update(ActionKind::LightIntensity, start, t, fps, state);
    }

    /// A light action of `kind` from `start` to 9 updated at the cut's time `t` over a [`Curves`] host, with frames of
    /// 1 / `fps`.
    fn light_update(kind: ActionKind, start: f32, t: f32, fps: f32, state: &mut ActorState) {
        let actors = [actor(7, vec![action(kind, 10, start, 9.0)])];
        let ctx = Ctx {
            actors: &actors,
            stage: (Vec3::ZERO, Quat::IDENTITY),
            henchman: None,
            auto_lift: 0.0,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps,
            grid: None,
            light_occlusion: false,
            has_look_at: &[false],
            mapped: &[false],
            transition_clip: &[None],
            bound_at: &[None],
            host: &Curves,
        };
        update_action(&ctx, 0, 0, t, state, &mut PlayerState::default());
    }

    /// A head tracking from `start` to 9 of an actor with a look-at, updated at the cut's time `t` with frames of a tenth
    /// of a second.
    fn headtracking_update(start: f32, t: f32, state: &mut ActorState) {
        headtracking_update_with(false, start, t, state);
    }

    /// [`headtracking_update`] for a head tracking whose RealignStart (+0x30) is `realign_start`.
    fn headtracking_update_with(realign_start: bool, start: f32, t: f32, state: &mut ActorState) {
        headtracking_at(realign_start, true, 10.0, start, t, state);
    }

    /// A head tracking from `start` to 9, its RealignStart `realign_start`, of an actor with a look-at or not, updated at the
    /// cut's time `t` in a cut of `fps` frames a second.
    fn headtracking_at(realign_start: bool, look_at: bool, fps: f32, start: f32, t: f32, state: &mut ActorState) {
        let mut tracking = action(ActionKind::Headtracking, 10, start, 9.0);
        tracking.realign_start = realign_start;
        let actors = [actor(7, vec![tracking])];
        let has_look_at = [look_at];
        let ctx = Ctx {
            actors: &actors,
            stage: (Vec3::ZERO, Quat::IDENTITY),
            henchman: None,
            auto_lift: 0.0,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps,
            grid: None,
            light_occlusion: false,
            has_look_at: &has_look_at,
            mapped: &[false],
            transition_clip: &[None],
            bound_at: &[None],
            host: &Curves,
        };
        update_action(&ctx, 0, 0, t, state, &mut PlayerState::default());
    }

    /// `ActionHeadtracking::Update` 0x007D0D00: an actor with no look-at (`GetLookAt` null, the JZ at 0x007D0D1A) is left as it
    /// was: no realign, no step, no applied time.
    #[test]
    fn action_headtracking_0x007d0d00_does_nothing_without_a_look_at() {
        let mut state = ActorState::default();
        headtracking_at(true, false, 4.0, 2.0, 3.0, &mut state);
        assert_eq!(state.realign, Realign::default());
        assert!(!state.realign_due);
        assert!(state.head_steps.is_empty());
        assert!(state.head_applied.is_empty());
    }

    /// 0x007D0D7B-0x007D0DB4: the first update with RealignStart sets +0x15E, +0x15F and +0x161 and realigns at once.
    #[test]
    fn action_headtracking_0x007d0d00_first_update_with_realign_start_realigns() {
        let mut state = ActorState::default();
        headtracking_at(true, true, 4.0, 2.0, 2.0, &mut state);
        assert!(state.realign.offset && state.realign.skip_test && state.realign.start);
        assert!(state.realign_due);
    }

    /// 0x007D0D7F: a first update with RealignStart clear sets no realign flag and asks no realign.
    #[test]
    fn action_headtracking_0x007d0d00_first_update_without_realign_start_sets_nothing() {
        let mut state = ActorState::default();
        headtracking_at(false, true, 4.0, 2.0, 2.0, &mut state);
        assert_eq!(state.realign, Realign::default());
        assert!(!state.realign_due);
    }

    /// The JZ on the first-update byte (+0x14) at 0x007D0D44: an update after the first sets nothing, RealignStart or not.
    #[test]
    fn action_headtracking_0x007d0d00_later_update_does_not_realign() {
        let mut state = ActorState::default();
        state.updated.insert(0);
        headtracking_at(true, true, 4.0, 2.0, 2.6, &mut state);
        assert!(!state.realign.offset && !state.realign.skip_test && !state.realign.start);
        assert!(!state.realign_due);
    }

    /// 0x007D0E35-0x007D0E3C: a step is one frame of the cut, 1 / fps: at 4 frames a second, 0.6 s in takes two of 0.25.
    #[test]
    fn action_headtracking_0x007d0d00_step_is_one_cut_frame() {
        let mut state = ActorState::default();
        headtracking_at(false, true, 4.0, 2.0, 2.6, &mut state);
        assert_eq!(state.head_steps, vec![0.25, 0.25]);
        let mut fine = ActorState::default();
        headtracking_at(false, true, 8.0, 2.0, 2.6, &mut fine);
        assert_eq!(fine.head_steps, vec![0.125; 4]);
    }

    /// 0x007D0EB6-0x007D0EBF: steps are taken while the applied time plus a step is at most the action's time, the end
    /// included; each is added to the applied time (+0x34) and handed to `Apply` (0x007D0E9A).
    #[test]
    fn action_headtracking_0x007d0d00_takes_steps_up_to_the_time_inclusive() {
        let mut state = ActorState::default();
        headtracking_at(false, true, 4.0, 2.0, 2.5, &mut state);
        assert_eq!(state.head_steps, vec![0.25, 0.25]);
        assert_eq!(state.head_applied[&0], 0.5);
        let mut short = ActorState::default();
        headtracking_at(false, true, 4.0, 2.0, 2.49, &mut short);
        assert_eq!(short.head_steps, vec![0.25]);
        assert_eq!(short.head_applied[&0], 0.25);
    }

    /// 0x007D0EA2: each step sets the applied flag +0x162; an update with no step due leaves it as it was, set or clear.
    #[test]
    fn action_headtracking_0x007d0d00_applied_flag_only_by_a_step() {
        let mut state = ActorState::default();
        headtracking_at(false, true, 4.0, 2.0, 2.1, &mut state);
        assert!(!state.realign.applied);
        headtracking_at(false, true, 4.0, 2.0, 2.3, &mut state);
        assert!(state.realign.applied);
        headtracking_at(false, true, 4.0, 2.0, 2.4, &mut state);
        assert!(state.realign.applied, "no step: left set");
    }

    /// The applied time (+0x34) carries between updates: steps count from the action's start, none taken twice.
    #[test]
    fn action_headtracking_0x007d0d00_takes_no_step_twice() {
        let mut state = ActorState::default();
        headtracking_at(false, true, 4.0, 2.0, 2.3, &mut state);
        headtracking_at(false, true, 4.0, 2.0, 2.3, &mut state);
        headtracking_at(false, true, 4.0, 2.0, 2.75, &mut state);
        assert_eq!(state.head_steps, vec![0.25, 0.25, 0.25]);
        assert_eq!(state.head_applied[&0], 0.75);
    }

    /// `LookAt::Apply` (0x007D0E9A) runs once per step, in order, and not at all with none due: the steps listed for the host
    /// are exactly those, an update with none due adding nothing, and a jump ahead adding every step it passed.
    #[test]
    fn action_headtracking_0x007d0d00_hands_each_step_to_apply_in_order() {
        let mut state = ActorState::default();
        headtracking_at(false, true, 4.0, 2.0, 2.2, &mut state);
        assert!(state.head_steps.is_empty(), "no step, no apply");
        headtracking_at(false, true, 4.0, 2.0, 3.0, &mut state);
        assert_eq!(state.head_steps, vec![0.25; 4]);
        state.head_steps.clear();
        headtracking_at(false, true, 4.0, 2.0, 3.1, &mut state);
        assert!(state.head_steps.is_empty());
    }

    /// The constructor leaves the applied time (+0x34) at 0 (FLDZ at 0x007DA922, FSTP at 0x007DA926), so the first update
    /// counts the look's steps from the action's start: 0.35 s into the action with steps of 0.1 it takes three, and none
    /// of the cut's time before the start is counted.
    #[test]
    fn action_headtracking_0x007da820_applied_time_starts_at_zero() {
        let mut state = ActorState::default();
        headtracking_update(2.0, 2.35, &mut state);
        assert!((state.head_applied[&0] - 0.3).abs() < 1e-5, "{:?}", state.head_applied);
        assert!(state.realign.applied);
    }

    /// With the applied time 0 from the constructor (0x007DA926), an update at the action's very start has no whole step
    /// to take: the applied time stays 0 and the applied flag is not set.
    #[test]
    fn action_headtracking_0x007da820_no_step_is_due_at_the_start() {
        let mut state = ActorState::default();
        headtracking_update(2.0, 2.0, &mut state);
        assert_eq!(state.head_applied[&0], 0.0);
        assert!(!state.realign.applied);
    }

    /// RealignStart (+0x30) as the constructor stored it (SETNZ at 0x007DA8FB, the store at 0x007DA901) is what the first
    /// update reads: set, the first update realigns the look-at at once; clear, it does not.
    #[test]
    fn action_headtracking_0x007da820_realign_start_as_stored_decides_the_first_update() {
        let mut set = ActorState::default();
        headtracking_update_with(true, 2.0, 2.0, &mut set);
        assert!(set.realign_due);
        let mut clear = ActorState::default();
        headtracking_update_with(false, 2.0, 2.0, &mut clear);
        assert!(!clear.realign_due);
    }

    /// The applied time is zeroed by the constructor alone (0x007DA926), not by each update: a second update 0.55 s in
    /// goes on from the first's 0.3 to 0.5, and one with no further step due leaves it and takes none.
    #[test]
    fn action_headtracking_0x007da820_applied_time_carries_between_updates() {
        let mut state = ActorState::default();
        headtracking_update(2.0, 2.35, &mut state);
        headtracking_update(2.0, 2.55, &mut state);
        assert!((state.head_applied[&0] - 0.5).abs() < 1e-5, "{:?}", state.head_applied);
        state.realign.step();
        headtracking_update(2.0, 2.56, &mut state);
        assert!((state.head_applied[&0] - 0.5).abs() < 1e-5, "{:?}", state.head_applied);
        assert!(!state.realign.applied);
    }

    /// 0x007D3520 pushes curve number 0 (`PUSH 0x0` at 0x007D3529) to `EvalCurve`: the radius is the action's first
    /// curve, not its second or third ([`Curves`] reads 100 c plus the time).
    #[test]
    fn action_light_radius_update_0x007d3520_reads_curve_0() {
        let mut state = ActorState::default();
        light_radius_update(0.0, 2.0, 30.0, &mut state);
        assert_eq!(state.light.radius, Some(2.0));
    }

    /// 0x007D3520 hands `EvalCurve`'s value to `SetLightRadius` as it is (0x007D3532 to 0x007D3539): no clamp, a negative
    /// or a large curve value is the radius.
    #[test]
    fn action_light_radius_update_0x007d3520_passes_the_value_unchanged() {
        let actors = [actor(7, vec![action(ActionKind::LightRadius, 10, 0.0, 2.0)])];
        for value in [-3.0, 0.0, 1000.0] {
            let host = Flat { value, ground: None };
            let (mut state, mut player) = (ActorState::default(), PlayerState::default());
            run(&actors, &host, 1.0, &mut state, &mut player);
            assert_eq!(state.light.radius, Some(value));
        }
    }

    /// 0x007D3520 keeps no state of its own: each update writes the radius again, the latest update's value the one held.
    #[test]
    fn action_light_radius_update_0x007d3520_writes_again_every_update() {
        let mut state = ActorState::default();
        light_radius_update(3.0, 4.0, 30.0, &mut state);
        assert_eq!(state.light.radius, Some(4.0));
        light_radius_update(3.0, 7.5, 30.0, &mut state);
        assert_eq!(state.light.radius, Some(7.5));
        light_radius_update(3.0, 5.0, 30.0, &mut state);
        assert_eq!(
            state.light.radius,
            Some(5.0),
            "a later update at an earlier time still writes"
        );
    }

    /// 0x007D3520 calls `SetLightRadius` on the action's actor (`MOV ECX, [ESI + 0x10]` at 0x007D3533), which writes the
    /// radius alone (0x007D0B80): the actor's intensity and colour are not written.
    #[test]
    fn action_light_radius_update_0x007d3520_writes_the_radius_alone() {
        let mut state = ActorState::default();
        light_radius_update(0.0, 6.0, 30.0, &mut state);
        assert_eq!(state.light.radius, Some(6.0));
        assert_eq!(state.light.intensity, None);
        assert_eq!(state.light.colour, None);
    }

    /// 0x007D3520 loads only tLocal (`FLD [ESP + 0x8]` at 0x007D3520), never dt: the frame's length does not change the
    /// radius.
    #[test]
    fn action_light_radius_update_0x007d3520_does_not_read_the_frames_length() {
        let (mut slow, mut fast) = (ActorState::default(), ActorState::default());
        light_radius_update(1.0, 3.0, 15.0, &mut slow);
        light_radius_update(1.0, 3.0, 60.0, &mut fast);
        assert_eq!(slow.light.radius, fast.light.radius);
        assert_eq!(slow.light.radius, Some(3.0));
    }

    /// 0x007D3550 pushes curve number 0 (`PUSH 0x0` at 0x007D3559) to `EvalCurve`: the intensity is the action's first
    /// curve, not its second or third ([`Curves`] reads 100 c plus the time).
    #[test]
    fn action_light_intensity_update_0x007d3550_reads_curve_0() {
        let mut state = ActorState::default();
        light_intensity_update(0.0, 2.0, 30.0, &mut state);
        assert_eq!(state.light.intensity, Some(2.0));
    }

    /// 0x007D3550 reads curve 0 through `EvalCurve` (0x007D30B0) at the action's start plus tLocal: an action from 3
    /// updated at the cut's 5 reads its curve at 5, not at 2.
    #[test]
    fn action_light_intensity_update_0x007d3550_reads_at_the_start_plus_the_local_time() {
        let mut state = ActorState::default();
        light_intensity_update(3.0, 5.0, 30.0, &mut state);
        assert_eq!(state.light.intensity, Some(5.0));
    }

    /// 0x007D3550 hands `EvalCurve`'s value to `SetLightIntensity` as it is (0x007D3562 to 0x007D3569): no clamp, a
    /// negative or a large curve value is the intensity.
    #[test]
    fn action_light_intensity_update_0x007d3550_passes_the_value_unchanged() {
        let actors = [actor(7, vec![action(ActionKind::LightIntensity, 10, 0.0, 2.0)])];
        for value in [-3.0, 0.0, 1000.0] {
            let host = Flat { value, ground: None };
            let (mut state, mut player) = (ActorState::default(), PlayerState::default());
            run(&actors, &host, 1.0, &mut state, &mut player);
            assert_eq!(state.light.intensity, Some(value));
        }
    }

    /// 0x007D3550 keeps no state of its own: each update writes the intensity again, the latest update's value the one
    /// held.
    #[test]
    fn action_light_intensity_update_0x007d3550_writes_again_every_update() {
        let mut state = ActorState::default();
        light_intensity_update(3.0, 4.0, 30.0, &mut state);
        assert_eq!(state.light.intensity, Some(4.0));
        light_intensity_update(3.0, 7.5, 30.0, &mut state);
        assert_eq!(state.light.intensity, Some(7.5));
        light_intensity_update(3.0, 5.0, 30.0, &mut state);
        assert_eq!(
            state.light.intensity,
            Some(5.0),
            "a later update at an earlier time still writes"
        );
    }

    /// 0x007D3550 calls `SetLightIntensity` on the action's actor (`MOV ECX, [ESI + 0x10]` at 0x007D3563), which writes
    /// the intensity alone (0x007D0C80): the actor's radius and colour are not written.
    #[test]
    fn action_light_intensity_update_0x007d3550_writes_the_intensity_alone() {
        let mut state = ActorState::default();
        light_intensity_update(0.0, 6.0, 30.0, &mut state);
        assert_eq!(state.light.intensity, Some(6.0));
        assert_eq!(state.light.radius, None);
        assert_eq!(state.light.colour, None);
    }

    /// 0x007D3550 loads only tLocal (`FLD [ESP + 0x8]` at 0x007D3550), never dt: the frame's length does not change the
    /// intensity.
    #[test]
    fn action_light_intensity_update_0x007d3550_does_not_read_the_frames_length() {
        let (mut slow, mut fast) = (ActorState::default(), ActorState::default());
        light_intensity_update(1.0, 3.0, 15.0, &mut slow);
        light_intensity_update(1.0, 3.0, 60.0, &mut fast);
        assert_eq!(slow.light.intensity, fast.light.intensity);
        assert_eq!(slow.light.intensity, Some(3.0));
    }

    /// 0x007D3580 reads curves 0, 1 and 2 (`PUSH 0x0` at 0x007D358C, `PUSH 0x1` at 0x007D35A1, `PUSH 0x2` at 0x007D35C8)
    /// into red, green and blue in that order ([`Curves`] reads 100 c plus the time).
    #[test]
    fn action_light_color_update_0x007d3580_reads_curves_0_1_2_as_red_green_blue() {
        let mut state = ActorState::default();
        light_update(ActionKind::LightColor, 0.0, 2.0, 30.0, &mut state);
        assert_eq!(state.light.colour, Some([2.0, 102.0, 202.0]));
    }

    /// 0x007D3580 reads each curve through `EvalCurve` (0x007D30B0) at the action's start plus tLocal: an action from 3
    /// updated at the cut's 5 reads its curves at 5, not at 2.
    #[test]
    fn action_light_color_update_0x007d3580_reads_at_the_start_plus_the_local_time() {
        let mut state = ActorState::default();
        light_update(ActionKind::LightColor, 3.0, 5.0, 30.0, &mut state);
        assert_eq!(state.light.colour, Some([5.0, 105.0, 205.0]));
    }

    /// 0x007D3580 hands the curves' values to `SetLightColor` as they are (0x007D3595 to 0x007D35E1): no clamp to 0..1,
    /// a negative or a large value is the colour.
    #[test]
    fn action_light_color_update_0x007d3580_passes_the_values_unchanged() {
        let actors = [actor(7, vec![action(ActionKind::LightColor, 10, 0.0, 2.0)])];
        for value in [-3.0, 0.0, 1000.0] {
            let host = Flat { value, ground: None };
            let (mut state, mut player) = (ActorState::default(), PlayerState::default());
            run(&actors, &host, 1.0, &mut state, &mut player);
            assert_eq!(state.light.colour, Some([value; 3]));
        }
    }

    /// 0x007D3580 keeps no state of its own: each update writes the colour again, the latest update's values the ones
    /// held.
    #[test]
    fn action_light_color_update_0x007d3580_writes_again_every_update() {
        let mut state = ActorState::default();
        light_update(ActionKind::LightColor, 3.0, 4.0, 30.0, &mut state);
        assert_eq!(state.light.colour, Some([4.0, 104.0, 204.0]));
        light_update(ActionKind::LightColor, 3.0, 7.5, 30.0, &mut state);
        assert_eq!(state.light.colour, Some([7.5, 107.5, 207.5]));
        light_update(ActionKind::LightColor, 3.0, 5.0, 30.0, &mut state);
        assert_eq!(
            state.light.colour,
            Some([5.0, 105.0, 205.0]),
            "a later update at an earlier time still writes"
        );
    }

    /// 0x007D3580 calls `SetLightColor` on the action's actor (`MOV ECX, [ESI + 0x10]` at 0x007D35D5), which writes the
    /// colour alone (0x007D0C00): the actor's radius and intensity are not written.
    #[test]
    fn action_light_color_update_0x007d3580_writes_the_colour_alone() {
        let mut state = ActorState::default();
        light_update(ActionKind::LightColor, 0.0, 6.0, 30.0, &mut state);
        assert_eq!(state.light.colour, Some([6.0, 106.0, 206.0]));
        assert_eq!(state.light.radius, None);
        assert_eq!(state.light.intensity, None);
    }

    /// 0x007D3580 loads only tLocal (`FLD [ESP + 0x20]` at 0x007D3583, and again at 0x007D3599 and 0x007D35C1), never
    /// dt: the frame's length does not change the colour.
    #[test]
    fn action_light_color_update_0x007d3580_does_not_read_the_frames_length() {
        let (mut slow, mut fast) = (ActorState::default(), ActorState::default());
        light_update(ActionKind::LightColor, 1.0, 3.0, 15.0, &mut slow);
        light_update(ActionKind::LightColor, 1.0, 3.0, 60.0, &mut fast);
        assert_eq!(slow.light.colour, fast.light.colour);
        assert_eq!(slow.light.colour, Some([3.0, 103.0, 203.0]));
    }

    /// `remove_animations_not_covering` at `t` over one actor of `actions`, the stage at the origin unturned.
    fn not_covering(actions: Vec<Action>, state: &mut ActorState, t: f32) {
        let actors = [actor(7, actions)];
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        let ctx = Ctx {
            actors: &actors,
            stage: (Vec3::ZERO, Quat::IDENTITY),
            henchman: None,
            auto_lift: 0.0,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid: None,
            light_occlusion: false,
            has_look_at: &[false],
            mapped: &[false],
            transition_clip: &[None],
            bound_at: &[None],
            host: &host,
        };
        remove_animations_not_covering(&ctx, 0, state, t);
    }

    /// An animation action from `start` to `stop` with PlayGad, BlendGad and ExtendGad as given.
    fn gad_clip(start: f32, stop: f32, play: bool, blend: bool, extend: bool) -> Action {
        Action {
            play_gad: play,
            blend_gad: blend,
            extend_gad: extend,
            ..action(ActionKind::PlayAnimation, 20, start, stop)
        }
    }

    /// 0x007D6080: a record whose window covers the time (start <= t < stop) is kept, the index moving on at 0x007D6103,
    /// and its applied travel is left where it is.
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

    /// 0x007D6080 drops a record whose start is after the time (`time < start`, 0x007D60EC to 0x007D60F5), and keeps one
    /// starting exactly at the time: the start is inclusive.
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

    /// 0x007D6080 drops a record whose stop is at or before the time (`stop <= time`, 0x007D60FA to 0x007D6101): the end
    /// is exclusive, so a clip stopping exactly at the time goes.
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

    /// 0x007D6080 does not move its index past a removal (`RemoveAt` 0x007D6126, then back to 0x007D6093): records leaving
    /// side by side are all dropped, and the kept ones stay in their order.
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

    /// 0x007D6080 calls `UndoAppliedGad` (0x007D10B0, at 0x007D611E) for each dropped record: a PlayGad clip's last direct
    /// step is taken back, the place less the delta and the turn times the conjugate of the applied turn.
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
        assert!(near(state.position.unwrap(), Vec3::new(4.0, 0.0, 1.0)));
        let got = state.orientation.unwrap().rotate(Vec3::new(1.0, 0.0, 0.0));
        assert!(
            near(got, Quat::from_rotation_z(0.6).rotate(Vec3::new(1.0, 0.0, 0.0))),
            "{got:?}"
        );
    }

    /// 0x007D6080's undo is `UndoAppliedGad`'s, which takes nothing back for a clip with BlendGad or ExtendGad
    /// (0x007D10CC, 0x007D10D5): the record goes, the place and the turn stay.
    #[test]
    fn remove_animations_not_covering_0x007d6080_leaves_a_blended_or_extended_clips_travel() {
        for (blend, extend) in [(true, false), (false, true)] {
            let mut state = ActorState {
                position: Some(Vec3::new(5.0, 0.0, 0.0)),
                orientation: Some(Quat::IDENTITY),
                recorded: vec![0],
                applied: HashMap::from([(0, (Vec3::new(1.0, 0.0, 0.0), Quat::from_rotation_z(0.5)))]),
                ..ActorState::default()
            };
            not_covering(vec![gad_clip(0.0, 1.0, true, blend, extend)], &mut state, 1.0);
            assert!(state.recorded.is_empty());
            assert_eq!(state.position, Some(Vec3::new(5.0, 0.0, 0.0)));
            assert_eq!(state.orientation, Some(Quat::IDENTITY));
        }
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
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        let ctx = Ctx {
            actors: &actors,
            stage: (Vec3::ZERO, stage),
            henchman: henchman.then_some(0),
            auto_lift: 0.0,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid: None,
            light_occlusion: false,
            has_look_at: &[false],
            mapped: &[bound.is_some()],
            transition_clip: &[None],
            bound_at: &[bound.map(|q| (Vec3::ZERO, q))],
            host: &host,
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
            orientation: Some(stage * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),
            ..ActorState::default()
        };
        let got = gad_delta(true, stage, None, &quarter, delta);
        assert!(near(got, Vec3::new(0.0, 1.0, 0.0)), "{got:?}");
    }

    /// 0x007D3C80 turns the henchman's delta by its own turn first (stored at 0x007D3CBD) and then by the extended GADs'
    /// (0x007D3CD4): a quarter about z then a quarter about x takes x to z, where the other order would give y.
    #[test]
    fn rotate_gad_delta_0x007d3c80_own_turn_comes_before_the_extended_gads() {
        let quarter = std::f32::consts::FRAC_PI_2;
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
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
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
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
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

    /// 0x007D1280: with no place set yet the lift starts from where the creature was bound, else from the origin on the
    /// stage.
    #[test]
    fn the_height_adjust_starts_from_where_the_actor_stands() {
        let actors = [actor(7, vec![action(ActionKind::AutoAdjustHeight, 30, 0.0, 2.0)])];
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
            seeking: false,
            fps: 30.0,
            grid: None,
            light_occlusion: false,
            has_look_at: &[false],
            mapped: &[true],
            transition_clip: &[None],
            bound_at: &[Some((Vec3::new(4.0, 5.0, 6.0), Quat::IDENTITY))],
            host: &host,
        };
        let (mut state, mut player) = (ActorState::default(), PlayerState::default());
        advance(&ctx, 0, 1.0, true, &[None], &mut state, &mut player);
        assert_eq!(state.position, Some(Vec3::new(4.0, 5.0, 6.25)));
    }

    /// A host whose shakes have the given noise tables.
    struct Noisy(Vec<Vec<f32>>);

    impl Host for Noisy {
        fn value(&self, _: usize, _: usize, _: usize, _: f32) -> f32 {
            0.0
        }
        fn travel_at(&self, _: usize, _: usize, _: f32) -> (Option<Vec3>, Option<Quat>) {
            (None, None)
        }
        fn travel_last_keys(&self, _: usize, _: usize) -> (Option<Vec3>, Option<Quat>) {
            (None, None)
        }
        fn shake_tables(&self, _: usize, _: usize) -> Vec<Vec<f32>> {
            self.0.clone()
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
        fn stage_camera(&self, _: usize, _: usize) -> Option<JumpPose> {
            None
        }
        fn clip_is_overlay(&self, _: usize, _: usize) -> bool {
            false
        }
    }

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
            actors,
            stage,
            henchman: None,
            auto_lift: 0.0,
            conversation,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid: None,
            light_occlusion: false,
            has_look_at: &[false],
            mapped: &[bound.is_some()],
            transition_clip: &[None],
            bound_at: &[bound],
            host,
        };
        shake(&ctx, 0, 0, t, state, player);
    }

    /// A placed and turned actor's state.
    fn placed(position: Vec3, orientation: Quat) -> ActorState {
        ActorState {
            position: Some(position),
            orientation: Some(orientation),
            ..ActorState::default()
        }
    }

    const UNTURNED: (Vec3, Quat) = (Vec3::ZERO, Quat::IDENTITY);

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
        let shaken = crate::conversation::cutscene::euler(10.0, 20.0, 5.0);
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
        let stage = (
            Vec3::new(5.0, 0.0, 0.0),
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
        );
        let mut state = placed(Vec3::new(2.0, 3.0, 4.0), Quat::IDENTITY);
        let mut player = PlayerState::default();
        shake_at(&a, &host, on(stage), 0.5, &mut state, &mut player);
        assert!(
            near(state.position.unwrap(), Vec3::new(2.0, 4.0, 4.0)),
            "{:?}",
            state.position
        );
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
        assert!(
            near(state.position.unwrap(), Vec3::new(5.0, 5.0, 6.0)),
            "{:?}",
            state.position
        );
        let mut drawn = ActorState::default();
        let stage = (Vec3::new(10.0, 0.0, 0.0), Quat::IDENTITY);
        shake_at(&moves, &host, on(stage), 0.5, &mut drawn, &mut player);
        assert!(
            near(drawn.position.unwrap(), Vec3::new(13.0, 0.0, 0.0)),
            "{:?}",
            drawn.position
        );
        let turns = shaker(SHAKE_TURNS, Vec3::ZERO);
        let yaw = steady(Vec3::new(10.0, 0.0, 0.0));
        let mut turned = ActorState::default();
        shake_at(&turns, &yaw, bound_on(bound), 0.5, &mut turned, &mut player);
        let expect = Quat::from_rotation_z(0.5) * crate::conversation::cutscene::euler(10.0, 0.0, 0.0);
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
        assert!(
            near(state.position.unwrap(), Vec3::new(2.0, 4.0, 0.0)),
            "{:?}",
            state.position
        );
        let turns = shaker(SHAKE_TURNS, Vec3::ZERO);
        let yaw = steady(Vec3::new(10.0, 0.0, 0.0));
        let mut turned = placed(Vec3::ZERO, Quat::IDENTITY);
        shake_at(&turns, &yaw, on(UNTURNED), 0.5, &mut turned, &mut player);
        shake_at(&turns, &yaw, on(UNTURNED), 0.6, &mut turned, &mut player);
        let twice =
            crate::conversation::cutscene::euler(10.0, 0.0, 0.0) * crate::conversation::cutscene::euler(10.0, 0.0, 0.0);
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
                actors: &actors,
                stage: UNTURNED,
                henchman: None,
                auto_lift: 0.0,
                conversation: false,
                incoming: Vec3::ZERO,
                seeking: false,
                fps: 30.0,
                grid: None,
                light_occlusion: true,
                has_look_at: &[false],
                mapped: &[true],
                transition_clip: &[None],
                bound_at: &[Some((Vec3::ZERO, Quat::IDENTITY))],
                host: &host,
            };
            let (mut state, mut player) = (ActorState::default(), PlayerState::default());
            shake(&ctx, 0, 0, 0.5, &mut state, &mut player);
            state.subset.held
        };
        assert_eq!(shaken(SHAKE_MOVES), Some(NO_CELL_SUBSET));
        assert_eq!(shaken(SHAKE_TURNS), None);
    }

    /// Fixture: a walk grid of two 1 m cells along x from the origin, the first of subset 4, the second of none (0xFF).
    fn two_cell_grid() -> WalkGrid {
        WalkGrid::new(crate::ai::pathfinding::grid::Grid {
            columns: 2,
            rows: 1,
            cell_size: 1.0,
            padding: 0.5,
            cells: vec![0; 2],
            heights: vec![0; 2],
            sounds: vec![0; 2],
            light_subsets: vec![4, 0xFF],
            ..Default::default()
        })
    }

    /// `set_model_place` for one actor at `place`, driving a creature or not, under the cut's occlusion, over `grid`.
    fn model_placed(mapped: bool, occlusion: bool, grid: Option<&WalkGrid>, place: Vec3) -> ActorState {
        let actors = [actor(1, Vec::new())];
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        let ctx = Ctx {
            actors: &actors,
            stage: (Vec3::ZERO, Quat::IDENTITY),
            henchman: None,
            auto_lift: 0.0,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid,
            light_occlusion: occlusion,
            has_look_at: &[false],
            mapped: &[mapped],
            transition_clip: &[None],
            bound_at: &[None],
            host: &host,
        };
        let mut state = ActorState {
            position: Some(place),
            ..ActorState::default()
        };
        set_model_place(&ctx, 0, &mut state);
        state
    }

    /// `GetCellData` (0x00A46870, out parameter from `GetLightSubset` 0x00A49010): the subset is the walk grid's under the
    /// place; a found cell with no subset gives -1, and an area with no grid finds no cell (0x007CF4C5).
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

    /// `MoveSpline` (0x007D32F0) through `SetStagePlace` (CALL 0x007D06A8): the track's place is the actor's, and its model
    /// takes the subset of the cell under that place.
    #[test]
    fn a_position_track_places_the_actor_and_its_models_subset() {
        let grid = two_cell_grid();
        let actors = [actor(1, vec![action(ActionKind::MoveSpline, 0, 0.0, 1.0)])];
        let host = Flat {
            value: 0.5,
            ground: None,
        };
        let ctx = Ctx {
            actors: &actors,
            stage: (Vec3::ZERO, Quat::IDENTITY),
            henchman: None,
            auto_lift: 0.0,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid: Some(&grid),
            light_occlusion: true,
            has_look_at: &[false],
            mapped: &[false],
            transition_clip: &[None],
            bound_at: &[None],
            host: &host,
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
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        let ctx = Ctx {
            actors: &actors,
            stage: (Vec3::ZERO, Quat::IDENTITY),
            henchman: None,
            auto_lift: 0.0,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid: None,
            light_occlusion: false,
            has_look_at: &[false],
            mapped: &[false],
            transition_clip: &[None],
            bound_at: &[None],
            host: &host,
        };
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
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        let at = |bound_at: Option<(Vec3, Quat)>, state: &ActorState| {
            let bound_at = [bound_at];
            let ctx = Ctx {
                actors: &actors,
                stage: (stage, Quat::IDENTITY),
                henchman: None,
                auto_lift: 0.0,
                conversation: false,
                incoming: Vec3::ZERO,
                seeking: false,
                fps: 30.0,
                grid: None,
                light_occlusion: false,
                has_look_at: &[false],
                mapped: &[false],
                transition_clip: &[None],
                bound_at: &bound_at,
                host: &host,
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

    /// The same three compares: a move within 0.001 along any one axis leaves the room, however far the actor went along
    /// the other two (across level ground, z the same, it keeps the room it had), and nothing is asked of the area.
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

    /// 0x007D06F1: an actor with neither an entity nor a model is left, the area not asked; it still has no room, so the
    /// next step tries it again (0x007DD7B2), and finds it once the actor is drawn.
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

    /// One actor's step at `t` on a stage, with a lift for AutoAdjustHeight and the place already set.
    fn step_placed(actors: &[Actor], host: &Flat, stage: (Vec3, Quat), lift: f32, place: Vec3) -> ActorState {
        let ctx = Ctx {
            actors,
            stage,
            henchman: None,
            auto_lift: lift,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid: None,
            light_occlusion: false,
            has_look_at: &[false],
            mapped: &[false],
            transition_clip: &[None],
            bound_at: &[None],
            host,
        };
        let mut state = ActorState {
            position: Some(place),
            ..ActorState::default()
        };
        let mut player = PlayerState::default();
        advance(&ctx, 0, 0.5, true, &[None], &mut state, &mut player);
        state
    }

    /// 0x007D1280: with nothing set yet a figure is lifted from where its origin puts it on the stage, and with no track
    /// setting the place afresh it climbs by the lift on every live update (CALL 0x007D1294 reads the place the last
    /// update's CALL 0x007D12B2 set).
    #[test]
    fn the_height_adjust_climbs_each_update_from_the_origin() {
        let mut figure = actor(7, vec![action(ActionKind::AutoAdjustHeight, 30, 0.0, 2.0)]);
        figure.origin_position = Vec3::new(1.0, 2.0, 3.0);
        let actors = [figure];
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        let (mut state, mut player) = (ActorState::default(), PlayerState::default());
        run(&actors, &host, 0.5, &mut state, &mut player);
        assert_eq!(state.position, Some(Vec3::new(1.0, 2.0, 3.25)));
        run(&actors, &host, 1.0, &mut state, &mut player);
        assert_eq!(state.position, Some(Vec3::new(1.0, 2.0, 3.5)), "it climbs again");
    }

    /// 0x007D1280: the lift goes on the stage-local place (`ADDPS` at 0x007D12AA) and `SetStagePlace` (0x007D0660, CALL
    /// 0x007D12B2) turns it by the stage: on a stage rolled a quarter about x the actor moves along the stage's z.
    #[test]
    fn the_height_adjust_lifts_along_the_stage_z() {
        let actors = [actor(7, vec![action(ActionKind::AutoAdjustHeight, 30, 0.0, 1.0)])];
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        let q = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let stage = (Vec3::new(1.0, 2.0, 3.0), q);
        let place = Vec3::new(4.0, 5.0, 6.0);
        let lifted = step_placed(&actors, &host, stage, 0.25, place).position.unwrap();
        assert!(near(lifted, place + q.rotate(Vec3::new(0.0, 0.0, 0.25))), "{lifted:?}");
        assert!(!near(lifted, place + Vec3::new(0.0, 0.0, 0.25)), "{lifted:?}");
        // On an unturned stage it rises by the lift.
        let flat = step_placed(&actors, &host, (Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY), 0.25, place);
        assert!(near(flat.position.unwrap(), Vec3::new(4.0, 5.0, 6.25)));
    }

    /// 0x007DCD50: the snapped world delta goes on the stage-local place (`ADDPS` at 0x007DCDE7) and `SetStagePlace`
    /// (0x007D0660) turns it by the stage; on an unturned stage the actor lands on the ground.
    #[test]
    fn the_walkmesh_snap_moves_by_the_delta_turned_by_the_stage() {
        let actors = [actor(7, vec![action(ActionKind::SnapToWalkmesh, 60, 0.0, 1.0)])];
        let host = Flat {
            value: 0.0,
            ground: Some(0.5),
        };
        let place = Vec3::new(1.0, 2.0, 9.0);
        let q = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let snapped = step_placed(&actors, &host, (Vec3::new(3.0, 0.0, 1.0), q), 0.0, place)
            .position
            .unwrap();
        assert!(
            near(snapped, place + q.rotate(Vec3::new(0.0, 0.0, -8.5))),
            "{snapped:?}"
        );
        assert!(!near(snapped, Vec3::new(1.0, 2.0, 0.5)), "{snapped:?}");
        let flat = step_placed(&actors, &host, (Vec3::new(3.0, 0.0, 1.0), Quat::IDENTITY), 0.0, place);
        assert!(near(flat.position.unwrap(), Vec3::new(1.0, 2.0, 0.5)));
    }

    /// One `ActionSnapToWalkmesh::Update` (0x007DCD50) of the first action of actor 0 in `actors`, over a host whose ground
    /// is at `ground`, on `stage`, over `grid` with the cut's light occlusion on where there is one, the actor bound (and
    /// driving a creature) where `bound` says.
    fn snap_once(
        actors: &[Actor],
        ground: Option<f32>,
        stage: (Vec3, Quat),
        grid: Option<&WalkGrid>,
        bound: Option<(Vec3, Quat)>,
        state: &mut ActorState,
    ) {
        let host = Flat { value: 0.0, ground };
        let ctx = Ctx {
            actors,
            stage,
            henchman: None,
            auto_lift: 0.0,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid,
            light_occlusion: grid.is_some(),
            has_look_at: &[false],
            mapped: &[bound.is_some()],
            transition_clip: &[None],
            bound_at: &[bound],
            host: &host,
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
        assert!(
            near(state.position.unwrap(), Vec3::new(11.0, 2.0, 0.5)),
            "{:?}",
            state.position
        );
    }

    /// 0x007DCD81..0x007DCDDD: the base (+0x90) takes the delta as a stage-local place and the first `SetStagePlace`
    /// (storeBase, `PUSH 0x1` at 0x007DCDC6) stores its stage place as the new base; the actor's own place is the second
    /// call's (0x007DCDFB). The base being a world place, each update on a placed stage moves it by the stage again.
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
        assert!(
            near(state.position.unwrap(), Vec3::new(2.0, 3.0, 0.5)),
            "{:?}",
            state.position
        );
        snap_once(&snapper(), Some(0.5), stage, None, None, &mut state);
        assert!(near(state.base, Vec3::new(21.0, 1.0, -7.5)), "{:?}", state.base);
        assert!(
            near(state.position.unwrap(), Vec3::new(2.0, 3.0, 0.5)),
            "{:?}",
            state.position
        );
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

    /// The base is zero from the constructor (0x007DFC60), and the place `SetModelPlace` was last handed with storeBase:
    /// MoveSpline's (`PUSH 0x1` at 0x007D3379), JumpToPlace's (0x007DC85D); AutoAdjustHeight (`PUSH 0x0`) leaves it.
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
        let host = Flat {
            value: 0.5,
            ground: None,
        };
        let ctx = Ctx {
            actors: &actors,
            stage: UNTURNED,
            henchman: None,
            auto_lift: 0.25,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid: None,
            light_occlusion: false,
            has_look_at: &[false],
            mapped: &[false],
            transition_clip: &[None],
            bound_at: &[None],
            host: &host,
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
    /// 0x007DF464, CALL 0x007DF46A): the base is that world place, which a walkmesh snap after it then moves by the delta.
    #[test]
    fn the_base_is_the_stage_cameras_place_after_a_jump_to_camera() {
        let host = Cameras {
            camera: Some(stage_camera_pose()),
            asked: std::cell::Cell::new(0),
        };
        let mut state = ActorState::default();
        jump_to_camera_at(&host, 1.0, &mut state);
        assert_eq!(state.base, Vec3::new(1.0, 2.0, 3.0));
        snap_once(&snapper(), Some(0.5), UNTURNED, None, None, &mut state);
        assert_eq!(state.base, Vec3::new(1.0, 2.0, 0.5));
        assert_eq!(state.position, Some(Vec3::new(1.0, 2.0, 0.5)));
    }

    /// The first `SetStagePlace` (CALL 0x007DCDDD) puts the model at the base's place before the second puts it where it
    /// stays: a model whose subset cache already holds the final cell's subset passes through the base's cell, so the
    /// final cell's subset is handed to it again.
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

    /// MoveSpline (0x007D32F0) places through `SetStagePlace` (0x007D0660, CALL 0x007D3388): the stage's place plus the
    /// stage's turn of the origin's place plus the origin's turn of the curves' values.
    #[test]
    fn a_track_places_its_actor_through_the_stage() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let mut placed = actor(7, Vec::new());
        placed.origin_position = Vec3::new(0.0, 3.0, 0.0);
        placed.origin_orientation = quarter;
        // The curves' (1, 0, 0) turned by the origin is (0, 1, 0); from the origin's place, (0, 4, 0) on the stage;
        // turned by the stage, (-4, 0, 0); from the stage's place, (6, 0, 2).
        let world = track_position(&placed, Vec3::new(1.0, 0.0, 0.0), (Vec3::new(10.0, 0.0, 2.0), quarter));
        assert!(near(world, Vec3::new(6.0, 0.0, 2.0)), "{world:?}");
        // On an unturned stage with an unturned origin: the three places summed.
        placed.origin_orientation = Quat::IDENTITY;
        let flat = track_position(
            &placed,
            Vec3::new(1.0, 0.0, 0.0),
            (Vec3::new(10.0, 0.0, 2.0), Quat::IDENTITY),
        );
        assert_eq!(flat, Vec3::new(11.0, 3.0, 2.0));
    }

    /// A linear curve through `(time, value)` vertices.
    fn linear(points: &[(f32, f32)]) -> Vec<Vertex> {
        points
            .iter()
            .map(|&(time, value)| Vertex {
                time,
                value,
                transition: 1,
                ..Vertex::default()
            })
            .collect()
    }

    /// A MoveSpline from 1 to 5 whose curve 0 rises 1 a second to 2 and 4 a second after, curve 1 2 a second, curve 2
    /// falling 1 a second.
    fn sloped_track() -> Action {
        let mut x = action(ActionKind::MoveSpline, 10, 1.0, 5.0);
        x.curves = vec![
            linear(&[(0.0, 0.0), (2.0, 2.0), (4.0, 10.0)]),
            linear(&[(0.0, 0.0), (4.0, 8.0)]),
            linear(&[(0.0, 0.0), (4.0, -4.0)]),
        ];
        x
    }

    /// 0x007D33F1..0x007D3452: the velocity stored on the actor (+0x70) is the slopes of curves 0, 1 and 2 (`SlopeAt`
    /// 0x007D2760), each at tLocal plus the start (`FADD [ESI+4]`), so at the cut's time: an action from 1 updated at the
    /// cut's 3 takes curve 0's second segment (4), not the first's at the local 2 (1). The slopes are stored as they are,
    /// not turned by the origin or the stage.
    #[test]
    fn action_move_spline_update_0x007d32f0_stores_the_curves_slopes_at_the_cuts_time() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let mut a = actor(7, vec![sloped_track()]);
        a.origin_orientation = quarter;
        let actors = [a];
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        let ctx = Ctx {
            actors: &actors,
            stage: (Vec3::new(1.0, 2.0, 3.0), quarter),
            henchman: None,
            auto_lift: 0.0,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid: None,
            light_occlusion: false,
            has_look_at: &[false],
            mapped: &[false],
            transition_clip: &[None],
            bound_at: &[None],
            host: &host,
        };
        let (mut state, mut player) = (ActorState::default(), PlayerState::default());
        update_action(&ctx, 0, 0, 3.0, &mut state, &mut player);
        assert_eq!(state.velocity, Vec3::new(4.0, 2.0, -1.0));
        assert_eq!(track_velocity(&actors[0].actions[0], 3.0), Vec3::new(4.0, 2.0, -1.0));
        assert_eq!(
            track_velocity(&actors[0].actions[0], 2.0).x,
            1.0,
            "the local time reads the first segment"
        );
    }

    /// 0x007D3307..0x007D3388: the place is the curves' values at the cut's time put through the origin and the stage,
    /// whatever the actor stood at before: one already placed elsewhere is put on the track's place.
    #[test]
    fn action_move_spline_update_0x007d32f0_sets_the_place_whatever_it_was() {
        let actors = [actor(7, vec![action(ActionKind::MoveSpline, 10, 0.0, 4.0)])];
        let host = Flat {
            value: 2.0,
            ground: None,
        };
        let state = step_placed(
            &actors,
            &host,
            (Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY),
            0.0,
            Vec3::new(50.0, 50.0, 50.0),
        );
        assert_eq!(state.position, Some(Vec3::new(3.0, 2.0, 2.0)));
    }

    /// The slopes are stored after the place (the `SlopeAt` CALLs follow 0x007D3388), and an OrientationFollowsCurve after
    /// the track in the file's order (0x007CFD60) turns the actor by this update's velocity: curve 0 rising, the actor faces
    /// +x, not the +y a zero velocity gives.
    #[test]
    fn action_move_spline_update_0x007d32f0_a_following_turn_reads_this_updates_velocity() {
        let mut track = action(ActionKind::MoveSpline, 10, 0.0, 4.0);
        track.curves = vec![linear(&[(0.0, 0.0), (4.0, 4.0)]), linear(&[(0.0, 0.0), (4.0, 0.0)])];
        let actors = [actor(
            7,
            vec![track, action(ActionKind::OrientationFollowsCurve, 20, 0.0, 4.0)],
        )];
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        let (mut state, mut player) = (ActorState::default(), PlayerState::default());
        run(&actors, &host, 1.0, &mut state, &mut player);
        assert_eq!(state.velocity, Vec3::new(1.0, 0.0, 0.0));
        let turn = state.orientation.expect("the follow turns the actor");
        assert!(near(turn.rotate(Vec3::Y), Vec3::X), "{:?}", turn.rotate(Vec3::Y));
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
        let host = Flat {
            value: 2.0,
            ground: None,
        };
        let ctx = Ctx {
            actors,
            stage,
            henchman: None,
            auto_lift: 0.0,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid: None,
            light_occlusion: false,
            has_look_at: &[false],
            mapped: &[bound.is_some()],
            transition_clip: &[None],
            bound_at: &[bound],
            host: &host,
        };
        let (mut state, mut player) = (ActorState::default(), PlayerState::default());
        advance(&ctx, 0, t, true, &[None], &mut state, &mut player);
        state
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    fn same_turn(a: Quat, b: Quat) -> bool {
        a.dot(b).abs() > 1.0 - 1e-4
    }

    /// `ActionLinkToActor::Update` (0x007D3CF0): each update inside the link's length attaches the model to the target's
    /// node; the update at or past its length (`stop - start <= tLocal`, 0x007D4015) detaches it again, so nothing holds.
    #[test]
    fn action_link_to_actor_update_0x007d3cf0_holds_the_link_only_before_its_length() {
        let actors = [actor(7, vec![link_action(false, 1.0, 3.0)])];
        let at = |t| run_on(&actors, t, (Vec3::ZERO, Quat::IDENTITY), None).link;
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
        let link = run_on(&actors, 1.0, (Vec3::ZERO, Quat::IDENTITY), None).link.unwrap();
        assert!(link.crust);
        assert_eq!(link.node, ROW);
    }

    /// 0x007D3FEF: without UseOffset the model is attached with no offset (virtual +0x28 given null, null), on its node.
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

    /// 0x007D3E20..0x007D3EE4: with UseOffset the offset is the actor's stage-local place less its origin's, turned back by
    /// the origin's orientation, and its stage-local turn turned back the same way. A track's place there is the origin
    /// plus the origin's turn of the curves, so the offset is the curves' values; the turn no track set is the one the
    /// origin drew (stage x origin), so the offset's rotation is none.
    #[test]
    fn action_link_to_actor_update_0x007d3cf0_offset_is_the_place_from_the_origin() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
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

    /// GetStageLocalPosition (0x007CF640) and GetStageLocalOrientation (0x007CF6F0) read the actor where it stands: a figure
    /// nothing has moved stands where its origin drew it, so its offset from the origin is none at all, whatever the stage.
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

    /// GetStageLocalPosition (0x007CF640) and GetStageLocalOrientation (0x007CF6F0) on a bound creature no track has moved:
    /// its place and turn are where it stood when bound.
    #[test]
    fn action_link_to_actor_update_0x007d3cf0_a_bound_creature_offsets_from_where_it_stood() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let actors = [actor(7, vec![link_action(true, 0.0, 2.0)])];
        let bound = (Vec3::new(4.0, 5.0, 6.0), quarter);
        let (p, o) = run_on(&actors, 1.0, (Vec3::ZERO, Quat::IDENTITY), Some(bound))
            .link
            .unwrap()
            .offset
            .unwrap();
        assert!(near(p, bound.0), "{p:?}");
        assert!(same_turn(o, quarter), "{o:?}");
    }

    /// 0x007D3E2C: a place a track set this update is the one read, over where a bound creature stood; its turn, which no
    /// track set, is still the bound one.
    #[test]
    fn action_link_to_actor_update_0x007d3cf0_a_tracks_place_is_read_over_the_bound_one() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let actors = [actor(
            7,
            vec![
                action(ActionKind::MoveSpline, 10, 0.0, 2.0),
                link_action(true, 0.0, 2.0),
            ],
        )];
        let bound = (Vec3::new(4.0, 5.0, 6.0), quarter);
        let (p, o) = run_on(&actors, 1.0, (Vec3::ZERO, Quat::IDENTITY), Some(bound))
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
            crate::conversation::cutscene::cut_player::find_actor_by_id(&ids, TARGET),
            Some(1)
        );
        assert_eq!(
            crate::conversation::cutscene::cut_player::find_actor_by_id(&ids, 9),
            None
        );
    }

    /// 0x007D11E8, 0x007D44C0, 0x007D1210: the player's and the actor's plain marks. A line among them sets no subtitle: that
    /// is its first run's (`ActionSpeakLine::Update` 0x007CF840), begun by the host.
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
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        let (mut state, mut player) = (ActorState::default(), PlayerState::default());
        run(&actors, &host, 0.0, &mut state, &mut player);
        assert_eq!(player.camera_id, Some(9));
        assert_eq!(player.fog, Some((0, 4)));
        assert!(state.hidden);
        assert_eq!(state.weapons, Some((true, false)));
    }

    /// `ActionMakeActiveCamera::Update` (0x007D11E0) through the step: the action's id names an actor of the cut, whose id the
    /// player keeps as its camera (+0x1D8); -1 keeps it; an id no actor has clears it.
    #[test]
    fn make_active_camera_sets_the_players_camera() {
        let named = |id: i32| {
            let mut camera = action(ActionKind::MakeActiveCamera, 5, 0.0, 0.0);
            camera.actor = id;
            [actor(7, vec![camera]), actor(9, Vec::new())]
        };
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        let mut player = PlayerState::default();
        let step = |id: i32, player: &mut PlayerState| run(&named(id), &host, 0.0, &mut ActorState::default(), player);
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

    /// Fixture: a host whose curves are all 0, with no ground.
    const FLAT: Flat = Flat {
        value: 0.0,
        ground: None,
    };

    /// Fixture: a TogglePhysics action live from `start` to `stop`, its switch `on`.
    fn toggle_physics(start: f32, stop: f32, on: bool) -> Action {
        let mut x = action(ActionKind::TogglePhysics, 60, start, stop);
        x.cloth_physics = on;
        x
    }

    /// `ActionTogglePhysics::Update` (0x007CFC90): a live update hands the action's byte (+0x28, `MOVZX` at 0x007CFC90) to
    /// `SetClothPhysics` on its actor (+0x10): the actor's switch is the action's, on or off.
    #[test]
    fn action_toggle_physics_update_0x007cfc90_a_live_update_gives_the_actor_its_switch() {
        for on in [false, true] {
            let actors = [actor(7, vec![toggle_physics(0.0, 2.0, on)])];
            let (mut state, mut player) = (ActorState::default(), PlayerState::default());
            run(&actors, &FLAT, 1.0, &mut state, &mut player);
            assert_eq!(state.cloth_physics, Some(on));
        }
    }

    /// `ActionTogglePhysics::Update` (0x007CFC90) reads neither dt nor tLocal (its five instructions read +0x28 and +0x10
    /// alone): the switch is the same at every time of its window.
    #[test]
    fn action_toggle_physics_update_0x007cfc90_the_time_does_not_change_the_switch() {
        let actors = [actor(7, vec![toggle_physics(0.0, 4.0, false)])];
        for t in [0.0, 1.0, 2.5, 4.0] {
            let (mut state, mut player) = (ActorState::default(), PlayerState::default());
            run(&actors, &FLAT, t, &mut state, &mut player);
            assert_eq!(state.cloth_physics, Some(false), "at {t}");
        }
    }

    /// `ActionTogglePhysics::Update` (0x007CFC90) runs only while its action is live: before its start the actor has no
    /// switch from the cut, and its model's cloth keeps its own.
    #[test]
    fn action_toggle_physics_update_0x007cfc90_no_switch_before_its_first_update() {
        let actors = [actor(7, vec![toggle_physics(1.0, 2.0, false)])];
        let (mut state, mut player) = (ActorState::default(), PlayerState::default());
        run(&actors, &FLAT, 0.5, &mut state, &mut player);
        assert_eq!(state.cloth_physics, None);
    }

    /// `ActionTogglePhysics::Update` (0x007CFC90): each update writes the switch afresh, so of two updates the later wins,
    /// in the order the step reaches them.
    #[test]
    fn action_toggle_physics_update_0x007cfc90_the_latest_update_wins() {
        let actors = [actor(
            7,
            vec![toggle_physics(0.0, 1.0, false), toggle_physics(1.0, 2.0, true)],
        )];
        let (mut state, mut player) = (ActorState::default(), PlayerState::default());
        run(&actors, &FLAT, 0.5, &mut state, &mut player);
        assert_eq!(state.cloth_physics, Some(false));
        run(&actors, &FLAT, 1.5, &mut state, &mut player);
        assert_eq!(state.cloth_physics, Some(true));
    }

    /// `ActionTogglePhysics::Update` (0x007CFC90) only sets the switch, and the action has no reset of its own: past its
    /// stop the actor keeps what the latest update gave it.
    #[test]
    fn action_toggle_physics_update_0x007cfc90_the_switch_stands_after_its_stop() {
        let actors = [actor(7, vec![toggle_physics(1.0, 2.0, false)])];
        let (mut state, mut player) = (ActorState::default(), PlayerState::default());
        run(&actors, &FLAT, 1.5, &mut state, &mut player);
        run(&actors, &FLAT, 9.0, &mut state, &mut player);
        assert_eq!(state.cloth_physics, Some(false));
    }

    /// `ActionChangeVisibility::Update` (0x007D44C0): a live update calls `Actor::SetVisible` once (CALL at 0x007D44C8)
    /// with the action's visible byte (+0x28): a hide asks false, a show true.
    #[test]
    fn change_visibility_0x007d44c0_a_live_update_calls_set_visible_with_its_byte() {
        for visible in [false, true] {
            let actors = [actor(7, vec![change_visibility(0.0, 2.0, visible)])];
            let (mut state, mut player) = (ActorState::default(), PlayerState::default());
            run(&actors, &FLAT, 1.0, &mut state, &mut player);
            assert_eq!(state.set_visible_calls, [visible]);
        }
    }

    /// `ActionChangeVisibility::Update` (0x007D44C0) is called only while its action is live (`Advance` 0x007DA1E0): before
    /// its start and after its stop there is no `SetVisible` call.
    #[test]
    fn change_visibility_0x007d44c0_no_call_outside_its_window() {
        let actors = [actor(7, vec![change_visibility(1.0, 2.0, false)])];
        for t in [0.5, 3.0] {
            let (mut state, mut player) = (ActorState::default(), PlayerState::default());
            run(&actors, &FLAT, t, &mut state, &mut player);
            assert!(state.set_visible_calls.is_empty(), "at {t}");
        }
    }

    /// `ActionChangeVisibility::Update` (0x007D44C0): every live update calls `SetVisible`, in the order the updates come,
    /// so a hide then a show within the same frame's step times each reach it.
    #[test]
    fn change_visibility_0x007d44c0_every_update_calls_in_order() {
        let actors = [actor(
            7,
            vec![change_visibility(0.0, 1.0, false), change_visibility(1.0, 2.0, true)],
        )];
        let (mut state, mut player) = (ActorState::default(), PlayerState::default());
        run(&actors, &FLAT, 0.5, &mut state, &mut player);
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

    /// `ActionChangeVisibility::Update` (0x007D44C0) only calls `SetVisible` (its five instructions restore nothing): the
    /// actor stays as its latest update asked after the action's stop, hidden by a hide, shown again by a later show.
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

    /// 0x007D1213: slot 3 (the main hand) follows +0x28 (`draw_main`) alone.
    #[test]
    fn action_draw_weapon_update_0x007d1210_main_hand_follows_its_own_byte() {
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        // AttachSlot(3, ..)'s column is 0x48859B70 drawn, 0x7083F7D4 sheathed: the state's first bool says which.
        for main in [false, true] {
            let (mut state, mut player) = (ActorState::default(), PlayerState::default());
            run(&draw_weapon(main, false), &host, 0.5, &mut state, &mut player);
            assert_eq!(state.weapons.map(|(m, _)| m), Some(main));
        }
    }

    /// 0x007D122C: slot 4 (the off hand) follows +0x29 (`draw_off`) alone.
    #[test]
    fn action_draw_weapon_update_0x007d1210_off_hand_follows_its_own_byte() {
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        // AttachSlot(4, ..)'s column is 0x9CC4A4AF drawn, 0xA4C2C80B sheathed: the state's second bool says which.
        for off in [false, true] {
            let (mut state, mut player) = (ActorState::default(), PlayerState::default());
            run(&draw_weapon(false, off), &host, 0.5, &mut state, &mut player);
            assert_eq!(state.weapons.map(|(_, o)| o), Some(off));
        }
    }

    /// `ActionDrawWeapon::Update` 0x007D1210 attaches both slots on every update it runs (no done flag), so a later
    /// update asks the action's hands again over whatever was asked between.
    #[test]
    fn action_draw_weapon_update_0x007d1210_asks_again_every_live_update() {
        let actors = draw_weapon(true, true);
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        let (mut state, mut player) = (ActorState::default(), PlayerState::default());
        run(&actors, &host, 0.5, &mut state, &mut player);
        assert_eq!(state.weapons, Some((true, true)));
        state.weapons = Some((false, false));
        run(&actors, &host, 1.0, &mut state, &mut player);
        assert_eq!(state.weapons, Some((true, true)));
    }

    /// 0x007D1210: the two bytes are read apart, so every pair is passed as it is (the off hand drawn, the main not).
    #[test]
    fn action_draw_weapon_update_0x007d1210_hands_are_independent() {
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        for pair in [(false, false), (true, false), (false, true), (true, true)] {
            let (mut state, mut player) = (ActorState::default(), PlayerState::default());
            run(&draw_weapon(pair.0, pair.1), &host, 0.5, &mut state, &mut player);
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
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        let (mut state, mut player) = (ActorState::default(), PlayerState::default());
        run(&actors, &host, 1.0, &mut state, &mut player);
        assert_eq!(player.fog, Some((0, 1)));
    }

    /// `ActionSetFog::Update` (0x007CE6F0): with the flag clear the pointer is masked to null (NEG/SBB/AND at
    /// 0x007CE70A..0x007CE720), and `SetFogOverride(null)` clears the override: a fog already on is taken off.
    #[test]
    fn action_set_fog_update_0x007ce6f0_clears_the_override_while_its_flag_is_clear() {
        let actors = [actor(7, vec![action(ActionKind::SetFog, 60, 0.0, 2.0)])];
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        let mut state = ActorState::default();
        let mut player = PlayerState {
            fog: Some((3, 0)),
            ..PlayerState::default()
        };
        run(&actors, &host, 1.0, &mut state, &mut player);
        assert_eq!(player.fog, None);
    }

    /// `ActionSetFog::Update` (0x007CE6F0) calls `SetFogOverride` afresh each live update, so the last live SetFog in the
    /// list's order decides it: a later one with its flag clear takes off an earlier one's fog, a later one set replaces it.
    #[test]
    fn action_set_fog_update_0x007ce6f0_the_last_live_set_fog_decides_the_override() {
        let mut on = action(ActionKind::SetFog, 60, 0.0, 2.0);
        on.fog = true;
        let off = action(ActionKind::SetFog, 60, 0.0, 2.0);
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        let (mut state, mut player) = (ActorState::default(), PlayerState::default());
        run(
            &[actor(7, vec![on.clone(), off.clone()])],
            &host,
            1.0,
            &mut state,
            &mut player,
        );
        assert_eq!(player.fog, None, "the later clear one nulls it");
        run(
            &[actor(7, vec![off, on.clone(), on])],
            &host,
            1.0,
            &mut state,
            &mut player,
        );
        assert_eq!(player.fog, Some((0, 2)), "the later set one's record");
    }

    /// Only a live SetFog is updated (`Advance` 0x007DA1E0's liveness test); past its stop no call is made, so the fog it
    /// put on stays (only `ActionSetFog::Reset` 0x007CD3F0 passes null at the teardown).
    #[test]
    fn a_set_fog_past_its_stop_leaves_its_fog_on() {
        let mut fog = action(ActionKind::SetFog, 60, 0.0, 2.0);
        fog.fog = true;
        let actors = [actor(7, vec![fog])];
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        let (mut state, mut player) = (ActorState::default(), PlayerState::default());
        run(&actors, &host, 1.0, &mut state, &mut player);
        run(&actors, &host, 5.0, &mut state, &mut player);
        assert_eq!(player.fog, Some((0, 0)));
    }

    /// 0x007DB400 and 0x007D6080: a live clip with PlayGad adds its key to a placed actor and records the clip; once
    /// its window no longer covers the time the next animation's update drops the record.
    #[test]
    fn a_clips_travel_is_applied_and_its_record_dropped_when_its_window_is_left() {
        let mut first = action(ActionKind::PlayAnimation, 20, 0.0, 1.0);
        first.play_gad = true;
        let second = action(ActionKind::PlayAnimation, 20, 1.0, 2.0);
        let actors = [actor(7, vec![first, second])];
        let host = Flat {
            value: 100.0,
            ground: None,
        };
        let mut state = ActorState {
            position: Some(Vec3::ZERO),
            orientation: Some(Quat::IDENTITY),
            ..ActorState::default()
        };
        let mut player = PlayerState::default();
        run(&actors, &host, 0.5, &mut state, &mut player);
        assert_eq!(state.position, Some(Vec3::new(1.0, 0.0, 0.0)));
        assert_eq!(state.recorded, vec![0]);
        // The crossing of 20 after the list reset the applied records (`ResetClipGads`), so leaving the window in a later
        // step drops the record without taking the travel back.
        run(&actors, &host, 1.5, &mut state, &mut player);
        assert_eq!(state.recorded, vec![1]);
        assert_eq!(state.position, Some(Vec3::new(1.0, 0.0, 0.0)));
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
            seeking: false,
            fps: 30.0,
            grid: None,
            light_occlusion: false,
            has_look_at: &[false],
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

    /// 0x007D0ED0: a move adds the table's value to the place while the action lasts; a turn multiplies onto the turn.
    #[test]
    fn a_shake_moves_or_turns_its_actor() {
        let mut moves = action(ActionKind::Shake, 60, 0.0, 1.0);
        moves.shake_type = SHAKE_MOVES;
        let actors = [actor(7, vec![moves])];
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        let mut state = ActorState {
            position: Some(Vec3::ZERO),
            orientation: Some(Quat::IDENTITY),
            ..ActorState::default()
        };
        let mut player = PlayerState::default();
        run(&actors, &host, 0.5, &mut state, &mut player);
        assert_eq!(state.position, Some(Vec3::new(10.0, 0.0, 0.0)));
        let mut turns = action(ActionKind::Shake, 60, 0.0, 1.0);
        turns.shake_type = SHAKE_TURNS;
        let actors = [actor(7, vec![turns])];
        run(&actors, &host, 0.5, &mut state, &mut player);
        assert!(
            (state.orientation.unwrap().yaw() - 10.0).abs() < 1e-3,
            "a yaw of the table's 10 degrees"
        );
    }

    /// 0x007DCD50: the place goes to the ground where the ray meets it, and stays where it does not.
    #[test]
    fn snap_to_walkmesh_action_puts_a_placed_actor_on_the_ground() {
        let actors = [actor(7, vec![action(ActionKind::SnapToWalkmesh, 60, 0.0, 1.0)])];
        let mut state = ActorState {
            position: Some(Vec3::new(1.0, 2.0, 9.0)),
            ..ActorState::default()
        };
        let mut player = PlayerState::default();
        let ground = Flat {
            value: 0.0,
            ground: Some(0.5),
        };
        run(&actors, &ground, 0.5, &mut state, &mut player);
        assert_eq!(state.position, Some(Vec3::new(1.0, 2.0, 0.5)));
        let none = Flat {
            value: 0.0,
            ground: None,
        };
        state.position = Some(Vec3::new(1.0, 2.0, 9.0));
        run(&actors, &none, 0.5, &mut state, &mut player);
        assert_eq!(state.position, Some(Vec3::new(1.0, 2.0, 9.0)));
    }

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
        let host = Flat {
            value: 0.0,
            ground: None,
        };
        let run = |actor: Actor,
                   transition_clip: Option<f32>,
                   timer: crate::conversation::cutscene::follower_ani_hack::PoseTimer| {
            let actors = [actor];
            let clips = [transition_clip];
            let ctx = Ctx {
                actors: &actors,
                stage: (Vec3::ZERO, Quat::IDENTITY),
                henchman: None,
                auto_lift: 0.0,
                conversation: false,
                incoming: Vec3::ZERO,
                seeking: false,
                fps: 30.0,
                grid: None,
                light_occlusion: false,
                has_look_at: &[false],
                mapped: &[false],
                transition_clip: &clips,
                bound_at: &[None],
                host: &host,
            };
            let mut state = ActorState {
                pose: timer,
                ..ActorState::default()
            };
            advance(&ctx, 0, 0.0, true, &[None], &mut state, &mut PlayerState::default());
            state
        };
        let mut transition = crate::conversation::cutscene::follower_ani_hack::PoseTimer::constructed(
            Some(POSE),
            Some(BEFORE),
            1.0,
            1.0,
        );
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
        let still =
            crate::conversation::cutscene::follower_ani_hack::PoseTimer::constructed(Some(POSE), None, 0.0, 1.0);
        assert!(run(posed(Some(POSE)), Some(2.5), still).pose_loop_begun);
    }

    /// `SetStageLocalOrientation` (0x007CF6B0): the world turn is stage x local, the stage the first operand of
    /// `Quaternion::Multiply` (0x004CB640, CALL 0x007CF6D2); an orientation track's local turn is origin x curves.
    #[test]
    fn set_stage_local_orientation_world_is_stage_times_local() {
        let mut a = actor(1, Vec::new());
        a.origin_orientation = Quat::from_yaw_pitch_roll(20.0, 0.0, 0.0);
        let stage = (Vec3::new(4.0, 2.0, 0.0), Quat::from_yaw_pitch_roll(45.0, 10.0, 0.0));
        let turn = track_orientation(&a, Vec3::new(30.0, 15.0, 5.0), stage);
        let local = a.origin_orientation * crate::conversation::cutscene::euler(30.0, 15.0, 5.0);
        assert!(same_turn(turn, stage.1 * local), "{turn:?}");
    }

    /// `ActionRotate::Update` (0x007D3460): the origin is the left operand of its `Quaternion::Multiply` (0x004CB640, CALL
    /// 0x007D34D9, +0xF0 pushed first): origin x curves' turn, not curves' turn x origin.
    #[test]
    fn action_rotate_update_0x007d3460_turns_the_curves_by_the_origin_on_the_left() {
        let mut a = actor(1, Vec::new());
        a.origin_orientation = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let ypr = crate::conversation::cutscene::euler(0.0, 90.0, 0.0);
        let turn = track_orientation(&a, Vec3::new(0.0, 90.0, 0.0), (Vec3::ZERO, Quat::IDENTITY));
        assert!(same_turn(turn, a.origin_orientation * ypr), "{turn:?}");
        assert!(!same_turn(turn, ypr * a.origin_orientation), "{turn:?}");
    }

    /// One Rotate action's update at the cut's 1 over a [`Curves`] host (curve c reads 100 c + 1), from `before`.
    fn rotate_from(before: ActorState) -> ActorState {
        update_from(ActionKind::Rotate, before)
    }

    /// One action of `kind`'s update at the cut's 1 over a [`Curves`] host (curve c reads 100 c + 1), from `before`.
    fn update_from(kind: ActionKind, before: ActorState) -> ActorState {
        let actors = [actor(7, vec![action(kind, 10, 0.0, 4.0)])];
        let ctx = Ctx {
            actors: &actors,
            stage: (Vec3::ZERO, Quat::IDENTITY),
            henchman: None,
            auto_lift: 0.0,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid: None,
            light_occlusion: false,
            has_look_at: &[false],
            mapped: &[false],
            transition_clip: &[None],
            bound_at: &[None],
            host: &Curves,
        };
        let (mut state, mut player) = (before, PlayerState::default());
        update_action(&ctx, 0, 0, 1.0, &mut state, &mut player);
        state
    }

    /// 0x007D3470..0x007D34C4: curve 0 is the yaw, curve 1 the pitch, curve 2 the roll (`FromYawPitchRoll` 0x004EE200),
    /// each read at the cut's time; the turn is set absolutely, whatever the actor's was.
    #[test]
    fn action_rotate_update_0x007d3460_sets_the_turn_from_yaw_pitch_roll_curves() {
        let state = rotate_from(ActorState {
            orientation: Some(Quat::from_rotation_x(1.0)),
            ..ActorState::default()
        });
        let turn = state.orientation.expect("the rotate sets a turn");
        assert!(
            same_turn(turn, crate::conversation::cutscene::euler(1.0, 101.0, 201.0)),
            "{turn:?}"
        );
        assert!(
            !same_turn(turn, crate::conversation::cutscene::euler(201.0, 101.0, 1.0)),
            "{turn:?}"
        );
    }

    /// 0x007D34E5: only `SetStageLocalOrientation` is called, so the actor's place is left as it stood.
    #[test]
    fn action_rotate_update_0x007d3460_leaves_the_place() {
        let place = Vec3::new(3.0, 4.0, 5.0);
        let state = rotate_from(ActorState {
            position: Some(place),
            ..ActorState::default()
        });
        assert_eq!(state.position, Some(place));
        assert_eq!(rotate_from(ActorState::default()).position, None);
    }

    /// `ActionCameraFOV::Update` (0x007D3500): `FSTP [EAX+0x64]` (0x007D3515) stores curve 0 as the field of view over
    /// whatever it was, with no blend: an actor at 90 is at curve 0's 1 after the update.
    #[test]
    fn action_camera_fov_update_0x007d3500_replaces_the_field_of_view() {
        let state = update_from(
            ActionKind::CameraFov,
            ActorState {
                fov: Some(90.0),
                ..ActorState::default()
            },
        );
        assert_eq!(state.fov, Some(1.0));
    }

    /// 0x007D3500: the field of view is the one store; the place and turn are left as they stood.
    #[test]
    fn action_camera_fov_update_0x007d3500_leaves_the_place_and_turn() {
        let place = Vec3::new(3.0, 4.0, 5.0);
        let turn = Quat::from_rotation_z(0.5);
        let state = update_from(
            ActionKind::CameraFov,
            ActorState {
                position: Some(place),
                orientation: Some(turn),
                ..ActorState::default()
            },
        );
        assert_eq!((state.position, state.orientation), (Some(place), Some(turn)));
        let fresh = update_from(ActionKind::CameraFov, ActorState::default());
        assert_eq!((fresh.position, fresh.orientation), (None, None));
    }

    /// The stage is the left operand: stage x local, not local x stage.
    #[test]
    fn set_stage_local_orientation_stage_is_left_operand() {
        let stage_turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let local = crate::conversation::cutscene::euler(0.0, 90.0, 0.0);
        let stage = (Vec3::ZERO, stage_turn);
        let turn = track_orientation(&actor(1, Vec::new()), Vec3::new(0.0, 90.0, 0.0), stage);
        assert!(same_turn(turn, stage_turn * local), "{turn:?}");
        assert!(!same_turn(turn, local * stage_turn), "{turn:?}");
    }

    /// An unturned stage leaves the local turn as it is; a local identity stands turned as the stage (a jump with no
    /// stage file).
    #[test]
    fn set_stage_local_orientation_identity_either_side() {
        let local = crate::conversation::cutscene::euler(30.0, 15.0, 5.0);
        let turn = track_orientation(
            &actor(1, Vec::new()),
            Vec3::new(30.0, 15.0, 5.0),
            (Vec3::ZERO, Quat::IDENTITY),
        );
        assert!(same_turn(turn, local), "{turn:?}");
        let q = Quat::from_yaw_pitch_roll(60.0, 0.0, 0.0);
        let (_, jumped) = jump_to_place_pose(false, |_| None, "a", "", Vec3::ZERO, q, |p| p);
        assert_eq!(jumped, q);
    }

    /// Set then read back by `GetStageLocalOrientation` (0x007CF6F0, conj(stage) x world): the local turn again.
    #[test]
    fn set_stage_local_orientation_round_trips_through_get() {
        let stage = (Vec3::ZERO, Quat::from_yaw_pitch_roll(70.0, -20.0, 10.0));
        let angles = Vec3::new(30.0, 15.0, 5.0);
        let turn = track_orientation(&actor(1, Vec::new()), angles, stage);
        let back = crate::conversation::cutscene::actor::get_stage_local_orientation(turn, stage.1);
        assert!(
            same_turn(back, crate::conversation::cutscene::euler(angles.x, angles.y, angles.z)),
            "{back:?}"
        );
    }

    /// `ActionOrientationFollowsCurve::Update` (0x007CFD60): the stage's turn times the yaw of the stored velocity's heading.
    #[test]
    fn orientation_follows_curve_is_stage_times_heading() {
        let stage = (Vec3::ZERO, Quat::from_yaw_pitch_roll(25.0, 0.0, 0.0));
        let velocity = Vec3::new(-1.0, 1.0, 0.0);
        let heading = crate::conversation::cutscene::heading_degrees(velocity.xy());
        let turn = heading_turn(velocity, stage);
        assert!(
            same_turn(turn, stage.1 * crate::conversation::cutscene::euler(heading, 0.0, 0.0)),
            "{turn:?}"
        );
        // Along +y the heading is 0: the turn is the stage's own.
        assert!(same_turn(heading_turn(Vec3::new(0.0, 2.0, 0.0), stage), stage.1));
    }

    /// A host whose curve 0 reads `weight` everywhere and whose clip travel is `position` and `orientation` at any time.
    struct Travel {
        weight: f32,
        position: Vec3,
        orientation: Quat,
    }

    impl Host for Travel {
        fn value(&self, _: usize, _: usize, _: usize, _: f32) -> f32 {
            self.weight
        }
        fn travel_at(&self, _: usize, _: usize, _: f32) -> (Option<Vec3>, Option<Quat>) {
            (Some(self.position), Some(self.orientation))
        }
        fn travel_last_keys(&self, _: usize, _: usize) -> (Option<Vec3>, Option<Quat>) {
            (Some(self.position), Some(self.orientation))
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
        fn stage_camera(&self, _: usize, _: usize) -> Option<JumpPose> {
            None
        }
        fn clip_is_overlay(&self, _: usize, _: usize) -> bool {
            false
        }
    }

    /// A live BlendGad clip's update (`ApplyGadStep` 0x007D92E0 -> `AddBlendGad` 0x007D8180) at the cut's time 1 of a
    /// clip from 0 to 2, over `host`, on a stage at the origin turned by `stage`, on `state`.
    fn blend_step(host: &Travel, stage: Quat, state: &mut ActorState) {
        let actors = [actor(7, vec![gad_clip(0.0, 2.0, true, true, false)])];
        with_ctx(&actors, host, (Vec3::ZERO, stage), None, |ctx| {
            gad_update(ctx, 0, 0, 1.0, state)
        });
    }

    /// `ApplyBlendGads` 0x007D8240 reads the model's place and turn (`GetStageLocalPosition` CALL 0x007D842A,
    /// `GetStageLocalOrientation` CALL 0x007D8456) and sets both (`SetStagePlace` 0x007D8448, `SetStageLocalOrientation`
    /// 0x007D8474): an actor no track has placed moves from where it was bound; a list below the minimum leaves it unset.
    #[test]
    fn apply_blend_gads_0x007d8240_starts_from_where_the_actor_stands() {
        let host = Travel {
            weight: 0.0,
            position: Vec3::ZERO,
            orientation: Quat::IDENTITY,
        };
        let actors = [actor(7, vec![])];
        let bound = (Vec3::new(4.0, 5.0, 6.0), Quat::from_rotation_z(0.3));
        let q = Quat::from_rotation_x(0.5);
        let mut state = ActorState {
            blend: vec![(1.0, Vec3::new(1.0, 0.0, 0.0), q)],
            ..Default::default()
        };
        with_ctx(&actors, &host, (Vec3::ZERO, Quat::IDENTITY), Some(bound), |ctx| {
            cross_twenty(ctx, 0, &mut state)
        });
        assert!(
            state.position.is_some_and(|p| near(p, Vec3::new(5.0, 5.0, 6.0))),
            "{:?}",
            state.position
        );
        assert!(
            state.orientation.is_some_and(|o| same_turn(o, q * bound.1)),
            "{:?}",
            state.orientation
        );
        assert!(state.blend.is_empty());
        let mut state = ActorState {
            blend: vec![(0.0, Vec3::new(1.0, 0.0, 0.0), q)],
            ..Default::default()
        };
        with_ctx(&actors, &host, (Vec3::ZERO, Quat::IDENTITY), Some(bound), |ctx| {
            cross_twenty(ctx, 0, &mut state)
        });
        assert_eq!(state.position, None);
        assert_eq!(state.orientation, None);
        assert!(state.blend.is_empty());
    }

    /// `PUSH 0x0` at 0x007D8437 and 0x007D844D (storeBase 0): nothing sets the pose afresh, so a second crossing's list
    /// moves the actor on from where the first left it, and no action's applied travel is recorded.
    #[test]
    fn apply_blend_gads_0x007d8240_adds_on_from_the_last_crossing() {
        let host = Travel {
            weight: 0.0,
            position: Vec3::ZERO,
            orientation: Quat::IDENTITY,
        };
        let actors = [actor(7, vec![])];
        let bound = (Vec3::new(4.0, 5.0, 6.0), Quat::IDENTITY);
        let q = Quat::from_rotation_z(0.25);
        let mut state = ActorState::default();
        for _ in 0..2 {
            state.blend = vec![(1.0, Vec3::new(1.0, 0.0, 0.0), q)];
            with_ctx(&actors, &host, (Vec3::ZERO, Quat::IDENTITY), Some(bound), |ctx| {
                cross_twenty(ctx, 0, &mut state)
            });
        }
        assert!(
            state.position.is_some_and(|p| near(p, Vec3::new(6.0, 5.0, 6.0))),
            "{:?}",
            state.position
        );
        assert!(
            state
                .orientation
                .is_some_and(|o| same_turn(o, Quat::from_rotation_z(0.5))),
            "{:?}",
            state.orientation
        );
        assert!(state.applied.is_empty());
    }

    /// `f` over a context of the one actor in `actors`, over `host`, on the stage `stage`, the actor bound standing at
    /// `bound` (none for an unbound one).
    fn with_ctx(
        actors: &[Actor],
        host: &dyn Host,
        stage: (Vec3, Quat),
        bound: Option<(Vec3, Quat)>,
        f: impl FnOnce(&Ctx),
    ) {
        let bound_at = [bound];
        let ctx = Ctx {
            actors,
            stage,
            henchman: None,
            auto_lift: 0.0,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid: None,
            light_occlusion: false,
            has_look_at: &[false],
            mapped: &[false],
            transition_clip: &[None],
            bound_at: &bound_at,
            host,
        };
        f(&ctx);
    }

    /// What a crossing's context holds besides its actors: the stage, each actor's bound pose and look-at, a line's cut
    /// with its incoming offset, and the seek.
    struct Between<'a> {
        stage: (Vec3, Quat),
        bound: &'a [Option<(Vec3, Quat)>],
        has_look_at: &'a [bool],
        conversation: bool,
        incoming: Vec3,
        seeking: bool,
    }

    /// An unturned stage, its `n` actors unbound with no look-at, outside a conversation, not seeking.
    fn between(n: usize) -> Between<'static> {
        static NONE: [Option<(Vec3, Quat)>; 4] = [None; 4];
        static BLIND: [bool; 4] = [false; 4];
        Between {
            stage: UNTURNED,
            bound: &NONE[..n],
            has_look_at: &BLIND[..n],
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
        }
    }

    /// `UpdateBetweenCategories` (0x007D8610) of actor 0 of `actors` from `from` to `to` at `t`, over `host`, in `scene`,
    /// with every actor's place as the step has it in `positions`, on the actor's and the player's state.
    fn cross_between(
        actors: &[Actor],
        host: &dyn Host,
        scene: &Between,
        from_to: (i32, i32),
        t: f32,
        positions: &[Option<Vec3>],
        (state, player): (&mut ActorState, &mut PlayerState),
    ) {
        let n = actors.len();
        let ctx = Ctx {
            actors,
            stage: scene.stage,
            henchman: None,
            auto_lift: 0.0,
            conversation: scene.conversation,
            incoming: scene.incoming,
            seeking: scene.seeking,
            fps: 30.0,
            grid: None,
            light_occlusion: false,
            has_look_at: scene.has_look_at,
            mapped: &vec![false; n],
            transition_clip: &vec![None; n],
            bound_at: scene.bound,
            host,
        };
        update_between_categories(&ctx, 0, from_to, t, positions, state, player);
    }

    /// A host with no travel and no curves.
    fn still() -> Travel {
        Travel {
            weight: 0.0,
            position: Vec3::ZERO,
            orientation: Quat::IDENTITY,
        }
    }

    /// An actor placed at the origin, unturned, with one direct extended entry that moves it by +x.
    fn with_direct_entry() -> ActorState {
        ActorState {
            extended: vec![crate::conversation::cutscene::actor_gads::Extended {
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
        let host = still();
        for (from_to, moved) in [((20, 21), true), ((-1, 30), true), ((10, 20), false), ((21, 30), false)] {
            let mut state = with_direct_entry();
            let mut player = PlayerState::default();
            cross_between(
                &actors,
                &host,
                &between(1),
                from_to,
                1.0,
                &[None],
                (&mut state, &mut player),
            );
            let at = if moved { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::ZERO };
            assert_eq!(state.position, Some(at), "{from_to:?}");
        }
    }

    /// `CMP EDI,0x32` / `JGE` at 0x007D8724 and `CMP [EBP+0xC],0x32` / `JL` at 0x007D872D: the offset is made only going
    /// from under 50 to 50 or over; from under 20 to over 50 both crossings are made.
    #[test]
    fn update_between_categories_0x007d8610_crosses_the_offset_from_under_50_to_50_or_over() {
        let actors = [actor(7, vec![])];
        let host = still();
        let scene = Between {
            conversation: true,
            incoming: Vec3::new(30.0, 0.0, 0.0),
            ..between(1)
        };
        for (from_to, offset) in [((49, 50), true), ((10, 60), true), ((50, 60), false), ((10, 49), false)] {
            let mut state = placed(Vec3::ZERO, Quat::IDENTITY);
            let mut player = camera_player();
            cross_between(&actors, &host, &scene, from_to, 0.0, &[None], (&mut state, &mut player));
            let expected = if offset {
                Vec3::new(30.0, 0.0, 0.0)
            } else {
                Vec3::new(9.0, 9.0, 9.0)
            };
            assert_eq!(player.offset, expected, "{from_to:?}");
        }
        let mut state = with_direct_entry();
        let mut player = camera_player();
        cross_between(
            &actors,
            &host,
            &scene,
            (10, 60),
            0.0,
            &[None],
            (&mut state, &mut player),
        );
        assert_eq!(state.position, Some(Vec3::new(1.0, 0.0, 0.0)), "the gads' crossing too");
        assert_eq!(player.offset, Vec3::new(30.0, 0.0, 0.0));
    }

    /// `ApplyExtendedGads` (CALL 0x007D8642) before `ApplyBlendGads` (CALL 0x007D8649): a direct entry turns the actor
    /// first and the blend turns it from there, so the turn is the blend's times the entry's.
    #[test]
    fn update_between_categories_0x007d8610_applies_the_extended_gads_before_the_blends() {
        let actors = [actor(7, vec![])];
        let host = still();
        let entry = Quat::from_rotation_x(0.5);
        let blended = Quat::from_rotation_z(0.5);
        let mut state = ActorState {
            extended: vec![crate::conversation::cutscene::actor_gads::Extended {
                position: Vec3::ZERO,
                orientation: entry,
                weight: None,
                future: false,
            }],
            blend: vec![(1.0, Vec3::ZERO, blended)],
            ..placed(Vec3::ZERO, Quat::IDENTITY)
        };
        let mut player = PlayerState::default();
        cross_between(
            &actors,
            &host,
            &between(1),
            (20, 21),
            1.0,
            &[None],
            (&mut state, &mut player),
        );
        let turn = state.orientation.expect("turned");
        assert!(same_turn(turn, blended * entry), "{turn:?}");
        assert!(!same_turn(turn, entry * blended), "{turn:?}");
        assert!(state.blend.is_empty());
    }

    /// `ResetClipGads` (CALL 0x007D8650, each clip record's `ResetAppliedGad` 0x007CD360): after the crossing of 20 a clip
    /// that stops covering the time takes nothing back when `RemoveAnimationsNotCovering` drops it; before it, the undo
    /// takes its travel back.
    #[test]
    fn update_between_categories_0x007d8610_resets_every_clip_records_applied_travel() {
        let actors = [actor(7, vec![gad_clip(0.0, 2.0, true, false, false)])];
        let host = still();
        let recorded = || ActorState {
            recorded: vec![0],
            applied: [(0, (Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY))].into_iter().collect(),
            ..placed(Vec3::new(5.0, 0.0, 0.0), Quat::IDENTITY)
        };
        let mut crossed = recorded();
        let mut player = PlayerState::default();
        cross_between(
            &actors,
            &host,
            &between(1),
            (20, 21),
            1.0,
            &[None],
            (&mut crossed, &mut player),
        );
        assert!(crossed.applied.is_empty());
        assert_eq!(crossed.recorded, [0], "the records stay");
        with_ctx(&actors, &host, UNTURNED, None, |ctx| {
            remove_animations_not_covering(ctx, 0, &mut crossed, 3.0)
        });
        assert_eq!(crossed.position, Some(Vec3::new(5.0, 0.0, 0.0)));
        assert!(crossed.recorded.is_empty());
        let mut uncrossed = recorded();
        with_ctx(&actors, &host, UNTURNED, None, |ctx| {
            remove_animations_not_covering(ctx, 0, &mut uncrossed, 3.0)
        });
        assert_eq!(uncrossed.position, Some(Vec3::new(4.0, 0.0, 0.0)));
    }

    /// 0x007D8664..0x007D86B1: an actor with a look-at, no pose and a previous pose, at a time under 1e-4, is reset to
    /// neutral and its offset, skip and realign flags set, with no head tracking; a pose of its own, no previous pose or
    /// a time over the double 1e-4 leave it. The float nearest 1e-4 is under the double (`FCOMP double ptr` at
    /// 0x007D867C), so it still resets.
    #[test]
    fn update_between_categories_0x007d8610_resets_to_neutral_from_a_previous_pose_at_the_start() {
        let actors = [actor(7, vec![])];
        let host = still();
        let scene = Between {
            has_look_at: &[true],
            ..between(1)
        };
        let posed = |pose, previous| {
            let mut state = ActorState::default();
            state.pose.pose = pose;
            state.pose.previous = previous;
            state
        };
        let mut state = posed(None, Some(3));
        let mut player = PlayerState::default();
        cross_between(
            &actors,
            &host,
            &scene,
            (20, 21),
            0.0,
            &[None],
            (&mut state, &mut player),
        );
        assert!(state.reset_to_neutral_due);
        assert!(state.realign.offset && state.realign.skip_test && state.realign.start);
        assert!(!state.realign_due, "no head tracking: no realign");
        let under = crate::conversation::cutscene::actor_realign::SEEK_NEAR as f32;
        assert!(f64::from(under) < crate::conversation::cutscene::actor_realign::SEEK_NEAR);
        let mut state = posed(None, Some(3));
        cross_between(
            &actors,
            &host,
            &scene,
            (20, 21),
            under,
            &[None],
            (&mut state, &mut player),
        );
        assert!(state.reset_to_neutral_due, "the float 1e-4 is under the double");
        let over = 1.0001e-4;
        for (pose, previous, t) in [(Some(3), Some(3), 0.0), (None, None, 0.0), (None, Some(3), over)] {
            let mut state = posed(pose, previous);
            cross_between(&actors, &host, &scene, (20, 21), t, &[None], (&mut state, &mut player));
            assert!(!state.reset_to_neutral_due, "{pose:?} {previous:?} {t}");
            assert_eq!(state.realign, Realign::default(), "{pose:?} {previous:?} {t}");
        }
    }

    /// 0x007D86C2..0x007D86F8: a head-tracking actor with a look-at sets the offset and realign flags at the start, and
    /// the skip too only when the player seeks (state 5).
    #[test]
    fn update_between_categories_0x007d8610_head_tracking_sets_the_start_flags_and_the_seeks_skip() {
        let actors = [actor(7, vec![action(ActionKind::Headtracking, 30, 1.0, 5.0)])];
        let host = still();
        for seeking in [false, true] {
            let scene = Between {
                has_look_at: &[true],
                seeking,
                ..between(1)
            };
            let mut state = ActorState::default();
            let mut player = PlayerState::default();
            cross_between(
                &actors,
                &host,
                &scene,
                (20, 21),
                0.0,
                &[None],
                (&mut state, &mut player),
            );
            assert!(state.realign.offset && state.realign.start, "seeking {seeking}");
            assert_eq!(state.realign.skip_test, seeking);
            assert!(state.realign_due);
        }
    }

    /// `HasRealignContAt` (0x007D8707, the store at 0x007D8710): a live RealignCont head tracking sets the offset at any
    /// time, the start flag not; without it a later time sets neither.
    #[test]
    fn update_between_categories_0x007d8610_a_live_realign_cont_sets_the_offset() {
        let host = still();
        let scene = Between {
            has_look_at: &[true],
            ..between(1)
        };
        for cont in [true, false] {
            let mut tracking = action(ActionKind::Headtracking, 30, 1.0, 5.0);
            tracking.realign_continue = cont;
            let actors = [actor(7, vec![tracking])];
            let mut state = ActorState::default();
            let mut player = PlayerState::default();
            cross_between(
                &actors,
                &host,
                &scene,
                (20, 21),
                2.0,
                &[None],
                (&mut state, &mut player),
            );
            assert_eq!(state.realign.offset, cont);
            assert!(!state.realign.start);
        }
    }

    /// The CALL to `RealignOrientation` at 0x007D871F is made for every head-tracking actor with a look-at, at any time;
    /// an actor with no look-at (`GetLookAt` null, JZ 0x007D865E) gets none of the look-at part.
    #[test]
    fn update_between_categories_0x007d8610_realigns_any_head_tracking_actor_with_a_look_at() {
        let actors = [actor(7, vec![action(ActionKind::Headtracking, 30, 1.0, 5.0)])];
        let host = still();
        let mut state = ActorState::default();
        let mut player = PlayerState::default();
        let looking = Between {
            has_look_at: &[true],
            ..between(1)
        };
        cross_between(
            &actors,
            &host,
            &looking,
            (20, 21),
            9.0,
            &[None],
            (&mut state, &mut player),
        );
        assert!(state.realign_due);
        let mut blind = ActorState::default();
        blind.pose.previous = Some(3);
        cross_between(
            &actors,
            &host,
            &between(1),
            (20, 21),
            0.0,
            &[None],
            (&mut blind, &mut player),
        );
        assert!(!blind.realign_due && !blind.reset_to_neutral_due);
        assert_eq!(blind.realign, Realign::default());
    }

    /// 0x007D876F..0x007D8811: an actor with a camera target is turned toward it in the stage's frame, the yaw and pitch
    /// of the way from its stage-local place to the target's, the roll of its own stage-local turn.
    #[test]
    fn update_between_categories_0x007d8610_turns_an_actor_to_its_camera_target() {
        let aiming = Actor {
            camera_target: Some(8),
            ..actor(7, vec![])
        };
        let actors = [aiming, actor(8, vec![])];
        let host = still();
        let stage = (Vec3::new(10.0, 0.0, 0.0), Quat::from_rotation_z(0.7));
        let scene = Between { stage, ..between(2) };
        let own = Vec3::new(11.0, 2.0, 0.0);
        let target = Vec3::new(13.0, 5.0, 4.0);
        let rolled = stage.1 * crate::conversation::cutscene::euler(0.0, 0.0, 20.0);
        let mut state = placed(own, rolled);
        let mut player = PlayerState::default();
        cross_between(
            &actors,
            &host,
            &scene,
            (49, 50),
            1.0,
            &[Some(own), Some(target)],
            (&mut state, &mut player),
        );
        let local = |p: Vec3| crate::conversation::cutscene::actor::get_stage_local_position(p, stage.0, stage.1);
        let expected = stage.1
            * crate::conversation::cutscene::actor::camera_target_turn(
                local(own),
                local(target),
                crate::conversation::cutscene::actor::get_stage_local_orientation(rolled, stage.1),
            );
        let turn = state.orientation.expect("turned");
        assert!(same_turn(turn, expected), "{turn:?} {expected:?}");
        let local_turn = crate::conversation::cutscene::actor::get_stage_local_orientation(turn, stage.1);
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
        let host = still();
        let bound = [Some((Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY)), None];
        let scene = Between {
            bound: &bound,
            ..between(2)
        };
        let mut state = ActorState::default();
        let mut player = PlayerState::default();
        cross_between(
            &actors,
            &host,
            &scene,
            (49, 50),
            1.0,
            &[None, None],
            (&mut state, &mut player),
        );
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
        let mut state = ActorState::default();
        cross_between(
            &actors,
            &host,
            &scene,
            (49, 50),
            1.0,
            &[None, None],
            (&mut state, &mut player),
        );
        let forward = state.orientation.expect("aimed").rotate(Vec3::new(0.0, 1.0, 0.0));
        assert!(forward.x < -0.9999, "toward -x: {forward:?}");
    }

    /// `FindActorById` null (JZ 0x007D8769) and no target (+0x80 -1, JZ 0x007D8740) leave the turn as it is.
    #[test]
    fn update_between_categories_0x007d8610_a_missing_camera_target_leaves_the_turn() {
        let host = still();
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
            cross_between(
                &actors,
                &host,
                &between(2),
                (49, 50),
                1.0,
                &[Some(Vec3::ZERO), Some(Vec3::new(5.0, 0.0, 0.0))],
                (&mut state, &mut player),
            );
            assert_eq!(state.orientation, Some(q), "{target:?}");
        }
    }

    /// 0x007D8836..0x007D8904: the line cut's camera actor resets the conversation's offset, then, while t <= 3, turns
    /// stage-locally by the incoming offset faded by 1 - t/3 (the local turn first) and adds that offset; at 3 the fade is
    /// whole and the offset zero.
    #[test]
    fn update_between_categories_0x007d8610_fades_the_conversation_offset_onto_the_camera() {
        let actors = [actor(7, vec![])];
        let host = still();
        let stage = (Vec3::ZERO, Quat::from_rotation_x(0.6));
        let scene = Between {
            stage,
            conversation: true,
            incoming: Vec3::new(30.0, 10.0, 0.0),
            ..between(1)
        };
        let own = stage.1 * Quat::from_rotation_z(0.3);
        let mut state = placed(Vec3::ZERO, own);
        let mut player = camera_player();
        let half = crate::conversation::cutscene::OFFSET_FADE / 2.0;
        cross_between(
            &actors,
            &host,
            &scene,
            (49, 50),
            half,
            &[None],
            (&mut state, &mut player),
        );
        assert!(near(player.offset, Vec3::new(15.0, 5.0, 0.0)), "{:?}", player.offset);
        let expected = stage.1 * (Quat::from_rotation_z(0.3) * crate::conversation::cutscene::euler(15.0, 5.0, 0.0));
        let turn = state.orientation.expect("turned");
        assert!(same_turn(turn, expected), "{turn:?} {expected:?}");
        let mut state = placed(Vec3::ZERO, own);
        let mut player = camera_player();
        cross_between(
            &actors,
            &host,
            &scene,
            (49, 50),
            crate::conversation::cutscene::OFFSET_FADE,
            &[None],
            (&mut state, &mut player),
        );
        assert_eq!(player.offset, Vec3::ZERO);
        assert!(same_turn(state.orientation.expect("kept"), own));
        // An actor no action has turned yet is turned from where it was bound.
        let bound = [Some((Vec3::ZERO, own))];
        let unplaced = Between { bound: &bound, ..scene };
        let mut state = ActorState::default();
        let mut player = camera_player();
        cross_between(
            &actors,
            &host,
            &unplaced,
            (49, 50),
            half,
            &[None],
            (&mut state, &mut player),
        );
        let turn = state.orientation.expect("turned from the bound pose");
        assert!(same_turn(turn, expected), "{turn:?}");
    }

    /// JP 0x007D8862 to 0x007D8914: past 3 s, or at a NaN time, the offset is left at zero and the turn untouched.
    #[test]
    fn update_between_categories_0x007d8610_past_the_fade_zeroes_the_offset_alone() {
        let actors = [actor(7, vec![])];
        let host = still();
        let scene = Between {
            conversation: true,
            incoming: Vec3::new(30.0, 10.0, 0.0),
            ..between(1)
        };
        let q = Quat::from_rotation_z(0.3);
        for t in [crate::conversation::cutscene::OFFSET_FADE + 0.01, f32::NAN] {
            let mut state = placed(Vec3::ZERO, q);
            let mut player = camera_player();
            cross_between(&actors, &host, &scene, (49, 50), t, &[None], (&mut state, &mut player));
            assert_eq!(player.offset, Vec3::ZERO, "{t}");
            assert_eq!(state.orientation, Some(q), "{t}");
        }
    }

    /// JNZ 0x007D8822 and JZ 0x007D8830: an actor that is not the active camera, or a cut with no conversation, leaves the
    /// conversation's offset and the actor's turn.
    #[test]
    fn update_between_categories_0x007d8610_only_the_line_cuts_camera_touches_the_offset() {
        let actors = [actor(7, vec![])];
        let host = still();
        let talking = Between {
            conversation: true,
            incoming: Vec3::new(30.0, 0.0, 0.0),
            ..between(1)
        };
        let silent = Between {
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
            cross_between(&actors, &host, scene, (49, 50), 0.0, &[None], (&mut state, &mut player));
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
        let host = still();
        let scene = Between {
            conversation: true,
            incoming: Vec3::new(30.0, 0.0, 0.0),
            ..between(2)
        };
        let mut state = placed(Vec3::ZERO, Quat::IDENTITY);
        let mut player = camera_player();
        let target = Vec3::new(-4.0, 0.0, 0.0);
        cross_between(
            &actors,
            &host,
            &scene,
            (49, 50),
            0.0,
            &[Some(Vec3::ZERO), Some(target)],
            (&mut state, &mut player),
        );
        let aimed = crate::conversation::cutscene::actor::camera_target_turn(Vec3::ZERO, target, Quat::IDENTITY);
        let expected = aimed * crate::conversation::cutscene::euler(30.0, 0.0, 0.0);
        let turn = state.orientation.expect("turned");
        assert!(same_turn(turn, expected), "{turn:?} {expected:?}");
    }

    /// `Actor::Advance` (0x007DA1E0) of actor 0 of `actors` at `t` over `host`, on an unturned stage with no look-ats,
    /// `play_all` the step's flag.
    fn advance_at(actors: &[Actor], host: &dyn Host, t: f32, play_all: bool, state: &mut ActorState) {
        let n = actors.len();
        let scene = between(n);
        let ctx = Ctx {
            actors,
            stage: scene.stage,
            henchman: None,
            auto_lift: 0.0,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: !play_all,
            fps: 30.0,
            grid: None,
            light_occlusion: false,
            has_look_at: scene.has_look_at,
            mapped: &vec![false; n],
            transition_clip: &vec![None; n],
            bound_at: scene.bound,
            host,
        };
        advance(&ctx, 0, t, play_all, &vec![None; n], state, &mut PlayerState::default());
    }

    /// A host whose every curve reads `value`, with no travel.
    fn curves_at(value: f32) -> Travel {
        Travel {
            weight: value,
            ..still()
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
        advance_at(&actors, &still(), 1.0, true, &mut state);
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
        advance_at(&actors, &still(), 1.0, true, &mut state);
        assert_eq!(state.link, None);
    }

    /// The crossing before each action (CALL 0x007DA354, from -1 first) and the last one to 0x7FFFFFFF (CALL 0x007DA4DC):
    /// a direct extended entry crosses 20 before a category-30 track sets the place, which the track then replaces, but
    /// after a category-10 track, which it then moves on; an actor with no actions crosses all the same.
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
        let actors = [actor(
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

    /// A direct step (`ApplyGadStep` 0x007D92E0, no BlendGad) at the cut's time 1 of a clip from 0 to 2 of the actor
    /// `who`, over `host`, on the stage `stage`, the actor bound standing at `bound`.
    fn direct_step(
        who: &Actor,
        host: &Travel,
        stage: (Vec3, Quat),
        bound: Option<(Vec3, Quat)>,
        state: &mut ActorState,
    ) {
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
    /// record and the direct move both carry the turned delta (here by an extended GAD applied directly, a quarter about z).
    #[test]
    fn apply_gad_step_0x007d92e0_turns_the_delta_before_either_branch() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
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
        direct_step(
            &actor(7, Vec::new()),
            &host,
            (Vec3::ZERO, Quat::IDENTITY),
            None,
            &mut direct,
        );
        assert!(
            direct.position.is_some_and(|p| near(p, Vec3::new(0.0, 1.0, 0.0))),
            "{:?}",
            direct.position
        );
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
        let stage = (
            Vec3::new(10.0, 0.0, 0.0),
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
        );
        let host = travel(Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY);
        let mut state = ActorState {
            position: Some(Vec3::new(10.0, 0.0, 0.0)),
            orientation: Some(Quat::IDENTITY),
            ..Default::default()
        };
        direct_step(&actor(7, Vec::new()), &host, stage, None, &mut state);
        // (1, 0, 0) along the stage's x, which is the world's y.
        assert!(
            state.position.is_some_and(|p| near(p, Vec3::new(10.0, 1.0, 0.0))),
            "{:?}",
            state.position
        );
    }

    /// 0x007D93D1..0x007D93E8: without BlendGad the stage-local turn is multiplied by the key, the local turn first, and
    /// set back, so the world turn is the current one times the key on the right, on a turned stage too.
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
        assert!(
            state.position.is_some_and(|p| near(p, Vec3::new(13.0, 0.0, 0.0))),
            "{:?}",
            state.position
        );
        assert!(
            state.orientation.is_some_and(|o| same_turn(o, key)),
            "{:?}",
            state.orientation
        );

        let bound_turn = Quat::from_rotation_x(0.4);
        let mut state = ActorState::default();
        direct_step(
            &figure,
            &host,
            stage,
            Some((Vec3::new(5.0, 5.0, 0.0), bound_turn)),
            &mut state,
        );
        assert!(
            state.position.is_some_and(|p| near(p, Vec3::new(6.0, 5.0, 0.0))),
            "{:?}",
            state.position
        );
        assert!(
            state.orientation.is_some_and(|o| same_turn(o, bound_turn * key)),
            "{:?}",
            state.orientation
        );
    }

    /// `PUSH 0x0` at 0x007D93AB and 0x007D93C5 (storeBase 0): nothing resets the pose first, so each direct step adds on
    /// what the actor has, and over no track the place climbs by the key at every update.
    #[test]
    fn apply_gad_step_0x007d92e0_steps_accumulate_over_no_track() {
        let host = travel(Vec3::new(1.0, 0.0, 0.0), Quat::from_rotation_z(0.25));
        let mut state = ActorState {
            position: Some(Vec3::ZERO),
            orientation: Some(Quat::IDENTITY),
            ..Default::default()
        };
        for _ in 0..3 {
            direct_step(
                &actor(7, Vec::new()),
                &host,
                (Vec3::ZERO, Quat::IDENTITY),
                None,
                &mut state,
            );
        }
        assert!(
            state.position.is_some_and(|p| near(p, Vec3::new(3.0, 0.0, 0.0))),
            "{:?}",
            state.position
        );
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
        with_ctx(&actors, &host, (Vec3::ZERO, Quat::IDENTITY), None, |ctx| {
            gad_update(ctx, 0, 0, 1.0, &mut state);
            let (moved, turn) = state.applied[&0];
            assert!(near(moved, Vec3::new(1.0, 2.0, 0.0)), "{moved:?}");
            assert!(same_turn(turn, key), "{turn:?}");
            // At its stop the clip no longer covers the time: the step is taken back.
            remove_animations_not_covering(ctx, 0, &mut state, 2.0);
        });
        assert!(state.position.is_some_and(|p| near(p, start)), "{:?}", state.position);
        assert!(
            state.orientation.is_some_and(|o| same_turn(o, Quat::IDENTITY)),
            "{:?}",
            state.orientation
        );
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
        direct_step(
            &actor(7, Vec::new()),
            &host,
            (Vec3::ZERO, Quat::IDENTITY),
            None,
            &mut direct,
        );
        let turn = direct.orientation.unwrap_or(Quat::IDENTITY).to_array();
        assert!((turn[3] - 2.0).abs() < 1e-5, "{turn:?}");
        assert_eq!(direct.applied[&0].1, key);
        let mut blended = ActorState::default();
        blend_step(&host, Quat::IDENTITY, &mut blended);
        assert_eq!(blended.blend[0].2, key);
    }

    /// A host whose clip travel at a time is that time along x and that angle about z; curve 0 reads 100.
    struct Clock;

    impl Host for Clock {
        fn value(&self, _: usize, _: usize, _: usize, _: f32) -> f32 {
            100.0
        }
        fn travel_at(&self, _: usize, _: usize, time: f32) -> (Option<Vec3>, Option<Quat>) {
            (Some(Vec3::new(time, 0.0, 0.0)), Some(Quat::from_rotation_z(time)))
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
        fn stage_camera(&self, _: usize, _: usize) -> Option<JumpPose> {
            None
        }
        fn clip_is_overlay(&self, _: usize, _: usize) -> bool {
            false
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
            with_ctx(&actors, &Clock, (Vec3::ZERO, Quat::IDENTITY), None, |ctx| {
                gad_update(ctx, 0, 0, time, &mut state)
            });
            assert!(
                state.position.is_some_and(|p| near(p, Vec3::new(time, 0.0, 0.0))),
                "{:?}",
                state.position
            );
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

    impl Host for Ending {
        fn value(&self, _: usize, _: usize, _: usize, _: f32) -> f32 {
            self.weight
        }
        fn travel_at(&self, _: usize, _: usize, _: f32) -> (Option<Vec3>, Option<Quat>) {
            (Some(self.live.0), Some(self.live.1))
        }
        fn travel_last_keys(&self, _: usize, _: usize) -> (Option<Vec3>, Option<Quat>) {
            (Some(self.last.0), Some(self.last.1))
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
        fn stage_camera(&self, _: usize, _: usize) -> Option<JumpPose> {
            None
        }
        fn clip_is_overlay(&self, _: usize, _: usize) -> bool {
            false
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
        with_ctx(&actors, host, (Vec3::ZERO, Quat::IDENTITY), None, |ctx| {
            gad_update(ctx, 0, 0, t, state)
        });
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
            extended: vec![future_gad(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2))],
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

    /// 0x007D9572..0x007D9580: with BlendGad the entry's weight is the caller's (curve 0 over [`WEIGHT_SCALE`], clamped);
    /// without it the weight is -1 (0x00AE2E00), here none: an entry added directly at the crossing.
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

    /// CALL 0x007D95A7 (`AddExtendedGad` 0x007D81E0): the entry goes on the end of the extended list, after those there,
    /// and the actor's place and turn are left (the entry is applied at the crossing of category 20). The caller makes it
    /// once (+0x84): a later update at the end adds nothing more.
    #[test]
    fn add_extended_gad_at_end_0x007d9450_appends_once_and_leaves_the_pose() {
        let host = ending(Vec3::new(1.0, 0.0, 0.0), Quat::from_rotation_z(0.3));
        let earlier = Extended {
            position: Vec3::new(0.0, 0.0, 5.0),
            orientation: Quat::IDENTITY,
            weight: Some(0.5),
            future: false,
        };
        let place = Vec3::new(4.0, 0.0, 0.0);
        let turn = Quat::from_rotation_x(0.2);
        let mut state = ActorState {
            position: Some(place),
            orientation: Some(turn),
            extended: vec![earlier],
            ..Default::default()
        };
        end_step(&host, false, false, 2.0, &mut state);
        assert_eq!(state.extended.len(), 2);
        assert_eq!(state.extended[0].position, earlier.position);
        assert!(near(state.extended[1].position, Vec3::new(1.0, 0.0, 0.0)));
        assert_eq!(state.position, Some(place));
        assert_eq!(state.orientation, Some(turn));
        assert!(state.blend.is_empty() && state.applied.is_empty(), "no live step");
        end_step(&host, false, false, 2.0, &mut state);
        assert_eq!(state.extended.len(), 2, "made once");
    }

    /// `AddExtendedGad` (0x007D81E0, push_back CALL 0x007D6F50): the record goes on the end of the extended list; the entries
    /// already there stay as they were, in their order.
    #[test]
    fn add_extended_gad_0x007d81e0_appends_after_the_entries_there() {
        let host = ending(Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY);
        let entry = |z: f32, weight: Option<f32>, future: bool| Extended {
            position: Vec3::new(0.0, 0.0, z),
            orientation: Quat::from_rotation_y(z),
            weight,
            future,
        };
        let earlier = [entry(5.0, Some(0.5), false), entry(6.0, Some(0.25), true)];
        let mut state = ActorState {
            extended: earlier.to_vec(),
            ..Default::default()
        };
        end_step(&host, false, false, 2.0, &mut state);
        assert_eq!(state.extended.len(), 3);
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
    }

    /// 0x007D81EB..0x007D8233: the record holds what it is handed, as it is: the weight, the position's three floats, the
    /// orientation's four (not normalised) and the ApplyFutureGads byte, all in the one record.
    #[test]
    fn add_extended_gad_0x007d81e0_stores_the_values_as_given() {
        let stored = Quat::from_xyzw(0.1, 0.2, 0.6, 0.9);
        let host = ending(Vec3::new(1.0, 2.0, 3.0), stored);
        let mut state = ActorState::default();
        end_step(&host, true, true, 2.0, &mut state);
        let record = state.extended[0];
        assert_eq!(record.weight, Some(40.0 / WEIGHT_SCALE));
        assert!(near(record.position, Vec3::new(1.0, 2.0, 3.0)), "{record:?}");
        assert_eq!(record.orientation, stored, "not normalised");
        assert!(record.future);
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
        blend_step(&host, Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), &mut state);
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

    /// `ApplyExtendedGads` 0x007D84A0 calls AddBlendGad for an extended entry with a weight of 0 or more, so it joins the
    /// live clips' records on the list and the crossing (`ApplyBlendGads` 0x007D8240) shares the move by each weight
    /// over their sum, every position turned by the stage there.
    #[test]
    fn add_blend_gad_0x007d8180_an_extended_entry_blends_with_the_live_records() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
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

    /// A host whose stage file has `camera` for every JumpToCamera, counting how often it is asked.
    struct Cameras {
        camera: Option<JumpPose>,
        asked: std::cell::Cell<usize>,
    }

    impl Host for Cameras {
        fn value(&self, _: usize, _: usize, _: usize, _: f32) -> f32 {
            0.0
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
            true
        }
        fn stage_place(&self, _: &str) -> Option<(Vec3, Quat)> {
            None
        }
        fn stage_camera(&self, _: usize, _: usize) -> Option<JumpPose> {
            self.asked.set(self.asked.get() + 1);
            self.camera
        }
        fn clip_is_overlay(&self, _: usize, _: usize) -> bool {
            false
        }
    }

    /// One JumpToCamera's updates at each of `times`, its actor's state carried from one to the next.
    fn jump_to_camera(host: &Cameras, times: &[f32]) -> ActorState {
        let actors = [actor(1, vec![action(ActionKind::JumpToCamera, 0, 0.0, 10.0)])];
        let ctx = Ctx {
            actors: &actors,
            stage: (Vec3::new(5.0, 6.0, 7.0), Quat::from_rotation_z(0.5)),
            henchman: None,
            auto_lift: 0.0,
            conversation: false,
            incoming: Vec3::ZERO,
            seeking: false,
            fps: 30.0,
            grid: None,
            light_occlusion: false,
            has_look_at: &[false],
            mapped: &[false],
            transition_clip: &[None],
            bound_at: &[None],
            host,
        };
        let mut state = ActorState::default();
        let mut player = PlayerState::default();
        for &t in times {
            update_action(&ctx, 0, 0, t, &mut state, &mut player);
        }
        state
    }

    /// 0x007DC450 clears the found byte (+0x46 = 0 at 0x007DC55D): the action has looked for no camera before its first
    /// update, which looks for it, and the later updates apply what that one found without looking again.
    #[test]
    fn action_jump_to_camera_0x007dc450_its_first_update_looks_for_the_camera_once() {
        let camera = JumpPose {
            position: Vec3::new(1.0, 2.0, 3.0),
            orientation: Quat::from_rotation_z(1.0),
            fov: Some(45.0),
        };
        let host = Cameras {
            camera: Some(camera),
            asked: std::cell::Cell::new(0),
        };
        assert!(
            ActorState::default().jumps.is_empty(),
            "no pose found before any update"
        );
        let state = jump_to_camera(&host, &[0.0, 1.0, 2.0]);
        assert_eq!(host.asked.get(), 1, "found by the first update alone");
        assert_eq!(state.position, Some(camera.position));
        assert_eq!(state.orientation, Some(camera.orientation));
        assert_eq!(state.fov, Some(45.0));
    }

    /// 0x007DC450's pose (+0x50..+0x58 zero, +0x60..+0x6C the unit quaternion, +0x70 the 60.0 at 0x00ADEF18) is what an
    /// update that finds no stage camera applies: the world's origin, not the stage's, unturned, with a field of view of 60.
    #[test]
    fn action_jump_to_camera_0x007dc450_a_camera_not_found_keeps_the_constructors_pose() {
        let host = Cameras {
            camera: None,
            asked: std::cell::Cell::new(0),
        };
        let state = jump_to_camera(&host, &[0.0, 1.0]);
        assert_eq!(state.position, Some(Vec3::ZERO));
        assert_eq!(state.orientation, Some(Quat::IDENTITY));
        assert_eq!(state.fov, Some(STAGE_CAMERA_DEFAULT_FOV));
        assert_eq!(STAGE_CAMERA_DEFAULT_FOV, 60.0);
        assert_eq!(host.asked.get(), 1, "a miss is not looked for again");
    }
}
