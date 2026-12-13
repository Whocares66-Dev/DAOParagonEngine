//! Ending a pose, including one-shots that play out and the return to idle.

use super::super::{
    Pose, PoseAccess, clip_step_seconds,
    clips::{load_chain_lengths, pose_clip},
    start_motion,
};
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::{BLEND, TRANSITION_BLEND, clips::load_row};
use bevy::prelude::*;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::animation::trees::NO_TREES;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::effects::animation::{TYPE_PARALYZE, pose_exit_row};
use paragon_core::game::performing::PAUSE_ROW;
use paragon_core::game::sync::{PlacedPlay, Placement};
use paragon_core::world::game::Data;
use paragon_core::world::state::effects_holder::Effects;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object_table::Objects;
use std::collections::HashMap;
use std::time::Duration;

fn killer_rows_of(access: &mut PoseAccess, holder: Entity) -> Option<(i32, i32)> {
    const TYPE_DEATH: i32 = 7;
    let world = access.p0();
    let own = world.get::<CreatureData>(holder)?;
    let effects = world.get::<Effects>(holder)?;
    let objects = world.resource::<Objects>();
    let killer = effects
        .with_invalid()
        .iter()
        .find(|e| e.kind == TYPE_DEATH)
        .and_then(|e| objects.entity(e.creator))
        .and_then(|entity| world.get::<CreatureData>(entity));
    Some((
        paragon_core::animation::get_deathblow_attack_animation_id(own.combat.weapon_set()),
        killer.map_or(0, |k| {
            paragon_core::animation::get_killer_death_animation(k.combat.weapon_set())
        }),
    ))
}

fn end_clip_placement(access: &mut PoseAccess, data: &InstallData, holder: Entity) -> PlacedPlay {
    const DEFAULT_PERCENTAGE: f32 = 0.25;
    let placement = access.p0().get::<Place>(holder).map(|place| {
        let mut position = place.position;
        if let Some(z) = data.ground_height(position) {
            position.z = z;
        }
        Placement {
            position: Some(position),
            facing: None,
            percentage: DEFAULT_PERCENTAGE,
        }
    });
    PlacedPlay::from(placement)
}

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
    let end = {
        let (_, rows) = access.p2();
        let trees = rows
            .get(holder)
            .ok()
            .map(|rows| rows.map_or(&*NO_TREES, PlayingRows::trees));
        pose_exit_row(data, row, |end| {
            paragon_core::animation::body_animation_loops(data, trees, end)
        })
    };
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
        let (once, killer) = (end_clip_placement(access, data, holder), killer_rows_of(access, holder));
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
            clip: pose_clip(install, *tree, &performer, end, length, false, now),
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
