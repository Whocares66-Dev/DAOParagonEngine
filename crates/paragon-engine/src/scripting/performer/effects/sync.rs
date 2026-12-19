//! Sync alignment and the animation work left when a sync effect releases its holder.

use super::PoseAccess;
use crate::scripting::install_data::InstallData;
use bevy::prelude::*;
use paragon_core::game::effects::sync_pair::Released;

/// Replay the plays a release leaves for this drawing, in message order.
pub(super) fn release_pose<'a>(
    access: &mut PoseAccess,
    commands: &mut Commands,
    install: &paragon_assets::Index,
    data: &InstallData,
    entity: Entity,
    object: u32,
    removed: impl Iterator<Item = &'a Released>,
) -> Option<()> {
    // What its sync effects' removals left to do (`SEffectsHolder_OnSyncEffectRemoved` 0x006B9330, core's
    // `sync_pair::release`), whatever the pose is doing, in order: the lent tree taken off (`ApplyAnimationTree` kind 2
    // at 0x006B93BF), a clip playing from it played again, its row if it loops, else the pause (kind 2's tail,
    // 0x006B5C3F to 0x006B5C77, `CCCreature::Play(row, 1.0, -2.0, 1)`, core's `played`), and the look-at's part
    // clips begun again (0x006B5CD8); then the pause (`Play(1, 1.0, -2.0, 1)` at 0x006B944C), core's own, played in
    // the release.
    //
    // Not ported: the replay where the pause follows it. The pause is played inside the release, before this host
    // part takes the lent tree off, and replaces the replay at once in the exe; the replay's own record (the body's
    // previous row, a draw of the pause's speed where the replay is the pause) is left out.
    for done in removed.filter(|r| r.holder == object) {
        let Some(name) = &done.tree else {
            continue;
        };
        let replay = {
            let mut p = access.p1();
            let mut recorded = p.rows.of_mut(entity)?;
            let playing = recorded.current();
            let Ok(mut performer) = p.creatures.get_mut(entity).map(|(_, _, performer, ..)| performer) else {
                return None;
            };
            if performer.borrowed.as_deref() == Some(name.as_str()) {
                let from_lent = performer.borrowed_clips.contains_key(&playing);
                performer.borrowed = None;
                let nodes = performer.borrowed_clips.drain().map(|(_, (node, _))| node).collect();
                recorded
                    .trees_mut()
                    .apply(paragon_core::animation::trees::REMOVE, name, None);
                performer.clips.follow(recorded.trees(), |set, row| {
                    crate::scripting::performer::clips::tree_file(install, set, row)
                });
                super::super::mode_trees::stop_tree(commands, entity, name.clone(), nodes);
                paragon_core::game::performing::lent_tree_replay(Some(playing), from_lent, |row| {
                    paragon_core::animation::body_animation_loops(data, Some(recorded.trees()), row)
                })
            } else {
                None
            }
        };
        if let Some(row) = replay.filter(|_| !done.pause) {
            let fifth = paragon_core::game::performing::BLEND_CODE_FIFTH;
            commands.queue(move |world: &mut World| {
                crate::scripting::rules::with_tables(world, |game| {
                    paragon_core::animation::play::played(game.world, game.tables, object, row, 1.0, fifth, true);
                });
            });
        }
        if paragon_core::animation::trees::apply_animation_tree_restarts_look_at(name) {
            let mut p = access.p1();
            for (of, mut look) in &mut p.figures {
                if of.0 == entity {
                    look.start_part_clips(); // StartPartClips CALL 0x006C9EF0 at 0x006B5CD8
                }
            }
        }
    }
    Some(())
}
