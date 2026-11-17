//! The cutscene's frame: its update, the skip, the settle after it.

use crate::conversation::cutscene::binding::set_visible;
use crate::conversation::cutscene::loading::finish;
use crate::conversation::cutscene::sounds::{hear_clips, stop_clip};
use crate::conversation::cutscene::{CHANGE_VISIBILITY, CutHidden, CutsceneSound, Cutscenes, Released};
use crate::creature::clipset::ClipSet;
use crate::scripting::{ScriptCache, ScriptObject, ScriptWorld};
use crate::vector::ToGlam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::conversation::cutscene::follower_ani_hack::release_rows;

/// The skip (or the remote control's): a script's cutscene to its next skip marker, else to its end, on
/// `SkipCutsceneMessage` (Escape, the cutscene mode's); a line's cut to its next skip marker, else its replies offered
/// at once, on `SkipDialogMessage` (Escape, the conversation mode's), for as long as the line's cut plays.
pub(super) fn skip(
    mut keys: MessageReader<crate::input::KeyMessage>,
    mut input: ResMut<crate::conversation::dialogue::DialogueInput>,
    mut cutscenes: ResMut<Cutscenes>,
    mut music: MessageWriter<crate::audio::music::MusicCommand>,
    mut movies: ResMut<crate::ui::video::Movies>,
    mut dialogue: Option<ResMut<crate::conversation::dialogue::open_conversation::Dialogue>>,
    mut offer: crate::conversation::dialogue::open_conversation::ReplyWorld,
) {
    let asked = std::mem::take(&mut cutscenes.skip);
    let (cut, dialog) = keys.read().fold((false, false), |(c, d), m| match m {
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
    // A line's cut plays (state 3) from its start to the next line, holding its last frame: the conversation's Skip asks it
    // for its next marker all that while, after the replies are offered too (0x0068DC9F). The remote control's skip (a given
    // 0) is the key's; while the cut holds the replies any choice given skips, as there is none to choose.
    let given = line
        && match input.0 {
            Some(0) => true,
            Some(_) => dialogue.as_ref().is_some_and(|d| d.cut_holds_replies()),
            None => false,
        };
    if given {
        input.0 = None;
    }
    if !(asked || pressed || given) {
        return;
    }
    let sought = match dialogue.as_mut().filter(|_| line) {
        // `HandleMessage_SkipDialogMessage` 0x0068DC10 (core's `Playing::handle_message_skip_dialog_message`): ignored within
        // the lockout, the cut never asked; a cut with no marker left has its player's +0x1B4 set (0x0068DCCE), the byte a
        // script cutscene's skip to its end sets too.
        Some(dialogue) => {
            use paragon_core::conversation::dialogue_mode::SkipDialog;
            let skip = dialogue.cut_skipped(&mut offer, &mut || playing.seek_marker());
            match skip {
                None | Some(SkipDialog::Ignored) => return,
                Some(SkipDialog::Sought) => true,
                Some(SkipDialog::Passed { cut_skipped, .. }) => {
                    playing.stop_on_release |= cut_skipped;
                    false
                }
            }
        }
        // A script cutscene's skip is `HandleMessage_SkipCutsceneMessage` (0x00691D60): with no marker left it also sets the
        // player's +0x1B4 and skips it to its end.
        None => playing.skip_cutscene(),
    };
    if sought {
        // The clock's next update goes to the marker and resets the actors (`update`).
        info!("cutscene {}: seeking to its next skip marker", playing.name);
        return;
    }
    // No marker left: the music hands back to `main` (SeekToNextSkipMarker 0x007CF2E0), from either skip (0x0068DCA8,
    // 0x00691E23).
    music.write(crate::audio::music::MusicCommand::ReturnToMain);
    // A line's Skip with no marker left offers the replies and takes a first empty one (`Dialogue::cut_skipped`, above).
    if !line {
        // A seek to a marker stops the cut's movie in its own step (`Playing::stop_movies`, ActionPlayMovie::Stop 0x007CE880);
        // a skip to the end, the cut let go at once, stops it here.
        movies.skip_cut(); // SeekToNextSkipMarker with none left, CALL 0x00691E23
        // Ended, the cut is let go as at its last frame, its sounds stopped by the +0x1B4 the skip set (`release`).
        info!("cutscene {} skipped to its end", playing.name);
    }
}

/// The clock moved on, the actors placed and their clips weighted; a script's cutscene finished at
/// its end. This is `GameModeCutscene::Update` (0x00692C60): the player's update, and when it answers false `MarkFinished`
/// (0x00691F40); else the focus room of the camera rig's place for the scene (light.rs, the host's room tracking) and a tick of the
/// area's sound objects (`AIUpdate`, slot 0x160, over the area's vector at +0x408: audio/ambience.rs, which runs in every
/// mode but loading); the bound objects `GameModeCutscene::HasActor` (0x00691EE0) answers for are `World::scene_bound`.
pub(super) fn update(
    mut commands: Commands,
    time: Res<Time>,
    install: Res<crate::world::level::Install>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    mut cutscenes: ResMut<Cutscenes>,
    mut actors: Query<(&mut Transform, Option<&mut AnimationPlayer>)>,
    mut movies: ResMut<crate::ui::video::Movies>,
    voices: Res<crate::audio::Voices>,
    (mut speak, mut clip_sounds): (
        MessageWriter<crate::audio::Speak>,
        MessageWriter<crate::audio::creature_sound::ClipSound>,
    ),
    mut sounds: MessageWriter<CutsceneSound>,
    speaking: Query<&crate::audio::Speaking>,
    mut dialogue: ResMut<crate::conversation::dialogue::open_conversation::Dialogue>,
    shown: Res<crate::world::level::AreaToShow>,
    mut hush: MessageWriter<crate::audio::Hush>,
) {
    let Some(playing) = cutscenes.playing.as_mut() else {
        return;
    };
    // A cut with a movie of its own plays the movie in its place with no step (state 2, 0x007E421A-0x007E427E); from its next
    // update on the player answers false (state 7, 0x007E458F), which finishes a script's cutscene (`MarkFinished` 0x00691F40)
    // and which the dialogue mode ignores (0x0068DF79).
    if let Some(plays) = paragon_core::conversation::cutscene::cut_player::update_cut_movie(
        &playing.cut.movie,
        &mut playing.ending,
        &mut world.0,
    ) {
        if plays {
            info!("cutscene {}: plays its movie {}", playing.name, playing.cut.movie);
        } else if playing.line.is_none()
            && let Some(done) = cutscenes.playing.take()
        {
            finish(
                &mut commands,
                done,
                &mut world,
                &install.0,
                &mut cache,
                talks.as_deref(),
                shown.0.is_some(),
            );
        }
        return;
    }
    let was_ended = playing.clock.ended;
    let sought = playing.step(time.delta_secs());
    if sought {
        // The clock went forward to a skip marker: `ResetActions` runs on every actor and the voice state (+0xE8) is cleared
        // (0x007E4306 not taken, 0x007E4337, 0x007E4377), cutting short a voice (its face with it: ActionSpeakLine::Stop 0x007CE660), a sound (ActionSound::Stop 0x007CD2D0) and a movie (ActionPlayMovie::Stop 0x007CE880, `Playing::stop_movies` in the step: the seek runs in state 3, not the state 5 its test at 0x007CE8B6 lets off).
        hush.write(crate::audio::Hush(if playing.line.is_some() {
            crate::audio::VoiceSlot::Conversation
        } else {
            crate::audio::VoiceSlot::Cutscene
        }));
        sounds.write(CutsceneSound::StopAll);
        info!("cutscene {} skipped to {:.2} s", playing.name, playing.clock.t);
    }
    // A movie action's Stop ran (0x007CE880: at its length, ActionPlayMovie::Update 0x007CE867, or by a seek's ResetActions):
    // the player is stopped (its slot +0x18, 0x007CE8CF) before what the step started after it is queued, and the OnMovie
    // ducking's stops go to the sounds.
    if !playing.movie_stops.is_empty() {
        movies.skip_cut();
        world.0.interface.sounds.append(&mut playing.movie_stops);
    }
    // Its movies (APBM) go to the player, its spoken lines (ASLN) to the voices.
    for request in playing.movie_requests.drain(..) {
        info!(
            "cutscene {}: movie {} at {:.2} s",
            playing.name, request.name, playing.clock.t
        );
        movies.push(request);
    }
    for path in playing.engine_sounds.drain(..) {
        sounds.write(CutsceneSound::Engine { path });
    }
    for (path, actor) in playing.sound_requests.drain(..) {
        info!("cutscene {}: sound {path} at {:.2} s", playing.name, playing.clock.t);
        sounds.write(CutsceneSound::Play { path, actor });
    }
    // ActionSpeakLine's CALL to BuildVoiceOverName, 0x007DC329.
    let female = paragon_core::conversation::voice::voice_female(&world.0);
    let requests = std::mem::take(&mut playing.voice_requests);
    for (bank, text, speaker, actor) in requests {
        // At the line's start, where the player has an area, the line's event takes the reverb preset of the actor's place
        // (`CCArea::GetReverbPresetAtPoint` CALL 0x007CF906, `SetReverbPresetName` CALL 0x007CF913).
        let at = playing
            .actors
            .get(actor)
            .and_then(|a| a.position.glam())
            .unwrap_or(Vec3::ZERO);
        let reverb = shown.0.as_ref().map_or_else(String::new, |area| {
            crate::audio::ambience::reverb_preset_at(
                &area.reverb_preset,
                area.triggers
                    .iter()
                    .map(|t| (t.kind, t.outline.as_slice(), t.reverb.as_str())),
                Vec2::new(at.x, at.y),
            )
            .to_owned()
        });
        // A line cut's voice: in the conversation's slot, started in the call of its action's first run (0x007CF9E9, or by the speaker's face), and ending the line's
        // voice then (LineFinished once the voice has played out).
        if let Some(key) = playing.line.clone() {
            if playing.no_voice {
                continue;
            }
            let now = time.elapsed_secs();
            let Some(clip) = voices.voice(&bank, text, female) else {
                dialogue.cut_is_silent(&key.0, key.1, now);
                continue;
            };
            info!(
                "line cut {}: voice {} ({:.2} s) at {:.2} s",
                playing.name, clip.name, clip.seconds, playing.clock.t
            );
            // Pending until it sounds: the speaker's face starts it (creature/face.rs), a speaker with none at once.
            dialogue.cut_voice_until(&key.0, key.1, f32::INFINITY);
            speak.write(crate::audio::Speak {
                slot: crate::audio::VoiceSlot::Conversation,
                clip,
                speaker,
                reverb,
                keep_previous: None,
            });
            continue;
        }
        if let Some(clip) = voices.voice(&bank, text, female) {
            info!(
                "cutscene {}: voice {} at {:.2} s",
                playing.name, clip.name, playing.clock.t
            );
            playing.voiced = Some(text);
            playing.voice_heard = false;
            speak.write(crate::audio::Speak {
                slot: crate::audio::VoiceSlot::Cutscene,
                clip,
                speaker,
                reverb,
                keep_previous: None,
            });
        }
    }
    // `ActionSpeakLine`'s update (0x007CFA94): once the line's voice is over, the cutscene GUI's text is cleared where it
    // is still that line (0x006920B0).
    let sounding = speaking.iter().any(|s| s.0 == crate::audio::VoiceSlot::Cutscene);
    if sounding {
        playing.voice_heard = true;
    } else if playing.voice_heard {
        playing.voice_heard = false;
        playing.voice_ended = playing.voiced;
    }
    // The face actions whose first run fell in this frame's runs (`ActionAnimateFace::Update` 0x007CE9A0, asked for by
    // `start_actions`), by actor: the latest of each. Each is marked begun (+0x60, 0x007CEA3E) only once its face plays below:
    // one that cannot play (no player or no animation, 0x007CEA1E and 0x007CEA3C) is asked again while its window holds.
    let mut faces_begun: Vec<(usize, usize, u32, f32, bool)> = Vec::new();
    for &(i, n) in &playing.face_requests {
        let x = &playing.cut.actors[i].actions[n];
        faces_begun.retain(|b| b.0 != i || b.3 > x.start);
        if !faces_begun.iter().any(|b| b.0 == i) {
            faces_begun.push((i, n, x.text, x.start, x.fa_head_move));
        }
    }
    let mut faces_played: Vec<(usize, usize)> = Vec::new();
    // ActionChangeVisibility (0x007D44C0): `Actor::SetVisible` once for each live update the step made (core's
    // `set_visible_calls`), which runs or takes off the creature's effects where its model changes sides of the scene.
    // The engine's actor has its model from its bind; one not prepared here yet keeps its calls for the frame it is.
    for i in 0..playing.actors.len() {
        if !playing.actors[i].prepared {
            continue;
        }
        for visible in std::mem::take(&mut playing.actors[i].set_visible_calls) {
            set_visible(&mut world.0, &playing.cut.actors, i, &mut playing.actors[i], visible);
        }
    }
    // The light subset `SetModelPlace` (0x007CF450) set on the model, held by the figure until the cut lets it go.
    for acted in &playing.actors {
        if let (Some(entity), Some(held)) = (acted.entity, acted.subset.held) {
            commands
                .entity(entity)
                .try_insert(crate::render::figure_light::HeldSubset(held));
        }
        // The room `Actor::UpdateRoom` (0x007D06C0) gave the model of a figure of the cut's own, which nothing else gives one.
        let own = acted.figure || acted.object.is_none();
        if let (Some(entity), Some(room), true) = (acted.entity, acted.room, own) {
            commands
                .entity(entity)
                .try_insert(crate::render::figure_light::HeldRoom(room));
        }
    }
    let live: Vec<Vec<(usize, f32, f32)>> = (0..playing.actors.len()).map(|i| playing.weights(i)).collect();
    let fires = paragon_core::conversation::cutscene::cut_player::load_fires_clip_events(playing.cut.clip_events);
    for (i, acted) in playing.actors.iter_mut().enumerate() {
        let Some(entity) = acted.entity.filter(|_| acted.prepared) else {
            continue;
        };
        if sought {
            // Inferred (#169): the seek's `ResetActions` (0x007D0B20) runs each action's slot 0xC, ActionPlayAnimation's
            // unread; taken as starting its clips again, so that the jump's span fires none of their events.
            acted.heard.clear();
        }
        let Ok((mut at, player)) = actors.get_mut(entity) else {
            continue;
        };
        if playing.cut.actors[i]
            .actions
            .iter()
            .any(|x| x.kind_type == CHANGE_VISIBILITY)
        {
            let hidden = acted.hidden;
            let mut e = commands.entity(entity);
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
        commands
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
        // A line's face the cut begins (ActionAnimateFace's first run, `Play(name, anim, 0, level, 0)` through the player's slot
        // 6): `PlayAnimation` stops whatever face it had first, whose pose eases out under the new one.
        if let Some(&(_, n, text, _, head_move)) = faces_begun.iter().find(|b| b.0 == i)
            && let Some(face) = crate::creature::face::named(&install.0, &format!("{text}_m"))
        {
            let level = i32::from(head_move);
            // A set without the animation still stops the face (PlayAnimation runs, its PlayAnim fails): not begun.
            let played = face.is_some();
            commands.entity(entity).queue_silenced(move |mut e: EntityWorldMut| {
                crate::creature::face::play_animation(&mut e, face, level)
            });
            if played {
                faces_played.push((i, n));
            }
        }
        // A seek leaves the face where it is: the action's seek path (`SeekAnimation` 0x00850BB0, called at 0x007CEAA9) acts only
        // in the player's state 5 (0x007CEA56), which `CutscenePlayer::Update` (0x007E3D30) enters only with the +0x99 bit 4,
        // set by none of the player's writers (the constructor, `Start`, `Skip`, `SetBlockingLoad`).
        let Some(mut player) = player else { continue };
        if acted.clips.is_empty() && acted.pose.is_none() && acted.entering.is_none() && acted.transition.is_none() {
            continue;
        }
        // The pose machinery takes what the weights leave, overlays not counted (+0x4E4, 0x007D62A3). Each clip is played at the
        // weight Bevy takes for its list's (an override clip's share of the pose: `Sampling::layer_weight`).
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
        // `UpdateFollowerAniHack` (0x007D6140) for an actor with a pose (+0x450): the entering clip, the transition clip and
        // the loop as core's step says ([`paragon_core::conversation::cutscene::follower_ani_hack::follower_pose_step`]); a clip of no weight is left unplayed. The loop's time
        // goes to the creature's participant record (+0xC, 0x007D6601), where the next line's actor takes it up.
        if playing.cut.actors[i].pose.is_some() {
            let step = paragon_core::conversation::cutscene::follower_ani_hack::follower_pose_step(
                playing.clock.t,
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
        let wanted: Vec<AnimationNodeIndex> = playing_now.iter().map(|p| p.0).collect();
        let stale: Vec<AnimationNodeIndex> = player
            .playing_animations()
            .map(|(node, _)| *node)
            .filter(|node| !wanted.contains(node))
            .collect();
        for node in stale {
            // A clip of the cut's no longer covering the time is removed (`RemoveAnimationsNotCovering` 0x007D6080 ->
            // `RemoveAnimation` 0x007CE290): stopped through the creature's animation set ([`stop_clip`]); any other node
            // the player has is only stopped.
            match acted.stop_names.get(&node) {
                Some(name) => stop_clip(&mut commands, entity, name, node),
                None => {
                    player.stop(node);
                }
            }
        }
        let mut set: Vec<(AnimationNodeIndex, f32, f32)> = Vec::with_capacity(playing_now.len());
        for (node, weight, clip_time, length) in playing_now {
            // A clip past its length wraps (inferred in the reading).
            let seek = if length > 0.0 {
                clip_time.rem_euclid(length)
            } else {
                clip_time
            };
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
            clip_sounds.write(sound);
        }
    }
    playing.started.extend(faces_played);
    if playing.clock.ended && !was_ended {
        info!("cutscene {} at its end ({:.2} s)", playing.name, playing.clock.t);
    }
    // A script's cutscene ends at its last frame; a line's holds it.
    if playing.clock.ended
        && playing.line.is_none()
        && let Some(done) = cutscenes.playing.take()
    {
        finish(
            &mut commands,
            done,
            &mut world,
            &install.0,
            &mut cache,
            talks.as_deref(),
            shown.0.is_some(),
        );
    }
}

/// A creature let go has its walker turned as it was left, and its animation back: a line cut's actor its pause; a creature
/// released (`World::release_shown`, each release made inside the call that let it go: a script cut's end, a conversation's
/// participants) what its release asked ([`release_rows`]): its current row applied again at once
/// (`AnimBase::ReapplyCurrentAnimation` 0x00A5FDA0: `SetCurrentAnimation(0, 1.0, 2.5, …)` then the row at -1.0, the weight set
/// at once; looping, its last argument 1), then the row `ReplayEffectAnimation` (0x006964D0) asks, at once (-1.0).
pub(crate) fn settle(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    mut released: Query<(
        Entity,
        &Transform,
        Option<&mut AnimationPlayer>,
        Option<&mut ClipSet>,
        Option<&mut crate::scripting::performer::Performer>,
        Option<&mut crate::world::level::Walker>,
        Option<&ScriptObject>,
        Has<Released>,
        Option<(
            &AnimationGraphHandle,
            &crate::world::level::ClipRest,
            &crate::world::level::ClipTree,
        )>,
    )>,
) {
    let mut shown: HashMap<u32, (paragon_core::conversation::scene_objects::ReleaseShown, Option<i32>)> =
        HashMap::default();
    for (object, s, before) in std::mem::take(&mut world.0.release_shown) {
        shown.insert(object, (s, before));
    }
    for (entity, at, player, transitions, performer, walker, object, cut_let_go, figure) in &mut released {
        let release = object.and_then(|o| shown.get(&o.0)).copied();
        if !cut_let_go && release.is_none() {
            continue;
        }
        if let Some(mut walker) = walker {
            walker.orientation = crate::vector::orientation_of(at.rotation);
            walker.path.clear();
            walker.next = 0;
            walker.speed = 0.0;
        }
        if let (Some(mut player), Some(mut transitions), Some(mut performer)) = (player, transitions, performer) {
            player.stop_all();
            let now = transitions.row();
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
                        tree,
                        &mut performer,
                        row,
                    )
                    .map(|c| c.0),
                    None => performer.clips.get(&row).map(|c| c.0),
                }
                .or((row == paragon_core::game::performing::PAUSE_ROW).then_some(performer.pause));
                if let Some(node) = node {
                    transitions
                        .play(&mut player, row, node, std::time::Duration::ZERO)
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
        ACTION_START, ACTION_STOP, CUT_RUN_TIME, POSE_LENGTH, POSE_START, STEP_END,
    };
    use crate::conversation::cutscene::{Clip, Playing, SKIP_MARKER};
    use daolib_sys::{Cutscene, CutsceneAction, CutsceneActor};
    use paragon_core::animation::clip_set::Sampling;
    use paragon_core::conversation::cutscene::actions::ActionKind;

    /// `Actor::UpdateFollowerAniHack` (0x007D6140, from `UpdateBetweenCategories` 0x007D8610 at 0x007D863B): the transition clip's
    /// length is 0 until the actor's first update, so its end is no step time before it and start + length after. The
    /// transition is the bind's (`UpdatePoseTransition` 0x007CE490): another pose before names it.
    #[test]
    fn update_follower_ani_hack_0x007d6140_sets_the_pose_length_the_step_times_use() {
        let actor = CutsceneActor {
            pose: Some(1),
            previous_pose: Some(2),
            transition_delay: POSE_START,
            pose_speed: 1.0,
            // A kind `CreateAction` (0x007DDAA0) makes, so the list keeps it.
            actions: vec![CutsceneAction {
                kind_type: ActionKind::CameraFov as u8,
                start: ACTION_START,
                stop: ACTION_STOP,
                ..Default::default()
            }],
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: CUT_RUN_TIME,
            actors: vec![actor],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.actors[0].state.pose.update_pose_transition(None);
        playing.actors[0].on_graph = true;
        playing.actors[0].transition = Some(Clip {
            node: AnimationNodeIndex::default(),
            length: POSE_LENGTH,
            sampling: Sampling::Normal,
        });
        let before = step_times(&playing.cut, &playing.actors, false, f32::NEG_INFINITY, STEP_END);
        assert_eq!(before, [ACTION_START, ACTION_STOP, STEP_END]);
        playing.run_to(ACTION_STOP);
        let after = step_times(&playing.cut, &playing.actors, false, f32::NEG_INFINITY, STEP_END);
        assert_eq!(after, [ACTION_START, ACTION_STOP, POSE_START + POSE_LENGTH, STEP_END]);
    }

    /// A script cutscene showing line 7, its voice playing (`hasVO`, the speak-line action's +0x49) or not, as
    /// `ActionSpeakLine::Update` (0x007CF840) hands it to `GameModeCutscene::SetSubtitle` (0x00691FF0).
    #[cfg(feature = "gui")]
    fn showing_line(voiced: bool) -> Cutscenes {
        let mut playing = Playing::new("t".into(), Cutscene::default(), (Vec3::ZERO, Quat::IDENTITY), None);
        playing.subtitle = Some(7);
        playing.voiced = voiced.then_some(7);
        Cutscenes {
            playing: Some(playing),
            skip: false,
        }
    }

    /// 0x0069202D not taken: a voiced line with the subtitles option below 1 gives the GUI the empty text (0xADEF14).
    #[cfg(feature = "gui")]
    #[test]
    fn set_subtitle_hides_a_voiced_line_below_level_one() {
        assert_eq!(showing_line(true).subtitle(0), None);
    }

    /// The JG at 0x0069202D: a voiced line with the option at 1 or above shows its text.
    #[cfg(feature = "gui")]
    #[test]
    fn set_subtitle_shows_a_voiced_line_at_level_one_or_more() {
        assert_eq!(showing_line(true).subtitle(1), Some(7));
        assert_eq!(showing_line(true).subtitle(2), Some(7));
    }

    /// The JZ at 0x0069201B: a line with no voice shows its text whatever the option.
    #[cfg(feature = "gui")]
    #[test]
    fn set_subtitle_shows_a_line_with_no_voice_at_any_level() {
        for level in [-1, 0, 1, 2] {
            assert_eq!(showing_line(false).subtitle(level), Some(7));
        }
    }

    /// TEST EAX,EAX / JG at 0x0069202B: the option shows a voiced line only above 0; 0 and a negative value hide it.
    #[cfg(feature = "gui")]
    #[test]
    fn set_subtitle_shows_a_voiced_line_only_above_zero() {
        assert_eq!(showing_line(true).subtitle(-1), None);
        assert_eq!(showing_line(true).subtitle(0), None);
        assert_eq!(showing_line(true).subtitle(1), Some(7));
    }

    /// hasVO is the voice of the line shown: a voice started for an earlier line does not hide a later, unvoiced one.
    #[cfg(feature = "gui")]
    #[test]
    fn set_subtitle_reads_the_voice_of_the_line_it_is_given() {
        let mut cuts = showing_line(true);
        cuts.playing.as_mut().unwrap().subtitle = Some(8);
        assert_eq!(cuts.subtitle(0), Some(8));
    }

    /// 0x006920EF: once the line's voice is over (`ActionSpeakLine::Update` 0x007CF840), its text clears what still shows it.
    #[cfg(feature = "gui")]
    #[test]
    fn clear_subtitle_clears_the_line_still_shown_once_its_voice_ends() {
        let mut cuts = showing_line(false);
        assert_eq!(cuts.subtitle(1), Some(7), "shown while its voice plays");
        cuts.playing.as_mut().unwrap().voice_ended = Some(7);
        assert_eq!(cuts.subtitle(1), None);
        assert_eq!(cuts.subtitle(0), None);
    }

    /// The JZ at 0x006920F6: an earlier line's voice ending leaves the later line shown.
    #[cfg(feature = "gui")]
    #[test]
    fn clear_subtitle_leaves_a_later_line_shown() {
        let mut cuts = showing_line(false);
        let playing = cuts.playing.as_mut().unwrap();
        playing.subtitle = Some(8);
        playing.voice_ended = Some(7);
        assert_eq!(cuts.subtitle(1), Some(8));
    }

    /// `~ActionSpeakLine` (0x007D9760) clears its line's text as the cut is let go: once the cut is gone, nothing shows.
    #[cfg(feature = "gui")]
    #[test]
    fn clear_subtitle_as_the_cut_is_let_go() {
        let mut cuts = showing_line(false);
        assert_eq!(cuts.subtitle(1), Some(7));
        cuts.playing.take();
        assert_eq!(cuts.subtitle(1), None);
    }

    /// A skip to a marker cuts short what plays (StopActions over every actor, 0x007E3D30): the voice (its face with it) and
    /// the sounds, the clock jumped; past the last marker the cut ends instead.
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
        let marker = CutsceneAction {
            kind_type: SKIP_MARKER,
            start: SEEK_MARKER,
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: SEEK_RUN_TIME,
            actors: vec![CutsceneActor {
                actions: vec![marker],
                ..Default::default()
            }],
            ..Default::default()
        };
        app.world_mut().resource_mut::<Cutscenes>().playing =
            Some(Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None));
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
        // The skip only sets the clock's target (SeekToNextSkipMarker 0x007CF2E0); the stops are the update that goes there
        // (0x007E4306): not the first, which steps by none (0x007E43CC).
        assert_eq!(stops(&mut app), (vec![], 0));
        let mut cuts = app.world_mut().resource_mut::<Cutscenes>();
        let playing = cuts.playing.as_mut().unwrap();
        assert!(!playing.step(SEEK_FRAME));
        assert!(
            playing.step(SEEK_FRAME),
            "the second update goes to the marker and resets"
        );
        assert!(playing.clock.t >= SEEK_MARKER && !playing.clock.ended);
        assert!(!playing.shows_continue(), "a seek leaves +0x1B4 clear");
        // No marker left: the cut ends, and no stop of its own: its sounds are stopped as it is let go (each ActionSound's
        // destructor, 0x007D91A0, by the player's +0x1B4, which the skip set at 0x00691E32).
        app.world_mut().resource_mut::<Cutscenes>().skip = true;
        app.update();
        let cuts = app.world().resource::<Cutscenes>();
        let playing = cuts.playing.as_ref().unwrap();
        assert!(playing.clock.ended);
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
        app.world_mut().resource_mut::<Cutscenes>().playing =
            cut.map(|c| Playing::new("t".into(), c, (Vec3::ZERO, Quat::IDENTITY), None));
        app
    }

    /// 0x00691E32 then `CutscenePlayer::Skip` (0x00691E3F): a script cut with no marker skipped ends, and its +0x1B4 is set,
    /// so the release stops its sounds and cancels its faces' fades (0x007D9209, 0x007D9944), where a script cut's byte is
    /// otherwise clear; and the music hands back to `main`.
    #[test]
    fn a_script_cut_skipped_to_its_end_stops_its_sounds_as_it_is_let_go() {
        let mut app = skipping(Some(Cutscene {
            run_time: 10.0,
            ..Default::default()
        }));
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
        assert!(playing.clock.ended);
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
}
