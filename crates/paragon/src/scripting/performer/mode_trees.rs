//! The blend trees of a creature's mode applied, and the clips of its appearing.

use crate::creature::clipset::ClipSet;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use crate::scripting::performer::clips::{load_row, tree_file};
use crate::scripting::performer::play_rows::PlayRow;
use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::prelude::*;
use paragon_core::game::performing::row_loops;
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
/// `GetPlayingAnimation` 0x006956B0, AnimBase +0x13C, read at the head of kind 2: [`ClipSet::row`]).
///
/// A mode's change through the queue is a PlayAnimation command of the creature's own (`queue_blend_tree`, 0x0073D150), whose
/// tree order is carried out as it starts or ends (`paragon_core::game::performing::animation_tree_order`); a direct one, and an
/// ability's, is applied at once. A creature with no figure has nothing to show and its orders are dropped.
///
/// After each of `ApplyAnimationTree`'s orders with a name the figure's look-at begins its part clips again
/// (`LookAt::StartPartClips` 0x006C9EF0, CALL at 0x006B5CD8); `UpdateWeaponTrees`' moves are not that function's and begin none.
pub(in crate::scripting) fn apply_mode_trees(
    install: Option<Res<crate::world::level::Install>>,
    mut world: ResMut<ScriptWorld>,
    mut rows: MessageWriter<PlayRow>,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut Performer,
        Option<&crate::world::level::ClipTree>,
        Option<&ClipSet>,
    )>,
    mut figures: Query<(&crate::creature::figure::FigureOf, &mut crate::creature::lookat::LookAt)>,
) {
    use paragon_core::world::properties::TreeOrder;
    let mut drawn = std::collections::HashSet::new();
    for (entity, object, mut performer, tree, set) in &mut creatures {
        // The playing animation (AnimBase +0x13C, `GetPlayingAnimation` 0x006956B0) the trees' order replays.
        let playing = set.map(ClipSet::row);
        drawn.insert(object.0);
        // The creature's orders for the host taken, every frame and nearly always none: the take is the host's own
        // bookkeeping, not a change of the world's (`redraw_changed` and `redraw_worn` wait on one).
        let Some(o) = world.bypass_change_detection().0.get_mut(object.0) else {
            continue;
        };
        let mut orders = paragon_core::game::performing::due_tree_orders(o);
        orders.extend(
            paragon_core::game::performing::due_blend_tree_changes(o)
                .into_iter()
                .map(|(name, kind)| TreeOrder::Apply { kind, name }),
        );
        for order in orders {
            // The join of every kind at 0x006B5CCF; an empty name has skipped it (0x006B5B6F).
            let restart_look_at = matches!(&order, TreeOrder::Apply { name, .. }
                if paragon_core::animation::trees::apply_animation_tree_restarts_look_at(name));
            let replay = match (order, install.as_deref(), tree) {
                (TreeOrder::Apply { kind, name }, Some(install), Some(tree)) => {
                    apply_tree(&install.0, tree, &mut performer, playing, kind, &name)
                }
                (TreeOrder::Apply { kind, name }, ..) => {
                    performer.clips.arrange(|t| _ = t.apply(kind, &name, None), |_, _| None);
                    None
                }
                (TreeOrder::WeaponTrees { equip }, Some(install), Some(tree)) => {
                    let data = InstallData::new(&install.0, None);
                    let appearance = paragon_core::animation::trees::AppearanceTrees::of(&data, tree.appearance);
                    let wield = paragon_core::animation::trees::wield_trees_of(&world.0, &data, object.0);
                    performer.clips.arrange(
                        |t| t.update_weapon_trees(equip, &appearance, &wield),
                        |set, row| tree_file(&install.0, tree, set, row),
                    );
                    None
                }
                (TreeOrder::WeaponTrees { .. }, ..) => None,
            };
            if let Some(row) = replay {
                rows.write(PlayRow { object: object.0, row });
            }
            if restart_look_at {
                for (of, mut look) in &mut figures {
                    if of.0 == entity {
                        look.start_part_clips(); // StartPartClips CALL 0x006C9EF0 at 0x006B5CD8
                    }
                }
            }
        }
    }
    paragon_core::game::performing::drop_undrawn_blend_trees(&mut world.bypass_change_detection().0, &drawn);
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
    let playing = row.map(|row| paragon_core::animation::trees::Playing {
        row,
        loops: row_loops(&data, row),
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
/// 80 % of the clip, and a Wait plays nothing over it.
pub(in crate::scripting) fn appear_clips(
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
    )>,
) {
    if world.0.appear_clips.is_empty() {
        return;
    }
    let asked = std::mem::take(&mut world.0.appear_clips);
    for (object, mut performer, mut player, mut transitions, graph, rest, tree) in &mut creatures {
        let Some(row) = asked.iter().rev().find(|c| c.creature == object.0).map(|c| c.row) else {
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
        ) {
            transitions.play(&mut player, row, node, Duration::ZERO);
            debug!("object {} appears: row {row} ({length:.2} s)", object.0);
        }
    }
}
