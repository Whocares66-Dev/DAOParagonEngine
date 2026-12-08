//! Ending a pose, including one-shots that play out and the return to idle.

use super::super::{
    Pose, PoseAccess, clip_step_seconds,
    clips::{load_chain_lengths, pose_clip},
    start_motion,
};
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::{BLEND, TRANSITION_BLEND, clips::load_row};
use crate::scripting::rules;
use bevy::prelude::*;
use paragon_core::game::effects::animation::{TYPE_PARALYZE, object_animation_loops, pose_exit_row};
use paragon_core::game::performing::PAUSE_ROW;
use std::collections::HashMap;
use std::time::Duration;

pub(super) fn end_pose(
    access: &mut PoseAccess,
    commands: &mut Commands,
    install: &paragon_assets::Index,
    data: &InstallData,
    entity: Entity,
    object: u32,
    holder: Entity,
    now: f32,
    kind: i32,
    row: i32,
    lengths: &mut HashMap<i32, i32>,
) -> Option<()> {
    if kind == TYPE_PARALYZE {
        // Slot 0x4C(0), the animation resumed (0x007AB62D); the 32 ends on the next tick
        // (`end_execute_effect`).
        let mut p = access.p1();
        let Ok((_, _, _, mut player, ..)) = p.creatures.get_mut(entity) else {
            return None;
        };
        player.resume_all();
        access.p3().set_paused(commands, holder, false); // 0x0069F590
        let mut p = access.p1();
        let Ok(mut performer) = p.creatures.get_mut(entity).map(|(_, _, performer, ..)| performer) else {
            return None;
        };
        performer.pose = None;
        return None;
    }
    let end = pose_exit_row(data, row, |end| {
        object_animation_loops(rules::rules(access.p0()), data, object, end)
    });
    let made = if access.p1().loops(data, entity, end) {
        None
    } else {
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
            end,
        )
    };
    if let Some((node, length)) = made {
        // The end clip is played once (`PlayClipOnce` 0x007A5E80 at 0x007AB77B: no partner, on the ground
        // under the holder), faded in by its record's share and timed by its step length (`PlayClipTimed`
        // 0x007A4D50: `AnimationStepLength` 0x006957A0 at 0x007A4D5F).
        let once = paragon_core::game::sync::play_clip_once(
            rules::rules(access.p0()),
            data,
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
            return None;
        };
        let mut recorded = p.rows.of_mut(entity)?;
        load_chain_lengths(lengths, data, end, |r| {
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
        let step_seconds = clip_step_seconds(install, data, *tree, recorded.trees(), &performer, killer, end, lengths);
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
            return None;
        };
        let mut recorded = p.rows.of_mut(entity)?;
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
    Some(())
}
