//! An effect playing (`CCVisualEffect`): the host of core's phases (`paragon_core::rendering::visual_effect::phases`),
//! which say which phase it is in and what a clip's end or a stop does. Here the phase's clip is played: cross-faded onto
//! the effect's nodes' transforms and its emitters', lights' and VFX meshes' live values, its events fired, its end
//! reported to core; and the effect is despawned when core says it goes. Each update an effect that is not crust-bound
//! is put where core's `follow_owner` says.

use crate::render::material::effects::DaoVfxMesh;
use crate::render::vfx::asset::{EffectAsset, WHITE};
use crate::render::vfx::emitter::EmitterSim;
use crate::render::vfx::start::BoundShape;
use bevy::prelude::*;
use bevy::transform::helper::TransformHelper;
use paragon_core::animation::controllers::channel_value;
use paragon_core::physics::object_node::{ExportValue, NodeField, get_export_value};
use paragon_core::rendering::emitter::tag;
use paragon_core::rendering::lights::effect::{LightSim, drive_lights};
use paragon_core::rendering::visual_effect::clip::PhaseClip;
use paragon_core::rendering::visual_effect::phases::{
    ClipEnd, ClipLengths, EffectLife, Phase, PhaseChange, Stop, TreeClips,
};
use std::sync::Arc;

/// The blend rate a phase's clip fades in at and the duration's fades out at (the float 3.0 at 0x00AE7130: 0x007E995C,
/// 0x007E99DF): weight units a second, the tween linear (`ModelAnimationTree::SetWeight` 0x00813740 sets it with
/// `WeightTween::SetLinear` 0x00815130, which keeps the rate over the weight's distance as the fraction a second that
/// `Update` 0x008151F0 steps by), so a whole fade from 0 to 1 takes a third of a second.
const BLEND_RATE: f32 = 3.0;

/// An object's frame delta (core's `scene_object::frame_delta`, `Object::GetFrameDelta` 0x005502D0) from the animation
/// manager's two (`AnimationManager::Update` 0x0080E280, `GetFrameDelta` 0x00810340), as the frame's `FrameStep` left them
/// on the animation clock: the game step, 0 while the manager is paused (its byte +0x94: core's
/// `WorldClock::animation_pause`, which the world clocks' changes set), or for an object with the real clock's flag 0x2000
/// (`real_clock`) the pause-independent step, which goes on. The object's own speed (+0x2E8) is the one its constructor
/// gives, which nothing changes.
pub(crate) fn object_delta(animation: &Time<crate::frame::Animation>, real_clock: bool) -> f32 {
    use paragon_core::rendering::scene_object::{ANIMATION_SPEED, PAUSE_ANIMATE, frame_delta};
    let flags = if real_clock { PAUSE_ANIMATE } else { 0 };
    frame_delta(
        flags,
        animation.delta_secs(),
        animation.context().pause_independent_secs(),
        ANIMATION_SPEED,
    )
}

/// An effect playing: its asset, its phase and the time in it, the object it is on, its nodes.
#[derive(Component)]
pub struct VisualEffect {
    pub(crate) asset: Arc<EffectAsset>,
    /// Its phase and what moves it on (core's).
    pub(crate) life: EffectLife,
    /// The presimulation's time as the effect is added to the scene: its asset's, or 2 s on the paperdoll's
    /// figure (`CopyEquipmentToPaperCreature` 0x007B8CCF calls each emitter's Update(1, 2.0)).
    pub(crate) presimulate: f32,
    pub(crate) time: f32,
    /// Its phase's clip's weight, from 0 at the blend rate (0x007E9950).
    pub(crate) weight: f32,
    /// The duration's clip fading out under the cessation's (0x007E99D0).
    pub(crate) leaving: Option<Leaving>,
    /// The channels (item, tag) of every clip it has played: a clip's tracks are bound the first frame its weight is
    /// above 0 (0x00814340, 0x0054D380), and from then on the channel is evaluated each frame (0x00544270), to its rest
    /// where no active clip keys it (0x00544410). That the binding outlives the clip is inferred.
    pub(crate) bound: Vec<(usize, u32)>,
    /// An instant effect's time left (FitDurationToVisual 0x0079FA70: made temporary), then stopped.
    pub(crate) stop_after: Option<f32>,
    /// Taken off its holder (the visual's handle cleared, 0x007A0150): no longer a candidate for the top effect, though an
    /// impact-only one plays on.
    pub(crate) removed: bool,
    /// Whether `remote_materials` has seen it attached, and removed.
    pub(crate) remote_attached: bool,
    pub(crate) remote_removed: bool,
    /// The holder and the effect's id on it in the script world; None for an instant effect.
    pub(crate) key: Option<(u32, i32)>,
    /// Whether it follows its owner each update (`SyncEffectToOwner` 0x0079D580: an effect on an object that is not
    /// crust-bound), and if so whether its row is `FixedOrientation`; none for one crust-bound, at a location, or a
    /// model played on its owner.
    pub(crate) follows: Option<bool>,
    /// By item.
    pub(crate) nodes: Vec<Entity>,
    /// The nodes of a crust hook's copies after the first, as (item, copy, node): the exe makes one copy of a crust
    /// node's subtree per hook of its id on the owner (0x005B3080), each a node of its own the clips drive alike.
    pub(crate) extra_nodes: Vec<(usize, usize, Entity)>,
    pub(crate) rest: Vec<Transform>,
    /// The top entity: the owner's child.
    pub(crate) root: Entity,
    pub(crate) emitters: Vec<EmitterSim>,
    /// This frame's step, for the emitters.
    pub(crate) step: f32,
    /// The object it is on.
    pub(crate) owner: Entity,
    /// The game objects it is held against, its owner and its crust target, by which an object's removal and deactivation
    /// end it (`VfxManager::RemoveEffectsOfObject` 0x0079EC20); none for an effect no game object placed.
    pub(crate) objects: paragon_core::rendering::visual_effect::ending::EffectObjects,
    /// Its model's scale (the owner object's +0x5C the sprite fill squares).
    pub(crate) scale: f32,
    /// Its model's alpha (a projectile's removal fade), times every particle's.
    pub(crate) opacity: f32,
    /// A room model whose owner has Object flag bit 8 (`RoomEffect::cut_away`): the area's cutoff is its emitters' opacity.
    pub(crate) cut_away: bool,
    /// The flag bits set on its model object beyond its row's PauseAnimate: [`paragon_core::game::effects::paperdoll::PAPER_COPY_FLAGS`] on a copy
    /// on the paperdoll's figure (`CopyEquipmentToPaperCreature` 0x007B8BD2), else none.
    pub(crate) object_flags: u32,
    pub(crate) lights: Vec<LightSim>,
    /// Its VFX mesh nodes' drawings, each copy's, whose colour its clips drive ([`drive_material_colour`]).
    pub(crate) vfx_meshes: Vec<VfxMeshNode>,
    /// The owner's shapes the emitters with an attachment are born on, bound once at the effect's start.
    pub(crate) shapes: Vec<BoundShape>,
    /// By item: the bone (lower case) whose shapes a crust effect's type-4 emitters are born on, the parent of the owner's hook
    /// node (0x0054B760; inferred, see `simulate_emitters`).
    /// Then by copy (see `extra_nodes`).
    pub(crate) bones: Vec<Vec<Option<String>>>,
    /// The shapes a non-crust effect's type-4 emitters are born on: those of the actor its owner follows, bound once at the
    /// effect's start (`bind_emitters_to_followed_actor_shapes`, start.rs, 0x00548A70).
    pub(crate) followed: Vec<BoundShape>,
    /// The place an effect at a location is made at (its owner, gone with it): see [`LocationAnchor`].
    pub(crate) anchor: Option<Entity>,
    /// Its remote material's live values: the model's, as its clips' channels 33 to 35 write them (RemoteMaterialTintColor,
    /// FresnelFalloff and Alpha are bound live to the remote material's own fields: lib-agent-2's reading, 0x0055D9A0,
    /// 0x00542A50).
    pub(crate) remote: Option<daolib_sys::RemoteMaterial>,
}

#[cfg(test)]
impl VisualEffect {
    /// An effect of `phases` on `owner` with no nodes and nothing to draw, started and playing its duration, as the tests
    /// of what stops an effect begin.
    pub(crate) fn bare(phases: [Option<PhaseClip>; 4], owner: Entity) -> Self {
        let asset = Arc::new(EffectAsset {
            row: Default::default(),
            tint: None,
            effect: Default::default(),
            emitters: Vec::new(),
            phases,
            materials: Vec::new(),
            splat_materials: Vec::new(),
            meshes: Vec::new(),
        });
        let mut life = life_of(&asset, false);
        while life.phase() < Phase::Duration {
            life.advance();
        }
        Self {
            asset,
            life,
            presimulate: 0.0,
            time: 0.0,
            weight: 1.0,
            leaving: None,
            bound: Vec::new(),
            followed: Vec::new(),
            stop_after: None,
            removed: false,
            remote_attached: false,
            remote_removed: false,
            key: None,
            follows: None,
            nodes: Vec::new(),
            extra_nodes: Vec::new(),
            rest: Vec::new(),
            root: owner,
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
            anchor: None,
            remote: None,
        }
    }
}

/// The node of an item's `copy`th copy (the first, `nodes`, is every item's; a crust hook's others are `extra`). An item
/// with no such copy gives its first.
pub(crate) fn node_of(nodes: &[Entity], extra: &[(usize, usize, Entity)], item: usize, copy: usize) -> Option<Entity> {
    if copy > 0
        && let Some(&(_, _, n)) = extra.iter().find(|&&(i, c, _)| i == item && c == copy)
    {
        return Some(n);
    }
    nodes.get(item).copied()
}

/// A VFX mesh node's drawing in an effect (a node whose blueprint is a VFX mesh's, `ObjectNodeVFXMesh`): the item its node is,
/// the entity drawing its chunk, and its material of its own once a clip has driven its colour.
pub(crate) struct VfxMeshNode {
    pub(crate) item: usize,
    pub(crate) entity: Entity,
    pub(crate) own: Option<Handle<DaoVfxMesh>>,
}

/// `ObjectNodeVFXMesh::GetExportValue` (0x00559FC0): a clip's MaterialColor channel (tag 36, 0x00559FCF) is bound to the
/// VFX mesh node's own colour (+0x1D0), which each draw of the node gives its submission's +0xD0
/// (`ObjectNodeVFXMesh::RenderPasses` 0x0055AAD0), the shader's aur_vExternalColor
/// ([`crate::render::vfx::asset::EffectMesh::material_colour`]). Each node of `item` (a crust hook's copies alike) takes
/// `value`: the colour is the node's alone, so its material is made its own the first time, from the one it shares with
/// every node of its material object.
fn drive_material_colour(
    commands: &mut Commands,
    nodes: &mut [VfxMeshNode],
    item: usize,
    value: [f32; 4],
    drawn: &Query<&MeshMaterial3d<DaoVfxMesh>>,
    materials: &mut Assets<DaoVfxMesh>,
) {
    let colour = Vec4::from_array(value);
    for node in nodes.iter_mut().filter(|n| n.item == item) {
        if node.own.is_none() {
            let Some(copy) = drawn.get(node.entity).ok().and_then(|m| materials.get(&m.0)).cloned() else {
                continue;
            };
            let own = materials.add(copy);
            commands.entity(node.entity).try_insert(MeshMaterial3d(own.clone()));
            node.own = Some(own);
        }
        let Some(own) = &node.own else { continue };
        // Written only on a change: a material's every write is sent to the device again.
        if materials.get(own).is_some_and(|m| m.params.external_colour != colour)
            && let Some(mut m) = materials.get_mut(own)
        {
            m.params.external_colour = colour;
        }
    }
}

/// The duration's clip fading out as the cessation's fades in.
pub(crate) struct Leaving {
    time: f32,
    weight: f32,
}

/// The clips an effect's tree has and their lengths as its files give them, as core's phases take them.
fn tree_of(asset: &EffectAsset) -> (TreeClips, ClipLengths) {
    let has = std::array::from_fn(|at| asset.phases[at].is_some());
    let seconds = std::array::from_fn(|at| asset.phases[at].as_ref().map_or(0.0, |c| c.seconds));
    (TreeClips::new(has), ClipLengths::new(seconds))
}

/// The life of an effect of `asset` as it is placed, held or not (core's `EffectLife::placed`).
pub(crate) fn life_of(asset: &EffectAsset, held: bool) -> EffectLife {
    let (tree, lengths) = tree_of(asset);
    EffectLife::placed(tree, lengths, held)
}

/// The life of a model played while its owner lasts (core's `EffectLife::kept`).
pub(crate) fn kept_life_of(asset: &EffectAsset) -> EffectLife {
    let (tree, lengths) = tree_of(asset);
    EffectLife::kept(tree, lengths)
}

/// What `FitDurationToVisual` (0x0079FA70) makes of an effect's duration for its visual (core's
/// `ClipLengths::fitted_duration`, which works in the exe's whole milliseconds), in the seconds the host plays by.
pub(crate) fn fitted_duration(asset: &EffectAsset, duration_type: i32, duration: f32) -> Option<(i32, f32)> {
    let ms = paragon_core::ai::ai_slice::ms_of(duration) as i32;
    tree_of(asset)
        .1
        .fitted_duration(duration_type, ms)
        .map(|(kind, ms)| (kind, ms as f32 / paragon_core::ai::ai_slice::MS_PER_SECOND))
}

impl VisualEffect {
    /// Plays a change of phase core made: the clip entered from its start at no weight (`PlayPhaseAnimation`
    /// 0x007E9950), the duration's left fading out where core says (`FadeOutPhaseAnimation` 0x007E99D0), the others
    /// left behind stopped outright.
    fn enter(&mut self, change: PhaseChange) {
        if change.fade_duration {
            self.leaving = Some(Leaving {
                time: self.time,
                weight: self.weight,
            });
        }
        self.time = 0.0;
        self.weight = 0.0;
    }
}

/// `CCVisualEffect::AdvancePhase` (0x007EAC30) asked from outside the update (core's `EffectLife::advance`).
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub(crate) fn advance_phase(effect: &mut VisualEffect) {
    let change = effect.life.advance();
    effect.enter(change);
}

/// `VfxManager::StartHeldEffect` (0x0079D810, core's `EffectLife::start_held`). The mode 2 the exe writes to an effect
/// whose load has not finished (0x0079D83A) has no case here: an effect is placed whole as it is made, so its maker starts
/// it then (`picker_stage`'s crust).
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub(crate) fn start_held_effect(effect: &mut VisualEffect) {
    if let Some(change) = effect.life.start_held() {
        effect.enter(change);
    }
}

/// A stop that is not immediate (`VfxManager::StopEffect` 0x0079E3E0, core's `EffectLife::stop`); the immediate one is
/// [`end`]. Whether the effect went.
pub(crate) fn stop(commands: &mut Commands, entity: Entity, effect: &mut VisualEffect) -> bool {
    match effect.life.stop() {
        Stop::PlaysOut => false,
        Stop::Entered(change) => {
            effect.enter(change);
            false
        }
        Stop::Destroyed => {
            end(commands, entity);
            true
        }
    }
}

/// An entity an effect owns: its nodes, its root, the entities drawing its emitters and the anchor of one at a location.
/// They go with the effect (`linked_spawn`), whatever the way it ends.
#[derive(Component)]
#[relationship(relationship_target = EffectParts)]
pub(crate) struct PartOf(pub(crate) Entity);

/// The entities of an effect ([`PartOf`]).
#[derive(Component)]
#[relationship_target(relationship = PartOf, linked_spawn)]
pub(crate) struct EffectParts(Vec<Entity>);

/// Spawns an effect with `extra` on its entity, and makes the entities it already holds its [`PartOf`]. (The emitters'
/// mesh particles join it as they are made.)
pub(crate) fn spawn_visual(commands: &mut Commands, extra: impl Bundle, effect: VisualEffect) -> Entity {
    let parts: Vec<Entity> = effect
        .nodes
        .iter()
        .chain([&effect.root])
        .copied()
        .chain(effect.extra_nodes.iter().map(|n| n.2))
        .chain(effect.emitters.iter().map(|e| e.mesh_entity))
        .chain(
            effect
                .emitters
                .iter()
                .filter_map(|e| e.splat_mesh.as_ref().map(|s| s.0)),
        )
        .chain(effect.anchor)
        .collect();
    let entity = commands.spawn((effect, extra)).id();
    for part in parts {
        commands.entity(part).try_insert(PartOf(entity));
    }
    entity
}

/// Destroys an effect: its parts go with it ([`PartOf`]), the nodes on the owner's hooks among them.
pub(crate) fn end(commands: &mut Commands, entity: Entity) {
    if let Ok(mut e) = commands.get_entity(entity) {
        e.try_despawn();
    }
}

/// A burst event's arming: the emitters core's `trigger_emitter_burst` (0x00549800) picks by their emit type and their
/// item's name are armed (their +0x410).
fn arm_bursts(emitters: &mut [EmitterSim], asset: &EffectAsset, name: &str) {
    let items = &asset.effect.items;
    let named = emitters.iter().map(|sim| {
        let item = &items[sim.item()];
        (item.emitter.as_ref().map_or(0, |e| e.kind), item.name.as_str())
    });
    let armed: Vec<usize> = paragon_core::rendering::visual_effect::clip::trigger_emitter_burst(named, name).collect();
    for at in armed {
        emitters[at].arm_burst();
    }
}

/// Moves each effect's phase on by the frame's step and puts its clip's values on its nodes and
/// emitters; fires its clip's events. The step is the engine's (at most 0.1 s), none while the
/// game is paused unless the row animates when paused (PauseAnimate).
pub(crate) fn advance_effects(
    mut commands: Commands,
    animation: Res<Time<crate::frame::Animation>>,
    mut effects: Query<(Entity, &mut VisualEffect)>,
    mut transforms: Query<&mut Transform>,
    drawn: Query<&MeshMaterial3d<DaoVfxMesh>>,
    mut mesh_materials: ResMut<Assets<DaoVfxMesh>>,
) {
    for (entity, mut effect) in &mut effects {
        // The owner gone (destroyed: 0x0079EC20 ends its effects at once).
        if transforms.get(effect.root).is_err() {
            end(&mut commands, entity);
            continue;
        }
        // The real clock's for a PauseAnimate row (`LoadFromRow` 0x007EA550 gives its model flag 0x2000, 0x007EA9CA;
        // 0x005502D0) or a model given the flag (the paperdoll's copies, 0x007B8BD2), else the game's.
        let real_clock = effect.asset.row.pause_animate
            || effect.object_flags & paragon_core::rendering::scene_object::PAUSE_ANIMATE != 0;
        let step = object_delta(&animation, real_clock);
        effect.step = step;
        match effect.life.phase() {
            Phase::Done => {
                end(&mut commands, entity);
                continue;
            }
            // Unstarted: no clip is playing, so none blends and none ends.
            Phase::Unstarted => continue,
            _ => {}
        }
        let asset = effect.asset.clone();
        // An instant effect made temporary runs out (AgeEffect 0x007A0B9E, its end 0x007A0A90).
        if let Some(left) = effect.stop_after.as_mut() {
            *left -= step;
            if *left <= 0.0 {
                effect.stop_after = None;
                effect.removed = true;
                if stop(&mut commands, entity, &mut effect) {
                    continue;
                }
            }
        }
        // A frame's weights move before its times (0x00546B90: 0x100, then 1), by the rate (0x008151F0); a clip at no
        // weight is out of the blend (0x008149D0).
        effect.weight = (effect.weight + BLEND_RATE * step).min(1.0);
        let fading = effect.leaving.as_mut().map(|l| {
            l.weight -= BLEND_RATE * step;
            l.time += step;
            l.weight
        });
        if fading.is_some_and(|w| w <= 0.0) {
            effect.leaving = None;
        }
        let before = effect.time;
        effect.time += step;
        let mut fired: Vec<&str> = Vec::new();
        if let Some(clip) = clip_of_phase(&asset, effect.life.phase())
            && step > 0.0
        {
            // The events the step passes; one at the phase's start with its first step.
            fired.extend(
                clip.events
                    .iter()
                    .filter(|(at, _)| *at > before && *at <= effect.time || (before == 0.0 && *at == 0.0))
                    .map(|(_, name)| name.as_str()),
            );
        }
        if let Some(clip) = clip_of_phase(&asset, effect.life.phase())
            && effect.time >= clip.length
        {
            // The clip's end (the animation system's event 13), which core's phases answer
            // (`DestroyEffectIfFinished` 0x0079E3A0).
            match effect.life.clip_ended() {
                ClipEnd::Loops => {
                    // The events at the duration's start fire again.
                    effect.time -= clip.length;
                    let t = effect.time;
                    fired.extend(
                        clip.events
                            .iter()
                            .filter(|(at, _)| *at <= t)
                            .map(|(_, name)| name.as_str()),
                    );
                }
                // The clips a phase leaves behind stop outright (0x007EAC30); its own starts at the blend rate.
                ClipEnd::Entered(_) => {
                    effect.time = 0.0;
                    effect.weight = (BLEND_RATE * step).min(1.0);
                }
                ClipEnd::Destroyed => {
                    end(&mut commands, entity);
                    continue;
                }
            }
        }
        for name in fired {
            arm_bursts(&mut effect.emitters, &asset, name);
        }
        // The active clips, heaviest last as the tree's list has them: the cessation over the fading duration.
        let mut active: Vec<(&PhaseClip, f32, f32)> = Vec::with_capacity(2);
        if let (Some(l), Some(clip)) = (&effect.leaving, clip_of_phase(&asset, Phase::Duration)) {
            active.push((clip, clip.quantised(l.time % clip.length), l.weight));
        }
        if let Some(clip) = clip_of_phase(&asset, effect.life.phase())
            && effect.weight > 0.0
        {
            active.push((clip, clip.quantised(effect.time), effect.weight));
        }
        for &(clip, _, _) in &active {
            for c in &clip.channels {
                if !effect.bound.contains(&(c.item, c.parameter)) {
                    effect.bound.push((c.item, c.parameter));
                }
            }
        }
        // Each bound channel, its controller's value from the active clips (core's `channel_value`: 0x00544F30, 0x00544410),
        // a normal clip that does not key it counting as the channel's rest, as nothing active does: so a phase's values do
        // not outlast it (#237).
        for at in 0..effect.bound.len() {
            let (item, parameter) = effect.bound[at];
            // The field the item's node answers for the tag (`ObjectNode::GetExportValue` 0x0055DBE0), where the tag is
            // none of its kind's own.
            let field = get_export_value(parameter);
            // A GOB or box tag is the effect object's field, not the node's (0x0055DC14 to 0x0055DC51): no node moves by
            // it. The object's place and turn are its attachment's, which sets both again at each update before the
            // nodes are made (`ObjectAttachDependency::Update` 0x00568ECB, 0x00568EDE), as the root's parent places it
            // here; its scale and box are not driven (left: core's `get_export_value`).
            if matches!(field, Some(ExportValue::Object(_))) {
                continue;
            }
            let rest = rest_value(&effect, item, parameter);
            let keyed: Vec<_> = active
                .iter()
                .map(|&(clip, t, w)| (clip.value(item, parameter, t), w, clip.sampling))
                .collect();
            let value = channel_value(parameter, rest, &keyed);
            if let Some(ExportValue::Node(field)) = field {
                let Some(&first) = effect.nodes.get(item) else {
                    continue;
                };
                let rest = effect.rest[item];
                let copies = effect.extra_nodes.iter().filter(|n| n.0 == item).map(|n| n.2);
                for node in std::iter::once(first).chain(copies) {
                    if let Ok(mut transform) = transforms.get_mut(node) {
                        match field {
                            NodeField::Rotation => transform.rotation = Quat::from_array(value).normalize(),
                            // A key is the node's scale (+0x110).
                            NodeField::Scale => transform.scale = Vec3::new(value[0], value[1], value[2]),
                            // A translation key is an offset from the node's rest (core's Clip.h).
                            NodeField::Translation => {
                                transform.translation = rest.translation + Vec3::new(value[0], value[1], value[2]);
                            }
                        }
                    }
                }
                continue;
            }
            match parameter {
                tag::REMOTE_TINT | tag::REMOTE_FALLOFF | tag::REMOTE_ALPHA => {
                    use paragon_core::rendering::remote_material::{RemoteMaterialField, get_remote_material_field};
                    if let Some((r, field)) = get_remote_material_field(effect.remote.as_mut(), parameter) {
                        match field {
                            RemoteMaterialField::Tint => r.tint = value,
                            RemoteMaterialField::FresnelFalloff => r.falloff = value[0],
                            RemoteMaterialField::Alpha => r.alpha = value[0],
                        }
                    }
                }
                tag::LIGHT_COLOUR | tag::LIGHT_RADIUS => {
                    drive_lights(&mut effect.lights, item, parameter, value);
                }
                tag::MATERIAL_COLOUR => {
                    drive_material_colour(
                        &mut commands,
                        &mut effect.vfx_meshes,
                        item,
                        value,
                        &drawn,
                        &mut mesh_materials,
                    );
                }
                parameter => {
                    for e in effect.emitters.iter_mut().filter(|e| e.item() == item) {
                        e.set_live(parameter, value);
                    }
                }
            }
        }
    }
}

/// The clip a phase plays in an effect's tree, where it has one.
pub(crate) fn clip_of_phase(asset: &EffectAsset, phase: Phase) -> Option<&PhaseClip> {
    asset.phases[phase.clip_slot()?].as_ref()
}

/// A channel's rest (the first word of its entry, 0x00544410): what it drives as the model gives it. A translation's
/// is no offset. A tag of the effect object's (`ObjectNode::GetExportValue` 0x0055DBE0: GOB and box tags) has none here:
/// it is not a node's, and [`advance_effects`] drives nothing by it.
fn rest_value(effect: &VisualEffect, item: usize, parameter: u32) -> [f32; 4] {
    let model = &effect.asset.effect;
    match parameter {
        tag::ROTATION => effect.rest[item].rotation.to_array(),
        tag::TRANSLATION => [0.0; 4],
        tag::SCALE => effect.rest[item].scale.extend(0.0).to_array(),
        tag::REMOTE_TINT => model.remote_material.map_or([0.0; 4], |r| r.tint),
        tag::REMOTE_FALLOFF => [model.remote_material.map_or(1.0, |r| r.falloff), 0.0, 0.0, 0.0],
        tag::REMOTE_ALPHA => [model.remote_material.map_or(0.0, |r| r.alpha), 0.0, 0.0, 0.0],
        tag::LIGHT_COLOUR => model.items[item].light.as_ref().map_or([0.0; 4], |l| l.colour),
        tag::LIGHT_RADIUS => [
            model.items[item].light.as_ref().map_or(0.0, |l| l.radius),
            0.0,
            0.0,
            0.0,
        ],
        // A VFX mesh node's colour as it was made (0x0057D010); an item that is none binds nothing (0x0055DBE9).
        tag::MATERIAL_COLOUR => effect
            .asset
            .meshes
            .iter()
            .find(|m| m.item == item)
            .and_then(|m| m.material_colour)
            .unwrap_or(WHITE),
        // An emitter's value as its blueprint gives it (`LoadLiveParametersFromBlueprint` 0x0053EEB0).
        parameter => effect.asset.emitter(item).map_or([0.0; 4], |e| {
            paragon_core::rendering::emitter::sim::Live::of(e).value(parameter)
        }),
    }
}

/// `VfxManager::SyncEffectToOwner` (0x0079D580) each update, for every effect that follows its owner
/// ([`VisualEffect::follows`]): core's `follow_owner` gives its place in the level, its owner's position and, unless its
/// row is `FixedOrientation`, its owner's orientation (a fixed one keeps the orientation an effect is made with,
/// `UNTURNED`). The effect's root stays its owner's child, so it moves with its owner in the same frame; it is given the
/// local transform that puts it at that place at its own scale, so neither the owner's scale nor a turn of a fixed row's
/// owner reaches it. Run before the transforms are propagated, after everything that moves an owner.
pub(crate) fn follow_owners(
    effects: Query<&VisualEffect>,
    mut transforms: ParamSet<(TransformHelper, Query<&mut Transform>)>,
    roots: Query<Entity, With<crate::world::level::LevelRoot>>,
) {
    use crate::vector::{ToCore, ToGlam};
    use paragon_core::rendering::visual_effect::placement::{Place, UNTURNED, follow_owner};
    let Ok(level_root) = roots.single() else { return };
    let mut placed: Vec<(Entity, Transform)> = Vec::new();
    {
        let helper = transforms.p0();
        let Ok(level) = helper.compute_global_transform(level_root) else {
            return;
        };
        let to_level = level.affine().inverse();
        for effect in &effects {
            let Some(fixed_orientation) = effect.follows else {
                continue;
            };
            let Ok(owner) = helper.compute_global_transform(effect.owner) else {
                continue;
            };
            let owner_in_level = to_level * owner.affine();
            let (_, turn, at) = owner_in_level.to_scale_rotation_translation();
            let owner_place = Place {
                position: at.core(),
                orientation: (turn * Vec3::Y).core(),
            };
            let made = Place {
                position: owner_place.position,
                orientation: UNTURNED,
            };
            let place = follow_owner(made, owner_place, fixed_orientation);
            let rotation = if place.orientation == owner_place.orientation {
                turn
            } else {
                Quat::from_rotation_arc(Vec3::Y, place.orientation.glam().normalize())
            };
            let in_level = bevy::math::Affine3A::from_scale_rotation_translation(
                Vec3::splat(effect.scale),
                rotation,
                place.position.glam(),
            );
            let local = owner_in_level.inverse() * in_level;
            placed.push((effect.root, Transform::from_matrix(Mat4::from(local))));
        }
    }
    let mut writes = transforms.p1();
    for (root, local) in placed {
        if let Ok(mut transform) = writes.get_mut(root)
            && *transform != local
        {
            *transform = local;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use daolib_sys::{Effect, EffectRow};

    const CAST: Phase = Phase::Cast;
    const IMPACT: Phase = Phase::Impact;
    const DURATION: Phase = Phase::Duration;
    const CESSATION: Phase = Phase::Cessation;
    const DONE: Phase = Phase::Done;

    /// The life of an effect of `asset` in `phase`: placed, then advanced as far (an effect whose tree lacks the phase
    /// stops at the first it has past it); held, unstarted.
    fn life_at(asset: &EffectAsset, phase: Phase, held: bool) -> EffectLife {
        let mut life = life_of(asset, held);
        if held {
            return life;
        }
        while life.phase() < phase {
            life.advance();
        }
        life
    }

    /// Holds the effect `entity` unstarted, as a held placement leaves it.
    fn hold(world: &mut World, entity: Entity) {
        let mut effect = world.get_mut::<VisualEffect>(entity).expect("the effect");
        effect.life = life_of(&effect.asset, true);
    }

    fn clip(seconds: f32) -> Option<PhaseClip> {
        Some(PhaseClip {
            length: seconds.max(1e-3),
            seconds,
            channels: Vec::new(),
            events: Vec::new(),
            sampling: Default::default(),
        })
    }

    fn asset(phases: [Option<PhaseClip>; 4]) -> EffectAsset {
        EffectAsset {
            row: EffectRow::default(),
            tint: None,
            effect: Effect::default(),
            emitters: Vec::new(),
            phases,
            materials: Vec::new(),
            splat_materials: Vec::new(),
            meshes: Vec::new(),
        }
    }

    fn effect_with(items: Vec<daolib_sys::EffectItem>) -> VisualEffect {
        let mut a = asset([None, None, None, None]);
        a.effect.items = items;
        let n = a.effect.items.len();
        // The effect's own entities, made as a world makes them: its nodes, its root and the object it is on.
        let mut world = World::new();
        let nodes: Vec<Entity> = (0..n).map(|_| world.spawn_empty().id()).collect();
        let root = world.spawn_empty().id();
        let owner = world.spawn_empty().id();
        let life = life_at(&a, DURATION, false);
        VisualEffect {
            asset: Arc::new(a),
            life,
            presimulate: 0.0,
            time: 0.0,
            weight: 1.0,
            leaving: None,
            bound: Vec::new(),
            followed: Vec::new(),
            stop_after: None,
            removed: false,
            remote_attached: false,
            remote_removed: false,
            key: None,
            follows: None,
            nodes,
            extra_nodes: Vec::new(),
            rest: vec![Transform::IDENTITY; n],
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
            anchor: None,
            remote: None,
        }
    }

    /// GetExportValue (0x0053C890): a point light's tags 24 and 25 rest at its model light's colour and radius where no
    /// clip keys them; an item that is no light has nothing there.
    #[test]
    fn a_point_lights_colour_and_radius_rest_at_its_models() {
        let light = daolib_sys::EffectItem {
            kind: "nplt".into(),
            light: Some(daolib_sys::EffectLight {
                colour: [0.5, 0.25, 1.0, 1.0],
                radius: 6.0,
                ..Default::default()
            }),
            ..Default::default()
        };
        let effect = effect_with(vec![light, daolib_sys::EffectItem::default()]);
        assert_eq!(rest_value(&effect, 0, tag::LIGHT_COLOUR), [0.5, 0.25, 1.0, 1.0]);
        assert_eq!(rest_value(&effect, 0, tag::LIGHT_RADIUS), [6.0, 0.0, 0.0, 0.0]);
        assert_eq!(rest_value(&effect, 1, tag::LIGHT_COLOUR), [0.0; 4]);
        assert_eq!(rest_value(&effect, 1, tag::LIGHT_RADIUS), [0.0; 4]);
    }

    /// An effect mesh's material, drawn under Direct3D's default state, its aur_vExternalColor `colour`.
    fn vfx_mesh_material(colour: [f32; 4]) -> DaoVfxMesh {
        use crate::render::material::effects::DaoVfxMeshParams;
        use daolib_sys::{RenderState, SAMPLER_STAGES, SAMPLER_STATE_COUNT, STATE_COUNT};
        DaoVfxMesh {
            params: DaoVfxMeshParams {
                user_colour: Vec4::ONE,
                external_colour: Vec4::from_array(colour),
                fog_colour: Vec4::ZERO,
                misc: Vec4::ZERO,
                family: Vec4::ZERO,
            },
            decal: Handle::default(),
            state: crate::render::state::draw(&RenderState {
                device: [None; STATE_COUNT],
                samplers: [[None; SAMPLER_STATE_COUNT]; SAMPLER_STAGES],
            }),
        }
    }

    /// The model's VFX mesh node on item 0 at `colour`, drawn with `material`.
    fn vfx_mesh(material: Handle<DaoVfxMesh>, colour: [f32; 4]) -> crate::render::vfx::asset::EffectMesh {
        crate::render::vfx::asset::EffectMesh {
            item: 0,
            mesh: Handle::default(),
            material,
            material_colour: Some(colour),
        }
    }

    /// `ObjectNodeVFXMesh::GetExportValue` (0x00559FC0): tag 36 rests at the VFX mesh node's own colour, its +0x1D0 as
    /// `Instantiate` (0x0057D010) copied it from the blueprint's MMHMeshMaterialColor; an item with no VFX mesh binds nothing
    /// (`ObjectNode::GetExportValue` answers none above tag 27, 0x0055DBE9), and is left at white.
    #[test]
    fn a_vfx_meshs_material_colour_rests_at_its_nodes() {
        let mut effect = effect_with(vec![
            daolib_sys::EffectItem::default(),
            daolib_sys::EffectItem::default(),
        ]);
        let colour = [0.25, 0.5, 0.75, 0.5];
        Arc::get_mut(&mut effect.asset).expect("the effect's own asset").meshes =
            vec![vfx_mesh(Handle::default(), colour)];
        assert_eq!(rest_value(&effect, 0, tag::MATERIAL_COLOUR), colour);
        assert_eq!(rest_value(&effect, 1, tag::MATERIAL_COLOUR), WHITE);
    }

    /// The AoE indicator's case (fxg_aoe_p's Indicator, a VFX mesh node exporting `indicator_materialcolor`, tag 36): its
    /// clip's MaterialColor is the node's colour (`ObjectNodeVFXMesh::GetExportValue` 0x00559FC0), which each draw gives the
    /// shader (`RenderPasses` 0x0055AAD0, the submission's +0xD0). The node's colour is its own: the material it shared with
    /// every node of its material object keeps the model's colour.
    #[test]
    fn a_clips_material_colour_colours_its_vfx_mesh() {
        let rest = [0.25, 0.5, 0.75, 1.0];
        let mut ecs = World::new();
        ecs.insert_resource(Time::<crate::frame::Animation>::default());
        let mut materials = Assets::<DaoVfxMesh>::default();
        let shared = materials.add(vfx_mesh_material(rest));
        ecs.insert_resource(materials);
        let mut made = asset([None, None, keyed(&[(0, tag::MATERIAL_COLOUR)]), None]);
        made.effect.items = vec![daolib_sys::EffectItem {
            kind: "mshh".into(),
            ..Default::default()
        }];
        made.meshes = vec![vfx_mesh(shared.clone(), rest)];
        let owner = ecs.spawn(Transform::IDENTITY).id();
        let level_root = ecs.spawn_empty().id();
        let mut meshes = Assets::<Mesh>::default();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        let entity = {
            let mut commands = Commands::new(&mut queue, &ecs);
            let effect = crate::render::vfx::start::spawn_effect(
                &mut commands,
                &mut meshes,
                Arc::new(made),
                owner,
                &[],
                level_root,
                None,
                1.0,
            );
            spawn_visual(&mut commands, (), effect)
        };
        queue.apply(&mut ecs);
        assert_eq!(effect(&mut ecs, entity).life.phase(), DURATION);
        let drawing = effect(&mut ecs, entity).vfx_meshes[0].entity;
        run(&mut ecs, 0.1, 1);
        let own = ecs
            .get::<MeshMaterial3d<DaoVfxMesh>>(drawing)
            .expect("its material")
            .0
            .clone();
        assert_ne!(own, shared, "its own material");
        let materials = ecs.resource::<Assets<DaoVfxMesh>>();
        let keyed_colour = Vec4::new(1.0, 2.0, 3.0, 0.0);
        assert_eq!(materials.get(&own).expect("made").params.external_colour, keyed_colour);
        assert_eq!(
            materials.get(&shared).expect("kept").params.external_colour,
            Vec4::from_array(rest)
        );
    }

    /// A clip of `seconds` with a burst event for every burst emitter at its start.
    fn bursting(seconds: f32) -> Option<PhaseClip> {
        Some(PhaseClip {
            events: vec![(0.0, String::new())],
            ..clip(seconds).unwrap()
        })
    }

    /// An effect of `phases` placed on an owner (placed held where `hold`), with one burst emitter's sim on its one item, so
    /// a clip's event at its start is seen as the emitter armed. Answers the world and the effect's entity.
    fn placed(phases: [Option<PhaseClip>; 4], hold: bool) -> (World, Entity) {
        let emitter = daolib_sys::Emitter {
            kind: 1,
            ..Default::default()
        };
        let mut made = asset(phases);
        made.effect.items = vec![daolib_sys::EffectItem {
            emitter: Some(emitter.clone()),
            ..Default::default()
        }];
        let mut ecs = World::new();
        ecs.insert_resource(Time::<crate::frame::Animation>::default());
        ecs.init_resource::<Assets<DaoVfxMesh>>();
        let owner = ecs.spawn(Transform::IDENTITY).id();
        let level_root = ecs.spawn_empty().id();
        let mut meshes = Assets::<Mesh>::default();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        let entity = {
            let mut commands = Commands::new(&mut queue, &ecs);
            let mut effect = crate::render::vfx::start::spawn_effect(
                &mut commands,
                &mut meshes,
                Arc::new(made),
                owner,
                &[],
                level_root,
                None,
                1.0,
            );
            effect.life = life_of(&effect.asset, hold);
            spawn_visual(&mut commands, (), effect)
        };
        queue.apply(&mut ecs);
        effect(&mut ecs, entity)
            .emitters
            .push(EmitterSim::bare(0, &crate::render::vfx::emitter::blueprint(&emitter)));
        (ecs, entity)
    }

    /// An effect's and a trail's step shall be the animation manager's game step of the frame, the frame clock's step capped
    /// at 0.1 s and scaled by the frame's time scale, and none while the manager is paused; a PauseAnimate row's shall be
    /// the manager's pause-independent step, which runs on under the pause. [`Object::GetFrameDelta` 0x005502D0 (flag
    /// 0x2000); `AnimationManager::GetFrameDelta` 0x00810340; `AnimationManager::Update` 0x0080E280]
    #[test]
    fn an_effects_step_is_the_animation_managers_and_a_pause_animate_rows_runs_on_under_the_pause() {
        /// Fixture: a frame's step on the frame clock, and a stall longer than the cap.
        const FRAME: f32 = 0.05;
        const STALL: f32 = 0.5;
        /// Fixture: a deathblow's slow motion.
        const HALF: f32 = 0.5;
        let near = |a: f32, b: f32| (a - b).abs() < 1e-7;
        let mut clock = Time::<crate::frame::Animation>::default();
        crate::frame::step_animation_clock(&mut clock, FRAME, HALF, false);
        assert!(near(object_delta(&clock, false), FRAME * HALF), "the game step, scaled");
        assert!(
            near(object_delta(&clock, true), FRAME * HALF),
            "PauseAnimate: the same step running"
        );
        crate::frame::step_animation_clock(&mut clock, STALL, HALF, true);
        assert_eq!(object_delta(&clock, false), 0.0, "paused: no game step");
        assert!(
            near(
                object_delta(&clock, true),
                paragon_core::app::time_scale::ANIMATION_STEP_MAX * HALF
            ),
            "PauseAnimate under the pause: the capped step, scaled"
        );
    }

    /// The animation manager's update for a frame of `seconds` at speed 1, the game running (`AnimationManager::Update`
    /// 0x0080E280, its step capped at 0.1 s).
    fn animation_frame(ecs: &mut World, seconds: f32) {
        crate::frame::step_animation_clock(
            &mut ecs.resource_mut::<Time<crate::frame::Animation>>(),
            seconds,
            1.0,
            false,
        );
    }

    /// `count` frames of `seconds` each through [`advance_effects`].
    fn run(ecs: &mut World, seconds: f32, count: usize) {
        use bevy::ecs::system::RunSystemOnce;
        for _ in 0..count {
            animation_frame(ecs, seconds);
            ecs.run_system_once(advance_effects).expect("the update");
        }
    }

    fn effect(ecs: &mut World, entity: Entity) -> Mut<'_, VisualEffect> {
        ecs.get_mut::<VisualEffect>(entity).expect("the effect")
    }

    /// `FinishPlacement` (0x0079D9F0) advances an effect not placed held (`AdvancePhase` 0x007EAC30 from phase 0, CALL
    /// 0x0079DA7B) into the first phase its tree has: its cast where it has one, else the next it has; and that phase plays
    /// from its start (its event there fires with the first step).
    #[test]
    fn finish_placement_advances_an_effect_into_its_first_phase() {
        let (mut ecs, entity) = placed([bursting(1.0), clip(1.0), None, None], false);
        assert_eq!(effect(&mut ecs, entity).life.phase(), CAST);
        run(&mut ecs, 0.1, 1);
        assert!(effect(&mut ecs, entity).emitters[0].is_armed());
        let (mut ecs, entity) = placed([None, clip(1.0), clip(1.0), None], false);
        assert_eq!(effect(&mut ecs, entity).life.phase(), IMPACT);
        let (mut ecs, entity) = placed([None, None, clip(1.0), None], false);
        assert_eq!(effect(&mut ecs, entity).life.phase(), DURATION);
    }

    /// `FinishPlacement` does not advance an effect placed held (+0x448 1: 0x0079DA72-0x0079DA79): it is in no phase, so no
    /// clip of it plays: its cast's event at the start does not fire, and it does not move on past its cast's length.
    #[test]
    fn finish_placement_leaves_a_held_effect_in_no_phase() {
        let (mut ecs, entity) = placed([bursting(0.3), clip(1.0), None, None], true);
        run(&mut ecs, 0.1, 10);
        let made = effect(&mut ecs, entity);
        assert_eq!(made.life.phase(), Phase::Unstarted);
        assert!(!made.emitters[0].is_armed());
    }

    /// A held effect placed is marked placed with its phase still 0 (0x0079DA87), so `StartHeldEffect` (0x0079D810) advances
    /// it into its first phase from that phase's start: however long it waited, its cast's event at the start then fires and
    /// the cast plays its whole length before the effect moves on.
    #[test]
    fn start_held_effect_enters_the_first_phase_from_its_start() {
        let (mut ecs, entity) = placed([bursting(0.35), clip(1.0), None, None], true);
        run(&mut ecs, 0.1, 10);
        start_held_effect(&mut effect(&mut ecs, entity));
        {
            let made = effect(&mut ecs, entity);
            assert_ne!(made.life.phase(), Phase::Unstarted);
            assert_eq!(made.life.phase(), CAST);
            assert_eq!(made.time, 0.0);
        }
        run(&mut ecs, 0.1, 1);
        assert!(effect(&mut ecs, entity).emitters[0].is_armed());
        run(&mut ecs, 0.1, 2);
        assert_eq!(effect(&mut ecs, entity).life.phase(), CAST);
        run(&mut ecs, 0.1, 1);
        assert_eq!(effect(&mut ecs, entity).life.phase(), IMPACT);
    }

    /// `StartHeldEffect` on an effect already in a phase (0x0079D827: its phase is not 0) does nothing: it is neither moved
    /// on nor started over.
    #[test]
    fn start_held_effect_leaves_a_playing_effect_as_it_is() {
        let (mut ecs, entity) = placed([bursting(1.0), clip(1.0), None, None], false);
        run(&mut ecs, 0.1, 5);
        let (phase, time) = {
            let made = effect(&mut ecs, entity);
            (made.life.phase(), made.time)
        };
        start_held_effect(&mut effect(&mut ecs, entity));
        let made = effect(&mut ecs, entity);
        assert_eq!((made.life.phase(), made.time), (phase, time));
        assert_eq!(phase, CAST);
    }

    /// `PartyPickerEntry::EndEffect` with `immediate` (0x00765400, as `SetOpeningPoses` 0x00766BA8 calls it) on an effect just
    /// placed held: `StartHeldEffect` advances it from phase 0 into its cast, then `AdvancePhase` (CALL 0x0076545C) takes it
    /// on to the next phase its tree has, so the cast is not played.
    #[test]
    fn a_held_effect_started_and_advanced_at_once_skips_its_first_phase() {
        let (mut ecs, entity) = placed([bursting(1.0), None, clip(1.0), None], true);
        {
            let mut made = effect(&mut ecs, entity);
            start_held_effect(&mut made);
            advance_phase(&mut made);
            assert_eq!(made.life.phase(), DURATION);
            assert_eq!(made.time, 0.0);
        }
        run(&mut ecs, 0.1, 1);
        let made = effect(&mut ecs, entity);
        assert_eq!(made.life.phase(), DURATION);
        assert!(!made.emitters[0].is_armed());
    }

    /// FitDurationToVisual: every branch of 0x0079FA70.
    #[test]
    fn a_visuals_length_fits_its_effect() {
        const INSTANT: i32 = 1;
        const TEMPORARY: i32 = 2;
        const PERMANENT: i32 = 3;
        let looping = asset([None, clip(1.0), clip(2.0), clip(0.5)]);
        let flash = asset([None, clip(1.0), None, clip(0.5)]);
        // Instant: temporary for its clips, unless impact-only.
        assert_eq!(fitted_duration(&looping, INSTANT, 0.0), Some((TEMPORARY, 3.0)));
        assert_eq!(fitted_duration(&flash, INSTANT, 0.0), None);
        // Lasting: only an impact-only one is cut to its clips.
        assert_eq!(fitted_duration(&looping, PERMANENT, 0.0), None);
        assert_eq!(fitted_duration(&flash, PERMANENT, 0.0), Some((TEMPORARY, 1.0)));
        // Temporary: the cessation's length early, no less than 0; impact-only no later than its clips.
        assert_eq!(fitted_duration(&looping, TEMPORARY, 10.0), Some((TEMPORARY, 9.5)));
        assert_eq!(fitted_duration(&looping, TEMPORARY, 0.2), Some((TEMPORARY, 0.0)));
        assert_eq!(fitted_duration(&flash, TEMPORARY, 10.0), Some((TEMPORARY, 0.5)));
    }

    /// An effect of `phases` at 0.7 s and weight 0.5: started and in `phase`, or (`hold`) placed held and unstarted, the
    /// exe's phase 0.
    fn playing(phases: [Option<PhaseClip>; 4], phase: Phase, hold: bool) -> VisualEffect {
        // The object it is on: an entity of its own world (the start reads neither it nor the root).
        let owner = World::new().spawn_empty().id();
        let made = asset(phases);
        let life = life_at(&made, phase, hold);
        VisualEffect {
            asset: Arc::new(made),
            life,
            presimulate: 0.0,
            time: 0.7,
            weight: 0.5,
            leaving: None,
            bound: Vec::new(),
            followed: Vec::new(),
            stop_after: None,
            removed: false,
            remote_attached: false,
            remote_removed: false,
            key: None,
            follows: None,
            nodes: Vec::new(),
            extra_nodes: Vec::new(),
            rest: Vec::new(),
            root: owner,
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
            anchor: None,
            remote: None,
        }
    }

    /// StartHeldEffect 0x0079D810: an effect placed held and unstarted (mode 3, phase 0) is advanced once (0x0079D832), into
    /// its cast (SetPhase(1), 0x007EAC40), the clip from its start.
    #[test]
    fn an_unstarted_effect_starts_at_its_cast() {
        let mut e = playing([clip(1.0), clip(1.0), clip(2.0), clip(0.5)], CAST, true);
        start_held_effect(&mut e);
        assert_eq!((e.life.phase(), e.time, e.weight), (CAST, 0.0, 0.0));
        assert_ne!(e.life.phase(), Phase::Unstarted, "started");
    }

    /// A started effect (phase not 0, JNZ at 0x0079D82E) is left as it is, so a second start does nothing more.
    #[test]
    fn a_started_effect_is_left_alone() {
        let mut e = playing([clip(1.0), clip(1.0), clip(2.0), clip(0.5)], DURATION, false);
        start_held_effect(&mut e);
        assert_eq!((e.life.phase(), e.time, e.weight), (DURATION, 0.7, 0.5));
        let mut e = playing([clip(1.0), clip(1.0), clip(2.0), clip(0.5)], CAST, true);
        start_held_effect(&mut e);
        e.time = 0.3;
        e.weight = 0.9;
        start_held_effect(&mut e);
        assert_eq!((e.life.phase(), e.time, e.weight), (CAST, 0.3, 0.9));
    }

    /// EndEffect(immediate) 0x00765400: after the start, AdvancePhase once more (0x0076545C) takes the effect past its cast
    /// to the next phase its tree has.
    #[test]
    fn an_advance_after_the_start_leaves_the_cast() {
        let mut e = playing([clip(1.0), clip(1.0), clip(2.0), clip(0.5)], CAST, true);
        start_held_effect(&mut e);
        advance_phase(&mut e);
        assert_eq!((e.life.phase(), e.time), (IMPACT, 0.0));
        let mut e = playing([clip(1.0), None, clip(2.0), clip(0.5)], CAST, true);
        start_held_effect(&mut e);
        advance_phase(&mut e);
        assert_eq!(e.life.phase(), DURATION);
    }

    /// A started effect of `phases` in `from` (at 0.7 s, weight 0.5), advanced once: the phase it enters.
    fn advanced(phases: [Option<PhaseClip>; 4], from: Phase) -> VisualEffect {
        let mut e = playing(phases, from, false);
        advance_phase(&mut e);
        e
    }

    /// AdvancePhase 0x007EAC30 from phase 0: SetPhase(1) succeeding at 0x007EAC40, the cast.
    #[test]
    fn advance_phase_starts_an_unstarted_effect_at_its_cast() {
        let mut e = playing([clip(1.0), clip(1.0), clip(2.0), clip(0.5)], DURATION, true);
        advance_phase(&mut e);
        assert_eq!(e.life.phase(), CAST);
    }

    /// StopPhaseAnimation(500, 502) (0x007EAC68, 0x007EACA0, 0x007EACAC, 0x007EACE5, 0x007EACF1): the cast's and the
    /// impact's clips stop outright, nothing of them left fading, whichever phase is entered.
    #[test]
    fn advance_phase_stops_the_cast_and_impact_outright() {
        for (phases, from) in [
            ([clip(1.0), clip(1.0), clip(2.0), clip(0.5)], CAST),
            ([clip(1.0), clip(1.0), clip(2.0), clip(0.5)], IMPACT),
            ([clip(1.0), None, None, clip(0.5)], CAST),
            ([clip(1.0), clip(1.0), None, clip(0.5)], IMPACT),
        ] {
            assert!(advanced(phases, from).leaving.is_none());
        }
    }

    /// FadeOutPhaseAnimation(501) 0x007EACFD: the duration's clip, left for the cessation, fades from the time and weight it
    /// had.
    #[test]
    fn advance_phase_fades_the_duration_into_the_cessation() {
        let e = advanced([clip(1.0), clip(1.0), clip(2.0), clip(0.5)], DURATION);
        let leaving = e.leaving.as_ref().expect("the duration fades");
        assert_eq!((leaving.time, leaving.weight), (0.7, 0.5));
    }

    /// The fade is the update's: SetWeightById(501, 0, 3.0) 0x007E99DF, the duration's weight falling at the blend rate a
    /// frame while the cessation's rises.
    #[test]
    fn the_duration_left_by_advance_phase_fades_at_the_blend_rate() {
        let (mut world, entity) = world_playing([None, None, clip(2.0), clip(5.0)], DURATION, 0.5);
        advance_phase(&mut world.get_mut::<VisualEffect>(entity).unwrap());
        step_clocks(&mut world);
        frame(&mut world);
        let e = effect_of(&world, entity);
        assert_eq!(e.life.phase(), CESSATION);
        assert_eq!(e.weight, BLEND_RATE * STEP);
        let leaving = e.leaving.as_ref().expect("the duration still fades");
        assert_eq!((leaving.time, leaving.weight), (0.7 + STEP, 0.5 - BLEND_RATE * STEP));
    }

    /// SetPhase 0x007EAB50 to PlayPhaseAnimation 0x007E9950: the phase entered plays its clip from its start, from no
    /// weight.
    #[test]
    fn advance_phase_plays_the_phase_entered_from_its_start() {
        for from in [CAST, IMPACT, DURATION] {
            let e = advanced([clip(1.0), clip(1.0), clip(2.0), clip(0.5)], from);
            assert_eq!((e.time, e.weight), (0.0, 0.0));
        }
    }

    /// 0x007EAD19: the phase entered is the effect's (+0x444), and it is started from then on.
    #[test]
    fn advance_phase_leaves_the_effect_started_in_the_phase_entered() {
        let mut e = playing([clip(1.0), clip(1.0), clip(2.0), clip(0.5)], CAST, true);
        advance_phase(&mut e);
        assert_ne!(e.life.phase(), Phase::Unstarted);
        advance_phase(&mut e);
        assert_eq!(e.life.phase(), IMPACT);
    }

    /// A clip 2 s long keying each of `channels` (item, tag) with one key.
    fn keyed(channels: &[(usize, u32)]) -> Option<PhaseClip> {
        Some(PhaseClip {
            length: 2.0,
            seconds: 2.0,
            channels: channels
                .iter()
                .map(|&(item, parameter)| paragon_core::animation::controllers::Channel {
                    item,
                    parameter,
                    keys: vec![(0.0, [1.0, 2.0, 3.0, 0.0])],
                })
                .collect(),
            events: Vec::new(),
            sampling: Default::default(),
        })
    }

    /// A world with the clocks stopped (a frame of no step moves no weight) holding an effect of `phases` in `phase` at
    /// `weight` on a placed owner.
    fn world_playing(phases: [Option<PhaseClip>; 4], phase: Phase, weight: f32) -> (World, Entity) {
        let mut world = World::new();
        world.insert_resource(Time::<crate::frame::Animation>::default());
        world.init_resource::<Assets<DaoVfxMesh>>();
        let owner = world.spawn(Transform::default()).id();
        let mut effect = playing(phases, phase, false);
        effect.root = owner;
        effect.owner = owner;
        effect.weight = weight;
        let entity = world.spawn(effect).id();
        (world, entity)
    }

    /// A frame of the effects' update (UpdateWeights 0x00814340 and what follows it).
    fn frame(world: &mut World) {
        use bevy::ecs::system::RunSystemOnce;
        world.run_system_once(advance_effects).expect("the system runs");
    }

    fn bound(world: &World, entity: Entity) -> Vec<(usize, u32)> {
        world
            .get::<VisualEffect>(entity)
            .expect("the effect plays on")
            .bound
            .clone()
    }

    /// StopEffect 0x0079E3E0 (not immediate) on the effect `entity`: whether it went; its commands applied.
    fn stopped(world: &mut World, entity: Entity) -> bool {
        use bevy::ecs::system::RunSystemOnce;
        world
            .run_system_once(move |mut commands: Commands, mut q: Query<&mut VisualEffect>| {
                let mut effect = q.get_mut(entity).expect("the effect is there");
                stop(&mut commands, entity, &mut effect)
            })
            .expect("the system runs")
    }

    fn effect_of(world: &World, entity: Entity) -> &VisualEffect {
        world.get::<VisualEffect>(entity).expect("the effect plays on")
    }

    /// 0x0079E3FE: an unstarted effect (phase 0) is destroyed (0x0079E44B), even with an impact-only tree or a cessation.
    #[test]
    fn an_unstarted_effect_is_destroyed() {
        for phases in [
            [None, clip(1.0), None, None],
            [clip(1.0), clip(1.0), clip(2.0), clip(0.5)],
        ] {
            let (mut world, entity) = world_playing(phases, CAST, 0.5);
            hold(&mut world, entity);
            assert!(stopped(&mut world, entity));
            assert!(world.get_entity(entity).is_err(), "destroyed");
        }
    }

    /// 0x0079E3F2: a done effect (phase 5) is destroyed, even with an impact-only tree.
    #[test]
    fn a_done_effect_is_destroyed() {
        let (mut world, entity) = world_playing([None, clip(1.0), None, None], DONE, 0.5);
        assert!(stopped(&mut world, entity));
        assert!(world.get_entity(entity).is_err(), "destroyed");
    }

    /// 0x0079E409: GetStopMode 1 (an impact, no duration of any length) leaves the effect to play out, untouched.
    #[test]
    fn an_impact_only_effect_plays_out() {
        for phases in [
            [None, clip(1.0), None, clip(0.5)],
            [None, clip(1.0), clip(0.0), clip(0.5)],
        ] {
            let (mut world, entity) = world_playing(phases, IMPACT, 0.5);
            assert!(!stopped(&mut world, entity));
            let e = effect_of(&world, entity);
            assert_eq!(
                (e.life.phase(), e.time, e.weight, e.life.is_stopping()),
                (IMPACT, 0.7, 0.5, false)
            );
            assert!(e.leaving.is_none());
        }
    }

    /// 0x0079E40E: an effect in its cessation (phase 4) is left as it is.
    #[test]
    fn an_effect_in_its_cessation_is_left_alone() {
        let (mut world, entity) = world_playing([clip(1.0), clip(1.0), clip(2.0), clip(0.5)], CESSATION, 0.5);
        assert!(!stopped(&mut world, entity));
        let e = effect_of(&world, entity);
        assert_eq!((e.life.phase(), e.time, e.weight), (CESSATION, 0.7, 0.5));
    }

    /// SetPhase(4) 0x0079E43F succeeding: from the cast, impact or duration the effect enters its cessation, its clip from
    /// its start (PlayPhaseAnimation 0x007E9950), and stays.
    #[test]
    fn a_stopped_effect_enters_its_cessation() {
        for phase in [CAST, IMPACT, DURATION] {
            let (mut world, entity) = world_playing([clip(1.0), clip(1.0), clip(2.0), clip(0.5)], phase, 0.5);
            assert!(!stopped(&mut world, entity));
            let e = effect_of(&world, entity);
            assert_eq!((e.life.phase(), e.time, e.weight), (CESSATION, 0.0, 0.0));
            assert!(e.life.is_stopping());
        }
    }

    /// FadeOutPhaseAnimation(501) 0x0079E436: the duration's clip fades from where it was; StopPhaseAnimation(500, 502)
    /// 0x0079E41E, 0x0079E42A: the cast's and the impact's stop outright, nothing left fading.
    #[test]
    fn the_duration_fades_and_the_cast_and_impact_stop() {
        let phases = || [clip(1.0), clip(1.0), clip(2.0), clip(0.5)];
        let (mut world, entity) = world_playing(phases(), DURATION, 0.5);
        stopped(&mut world, entity);
        let leaving = effect_of(&world, entity).leaving.as_ref().expect("the duration fades");
        assert_eq!((leaving.time, leaving.weight), (0.7, 0.5));
        for phase in [CAST, IMPACT] {
            let (mut world, entity) = world_playing(phases(), phase, 0.5);
            stopped(&mut world, entity);
            assert!(effect_of(&world, entity).leaving.is_none());
        }
    }

    /// SetPhase(4) failing (0x0079E446: no cessation clip): the effect is destroyed (0x0079E44B).
    #[test]
    fn a_stopped_effect_without_a_cessation_is_destroyed() {
        for phase in [CAST, IMPACT, DURATION] {
            let (mut world, entity) = world_playing([clip(1.0), clip(1.0), clip(2.0), None], phase, 0.5);
            assert!(stopped(&mut world, entity));
            assert!(world.get_entity(entity).is_err(), "destroyed");
        }
    }

    /// `VfxManager::DestroyEffect` 0x0079DF10 on the effect `entity`, its commands applied.
    fn destroyed(world: &mut World, entity: Entity) {
        use bevy::ecs::system::RunSystemOnce;
        world
            .run_system_once(move |mut commands: Commands| end(&mut commands, entity))
            .expect("the system runs");
    }

    /// 0x0079DF7D: the effect's object is taken off its owner's model at once. Its nodes and root go with it, and the
    /// owner stays.
    #[test]
    fn destroy_effect_takes_the_effect_off_its_owner() {
        let (mut ecs, entity) = placed([clip(1.0), clip(1.0), clip(2.0), clip(0.5)], false);
        let (owner, parts): (Entity, Vec<Entity>) = {
            let e = effect(&mut ecs, entity);
            (e.owner, e.nodes.iter().copied().chain([e.root]).collect())
        };
        destroyed(&mut ecs, entity);
        assert!(ecs.get_entity(entity).is_err(), "destroyed");
        for part in parts {
            assert!(ecs.get_entity(part).is_err(), "its part goes with it");
        }
        assert!(ecs.get_entity(owner).is_ok(), "the owner stays");
    }

    /// 0x0079DF34: an owner the client no longer finds is not touched, and the effect is still destroyed.
    #[test]
    fn destroy_effect_without_its_owner_still_destroys_it() {
        let (mut ecs, entity) = placed([clip(1.0), clip(1.0), clip(2.0), clip(0.5)], false);
        let owner = effect(&mut ecs, entity).owner;
        ecs.despawn(owner);
        destroyed(&mut ecs, entity);
        assert!(ecs.get_entity(entity).is_err(), "destroyed");
    }

    /// 0x0079DF87: the effect leaves the active effects, so no later frame finds or steps it.
    #[test]
    fn destroy_effect_takes_the_effect_out_of_the_active_ones() {
        let (mut ecs, entity) = placed([clip(1.0), clip(1.0), clip(2.0), clip(0.5)], false);
        let (mut other_ecs, _) = placed([clip(1.0), None, None, None], false);
        destroyed(&mut ecs, entity);
        run(&mut ecs, 0.1, 3);
        let mut active = ecs.query::<&VisualEffect>();
        assert_eq!(active.iter(&ecs).count(), 0);
        // A frame with nothing destroyed keeps its effect.
        run(&mut other_ecs, 0.1, 1);
        let mut kept = other_ecs.query::<&VisualEffect>();
        assert_eq!(kept.iter(&other_ecs).count(), 1);
    }

    /// DestroyEffect sets no phase: an effect destroyed in its duration goes at once and plays no cessation, unlike
    /// StopEffect's graceful path (SetPhase(4), 0x0079E43F), which keeps it in its cessation.
    #[test]
    fn destroy_effect_plays_no_cessation() {
        let phases = || [clip(1.0), clip(1.0), clip(2.0), clip(0.5)];
        let (mut world, entity) = world_playing(phases(), DURATION, 0.5);
        destroyed(&mut world, entity);
        assert!(world.get_entity(entity).is_err(), "gone at once");
        let (mut world, entity) = world_playing(phases(), DURATION, 0.5);
        assert!(!stopped(&mut world, entity));
        assert_eq!(effect_of(&world, entity).life.phase(), CESSATION);
    }

    /// A frame's step for the phase-clip tests: 1/16 s, under the most step and exact in binary.
    const STEP: f32 = 0.0625;

    /// The clocks moved on by [`STEP`], kept for every frame after.
    fn step_clocks(world: &mut World) {
        animation_frame(world, STEP);
    }

    /// An effect at 0.7 s and weight 0.5 in its impact, moved on to its duration (SetPhase 0x007EAB50 through AdvancePhase
    /// 0x007EAC30), then `frames` frames of [`STEP`].
    fn entered_duration(frames: usize) -> VisualEffect {
        let (mut world, entity) = world_playing([None, clip(1.0), clip(5.0), None], IMPACT, 0.5);
        advance_phase(&mut world.get_mut::<VisualEffect>(entity).unwrap());
        step_clocks(&mut world);
        for _ in 0..frames {
            frame(&mut world);
        }
        let mut e = world.entity_mut(entity);
        let e = e.take::<VisualEffect>().expect("the effect plays on");
        assert_eq!(e.life.phase(), DURATION);
        e
    }

    /// PlayPhaseAnimation 0x007E9950: the phase's clip plays from its start (offset 0.0, 0x007E9980) and from no weight,
    /// whatever the clip before had.
    #[test]
    fn a_phase_clip_plays_from_its_start() {
        let e = entered_duration(0);
        assert_eq!((e.time, e.weight), (0.0, 0.0));
    }

    /// 0x007E995F: the clip fades in at the blend rate (the float 3.0 at 0x00AE7130), by the rate times each step.
    #[test]
    fn a_phase_clip_fades_in_at_the_blend_rate() {
        assert_eq!(entered_duration(1).weight, BLEND_RATE * STEP);
        assert_eq!(entered_duration(2).weight, 2.0 * BLEND_RATE * STEP);
    }

    /// 0x007E997A: the fade-in's target weight is 1, reached and kept.
    #[test]
    fn a_phase_clip_fades_in_to_full_weight() {
        assert_eq!(entered_duration(6).weight, 1.0);
        assert_eq!(entered_duration(20).weight, 1.0);
    }

    /// 0x007E997C: the clip's speed is 1, its time the steps taken.
    #[test]
    fn a_phase_clip_plays_at_speed_one() {
        assert_eq!(entered_duration(1).time, STEP);
        assert_eq!(entered_duration(10).time, 10.0 * STEP);
    }

    /// AcquireTrackRow 0x0054D380: an object with no exports (0x0054D398, 0x0054D3B5) has nothing bound; its clips
    /// carry no channel an export names.
    #[test]
    fn an_object_without_exports_binds_nothing() {
        let (mut world, entity) = world_playing([None, keyed(&[]), None, None], IMPACT, 0.5);
        frame(&mut world);
        assert!(bound(&world, entity).is_empty());
    }

    /// AcquireTrackRow 0x0054D380: the entry's clip has its tracks bound to the exports (0x0054D48D), every one of them.
    #[test]
    fn a_weighted_clip_has_every_channel_bound() {
        let channels = [(0, tag::TRANSLATION), (1, tag::TRANSLATION), (1, tag::GOB_TRANSLATION)];
        let (mut world, entity) = world_playing([None, keyed(&channels), None, None], IMPACT, 0.5);
        frame(&mut world);
        assert_eq!(bound(&world, entity), channels);
    }

    /// UpdateWeights 0x008143B5: only an entry whose weight is above 0 is given a row.
    #[test]
    fn a_clip_at_no_weight_is_not_bound() {
        let channels = [(0, tag::TRANSLATION)];
        let (mut world, entity) = world_playing([None, keyed(&channels), None, None], IMPACT, 0.0);
        frame(&mut world);
        assert!(bound(&world, entity).is_empty());
    }

    /// UpdateWeights 0x008143A7-0x008143B5: the weight tested is the one the frame's step leaves, so a clip from no weight
    /// is bound the first frame it fades in.
    #[test]
    fn a_clip_is_bound_the_frame_its_weight_steps_above_zero() {
        let channels = [(0, tag::TRANSLATION)];
        let (mut world, entity) = world_playing([None, keyed(&channels), None, None], IMPACT, 0.0);
        step_clocks(&mut world);
        frame(&mut world);
        assert_eq!(effect_of(&world, entity).weight, BLEND_RATE * STEP);
        assert_eq!(bound(&world, entity), channels);
    }

    /// UpdateWeights 0x00814394-0x0081439B: an entry not active is neither stepped nor bound; an unstarted effect (the
    /// exe's phase 0) has no clip playing, so its weight stands and none of its channels is bound.
    #[test]
    fn an_unstarted_effect_steps_no_weight_and_binds_nothing() {
        let channels = [(0, tag::TRANSLATION)];
        let (mut world, entity) = world_playing([keyed(&channels), keyed(&channels), None, None], CAST, 0.5);
        hold(&mut world, entity);
        step_clocks(&mut world);
        frame(&mut world);
        assert_eq!(effect_of(&world, entity).weight, 0.5);
        assert!(bound(&world, entity).is_empty());
    }

    /// AcquireTrackRow 0x0054D48F: the entry's row is set, so the next frames (0x008143C2) bind it no more.
    #[test]
    fn a_bound_clip_is_bound_once() {
        let channels = [(0, tag::TRANSLATION), (1, tag::GOB_TRANSLATION)];
        let (mut world, entity) = world_playing([None, keyed(&channels), None, None], IMPACT, 0.5);
        frame(&mut world);
        frame(&mut world);
        frame(&mut world);
        assert_eq!(bound(&world, entity), channels);
    }

    /// AcquireTrackRow 0x0054D3D2-0x0054D429: a new entry takes a free row or a new one, so the entries bound before
    /// keep theirs; a channel both clips key is bound once.
    #[test]
    fn a_second_clip_binds_beside_the_first() {
        let impact = [(0, tag::TRANSLATION), (1, tag::TRANSLATION)];
        let duration = [(1, tag::TRANSLATION), (2, tag::GOB_TRANSLATION)];
        let (mut world, entity) = world_playing([None, keyed(&impact), keyed(&duration), None], IMPACT, 0.5);
        frame(&mut world);
        assert_eq!(bound(&world, entity), impact);
        {
            let mut e = world.get_mut::<VisualEffect>(entity).unwrap();
            advance_phase(&mut e);
            e.weight = 0.5;
        }
        frame(&mut world);
        assert_eq!(
            bound(&world, entity),
            [(0, tag::TRANSLATION), (1, tag::TRANSLATION), (2, tag::GOB_TRANSLATION)]
        );
    }

    /// Where a node starts in the gate's tests: away from its rest and from any key, so a node no controller wrote is plain.
    const UNTOUCHED: Vec3 = Vec3::new(9.0, 9.0, 9.0);

    /// `count` nodes for the effect `entity`, each at [`UNTOUCHED`] with its rest at the origin.
    fn give_nodes(world: &mut World, entity: Entity, count: usize) -> Vec<Entity> {
        let nodes: Vec<Entity> = (0..count)
            .map(|_| world.spawn(Transform::from_translation(UNTOUCHED)).id())
            .collect();
        let mut e = world.get_mut::<VisualEffect>(entity).unwrap();
        e.nodes = nodes.clone();
        e.rest = vec![Transform::default(); count];
        nodes
    }

    fn translation_of(world: &World, node: Entity) -> Vec3 {
        world.get::<Transform>(node).expect("the node is there").translation
    }

    /// AnyTrackHasKey 0x00544270, 0x00544279: no row keys any channel, so it is false for each and no controller runs
    /// (UpdateFloatController 0x00544F52): nothing is bound and no node moves.
    #[test]
    fn any_track_has_key_0x00544270_with_no_track_drives_nothing() {
        let (mut world, entity) = world_playing([None, keyed(&[]), None, None], IMPACT, 0.5);
        let nodes = give_nodes(&mut world, entity, 1);
        frame(&mut world);
        assert!(bound(&world, entity).is_empty());
        assert_eq!(translation_of(&world, nodes[0]), UNTOUCHED);
    }

    /// 0x00544294-0x005442A9: one row keying the channel makes it true, so its controller sets the node from the key.
    #[test]
    fn any_track_has_key_0x00544270_a_channel_one_clip_keys_is_driven() {
        let (mut world, entity) = world_playing([None, keyed(&[(0, tag::TRANSLATION)]), None, None], IMPACT, 0.5);
        let nodes = give_nodes(&mut world, entity, 1);
        frame(&mut world);
        assert_eq!(translation_of(&world, nodes[0]), Vec3::new(1.0, 2.0, 3.0));
    }

    /// 0x0054429E-0x005442A2: a channel no row keys is false after every row, and its controller is skipped: the node is
    /// left as it is, not put to its rest.
    #[test]
    fn any_track_has_key_0x00544270_a_channel_no_clip_keys_is_left_as_it_is() {
        let (mut world, entity) = world_playing([None, keyed(&[(0, tag::TRANSLATION)]), None, None], IMPACT, 0.5);
        let nodes = give_nodes(&mut world, entity, 2);
        frame(&mut world);
        assert!(!bound(&world, entity).contains(&(1, tag::TRANSLATION)));
        assert_eq!(translation_of(&world, nodes[1]), UNTOUCHED);
    }

    /// 0x0054428B-0x0054429C: only the channel's own slot in each row is read, so a clip keying another channel of the
    /// same node (its rotation) does not make the node's translation keyed.
    #[test]
    fn any_track_has_key_0x00544270_reads_only_the_channels_own_slot() {
        let (mut world, entity) = world_playing([None, keyed(&[(0, tag::ROTATION)]), None, None], IMPACT, 0.5);
        let nodes = give_nodes(&mut world, entity, 1);
        frame(&mut world);
        assert_eq!(bound(&world, entity), [(0, tag::ROTATION)]);
        assert_eq!(translation_of(&world, nodes[0]), UNTOUCHED);
    }

    /// 0x00544299-0x005442A0: every row is walked, so a channel keyed only by the second active clip (the cessation over
    /// the fading duration) is driven as one keyed only by the first is. Each is then the tree's mean (BlendTreeFloat
    /// 0x00544410) of its key and, for the clip not keying it, its rest: half the key at equal weights.
    #[test]
    fn any_track_has_key_0x00544270_a_key_in_any_row_drives_the_channel() {
        let duration = keyed(&[(0, tag::TRANSLATION)]);
        let cessation = keyed(&[(1, tag::TRANSLATION)]);
        let (mut world, entity) = world_playing([None, None, duration, cessation], CESSATION, 0.5);
        world.get_mut::<VisualEffect>(entity).unwrap().leaving = Some(Leaving { time: 0.0, weight: 0.5 });
        let nodes = give_nodes(&mut world, entity, 2);
        frame(&mut world);
        for node in nodes {
            assert_eq!(translation_of(&world, node), Vec3::new(0.5, 1.0, 1.5));
        }
    }

    /// FadeOutPhaseAnimation 0x007E99D0 under StopEffect (0x0079E436): the duration's weight falls by the blend rate (the
    /// 3.0 at 0x00AE7130, 0x007E99DF) each step while its time runs on, toward 0 (FLDZ 0x007E99F3), and a clip at 0 is out
    /// of the blend.
    #[test]
    fn fade_out_phase_animation_0x007e99d0_falls_to_no_weight_and_leaves_the_blend() {
        let (mut world, entity) = world_playing([None, None, clip(2.0), clip(5.0)], DURATION, 0.5);
        stopped(&mut world, entity);
        step_clocks(&mut world);
        frame(&mut world);
        frame(&mut world);
        let leaving = effect_of(&world, entity)
            .leaving
            .as_ref()
            .expect("the duration still fades");
        assert_eq!(
            (leaving.time, leaving.weight),
            (0.7 + STEP + STEP, 0.5 - BLEND_RATE * STEP - BLEND_RATE * STEP)
        );
        frame(&mut world);
        assert!(
            effect_of(&world, entity).leaving.is_none(),
            "out of the blend at no weight"
        );
        assert_eq!(effect_of(&world, entity).life.phase(), CESSATION);
    }

    /// 0x007E99D0: the fading clip still drives its channels, by its weight: the tree's mean (0x00544410) of its key at
    /// weight 3/4 and, for the cessation not keying the channel, the rest (0) at 1/4.
    #[test]
    fn fade_out_phase_animation_0x007e99d0_drives_its_channels_by_its_weight() {
        let duration = keyed(&[(0, tag::TRANSLATION)]);
        let cessation = keyed(&[(1, tag::TRANSLATION)]);
        let (mut world, entity) = world_playing([None, None, duration, cessation], CESSATION, 0.25);
        world.get_mut::<VisualEffect>(entity).unwrap().leaving = Some(Leaving {
            time: 0.0,
            weight: 0.75,
        });
        let nodes = give_nodes(&mut world, entity, 1);
        frame(&mut world);
        assert_eq!(translation_of(&world, nodes[0]), Vec3::new(0.75, 1.5, 2.25));
    }

    /// 0x007E99DD and SetWeightById 0x00A5C840: with no clip for the duration's row nothing fades, by either caller, and
    /// the cessation is entered as ever.
    #[test]
    fn fade_out_phase_animation_0x007e99d0_without_a_duration_clip_fades_nothing() {
        let phases = || [clip(1.0), None, None, clip(0.5)];
        let (mut world, entity) = world_playing(phases(), CAST, 0.5);
        assert!(!stopped(&mut world, entity));
        let e = effect_of(&world, entity);
        assert!(e.leaving.is_none());
        assert_eq!(e.life.phase(), CESSATION);
        let e = advanced(phases(), CAST);
        assert!(e.leaving.is_none());
        assert_eq!(e.life.phase(), CESSATION);
    }

    /// `ObjectNode::GetExportValue` (0x0055DBE0): a channel of a node tag (0, 1, 27) is bound to the node's own field
    /// (0x0055DBFC to 0x0055DC0C) and moves it; one of an object tag (2, 3, 4, 5, 26) is bound to a field of the node's
    /// object (the pointer read from node +0x154, 0x0055DC14 to 0x0055DC4C), so the node that exports it stays as it is.
    #[test]
    fn a_node_tag_moves_its_node_and_an_object_tag_moves_none() {
        let channels = [
            (0, tag::TRANSLATION),
            (1, tag::GOB_TRANSLATION),
            (2, tag::GOB_ROTATION),
            (3, tag::GOB_SCALE),
            (4, tag::MIN_BBOX),
            (5, tag::MAX_BBOX),
            (6, tag::SCALE),
        ];
        let (mut world, entity) = world_playing([None, keyed(&channels), None, None], IMPACT, 1.0);
        let nodes: Vec<Entity> = (0..channels.len())
            .map(|_| world.spawn(Transform::IDENTITY).id())
            .collect();
        {
            let mut effect = world.get_mut::<VisualEffect>(entity).unwrap();
            effect.nodes.clone_from(&nodes);
            effect.rest = vec![Transform::IDENTITY; nodes.len()];
        }
        frame(&mut world);
        assert_eq!(bound(&world, entity), channels, "each is bound all the same");
        let at = |item: usize| *world.get::<Transform>(nodes[item]).expect("the node");
        // The clip's one key, (1, 2, 3, 0): the node's translation from its rest, and its scale.
        assert_eq!(at(0).translation, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(at(6).scale, Vec3::new(1.0, 2.0, 3.0));
        for item in 1..=5 {
            assert_eq!(at(item), Transform::IDENTITY, "item {item}'s node is not the object");
        }
    }
}
