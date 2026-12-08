use bevy::ecs::system::{Deferred, SystemBuffer, SystemMeta};
use bevy::ecs::world::DeferredWorld;
use bevy::prelude::*;
use paragon_core::audio::movement_sound_state::{self, MovementSoundHost, VegetationSound};
use paragon_core::world::WorldState;

use super::emitters::{Voices, game_at};
use super::play_event;
use crate::audio::mixer::{Listener, Mixer};
use crate::scripting::install_data::InstallData;
use crate::scripting::rules;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::Install;

/// What the movement sounds' turns read of the app: each drawing's place as it stands (its transforms brought up to
/// date, [`crate::transforms::world_transform`]: the client pass runs before the frame's propagation) and its walker.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct TurnFrame<'w, 's> {
    transforms: bevy::transform::helper::TransformHelper<'w, 's>,
    walkers: Query<'w, 's, &'static crate::world::level::hero::Walker>,
}

/// The hosts sampled before any of their turns are applied to core's movement-sound state and CRT stream.
#[derive(Default)]
pub(crate) struct MovementSoundTurns(Vec<(Entity, u32, f32, MovementSoundHost)>);

impl SystemBuffer for MovementSoundTurns {
    fn apply(&mut self, _meta: &SystemMeta, world: &mut World) {
        apply_movement_sound_turns(world, &mut self.0);
    }

    fn queue(&mut self, _meta: &SystemMeta, mut world: DeferredWorld) {
        if self.0.is_empty() {
            return;
        }
        let mut turns = std::mem::take(&mut self.0);
        world
            .commands()
            .queue(move |world: &mut World| apply_movement_sound_turns(world, &mut turns));
    }
}

fn apply_movement_sound_turns(world: &mut World, turns: &mut Vec<(Entity, u32, f32, MovementSoundHost)>) {
    if turns.is_empty() {
        return;
    }
    let Some(install) = Install::of(world).filter(|_| rules::has_rules(world)) else {
        turns.clear();
        return;
    };
    let data = InstallData::new(&install, None);
    // Both rules read object components and share the CRT stream. Keep each creature's two calls together.
    let mut apply = |world: &mut World, mut voices: Option<Mut<Voices>>| {
        let rules = rules::rules_mut(world);
        for (entity, id, dt, host) in turns.drain(..) {
            movement_sound_state::update_movement_sound_state(rules, &data, id, dt, host);
            if let Some(voices) = voices.as_deref_mut()
                && voices.0.entry(entity).or_default().heard_at.replace(host.place) != Some(host.place)
            {
                movement_sound_state::position_changed(rules, &data, id, host.place);
            }
        }
    };
    if world
        .try_resource_scope(|world, voices| apply(world, Some(voices)))
        .is_none()
    {
        apply(world, None);
    }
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
    state: Option<Res<WorldState>>,
    frame: super::TurnFrame,
    mut pending: Deferred<super::MovementSoundTurns>,
) {
    let _phase = paragon_assets::profile::phase("sys creature_sound::movement_sound_turns");
    let Some(mut client) = client else { return };
    let turns = client.turns.drain(..);
    if install.is_none() || state.is_none() {
        return;
    }
    pending.0.extend(turns.filter_map(|(entity, id, dt)| {
        let place = game_at(&crate::transforms::world_transform(&frame.transforms, entity)?).core();
        let mover_state = frame.walkers.get(entity).map_or(0, |w| w.sound_state());
        let host = MovementSoundHost {
            place,
            animation: Some(place),
            mover_state,
        };
        Some((entity, id, dt, host))
    }));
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
