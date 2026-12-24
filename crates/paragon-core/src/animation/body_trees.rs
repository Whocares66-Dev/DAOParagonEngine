//! Authoritative animation-tree mutations on a creature's [`PlayingRows`]: `CCCreature::ApplyAnimationTree`
//! (0x006B5B30), `CCCreature::UpdateWeaponTrees` (0x006A56B0), and `CCCreature::SetCombatTrees` (0x006A7F30).
//!
//! `PlayingRows` owns both the ordered [`TreeSet`] and the combat-trees flag (`+0xB29` / controller `+0xF9`). When a
//! creature has a drawn body (`PlayingRows` is present on its object entity), tree mutations execute synchronously
//! right here in `paragon-core` and emit [`Played`](super::play::Played) replays and [`BodyTreeEvent`] host
//! notifications immediately. Undrawn creatures (and headless core tests without `PlayingRows`) fall back to
//! `CreatureData::tree_orders` / `PendingCombatBody` until drawn.

use crate::animation::body_animation_loops;
use crate::animation::playing::{PAUSE, PlayingRows};
use crate::animation::trees::{
    AppearanceTrees, Playing, REMOVE, TreeSet, apply_animation_tree_restarts_look_at, mode_trees, wield_trees_of,
};
use crate::game::performing::{BLEND_CODE_FIFTH, COMBAT_TREES_REPLAY_BLEND, combat_trees_replay, due_tree_orders};
use crate::world::World;
use crate::world::game::Data;
use crate::world::properties::TreeOrder;

/// Host-side side effects emitted when `paragon-core` synchronously mutates a creature's `PlayingRows::trees`.
#[derive(Clone, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub enum BodyTreeEvent {
    /// A tree was removed from `object`'s `TreeSet` (`ApplyAnimationTree` kind 2): the host stops Bevy clip nodes
    /// belonging to `tree` and releases its held root motion.
    TreeRemoved { object: u32, tree: String },
    /// `ApplyAnimationTree` with a non-empty name ran on `object`: the host restarts look-at part clips
    /// (`LookAt::StartPartClips` 0x006C9EF0).
    RestartLookAt { object: u32 },
}

/// Resolves the `.ani` filename for `row` in `trees` (following a single `Replacement` as
/// `AnimBase::PlayAnimationById` 0x00A5E670 does).
pub fn tree_file(data: &dyn Data, trees: &TreeSet, row: i32) -> Option<String> {
    crate::animation::rows::play_lookup(data, row, true, |id| {
        if id == 0 {
            return None;
        }
        trees.ask("", |tree| data.tree_clip(tree, id))
    })
}

/// Executes a queued [`World::apply_animation_tree`] order synchronously on `object`'s [`PlayingRows`].
/// Returns `true` if `object` had a body (`PlayingRows`) and the order was handled; `false` if undrawn.
pub fn apply_animation_tree(world: &mut World, data: &dyn Data, object: u32, kind: i32, name: &str) -> bool {
    let Some(entity) = world.entity_of(object) else {
        return false;
    };
    if world.ecs().get::<PlayingRows>(entity).is_none() {
        return false;
    }
    if name.is_empty() {
        return true;
    }
    let restart_look_at = apply_animation_tree_restarts_look_at(name);
    let mut removed_tree = None;
    let replay = {
        let Some(mut body) = world.ecs_mut().get_mut::<PlayingRows>(entity) else {
            return false;
        };
        if kind == REMOVE
            && let Some(index) = body.trees().index_of(name)
            && let Some(removed) = body.trees().names().nth(index)
        {
            removed_tree = Some(removed.to_owned());
        }
        let has_trees = data.has_install();
        if has_trees {
            let row = body.current();
            let has = |tree: &str, r: i32| data.tree_clip(tree, r).is_some();
            let playing = Playing {
                row,
                loops: true,
                has: &has,
            };
            body.trees_mut().apply(kind, name, Some(playing)).map(|replay_row| {
                if body_animation_loops(data, Some(body.trees()), replay_row) {
                    replay_row
                } else {
                    PAUSE
                }
            })
        } else {
            body.trees_mut().apply(kind, name, None);
            None
        }
    };
    if let Some(tree) = removed_tree {
        world.tell(BodyTreeEvent::TreeRemoved { object, tree });
    }
    if restart_look_at {
        world.tell(BodyTreeEvent::RestartLookAt { object });
    }
    if let Some(row) = replay {
        crate::animation::play::played(world, data, object, row, 1.0, BLEND_CODE_FIFTH, true);
    }
    true
}

fn appearance_of(world: &World, object: u32) -> i32 {
    world
        .model_state(object)
        .map(|m| m.appearance)
        .filter(|&a| a > 0)
        .or_else(|| {
            world
                .playing_rows(object)
                .map(PlayingRows::appearance)
                .filter(|&a| a > 0)
        })
        .unwrap_or(1)
}

/// Executes a queued [`crate::world::creature::drawn_weapons::update_weapon_trees`] reorder synchronously on
/// `object`'s [`PlayingRows`]. Returns `true` if `object` had a body (`PlayingRows`) and the trees were reordered;
/// `false` if undrawn.
pub fn update_weapon_trees_on_body(world: &mut World, data: &dyn Data, object: u32, equip: bool) -> bool {
    let Some(entity) = world.entity_of(object) else {
        return false;
    };
    if world.ecs().get::<PlayingRows>(entity).is_none() {
        return false;
    }
    let appearance_id = appearance_of(world, object);
    let appearance = AppearanceTrees::of(data, appearance_id);
    let wield = wield_trees_of(world, data, object);
    if let Some(mut body) = world.ecs_mut().get_mut::<PlayingRows>(entity) {
        body.trees_mut().update_weapon_trees(equip, &appearance, &wield);
    }
    true
}

/// Executes [`TreeSet::set_combat_trees`] synchronously on `object`'s [`PlayingRows`]: reorders the creature's trees
/// (with its active modal trees), updates the combat-trees flag, and replays the current animation at blend 2.5
/// (`COMBAT_TREES_REPLAY_BLEND`) when the clip's source changed.
/// Returns `true` if `object` had a body (`PlayingRows`); `false` if undrawn.
pub fn set_combat_trees(world: &mut World, data: &dyn Data, object: u32, on: bool) -> bool {
    let Some(entity) = world.entity_of(object) else {
        return false;
    };
    let Some(current) = world.ecs().get::<PlayingRows>(entity).map(PlayingRows::current) else {
        return false;
    };
    // `CCCreature::SetCombatTrees` (0x006A7F30) always reorders the trees even when the combat flag
    // already equals `on` (e.g. a modal `BlendTree` such as Shield Wall pushed to index 0 by
    // `APPLY_FIRST` while out of combat must be moved behind `ModelTree` on `SetCombatTrees(false)`).
    // Replay still fires only when the root tree resolving `current` actually changed (0x006A82DA).
    let appearance_id = appearance_of(world, object);
    let appearance = AppearanceTrees::of(data, appearance_id);
    let modes = mode_trees(world, data, object);
    let trees_touched = !appearance.model.is_empty() && !appearance.combat_model.is_empty();
    let replay = {
        let Some(mut body) = world.ecs_mut().get_mut::<PlayingRows>(entity) else {
            return false;
        };
        let before = if data.has_install() {
            tree_file(data, body.trees(), current)
        } else {
            None
        };
        if trees_touched {
            body.trees_mut().set_combat_trees(on, &appearance, &modes);
        }
        body.set_combat_trees_flag(on);
        let after = if data.has_install() {
            tree_file(data, body.trees(), current)
        } else {
            None
        };
        (trees_touched && combat_trees_replay(before.as_deref(), after.as_deref())).then_some(current)
    };
    if let Some(row) = replay {
        crate::animation::play::played(world, data, object, row, 1.0, COMBAT_TREES_REPLAY_BLEND, true);
    }
    true
}

/// Executes `order` synchronously on `object`'s [`PlayingRows`] when drawn; otherwise queues it in
/// `CreatureData::tree_orders` for undrawn creatures and headless tests.
pub fn apply_tree_order(world: &mut World, data: &dyn Data, object: u32, order: TreeOrder) {
    let applied = match &order {
        TreeOrder::Apply { kind, name } => apply_animation_tree(world, data, object, *kind, name),
        TreeOrder::WeaponTrees { equip } => update_weapon_trees_on_body(world, data, object, *equip),
    };
    if !applied && let Some(c) = world.creature_mut(object) {
        c.tree_orders.push(order);
    }
}

/// Drains any queued `CreatureData::tree_orders` synchronously onto `object`'s [`PlayingRows`].
pub fn drain_tree_orders(world: &mut World, data: &dyn Data, object: u32) {
    let Some(entity) = world.entity_of(object) else {
        return;
    };
    if world.ecs().get::<PlayingRows>(entity).is_none() {
        return;
    }
    let orders = world.creature_mut(object).map_or_default(due_tree_orders);
    for order in orders {
        apply_tree_order(world, data, object, order);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::play::Played;
    use crate::animation::trees::{APPLY, REMOVE};
    use crate::world::state::object::ObjectType;

    struct TwoTrees;
    impl Data for TwoTrees {
        fn m2da_string(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<String> {
            if table == crate::tables::apr_base::ID && row == 1 {
                return match column {
                    "ModelTree" => Some("humanoid".into()),
                    "CombatModelTree" => Some("combat_humanoid".into()),
                    _ => None,
                };
            }
            None
        }

        fn tree_clip(&self, tree: &str, row: i32) -> Option<String> {
            match (tree, row) {
                ("humanoid", 1) => Some("mh_m.p.ani".into()),
                ("combat_humanoid", 1) => Some("mh_c.ua_rdy.ani".into()),
                ("mode_a", 1) => Some("mode_a.p.ani".into()),
                ("mode_a", 50) => Some("mode_a.50.ani".into()),
                _ => None,
            }
        }

        fn clip_loops(&self, _trees: &TreeSet, row: i32) -> crate::animation::ClipNodeLoops {
            Some(Some(row == 1))
        }
    }

    #[test]
    fn apply_animation_tree_mutates_playing_rows_synchronously_and_emits_host_events() {
        let mut world = World::default();
        let area = world.module();
        let c = world.add(ObjectType::Creature, "hero", "", area, Default::default());
        let mut rows = PlayingRows::default();
        rows.trees_mut().add("humanoid");
        rows.play(50, Some(&TwoTrees));
        world.insert_part(c, rows);

        assert!(apply_animation_tree(&mut world, &TwoTrees, c, APPLY, "mode_a"));
        assert!(world.playing_rows(c).unwrap().trees().index_of("mode_a").is_some());
        assert!(
            world
                .told_iter::<BodyTreeEvent>()
                .any(|e| matches!(e, BodyTreeEvent::RestartLookAt { object } if *object == c))
        );

        // Removing the tree that owns the non-looping row 50 replays PAUSE synchronously and emits TreeRemoved.
        assert!(apply_animation_tree(&mut world, &TwoTrees, c, REMOVE, "mode_a"));
        assert!(world.playing_rows(c).unwrap().trees().index_of("mode_a").is_none());
        assert_eq!(world.playing_rows(c).unwrap().current(), PAUSE);
        assert!(
            world
                .told_iter::<BodyTreeEvent>()
                .any(|e| matches!(e, BodyTreeEvent::TreeRemoved { object, tree } if *object == c && tree == "mode_a"))
        );
        assert!(world.told_iter::<Played>().any(|p| p.object == c && p.row == PAUSE));
    }

    #[test]
    fn set_combat_trees_reorders_and_replays_pause_synchronously_in_core() {
        let mut world = World::default();
        let area = world.module();
        let c = world.add(ObjectType::Creature, "hero", "", area, Default::default());
        world.model_state_mut(c).unwrap().appearance = 1;
        let mut rows = PlayingRows::default();
        rows.trees_mut().add("humanoid");
        rows.trees_mut().add("combat_humanoid");
        rows.play(PAUSE, Some(&TwoTrees));
        world.insert_part(c, rows);

        assert!(set_combat_trees(&mut world, &TwoTrees, c, true));
        let r = world.playing_rows(c).unwrap();
        assert!(r.combat_trees());
        assert_eq!(r.trees().names().next(), Some("combat_humanoid"));
        assert!(
            world
                .told_iter::<Played>()
                .any(|p| p.object == c && p.row == PAUSE && (p.blend - COMBAT_TREES_REPLAY_BLEND).abs() < 1e-6)
        );
    }

    #[test]
    fn set_combat_trees_false_moves_model_ahead_of_modal_tree_even_when_already_false() {
        let mut world = World::default();
        let area = world.module();
        let c = world.add(ObjectType::Creature, "hero", "", area, Default::default());
        world.model_state_mut(c).unwrap().appearance = 1;
        let mut rows = PlayingRows::default();
        rows.trees_mut().add("humanoid");
        rows.trees_mut().add("combat_humanoid");
        rows.play(PAUSE, Some(&TwoTrees));
        world.insert_part(c, rows);

        // Modal BlendTree (e.g. Shield Wall) applied with APPLY_FIRST while out of combat (combat_trees == false).
        assert!(apply_animation_tree(
            &mut world,
            &TwoTrees,
            c,
            crate::animation::trees::APPLY_FIRST,
            "mode_a"
        ));
        assert!(!world.playing_rows(c).unwrap().combat_trees());
        assert_eq!(world.playing_rows(c).unwrap().trees().names().next(), Some("mode_a"));
        world.take_told::<Played>();

        // `SetCombatTrees(false)` (0x006A7F30, e.g. from `BindLookAt` 0x007F2657) still moves `humanoid`
        // back to index 0 ahead of the modal tree and replays `PAUSE` because the root tree changed.
        assert!(set_combat_trees(&mut world, &TwoTrees, c, false));
        assert_eq!(world.playing_rows(c).unwrap().trees().names().next(), Some("humanoid"));
        assert!(world.told_iter::<Played>().any(|p| p.object == c && p.row == PAUSE));

        // A second `SetCombatTrees(false)` with `humanoid` already at index 0 emits no redundant replay.
        world.take_told::<Played>();
        assert!(set_combat_trees(&mut world, &TwoTrees, c, false));
        assert!(world.told_iter::<Played>().next().is_none());
    }
}
