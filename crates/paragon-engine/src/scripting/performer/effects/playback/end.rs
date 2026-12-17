//! Ending a pose, including one-shots that play out and the return to idle.

use super::super::{Pose, PoseAccess, clips::pose_clip};
use crate::scripting::performer::Performer;
use crate::scripting::rules;
use bevy::prelude::*;
use paragon_core::game::effects::animation::{TYPE_PARALYZE, play_effect_exit};

/// Sub-action 51's tick once the effect it showed is gone (`ExecuteEffect` 0x007AAC10,
/// Game/CSSubActionHandler.cpp:4111-4152): a paralysis's animation resumed first (`SetAnimationPaused(false)`, slot
/// 0x4C(0) at 0x007AB62D); the way out played by core ([`play_effect_exit`]), whose step the pose waits for (the
/// sub-action answers 1 once it is out, `PlayClipOnce` 0x007A5E80), none for a loop.
pub(super) fn end_pose(
    access: &mut PoseAccess,
    commands: &mut Commands,
    entity: Entity,
    object: u32,
    holder: Entity,
    now: f32,
    kind: i32,
) -> Option<()> {
    let paralysis = kind == TYPE_PARALYZE;
    if paralysis {
        let mut p = access.p1();
        let Ok((_, _, _, mut player, ..)) = p.creatures.get_mut(entity) else {
            return None;
        };
        player.resume_all();
        access.p3().set_paused(commands, holder, false); // 0x0069F590
    }
    commands.queue(move |world: &mut World| {
        let (row, step) = rules::with_tables(world, |game| {
            play_effect_exit(game.world, game.tables, object, paralysis)
        });
        let clip = step.and_then(|_| {
            let install = crate::world::level::Install::of(world)?;
            let tree = world.get::<crate::world::level::ClipTree>(entity)?;
            Some(pose_clip(
                &install,
                *tree,
                world.get::<Performer>(entity)?,
                row,
                0.0,
                false,
                now,
            ))
        });
        let Some(mut performer) = world.get_mut::<Performer>(entity) else {
            return;
        };
        performer.pose = step.zip(clip).map(|(ms, clip)| Pose {
            kind,
            row,
            step_end: None,
            ending: Some(now + paragon_core::ai::movement::ms_seconds(ms)),
            clip,
        });
        debug!("{now:.2} s: object {object}'s effect ends: row {row} ({step:?} ms)");
    });
    Some(())
}
