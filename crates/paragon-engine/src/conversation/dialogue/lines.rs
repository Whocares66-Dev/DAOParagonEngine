//! The dialogue's frame as the app runs it: selection and skip messages, the
//! mode's update (core's `DialogueMode::update`), and the line shown voiced.

use crate::audio::{Speak, VoiceSlot, Voices};
use crate::conversation::dialogue::DialogueInput;
use crate::conversation::dialogue::barks::Barks;
use crate::conversation::dialogue::open_conversation::{Dialogue, RepliesHeld};
use crate::conversation::dialogue::rules_host::talk;
use crate::conversation::dialogue::talks::Talks;
use crate::conversation::mode_host::{with_ambient, with_dialogue_mode};
use crate::input::KeyMessage;
use crate::scripting::ScriptCache;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::play::{RowPlay, StopVoice};
use paragon_core::conversation::Files;
use paragon_core::conversation::dialogue_mode::{DialogueMode, SelectReplyError, VoiceNow};
use paragon_core::game::combat::CreatureData;
use paragon_core::game::party::PartyData;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object_table::Objects;

/// A conversation's voice began to sound (its speaker's face started it, 0x00850FB0, or no face did): the line's voice
/// ends its length after.
pub(super) fn voice_began(
    mut began: MessageReader<crate::audio::VoiceBegan>,
    mut dialogue: ResMut<Dialogue>,
    time: Option<Res<Time<crate::frame::Frame>>>,
    voices: Option<Res<crate::audio::VoiceQueue>>,
) {
    // A cut owns its slot. An ordinary line follows the model (0x0068DDD0),
    // including a forced cry that replaced its event during face pre-roll.
    let mode = &dialogue.mode;
    let speaker = mode.speaker().filter(|_| !mode.plays_cut());
    let started = began
        .read()
        .filter(|v| speaker.map_or(v.slot == VoiceSlot::Conversation, |who| v.speaker == Some(who)))
        .last();
    let Some(time) = time else {
        return;
    };
    if !mode.waiting_for_voice() {
        return;
    }
    if let Some(voice) = started {
        dialogue.mode.voice_began(time.elapsed_secs(), voice.seconds);
    } else if let (Some(who), Some(voices)) = (speaker, voices)
        && !voices.waiting(who)
    {
        // A cancelled face can never start its voice. Clear only the pending
        // wait, leaving the authored line timer and any running voice alone.
        dialogue.mode.voice_began(time.elapsed_secs(), 0.0);
    }
}

/// A sample can exist while its event fails to resolve. In that case VoiceBegan will never arrive.
pub(super) fn voice_refused(mut answers: MessageReader<crate::audio::VoiceAnswered>, mut commands: Commands) {
    for answer in answers.read() {
        if !answer.started
            && answer.speak.slot == VoiceSlot::Conversation
            && let Some(speaker) = answer.speak.speaker
        {
            commands.queue(move |world: &mut World| {
                with_ambient(world, |ambient, world| {
                    with_dialogue_mode(world, |mode, world| {
                        talk(world, |talk| mode.voice_refused(talk, ambient, speaker));
                    });
                });
            });
        }
    }
}

#[derive(SystemParam)]
pub(super) struct Choice<'w> {
    _scripts: crate::scripting::rules::ScriptResources<'w>,
    _barks: Res<'w, Barks>,
    dialogue: Res<'w, Dialogue>,
    input: ResMut<'w, DialogueInput>,
    time: Res<'w, Time<crate::frame::Frame>>,
    held: Res<'w, RepliesHeld>,
    cuts: Option<Res<'w, crate::conversation::cutscene::Cutscenes>>,
}

/// The keys' messages through the conversation mode's group (input.rs; `Input::RegisterActions` 0x006E30D0's fixed
/// bindings): 1 to 6 `SelectResponseMessage 0..5`, a reply chosen; Escape `SkipDialogMessage`, the line skipped. Each
/// is handled as the message is, before the mode's update (`GameModeDialog::Update` 0x0068DDD0), which then runs.
/// A running conversation queues the core update because reply conditions and line actions can run scripts.
pub(super) fn choose(keys: Option<MessageReader<KeyMessage>>, choice: Option<Choice>, mut commands: Commands) {
    let (Some(mut keys), Some(mut choice)) = (keys, choice) else {
        return;
    };
    // This frame's keys, read whatever happens below: a message left unread would be taken a frame late.
    let (mut skipped, mut response) = (false, None);
    for m in keys.read() {
        match *m {
            KeyMessage::SkipDialog => skipped = true,
            KeyMessage::SelectResponse(n) => response = Some(usize::from(n)),
            _ => {}
        }
    }
    if !choice.dialogue.is_playing() {
        if choice.input.0.is_some() {
            choice.input.0 = None;
        }
        return;
    }
    let (dt, now) = (choice.time.delta_secs(), choice.time.elapsed_secs());
    let held = choice.held.0;
    let given = if held { None } else { choice.input.0.take() };
    let playing_cut = choice.cuts.as_ref().and_then(|c| c.playing.as_ref());
    let runs_on = playing_cut.is_some_and(crate::conversation::cutscene::Playing::runs_on_past_voice);
    let line_cut = playing_cut.is_some_and(crate::conversation::cutscene::Playing::is_line_cut);
    let cut_handled_skip = choice.cuts.as_ref().is_some_and(|c| c.dialog_skip_handled);
    commands.queue(move |world: &mut World| {
        with_ambient(world, |ambient, world| {
            with_dialogue_mode(world, |mode, world| {
                talk(world, |talk| {
                    let voice = if held {
                        // The cut owns skips and replies. The dialogue still advances its timers.
                        VoiceNow::default()
                    } else {
                        let selected = response.or_else(|| given.filter(|g| *g > 0).map(|g| g - 1));
                        let skipped = !line_cut && !cut_handled_skip && (skipped || given == Some(0));
                        advance_line(talk, ambient, mode, selected, runs_on, skipped)
                    };
                    mode.update(talk, ambient, dt, now, voice, held);
                });
            });
        });
        if !held {
            let install = world.resource::<crate::world::level::Install>().0.clone();
            let mut dialogue = world.resource_mut::<Dialogue>();
            dialogue.follow_source(&install);
            if !dialogue.mode.holds_conversation() {
                debug!(tag=%dialogue.owner_tag, "dialogue ended");
                // Its line's cut goes with it, in this call (`GameModeDialog::AbortConversation` 0x0068F470).
                crate::conversation::cutscene::loading::let_go_line_with_conversation(world);
            }
        }
    });
}

fn advance_line(
    talk: &mut paragon_core::conversation::walk::Talk<'_>,
    barks: &mut paragon_core::conversation::ambient::AmbientDialogs,
    mode: &mut DialogueMode,
    selected: Option<usize>,
    runs_on: bool,
    skipped: bool,
) -> VoiceNow {
    if let Some(index) = selected {
        let _ = select_reply(talk.world.ecs(), mode, talk.files, runs_on, index);
    }
    if skipped {
        mode.skip(talk, barks, None);
    }
    let world = talk.world.ecs();
    let face_playing = mode
        .speaker()
        .and_then(|id| crate::scripting::objects::drawing_in(world, id))
        .and_then(|entity| world.get::<crate::creature::face::FacePlay>(entity))
        .is_some_and(crate::creature::face::FacePlay::plays_conversation_voice);
    VoiceNow {
        face_playing,
        line_cut: mode.plays_cut(),
    }
}

/// Queue a selection on the current line and tell the conversation movie when it succeeds.
pub(crate) fn select_reply(
    world: &World,
    mode: &mut DialogueMode,
    files: &dyn Files,
    cut_runs_on: bool,
    index: usize,
) -> Result<(), SelectReplyError> {
    // The message goes to the current mode, the dialogue's, whose handler reads its finished byte first (0x0068D050).
    let finished = crate::scripting::rules::has_rules(world) && crate::scripting::rules::rules(world).mode_finished();
    let call = mode.select(files, finished, cut_runs_on, index)?;
    debug!(reply=index+1,speaker=?mode.speaker(),"dialogue reply chosen");
    #[cfg(feature = "gui")]
    if let Some(tree) = world.get_resource::<crate::ui::gui::SharedTree>() {
        tree.lock().invokes.push(call);
    }
    #[cfg(not(feature = "gui"))]
    let _ = (world, call);
    Ok(())
}

/// What the line's voice reads of the app: the clock, the voices, the speaker's face, and what it keeps between frames
/// (whether a conversation played, the speaker to put back in its pause).
#[derive(SystemParam)]
pub(super) struct VoiceScene<'w, 's> {
    time: Res<'w, Time<crate::frame::Frame>>,
    voices: Res<'w, Voices>,
    table: Res<'w, Objects>,
    party: Res<'w, PartyData>,
    objects: Query<'w, 's, &'static Object>,
    creatures: Query<'w, 's, &'static CreatureData>,
    _scripts: Res<'w, ScriptCache>,
    _talks: Res<'w, Talks>,
    faces: crate::creature::face::FaceLookup<'w, 's>,
}

/// What [`voice_line`] tells the audio and the performers, written once the line's rule has run.
#[derive(Default)]
struct VoiceOut {
    gesture: Option<RowPlay>,
    speak: Option<Speak>,
    stop: Option<StopVoice>,
}

/// The line's voicing the mode is told of (`DialogueMode::line_voiced_with_barks`).
struct Voiced {
    speaker: u32,
    has_voice: bool,
    length: Option<f32>,
    by_cut: bool,
    dt: f32,
}

/// The rest of `ShowLine` (0x0068E250) for the line shown, once a line (the last line's voice stop is core's,
/// `TakeReply` 0x0068D8F0 and `ShowLine`'s head): for a staged line with no cut whose speaker exists, its gesture
/// (0x0068E973) and its voice (0x0068E8EF), and the line's length from it told to the mode; a line's cut has its own
/// voice (cutscene.rs).
pub(super) fn voice_line(mut commands: Commands, scene: Option<VoiceScene>, dialogue: Option<ResMut<Dialogue>>) {
    let (Some(mut scene), Some(mut dialogue)) = (scene, dialogue) else {
        return;
    };
    let mut out = VoiceOut::default();
    let Some(v) = voice_of_line(&mut scene, dialogue.reborrow(), &mut out) else {
        return;
    };
    // A line's new timer can offer replies immediately, running their conditions before the audio messages.
    commands.queue(move |world: &mut World| {
        if !crate::scripting::rules::ScriptResources::available(world) {
            return;
        }
        with_ambient(world, |ambient, world| {
            with_dialogue_mode(world, |mode, world| {
                talk(world, |talk| {
                    mode.line_voiced_with_barks(
                        talk,
                        ambient,
                        (Some(v.speaker), v.has_voice, v.length, v.by_cut),
                        v.dt,
                    );
                });
            });
        });
    });
    commands.run_system_cached_with(write_voice, out);
}

fn write_voice(
    In(out): In<VoiceOut>,
    rows: Option<MessageWriter<RowPlay>>,
    speak: Option<MessageWriter<Speak>>,
    stops: Option<MessageWriter<StopVoice>>,
) {
    if let (Some(stop), Some(mut stops)) = (out.stop, stops) {
        stops.write(stop);
    }
    if let (Some(row), Some(mut rows)) = (out.gesture, rows) {
        rows.write(row);
    }
    if let (Some(clip), Some(mut speak)) = (out.speak, speak) {
        speak.write(clip);
    }
}

/// [`voice_line`]'s reading of the line shown: what it plays put in `out`, and the voicing the mode is to be told of,
/// none where no line is to be voiced.
fn voice_of_line(s: &mut VoiceScene, mut dialogue: Mut<Dialogue>, out: &mut VoiceOut) -> Option<Voiced> {
    if !dialogue.is_playing() || !dialogue.mode.has_line_to_voice() {
        return None;
    }
    let mode = &mut dialogue.mode;
    if !mode.take_line_to_voice() {
        return None;
    }
    let (Some(line), Some(speaker), Some(file)) = (mode.shown_line(), mode.speaker(), mode.file()) else {
        return None;
    };
    let l = file.line(line)?;
    let by_cut = mode.plays_cut();
    let speaks = mode.stages_line() && !by_cut && s.table.entity(speaker).is_some_and(|e| s.objects.contains(e));
    if speaks && let Some(row) = l.animation {
        out.gesture = Some(RowPlay {
            blend: paragon_core::game::performing::BLEND_CODE_FIFTH,
            object: speaker,
            row: row as i32,
        });
    }
    // A matching dialogue clip alone cannot voice a cut without a speak-line action.
    let voice = speaks
        .then(|| {
            if l.no_vo_in_game {
                return None;
            }
            // `BuildVoiceOverName` (0x007F2B70): the party leader's gender, core's rule.
            let leader = s.table.entity(s.party.leader).and_then(|e| s.creatures.get(e).ok());
            let female = paragon_core::conversation::voice::voice_female_of(leader);
            s.voices.voice(&file.voice_bank, l.text, female)
        })
        .flatten();
    // The speaker's face player starts the voice when its face's time passes 0 (`FacialAnimationPlayer::Update`
    // 0x00850FB0), a head with no face starting it at once; the line's length is the face's duration while the face
    // plays, else the sound's (`GetVoiceLength` 0x00A5D4D0).
    let timing = voice.as_ref().and_then(|v| s.faces.timing(speaker, &v.line));
    let length = speaks.then(|| {
        let voice = voice.as_ref().map_or(0.0, |v| {
            paragon_core::game_modes::staging::voice_length(timing.map(|t| t.duration), Some(v.seconds))
        });
        paragon_core::game_modes::staging::line_length(voice, l.no_vo_in_game)
    });
    let has_voice = voice.is_some();
    if let Some(clip) = voice {
        info!("voice {} ({:.1} s)", clip.line, clip.seconds);
        out.speak = Some(Speak {
            slot: VoiceSlot::Conversation,
            clip,
            speaker: Some(speaker),
            reverb: String::new(),
            keep_previous: Some(false), // the 0 pushed at 0x0068E8EF
            face_level: Speak::VOICE_LEVEL,
            actor_entity: None,
            cut_emitter: None,
        });
    } else if speaks && !l.no_vo_in_game {
        // ShowLine still calls PlayVoice for a missing clip (0x0068E916).
        // StopVoice (0x00A5DAD0) precedes Resolve, even when it fails.
        out.stop = Some(StopVoice {
            object: speaker,
            cancel_fade: false,
        });
    }
    Some(Voiced {
        speaker,
        has_voice,
        length,
        by_cut,
        dt: s.time.delta_secs(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::dialogue::DialoguePlugin;
    use crate::conversation::dialogue::starting::{entry_acts, start};
    use crate::conversation::schedule_order::{id_of, order_of};

    /// `GameModeController::Update` (0x00641F90) switches modes (0x00641F9A), then runs the client pass and
    /// `World_Update`, then the mode's update (0x00641FEA): the dialogue's request is filed before the world's frame,
    /// whose switch takes it, and the entry's acts and a release's clip are the switch's host part (`FrameSwitched`),
    /// in that order; the dialogue's update follows the frame, the cutscenes' before it; a release's clip is played
    /// after each of the two places in `Update` that make one (the creatures' updates and the mode's update); and each
    /// schedule builds with no cycle.
    #[test]
    fn the_dialogue_entry_precedes_the_creature_step_and_its_update_follows_it() {
        let mut app = App::new();
        app.add_plugins((
            bevy::time::TimePlugin,
            DialoguePlugin,
            crate::conversation::cutscene::CutscenePlugin,
        ))
        .add_systems(Update, crate::scripting::world_pass::world_frame);
        let frame = id_of(crate::scripting::world_pass::world_frame);
        let settle = id_of(crate::conversation::cutscene::frame_update::settle);
        let order = order_of(&mut app, Update);
        let at = |id: std::any::TypeId| order.iter().position(|t| *t == id).expect("registered");
        assert!(at(id_of(start)) < at(frame));
        assert!(at(frame) < at(id_of(choose)));
        let settles: Vec<usize> = order
            .iter()
            .enumerate()
            .filter(|(_, t)| **t == settle)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(settles.len(), 2);
        assert!(at(frame) < settles[0] && settles[0] < at(id_of(choose)));
        assert!(at(id_of(choose)) < settles[1]);
        assert!(at(id_of(crate::conversation::cutscene::line_following::hold_replies)) < at(id_of(choose)));
        let switched = order_of(&mut app, crate::scripting::world_pass::FrameSwitched);
        let at = |id: std::any::TypeId| switched.iter().position(|t| *t == id).expect("registered");
        assert!(at(id_of(entry_acts)) < at(settle));
    }

    /// Stale `DialogueInput` (reply or skip sent after a conversation ends or outside dialogue) must be
    /// discarded when no conversation is active so it can never leak into the next conversation
    /// (`0x0068F0F0` / `0x0068F1F0` / `0x0068D050`).
    #[test]
    fn stale_dialogue_input_is_dropped_when_no_conversation_is_playing() {
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.insert_resource(crate::world::level::Install(crate::test_support::empty_install()))
            .init_resource::<ScriptCache>()
            .init_resource::<Talks>()
            .init_resource::<Barks>()
            .init_resource::<Dialogue>()
            .init_resource::<DialogueInput>()
            .init_resource::<RepliesHeld>()
            .init_resource::<Time<crate::frame::Frame>>()
            .add_message::<KeyMessage>()
            .add_systems(Update, choose);

        for stale in [Some(0), Some(1), Some(3)] {
            app.world_mut().resource_mut::<DialogueInput>().0 = stale;
            app.update();
            assert_eq!(
                app.world().resource::<DialogueInput>().0,
                None,
                "stale DialogueInput({stale:?}) must be cleared while no conversation is playing"
            );
        }

        // Session teardown (`end_session`) also clears stale `DialogueInput`.
        app.world_mut().resource_mut::<DialogueInput>().0 = Some(2);
        crate::conversation::cutscene::end_session(app.world_mut());
        assert_eq!(app.world().resource::<DialogueInput>().0, None);
    }
}
