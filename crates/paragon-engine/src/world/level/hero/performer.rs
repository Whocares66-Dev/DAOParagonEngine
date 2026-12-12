use crate::creature::clipset::ClipSet;
use crate::scripting::performer::{Performer, Stance};
use crate::world::level::creature_spawn::ClipTree;
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::animation::{playing::PlayingRows, trees::TreeSet};
use std::sync::Arc;

pub(super) fn attach(
    install: &Arc<Index>,
    commands: &mut Commands,
    walker: Entity,
    performer: Performer,
    kept_performer: Option<Mut<Performer>>,
    base: TreeSet,
    ctree: ClipTree,
    pause: AnimationNodeIndex,
) -> (bool, Option<Stance>) {
    let mut transitions = ClipSet::of_install(install);
    // A figure drawn again keeps what the creature is doing; only its figure's clips are new.
    if let Some(mut kept) = kept_performer {
        let shape_changed = kept.refigure(performer, |set, row| {
            crate::scripting::performer::clips::tree_file(install, ctree, set, row)
        });
        let stance = kept.in_combat().then_some(kept.fighting).flatten();
        if let Some(to) = stance {
            kept.pause = to.pause;
            if kept.walk.is_some() {
                kept.walk = to.walk;
                kept.run = to.run;
            }
        }
        let pause = stance.map_or(pause, |to| to.pause);
        // The new figure's player starts in its pause: the kept Performer is not new, so nothing else would
        // start a clip on it, and the figure stood in its rest pose until the next command's clip.
        let mut player = AnimationPlayer::default();
        // The new figure's body begins its rows (`AnimBase::AnimBase` 0x00A60B50), with the trees the kept
        // performer's clips are found in (the set it had, or the new figure's), which the set brings to the
        // hero's object.
        let mut rows = PlayingRows::default();
        *rows.trees_mut() = kept.clips.trees().clone();
        transitions
            .play(
                &mut rows,
                &mut player,
                crate::creature::clipset::PAUSE_ROW,
                pause,
                std::time::Duration::ZERO,
            )
            .repeat();
        commands.entity(walker).insert((player, transitions, rows));
        (shape_changed, stance)
    } else {
        // The body's first rows with the trees its model was built with (`BuildModel` 0x006BDC70).
        let mut rows = PlayingRows::default();
        *rows.trees_mut() = base;
        commands.entity(walker).insert((performer, transitions, rows));
        (false, None)
    }
}
