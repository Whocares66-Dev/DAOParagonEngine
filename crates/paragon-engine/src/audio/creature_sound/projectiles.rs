use bevy::prelude::*;
use paragon_core::audio::materials as sound_tables;
use paragon_core::game::combat::CreatureData;
use paragon_core::world::game::Data;
use paragon_core::world::state::object::{Object, ObjectType, model_state::ModelState};
use paragon_core::world::state::object_table::Objects;
use paragon_data::tables::Tables;

use super::{play_event, start_event};
use crate::audio::mixer::{Listener, Mixer, VoiceId};
use crate::scripting::install_data::InstallData;
use crate::world::level::Install;

/// A projectile's sounds, a ranged attack's arrow or an ability's bolt (CProjectile, DAOLib dev/EFFECTS.md "prj_base"):
/// its row's `SoundFlying` loops from the launch, following it, and stops at the arrival (`CProjectile::Arrive`
/// 0x007E90B0), where the object it ended on plays the impact of the row's `SoundMatType` (its slot +0xD8:
/// `paragon_core::game::effects::projectiles::arrive`).
#[derive(Message, Clone, Debug)]
pub struct ProjectileSound {
    pub shooter: u32,
    pub target: u32,
    /// The prj_base row.
    pub row: i32,
    pub phase: ProjectilePhase,
}

#[derive(Clone, Debug)]
pub enum ProjectilePhase {
    /// Launched from `from` toward `to` (the game's space), arriving after `seconds`.
    Launched { from: Vec3, to: Vec3, seconds: f32 },
    /// Its flight is over (`CProjectile::Arrive` 0x007E90B0). `ended` is the object it ended on (its +0x4C0: its
    /// target, or the object that stopped it) and the projectile's place, in the game's space, where that object's
    /// impact plays; none for a miss's flight or a wall.
    Arrived { ended: Option<(u32, Vec3)> },
    /// Stopped by a wall at `at` (the arrow's sweep, 0x007E8C10, at its static hit 0x007E8CCE), whose surface is a row
    /// of `sound_geometry_mat_types`: the sweep plays the surface's impact there and then (0x007E67F0, see
    /// [`sound_tables::wall_impact`]).
    Wall { at: Vec3, surface: i32 },
}

/// m2da_base's Projectiles, prj_base.
const PROJECTILES: i32 = 1006;

/// A projectile's flying sound under way.
struct InFlight {
    shooter: u32,
    target: u32,
    from: Vec3,
    to: Vec3,
    started: f32,
    seconds: f32,
    voices: Vec<VoiceId>,
}

#[derive(Resource, Default)]
pub(super) struct Flights(Vec<InFlight>);

/// A flying sound left without its arrival (the shot cleared in flight) is stopped this long after it was due.
const FLIGHT_GRACE: f32 = 1.0;

/// The projectiles' sounds (`ProjectileSound`): the flying loop started at the launch and moved along the flight each
/// frame, stopped at the arrival, and the impact on the target.
pub(super) fn projectile_sounds(
    mut mixer: ResMut<Mixer>,
    mut flights: ResMut<Flights>,
    mut events: MessageReader<ProjectileSound>,
    time: Res<Time>,
    install: Res<Install>,
    listener: Res<Listener>,
    object_table: Option<Res<Objects>>,
    targets: Query<(&Object, Option<&CreatureData>, Option<&ModelState>)>,
) {
    let now = time.elapsed_secs();
    let install = &install.0;
    let data = InstallData::new(install, None);
    for ev in events.read() {
        match ev.phase {
            ProjectilePhase::Launched { from, to, seconds } => {
                let cell = install.worksheet_cell(PROJECTILES, ev.row, "SoundFlying").ok();
                let path = cell.as_ref().and_then(|c| c.text()).map_or("", str::trim);
                let voices = start_event(
                    &mut mixer,
                    &listener,
                    path,
                    from,
                    true,
                    true,
                    crate::audio::mixer::EventOwner::Caller,
                    false,
                    &[],
                    "projectile",
                );
                flights.0.push(InFlight {
                    shooter: ev.shooter,
                    target: ev.target,
                    from,
                    to,
                    started: now,
                    seconds,
                    voices,
                });
            }
            ProjectilePhase::Wall { at, surface } => {
                let material = install
                    .worksheet_cell(PROJECTILES, ev.row, "SoundMatType")
                    .ok()
                    .and_then(|c| c.number())
                    .map(|v| v as i32);
                if let Some(p) = sound_tables::wall_impact(&data, material, surface) {
                    play_event(&mut mixer, &listener, &p, at, true, &[], "projectile on a wall");
                } else {
                    debug!("sound: projectile {} on surface {surface} has no impact event", ev.row);
                }
            }
            ProjectilePhase::Arrived { ended } => {
                // The flight sound stops (0x007E9155). A projectile stopped on its way, or a miss, has another target
                // than it was heard leaving for: then its shooter's oldest flight is its own.
                if let Some(i) = flights
                    .0
                    .iter()
                    .position(|f| f.shooter == ev.shooter && f.target == ev.target)
                    .or_else(|| flights.0.iter().position(|f| f.shooter == ev.shooter))
                {
                    for v in flights.0.remove(i).voices {
                        mixer.stop_event(v, false);
                    }
                }
                // The object it ended on plays its impact where the projectile is (0x007E9147).
                let Some((on, at)) = ended else { continue };
                let impact = (|| {
                    let entity = object_table.as_deref()?.entity(on)?;
                    let (target, creature, model) = targets.get(entity).ok()?;
                    let material = data.m2da_int(PROJECTILES, "SoundMatType", ev.row, "")?;
                    match target.kind {
                        ObjectType::Creature => {
                            let column = sound_tables::impact_armour_label(&data, creature?)?;
                            sound_tables::cell_text(&data, "sound_weapon_hits", material, &column)
                        }
                        ObjectType::Placeable => {
                            let label = data.m2da_string(-1, "Label", material, "sound_item_materials")?;
                            let column = paragon_core::trim(&label, &paragon_core::SPACE_AND_TAB)?;
                            data.m2da_string(-1, column, model?.appearance, "placeable_types")
                                .filter(|event| !event.is_empty())
                        }
                        _ => None,
                    }
                })();
                if let Some(p) = impact {
                    play_event(&mut mixer, &listener, &p, at, true, &[], "projectile hit");
                } else {
                    debug!("sound: projectile {} on {on} has no hit event", ev.row);
                }
            }
        }
    }
    flights.0.retain(|f| {
        let t = now - f.started;
        if t > f.seconds + FLIGHT_GRACE {
            for &v in &f.voices {
                mixer.stop_event(v, false);
            }
            return false;
        }
        let along = if f.seconds > 0.0 { (t / f.seconds).min(1.0) } else { 1.0 };
        for &v in &f.voices {
            mixer.set_at(v, f.from.lerp(f.to, along));
        }
        true
    });
}
