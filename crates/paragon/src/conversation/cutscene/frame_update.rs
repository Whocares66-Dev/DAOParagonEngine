//! The cutscene's frame: its update, the skip, the settle after it.

use crate::conversation::cutscene::binding::set_visible;
use crate::conversation::cutscene::loading::finish;
use crate::conversation::cutscene::playing::{face_moves_head, line_text};
use crate::conversation::cutscene::sounds::{hear_clips, stop_clip};
use crate::conversation::cutscene::{CHANGE_VISIBILITY, CutHidden, CutsceneSound, Cutscenes, Playing, Released};
use crate::conversation::dialogue::open_conversation::Dialogue;
use crate::creature::clipset::ClipSet;
use crate::render::frame_space::linearize_unclamped_if_hdr;
use crate::scripting::{Draws, ScriptCache, rules as seam};
use crate::vector::ToGlam;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::ecs::world::CommandQueue;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::conversation::cutscene::cutscene_player::PlayerUpdate;
use paragon_core::conversation::cutscene::follower_ani_hack::release_rows;
use paragon_formats::cutscene::Kind;

/// What the skip reads of the app beside the rules: the keys, and the remote control's choice.
#[derive(SystemParam)]
pub(super) struct SkipKeys<'w, 's> {
    keys: MessageReader<'w, 's, crate::input::KeyMessage>,
    input: ResMut<'w, crate::conversation::dialogue::DialogueInput>,
}

/// The skip (or the remote control's): a script's cutscene to its next skip marker, else to its end, on
/// `SkipCutsceneMessage` (Escape, the cutscene mode's); a line's cut to its next skip marker, else its replies offered
/// at once, on `SkipDialogMessage` (Escape, the conversation mode's), for as long as the line's cut plays. Only the
/// line skip that offers replies needs an exclusive command, because availability conditions can run scripts.
pub(super) fn skip(
    mut commands: Commands,
    frame: Option<SkipKeys>,
    cutscenes: Option<ResMut<Cutscenes>>,
    dialogue: Option<Res<Dialogue>>,
    movies: Option<ResMut<crate::ui::video::Movies>>,
    music: Option<MessageWriter<crate::audio::music::MusicCommand>>,
) {
    let (Some(mut f), Some(mut cutscenes), Some(mut movies)) = (frame, cutscenes, movies) else {
        return;
    };
    let asked = std::mem::take(&mut cutscenes.skip);
    let (cut, dialog) = f.keys.read().fold((false, false), |(c, d), m| match m {
        crate::input::KeyMessage::SkipCutscene => (true, d),
        crate::input::KeyMessage::SkipDialog => (c, true),
        _ => (c, d),
    });
    let Some(playing) = cutscenes.playing.as_mut() else {
        return;
    };
    let line = playing.line.is_some();
    // A line's cut is played by the conversation, whose Skip it is: with none there is no Skip to take.
    if line && dialogue.is_none() {
        return;
    }
    let pressed = if line { dialog } else { cut };
    // A line's cut plays (state 3) from its start to the next line, holding its last frame: the conversation's Skip
    // asks it for its next marker all that while, after the replies are offered too (0x0068DC9F). The remote control's
    // skip (a given 0) is the key's; while the cut holds the replies any choice given skips, as there is none to
    // choose.
    let given = line
        && match f.input.0 {
            Some(0) => true,
            Some(_) => dialogue.as_ref().is_some_and(|d| d.mode.cut_holds_replies()),
            None => false,
        };
    if given {
        f.input.0 = None;
    }
    if !(asked || pressed || given) {
        return;
    }
    if line {
        // Offering replies can execute NSS conditions. Keep only that call exclusive, at this system's flush.
        commands.queue(skip_dialogue);
        return;
    }
    let sought = playing.skip_cutscene();
    if sought {
        // The clock's next update goes to the marker and resets the actors (`update`).
        info!("cutscene {}: seeking to its next skip marker", playing.name);
        return;
    }
    // No marker left: the music hands back to `main` (SeekToNextSkipMarker 0x007CF2E0), from either skip (0x0068DCA8,
    // 0x00691E23).
    if let Some(mut music) = music {
        music.write(crate::audio::music::MusicCommand::ReturnToMain);
    }
    // A seek stops the movie in its own step; a skip to the end stops it here before the cut is let go.
    movies.skip_cut();
    info!("cutscene {} skipped to its end", playing.name);
}

/// A line skip offers replies whose availability conditions can run arbitrary scripts.
fn skip_dialogue(world: &mut World) {
    use paragon_core::conversation::dialogue_mode::SkipDialog;
    world.resource_scope(|world, mut cutscenes: Mut<Cutscenes>| {
        world.resource_scope(|world, mut dialogue: Mut<Dialogue>| {
            let Some(playing) = cutscenes.playing.as_mut() else {
                return;
            };
            match dialogue.cut_skipped(world, &mut || playing.player.seek_to_next_skip_marker()) {
                None | Some(SkipDialog::Ignored) => return,
                Some(SkipDialog::Sought) => {
                    info!("cutscene {}: seeking to its next skip marker", playing.name);
                    return;
                }
                Some(SkipDialog::Passed { cut_skipped, .. }) => {
                    if cut_skipped {
                        playing.player.mark_skipped_to_end();
                    }
                }
            }
            world.write_message(crate::audio::music::MusicCommand::ReturnToMain);
        });
    });
}

/// What the cutscene's frame reads and writes of the app between its rules: the actors' places and clips, the movies,
/// the voices and sounds, the area shown.
#[derive(SystemParam)]
pub(super) struct CutFrame<'w, 's> {
    commands: Commands<'w, 's>,
    time: Res<'w, Time>,
    movies: ResMut<'w, crate::ui::video::Movies>,
    voices: Res<'w, crate::audio::Voices>,
    speak: MessageWriter<'w, crate::audio::Speak>,
    clip_sounds: MessageWriter<'w, crate::audio::creature_sound::ClipSound>,
    sounds: MessageWriter<'w, CutsceneSound>,
    speaking: Query<'w, 's, &'static crate::audio::Speaking>,
    actors: Query<'w, 's, (&'static mut Transform, Option<&'static mut AnimationPlayer>)>,
    shown: Res<'w, crate::world::level::AreaToShow>,
}

/// The clock moved on, the actors placed and their clips weighted; a script's cutscene finished at its end. This is
/// `GameModeCutscene::Update` (0x00692C60): the player's update by the frame clock's seconds (the mode's,
/// `Time<`[`crate::frame::Frame`]`>`: neither the game's pause nor the world's hold nor its time scale touches them),
/// and when it answers false `MarkFinished` (0x00691F40) and the mode's leave ([`finish`]); else the focus room of the
/// camera rig's place for the scene (light.rs, the host's room tracking) and a tick of the area's sound objects
/// (`AIUpdate`, slot 0x160, over the area's vector at +0x408: audio/ambience.rs, which runs in every mode but loading);
/// the bound objects `GameModeCutscene::HasActor` (0x00691EE0) answers for are `SceneBound`. Exclusive: the
/// step and the finish are rules over the whole world (a finish runs the end script); the app's writes are made between
/// them, and what a finish writes to the app is queued and applied after the frame's own, in the order made.
pub(super) fn update(world: &mut World, frame: &mut SystemState<CutFrame>) {
    if !seam::has_rules(world)
        || !world.contains_resource::<crate::world::level::Install>()
        || !world.contains_resource::<ScriptCache>()
        || !world.contains_resource::<Time<crate::frame::Frame>>()
        || !world.contains_resource::<crate::ui::video::Movies>()
        || !world.contains_resource::<crate::audio::Voices>()
    {
        return;
    }
    let mut later = CommandQueue::default();
    world.try_resource_scope(|world, mut cutscenes: Mut<Cutscenes>| {
        world.try_resource_scope(|world, mut dialogue: Mut<Dialogue>| {
            update_with(world, frame, &mut cutscenes, &mut dialogue, &mut later);
        });
    });
    frame.apply(world);
    later.apply(world);
}

/// The cutscene's subtitle changes the step's lines ask (a line's text and whether it is voiced, or the line cleared),
/// made on the cutscene mode in order after them.
enum SubtitleChange {
    Set(Option<u32>, bool),
    Clear(Option<u32>),
}

fn update_player(playing: &mut Playing, dt: f32, world: &mut paragon_core::world::World) -> PlayerUpdate {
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

/// [`update`] with the cutscenes and the dialogue held out of the world; a finish's writes to the app go to `later`.
fn update_with(
    world: &mut World,
    frame: &mut SystemState<CutFrame>,
    cutscenes: &mut Mut<Cutscenes>,
    dialogue: &mut Mut<Dialogue>,
    later: &mut CommandQueue,
) {
    let install = world.resource::<crate::world::level::Install>().0.clone();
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
        if playing.line.is_none()
            && let Some(done) = cutscenes.playing.take()
        {
            let finished = &mut cutscenes.finished;
            seam::with_scripts(world, |state, install, cache, talks| {
                finish(later, done, finished, state, install, cache, talks, area_shown);
            });
        }
        return;
    }
    // A movie action's Stop ran (0x007CE880: at its length, ActionPlayMovie::Update 0x007CE867, or by a seek's
    // ResetActions): the player is stopped (its slot +0x18, 0x007CE8CF) before what the step started after it is
    // queued, and the OnMovie ducking's stops go to the sounds.
    let movie_stopped = !playing.movie_stops.is_empty();
    if movie_stopped {
        let rules = seam::rules_mut(world);
        for stop in playing.movie_stops.drain(..) {
            rules.tell(stop);
        }
    }
    // ActionSpeakLine's CALL to BuildVoiceOverName, 0x007DC329.
    let female = paragon_core::conversation::voice::voice_female(seam::rules(world));
    let mut subtitles = Vec::new();
    {
        let Ok(mut f) = frame.get_mut(world) else {
            return;
        };
        if movie_stopped {
            f.movies.skip_cut();
        }
        // Its movies (APBM) go to the player, its spoken lines (ASLN) to the voices.
        for request in playing.movie_requests.drain(..) {
            info!(
                "cutscene {}: movie {} at {:.2} s",
                playing.name,
                request.name,
                playing.player.time()
            );
            f.movies.push(request);
        }
        for path in playing.engine_sounds.drain(..) {
            f.sounds.write(CutsceneSound::Engine { path });
        }
        for (path, actor) in playing.sound_requests.drain(..) {
            info!(
                "cutscene {}: sound {path} at {:.2} s",
                playing.name,
                playing.player.time()
            );
            f.sounds.write(CutsceneSound::Play { path, actor });
        }
        for start in std::mem::take(&mut playing.line_starts) {
            let mut voiced = false;
            if let Some((bank, text, speaker)) = start.voice {
                // At the line's start, where the player has an area, the line's event takes the reverb preset of the
                // actor's place (`CCArea::GetReverbPresetAtPoint` CALL 0x007CF906, `SetReverbPresetName` CALL
                // 0x007CF913).
                let at = playing
                    .actors
                    .get(start.actor)
                    .and_then(|a| a.position.glam())
                    .unwrap_or(Vec3::ZERO);
                let reverb = f.shown.0.as_ref().map_or_else(String::new, |area| {
                    crate::audio::ambience::reverb_preset_at(
                        &area.reverb_preset,
                        area.triggers
                            .iter()
                            .map(|t| (t.kind, t.outline.as_slice(), t.reverb.as_str())),
                        Vec2::new(at.x, at.y),
                    )
                    .to_owned()
                });
                // A line cut's voice: in the conversation's slot, started in the call of its action's first run
                // (0x007CF9E9, or by the speaker's face), and ending the line's voice then (LineFinished once the voice
                // has played out).
                if let Some(key) = playing.line.clone() {
                    if playing.no_voice {
                        continue;
                    }
                    let now = f.time.elapsed_secs();
                    let Some(clip) = f.voices.voice(&bank, text, female) else {
                        dialogue.cut_is_silent(&key.0, key.1, now);
                        continue;
                    };
                    info!(
                        "line cut {}: voice {} ({:.2} s) at {:.2} s",
                        playing.name,
                        clip.name,
                        clip.seconds,
                        playing.player.time()
                    );
                    // Pending until it sounds: the speaker's face starts it (creature/face.rs), a speaker with none at
                    // once.
                    dialogue.cut_voice_until(&key.0, key.1, f32::INFINITY);
                    f.speak.write(crate::audio::Speak {
                        slot: crate::audio::VoiceSlot::Conversation,
                        clip,
                        speaker,
                        reverb,
                        keep_previous: None,
                    });
                    continue;
                }
                if let Some(clip) = f.voices.voice(&bank, text, female) {
                    info!(
                        "cutscene {}: voice {} at {:.2} s",
                        playing.name,
                        clip.name,
                        playing.player.time()
                    );
                    playing.voiced = Some(text);
                    playing.voice_heard = false;
                    voiced = true;
                    f.speak.write(crate::audio::Speak {
                        slot: crate::audio::VoiceSlot::Cutscene,
                        clip,
                        speaker,
                        reverb,
                        keep_previous: None,
                    });
                }
            }
            // A script's cut hands the line's text to the cutscene mode (`GameModeCutscene::SetSubtitle` 0x00691FF0,
            // CALL 0x007CFA94), with whether its voice plays; a line's cut hands it to the conversation, which shows
            // its own line.
            if playing.line.is_none() {
                subtitles.push(SubtitleChange::Set(start.text, voiced));
            }
        }
        // `ActionSpeakLine`'s update (0x007CFA94): once the line's voice is over, the cutscene mode's text is cleared
        // where it is still that line (`ClearSubtitle` 0x006920B0).
        let sounding = f.speaking.iter().any(|s| s.0 == crate::audio::VoiceSlot::Cutscene);
        if sounding {
            playing.voice_heard = true;
        } else if playing.voice_heard {
            playing.voice_heard = false;
            if playing.line.is_none() {
                subtitles.push(SubtitleChange::Clear(playing.voiced));
            }
        }
    }
    // The subtitle's changes, in the order the step's lines made them.
    for change in subtitles {
        let subtitle = seam::rules_mut(world)
            .conversation_state_mut()
            .cutscene_mode
            .subtitle_mut();
        match change {
            SubtitleChange::Set(text, voiced) => subtitle.set(text, voiced),
            SubtitleChange::Clear(voiced) => subtitle.clear(voiced),
        }
    }
    // The face actions whose first run fell in this frame's runs (`ActionAnimateFace::Update` 0x007CE9A0, asked for by
    // `start_actions`), by actor: the latest of each. Each is marked begun (+0x60, 0x007CEA3E) only once its face plays
    // below: one that cannot play (no player or no animation, 0x007CEA1E and 0x007CEA3C) is asked again while its
    // window holds.
    let mut faces_begun: Vec<(usize, usize, u32, f32, bool)> = Vec::new();
    for &(i, n) in &playing.face_requests {
        let x = &playing.cut.actors[i].actions[n];
        faces_begun.retain(|b| b.0 != i || b.3 > x.start);
        if !faces_begun.iter().any(|b| b.0 == i) {
            faces_begun.push((i, n, line_text(x), x.start, face_moves_head(x)));
        }
    }
    let mut faces_played: Vec<(usize, usize)> = Vec::new();
    // ActionChangeVisibility (0x007D44C0): `Actor::SetVisible` once for each live update the step made (core's
    // `set_visible_calls`), which runs or takes off the creature's effects where its model changes sides of the scene,
    // inside the call over the rules' game with the tables (exclusive).
    // The engine's actor has its model from its bind; one not prepared here yet keeps its calls for the frame it is.
    for i in 0..playing.actors.len() {
        if !playing.actors[i].prepared {
            continue;
        }
        for visible in std::mem::take(&mut playing.actors[i].set_visible_calls) {
            seam::with_tables(world, |game| {
                set_visible(game, &playing.cut.actors, i, &mut playing.actors[i], visible);
            });
        }
    }
    let Ok(mut f) = frame.get_mut(world) else {
        return;
    };
    // The light subset `SetModelPlace` (0x007CF450) set on the model, held by the figure until the cut lets it go.
    for acted in &playing.actors {
        if let (Some(entity), Some(held)) = (acted.entity, acted.subset.held) {
            f.commands
                .entity(entity)
                .try_insert(crate::render::lights::HeldSubset(held));
        }
        // The room `Actor::UpdateRoom` (0x007D06C0) gave the model of a figure of the cut's own, which nothing else
        // gives one.
        let own = acted.figure || acted.object.is_none();
        if let (Some(entity), Some(room), true) = (acted.entity, acted.room, own) {
            f.commands
                .entity(entity)
                .try_insert(crate::render::lights::HeldRoom(room));
        }
    }
    let live: Vec<Vec<(usize, f32, f32)>> = (0..playing.actors.len()).map(|i| playing.weights(i)).collect();
    // Whether the cut's clips' events fire (the player's +0x11B, `CutscenePlayer::Load` 0x007E1910): the file's field
    // 5012 as the reader takes it, on for any byte but 0 and where the file has none.
    let fires = playing.cut.clip_events;
    for (i, acted) in playing.actors.iter_mut().enumerate() {
        let Some(entity) = acted.entity.filter(|_| acted.prepared) else {
            continue;
        };
        if sought {
            // Inferred (#169): the seek's `ResetActions` (0x007D0B20) runs each action's slot 0xC,
            // ActionPlayAnimation's unread; taken as starting its clips again, so that the jump's span fires none of
            // their events.
            acted.heard.clear();
        }
        let Ok((mut at, player)) = f.actors.get_mut(entity) else {
            continue;
        };
        if playing.cut.actors[i]
            .actions
            .iter()
            .any(|x| x.kind.number() == CHANGE_VISIBILITY)
        {
            let hidden = acted.hidden;
            let mut e = f.commands.entity(entity);
            if hidden {
                e.try_insert(CutHidden);
            } else {
                e.try_remove::<CutHidden>();
            }
            // A figure has no script object for `show_active` to draw it by.
            if acted.figure {
                e.try_insert(if hidden {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                });
            }
        }
        // The actor's model's lights are marked priority when the model is set, and take the light actions' writes.
        f.commands
            .entity(entity)
            .try_insert(crate::render::vfx::lights::CutLight(acted.light));
        // A linked model is placed by its node ([`drive_links`]).
        if acted.link.is_none() {
            if let Some(p) = acted.position {
                at.translation = p.glam();
            }
            if let Some(q) = acted.orientation {
                at.rotation = q.glam();
            }
        }
        // A line's face the cut begins (ActionAnimateFace's first run, `Play(name, anim, 0, level, 0)` through the
        // player's slot 6): `PlayAnimation` stops whatever face it had first, whose pose eases out under the new one.
        if let Some(&(_, n, text, _, head_move)) = faces_begun.iter().find(|b| b.0 == i)
            && let Some(face) = crate::creature::face::named(&install, &format!("{text}_m"))
        {
            let level = i32::from(head_move);
            // A set without the animation still stops the face (PlayAnimation runs, its PlayAnim fails): not begun.
            let played = face.is_some();
            f.commands.entity(entity).queue_silenced(move |mut e: EntityWorldMut| {
                crate::creature::face::play_animation(&mut e, face, level);
            });
            if played {
                faces_played.push((i, n));
            }
        }
        // A seek leaves the face where it is: the action's seek path (`SeekAnimation` 0x00850BB0, called at 0x007CEAA9)
        // acts only in the player's state 5 (0x007CEA56), which `CutscenePlayer::Update` (0x007E3D30) enters only with
        // the +0x99 bit 4, set by none of the player's writers (the constructor, `Start`, `Skip`, `SetBlockingLoad`).
        let Some(mut player) = player else { continue };
        if acted.clips.is_empty() && acted.pose.is_none() && acted.entering.is_none() && acted.transition.is_none() {
            continue;
        }
        // The pose machinery takes what the weights leave, overlays not counted (+0x4E4, 0x007D62A3). Each clip is
        // played at the weight Bevy takes for its list's (an override clip's share of the pose:
        // `Sampling::layer_weight`).
        let mut playing_now: Vec<(AnimationNodeIndex, f32, f32, f32)> = Vec::new();
        let mut total = 0.0;
        for &(n, weight, clip_time) in &live[i] {
            if let Some(clip) = acted.clips.get(&n) {
                if !clip.overlay() {
                    total += weight;
                }
                playing_now.push((clip.node, clip.sampling.layer_weight(weight), clip_time, clip.length));
            }
        }
        // `UpdateFollowerAniHack` (0x007D6140) for an actor with a pose (+0x450): the entering clip, the transition
        // clip and the loop as core's step says
        // ([`paragon_core::conversation::cutscene::follower_ani_hack::follower_pose_step`]); a clip of no weight is
        // left unplayed. The loop's time goes to the creature's participant record (+0xC, 0x007D6601), where the next
        // line's actor takes it up.
        if playing.cut.actors[i].pose.is_some() {
            let step = paragon_core::conversation::cutscene::follower_ani_hack::follower_pose_step(
                playing.player.time(),
                &acted.state.pose,
                total,
            );
            let (enter, transition, idle) = match step {
                paragon_core::conversation::cutscene::follower_ani_hack::PoseStep::Before { enter } => {
                    (Some(enter), None, None)
                }
                paragon_core::conversation::cutscene::follower_ani_hack::PoseStep::Crossfade { enter, transition } => {
                    (enter, Some(transition), None)
                }
                paragon_core::conversation::cutscene::follower_ani_hack::PoseStep::Idle { idle } => {
                    (None, None, Some(idle))
                }
            };
            for (clip, played) in [
                (acted.entering, enter),
                (acted.transition, transition),
                (acted.pose, idle),
            ] {
                if let (Some(clip), Some((weight, time))) = (clip, played)
                    && weight > 0.0
                {
                    playing_now.push((clip.node, weight, time, clip.length));
                }
            }
            if let (Some((_, time)), Some(object)) = (idle, acted.object)
                && let Some(record) = dialogue.participants_mut().and_then(|p| p.pose_record(object))
            {
                record.time = time;
            }
        }
        let stale: Vec<AnimationNodeIndex> = player
            .playing_animations()
            .map(|(node, _)| *node)
            .filter(|node| !playing_now.iter().any(|played| played.0 == *node))
            .collect();
        for node in stale {
            // A clip of the cut's no longer covering the time is removed (`RemoveAnimationsNotCovering` 0x007D6080 ->
            // `RemoveAnimation` 0x007CE290): stopped through the creature's animation set ([`stop_clip`]); any other
            // node the player has is only stopped.
            match acted.stop_names.get(&node) {
                Some(name) => f.commands.queue(stop_clip(entity, name, node)),
                None => {
                    player.stop(node);
                }
            }
        }
        let mut set: Vec<(AnimationNodeIndex, f32, f32)> = Vec::with_capacity(playing_now.len());
        for (node, weight, clip_time, length) in playing_now {
            // The clip's play position as the tree keeps it (`Entry::SetTime` 0x00813670): its last pose at its length,
            // wrapping past it.
            let seek = paragon_core::animation::clip_time::seek_time(clip_time, length);
            if !player.is_playing_animation(node) {
                player.play(node);
            }
            if let Some(active) = player.animation_mut(node) {
                active.set_weight(weight).set_speed(0.0).set_seek_time(seek);
            }
            set.push((node, weight, seek));
        }
        let animating = !live[i].is_empty();
        let mapped = acted.object.is_some();
        for sound in hear_clips(entity, mapped, fires, animating, &acted.sounds, &set, &mut acted.heard) {
            f.clip_sounds.write(sound);
        }
    }
    playing.started.extend(faces_played);
    if playing.player.clock().has_ended() && !was_ended {
        info!("cutscene {} at its end ({:.2} s)", playing.name, playing.player.time());
    }
    // A script's cutscene ends at its last frame; a line's holds it.
    if over
        && playing.line.is_none()
        && let Some(done) = cutscenes.playing.take()
    {
        let finished = &mut cutscenes.finished;
        seam::with_scripts(world, |state, install, cache, talks| {
            finish(later, done, finished, state, install, cache, talks, area_shown);
        });
    }
}

/// A creature let go has its walker turned as it was left, and its animation back: a line cut's actor its pause; a
/// creature released (a [`ReleasePlay`](paragon_core::conversation::scene_objects::ReleasePlay) told, each release made
/// inside the call that let it go: a script cut's end, a conversation's participants) what its release asked
/// ([`release_rows`]): its current row applied again at once (`AnimBase::ReapplyCurrentAnimation` 0x00A5FDA0:
/// `SetCurrentAnimation(0, 1.0, 2.5, …)` then the row at -1.0, the weight set at once; looping, its last argument 1),
/// then the row `ReplayEffectAnimation` (0x006964D0) asks, at once (-1.0).
///
/// The system runs at the three places of the frame that make releases (the plugin's registrations), and each release
/// is played once, at the first of them after it is made: the releases told are drained from their buffer, since a
/// `MessageReader` at each place would have a cursor of its own and play each release at every place.
pub(crate) fn settle(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut told: ResMut<Messages<paragon_core::conversation::scene_objects::ReleasePlay>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    mut released: Query<(
        Entity,
        &Transform,
        Option<&mut AnimationPlayer>,
        Option<&mut ClipSet>,
        Option<&mut crate::scripting::performer::Performer>,
        Option<&mut crate::world::level::Walker>,
        Option<&Draws>,
        Has<Released>,
        Option<(
            &AnimationGraphHandle,
            &crate::world::level::ClipRest,
            &crate::world::level::ClipTree,
        )>,
    )>,
    ids: Query<&paragon_core::world::state::object_table::ObjectId>,
    mut bodies: crate::creature::clipset::RowsMut,
) {
    let mut shown: HashMap<u32, (paragon_core::conversation::scene_objects::ReleaseShown, Option<i32>)> =
        HashMap::default();
    // Taken three times a frame, nearly always none.
    for release in told.drain() {
        shown.insert(release.creature, (release.shown, release.current));
    }
    for (entity, at, player, transitions, performer, walker, object, cut_let_go, figure) in &mut released {
        let release = object
            .and_then(|draws| ids.get(draws.0).ok())
            .and_then(|id| shown.get(&id.0))
            .copied();
        if !cut_let_go && release.is_none() {
            continue;
        }
        if let Some(mut walker) = walker {
            walker.orientation = crate::vector::orientation_of(at.rotation);
            walker.path.clear();
            walker.next = 0;
            walker.speed = 0.0;
        }
        if let (Some(mut player), Some(mut transitions), Some(mut performer), Some(mut recorded)) =
            (player, transitions, performer, bodies.of_mut(entity))
        {
            player.stop_all();
            let now = recorded.current();
            let rows = release.map_or(vec![paragon_core::game::performing::PAUSE_ROW], |(s, before)| {
                release_rows(s, before, now)
            });
            for row in rows {
                let node = match figure {
                    Some((graph, rest, tree)) => crate::scripting::performer::clips::load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        *tree,
                        &mut performer,
                        row,
                    )
                    .map(|c| c.0),
                    None => performer.clips.get(&row).map(|c| c.0),
                }
                .or((row == paragon_core::game::performing::PAUSE_ROW).then_some(performer.pause));
                if let Some(node) = node {
                    transitions
                        .play(&mut recorded, &mut player, row, node, std::time::Duration::ZERO)
                        .repeat();
                }
            }
        }
        if cut_let_go {
            commands.entity(entity).try_remove::<Released>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::cutscene::playing::step_times;
    use crate::conversation::cutscene::tests_support::{
        ACTION_START, ACTION_STOP, CUT_RUN_TIME, POSE_LENGTH, POSE_START, STEP_END, acting, blank_actor, blank_kind,
        cut_of, play, timed,
    };
    use crate::conversation::cutscene::{Clip, SKIP_MARKER};
    use paragon_core::animation::clip_set::Sampling;
    use paragon_core::conversation::cutscene::actions::ActionKind;
    use paragon_core::world::state::object::ObjectType;
    use paragon_formats::cutscene::{Actor, Cutscene};

    #[test]
    fn cutscene_fog_override_uses_frame_space_once() {
        use crate::conversation::cutscene::picture::set_fog_override;
        use crate::render::frame_space::{srgb_to_linear_rgb, vanilla_gamma_enabled};
        use crate::render::render_path::{FogRecord, SetFogOverride};
        use paragon_formats::cutscene::Fog;

        let authored = Vec3::new(-0.0, 0.5, 2.0);
        let action = timed(
            Kind::SetFog(Fog {
                enabled: true,
                color: authored.to_array(),
                intensity: 0.5,
                cap: 0.75,
                zenith: 30.0,
            }),
            0.0,
            10.0,
        );
        let mut playing = play(cut_of(10.0, vec![acting(vec![action])]));
        let mut rules = paragon_core::world::World::default();
        assert!(matches!(
            update_player(&mut playing, 0.5, &mut rules),
            PlayerUpdate::Step { .. }
        ));
        let expected = if vanilla_gamma_enabled() {
            authored
        } else {
            srgb_to_linear_rgb(authored)
        };

        let mut app = App::new();
        app.add_message::<SetFogOverride>()
            .init_resource::<Cutscenes>()
            .add_systems(Update, set_fog_override);
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(playing);
        let sent = |app: &mut App| {
            app.world_mut()
                .resource_mut::<Messages<SetFogOverride>>()
                .drain()
                .collect::<Vec<_>>()
        };
        app.update();
        let [
            SetFogOverride(Some(FogRecord {
                colour,
                intensity,
                cap,
                zenith,
            })),
        ] = sent(&mut app)[..]
        else {
            panic!("expected one cutscene fog override");
        };
        assert_eq!(
            colour.to_array().map(f32::to_bits),
            expected.to_array().map(f32::to_bits)
        );
        assert_eq!((intensity, cap, zenith), (0.5, 0.75, 30.0));

        let mut cuts = app.world_mut().resource_mut::<Cutscenes>();
        update_player(cuts.playing.as_mut().unwrap(), 0.5, &mut rules);
        app.update();
        assert!(sent(&mut app).is_empty());
        app.world_mut().resource_mut::<Cutscenes>().playing = None;
        app.update();
        assert_eq!(sent(&mut app), [SetFogOverride(None)]);
    }

    /// `Actor::UpdateFollowerAniHack` (0x007D6140, from `UpdateBetweenCategories` 0x007D8610 at 0x007D863B): the
    /// transition clip's length is 0 until the actor's first update, so its end is no step time before it and start +
    /// length after. The transition is the bind's (`UpdatePoseTransition` 0x007CE490): another pose before names it.
    #[test]
    fn update_follower_ani_hack_0x007d6140_sets_the_pose_length_the_step_times_use() {
        let actor = Actor {
            pose: Some(1),
            previous_pose: Some(2),
            transition_delay: POSE_START,
            pose_speed: 1.0,
            // A kind `CreateAction` (0x007DDAA0) makes, so the list keeps it.
            actions: vec![timed(
                blank_kind(ActionKind::CameraFov as u8),
                ACTION_START,
                ACTION_STOP,
            )],
            ..blank_actor()
        };
        let mut playing = play(cut_of(CUT_RUN_TIME, vec![actor]));
        playing.actors[0].state.pose.update_pose_transition(None);
        playing.actors[0].on_graph = true;
        playing.actors[0].transition = Some(Clip {
            node: AnimationNodeIndex::default(),
            length: POSE_LENGTH,
            sampling: Sampling::Normal,
        });
        let before = step_times(&playing.cut, &playing.actors, f32::NEG_INFINITY, STEP_END);
        assert_eq!(before, [ACTION_START, ACTION_STOP, STEP_END]);
        playing.run_to(ACTION_STOP);
        let after = step_times(&playing.cut, &playing.actors, f32::NEG_INFINITY, STEP_END);
        assert_eq!(after, [ACTION_START, ACTION_STOP, POSE_START + POSE_LENGTH, STEP_END]);
    }

    /// A skip to a marker cuts short what plays (StopActions over every actor, 0x007E3D30): the voice (its face with
    /// it) and the sounds, the clock jumped; past the last marker the cut ends instead.
    #[test]
    fn a_skip_to_a_marker_stops_the_voice_and_sounds() {
        /// Fixture: the skip marker's start.
        const SEEK_MARKER: f32 = 5.0;
        /// Fixture: the cut's run time.
        const SEEK_RUN_TIME: f32 = 10.0;
        /// Fixture: the seconds of one update.
        const SEEK_FRAME: f32 = 0.1;
        use crate::audio::{Hush, VoiceSlot};
        let mut app = App::new();
        app.add_message::<crate::input::KeyMessage>()
            .add_message::<CutsceneSound>()
            .add_message::<crate::audio::music::MusicCommand>()
            .add_message::<Hush>()
            .init_resource::<crate::conversation::dialogue::DialogueInput>()
            .init_resource::<crate::ui::video::Movies>()
            .init_resource::<Cutscenes>()
            .add_systems(Update, skip);
        let marker = timed(blank_kind(SKIP_MARKER), SEEK_MARKER, 0.0);
        let cut = cut_of(SEEK_RUN_TIME, vec![acting(vec![marker])]);
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(play(cut));
        let stops = |app: &mut App| {
            let hushed: Vec<VoiceSlot> = app
                .world_mut()
                .resource_mut::<Messages<Hush>>()
                .drain()
                .map(|Hush(s)| s)
                .collect();
            let sounds = app
                .world_mut()
                .resource_mut::<Messages<CutsceneSound>>()
                .drain()
                .count();
            (hushed, sounds)
        };
        app.world_mut().resource_mut::<Cutscenes>().skip = true;
        app.update();
        // The skip only sets the clock's target (SeekToNextSkipMarker 0x007CF2E0); the stops are the update that goes
        // there (0x007E4306): not the first, which steps by none (0x007E43CC).
        assert_eq!(stops(&mut app), (vec![], 0));
        let mut cuts = app.world_mut().resource_mut::<Cutscenes>();
        let playing = cuts.playing.as_mut().unwrap();
        assert!(!playing.step(SEEK_FRAME));
        assert!(
            playing.step(SEEK_FRAME),
            "the second update goes to the marker and resets"
        );
        assert!(playing.player.time() >= SEEK_MARKER && !playing.player.clock().has_ended());
        assert!(!playing.shows_continue(), "a seek leaves +0x1B4 clear");
        // No marker left: the cut ends, and no stop of its own: its sounds are stopped as it is let go (each
        // ActionSound's destructor, 0x007D91A0, by the player's +0x1B4, which the skip set at 0x00691E32).
        app.world_mut().resource_mut::<Cutscenes>().skip = true;
        app.update();
        let cuts = app.world().resource::<Cutscenes>();
        let playing = cuts.playing.as_ref().unwrap();
        assert!(playing.player.is_over());
        assert!(playing.shows_continue(), "+0x1B4 set: the release stops the sounds");
        assert_eq!(stops(&mut app).1, 0);
    }

    /// The skip system with a script cut's player, as the cutscene mode gives `SkipCutsceneMessage` to it.
    fn skipping(cut: Option<Cutscene>) -> App {
        let mut app = App::new();
        app.add_message::<crate::input::KeyMessage>()
            .add_message::<crate::audio::music::MusicCommand>()
            .init_resource::<crate::conversation::dialogue::DialogueInput>()
            .init_resource::<crate::ui::video::Movies>()
            .init_resource::<Cutscenes>()
            .add_systems(Update, skip);
        app.world_mut().resource_mut::<Cutscenes>().playing = cut.map(play);
        app
    }

    /// 0x00691E32 then `CutscenePlayer::Skip` (0x00691E3F): a script cut with no marker skipped ends, and its +0x1B4 is
    /// set, so the release stops its sounds and cancels its faces' fades (0x007D9209, 0x007D9944), where a script cut's
    /// byte is otherwise clear; and the music hands back to `main`.
    #[test]
    fn a_script_cut_skipped_to_its_end_stops_its_sounds_as_it_is_let_go() {
        let mut app = skipping(Some(cut_of(10.0, vec![])));
        assert!(
            !app.world()
                .resource::<Cutscenes>()
                .playing
                .as_ref()
                .unwrap()
                .shows_continue(),
            "clear before the skip"
        );
        app.world_mut().write_message(crate::input::KeyMessage::SkipCutscene);
        app.update();
        let playing = app.world().resource::<Cutscenes>().playing.as_ref().unwrap();
        assert!(playing.player.is_over());
        assert!(playing.shows_continue());
        let music: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<crate::audio::music::MusicCommand>>()
            .drain()
            .collect();
        assert!(matches!(
            music.as_slice(),
            [crate::audio::music::MusicCommand::ReturnToMain]
        ));
    }

    /// 0x00691D98: with no cut's player the skip does nothing.
    #[test]
    fn a_skip_with_no_cutscene_does_nothing() {
        let mut app = skipping(None);
        app.world_mut().write_message(crate::input::KeyMessage::SkipCutscene);
        app.update();
        assert!(app.world().resource::<Cutscenes>().playing.is_none());
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<crate::audio::music::MusicCommand>>()
                .drain()
                .count(),
            0
        );
    }

    /// The walker's speed after the first of two settles in a frame, each frame.
    #[derive(Resource, Default)]
    struct Speeds(Vec<f32>);

    /// When a creature is released from a scene in a frame, the frame's first settle after the release shall give it
    /// back its walker in that frame, and the release shall be carried out once: a later settle of the frame, or the
    /// next frame's, finds nothing more of it. [`ReleaseLookAt` 0x007F2800, its clip played inside the call;
    /// `GameModeController::Update` 0x00641F90 makes releases at three places of the frame]
    #[test]
    fn a_release_is_settled_in_the_frame_it_is_made_and_once() {
        /// The frame whose rules release the creature.
        const RELEASE_FRAME: u32 = 2;
        /// The speed the creature walks at between settles, which a settle of its release stops.
        const WALKING: f32 = 1.0;

        use crate::world::level::Walker;
        use paragon_core::conversation::scene_objects::{ReleasePlay, ReleaseShown};
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut app = App::new();
        seam::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.insert_resource(crate::world::level::Install(install))
            .init_resource::<Assets<AnimationGraph>>()
            .init_resource::<Assets<AnimationClip>>()
            .init_resource::<crate::audio::creature_sound::ClipNames>()
            .init_resource::<crate::creature::anim::ClipCache>()
            .init_resource::<Speeds>();
        let id = {
            let w = seam::rules_mut(app.world_mut());
            let area = w.add(ObjectType::Area, "a", "a", w.module(), paragon_core::math::Vec3::ZERO);
            w.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO)
        };
        let drawing =
            crate::scripting::objects::spawn_drawing(app.world_mut(), id, (Transform::IDENTITY, Walker::default()));
        app.world_mut().get_mut::<Walker>(drawing).unwrap().speed = WALKING;
        let release = move |world: &mut World, mut frame: Local<u32>| {
            *frame += 1;
            if *frame == RELEASE_FRAME {
                seam::rules_mut(world).tell(ReleasePlay {
                    creature: id,
                    shown: ReleaseShown {
                        pause: true,
                        replay: None,
                    },
                    current: None,
                });
            }
        };
        let walk_again = |mut walkers: Query<&mut Walker>, mut speeds: ResMut<Speeds>| {
            for mut walker in &mut walkers {
                speeds.0.push(walker.speed);
                walker.speed = WALKING;
            }
        };
        app.add_systems(Update, (release, settle, walk_again, settle).chain());
        for _ in 0..=RELEASE_FRAME {
            app.update();
        }
        assert_eq!(app.world().resource::<Speeds>().0, [WALKING, 0.0, WALKING]);
        assert_eq!(
            app.world().get::<Walker>(drawing).unwrap().speed,
            WALKING,
            "not settled again"
        );
    }
}
