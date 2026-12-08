//! Animation tree orders and the rows replayed after a tree change.

use super::clips::PAUSE_ROW;
use crate::world::World;
use std::collections::HashSet;

/// Whether `SetCombatTrees` plays the current animation again after reordering (0x006A82DA): the name of the tree its
/// clip is found in (`AnimBase::GetClipRootTreeName` 0x00A5F440, none read as empty) differs, without case, from
/// before.
pub fn combat_trees_replay(before: Option<&str>, after: Option<&str>) -> bool {
    !before.unwrap_or("").eq_ignore_ascii_case(after.unwrap_or(""))
}

/// The blend rate `SetCombatTrees` replays the current animation at (`Play(anim, 1.0, 2.5, 1)`: the float at 0x00B03B08
/// loaded at 0x006A82DC, the call at 0x006A8301).
pub const COMBAT_TREES_REPLAY_BLEND: f32 = 2.5;

/// Which tree a row's clip comes from: the creature's own set's (one list, [`TreeSet`](crate::animation::trees::TreeSet)), or the effect creator's lent
/// override tree.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tree {
    Own,
    Lent,
}

/// The blend trees a creature's switched-off modes are to lose at once (`BlendTreeChange`), as `(tree, kind)`: kind 2,
/// the `ApplyAnimationTree(creature, 2, tree, 0)` of the switch-off of a creature under a command (0x006B9970). A
/// mode's tree put on or off through the queue is a play-animation command instead (`queue_blend_tree`, 0x0073D150).
pub fn due_blend_tree_changes(c: &mut crate::game::combat::CreatureData) -> Vec<(String, i32)> {
    if c.blend_tree_changes.is_empty() {
        return Vec::new();
    }
    c.blend_tree_changes
        .drain(..)
        .map(|change| (change.tree, crate::animation::trees::REMOVE))
        .collect()
}

/// What the release of an effect's lent tree plays again (`SEffectsHolder_OnSyncEffectRemoved` 0x006B9330,
/// `ApplyAnimationTree` kind 2, 0x006B5C3F to 0x006B5C77): where the clip playing is of that tree, its row if it loops,
/// else the pause, at blend -2.0, none where it is not.
pub fn lent_tree_replay(playing: Option<i32>, from_lent_tree: bool, loops: impl Fn(i32) -> bool) -> Option<i32> {
    from_lent_tree.then(|| playing.filter(|&row| loops(row)).unwrap_or(PAUSE_ROW))
}

/// The tree change a PlayAnimation command carries (`Commands::PlayAnimationStart` 0x00744870): where its data has a
/// tree name (string 0 not empty) and the kind (int 1, [`crate::game::combat::modal::TREE_KIND_INT`] here) is 0, 1 or
/// 2, sub-action 5 (0x007A2110, `ApplyAnimationTree(kind, name)`) is added, at the front of the sub-actions for kind 0
/// and 1 (the clip then plays with the tree on) and at the back for kind 2 (the tree comes off when the clip is done);
/// any other kind adds none. The order, and whether it is carried out as the command starts (else when its animation is
/// done).
pub fn animation_tree_order(
    command: &crate::game::commands::CommandData,
) -> Option<(crate::world::properties::TreeOrder, bool)> {
    if command.kind != crate::game::commands::PLAY_ANIMATION {
        return None;
    }
    let name = command.strings.first().filter(|n| !n.is_empty())?;
    let kind = *command.ints.get(crate::game::combat::modal::TREE_KIND_INT)?;
    (crate::animation::trees::APPLY..=crate::animation::trees::REMOVE)
        .contains(&kind)
        .then(|| {
            (
                crate::world::properties::TreeOrder::Apply {
                    kind,
                    name: name.clone(),
                },
                kind != crate::animation::trees::REMOVE,
            )
        })
}

/// The animation trees a creature's abilities asked for (`CreatureData::tree_orders`: `ApplyAnimationTree(kind, name,
/// 0)` 0x006B5B30 from `AddAbility` 0x0071EAC0 and `RemoveAbility` 0x0071EF00), taken in order for the host to apply.
/// `ApplyAnimationTree` does nothing for an empty name (0x006B5B3E), so those are dropped here: every guitypes row of
/// the install has an empty `BlendTree`, which makes an ability's order empty unless an add-in gives one.
pub fn due_tree_orders(c: &mut crate::game::combat::CreatureData) -> Vec<crate::world::properties::TreeOrder> {
    if c.tree_orders.is_empty() {
        return Vec::new();
    }
    let mut orders = std::mem::take(&mut c.tree_orders);
    orders.retain(|t| !matches!(t, crate::world::properties::TreeOrder::Apply { name, .. } if name.is_empty()));
    orders
}

/// A creature with no figure has nothing to show and its blend tree changes are dropped: every object not in `drawn`.
pub fn drop_undrawn_blend_trees(world: &mut World, drawn: &HashSet<u32>) {
    let ecs = world.ecs_mut();
    let mut query = ecs.query::<(
        &crate::world::state::object_table::ObjectId,
        &mut crate::game::combat::CreatureData,
    )>();
    // Each cleanup only changes that creature's queues and emits no events.
    for (id, mut o) in query.iter_mut(ecs) {
        if drawn.contains(&id.0) {
            continue;
        }
        // Inspect via `Deref` first so creatures with nothing to trim do not trigger `Changed<CreatureData>`.
        let ro = &*o;
        let has_blend_changes = !ro.blend_tree_changes.is_empty();
        let needs_order_trim = !matches!(
            ro.tree_orders.as_slice(),
            [] | [crate::world::properties::TreeOrder::WeaponTrees { .. }]
        );
        if !has_blend_changes && !needs_order_trim {
            continue;
        }
        if has_blend_changes {
            o.blend_tree_changes.clear();
        }
        if needs_order_trim {
            // What a figure made later is built by, its ability trees and wield trees included
            // ([`crate::animation::trees::built_trees`]), is not kept: but the last move of the trees at a draw or a
            // sheathe is, as the arrangement the list is left in.
            let last = o
                .tree_orders
                .iter()
                .rposition(|t| matches!(t, crate::world::properties::TreeOrder::WeaponTrees { .. }));
            match last {
                Some(at) => {
                    if at != 0 {
                        o.tree_orders.swap(0, at);
                    }
                    o.tree_orders.truncate(1);
                }
                None => o.tree_orders.clear(),
            }
        }
    }
}
