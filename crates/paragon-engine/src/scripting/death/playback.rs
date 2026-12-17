//! Death animation, including the first play, held loops, and resurrection.

mod startup;

use crate::scripting::install_data::InstallData;
use crate::scripting::{Draws, rules};
use crate::world::level::Walker;
use bevy::prelude::*;
use paragon_core::game::effects::death;
use paragon_core::game::performing::DEAD;

/// A drawing that has taken up its creature's death pose.
#[derive(Component)]
pub(crate) struct Dying;

/// Fast pre-check so [`die`] only acquires its `&World` barrier when a creature is dead or dying.
pub(in crate::scripting) fn die_needed(
    dying: Query<(), With<Dying>>,
    drawings: Query<&crate::scripting::objects::Draws, With<crate::scripting::performer::Performer>>,
    objects: Query<(
        &paragon_core::world::state::object::Object,
        Option<&paragon_core::world::properties::set::CreatureProperties>,
    )>,
) -> bool {
    if !dying.is_empty() {
        return true;
    }
    drawings.iter().any(|draws| {
        objects
            .get(draws.0)
            .ok()
            .is_some_and(|(o, props)| paragon_core::world::properties::is_dead_creature(o, props))
    })
}

/// A fresh death plays through StepCommands. Restore a newly drawn corpse once,
/// then keep the Dead loop until resurrection (0x007AB33D..0x007AB3B8).
pub(in crate::scripting) fn die(
    install: Option<Res<crate::world::level::Install>>,
    mut commands: Commands,
    drawings: Query<(Entity, &Draws, Has<Dying>), With<Walker>>,
    mut access: ParamSet<(&World, Query<&mut Walker>)>,
) {
    let Some(install) = install else { return };
    let data = InstallData::new(&install.0, None);
    for (entity, draws, dying) in &drawings {
        let ecs = access.p0();
        let Some(object) = draws.id(ecs) else { continue };
        let world = rules::rules(ecs);
        if !world.creature_dead(object) {
            if dying {
                commands.entity(entity).remove::<Dying>();
            }
            continue;
        }
        let Some(playing) = world.playing(object) else { continue };
        if !dying {
            startup::start_death(&mut access, &mut commands, entity, object, playing);
        } else if death::execute_effect_holds_dead(world, &data, object, playing) {
            commands.queue(move |world: &mut World| {
                rules::with_tables(world, |game| {
                    let fifth = paragon_core::game::performing::BLEND_CODE_FIFTH;
                    paragon_core::animation::play::played(game.world, game.tables, object, DEAD, 1.0, fifth, true);
                });
            });
        }
    }
}
