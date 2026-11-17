//! The dialogue's frame as the app runs it: the keys and the remote control read into the mode's two messages, the mode's
//! update (core's `DialogueMode::update`), and the line shown voiced.

use crate::audio::{Hush, Speak, VoiceSlot, Voices};
use crate::conversation::dialogue::DialogueInput;
use crate::conversation::dialogue::barks::Barks;
use crate::conversation::dialogue::open_conversation::{Dialogue, RepliesHeld};
use crate::conversation::dialogue::rules_host::TalkWorld;
use crate::conversation::dialogue::talks::voice_of;
use crate::scripting::ScriptObject;
use bevy::prelude::*;
use paragon_core::conversation::dialogue_mode::VoiceNow;

/// The interface's tree, which hears of a reply chosen; nothing in a build without the interface.
#[cfg(feature = "gui")]
type InterfaceTree<'w> = Option<Res<'w, crate::ui::gui::SharedTree>>;
#[cfg(not(feature = "gui"))]
type InterfaceTree<'w> = std::marker::PhantomData<&'w ()>;

/// A conversation's voice began to sound (its speaker's face started it, 0x00850FB0, or no face did): the line's voice ends
/// its length after.
pub(super) fn voice_began(
    mut began: MessageReader<crate::audio::VoiceBegan>,
    mut dialogue: ResMut<Dialogue>,
    time: Res<Time>,
) {
    for b in began.read().filter(|b| b.slot == VoiceSlot::Conversation) {
        dialogue.voice_began(time.elapsed_secs(), b.seconds);
    }
}

/// The keys' messages through the conversation mode's group (input.rs; `Input::RegisterActions` 0x006E30D0's fixed
/// bindings): 1 to 6 `SelectResponseMessage 0..5`, a reply chosen; Escape `SkipDialogMessage`, the line skipped. Each is
/// handled as the message is, before the mode's update (`GameModeDialog::Update` 0x0068DDD0), which then runs.
pub(super) fn choose(
    time: Res<Time>,
    mut keys: MessageReader<crate::input::KeyMessage>,
    mut input: ResMut<DialogueInput>,
    mut talk: TalkWorld,
    mut dialogue: ResMut<Dialogue>,
    mut barks: ResMut<Barks>,
    held: Res<RepliesHeld>,
    faces: Query<(&ScriptObject, &crate::creature::face::FacePlay)>,
    cutscenes: Option<Res<crate::conversation::cutscene::Cutscenes>>,
    tree: InterfaceTree,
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
    if !dialogue.is_playing() {
        return;
    }
    let (dt, now) = (time.delta_secs(), time.elapsed_secs());
    let (mode, ambient) = (&mut dialogue.mode, &mut barks.0);
    // A line's cut holding its replies: nothing is chosen until they are offered (its skip is the cut's, cutscene.rs, and its
    // finish offers them); the lockout and the line's timer run down as the update has them on the cut's path (#436).
    if held.0 {
        talk.talk(|talk| mode.update(talk, ambient, dt, now, VoiceNow::default(), true));
        return;
    }
    let given = input.0.take();
    let playing_cut = cutscenes.as_ref().and_then(|c| c.playing.as_ref());
    let selected = response.or_else(|| given.filter(|g| *g > 0).map(|g| g - 1));
    if let Some(index) = selected.filter(|_| mode.offered()) {
        let waits = mode.continue_waits_for_click(playing_cut.is_some_and(|p| p.runs_on_past_voice()));
        let call = talk.talk(|talk| mode.select(talk.files, waits, index));
        // The interface's reply list hears of the choice; a build without the interface has none to tell.
        #[cfg(feature = "gui")]
        if let (Some(call), Some(tree)) = (call, tree.as_ref()) {
            tree.0.lock().unwrap().invokes.push(call);
        }
        #[cfg(not(feature = "gui"))]
        let _ = (call, &tree);
    }
    // While a line's cut plays a Skip is cutscene.rs's, which asks the cut for its next marker.
    if !playing_cut.is_some_and(|p| p.is_line_cut()) && (skipped || given == Some(0)) {
        talk.talk(|talk| mode.skip(talk, None));
    }
    let voice = VoiceNow {
        face_playing: mode
            .speaker()
            .is_some_and(|s| faces.iter().any(|(o, p)| o.0 == s && p.plays_conversation_voice())),
        line_cut: mode.plays_cut(),
    };
    talk.talk(|talk| mode.update(talk, ambient, dt, now, voice, false));
    dialogue.follow_source(&talk.install.0);
    if !dialogue.is_playing() {
        info!("conversation ends");
    }
}

/// The rest of `ShowLine` (0x0068E250) for the line shown, once a line: the last line's voice stopped and its speaker put
/// back in its pause where it reverts (`TakeReply` 0x0068D98C); then, for a staged line with no cut whose speaker exists, its
/// gesture (0x0068E973) and its voice (0x0068E8EF), and the line's length from it told to the mode; a line's cut has its own
/// voice (cutscene.rs). The conversation's end stops its voice.
pub(super) fn voice_line(
    time: Res<Time>,
    mut talk: TalkWorld,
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
    // The previous voice's stop (`AnimBase::StopVoice` 0x00A5D360) resets its face at once where the skip's flag is set
    // (`CancelFadeOut` 0x0084E790), else the face eases to rest.
    let reset = dialogue.resets_face();
    if !dialogue.is_playing() {
        if std::mem::take(&mut *was_playing) {
            if reset {
                cancel.write(crate::audio::CancelFadeOut(VoiceSlot::Conversation));
            }
            hush.write(Hush(VoiceSlot::Conversation));
        }
        if let Some(object) = revert.take() {
            rows.write(crate::scripting::performer::play_rows::PlayRow { object, row: 1 });
        }
        return;
    }
    *was_playing = true;
    let mode = &mut dialogue.mode;
    if !mode.take_line_to_voice() {
        return;
    }
    if let Some(object) = revert.take() {
        rows.write(crate::scripting::performer::play_rows::PlayRow { object, row: 1 });
    }
    let (Some(line), Some(speaker), Some(file)) = (mode.shown_line(), mode.speaker(), mode.file()) else {
        return;
    };
    let Some(l) = file.line(line).cloned() else { return };
    let bank = file.voice_bank.clone();
    let speaks = mode.stages_line() && !l.cutscene && talk.world.0.get(speaker).is_some();
    if speaks {
        if let Some(row) = l.animation {
            rows.write(crate::scripting::performer::play_rows::PlayRow {
                object: speaker,
                row: row as i32,
            });
        }
        if l.revert_animation {
            *revert = Some(speaker);
        }
    }
    let by_cut = mode.plays_cut();
    let voice = (by_cut || speaks)
        .then(|| voice_of(&voices, &talk.world, &bank, l.text, l.no_vo_in_game))
        .flatten();
    // The speaker's face player starts the voice when its face's time passes 0 (`FacialAnimationPlayer::Update` 0x00850FB0),
    // a head with no face starting it at once; the line's length is the face's duration while the face plays, else the
    // sound's (`GetVoiceLength` 0x00A5D4D0).
    let timing = voice
        .as_ref()
        .filter(|_| !by_cut)
        .and_then(|v| faces.timing(speaker, &v.name));
    let length = speaks.then(|| {
        let voice = voice.as_ref().map_or(0.0, |v| {
            paragon_core::game_modes::staging::voice_length(timing.map(|t| t.duration), Some(v.seconds))
        });
        paragon_core::game_modes::staging::line_length(voice, l.no_vo_in_game)
    });
    let has_voice = voice.is_some();
    let dt = time.delta_secs();
    talk.talk(|talk| mode.line_voiced(talk, Some(speaker), has_voice, length, by_cut, dt));
    if reset {
        cancel.write(crate::audio::CancelFadeOut(VoiceSlot::Conversation));
    }
    match voice.filter(|_| !by_cut) {
        Some(clip) => {
            info!("voice {} ({:.1} s)", clip.name, clip.seconds);
            speak.write(Speak {
                slot: VoiceSlot::Conversation,
                clip,
                speaker: Some(speaker),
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
