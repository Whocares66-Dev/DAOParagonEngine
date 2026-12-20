//! Update a creature’s combat or exploration animation stance.

use crate::creature::anim::sampling::marks_raised;
use crate::creature::clipset::ClipSet;
use crate::scripting::install_data::InstallData;
use crate::scripting::objects::Draws;
use crate::scripting::performer::{Performer, clips::OptionalRowAssets, combat_moves::play_overlay_for_weapons};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::combat::combat_state::{self, PendingCombatBody};
use paragon_core::game::performing::is_animation_active;
use paragon_core::world::state::object::Object;

/// A creature in combat (its combat state set) stands and moves as its combat trees have it: their
/// pause its idle, their run its move at the appearance's Game_CbtSpeed (the engine's combat
/// movement, apr_base); out of combat its exploring pause and walk again. An idle creature takes up
/// the new idle at once; one under way keeps its clip until its command ends. The hero's walk cycle
/// and pause are walk.rs's (its Walker's), swapped the same way.
pub(in crate::scripting) fn stance(
    mut commands: Commands,
    pass: Option<Res<crate::scripting::world_pass::PassCreature>>,
    install: Option<Res<crate::world::level::Install>>,
    mut access: ParamSet<(&World, super::StanceFrame)>,
) {
    let Some(entity) = pass.and_then(|p| p.entity) else {
        return;
    };
    let install = install.as_ref().map(|i| i.0.as_ref());
    apply_stance_for(entity, &mut commands, install, &mut access, false);
}

/// Applies any pending stance / `SetCombatTrees` request on a single `entity` immediately (used by `bound_to_cut`).
pub(in crate::scripting) fn apply_stance_system(
    In(entity): In<Entity>,
    mut commands: Commands,
    install: Option<Res<crate::world::level::Install>>,
    mut access: ParamSet<(&World, super::StanceFrame)>,
) {
    let install = install.as_ref().map(|i| i.0.as_ref());
    apply_stance_for(entity, &mut commands, install, &mut access, false);
}

/// Drains pending stance / `SetCombatTrees` requests across all drawn creatures after `show_played` so combat-tree
/// switches triggered by post-`world_frame` plays (`show_played`, `finish_overlays`) take effect in the same frame
/// instead of waiting for the next `CreatureStep` turn.
pub(in crate::scripting) fn sync_stances(
    mut commands: Commands,
    install: Option<Res<crate::world::level::Install>>,
    mut access: ParamSet<(&World, super::StanceFrame)>,
) {
    let install = install.as_ref().map(|i| i.0.as_ref());
    let pending_entities: Vec<Entity> = {
        let frame = access.p1();
        frame
            .bodies
            .iter()
            .filter_map(|(entity, draws, performer, ..)| {
                let needs_sync = !performer.stance_known
                    || performer.stance_wanted != performer.in_combat()
                    || frame
                        .objects
                        .get(draws.0)
                        .is_ok_and(|(_, _, pending)| pending.is_some());
                needs_sync.then_some(entity)
            })
            .collect()
    };
    for entity in pending_entities {
        apply_stance_for(entity, &mut commands, install, &mut access, true);
    }
}

fn apply_stance_for(
    entity: Entity,
    commands: &mut Commands,
    install: Option<&paragon_assets::Index>,
    access: &mut ParamSet<(&World, super::StanceFrame)>,
    show_replay: bool,
) {
    let (object, fighting, clip_tree) = {
        let mut frame = access.p1();
        let Ok((_, draws, mut performer, mut player, mut set, _walker, mut graph, rest, clip_tree)) =
            frame.bodies.get_mut(entity)
        else {
            return;
        };
        let (Ok((obj, creature, pending)), Some(rows)) = (frame.objects.get_mut(draws.0), frame.rows.of_mut(entity))
        else {
            return;
        };
        let object = obj.id;
        let asked = if let Some(mut pending) = pending {
            commands.entity(draws.0).try_remove::<PendingCombatBody>();
            std::mem::take(&mut pending.0)
        } else {
            Vec::new()
        };
        // `SetCombatTrees` (0x006A7F30) has no dead test: a creature's trees follow its asks dead or alive, so a
        // `LeaveCombat` (0x006ABBF0) that reaches them on a corpse is not lost to its revival.
        let Some(o) = creature else {
            return;
        };
        if !performer.stance_known {
            // The creature's load.
            let keeps_drawn = o.combat.keeps_weapons_drawn();
            performer.stance_known = true;
            performer.stance_wanted =
                combat_state::combat_trees_at_load(o.combat.state(), keeps_drawn, o.combat.weapons_drawn());
        }
        for change in asked {
            match change {
                combat_state::BodyChange::Overlay { row, unless } => {
                    // `CCObject::IsAnimationActive` (0x00694E20): the row's clip has weight, as the playing animation
                    // (`GetPlayingAnimation` 0x006956B8, the recorded +0x13C) or the overlay under way.
                    let playing = Some(rows.current());
                    if !unless.iter().any(|&r| {
                        let overlay = performer.clips.get(&r).and_then(|&(node, _)| {
                            let weight = player.animation(node)?.weight();
                            marks_raised(weight).then_some((r, weight))
                        });
                        is_animation_active(playing, overlay, r)
                    }) {
                        let draw = row == combat_state::OVERLAY_DRAW;
                        if !performer.clips.contains_key(&row)
                            && let (Some(i), Some(graph), Some(rest), Some(tree)) =
                                (install, graph.as_mut(), rest, clip_tree)
                        {
                            frame.assets.load_row(i, graph, rest, *tree, &mut performer, row);
                        }
                        play_overlay_for_weapons(&performer, &mut player, &mut set, o.combat.weapons_drawn(), draw);
                    }
                }
                combat_state::BodyChange::Trees(on) => performer.stance_wanted = on,
            }
        }
        if performer.stance_wanted == performer.in_combat() {
            return;
        }
        (object, performer.stance_wanted, clip_tree.copied())
    };
    // `SetCombatTrees` (0x006A7F30): the list's moves with the creature's modes, and the combat flag. An appearance
    // whose ModelTree or CombatModelTree is empty has its trees left alone and nothing replayed (0x006A82DA is not
    // reached).
    let tree_switch = install.zip(clip_tree).map(|(i, tree)| {
        let data = InstallData::new(i, None);
        let appearance = paragon_core::animation::trees::AppearanceTrees::of(&data, tree.appearance);
        let ecs = access.p0();
        let modes = if ecs.contains_resource::<paragon_core::world::state::object_table::Objects>() {
            paragon_core::animation::trees::mode_trees(crate::scripting::rules::rules(ecs), &data, object)
        } else {
            Vec::new()
        };
        (i, appearance, modes)
    });
    let replay = {
        let mut frame = access.p1();
        let (Ok((_, _, mut performer, _, _, mut walker, _, _, _)), Some(mut rows)) =
            (frame.bodies.get_mut(entity), frame.rows.of_mut(entity))
        else {
            return;
        };
        let to = if fighting {
            performer.fighting
        } else {
            performer.exploring
        };
        // The animation playing (AnimBase +0x13C) and the file its row comes from, before and after the trees' order
        // changes: the exe replays it where the tree it is found in changed (0x006A82DA), whatever the animation is,
        // and not otherwise. The recorded row (`GetPlayingAnimation` 0x006956B8): the movement controller's 0 while it
        // walks, which no tree holds.
        let current = Some(rows.current()); // SetCombatTrees reads +0x13C at 0x006A80FF
        let file_of = |performer: &Performer, row: i32| {
            install
                .zip(clip_tree)
                .and_then(|(i, tree)| crate::scripting::performer::clips::row_file(i, tree, performer, row))
                .map(|(file, _)| file)
        };
        let before = current.and_then(|row| file_of(&performer, row));
        let mut trees_touched = false;
        if let Some((i, appearance, modes)) = tree_switch {
            trees_touched = !appearance.model.is_empty() && !appearance.combat_model.is_empty();
            // The body's list moved (the rows' own, the base's +0x64), and the clips followed.
            rows.trees_mut().set_combat_trees(fighting, &appearance, &modes);
            crate::scripting::performer::clips::follow_trees(Some(i), &mut performer, rows.trees());
        }
        performer.clips.set_combat_flag(fighting);
        let after = current.and_then(|row| file_of(&performer, row));
        // The root tree name of the animation playing, before and after (0x006A82DA), for the pause row as for any
        // other: its clip is that of the first tree of the list that has it.
        let replay = current.filter(|_| {
            trees_touched && paragon_core::game::performing::combat_trees_replay(before.as_deref(), after.as_deref()) // SetWeaponState's call of SetCombatTrees, 0x007A5020
        });
        if let Some(to) = to {
            performer.apply_stance(to, Some(&mut walker));
        }
        // The replay, the pause's too, is `CCCreature::Play(anim, 1.0, 2.5, 1)` (0x006A8301): core's play, which lets
        // go of the pair (0x006AA820); the body shows it in the new stance's clips.
        replay
    };
    if let Some(row) = replay {
        // Execute the stance replay synchronously within `CreatureStep` (before `fetch_clips` and `carry_out`) so it
        // never runs post-`world_frame` and clobbers same-turn command animations, root motion, or clip events.
        commands.queue(move |world: &mut World| {
            crate::scripting::rules::with_tables(world, |game| {
                paragon_core::animation::play::played(
                    game.world,
                    game.tables,
                    object,
                    row,
                    1.0,
                    paragon_core::game::performing::COMBAT_TREES_REPLAY_BLEND,
                    true,
                );
            });
            if show_replay {
                let _ = world.run_system_cached(crate::scripting::performer::play_rows::show_played);
            }
        });
    }
}

#[derive(SystemParam)]
pub(in crate::scripting) struct StanceFrame<'w, 's> {
    assets: OptionalRowAssets<'w>,
    bodies: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static mut Performer,
            &'static mut AnimationPlayer,
            &'static mut ClipSet,
            &'static mut crate::world::level::Walker,
            Option<&'static mut AnimationGraphHandle>,
            Option<&'static crate::world::level::ClipRest>,
            Option<&'static crate::world::level::ClipTree>,
        ),
    >,
    objects: Query<
        'w,
        's,
        (
            &'static Object,
            Option<&'static CreatureData>,
            Option<&'static mut PendingCombatBody>,
        ),
    >,
    rows: crate::creature::clipset::RowsMut<'w, 's>,
}
