//! Rows kept across draws and saves: placed creatures' start rows, saved looping rows, and kept rows.

use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use crate::scripting::performer::clips::RowAssets;
use bevy::prelude::*;
use paragon_core::animation::body_animation_loops;
use paragon_core::world::state::object_table::ObjectId;
use std::time::Duration;

use super::SavedAnimation;

/// A newly built creature awaiting its first play.
#[derive(Component)]
pub struct StartRow;

/// BuildModel (0x006BDC70) plays GetNextAnimation before scripts and effects take over.
/// A successful restore has already started its own row through SetCurrentAnimation.
pub(in crate::scripting) fn start_rows(
    mut commands: Commands,
    placed: Query<(Entity, &Draws), With<StartRow>>,
    objects: Query<(&ObjectId, &paragon_core::animation::playing::PlayingRows)>,
) {
    for (entity, draws) in &placed {
        let Ok((&ObjectId(object), rows)) = objects.get(draws.0) else {
            continue;
        };
        commands.entity(entity).remove::<StartRow>();
        let preserve = rows.plays() != 0;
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
    world.run_system_cached(saved_animations)?;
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

/// Each creature drawn whose next row is kept given it as a restored creature's [`SavedAnimation`], played by
/// [`saved_animations`] as the load plays it (`CCObject::LoadFromStruct` 0x00698ED0): the row its save gave back, or
/// the one its drawing let go of left, which the exe's body, never let go, plays on.
pub(in crate::scripting) fn give_kept_rows(
    mut commands: Commands,
    mut kept: ResMut<LoopingRows>,
    drawn: Query<(Entity, &Draws), (With<ClipSet>, Without<SavedAnimation>)>,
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
            commands.entity(entity).insert(SavedAnimation(row));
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

/// Each restored creature's [`SavedAnimation`] given to its animation set as the load gives it, once its clips are in:
/// not through `CCObject::Play` (no replacement row, no draw for the pause's speed, no look-at resumed), but straight
/// to the base (`AnimBase::SetCurrentAnimation` 0x00A5FCC0, the call at 0x00699045: speed 1.0, the blend
/// [`LOAD_BLEND`](paragon_core::animation::playing::LOAD_BLEND)), the row made the next first
/// ([`ClipSet::load_saved`]). A creature whose trees have no clip for the row keeps the pause. Before [`start_rows`]
/// and [`super::play_rows`], so that a command the load resumed plays over it, as it does in the exe.
pub(in crate::scripting) fn saved_animations(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut assets: RowAssets,
    mut placed: Query<(
        Entity,
        &SavedAnimation,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
    )>,
    mut bodies: crate::creature::clipset::RowsMut,
) {
    let data = InstallData::new(&install.0, None);
    for (entity, saved, mut performer, mut player, mut set, graph, rest, tree) in &mut placed {
        commands.entity(entity).remove::<SavedAnimation>();
        let row = saved.0;
        let node = if row == crate::creature::clipset::PAUSE_ROW {
            if let Some((_, _, tree_name)) =
                crate::scripting::performer::clips::row_file_with_tree(&install.0, *tree, &performer, row)
            {
                set.set_node_tree(performer.pause, tree_name);
            }
            Some(performer.pause)
        } else {
            assets
                .load_row_with_tree(&install.0, graph, rest, *tree, &mut performer, row)
                .map(|(node, _, tree_name)| {
                    if let Some(tree_name) = tree_name {
                        set.set_node_tree(node, tree_name);
                    }
                    node
                })
        };
        let Some(node) = node else {
            continue;
        };
        let Some(mut recorded) = bodies.of_mut(entity) else {
            continue;
        };
        let blend = Duration::from_secs_f32(1.0 / paragon_core::animation::playing::LOAD_BLEND);
        let playing = set.load_saved(&mut recorded, &mut player, row, node, blend);
        // The clip repeats as the node of the body's trees says, once its model is built
        // (`AnimBase::IsAnimationLooping` 0x00A5E940 asks the same node), though the rows' next was the table's.
        if body_animation_loops(&data, Some(recorded.trees()), row) {
            playing.repeat();
        }
    }
}
