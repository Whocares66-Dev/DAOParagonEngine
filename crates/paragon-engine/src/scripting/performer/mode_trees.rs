//! The blend trees of a creature's mode applied, and the clips of its appearing.

use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use crate::scripting::performer::clips::{RowAssets, tree_file};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::play::RowPlay;
use paragon_core::animation::trees::{WieldModel, WieldTrees};
use paragon_core::game::abilities::held::Abilities;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::items::{ItemData, list_item_location::Holdings};
use paragon_core::world::properties::TreeOrder;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object_table::{ObjectId, Objects};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// Whether a tree of the applied set, named without its `.anb`, has a node for the animation row.
pub(super) fn tree_has(install: &paragon_assets::Index, tree: &str, row: i32) -> bool {
    install.anim_clip_in_tree(&format!("{tree}.anb"), row).is_some()
}

/// What the script world asked of a creature's animation set, in order: the trees its abilities hold, its wielded
/// items's and its weapon set's (`creature.tree_orders`, as `ApplyAnimationTree` 0x006B5B30 is called by `AddAbility`,
/// `RemoveAbility`, `OnItemEquipped` and `OnItemUnequipped`), the moves `UpdateWeaponTrees` 0x006A56B0 makes at a draw
/// and a sheathe, and the blend trees its switched-off modes lose at once (`creature.blend_tree_changes`,
/// `paragon_core::game::combat::modal::BlendTreeChange`: kind 2, `due_blend_tree_changes`). The set is the body's
/// (core's `PlayingRows::trees`, the base's list +0x64, which the rules ask whether a row loops); the performer's clips
/// follow it. The set's effect is `TreeSet::apply`, which also says when the removed tree was the playing clip's: that
/// clip is played again (kind 2's tail, `CCCreature::Play` at speed 1.0, blend -2.0), the same row if it loops, else
/// the pause, by a [`RowPlay`] (the playing row is `GetPlayingAnimation` 0x006956B0, AnimBase +0x13C, read at the head
/// of kind 2: the body's `PlayingRows`).
///
/// A mode's change through the queue is a PlayAnimation command of the creature's own (`queue_blend_tree`, 0x0073D150),
/// whose tree order is carried out as it starts or ends (`paragon_core::game::performing::animation_tree_order`); a
/// direct one, and an ability's, is applied at once. A creature with no figure has nothing to show and its orders are
/// dropped.
///
/// A figure whose trees' list was built anew since the last run (a creature's first drawing, its drawing again for a
/// new appearance, the hero's figure of another appearance: `Performer::trees_built`) is asked, after its waiting
/// orders, each tree its held abilities ask for (core's `reapply_animation_trees`, `ReapplyAnimationTrees` 0x0071C990,
/// which `BuildModel` 0x006BDC70 calls once a rebuilt model has its appearance's trees): the orders the abilities gave
/// were taken by the figure it replaces.
///
/// After each of `ApplyAnimationTree`'s orders with a name the figure's look-at begins its part clips again
/// (`LookAt::StartPartClips` 0x006C9EF0, CALL at 0x006B5CD8); `UpdateWeaponTrees`' moves are not that function's and
/// begin none.
pub(in crate::scripting) fn apply_mode_trees(
    install: Option<Res<crate::world::level::Install>>,
    table: Option<Res<Objects>>,
    objects: Query<(&Object, Option<&Holdings>, Option<&Abilities>)>,
    items: Query<&ItemData>,
    mut trees: ModeTrees,
    mut scratch: Local<ModeTreeScratch>,
) {
    let Some(table) = table else { return };
    let install = install.as_ref().map(|install| install.0.as_ref());
    let data = InstallData::of(install);
    let ModeTreeScratch { figures, drawn, orders } = &mut *scratch;
    figures.clear();
    drawn.clear();
    for (entity, draws, mut performer, ..) in &mut trees.creatures {
        let Ok(&ObjectId(id)) = trees.ids.get(draws.0) else {
            continue;
        };
        let built = performer.trees_built;
        if built {
            performer.trees_built = false;
        }
        drawn.insert(id);
        figures.push((entity, id, built));
    }

    for &(entity, id, new_figure) in figures.iter() {
        let Some(object) = table.entity(id) else { continue };
        let Ok((_, holdings, abilities)) = objects.get(object) else {
            continue;
        };
        let mut weapon_set = None;
        if let Ok((_, mut creature)) = trees.data.get_mut(object) {
            weapon_set = Some(creature.combat.weapon_set());
            if !creature.tree_orders.is_empty() {
                orders.extend(paragon_core::game::performing::due_tree_orders(&mut creature));
            }
            if new_figure && let Some(abilities) = abilities {
                orders.extend(abilities.reapply_tree_orders());
            }
            if !creature.blend_tree_changes.is_empty() {
                orders.extend(
                    paragon_core::game::performing::due_blend_tree_changes(&mut creature)
                        .into_iter()
                        .map(|(name, kind)| TreeOrder::Apply { kind, name }),
                );
            }
        } else if new_figure && let Some(abilities) = abilities {
            orders.extend(abilities.reapply_tree_orders());
        }
        if orders.is_empty() {
            continue;
        }
        let wield = data
            .as_ref()
            .filter(|_| orders.iter().any(|o| matches!(o, TreeOrder::WeaponTrees { .. })))
            .map(|data| {
                let main_hand = holdings
                    .and_then(|held| held.equipped.get(&0))
                    .and_then(|id| table.entity(*id))
                    .and_then(|entity| items.get(entity).ok())
                    .map(|item| WieldModel::of(data, item.base_item));
                WieldTrees::of(weapon_set.unwrap_or_default(), main_hand.as_ref())
            });
        let Ok((_, _, mut performer, tree, set)) = trees.creatures.get_mut(entity) else {
            orders.clear();
            continue;
        };
        // The body's rows: the playing animation (AnimBase +0x13C, `GetPlayingAnimation` 0x006956B0) the trees' order
        // replays, and the trees' list (+0x64) the orders change. A creature with no body has no list to change.
        let Some(mut body) = set.and_then(|_| trees.bodies.of_mut(entity)) else {
            orders.clear();
            continue;
        };
        for order in orders.drain(..) {
            // The join of every kind at 0x006B5CCF; an empty name has skipped it (0x006B5B6F).
            let restart_look_at = matches!(&order, TreeOrder::Apply { name, .. }
                if paragon_core::animation::trees::apply_animation_tree_restarts_look_at(name));
            let replay = match order {
                TreeOrder::Apply { kind, name } => apply_tree(install, &mut body, kind, &name),
                TreeOrder::WeaponTrees { equip } => {
                    if let (Some(data), Some(tree), Some(wield)) = (&data, tree, &wield) {
                        let appearance = paragon_core::animation::trees::AppearanceTrees::of(data, tree.appearance);
                        body.trees_mut().update_weapon_trees(equip, &appearance, wield);
                    }
                    None
                }
            };
            // The clips follow the body's list.
            match (install, tree) {
                (Some(install), Some(tree)) => performer
                    .clips
                    .follow(body.trees(), |set, row| tree_file(install, *tree, set, row)),
                _ => performer.clips.follow(body.trees(), |_, _| None),
            }
            if let Some(row) = replay {
                trees.rows.write(RowPlay {
                    blend: paragon_core::game::performing::BLEND_CODE_FIFTH,
                    object: id,
                    row,
                });
            }
            if restart_look_at {
                for (of, mut look) in &mut trees.figures {
                    if of.0 == entity {
                        look.start_part_clips(); // StartPartClips CALL 0x006C9EF0 at 0x006B5CD8
                    }
                }
            }
        }
    }

    for (&ObjectId(id), mut creature) in &mut trees.data {
        if drawn.contains(&id) {
            continue;
        }
        // Inspect via `Deref` first so undrawn creatures with nothing to trim (including a lone kept
        // `WeaponTrees` entry) do not trigger `Changed<CreatureData>` (`performing::drop_undrawn_blend_trees`).
        let ro = &*creature;
        let has_blend_changes = !ro.blend_tree_changes.is_empty();
        let needs_order_trim = !matches!(ro.tree_orders.as_slice(), [] | [TreeOrder::WeaponTrees { .. }]);
        if !has_blend_changes && !needs_order_trim {
            continue;
        }
        if has_blend_changes {
            creature.blend_tree_changes.clear();
        }
        if needs_order_trim {
            // A new figure rebuilds its ability and wield trees. Keep only the last asked draw or sheathe.
            let last = creature
                .tree_orders
                .iter()
                .rposition(|order| matches!(order, TreeOrder::WeaponTrees { .. }));
            match last {
                Some(at) => {
                    if at != 0 {
                        creature.tree_orders.swap(0, at);
                    }
                    creature.tree_orders.truncate(1);
                }
                None => creature.tree_orders.clear(),
            }
        }
    }
}

#[derive(Default)]
pub(in crate::scripting) struct ModeTreeScratch {
    figures: Vec<(Entity, u32, bool)>,
    drawn: HashSet<u32>,
    orders: Vec<TreeOrder>,
}

/// What [`apply_mode_trees`] carries out the orders on: the figures, their look-ats, and the rows asked to play again.
#[derive(SystemParam)]
pub(in crate::scripting) struct ModeTrees<'w, 's> {
    rows: MessageWriter<'w, RowPlay>,
    data: Query<'w, 's, (&'static ObjectId, &'static mut CreatureData)>,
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
    /// The bodies' rows and trees ([`crate::creature::clipset::RowsMut`]).
    bodies: crate::creature::clipset::RowsMut<'w, 's>,
    figures: Query<
        'w,
        's,
        (
            &'static crate::creature::figure::FigureOf,
            &'static mut crate::creature::lookat::LookAt,
        ),
    >,
}

/// `ApplyAnimationTree`'s kind and name applied to the body's list (`body`'s trees, the base's +0x64), the row to play
/// again. With no install the list changes and nothing is played.
fn apply_tree(
    install: Option<&paragon_assets::Index>,
    body: &mut paragon_core::animation::playing::PlayingRows,
    kind: i32,
    name: &str,
) -> Option<i32> {
    let Some(install) = install else {
        body.trees_mut().apply(kind, name, None);
        return None;
    };
    let data = InstallData::new(install, None);
    let has = |tree: &str, row: i32| tree_has(install, tree, row);
    let row = body.current();
    // Ask which row lost its root tree, then test its loop flag in the remaining trees.
    let playing = paragon_core::animation::trees::Playing {
        row,
        loops: true,
        has: &has,
    };
    let replay = body.trees_mut().apply(kind, name, Some(playing))?;
    Some(
        if paragon_core::animation::body_animation_loops(&data, Some(body.trees()), replay) {
            replay
        } else {
            crate::creature::clipset::PAUSE_ROW
        },
    )
}

/// A creature made active with an animation (SetObjectActive's nAnimation: the wisps' 1, the rage demon's 648 by
/// WR_SetObjectActive where apr_base BHasAppearAnim says so) plays its clip at once, as the engine's slot 44 does with
/// an instant blend (0x006618B0; DAOLib PARTY.md:16). The script world has queued the static Wait that holds the
/// creature for 80 % of the clip, and a Wait plays nothing over it. The clips are the
/// [`AppearClip`](paragon_core::animation::play::AppearClip)s the rules told; of two for one creature the later is
/// played.
pub(in crate::scripting) fn appear_clips(
    install: Res<crate::world::level::Install>,
    mut told: MessageReader<paragon_core::animation::play::AppearClip>,
    mut assets: RowAssets,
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
    mut asked: Local<HashMap<u32, i32>>,
) {
    if told.is_empty() {
        return;
    }
    asked.clear();
    asked.extend(told.read().map(|clip| (clip.creature, clip.row)));
    for (entity, draws, mut performer, mut player, mut transitions, graph, rest, tree) in &mut creatures {
        let Ok(&ObjectId(object)) = ids.get(draws.0) else {
            continue;
        };
        let Some(&row) = asked.get(&object) else {
            continue;
        };
        if let Some((node, length)) = assets.load_row(&install.0, graph, rest, *tree, &mut performer, row)
            && let Some(mut recorded) = bodies.of_mut(entity)
        {
            transitions.play(&mut recorded, &mut player, row, node, Duration::ZERO);
            debug!("object {object} appears: row {row} ({length:.2} s)");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::math::Vec3 as CoreVec3;
    use paragon_core::world::state::object::ObjectType;

    #[test]
    fn row_assets_only_dirty_clip_stores_when_making_a_clip() {
        use crate::audio::creature_sound::ClipNames;
        use crate::creature::anim::ClipCache;
        use paragon_core::animation::play::AppearClip;
        let (mut app, _, creature) = crate::scripting::performer::tests_support::pose_app();
        app.add_message::<AppearClip>().add_systems(Update, appear_clips);
        let ticks = |app: &App| {
            let world = app.world();
            (
                world
                    .get_resource_ref::<Assets<AnimationGraph>>()
                    .unwrap()
                    .last_changed(),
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
        for (row, created) in [(999, false), (152, true), (152, false)] {
            app.world_mut().write_message(AppearClip { creature, row });
            app.update();
            let after = ticks(&app);
            assert_ne!(after.0, before.0);
            for (old, new) in before.1.into_iter().zip(after.1) {
                assert_eq!(old != new, created);
            }
            before = after;
        }
        assert_eq!(app.world().resource::<Assets<AnimationClip>>().len(), 1);
    }

    #[test]
    fn undrawn_creature_holding_lone_weapon_trees_does_not_trigger_change_detection() {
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
        app.add_message::<RowPlay>()
            .init_resource::<ChangedCount>()
            .add_systems(
                Update,
                (
                    apply_mode_trees,
                    |changed: Query<(), Changed<CreatureData>>, mut seen: ResMut<ChangedCount>| {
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
        // Frame 2 must not mutate CreatureData when only the lone WeaponTrees entry remains.
        app.update();
        assert_eq!(
            app.world().resource::<ChangedCount>().0.last(),
            Some(&0),
            "undrawn creature with lone WeaponTrees must not poison Changed<CreatureData>"
        );
    }
}
