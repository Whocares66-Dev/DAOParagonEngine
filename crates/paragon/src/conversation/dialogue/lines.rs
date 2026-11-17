//! A conversation's lines played: advanced, chosen, voiced, an entry ended.

use crate::audio::{Hush, Speak, VoiceSlot, Voices};
use crate::conversation::dialogue::DialogueInput;
use crate::conversation::dialogue::barks::{Bark, BarkClearer, BarkOut, BarkStart, BarkVoice, begin_bark};
use crate::conversation::dialogue::open_conversation::{Dialogue, RepliesHeld, close, with_run};
use crate::conversation::dialogue::rules_host::{Installed, LineRef, Runner};
use crate::conversation::dialogue::starting::arrive;
use crate::conversation::dialogue::talks::{Talks, dialog_tags, lines_of, voice_of};
use crate::scripting::{ScriptCache, ScriptObject, ScriptWorld};
use bevy::prelude::*;
use daolib_sys::{Conversation, ConversationLine};
use paragon_core::conversation as rules;
use paragon_core::conversation::participants::erase;
use std::collections::HashSet;

/// The interface's tree, which hears of a reply chosen; nothing in a build without the interface.
#[cfg(feature = "gui")]
type InterfaceTree<'w> = Option<Res<'w, crate::ui::gui::SharedTree>>;
#[cfg(not(feature = "gui"))]
type InterfaceTree<'w> = std::marker::PhantomData<&'w ()>;

/// A conversation's voice began to sound (its speaker's face started it, 0x00850FB0, or no face did): the line's voice ends its
/// length after, where the line was waiting for it to begin.
pub(super) fn voice_began(
    mut began: MessageReader<crate::audio::VoiceBegan>,
    mut dialogue: ResMut<Dialogue>,
    time: Res<Time>,
) {
    for b in began.read().filter(|b| b.slot == VoiceSlot::Conversation) {
        dialogue.voice_began(time.elapsed_secs(), b.seconds);
    }
}

pub(super) fn line(c: &Conversation, i: u32) -> Option<&ConversationLine> {
    c.lines.get(i as usize).and_then(Option::as_ref)
}

/// `Conversation::Advance` (0x007F1910) from the NPC line `cur`, by the reply taken or none (−1): the NPC line it plays
/// next, or none where it answers false (the caller ends the conversation: TakeReply's MarkFinished 0x0068DBD5, the
/// ambient manager's end of the bark):
/// 1. `cur`'s switches after it (phase 1, 0x007F0620(cur, 1) at 0x007F1939);
/// 2. no reply, not ambient: `cur`'s own NPC children are searched (0x007F197E → 0x007F199F), no reply acted;
///    no reply, ambient: its first available reply child (FirstAvailableReply 0x007F11F0) taken, none answering false,
///    and Advance starts again (0x007F1974 → 0x007F1920) with `cur` unchanged, so its switches after it apply twice;
/// 3. a reply: recorded as spoken (Visibility 2 then 1, 0x007F1700, 0x007F1640), then its action; one that cannot be run
///    answers false at once (0x007F199D), what was recorded staying recorded;
/// 4. the first available NPC child of the reply (FirstAvailable 0x007F1100 at 0x007F19B9), which the caller plays.
///
/// The reply's own switches are never applied: Advance calls `ApplyLineActiveSwitches` for `cur` (+0x38) alone. The rule
/// is core's `advance`; this is its glue.
pub(super) fn advance(
    run: &mut Runner<'_>,
    c: &Conversation,
    once: &mut HashSet<u32>,
    cur: u32,
    reply: Option<u32>,
    ambient: bool,
) -> Option<u32> {
    rules::advance(
        &mut run.world.0,
        &mut *run.scripts,
        run.owner,
        &lines_of(c),
        once,
        run.passed,
        cur,
        reply,
        ambient,
    )
}

/// A bark's entry gone (`EndEntry(entry, flag)` 0x006FF020, its conversation's end action run by the caller): the speaker's
/// voice stopped, its face easing to rest or, with `cancel_fade`, at rest at once (`AnimBase::StopVoice(1, flag)` at
/// 0x006FF0B0), and the entry gone. Its line's floaty goes with it (`RemoveFloaty` at 0x006FF080): core's
/// `FloatyLayer::end_entries`, for each entry no longer there. The voice bank's unload after it
/// (`SoundManager::UnloadProject` at 0x006FF0DD) frees what Paragon reads per line, so nothing is left to unload.
/// Then the look-ats a line of it set (`PlayLine` 0x006FE7F6, 0x006FE808) are cleared on its `owner`, the entry's key, and
/// on its conversation's `other` party (0x006FF10D, 0x006FF12E: core's `end_entry_look_ats`), and its conversation deleted
/// (`~Conversation` 0x007F0F50 at 0x006FF148, its end action run by the caller) puts back the look-at of each of its
/// `participants` (core's `conversation_end_look_ats`; a bark binds none, so its release frees nothing).
pub(super) fn end_entry(
    commands: &mut Commands,
    voice: &mut BarkVoice<'_>,
    world: &mut paragon_core::world::World,
    entity: Entity,
    bark: &Bark,
    cancel_fade: bool,
) {
    if cancel_fade {
        voice.cancel.write(crate::audio::CancelFadeOut(VoiceSlot::Bark(entity)));
    }
    voice.hush.write(Hush(VoiceSlot::Bark(entity)));
    let (owner, other) = bark.look_ats();
    rules::end_entry_look_ats(world, owner, other);
    rules::conversation_end_look_ats(world, &bark.participants);
    commands.entity(entity).despawn();
}

/// The keys' messages through the conversation mode's group (input.rs; `Input::RegisterActions` 0x006E30D0's fixed
/// bindings): 1 to 6 `SelectResponseMessage 0..5`, a reply chosen; Escape `SkipDialogMessage`, the line skipped (Space
/// is the pause's, as in the game).
pub(super) fn choose(
    time: Res<Time>,
    mut keys: MessageReader<crate::input::KeyMessage>,
    mut input: ResMut<DialogueInput>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    talks: Res<Talks>,
    mut dialogue: ResMut<Dialogue>,
    held: Res<RepliesHeld>,
    mut commands: Commands,
    voices: Res<Voices>,
    mut speak: MessageWriter<Speak>,
    mut rows: MessageWriter<crate::scripting::performer::play_rows::PlayRow>,
    barks: Query<(Entity, &Bark)>,
    // (one parameter: a system takes sixteen at most)
    (faces, cutscenes, mut bark_voice, tree): (
        Query<(&ScriptObject, &crate::creature::face::FacePlay)>,
        Option<Res<crate::conversation::cutscene::Cutscenes>>,
        BarkVoice,
        InterfaceTree,
    ),
    mut tags: Local<Vec<(String, String)>>,
) {
    // This frame's keys, read whatever happens below: a message left unread would be taken a frame late.
    let (mut skipped, mut response) = (false, None);
    for m in keys.read() {
        match *m {
            crate::input::KeyMessage::SkipDialog => skipped = true,
            crate::input::KeyMessage::SelectResponse(n) => response = Some(usize::from(n)),
            _ => {}
        }
    }
    let dialogue = &mut *dialogue;
    let Some(playing) = dialogue.0.as_mut() else { return };
    let dt = time.delta_secs();
    let owner = playing.owner;
    let mut scripts = Installed {
        install: &install.0,
        cache: &mut cache,
        talks: Some(&talks),
    };
    let mut run = Runner {
        world: &mut world,
        scripts: &mut scripts,
        talks: &talks,
        owner,
        passed: playing.passed,
    };
    // A line's cut holding its replies: nothing is chosen until they are offered (its skip is the cut's, cutscene.rs, and its
    // finish offers them, `cut_finished`), and the lockout (0x0068DE0C) and the line's timer run down as the update has them
    // on the cut's path too (0x0068DE6E and 0x0068DF6C reach 0x0068E1C7; #436), the timer's run out offering the replies
    // (`OfferReplies` at 0x0068E210, core's `Playing::tick_timer`).
    if held.0 {
        playing.lockout.tick(dt);
        let lines = lines_of(&playing.conversation);
        let state = &mut playing.state;
        with_run(&mut run, |run| state.tick_timer(run, &lines, dt));
        return;
    }
    let given = input.0.take();
    // `SelectResponseMessage` (0x0068D050): a reply chosen by key or by the remote control is handled as the message is,
    // before the update: refused while the lockout runs, else queued (`QueueReply` 0x0068D020) over any reply queued, for
    // the update below to take, and the movie told of it (`Playing::handle_select_response_message`). The movie shows no
    // reply before the offer, so none is chosen.
    let selected = response.or_else(|| given.filter(|g| *g > 0).map(|g| g - 1));
    if let Some(index) = selected.filter(|_| playing.timer.offered()) {
        let cut_runs_on = cutscenes
            .as_ref()
            .and_then(|c| c.playing.as_ref())
            .is_some_and(|p| p.runs_on_past_voice());
        let continue_text = rules::show_responses_continue(
            line(&playing.conversation, playing.line).is_some_and(|l| l.no_vo_in_game),
            cut_runs_on.then_some(false),
        );
        let texts: Vec<Option<bool>> = playing
            .replies
            .iter()
            .map(|&r| {
                (r != rules::NO_REPLY)
                    .then(|| line(&playing.conversation, r).is_some_and(|r| !talks.text(r.text).is_empty()))
            })
            .collect();
        let call = playing.handle_select_response_message(continue_text, &texts, index);
        // The interface's reply list hears of the choice; a build without the interface has none to tell.
        #[cfg(feature = "gui")]
        if let (Some(call), Some(tree)) = (call, tree.as_ref()) {
            tree.0.lock().unwrap().invokes.push(call);
        }
        #[cfg(not(feature = "gui"))]
        let _ = (call, tree);
    }
    // `SkipDialogMessage` (0x0068DC10), handled as the message is, before the update and its lockout's tick: while a line's
    // cut plays it is cutscene.rs's `skip`, which asks the cut for its next marker; else core's
    // `Playing::handle_message_skip_dialog_message` with no cut, which queues the empty continue it takes.
    let cut_up = cutscenes
        .as_ref()
        .and_then(|c| c.playing.as_ref())
        .is_some_and(|p| p.is_line_cut());
    if !cut_up && (skipped || given == Some(0)) {
        let lines = lines_of(&playing.conversation);
        let state = &mut playing.state;
        let fade = &mut dialogue.1;
        with_run(&mut run, |run| {
            state.handle_message_skip_dialog_message(run, &lines, fade, None)
        });
    }
    // The post-skip lockout runs down with the frame (0x0068DE0C).
    playing.lockout.tick(dt);
    let now = time.elapsed_secs();
    let first_empty = playing.first_reply_empty(&talks);
    // The update begins by taking the reply the last one queued (`Update` 0x0068DDD0, 0x0068DDF7: `TakeReply`).
    let mut take = playing.queued.take();
    // What the update does of a voice that has ended, a line with no cut (0x0068DDD0): the lone continue of a speaker that has a
    // voice is queued, with the lockout started; with other replies the movie is told, each such frame. The offered replies are
    // those of the last offer (the vector, 0x0068DE0C's test), so before the offer there is none.
    let line_cut = line(&playing.conversation, playing.line).is_some_and(|l| playing.state.plays_cut(&LineRef::new(l)));
    if line_cut {
        playing.voice_over = playing.voice_until.is_some_and(|t| now >= t);
    } else {
        let face_playing = playing
            .voice_speaker
            .is_some_and(|s| faces.iter().any(|(o, p)| o.0 == s && p.plays_conversation_voice()));
        let sound_playing = playing.voice_until.is_some_and(|t| now < t);
        let finished = paragon_core::game_modes::staging::voice_finished(sound_playing, face_playing);
        let lone = playing.timer.offered()
            && paragon_core::game_modes::staging::lone_reply(playing.replies.len(), first_empty);
        match paragon_core::game_modes::staging::voice_end(lone, playing.spoken, finished) {
            paragon_core::game_modes::staging::VoiceEnd::TakeContinue => {
                playing.queued.get_or_insert(0);
                playing.lockout.start();
                playing.voice_over = false;
            }
            paragon_core::game_modes::staging::VoiceEnd::TellMovie => playing.voice_over = true,
            paragon_core::game_modes::staging::VoiceEnd::Nothing => playing.voice_over = false,
        }
    }
    // A line cut that has finished, with a lone empty reply (GameModeDialog::Update 0x0068DED1): taken at once, whatever the
    // lockout, which it then starts (+0x258 = 1.0, 0x0068DF4A).
    if std::mem::take(&mut playing.continue_now) {
        take = take.or(Some(0));
        playing.lockout.start();
    }
    // The timer's tail (0x0068E1C7): while it is not below 0 it runs down by the frame; at 0 or less the replies of the line
    // shown are offered (0x0068E1FD, `OfferReplies` at 0x0068E210: core's `Playing::tick_timer`).
    {
        let lines = lines_of(&playing.conversation);
        let state = &mut playing.state;
        with_run(&mut run, |run| state.tick_timer(run, &lines, dt));
    }
    // The reply as `TakeReply` has it (0x0068D8F0, `Playing::take_reply`): -1 is the line's own continue, which goes on
    // (`Advance(-1)`); a reply with text is journalled; the next line shown is voiced afresh, the same line again too.
    let Some(index) = take else { return };
    let text_empty = |id: u32| talks.text(id).is_empty();
    let taken = playing
        .state
        .take_reply(&mut run.world.0, &lines_of(&playing.conversation), &text_empty, index);
    let Some(reply) = taken else { return };
    let at = playing.line;
    let next = advance(
        &mut run,
        &playing.conversation,
        &mut playing.state.once,
        at,
        reply,
        false,
    );
    let mut ended = HashSet::new();
    let mut clearer = BarkClearer {
        commands: &mut commands,
        voice: &mut bark_voice,
        barks: &barks,
        ended: &mut ended,
    };
    let going_on = next.is_some_and(|n| arrive(&mut run, playing, n, &mut clearer));
    if going_on && playing.ambient {
        // The conversation turned ambient on the way (PlayLine's switch): dialogue mode is left without deleting it, its
        // participants no longer frozen (IsParticipant is dialogue mode's), and the ambient manager takes it as a bark
        // (GameModeDialog::EndConversation 0x0068F640, StartAmbient 0x006FF9E0).
        if let Some(playing) = dialogue.0.take() {
            erase(&mut run.world.0, &playing.participants.ids());
            run.world.0.mark_dialogue_finished();
            run.world.0.switch_mode_now();
            if tags.is_empty() {
                *tags = dialog_tags(&install.0);
            }
            let mut out = BarkOut {
                commands: &mut commands,
                voice: &mut bark_voice,
                voices: &voices,
                speak: &mut speak,
                rows: &mut rows,
                tags: &tags,
            };
            let bark = BarkStart {
                owner: playing.owner,
                other: playing.state.other,
                owner_tag: playing.state.owner_tag,
                file: playing.state.file,
                conversation: playing.conversation,
                line: playing.state.line,
                once: playing.state.once,
                end: playing.end,
                act: false,
                participants: playing.state.participants.ids(),
            };
            begin_bark(&mut out, &mut run, &barks, &mut ended, bark);
        }
        return;
    }
    if !going_on {
        if let Some(mut playing) = dialogue.0.take() {
            close(&mut run, &mut playing);
        }
        info!("conversation ends");
    }
}

/// The voice of the conversation's line shown, asked for once as the line comes; stopped when the
/// conversation ends. With it the rest of a no-cut line's `ShowLine` (0x0068E250): its animation, the revert and event 86.
pub(super) fn voice_line(
    time: Res<Time>,
    mut world: ResMut<ScriptWorld>,
    (install, mut cache, talks): (Res<crate::world::level::Install>, ResMut<ScriptCache>, Res<Talks>),
    voices: Res<Voices>,
    faces: crate::creature::face::FaceLookup,
    mut dialogue: ResMut<Dialogue>,
    mut speak: MessageWriter<Speak>,
    mut hush: MessageWriter<Hush>,
    mut cancel: MessageWriter<crate::audio::CancelFadeOut>,
    mut rows: MessageWriter<crate::scripting::performer::play_rows::PlayRow>,
    mut was_playing: Local<bool>,
    mut revert: Local<Option<u32>>,
) {
    // The previous voice's stop (`AnimBase::StopVoice` 0x00A5D360, which `TakeReply` and `ShowLine` call) resets its face at
    // once where the skip's flag is set (`CancelFadeOut` 0x0084E790), else the face eases to rest.
    let reset = dialogue.resets_face();
    let Some(playing) = dialogue.0.as_mut() else {
        if std::mem::take(&mut *was_playing) {
            if reset {
                cancel.write(crate::audio::CancelFadeOut(VoiceSlot::Conversation));
            }
            hush.write(Hush(VoiceSlot::Conversation));
        }
        // The conversation's last reply taken (inferred: that its end goes through the reply taken, 0x0068D8F0).
        if let Some(object) = revert.take() {
            rows.write(crate::scripting::performer::play_rows::PlayRow { object, row: 1 });
        }
        return;
    };
    *was_playing = true;
    if playing.voiced == Some(playing.line) {
        return;
    }
    playing.voiced = Some(playing.line);
    // The body's gestures (crate::scripting::performer::PlayRow): the reply taken after a line with no cut marked RevertAnim puts its
    // speaker back in its pause (0x0068D8F0, at 0x0068D98C), then a line with no cut plays its Animation on its speaker
    // (ShowLine 0x0068E250, at 0x0068E973). A line's cut has its own actions.
    if let Some(object) = revert.take() {
        rows.write(crate::scripting::performer::play_rows::PlayRow { object, row: 1 });
    }
    // `ShowLine` (0x0068E250) does the voice, the animation, the revert and event 86 only on its no-cut branch with the
    // speaker's object there (0x0068E728 not taken); a slideshow's line (the conversation forced, +0x20D, 0x0068E485) takes
    // neither branch and has only its picture and text.
    let speaks = line(&playing.conversation, playing.line).filter(|l| {
        !playing.slideshow
            && !l.cutscene
            && world
                .0
                .get(rules::speaker_of(&world.0, playing.owner, &l.speaker))
                .is_some()
    });
    if let Some(l) = speaks {
        let speaker = rules::speaker_of(&world.0, playing.owner, &l.speaker);
        if let Some(row) = l.animation {
            rows.write(crate::scripting::performer::play_rows::PlayRow {
                object: speaker,
                row: row as i32,
            });
        }
        if l.revert_animation {
            *revert = Some(speaker);
        }
        // EVENT_TYPE_CREATURE_ENTERS_DIALOGUE, once for the line (ShowLine 0x0068E250): the speaker is a creature that exists.
        let creature = world
            .0
            .get(speaker)
            .is_some_and(|o| o.kind == paragon_core::world::state::object::ObjectType::Creature);
        if paragon_core::game_modes::staging::sends_enters_dialogue(false, creature) {
            let mut scripts = Installed {
                install: &install.0,
                cache: &mut cache,
                talks: Some(&talks),
            };
            paragon_core::conversation::participants::enters_dialogue(&mut world.0, &mut scripts, speaker); // 0x0068E7E7
        }
    }
    // A line's cut has the voice, from its speak-line action (cutscene.rs `advance`), and the line's own isn't played; a Skip
    // line's cut never plays (DAOLib dev/PLOTS.md, "A line's cut"). Until then the last line's stops.
    let by_cut = line(&playing.conversation, playing.line).is_some_and(|l| playing.state.plays_cut(&LineRef::new(l)));
    let voice = line(&playing.conversation, playing.line)
        .filter(|_| by_cut || speaks.is_some())
        .and_then(|l| voice_of(&voices, &world, &playing.conversation, l));
    playing.state.spoken = voice.is_some();
    let speaker =
        line(&playing.conversation, playing.line).map(|l| rules::speaker_of(&world.0, playing.owner, &l.speaker));
    playing.state.voice_speaker = speaker;
    // The speaker's face player starts the voice when its face's time passes 0 (`FacialAnimationPlayer::Update` 0x00850FB0,
    // `FxActorInstance::Tick` 0x00A0BAF0), the lead of its first key later; a head with no face, or a line with no `.fxe`,
    // starts it at once (`PlayVoice` 0x00A5DA60's tail). The line's length is the face's duration while the face plays, else
    // the sound's (`GetVoiceLength` 0x00A5D4D0), read by `ShowLine` into the timer.
    let timing = voice
        .as_ref()
        .filter(|_| !by_cut)
        .zip(speaker)
        .and_then(|(v, s)| faces.timing(s, &v.name));
    // The voice sounds when its speaker's face starts it (`voice_began` sets the end then); until then it is pending.
    playing.state.voice_until = if by_cut {
        None
    } else {
        voice.as_ref().map(|_| f32::INFINITY)
    };
    playing.state.voice_over = false;
    // The line's timer (ShowLine 0x0068E250, core's `LineTimer`): a speaking line's length, the voice's or 1.0 for a NoVOIngame
    // line (0x0068E944), less the lead; a slideshow's line or one whose speaker is gone writes no length (0x0068E485,
    // 0x0068E728), so the lead comes off what the timer held. A line's cut writes its own length once it is made
    // (`cut_line_shown`; `show_line` zeroes the timer until then) and never the voice's (0x0068E959 is on the no-cut branch
    // alone): given the voice's, counted only once the cut let go, the replies came a voice's length late (#436). The mode's
    // update shows the line and then runs its tail (0x0068E1C7), so this update's seconds count down the new timer too.
    let no_vo = line(&playing.conversation, playing.line).is_some_and(|l| l.no_vo_in_game);
    if !by_cut {
        let length = speaks.map(|_| {
            let voice = voice.as_ref().map_or(0.0, |v| {
                paragon_core::game_modes::staging::voice_length(timing.map(|t| t.duration), Some(v.seconds))
            });
            paragon_core::game_modes::staging::line_length(voice, no_vo)
        });
        playing.state.timer.show(length);
        // Its run out offers the replies of the line (`OfferReplies` at 0x0068E210, core's `Playing::tick_timer`).
        let mut scripts = Installed {
            install: &install.0,
            cache: &mut cache,
            talks: Some(&talks),
        };
        let mut run = Runner {
            world: &mut world,
            scripts: &mut scripts,
            talks: &talks,
            owner: playing.owner,
            passed: playing.passed,
        };
        let lines = lines_of(&playing.conversation);
        let state = &mut playing.state;
        with_run(&mut run, |run| state.tick_timer(run, &lines, time.delta_secs()));
    }
    if reset {
        cancel.write(crate::audio::CancelFadeOut(VoiceSlot::Conversation));
    }
    match voice.filter(|_| !by_cut) {
        Some(clip) => {
            info!("voice {} ({:.1} s)", clip.name, clip.seconds);
            speak.write(Speak {
                slot: VoiceSlot::Conversation,
                clip,
                speaker,
                reverb: String::new(),
                keep_previous: Some(false), // the 0 pushed at 0x0068E8EF
            });
        }
        None => {
            hush.write(Hush(VoiceSlot::Conversation));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::dialogue::DialoguePlugin;
    use crate::conversation::dialogue::starting::{entry_acts, start};
    use crate::conversation::dialogue::tests_support::{Mock, check};
    use crate::vector::ToCore;
    use daolib_sys::PlotCheck;
    use rules::playing::ClearBarks;

    /// #297: PLAYER is the party's leader (the resolver 0x007F2D80, party +0x1E8), so at the city gates the reserve's
    /// leader answers, and the hero, left inactive by the area, is not woken by speaking.
    #[test]
    fn a_player_line_is_the_party_leaders() {
        let mut world = ScriptWorld(paragon_core::world::World::default());
        let area = world.0.add(
            paragon_core::world::state::object::ObjectType::Area,
            "a",
            "a",
            world.0.module(),
            Vec3::ZERO.core(),
        );
        let sten = world.0.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "gen00fl_sten",
            "gen00fl_sten",
            area,
            Vec3::ZERO.core(),
        );
        let line = |speaker: &str| daolib_sys::ConversationLine {
            speaker: speaker.into(),
            ..Default::default()
        };
        assert_eq!(
            rules::speaker_of(&world.0, 7, &line("PLAYER").speaker),
            world.0.hero(),
            "the hero leads by default"
        );
        world.0.party_state.leader = sten;
        assert_eq!(rules::speaker_of(&world.0, 7, &line("PLAYER").speaker), sten);
        assert_eq!(rules::speaker_of(&world.0, 7, &line("OWNER").speaker), 7);
    }

    /// A bark of `owner` with the end action `end`, `participants` its conversation's.
    fn bark(owner: u32, participants: Vec<u32>, end: PlotCheck) -> Bark {
        Bark {
            entry: rules::BarkEntry {
                owner,
                speaker: owner,
                conversation: "c".into(),
                line_text: 1,
                timer: 0.0,
                pending: false,
                revert_animation: false,
                started: 0.0,
            },
            other: paragon_core::scripting::value::OBJECT_INVALID,
            owner_tag: String::new(),
            conversation: Conversation::default(),
            line: 0,
            voiced: true,
            once: HashSet::new(),
            passed: 0,
            end,
            participants,
        }
    }

    fn voice_world() -> World {
        let mut world = World::new();
        world.init_resource::<Messages<Hush>>();
        world.init_resource::<Messages<crate::audio::CancelFadeOut>>();
        world
    }

    fn hushed(world: &mut World) -> Vec<VoiceSlot> {
        world.resource_mut::<Messages<Hush>>().drain().map(|h| h.0).collect()
    }

    fn cut(world: &mut World) -> Vec<VoiceSlot> {
        world
            .resource_mut::<Messages<crate::audio::CancelFadeOut>>()
            .drain()
            .map(|c| c.0)
            .collect()
    }

    /// `EndEntry(entry, flag)` (0x006FF020): the speaker's voice stopped (`AnimBase::StopVoice(1, flag)` at 0x006FF0B0), its
    /// face put at rest at once only with the flag (Arm's 1 at 0x006FF32A), else easing (Update's 0 at 0x006FF6DB); and the
    /// entry taken out of the manager (0x006FF13A).
    #[test]
    fn end_entry_0x006ff020_stops_the_voice_and_cuts_the_fade_by_its_flag() {
        use bevy::ecs::system::RunSystemOnce;
        for flag in [false, true] {
            let mut world = voice_world();
            let entity = world.spawn(bark(5, vec![5], PlotCheck::default())).id();
            world
                .run_system_once(move |mut c: Commands, mut v: BarkVoice| {
                    let mut script = paragon_core::world::World::default();
                    end_entry(
                        &mut c,
                        &mut v,
                        &mut script,
                        entity,
                        &bark(5, vec![5], PlotCheck::default()),
                        flag,
                    )
                })
                .unwrap();
            assert_eq!(hushed(&mut world), [VoiceSlot::Bark(entity)]);
            let expected: Vec<VoiceSlot> = if flag { vec![VoiceSlot::Bark(entity)] } else { vec![] };
            assert_eq!(cut(&mut world), expected, "flag {flag}");
            assert!(world.get_entity(entity).is_err(), "the entry is gone");
        }
    }

    /// `EndEntry` (0x006FF020) deletes the entry's conversation (`~Conversation` 0x007F0F50 at 0x006FF148) after it clears
    /// slot 1 on its owner and other party (0x006FF10D, 0x006FF12E). The destructor's loop (0x007F1000) then puts back the
    /// look-at of each creature in the conversation's participant list, in list order: eye offset let go, slot 1 cleared,
    /// look-at resumed.
    #[test]
    fn end_entry_0x006ff020_puts_back_each_participants_look_at_as_its_conversation_goes() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = voice_world();
        let entity = world.spawn(bark(5, vec![5], PlotCheck::default())).id();
        let (eyes, talk, resumes) = world
            .run_system_once(move |mut c: Commands, mut v: BarkVoice| {
                let mut script = paragon_core::world::World::default();
                let area = script.add(
                    paragon_core::world::state::object::ObjectType::Area,
                    "a",
                    "a",
                    script.module(),
                    paragon_core::math::Vec3::ZERO,
                );
                let add = |w: &mut paragon_core::world::World, tag: &str| {
                    w.add(
                        paragon_core::world::state::object::ObjectType::Creature,
                        tag,
                        tag,
                        area,
                        paragon_core::math::Vec3::ZERO,
                    )
                };
                let (owner, a, b) = (add(&mut script, "o"), add(&mut script, "a"), add(&mut script, "b"));
                let mut ended = bark(owner, vec![owner, a, b], PlotCheck::default());
                ended.other = a;
                end_entry(&mut c, &mut v, &mut script, entity, &ended, false);
                (
                    script.eye_offset_releases == [owner, a, b],
                    script.talk_look_ats == [(owner, None), (a, None), (owner, None), (a, None), (b, None)],
                    script.look_resumes == [owner, a, b],
                )
            })
            .unwrap();
        assert!(eyes, "each participant's eye offset let go");
        assert!(talk, "EndEntry's two clears, then the destructor's, one a participant");
        assert!(resumes, "each participant resumed");
    }

    /// `Clear(speaker, 0, 0)` (0x006FF8E0) through `EndEntry` (0x006FF020): each entry of the speaker (its owner or a
    /// participant) has its conversation deleted (`~Conversation` 0x007F0F50 at 0x006FF148), so its end action run, ambient,
    /// for its owner, and is ended once, its voice stopped with the face easing (flag 0); an entry not the speaker's stays.
    #[test]
    fn end_entry_0x006ff020_runs_the_end_action_and_ends_each_entry_once() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = voice_world();
        let owned = world.spawn(bark(5, vec![5], check("end_a", 1, "", 0, 0))).id();
        let joined = world.spawn(bark(6, vec![6, 5], check("end_b", 2, "", 0, 0))).id();
        let other = world.spawn(bark(7, vec![7], check("end_c", 3, "", 0, 0))).id();
        let log = world
            .run_system_once(
                move |mut c: Commands, mut v: BarkVoice, barks: Query<(Entity, &Bark)>| {
                    let mut script = paragon_core::world::World::default();
                    let mut mock = Mock::default();
                    let mut ended = HashSet::new();
                    let mut clearer = BarkClearer {
                        commands: &mut c,
                        voice: &mut v,
                        barks: &barks,
                        ended: &mut ended,
                    };
                    clearer.clear_speaker(&mut script, &mut mock, 5);
                    // Asked again in the same frame: already ended, not ended twice.
                    clearer.clear_speaker(&mut script, &mut mock, 5);
                    let mut log = mock.log;
                    log.sort();
                    log
                },
            )
            .unwrap();
        assert_eq!(
            log,
            [
                "run end_a owner=5 parameter=1 ambient=true",
                "run end_b owner=6 parameter=2 ambient=true"
            ]
        );
        let mut stopped = hushed(&mut world);
        stopped.sort_by_key(|s| format!("{s:?}"));
        let mut expected = vec![VoiceSlot::Bark(owned), VoiceSlot::Bark(joined)];
        expected.sort_by_key(|s| format!("{s:?}"));
        assert_eq!(stopped, expected);
        assert!(cut(&mut world).is_empty(), "Clear's flag 0: the faces ease to rest");
        assert!(world.get_entity(owned).is_err());
        assert!(world.get_entity(joined).is_err());
        assert!(world.get_entity(other).is_ok());
    }

    fn two_replies() -> Conversation {
        let npc = |children: Vec<u32>| {
            Some(ConversationLine {
                children,
                ..Default::default()
            })
        };
        let reply = |script: &str| {
            Some(ConversationLine {
                player: true,
                action: check(script, 0, "", -1, 1),
                children: vec![3],
                ..Default::default()
            })
        };
        Conversation {
            lines: vec![npc(vec![1, 2]), reply("bad"), reply("false"), npc(vec![])],
            starts: vec![0],
            ..Default::default()
        }
    }

    /// 0x007F1910: Advance answers false where a reply's script cannot be run, not where it returns FALSE.
    #[test]
    fn advance_ends_on_an_unrunnable_script_not_on_false() {
        let mut world = ScriptWorld(paragon_core::world::World::default());
        let talks = Talks::default();
        let mut mock = Mock::default();
        mock.fails.insert("bad".into());
        mock.returns.insert("false".into(), 0);
        let c = two_replies();
        let mut once = HashSet::new();
        let mut run = Runner {
            world: &mut world,
            scripts: &mut mock,
            talks: &talks,
            owner: 9,
            passed: 0,
        };
        assert_eq!(advance(&mut run, &c, &mut once, 0, Some(1), false), None);
        assert_eq!(advance(&mut run, &c, &mut once, 0, Some(2), false), Some(3));
    }

    /// `GameModeController::Update` (0x00641F90) switches modes, then runs the client pass and `World_Update`, then the mode's update:
    /// the dialogue's entry is ordered before the client pass (`UpdateGateSet`) and `run_scripts`, its update after `run_scripts`,
    /// the cutscenes' before its update, and the whole is a schedule with no cycle.
    #[test]
    fn the_dialogue_entry_precedes_the_creature_step_and_its_update_follows_it() {
        use bevy::ecs::schedule::Schedules;
        use bevy::ecs::system::System as _;
        use std::any::TypeId;
        let mut app = App::new();
        app.add_plugins((
            bevy::time::TimePlugin,
            crate::creature::update_gate::UpdateGatePlugin,
            crate::movement::walk::WalkPlugin,
            DialoguePlugin,
            crate::conversation::cutscene::CutscenePlugin,
            crate::creature::root_motion::RootMotionPlugin,
        ))
        // (`ScriptPlugin` holds more systems than this concerns; `run_scripts` and `update_creatures` are the ones the edges name.)
        .add_systems(
            Update,
            (
                crate::scripting::run_scripts,
                crate::scripting::world_pass::update_creatures.after(crate::scripting::run_scripts),
            ),
        );
        let mut schedules = app.world_mut().remove_resource::<Schedules>().unwrap();
        let schedule = schedules.get_mut(Update).unwrap();
        if let Err(e) = schedule.initialize(app.world_mut()) {
            panic!(
                "the Update schedule must build with no cycle: {}",
                e.to_string(schedule.graph(), app.world())
            );
        }
        let order: Vec<TypeId> = schedule
            .systems()
            .expect("initialized")
            .map(|(_, system)| system.system_type())
            .collect();
        fn id_of<M, F: IntoSystem<(), (), M>>(f: F) -> TypeId {
            IntoSystem::into_system(f).system_type()
        }
        let at = |id: TypeId| order.iter().position(|t| *t == id).expect("registered");
        assert!(at(id_of(start)) < at(id_of(crate::creature::update_gate::gate)));
        assert!(at(id_of(entry_acts)) < at(id_of(crate::scripting::run_scripts)));
        assert!(at(id_of(crate::scripting::run_scripts)) < at(id_of(choose)));
        // `World_Update` (the creatures' updates) precedes the mode's update.
        assert!(at(id_of(crate::scripting::world_pass::update_creatures)) < at(id_of(choose)));
        // A release's clip is played after each of the three places that make one.
        let settles: Vec<usize> = order
            .iter()
            .enumerate()
            .filter(|(_, t)| **t == id_of(crate::conversation::cutscene::frame_update::settle))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(settles.len(), 3);
        assert!(at(id_of(entry_acts)) < settles[0] && settles[0] < at(id_of(crate::creature::update_gate::gate)));
        assert!(
            at(id_of(crate::scripting::world_pass::update_creatures)) < settles[1] && settles[1] < at(id_of(choose))
        );
        assert!(at(id_of(choose)) < settles[2]);
        assert!(at(id_of(crate::conversation::cutscene::line_following::hold_replies)) < at(id_of(choose)));
    }
}
