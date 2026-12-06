//! The blend trees of a creature's mode applied, and the clips of its appearing.

use crate::creature::clipset::ClipSet;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use crate::scripting::performer::clips::{load_row, tree_file};
use crate::scripting::performer::play_rows::PlayRow;
use crate::scripting::{Draws, rules};
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::prelude::*;
use paragon_core::world::state::object_table::ObjectId;
use std::time::Duration;

/// Whether a tree of the applied set, named without its `.anb`, has a node for the animation row.
pub(super) fn tree_has(install: &daolib_sys::Index, tree: &str, row: i32) -> bool {
    install.anim_clip_in_tree(&format!("{tree}.anb"), row).is_some()
}

/// What the script world asked of a creature's animation set, in order: the trees its abilities hold, its wielded items's and
/// its weapon set's (`creature.tree_orders`, as `ApplyAnimationTree` 0x006B5B30 is called by `AddAbility`, `RemoveAbility`,
/// `OnItemEquipped` and `OnItemUnequipped`), the moves `UpdateWeaponTrees` 0x006A56B0 makes at a draw and a sheathe, and the blend
/// trees its switched-off modes lose at once (`creature.blend_tree_changes`, `paragon_core::game::combat::modal::BlendTreeChange`: kind 2,
/// `due_blend_tree_changes`). The set's effect is
/// `TreeSet::apply`, which also says when the removed tree was the playing clip's: that clip is played again (kind 2's tail,
/// `CCCreature::Play` at speed 1.0, blend -2.0), the same row if it loops, else the pause, by a [`PlayRow`] (the playing row is
/// `GetPlayingAnimation` 0x006956B0, AnimBase +0x13C, read at the head of kind 2: the body's `PlayingRows`).
///
/// A mode's change through the queue is a PlayAnimation command of the creature's own (`queue_blend_tree`, 0x0073D150), whose
/// tree order is carried out as it starts or ends (`paragon_core::game::performing::animation_tree_order`); a direct one, and an
/// ability's, is applied at once. A creature with no figure has nothing to show and its orders are dropped.
///
/// A figure whose trees' list was built anew since the last run (a creature's first drawing, its drawing again for a new
/// appearance, the hero's figure of another appearance: `Performer::trees_built`) is asked, after its waiting orders, each
/// tree its held abilities ask for (core's `reapply_animation_trees`, `ReapplyAnimationTrees` 0x0071C990, which
/// `BuildModel` 0x006BDC70 calls once a rebuilt model has its appearance's trees): the orders the abilities gave were
/// taken by the figure it replaces.
///
/// After each of `ApplyAnimationTree`'s orders with a name the figure's look-at begins its part clips again
/// (`LookAt::StartPartClips` 0x006C9EF0, CALL at 0x006B5CD8); `UpdateWeaponTrees`' moves are not that function's and begin none.
///
/// Exclusive: the orders are taken from core's world, then carried out on the figures; the blend trees of the creatures
/// with no figure dropped (`drop_undrawn_blend_trees`) in between, which no figure's work reads.
pub(in crate::scripting) fn apply_mode_trees(world: &mut World, trees: &mut SystemState<ModeTrees>) {
    use paragon_core::world::properties::TreeOrder;
    if !rules::has_rules(world) {
        return;
    }
    let install = world
        .get_resource::<crate::world::level::Install>()
        .map(|i| i.0.clone());
    // Each creature drawn, in the order the figures are walked, and whether its trees' list was built anew (the mark taken).
    let (creatures, fresh): (Vec<(Entity, u32)>, Vec<bool>) = {
        let Ok(mut t) = trees.get_mut(world) else {
            return;
        };
        let ids = &t.ids;
        let mut drawn = Vec::new();
        for (entity, draws, mut performer, ..) in t.creatures.iter_mut() {
            let Ok(id) = ids.get(draws.0) else {
                continue;
            };
            let built = performer.trees_built;
            if built {
                performer.trees_built = false;
            }
            drawn.push(((entity, id.0), built));
        }
        drawn.into_iter().unzip()
    };
    let drawn: std::collections::HashSet<u32> = creatures.iter().map(|&(_, id)| id).collect();
    let data = install.as_deref().map(|i| InstallData::new(i, None));
    // The creature's orders for the host taken, every frame and nearly always none. A weapon trees' move takes the
    // creature's wielded trees as they are now.
    let asked: Vec<Option<Vec<(TreeOrder, Option<paragon_core::animation::trees::WieldTrees>)>>> = {
        let w = rules::rules_mut(world);
        let mut asked = Vec::with_capacity(creatures.len());
        for (&(_, id), &new_figure) in creatures.iter().zip(&fresh) {
            if w.get(id).is_none() {
                asked.push(None);
                continue;
            }
            let mut orders = w
                .creature_mut(id)
                .map(paragon_core::game::performing::due_tree_orders)
                .unwrap_or_default();
            if new_figure {
                orders.extend(paragon_core::game::abilities::held::reapply_animation_trees(w, id));
            }
            orders.extend(
                w.creature_mut(id)
                    .map(paragon_core::game::performing::due_blend_tree_changes)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(name, kind)| TreeOrder::Apply { kind, name }),
            );
            let mut with_wield = Vec::with_capacity(orders.len());
            for order in orders {
                let wield = match (&order, data.as_ref()) {
                    (TreeOrder::WeaponTrees { .. }, Some(data)) => {
                        Some(paragon_core::animation::trees::wield_trees_of(w, data, id))
                    }
                    _ => None,
                };
                with_wield.push((order, wield));
            }
            asked.push(Some(with_wield));
        }
        paragon_core::game::performing::drop_undrawn_blend_trees(w, &drawn);
        asked
    };
    let Ok(mut t) = trees.get_mut(world) else {
        return;
    };
    for ((entity, id), orders) in creatures.into_iter().zip(asked) {
        let Some(orders) = orders else {
            continue;
        };
        let Ok((_, _, mut performer, tree, set)) = t.creatures.get_mut(entity) else {
            continue;
        };
        // The playing animation (AnimBase +0x13C, `GetPlayingAnimation` 0x006956B0) the trees' order replays.
        let playing = set
            .and_then(|_| t.bodies.of(entity))
            .map(paragon_core::animation::playing::PlayingRows::current);
        for (order, wield) in orders {
            // The join of every kind at 0x006B5CCF; an empty name has skipped it (0x006B5B6F).
            let restart_look_at = matches!(&order, TreeOrder::Apply { name, .. }
                if paragon_core::animation::trees::apply_animation_tree_restarts_look_at(name));
            let replay = match (order, install.as_deref(), tree, wield) {
                (TreeOrder::Apply { kind, name }, Some(install), Some(tree), _) => {
                    apply_tree(install, tree, &mut performer, playing, kind, &name)
                }
                (TreeOrder::Apply { kind, name }, ..) => {
                    performer.clips.arrange(|t| _ = t.apply(kind, &name, None), |_, _| None);
                    None
                }
                (TreeOrder::WeaponTrees { equip }, Some(install), Some(tree), Some(wield)) => {
                    let data = InstallData::new(install, None);
                    let appearance = paragon_core::animation::trees::AppearanceTrees::of(&data, tree.appearance);
                    performer.clips.arrange(
                        |t| t.update_weapon_trees(equip, &appearance, &wield),
                        |set, row| tree_file(install, tree, set, row),
                    );
                    None
                }
                (TreeOrder::WeaponTrees { .. }, ..) => None,
            };
            if let Some(row) = replay {
                t.rows.write(PlayRow { object: id, row });
            }
            if restart_look_at {
                for (of, mut look) in &mut t.figures {
                    if of.0 == entity {
                        look.start_part_clips(); // StartPartClips CALL 0x006C9EF0 at 0x006B5CD8
                    }
                }
            }
        }
    }
}

/// What [`apply_mode_trees`] carries out the orders on: the figures, their look-ats, and the rows asked to play again.
#[derive(SystemParam)]
pub(in crate::scripting) struct ModeTrees<'w, 's> {
    rows: MessageWriter<'w, PlayRow>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static mut Performer,
            Option<&'static crate::world::level::ClipTree>,
            Option<&'static ClipSet>,
        ),
    >,
    /// The ids of the objects the creatures draw.
    ids: Query<'w, 's, &'static ObjectId>,
    /// The bodies' recorded rows ([`crate::creature::clipset::Rows`]).
    bodies: crate::creature::clipset::Rows<'w, 's>,
    figures: Query<
        'w,
        's,
        (
            &'static crate::creature::figure::FigureOf,
            &'static mut crate::creature::lookat::LookAt,
        ),
    >,
}

/// `ApplyAnimationTree`'s kind and name applied to the performer's set, the row to play again.
fn apply_tree(
    install: &daolib_sys::Index,
    tree: &crate::world::level::ClipTree,
    performer: &mut Performer,
    row: Option<i32>,
    kind: i32,
    name: &str,
) -> Option<i32> {
    let data = InstallData::new(install, None);
    let has = |tree: &str, row: i32| tree_has(install, tree, row);
    // Kind 2 asks `CCObject::IsAnimationLooping` (0x00695390) of the creature once the tree is gone (0x006B5C3F): the
    // clip's node in its trees before the table. Asked here of the appearance's trees (`Data::clip_loops`), not of the
    // set the removal leaves.
    let playing = row.map(|row| paragon_core::animation::trees::Playing {
        row,
        loops: paragon_core::animation::body_animation_loops(&data, Some(tree.model()), row),
        has: &has,
    });
    let mut replay = None;
    performer.clips.arrange(
        |t| replay = t.apply(kind, name, playing),
        |set, row| tree_file(install, tree, set, row),
    );
    replay
}

/// A creature made active with an animation (SetObjectActive's nAnimation: the wisps' 1, the rage demon's 648 by
/// WR_SetObjectActive where apr_base BHasAppearAnim says so) plays its clip at once, as the engine's slot 44 does with an
/// instant blend (0x006618B0; DAOLib PARTY.md:16). The script world has queued the static Wait that holds the creature for
/// 80 % of the clip, and a Wait plays nothing over it. The clips are the [`AppearClip`](paragon_core::animation::play::AppearClip)s
/// the rules told; of two for one creature the later is played.
pub(in crate::scripting) fn appear_clips(
    install: Res<crate::world::level::Install>,
    mut told: MessageReader<paragon_core::animation::play::AppearClip>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    mut creatures: Query<(
        Entity,
        &Draws,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
    )>,
    ids: Query<&ObjectId>,
    mut bodies: crate::creature::clipset::RowsMut,
) {
    if told.is_empty() {
        return;
    }
    let asked: Vec<paragon_core::animation::play::AppearClip> = told.read().copied().collect();
    for (entity, draws, mut performer, mut player, mut transitions, graph, rest, tree) in &mut creatures {
        let Ok(&ObjectId(object)) = ids.get(draws.0) else {
            continue;
        };
        let Some(row) = asked.iter().rev().find(|c| c.creature == object).map(|c| c.row) else {
            continue;
        };
        if let Some((node, length)) = load_row(
            &install.0,
            &mut graphs,
            &mut clip_assets,
            graph,
            rest,
            tree,
            &mut performer,
            row,
        ) && let Some(mut recorded) = bodies.of_mut(entity)
        {
            transitions.play(&mut recorded, &mut player, row, node, Duration::ZERO);
            debug!("object {object} appears: row {row} ({length:.2} s)");
        }
    }
}
