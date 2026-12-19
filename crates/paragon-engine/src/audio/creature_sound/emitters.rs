use std::sync::Arc;

use bevy::camera::primitives::Aabb;
use bevy::ecs::{entity_disabling::Disabled, query::Allow};
use bevy::prelude::*;
use paragon_core::audio::emitters::{body_emitter_at, weapon_emitter_at};
use paragon_core::audio::movement_sound_state::EmitterReverb;
use paragon_core::game::combat::CreatureData;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object::{Object, ObjectType};
#[cfg(feature = "gui")]
use paragon_core::world::state::object_table::Objects;

use crate::audio::mixer::{Mixer, VoiceId};
use crate::coords::to_game;
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::scripting::objects::{Drawing, Drawings};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::Install;

/// Each creature's state for its sounds.
#[derive(Component, Default)]
#[component(storage = "SparseSet")]
pub(crate) struct CreatureEmitter {
    /// The last step of each foot (right, left) and the last foley that played, in the wall clock's milliseconds.
    pub(super) last_foot: [u32; 2],
    pub(super) last_foley: u32,
    /// The sound instances the footsteps and the foley keep, a slot each (CCCreature +0x948 and +0x94C the left and
    /// right foot, +0x95C and +0x960 the foley's two, 0x006B6290): a sound started in a slot stops the one that was in
    /// it (`PlayMovementSoundInstance` 0x006AA940, `SoundEventInstance::Stop`). The four instances are the body
    /// emitter's, attached to it as the creature is made (`InitMembers` 0x006B4070, `SoundEmitter::AttachInstance`
    /// 0x005B9520 on +0x870).
    pub(super) feet: [Option<VoiceId>; 2],
    pub(super) foley: [Option<VoiceId>; 2],
    /// Which foley slot the next sound takes (+0x968, flipped after each one that played).
    pub(super) foley_flip: bool,
    /// The sounds kept by the clip that raised them, by its name, released with it (`AnimBase::KeepClipEventHandle`
    /// 0x00A60260).
    pub(super) attached: Vec<(Arc<str>, VoiceId)>,
    /// The sounds `PlayOnEmitter` (0x005BC940) started on the creature's two emitters, the body's (CCCreature +0x870)
    /// and the weapon's (+0x8D0): every clip sound but the footsteps and the foley, which play in the slots above
    /// (`PlayAnimationEventSound` 0x006B6290: ids 14 and 17 go to `PlayMovementSoundInstance` 0x006AA940; ids 1, 3 to
    /// 7, 9, 10 and 19 to the weapon's emitter, the rest to the body's). A spider's step is a new instance the body's
    /// holds (0x006B6584). [`CreatureEmitter::held_by_body`] is all the body's emitter holds.
    pub(super) body: Vec<VoiceId>,
    pub(super) weapon: Vec<VoiceId>,
    /// Where the two emitters are (+0x8A0 and +0x900), none before the first update has placed them.
    pub(super) places: Option<(Vec3, Vec3)>,
    /// Last stealth state applied to the movement slots (`CCCreature::SetStealthEnabled` 0x006A2400).
    pub(super) stealthed: bool,
}

/// Kept by the body for sound-set lines (0x005B7704, 0x0069FF3F), even with no voices.
#[derive(Component, Default)]
#[component(storage = "SparseSet")]
pub(crate) struct BodyReverb(pub(crate) String);

impl CreatureEmitter {
    /// Every sound the body's emitter holds: the movement slots' (attached at `InitMembers` 0x006B4070) and those
    /// `PlayOnEmitter` started on it.
    fn held_by_body(&self) -> impl Iterator<Item = VoiceId> + '_ {
        self.feet.iter().chain(&self.foley).flatten().chain(&self.body).copied()
    }

    fn stop_all(&mut self, mixer: &mut Mixer) {
        for id in self.held_by_body().chain(self.weapon.iter().copied()) {
            mixer.stop_event(id, false);
        }
        self.body.clear();
        self.weapon.clear();
    }

    /// Whether either emitter currently holds at least one live voice in the mixer.
    pub(super) fn has_active_voices(&self, mixer: &Mixer) -> bool {
        self.held_by_body()
            .chain(self.weapon.iter().copied())
            .any(|v| mixer.alive(v))
    }

    /// `SoundEmitter::SetReverbPresetName` (0x005B76B0) on both the creature's emitters, the body's (CALL 0x006AA787 on
    /// +0x870) and the weapon's (CALL 0x006AA796 on +0x8D0): every sound each holds now is given the name
    /// (`SoundEventInstance::SetReverbPresetName` 0x005B69A0, CALL 0x005B76F5), and the body's keeps it (0x005B7704),
    /// whether or not it holds any. The weapon's kept name is not held: nothing reads it.
    pub(super) fn set_reverb_preset_name(&self, mixer: &mut Mixer, name: &str) {
        for v in self.held_by_body().chain(self.weapon.iter().copied()) {
            mixer.set_reverb_preset_name(v, name);
        }
    }

    /// Updates the owner volume factor of active footstep and movement-foley slot voices
    /// (`CCCreature::SetStealthEnabled` 0x006A2400 sets the four movement instances' volume on stealth changes).
    pub(super) fn set_movement_volume(&self, mixer: &mut Mixer, volume: f32) {
        for id in self.feet.into_iter().chain(self.foley).flatten() {
            mixer.set_event_volume(id, volume);
        }
    }

    /// `SoundManager::UnregisterInstance` (0x005B7AC0, from `~SoundEventInstance` 0x005BA350): an instance that has
    /// ended leaves the list of every emitter that holds it (`VectorRemoveValue` 0x004E9640 on +0x20, CALL 0x005B7B9D).
    /// Every copy goes, and the others stay in their order. Its leaving the manager's own list (+0xA8, CALL 0x005B7AD6)
    /// is the voice leaving the [`Mixer`] ([`Mixer::alive`]). The movement slots' instances are replaced where they are
    /// kept, and one that has ended is no longer in the mixer, so nothing reaches it.
    pub(crate) fn unregister_ended(&mut self, mixer: &Mixer) {
        for slot in self.feet.iter_mut().chain(&mut self.foley) {
            slot.take_if(|id| !mixer.alive(*id));
        }
        self.attached.retain(|&(_, v)| mixer.alive(v));
        self.body.retain(|&v| mixer.alive(v));
        self.weapon.retain(|&v| mixer.alive(v));
    }
}

/// `CCCreature::StopAllSounds` (0x0069E590): the creature's emitters stop every sound they hold
/// (`SoundEmitter::StopAllInstances` 0x005B95C0: `SoundEventInstance::Stop(instance, 0)` on each, the event's own
/// fade-out), the movement slots' with the body's.
#[derive(Message, Clone, Copy, Debug)]
pub struct StopAllSounds(pub Entity);

/// The messages of [`StopAllSounds`]: the two emitters' calls (0x0069E599, the tail jump 0x0069E5A5) are one list here.
pub(crate) fn stop_all_sounds(
    mut stops: MessageReader<StopAllSounds>,
    mut mixer: ResMut<Mixer>,
    mut voices: Query<&mut CreatureEmitter>,
) {
    for StopAllSounds(entity) in stops.read() {
        if let Ok(mut voice) = voices.get_mut(*entity) {
            voice.stop_all(&mut mixer);
        }
    }
}

/// ~CCCreature stops both emitters (0x006BB3BD, 0x006BB3C8) while the object still owns them.
/// A redraw alone leaves the creature alive, so observe the object rather than the drawing.
pub(super) fn stop_destroyed_creature(
    despawn: On<Despawn<Drawings>>,
    objects: Query<&Drawings, Allow<Disabled>>,
    mut voices: Query<&mut CreatureEmitter, Allow<Disabled>>,
    mut mixer: ResMut<Mixer>,
) {
    if let Ok(drawings) = objects.get(despawn.entity) {
        for drawing in drawings.iter() {
            if let Ok(mut voice) = voices.get_mut(drawing) {
                voice.stop_all(&mut mixer);
            }
        }
    }
}

/// The centre of a model's bounding box in its owner's own space, kept the first time the model's boxes are known: the
/// exe's box is the model's cached static one (`Object::GetWorldBoundingBoxCorners` 0x00543010 reads the box fields it
/// holds), so a node an animation moves later does not move it.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct ModelCentre(pub(super) Vec3);

/// Keeps each animated model's [`ModelCentre`] once its meshes have boxes (the first frames after it is drawn, before a
/// clip can have moved a node far: a placeable's sound is a clip's event).
pub(super) fn cache_model_centres(
    mut commands: Commands,
    roots: Query<(Entity, &GlobalTransform), (Drawing, With<AnimationPlayer>, Without<ModelCentre>)>,
    children: Query<&Children>,
    boxes: Query<(&GlobalTransform, &Aabb)>,
) {
    for (entity, root) in &roots {
        let places = children
            .iter_descendants(entity)
            .filter_map(|e| boxes.get(e).ok())
            .map(|(gt, aabb)| (*gt, *aabb));
        // `CCPlaceable::OnAnimationEvent` asks the model for its box corners at 0x0074C609 (slot 0xB0, 0x00543010).
        let centre = model_centre(root, places); // 0x0074C609
        if let Some(centre) = centre {
            commands
                .entity(entity)
                .insert(ModelCentre(root.affine().inverse().transform_point3(centre)));
        }
    }
}

/// Where a placeable's sound is played: the centre of its model's bounding box, in the placeable's own space (the
/// model's boxes joined) taken through the placeable's transform. `CCPlaceable::OnAnimationEvent` (0x0074C360) takes
/// two of the corners `Object::GetWorldBoundingBoxCorners` (0x00543010) gives, the first and the seventh, which are
/// opposite corners of the box, and puts the sound at half of the way from the one to the other (`ScaledXYZ` by 0.5,
/// the `s = 0.5` of 0x0074C360). None where the model has no box, as the exe plays at the object's own position
/// (+0x120) then.
pub(super) fn model_centre(
    root: &GlobalTransform,
    boxes: impl IntoIterator<Item = (GlobalTransform, Aabb)>,
) -> Option<Vec3> {
    let into_root = root.affine().inverse();
    let (mut least, mut most) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    let mut any = false;
    for (gt, aabb) in boxes {
        let (centre, half) = (Vec3::from(aabb.center), Vec3::from(aabb.half_extents));
        for x in [-1.0, 1.0] {
            for y in [-1.0, 1.0] {
                for z in [-1.0, 1.0] {
                    let corner = into_root.transform_point3(gt.transform_point(centre + half * Vec3::new(x, y, z)));
                    least = least.min(corner);
                    most = most.max(corner);
                    any = true;
                }
            }
        }
    }
    // 0x0074C360: the half way (`ScaledXYZ` by `s = 0.5`) from the one corner to the other.
    any.then(|| root.transform_point((least + most) * 0.5))
}

/// The game's position of an entity, metres.
pub(super) fn game_at(g: &GlobalTransform) -> Vec3 {
    to_game(g.translation())
}

/// Computes a creature's `(body, weapon)` emitter positions in game space (`CCCreature::UpdateSoundEmitters` 0x006AA4D0).
pub(super) fn compute_emitter_places(
    entity: Entity,
    at: Vec3,
    model: Option<&ModelState>,
    creature: Option<&CreatureData>,
    placed: bool,
    data: &InstallData<'_>,
    weapons: &crate::creature::figure::Figured<'_, '_, &'static crate::world::level::creature_spawn::Weapons>,
    models: &Query<&GlobalTransform>,
) -> (Vec3, Vec3) {
    let height = match model {
        Some(model) if placed => creature.and_then(|c| c.appearance_height).unwrap_or_else(|| {
            paragon_core::world::area::apr_base_height(
                data,
                model.appearance,
                paragon_core::world::creature::appearance::gender(creature),
            )
        }),
        _ => 0.0,
    };
    let body = body_emitter_at(at.core(), Some(height)).glam();
    // `AnimBaseWield::GetWeapon(3)` (0x006AA690): the model in the main hand's slot, where the figure wields.
    let main_hand = weapons
        .of(entity)
        .and_then(|held| {
            held.0
                .iter()
                .find(|h| h.slot == crate::world::level::creature_spawn::MAIN_HAND_SLOT)
        })
        .and_then(|h| models.get(h.holder).ok())
        .map(|m| game_at(m).core());
    let weapon = weapon_emitter_at(body.core(), main_hand).glam();
    (body, weapon)
}

#[cfg(feature = "gui")]
type NoDrawing = (
    Without<Draws>,
    Without<crate::world::level::hero::Player>,
    Without<crate::ui::picker_stage::PickerClone>,
);
#[cfg(not(feature = "gui"))]
type NoDrawing = (Without<Draws>, Without<crate::world::level::hero::Player>);

/// Losing drawing eligibility discards bookkeeping only. Manager-owned sounds can play on.
type Detached = (
    Or<(With<CreatureEmitter>, With<BodyReverb>)>,
    Or<(With<Disabled>, Without<GlobalTransform>, NoDrawing)>,
);

/// `CCCreature::UpdateSoundEmitters` (0x006AA4D0), each creature's update: its two emitters placed
/// ([`paragon_core::audio::emitters`]), the body's at the creature raised by half its height, the weapon's at its main
/// hand's model; and the reverb preset of the body's place given to every sound either holds where the creature's turn
/// asked it (core's [`EmitterReverb`], every 0.3 to 0.5 s for a creature in an area that is not the controlled one: the
/// countdown, its draw and the test are core's, [`super::movement_sound_turns`]).
///
/// Only creatures with active voices in [`CreatureEmitter`] are transformed and updated each frame; silent creatures compute
/// their initial emitter pose lazily when a clip sound starts ([`super::clip_playback::clip_sounds`]).
///
/// A sound an emitter holds is moved with it: the emitter keeps its place and marks itself changed (+0x1D, 0x006AA65B
/// and 0x006AA6D4), and the sound manager's update hands a changed place to every instance it holds
/// (`SoundEmitter::FlushTransformToInstances` 0x005B7710, from `SoundManager::Update` 0x005BD880).
///
/// The body's emitter is at the creature's place as it stands this frame (+0x120, the object's own), its transforms brought up to date
/// ([`crate::transforms::world_transform`]: this runs in `Update`, before the frame's propagation); the main hand's
/// model is read as the graphics last placed it (`GetPlace` 0x0054F6F0). The preset asked is of the place core's turn
/// gave (the body's emitter as the turn found it). The asks are read every frame.
#[allow(clippy::too_many_arguments)]
pub(super) fn update_sound_emitters(
    objects: Query<(&Object, Option<&ModelState>, Option<&CreatureData>, Has<Place>)>,
    #[cfg(feature = "gui")] table: Option<Res<Objects>>,
    install: Option<Res<Install>>,
    mut asked: MessageReader<EmitterReverb>,
    drawings: crate::scripting::objects::ObjectDrawings,
    shown: Res<crate::world::level::AreaToShow>,
    mut mixer: ResMut<Mixer>,
    mut voices: Query<(Entity, &mut CreatureEmitter)>,
    mut presets: Query<&mut BodyReverb>,
    detached: Query<Entity, Detached>,
    mut commands: Commands,
    creatures: Query<Option<&Draws>, (Drawing, With<GlobalTransform>)>,
    #[cfg(feature = "gui")] picker_clones: Query<&crate::ui::picker_stage::PickerClone, With<GlobalTransform>>,
    transforms: bevy::transform::helper::TransformHelper,
    weapons: crate::creature::figure::Figured<'_, '_, &'static crate::world::level::creature_spawn::Weapons>,
    models: Query<&GlobalTransform>,
) {
    let _phase = paragon_assets::profile::phase("sys creature_sound::update_sound_emitters");
    for entity in &detached {
        commands.entity(entity).try_remove::<(CreatureEmitter, BodyReverb)>();
    }
    if let Some(install) = install {
        let data = InstallData::new(&install.0, None);
        for (entity, mut state) in &mut voices {
            state.unregister_ended(&mixer);
            if !state.has_active_voices(&mixer) {
                state.places = None;
                continue;
            }
            #[cfg(feature = "gui")]
            let (object_entity, is_picker_clone) = if let Ok(Some(draws)) = creatures.get(entity) {
                (draws.0, false)
            } else if let Ok(clone) = picker_clones.get(entity)
                && let Some(entity) = table.as_deref().and_then(|t| t.entity(clone.0))
            {
                (entity, true)
            } else {
                continue;
            };
            #[cfg(not(feature = "gui"))]
            let (object_entity, is_picker_clone) = {
                let Ok(Some(draws)) = creatures.get(entity) else {
                    continue;
                };
                (draws.0, false)
            };
            let Ok((object, model, creature, placed)) = objects.get(object_entity) else {
                continue;
            };
            if object.kind != ObjectType::Creature {
                continue;
            }
            let Some(g) = crate::transforms::world_transform(&transforms, entity) else {
                continue;
            };
            let (body, weapon) = compute_emitter_places(
                entity,
                game_at(&g),
                model,
                creature,
                placed || is_picker_clone,
                &data,
                &weapons,
                &models,
            );
            state.places = Some((body, weapon));
            // `CCCreature::SetStealthEnabled` (0x006A2400): update already-playing movement-slot voices live when
            // stealth mode toggles on or off.
            let stealthed = creature.is_some_and(|c| c.concealment.stealth_mode != 0);
            if state.stealthed != stealthed {
                state.stealthed = stealthed;
                let factor = if stealthed {
                    paragon_core::audio::event_properties::decibels_to_gain(mixer.settings.stealth_db.unwrap_or(0.0))
                } else {
                    1.0
                };
                state.set_movement_volume(&mut mixer, factor);
            }
            for v in state.held_by_body() {
                mixer.place_event(v, body, None);
            }
            for &v in &state.weapon {
                mixer.place_event(v, weapon, None);
            }
        }
    }
    for ask in asked.read() {
        // `CCArea::GetReverbPresetAtPoint` (CALL 0x006AA776) at the body's place, then `SetReverbPresetName` on both
        // emitters (CALL 0x006AA787 on +0x870, CALL 0x006AA796 on +0x8D0).
        let (Some(area), Some(entity)) = (shown.0.as_ref(), drawings.entity(ask.creature)) else {
            continue;
        };
        let preset = crate::audio::ambience::area_reverb_preset_at(area, ask.at.glam().truncate());
        // The body's emitter keeps the name, which a sound-set line's voice takes from it (0x0069FF3F).
        if !creatures.contains(entity) {
            continue;
        }
        if let Ok((_, voice)) = voices.get(entity) {
            voice.set_reverb_preset_name(&mut mixer, preset);
        }
        if let Ok(mut kept) = presets.get_mut(entity) {
            preset.clone_into(&mut kept.0);
        } else {
            commands.entity(entity).try_insert(BodyReverb(preset.to_owned()));
        }
    }
}
