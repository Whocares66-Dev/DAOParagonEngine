//! The pose of the effect a creature stands under (ExecuteEffect's sub-action 51, `0x007AAC10`): a knockdown's, a
//! paralysis's, its clip's ability impacts raised as it plays, and the ExecuteEffect command's begin and end.

use super::clips::{TABLE_APPEARANCE_ROWS, load_row, row_file};
use super::{BLEND, Performer, TRANSITION_BLEND};
use crate::creature::clipset::ClipSet;
use crate::scripting::install_data::InstallData;
use crate::scripting::{Draws, ScriptTrace, rules};
use crate::vector::ToCore;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::looking::LookAtWrites;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::animation::sync_align::{SyncAlign, SyncRequest};
use paragon_core::animation::trees::{NO_TREES, TreeSet};
use paragon_core::game::combat::CreatureData;
use paragon_core::game::commands::{EXECUTE_EFFECT, queue::Orders};
use paragon_core::game::effects::EffectList;
use paragon_core::game::effects::sync_pair::Released;
use paragon_core::world::resources::{EventQueue, SyncRequests};
use paragon_core::world::state::effects_holder::Effects;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::{ObjectId, Objects};
use paragon_core::world::state::timer::WorldClock;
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

use paragon_core::game::effects::animation::{
    EFFECT_KNOCKDOWN, TYPE_PARALYZE, effect_command_running, has_pose_effect, object_animation_loops, pose_exit_row,
    pose_start_row, top_pose,
};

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
/// Play in drawing order, raising each body's impacts before it advances to its next clip. The read-only
/// world view is used for the core placement and animation queries that still take it.
pub(in crate::scripting) fn effect_poses(
    install: Option<Res<crate::world::level::Install>>,
    clock: Option<Res<WorldClock>>,
    table: Option<Res<Objects>>,
    If(mut removed): If<MessageReader<Released>>,
    mut commands: Commands,
    mut drawings: Local<PoseDrawings>,
    If(mut access): If<ParamSet<(&World, Poses, super::play_rows::RowRules, PoseObjects)>>,
) {
    use paragon_core::world::game::Data;
    let (Some(install), Some(clock), Some(table)) = (install, clock, table) else {
        return;
    };
    if !rules::has_rules(access.p0()) {
        return;
    }
    let install = &install.0;
    let now = clock.now as f32;
    let data = InstallData::new(install, None);
    let transition = |row: i32| paragon_core::game::performing::row_transition(&data, row);
    // A removal for a holder with no drawing is discarded once read.
    let removed: Vec<_> = removed.read().collect();
    let PoseDrawings { creatures, bodied } = &mut *drawings;
    creatures.clear();
    bodied.clear();
    {
        let p = access.p1();
        for (entity, draws, ..) in &p.creatures {
            if let Some(object) = draws.id_in(&p.ids) {
                creatures.push((entity, object));
                bodied.insert(object);
            }
        }
    }
    'creatures: for &(entity, object) in creatures.iter() {
        let Some(holder) = table.entity(object) else { continue };
        let trees = access.p1().rows.of(entity).map(|r| r.trees().clone());
        let trees = trees.as_ref().unwrap_or(&NO_TREES);
        // Whether a row loops is the holder's (`CCObject::IsAnimationLooping` 0x00695390: its body's trees before the
        // table), as `ExecuteEffect` (0x007AAC10) and `ApplyAnimationTree`'s kind 2 (0x006B5C3F) ask it.
        let looping = |row: i32| paragon_core::animation::body_animation_loops(&data, Some(trees), row);
        // What its sync effects' removals left to do (`SEffectsHolder_OnSyncEffectRemoved` 0x006B9330, core's
        // `sync_pair::release`), whatever the pose is doing, in order: the lent tree taken off
        // (`ApplyAnimationTree` kind 2 at 0x006B93BF), a clip playing from it played again, its row if it loops, else
        // the pause (kind 2's tail, 0x006B5C3F to 0x006B5C77), and the look-at's part clips begun again (0x006B5CD8);
        // then the pause (`Play(1, 1.0, -2.0, 1)` at 0x006B944C). Each play is core's `animation::play::play` at speed
        // 1.0 and the blend code -2.0, a fade over a fifth of the clip's length.
        for done in removed.iter().filter(|r| r.holder == object) {
            let mut replay_row = None;
            if let Some(name) = &done.tree {
                let replay = {
                    let mut p = access.p1();
                    let Some(playing) = p.rows.of(entity).map(PlayingRows::current) else {
                        continue 'creatures;
                    };
                    let Ok(mut performer) = p.creatures.get_mut(entity).map(|(_, _, performer, ..)| performer) else {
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
                    access.p3().stop_sync_pair(&table, object, holder);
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
                        continue 'creatures;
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
                let model_trees = {
                    let world = access.p0();
                    let rules = rules::rules(world);
                    rules.get(object).zip(rules.model_state(object)).map(|_| {
                        world
                            .get::<PlayingRows>(holder)
                            .map_or_else(|| TreeSet::clone(&NO_TREES), |r| r.trees().clone())
                    })
                };
                let Some(played) = access.p2().play(
                    &mut commands,
                    &data,
                    model_trees.as_ref(),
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
        let executing = access.p3().orders.get(holder).is_ok_and(effect_command_running);
        let posed = access
            .p1()
            .creatures
            .get(entity)
            .map(|(_, _, performer, ..)| performer)
            .is_ok_and(|p| p.pose.is_some());
        if !posed && !executing {
            continue;
        }
        // An ended 32 resumes the body here and the rules-side animation in command completion.
        // A creature that died during the pose must also release its rules-side pause here.
        let dead = rules::rules(access.p0()).creature_dead(object);
        if dead || !executing {
            let mut p = access.p1();
            let Ok((_, _, mut performer, mut player, ..)) = p.creatures.get_mut(entity) else {
                continue;
            };
            if performer.pose.take().is_some_and(|p| p.kind == TYPE_PARALYZE) {
                player.resume_all();
                if dead {
                    access.p3().set_paused(&mut commands, holder, false); // 0x0069F590
                }
            }
            continue;
        }
        // The clip shown so far raises the ability impacts it has passed (event 7 -> 0x006AF430), before a step's end
        // hands over to the next clip.
        let mut p = access.p1();
        let Ok(mut performer) = p.creatures.get_mut(entity).map(|(_, _, performer, ..)| performer) else {
            continue;
        };
        let impacts = performer.pose.as_mut().map(|pose| (pose.row, pose.clip.passed(now)));
        if let Some((row, impacts)) = impacts.filter(|(_, impacts)| !impacts.is_empty()) {
            access
                .p3()
                .raise_impacts(&table, holder, object, &data, clock.world_ms(), now, row, impacts);
        }
        // The effect command's top effect, as `CSSubActionHandler::ExecuteEffect` (0x007AAC10) fills its cast record
        // from it.
        let top = access
            .p3()
            .effects
            .get(holder)
            .ok()
            .and_then(|effects| top_pose(&effects.0)); // CALL FillCastRecordFromEffect at 0x007AB171
        let (shown, playing_row) = {
            let p = access.p1();
            let Ok(performer) = p.creatures.get(entity).map(|(_, _, performer, ..)| performer) else {
                continue;
            };
            let Some(playing) = p.rows.of(entity) else { continue };
            (
                performer.pose.as_ref().map(|p| (p.kind, p.row, p.step_end, p.ending)),
                playing.current(),
            )
        };
        match (top, shown) {
            // The same effect still tops: a one-shot's step ends and its TransitionTo takes over.
            (Some((kind, ..)), Some((shown, row, Some(end), None))) if kind == shown && now >= end => {
                let mut p = access.p1();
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
                        install,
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
                    commands.queue(start_motion(
                        entity,
                        install,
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
                        clip: pose_clip(install, *tree, next, length, repeat, now),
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
                let world = access.p0();
                let rules = rules::rules(world);
                let animation = effect_list(world, object)
                    .and_then(|effects| {
                        pose_start_row(
                            effects,
                            &data,
                            playing_row,
                            |row| object_animation_loops(rules, &data, object, row),
                            || paragon_core::game::effects::queries::effects_flags(rules, Some(&data), object),
                        )
                    })
                    .unwrap_or(animation);
                if shown.is_some_and(|p| p.0 == TYPE_PARALYZE) {
                    let mut p = access.p1();
                    let Ok((_, _, _, mut player, ..)) = p.creatures.get_mut(entity) else {
                        continue;
                    };
                    player.resume_all();
                    access.p3().set_paused(&mut commands, holder, false); // 0x0069F590
                }
                // A replacement pose keeps the current command's cast counter. Native paralysis has no cast.
                if kind != TYPE_PARALYZE
                    && ability != 0
                    && let Ok(mut creature) = access.p3().creatures.get_mut(holder)
                {
                    creature.cast.ability = ability;
                    creature.cast.target = partner;
                }
                {
                    let mut p = access.p1();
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
                    access.p3().take_sync_flags(holder, kind, looping(animation));
                }
                // The killer's rows the one-shot's step adds (`AnimationStepLength` 0x006957A0), as the world has them
                // now.
                let killer = paragon_core::game::effects::death::killer_rows(rules::rules(access.p0()), object);
                // The commands wait and go on after the pose; the clip of the effect and its step.
                let shown_clip = 'shown: {
                    let mut p = access.p1();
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
                            install,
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
                                install,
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
                            install, &data, *tree, trees, &performer, killer, animation, &lengths,
                        );
                        Some(Some((node, length, step_seconds)))
                    }
                };
                match shown_clip {
                    None => {
                        // SetAnimationPaused also disables the look-at (`LookAt::Disable` 0x006C9E60 from 0x0069F590):
                        // its mode goes to returning, and the creature's look-at byte (+0x76C, SetLookAtEnabled's) is
                        // left as it was.
                        access.p3().set_paused(&mut commands, holder, true);
                        let mut p = access.p1();
                        let Ok(mut performer) = p.creatures.get_mut(entity).map(|(_, _, performer, ..)| performer)
                        else {
                            continue;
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
                        let (placed_play, sync) = {
                            let world = rules::rules(access.p0());
                            let effect = world
                                .effects(object)
                                .and_then(|effects| effects.valid().find(|e| e.kind == kind));
                            let placed = effect.filter(|_| !repeat).and_then(|e| {
                                paragon_core::game::sync::play_effect_one_shot_placed(world, &data, object, e)
                            });
                            (placed, effect.map(|e| SyncPose::of(world, &data, object, e, repeat)))
                        };
                        let mut rules = access.p3();
                        if let Some(sync) = sync {
                            sync.apply(&mut commands, &mut rules.align, holder, object);
                        }
                        // A clear queued by the apply preceded this play and must leave its placement alone.
                        rules.sync.0.retain(|r| *r != SyncRequest::ClearRootMotionFlags(object));
                        let placed = placed_play.and_then(|p| p.placement);
                        // A clip played placed (`PlayClipTimed` 0x007A4D50, at 0x007A4D83) is played at blend 3.0 when
                        // its record's share is 0.01 or more and at -1.0, no fade in, below it (a grab's 0.001): the
                        // share decides, not the effect's kind, nor whether the record placed its holder.
                        let blend = match placed_play {
                            Some(p) if p.fades => TRANSITION_BLEND,
                            Some(_) => Duration::ZERO,
                            None => start_blend(kind),
                        };
                        let mut p = access.p1();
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
                        commands.queue(start_motion(
                            entity,
                            install,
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
                            clip: pose_clip(install, *tree, animation, length, repeat, now),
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
                    let mut p = access.p1();
                    let Ok((_, _, _, mut player, ..)) = p.creatures.get_mut(entity) else {
                        continue;
                    };
                    player.resume_all();
                    access.p3().set_paused(&mut commands, holder, false); // 0x0069F590
                    let mut p = access.p1();
                    let Ok(mut performer) = p.creatures.get_mut(entity).map(|(_, _, performer, ..)| performer) else {
                        continue;
                    };
                    performer.pose = None;
                    continue;
                }
                let end = pose_exit_row(&data, row, |end| {
                    object_animation_loops(rules::rules(access.p0()), &data, object, end)
                });
                let made = if looping(end) {
                    None
                } else {
                    let mut p = access.p1();
                    let Ok((_, _, mut performer, _, _, _, graph, rest, tree, _)) = p.creatures.get_mut(entity) else {
                        continue 'creatures;
                    };
                    load_row(
                        install,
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
                        rules::rules(access.p0()),
                        &data,
                        object,
                        paragon_core::scripting::value::OBJECT_INVALID,
                        false,
                        true,
                    );
                    let killer = paragon_core::game::effects::death::killer_rows(rules::rules(access.p0()), object);
                    let mut p = access.p1();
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
                            install,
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
                        clip_step_seconds(install, &data, *tree, trees, &performer, killer, end, &lengths);
                    let blend = if once.fades { TRANSITION_BLEND } else { Duration::ZERO };
                    transitions.play(&mut recorded, &mut player, end, node, blend);
                    commands.queue(start_motion(
                        entity,
                        install,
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
                        clip: pose_clip(install, *tree, end, length, false, now),
                    });
                    debug!("{now:.2} s: object {object} gets up: row {end} ({length:.2} s)");
                } else {
                    // A loop's end: a crossfade over 20% of the pause clip's length (blend -2.0, `0x00694FE0`).
                    let mut p = access.p1();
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
                    let mut p = access.p1();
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
        let mut p = access.p1();
        let Ok(mut performer) = p.creatures.get_mut(entity).map(|(_, _, performer, ..)| performer) else {
            continue;
        };
        let impacts = performer.pose.as_mut().map(|pose| (pose.row, pose.clip.passed(now)));
        let posed = performer.pose.is_some();
        if let Some((row, impacts)) = impacts.filter(|(_, impacts)| !impacts.is_empty()) {
            access
                .p3()
                .raise_impacts(&table, holder, object, &data, clock.world_ms(), now, row, impacts);
        }
        // Sub-action 51 answers 1 with no effect left to show and its end clip played (0x007AB5D8-0x007AB7F0: no type
        // shown, or 0x007A5E80's step out, or a loop's end crossfaded at once); the command, with no sub-action left,
        // ends in success at the next step (StepCommands' head, `end_finished_command`).
        if !posed {
            let mut rules = access.p3();
            if !rules.shows_effect(holder) {
                rules.end_effect(holder, object, now);
            }
        }
    }
    // A creature with no body shows nothing. Other object kinds begin their 32 in their own update.
    for (object, holder) in table.iter() {
        if bodied.contains(&object) || rules::rules(access.p0()).creature_dead(object) {
            continue;
        }
        let mut rules = access.p3();
        if !rules.objects.get(holder).is_ok_and(|o| o.kind == ObjectType::Creature)
            && let Ok(mut orders) = rules.orders.get_mut(holder)
            && effect_command_queued(&orders)
        {
            orders.current = orders.commands.pop_front();
            orders.sub_actions = paragon_core::game::carry_out::SubActionList::default();
            if let Some(trace) = rules.trace.as_deref_mut() {
                trace.push(format!("{now:.2} s: object {object} begins command 32"));
            }
        }
        if !rules.shows_effect(holder) {
            rules.end_effect(holder, object, now);
        }
    }
}

#[derive(Default)]
pub(in crate::scripting) struct PoseDrawings {
    creatures: Vec<(Entity, u32)>,
    bodied: std::collections::HashSet<u32>,
}

fn effect_list(world: &World, object: u32) -> Option<&EffectList> {
    world
        .get::<Effects>(world.resource::<Objects>().entity(object)?)
        .map(|effects| &effects.0)
}

/// The bodies and clip assets used by the effect pose pass.
#[derive(SystemParam)]
pub(in crate::scripting) struct Poses<'w, 's> {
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
    ids: Query<'w, 's, &'static ObjectId>,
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

fn effect_command_queued(orders: &Orders) -> bool {
    orders.current.is_none()
        && orders
            .commands
            .front()
            .is_some_and(|command| command.kind == EXECUTE_EFFECT)
}

/// Begin the queued ExecuteEffect at the creature's turn. Its start adds only sub-action 51 and restarts the
/// pending death timer; it runs no scripts.
pub(in crate::scripting) fn begin_effect_command(
    pass: Res<crate::scripting::world_pass::PassCreature>,
    clock: Res<WorldClock>,
    table: Res<Objects>,
    mut objects: Query<(&Object, &mut Orders)>,
    mut deaths: ResMut<paragon_core::world::state::death_effect::Deaths>,
    mut trace: Option<ResMut<ScriptTrace>>,
    mut commands: Commands,
) {
    use paragon_core::game::carry_out::{Entry, SubAction, SubActionList};
    let id = pass.id;
    let Some(entity) = table.entity(id) else { return };
    let Ok((object, mut orders)) = objects.get_mut(entity) else {
        return;
    };
    if !effect_command_queued(&orders) {
        return;
    }
    orders.current = orders.commands.pop_front();
    if object.kind == ObjectType::Creature {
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

/// Rules components written by a pose. Placement calculations borrow the core read view separately.
#[derive(SystemParam)]
pub(in crate::scripting) struct PoseObjects<'w, 's> {
    objects: Query<'w, 's, &'static Object>,
    effects: Query<'w, 's, &'static mut Effects>,
    orders: Query<'w, 's, &'static mut Orders>,
    creatures: Query<'w, 's, &'static mut CreatureData>,
    looks: Query<'w, 's, &'static mut LookAtWrites>,
    items: Query<'w, 's, &'static mut paragon_core::game::items::ItemData>,
    align: Query<'w, 's, &'static mut SyncAlign>,
    sync: ResMut<'w, SyncRequests>,
    events: ResMut<'w, EventQueue>,
    trace: Option<ResMut<'w, ScriptTrace>>,
}

impl PoseObjects<'_, '_> {
    fn set_paused(&mut self, commands: &mut Commands, holder: Entity, paused: bool) {
        if let Ok(mut creature) = self.creatures.get_mut(holder) {
            creature.animation_paused = paused;
            creature.root_motion.set_paused(paused);
        }
        let write = move |look: &mut LookAtWrites| {
            if paused {
                look.disable();
            } else {
                look.enable();
            }
        };
        if let Ok(mut look) = self.looks.get_mut(holder) {
            write(&mut look);
        } else {
            commands
                .entity(holder)
                .entry::<LookAtWrites>()
                .or_default()
                .and_modify(move |mut look| write(&mut look));
        }
    }

    fn shows_effect(&self, holder: Entity) -> bool {
        self.effects
            .get(holder)
            .is_ok_and(|effects| has_pose_effect(&effects.0))
    }

    // Successful completion releases sub-action 51. The next command step still owns EndShared and its event.
    fn end_effect(&mut self, holder: Entity, object: u32, now: f32) {
        if let Ok(mut orders) = self.orders.get_mut(holder)
            && effect_command_running(&orders)
        {
            orders.sub_actions.release();
            if let Some(trace) = self.trace.as_deref_mut() {
                trace.push(format!("{now:.2} s: object {object} finishes command 32"));
            }
        }
    }

    fn take_sync_flags(&mut self, holder: Entity, kind: i32, looping: bool) {
        use paragon_core::game::effects::sync_pair::Taken;
        if !self.objects.get(holder).is_ok_and(|o| o.kind == ObjectType::Creature) {
            return;
        }
        let Ok(mut effects) = self.effects.get_mut(holder) else {
            return;
        };
        let Some(effect) = effects.0.valid_mut().find(|e| e.kind == kind) else {
            return;
        };
        if effect.took(Taken::Tree) {
            effect.engine.set_flag(Taken::Tree as usize, 0);
        }
        if !looping {
            let clip = Taken::Clip as usize;
            if effect.engine.is_flag_set(clip) {
                effect.engine.set_flag(clip, 0);
            }
            if effect.took(Taken::Controller) {
                effect.engine.set_flag(Taken::Controller as usize, 0);
            }
        }
    }

    fn stop_sync_pair(&mut self, table: &Objects, owner: u32, holder: Entity) {
        self.stop_sync_rate(table, owner, holder);
        if let Some(partner) = self.align.get(holder).ok().and_then(|align| align.partner)
            && let Some(entity) = table.entity(partner)
            && self.objects.get(entity).is_ok_and(|o| o.kind == ObjectType::Creature)
            && self.align.get(entity).is_ok_and(|align| align.partner_bound_to(owner))
        {
            self.stop_sync_rate(table, partner, entity);
        }
    }

    fn stop_sync_rate(&mut self, table: &Objects, owner: u32, entity: Entity) {
        let Ok(mut align) = self.align.get_mut(entity) else {
            return;
        };
        let effects = align.set_rate(0.0);
        if let Some(partner) = effects.unlink.and_then(|id| table.entity(id))
            && let Ok(mut partner) = self.align.get_mut(partner)
        {
            partner.partner = None;
        }
        if effects.clear_root_motion_flags {
            self.sync.0.push(SyncRequest::ClearRootMotionFlags(owner));
        }
    }

    fn raise_impacts(
        &mut self,
        table: &Objects,
        holder: Entity,
        object: u32,
        data: &dyn paragon_core::world::game::Data,
        at: i64,
        now: f32,
        row: i32,
        impacts: Vec<String>,
    ) {
        use paragon_core::game::combat::ability::{ABILITY_CORE, ITEM_TYPE};
        use paragon_core::scripting::event_types::ability_cast_impact::{Cast, animation};
        use paragon_core::scripting::{events::Queued, value::OBJECT_INVALID};
        let Ok(mut creature) = self.creatures.get_mut(holder) else {
            return;
        };
        let cast = &mut creature.cast;
        if cast.ability == 0 {
            return;
        }
        let item = if data.m2da_int(
            paragon_core::animation::idle_twitch::ABILITIES_TABLE,
            "AbilityType",
            cast.ability,
            "",
        ) == Some(ITEM_TYPE)
        {
            if cast.item != OBJECT_INVALID
                && let Some(entity) = table.entity(cast.item)
                && let Ok(mut item) = self.items.get_mut(entity)
            {
                item.reservations.retain(|owner| *owner != object);
            }
            cast.item
        } else {
            OBJECT_INVALID
        };
        let payload = || Cast {
            caster: object,
            item,
            target: cast.target,
            ability: cast.ability,
            result: cast.resistance,
            at: cast.point,
        };
        // AddEventNow inserts before the first strictly later time. Restored out-of-range times are passed over.
        let index = self
            .events
            .0
            .iter()
            .position(|(_, q, _, off)| off.is_none() && q.at > at)
            .unwrap_or(self.events.0.len());
        let raised = impacts.into_iter().map(|impact| {
            let not_left = (!impact.is_empty()).then(|| i32::from(!impact.starts_with("Left")));
            let event = animation(payload(), cast.hits, not_left);
            cast.hits += 1;
            debug!("{now:.2} s: object {object}'s effect clip (row {row}) raises its ability impact");
            (
                object,
                Queued {
                    at,
                    event,
                    script: Some(ABILITY_CORE.to_owned()),
                },
                object,
                None,
            )
        });
        drop(self.events.0.splice(index..index, raised));
    }
}

/// The writes to the sync-align record made as an effect starts its clip.
struct SyncPose {
    partner: Option<u32>,
    dwarf_offset: Option<(bool, f32)>,
}

impl SyncPose {
    fn of(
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

    fn apply(self, commands: &mut Commands, align: &mut Query<&mut SyncAlign>, holder: Entity, object: u32) {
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

#[cfg(test)]
mod ecs_tests {
    use super::*;
    use paragon_core::game::commands::{CommandData, EXECUTE_EFFECT};
    use paragon_core::world::state::object::ObjectType;

    #[test]
    fn pose_impacts_match_core_queue_order_without_an_install() {
        use paragon_core::game::combat::ability::animation_impact;
        use paragon_core::scripting::events::{EventData, Queued};
        let make = || {
            let mut world = paragon_core::world::World::default();
            let object = world.add(
                ObjectType::Creature,
                "caster",
                "",
                world.module(),
                paragon_core::math::Vec3::ZERO,
            );
            world.store_property(
                object,
                paragon_core::game::combat::HEALTH,
                paragon_core::world::properties::PropertyValue::Current,
                5.0,
            );
            let cast = &mut world.creature_mut(object).unwrap().cast;
            cast.ability = 5;
            cast.target = object;
            world.add_command(
                object,
                CommandData {
                    kind: EXECUTE_EFFECT,
                    ..default()
                },
            );
            assert!(paragon_core::game::effects::animation::begin_execute_effect(
                &mut world, object
            ));
            world.add_event_now(object, EventData::new(10));
            world.queue_to(
                object,
                Queued {
                    at: world.world_ms() + 5,
                    event: EventData::new(11),
                    script: None,
                },
            );
            (world, object)
        };
        let (mut expected, object) = make();
        for text in ["Left", "hit", ""] {
            assert!(animation_impact(
                &mut expected,
                &paragon_core::game::NoTables,
                object,
                text
            ));
        }
        let (made, id) = make();
        assert_eq!(id, object);
        let mut app = App::new();
        rules::rules_into(app.world_mut(), made);
        let index =
            paragon_assets::Index::build(&std::env::temp_dir().join("paragon-empty-pose-install"), None, None).unwrap();
        app.insert_resource(crate::world::level::Install(std::sync::Arc::new(index)))
            .init_resource::<Assets<AnimationGraph>>()
            .init_resource::<Assets<AnimationClip>>()
            .init_resource::<crate::audio::creature_sound::ClipNames>()
            .init_resource::<crate::creature::anim::ClipCache>()
            .add_message::<Released>()
            .add_systems(Update, effect_poses);
        let mut performer = Performer::new(AnimationNodeIndex::new(0), default());
        let now = app.world().resource::<WorldClock>().now as f32;
        performer.pose = Some(Pose {
            kind: EFFECT_KNOCKDOWN,
            row: 148,
            step_end: Some(now + 1.0),
            ending: None,
            clip: PoseClip::new(
                vec![(0.0, "Left".into()), (0.0, "hit".into()), (0.0, String::new())],
                1.0,
                false,
                now,
            ),
        });
        crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            object,
            (
                performer,
                AnimationPlayer::default(),
                ClipSet::new(),
                crate::world::level::Walker::default(),
                AnimationGraphHandle::default(),
                crate::world::level::ClipRest(default(), Vec3::ONE),
                crate::world::level::ClipTree {
                    appearance: 0,
                    gender: 0,
                },
                Transform::IDENTITY,
            ),
        );
        for _ in 0..2 {
            app.update();
            let actual = rules::rules(app.world());
            assert_eq!(
                actual.creature(object).unwrap().cast.hits,
                expected.creature(object).unwrap().cast.hits
            );
            let actual_events = actual.pending_events();
            let expected_events = expected.pending_events();
            assert_eq!(actual_events.len(), expected_events.len());
            for ((actual_to, actual), (expected_to, expected)) in actual_events.into_iter().zip(expected_events) {
                assert_eq!(
                    (actual_to, actual.at, &actual.event, &actual.script),
                    (expected_to, expected.at, &expected.event, &expected.script)
                );
            }
        }
    }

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
