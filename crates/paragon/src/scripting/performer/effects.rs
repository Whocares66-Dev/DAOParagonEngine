//! The pose of the effect a creature stands under (ExecuteEffect's sub-action 51, `0x007AAC10`): a knockdown's, a
//! paralysis's, its clip's ability impacts raised as it plays, and the ExecuteEffect command's begin and end.

use super::clips::{TABLE_APPEARANCE_ROWS, load_row, row_file};
use super::{BLEND, Performer, TRANSITION_BLEND};
use crate::creature::clipset::ClipSet;
use crate::scripting::install_data::InstallData;
use crate::scripting::{Draws, ScriptTrace, creature_clock, rules};
use crate::vector::ToCore;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::prelude::*;
use paragon_core::animation::playing::PlayingRows;
use std::time::Duration;

/// The pose of the effect a creature stands under (sub-action 51 of ExecuteEffect, `0x007AAC10`: lib-agent-2, cbt-kd).
pub(in crate::scripting) struct Pose {
    /// The effect type shown (the engine's cmd.int[0]): a different top effect starts its own pose.
    kind: i32,
    /// The animation row playing now, and when a one-shot's step ends (its TransitionTo then takes over).
    row: i32,
    step_end: Option<f32>,
    /// The end clip (a knockdown's getup) under way: when it is done.
    ending: Option<f32>,
    /// The row's clip as its ability impacts are raised from it (`PoseClip`).
    clip: PoseClip,
}

/// The clip a pose plays, for its ability impacts (`paragon_core::game::effects::animation::PoseClip`).
type PoseClip = paragon_core::game::effects::animation::PoseClip;

/// A pose's clip, with its ability impacts read from the creature's clip file of the row.
fn pose_clip(
    install: &paragon_assets::Index,
    tree: crate::world::level::ClipTree,
    row: i32,
    length: f32,
    repeat: bool,
    now: f32,
) -> PoseClip {
    PoseClip::new(ability_impacts(install, tree, row), length, repeat, now)
}

/// A pose's clip with a gob track moves its holder (`RootMotion::Update` 0x00A65ED0 runs for a clip holding one, field
/// 4008, 0x00A38F20): the root motion from the holder's place and facing now, lerped to the placement's target by
/// `ApplyAnimationPlacement` (0x007A3370, from `PlayClipTimed` 0x007A4D50: the end time `max(101, ftol(percentage x the
/// clip's ms))`, [`paragon_core::game::sync::end_ms`]) and its output stepped by the movement controller, so walls stop
/// it (creature/root_motion.rs). A clip with none (the loops) moves nobody: the play lets go of the clip the record
/// held. The root motion starts at the holder's place and facing as the clip is played (`AnimBase::PlayAnimationById`
/// 0x00A5E670 hands `RootMotion::Start` 0x00A65BD0 the object's current position and orientation); Start sets both
/// scales (+0x34, +0x38) to 1.0 and the rate (+0x30) to the play call's speed, 1.0 for an effect's clip
/// (`PlayClipTimed`'s call); `RootMotion::Reset` (0x00A65CF0) leaves the place alone. `seconds` is the clip's step
/// length (`clip_step_seconds`). Byte +0x6A (an update with no clip) is cleared when an effect is applied
/// (`SEffectsHolder_OnSyncEffectApplied` 0x006B9237) and set only by `StartRootMotionLunge` (0x006A3C86) and
/// `DisableControllerCollision` (0x006A0DFB), a swing's lunge and a death's controller-off, not by an effect's own
/// start, which leaves it with the targets and the end time (`RootMotion::Start` 0x00A65BD0 writes neither); a placed
/// play then writes the placement's (`ApplyAnimationPlacement` 0x007A3370).
pub(in crate::scripting) fn start_motion(
    entity: Entity,
    install: &paragon_assets::Index,
    tree: &crate::world::level::ClipTree,
    performer: &Performer,
    row: i32,
    seconds: f32,
    from: Vec3,
    orientation: paragon_core::math::Vec3,
    placed: Option<paragon_core::game::sync::Placement>,
) -> impl FnOnce(&mut World) + Send + 'static {
    let gad = row_file(install, *tree, performer, row)
        .and_then(|(file, _)| crate::creature::root_motion::gad(install, &file))
        .filter(|g| g.has_gob_anim());
    let end = paragon_core::game::sync::end_ms(placed.map_or(0.0, |p| p.percentage), (seconds * 1000.0) as i32);
    debug!(
        "object's clip row {row}: gob track {}, root motion from {from:.2}, lerp end {end} ms",
        gad.is_some()
    );
    move |world: &mut World| {
        crate::creature::root_motion::write_record(world, entity, move |record| {
            let held = gad.is_some();
            record.play(
                gad.map(crate::creature::root_motion::record_clip),
                from.core(),
                orientation,
                1.0,
            );
            // The clip held is the row's (its +0xC), which a stop of the clip by name tests (`AnimBase::StopAnimation`
            // 0x00A606B0).
            if held {
                record.name_row(row);
            }
            if let Some(p) = placed {
                record.place_toward(p.position, p.facing, end);
            }
        });
    }
}

/// The length `PlayClipTimed` (0x007A4D50) times an effect's one-shot by: `AnimationStepLength` of its row
/// (0x006957A0), the clip and what its `TransitionTo`s lead on to up to the first loop (core's
/// `animation_step_length`), the placement's end time (`ApplyAnimationPlacement` 0x007A3370) and the step's duration.
/// `lengths` are the chain's clip lengths (`paragon_core::game::performing::death_chain_lengths`); `killer` the
/// killer's rows the world gives the creature (`paragon_core::game::effects::death::killer_rows`).
pub(in crate::scripting) fn clip_step_seconds(
    install: &paragon_assets::Index,
    data: &InstallData,
    tree: crate::world::level::ClipTree,
    trees: &paragon_core::animation::trees::TreeSet,
    performer: &Performer,
    killer: Option<(i32, i32)>,
    row: i32,
    lengths: &std::collections::HashMap<i32, i32>,
) -> f32 {
    let event_ms = |r: i32, id: i32| {
        (r == row)
            .then(|| {
                row_file(install, tree, performer, row)
                    .and_then(|(file, _)| super::clips::clip_event_ms(install, &file, id as u32))
            })
            .flatten()
    };
    let ms = paragon_core::animation::animation_step_length(
        &paragon_core::animation::StepRows {
            length_ms: &|r| lengths.get(&r).copied().unwrap_or(0),
            has_node: &|r| lengths.contains_key(&r),
            loops: &|r| paragon_core::animation::body_animation_loops(data, Some(trees), r),
            transition_to: &|r| paragon_core::game::performing::row_transition(data, r),
            event_ms: &event_ms,
            killer,
        },
        row,
    );
    Duration::from_millis(u64::try_from(ms).unwrap_or(0)).as_secs_f32()
}

/// A clip's ability impacts (its `.evt`'s event 7, "Ability Cast Impact"), as the swings' and the casts' events are
/// read (`swing_events`, `cast_events`): for the creature's clip of an animation row, each its seconds and its string,
/// in time order; none for a creature with no clip for the row. Werewolf A's Overwhelm (`c_shka.tal_ovlm_en_w`, row
/// 2019) has six (0.00, 0.60, 1.43, 1.90, 2.53, 3.13 s), its loop (2053) two a cycle (0.27, 0.77) and its exit (2054)
/// two (0.23, 0.97).
fn ability_impacts(
    install: &paragon_assets::Index,
    tree: crate::world::level::ClipTree,
    row: i32,
) -> Vec<(f32, String)> {
    install
        .anim_clip(tree.appearance, tree.gender, row)
        .map_or_else(Vec::new, |file| ability_impacts_of(install, &file))
}

/// A clip file's ability impacts (event 7), each its seconds and its string, in time order.
pub(in crate::scripting) fn ability_impacts_of(install: &paragon_assets::Index, file: &str) -> Vec<(f32, String)> {
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let mut impacts: Vec<(f32, String)> = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| paragon_assets::clip_events(&b).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.id == paragon_core::game::combat::ability::ANIMATION_EVENT_ABILITY_IMPACT)
        .map(|e| (e.time as f32, e.text))
        .collect();
    impacts.sort_by(|a, b| a.0.total_cmp(&b.0));
    impacts
}

/// The ability impacts a creature's pose has passed, raised (`paragon_core::game::combat::ability::animation_impact`,
/// `CCCreature::RaiseAbilityImpact` 0x006AF430, from `CCCreature::OnAnimationEvent` 0x006C0BF0's case 7).
fn raise_pose_impacts(
    world: &mut paragon_core::world::World,
    data: &InstallData<'_>,
    object: u32,
    pose: &mut Pose,
    now: f32,
) {
    for text in pose.clip.passed(now) {
        if paragon_core::game::combat::ability::animation_impact(world, data, object, &text) {
            debug!(
                "{now:.2} s: object {object}'s effect clip (row {}) raises its ability impact",
                pose.row
            );
        }
    }
}

pub(in crate::scripting) use paragon_core::game::effects::animation::executing_effect;
use paragon_core::game::effects::animation::top_effect;
use paragon_core::game::effects::animation::{EFFECT_KNOCKDOWN, TYPE_PARALYZE};

/// The fade into an effect's pose as it begins: a knockdown's fall at 3.0 (seen in play, Eluvian's animation.played:
/// 148 at blend 3.0), the rest at the commands' 2.5 (a stun's dazed loop was seen at -2.0, a fifth of its step: not
/// done).
fn start_blend(kind: i32) -> Duration {
    if kind == EFFECT_KNOCKDOWN {
        TRANSITION_BLEND
    } else {
        BLEND
    }
}
use paragon_core::game::performing::PAUSE_ROW;

/// The effects' poses (lib-agent-2, cbt-kd, sub-action 51), read each tick from the creature's effects and its
/// execute-effect command. Each tick the creature shows the animation of its top-priority effect: a loop (stun, spell
/// sleep: dazed) or a one-shot whose TransitionTo follows (a knockdown: talent_chargereaction 148, 1.37 s, then the
/// loop 151 while the effect stands); paralysis shows no clip, the animation paused where it is and resumed at removal.
/// When the effect is gone the engine plays TransitionTo of the clip shown (and once more if that is a loop), the pause
/// where there is none: a knockdown 151 to the getup 152 (2.13 s), a stun or a slip to the pause, crossfaded over a
/// fifth of its length. While the pose lasts the creature's commands wait (their host state is dropped, so a move or an
/// attack begins again after it); the effects' rules are not touched. A creature whose trees lack the row shows
/// nothing. The exe's calls it follows: the release of the lent tree by `ApplyAnimationTree` kind 2 (0x006B93B1), whose
/// replay plays at blend -2.0 (0x006B5C70); a one-shot's timing by `AnimationStepLength` (0x007A4D5F) in
/// `PlayClipTimed`, which the effect's sub-action reaches from `PlayEffectOneShotPlaced` (0x007A72E8).
///
/// Exclusive: the effects, the plays and the 32's begin and end are core's over the whole world. Each creature in turn,
/// its body fetched afresh around each of the rules' calls, in the order the exe makes them; the root motions queued on
/// the system's own commands, the trace's lines written after.
pub(in crate::scripting) fn effect_poses(world: &mut World, poses: &mut SystemState<Poses>) {
    use paragon_core::world::game::Data;
    let Some(install) = crate::world::level::Install::of(world) else {
        return;
    };
    if !rules::has_rules(world) {
        return;
    }
    let now = creature_clock(rules::rules(world));
    let data = InstallData::new(&install, None);
    let transition = |row: i32| paragon_core::game::performing::row_transition(&data, row);
    // The trace's lines, in the order they are made.
    let mut traced = Vec::new();
    let (removed, creatures): (
        Vec<paragon_core::game::effects::sync_pair::Released>,
        Vec<(Entity, u32, paragon_core::animation::trees::TreeSet)>,
    ) = {
        let Ok(mut p) = poses.get_mut(world) else {
            return;
        };
        // What the sync effects' removals told, read whole: a holder with no figure has nothing to show, and its part
        // is dropped. Every frame, nearly always none.
        let removed = p.removed.read().cloned().collect();
        let creatures = p
            .creatures
            .iter()
            .filter_map(|(entity, draws, ..)| {
                // The body's trees (its rows' own), shared, not copied.
                let trees = p.rows.of(entity).map_or_else(
                    || paragon_core::animation::trees::TreeSet::clone(&paragon_core::animation::trees::NO_TREES),
                    |r| r.trees().clone(),
                );
                Some((entity, p.ids.get(draws.0).ok()?.0, trees))
            })
            .collect();
        (removed, creatures)
    };
    let bodied: std::collections::HashSet<u32> = creatures.iter().map(|&(_, object, _)| object).collect();
    'creatures: for (entity, object, trees) in creatures {
        // Whether a row loops is the holder's (`CCObject::IsAnimationLooping` 0x00695390: its body's trees before the
        // table), as `ExecuteEffect` (0x007AAC10) and `ApplyAnimationTree`'s kind 2 (0x006B5C3F) ask it.
        let looping = |row: i32| paragon_core::animation::body_animation_loops(&data, Some(&trees), row);
        // What its sync effects' removals left to do (`SEffectsHolder_OnSyncEffectRemoved` 0x006B9330, core's
        // `sync_pair::release`), whatever the pose is doing, in order: the lent tree taken off
        // (`ApplyAnimationTree` kind 2 at 0x006B93BF), a clip playing from it played again, its row if it loops, else
        // the pause (kind 2's tail, 0x006B5C3F to 0x006B5C77), and the look-at's part clips begun again (0x006B5CD8);
        // then the pause (`Play(1, 1.0, -2.0, 1)` at 0x006B944C). Each play is core's `animation::play::play` at speed
        // 1.0 and the blend code -2.0, a fade over a fifth of the clip's length.
        for done in removed.iter().filter(|r| r.holder == object) {
            let mut again = Vec::new();
            if let Some(name) = &done.tree {
                let replay = {
                    let Ok(mut p) = poses.get_mut(world) else {
                        return;
                    };
                    let Ok((_, _, mut performer, ..)) = p.creatures.get_mut(entity) else {
                        continue 'creatures;
                    };
                    let Some(playing) = p.rows.of(entity).map(PlayingRows::current) else {
                        continue 'creatures;
                    };
                    if performer.borrowed.as_deref() == Some(name.as_str()) {
                        let from_lent = performer.borrowed_clips.contains_key(&playing);
                        performer.borrowed = None;
                        performer.borrowed_clips.clear();
                        paragon_core::game::performing::lent_tree_replay(Some(playing), from_lent, looping)
                    } else {
                        None
                    }
                };
                if let Some(row) = replay {
                    // The replay's fourth argument (`PUSH 0x1` at 0x006B5C4F) lets go of the pair (0x006AA820).
                    paragon_core::animation::sync_align::after_play(rules::rules_mut(world), object, row, true);
                    again.push(row);
                }
                if paragon_core::animation::trees::apply_animation_tree_restarts_look_at(name) {
                    let Ok(mut p) = poses.get_mut(world) else {
                        return;
                    };
                    for (of, mut look) in &mut p.figures {
                        if of.0 == entity {
                            look.start_part_clips(); // StartPartClips CALL 0x006C9EF0 at 0x006B5CD8
                        }
                    }
                }
            }
            if done.pause {
                again.push(paragon_core::game::performing::PAUSE_ROW); // 0x006B944C
            }
            for row in again {
                let loaded = {
                    let Ok(mut p) = poses.get_mut(world) else {
                        return;
                    };
                    let Ok((_, _, mut performer, _, _, _, graph, rest, tree, _)) = p.creatures.get_mut(entity) else {
                        continue 'creatures;
                    };
                    load_row(
                        &install,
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
                let Some(played) = paragon_core::animation::play::play(
                    rules::rules_mut(world),
                    &data,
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
                let Ok(mut p) = poses.get_mut(world) else {
                    return;
                };
                let Ok((_, _, _, mut player, mut transitions, ..)) = p.creatures.get_mut(entity) else {
                    continue 'creatures;
                };
                let Some(mut recorded) = p.rows.of_mut(entity) else {
                    continue 'creatures;
                };
                let play = transitions.play(&mut recorded, &mut player, row, node, fade);
                if looping(row) {
                    play.repeat();
                }
                if let Some(active) = player.animation_mut(node) {
                    active.set_speed(played.speed);
                }
            }
        }
        // The update's own 32 for a standing effect and the death's hold are the creature's update's
        // (`paragon_core::game::effects::animation::pending_effect`, in the world pass), and a 32 in front is begun by
        // its step ([`begin_effect_command`]).
        let executing = executing_effect(rules::rules(world), object);
        let posed = {
            let Ok(mut p) = poses.get_mut(world) else {
                return;
            };
            let Ok((_, _, performer, ..)) = p.creatures.get_mut(entity) else {
                continue 'creatures;
            };
            performer.pose.is_some()
        };
        if !posed && !executing {
            continue;
        }
        if rules::rules(world).creature_dead(object) {
            let paralysed = {
                let Ok(mut p) = poses.get_mut(world) else {
                    return;
                };
                let Ok((_, _, mut performer, mut player, ..)) = p.creatures.get_mut(entity) else {
                    continue 'creatures;
                };
                let paralysed = performer.pose.take().is_some_and(|p| p.kind == TYPE_PARALYZE);
                if paralysed {
                    player.resume_all();
                }
                paralysed
            };
            if paralysed {
                // 0x0069F590
                paragon_core::world::creature::setters::set_animation_paused(rules::rules_mut(world), object, false);
            }
            continue;
        }
        // The pose is the 32's sub-action: with no 32 under way (an effect over a static command of another kind, or
        // the 32 ended under it: SetActive(FALSE)'s ClearAllCommands(1, 1)) nothing shows the effect. The 32's end
        // (`Commands::ExecuteEffectEnd` 0x00747250, core's `command_completed`) resumes a paralysed creature's
        // animation, the creature's part of it in core; the clips here. The update queues a new 32 while the effect
        // stands, whose first tick takes the effect as new and shows it again.
        if !executing {
            let Ok(mut p) = poses.get_mut(world) else {
                return;
            };
            let Ok((_, _, mut performer, mut player, ..)) = p.creatures.get_mut(entity) else {
                continue 'creatures;
            };
            if performer.pose.take().is_some_and(|p| p.kind == TYPE_PARALYZE) {
                player.resume_all();
            }
            continue;
        }
        // The clip shown so far raises the ability impacts it has passed (event 7 -> 0x006AF430), before a step's end
        // hands over to the next clip.
        if !raise_impacts(world, entity, object, &data, now) {
            continue 'creatures;
        }
        // The effect command's top effect, as `CSSubActionHandler::ExecuteEffect` (0x007AAC10) fills its cast record
        // from it.
        let top = top_effect(rules::rules(world), object); // CALL FillCastRecordFromEffect at 0x007AB171
        let (shown, playing_row) = {
            let Ok(mut p) = poses.get_mut(world) else {
                return;
            };
            let Ok((_, _, performer, ..)) = p.creatures.get_mut(entity) else {
                continue 'creatures;
            };
            let Some(playing_row) = p.rows.of(entity).map(PlayingRows::current) else {
                continue 'creatures;
            };
            (
                performer.pose.as_ref().map(|p| (p.kind, p.row, p.step_end, p.ending)),
                playing_row,
            )
        };
        match (top, shown) {
            // The same effect still tops: a one-shot's step ends and its TransitionTo takes over.
            (Some((kind, ..)), Some((shown, row, Some(end), None))) if kind == shown && now >= end => {
                let Ok(mut p) = poses.get_mut(world) else {
                    return;
                };
                let Ok((_, _, mut performer, mut player, mut transitions, walker, graph, rest, tree, at)) =
                    p.creatures.get_mut(entity)
                else {
                    continue 'creatures;
                };
                let Some(mut recorded) = p.rows.of_mut(entity) else {
                    continue 'creatures;
                };
                let next = transition(row);
                let made = if next == 0 {
                    None
                } else {
                    load_row(
                        &install,
                        &mut p.graphs,
                        &mut p.clip_assets,
                        graph,
                        rest,
                        *tree,
                        &mut performer,
                        next,
                    )
                };
                if let Some((node, length)) = made {
                    let repeat = looping(next);
                    let play = transitions.play(&mut recorded, &mut player, next, node, TRANSITION_BLEND);
                    if repeat {
                        play.repeat();
                    }
                    p.commands.queue(start_motion(
                        entity,
                        &install,
                        tree,
                        &performer,
                        next,
                        length,
                        at.translation,
                        walker.orientation,
                        None,
                    ));
                    performer.pose = Some(Pose {
                        kind: shown,
                        row: next,
                        step_end: (!repeat).then_some(now + length),
                        ending: None,
                        clip: pose_clip(&install, *tree, next, length, repeat, now),
                    });
                } else if let Some(p) = performer.pose.as_mut() {
                    p.step_end = None;
                }
            }
            (Some((kind, ..)), Some((shown, _, _, None))) if kind == shown => {}
            // An effect tops that is not shown: its start.
            (Some((kind, animation, ability, partner, creator)), shown) => {
                // The row sub-action 51 starts with: through SkipToStateLoop from the row shown now where the effect's
                // flag 0 is 0 (0x007AACFD).
                let animation = paragon_core::game::effects::animation::effect_start_row(
                    rules::rules(world),
                    object,
                    &data,
                    playing_row,
                )
                .unwrap_or(animation);
                let was_paralysed = shown.is_some_and(|p| p.0 == TYPE_PARALYZE);
                if was_paralysed {
                    let Ok(mut p) = poses.get_mut(world) else {
                        return;
                    };
                    let Ok((_, _, _, mut player, ..)) = p.creatures.get_mut(entity) else {
                        continue 'creatures;
                    };
                    player.resume_all();
                }
                {
                    let w = rules::rules_mut(world);
                    if was_paralysed {
                        paragon_core::world::creature::setters::set_animation_paused(w, object, false); // 0x0069F590
                    }
                    // The cast record (#262). Every command's end resets it (`Commands::EndShared` 0x00746900, `World::
                    // end_shared_creature`), the command under way's that the 32 clears among them, so a pose begun
                    // from none finds it reset; a pose that replaces another is the same 32 going on, the counter kept.
                    // Then sub-action 51 fills it from the effect shown (`CCCreature::FillCastRecordFromEffect`
                    // 0x006A3B90 at 0x007AB171; not for the native paralysis, whose branch shows no clip).
                    if kind != TYPE_PARALYZE {
                        paragon_core::game::combat::ability::effect_shown(w, object, ability, partner);
                    }
                }
                {
                    let Ok(mut p) = poses.get_mut(world) else {
                        return;
                    };
                    let Ok((_, _, mut performer, ..)) = p.creatures.get_mut(entity) else {
                        continue 'creatures;
                    };
                    performer.pose = None;
                    // The effect's creator, another creature, lends its override tree: sub-action 51 (`ExecuteEffect`
                    // 0x007AAC10, a creature other than the holder, once per effect: the effect's flag 1) and
                    // `CCCreature::vfunction29` 0x006B9170 answer the name with `GetSyncTreeName` (0x006A51C0: the
                    // appearance record's OverrideTree 0xD56E6E09 at +0x60 of the cache entry
                    // `AppearanceCache::AppearanceEntry` 0x007483E0) and `ApplyAnimationTree` (0x006B5B30) kind 1 loads
                    // it into this creature's trees at position
                    // 0. Only a tree lent by the apply whose flag 1 no sub-action took is released by the effect's
                    //    removal (`SEffectsHolder_OnSyncEffectRemoved` 0x006B9330, above); one the sub-action took
                    //    stays lent until another pose lends another.
                    let lent = (creator != object)
                        .then(|| {
                            p.bodies
                                .get(p.objects.entity(creator)?)
                                .ok()
                                .and_then(|t| data.m2da_string(TABLE_APPEARANCE_ROWS, "OverrideTree", t.appearance, ""))
                        })
                        .flatten()
                        .filter(|name| !name.is_empty());
                    if performer.borrowed != lent {
                        performer.borrowed_clips.clear();
                        performer.borrowed = lent;
                    }
                }
                // What the sub-action takes of the apply's flags (0x007AB169, 0x007AB252, 0x007AB2C7), so the removal
                // gives back only the rest; not the paralysis's branch, which reaches none of them.
                if kind != TYPE_PARALYZE {
                    paragon_core::game::effects::sync_pair::taken_over_by_its_command(
                        rules::rules_mut(world),
                        object,
                        kind,
                        looping(animation),
                    );
                }
                // The killer's rows the one-shot's step adds (`AnimationStepLength` 0x006957A0), as the world has them
                // now.
                let killer = paragon_core::game::effects::death::killer_rows(rules::rules(world), object);
                // The commands wait and go on after the pose; the clip of the effect and its step.
                let shown_clip = 'shown: {
                    let Ok(mut p) = poses.get_mut(world) else {
                        return;
                    };
                    let Ok((_, _, mut performer, mut player, _, mut walker, graph, rest, tree, _)) =
                        p.creatures.get_mut(entity)
                    else {
                        continue 'creatures;
                    };
                    walker.stop_movement(true);
                    walker.stop_pending = false;
                    walker.speed = 0.0;
                    walker.running = false;
                    walker.turning = None;
                    if kind == TYPE_PARALYZE {
                        player.pause_all();
                        None
                    } else {
                        // No clip of the row: nothing is shown.
                        let Some((node, length)) = load_row(
                            &install,
                            &mut p.graphs,
                            &mut p.clip_assets,
                            graph,
                            rest,
                            *tree,
                            &mut performer,
                            animation,
                        ) else {
                            break 'shown Some(None);
                        };
                        let lengths = paragon_core::game::performing::death_chain_lengths(&data, animation, |r| {
                            // 0x007A4D5F
                            load_row(
                                &install,
                                &mut p.graphs,
                                &mut p.clip_assets,
                                graph,
                                rest,
                                *tree,
                                &mut performer,
                                r,
                            )
                            .map(|c| c.1)
                        });
                        let step_seconds = clip_step_seconds(
                            // 0x007A72E8
                            &install, &data, *tree, &trees, &performer, killer, animation, &lengths,
                        );
                        Some(Some((node, length, step_seconds)))
                    }
                };
                match shown_clip {
                    None => {
                        // SetAnimationPaused also disables the look-at (`LookAt::Disable` 0x006C9E60 from 0x0069F590):
                        // its mode goes to returning, and the creature's look-at byte (+0x76C, SetLookAtEnabled's) is
                        // left as it was.
                        paragon_core::world::creature::setters::set_animation_paused(
                            rules::rules_mut(world),
                            object,
                            true,
                        );
                        let Ok(mut p) = poses.get_mut(world) else {
                            return;
                        };
                        let Ok((_, _, mut performer, ..)) = p.creatures.get_mut(entity) else {
                            continue 'creatures;
                        };
                        performer.pose = Some(Pose {
                            kind,
                            row: 0,
                            step_end: None,
                            ending: None,
                            clip: PoseClip::default(),
                        });
                    }
                    Some(None) => {}
                    Some(Some((node, length, step_seconds))) => {
                        let repeat = looping(animation);
                        // A one-shot's holder is placed by its partner as the clip begins (sub-action 51's 0x007A7290,
                        // its effect's int 3 and flag 0 both 0; DAOLib dev/ANIMATION.md, "Sync abilities"): its
                        // partner's facing is the root motion's target yaw (0x00695750), and its place is the
                        // root-motion object's target (0x00695720: AnimBase+0x80, +0x50, with its flag +0x68), which
                        // the update 0x00A65ED0 (from CCCreature 0x006A3150) lerps to over `ApplyAnimationPlacement`'s
                        // end time for a clip holding a gob track (field 4008, 0x00A38F20): the knockdown's fall has
                        // one, so the victim is pushed (a Glyph of Repulsion's 3 m, the clip's 2.65 m more) through the
                        // movement controller, as a creature is moved, where a wall stops it (#402; #298's "no
                        // knockdown clip has one" missed the entry clip). Shown as sub-action 51 shows it: a sync
                        // effect binds its holder to its partner (0x007AB181-0x007AB186), and the placement's record
                        // side (0x007A6DA0) is made.
                        let placed_play = {
                            let w = rules::rules_mut(world);
                            paragon_core::game::sync::sync_effect_shown(w, &data, object, kind);
                            if !repeat {
                                paragon_core::game::sync::sync_effect_record(w, &data, object, kind);
                            }
                            // `PlayEffectOneShotPlaced` (0x007A7290), the play of a one-shot whose int 3 is clear.
                            let placed_play = if repeat {
                                None
                            } else {
                                w.effects(object)
                                    .and_then(|o| o.valid().find(|e| e.kind == kind))
                                    .and_then(|e| {
                                        paragon_core::game::sync::play_effect_one_shot_placed(w, &data, object, e)
                                    })
                            };
                            // The apply's clear of the root motion's flags (0x006B9229..0x006B9237) came before this
                            // play (0x006B9251): one not yet carried out is not to reach the new placement.
                            w.root_motion_replaced(object);
                            placed_play
                        };
                        let placed = placed_play.and_then(|p| p.placement);
                        // A clip played placed (`PlayClipTimed` 0x007A4D50, at 0x007A4D83) is played at blend 3.0 when
                        // its record's share is 0.01 or more and at -1.0, no fade in, below it (a grab's 0.001): the
                        // share decides, not the effect's kind, nor whether the record placed its holder.
                        let blend = match placed_play {
                            Some(p) if p.fades => TRANSITION_BLEND,
                            Some(_) => Duration::ZERO,
                            None => start_blend(kind),
                        };
                        let Ok(mut p) = poses.get_mut(world) else {
                            return;
                        };
                        let Ok((_, _, mut performer, mut player, mut transitions, walker, _, _, tree, at)) =
                            p.creatures.get_mut(entity)
                        else {
                            continue 'creatures;
                        };
                        let Some(mut recorded) = p.rows.of_mut(entity) else {
                            continue 'creatures;
                        };
                        let play = transitions.play(&mut recorded, &mut player, animation, node, blend);
                        if repeat {
                            play.repeat();
                        }
                        // The partner's facing is not turned to at once: `SetRootMotionTargetYaw` (0x00695750, called
                        // from the sub-action 0x007A7290) only stores it as the root motion's target yaw with its ease
                        // flag (AnimBase +0xE0 and +0xE9, at 0x00695763); it does not call
                        // `MovementController::SetDesiredFacing` (0x00A638B0). `RootMotion::Update` (0x00A65ED0) eases
                        // the creature's yaw to it over the clip's end time. That is `start_motion`'s `placed` below
                        // (the lerp's yaw), which runs for a clip holding a gob track, as the update does; a clip
                        // without one never turns the creature.
                        p.commands.queue(start_motion(
                            entity,
                            &install,
                            tree,
                            &performer,
                            animation,
                            step_seconds,
                            at.translation,
                            walker.orientation,
                            placed,
                        ));
                        performer.pose = Some(Pose {
                            kind,
                            row: animation,
                            step_end: (!repeat).then_some(now + length),
                            ending: None,
                            clip: pose_clip(&install, *tree, animation, length, repeat, now),
                        });
                        debug!("{now:.2} s: object {object} shows effect {kind}: row {animation} ({length:.2} s)");
                    }
                }
            }
            // The effect is gone while a one-shot's step plays: the step plays out first (sub-action 51 plays the
            // knockdown's fall, 148, for its whole 1,367 ms however short the script's RandomFloat made the effect;
            // DAOLib 9d2d229, ANIMATION.md "The knockdown's own duration is the script's"), the creature held
            // meanwhile.
            (None, Some((kind, _, Some(end), None))) if kind != TYPE_PARALYZE && now < end => {}
            // The effect is gone: the paralysis resumes; a clip's TransitionTo, once more past a loop, plays out.
            (None, Some((kind, row, _, None))) => {
                if kind == TYPE_PARALYZE {
                    // Slot 0x4C(0), the animation resumed (0x007AB62D); the 32 ends on the next tick
                    // (`end_execute_effect`).
                    {
                        let Ok(mut p) = poses.get_mut(world) else {
                            return;
                        };
                        let Ok((_, _, _, mut player, ..)) = p.creatures.get_mut(entity) else {
                            continue 'creatures;
                        };
                        player.resume_all();
                    }
                    // 0x0069F590
                    paragon_core::world::creature::setters::set_animation_paused(
                        rules::rules_mut(world),
                        object,
                        false,
                    );
                    let Ok(mut p) = poses.get_mut(world) else {
                        return;
                    };
                    let Ok((_, _, mut performer, ..)) = p.creatures.get_mut(entity) else {
                        continue 'creatures;
                    };
                    performer.pose = None;
                    continue;
                }
                let end = paragon_core::game::effects::animation::pose_end_row(rules::rules(world), &data, object, row);
                let made = if looping(end) {
                    None
                } else {
                    let Ok(mut p) = poses.get_mut(world) else {
                        return;
                    };
                    let Ok((_, _, mut performer, _, _, _, graph, rest, tree, _)) = p.creatures.get_mut(entity) else {
                        continue 'creatures;
                    };
                    load_row(
                        &install,
                        &mut p.graphs,
                        &mut p.clip_assets,
                        graph,
                        rest,
                        *tree,
                        &mut performer,
                        end,
                    )
                };
                if let Some((node, length)) = made {
                    // The end clip is played once (`PlayClipOnce` 0x007A5E80 at 0x007AB77B: no partner, on the ground
                    // under the holder), faded in by its record's share and timed by its step length (`PlayClipTimed`
                    // 0x007A4D50: `AnimationStepLength` 0x006957A0 at 0x007A4D5F).
                    let once = paragon_core::game::sync::play_clip_once(
                        rules::rules(world),
                        &data,
                        object,
                        paragon_core::scripting::value::OBJECT_INVALID,
                        false,
                        true,
                    );
                    let killer = paragon_core::game::effects::death::killer_rows(rules::rules(world), object);
                    let Ok(mut p) = poses.get_mut(world) else {
                        return;
                    };
                    let Ok((_, _, mut performer, mut player, mut transitions, walker, graph, rest, tree, at)) =
                        p.creatures.get_mut(entity)
                    else {
                        continue 'creatures;
                    };
                    let Some(mut recorded) = p.rows.of_mut(entity) else {
                        continue 'creatures;
                    };
                    let lengths = paragon_core::game::performing::death_chain_lengths(&data, end, |r| {
                        load_row(
                            &install,
                            &mut p.graphs,
                            &mut p.clip_assets,
                            graph,
                            rest,
                            *tree,
                            &mut performer,
                            r,
                        )
                        .map(|c| c.1)
                    });
                    let step_seconds =
                        clip_step_seconds(&install, &data, *tree, &trees, &performer, killer, end, &lengths);
                    let blend = if once.fades { TRANSITION_BLEND } else { Duration::ZERO };
                    transitions.play(&mut recorded, &mut player, end, node, blend);
                    p.commands.queue(start_motion(
                        entity,
                        &install,
                        tree,
                        &performer,
                        end,
                        step_seconds,
                        at.translation,
                        walker.orientation,
                        once.placement,
                    ));
                    performer.pose = Some(Pose {
                        kind,
                        row: end,
                        step_end: None,
                        ending: Some(now + step_seconds),
                        clip: pose_clip(&install, *tree, end, length, false, now),
                    });
                    debug!("{now:.2} s: object {object} gets up: row {end} ({length:.2} s)");
                } else {
                    // A loop's end: a crossfade over 20% of the pause clip's length (blend -2.0, `0x00694FE0`).
                    let Ok(mut p) = poses.get_mut(world) else {
                        return;
                    };
                    let Ok((_, _, mut performer, mut player, mut transitions, ..)) = p.creatures.get_mut(entity) else {
                        continue 'creatures;
                    };
                    let Some(mut recorded) = p.rows.of_mut(entity) else {
                        continue 'creatures;
                    };
                    let fade = performer
                        .clips
                        .get(&PAUSE_ROW)
                        .map_or(BLEND, |&(_, length)| Duration::from_secs_f32((length * 0.2).max(0.05)));
                    let pause = performer.pause;
                    transitions
                        .play(&mut recorded, &mut player, PAUSE_ROW, pause, fade)
                        .repeat();
                    performer.pose = None;
                }
            }
            (None, Some((_, _, _, Some(done)))) => {
                if now >= done {
                    let Ok(mut p) = poses.get_mut(world) else {
                        return;
                    };
                    let Ok((_, _, mut performer, mut player, mut transitions, ..)) = p.creatures.get_mut(entity) else {
                        continue 'creatures;
                    };
                    let Some(mut recorded) = p.rows.of_mut(entity) else {
                        continue 'creatures;
                    };
                    let pause = performer.pause;
                    transitions
                        .play(&mut recorded, &mut player, PAUSE_ROW, pause, TRANSITION_BLEND)
                        .repeat();
                    performer.pose = None;
                }
            }
            (None, None) => {}
        }
        // A clip begun this tick raises its impacts at 0 s at once (Werewolf A's Overwhelm has one at 0.00 s).
        if !raise_impacts(world, entity, object, &data, now) {
            continue 'creatures;
        }
        // Sub-action 51 answers 1 with no effect left to show and its end clip played (0x007AB5D8-0x007AB7F0: no type
        // shown, or 0x007A5E80's step out, or a loop's end crossfaded at once); the command, with no sub-action left,
        // ends in success at the next step (StepCommands' head, `end_finished_command`).
        let shows = shows_an_effect(rules::rules(world), object); // 0x007AACB7
        let posed = {
            let Ok(mut p) = poses.get_mut(world) else {
                return;
            };
            let Ok((_, _, performer, ..)) = p.creatures.get_mut(entity) else {
                continue 'creatures;
            };
            performer.pose.is_some()
        };
        if !posed && !shows {
            end_execute_effect(rules::rules_mut(world), &data, object, now, &mut traced);
        }
    }
    // A creature with no body to pose shows nothing: its 32 ends once no effect is left to show. An object that is no
    // creature begins its 32 in its own update, which is not the creatures' pass (every object kind's slot 87 runs
    // `StepCommands`: `World::take_finished`).
    let w = rules::rules_mut(world);
    let bodiless: Vec<u32> = w
        .ids()
        .into_iter()
        .filter(|&o| !bodied.contains(&o) && !w.creature_dead(o))
        .collect();
    for o in bodiless {
        let creature = w
            .get(o)
            .is_some_and(|x| x.kind == paragon_core::world::state::object::ObjectType::Creature);
        if !creature && paragon_core::game::effects::animation::begin_execute_effect(w, o) {
            traced.push(format!("{now:.2} s: object {o} begins command 32"));
        }
        let shows = shows_an_effect(w, o); // 0x007AACB7
        if executing_effect(w, o) && !shows {
            end_execute_effect(w, &data, o, now, &mut traced);
        }
    }
    poses.apply(world);
    if let Some(mut trace) = world.get_resource_mut::<ScriptTrace>() {
        for line in traced {
            trace.push(line);
        }
    }
}

/// The ability impacts the creature's pose has passed raised ([`raise_pose_impacts`]): the pose taken from its
/// performer for the rule over the whole world, and put back. False where the creature's body is no longer the pass's.
fn raise_impacts(world: &mut World, entity: Entity, object: u32, data: &InstallData<'_>, now: f32) -> bool {
    let Some(mut performer) = world.get_mut::<Performer>(entity) else {
        return false;
    };
    let mut pose = performer.pose.take();
    if let Some(pose) = pose.as_mut() {
        raise_pose_impacts(rules::rules_mut(world), data, object, pose, now);
    }
    let Some(mut performer) = world.get_mut::<Performer>(entity) else {
        return false;
    };
    performer.pose = pose;
    true
}

/// What [`effect_poses`] shows the poses with: the root motions' commands, the graphs and clips, the bodies, the
/// creators' trees, the index of the objects' bodies and the look-ats.
#[derive(SystemParam)]
pub(in crate::scripting) struct Poses<'w, 's> {
    commands: Commands<'w, 's>,
    removed: MessageReader<'w, 's, paragon_core::game::effects::sync_pair::Released>,
    graphs: ResMut<'w, Assets<AnimationGraph>>,
    clip_assets: crate::audio::creature_sound::NamedClips<'w>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static mut Performer,
            &'static mut AnimationPlayer,
            &'static mut ClipSet,
            &'static mut crate::world::level::Walker,
            &'static AnimationGraphHandle,
            &'static crate::world::level::ClipRest,
            &'static crate::world::level::ClipTree,
            &'static Transform,
        ),
    >,
    /// The ids of the objects the creatures draw.
    ids: Query<'w, 's, &'static paragon_core::world::state::object_table::ObjectId>,
    /// The bodies' recorded rows ([`crate::creature::clipset::RowsMut`]).
    rows: crate::creature::clipset::RowsMut<'w, 's>,
    bodies: Query<'w, 's, &'static crate::world::level::ClipTree, With<Performer>>,
    objects: crate::scripting::ObjectDrawings<'w, 's>,
    figures: Query<
        'w,
        's,
        (
            &'static crate::creature::figure::FigureOf,
            &'static mut crate::creature::lookat::LookAt,
        ),
    >,
}

use paragon_core::game::effects::animation::shows_an_effect;

/// Begin the queued ExecuteEffect at the creature's turn. Its start adds only sub-action 51 and restarts the
/// pending death timer; it runs no scripts.
pub(in crate::scripting) fn begin_effect_command(
    pass: Res<crate::scripting::world_pass::PassCreature>,
    clock: Res<paragon_core::world::state::timer::WorldClock>,
    table: Res<paragon_core::world::state::object_table::Objects>,
    mut objects: Query<(
        &paragon_core::world::state::object::Object,
        &mut paragon_core::game::commands::queue::Orders,
    )>,
    mut deaths: ResMut<paragon_core::world::state::death_effect::Deaths>,
    mut trace: Option<ResMut<ScriptTrace>>,
    mut commands: Commands,
) {
    use paragon_core::game::carry_out::{Entry, SubAction, SubActionList};
    use paragon_core::game::commands::EXECUTE_EFFECT;
    let id = pass.id;
    let Some(entity) = table.entity(id) else { return };
    let Ok((object, mut orders)) = objects.get_mut(entity) else {
        return;
    };
    if orders.current.is_some() || !orders.commands.front().is_some_and(|c| c.kind == EXECUTE_EFFECT) {
        return;
    }
    orders.current = orders.commands.pop_front();
    if object.kind == paragon_core::world::state::object::ObjectType::Creature {
        orders.sub_actions = SubActionList::of(vec![Entry::new(SubAction::ExecuteEffect { kept: None }, false)]);
        if let Some(dying) = deaths.dying.iter_mut().find(|d| d.creature == id && d.due.is_none()) {
            // The core start's fallback until the host supplies the death clip's length.
            dying.due = Some(clock.now + 2.0);
            commands.trigger(paragon_core::game::effects::death::DeathRestart { entity });
        }
    } else {
        orders.sub_actions = SubActionList::default();
    }
    if let Some(trace) = trace.as_mut() {
        let now = clock.now as f32;
        trace.push(format!("{now:.2} s: object {id} begins command 32"));
    }
}

/// The 32 under way has its sub-action 51 done (it answers 1): the command ends in success at the creature's next step
/// (`paragon_core::game::effects::animation::end_execute_effect`; `Commands::ExecuteEffectEnd` 0x00747250), its trace's
/// line kept.
fn end_execute_effect(
    world: &mut paragon_core::world::World,
    tables: &dyn paragon_core::world::game::Data,
    object: u32,
    now: f32,
    traced: &mut Vec<String>,
) {
    if paragon_core::game::effects::animation::end_execute_effect(world, tables, object) {
        traced.push(format!("{now:.2} s: object {object} finishes command 32"));
    }
}

#[cfg(test)]
mod ecs_tests {
    use super::*;
    use paragon_core::game::commands::{CommandData, EXECUTE_EFFECT};
    use paragon_core::world::state::object::ObjectType;

    /// Starting the native effect command must preserve its sub-action, restart its pending death, and leave a
    /// command already under way alone on the next turn.
    #[test]
    fn effect_start_matches_core_and_runs_once() {
        let mut expected = paragon_core::world::World::default();
        let object = expected.add(
            ObjectType::Creature,
            "c",
            "",
            expected.module(),
            paragon_core::math::Vec3::ZERO,
        );
        expected.add_command(
            object,
            CommandData {
                kind: EXECUTE_EFFECT,
                ..default()
            },
        );
        expected
            .deaths_mut()
            .dying
            .push(paragon_core::world::state::death_effect::Dying {
                creature: object,
                killer: object,
                due: None,
            });
        let mut app = App::new();
        let mut made = paragon_core::world::World::default();
        let actual = made.add(
            ObjectType::Creature,
            "c",
            "",
            made.module(),
            paragon_core::math::Vec3::ZERO,
        );
        assert_eq!(actual, object);
        made.add_command(
            object,
            CommandData {
                kind: EXECUTE_EFFECT,
                ..default()
            },
        );
        made.deaths_mut().dying = expected.deaths().dying.clone();
        rules::rules_into(app.world_mut(), made);
        app.insert_resource(crate::scripting::world_pass::PassCreature {
            id: object,
            ..default()
        })
        .add_systems(Update, begin_effect_command);
        assert!(paragon_core::game::effects::animation::begin_execute_effect(
            &mut expected,
            object
        ));
        for _ in 0..2 {
            app.update();
            let actual = rules::rules(app.world());
            assert_eq!(actual.deaths().dying, expected.deaths().dying);
            let actual = actual.orders(object).unwrap();
            let wanted = expected.orders(object).unwrap();
            assert_eq!(
                actual.current.as_ref().map(|c| c.id),
                wanted.current.as_ref().map(|c| c.id)
            );
            assert_eq!(
                actual.sub_actions.saved(actual.current.as_ref().unwrap()),
                wanted.sub_actions.saved(wanted.current.as_ref().unwrap())
            );
        }
    }
}
