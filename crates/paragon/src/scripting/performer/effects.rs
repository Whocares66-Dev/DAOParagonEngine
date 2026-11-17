//! The pose of the effect a creature stands under (ExecuteEffect's sub-action 51, `0x007AAC10`): a knockdown's, a
//! paralysis's, its clip's ability impacts raised as it plays, and the ExecuteEffect command's begin and end.

use super::clips::{TABLE_APPEARANCE_ROWS, load_row, row_file};
use super::{BLEND, Performer, TRANSITION_BLEND};
use crate::creature::clipset::ClipSet;
use crate::creature::root_motion::RootMotion;
use crate::scripting::install_data::InstallData;
use crate::scripting::{ScriptObject, ScriptTrace, ScriptWorld, creature_clock};
use crate::vector::ToGlam;
use bevy::prelude::*;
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
    install: &daolib_sys::Index,
    tree: &crate::world::level::ClipTree,
    row: i32,
    length: f32,
    repeat: bool,
    now: f32,
) -> PoseClip {
    PoseClip::new(ability_impacts(install, tree, row), length, repeat, now)
}

/// `RootMotion::Start` (0x00A65BD0) replaces the clip held: a play that succeeds (`AnimBase::PlayAnimationById` 0x00A5E670, from
/// `CCCreature::Play` 0x006AA7E0) holds the new clip if it has a gob track and clears the old one otherwise (the rule is
/// `paragon_core::game::end_shared::RootHold::start`). This is called by [`start_motion`], the effects' play, and by nothing else: a pose begun
/// that plays no clip (the native paralysis) leaves the held clip's root motion running, as the exe does (movement batch,
/// section 1); the Fade portal's teleport is ended by SETPOSITION's safe branch (`RootMotion::Reset` 0x00A65CF0 at
/// 0x00655671, `World::root_motion_resets`, movement/command_end.rs), the only SetPosition that resets it.
pub(in crate::scripting) fn end_replaced_motion(commands: &mut Commands, entity: Entity) {
    commands.entity(entity).remove::<RootMotion>();
}

/// A pose's clip with a gob track moves its holder (`RootMotion::Update` 0x00A65ED0 runs for a clip holding one, field 4008,
/// 0x00A38F20): the root motion from the holder's place and facing now, lerped to the placement's target by
/// `ApplyAnimationPlacement` (0x007A3370, from `PlayClipTimed` 0x007A4D50: the end time `max(101, ftol(percentage x the
/// clip's ms))`, [`paragon_core::game::sync::end_ms`]) and its output stepped by the movement controller, so walls stop it
/// (creature/root_motion.rs). A clip with none (the loops) moves nobody, and a root motion of the pose before is over.
/// The root motion starts at the holder's place and facing as the clip is played (`AnimBase::PlayAnimationById` 0x00A5E670 hands
/// `RootMotion::Start` 0x00A65BD0 the object's current position and orientation); Start sets both scales (+0x34, +0x38) to 1.0
/// and the rate (+0x30) to the play call's speed, 1.0 for an effect's clip (`PlayClipTimed`'s call); `RootMotion::Reset` (0x00A65CF0) leaves
/// the place alone. `seconds` is the clip's step length (`clip_step_seconds`). Byte +0x6A (an update with no clip) is cleared when
/// an effect is applied (`SEffectsHolder_OnSyncEffectApplied` 0x006B9237) and set only by `StartRootMotionLunge` (0x006A3C86) and
/// `DisableControllerCollision` (0x006A0DFB), a swing's lunge and a death's controller-off, not by an effect's own start; the
/// removal of the replaced motion here ends a lunge's with it.
pub(in crate::scripting) fn start_motion(
    commands: &mut Commands,
    entity: Entity,
    install: &daolib_sys::Index,
    tree: &crate::world::level::ClipTree,
    performer: &Performer,
    row: i32,
    seconds: f32,
    from: Vec3,
    orientation: paragon_core::math::Vec3,
    placed: Option<paragon_core::game::sync::Placement>,
) {
    end_replaced_motion(commands, entity);
    let Some(gad) = row_file(install, tree, performer, row)
        .and_then(|(file, _)| crate::creature::root_motion::gad(install, &file))
        .filter(|g| g.has_gob_anim())
    else {
        return;
    };
    let end = paragon_core::game::sync::end_ms(placed.map_or(0.0, |p| p.percentage), (seconds * 1000.0) as i32);
    // The clip held is the row's (its +0xC), which a stop of the clip by name tests (`AnimBase::StopAnimation` 0x00A606B0).
    let motion = RootMotion::start(gad, from, orientation, 1.0, 1.0, 1.0)
        .of_row(row)
        .placed(
            placed.and_then(|p| p.position).glam(),
            placed.and_then(|p| p.facing),
            end,
        );
    debug!("object's clip row {row} has a gob track: root motion from {from:.2}, lerp end {end} ms");
    commands.entity(entity).insert(motion);
}

/// The length `PlayClipTimed` (0x007A4D50) times an effect's one-shot by: `AnimationStepLength` of its row (0x006957A0),
/// the clip and what its `TransitionTo`s lead on to up to the first loop (core's `animation_step_length`), the
/// placement's end time (`ApplyAnimationPlacement` 0x007A3370) and the step's duration. `lengths` are the chain's clip lengths
/// (`paragon_core::game::performing::death_chain_lengths`).
pub(in crate::scripting) fn clip_step_seconds(
    install: &daolib_sys::Index,
    data: &InstallData,
    tree: &crate::world::level::ClipTree,
    performer: &Performer,
    world: &paragon_core::world::World,
    object: u32,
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
            loops: &|r| paragon_core::game::performing::row_type_loops(data, r),
            transition_to: &|r| paragon_core::game::performing::row_transition(data, r),
            event_ms: &event_ms,
            killer: paragon_core::game::effects::death::killer_rows(world, object),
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
fn ability_impacts(install: &daolib_sys::Index, tree: &crate::world::level::ClipTree, row: i32) -> Vec<(f32, String)> {
    install
        .anim_clip(tree.appearance, tree.gender, row)
        .map_or_else(Vec::new, |file| ability_impacts_of(install, &file))
}

/// A clip file's ability impacts (event 7), each its seconds and its string, in time order.
pub(in crate::scripting) fn ability_impacts_of(install: &daolib_sys::Index, file: &str) -> Vec<(f32, String)> {
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let mut impacts: Vec<(f32, String)> = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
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
        if paragon_core::game::combat::ability::animation_impact(world, Some(data), object, &text) {
            debug!(
                "{now:.2} s: object {object}'s effect clip (row {}) raises its ability impact",
                pose.row
            );
        }
    }
}

pub(in crate::scripting) use paragon_core::game::effects::animation::executing_effect;
use paragon_core::game::effects::animation::top_effect;
use paragon_core::game::effects::animation::{EFFECT_KNOCKDOWN, EFFECT_PARALYZE};

/// The fade into an effect's pose as it begins: a knockdown's fall at 3.0 (seen in play, Eluvian's animation.played:
/// 148 at blend 3.0), the rest at the commands' 2.5 (a stun's dazed loop was seen at -2.0, a fifth of its step: not done).
fn start_blend(kind: i32) -> Duration {
    if kind == EFFECT_KNOCKDOWN {
        TRANSITION_BLEND
    } else {
        BLEND
    }
}
use paragon_core::game::performing::PAUSE_ROW;

/// The effects' poses (lib-agent-2, cbt-kd, sub-action 51; the world says "look again" in `effect_poses`, the list `effects` is the one
/// truth). Each tick the creature shows the animation of its top-priority effect: a loop (stun, spell sleep: dazed) or a one-shot whose
/// TransitionTo follows (a knockdown: talent_chargereaction 148, 1.37 s, then the loop 151 while the effect stands); paralysis shows no
/// clip, the animation paused where it is and resumed at removal. When the effect is gone the engine plays TransitionTo of the clip shown
/// (and once more if that is a loop), the pause where there is none: a knockdown 151 to the getup 152 (2.13 s), a stun or a slip to
/// the pause, crossfaded over a fifth of its length. While the pose lasts the creature's commands wait (their host state is dropped, so a
/// move or an attack begins again after it); the effects' rules are not touched. A creature whose trees lack the row shows nothing.
/// The exe's calls it follows: the release of the lent tree by `ApplyAnimationTree` kind 2 (0x006B93B1), whose replay plays at
/// blend -2.0 (0x006B5C70); a one-shot's timing by `AnimationStepLength` (0x007A4D5F) in `PlayClipTimed`, which the effect's
/// sub-action reaches from `PlayEffectOneShotPlaced` (0x007A72E8).
pub(in crate::scripting) fn effect_poses(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &mut crate::world::level::Walker,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
        &Transform,
    )>,
    mut trace_lines: ResMut<ScriptTrace>,
    bodies: Query<(&ScriptObject, &crate::world::level::ClipTree), With<Performer>>,
    mut figures: Query<(&crate::creature::figure::FigureOf, &mut crate::creature::lookat::LookAt)>,
) {
    use paragon_core::world::game::Data;
    let now = creature_clock(&world);
    let data = InstallData::new(&install.0, None);
    // Taken whole: a holder with no figure has nothing to show, and its part is dropped.
    let removed = std::mem::take(&mut world.0.sync_effects_removed);
    let asked: std::collections::HashSet<u32> = std::mem::take(&mut world.0.effect_poses)
        .into_iter()
        .map(|(o, ..)| o)
        .collect();
    let looping = |row: i32| paragon_core::game::performing::row_type_loops(&data, row);
    let transition = |row: i32| paragon_core::game::performing::row_transition(&data, row);
    let mut bodied = std::collections::HashSet::new();
    for (entity, object, mut performer, mut player, mut transitions, mut walker, graph, rest, tree, at) in
        &mut creatures
    {
        bodied.insert(object.0);
        // What its sync effects' removals left to do (`SEffectsHolder_OnSyncEffectRemoved` 0x006B9330, core's
        // `s_effects_holder_on_sync_effect_removed`), whatever the pose is doing, in order: the lent tree taken off
        // (`ApplyAnimationTree` kind 2 at 0x006B93BF), a clip playing from it played again, its row if it loops, else the
        // pause (kind 2's tail, 0x006B5C3F to 0x006B5C77), and the look-at's part clips begun again (0x006B5CD8); then the
        // pause (`Play(1, 1.0, -2.0, 1)` at 0x006B944C). Each play is core's `animation::play::play` at speed 1.0 and the
        // blend code -2.0, a fade over a fifth of the clip's length.
        for done in removed.iter().filter(|r| r.holder == object.0) {
            let mut again = Vec::new();
            if let Some(name) = &done.tree {
                if performer.borrowed.as_deref() == Some(name.as_str()) {
                    let playing = transitions.row();
                    let from_lent = performer.borrowed_clips.contains_key(&playing);
                    performer.borrowed = None;
                    performer.borrowed_clips.clear();
                    if let Some(row) =
                        paragon_core::game::performing::lent_tree_replay(Some(playing), from_lent, looping)
                    {
                        // The replay's fourth argument (`PUSH 0x1` at 0x006B5C4F) lets go of the pair (0x006AA820).
                        paragon_core::animation::sync_align::after_play(&mut world.0, object.0, row, true);
                        again.push(row);
                    }
                }
                if paragon_core::animation::trees::apply_animation_tree_restarts_look_at(name) {
                    for (of, mut look) in &mut figures {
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
                let Some((node, length)) = load_row(
                    &install.0,
                    &mut graphs,
                    &mut clip_assets,
                    graph,
                    rest,
                    tree,
                    &mut performer,
                    row,
                ) else {
                    continue;
                };
                // Slot 0xB0 (0x006B5C70, 0x006B944C) is `CCObject::Play` (0x0069B3D0) beneath `CCCreature::Play`: the fade from
                // the blend code, the pause's speed moved, the look-at resumed.
                let step_ms = (length * paragon_core::ai::ai_slice::MS_PER_SECOND) as i32;
                let Some(played) = paragon_core::animation::play::play(
                    &mut world.0,
                    &data,
                    object.0,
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
                let play = transitions.play(&mut player, row, node, fade);
                if looping(row) {
                    play.repeat();
                }
                if let Some(active) = player.animation_mut(node) {
                    active.set_speed(played.speed);
                }
            }
        }
        // The update's own 32 for a standing effect and the death's hold are the creature's update's
        // (`paragon_core::game::effects::animation::pending_effect`, in the world pass), and a 32 in front is begun by its step
        // ([`begin_effect_command`]).
        let executing = executing_effect(&world.0, object.0);
        if performer.pose.is_none() && !asked.contains(&object.0) && !executing {
            continue;
        }
        if world.0.creature_dead(object.0) {
            if performer.pose.take().is_some_and(|p| p.kind == EFFECT_PARALYZE) {
                player.resume_all();
                paragon_core::world::creature::setters::set_animation_paused(&mut world.0, object.0, false); // 0x0069F590
            }
            continue;
        }
        // The pose is the 32's sub-action: with no 32 under way (an effect over a static command of another kind, or the
        // 32 ended under it: SetActive(FALSE)'s ClearAllCommands(1, 1)) nothing shows the effect. The 32's end
        // (`Commands::ExecuteEffectEnd` 0x00747250, core's `command_completed`) resumes a paralysed creature's animation, the
        // creature's part of it in core; the clips here. The update queues a new 32 while the effect stands, whose first tick
        // takes the effect as new and shows it again.
        if !executing {
            if performer.pose.take().is_some_and(|p| p.kind == EFFECT_PARALYZE) {
                player.resume_all();
            }
            continue;
        }
        // The clip shown so far raises the ability impacts it has passed (event 7 -> 0x006AF430), before a step's end
        // hands over to the next clip.
        if let Some(pose) = performer.pose.as_mut() {
            raise_pose_impacts(&mut world.0, &data, object.0, pose, now);
        }
        // The effect command's top effect, as `CSSubActionHandler::ExecuteEffect` (0x007AAC10) fills its cast record
        // from it.
        let top = top_effect(&world.0, object.0); // CALL FillCastRecordFromEffect at 0x007AB171
        let shown = performer.pose.as_ref().map(|p| (p.kind, p.row, p.step_end, p.ending));
        match (top, shown) {
            // The same effect still tops: a one-shot's step ends and its TransitionTo takes over.
            (Some((kind, ..)), Some((shown, row, Some(end), None))) if kind == shown && now >= end => {
                let next = transition(row);
                let made = if next == 0 {
                    None
                } else {
                    load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        tree,
                        &mut performer,
                        next,
                    )
                };
                if let Some((node, length)) = made {
                    let repeat = looping(next);
                    let play = transitions.play(&mut player, next, node, TRANSITION_BLEND);
                    if repeat {
                        play.repeat();
                    }
                    start_motion(
                        &mut commands,
                        entity,
                        &install.0,
                        tree,
                        &performer,
                        next,
                        length,
                        at.translation,
                        walker.orientation,
                        None,
                    );
                    performer.pose = Some(Pose {
                        kind: shown,
                        row: next,
                        step_end: (!repeat).then_some(now + length),
                        ending: None,
                        clip: pose_clip(&install.0, tree, next, length, repeat, now),
                    });
                } else if let Some(p) = performer.pose.as_mut() {
                    p.step_end = None;
                }
            }
            (Some((kind, ..)), Some((shown, _, _, None))) if kind == shown => {}
            // An effect tops that is not shown: its start.
            (Some((kind, animation, ability, partner, creator)), shown) => {
                // The row sub-action 51 starts with: through SkipToStateLoop from the row shown now where the effect's flag 0
                // is 0 (0x007AACFD).
                let animation = paragon_core::game::effects::animation::effect_start_row(
                    &world.0,
                    object.0,
                    &data,
                    transitions.row(),
                )
                .unwrap_or(animation);
                if shown.is_some_and(|p| p.0 == EFFECT_PARALYZE) {
                    player.resume_all();
                    paragon_core::world::creature::setters::set_animation_paused(&mut world.0, object.0, false); // 0x0069F590
                }
                // The cast record (#262). Every command's end resets it (`Commands::EndShared` 0x00746900, `World::
                // end_shared_creature`), the command under way's that the 32 clears among them, so a pose begun from none
                // finds it reset; a pose that replaces another is the same 32 going on, the counter kept. Then sub-action
                // 51 fills it from the effect shown (`CCCreature::FillCastRecordFromEffect` 0x006A3B90 at 0x007AB171; not
                // for the native paralysis, whose branch shows no clip).
                if kind != EFFECT_PARALYZE {
                    paragon_core::game::combat::ability::effect_shown(&mut world.0, object.0, ability, partner);
                }
                performer.pose = None;
                // The effect's creator, another creature, lends its override tree: sub-action 51 (`ExecuteEffect` 0x007AAC10, a
                // creature other than the holder, once per effect: the effect's flag 1) and `CCCreature::vfunction29` 0x006B9170
                // answer the name with `GetSyncTreeName` (0x006A51C0: the appearance record's OverrideTree 0xD56E6E09 at +0x60 of
                // the cache entry `AppearanceCache::AppearanceEntry` 0x007483E0) and `ApplyAnimationTree` (0x006B5B30) kind 1 loads
                // it into this creature's trees at position 0. Only a tree lent by the apply whose flag 1 no sub-action took is
                // released by the effect's removal (`SEffectsHolder_OnSyncEffectRemoved` 0x006B9330, above); one the sub-action
                // took stays lent until another pose lends another.
                let lent = (creator != object.0)
                    .then(|| {
                        bodies.iter().find(|(o, _)| o.0 == creator).and_then(|(_, t)| {
                            data.m2da_string(TABLE_APPEARANCE_ROWS, "OverrideTree", t.appearance, "")
                        })
                    })
                    .flatten()
                    .filter(|name| !name.is_empty());
                if performer.borrowed != lent {
                    performer.borrowed_clips.clear();
                    performer.borrowed = lent;
                }
                // What the sub-action takes of the apply's flags (0x007AB169, 0x007AB252, 0x007AB2C7), so the removal gives
                // back only the rest; not the paralysis's branch, which reaches none of them.
                if kind != EFFECT_PARALYZE {
                    paragon_core::game::effects::animation::execute_effect_takes_sync_flags(
                        &mut world.0,
                        object.0,
                        kind,
                        looping(animation),
                    );
                }
                // The commands wait and begin again after the pose.
                let p = &mut *performer;
                p.carrying.attack = None;
                p.carrying.until = None;
                p.carrying.moving = false;
                p.carrying.animation = None;
                p.carrying.start_at = None;
                p.carrying.searching = None;
                walker.stop_movement(true);
                walker.stop_pending = false;
                walker.speed = 0.0;
                walker.running = false;
                walker.turning = None;
                if kind == EFFECT_PARALYZE {
                    player.pause_all();
                    // SetAnimationPaused also disables the look-at (`LookAt::Disable` 0x006C9E60 from 0x0069F590): its mode goes
                    // to returning, and the creature's look-at byte (+0x76C, SetLookAtEnabled's) is left as it was.
                    paragon_core::world::creature::setters::set_animation_paused(&mut world.0, object.0, true);
                    performer.pose = Some(Pose {
                        kind,
                        row: 0,
                        step_end: None,
                        ending: None,
                        clip: PoseClip::default(),
                    });
                } else if let Some((node, length)) = load_row(
                    &install.0,
                    &mut graphs,
                    &mut clip_assets,
                    graph,
                    rest,
                    tree,
                    &mut performer,
                    animation,
                ) {
                    let repeat = looping(animation);
                    let lengths = paragon_core::game::performing::death_chain_lengths(&data, animation, |r| {
                        // 0x007A4D5F
                        load_row(
                            &install.0,
                            &mut graphs,
                            &mut clip_assets,
                            graph,
                            rest,
                            tree,
                            &mut performer,
                            r,
                        )
                        .map(|c| c.1)
                    });
                    let step_seconds = clip_step_seconds(
                        // 0x007A72E8
                        &install.0, &data, tree, &performer, &world.0, object.0, animation, &lengths,
                    );
                    // A one-shot's holder is placed by its partner as the clip begins (sub-action 51's 0x007A7290, its
                    // effect's int 3 and flag 0 both 0; DAOLib dev/ANIMATION.md, "Sync abilities"): its partner's facing is the root
                    // motion's target yaw (0x00695750), and its place is the root-motion
                    // object's target (0x00695720: AnimBase+0x80, +0x50, with its flag +0x68), which the update 0x00A65ED0
                    // (from CCCreature 0x006A3150) lerps to over `ApplyAnimationPlacement`'s end time for a clip holding
                    // a gob track (field 4008, 0x00A38F20): the knockdown's fall has one, so the victim is pushed
                    // (a Glyph of Repulsion's 3 m, the clip's 2.65 m more) through the movement controller, as a creature
                    // is moved, where a wall stops it (#402; #298's "no knockdown clip has one" missed the entry clip).
                    // Shown as sub-action 51 shows it: a sync effect binds its holder to its partner (0x007AB181-0x007AB186), and the
                    // placement's record side (0x007A6DA0) is made.
                    paragon_core::game::sync::sync_effect_shown(&mut world.0, &data, object.0, kind);
                    if !repeat {
                        paragon_core::game::sync::sync_effect_record(&mut world.0, &data, object.0, kind);
                    }
                    // `PlayEffectOneShotPlaced` (0x007A7290), the play of a one-shot whose int 3 is clear.
                    let placed_play = if repeat {
                        None
                    } else {
                        world
                            .0
                            .get(object.0)
                            .and_then(|o| o.effects.valid().find(|e| e.kind == kind))
                            .and_then(|e| {
                                paragon_core::game::sync::play_effect_one_shot_placed(&world.0, &data, object.0, e)
                            })
                    };
                    let placed = placed_play.and_then(|p| p.placement);
                    // A clip played placed (`PlayClipTimed` 0x007A4D50, at 0x007A4D83) is played at blend 3.0 when its record's share
                    // is 0.01 or more and at -1.0, no fade in, below it (a grab's 0.001): the share decides, not the effect's kind,
                    // nor whether the record placed its holder.
                    let blend = match placed_play {
                        Some(p) if p.fades => TRANSITION_BLEND,
                        Some(_) => Duration::ZERO,
                        None => start_blend(kind),
                    };
                    let play = transitions.play(&mut player, animation, node, blend);
                    if repeat {
                        play.repeat();
                    }
                    // The partner's facing is not turned to at once: `SetRootMotionTargetYaw` (0x00695750, called from the
                    // sub-action 0x007A7290) only stores it as the root motion's target yaw with its ease flag (AnimBase
                    // +0xE0 and +0xE9, at 0x00695763); it does not call `MovementController::SetDesiredFacing` (0x00A638B0),
                    // as the note here had it. `RootMotion::Update` (0x00A65ED0) eases the creature's yaw to it over
                    // the clip's end time. That is `start_motion`'s `placed` below (the lerp's yaw), which runs for a clip
                    // holding a gob track, as the update does; a clip without one never turns the creature.
                    // The apply's clear of the root motion's flags (0x006B9229..0x006B9237) came before this play
                    // (0x006B9251): one not yet carried out is not to reach the new placement.
                    world.0.root_motion_replaced(object.0);
                    start_motion(
                        &mut commands,
                        entity,
                        &install.0,
                        tree,
                        &performer,
                        animation,
                        step_seconds,
                        at.translation,
                        walker.orientation,
                        placed,
                    );
                    performer.pose = Some(Pose {
                        kind,
                        row: animation,
                        step_end: (!repeat).then_some(now + length),
                        ending: None,
                        clip: pose_clip(&install.0, tree, animation, length, repeat, now),
                    });
                    debug!(
                        "{now:.2} s: object {} shows effect {kind}: row {animation} ({length:.2} s)",
                        object.0
                    );
                }
            }
            // The effect is gone while a one-shot's step plays: the step plays out first (sub-action 51 plays the knockdown's
            // fall, 148, for its whole 1,367 ms however short the script's RandomFloat made the effect; DAOLib 9d2d229,
            // ANIMATION.md "The knockdown's own duration is the script's"), the creature held meanwhile.
            (None, Some((kind, _, Some(end), None))) if kind != EFFECT_PARALYZE && now < end => {}
            // The effect is gone: the paralysis resumes; a clip's TransitionTo, once more past a loop, plays out.
            (None, Some((kind, row, _, None))) => {
                if kind == EFFECT_PARALYZE {
                    // Slot 0x4C(0), the animation resumed (0x007AB62D); the 32 ends on the next tick (`end_execute_effect`).
                    player.resume_all();
                    paragon_core::world::creature::setters::set_animation_paused(&mut world.0, object.0, false); // 0x0069F590
                    performer.pose = None;
                    continue;
                }
                let end = paragon_core::game::effects::animation::pose_end_row(&data, row);
                let made = if looping(end) {
                    None
                } else {
                    load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        tree,
                        &mut performer,
                        end,
                    )
                };
                if let Some((node, length)) = made {
                    // The end clip is played once (`PlayClipOnce` 0x007A5E80 at 0x007AB77B: no partner, on the ground
                    // under the holder), faded in by its record's share and timed by its step length (`PlayClipTimed`
                    // 0x007A4D50: `AnimationStepLength` 0x006957A0 at 0x007A4D5F).
                    let once = paragon_core::game::sync::play_clip_once(
                        &world.0,
                        &data,
                        object.0,
                        paragon_core::scripting::value::OBJECT_INVALID,
                        false,
                        true,
                    );
                    let lengths = paragon_core::game::performing::death_chain_lengths(&data, end, |r| {
                        load_row(
                            &install.0,
                            &mut graphs,
                            &mut clip_assets,
                            graph,
                            rest,
                            tree,
                            &mut performer,
                            r,
                        )
                        .map(|c| c.1)
                    });
                    let step_seconds =
                        clip_step_seconds(&install.0, &data, tree, &performer, &world.0, object.0, end, &lengths);
                    let blend = if once.fades { TRANSITION_BLEND } else { Duration::ZERO };
                    transitions.play(&mut player, end, node, blend);
                    start_motion(
                        &mut commands,
                        entity,
                        &install.0,
                        tree,
                        &performer,
                        end,
                        step_seconds,
                        at.translation,
                        walker.orientation,
                        once.placement,
                    );
                    performer.pose = Some(Pose {
                        kind,
                        row: end,
                        step_end: None,
                        ending: Some(now + step_seconds),
                        clip: pose_clip(&install.0, tree, end, length, false, now),
                    });
                    debug!("{now:.2} s: object {} gets up: row {end} ({length:.2} s)", object.0);
                } else {
                    // A loop's end: a crossfade over 20% of the pause clip's length (blend -2.0, `0x00694FE0`).
                    let fade = performer
                        .clips
                        .get(&PAUSE_ROW)
                        .map_or(BLEND, |&(_, length)| Duration::from_secs_f32((length * 0.2).max(0.05)));
                    let pause = performer.pause;
                    transitions.play(&mut player, PAUSE_ROW, pause, fade).repeat();
                    performer.pose = None;
                }
            }
            (None, Some((_, _, _, Some(done)))) => {
                if now >= done {
                    let pause = performer.pause;
                    transitions
                        .play(&mut player, PAUSE_ROW, pause, TRANSITION_BLEND)
                        .repeat();
                    performer.pose = None;
                }
            }
            (None, None) => {}
        }
        // A clip begun this tick raises its impacts at 0 s at once (Werewolf A's Overwhelm has one at 0.00 s).
        if let Some(pose) = performer.pose.as_mut() {
            raise_pose_impacts(&mut world.0, &data, object.0, pose, now);
        }
        // Sub-action 51 answers 1 with no effect left to show and its end clip played (0x007AB5D8-0x007AB7F0: no type
        // shown, or 0x007A5E80's step out, or a loop's end crossfaded at once); the command, with no sub-action left, ends
        // in success at the next step (StepCommands' head, `end_finished_command`).
        let shows = shows_an_effect(&world.0, object.0); // 0x007AACB7
        if performer.pose.is_none() && !shows {
            end_execute_effect(&mut world.0, object.0, now, &mut trace_lines);
        }
    }
    // A creature with no body to pose shows nothing: its 32 ends once no effect is left to show. An object that is no
    // creature begins its 32 in its own update, which is not the creatures' pass (every object kind's slot 87 runs
    // `StepCommands`: `World::take_finished`).
    let bodiless: Vec<u32> = world
        .0
        .ids()
        .into_iter()
        .filter(|&o| !bodied.contains(&o) && !world.0.creature_dead(o))
        .collect();
    for o in bodiless {
        let creature = world
            .0
            .get(o)
            .is_some_and(|x| x.kind == paragon_core::world::state::object::ObjectType::Creature);
        if !creature && paragon_core::game::effects::animation::begin_execute_effect(&mut world.0, o) {
            trace_lines.push(format!("{now:.2} s: object {o} begins command 32"));
        }
        let shows = shows_an_effect(&world.0, o); // 0x007AACB7
        if executing_effect(&world.0, o) && !shows {
            end_execute_effect(&mut world.0, o, now, &mut trace_lines);
        }
    }
}

use paragon_core::game::effects::animation::shows_an_effect;

/// The step's start of a 32 for the creature whose turn it is (`CCObject::StepCommands` 0x0073D320 beginning the next
/// command), where `carry_out` has not begun it.
pub(in crate::scripting) fn begin_effect_command(
    mut world: ResMut<ScriptWorld>,
    pass: Res<crate::scripting::world_pass::PassCreature>,
    mut trace_lines: ResMut<ScriptTrace>,
) {
    if paragon_core::game::effects::animation::begin_execute_effect(&mut world.0, pass.id) {
        let now = creature_clock(&world);
        trace_lines.push(format!("{now:.2} s: object {} begins command 32", pass.id));
    }
}

/// The 32 under way has its sub-action 51 done (it answers 1): the command ends in success at the creature's next step
/// (`paragon_core::game::effects::animation::end_execute_effect`; `Commands::ExecuteEffectEnd` 0x00747250).
fn end_execute_effect(world: &mut paragon_core::world::World, object: u32, now: f32, trace: &mut ScriptTrace) {
    if paragon_core::game::effects::animation::end_execute_effect(world, object) {
        trace.push(format!("{now:.2} s: object {object} finishes command 32"));
    }
}

#[cfg(test)]
mod execute_effect_tests {
    use super::*;

    #[test]
    fn a_play_replaces_the_root_motion_of_the_clip_it_replaces() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let gad = crate::creature::root_motion::gad(&install, "mh_m.mov_wf_p_lfoot.ani").expect("a stop's gad");
        let mut world = bevy::ecs::world::World::new();
        let entity = world
            .spawn(RootMotion::start(
                gad,
                Vec3::ZERO,
                paragon_core::math::Vec3::Y,
                1.0,
                1.0,
                1.0,
            ))
            .id();
        let mut commands = world.commands();
        end_replaced_motion(&mut commands, entity);
        world.flush();
        assert!(world.get::<RootMotion>(entity).is_none());
    }
}
