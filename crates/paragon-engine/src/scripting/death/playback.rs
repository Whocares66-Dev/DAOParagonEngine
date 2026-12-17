//! Death animation, including the first play, held loops, and resurrection.

mod startup;

use super::{DeathBodies, DeathRestarted, DeathScratch};
use crate::scripting::install_data::InstallData;
use bevy::prelude::*;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::effects::death;
use paragon_core::game::performing::DEAD;
use paragon_core::world::state::timer::WorldClock;

/// A creature whose death is being played or played out: its first tick was played ([`startup::start_death`]); its
/// clip hands on to its next row by core's Done (0x00696C50).
#[derive(Component)]
pub(crate) struct Dying;

/// Fast pre-check so [`die`] only acquires its `&World` barrier when a creature is dead, dying, or restarting death.
pub(in crate::scripting) fn die_needed(
    restarted: Query<(), With<DeathRestarted>>,
    dying: Query<(), With<Dying>>,
    drawings: Query<&crate::scripting::objects::Draws, With<crate::scripting::performer::Performer>>,
    objects: Query<(
        &paragon_core::world::state::object::Object,
        Option<&paragon_core::world::properties::set::CreatureProperties>,
    )>,
) -> bool {
    if !restarted.is_empty() || !dying.is_empty() {
        return true;
    }
    drawings.iter().any(|draws| {
        objects
            .get(draws.0)
            .ok()
            .is_some_and(|(o, props)| paragon_core::world::properties::is_dead_creature(o, props))
    })
}

/// Plays the death step in drawing order. Core's read-only rules observe each preceding play before the next one.
pub(in crate::scripting) fn die(
    install: Option<Res<crate::world::level::Install>>,
    clock: Option<Res<WorldClock>>,
    table: Option<Res<paragon_core::world::state::object_table::Objects>>,
    mut commands: Commands,
    mut access: ParamSet<(&World, DeathBodies)>,
    mut scratch: Local<DeathScratch>,
) {
    let (Some(install), Some(_), Some(_)) = (install, clock, table) else {
        return;
    };
    let data = InstallData::new(&install.0, None);
    let DeathScratch { restarted, drawings } = &mut *scratch;
    restarted.clear();
    drawings.clear();
    let bodies = access.p1();
    // A restarted ExecuteEffect plays its first tick again on every drawing of that object.
    for (entity, draws) in &bodies.restarted {
        if let Ok(id) = bodies.ids.get(draws.0) {
            restarted.push(id.0);
        }
        commands.entity(entity).remove::<DeathRestarted>();
    }
    drawings.extend(
        bodies
            .creatures
            .iter()
            .filter_map(|(entity, draws, _, dying)| Some((entity, bodies.ids.get(draws.0).ok()?.0, dying.is_some()))),
    );
    for &(entity, object, dying) in drawings.iter() {
        let dead = paragon_core::world::World::from_ecs(access.p0()).creature_dead(object);
        match (dying, dead) {
            (false, false) => {}
            // Raised again: its way out is sub-action 51's, as for any effect gone (the effect poses' end).
            (true, false) => {
                commands.entity(entity).remove::<Dying>();
            }
            // Each later tick of the death (core `execute_effect_holds_dead`, 0x007AB33D..0x007AB3B8): Dead played
            // looping at the blend code -2.0, a fifth of its own length (a looping row's step, 0x006957A0), where the
            // rule asks. A looping Dead asked for again is not started again (the one play's restart test).
            (true, true) if !restarted.contains(&object) => {
                let Some(playing) = access.p1().rows.of(entity).map(PlayingRows::current) else {
                    continue;
                };
                if !death::execute_effect_holds_dead(
                    paragon_core::world::World::from_ecs(access.p0()),
                    &data,
                    object,
                    playing,
                ) {
                    continue;
                }
                // slot 0xB0 at 0x007AB388, 0x007AB3B8: `Play(3, 1.0, -2.0, 1)`, the one play's.
                commands.queue(move |world: &mut World| {
                    crate::scripting::rules::with_tables(world, |game| {
                        let fifth = paragon_core::game::performing::BLEND_CODE_FIFTH;
                        paragon_core::animation::play::played(game.world, game.tables, object, DEAD, 1.0, fifth, true);
                    });
                });
            }
            (_, true) => {
                startup::start_death(&mut access, &mut commands, entity, object);
            }
        }
    }
}
