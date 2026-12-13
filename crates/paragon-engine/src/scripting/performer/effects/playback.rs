//! Per-frame effect pose playback in drawing order.

mod end;
mod start;

use super::{
    Pose, PoseAccess, PoseDrawings,
    clips::{passed_impacts, pose_clip},
    commands::effect_command_queued,
    start_motion,
    sync::release_pose,
};
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::{TRANSITION_BLEND, clips::load_row};
use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use paragon_core::game::effects::animation::{TYPE_PARALYZE, effect_command_running, top_pose};
use paragon_core::game::effects::sync_pair::Released;
use paragon_core::game::performing::PAUSE_ROW;
use paragon_core::world::state::object::ObjectType;
use paragon_core::world::state::object_table::Objects;
use paragon_core::world::state::timer::WorldClock;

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
    If((mut cursor, removed)): If<(Local<MessageCursor<Released>>, Res<Messages<Released>>)>,
    mut commands: Commands,
    mut drawings: Local<PoseDrawings>,
    If(mut access): If<PoseAccess>,
) {
    let (Some(install), Some(clock), Some(table)) = (install, clock, table) else {
        return;
    };
    let install = &install.0;
    let now = clock.now as f32;
    // A removal for a holder with no drawing is discarded once read.
    let first_unread = cursor.clone();
    let has_releases = !first_unread.is_empty(&removed);
    cursor.clear(&removed);
    let world_runs = paragon_core::world::World::from_ecs(access.p0()).world_runs();
    if !world_runs && !has_releases {
        return;
    }
    let data = InstallData::new(install, None);
    let transition = |row: i32| paragon_core::game::performing::row_transition(&data, row);
    let PoseDrawings {
        creatures,
        bodied,
        unbodied,
        impacts,
        lengths,
    } = &mut *drawings;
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
    'creatures: for &(entity, object) in &*creatures {
        let Some(holder) = table.entity(object) else { continue };
        if has_releases
            && release_pose(
                &mut access,
                &mut commands,
                &table,
                install,
                &data,
                entity,
                object,
                holder,
                first_unread.clone().read(&removed),
            )
            .is_none()
        {
            continue;
        }
        if !world_runs {
            continue;
        }
        // The update's own 32 for a standing effect and the death's hold are the creature's update's
        // (`paragon_core::game::effects::animation::pending_effect`, in the world pass), and a 32 in front is begun by
        // its step ([`begin_effect_command`]).
        let executing = access
            .p3()
            .orders
            .get(holder)
            .is_ok_and(|(_, _, orders)| effect_command_running(orders));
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
        let dead = paragon_core::world::World::from_ecs(access.p0()).creature_dead(object);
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
        let impact_row = performer.pose.as_mut().map(|pose| {
            passed_impacts(&mut pose.clip, now, impacts);
            pose.row
        });
        if let Some(row) = impact_row.filter(|_| !impacts.is_empty()) {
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
                    let repeat = paragon_core::animation::body_animation_loops(&data, Some(recorded.trees()), next);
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
                        clip: pose_clip(install, *tree, &performer, next, length, repeat, now),
                    });
                } else if let Some(p) = performer.pose.as_mut() {
                    p.step_end = None;
                }
            }
            (Some((kind, ..)), Some((shown, _, _, None))) if kind == shown => {}
            // An effect tops that is not shown: its start.
            (Some(top), shown) => {
                let replacing_paralysis = shown.is_some_and(|p| p.0 == TYPE_PARALYZE);
                if start::start_pose(
                    &mut access,
                    &mut commands,
                    install,
                    &data,
                    entity,
                    object,
                    holder,
                    now,
                    playing_row,
                    replacing_paralysis,
                    top,
                    lengths,
                )
                .is_none()
                {
                    continue;
                }
            }
            // The effect is gone while a one-shot's step plays: the step plays out first (sub-action 51 plays the
            // knockdown's fall, 148, for its whole 1,367 ms however short the script's RandomFloat made the effect;
            // DAOLib 9d2d229, ANIMATION.md "The knockdown's own duration is the script's"), the creature held
            // meanwhile.
            (None, Some((kind, _, Some(end), None))) if kind != TYPE_PARALYZE && now < end => {}
            // The effect is gone: the paralysis resumes; a clip's TransitionTo, once more past a loop, plays out.
            (None, Some((kind, row, _, None))) => {
                if end::end_pose(
                    &mut access,
                    &mut commands,
                    install,
                    &data,
                    entity,
                    object,
                    holder,
                    now,
                    kind,
                    row,
                    lengths,
                )
                .is_none()
                {
                    continue;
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
        let impact_row = performer.pose.as_mut().map(|pose| {
            passed_impacts(&mut pose.clip, now, impacts);
            pose.row
        });
        let posed = performer.pose.is_some();
        if let Some(row) = impact_row.filter(|_| !impacts.is_empty()) {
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
    if !world_runs {
        return;
    }
    // A creature with no body shows nothing. Other object kinds begin their 32 in their own update.
    // Query only entities holding `Orders` directly instead of scanning every entry in `Objects`.
    unbodied.clear();
    {
        let rules = access.p3();
        for (holder, obj, orders) in &rules.orders {
            if orders.current.is_none() && orders.commands.is_empty() {
                continue;
            }
            if bodied.contains(&obj.id) {
                continue;
            }
            let queued = obj.kind != ObjectType::Creature && effect_command_queued(orders);
            let running = effect_command_running(orders);
            if queued || running {
                unbodied.push((obj.id, holder, queued));
            }
        }
    }
    if unbodied.len() > 1 {
        unbodied.sort_unstable_by_key(|&(object, _, _)| object);
    }
    for &(object, holder, queued) in &*unbodied {
        if paragon_core::world::World::from_ecs(access.p0()).creature_dead(object) {
            continue;
        }
        let mut rules = access.p3();
        if queued
            && let Ok((_, _, mut orders)) = rules.orders.get_mut(holder)
            && effect_command_queued(&orders)
        {
            orders.current = orders.commands.pop_front();
            orders.sub_actions = paragon_core::game::carry_out::SubActionList::default();
            if let Some(trace) = rules.trace.as_deref_mut() {
                trace.push_with(|| format!("{now:.2} s: object {object} begins command 32"));
            }
        }
        if !rules.shows_effect(holder) {
            rules.end_effect(holder, object, now);
        }
    }
}
