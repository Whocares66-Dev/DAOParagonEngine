use bevy::ecs::{query::QueryData, system::SystemParam};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::ai::pathfinding::area_grids::AreaGrids;
use paragon_core::audio::emitters::{body_emitter_at, emitters_take_reverb};
use paragon_core::audio::materials::{set_sound_materials, vegetation, vegetation_of};
use paragon_core::audio::movement_sound_state::{EmitterReverb, MovementSoundState, VegetationSound};
use paragon_core::game::combat::CreatureData;
use paragon_core::game::creature_update::{movement_sound_gait, should_play_movement_sound, update_vegetation_sound};
use paragon_core::game::party::{PartyData, selection::controlled};
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::math::{Vec2 as CoreVec2, Vec3 as CoreVec3};
use paragon_core::random::Randoms;
use paragon_core::rendering::model_lod_level::{ModelLevel, NO_MODEL_LEVEL};
use paragon_core::world::area::apr_base_height;
use paragon_core::world::state::object::{Object, ObjectType, model_state::ModelState, place::Place};
use paragon_core::world::state::object_table::Objects;

use super::emitters::{HeardAt, game_at};
use super::play_event;
use crate::audio::mixer::{Listener, Mixer};
use crate::scripting::install_data::InstallData;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::Install;

/// What the movement sounds' turns read of the app: each drawing's place as it stands (its transforms brought up to
/// date, [`crate::transforms::world_transform`]: the client pass runs before the frame's propagation) and its walker.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct TurnFrame<'w, 's> {
    transforms: bevy::transform::helper::TransformHelper<'w, 's>,
    walkers: Query<'w, 's, &'static crate::world::level::hero::Walker>,
}

/// The core components and resources used by each creature's movement-sound turn.
#[derive(SystemParam)]
pub(crate) struct MovementSoundTurns<'w, 's> {
    mode: Res<'w, GameModeController>,
    party: Res<'w, PartyData>,
    grids: Res<'w, AreaGrids>,
    objects: Query<'w, 's, &'static Object>,
    creatures: Query<'w, 's, SoundCreature>,
    random: ResMut<'w, Randoms>,
    rustles: MessageWriter<'w, VegetationSound>,
    reverbs: MessageWriter<'w, EmitterReverb>,
    commands: Commands<'w, 's>,
    heard: Query<'w, 's, &'static mut HeardAt>,
    new_places: Local<'s, HashMap<Entity, CoreVec3>>,
    new_states: Local<'s, HashMap<Entity, MovementSoundState>>,
}

#[derive(QueryData)]
#[query_data(mutable)]
struct SoundCreature {
    creature: &'static CreatureData,
    place: Option<&'static Place>,
    model: Option<&'static ModelState>,
    level: Option<&'static ModelLevel>,
    state: Option<&'static mut MovementSoundState>,
}

/// The movement sounds' part of each creature's client update, in the client pass's order (the gate's, its
/// [`crate::creature::update_gate::ClientAiMaster`] turns), each creature's whole before the next's (#577):
/// `UpdateMovementSoundState` (0x006AD8F0, core's
/// [`paragon_core::audio::movement_sound_state::update_movement_sound_state`]: `UpdateSoundEmitters`' rustle in a
/// conversation or a cut and its reverb countdown, then the gait), then, where its place changed since its last turn,
/// the position change's rustle (`OnPositionChanged` 0x006B5EF0, core's
/// [`paragon_core::audio::movement_sound_state::position_changed`]). So the CRT stream's draws of the creatures'
/// movement sounds come in the exe's order, inside the rules' frame.
///
/// What the host gives core: the creature's place is its drawing's, which is its model's and its object's alike here,
/// so the animation's place (`AnimBase::GetPosition`) is the same; its mover's state byte is its walker's (0 with
/// none).
///
/// Differences of timing, each a host's: the exe's `UpdateMovementSoundState` runs before the creature's movement
/// (0x006BD53A against slot 0x110 at 0x006BD55A) and reads its place before the step, which this turn, after the
/// movement, reads after it; and the exe rustles inside every call that changes the place, where a place changed
/// outside the movement (a script's jump in the world update) is heard here at the creature's next turn.
pub(crate) fn movement_sound_turns(
    client: Option<ResMut<crate::creature::update_gate::ClientAiMaster>>,
    install: Option<Res<Install>>,
    object_table: Option<Res<Objects>>,
    frame: super::TurnFrame,
    sound: Option<super::MovementSoundTurns>,
) {
    let _phase = paragon_assets::profile::phase("sys creature_sound::movement_sound_turns");
    let Some(mut client) = client else { return };
    let turns = client.turns.drain(..);
    let (Some(install), Some(table), Some(mut sound)) = (install, object_table, sound) else {
        return;
    };
    let data = InstallData::new(&install.0, None);
    let mode = sound.mode.mode();
    let controlled = controlled(&sound.party);
    for (drawing, id, dt) in turns {
        let Some(transform) = crate::transforms::world_transform(&frame.transforms, drawing) else {
            continue;
        };
        let place = game_at(&transform).core();
        let mover_state = frame.walkers.get(drawing).map_or(0, |w| w.sound_state());
        let moved = if let Ok(mut heard) = sound.heard.get_mut(drawing) {
            std::mem::replace(&mut heard.0, place) != place
        } else {
            sound.new_places.insert(drawing, place) != Some(place)
        };
        let Some(entity) = table.entity(id) else { continue };
        let Ok(parts) = sound.creatures.get_mut(entity) else {
            continue;
        };
        let area = parts.place.and_then(|p| {
            let area = sound.objects.get(table.entity(p.area)?).ok()?;
            (area.kind == ObjectType::Area).then_some(p.area)
        });
        let grid = area
            .and_then(|area| sound.grids.get(area))
            .filter(|g| g.columns > 0 && g.rows > 0);
        let cell_sound = |at: CoreVec3| grid.map(|g| g.sound_byte(CoreVec2::new(at.x, at.y)));
        let mut state = parts
            .state
            .as_deref()
            .copied()
            .or_else(|| sound.new_states.get(&entity).copied())
            .unwrap_or_default();
        let mut rustle = |state: &mut MovementSoundState, position, random: &mut Randoms| {
            let Some(materials) = parts
                .model
                .and_then(|model| set_sound_materials(&data, parts.creature, model))
            else {
                return;
            };
            let level = parts.level.map_or(NO_MODEL_LEVEL, |level| level.0);
            let allowed = should_play_movement_sound(&materials.size, level, mode);
            if let Some(path) = update_vegetation_sound(
                &mut state.rustle,
                position,
                vegetation_of(state.surface),
                random,
                allowed,
                |row| vegetation(&data, &materials, row),
            ) {
                sound.rustles.write(VegetationSound {
                    creature: id,
                    path,
                    at: position,
                });
            }
        };
        if mode.is_dialog_or_cutscene() && area.is_some() {
            state.surface = cell_sound(place).unwrap_or(state.surface);
            rustle(&mut state, place, &mut sound.random);
        }
        let height = match (parts.place, parts.model) {
            (Some(_), Some(model)) if sound.objects.get(entity).is_ok_and(|o| o.kind == ObjectType::Creature) => parts
                .creature
                .appearance_height
                .unwrap_or_else(|| apr_base_height(&data, model.appearance, parts.creature.identity.gender)),
            _ => 0.0,
        };
        let random = &mut *sound.random;
        if state.reverb.update(dt, || random.crt_rand()) && emitters_take_reverb(area.is_some(), id == controlled) {
            sound.reverbs.write(EmitterReverb {
                creature: id,
                at: body_emitter_at(place, Some(height)),
            });
        }
        state.gait = movement_sound_gait(mover_state, state.gait, dt);
        if moved {
            if area.is_some() {
                state.surface = cell_sound(place).unwrap_or(0);
            }
            rustle(&mut state, place, &mut sound.random);
        }
        if let Some(mut current) = parts.state {
            *current = state;
        } else {
            sound.new_states.insert(entity, state);
        }
    }
    for (drawing, place) in sound.new_places.drain() {
        sound.commands.entity(drawing).try_insert(HeardAt(place));
    }
    for (entity, state) in sound.new_states.drain() {
        sound.commands.entity(entity).try_insert(state);
    }
}

/// The vegetation's rustles the creatures' turns told (core's [`VegetationSound`], `PlayOneShot` 0x006A5644 in
/// `UpdateVegetationSound` 0x006A5510), each played once at its place, whoever the creature, in the order told; read
/// every frame, played only once the listener is placed.
pub(super) fn play_vegetation(
    mut told: MessageReader<VegetationSound>,
    listener: Res<Listener>,
    mut mixer: ResMut<Mixer>,
) {
    for sound in told.read() {
        if listener.placed {
            play_event(
                &mut mixer,
                &listener,
                &sound.path,
                sound.at.glam(),
                true,
                &[],
                "vegetation",
            );
        }
    }
}
