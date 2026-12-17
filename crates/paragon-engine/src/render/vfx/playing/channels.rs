//! Clip blending and the runtime targets of bound animation channels.

use super::lifetime::{arm_bursts, step_effect};
use super::{VisualEffect, end, object_delta};
use crate::render::frame_space::srgb_to_linear_rgba;
use crate::render::material::effects::DaoVfxMesh;
use crate::render::vfx::asset::WHITE;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::clip_set::Sampling;
use paragon_core::animation::controllers::channel_value;
use paragon_core::physics::object_node::{ExportValue, NodeField, get_export_value};
use paragon_core::rendering::emitter::tag;
use paragon_core::rendering::visual_effect::{
    clip::PhaseClip,
    phases::{CLIP_PHASES, Phase},
};
use std::num::NonZeroUsize;
use std::sync::Arc;

/// One live cutscene `PlayAnimation` clip driving a cutscene [`VisualEffect`]'s channels.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CutsceneClipSample {
    pub(crate) action: usize,
    pub(crate) sought: bool,
    pub(crate) file: String,
    pub(crate) time: f32,
    pub(crate) weight: f32,
}

/// Live cutscene animation clips for a cutscene actor's [`VisualEffect`], written by
/// `conversation::cutscene::frame_update::drawing::draw_step` and consumed by [`advance_effects`].
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub(crate) struct CutsceneVfxDrive {
    pub(crate) clips: Vec<CutsceneClipSample>,
}

/// A VFX mesh node's drawing in an effect (a node whose blueprint is a VFX mesh's, `ObjectNodeVFXMesh`): the item its
/// node is, the entity drawing its chunk, and its material of its own once a clip has driven its colour.
pub(crate) struct VfxMeshNode {
    pub(crate) item: usize,
    pub(crate) entity: Entity,
    pub(crate) own: Option<Handle<DaoVfxMesh>>,
}

/// `ObjectNodeVFXMesh::GetExportValue` (0x00559FC0): a clip's MaterialColor channel (tag 36, 0x00559FCF) is bound to
/// the VFX mesh node's own colour (+0x1D0), which each draw of the node gives its submission's +0xD0
/// (`ObjectNodeVFXMesh::RenderPasses` 0x0055AAD0), the shader's aur_vExternalColor
/// ([`crate::render::vfx::asset::EffectMesh::material_colour`]). Each node of `item` (a crust hook's copies alike)
/// takes `value`: the colour is the node's alone, so its material is made its own the first time, from the one it
/// shares with every node of its material object.
fn drive_material_colour(
    commands: &mut Commands,
    nodes: &mut [VfxMeshNode],
    item: usize,
    value: [f32; 4],
    drawn: &Query<&MeshMaterial3d<DaoVfxMesh>>,
    materials: &mut ResMut<Assets<DaoVfxMesh>>,
) -> bool {
    let colour = srgb_to_linear_rgba(Vec4::from_array(value));
    let colour_bits = colour.to_array().map(f32::to_bits);
    let mut bound = false;
    for node in nodes.iter_mut().filter(|n| n.item == item) {
        let Some(own) = &node.own else {
            let Some(mut copy) = drawn.get(node.entity).ok().and_then(|m| materials.get(&m.0)).cloned() else {
                continue;
            };
            copy.params.external_colour = colour;
            let own = materials.add(copy);
            commands.entity(node.entity).try_insert(MeshMaterial3d(own.clone()));
            node.own = Some(own);
            bound = true;
            continue;
        };
        // Written only on a change: a material's every write is sent to the device again.
        if materials
            .get(own)
            .is_some_and(|m| m.params.external_colour.to_array().map(f32::to_bits) != colour_bits)
            && let Some(mut m) = materials.get_mut(own)
        {
            m.params.external_colour = colour;
        }
    }
    bound
}

/// Track indices, in the same first-binding order as `VisualEffect::bound`.
#[derive(Default)]
pub(crate) struct ChannelBindings {
    phases: u8,
    tracks: Vec<[Option<NonZeroUsize>; CLIP_PHASES]>,
}

#[derive(Clone, Copy)]
struct ActiveClip<'a> {
    slot: usize,
    clip: &'a PhaseClip,
    time: f32,
    weight: f32,
}

impl ActiveClip<'_> {
    fn sample(self, track: Option<NonZeroUsize>) -> (Option<[f32; 4]>, f32, Sampling) {
        let value = track.map(|at| self.clip.channels[at.get() - 1].sample(self.time));
        (value, self.weight, self.clip.sampling)
    }
}

impl ChannelBindings {
    fn bind(
        &mut self,
        bound: &mut Vec<(usize, u32)>,
        active: ActiveClip<'_>,
        indices: &mut HashMap<(usize, u32), usize>,
    ) {
        let bit = 1 << active.slot;
        if self.phases & bit != 0 {
            return;
        }
        self.phases |= bit;
        if active.clip.channels.is_empty() {
            return;
        }
        // Only new phases need this lookup. Reuse the system's storage across effects.
        indices.clear();
        indices.extend(bound.iter().copied().enumerate().map(|(at, key)| (key, at)));
        for (track, channel) in active.clip.channels.iter().enumerate() {
            let key = (channel.item, channel.parameter);
            let at = *indices.entry(key).or_insert_with(|| {
                let at = bound.len();
                bound.push(key);
                self.tracks.push([None; CLIP_PHASES]);
                at
            });
            // Use one-based indices so a missing track takes no extra space. Keep the first duplicate.
            let entry = &mut self.tracks[at][active.slot];
            if entry.is_none() {
                *entry = NonZeroUsize::new(track + 1);
            }
        }
    }
}

/// Applies one evaluated channel value to its node transform, remote material, light, VFX mesh, or emitter.
fn apply_bound_channel(
    commands: &mut Commands,
    state: &mut VisualEffect,
    item: usize,
    parameter: u32,
    field: Option<ExportValue>,
    value: [f32; 4],
    transforms: &mut Query<&mut Transform>,
    drawn: &Query<&MeshMaterial3d<DaoVfxMesh>>,
    mesh_materials: &mut ResMut<Assets<DaoVfxMesh>>,
) -> bool {
    if let Some(ExportValue::Node(field)) = field {
        let Some(&first) = state.nodes.get(item) else {
            return false;
        };
        let rest = state.rest[item];
        let start = state.extra_nodes.partition_point(|n| n.0 < item);
        let copies = state.extra_nodes[start..]
            .iter()
            .take_while(|n| n.0 == item)
            .map(|n| n.2);
        for node in std::iter::once(first).chain(copies) {
            if let Ok(transform) = transforms.get_mut(node) {
                match field {
                    NodeField::Rotation => transform
                        .map_unchanged(|t| &mut t.rotation)
                        .set_if_neq(Quat::from_array(value).normalize()),
                    // A key is the node's scale (+0x110).
                    NodeField::Scale => transform
                        .map_unchanged(|t| &mut t.scale)
                        .set_if_neq(Vec3::new(value[0], value[1], value[2])),
                    // A translation key is an offset from the node's rest (core's Clip.h).
                    NodeField::Translation => transform
                        .map_unchanged(|t| &mut t.translation)
                        .set_if_neq(rest.translation + Vec3::new(value[0], value[1], value[2])),
                };
            }
        }
        return false;
    }
    let mut changed = false;
    match parameter {
        tag::REMOTE_TINT | tag::REMOTE_FALLOFF | tag::REMOTE_ALPHA => {
            use paragon_core::rendering::remote_material::{RemoteMaterialField, get_remote_material_field};
            if let Some((r, field)) = get_remote_material_field(state.remote.as_mut(), parameter) {
                match field {
                    RemoteMaterialField::Tint => {
                        changed |= r.tint.map(f32::to_bits) != value.map(f32::to_bits);
                        r.tint = value;
                    }
                    RemoteMaterialField::FresnelFalloff => {
                        changed |= r.falloff.to_bits() != value[0].to_bits();
                        r.falloff = value[0];
                    }
                    RemoteMaterialField::Alpha => {
                        changed |= r.alpha.to_bits() != value[0].to_bits();
                        r.alpha = value[0];
                    }
                }
            }
        }
        tag::LIGHT_COLOUR | tag::LIGHT_RADIUS => {
            changed |= paragon_core::rendering::lights::effect::drive_lights(&mut state.lights, item, parameter, value);
        }
        tag::MATERIAL_COLOUR => {
            changed |= drive_material_colour(commands, &mut state.vfx_meshes, item, value, drawn, mesh_materials);
        }
        parameter => {
            let start = state.emitters.partition_point(|e| e.item() < item);
            for e in state.emitters[start..].iter_mut().take_while(|e| e.item() == item) {
                let before = e.live().value(parameter).map(f32::to_bits);
                e.set_live(parameter, value);
                changed |= e.live().value(parameter).map(f32::to_bits) != before;
            }
        }
    }
    changed
}

/// Evaluates each bound channel against the active clips and drives its target node, material, light, or emitter.
fn drive_bound_channels(
    commands: &mut Commands,
    effect: &mut Mut<VisualEffect>,
    indices: &mut HashMap<(usize, u32), usize>,
    transforms: &mut Query<&mut Transform>,
    drawn: &Query<&MeshMaterial3d<DaoVfxMesh>>,
    mesh_materials: &mut ResMut<Assets<DaoVfxMesh>>,
) {
    let state = effect.bypass_change_detection();
    let asset = Arc::clone(&state.asset);
    // The active clips, heaviest last as the tree's list has them: the cessation over the fading duration.
    let fading = state.leaving.as_ref().and_then(|l| {
        let slot = Phase::Duration.clip_slot()?;
        let clip = asset.phases[slot].as_ref()?;
        Some(ActiveClip {
            slot,
            clip,
            time: clip.quantised(l.time % clip.length),
            weight: l.weight,
        })
    });
    let current = state.life.phase().clip_slot().and_then(|slot| {
        let clip = asset.phases[slot].as_ref()?;
        (state.weight > 0.0).then(|| ActiveClip {
            slot,
            clip,
            time: clip.quantised(state.time),
            weight: state.weight,
        })
    });
    let active = [fading, current];
    let before = state.channel_bindings.phases;
    for clip in active.into_iter().flatten() {
        state.channel_bindings.bind(&mut state.bound, clip, indices);
    }
    let mut changed = before != state.channel_bindings.phases;

    // Each bound channel, its controller's value from the active clips (core's `channel_value`: 0x00544F30,
    // 0x00544410), a normal clip that does not key it counting as the channel's rest, as nothing active does: so a
    // phase's values do not outlast it (#237).
    for at in 0..state.bound.len() {
        let (item, parameter) = state.bound[at];
        // The field the item's node answers for the tag (`ObjectNode::GetExportValue` 0x0055DBE0), where the tag is
        // none of its kind's own.
        let field = get_export_value(parameter);
        // A GOB or box tag is the effect object's field, not the node's (0x0055DC14 to 0x0055DC51): no node moves
        // by it. The object's place and turn are its attachment's, which sets both again at each update before the
        // nodes are made (`ObjectAttachDependency::Update` 0x00568ECB, 0x00568EDE), as the root's parent places it
        // here; its scale and box are not driven (left: core's `get_export_value`).
        if matches!(field, Some(ExportValue::Object(_))) {
            continue;
        }
        let tracks = state.channel_bindings.tracks[at];
        let rest = rest_value(state, item, parameter);
        let mut keyed = [(None, 0.0, Sampling::Normal); 2];
        let mut count = 0;
        for clip in active.into_iter().flatten() {
            keyed[count] = clip.sample(tracks[clip.slot]);
            count += 1;
        }
        let value = channel_value(parameter, rest, &keyed[..count]);
        changed |= apply_bound_channel(
            commands,
            state,
            item,
            parameter,
            field,
            value,
            transforms,
            drawn,
            mesh_materials,
        );
    }
    if changed {
        effect.set_changed();
    }
}

/// Evaluates a cutscene [`VisualEffect`]'s bound channels from the cutscene actor's live `PlayAnimation` clips.
fn drive_cutscene_channels(
    commands: &mut Commands,
    effect: &mut Mut<VisualEffect>,
    drive: Option<&CutsceneVfxDrive>,
    install: Option<&paragon_assets::Index>,
    indices: &mut HashMap<(usize, u32), usize>,
    keyed_scratch: &mut Vec<(Option<[f32; 4]>, f32, Sampling)>,
    transforms: &mut Query<&mut Transform>,
    drawn: &Query<&MeshMaterial3d<DaoVfxMesh>>,
    mesh_materials: &mut ResMut<Assets<DaoVfxMesh>>,
) {
    let clips_in = drive.map_or(&[][..], |d| d.clips.as_slice());
    let state = effect.bypass_change_detection();
    state.cutscene_times.retain(|(action, _)| {
        clips_in
            .iter()
            .any(|sample| sample.action == *action && sample.weight > 0.0)
    });
    if clips_in.is_empty() && state.bound.is_empty() {
        return;
    }
    if let Some(install) = install {
        for sample in clips_in {
            if !state.cutscene_clips.contains_key(&sample.file) {
                let parsed = crate::render::vfx::asset::phase_clip(install, &state.asset.effect, &sample.file)
                    .map_err(|e| warn!("cutscene vfx clip {}: {e}", sample.file))
                    .ok()
                    .map(Arc::new);
                state.cutscene_clips.insert(sample.file.clone(), parsed);
            }
        }
    }
    let mut changed = false;
    let mut active: Vec<(Arc<PhaseClip>, f32, f32)> = Vec::with_capacity(clips_in.len());
    for sample in clips_in {
        if sample.weight > 0.0
            && let Some(Some(clip)) = state.cutscene_clips.get(&sample.file)
        {
            let seek = paragon_core::animation::clip_time::seek_time(sample.time, clip.seconds);
            // A cut drives its own clock and skips step_effect. Dispatch event 16 here
            // before sampling the channels. Two actions can play the same file.
            if !clip.events.is_empty() {
                let last = state
                    .cutscene_times
                    .iter_mut()
                    .find(|(action, _)| *action == sample.action);
                let from = if let Some((_, previous)) = last {
                    Some(std::mem::replace(previous, seek))
                } else {
                    state.cutscene_times.push((sample.action, seek));
                    None
                };
                if !sample.sought {
                    for (at, name) in &clip.events {
                        // Dispatch the first pose immediately. A short impact clip can be
                        // replaced by its duration clip before we see a second pose.
                        let crossed = match from {
                            None => *at <= seek,
                            Some(prev) if seek < prev => *at > prev || *at <= seek,
                            Some(prev) => *at > prev && *at <= seek,
                        };
                        if crossed {
                            changed |= arm_bursts(&mut state.emitters, &state.asset, name);
                        }
                    }
                }
            }
            active.push((Arc::clone(clip), clip.quantised(seek), sample.weight));
        }
    }
    if !active.is_empty() {
        indices.clear();
        indices.extend(state.bound.iter().copied().enumerate().map(|(at, key)| (key, at)));
        for (clip, _, _) in &active {
            for channel in &clip.channels {
                let key = (channel.item, channel.parameter);
                indices.entry(key).or_insert_with(|| {
                    let at = state.bound.len();
                    state.bound.push(key);
                    changed = true;
                    at
                });
            }
        }
    }
    for at in 0..state.bound.len() {
        let (item, parameter) = state.bound[at];
        let field = get_export_value(parameter);
        if matches!(field, Some(ExportValue::Object(_))) {
            continue;
        }
        let rest = rest_value(state, item, parameter);
        keyed_scratch.clear();
        for (clip, time, weight) in &active {
            let sampled = clip
                .channels
                .iter()
                .find(|c| c.item == item && c.parameter == parameter)
                .map(|c| c.sample(*time));
            keyed_scratch.push((sampled, *weight, clip.sampling));
        }
        let value = channel_value(parameter, rest, keyed_scratch);
        changed |= apply_bound_channel(
            commands,
            state,
            item,
            parameter,
            field,
            value,
            transforms,
            drawn,
            mesh_materials,
        );
    }
    if changed {
        effect.set_changed();
    }
}

/// Moves each effect's phase on by the frame's step and puts its clip's values on its nodes and
/// emitters; fires its clip's events. The step is the engine's (at most 0.1 s), none while the
/// game is paused unless the row animates when paused (PauseAnimate).
pub(crate) fn advance_effects(
    mut commands: Commands,
    animation: Res<Time<crate::frame::Animation>>,
    install: Option<Res<crate::world::level::Install>>,
    mut effects: Query<(Entity, &mut VisualEffect)>,
    mut transforms: Query<&mut Transform>,
    cutscene_drives: Query<&CutsceneVfxDrive>,
    actor_visibility: Query<&InheritedVisibility>,
    mut node_visibility: Query<&mut Visibility>,
    drawn: Query<&MeshMaterial3d<DaoVfxMesh>>,
    mut mesh_materials: ResMut<Assets<DaoVfxMesh>>,
    mut indices: Local<HashMap<(usize, u32), usize>>,
    mut keyed_scratch: Local<Vec<(Option<[f32; 4]>, f32, Sampling)>>,
) {
    let install = install.as_deref().map(|i| &*i.0);
    for (entity, mut effect) in &mut effects {
        // The owner (or cutscene actor) gone (destroyed: 0x0079EC20 ends its effects at once).
        if transforms.get(effect.root).is_err()
            || effect
                .cutscene_actor
                .is_some_and(|actor| transforms.get(actor).is_err())
        {
            end(&mut commands, entity);
            continue;
        }
        // The real clock's for a PauseAnimate row (`LoadFromRow` 0x007EA550 gives its model flag 0x2000, 0x007EA9CA;
        // 0x005502D0) or a model given the flag (the paperdoll's copies, 0x007B8BD2), else the game's.
        let real_clock = effect.asset.row.pause_animate
            || effect.object_flags & paragon_core::rendering::scene_object::PAUSE_ANIMATE != 0;
        let step = object_delta(&animation, real_clock);
        if effect.step.to_bits() != step.to_bits() {
            effect.step = step;
        }
        if let Some(actor) = effect.cutscene_actor {
            // A crust cutscene actor's root hangs under its target creature rather than `actor`, so mirror `actor`'s
            // `ChangeVisibility` state onto `effect.root` (hiding VFX meshes and lights alongside emitters).
            if effect.owner != actor
                && let Ok(shown) = actor_visibility.get(actor)
                && let Ok(mut vis) = node_visibility.get_mut(effect.root)
            {
                let wanted = if shown.get() {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                vis.set_if_neq(wanted);
            }
            drive_cutscene_channels(
                &mut commands,
                &mut effect,
                cutscene_drives.get(actor).ok(),
                install,
                &mut indices,
                &mut keyed_scratch,
                &mut transforms,
                &drawn,
                &mut mesh_materials,
            );
            continue;
        }
        match effect.life.phase() {
            Phase::Done => {
                end(&mut commands, entity);
                continue;
            }
            // Unstarted: no clip is playing, so none blends and none ends.
            Phase::Unstarted => continue,
            _ => {}
        }
        if !step_effect(&mut commands, entity, &mut effect, step) {
            continue;
        }
        drive_bound_channels(
            &mut commands,
            &mut effect,
            &mut indices,
            &mut transforms,
            &drawn,
            &mut mesh_materials,
        );
    }
}

/// A channel's rest (the first word of its entry, 0x00544410): what it drives as the model gives it. A translation's is
/// no offset. A tag of the effect object's (`ObjectNode::GetExportValue` 0x0055DBE0: GOB and box tags) has none here:
/// it is not a node's, and [`advance_effects`] drives nothing by it.
pub(super) fn rest_value(effect: &VisualEffect, item: usize, parameter: u32) -> [f32; 4] {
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
