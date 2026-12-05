//! The dialogue's frame as the app runs it: the keys and the remote control read into the mode's two messages, the mode's
//! update (core's `DialogueMode::update`), and the line shown voiced.

use crate::audio::{Hush, Speak, VoiceSlot, Voices};
use crate::conversation::dialogue::DialogueInput;
use crate::conversation::dialogue::barks::Barks;
use crate::conversation::dialogue::open_conversation::{Dialogue, RepliesHeld};
use crate::conversation::dialogue::rules_host::{talk, talk_parts};
use crate::conversation::dialogue::talks::voice_of;
use crate::scripting::{ScriptObject, rules as seam};
use bevy::ecs::system::{SystemParam, SystemState};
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

/// What the dialogue's frame reads of the app beside the rules: the clock, the keys and the remote control's choice,
/// the cut's hold on the replies, the line's cut, the interface's tree.
#[derive(SystemParam)]
pub(super) struct ChooseFrame<'w, 's> {
    time: Res<'w, Time>,
    keys: MessageReader<'w, 's, crate::input::KeyMessage>,
    input: ResMut<'w, DialogueInput>,
    held: Res<'w, RepliesHeld>,
    cutscenes: Option<Res<'w, crate::conversation::cutscene::Cutscenes>>,
    tree: InterfaceTree<'w>,
}

/// Whether the speaker's face plays the conversation's voice: what the update is told of the line's voice.
#[derive(SystemParam)]
pub(super) struct SpeakerFace<'w, 's> {
    faces: Query<'w, 's, (&'static ScriptObject, &'static crate::creature::face::FacePlay)>,
    objects: crate::scripting::Objects<'w, 's>,
}

/// The keys' messages through the conversation mode's group (input.rs; `Input::RegisterActions` 0x006E30D0's fixed
/// bindings): 1 to 6 `SelectResponseMessage 0..5`, a reply chosen; Escape `SkipDialogMessage`, the line skipped. Each
/// is handled as the message is, before the mode's update (`GameModeDialog::Update` 0x0068DDD0), which then runs.
/// Exclusive: the choice, the skip and the update run the conversation's rules (its scripts and plots) over the whole
/// world.
pub(super) fn choose(world: &mut World, frame: &mut SystemState<ChooseFrame>, face: &mut SystemState<SpeakerFace>) {
    if !talk_parts(world) {
        return;
    }
    world.try_resource_scope(|world, mut dialogue: Mut<Dialogue>| {
        world.try_resource_scope(|world, mut barks: Mut<Barks>| {
            choose_with(world, frame, face, &mut dialogue, &mut barks);
        });
    });
}

/// [`choose`] with the dialogue mode and the bark manager held out of the world.
fn choose_with(
    world: &mut World,
    frame: &mut SystemState<ChooseFrame>,
    face: &mut SystemState<SpeakerFace>,
    dialogue: &mut Mut<Dialogue>,
    barks: &mut Mut<Barks>,
) {
    let Ok(mut f) = frame.get_mut(world) else {
        return;
    };
    // This frame's keys, read whatever happens below: a message left unread would be taken a frame late.
    let (mut skipped, mut response) = (false, None);
    for m in f.keys.read() {
        match *m {
            crate::input::KeyMessage::SkipDialog => skipped = true,
            crate::input::KeyMessage::SelectResponse(n) => response = Some(usize::from(n)),
            _ => {}
        }
    }
    if !dialogue.is_playing() {
        return;
    }
    let (dt, now) = (f.time.delta_secs(), f.time.elapsed_secs());
    let (mode, ambient) = (&mut dialogue.mode, &mut barks.0);
    // A line's cut holding its replies: nothing is chosen until they are offered (its skip is the cut's, cutscene.rs, and its
    // finish offers them); the lockout and the line's timer run down as the update has them on the cut's path (#436).
    if f.held.0 {
        talk(world, |talk| {
            mode.update(talk, ambient, dt, now, VoiceNow::default(), true)
        });
        return;
    }
    let given = f.input.0.take();
    let playing_cut = f.cutscenes.as_ref().and_then(|c| c.playing.as_ref());
    let (runs_on, line_cut) = (
        playing_cut.is_some_and(|p| p.runs_on_past_voice()),
        playing_cut.is_some_and(|p| p.is_line_cut()),
    );
    #[cfg(feature = "gui")]
    let tree = f.tree.as_ref().map(|t| t.0.clone());
    #[cfg(not(feature = "gui"))]
    let _ = &f.tree;
    let selected = response.or_else(|| given.filter(|g| *g > 0).map(|g| g - 1));
    if let Some(index) = selected.filter(|_| mode.offered()) {
        let waits = mode.continue_waits_for_click(runs_on);
        let call = talk(world, |talk| mode.select(talk.files, waits, index)).flatten();
        // The interface's reply list hears of the choice; a build without the interface has none to tell.
        #[cfg(feature = "gui")]
        if let (Some(call), Some(tree)) = (call, tree.as_ref()) {
            tree.lock().unwrap().invokes.push(call);
        }
        #[cfg(not(feature = "gui"))]
        let _ = call;
    }
    // While a line's cut plays a Skip is cutscene.rs's, which asks the cut for its next marker.
    if !line_cut && (skipped || given == Some(0)) {
        talk(world, |talk| mode.skip(talk, None));
    }
    let face_playing = face.get(world).is_ok_and(|f| {
        mode.speaker()
            .and_then(|s| f.faces.get(f.objects.entity(s)?).ok())
            .is_some_and(|(_, p)| p.plays_conversation_voice())
    });
    let voice = VoiceNow {
        face_playing,
        line_cut: mode.plays_cut(),
    };
    talk(world, |talk| mode.update(talk, ambient, dt, now, voice, false));
    dialogue.follow_source(&world.resource::<crate::world::level::Install>().0);
    if !dialogue.is_playing() {
        info!("conversation ends");
    }
}

/// What the line's voice reads of the app: the clock, the voices, the speaker's face, and what it keeps between frames
/// (whether a conversation played, the speaker to put back in its pause).
#[derive(SystemParam)]
pub(super) struct VoiceScene<'w, 's> {
    time: Res<'w, Time>,
    voices: Res<'w, Voices>,
    faces: crate::creature::face::FaceLookup<'w, 's>,
    was_playing: Local<'s, bool>,
    revert: Local<'s, Option<u32>>,
}

/// What [`voice_line`] tells the audio and the performers, written once the line's rule has run.
#[derive(Default)]
struct VoiceOut {
    rows: Vec<crate::scripting::performer::play_rows::PlayRow>,
    cancel: bool,
    hush: bool,
    speak: Option<Speak>,
}

/// The line's voicing the mode is told of (`DialogueMode::line_voiced`).
struct Voiced {
    speaker: u32,
    has_voice: bool,
    length: Option<f32>,
    by_cut: bool,
    dt: f32,
}

/// The rest of `ShowLine` (0x0068E250) for the line shown, once a line: the last line's voice stopped and its speaker
/// put back in its pause where it reverts (`TakeReply` 0x0068D98C); then, for a staged line with no cut whose speaker
/// exists, its gesture (0x0068E973) and its voice (0x0068E8EF), and the line's length from it told to the mode; a
/// line's cut has its own voice (cutscene.rs). The conversation's end stops its voice. Exclusive: the line's length is
/// told to the conversation's rules over the whole world.
pub(super) fn voice_line(world: &mut World, scene: &mut SystemState<VoiceScene>) {
    if !talk_parts(world) {
        return;
    }
    world.try_resource_scope(|world, mut dialogue: Mut<Dialogue>| {
        let mut out = VoiceOut::default();
        let voiced = scene
            .get(world)
            .ok()
            .and_then(|mut s| voice_of_line(&mut s, seam::rules(world), &mut dialogue, &mut out));
        if let Some(v) = voiced {
            let mode = &mut dialogue.mode;
            talk(world, |talk| {
                mode.line_voiced(talk, Some(v.speaker), v.has_voice, v.length, v.by_cut, v.dt)
            });
        }
        for row in out.rows {
            world.write_message(row);
        }
        if out.cancel {
            world.write_message(crate::audio::CancelFadeOut(VoiceSlot::Conversation));
        }
        if let Some(speak) = out.speak {
            world.write_message(speak);
        }
        if out.hush {
            world.write_message(Hush(VoiceSlot::Conversation));
        }
    });
}

/// [`voice_line`]'s reading of the line shown: what it plays put in `out`, and the voicing the mode is to be told of,
/// none where no line is to be voiced.
fn voice_of_line(
    s: &mut VoiceScene,
    world: &paragon_core::world::World,
    dialogue: &mut Mut<Dialogue>,
    out: &mut VoiceOut,
) -> Option<Voiced> {
    // The previous voice's stop (`AnimBase::StopVoice` 0x00A5D360) resets its face at once where the skip's flag is set
    // (`CancelFadeOut` 0x0084E790), else the face eases to rest.
    let reset = dialogue.resets_face();
    if !dialogue.is_playing() {
        if std::mem::take(&mut *s.was_playing) {
            out.cancel = reset;
            out.hush = true;
        }
        if let Some(object) = s.revert.take() {
            out.rows
                .push(crate::scripting::performer::play_rows::PlayRow { object, row: 1 });
        }
        return None;
    }
    *s.was_playing = true;
    let mode = &mut dialogue.mode;
    if !mode.take_line_to_voice() {
        return None;
    }
    if let Some(object) = s.revert.take() {
        out.rows
            .push(crate::scripting::performer::play_rows::PlayRow { object, row: 1 });
    }
    let (Some(line), Some(speaker), Some(file)) = (mode.shown_line(), mode.speaker(), mode.file()) else {
        return None;
    };
    let l = file.line(line).cloned()?;
    let bank = file.voice_bank.clone();
    let speaks = mode.stages_line() && !l.cutscene && world.get(speaker).is_some();
    if speaks {
        if let Some(row) = l.animation {
            out.rows.push(crate::scripting::performer::play_rows::PlayRow {
                object: speaker,
                row: row as i32,
            });
        }
        if l.revert_animation {
            *s.revert = Some(speaker);
        }
    }
    let by_cut = mode.plays_cut();
    let voice = (by_cut || speaks)
        .then(|| voice_of(&s.voices, world, &bank, l.text, l.no_vo_in_game))
        .flatten();
    // The speaker's face player starts the voice when its face's time passes 0 (`FacialAnimationPlayer::Update` 0x00850FB0),
    // a head with no face starting it at once; the line's length is the face's duration while the face plays, else the
    // sound's (`GetVoiceLength` 0x00A5D4D0).
    let timing = voice
        .as_ref()
        .filter(|_| !by_cut)
        .and_then(|v| s.faces.timing(speaker, &v.name));
    let length = speaks.then(|| {
        let voice = voice.as_ref().map_or(0.0, |v| {
            paragon_core::game_modes::staging::voice_length(timing.map(|t| t.duration), Some(v.seconds))
        });
        paragon_core::game_modes::staging::line_length(voice, l.no_vo_in_game)
    });
    let has_voice = voice.is_some();
    out.cancel = reset;
    match voice.filter(|_| !by_cut) {
        Some(clip) => {
            info!("voice {} ({:.1} s)", clip.name, clip.seconds);
            out.speak = Some(Speak {
                slot: VoiceSlot::Conversation,
                clip,
                speaker: Some(speaker),
                reverb: String::new(),
                keep_previous: Some(false), // the 0 pushed at 0x0068E8EF
            });
        }
        None => out.hush = true,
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

    /// The ids of the systems of `label`'s schedule in the order it runs them, the schedule built with no cycle.
    fn order_of(app: &mut App, label: impl bevy::ecs::schedule::ScheduleLabel + Clone) -> Vec<std::any::TypeId> {
        use bevy::ecs::schedule::Schedules;
        let mut schedules = app.world_mut().remove_resource::<Schedules>().unwrap();
        let schedule = schedules.get_mut(label).unwrap();
        if let Err(e) = schedule.initialize(app.world_mut()) {
            panic!(
                "the schedule must build with no cycle: {}",
                e.to_string(schedule.graph(), app.world())
            );
        }
        let order = schedule
            .systems()
            .expect("initialized")
            .map(|(_, system)| system.system_type())
            .collect();
        app.world_mut().insert_resource(schedules);
        order
    }

    fn id_of<M, F: IntoSystem<(), (), M>>(f: F) -> std::any::TypeId {
        use bevy::ecs::system::System as _;
        IntoSystem::into_system(f).system_type()
    }

    /// `GameModeController::Update` (0x00641F90) switches modes (0x00641F9A), then runs the client pass and `World_Update`,
    /// then the mode's update (0x00641FEA): the dialogue's request is filed before the world's frame, whose switch takes it,
    /// and the entry's acts and a release's clip are the switch's host part (`FrameSwitched`), in that order; the dialogue's
    /// update follows the frame, the cutscenes' before it; a release's clip is played after each of the two places in
    /// `Update` that make one (the creatures' updates and the mode's update); and each schedule builds with no cycle.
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
}
