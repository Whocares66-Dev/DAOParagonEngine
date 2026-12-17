//! The cut's action data, actor and player state, and the host interface.

use std::collections::{HashMap, HashSet};

use crate::ai::pathfinding::grid::WalkGrid;
use crate::math::{Quat, Vec3};
use crate::rendering::lights::subset::CutActorSubset;

use super::super::{actor_gads::Extended, actor_realign::Realign, curve::Vertex, follower_ani_hack::PoseTimer};

/// An action as the step reads it: the fields of the cut's file its `Update` and the crossings use.
#[derive(Clone, Debug, Default)]
pub struct Action {
    pub kind_type: u8,
    pub category: u8,
    pub start: f32,
    pub stop: f32,
    /// Its curves' vertices, for a track's slope ([`super::super::curve::slope_at`]); a curve's value is the host's
    /// ([`Host::value`]).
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

/// An ActionLinkToActor live before its end: the target actor's id, the node (a `weaponparts.gda` row, or a crust
/// hook's id when `crust`; -1 the target's default node), and the offset from the node when the action has UseOffset.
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
pub use paragon_types::CutsceneLight as Light;

/// An actor's state as the step leaves it, carried from step to step.
#[derive(Clone, Debug, Default)]
pub struct ActorState {
    pub position: Option<Vec3>,
    pub orientation: Option<Quat>,
    /// Its base place (`Actor` +0x90): zero from the constructor (0x007DFC60), the world place `SetModelPlace`
    /// (0x007CF450) was last handed with storeBase set (MoveSpline's `SetStagePlace` CALL 0x007D3388,
    /// `ActionJumpToPlace::Update` 0x007DC863, `ActionJumpToCamera::Update` 0x007DF46A, the walkmesh snap's first CALL
    /// 0x007DCDDD). Only the walkmesh snap (0x007DCD81) reads it.
    ///
    /// Left: `ActionLinkToActor::Update` (0x007D3CF0) also stores it (`PUSH 0x1` at 0x007D3F45, `SetModelPlace` CALL
    /// 0x007D3F7F) with the place it reads off the target's node. The step only records the link and the host puts the
    /// model on the node, so the step holds no such place: a walkmesh snap after a link moves the base the actor had
    /// before the link.
    pub base: Vec3,
    /// The light subset its model holds (`Actor::SetModelPlace` 0x007CF450).
    pub subset: CutActorSubset,
    /// The room it was last found in (`Actor` +0x20, the id of the room `Actor::UpdateRoom` 0x007D06C0 gave its model):
    /// none is the constructor's -1 (0x007DFCA6), until the first step that finds one ([`super::step_update_room`]).
    pub room: Option<i32>,
    /// Its field of view as a camera (degrees), from its CameraFOV.
    pub fov: Option<f32>,
    /// The velocity its position track last stored (actor +0x70), which OrientationFollowsCurve turns it by.
    pub velocity: Vec3,
    /// Hidden by its latest ChangeVisibility (32).
    pub hidden: bool,
    /// The `Actor::SetVisible` (0x007D4220) calls its ChangeVisibility updates made since the host last took them, in
    /// order: one for each live update, with the action's visible byte (`ActionChangeVisibility::Update` 0x007D44C0,
    /// the `MOVZX` of +0x28 at 0x007D44C0 and the CALL at 0x007D44C8). None before any is live, none after its stop.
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
    /// Its clip records (+0x528): the animation actions whose update added their clip, in the order they were added,
    /// each dropped once its window no longer covers the time (`RemoveAnimationsNotCovering` 0x007D6080).
    pub recorded: Vec<usize>,
    /// Each animation action's applied travel (the action's +0x90 the position, +0xA0 the orientation): reset at the
    /// start of each of its updates (`ResetAppliedGad` CALL 0x007DB437), set by a direct step (`ApplyGadStep`
    /// 0x007D92E0), here with the position turned by the stage as the actor's place is.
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
    /// Its pose machinery (+0x450 to +0x4D8): the clips `UpdateFollowerAniHack` (0x007D6140) plays and their timing, as
    /// the constructor and the bind leave them ([`super::super::follower_ani_hack::PoseTimer`]), the transition's length taken
    /// at the actor's first crossing of category 20 (`UpdateBetweenCategories` 0x007D8610, 0x007D863B).
    pub pose: PoseTimer,
    /// The pose loop has been played (+0x4DC, set by its first `PlayOrUpdateAnimation` 0x007CE330, at 0x007D6527).
    pub pose_loop_begun: bool,
    /// The look-at flags `RealignOrientation` keeps for it (`Actor` +0x15E to +0x162).
    pub realign: Realign,
    /// `RealignOrientation` (0x007D0850) ran at a step and its placement of the look-at is due: the host's look-at
    /// makes it, as the model's eye placement is its to read.
    pub realign_due: bool,
    /// The crossing reset its look-at to neutral (`ResetToNeutral` 0x006CAB90 and `ClearEyeOffsetRotation` 0x006CA130,
    /// called at 0x007D8692 and 0x007D86A0): the host's look-at makes it.
    pub reset_to_neutral_due: bool,
    /// The actions updated since the cut began (`Action` +0x14 cleared by `Advance`, 0x007DA4A5): a head tracking's
    /// first update is the first of these it is not in.
    pub updated: HashSet<usize>,
    /// Each head tracking's applied time (`ActionHeadtracking` +0x1C, 0 from its constructor 0x007DA820): the look's
    /// own steps of one frame's length, taken while they fall short of the action's time (0x007D0DBB to 0x007D0E00).
    pub head_applied: HashMap<usize, f32>,
    /// The look's steps taken since the host last applied them, in order: each the seconds `LookAt::Apply` is handed
    /// (the CALL at 0x007D0E9A, its dt the cut's frame length). The look-at of a bound actor turns by these alone (its
    /// own update is off, +0x16C clear): no step, no turn. The host drains them each frame, turned by or not: an
    /// `Apply` of a look-at that is off does nothing (0x006CA996).
    ///
    /// Left: 0x007D0E68, the step made the rest of the time (`t` less the applied time) where the player's +0x118 is
    /// set and +0x11E clear: both bytes are written by the player's constructors alone, as 0 (0x007E2844, 0x007E285E;
    /// state 5, never entered). 0x007D0DCF, the target's counter +0x164 raised and `GetModelPlacement`'s reset passed,
    /// with the player's +0x11E set: the same byte, never set.
    pub head_steps: Vec<f32>,
}

/// The player's own state the actions set: the active camera (+0x1D8), the SetFog whose fog is on the atmosphere's
/// override (its actor and action; the host has the fog's values), and the conversation's offset (+0x80) as the cut
/// leaves it. The subtitle is a line's first run's, not the step's ([`super::super::actions::action_speak_line_update`]).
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
    /// An animation action's clip's travel keys at the cut's time: the position and the orientation, each none where
    /// the clip has no such key.
    fn travel_at(&self, actor: usize, action: usize, time: f32) -> (Option<Vec3>, Option<Quat>);
    /// The last key of an animation action's travel, as `ActionPlayAnimation::AddExtendedGadAtEnd` (0x007D9450) reads
    /// it for the extend: the last three floats of the position list (the action's +0x9C) and the last four of the
    /// orientation list (+0xA4), whatever the keys' times; each none where its list is empty.
    fn travel_last_keys(&self, actor: usize, action: usize) -> (Option<Vec3>, Option<Quat>);
    /// A shake's noise tables, one for each of its curves ([`super::super::shake::action_shake`], 0x007DA990), made once by
    /// its first update. Their noise reseeds and draws the world's CRT stream ([`crate::random::Randoms::crt_srand`]),
    /// which the host lends the step. The exe makes them in the action's constructor, as the cut's actions are read
    /// from its file, so its draws come at the cut's load, before its first update (a difference of timing, #577).
    fn shake_tables(&self, actor: usize, action: usize) -> Vec<Vec<f32>>;
    /// Part of `TraceGroundHeight` (0x007D8EB0), the host's ray: the highest accepted hit of the physics scene's ray
    /// down from `range` above the place; none where nothing accepted is met or the area has no scene.
    fn trace_ground_height(&self, place: Vec3, range: f32) -> Option<f32>;
    /// `CCArea::RoomAt` (0x0067B3A0) for [`super::step_update_room`]: the room id at `place`, or none where the area
    /// has no ground scene.
    fn room_at(&self, place: Vec3) -> Option<i32>;
    /// Whether the cut has a stage file (`ActionJumpToPlace::Update`'s buffer test, 0x007DC74B to 0x007DC76E).
    fn has_stage_file(&self) -> bool;
    /// A place of the stage file by its tag: its position and its turn as stored.
    fn stage_place(&self, tag: &str) -> Option<(Vec3, Quat)>;
    /// The stage camera a JumpToCamera action names, placed (`PlaceStageCamera`, the CALL at 0x007DF458), with its
    /// field of view; none where the file has no such camera.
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
    /// The cut's frames a second (`CutscenePlayer` +4), whose reciprocal is the length of a head tracking's look steps
    /// (0x007D0DAA).
    pub fps: f32,
    /// The walk grid `GetCellData` (0x00A46870) reads, and the cut's light occlusion (the player's +0x28)
    /// `SetModelPlace` tests.
    pub grid: Option<&'a WalkGrid>,
    pub light_occlusion: bool,
    /// Whether each actor has a look-at (`GetLookAt` 0x007CF730: a creature or a figure drawn).
    pub has_look_at: &'a [bool],
    /// Whether each actor has a drawn entity or model (`GetEntity` 0x007CF410 / `GetModelHandle` 0x007D0640), used by
    /// the room pass ([`super::step_update_room`]).
    pub drawn: &'a [bool],
    /// Whether each actor drives a creature of the area (its mapping tag found), not a figure of its own.
    pub mapped: &'a [bool],
    /// Each actor's transition clip's length where its model has an animation tree to find it in
    /// (`UpdateFollowerAniHack` 0x007D6140 looks only with the tree, +0x470, 0x007D6196), 0 where the tree has no such
    /// clip (`FindEntryIndex` 0x00812320 answering -1 leaves the length 0); none without the tree.
    pub transition_clip: &'a [Option<f32>],
    /// Where and how each actor's creature stood when it was bound, none for one not bound.
    pub bound_at: &'a [Option<(Vec3, Quat)>],
    pub host: &'a dyn Host,
}

impl Ctx<'_> {
    pub(super) fn sample(&self, a: usize, n: usize, curve: usize, t: f32) -> f32 {
        self.host.value(a, n, curve, t)
    }
}

/// Reusable scratch storage for [`super::step_substeps`]: each actor's pre-step position (for the room pass) and
/// live position across substeps (so later actors observe earlier actors' movement within the same substep).
#[derive(Default)]
pub struct StepPositions {
    pub(super) before: Vec<Vec3>,
    pub(super) current: Vec<Option<Vec3>>,
}
