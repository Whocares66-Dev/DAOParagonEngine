use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::clip_set::Sampling;
use paragon_core::conversation::cutscene::{self as rules, step};

/// Resolved animation on a cutscene effect. Several actions can share one event track.
pub(super) struct VfxClip {
    pub(super) file: String,
    pub(super) events: std::sync::Arc<[paragon_assets::ClipEvent]>,
}

/// An actor as played: what draws it, and its place as of t.
#[derive(Default)]
pub(super) struct Acted {
    pub(super) entity: Option<Entity>,
    /// The area's creature it drives.
    pub(super) object: Option<u32>,
    /// A figure of its own (level.rs's `draw_figures`), despawned at the end.
    pub(super) figure: bool,
    /// Where its creature was when bound.
    pub(super) bound_at: Option<Transform>,
    /// What the step keeps of it (core's `cutscene::step`): its place and turn, the marks its actions leave.
    pub(super) state: step::ActorState,
    /// Its model taken out of the scene by `Actor::SetVisible` (0x007D4220), whose creature's effects were taken off
    /// with it (`set_visible`).
    pub(super) out_of_scene: bool,
    /// Its height (GetHeight 0x007CE5E0 of GetAppearanceRecord 0x007CE5A0): its creature's or its own figure's
    /// appearance's, once it is prepared; `DEFAULT_HEIGHT` with none.
    pub(super) height: Option<f32>,
    /// Its animations' clips by action, and its pose clip, each with its length and whether it
    /// is an overlay (additive, or of an overlay tree: mh_o.eyelids), which the pose's share leaves
    /// out.
    pub(super) clips: HashMap<usize, Clip>,
    /// Resolved `.ani` filenames for `PlayAnimation` actions on actors that carry a [`crate::render::vfx::CutsceneVfxDrive`],
    /// keyed by action index, so VFX channels are driven even when the model has no Bevy `AnimationPlayer`.
    pub(super) vfx_clips: HashMap<usize, VfxClip>,
    /// Named bursts reached since the last draw, even from actions that have already ended.
    pub(super) bursts: Vec<String>,
    /// Tiny-weight rest-pose clip on `layers.base` covering bones targeted by additive clips in
    /// this cutscene, so `layers.add` never blends against `Vec3::ZERO`/`Quat::IDENTITY` when no
    /// normal/override clip keys those bones.
    pub(super) rest_baseline: Option<AnimationNodeIndex>,
    pub(super) pose: Option<Clip>,
    /// The entering clip (`pose_<previous>`, +0x494) and the transition clip (`transition_<previous>_<pose>`, +0x4B0)
    /// where its bind names them ([`paragon_core::conversation::cutscene::follower_ani_hack::PoseTimer`]) and the cut's
    /// tree has them.
    pub(super) entering: Option<Clip>,
    pub(super) transition: Option<Clip>,
    /// Its creature's participant record as its bind found it (`UpdatePoseTransition` 0x007CE490 reads it before it
    /// writes it), for a follower `ApplyFollowerAniHack` strips once its tree is known (`prepare`): the bind is made
    /// again from it.
    pub(super) record_found: Option<paragon_core::conversation::cutscene::follower_ani_hack::PoseRecord>,
    /// Its bind's pose transition made (`UpdatePoseTransition` runs once, at the end of `Actor::Bind`).
    pub(super) pose_bound: bool,
    /// The sound events of its clips by node, read for an actor that drives an area's creature, whose clips' sounds the
    /// cut dispatches (`hear_clips`).
    pub(super) sounds: HashMap<AnimationNodeIndex, crate::audio::creature_sound::ClipSounds>,
    /// Each clip's time as the last update set it, by node: where its next update's events are swept from. A clip not
    /// set last update has none, for a clip is added at its time with no events fired (`ActionPlayAnimation::Update`
    /// 0x007DB400 calls `AddAnimation` 0x007CDF30, which seeks nothing; only a later update's `SetAnimationTime`
    /// 0x007CE1B0 fires them).
    pub(super) heard: HashMap<AnimationNodeIndex, f32>,
    /// Each clip's name as the cut stops it, by node: the animation tree node its action names, or the pose's (the
    /// follower's idle that 0x007D6140 plays, or `pose_<n>`). `RemoveAnimation` (0x007CE290) hands that name to the
    /// creature's `AnimBase::StopAnimation` (0x00A606B0) when the cut drops the clip (`stop_clip`).
    pub(super) stop_names: HashMap<AnimationNodeIndex, String>,
    pub(super) prepared: bool,
    /// Whether its clips were added to a graph (and the actor marked `CutPrepared`).
    pub(super) on_graph: bool,
    /// The animation actions `ApplyFollowerAniHack` took off its list (0x004A62E0 at 0x007E35E6), by the action's
    /// place: kept in the cut so the others' places stand, of `STRIPPED`'s type to the step (`kind_number`).
    pub(super) stripped: Vec<bool>,
    /// Its creature's current animation row as the cut took it over: the AnimBase's current one, which a release
    /// applies again (`ReapplyCurrentAnimation` 0x00A5FDA0). The cut's own animation actions leave that row as it was:
    /// no function of the cutscene player calls `AnimBase::SetCurrentAnimation` (0x00A5FCC0, whose callers are
    /// 0x00695932, 0x00699045, AnimBase's own and the movement controller's).
    pub(super) row_before: Option<i32>,
}

impl Acted {
    /// Keep the drawing's original transform for the release, including its scale and pitch.
    pub(super) fn bind_drawing(&mut self, entity: Entity, object: u32, at: Transform) {
        self.entity = Some(entity);
        self.object = Some(object);
        self.bound_at = Some(at);
    }

    /// Mark the pose bound as its initial transition updates the participant record.
    pub(super) fn bind_pose(&mut self, record: Option<&mut rules::follower_ani_hack::PoseRecord>) {
        self.pose_bound = true;
        self.state.pose.update_pose_transition(record);
    }
}

impl std::ops::Deref for Acted {
    type Target = step::ActorState;
    fn deref(&self) -> &step::ActorState {
        &self.state
    }
}

impl std::ops::DerefMut for Acted {
    fn deref_mut(&mut self) -> &mut step::ActorState {
        &mut self.state
    }
}

impl std::borrow::Borrow<step::ActorState> for Acted {
    fn borrow(&self) -> &step::ActorState {
        &self.state
    }
}

impl std::borrow::BorrowMut<step::ActorState> for Acted {
    fn borrow_mut(&mut self) -> &mut step::ActorState {
        &mut self.state
    }
}

/// A clip on an actor's graph: its node, its length, and the sampler's list its flags put it in.
#[derive(Clone, Copy)]
pub(super) struct Clip {
    pub(super) node: AnimationNodeIndex,
    pub(super) length: f32,
    pub(super) sampling: Sampling,
}

impl Clip {
    /// Whether it is an overlay, whose weight the pose's share leaves out: a clip flagged override or additive
    /// (`ActionPlayAnimation::ActionPlayAnimation` 0x007DAD20 asks `AnimationManager::IsOverride`, slot 19, then
    /// `IsAdditive`, slot 18, and keeps either as the action's +0x50; `ActionPlayAnimation::Update` 0x007DB400 adds the
    /// action's weight to the actor's sum, +0x4E4, only where +0x50 is clear).
    pub(super) fn overlay(&self) -> bool {
        self.sampling != Sampling::Normal
    }
}

/// A figure a cutscene wants drawn: an actor with no creature of the area's, drawn into this
/// entity by level.rs from its template (or its model), `drawn` once it is.
#[derive(Component, Clone)]
pub struct Figure {
    pub template: String,
    pub at: Vec3,
    pub turn: Quat,
    pub drawn: bool,
    /// Its actor's CutsceneActorInventory: what it keeps on of its template's items (`level::draw_figures`).
    pub inventory: u8,
    /// The model level its actor's bind forced on it (core's `model_node::force_model_level`), which
    /// `model_lod::show_lod` draws; none for a bare model, which has no levels.
    pub level: Option<usize>,
    /// The scale its actor's bind gives its model (core's `cutscene::player::bind_model_scale`); none leaves it as
    /// drawn.
    pub scale: Option<f32>,
    /// True when bound from a bare `.mmh` model name (`OwnModel::Model`) rather than a `.utc` creature template.
    pub bare_model: bool,
}

/// An entity a cutscene drives: its transform and clips are the cut's while it plays (walk.rs leaves
/// it be).
#[derive(Component)]
pub struct Acting;

/// A creature a cut's ChangeVisibility (32) has hidden: `show_active` leaves it undrawn while this stays, and the cut's
/// release takes it off (`Action::Reset` 0x007D44D0 restores the actor's own visibility; the destructor 0x007DBAE0
/// calls it).
#[derive(Component)]
pub struct CutHidden;

/// A creature a cutscene let go, its pause and its walker's facing to be given back (`settle`).
#[derive(Component)]
pub(crate) struct Released;

/// A cut's head tracking live for an actor (ACHT; DAOLib dev/CUTSCENES.md, "ActionHeadtracking"): its start, the
/// look-at multiplier it sets on its first frame (5621), and the target actor's world position (game coordinates)
/// when `FindActorById` resolves a non-self target (`ActionHeadtracking::Update` 0x007D0D00 -> `GetModelPlacement`
/// 0x007D07A0 -> `Actor::GetPosition` 0x007CDD30, zero when unpositioned). Its realign flags (5628, 5629) change
/// only the look-at's offset (+0x110, 0x007D0850), taken as no turn (lookat.rs).
#[derive(Clone, Copy, Debug)]
pub struct Headtrack {
    pub start: f32,
    pub speed: f32,
    /// Target actor position for `SetTargetPosition(1, &pos)` when the target has no eye-hooked entity (empty,
    /// camera, or unmapped point actors); `None` when the target is self, `-1`, or absent (`SetTargetPosition(0, 0)`).
    pub target_position: Option<paragon_core::math::Vec3>,
}
