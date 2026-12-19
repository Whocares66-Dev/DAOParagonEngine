//! The body's side of the clip events' hand-out.
//!
//! What the game does with a playing clip's events, and in what order, is core's
//! (`paragon_core::animation::clip_events`). What needs Bevy is here, in the order it happens:
//! 1. As a creature's clips are built, each in-range mark of a clip's `.evt` file is put into the Bevy clip ([`add_events`]),
//!    so Bevy's player writes a [`ClipEventCrossed`] when a playhead crosses it: in `PostUpdate`, after the frame's
//!    update, as the exe's animation task runs after its own.
//! 2. In the next frame's [`ClipEventSet`](crate::frame::ClipEventSet), before any creature moves or steps its
//!    commands, [`hand_out`] takes the marks collected on core's list in `First` and runs core's
//!    hand-out, answering what it asks of the body (`EventBody`): a node of the model hidden or shown, a head part's
//!    node, a caster's current clip, and the movement animation's events passed on to the
//!    walk's readers (movement/walk/start_stop.rs).
//! 3. A creature drawn already decapitated has its head parts hidden as its figure is built
//!    (`hide_heads_of_the_decapitated`).
//!
//! A cutscene's actor raises nothing to the game: while a cut maps a creature, the exe hands that creature's events out
//! for their sounds alone (`EC::Cutscene::Actor::DispatchMappedCreatureAnimationSounds` 0x007CE560 calls
//! `CCObject::DispatchAnimationEvents` 0x0069A600 with its sound-only argument set). A mark's sound is not handed out
//! here at all: audio/creature_sound.rs plays it from the mark itself.
//!
//! Inferred, not read: the node tree's lookup (vtable slot 0x70) is taken to be case-insensitive, as the clips' own
//! node names are (anim.rs `target_of`).

mod body;
mod dispatch;
mod head;
#[cfg(test)]
mod tests;

use crate::creature::model_lod::ModelLods;
use crate::movement::transition::MovementAnimEvent;
use bevy::prelude::*;
use std::sync::Arc;

pub(crate) use dispatch::hand_out;
pub use head::FigureNodes;

/// Part of `CAppearance::UpdateHeadPartVisibility` (0x006A6B90): the host's nodes of a figure, called by
/// `OnDecapitateEvent` (0x006AAC20, the call at 0x006AAC3E) and by `SetupHeadParts` (0x006BFCD0, at 0x006C0424): which
/// nodes are hidden is core's [`paragon_core::animation::character::update_head_part_visibility`]; here each is found
/// among the figure's nodes by its name in any letter case and its `Visibility` set. The flag is the node's own bit,
/// apart from the level of detail's ([`ModelLods::shows`]).
pub fn update_head_part_visibility(
    nodes: &mut FigureNodes<'_, '_>,
    figure: Entity,
    headless: bool,
    lods: Option<&ModelLods>,
) {
    paragon_core::animation::character::update_head_part_visibility(headless, |name, hidden| {
        head::set_node_hidden(nodes, figure, lods, name, hidden)
    });
}

/// A playhead of `entity` crossed a mark of a clip: the mark's number in the clip's `.evt` file, the clip's file, and
/// the mark's text (made once with the clip, [`add_events`]).
#[derive(Message, Clone, Debug)]
pub struct ClipEventCrossed {
    pub entity: Entity,
    pub id: u32,
    pub clip: Arc<str>,
    pub text: Arc<str>,
}

pub struct ClipEventsPlugin;

impl Plugin for ClipEventsPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ClipEventCrossed>()
            .add_message::<MovementAnimEvent>()
            .add_systems(First, dispatch::collect_marks)
            // `CCObject::DispatchAnimationEvents` (0x0069A600) is the client pass's (the head of each creature's client
            // update, before its `UpdateMovement`), which `GameModeController::Update` (0x00641F90) runs before
            // `World_Update`: the events the animation raised since the last hand-out (last frame's PostUpdate here)
            // are handed out before the movement controller and the world's pass.
            .add_systems(
                crate::scripting::world_pass::ClientPass,
                (
                    (
                        hand_out,
                        crate::creature::clipset::finish_world_clips,
                        crate::scripting::performer::combat_moves::finish_overlays,
                    )
                        .chain()
                        .run_if(dispatch::dispatching),
                    head::hide_heads_of_the_decapitated,
                )
                    .in_set(crate::frame::ClipEventSet),
            );
    }
}

/// The node of `entity`'s main clip where that clip is `file`'s, whichever tree it was found in (its own or a lent
/// one): the clip its clip set plays as the row playing.
fn main_clip(world: &World, entity: Entity, file: &str) -> Option<bevy::animation::graph::AnimationNodeIndex> {
    let node = world.get::<crate::creature::clipset::ClipSet>(entity)?.main()?;
    let handle = world.get::<AnimationGraphHandle>(entity)?;
    let graph = world.get_resource::<Assets<AnimationGraph>>()?.get(&handle.0)?;
    let (name, _) = world
        .get_resource::<crate::audio::creature_sound::ClipNames>()?
        .at_node(graph, node)?;
    name.eq_ignore_ascii_case(file.strip_suffix(".ani").unwrap_or(file))
        .then_some(node)
}

/// Finds an active looping animation on `entity`'s player whose clip matches `file` (covering main, overlay, movement,
/// and borrowed-tree looping clips alike).
fn active_looping_clip<'w>(
    world: &'w World,
    entity: Entity,
    file: &str,
) -> Option<&'w bevy::animation::ActiveAnimation> {
    let player = world.get::<AnimationPlayer>(entity)?;
    let handle = world.get::<AnimationGraphHandle>(entity)?;
    let graph = world.get_resource::<Assets<AnimationGraph>>()?.get(&handle.0)?;
    let names = world.get_resource::<crate::audio::creature_sound::ClipNames>()?;
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    player.playing_animations().find_map(|(&node, active)| {
        if active.is_finished() || active.repeat_mode() == bevy::animation::RepeatAnimation::Never {
            return None;
        }
        let (name, _) = names.at_node(graph, node)?;
        name.eq_ignore_ascii_case(stem).then_some(active)
    })
}

/// Bevy delivers the tail and head at a wrap. SweepEvents (0x00815990) also
/// delivers each complete cycle between them. The difference between the
/// player's step and its change in seek position is a whole number of wraps.
fn intermediate_cycles(world: &World, entity: Entity, clip: &str, length: f32) -> u32 {
    let Some(active) = active_looping_clip(world, entity, clip) else {
        return 0;
    };
    let Some(last) = active.last_seek_time() else { return 0 };
    if active.is_finished() || length <= 0.0 {
        return 0;
    }
    let step = world.resource::<Time>().delta_secs() * active.speed();
    let wraps = ((last + step - active.seek_time()) / length).round() as u32;
    wraps.saturating_sub(1)
}

struct ReplayMark {
    id: u32,
    text: Arc<str>,
    is_sound: bool,
}

/// Each in-range mark of a clip's `.evt` file writes a [`ClipEventCrossed`] with the clip's
/// file as its playhead crosses it, while the clip has weight: a clip of no weight raises no mark (core's
/// [`marks_raised`](crate::creature::anim::sampling::marks_raised), by the weight the clip set plays it at, which
/// Bevy hands the mark). A mark at the time a clip starts from is raised with the first step in the exe
/// (`FindEventIndex` 0x00815EE0 counts only the marks before the start, so the first sweep begins at it) and here
/// (Bevy's window starts at the last seek time, inclusive).
///
/// The same crossing writes the sound message for a sound mark. Movement weights preserve the
/// leaf's event gate even when a parent has no weight (0x00811D10).
///
/// The clip's Done (13) is raised as its playhead runs out at the clip's length,
/// whatever its weight: `SweepEvents` (0x00815990) raises it outside the marks' weight
/// test, for an entry not looping. Bevy's clip cannot tell how it is played, so a looping play raises it at each
/// loop. Movement accepts Done for its current transition, and core's `clip_done` ignores loops.
pub(crate) fn add_events(
    file: &str,
    events: &[paragon_assets::ClipEvent],
    clip: &mut AnimationClip,
    is_sound: fn(u32) -> bool,
) {
    let raising: Arc<str> = Arc::from(file);
    let name = paragon_core::audio::clip_sounds::clip_name(file);
    let sound_clip = name.clone();
    // SweepEvents (0x00815990) ends at the animation length. Bevy extends
    // the clip for later events, adding three extra impacts to dragon Overwhelm.
    let length = clip.duration();
    let mut ordered: Vec<_> = events.iter().filter(|e| e.time as f32 <= length).collect();
    ordered.sort_by(|a, b| a.time.total_cmp(&b.time));
    let mut replay_marks = Vec::with_capacity(ordered.len());
    let mut at_end = None;
    // SweepEvents walks ties in file order. Bevy inserts at an arbitrary matching index,
    // so give it one callback per timestamp. Broodmother's grab needs 34 before 37 for yaw.
    for group in ordered.chunk_by(|a, b| a.time as f32 == b.time as f32) {
        let time = group[0].time as f32;
        let mut marks = Vec::with_capacity(group.len());
        for e in group {
            let sound_flag = is_sound(e.id);
            let text = Arc::<str>::from(e.text.as_str());
            replay_marks.push(ReplayMark {
                id: e.id,
                text: text.clone(),
                is_sound: sound_flag,
            });
            marks.push((e.id, text, sound_flag.then(|| name.clone())));
        }
        let raising = raising.clone();
        let emit = move |commands: &mut Commands, entity, _time, weight| {
            if !crate::creature::anim::sampling::marks_raised(weight) {
                return;
            }
            for &(id, ref text, ref sound) in &marks {
                commands.write_message(ClipEventCrossed {
                    entity,
                    id,
                    clip: raising.clone(),
                    text: text.clone(),
                });
                if let Some(name) = sound {
                    commands.write_message(crate::audio::creature_sound::ClipSound {
                        entity,
                        clip: name.clone(),
                        id,
                        text: text.to_string(),
                        weight,
                    });
                }
            }
        };
        if time == length {
            at_end = Some(emit);
        } else {
            clip.add_event_fn(time, emit);
        }
    }
    let done = paragon_core::animation::clip_events::ClipEventKind::AnimationDone.id();
    let replay_marks = (!replay_marks.is_empty()).then(|| Arc::new(replay_marks));
    clip.add_event_fn(length, move |commands, entity, time, weight| {
        if let Some(emit) = &at_end {
            emit(commands, entity, time, weight);
        }
        if let Some(marks) = &replay_marks
            && crate::creature::anim::sampling::marks_raised(weight)
        {
            let marks = marks.clone();
            let clip = raising.clone();
            let sound_clip = sound_clip.clone();
            commands.queue(move |world: &mut World| {
                for _ in 0..intermediate_cycles(world, entity, &clip, length) {
                    for mark in marks.as_slice() {
                        world.write_message(ClipEventCrossed {
                            entity,
                            id: mark.id,
                            clip: clip.clone(),
                            text: mark.text.clone(),
                        });
                        if mark.is_sound {
                            world.write_message(crate::audio::creature_sound::ClipSound {
                                entity,
                                clip: sound_clip.clone(),
                                id: mark.id,
                                text: mark.text.to_string(),
                                weight,
                            });
                        }
                    }
                }
            });
        }

        commands.write_message(ClipEventCrossed {
            entity,
            id: done,
            clip: raising.clone(),
            text: Arc::from(""),
        });
    });
}
