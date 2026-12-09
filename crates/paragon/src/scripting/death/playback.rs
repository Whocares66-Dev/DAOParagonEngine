//! Death animation, including the first play, held loops, and resurrection.

mod startup;

use super::{DeathBodies, DeathRestarted, DeathScratch};
use crate::creature::clipset::PAUSE_ROW;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::{BLEND, clips::load_row};
use bevy::prelude::*;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::effects::death;
use paragon_core::game::performing::DEAD;
use paragon_core::world::state::timer::WorldClock;

/// A creature whose death is being played or played out. The death's clip hands to the loop it goes on to by the clip
/// set's Done rule (`ClipSet::then`, 0x00696C50).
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
    let (Some(install), Some(clock), Some(_)) = (install, clock, table) else {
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
            .filter_map(|(entity, draws, _, _, _, _, dying, ..)| {
                Some((entity, bodies.ids.get(draws.0).ok()?.0, dying.is_some()))
            }),
    );
    for &(entity, object, dying) in drawings.iter() {
        let dead = paragon_core::world::World::from_ecs(access.p0()).creature_dead(object);
        match (dying, dead) {
            (false, false) => {}
            (true, false) => {
                let mut bodies = access.p1();
                let Ok((_, _, performer, mut player, mut transitions, ..)) = bodies.creatures.get_mut(entity) else {
                    continue;
                };
                commands.entity(entity).remove::<Dying>();
                let pause = performer.pause;
                if let Some(mut recorded) = bodies.rows.of_mut(entity) {
                    transitions
                        .play(&mut recorded, &mut player, PAUSE_ROW, pause, BLEND)
                        .repeat();
                }
            }
            // The death's clip played out: the clip set's Done rule hands it to the loop.
            // Each later tick of the death (core `execute_effect_holds_dead`, 0x007AB33D..0x007AB3B8): Dead played
            // looping at the blend code -2.0, a fifth of its own length (a looping row's step, 0x006957A0), where the
            // rule asks. A looping Dead asked for again is not started again (the clip set's play).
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
                let DeathBodies {
                    mut graphs,
                    mut clip_assets,
                    mut creatures,
                    mut rows,
                    ..
                } = access.p1();
                let Ok((_, _, mut performer, mut player, mut transitions, _, _, _, figure)) = creatures.get_mut(entity)
                else {
                    continue;
                };
                let clip = match figure {
                    Some((graph, rest, tree)) => load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        *tree,
                        &mut performer,
                        DEAD,
                    ),
                    None => performer.clips.get(&DEAD).copied(),
                };
                if let Some((dead, length)) = clip
                    && let Some(mut recorded) = rows.of_mut(entity)
                {
                    let ms = paragon_core::game::performing::blend_length(
                        (length * 1000.0) as i32,
                        paragon_core::game::performing::BLEND_CODE_FIFTH,
                    );
                    let blend = std::time::Duration::from_millis(u64::try_from(ms).unwrap_or(0));
                    // slot 0xB0 at 0x007AB388, 0x007AB3B8
                    transitions.play(&mut recorded, &mut player, DEAD, dead, blend).repeat();
                }
            }
            (_, true) => {
                startup::start_death(&mut access, &install.0, &data, &mut commands, &clock, entity, object);
            }
        }
    }
}
