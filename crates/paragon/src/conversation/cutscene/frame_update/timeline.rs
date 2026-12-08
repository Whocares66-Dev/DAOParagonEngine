//! Advance the cutscene player and dispatch the effects of its step.

use super::{
    drawing::draw_step,
    media::{Animatics, play_media},
};
use crate::conversation::cutscene::binding::set_visible;
use crate::conversation::cutscene::loading::finish;
use crate::conversation::cutscene::{CutsceneSound, Cutscenes, Playing};
use crate::conversation::dialogue::open_conversation::Dialogue;
use crate::render::frame_space::linearize_unclamped_if_hdr;
use crate::scripting::{ScriptCache, rules as seam};
use bevy::ecs::world::CommandQueue;
use bevy::prelude::*;
use paragon_core::conversation::cutscene::cutscene_player::{PlayerState, PlayerUpdate};
use paragon_core::gui::sound::SoundRequest;
use paragon_core::world::state::object_table::Objects;
use paragon_formats::cutscene::Kind;

/// The clock moved on, the actors placed and their clips weighted; a script's cutscene finished at its end. This is
/// `GameModeCutscene::Update` (0x00692C60): the player's update by the frame clock's seconds (the mode's,
/// `Time<`[`crate::frame::Frame`]`>`: neither the game's pause nor the world's hold nor its time scale touches them),
/// and when it answers false `MarkFinished` (0x00691F40) and the mode's leave ([`finish`]); else the focus room of the
/// camera rig's place for the scene (light.rs, the host's room tracking) and a tick of the area's sound objects
/// (`AIUpdate`, slot 0x160, over the area's vector at +0x408: audio/ambience.rs, which runs in every mode but loading);
/// the bound objects `GameModeCutscene::HasActor` (0x00691EE0) answers for are `SceneBound`.
pub(in crate::conversation::cutscene) fn update(
    mut commands: Commands,
    cutscenes: Option<ResMut<Cutscenes>>,
    animatics: Option<Animatics>,
    ready: Option<(
        Res<Objects>,
        Res<crate::world::level::Install>,
        Res<ScriptCache>,
        Res<Time<crate::frame::Frame>>,
        Res<crate::audio::Voices>,
        Res<crate::ui::video::Movies>,
        Res<crate::world::level::AreaToShow>,
        Res<Dialogue>,
    )>,
) {
    let (Some((_, _, _, time, _, _, shown, _)), Some(mut cutscenes)) = (ready, cutscenes) else {
        return;
    };
    let Some(playing) = cutscenes.bypass_change_detection().playing.as_mut() else {
        return;
    };
    if playing.player.state() == PlayerState::Bound || (playing.player.is_over() && playing.line.is_some()) {
        return;
    }
    // A cut with an animatic only hands off to the movie mode. It never steps its actors.
    let Some(mut animatics) = animatics.filter(|_| !playing.cut.movie.is_empty()) else {
        commands.run_system_cached(step_cut);
        return;
    };
    let area_shown = shown.0.is_some();
    match playing
        .player
        .update_with_movie(time.delta_secs(), |name| animatics.play(name))
    {
        PlayerUpdate::Movie => {
            info!("cutscene {}: plays its movie {}", playing.name, playing.cut.movie);
            cutscenes.set_changed();
        }
        PlayerUpdate::Over if playing.line.is_none() => {
            commands.queue(move |world: &mut World| {
                let mut later = CommandQueue::default();
                world.resource_scope(|world, mut cutscenes: Mut<Cutscenes>| {
                    finish_script_cut(world, &mut cutscenes, &mut later, area_shown);
                });
                later.apply(world);
            });
        }
        _ => {}
    }
}

// The actor timeline and visibility effects take the core world. The finish can also run the end script.
fn step_cut(world: &mut World, mut later: Local<CommandQueue>) {
    world.resource_scope(|world, mut cutscenes: Mut<Cutscenes>| {
        update_with(world, &mut cutscenes, &mut later);
    });
    later.apply(world);
}

pub(super) fn update_player(playing: &mut Playing, dt: f32, world: &mut paragon_core::world::World) -> PlayerUpdate {
    let first_step = playing.stepped == f32::NEG_INFINITY;
    let update = playing.update(dt, world);
    if first_step && matches!(update, PlayerUpdate::Step { .. }) {
        // The step reads only the enabled flag. Prepare the playback copy's RGB once, before the picture system
        // publishes an override. Include henchman actions that may still be waiting for an actor to bind.
        for action in playing
            .cut
            .actors
            .iter_mut()
            .flat_map(|actor| &mut actor.actions)
            .chain(&mut playing.cut.henchman_actions)
        {
            if let Kind::SetFog(fog) = &mut action.kind {
                fog.color = linearize_unclamped_if_hdr(Vec3::from_array(fog.color)).to_array();
            }
        }
    }
    update
}

/// [`update`] with the cutscenes held out of the world. A finish's writes to the app go to `later`.
fn update_with(world: &mut World, cutscenes: &mut Cutscenes, later: &mut CommandQueue) {
    let dt = world.resource::<Time<crate::frame::Frame>>().delta_secs();
    let Some(area_shown) = world
        .get_resource::<crate::world::level::AreaToShow>()
        .map(|s| s.0.is_some())
    else {
        return;
    };
    let Some(playing) = cutscenes.playing.as_mut() else {
        return;
    };
    // A cut with a movie of its own plays the movie in its place with no step (state 2, 0x007E421A-0x007E427E); from
    // its next update on the player answers false (state 7, 0x007E458F), which finishes a script's cutscene
    // (`MarkFinished` 0x00691F40) and which the dialogue mode ignores (0x0068DF79). A skip to the end makes the next
    // update answer false, with no step.
    let was_ended = playing.player.clock().has_ended();
    let update = update_player(playing, dt, seam::rules_mut(world));
    let over = match &update {
        PlayerUpdate::Step { step, over } => {
            if step.jumped {
                // The clock jumped to a skip marker: every actor's `StopActions` ran and the speaking count (+0xE8) was
                // cleared first (0x007E4306 not taken, 0x007E4337, 0x007E4377), cutting short a voice (its face with
                // it: ActionSpeakLine::Stop 0x007CE660), a sound (ActionSound::Stop 0x007CD2D0) and a movie
                // (ActionPlayMovie::Stop 0x007CE880, `Playing::stop_movies`).
                world.write_message(crate::audio::Hush(if playing.line.is_some() {
                    crate::audio::VoiceSlot::Conversation
                } else {
                    crate::audio::VoiceSlot::Cutscene
                }));
                world.write_message(CutsceneSound::StopAll);
                info!("cutscene {} skipped to {:.2} s", playing.name, playing.player.time());
            }
            *over
        }
        PlayerUpdate::Movie => {
            info!("cutscene {}: plays its movie {}", playing.name, playing.cut.movie);
            return;
        }
        PlayerUpdate::Waiting => return,
        PlayerUpdate::Over => true,
    };
    let sought = matches!(update, PlayerUpdate::Step { step, .. } if step.jumped);
    if !matches!(update, PlayerUpdate::Step { .. }) {
        finish_script_cut(world, cutscenes, later, area_shown);
        return;
    }
    // Stop a movie action before queuing any media that the step just started (0x007CE880).
    let movie_stopped = !playing.movie_stops.is_empty();
    if movie_stopped {
        world
            .resource_mut::<Messages<SoundRequest>>()
            .write_batch(playing.movie_stops.drain(..));
    }
    if !world.contains_resource::<Messages<crate::audio::creature_sound::ClipSound>>() {
        return;
    }
    // ActionSpeakLine's call to BuildVoiceOverName (0x007DC329).
    let female = paragon_core::conversation::voice::voice_female(seam::rules(world));
    if world
        .run_system_cached_with(play_media, (&mut *playing, female, movie_stopped))
        .is_err()
    {
        return;
    }
    // ActionChangeVisibility (0x007D44C0) runs or takes off the creature's effects inside the call over the rules'
    // game with the tables. A model that is not prepared yet keeps the calls for the frame when it is.
    for i in 0..playing.actors.len() {
        if !playing.actors[i].prepared || playing.actors[i].set_visible_calls.is_empty() {
            continue;
        }
        let mut calls = std::mem::take(&mut playing.actors[i].set_visible_calls);
        seam::with_tables(world, |game| {
            for visible in calls.drain(..) {
                set_visible(game, &playing.cut.actors, i, &mut playing.actors[i], visible);
            }
        });
        playing.actors[i].set_visible_calls = calls;
    }
    if world
        .run_system_cached_with(draw_step, (&mut *playing, &mut *later, sought))
        .is_err()
    {
        return;
    }
    if playing.player.clock().has_ended() && !was_ended {
        info!("cutscene {} at its end ({:.2} s)", playing.name, playing.player.time());
    }
    if over {
        finish_script_cut(world, cutscenes, later, area_shown);
    }
}

fn finish_script_cut(world: &mut World, cutscenes: &mut Cutscenes, later: &mut CommandQueue, area_shown: bool) {
    if cutscenes.playing.as_ref().is_some_and(|playing| playing.line.is_none())
        && let Some(done) = cutscenes.playing.take()
    {
        finish(later, done, &mut cutscenes.finished, world, area_shown);
    }
}
