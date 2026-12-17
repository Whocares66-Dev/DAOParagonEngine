//! Script sound requests (`PlaySound`, `StopSound`, `PlaySoundSet`, `SetMusicIntensity`, sound objects).

use super::interface::{InterfaceSound, InterfaceSounds};
use crate::audio::Speak;
use crate::audio::mixer::Mixer;
use crate::audio::music::MusicCommand;
use crate::vector::ToGlam;
use bevy::prelude::*;
use paragon_core::audio::sound_set::{ProjectStep, SoundSetBags, disables_2da_probabilities};
use paragon_core::gui::sound::SoundRequest;
use paragon_data::tables::Tables;
use std::borrow::Cow;

/// The group of a sound set's project whose properties `SetSoundSet` reads, and the property (0x00B10670 is the name's
/// string; DAOLib dev/AUDIO.md, "0x006BD0E0 in full").
const VOICE_GROUP: &str = "VO";
const DISABLE_2DA_PROBABILITIES: &str = "Disable2DAProbabilities";

/// A creature's sound set (`paragon_core::world::creature::set_sound_set::sound_set`, `ss_<name>`), the line of its
/// entry the exe's backend plays (`ForScript_PlaySoundSet` 0x006B5740, ported as
/// `paragon_core::audio::sound_set::choose_line`: the shuffle bag, the probability, the rolls): `sst_<set>` says how
/// many lines the entry has, `sse_<set>` row entry * 100 + i the talk-table string of line i; the voice is
/// `<set>/VO/<strref>_m`. Answers the set and the line's string reference.
fn sound_set_line(
    install: &paragon_assets::Index,
    random: &mut paragon_core::random::Randoms,
    voice: Option<&paragon_core::game::combat::CreatureData>,
    bags: &mut SoundSetBags,
    (set, entry, probability): (&str, i32, f32),
) -> Option<(String, u32)> {
    // The creature's own set as the call read it (+0x96C: its template's, SetSoundSet's or a save's), not empty
    // (`for_script_play_sound_set_gate`).
    let set = set.trim().to_ascii_lowercase();
    let count = install.table_number(&format!("sst_{set}.gda"), entry, "Count").ok()? as i32;
    let entries = format!("sse_{set}.gda");
    let strid = |row: i32| install.table_number(&entries, row, "StrID").ok().map(|v| v as i32);
    let tables = paragon_core::audio::sound_set::EntryTables {
        count,
        lines: (0..count.max(0)).map(|i| strid(entry * 100 + i)).collect(),
        override_probability: probability,
        // The creature's byte +0x969, read at 0x006B59B7 when the probability argument is 0.
        ignores_probabilities: voice.is_some_and(|c| c.voice.ignores_probabilities),
        type_probability: install
            .table_number("ss_types.gda", entry, "Probability")
            .ok()
            .map(|v| v as f32),
        use_modifier: install
            .table_number("ss_types.gda", entry, "BUseProbablityModifier")
            .map_or(1, |v| v as i32),
        modifier: install
            .table_number("ss_probabilitymodif.gda", count, "ProbabilityModifier")
            .ok()
            .map(|v| v as f32),
    };
    let strref = paragon_core::audio::sound_set::choose_line(bags, random, &set, entry, &tables)?;
    Some((set, strref as u32))
}

/// Whether a sound set's project has its `VO` group's `Disable2DAProbabilities` at 1, as `SoundManager::LoadSoundSet`
/// (0x005B80B0, the project found by name) gives it through `CContentBank_FMOD::GetGroupProperty` and
/// `SetSoundSet` tests it (0x006BD1EB: not 1, skip). A project that is not loaded or has no such property answers
/// false, as LoadSoundSet does (it returns before writing the value).
fn load_sound_set(bank: &crate::audio::soundbank::SoundBank, set: &str) -> bool {
    // The project found by name and not null (the test at 0x005B80F3: none answers false, XOR AL,AL at 0x005B8111), its
    // `GetGroupProperty` called (CALL at 0x005B8109, slot 5 of the bank's vtable).
    disables_2da_probabilities(
        bank.project(set)
            .and_then(|fev| fev.group_property(VOICE_GROUP, DISABLE_2DA_PROBABILITIES)),
    )
}

fn lower_into<'a>(scratch: &'a mut String, value: &'a str) -> &'a str {
    if value.bytes().any(|b| b.is_ascii_uppercase()) {
        scratch.clear();
        scratch.push_str(value);
        scratch.make_ascii_lowercase();
        scratch.as_str()
    } else {
        value
    }
}

/// What the scripts asked of the sound since the last frame. A sound set's line is `ForScript_PlaySoundSet`'s
/// (0x006B5740), as `ScriptCommand::PLAYSOUNDSET` calls it (0x006625D3) and the party picker's select does
/// (0x007660F2).
///
/// Processes sound requests with the creatures' voice flags and shared random stream borrowed directly.
pub(super) fn script_requests(
    mut requests: MessageReader<SoundRequest>,
    r: RequestReads,
    mut output: RequestOutput,
    mut bags: Local<SoundSetBags>,
    mut lowercase: Local<String>,
) {
    let _phase = paragon_assets::profile::phase("sys gamesound::script_requests");
    if requests.is_empty() {
        return;
    }
    for request in requests.read() {
        match request {
            // `PlayGUISound` (the party's selection's Click, 0x006368F0): the interface sounds play it
            // (`interface_sounds`).
            SoundRequest::Gui { row, column } => {
                r.interface.send(InterfaceSound::Play(*row, Cow::Borrowed(column)));
            }
            // `ScriptCommand::PLAYSOUND` (0x0065CEB0) calls `SoundManager::PlayOneShot(path, &position, 0, 0)`
            // (0x005BC7F0): the event resolved, placed (`Set3DPosition`, which a 2-D event does not hear) and
            // started with no cutscene scale (`Start(0, 0)`), as every one-shot is: [`start_event`]'s start,
            // its looping parts looping until StopSound finds the path.
            //
            // [`start_event`]: crate::audio::creature_sound::start_event
            SoundRequest::Play { event, position, .. } => {
                crate::audio::creature_sound::start_event(
                    &mut output.mixer,
                    &r.listener,
                    event,
                    position.glam(),
                    true,
                    true,
                    crate::audio::mixer::EventOwner::Manager,
                    false,
                    &[],
                    "script",
                );
            }
            // `ForScript_PlaySound(path, 0, 0, 0)` (0x005BC7F0): no place, so 2-D at the listener.
            SoundRequest::Engine(path) => {
                crate::audio::creature_sound::play_event(
                    &mut output.mixer,
                    &r.listener,
                    path,
                    r.listener.at,
                    false,
                    &[],
                    "engine",
                );
            }
            SoundRequest::Stop { event } => output.mixer.stop_sound(event),
            SoundRequest::MusicIntensity(order) => {
                output.music.write(MusicCommand::State(*order));
            }
            SoundRequest::MusicReturnToMain => _ = output.music.write(MusicCommand::ReturnToMain),
            SoundRequest::SoundSet {
                creature,
                set,
                entry,
                probability,
                force,
            } => {
                play_sound_set_request(
                    &r,
                    &mut output,
                    &mut bags,
                    *creature,
                    (set, *entry, *probability),
                    *force,
                );
            }
            // The sets `SetSoundSet` (0x006BD0E0) assigned, in the one stream with the lines asked: each project's
            // `Disable2DAProbabilities` raises the creature's flag (+0x969) at the assignment (0x006BD1EB), never
            // lowered. The manager holds each project once per load (0x005BA220) and lets it go, its shuffle bags with
            // it, at its last unload (0x005B8630): the set a creature left or was destroyed with.
            SoundRequest::Project(ProjectStep::Unload(set)) => {
                bags.unload_project(lower_into(&mut lowercase, set.trim()));
            }
            SoundRequest::Project(ProjectStep::Load(creature, set)) => {
                let lower = lower_into(&mut lowercase, set);
                let held = output.mixer.bank.project(lower).is_some();
                bags.load_project(lower.trim(), held);
                if load_sound_set(&output.mixer.bank, lower)
                    && let Some(entity) = output.table.entity(*creature)
                    && output
                        .creatures
                        .get(entity)
                        .is_ok_and(|c| !c.voice.ignores_probabilities)
                    && let Ok(mut c) = output.creatures.get_mut(entity)
                {
                    c.voice.ignores_probabilities = true; // 0x006BD1ED
                }
            }
            // The object's own: the scripts' sound commands name it by its id, an object of the area's own
            // sound list that the area's load made (level.rs) and the audio host follows.
            SoundRequest::StartObject(o) => {
                let n = output.ambience.play(*o, &mut output.mixer, &r.listener);
                debug!("sound object {o}: played ({n} objects)");
            }
            SoundRequest::StopObject(o) => {
                for v in output.ambience.stop(*o) {
                    output.mixer.stop_event(v, false);
                }
                debug!("sound object {o}: stopped");
            }
        }
    }
}

fn play_sound_set_request(
    r: &RequestReads,
    output: &mut RequestOutput,
    bags: &mut SoundSetBags,
    creature: u32,
    (set, entry, probability): (&str, i32, f32),
    force: bool,
) {
    debug!("sound set: object {creature} entry {entry} probability {probability}");
    // The object is the backend's own `this`, so the line is drawn whether or not it is in the
    // scene or within earshot; what follows the draw (0x006B58BB bag draw, 0x006B5A78 roll) is
    // playback alone.
    let (found, forced, female) = {
        // In the party picker, `SelectEntry`/`DeselectEntry` speak through the stage clone (which stands at the stage
        // camera, even when the follower is not spawned in the current level).
        #[cfg(feature = "gui")]
        let stage_entity = r.stage.iter().find(|(c, _)| c.0 == creature).map(|(_, e)| e);
        #[cfg(not(feature = "gui"))]
        let stage_entity = None;
        let found = stage_entity
            .or_else(|| r.objects.entity(creature))
            .and_then(|e| r.creatures.get(e).ok());
        // The creature's model's voice (0x006B579D, `IsVoicePlaying` 0x00A5C9E0): checks all active voices owned by
        // this speaker across cries, ambient barks, and dialogue.
        let voice_playing = found.is_some_and(|entity| {
            let creature_voice = crate::audio::VoiceSlot::Bark(entity);
            r.barking
                .iter()
                .any(|(s, speaker)| s.0 == creature_voice || speaker == Some(&crate::audio::VoiceSpeaker(creature)))
        });
        let forced = paragon_core::audio::sound_set::for_script_play_sound_set_gate(entry, force, voice_playing, set);
        // `BuildVoiceOverName` (0x007F2B70, called by `PlaySoundSetVoice` 0x0069FE50) asks the
        // party leader's gender. PlaySoundSetVoice's CALL to BuildVoiceOverName, 0x0069FED3.
        let female = paragon_core::conversation::voice::voice_female_of(
            output
                .table
                .entity(output.party.leader)
                .and_then(|e| output.creatures.get(e).ok()),
        );
        (found, forced, female)
    };
    let Some(forced) = forced else {
        return;
    };
    // The draws come before the audibility gates (0x006B58C6 takes the bag's line whatever the
    // listener's distance), so the shuffle bag and the shared generator advance as the exe's do.
    let Some((set, strref)) = sound_set_line(
        &r.install.0,
        &mut output.random,
        output.table.entity(creature).and_then(|e| output.creatures.get(e).ok()),
        bags,
        (set, entry, probability),
    ) else {
        debug!("sound set: object {creature} entry {entry}: no line");
        return;
    };
    let Some(entity) = found else {
        return;
    };
    let creature_voice = crate::audio::VoiceSlot::Bark(entity);
    // `PlaySoundSetVoice` (0x0069FE50), forced (entry 18's included): the creature's voice stopped
    // with its face's fade cut where its model has one (`HasVoice` 0x00A5C9D0, which the slot's
    // stop answers: nothing of it, nothing stopped). Unforced, the voice is replaced only by a line
    // that plays, as a `Speak` does. The voice takes the reverb preset name the creature's body
    // emitter holds (+0x870, pushed at 0x0069FF3F).
    let emitter_reverb = r.emitters.get(entity).map_or("", |preset| preset.0.as_str());
    let voice = paragon_core::audio::sound_set::play_sound_set_voice(
        &set,
        strref,
        forced,
        female,
        |p| output.mixer.bank.event(p).is_some(),
        emitter_reverb,
    );
    if voice.stop_previous {
        output.cancel_fade.write(crate::audio::CancelFadeOut(creature_voice));
        output.hush.write(crate::audio::Hush(creature_voice));
        for (active_slot, active_speaker) in &r.barking {
            if active_slot.0 != creature_voice && active_speaker == Some(&crate::audio::VoiceSpeaker(creature)) {
                output.cancel_fade.write(crate::audio::CancelFadeOut(active_slot.0));
                output.hush.write(crate::audio::Hush(active_slot.0));
            }
        }
    }
    let resolved_event = output.mixer.bank.event(&voice.event);
    // A creature's set of cries (`ss_shambling_corpse`, the monsters'): the line is an event of its own,
    // `<set>/VO/<strref>_m`, whose definition draws one of several waves (corpse_attack_01..05), not a wave of the
    // line's name. Either way the voice goes through `PlayVoice` (`audio::speak`, keeping the previous voice: the 1
    // pushed at 0x0069FF40), which a forced line stopped above (an unforced one was turned away while it played,
    // 0x006B57B6).
    let clip = r.voices.voice(&set, strref, female).or_else(|| {
        resolved_event.is_some().then(|| crate::audio::VoiceClip {
            name: voice.event.replacen("/VO/", "/", 1),
            seconds: 0.0,
            tone: None,
        })
    });
    let Some(clip) = clip else {
        debug!("sound set: object {creature} entry {entry}: no voice for {set} {strref}");
        return;
    };
    debug!("sound set: {creature} entry {entry}: {}", clip.name);
    output.speak.write(Speak {
        slot: creature_voice,
        clip,
        speaker: Some(creature),
        reverb: voice.reverb,
        keep_previous: Some(true), // the 1 pushed at 0x0069FF40
    });
}

/// Resources, component writes and messages produced by script sound requests.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct RequestOutput<'w, 's> {
    mixer: ResMut<'w, Mixer>,
    ambience: ResMut<'w, crate::audio::ambience::Ambience>,
    random: ResMut<'w, paragon_core::random::Randoms>,
    table: Res<'w, paragon_core::world::state::object_table::Objects>,
    creatures: Query<'w, 's, &'static mut paragon_core::game::combat::CreatureData>,
    party: Res<'w, paragon_core::game::party::PartyData>,
    music: MessageWriter<'w, MusicCommand>,
    speak: MessageWriter<'w, Speak>,
    hush: MessageWriter<'w, crate::audio::Hush>,
    cancel_fade: MessageWriter<'w, crate::audio::CancelFadeOut>,
}

/// What the scripts' sound requests read of the app: the messages, the install's voices, the listener, the emitters,
/// the interface's sounds, the creatures drawn and the voices sounding. A creature's place is where it stands this
/// frame, its transforms brought up to date (`transforms`, [`crate::transforms::world_transform`]): the requests are
/// played in `Update`, before the frame's propagation, and a creature a script made this frame is drawn but not yet
/// propagated.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct RequestReads<'w, 's> {
    install: Res<'w, crate::world::level::Install>,
    voices: Res<'w, crate::audio::Voices>,
    listener: Res<'w, crate::audio::mixer::Listener>,
    emitters: Query<'w, 's, &'static crate::audio::creature_sound::BodyReverb>,
    creatures: Query<'w, 's, Entity, With<GlobalTransform>>,
    objects: crate::scripting::ObjectDrawings<'w, 's>,
    #[cfg(feature = "gui")]
    stage: Query<'w, 's, (&'static crate::ui::picker_stage::PickerClone, Entity)>,
    barking: Query<
        'w,
        's,
        (
            &'static crate::audio::Speaking,
            Option<&'static crate::audio::VoiceSpeaker>,
        ),
    >,
    interface: Res<'w, InterfaceSounds>,
}
