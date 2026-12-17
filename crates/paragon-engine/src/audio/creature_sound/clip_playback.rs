use bevy::animation::graph::{AnimationGraph, AnimationNodeType};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::audio::clip_sounds::release_clip_attachments;
use paragon_core::audio::emitters::{emitter_start, plays_on_weapon_emitter};
use paragon_core::audio::materials::{self as sound_tables, set_sound_materials};
use paragon_core::audio::movement_sound_state::MovementSoundState;
use paragon_core::audio::movement_sounds::{
    FOLEY_GAP_MS, STEP_GAP_MS, WALK_RUN_PARAMETER, gap_passed, play_movement_sound_instance,
};
use paragon_core::game::combat::CreatureData;
use paragon_core::game::creature_update::{build_foot_down_sound_key, should_play_movement_sound};
use paragon_core::game::party::{PartyData, selection::controlled};
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::rendering::model_lod_level::{ModelLevel, NO_MODEL_LEVEL};
use paragon_core::world::state::object_table::Objects;
use paragon_core::world::state::{object::model_state::ModelState, object_table::ObjectId};

use paragon_core::world::game::Data;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object::{Object, ObjectType};

use super::emitters::{CreatureEmitter, compute_emitter_places, game_at};
use super::events::PLACEABLE_SOUND;
use super::{CLIP_RELEASE_FADE, ClipNames, ClipSound, ModelCentre, play_event, start_event};
use crate::audio::mixer::{Listener, Mixer, VoiceId};
use crate::coords::to_game;
use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::vector::ToCore;
use crate::world::level::Install;

/// The ground's sound byte under the creatures (set by the level; the game's coordinates).
fn surface_byte(grid: Option<&paragon_core::ai::pathfinding::grid::WalkGrid>, at: Vec3) -> u8 {
    grid.map_or(0, |g| g.sound_byte(at.truncate().core()))
}

/// A clip let go lets go the sounds its events kept: each fades out over 0.4 s (`AnimBase::ReleaseClipAttachments`
/// 0x00A603C0, called from `SetWeight` 0x00A605E0 with weight 0 and from `StopClipGroup` 0x00A60740); a clip under 1 ms
/// drops them unstopped (core's `release_clip_attachments`).
pub(super) fn release_clip_sounds(
    mut mixer: ResMut<Mixer>,
    graphs: Res<Assets<AnimationGraph>>,
    names: Res<ClipNames>,
    mut sets: Query<(&mut ClipSet, &AnimationGraphHandle, Option<&mut CreatureEmitter>)>,
) {
    for (mut set, graph, voice) in &mut sets {
        set.with_released(|released| {
            let (Some(mut voice), Some(graph)) = (voice, graphs.get(&graph.0)) else {
                return;
            };
            for &node in released {
                let named = graph.get(node).and_then(|n| match &n.node_type {
                    AnimationNodeType::Clip(clip) => names.of(clip.id()),
                    _ => None,
                });
                if let Some((name, length)) = named {
                    for id in release_clip_attachments(&mut voice.attached, name, length) {
                        mixer.fade_out(id, CLIP_RELEASE_FADE);
                    }
                }
            }
        });
    }
}

#[derive(SystemParam)]
pub(super) struct ClipInputs<'w, 's> {
    object_table: Option<Res<'w, Objects>>,
    party: Option<Res<'w, PartyData>>,
    mode: Option<Res<'w, GameModeController>>,
    area_grids: Option<Res<'w, paragon_core::ai::pathfinding::area_grids::AreaGrids>>,
    shown: Option<Res<'w, crate::world::level::ShownArea>>,
    hit_targets: Query<
        'w,
        's,
        (
            &'static Object,
            Option<&'static ModelState>,
            Option<&'static CreatureData>,
        ),
    >,
    drawings: Query<
        'w,
        's,
        (
            &'static GlobalTransform,
            Option<&'static Draws>,
            Option<&'static Name>,
            Option<&'static ModelCentre>,
        ),
    >,
    #[cfg(feature = "gui")]
    picker_clones: Query<'w, 's, &'static crate::ui::picker_stage::PickerClone>,
    objects: Query<
        'w,
        's,
        (
            &'static ObjectId,
            Option<&'static ModelState>,
            Option<&'static CreatureData>,
            Option<&'static ModelLevel>,
            Option<&'static MovementSoundState>,
            Has<Place>,
        ),
    >,
    transforms: bevy::transform::helper::TransformHelper<'w, 's>,
    weapons: crate::creature::figure::Figured<'w, 's, &'static crate::world::level::creature_spawn::Weapons>,
    models: Query<'w, 's, &'static GlobalTransform>,
}

fn weapon_action_spec(id: u32, left: bool) -> Option<(bool, &'static str, &'static str)> {
    match id {
        19 => Some((left, "Swish", "swish")),
        9 => Some((left, "LoadProjectile", "load")),
        10 => Some((left, "Fire", "fire")),
        3 => Some((false, "Sheath", "draw")),
        4 => Some((true, "Sheath", "draw")),
        5 => Some((false, "Unsheath", "sheathe")),
        6 => Some((true, "Unsheath", "sheathe")),
        _ => None,
    }
}

/// The impact or cast's hit event, using the hand's record and the struck object's sound material.
fn hit_sound<'a>(
    data: &dyn Data,
    attacker: u32,
    creature: &CreatureData,
    weapon: i32,
    event: &ClipSound,
    left: bool,
    target: impl Fn(u32) -> Option<(&'a Object, Option<&'a ModelState>, Option<&'a CreatureData>)>,
) -> Option<Option<String>> {
    use paragon_core::game::combat::{attack::RESULT_MISS, projectile::RESULT_NO_TARGET};

    const NO_ATTACK: i32 = 0;

    let lookup = |table, row, material| {
        let label = data.m2da_string(-1, "Label", material, "sound_item_materials");
        let column = match label.as_deref() {
            Some(label) if !label.is_empty() => paragon_core::trim(label, &paragon_core::SPACE_AND_TAB)?,
            _ => "Unknown",
        };
        data.m2da_string(-1, column, row, table)
            .filter(|event| !event.is_empty())
    };
    let armour = |model, creature| Some(set_sound_materials(data, creature?, model?)?.armour);
    if event.id == sound_tables::EVENT_CAST {
        if !event.text.contains("|PlayHit") || creature.cast.target == attacker {
            return None;
        }
        let struck = target(creature.cast.target)
            .filter(|(o, _, _)| o.kind == ObjectType::Creature)
            .and_then(|(_, model, creature)| armour(model, creature))
            .unwrap_or(0);
        return Some(lookup("sound_weapon_hits", weapon, struck));
    }

    let record = creature.attack.hands[usize::from(left)];
    if matches!(record.result, NO_ATTACK | RESULT_MISS | RESULT_NO_TARGET) {
        return None;
    }
    Some(
        target(record.target).and_then(|(object, model, creature)| match object.kind {
            ObjectType::Creature => lookup("sound_weapon_hits", weapon, armour(model, creature)?),
            ObjectType::Placeable => lookup("placeable_types", model?.appearance, weapon),
            _ => None,
        }),
    )
}

/// The creature's sounds for each sound event its clips raised (0x006B6290).
pub(super) fn clip_sounds(
    mut mixer: ResMut<Mixer>,
    mut emitters: Query<&mut CreatureEmitter>,
    mut pending: Local<bevy::ecs::entity::EntityHashMap<CreatureEmitter>>,
    mut commands: Commands,
    mut events: MessageReader<ClipSound>,
    real: Res<Time<Real>>,
    install: Res<Install>,
    listener: Res<Listener>,
    inputs: ClipInputs,
    presets: Query<&super::emitters::BodyReverb>,
) {
    let _phase = paragon_assets::profile::phase("sys creature_sound::clip_sounds");
    let Some(table) = inputs.object_table.as_deref().filter(|_| !mixer.off) else {
        events.clear();
        return;
    };
    let now = real.elapsed().as_millis() as u32;
    let data = InstallData::new(&install.0, None);
    let controlled = inputs.party.as_deref().map(controlled);
    // The layout's sound bytes, of the world's grid of the area shown.
    let grid = crate::movement::walk::grid_for_area_opt(inputs.area_grids.as_deref(), inputs.shown.as_deref());
    for ev in events.read() {
        let Ok((g, draws, name, centre)) = inputs.drawings.get(ev.entity) else {
            continue;
        };
        #[cfg(feature = "gui")]
        let picker_clone = inputs.picker_clones.get(ev.entity).ok();
        #[cfg(feature = "gui")]
        let (object_entity, is_picker_clone) = match (draws, picker_clone) {
            (Some(draws), _) => (draws.0, false),
            (None, Some(clone)) => {
                let Some(entity) = table.entity(clone.0) else { continue };
                (entity, true)
            }
            (None, None) => continue,
        };
        #[cfg(not(feature = "gui"))]
        let (object_entity, is_picker_clone) = match draws {
            Some(draws) => (draws.0, false),
            None => continue,
        };
        debug!(
            "sound: clip event {} {:?} of {:?} {:?} (weight {:.2})",
            ev.id, ev.text, ev.entity, name, ev.weight
        );
        let Ok((&ObjectId(object), model, creature, level, movement_state, placed)) = inputs.objects.get(object_entity)
        else {
            continue;
        };
        if ev.id == PLACEABLE_SOUND {
            if let Some(path) = model.and_then(|model| sound_tables::placeable_sound(&data, model.appearance, &ev.text))
            {
                // 0x0074C64C: the sound is at the centre of the model's bounds, else at the object's own place
                // (+0x120).
                let at = centre.map_or_else(|| game_at(g), |c| to_game(g.transform_point(c.0)));
                // 0x0074C6A9: `ForScript_PlaySound(event, position, 0, 0)` (0x005BC7F0): no volume, pitch or
                // parameter block, the 3-D position set (`Set3DPosition`), so the event's own rolloff applies:
                // `attenuated` follows its 3-D mode.
                play_event(&mut mixer, &listener, &path, at, true, &[], "placeable");
            } else {
                debug!("sound: placeable {object} has no {:?}", ev.text);
            }
            continue;
        }
        if ev.id == super::events::PLAY_SOUND && creature.is_none() {
            let path = ev.text.trim();
            if !path.is_empty() {
                let at = centre.map_or_else(|| game_at(g), |c| to_game(g.transform_point(c.0)));
                play_event(&mut mixer, &listener, path, at, true, &[], "placeable");
            }
            continue;
        }
        let (Some(model), Some(creature)) = (model, creature) else {
            continue;
        };
        let Some(m) = set_sound_materials(&data, creature, model) else {
            continue;
        };
        let is_movement = matches!(ev.id, 14 | 17);
        let model_level = if is_picker_clone {
            0
        } else {
            level.map_or(NO_MODEL_LEVEL, |l| l.0)
        };
        // The footsteps and the foley, and the vegetation's rustle, are the movement sounds the gate refuses for a far
        // model.
        if is_movement
            && !inputs
                .mode
                .as_ref()
                .is_some_and(|mode| should_play_movement_sound(&m.size, model_level, mode.mode()))
        {
            continue;
        }
        let world_g = crate::transforms::world_transform(&inputs.transforms, ev.entity).unwrap_or(*g);
        let ground = game_at(&world_g);
        // A spider's foot downs each take a new instance on the body's emitter, not a foot's slot (0x006B6445).
        let new_step = ev.id == 14 && sound_tables::steps_take_new_instances(&m);
        // The footsteps and the foley play in the movement slots (`PlayMovementSoundInstance` 0x006AA940), whose
        // `IsControlled` (0x006A7D30) is the party's controlled creature.
        let movement = is_movement && !new_step;
        let party_controlled = controlled == Some(object);
        // The parameter block the other sounds are started with by `PlayOnEmitter` (0x005BC940); a slot's start and a
        // spider's step pass the cutscene scale (0x006AAA39, 0x006B6596) and leave the occlusion to the slot's own
        // rule.
        let emitter_start = (!is_movement).then(|| emitter_start(ev.id, party_controlled));
        let cutscene_scale = emitter_start.is_none_or(|s| s.cutscene_scale);
        // `CCCreature::SwingIsMainHand` (0x0069E690), as `PlayAnimationEventSound` (0x006B6290) asks it of the event.
        let left = !paragon_core::game::combat::attack::swing::swing_is_main_hand(&ev.text);
        let hit = if matches!(ev.id, 1 | 7) {
            // An attack's impact (1) or a cast's hit (7 with `|PlayHit`).
            hit_sound(&data, object, creature, m.hand(left), ev, left, |target| {
                inputs.hit_targets.get(table.entity(target)?).ok()
            })
        } else {
            None
        };
        let surface = sound_tables::surface_of(surface_byte(grid, ground));
        let gait = movement_state.map_or(0.0, |state| state.gait);
        let stealthed = creature.concealment.stealth_mode != 0;
        // All events on a new drawing share one record until the chain flushes before StopAllSounds.
        let state = match emitters.get_mut(ev.entity) {
            Ok(state) => state.into_inner(),
            Err(_) => pending.entry(ev.entity).or_default(),
        };
        // The emitter the event's sound plays on: reuse what `update_sound_emitters` placed this frame for an active
        // emitter, or compute lazily for a creature that was silent before this clip event.
        let on_weapon = plays_on_weapon_emitter(ev.id);
        let (body, weapon) = *state.places.get_or_insert_with(|| {
            compute_emitter_places(
                ev.entity,
                ground,
                Some(model),
                Some(creature),
                placed || is_picker_clone,
                &data,
                &inputs.weapons,
                &inputs.models,
            )
        });
        let at = if on_weapon { weapon } else { body };
        // `sound_settings` row 0, through the manager's settings (audio/mixer.rs): none where the table lacks it.
        let stealth_db = mixer.settings.stealth_db.unwrap_or(0.0);
        // A movement slot's instance keeps the preset its body emitter gave it (+0x870's, 0x005B76B0).
        let preset = presets.get(ev.entity).map_or("", |p| p.0.as_str());
        // `stop`: what a movement slot held, stopped before the new sound resolves (0x006AA9A7).
        let mut play =
            |stop: Vec<VoiceId>, path: Option<&str>, values: &[(&str, f32)], what: &str| -> Option<Vec<VoiceId>> {
                for old in stop {
                    mixer.stop_event(old, false);
                }
                let Some(p) = path else {
                    debug!("sound: {what} of {object} has no event (surface {surface}, {m:?})");
                    return None;
                };
                // Every clip sound is 3-D at its emitter, whoever the creature is; for the controlled creature a
                // movement slot's instance (`PlayMovementSoundInstance` 0x006AA940, +0xBD) and a table's sound (the
                // block's flag 8) only have their occlusion test refused.
                let voices = start_event(
                    &mut mixer,
                    &listener,
                    p,
                    at,
                    true,
                    false,
                    if movement {
                        crate::audio::mixer::EventOwner::Caller
                    } else {
                        crate::audio::mixer::EventOwner::Manager
                    },
                    cutscene_scale,
                    values,
                    what,
                );
                let refused = if movement {
                    Some(party_controlled)
                } else {
                    emitter_start.map(|s| s.occlusion_refused)
                };
                // A stealthed creature's footsteps and foley are quieter (`SetStealthEnabled` 0x006A2400 sets the
                // four movement emitters' volume to `sound_settings` row 0). Its sounds are the ones those emitters
                // play (ids 14 and 17). A sound started after the change keeps the volume: the slot instances persist,
                // and the content's gain (+0x68) is written only by its constructor and `SetVolume` (0x005BF570), which
                // `ApplyVolumeAndPitch` 0x005C3D10 applies.
                for &v in &voices {
                    if let Some(refused) = refused {
                        mixer.set_movement_instance_occludable(v, refused);
                    }
                    if movement {
                        mixer.set_reverb_preset_name(v, preset);
                    }
                    if stealthed && movement {
                        mixer.add_decibels(v, stealth_db);
                    }
                }
                Some(voices)
            };
        // `SoundEmitter::AttachInstance` (0x005B9520, from `PlayOnEmitter`): the instance joins the emitter's list.
        let held = if on_weapon { &mut state.weapon } else { &mut state.body };
        match ev.id {
            14 => {
                // `BuildFootDownSoundKey` (0x006AAAA0) builds no key for the controlled creature of appearance 12 while
                // its gait is up (0x006AAB15); the sound is not played. `IsControlled` (0x006A7D30) is the party's
                // controlled creature, not the hero.
                if !build_foot_down_sound_key(party_controlled, model.appearance, gait) {
                    continue;
                }
                let foot = usize::from(left);
                if !new_step && !gap_passed(state.last_foot[foot], now, STEP_GAP_MS) {
                    continue;
                }
                let path = sound_tables::footstep(&data, &m, surface, &ev.text);
                if new_step {
                    // The spider's step (0x006B64F2..0x006B65CF): a new instance the body's emitter holds, nothing
                    // keeps it, no foot is stamped; it too is started with the gait's `walk/run`.
                    let started = play(Vec::new(), path.as_deref(), &[(WALK_RUN_PARAMETER, gait)], "footstep");
                    held.extend(started.into_iter().flatten());
                } else if play_movement_sound_instance(
                    &mut state.feet[foot],
                    &mut state.attached,
                    &ev.clip,
                    gait,
                    |old, values| play(old, path.as_deref(), values, "footstep").unwrap_or_default(),
                ) {
                    // The foot down's sound plays in a movement slot (`PlayAnimationEventSound` 0x006B6290); the
                    // stamp is taken only when a sound started (`PlayMovementSoundInstance`'s answer).
                    state.last_foot[foot] = now;
                }
            }
            17 => {
                if !gap_passed(state.last_foley, now, FOLEY_GAP_MS) || ev.text.trim().is_empty() {
                    continue;
                }
                // The foley takes a movement slot as well (0x006B6290 -> `PlayMovementSoundInstance`), not an emitter.
                // The two slots take it in turn, the turn passing when the sound played (0x006B6290).
                let slot = usize::from(state.foley_flip);
                let path = sound_tables::foley(&data, &m, &ev.text);
                if play_movement_sound_instance(
                    &mut state.foley[slot],
                    &mut state.attached,
                    &ev.clip,
                    gait,
                    |old, values| play(old, path.as_deref(), values, "foley").unwrap_or_default(),
                ) {
                    state.last_foley = now;
                    state.foley_flip = !state.foley_flip;
                }
            }
            18 => {
                for (path, what) in sound_tables::bodyfall(&data, &m, surface)
                    .into_iter()
                    .zip(["bodyfall", "bodyfall foley"])
                {
                    held.extend(play(Vec::new(), path.as_deref(), &[], what).into_iter().flatten());
                }
            }
            20 | 28 => {
                let text = ev.text.trim();
                held.extend(
                    play(Vec::new(), (!text.is_empty()).then_some(text), &[], "clip sound")
                        .into_iter()
                        .flatten(),
                );
            }
            1 | 7 => {
                let Some(path) = hit else { continue };
                held.extend(play(Vec::new(), path.as_deref(), &[], "hit").into_iter().flatten());
            }
            id => {
                if let Some((hand, column, what)) = weapon_action_spec(id, left) {
                    held.extend(
                        play(
                            Vec::new(),
                            sound_tables::weapon_action(&data, &m, hand, column).as_deref(),
                            &[],
                            what,
                        )
                        .into_iter()
                        .flatten(),
                    );
                }
            }
        }
        state.unregister_ended(&mixer);
    }
    for (drawing, emitter) in pending.drain() {
        commands.entity(drawing).try_insert(emitter);
    }
}
