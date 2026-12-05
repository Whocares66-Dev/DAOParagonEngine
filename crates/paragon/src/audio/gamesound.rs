//! The game's sound beyond the voice of conversations (#30): the mixer, the music, the ambience,
//! and the scripts' sound requests (PlaySound, StopSound, SetMusicIntensity; DAOLib
//! dev/script_commands/sounds.md). dev/AUDIO.md is the plan.
//!
//! PARAGON_SOUND=off plays none of it (the voice of conversations is PARAGON_VOICE's).

use crate::audio::Speak;
use crate::audio::ambience::AmbiencePlugin;
use crate::audio::mixer::{Mixer, MixerPlugin, Spatial, VoiceId, VoiceSpec};
use crate::audio::music::{MusicCommand, MusicPlugin};
use crate::audio::soundbank::{SoundBank, parts};
use crate::scripting::rules;
use crate::vector::ToGlam;
use bevy::prelude::*;
use paragon_core::audio::event::Repeat;
use paragon_core::audio::event::{MODE_CUSTOM_ROLLOFF, MODE_HEAD_RELATIVE, fade_out_seconds};
use paragon_core::audio::sound_set::{ProjectStep, disables_2da_probabilities};
use paragon_core::gui::sound::SoundRequest;
use paragon_data::tables::Tables;
use std::path::PathBuf;
use std::sync::Arc;

pub struct GameSoundPlugin(pub PathBuf);

/// The manager's settings (`sound_settings.gda`, `Settings::Load` 0x005B5F20), read once the install is open.
fn read_sound_settings(install: Res<crate::world::level::Install>, mut mixer: ResMut<Mixer>) {
    mixer.settings = crate::audio::mixer::read_sound_settings(&install.0);
}

impl Plugin for GameSoundPlugin {
    fn build(&self, app: &mut App) {
        let mixer = Mixer::new(Arc::new(SoundBank::new(&self.0)));
        let off = mixer.off;
        app.insert_resource(mixer)
            .add_message::<crate::audio::creature_sound::ClipSound>()
            .init_resource::<InterfaceSounds>()
            .add_systems(Startup, read_sound_settings)
            .add_plugins(MixerPlugin);
        if off {
            info!("sound: PARAGON_SOUND=off");
            return;
        }
        app.add_plugins((
            MusicPlugin,
            crate::audio::ducking::DuckingPlugin,
            AmbiencePlugin,
            crate::audio::creature_sound::CreatureSoundPlugin,
            crate::audio::occlusion::OcclusionPlugin,
        ))
        .init_resource::<CutsceneVoices>()
        .add_message::<ProjectStep>()
        .add_message::<SoundRequest>()
        .add_systems(
            Update,
            // What the scripts asked of the sound in the world pass and what the movies asked in the interface's update,
            // each in the frame it was asked, as the exe's calls play at once: the world's lists relayed just before
            // their reader (crate::boundary), which runs every frame.
            (
                (
                    (
                        crate::boundary::relay(project_steps),
                        crate::boundary::relay(sounds_asked),
                        script_requests,
                    )
                        .chain(),
                    cutscene_sounds,
                    interface_sounds,
                ),
                start_music,
            )
                .chain()
                .after(crate::frame::InterfaceUpdateSet),
        );
    }
}

/// The creatures' calls on the sound projects since the last frame, in the order made (`World::sound_set_steps`), taken for
/// [`script_requests`].
fn project_steps(world: &mut paragon_core::world::WorldState) -> Vec<ProjectStep> {
    std::mem::take(&mut world.sound_set_steps)
}

/// The sound functions' requests since the last frame, in the order made (`Interface::sounds`), taken for
/// [`script_requests`].
fn sounds_asked(world: &mut paragon_core::world::WorldState) -> Vec<SoundRequest> {
    std::mem::take(&mut world.interface.sounds)
}

/// What a movie asks of the sound.
#[derive(Debug, Clone, PartialEq, Eq)]
enum InterfaceSound {
    /// `PlayGUISound`: a row of `sound_gui` and a column.
    Play(i32, String),
    /// `StopGUISound`: the same.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))] // the interface movies ask; without them nothing does
    Stop(i32, String),
    /// `PlaySound`: an event by its path (`GUIManager::PlaySound` 0x00522BF0).
    #[cfg_attr(not(feature = "gui"), allow(dead_code))] // the interface movies ask; without them nothing does
    Event(String),
}

/// The interface sounds the movies asked for, taken by [`interface_sounds`].
#[derive(Resource, Default, Clone)]
pub struct InterfaceSounds(Arc<std::sync::Mutex<Vec<InterfaceSound>>>);

impl InterfaceSounds {
    fn send(&self, sound: InterfaceSound) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(sound);
    }

    pub fn push(&self, row: i32, column: &str) {
        self.send(InterfaceSound::Play(row, column.to_owned()));
    }

    #[cfg_attr(not(feature = "gui"), allow(dead_code))] // the interface movies ask; without them nothing does
    pub fn stop(&self, row: i32, column: &str) {
        self.send(InterfaceSound::Stop(row, column.to_owned()));
    }

    #[cfg_attr(not(feature = "gui"), allow(dead_code))] // the interface movies ask; without them nothing does
    pub fn event(&self, path: &str) {
        self.send(InterfaceSound::Event(path.to_owned()));
    }
}

/// The interface's sounds (DAOLib dev/AUDIO.md, "The interface's sounds", lib-agent-2's reading of
/// 0x00522C30, core's `play_gui_sound`): a negative row plays nothing; the cell of `sound_gui` at the row and the column
/// (the movies send `Click`), else row 0's (empty), is an FMOD event path played as it is, 2-D: by the backend's PlaySound
/// (0x005BC7F0), so a looping event loops, until `StopGUISound` (0x00522DC0) finds the same cell and calls the backend's
/// StopSound (0x005BA100; the fade map's background, FadeMap.as:155). The stop is the scripts' StopSound's.
fn interface_sounds(
    sounds: Res<InterfaceSounds>,
    install: Res<crate::world::level::Install>,
    listener: Res<crate::audio::mixer::Listener>,
    mut mixer: ResMut<Mixer>,
) {
    let _phase = daolib_sys::profile::phase("sys gamesound::interface_sounds");
    let taken = std::mem::take(&mut *sounds.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    for sound in taken {
        let (row, column) = match &sound {
            InterfaceSound::Play(row, column) | InterfaceSound::Stop(row, column) => (*row, column.as_str()),
            InterfaceSound::Event(path) => {
                crate::audio::creature_sound::start_event(
                    &mut mixer,
                    &listener,
                    path,
                    listener.at,
                    false,
                    true,
                    false,
                    &[],
                    "interface",
                );
                continue;
            }
        };
        if matches!(sound, InterfaceSound::Stop(..)) {
            if row < 0 {
                continue;
            }
            let cell = |row: i32| match install.0.table_cell("sound_gui.gda", row, column) {
                Ok(paragon_data::tables::Cell::Text(t)) if !t.trim().is_empty() => Some(t.trim().to_owned()),
                _ => None,
            };
            let Some(path) = cell(row).or_else(|| cell(0)) else {
                debug!("interface sound {row} {column}: none");
                continue;
            };
            mixer.stop_sound(&path);
            continue;
        }
        // `GUIManager::PlayGUISound` (0x00522C30): core's `play_gui_sound` finds the path.
        let cell = |row: i32, column: &str| match install.0.table_cell("sound_gui.gda", row, column) {
            Ok(paragon_data::tables::Cell::Text(t)) => Some(t),
            _ => None,
        };
        let Some(path) = paragon_core::gui::sound::play_gui_sound(row, column, cell) else {
            debug!("interface sound {row} {column}: none");
            continue;
        };
        crate::audio::creature_sound::start_event(
            &mut mixer,
            &listener,
            &path,
            listener.at,
            false,
            true,
            false,
            &[],
            "interface",
        );
    }
}

/// A creature's sound set (`paragon_core::world::creature::set_sound_set::sound_set`, `ss_<name>`), the line of its entry the exe's backend plays
/// (`ForScript_PlaySoundSet` 0x006B5740, ported as `paragon_core::audio::sound_set::choose_line`: the shuffle bag, the
/// probability, the rolls): `sst_<set>` says how many lines the entry has, `sse_<set>` row entry * 100 + i the talk-table
/// string of line i; the voice is `<set>/VO/<strref>_m`. Answers the set and the line's string reference.
fn sound_set_line(
    install: &daolib_sys::Index,
    world: &mut paragon_core::world::World,
    bags: &mut paragon_core::audio::sound_set::SoundSetBags,
    creature: u32,
    entry: i32,
    probability: f32,
) -> Option<(String, u32)> {
    // The creature's own set (+0x96C: its template's, SetSoundSet's or a save's; paragon-core's creature.rs), not empty
    // (`for_script_play_sound_set_gate`).
    let set = paragon_core::world::creature::set_sound_set::sound_set(world, creature)
        .trim()
        .to_ascii_lowercase();
    let count = install.table_number(&format!("sst_{set}.gda"), entry, "Count").ok()? as i32;
    let strid = |row: i32| {
        install
            .table_number(&format!("sse_{set}.gda"), row, "StrID")
            .ok()
            .map(|v| v as i32)
    };
    let tables = paragon_core::audio::sound_set::EntryTables {
        count,
        lines: (0..count.max(0)).map(|i| strid(entry * 100 + i)).collect(),
        override_probability: probability,
        // The creature's byte +0x969, read at 0x006B59B7 when the probability argument is 0.
        ignores_probabilities: paragon_core::world::creature::set_sound_set::ignores_2da_probabilities(world, creature),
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
    let strref = paragon_core::audio::sound_set::choose_line(bags, &mut world.random, &set, entry, &tables)?;
    Some((set, strref as u32))
}

/// The group of a sound set's project whose properties `SetSoundSet` reads, and the property (0x00B10670 is the name's
/// string; DAOLib dev/AUDIO.md, "0x006BD0E0 in full").
const VOICE_GROUP: &str = "VO";
const DISABLE_2DA_PROBABILITIES: &str = "Disable2DAProbabilities";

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

/// The tracks the events started hand the music controller (`SoundEventInstance::Start` 0x005BAC80 → `PlayTrack`
/// 0x005B70C0, core's `start_track`), whoever started them (a line, a cut's sound, a script, a creature), as the music's
/// commands.
fn start_music(mut mixer: ResMut<Mixer>, mut music: MessageWriter<MusicCommand>) {
    let _phase = daolib_sys::profile::phase("sys gamesound::start_music");
    for order in mixer.take_music_orders() {
        info!("music: an event's start orders {order:?}");
        music.write(MusicCommand::Track {
            name: order.track,
            return_to_main: order.return_to_main,
            delay: order.delay,
        });
    }
}

/// The voices of the cutscenes' sound actions still sounding, whether each loops, and the actor whose emitter holds it: a seek
/// stops them all, the cut's release stops them where its +0x1B4 is set, and the cut's end the loops. Each follows its actor's emitter (`SoundEmitter::FlushTransformToInstances`
/// 0x005B7710).
#[derive(Resource, Default)]
struct CutsceneVoices(Vec<(VoiceId, bool, usize)>);

/// A cutscene's sound actions (cutscene.rs, ACSP): the event played as the cut started it (0x005BAC80 with the
/// cutscene's scale 1), 3-D at its actor where the event is 3-D, its `#music:` order given to the music (the cuts'
/// switch events, `music/cutscene/arl220_connor_intro_swt`, have no sound of their own), played out to its end; a loop
/// is let go with its cut (core's `action_sound_destructor`, 0x007D91A0, says why). The start's cutscene
/// block is the event's (`start_event`: the `cutscene` parameter at 1 and `sound_settings` row 14's widening of the custom
/// rolloff, 0x005BAC80); it begins at the event's beginning however late in its action it starts (`ActionSound::Update`
/// 0x007D3100 seeks it, `SetPlaybackPositionMs` at 0x007D32B7, only in the player's state 5, never entered). Its `#duck:` and `#pause:`
/// orders are its start's (`Mixer::on_start`, 0x005B9170).
///
/// A cut's pause does not reach its sounds: `ActionSound::SetPaused` (0x007CD2F0) pauses or resumes the instance, but nothing
/// calls the actions' `SetPaused` (the player's slot 4; DAOLib dev/CUTSCENES.md finds no caller, and `GameModeCutscene` has no
/// pause handler), and a cut's clock is the frame's, which plays on through the game's pause.
///
/// Not done: the action's curves on the event's parameters (`ActionSound::Update` 0x007D3100: each curve i with vertices sets
/// the event's parameter i to (value + 100) / 100, clamped to the parameter's range): the mixer chooses an event's parts and
/// their volumes once, at its start, and has no parameter that moves while it plays.
fn cutscene_sounds(
    mut asked: MessageReader<crate::conversation::cutscene::CutsceneSound>,
    mut mixer: ResMut<Mixer>,
    listener: Res<crate::audio::mixer::Listener>,
    mut kept: ResMut<CutsceneVoices>,
    cutscenes: Res<crate::conversation::cutscene::Cutscenes>,
) {
    let _phase = daolib_sys::profile::phase("sys gamesound::cutscene_sounds");
    kept.0.retain(|(v, _, _)| mixer.alive(*v));
    if cutscenes.playing.is_none() {
        kept.0.retain(|&(v, looping, _)| {
            if looping {
                mixer.stop_event(v);
            }
            !looping
        });
    }
    if let Some(playing) = &cutscenes.playing {
        for &(v, _, actor) in &kept.0 {
            mixer.set_at(v, playing.emitter_position(actor));
        }
    }
    for a in asked.read() {
        match a {
            crate::conversation::cutscene::CutsceneSound::Play { path, actor } => {
                let mut looping = false;
                let event = mixer.bank.event(path);
                if let Some(event) = &event {
                    looping = parts(event, &[]).iter().any(|p| p.repeat == Repeat::Loop);
                }
                // The instance is attached to the actor's emitter (`AttachInstance` at 0x007DA7C1), which is at the origin until the
                // actor is placed.
                let at = cutscenes
                    .playing
                    .as_ref()
                    .map_or(Vec3::ZERO, |p| p.emitter_position(*actor));
                let voices = crate::audio::creature_sound::start_event(
                    &mut mixer,
                    &listener,
                    path,
                    at,
                    true,
                    true,
                    true,
                    &[],
                    "cutscene",
                );
                kept.0.extend(voices.into_iter().map(|v| (v, looping, *actor)));
            }
            // `ForScript_PlaySound(path, 0, 0, 0)` (0x005BC7F0): no place, so 2-D at the listener, not the cut's to stop.
            crate::conversation::cutscene::CutsceneSound::Engine { path } => {
                crate::audio::creature_sound::start_event(
                    &mut mixer,
                    &listener,
                    path,
                    listener.at,
                    false,
                    false,
                    false,
                    &[],
                    "cutscene",
                );
            }
            crate::conversation::cutscene::CutsceneSound::StopAll => {
                for (v, _, _) in kept.0.drain(..) {
                    mixer.stop_event(v);
                }
            }
            // The cut let go (each `ActionSound`'s destructor, 0x007D91A0): stopped where the player's +0x1B4 is set, else
            // left to play out, the cut's no more: a later cut does not move, seek or stop them.
            crate::conversation::cutscene::CutsceneSound::Release { stop } => {
                let stopped = paragon_core::conversation::cutscene::actions::action_sound_destructor(
                    &mut kept.0,
                    *stop,
                    |&(_, looping, _)| looping,
                );
                for (v, _, _) in stopped {
                    // `~SoundEventInstance` (CALL 0x007D9220) stops it by `Stop(this, 0)`: the event's own fade (0x005BA350).
                    mixer.stop_event(v);
                }
            }
        }
    }
}

/// What the scripts asked of the sound since the last frame. A sound set's line is `ForScript_PlaySoundSet`'s (0x006B5740), as
/// `ScriptCommand::PLAYSOUNDSET` calls it (0x006625D3) and the party picker's select does (0x007660F2).
///
/// Exclusive: a sound set's line draws from the rules' world and a set's load marks its creature there (core's
/// `sound_set_line`, `set_ignores_2da_probabilities`), between the mixer's work; the mixer and the area's sound objects
/// are scoped out of the world for the frame, and the messages are written once the requests are done, each kind in the
/// order asked.
fn script_requests(
    world: &mut World,
    reads: &mut bevy::ecs::system::SystemState<RequestReads>,
    mut bags: Local<paragon_core::audio::sound_set::SoundSetBags>,
) {
    let _phase = daolib_sys::profile::phase("sys gamesound::script_requests");
    if !rules::has_rules(world)
        || !world.contains_resource::<Mixer>()
        || !world.contains_resource::<crate::audio::ambience::Ambience>()
    {
        return;
    }
    let Some(install) = world
        .get_resource::<crate::world::level::Install>()
        .map(|i| i.0.clone())
    else {
        return;
    };
    let (steps, requests): (Vec<ProjectStep>, Vec<SoundRequest>) = {
        let Ok(mut r) = reads.get(world) else { return };
        (r.steps.read().cloned().collect(), r.requests.read().cloned().collect())
    };
    // The sets `SetSoundSet` (0x006BD0E0) assigned: each project's `Disable2DAProbabilities` raises the creature's flag
    // (+0x969) at the assignment (0x006BD1EB), never lowered, before any of this frame's barks. The manager holds each
    // project once per load (0x005BA220) and lets it go, its shuffle bags with it, at its last unload (0x005B8630): the
    // set a creature left or was destroyed with, in the order the calls were made.
    for step in steps {
        match step {
            ProjectStep::Unload(set) => {
                bags.unload_project(&set.trim().to_ascii_lowercase());
            }
            ProjectStep::Load(creature, set) => {
                let lower = set.to_ascii_lowercase();
                let mixer = world.resource::<Mixer>();
                let held = mixer.bank.project(&lower).is_some();
                bags.load_project(lower.trim(), held);
                if load_sound_set(&mixer.bank, &lower) {
                    paragon_core::world::creature::set_sound_set::set_ignores_2da_probabilities(
                        rules::rules_mut(world),
                        creature,
                    ); // 0x006BD1ED
                }
            }
        }
    }
    let written = world.resource_scope(|world, mut mixer: Mut<Mixer>| {
        world.resource_scope(|world, mut ambience: Mut<crate::audio::ambience::Ambience>| {
            let mut written = Written::default();
            for request in requests {
                match request {
                    // `PlayGUISound` (the party's selection's Click, 0x006368F0): the interface sounds play it (`interface_sounds`).
                    SoundRequest::Gui { row, column } => {
                        if let Ok(r) = reads.get(world) {
                            r.interface.push(row, column);
                        }
                    }
                    SoundRequest::Play { event, position, .. } => {
                        let Some(e) = mixer.bank.event(&event) else {
                            debug!("PlaySound: no event {event}");
                            continue;
                        };
                        // A `music` event outside the group `cutscene` does not resolve (0x005BAC30).
                        if !paragon_core::audio::sound_manager::resolves_in_its_group(e.path(), &e.event().category) {
                            debug!("PlaySound: {event} refused, a music event outside a cutscene");
                            continue;
                        }
                        let max = e.event().max_distance;
                        let mut ids = Vec::new();
                        for part in parts(&e, &[]) {
                            let Some(i) = part.pick(None) else { continue };
                            let (wave, _, file) = &part.entries[i];
                            let mut spec = VoiceSpec::new(format!("script {event} [{file}]"), wave.clone(), part.gain);
                            spec.pitch = part.pitch;
                            spec.category = e.event().category.to_ascii_lowercase();
                            spec.fade_out = fade_out_seconds(e.event().fade_out_ms);
                            spec.looping = part.repeat == Repeat::Loop;
                            spec.spatial = Some(Spatial {
                                at: position.glam(),
                                min: e.event().min_distance,
                                max,
                                envelope: part.distance_envelope().cloned(),
                                occludable: paragon_core::audio::occlusion::occludable_category(&spec.category),
                                scale: 1.0,
                                custom_rolloff: e.event().mode & MODE_CUSTOM_ROLLOFF != 0,
                                relative: e.event().mode & MODE_HEAD_RELATIVE != 0,
                            });
                            ids.push(mixer.play(spec));
                        }
                        mixer.on_start(&ids, &e);
                    }
                    // `ForScript_PlaySound(path, 0, 0, 0)` (0x005BC7F0): no place, so 2-D at the listener.
                    SoundRequest::Engine(path) => {
                        let Ok(r) = reads.get(world) else { continue };
                        let listener = *r.listener;
                        crate::audio::creature_sound::start_event(
                            &mut mixer,
                            &listener,
                            path,
                            listener.at,
                            false,
                            false,
                            false,
                            &[],
                            "engine",
                        );
                    }
                    SoundRequest::Stop { event } => mixer.stop_sound(&event),
                    SoundRequest::MusicIntensity(n) => {
                        written.music.push(MusicCommand::State(n as i32));
                    }
                    SoundRequest::MusicVolumeState { trigger, state } => {
                        if let Some(o) = rules::rules(world).get(trigger) {
                            written.music.push(MusicCommand::RegionState {
                                tag: o.tag.clone(),
                                state,
                            });
                        }
                    }
                    SoundRequest::SoundSet {
                        creature,
                        entry,
                        probability,
                        force,
                    } => {
                        debug!("sound set: object {creature} entry {entry} probability {probability}");
                        // The object is the backend's own `this`, so the line is drawn whether or not it is in the scene or
                        // within earshot; what follows the draw (0x006B58BB bag draw, 0x006B5A78 roll) is playback alone.
                        let (found, voice_playing, forced, female) = {
                            let Ok(r) = reads.get(world) else { continue };
                            let w = rules::rules(world);
                            let found = r
                                .objects
                                .entity(creature)
                                .and_then(|e| r.creatures.get(e).ok())
                                .and_then(|(entity, _)| {
                                    Some((entity, crate::transforms::world_transform(&r.transforms, entity)?))
                                });
                            // The creature's model's voice (0x006B579D, `IsVoicePlaying` 0x00A5C9E0): none tested where it has no
                            // model in the scene. A forced line replaces the slot's voice, as a new one always does.
                            let voice_playing = found.is_some_and(|(entity, _)| {
                                let creature_voice = crate::audio::VoiceSlot::Bark(entity);
                                r.barking.iter().any(|s| s.0 == creature_voice)
                            });
                            let forced = paragon_core::audio::sound_set::for_script_play_sound_set_gate(
                                entry,
                                force,
                                voice_playing,
                                paragon_core::world::creature::set_sound_set::sound_set(w, creature),
                            );
                            // `BuildVoiceOverName` (0x007F2B70, called by `PlaySoundSetVoice` 0x0069FE50) asks the party leader's
                            // gender. PlaySoundSetVoice's CALL to BuildVoiceOverName, 0x0069FED3.
                            let female = paragon_core::conversation::voice::voice_female(w);
                            (found, voice_playing, forced, female)
                        };
                        let Some(forced) = forced else {
                            continue;
                        };
                        // The draws come before the audibility gates (0x006B58C6 takes the bag's line whatever the listener's
                        // distance), so the shuffle bag and the shared generator advance as the exe's do.
                        let Some((set, strref)) = sound_set_line(
                            &install,
                            rules::rules_mut(world),
                            &mut bags,
                            creature,
                            entry,
                            probability,
                        ) else {
                            debug!("sound set: object {creature} entry {entry}: no line");
                            continue;
                        };
                        let Some((entity, at)) = found else {
                            continue;
                        };
                        let Ok(r) = reads.get(world) else { continue };
                        // `PlaySoundSetVoice` (0x0069FE50) tests no distance: the voice is a 3D event, which the mixer attenuates by the
                        // creature's place. The party picker's clone is where the camera is (its stage is a place apart from the
                        // creature's).
                        #[cfg(feature = "gui")]
                        let at = r
                            .stage
                            .iter()
                            .find(|(c, _)| c.0 == creature)
                            .and_then(|(_, clone)| crate::transforms::world_transform(&r.transforms, clone))
                            .unwrap_or(at);
                        let creature_voice = crate::audio::VoiceSlot::Bark(entity);
                        // `PlaySoundSetVoice` (0x0069FE50), forced (entry 18's included): the creature's voice stopped with its
                        // face's fade cut where its model has one (`HasVoice` 0x00A5C9D0, which the slot's stop answers: nothing of
                        // it, nothing stopped). Unforced, the voice is replaced only by a line that plays, as a `Speak` does.
                        // The voice takes the reverb preset name the creature's body emitter holds (+0x870, pushed at 0x0069FF3F).
                        let emitter_reverb = r.emitters.as_ref().map_or("", |e| e.body_reverb_preset(entity));
                        let voice = paragon_core::audio::sound_set::play_sound_set_voice(
                            &set,
                            strref,
                            forced,
                            female,
                            |p| mixer.bank.event(p).is_some(),
                            emitter_reverb,
                        );
                        if voice.stop_previous {
                            written.cancel_fade.push(crate::audio::CancelFadeOut(creature_voice));
                            written.hush.push(crate::audio::Hush(creature_voice));
                        }
                        // A new event of the ambient voice categories is refused while `sound_settings` row 1's limit play (0x005BDBC1;
                        // DAOLib AUDIO.md Q10). The count is the last frame's (the manager's +0x58, read at 0x005BA68E), so a voice
                        // the force stopped just now is still one of them.
                        let live = r
                            .barking
                            .iter()
                            .filter(|s| matches!(s.0, crate::audio::VoiceSlot::Bark(_)))
                            .count();
                        if mixer.ambient_vo_full(live) {
                            continue;
                        }
                        if let Some(clip) = r.voices.voice(&set, strref, female) {
                            info!("sound set: {creature} entry {entry}: {}", clip.name);
                            written.speak.push(Speak {
                                slot: creature_voice,
                                clip,
                                speaker: Some(creature),
                                reverb: voice.reverb,
                                keep_previous: Some(true), // the 1 pushed at 0x0069FF40
                            });
                            continue;
                        }
                        // A creature's set of cries (`ss_shambling_corpse`, the monsters'): the line is an event of its own,
                        // `<set>/VO/<strref>_m`, whose definition draws one of several waves (corpse_attack_01..05), not a
                        // wave of the line's name; played as the event at the creature (PlayVO's event path, 0x0069FE50).
                        // `PlayVoice` keeping the previous voice (the 1 pushed at 0x0069FF40), which a forced line stopped above
                        // (an unforced one was turned away while it played, 0x006B57B6).
                        let order = paragon_core::audio::voice_play::play_voice(
                            true,
                            voice_playing && !voice.stop_previous,
                            mixer.bank.event(&voice.event).is_some(),
                        );
                        if order.stop_previous {
                            written.hush.push(crate::audio::Hush(creature_voice));
                            mixer.stop_sound(&voice.event);
                        }
                        let path = order.start.then_some(voice.event);
                        if let Some(path) = path {
                            info!("sound set: {creature} entry {entry}: event {path}");
                            let at = crate::audio::mixer::to_game(at.translation());
                            let ids = crate::audio::creature_sound::start_event(
                                &mut mixer,
                                &r.listener,
                                &path,
                                at,
                                true,
                                false,
                                false,
                                &[],
                                "sound set",
                            );
                            for id in ids {
                                mixer.set_reverb_preset_name(id, &voice.reverb); // PlayVoice's SetReverbPresetName, 0x00A5DB7A
                            }
                        } else {
                            debug!("sound set: object {creature} entry {entry}: no voice for {set} {strref}");
                        }
                    }
                    // The object's own: the scripts' sound commands name it by its id, an object of the area's own sound list
                    // that the area's load made (level.rs) and the audio host follows.
                    SoundRequest::StartObject(o) => {
                        let n = ambience.play(o);
                        info!("sound object {o}: played ({n} objects)");
                    }
                    SoundRequest::StopObject(o) => {
                        for v in ambience.stop(o) {
                            mixer.stop_event(v);
                        }
                        info!("sound object {o}: stopped");
                    }
                    SoundRequest::ActivateObject { object, active } => {
                        let n = ambience.set_active(object, active);
                        info!(
                            "sound object {object}: {} ({n} objects)",
                            if active { "activated" } else { "deactivated" }
                        );
                    }
                }
            }
            written
        })
    });
    for music in written.music {
        world.write_message(music);
    }
    for speak in written.speak {
        world.write_message(speak);
    }
    for hush in written.hush {
        world.write_message(hush);
    }
    for cancel in written.cancel_fade {
        world.write_message(cancel);
    }
}

/// The messages the requests wrote, by kind in the order written.
#[derive(Default)]
struct Written {
    music: Vec<MusicCommand>,
    speak: Vec<Speak>,
    hush: Vec<crate::audio::Hush>,
    cancel_fade: Vec<crate::audio::CancelFadeOut>,
}

/// What the scripts' sound requests read of the app: the messages, the install's voices, the listener, the emitters, the
/// interface's sounds, the creatures drawn and the voices sounding. A creature's place is where it stands this frame, its
/// transforms brought up to date (`transforms`, [`crate::transforms::world_transform`]): the requests are played in
/// `Update`, before the frame's propagation, and a creature a script made this frame is drawn but not yet propagated.
#[derive(bevy::ecs::system::SystemParam)]
struct RequestReads<'w, 's> {
    steps: MessageReader<'w, 's, ProjectStep>,
    requests: MessageReader<'w, 's, SoundRequest>,
    voices: Res<'w, crate::audio::Voices>,
    listener: Res<'w, crate::audio::mixer::Listener>,
    emitters: Option<Res<'w, crate::audio::creature_sound::Voices>>,
    creatures: Query<'w, 's, (Entity, &'static crate::scripting::ScriptObject), With<GlobalTransform>>,
    transforms: bevy::transform::helper::TransformHelper<'w, 's>,
    objects: crate::scripting::Objects<'w, 's>,
    #[cfg(feature = "gui")]
    stage: Query<'w, 's, (&'static crate::ui::picker_stage::PickerClone, Entity)>,
    barking: Query<'w, 's, &'static crate::audio::Speaking>,
    interface: Res<'w, InterfaceSounds>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queued(sounds: &InterfaceSounds) -> Vec<InterfaceSound> {
        sounds.0.lock().unwrap().clone()
    }

    /// `GUI::GUIManager::PlaySound` 0x00522BF0 calls the backend's PlaySound (0x005BC7F0) on each call, and that makes a
    /// new instance each time (0x005BC83A): two calls of the same path are two plays, neither taking the other's place.
    #[test]
    fn play_sound_0x00522bf0_plays_a_new_instance_each_call() {
        let sounds = InterfaceSounds::default();
        sounds.event("gui/click");
        sounds.event("gui/click");
        assert_eq!(
            queued(&sounds),
            vec![
                InterfaceSound::Event("gui/click".to_owned()),
                InterfaceSound::Event("gui/click".to_owned()),
            ]
        );
    }

    /// The position, flag and settings are 0 (0x00522BF4 to 0x00522BF8): the path, exactly as given, is all that is
    /// handed on; no place for it, and no row or column read from it.
    #[test]
    fn play_sound_0x00522bf0_hands_on_only_the_path_as_given() {
        let sounds = InterfaceSounds::default();
        sounds.event(" 43 Click ");
        assert_eq!(queued(&sounds), vec![InterfaceSound::Event(" 43 Click ".to_owned())]);
    }

    /// While the game is paused (`Time<Virtual>` paused: no fixed step runs, so Bevy keeps every message written until the
    /// pause ends), a sound a rule asked for in a frame (the party's selection's click, `PlayGUISound(0x2B, "Click")` of
    /// `CCParty::SetSelection` 0x006368F0) shall be played in that frame, and not again in the frames the pause goes on.
    #[test]
    fn a_sound_asked_while_paused_is_played_once_in_the_frame_asked() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.add_plugins(bevy::time::TimePlugin)
            .insert_resource(Mixer::new(Arc::new(SoundBank::new(std::path::Path::new("")))))
            .insert_resource(crate::world::level::Install(install))
            .insert_resource(crate::audio::Voices(Arc::new(crate::audio::Silent)))
            .init_resource::<crate::audio::mixer::Listener>()
            .init_resource::<crate::audio::ambience::Ambience>()
            .init_resource::<InterfaceSounds>()
            .add_message::<MusicCommand>()
            .add_message::<Speak>()
            .add_message::<crate::audio::Hush>()
            .add_message::<crate::audio::CancelFadeOut>()
            .add_message::<ProjectStep>()
            .add_message::<SoundRequest>()
            .add_systems(
                Update,
                (
                    crate::boundary::relay(project_steps),
                    crate::boundary::relay(sounds_asked),
                    script_requests,
                )
                    .chain(),
            );
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        let click = SoundRequest::Gui {
            row: 0x2B,
            column: "Click",
        };
        rules::rules_mut(app.world_mut()).interface.sounds.push(click);
        let sounds = app.world().resource::<InterfaceSounds>().clone();
        let played = vec![InterfaceSound::Play(0x2B, "Click".to_owned())];
        app.update();
        assert_eq!(queued(&sounds), played, "played in the frame asked");
        app.update();
        app.update();
        assert_eq!(
            app.world().resource::<Messages<SoundRequest>>().len(),
            1,
            "the pause keeps the message"
        );
        assert_eq!(queued(&sounds), played, "not played again");
    }
}
