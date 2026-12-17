//! The clip impacts of sub-action 51's way out.

use super::super::{Pose, PoseAccess, clips::pose_clip};
use bevy::prelude::*;
use paragon_core::game::effects::animation::TYPE_PARALYZE;

pub(super) fn follow_exit(
    access: &mut PoseAccess,
    install: &paragon_assets::Index,
    entity: Entity,
    now: f32,
    kind: i32,
    row: i32,
) {
    let mut p = access.p1();
    let Ok((_, _, mut performer, mut player, .., tree, _)) = p.creatures.get_mut(entity) else {
        return;
    };
    if kind == TYPE_PARALYZE {
        player.resume_all();
    }
    performer.pose = Some(Pose {
        kind,
        row,
        ending: true,
        clip: pose_clip(install, *tree, &performer, row, 0.0, false, now),
    });
}
