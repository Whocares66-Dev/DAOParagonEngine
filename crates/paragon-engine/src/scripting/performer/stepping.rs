//! What a command's step asks of a creature's clips: a row's step seconds and its own clip's, a row played, a clip let
//! run out; and the clips traced.

use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use crate::scripting::performer::clips::{clip_event_ms, tree_clip, tree_file};
use crate::scripting::performer::mode_trees::tree_has;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::game::performing::row_transition;
use paragon_core::tables::TABLE_ANIMATIONS;
use paragon_core::world::state::object::Object;
use std::time::Duration;

/// PARAGON_ANIM_TRACE: each creature's main clip as it changes, by its anim_base row, in the log ("anim <t> s: object
/// <id> <tag> row <row>, <length> s"), the line Eluvian's animation.played (Eluvian #165) gives of the game, so the two
/// timelines of a fight can be diffed. One observer, so no play call is touched: the clip found back by the Performer's
/// row table.
pub(in crate::scripting) fn trace_clips(
    time: Res<Time>,
    objects: Query<&Object>,
    mut last: Local<HashMap<Entity, AnimationNodeIndex>>,
    creatures: Query<(Entity, &Draws, &Performer, &ClipSet)>,
) {
    for (entity, draws, performer, transitions) in &creatures {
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
        let Ok(o) = objects.get(draws.0) else {
            continue;
        };
        let (object, tag) = (o.id, o.tag.as_str());
        if let Some((row, length)) = row {
            info!(
                "anim {:.2} s: object {object} {tag} row {row}, {length:.2} s",
                time.elapsed_secs()
            );
        } else {
            info!(
                "anim {:.2} s: object {object} {tag} a clip of no row (walk, run or a cut's)",
                time.elapsed_secs()
            );
        }
    }
}

/// `CCCreature::AnimationStepLength` (0x006957A0) of a creature's row in seconds: the row's clip and what its
/// `TransitionTo`s lead on to up to the first loop (core's `animation_step_length`), over the creature's own nodes. A
/// row its trees lack but which has an AnimName is -1 s (0x00A5F7FB, core's `get_node_length_by_id`), not 0.
pub(in crate::scripting) fn step_seconds(
    install: &paragon_assets::Index,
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
        let seconds = performer.clip(r).map(|c| c.1).or_else(|| {
            tree.as_ref()
                .and_then(|t| data.animation_length(t.appearance, t.gender, r))
        });
        let named = data
            .m2da_string(TABLE_ANIMATIONS, "AnimName", r, "")
            .is_some_and(|n| !n.is_empty());
        paragon_core::animation::get_node_length_by_id(r, seconds, named)
    };
    // `AnimationStepLength` (0x006957A0) asks `CCObject::IsAnimationLooping` (0x00695390): the body's trees before the
    // table.
    let looping = |r: i32| paragon_core::game::effects::animation::object_animation_loops(world, &data, object, r);
    let next = |r: i32| data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", r, "").unwrap_or(0);
    let file = |r: i32| tree.as_ref().and_then(|t| tree_file(install, *t, clips.trees(), r));
    paragon_core::ai::movement::ms_seconds(paragon_core::animation::animation_step_length(
        &paragon_core::animation::StepRows {
            length_ms: &node,
            // `FindNodeByAnimationId` (0x00A5E500) over the creature's trees: a row loaded through its Replacement is
            // no node.
            has_node: &|r| tree_clip(install, clips.trees(), r).is_some(),
            loops: &looping,
            transition_to: &next,
            event_ms: &|r, id| file(r).and_then(|f| clip_event_ms(install, &f, id as u32)),
            killer: paragon_core::game::effects::death::killer_rows(world, object),
        },
        row,
    ))
}

/// The seconds of the clip of a creature's own node for a row, none where its trees have no such node: what times a
/// PlayAnimation's step (core's `step_animation`). The clip played may be a Replacement's (core's lookup, for the
/// picture), but the step is timed by the creature's own node (0x00A5F7A0 takes no Replacement): one its trees lack has
/// the length -1 s (`ModelAnimationTree::GetClipLength` 0x00813E60), so the step is untimed and the command ends at its
/// next step, as vanilla's arcane horror's taunt 149 (talent_threaten, which its trees lack) ends in 0.05 s (#213).
pub(in crate::scripting) fn own_clip_seconds(
    install: &paragon_assets::Index,
    performer: &Performer,
    row: i32,
) -> Option<f32> {
    let own = performer
        .borrowed
        .as_deref()
        .is_some_and(|tree| install.anim_clip_in_tree(tree, row).is_some())
        || performer.clips.trees().names().any(|tree| tree_has(install, tree, row));
    performer.clips.get(&row).filter(|_| own).map(|&(_, seconds)| seconds)
}

/// `CCCreature::Play` (0x006AA7E0) of a row a command's step asks for, where the creature has its clip: at the blend as
/// the play call makes it (`paragon_core::game::commands::animation::Blend`: the fade's time, the exit clip's a fifth
/// of its length), looping or once (a one-shot holds its last pose until the step ends). The play asks 0x006A7F30 for
/// the combat trees with the enter rows 100 and 110 (on) and the exit rows 101 and 111 (off).
pub(in crate::scripting) fn play_row(
    performer: &mut Performer,
    transitions: &mut ClipSet,
    rows: &mut paragon_core::animation::playing::PlayingRows,
    player: &mut AnimationPlayer,
    row: i32,
    blend: paragon_core::game::commands::animation::Blend,
    looping: bool,
) {
    let Some((node, seconds)) = performer.clip(row) else {
        return;
    };
    if let Some(on) = paragon_core::game::performing::combat_trees_asked_by(row) {
        performer.stance_wanted = on;
    }
    let active = transitions.play(rows, player, row, node, Duration::from_secs_f32(blend.seconds(seconds)));
    if looping {
        active.repeat();
    }
}

/// What a command's end leaves of its clip, as the exe does: nothing is stopped (`Commands::PlayAnimationEnd`
/// 0x00746E80 plays nothing; `CCObject::OnAnimEventAnimationDone` 0x00696C50 returns at once for a looping clip). A
/// looping clip goes on playing; a one-shot runs to its end and hands on to its TransitionTo, the first loop, the pause
/// where there is none (the Done event's handler, 3.0 blend).
pub(crate) fn let_clip_run_out(
    performer: &Performer,
    transitions: &mut ClipSet,
    player: &AnimationPlayer,
    trees: &paragon_core::animation::trees::TreeSet,
    data: &InstallData,
    row: i32,
) {
    let ends = transitions
        .main()
        .and_then(|m| player.animation(m))
        .is_some_and(|a| a.repeat_mode() == bevy::animation::RepeatAnimation::Never);
    if ends {
        // Whether a row loops is the body's (`AnimBase::IsAnimationLooping` 0x00A5E940: its `trees` before the table).
        transitions.follow(
            row,
            performer.pause,
            |r| row_transition(data, r),
            |r| paragon_core::animation::body_animation_loops(data, Some(trees), r),
            |r| performer.clip(r).map(|c| c.0),
        );
    }
}
