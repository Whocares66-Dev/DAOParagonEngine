//! Per-frame effect pose playback in drawing order.

mod end;
mod start;

use super::{
    Pose, PoseAccess, PoseDrawings,
    clips::{passed_impacts, pose_clip},
    sync::release_pose,
};
use crate::scripting::install_data::InstallData;
use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use paragon_core::game::effects::animation::{TYPE_PARALYZE, top_pose};
use paragon_core::game::effects::sync_pair::Released;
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
    let PoseDrawings { creatures, impacts } = &mut *drawings;
    creatures.clear();
    {
        let p = access.p1();
        for (entity, draws, ..) in &p.creatures {
            if let Some(object) = draws.id_in(&p.ids) {
                creatures.push((entity, object));
            }
        }
    }
    'creatures: for &(entity, object) in &*creatures {
        let Some(holder) = table.entity(object) else { continue };
        if has_releases
            && release_pose(
                &mut access,
                &mut commands,
                &data,
                entity,
                object,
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
        let (executing, current, exiting) = {
            let rules = access.p3();
            let orders = rules.orders.get(holder).ok().filter(|orders| {
                orders
                    .current
                    .as_ref()
                    .is_some_and(|cmd| cmd.kind == paragon_core::game::commands::EXECUTE_EFFECT)
            });
            let exiting = orders
                .and_then(|orders| orders.sub_actions.kept_effect())
                .and_then(|step| {
                    step.data
                        .is_flag_set(0)
                        .then(|| step.data.ints().first().copied().unwrap_or_default())
                });
            (
                orders.is_some_and(|o| !o.sub_actions.is_empty()),
                orders.is_some(),
                exiting,
            )
        };
        let posed = access
            .p1()
            .creatures
            .get(entity)
            .map(|(_, _, performer, ..)| performer)
            .is_ok_and(|p| p.pose.is_some());
        if !posed && !executing {
            continue;
        }
        let dead = paragon_core::world::World::from_ecs(access.p0()).creature_dead(object);
        // An exit can finish on this very tick. Deliver its last impacts before dropping the clip.
        if !dead && current && posed {
            raise_passed(&mut access, &table, &data, &clock, entity, holder, object, impacts);
        }
        // An ended 32 resumes the body here and the rules-side animation in command completion.
        // A creature that died during the pose must also release its rules-side pause here.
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
        // The effect command's top effect, as `CSSubActionHandler::ExecuteEffect` (0x007AAC10) fills its cast record
        // from it.
        // An instant clip can outrank an effect still on the list. The step clears flag 0 when it
        // takes up a new top. Until then, keep following the clip it played.
        let top = if exiting.is_some() {
            None
        } else {
            access
                .p3()
                .effects
                .get(holder)
                .ok()
                .and_then(|effects| top_pose(&effects.0))
        };
        let (shown, playing_row) = {
            let p = access.p1();
            let Ok(performer) = p.creatures.get(entity).map(|(_, _, performer, ..)| performer) else {
                continue;
            };
            let Some(playing) = p.rows.of(entity) else { continue };
            (
                performer.pose.as_ref().map(|p| (p.kind, p.row, p.ending)),
                playing.current(),
            )
        };
        match (top, shown) {
            // The same effect still tops and Done (0x00696C50, core's) handed its one-shot on to its next row: the pose
            // follows the row the body plays, for that clip's impacts.
            (Some((kind, ..)), Some((shown, row, false)))
                if kind == shown && kind != TYPE_PARALYZE && playing_row != row =>
            {
                let mut p = access.p1();
                let Ok((_, _, mut performer, .., tree, _)) = p.creatures.get_mut(entity) else {
                    continue 'creatures;
                };
                let Some(&(_, length)) = performer.clips.get(&playing_row) else {
                    continue 'creatures;
                };
                let repeat = p.rows.of(entity).is_some_and(|r| {
                    paragon_core::animation::body_animation_loops(&data, Some(r.trees()), playing_row)
                });
                let clip = pose_clip(install, *tree, &performer, playing_row, length, repeat, now);
                performer.pose = Some(Pose {
                    kind: shown,
                    row: playing_row,
                    ending: false,
                    clip,
                });
            }
            (Some((kind, ..)), Some((shown, _, false))) if kind == shown => {}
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
                    replacing_paralysis,
                    top,
                )
                .is_none()
                {
                    continue;
                }
            }
            // A timed way out can change rows on a later tick when the sync pair stops. Follow the
            // sub-action's play for clip impacts. Only the command runner advances or finishes that step.
            (None, shown) => {
                if let Some(kind) = exiting
                    && shown != Some((kind, playing_row, true))
                {
                    end::follow_exit(&mut access, install, entity, now, kind, playing_row);
                }
            }
        }
        // A clip begun this tick raises its impacts at 0 s at once (Werewolf A's Overwhelm has one at 0.00 s).
        raise_passed(&mut access, &table, &data, &clock, entity, holder, object, impacts);
    }
}

fn raise_passed(
    access: &mut PoseAccess,
    table: &Objects,
    data: &InstallData,
    clock: &WorldClock,
    entity: Entity,
    holder: Entity,
    object: u32,
    impacts: &mut Vec<Option<i32>>,
) {
    let now = clock.now as f32;
    let row = {
        let mut p = access.p1();
        let Ok((_, _, mut performer, ..)) = p.creatures.get_mut(entity) else {
            return;
        };
        let Some(pose) = performer.pose.as_mut() else { return };
        passed_impacts(&mut pose.clip, now, impacts);
        pose.row
    };
    if !impacts.is_empty() {
        access
            .p3()
            .raise_impacts(table, holder, object, data, clock.world_ms(), now, row, impacts);
    }
}
