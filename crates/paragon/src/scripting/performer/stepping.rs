//! The animation stepped: the step's seconds, the clips advanced and traced, a clip let run out.

use crate::creature::clipset::{ClipSet, PAUSE_ROW};
use crate::scripting::attack::Body;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use crate::scripting::performer::clips::{TABLE_ANIMATIONS, clip_event_ms, tree_clip, tree_file};
use crate::scripting::performer::mode_trees::tree_has;
use crate::scripting::{ScriptObject, ScriptTrace, ScriptWorld};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::game::commands::animation::AnimationStep;
use paragon_core::game::commands::{LOOPING, SUCCESSFUL};
use paragon_core::game::performing::{row_loops, row_transition};
use paragon_core::world::World;
use std::time::Duration;

/// PARAGON_ANIM_TRACE: each creature's main clip as it changes, by its anim_base row, in the log ("anim <t> s: object <id>
/// <tag> row <row>, <length> s"), the line Eluvian's animation.played (Eluvian #165) gives of the game, so the two timelines
/// of a fight can be diffed. One observer, so no play call is touched: the clip found back by the Performer's row table.
pub(in crate::scripting) fn trace_clips(
    time: Res<Time>,
    world: Res<ScriptWorld>,
    mut last: Local<HashMap<Entity, AnimationNodeIndex>>,
    creatures: Query<(Entity, &ScriptObject, &Performer, &ClipSet)>,
) {
    for (entity, object, performer, transitions) in &creatures {
        let Some(main) = transitions.main() else {
            continue;
        };
        if last.insert(entity, main) == Some(main) {
            continue;
        }
        let row = if main == performer.pause {
            Some((1, 0.0))
        } else {
            performer
                .clips
                .iter()
                .find(|(_, (node, _))| *node == main)
                .map(|(row, (_, length))| (*row, *length))
        };
        let tag = world.0.get(object.0).map_or("", |o| o.tag.as_str());
        match row {
            Some((row, length)) => info!(
                "anim {:.2} s: object {} {tag} row {row}, {length:.2} s",
                time.elapsed_secs(),
                object.0
            ),
            None => info!(
                "anim {:.2} s: object {} {tag} a clip of no row (walk, run or a cut's)",
                time.elapsed_secs(),
                object.0
            ),
        }
    }
}

/// `CCCreature::AnimationStepLength` (0x006957A0) of a creature's row in seconds: the row's clip and what its `TransitionTo`s
/// lead on to up to the first loop (core's `animation_step_length`), over the creature's own nodes. A row its trees lack but
/// which has an AnimName is -1 s (0x00A5F7FB, core's `get_node_length_by_id`), not 0.
pub(in crate::scripting) fn step_seconds(
    install: &daolib_sys::Index,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    world: &paragon_core::world::World,
    object: u32,
    performer: &Performer,
    row: i32,
) -> f32 {
    use paragon_core::world::game::Data;
    let data = InstallData::new(install, talks);
    let tree = crate::scripting::approach::clip_tree_of(world, object);
    let clips = &performer.clips;
    let node = |r: i32| -> i32 {
        let seconds = clips.get(&r).map(|c| c.1).or_else(|| {
            tree.as_ref()
                .and_then(|t| data.animation_length(t.appearance, t.gender, r))
        });
        let named = data
            .m2da_string(TABLE_ANIMATIONS, "AnimName", r, "")
            .is_some_and(|n| !n.is_empty());
        paragon_core::animation::get_node_length_by_id(r, seconds, named)
    };
    let looping = |r: i32| data.m2da_int(TABLE_ANIMATIONS, "Type", r, "").unwrap_or(0) & 1 != 0;
    let next = |r: i32| data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", r, "").unwrap_or(0);
    let file = |r: i32| tree.as_ref().and_then(|t| tree_file(install, t, clips.trees(), r));
    paragon_core::ai::movement::ms_seconds(paragon_core::animation::animation_step_length(
        &paragon_core::animation::StepRows {
            length_ms: &node,
            // `FindNodeByAnimationId` (0x00A5E500) over the creature's trees: a row loaded through its Replacement is no node.
            has_node: &|r| tree_clip(install, clips.trees(), r).is_some(),
            loops: &looping,
            transition_to: &next,
            event_ms: &|r, id| file(r).and_then(|f| clip_event_ms(install, &f, id as u32)),
            killer: paragon_core::game::effects::death::killer_rows(world, object),
        },
        row,
    ))
}

/// One step of a creature's PlayAnimation under way (paragon_core's PlayingAnimation, the exe's
/// sub-action 37): the clip it asks for played, looping, and its next step timed; or the command
/// ended with its status. No end stops a clip: `Commands::PlayAnimationEnd` (0x00746E80, with `EndShared` 0x00746900) plays
/// nothing whatever the status, and the sub-action answers 1 with nothing played where a looping clip's time is out with no
/// next clip asked for (0x007A4390, phase 1, `bVar1` clear), as COMMAND_LOOPING does at once for a count of -1. A looping
/// clip goes on until the next play (an ambient script's next action plays at once, ANIMATION.md); a one-shot is let run
/// out ([`let_clip_run_out`]). Whether it ended.
pub(in crate::scripting) fn step_animation(
    world: &mut World,
    install: &daolib_sys::Index,
    object: u32,
    body: &mut Body<'_>,
    now: f32,
    trace_lines: &mut ScriptTrace,
    trace: bool,
) -> bool {
    let Some(mut playing) = body.performer.carrying.animation.take() else {
        return true;
    };
    let data = InstallData::new(install, None);
    let clips = &body.performer.clips;
    let borrowed = body.performer.borrowed.as_deref();
    let trees = body.performer.clips.trees();
    // The clip played may be a Replacement's (core's lookup, for the picture), but the step is timed by the creature's own
    // node (0x00A5F7A0 takes no Replacement): one its trees lack has the length -1 s (`ModelAnimationTree::GetClipLength` 0x00813E60), so the step is
    // untimed and the command ends at its next step, as vanilla's arcane horror's taunt 149 (talent_threaten, which its
    // trees lack) ends in 0.05 s (#213).
    let own = |a: i32| {
        borrowed.is_some_and(|tree| install.anim_clip_in_tree(tree, a).is_some())
            || trees.names().any(|tree| tree_has(install, tree, a))
    };
    let length = |a: i32| {
        let entry_length = clips.get(&a).filter(|_| own(a)).map(|&(_, seconds)| seconds);
        paragon_core::animation::trees::model_animation_tree_get_clip_length(entry_length)
    };
    // A blend as the play call makes it (paragon_core::game::commands::animation::Blend): the fade's time, the exit clip's a fifth of its length.
    let fade = |blend: paragon_core::game::commands::animation::Blend, row: Option<i32>| {
        let step = row.and_then(|a| clips.get(&a)).map_or(0.0, |&(_, seconds)| seconds);
        Duration::from_secs_f32(blend.seconds(step))
    };
    let set_up = playing.clone();
    let step = {
        let world = &*world;
        let performer = &*body.performer;
        // `CCCreature::AnimationStepLength` (0x006957A0) and `CCObject::IsAnimationLooping` (0x00695390) of the creature.
        let step_length = |a: i32| step_seconds(install, None, world, object, performer, a);
        let loops = |a: i32| paragon_core::game::effects::animation::object_animation_loops(world, &data, object, a);
        playing.step(
            &data,
            &paragon_core::game::commands::animation::PlayRows {
                length: &length,
                step_length: &step_length,
                loops: &loops,
                deactivating: world.get(object).is_some_and(|o| o.deactivating),
            },
        )
    };
    // The sub-action's set-up plays the clip and then drops a creature's walk (`CCCreature::DropWalk` 0x006A2A20, called at
    // 0x007A4636 in `PlayAnimation` 0x007A4390), so a stop its command's start asked for plays no clip.
    if set_up.drops_walk(&step) {
        body.walker.drop_walk();
    }
    match step {
        AnimationStep::Run { play, seconds, blend } => {
            if let (Some(row), Some(&(node, _))) = (play, play.and_then(|a| body.performer.clips.get(&a))) {
                // A looping row loops (the tree node's flag first, 0x00695390, 0x00A5E940; the table's Type bit 0 where no
                // tree has the clip); any other is a one-shot, which holds its last pose until the step ends.
                let looping = row_loops(&data, row);
                // `CCCreature::Play` (0x006AA7E0) asks 0x006A7F30 for the combat trees with the enter rows 100 and 110 (on) and
                // the exit rows 101 and 111 (off), when the creature has the clip.
                if let Some(on) = paragon_core::game::performing::combat_trees_asked_by(row) {
                    body.performer.stance_wanted = on;
                }
                let active = body.transitions.play(body.player, row, node, fade(blend, play));
                if looping {
                    active.repeat();
                }
            }
            body.performer.carrying.until = Some(now + seconds);
            body.performer.carrying.step = Some((now, seconds));
            body.performer.carrying.animation = Some(playing);
            false
        }
        AnimationStep::End { status, play, blend } => {
            // A kind 2 tree change is sub-action 5 at the back: carried out once the clip is done, not for a command that failed.
            if status == SUCCESSFUL
                && let Some(o) = world.get_mut(object)
                && let Some((order, false)) = o
                    .current
                    .as_ref()
                    .and_then(paragon_core::game::performing::animation_tree_order)
            {
                o.creature.tree_orders.push(order);
            }
            world.complete(object, status);
            trace_lines.push(format!("{now:.2} s: object {object} completes its animation, {status}"));
            if trace {
                info!("{now:.2} s: object {object} completes its animation, {status}");
            }
            let looped = play.and_then(|a| body.performer.clips.get(&a).map(|&(node, _)| (a, node)));
            match looped {
                Some((row, node)) if status == LOOPING => {
                    _ = body
                        .transitions
                        .play(body.player, row, node, fade(blend, play))
                        .repeat()
                }
                _ if status == LOOPING => {}
                _ => let_clip_run_out(
                    body.performer,
                    body.transitions,
                    body.player,
                    &data,
                    play.unwrap_or(PAUSE_ROW),
                ),
            }
            true
        }
    }
}

/// What a command's end leaves of its clip, as the exe does: nothing is stopped (`Commands::PlayAnimationEnd` 0x00746E80 plays
/// nothing; `CCObject::OnAnimEventAnimationDone` 0x00696C50 returns at once for a looping clip). A looping clip goes on playing; a
/// one-shot runs to its end and hands on to its TransitionTo, the first loop, the pause where there is none (the Done event's
/// handler, 3.0 blend).
pub(crate) fn let_clip_run_out(
    performer: &Performer,
    transitions: &mut ClipSet,
    player: &AnimationPlayer,
    data: &InstallData,
    row: i32,
) {
    let ends = transitions
        .main()
        .and_then(|m| player.animation(m))
        .is_some_and(|a| a.repeat_mode() == bevy::animation::RepeatAnimation::Never);
    if ends {
        let clips = &performer.clips;
        transitions.follow(
            row,
            performer.pause,
            |r| row_transition(data, r),
            |r| row_loops(data, r),
            |r| clips.get(&r).map(|c| c.0),
        );
    }
}
