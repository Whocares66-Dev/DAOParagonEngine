//! Voice specifications, loading, playback state, and per-frame gains.

use super::bus::send_of;
use super::limits::PlaybackLimit;
use super::spatial_gains;
use super::{Clip, Controls, Listener, Spatial, Volumes};
use crate::audio::reverb::{NO_SEND, ReverbBuses};
use crate::audio::soundbank::{PcmData, Wave};
use bevy::prelude::*;
use bevy::tasks::Task;
use paragon_core::audio::mixer::Channel;
use paragon_core::audio::reverb_groups::ReverbGroups;
use paragon_core::audio::voice;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// What to play.
#[derive(Clone, Debug)]
pub struct VoiceSpec {
    /// The event or file it is for, for the log.
    pub label: String,
    pub wave: Wave,
    pub gain: f32,
    /// The authored FEV event's channel priority, independent of the sound object's Priority field.
    pub priority: u32,
    /// Raw FMOD pitch units (`FMOD_EVENT_PITCHUNITS_RAW`: `1.0 = 4.0` octaves; `ApplyVolumeAndPitch` `0x005C3D10`,
    /// `fmod_event.dll` `0x1000f850`).
    pub pitch: f32,
    pub looping: bool,
    pub fade_in: f32,
    /// Where in the wave it starts, in seconds, and the silence before it.
    pub start: f32,
    pub lead: f32,
    pub spatial: Option<Spatial>,
    /// The event's authored FEV speaker levels, before folding to the output layout.
    pub pan: voice::Pan,
    /// A music voice: the music volume's, not the effects'.
    pub music: bool,
    /// The FMOD category of its event, lower case (`music`, `ambient`, `footsteps`), whose duck it takes.
    pub category: String,
    /// The event's fade-out in seconds, which stopping it runs (`Event::stop(e, false)`); at least 34 ms
    /// (`CContent_FMOD::LoadEvent` 0x005C3390 raises every event's to it, `sound_settings` row 5).
    pub fade_out: f32,
    /// The event's path and the reverb preset of the place it plays at (the instance's +0x54 and the content's +0x70,
    /// set by `SetReverbPresetName` 0x005B69A0; empty for none): the reverb it sends to is
    /// [`paragon_core::audio::reverb_groups::reverb_send`]'s.
    pub reverb_path: String,
    pub reverb_preset: String,
    /// Authored FEV `reverb_wet` (`FMOD_EVENTPROPERTY_REVERBWETLEVEL`) converted to linear gain in `[0.0, 1.0]`.
    pub reverb_wet: f32,
}

impl VoiceSpec {
    pub fn new(label: impl Into<String>, wave: Wave, gain: f32) -> Self {
        Self {
            label: label.into(),
            wave,
            gain,
            priority: 128, // FMOD's default for a wave outside an event.
            pitch: 0.0,
            looping: false,
            fade_in: 0.0,
            start: 0.0,
            lead: 0.0,
            spatial: None,
            pan: voice::Pan::default(),
            music: false,
            category: String::new(),
            fade_out: paragon_core::audio::event::fade_out_seconds(0),
            reverb_path: String::new(),
            reverb_preset: String::new(),
            reverb_wet: 1.0,
        }
    }

    /// Builds a [`VoiceSpec`] from a selected entry of an authored FEV [`crate::audio::soundbank::Part`],
    /// populating its log label, wave, part gain, part pitch, and lower-case category so callers only override
    /// caller-specific fields.
    pub fn for_part(
        what: &str,
        path: &str,
        part: &crate::audio::soundbank::Part,
        entry: usize,
        category: &str,
    ) -> Self {
        let (wave, _, file) = &part.entries[entry];
        let mut spec = Self::new(format!("{what} {path} [{file}]"), wave.clone(), part.gain);
        spec.pitch = part.pitch;
        spec.category = category.to_ascii_lowercase();
        spec
    }
}

/// A voice's id, from [`super::Mixer::play`].
pub type VoiceId = u64;

pub(super) struct Live {
    pub(super) entity: Entity,
    /// The wave, whose markers are the sound's sync points.
    pub(super) pcm: Arc<PcmData>,
    pub(super) start: f32,
    pub(super) lead: f32,
    pub(super) controls: Arc<Controls>,
    pub(super) seconds: f32,
    pub(super) age: f32,
    pub(super) fade: f32,
    pub(super) target: f32,
    pub(super) rate: f32,
    pub(super) stopping: bool,
}

pub(super) enum State {
    Dormant,
    Loading(Task<Result<Arc<PcmData>, String>>),
    Live(Live),
}

impl State {
    pub(super) fn load(bank: &Arc<crate::audio::soundbank::SoundBank>, wave: &Wave) -> Self {
        let bank = bank.clone();
        let wave = wave.clone();
        Self::Loading(bevy::tasks::AsyncComputeTaskPool::get().spawn(async move { bank.load(&wave) }))
    }
}

/// What the frame's categories hold for a voice: the ducks' gains and pitches as `SetCategory` (0x005C3A80) stored
/// them, the project's authored volumes, the names paused (`EventCategory::setPaused`) and the project's tree
/// (`AddCategory` 0x005C4980).
pub(super) struct CategoryFrame<'a> {
    pub(super) ducks: &'a HashMap<String, f32>,
    pub(super) pitches: &'a HashMap<String, f32>,
    pub(super) volumes: &'a HashMap<String, f32>,
    pub(super) paused: &'a HashSet<String>,
    pub(super) tree: &'a paragon_core::audio::categories::CategoryTree,
}

pub(super) struct Entry {
    pub(super) modulation: super::timeline::Modulation,
    pub(super) spec: VoiceSpec,
    pub(super) state: State,
    /// A fade asked for while it loaded.
    pub(super) stop_after: Option<f32>,
    /// The event instance the voice is of, by the instance's first voice ([`super::Mixer::on_start`]); its own id for a voice
    /// of no event. The manager counts instances (`SoundManager::Update` 0x005BD880), and an event of several parts is
    /// one.
    pub(super) instance: VoiceId,
    /// Held by its owner (`Event::setPaused`), apart from its category's pause.
    pub(super) paused: bool,
    /// Its owner's volume on it (the theme's fade of its track, `CMusicThemeContent_FMOD::SetVolume` 0x005BFFC0).
    pub(super) volume: f32,
    /// The playback limit its instance is registered under (its event's `UseMaxPlaybacksFix`), on the instance's first
    /// voice only.
    pub(super) limit: Option<PlaybackLimit>,
    /// Stopped by the playback limits and still wanted: silent and held until the limits start it again.
    pub(super) limited: bool,
    /// Product of event-level and sound-definition template linear volume randomization for the current wave.
    pub(super) random_gain: f32,
    /// Sum of event-level and sound-definition template pitch randomization (octaves) for the current wave.
    pub(super) random_pitch: f32,
}

impl Live {
    pub(super) fn restart(&mut self, spec: &VoiceSpec) {
        self.controls
            .seek_to((spec.start * self.pcm.rate.max(1) as f32) as usize);
        (self.start, self.lead, self.age, self.fade, self.target) = (spec.start, 0.0, 0.0, 0.0, 1.0);
        self.rate = voice::fade_rate(None, spec.fade_in);
    }
}

pub(super) enum Step {
    Dormant,
    Ended(Entity),
    Playing(Channel),
}

impl Entry {
    fn playback_modulation(&self) -> super::timeline::Modulation {
        // `self.spec.pitch` is in raw FMOD pitch units (`FMOD_EVENT_PITCHUNITS_RAW`, 1.0 = 4 octaves;
        // `fmod_event.dll` `0x1000f850`, `0x10011b7f..0x10011bad`, `0x1002eb1e..0x1002eb71`);
        // `self.random_pitch` is already converted to octaves by `event_pitch_randomization_octaves` /
        // `template_pitch_randomization_octaves`.
        super::timeline::Modulation {
            speed: f64::from(self.spec.pitch * paragon_core::audio::event::OCTAVES_PER_PITCH_UNIT + self.random_pitch)
                .exp2() as f32
                * self.modulation.speed,
            ..self.modulation
        }
    }

    pub(super) fn fade_out(&mut self, secs: f32) {
        self.stop_after = Some(secs);
        match &mut self.state {
            State::Live(l) => {
                l.target = 0.0;
                l.rate = voice::fade_rate(self.stop_after, 0.0);
                l.stopping = true;
            }
            State::Dormant | State::Loading(_) => {}
        }
    }

    pub(super) fn is_stopping(&self) -> bool {
        match &self.state {
            State::Dormant | State::Loading(_) => self.stop_after.is_some(),
            State::Live(l) => l.stopping,
        }
    }

    /// Its category's gain this frame (`ApplyVolumeAndPitch` 0x005C3D10: the category node's volume and duck, which
    /// `SetCategory` 0x005C3A80 wrote to it and its direct children), with the project's authored volume.
    pub(super) fn category_gain(&self, volumes: &Volumes, c: &CategoryFrame) -> f32 {
        let category = &self.spec.category;
        let duck = paragon_core::audio::categories::duck_gain(category, c.ducks, c.tree);
        let authored = c.volumes.get(category).copied().unwrap_or(1.0);
        volumes.of(self.spec.music, category, c.tree) * authored * duck
    }

    /// Whether its category is held: paused itself or under a paused parent (`EventCategory::setPaused`).
    pub(super) fn category_held(&self, c: &CategoryFrame) -> bool {
        paragon_core::audio::categories::category_is_paused(&self.spec.category, c.tree, |key| c.paused.contains(key))
    }

    pub(super) fn finish_loading(
        &mut self,
        done: Result<Arc<PcmData>, String>,
        buses: &Arc<ReverbBuses>,
        speakers: voice::SpeakerMode,
        commands: &mut Commands,
        clips: &mut ResMut<Assets<Clip>>,
    ) -> bool {
        let pcm = match done {
            Ok(pcm) => pcm,
            Err(e) => {
                warn!("sound {}: {e}", self.spec.label);
                return false;
            }
        };
        let spec = &self.spec;
        let controls = Arc::new(Controls::new(speakers));
        let rate = pcm.rate.max(1) as f32;
        let (start, lead) = (spec.start, spec.lead);
        controls.set_modulation(self.playback_modulation());
        let length_secs = pcm.seconds();
        let clip = Clip {
            pcm: pcm.clone(),
            controls: controls.clone(),
            start: (start * rate) as usize,
            lead: (lead * rate) as usize,
            looping: spec.looping,
            tap: Some(buses.clone()),
            bus: None,
        };
        let entity = commands
            .spawn((
                Name::new(format!("sound {}", spec.label)),
                AudioPlayer::<Clip>(clips.add(clip)),
                PlaybackSettings::ONCE,
            ))
            .id();
        debug!(
            "sound: {} ({}#{}, {:.1} s{})",
            spec.label,
            spec.wave.bank,
            spec.wave.index,
            length_secs,
            if spec.looping { ", looped" } else { "" }
        );
        let stopping = self.stop_after.is_some();
        self.state = State::Live(Live {
            entity,
            pcm,
            start,
            lead,
            controls,
            seconds: length_secs,
            age: 0.0,
            fade: if spec.fade_in > 0.0 { 0.0 } else { 1.0 },
            target: if stopping { 0.0 } else { 1.0 },
            rate: voice::fade_rate(self.stop_after, spec.fade_in),
            stopping,
        });
        true
    }

    pub(super) fn step_live(
        &mut self,
        id: VoiceId,
        dt: f32,
        occlusion: f32,
        listener: &Listener,
        volumes: &Volumes,
        c: &CategoryFrame,
        sink_empty: Option<bool>,
    ) -> Step {
        // The duck's gain per category as the backend's SetCategory holds it (0x005B6224).
        let category = self.category_gain(volumes, c) * self.volume;
        let held_by_category = self.category_held(c);
        let mut modulation = self.playback_modulation();
        // The category's duck pitch, added to the event's in raw FMOD pitch units (`ApplyVolumeAndPitch` 0x005C3D10,
        // `fmod_event.dll` `0x1000f850`).
        let own = &self.spec.category;
        let duck_pitch = paragon_core::audio::categories::duck_pitch(own, c.pitches, c.tree);
        modulation.speed *= f64::from(duck_pitch * paragon_core::audio::event::OCTAVES_PER_PITCH_UNIT).exp2() as f32;
        let State::Live(live) = &mut self.state else {
            return Step::Dormant;
        };
        // A paused voice holds its time and its fade; one being stopped is not held (it ends).
        let held = (self.paused || (self.limited && live.fade <= 0.0) || held_by_category) && !live.stopping;
        live.controls.set_paused(held);
        if !held {
            let lead = dt.min((live.lead - live.age).max(0.0));
            live.age += lead + (dt - lead) * modulation.speed;
            live.fade = voice::fade_step(live.fade, live.target, live.rate, dt);
        }
        let spec = &self.spec;
        live.controls.set_modulation(modulation);
        let gain = spec.gain * self.random_gain * self.modulation.gain * live.fade * category;
        let length = live.lead + (live.seconds - live.start).max(0.0);
        // When a live `AudioSink` is attached, trust rodio's actual playback completion (`sink.empty()`) instead of
        // the uncapped main-thread wall clock `live.age` so frame hitches (e.g. opening/closing Inventory) and audio
        // output buffer latency never truncate the tail of short one-shot sounds. Fall back to `live.age >= length`
        // when no audio sink is attached (headless tests or lost output device).
        let done = !spec.looping && sink_empty.unwrap_or(live.age >= length);
        if done || (live.stopping && live.fade <= 0.0) {
            return Step::Ended(live.entity);
        }
        let audibility = if held || live.age < live.lead {
            0.0
        } else {
            spec.spatial
                .as_ref()
                .map_or(gain, |s| super::audibility(s, listener, gain, occlusion))
        };
        Step::Playing(Channel {
            id,
            priority: spec.priority,
            gain,
            audibility: audibility.max(0.0),
        })
    }

    pub(super) fn mix(&self, gain: f32, occ: f32, listener: &Listener, groups: Option<&ReverbGroups>) {
        let State::Live(live) = &self.state else { return };
        let spec = &self.spec;
        let wet = gain * spec.reverb_wet * self.modulation.wet;
        let (mut wet_left, mut wet_right) = (wet, wet);
        let mut dry_lp = 0.0;
        if let Some(s) = &spec.spatial {
            let speakers = live.controls.speakers;
            let mut pan = spec.pan;
            pan.level *= self.modulation.pan;
            let (dry, stereo, d) = spatial_gains(listener, s, speakers, pan);
            // Dry gain + dry-only low-pass under direct occlusion and distance air absorption (INFERRED, occlusion.rs);
            // the reverb occlusion is always 0 so wet sends remain un-muffled. Skip distance air absorption for
            // non-occludable dialogue/narration voices so movie-cutscene VO emitters far from the camera stay crisp.
            live.controls.set_speakers(dry.map(|g| g * gain * (1.0 - occ)));
            wet_left *= stereo[0];
            wet_right *= stereo[1];
            dry_lp = voice::dry_lowpass_hz(occ, if s.occludable { d } else { 0.0 });
        } else {
            let dry = live.controls.speakers.event_gains(spec.pan.speakers);
            live.controls.set_speakers(dry.map(|g| g * gain));
        }
        live.controls.set_dry_lowpass(dry_lp);
        let send = groups.map_or(NO_SEND, |g| {
            send_of(&spec.reverb_path, &spec.reverb_preset, spec.music, g)
        });
        live.controls.set_wet(wet_left, wet_right, send);
        live.controls.set_virtual(false);
    }
}
