//! An effect playing (`CCVisualEffect`): the host of core's phases (`paragon_core::rendering::visual_effect::phases`),
//! which say which phase it is in and what a clip's end or a stop does. Here the phase's clip is played: cross-faded
//! onto the effect's nodes' transforms and its emitters', lights' and VFX meshes' live values, its events fired, its
//! end reported to core; and the effect is despawned when core says it goes. Each update an effect that is not
//! crust-bound is put where core's `follow_owner` says.

mod channels;
mod lifetime;
mod placement;
#[cfg(test)]
mod tests;

pub(crate) use channels::{CutsceneClipSample, CutsceneVfxDrive, VfxMeshNode, advance_effects};
pub(crate) use lifetime::{Leaving, clip_of_phase, fitted_duration, kept_life_of, life_of, object_delta, stop};
pub(crate) use placement::{end, follow_owners, node_of, spawn_visual};

use super::lights::EffectLightHandles;
use crate::audio::effect_sounds::EffectAudio;
use crate::render::vfx::asset::EffectAsset;
use crate::render::vfx::emitter::EmitterSim;
use crate::render::vfx::start::BoundShape;
use bevy::ecs::{lifecycle::HookContext, world::DeferredWorld};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use channels::ChannelBindings;
use paragon_core::rendering::lights::effect::LightSim;
use paragon_core::rendering::visual_effect::{clip::PhaseClip, phases::EffectLife};
use std::sync::Arc;

/// An entity an effect owns: its nodes, its root, the entities drawing its emitters and the anchor of one at a
/// location. They go with the effect (`linked_spawn`), whatever the way it ends.
#[derive(Component)]
#[relationship(relationship_target = EffectParts)]
pub(crate) struct PartOf(pub(crate) Entity);

/// The entities of an effect ([`PartOf`]).
#[derive(Component)]
#[relationship_target(relationship = PartOf, linked_spawn)]
pub(crate) struct EffectParts(Vec<Entity>);

/// An effect playing: its asset, its phase and the time in it, the object it is on, its nodes.
#[derive(Component)]
#[require(EffectAudio, EffectLightHandles)]
#[component(on_discard = discard_effect)]
pub struct VisualEffect {
    pub(crate) asset: Arc<EffectAsset>,
    /// Its phase and what moves it on (core's).
    pub(crate) life: EffectLife,
    /// The presimulation's time as the effect is added to the scene: its asset's, or 2 s on the paperdoll's
    /// figure (`CopyEquipmentToPaperCreature` 0x007B8CCF calls each emitter's Update(1, 2.0)).
    pub(crate) presimulate: f32,
    pub(crate) time: f32,
    /// The first positive step of a new phase still owns its time-zero events.
    pub(crate) phase_start_pending: bool,
    /// Its phase's clip's weight, from 0 at the blend rate (0x007E9950).
    pub(crate) weight: f32,
    /// The duration's clip fading out under the cessation's (0x007E99D0).
    pub(crate) leaving: Option<Leaving>,
    /// The channels (item, tag) of every clip it has played: a clip's tracks are bound the first frame its weight is
    /// above 0 (0x00814340, 0x0054D380), and from then on the channel is evaluated each frame (0x00544270), to its rest
    /// where no active clip keys it (0x00544410). That the binding outlives the clip is inferred.
    pub(crate) bound: Vec<(usize, u32)>,
    /// Clip track indices in the same order as `bound`.
    pub(crate) channel_bindings: ChannelBindings,
    /// An instant effect's time left (FitDurationToVisual 0x0079FA70: made temporary), then stopped.
    pub(crate) stop_after: Option<f32>,
    /// Taken off its holder (the visual's handle cleared, 0x007A0150): no longer a candidate for the top effect, though
    /// an impact-only one plays on.
    pub(crate) removed: bool,
    /// Whether `remote_materials` has seen it attached.
    pub(crate) remote_attached: bool,
    /// The holder and the effect's id on it in the script world; None for a placement without a rules effect.
    pub(crate) key: Option<(u32, i32)>,
    /// Whether it follows its owner each update (`SyncEffectToOwner` 0x0079D580: an effect on an object that is not
    /// crust-bound), and if so whether its row is `FixedOrientation`; none for one crust-bound, at a location, or a
    /// model played on its owner.
    pub(crate) follows: Option<bool>,
    /// By item.
    pub(crate) nodes: Vec<Entity>,
    /// The nodes of a crust hook's copies after the first, as (item, copy, node): the exe makes one copy of a crust
    /// node's subtree per hook of its id on the owner (0x005B3080), each a node of its own the clips drive alike.
    /// Ordered by (item, copy).
    pub(crate) extra_nodes: Vec<(usize, usize, Entity)>,
    pub(crate) rest: Vec<Transform>,
    /// The top entity: the owner's child.
    pub(crate) root: Entity,
    /// Ordered by item.
    pub(crate) emitters: Vec<EmitterSim>,
    /// This frame's step, for the emitters.
    pub(crate) step: f32,
    /// The object it is on.
    pub(crate) owner: Entity,
    /// The game objects it is held against, its owner and its crust target, by which an object's removal and
    /// deactivation end it (`VfxManager::RemoveEffectsOfObject` 0x0079EC20); none for an effect no game object placed.
    pub(crate) objects: paragon_core::rendering::visual_effect::ending::EffectObjects,
    /// Its model's scale (the owner object's +0x5C the sprite fill squares).
    pub(crate) scale: f32,
    /// Its model's alpha (a projectile's removal fade), times every particle's.
    pub(crate) opacity: f32,
    /// A room model whose owner has Object flag bit 8 (`RoomEffect::cut_away`): the area's cutoff is its emitters'
    /// opacity.
    pub(crate) cut_away: bool,
    /// The flag bits set on its model object beyond its row's PauseAnimate:
    /// [`paragon_core::game::effects::paperdoll::PAPER_COPY_FLAGS`] on a copy on the paperdoll's figure
    /// (`CopyEquipmentToPaperCreature` 0x007B8BD2), else none.
    pub(crate) object_flags: u32,
    /// Ordered by item.
    pub(crate) lights: Vec<LightSim>,
    /// Its VFX mesh nodes' drawings, each copy's, whose colour its clips drive ([`channels::drive_material_colour`]).
    pub(crate) vfx_meshes: Vec<VfxMeshNode>,
    /// The owner's shapes the emitters with an attachment are born on, bound once at the effect's start.
    pub(crate) shapes: Vec<BoundShape>,
    /// By item: the bone (lower case) whose shapes a crust effect's type-4 emitters are born on, the parent of the
    /// owner's hook node (0x0054B760; inferred, see `simulate_emitters`). Then by copy (see `extra_nodes`).
    pub(crate) bones: Vec<Vec<Option<String>>>,
    /// The shapes a non-crust effect's type-4 emitters are born on: those of the actor its owner follows, bound once at
    /// the effect's start (`bind_emitters_to_followed_actor_shapes`, start.rs, 0x00548A70).
    pub(crate) followed: Vec<BoundShape>,
    /// The place an effect at a location is made at (its owner, gone with it): see [`crate::render::vfx::start::LocationAnchor`].
    pub(crate) anchor: Option<Entity>,
    /// Its remote material's live values: the model's, as its clips' channels 33 to 35 write them
    /// (RemoteMaterialTintColor, FresnelFalloff and Alpha are bound live to the remote material's own fields:
    /// lib-agent-2's reading, 0x0055D9A0, 0x00542A50).
    pub(crate) remote: Option<paragon_assets::RemoteMaterial>,
    /// The cutscene actor entity owning this effect's lifecycle, visibility, `CutLight`, and [`CutsceneVfxDrive`]
    /// when spawned for a cutscene actor (`CutsceneEffect`). Equals `owner` for standalone cutscene models; for
    /// crust cutscene actors `owner` is the crust target while `cutscene_actor` is the crust actor itself.
    pub(crate) cutscene_actor: Option<Entity>,
    /// Cutscene `PlayAnimation` clips parsed and bound against `self.asset.effect`, keyed by `.ani` filename.
    pub(crate) cutscene_clips: HashMap<String, Option<Arc<PhaseClip>>>,
    /// The previous playhead of each active cutscene action with burst events.
    pub(crate) cutscene_times: Vec<(usize, f32)>,
    /// Physics particles owned by a cut advance with its animation while the world is held.
    pub(super) cutscene_physics: paragon_core::physics::physics_scene::SceneClock,
}

// Required components survive replacement of VisualEffect. Take their old handles here, too.
// A later discard of either component on despawn then finds empty state.
fn discard_effect(mut world: DeferredWorld, context: HookContext) {
    crate::audio::effect_sounds::release(&mut world, context.entity);
    super::lights::release(&mut world, context.entity);
}

impl VisualEffect {
    pub(crate) fn particle_physics_seconds(&mut self, world_seconds: f32) -> f32 {
        if self.cutscene_actor.is_none() {
            return world_seconds;
        }
        let steps = self.cutscene_physics.simulate(self.step, self.step <= 0.0);
        steps as f32 * paragon_core::physics::physics_scene::MAX_TIMESTEP
    }

    /// Constructs a [`VisualEffect`] with default runtime state for `asset`, `life`, `root`, and `owner`.
    pub(crate) fn new(asset: Arc<EffectAsset>, life: EffectLife, root: Entity, owner: Entity) -> Self {
        let presimulate = asset.effect.presimulate_time;
        let remote = asset.effect.remote_material;
        Self {
            asset,
            life,
            presimulate,
            time: 0.0,
            phase_start_pending: true,
            weight: 0.0,
            leaving: None,
            bound: Vec::new(),
            channel_bindings: ChannelBindings::default(),
            stop_after: None,
            removed: false,
            remote_attached: false,
            key: None,
            follows: None,
            nodes: Vec::new(),
            extra_nodes: Vec::new(),
            rest: Vec::new(),
            root,
            emitters: Vec::new(),
            step: 0.0,
            owner,
            objects: Default::default(),
            scale: 1.0,
            opacity: 1.0,
            cut_away: false,
            object_flags: 0,
            lights: Vec::new(),
            vfx_meshes: Vec::new(),
            shapes: Vec::new(),
            bones: Vec::new(),
            followed: Vec::new(),
            anchor: None,
            remote,
            cutscene_actor: None,
            cutscene_clips: HashMap::default(),
            cutscene_times: Vec::new(),
            cutscene_physics: Default::default(),
        }
    }
}

#[cfg(test)]
impl VisualEffect {
    /// An effect of `phases` on `owner` with no nodes and nothing to draw, started and playing its duration, as the
    /// tests of what stops an effect begin.
    pub(crate) fn bare(
        phases: [Option<paragon_core::rendering::visual_effect::clip::PhaseClip>; 4],
        owner: Entity,
    ) -> Self {
        use paragon_core::rendering::visual_effect::phases::Phase;

        let asset = Arc::new(EffectAsset {
            phases,
            ..Default::default()
        });
        let mut life = life_of(&asset, false);
        while life.phase() < Phase::Duration {
            life.advance();
        }
        Self {
            weight: 1.0,
            ..Self::new(asset, life, owner, owner)
        }
    }
}
