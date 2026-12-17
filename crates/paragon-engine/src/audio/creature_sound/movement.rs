use bevy::prelude::*;
use paragon_core::audio::movement_sound_state::{
    MovementSoundHost, VegetationSound, update_movement_sound_state, update_position_sound,
};
use paragon_core::world::World as RulesWorld;

use super::emitters::game_at;
use super::play_event;
use crate::audio::mixer::{Listener, Mixer};
use crate::scripting::install_data::{InstallData, as_data};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::Install;

/// What the movement sounds' turns read of the app: each drawing's place as it stands (its transforms brought up to
/// date, [`crate::transforms::world_transform`]: the client pass runs before the frame's propagation) and its walker.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct TurnFrame<'w, 's> {
    transforms: bevy::transform::helper::TransformHelper<'w, 's>,
    walkers: Query<'w, 's, &'static crate::world::level::hero::Walker>,
}

/// The movement sounds' part of each creature's client update (`CCCreature::AIUpdate` 0x006BD4D0), in the
/// client pass's order (the gate's [`crate::creature::update_gate::ClientAiMaster`] turns), each creature's whole
/// before the next's (#577): core's `UpdateMovementSoundState` (0x006AD8F0, [`update_movement_sound_state`]) with what
/// the host holds of it ([`MovementSoundHost`]: its drawing's place, which is its animation's, and its walker's state
/// byte), then, where the steps the host's walk wrote moved its place since the place last heard, core's
/// `OnPositionChanged` part ([`update_position_sound`]); a SetPosition of the rules hears its change inside the call. The
/// rules run once the client pass's systems have read the drawings, in the turns' order.
pub(crate) fn movement_sound_turns(
    mut commands: Commands,
    client: Option<ResMut<crate::creature::update_gate::ClientAiMaster>>,
    frame: TurnFrame,
) {
    let _phase = paragon_assets::profile::phase("sys creature_sound::movement_sound_turns");
    let Some(mut client) = client else { return };
    let hosts: Vec<(u32, f32, MovementSoundHost)> = client
        .turns
        .drain(..)
        .filter_map(|(drawing, id, dt)| {
            let place = game_at(&crate::transforms::world_transform(&frame.transforms, drawing)?).core();
            let mover_state = frame.walkers.get(drawing).map_or(0, |w| w.sound_state());
            Some((
                id,
                dt,
                MovementSoundHost {
                    place,
                    animation: Some(place),
                    mover_state,
                },
            ))
        })
        .collect();
    if hosts.is_empty() {
        return;
    }
    commands.queue(move |world: &mut World| {
        let install = Install::of(world);
        let data = InstallData::of(install.as_deref());
        let Some(data) = as_data(data.as_ref()) else { return };
        let rules = RulesWorld::from_ecs_mut(world);
        for (id, dt, host) in hosts {
            update_movement_sound_state(rules, data, id, dt, host);
            let place = rules.place(id).map(|p| p.position);
            if let Some(place) = place
                && rules.movement_sound_state(id).is_none_or(|s| s.heard != Some(place))
            {
                update_position_sound(rules, data, id, place);
            }
        }
    });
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
