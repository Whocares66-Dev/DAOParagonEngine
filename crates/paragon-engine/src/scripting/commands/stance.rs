//! Reactive host sync for a creature's combat or exploration animation stance.
//!
//! `paragon-core` owns `PlayingRows::trees` and `PlayingRows::combat_trees` (`SetCombatTrees` 0x006A7F30,
//! `paragon_core::animation::body_trees::set_combat_trees`). This module drains any upper-body `PendingCombatBody`
//! overlays, forwards any host-side stance requests (`Performer::stance_wanted` from overlay completion, cutscene
//! bind, or load init) through `body_trees::set_combat_trees`, and mirrors `PlayingRows` onto `Performer` and
//! `Walker`.

use crate::creature::anim::sampling::marks_raised;
use crate::creature::clipset::ClipSet;
use crate::scripting::objects::Draws;
use crate::scripting::performer::{Performer, clips::load_row_system, combat_moves::play_overlay_for_weapons};
use bevy::prelude::*;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::combat::combat_state::{self, PendingCombatBody};
use paragon_core::game::performing::is_animation_active;
use paragon_core::world::state::object::Object;

/// Syncs the active creature's stance at the head of its `CreatureStep` turn.
pub(in crate::scripting) fn stance(world: &mut World) {
    let Some(entity) = world
        .get_resource::<crate::scripting::world_pass::PassCreature>()
        .and_then(|p| p.entity)
    else {
        return;
    };
    apply_stance_for(world, entity, false);
}

/// Applies any pending stance / `SetCombatTrees` request on a single `entity` immediately (used by `bound_to_cut`).
pub(in crate::scripting) fn apply_stance_system(In(entity): In<Entity>, world: &mut World) {
    apply_stance_for(world, entity, false);
}

/// Drains pending stance / `SetCombatTrees` changes across all drawn creatures after `show_played` so combat-tree
/// switches take effect in the same frame instead of waiting for the next `CreatureStep` turn.
pub(in crate::scripting) fn sync_stances(world: &mut World) {
    let entities: Vec<Entity> = {
        let mut q = world.query::<(Entity, &Draws, &Performer)>();
        let mut out = Vec::new();
        for (entity, draws, performer) in q.iter(world) {
            let rows = world.get::<PlayingRows>(draws.0);
            let needs_sync = !performer.stance_known
                || performer.stance_wanted != performer.in_combat()
                || rows.is_some_and(|r| {
                    r.combat_trees() != performer.in_combat()
                        || r.trees().stamp() != performer.clips.trees().stamp()
                })
                || world.get::<PendingCombatBody>(draws.0).is_some();
            if needs_sync {
                out.push(entity);
            }
        }
        out
    };
    for entity in entities {
        apply_stance_for(world, entity, true);
    }
}

fn apply_stance_for(world: &mut World, entity: Entity, show_replay: bool) {
    let Some(holder) = world.get::<Draws>(entity).map(|d| d.0) else {
        return;
    };
    let Some((object, weapons_drawn, keeps_drawn, combat_state)) = world
        .get::<Object>(holder)
        .zip(world.get::<CreatureData>(holder))
        .map(|(obj, c)| {
            (
                obj.id,
                c.combat.weapons_drawn(),
                c.combat.keeps_weapons_drawn(),
                c.combat.state(),
            )
        })
    else {
        return;
    };
    let Some(rows_snapshot) = world.get::<PlayingRows>(holder).cloned() else {
        return;
    };
    let asked = if world.get::<PendingCombatBody>(holder).is_some() {
        world
            .entity_mut(holder)
            .take::<PendingCombatBody>()
            .map_or_else(Vec::new, |p| p.0)
    } else {
        Vec::new()
    };

    // 1. Initialize load-time combat trees once, and apply any PendingCombatBody overlays / tree flags.
    let mut overlay_rows: Vec<(i32, [i32; 2])> = Vec::new();
    let mut asked_trees: Option<bool> = None;
    for change in asked {
        match change {
            combat_state::BodyChange::Overlay { row, unless } => overlay_rows.push((row, unless)),
            combat_state::BodyChange::Trees(on) => asked_trees = Some(on),
        }
    }
    for (row, unless) in overlay_rows {
        let playing = Some(rows_snapshot.current());
        let active = world.get::<Performer>(entity).zip(world.get::<AnimationPlayer>(entity)).is_some_and(
            |(performer, player)| {
                unless.iter().any(|&r| {
                    let overlay = performer.clips.get(&r).and_then(|&(node, _)| {
                        let weight = player.animation(node)?.weight();
                        marks_raised(weight).then_some((r, weight))
                    });
                    is_animation_active(playing, overlay, r)
                })
            },
        );
        if !active {
            let needs_load = world
                .get::<Performer>(entity)
                .is_some_and(|p| !p.clips.contains_key(&row));
            if needs_load {
                let _ = world.run_system_cached_with(load_row_system, (entity, row));
            }
            let draw = row == combat_state::OVERLAY_DRAW;
            if let Ok(mut e) = world.get_entity_mut(entity)
                && let Ok((performer, mut player, mut set)) =
                    e.get_components_mut::<(&Performer, &mut AnimationPlayer, &mut ClipSet)>()
            {
                play_overlay_for_weapons(performer, &mut player, &mut set, weapons_drawn, draw);
            }
        }
    }

    // 2. Reconcile `PlayingRows::combat_trees` (core's authoritative flag) with host-side `Performer::stance_wanted`.
    let core_flag = rows_snapshot.combat_trees();
    let target_fighting = {
        let Some(p) = world.get::<Performer>(entity) else {
            return;
        };
        let was_in_combat = p.in_combat();
        let mut next_wanted = p.stance_wanted;
        let init_needed = !p.stance_known;
        if init_needed {
            next_wanted = if core_flag != was_in_combat {
                core_flag
            } else {
                combat_state::combat_trees_at_load(combat_state, keeps_drawn, weapons_drawn)
            };
        }
        if let Some(on) = asked_trees {
            next_wanted = on;
        } else if core_flag != was_in_combat {
            // `paragon-core` already executed `SetCombatTrees(core_flag)` synchronously on `PlayingRows`.
            next_wanted = core_flag;
        }
        if init_needed || next_wanted != p.stance_wanted {
            if let Some(mut performer) = world.get_mut::<Performer>(entity) {
                performer.stance_known = true;
                performer.stance_wanted = next_wanted;
            }
        }
        next_wanted
    };

    // If a host-side caller (load init, overlay finish, cutscene bind, set_weapon_state) changed `stance_wanted`,
    // execute `SetCombatTrees` through `paragon-core`'s single authoritative function.
    if target_fighting != core_flag {
        // Ensure `PlayingRows::appearance` reflects the drawing's `ClipTree` when `ModelState::appearance == 0`.
        if let Some(clip_tree) = world.get::<crate::world::level::ClipTree>(entity).copied()
            && let Some(mut rows) = world.get_mut::<PlayingRows>(holder)
            && rows.appearance() == 0
        {
            rows.set_appearance(clip_tree.appearance);
        }
        let had_tables = world.contains_resource::<paragon_core::world::state::object_table::Objects>();
        if had_tables {
            crate::scripting::rules::with_tables(world, |game| {
                paragon_core::animation::body_trees::set_combat_trees(
                    game.world,
                    game.tables,
                    object,
                    target_fighting,
                );
            });
        } else if let Some(mut rows) = world.get_mut::<PlayingRows>(holder) {
            rows.set_combat_trees_flag(target_fighting);
        }
    }

    // 3. Reactively mirror `PlayingRows::trees` and `PlayingRows::combat_trees` onto `Performer` and `Walker`.
    let Some(rows_now) = world.get::<PlayingRows>(holder).cloned() else {
        return;
    };
    let fighting = rows_now.combat_trees();
    let (trees_stale, flag_stale) = world
        .get::<Performer>(entity)
        .map_or((false, false), |p| {
            (
                p.clips.trees().stamp() != rows_now.trees().stamp(),
                p.in_combat() != fighting,
            )
        });
    if trees_stale || flag_stale {
        let install = crate::world::level::Install::of(world);
        if let Ok(mut e) = world.get_entity_mut(entity) {
            let mut stance_to_apply = None;
            if let Some(mut performer) = e.get_mut::<Performer>() {
                if trees_stale {
                    crate::scripting::performer::clips::follow_trees(
                        install.as_deref(),
                        &mut performer,
                        rows_now.trees(),
                    );
                }
                if flag_stale {
                    performer.clips.set_combat_flag(fighting);
                    stance_to_apply = if fighting {
                        performer.fighting
                    } else {
                        performer.exploring
                    };
                }
            }
            if let Some(to) = stance_to_apply {
                if let Ok((mut performer, mut walker)) =
                    e.get_components_mut::<(&mut Performer, &mut crate::world::level::Walker)>()
                {
                    performer.apply_stance(to, Some(&mut walker));
                } else if let Some(mut performer) = e.get_mut::<Performer>() {
                    performer.apply_stance(to, None);
                }
            }
        }
    }
    if show_replay
        && world.contains_resource::<crate::scripting::performer::play_rows::Shown>()
        && world.contains_resource::<Assets<AnimationGraph>>()
    {
        let _ = world.run_system_cached(crate::scripting::performer::play_rows::show_played);
    }
}
