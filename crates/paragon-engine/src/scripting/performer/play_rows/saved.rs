//! Rows kept across draws and saves: placed creatures' start rows, saved looping rows, and kept rows.

use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use crate::scripting::install_data::{InstallData, as_data};
use bevy::prelude::*;
use paragon_core::world::state::object_table::ObjectId;

/// A newly built creature awaiting its first play.
#[derive(Component)]
pub enum StartRow {
    New,
    Restored(i32),
}

/// LoadFromStruct (0x00698ED0) sets the saved row before the model exists. BuildModel
/// (0x006BDC70) then plays GetNextAnimation through the normal stream, after any earlier
/// plays from setup and before resumed commands. Showing a saved clip directly would
/// let a queued idle overwrite it while the object's current row still says otherwise.
pub(in crate::scripting) fn start_rows(
    mut commands: Commands,
    placed: Query<(Entity, &Draws, &StartRow)>,
    mut objects: Query<(&ObjectId, &mut paragon_core::animation::playing::PlayingRows)>,
    install: Option<Res<crate::world::level::Install>>,
) {
    let data = install.as_ref().map(|i| InstallData::new(&i.0, None));
    for (entity, draws, start) in &placed {
        let Ok((&ObjectId(object), mut rows)) = objects.get_mut(draws.0) else {
            continue;
        };
        commands.entity(entity).remove::<StartRow>();
        let preserve = match *start {
            StartRow::New => rows.plays() != 0,
            StartRow::Restored(row) => {
                rows.load_saved(row, as_data(data.as_ref()));
                false
            }
        };
        commands.queue(move |world: &mut World| {
            crate::scripting::rules::with_tables(world, |game| {
                paragon_core::animation::playing::model_rebuilt(game, object, preserve);
            });
        });
    }
}

/// Drawings made by the world's scripts after the normal startup pass must
/// start before cutscenes bind them, in the same frame they appear.
pub(crate) fn start_drawn_bodies(world: &mut World) -> Result {
    world.run_system_cached(give_kept_rows)?;
    world.run_system_cached(start_rows)?;
    world.run_system_cached(super::show_played)?;
    Ok(())
}

/// The next rows of the creatures not drawn (core's [`KeptRows`](paragon_core::animation::playing::KeptRows)): given
/// back by a saved game's load (the hero and the pool, [`LoopingRows::of_party`]; an area's creatures, `spawn_area`),
/// kept from a drawing let go while its creature stays ([`keep_drawn_rows`]), taken up by [`give_kept_rows`] when the
/// creature is drawn, and written by a save while it is not (the capture's `LoopingNow`).
#[derive(Resource, Default, Clone, Debug)]
pub struct LoopingRows(pub paragon_core::animation::playing::KeptRows);

impl LoopingRows {
    /// The rows a saved game's load gives back to the hero and each member of the party's pool, where their structs
    /// have one: their loads reach `CCObject::LoadFromStruct` (0x00698ED0) as an area creature's does (the hero's from
    /// `CCPlayer::LoadFromSavegame` 0x0069DBB0, a pool member's from `CCParty::Load` 0x00637D50, each through
    /// `CCCreature::Load` 0x006ABDC0), and they are drawn after the load's area.
    pub fn of_party(save: &paragon_formats::save::Save) -> Self {
        Self(paragon_data::save::capture::looping::loaded_rows(save, None))
    }
}

/// A kept row replaces the model's initial idle, including on a party member drawn later.
pub(in crate::scripting) fn give_kept_rows(
    mut commands: Commands,
    mut kept: ResMut<LoopingRows>,
    drawn: Query<(Entity, &Draws), With<ClipSet>>,
    ids: Query<&ObjectId>,
) {
    if kept.0.is_empty() {
        return;
    }
    let mut took = false;
    for (entity, draws) in &drawn {
        let Ok(&ObjectId(object)) = ids.get(draws.0) else {
            continue;
        };
        if let Some(row) = kept.bypass_change_detection().0.take(object) {
            took = true;
            commands.entity(entity).insert(StartRow::Restored(row));
        }
    }
    if took {
        kept.set_changed();
    }
}

/// The next rows of the drawn creatures that stay while their drawing goes with the level's root (an area left within
/// the list in memory keeps its objects, core's `areas_to_let_go`): kept until they are drawn again, as the exe's body
/// is the creature's own (`CCObject::CreateAnimBase` 0x00694DB0, from the template's read) and plays on. The hero and
/// the party travel and are drawn again at once in the area entered: theirs are not kept. A creature let go (an area of
/// another list, dropped by `leave_areas`) is no longer in the world and keeps nothing.
pub(crate) fn keep_drawn_rows(world: &mut bevy::ecs::world::World) {
    if !crate::scripting::rules::has_rules(world) {
        return;
    }
    world.init_resource::<LoopingRows>();
    world
        .run_system_cached(keep_rows)
        .expect("keeping rows only queries components");
}

fn keep_rows(
    hero: Option<Res<paragon_core::world::ActiveHero>>,
    party: Option<Res<paragon_core::game::party::PartyData>>,
    drawn: Query<(Entity, &Draws), With<ClipSet>>,
    creatures: Query<&ObjectId, With<paragon_core::game::combat::CreatureData>>,
    rows: crate::creature::clipset::Rows,
    mut kept: ResMut<LoopingRows>,
) {
    let (Some(hero), Some(party)) = (hero, party) else {
        return;
    };
    for (entity, draws) in &drawn {
        if let Ok(&ObjectId(object)) = creatures.get(draws.0)
            && object != hero.0
            && !party.membership.pool().contains(&object)
            && let Some(rows) = rows.of(entity)
        {
            kept.0.keep(object, rows.next());
        }
    }
}
