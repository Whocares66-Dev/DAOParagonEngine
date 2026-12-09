//! Sync alignment and the animation work left when a sync effect releases its holder.

use super::PoseAccess;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::clips::load_row;
use bevy::prelude::*;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::animation::sync_align::SyncAlign;
use paragon_core::animation::trees::NO_TREES;
use paragon_core::game::effects::sync_pair::Released;
use paragon_core::game::performing::PAUSE_ROW;
use paragon_core::world::state::object::ObjectType;
use paragon_core::world::state::object_table::Objects;
use std::time::Duration;

/// Replay the plays a release leaves for this drawing, in message order.
pub(super) fn release_pose<'a>(
    access: &mut PoseAccess,
    commands: &mut Commands,
    table: &Objects,
    install: &paragon_assets::Index,
    data: &InstallData,
    entity: Entity,
    object: u32,
    holder: Entity,
    removed: impl Iterator<Item = &'a Released>,
) -> Option<()> {
    // What its sync effects' removals left to do (`SEffectsHolder_OnSyncEffectRemoved` 0x006B9330, core's
    // `sync_pair::release`), whatever the pose is doing, in order: the lent tree taken off
    // (`ApplyAnimationTree` kind 2 at 0x006B93BF), a clip playing from it played again, its row if it loops, else
    // the pause (kind 2's tail, 0x006B5C3F to 0x006B5C77), and the look-at's part clips begun again (0x006B5CD8);
    // then the pause (`Play(1, 1.0, -2.0, 1)` at 0x006B944C). Each play is core's `animation::play::play` at speed
    // 1.0 and the blend code -2.0, a fade over a fifth of the clip's length.
    for done in removed.filter(|r| r.holder == object) {
        let mut replay_row = None;
        if let Some(name) = &done.tree {
            let replay = {
                let mut p = access.p1();
                let recorded = p.rows.of(entity)?;
                let playing = recorded.current();
                let Ok(mut performer) = p.creatures.get_mut(entity).map(|(_, _, performer, ..)| performer) else {
                    return None;
                };
                if performer.borrowed.as_deref() == Some(name.as_str()) {
                    let from_lent = performer.borrowed_clips.contains_key(&playing);
                    performer.borrowed = None;
                    performer.borrowed_clips.clear();
                    paragon_core::game::performing::lent_tree_replay(Some(playing), from_lent, |row| {
                        paragon_core::animation::body_animation_loops(data, Some(recorded.trees()), row)
                    })
                } else {
                    None
                }
            };
            if let Some(row) = replay {
                // The replay's fourth argument (`PUSH 0x1` at 0x006B5C4F) lets go of the pair (0x006AA820).
                access.p3().stop_sync_pair(table, object, holder);
                replay_row = Some(row);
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
        for row in replay_row.into_iter().chain(done.pause.then_some(PAUSE_ROW)) {
            let loaded = {
                let mut p = access.p1();
                let Ok((_, _, mut performer, _, _, _, graph, rest, tree, _)) = p.creatures.get_mut(entity) else {
                    return None;
                };
                load_row(
                    install,
                    &mut p.graphs,
                    &mut p.clip_assets,
                    graph,
                    rest,
                    *tree,
                    &mut performer,
                    row,
                )
            };
            let Some((node, length)) = loaded else {
                continue;
            };
            // Slot 0xB0 (0x006B5C70, 0x006B944C) is `CCObject::Play` (0x0069B3D0) beneath `CCCreature::Play`: the
            // fade from the blend code, the pause's speed moved, the look-at resumed.
            let step_ms = (length * paragon_core::ai::ai_slice::MS_PER_SECOND) as i32;
            let (mut rules, rows) = access.p2();
            let model_trees = rows
                .get(holder)
                .ok()
                .map(|rows| rows.map_or(&*NO_TREES, PlayingRows::trees));
            let Some(played) = rules.play(
                commands,
                data,
                model_trees,
                object,
                row,
                1.0,
                paragon_core::game::performing::BLEND_CODE_FIFTH,
                &paragon_core::animation::play::Animation {
                    base: true,
                    has: &|r| r == row,
                    step_ms: &|_| step_ms,
                },
            ) else {
                continue;
            };
            // The blend is a rate per second (1000 over the fade's milliseconds).
            let fade = if played.blend > 0.0 {
                Duration::from_secs_f32(1.0 / played.blend)
            } else {
                Duration::ZERO
            };
            let mut p = access.p1();
            let Ok((_, _, _, mut player, mut transitions, ..)) = p.creatures.get_mut(entity) else {
                return None;
            };
            let mut recorded = p.rows.of_mut(entity)?;
            let play = transitions.play(&mut recorded, &mut player, row, node, fade);
            if paragon_core::animation::body_animation_loops(data, Some(recorded.trees()), row) {
                play.repeat();
            }
            if let Some(active) = player.animation_mut(node) {
                active.set_speed(played.speed);
            }
        }
    }
    Some(())
}

/// The writes to the sync-align record made as an effect starts its clip.
pub(super) struct SyncPose {
    partner: Option<u32>,
    dwarf_offset: Option<(bool, f32)>,
}

impl SyncPose {
    pub(super) fn of(
        world: &paragon_core::world::World,
        data: &dyn paragon_core::world::game::Data,
        holder: u32,
        effect: &paragon_core::game::effects::EffectData,
        repeat: bool,
    ) -> Self {
        use paragon_core::game::combat::deathblow::{COLUMN_DWARF_OFFSET, DWARF_APPEARANCE};
        use paragon_core::game::effects::{animation::animation_priority, sync_pair::partner};
        use paragon_core::game::sync::{TABLE_SYNC_ABILITIES, dont_interpolate};
        const TYPE_DEATH: i32 = 7;
        let other = partner(holder, effect);
        let synced = if effect.kind == TYPE_DEATH {
            effect.script.ints().first().is_some_and(|&row| row > 0)
        } else {
            effect.ability != 0
                && animation_priority(effect) > 0
                && effect.animation != 0
                && data
                    .m2da_float(TABLE_SYNC_ABILITIES, "Percentage", effect.ability, "")
                    .is_some_and(|share| share > 0.0)
        };
        let dwarf_offset = (!repeat && !dont_interpolate(effect) && effect.creator == holder).then(|| {
            let dwarf = world.get(other).is_some_and(|o| o.kind == ObjectType::Creature)
                && world
                    .model_state(other)
                    .is_some_and(|m| m.appearance == DWARF_APPEARANCE);
            let offset = data
                .m2da_float(TABLE_SYNC_ABILITIES, COLUMN_DWARF_OFFSET, effect.ability, "")
                .unwrap_or(0.0);
            (dwarf, offset)
        });
        Self {
            partner: synced.then_some(other),
            dwarf_offset,
        }
    }

    pub(super) fn apply(self, commands: &mut Commands, align: &mut Query<&mut SyncAlign>, holder: Entity, object: u32) {
        if self.partner.is_none() && self.dwarf_offset.is_none() {
            return;
        }
        let write = move |align: &mut SyncAlign| {
            if let Some(partner) = self.partner {
                align.bound = Some(partner);
            }
            if let Some((dwarf, offset)) = self.dwarf_offset {
                if let Some(record) = align.record_mut_if_made() {
                    record.dwarf_offset = 1.0;
                }
                align.set_dwarf_offset_from_table(dwarf, offset);
            }
        };
        if let Ok(mut align) = align.get_mut(holder) {
            write(&mut align);
        } else {
            commands
                .entity(holder)
                .entry::<SyncAlign>()
                .or_insert_with(move || SyncAlign::new(object))
                .and_modify(move |mut align| write(&mut align));
        }
    }
}
