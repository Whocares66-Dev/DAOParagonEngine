//! Reactive host sync for creature animation-tree changes (`paragon_core::animation::body_trees`).
//!
//! `paragon-core` owns `PlayingRows::trees` and executes `ApplyAnimationTree` (0x006B5B30) and `UpdateWeaponTrees`
//! (0x006A56B0) synchronously whenever a creature has a drawn body (`PlayingRows`). This module drains any pre-draw
//! `CreatureData::tree_orders` / ability `reapply_tree_orders`, consumes [`BodyTreeEvent`] host side effects
//! (`stop_tree` and `LookAt::start_part_clips`), and keeps `Performer::clips` mirrored to `PlayingRows::trees`.

use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use paragon_core::animation::body_trees::BodyTreeEvent;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::abilities::held::Abilities;
use paragon_core::game::combat::CreatureData;
use paragon_core::world::state::object_table::{ObjectId, Objects};
use std::collections::HashSet;

/// Shared cursor over [`BodyTreeEvent`] so both `apply_cast_trees` (`CreatureStep`) and `apply_mode_trees`
/// (post-`world_frame`) consume each tree-removal / look-at-restart event exactly once.
#[derive(Resource, Default)]
struct HandledTreeEvents(MessageCursor<BodyTreeEvent>);

/// Whether a tree of the applied set, named without its `.anb`, has a node for the animation row.
pub(super) fn tree_has(install: &paragon_assets::Index, tree: &str, row: i32) -> bool {
    install.anim_clip_in_tree(&format!("{tree}.anb"), row).is_some()
}

/// Stop the removed tree's loaded nodes and release their attachments before its replacement plays.
/// The held root motion may be a different row, including one not loaded into the player's clip cache.
pub(super) fn stop_tree(commands: &mut Commands, entity: Entity, name: String, nodes: Vec<AnimationNodeIndex>) {
    commands.queue(move |world: &mut World| {
        stop_tree_now(world, entity, &name, &nodes);
    });
}

fn stop_tree_now(world: &mut World, entity: Entity, name: &str, nodes: &[AnimationNodeIndex]) {
    if let Some(install) = crate::world::level::Install::of(world)
        && let Some(tree) = install.animation_tree(name)
    {
        let data = InstallData::new(&install, None);
        crate::creature::root_motion::write_record(world, entity, |record| {
            record.stop_tree_animations(&data, &tree);
        });
    }
    if !nodes.is_empty()
        && let Ok(mut drawing) = world.get_entity_mut(entity)
        && let Ok((mut set, mut player)) = drawing.get_components_mut::<(&mut ClipSet, &mut AnimationPlayer)>()
    {
        set.stop_clip_group(&mut player, nodes);
    }
}

/// Drains pending tree orders, handles [`BodyTreeEvent`] host side effects, mirrors `PlayingRows::trees` onto
/// `Performer::clips`, and trims undrawn creatures' queues.
pub(in crate::scripting) fn apply_mode_trees(world: &mut World) {
    if !world.contains_resource::<Objects>() {
        return;
    }
    let figures: Vec<(Entity, Entity, u32)> = {
        let mut q = world.query::<(Entity, &Draws, &Performer)>();
        let mut out = Vec::new();
        for (entity, draws, _) in q.iter(world) {
            if let Some(&ObjectId(id)) = world.get::<ObjectId>(draws.0) {
                out.push((entity, draws.0, id));
            }
        }
        out
    };
    let mut drawn = HashSet::with_capacity(figures.len());
    for (entity, object, id) in figures {
        drawn.insert(id);
        drain_orders_for(world, entity, object, id);
    }
    handle_tree_events(world);
    sync_all_clip_caches(world);
    let mut undrawn = world.query::<(&ObjectId, &mut CreatureData)>();
    paragon_core::game::performing::trim_undrawn_trees(undrawn.iter_mut(world), &drawn);
}

/// Applies waiting tree orders and handles [`BodyTreeEvent`]s for `entity` synchronously before its step measures or
/// plays a row.
pub(in crate::scripting) fn apply_cast_trees(In(entity): In<Entity>, world: &mut World) {
    if !world.contains_resource::<Objects>() {
        return;
    }
    let Some(object) = world.get::<Draws>(entity).map(|d| d.0) else {
        return;
    };
    let Some(&ObjectId(id)) = world.get::<ObjectId>(object) else {
        return;
    };
    drain_orders_for(world, entity, object, id);
    handle_tree_events(world);
    sync_clip_cache_for(world, entity, object);
}

/// Drains any pre-draw `CreatureData::tree_orders` and (on a newly built figure) `Abilities::reapply_tree_orders`
/// through `paragon-core`'s single `body_trees::apply_tree_order`.
fn drain_orders_for(world: &mut World, entity: Entity, object: Entity, id: u32) {
    let new_figure = world.get::<Performer>(entity).is_some_and(|p| p.trees_built);
    if new_figure && let Some(mut p) = world.get_mut::<Performer>(entity) {
        p.trees_built = false;
    }
    let has_orders = world
        .get::<CreatureData>(object)
        .is_some_and(|c| !c.tree_orders.is_empty());
    let mut orders = if has_orders {
        world
            .get_mut::<CreatureData>(object)
            .map(|mut c| paragon_core::game::performing::due_tree_orders(&mut c))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    if new_figure && let Some(abilities) = world.get::<Abilities>(object) {
        orders.extend(abilities.reapply_tree_orders());
    }
    if orders.is_empty() || world.get::<ClipSet>(entity).is_none() || world.get::<PlayingRows>(object).is_none() {
        return;
    }
    crate::scripting::rules::with_tables(world, |game| {
        for order in orders {
            paragon_core::animation::body_trees::apply_tree_order(game.world, game.tables, id, order);
        }
    });
}

/// Consumes [`BodyTreeEvent`]s emitted by `paragon-core`: stops removed trees' Bevy clip nodes and root motion, and
/// restarts look-at part clips (`LookAt::StartPartClips` 0x006C9EF0).
fn handle_tree_events(world: &mut World) {
    if !world.contains_resource::<Messages<BodyTreeEvent>>() {
        return;
    }
    world.init_resource::<HandledTreeEvents>();
    let events: Vec<BodyTreeEvent> = world.resource_scope(|world, mut cursor: Mut<HandledTreeEvents>| {
        let messages = world.resource::<Messages<BodyTreeEvent>>();
        cursor.0.read(messages).cloned().collect()
    });
    if events.is_empty() {
        return;
    }
    let install = crate::world::level::Install::of(world);
    for event in events {
        match event {
            BodyTreeEvent::TreeRemoved { object, tree } => {
                let Some(drawing) = drawing_of(world, object) else {
                    continue;
                };
                let mut nodes = world
                    .get::<ClipSet>(drawing)
                    .map(|set| set.nodes_of_tree(&tree))
                    .unwrap_or_default();
                if let (Some(install), Some(performer)) = (install.as_deref(), world.get::<Performer>(drawing)) {
                    for (&row, &(node, _)) in performer.clips.iter() {
                        if tree_has(install, &tree, row) && !nodes.contains(&node) {
                            let owned = performer
                                .clips
                                .trees()
                                .playable_names()
                                .find(|t| tree_has(install, t, row));
                            if owned.is_none_or(|t| t.eq_ignore_ascii_case(&tree)) {
                                nodes.push(node);
                            }
                        }
                    }
                }
                stop_tree_now(world, drawing, &format!("{tree}.anb"), &nodes);
            }
            BodyTreeEvent::RestartLookAt { object } => {
                let Some(drawing) = drawing_of(world, object) else {
                    continue;
                };
                let mut figures =
                    world.query::<(&crate::creature::figure::FigureOf, &mut crate::creature::lookat::LookAt)>();
                for (of, mut look) in figures.iter_mut(world) {
                    if of.0 == drawing {
                        look.start_part_clips(); // StartPartClips CALL 0x006C9EF0 at 0x006B5CD8
                    }
                }
            }
        }
    }
}

fn drawing_of(world: &mut World, object: u32) -> Option<Entity> {
    let holder = world.get_resource::<Objects>()?.entity(object)?;
    let mut q = world.query::<(Entity, &Draws)>();
    q.iter(world).find_map(|(entity, draws)| (draws.0 == holder).then_some(entity))
}

fn sync_all_clip_caches(world: &mut World) {
    let install = crate::world::level::Install::of(world);
    let pairs: Vec<(Entity, Entity)> = {
        let mut q = world.query::<(Entity, &Draws, &Performer)>();
        q.iter(world).map(|(e, d, _)| (e, d.0)).collect()
    };
    for (entity, object) in pairs {
        sync_clip_cache_with(world, install.as_deref(), entity, object);
    }
}

fn sync_clip_cache_for(world: &mut World, entity: Entity, object: Entity) {
    let install = crate::world::level::Install::of(world);
    sync_clip_cache_with(world, install.as_deref(), entity, object);
}

fn sync_clip_cache_with(world: &mut World, install: Option<&paragon_assets::Index>, entity: Entity, object: Entity) {
    let Some(trees) = world.get::<PlayingRows>(object).map(|r| r.trees().clone()) else {
        return;
    };
    let stale = world
        .get::<Performer>(entity)
        .is_some_and(|p| p.clips.trees().stamp() != trees.stamp());
    if stale && let Some(mut performer) = world.get_mut::<Performer>(entity) {
        crate::scripting::performer::clips::follow_trees(install, &mut performer, &trees);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::animation::play::RowPlay;
    use paragon_core::math::Vec3 as CoreVec3;
    use paragon_core::world::properties::TreeOrder;
    use paragon_core::world::state::object::ObjectType;

    /// AnimBase::RemoveTree (0x00A62030) stops every clip from the removed tree, not only the
    /// body's current row. A held track must end even when no replacement row is played.
    #[test]
    fn removing_a_tree_stops_its_clips_and_releases_a_held_track() {
        use crate::scripting::rules::{rules, rules_mut};
        use paragon_core::ai::movement::root_motion::Record;
        use paragon_core::animation::trees::{APPLY, REMOVE};

        let Some(install) = crate::test_support::install() else {
            return;
        };
        let gad = crate::creature::root_motion::gad(&install, "mh_m.mov_wf_p_lfoot.ani").unwrap();
        let (mut app, entity, id) = crate::scripting::performer::tests_support::pose_app();
        app.add_message::<RowPlay>().add_systems(Update, apply_mode_trees);
        rules_mut(app.world_mut()).apply_animation_tree(id, APPLY, "pose", false);
        app.update();
        let node = AnimationNodeIndex::new(5);
        app.world_mut()
            .get_mut::<Performer>(entity)
            .unwrap()
            .clips
            .insert(152, (node, 1.0));
        app.world_mut().get_mut::<AnimationPlayer>(entity).unwrap().start(node);
        let w = rules_mut(app.world_mut());
        w.creature_mut(id).unwrap().root_motion = Record::start(
            crate::creature::root_motion::record_clip(gad),
            CoreVec3::ZERO,
            CoreVec3::Y,
            1.0,
            1.0,
            1.0,
        )
        .of_row(152);
        w.apply_animation_tree(id, REMOVE, "other", false);
        app.update();
        assert!(
            rules(app.world())
                .creature(id)
                .unwrap()
                .root_motion
                .is_root_motion_clip_held()
        );
        rules_mut(app.world_mut()).apply_animation_tree(id, REMOVE, "pose.anb", false);
        app.update();
        assert!(
            !rules(app.world())
                .creature(id)
                .unwrap()
                .root_motion
                .is_root_motion_clip_held()
        );
        assert!(
            app.world()
                .get::<AnimationPlayer>(entity)
                .unwrap()
                .animation(node)
                .is_none()
        );
        assert_eq!(
            app.world_mut().get_mut::<ClipSet>(entity).unwrap().take_released(),
            [node]
        );
    }

    /// SETACTIVE 0x006618B0 calls Play with flag 1. Even without a clip, 0x006AA7E0 stops both rates.
    #[test]
    fn clip_sites_missing_appear_row_releases_both_rates() {
        use crate::scripting::performer::play_rows::play_rows;
        use crate::scripting::rules;
        let (mut app, _, creature) = crate::scripting::performer::tests_support::pose_app();
        app.add_message::<RowPlay>().add_systems(Update, play_rows);
        let w = rules::rules_mut(app.world_mut());
        let partner = w.add(ObjectType::Creature, "b", "", w.module(), CoreVec3::Y);
        for (a, b) in [(creature, partner), (partner, creature)] {
            let align = w.sync_align_mut(a).unwrap();
            align.partner = Some(b);
            let record = align.record_mut();
            record.creature = Some(b);
            record.a = Some(3);
            record.b = Some(0);
            record.rate = 1.0;
        }
        app.world_mut().write_message(RowPlay {
            object: creature,
            row: 999,
            blend: -1.0,
        });
        app.update();
        let w = rules::rules(app.world());
        assert_eq!((w.sync_rate_runs(creature), w.sync_rate_runs(partner)), (false, false));
    }

    #[test]
    fn row_assets_only_dirty_clip_stores_when_making_a_clip() {
        use crate::audio::creature_sound::ClipNames;
        use crate::creature::anim::ClipCache;
        use crate::scripting::performer::play_rows::show_played;
        use paragon_core::animation::play::Played;
        let (mut app, drawing, creature) = crate::scripting::performer::tests_support::pose_app();
        app.init_resource::<crate::scripting::performer::play_rows::Shown>()
            .add_message::<Played>()
            .add_systems(Update, show_played);
        let ticks = |app: &App| {
            let world = app.world();
            let graph_handle_changed = world
                .entity(drawing)
                .get_ref::<AnimationGraphHandle>()
                .unwrap()
                .last_changed();
            (
                world
                    .get_resource_ref::<Assets<AnimationGraph>>()
                    .unwrap()
                    .last_changed(),
                graph_handle_changed,
                [
                    world
                        .get_resource_ref::<Assets<AnimationClip>>()
                        .unwrap()
                        .last_changed(),
                    world.get_resource_ref::<ClipNames>().unwrap().last_changed(),
                    world.get_resource_ref::<ClipCache>().unwrap().last_changed(),
                ],
            )
        };
        let mut before = ticks(&app);
        app.update();
        assert_eq!(ticks(&app), before);
        for (row, created) in [(999, false), (152, true), (152, false), (364, true), (364, false)] {
            app.world_mut().write_message(Played {
                object: creature,
                row,
                speed: 1.0,
                blend: -1.0,
                restart: true,
            });
            app.update();
            let after = ticks(&app);
            // Adding a clip mutates the graph untracked and marks AnimationGraphHandle changed for same-frame priming;
            // a missing or cached row touches neither.
            assert_eq!(after.0, before.0);
            assert_eq!(after.1 != before.1, created);
            for (old, new) in before.2.into_iter().zip(after.2) {
                assert_eq!(old != new, created);
            }
            before = after;
        }
        // Rise and Die each create one clip when first shown. Replaying either reuses it.
        assert_eq!(app.world().resource::<Assets<AnimationClip>>().len(), 2);
    }

    #[test]
    fn idle_drawings_and_undrawn_creatures_with_lone_weapon_trees_do_not_trigger_change_detection() {
        #[derive(Resource, Default)]
        struct ChangedCount(Vec<usize>);

        let mut world = paragon_core::world::World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), CoreVec3::ZERO);
        let id = world.add(ObjectType::Creature, "c", "", area, CoreVec3::ZERO);
        world.creature_mut(id).unwrap().tree_orders = vec![
            TreeOrder::Apply {
                kind: paragon_core::animation::trees::APPLY,
                name: "temp_tree".to_owned(),
            },
            TreeOrder::WeaponTrees { equip: true },
        ];
        let mut app = App::new();
        world.move_into(app.world_mut());
        crate::scripting::performer::tests_support::creature(&mut app);
        app.add_message::<RowPlay>()
            .init_resource::<ChangedCount>()
            .add_systems(
                Update,
                (
                    apply_mode_trees,
                    |changed: Query<(), Or<(Changed<CreatureData>, Changed<Performer>, Changed<PlayingRows>)>>,
                     mut seen: ResMut<ChangedCount>| {
                        seen.0.push(changed.iter().count());
                    },
                )
                    .chain(),
            );
        // Frame 1 trims the Apply order and leaves only [WeaponTrees { equip: true }].
        app.update();
        let entity = app.world().resource::<Objects>().entity(id).unwrap();
        assert_eq!(
            app.world().get::<CreatureData>(entity).unwrap().tree_orders,
            vec![TreeOrder::WeaponTrees { equip: true }]
        );
        // Neither the idle performer nor the undrawn creature needs a write on frame 2.
        app.update();
        assert_eq!(
            app.world().resource::<ChangedCount>().0.last(),
            Some(&0),
            "the idle pass dirtied animation components"
        );
    }
}
