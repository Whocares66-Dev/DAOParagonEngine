//! Voice specifications, loading, playback state, and per-frame gains.

use super::bus::send_of;
use super::limits::PlaybackLimit;
use super::spatial_gains;
use super::{Clip, Controls, Listener, Spatial, Volumes};
use crate::audio::reverb::{NO_SEND, ReverbBuses};
use crate::audio::soundbank::{PcmData, Wave, envelope_value};
use bevy::prelude::*;
use bevy::tasks::Task;
use paragon_core::audio::categories::ALL_CATEGORIES;
use paragon_core::audio::occlusion::OcclusionState;
use paragon_core::audio::reverb_groups::ReverbGroups;
use paragon_core::audio::voice;
use paragon_formats::fev;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// What to play.
#[derive(Clone, Debug)]
pub struct VoiceSpec {
    /// The event or file it is for, for the log.
    pub label: String,
    pub wave: Wave,
    pub gain: f32,
    /// Octaves.
    pub pitch: f32,
    pub looping: bool,
    pub fade_in: f32,
    /// Where in the wave it starts, in seconds, and the silence before it.
    pub start: f32,
    pub lead: f32,
    pub spatial: Option<Spatial>,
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
    /// The layer's FMOD Reverb Level envelope (`flags & 0x0200`, `0x204`): linear wet-send scale over distance
    /// (or constant for 2-D events); 1.0 where the layer has none.
    pub reverb_envelope: Option<fev::Envelope>,
}

impl VoiceSpec {
    pub fn new(label: impl Into<String>, wave: Wave, gain: f32) -> Self {
        Self {
            label: label.into(),
            wave,
            gain,
            pitch: 0.0,
            looping: false,
            fade_in: 0.0,
            start: 0.0,
            lead: 0.0,
            spatial: None,
            music: false,
            category: String::new(),
            fade_out: paragon_core::audio::event::fade_out_seconds(0),
            reverb_path: String::new(),
            reverb_preset: String::new(),
            reverb_envelope: None,
        }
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
    Loading(Task<Result<Arc<PcmData>, String>>),
    Live(Live),
}

pub(super) struct Entry {
    pub(super) spec: VoiceSpec,
    pub(super) parent_category: Option<&'static str>,
    /// The normalized lookup key for pauses when a caller supplied a mixed-case category.
    pub(super) pause_key: Option<String>,
    pub(super) occlusion: OcclusionState,
    /// The categories the event pauses while it sounds (its `#pause:` orders, the instance's +0x88), given back as it
    /// ends.
    pub(super) pauses: Vec<String>,
    pub(super) state: State,
    /// A fade asked for while it loaded.
    pub(super) stop_after: Option<f32>,
    /// The name of the event instance the voice plays (`SoundEventInstance::GetEventPath` 0x005B6860), set as the event
    /// starts ([`super::Mixer::on_start`]); none for a voice of no event.
    pub(super) event: Option<Arc<str>>,
    /// The event instance the voice is of, by the instance's first voice ([`super::Mixer::on_start`]); its own id for a voice
    /// of no event. The manager counts instances (`SoundManager::Update` 0x005BD880), and an event of several parts is
    /// one.
    pub(super) instance: VoiceId,
    /// Held by its owner (`Event::setPaused`), apart from its category's pause.
    pub(super) paused: bool,
    /// Its owner's volume on it (the theme's fade of its track, `CMusicThemeContent_FMOD::SetVolume` 0x005BFFC0).
    pub(super) volume: f32,
    /// The category its instance's start counted for the category ducking ([`paragon_core::audio::ducking::CategoryDucking`]), as the project spells
    /// it; set on the instance's first voice only.
    pub(super) counted: Option<String>,
    /// The playback limit its instance is registered under (its event's `UseMaxPlaybacksFix`), on the instance's first
    /// voice only.
    pub(super) limit: Option<PlaybackLimit>,
    /// Stopped by the playback limits and still wanted: silent and held until the limits start it again.
    pub(super) limited: bool,
}

impl Live {
    pub(super) fn restart(&mut self, spec: &VoiceSpec) {
        self.controls
            .seek_to((spec.start * self.pcm.rate.max(1) as f32) as usize);
        (self.start, self.lead, self.age, self.fade, self.target) = (spec.start, 0.0, 0.0, 0.0, 1.0);
        self.rate = voice::fade_rate(None, spec.fade_in);
    }
}

impl Entry {
    pub(super) fn fade_out(&mut self, secs: f32) {
        match &mut self.state {
            State::Live(l) => {
                l.target = 0.0;
                l.rate = if secs > 0.0 { 1.0 / secs } else { f32::INFINITY };
                l.stopping = true;
            }
            State::Loading(_) => self.stop_after = Some(secs),
        }
    }

    pub(super) fn is_stopping(&self) -> bool {
        match &self.state {
            State::Loading(_) => self.stop_after.is_some(),
            State::Live(l) => l.stopping,
        }
    }

    pub(super) fn category_gain(
        &self,
        volumes: &Volumes,
        ducks: &HashMap<String, f32>,
        category_volumes: &HashMap<String, f32>,
    ) -> f32 {
        let category = &self.spec.category;
        let gain = |name: &str| ducks.get(name).copied().unwrap_or(1.0);
        let duck = gain(category)
            .min(self.parent_category.map_or(1.0, gain))
            .min(gain(ALL_CATEGORIES));
        let authored = category_volumes.get(category).copied().unwrap_or(1.0);
        volumes.of(self.spec.music, self.parent_category.unwrap_or(category)) * authored * duck
    }

    pub(super) fn finish_loading(
        &mut self,
        done: Result<Arc<PcmData>, String>,
        buses: &Arc<ReverbBuses>,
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
        let controls = Arc::new(Controls::default());
        let rate = pcm.rate.max(1) as f32;
        let (start, lead) = (spec.start, spec.lead);
        let speed = 2f32.powf(spec.pitch);
        let length_secs = pcm.seconds();
        let clip = Clip {
            pcm: pcm.clone(),
            controls: controls.clone(),
            start: (start * rate) as usize,
            lead: (lead * rate) as usize,
            looping: spec.looping,
            tap: Some((buses.clone(), speed)),
            bus: None,
        };
        let entity = commands
            .spawn((
                Name::new(format!("sound {}", spec.label)),
                AudioPlayer::<Clip>(clips.add(clip)),
                PlaybackSettings::ONCE.with_speed(speed),
            ))
            .id();
        info!(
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
            seconds: length_secs / speed,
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
        dt: f32,
        listener: &Listener,
        volumes: &Volumes,
        ducks: &HashMap<String, f32>,
        category_volumes: &HashMap<String, f32>,
        paused_categories: &HashSet<String>,
        groups: Option<&ReverbGroups>,
    ) -> Option<Entity> {
        // The duck's gain per category as the backend's SetCategory holds it (0x005B6224).
        let category = self.category_gain(volumes, ducks, category_volumes) * self.volume;
        let State::Live(live) = &mut self.state else {
            return None;
        };
        // A paused voice holds its time and its fade; one being stopped is not held (it ends).
        let held = (self.paused
            || (self.limited && live.fade <= 0.0)
            || paused_categories.contains(self.pause_key.as_deref().unwrap_or(&self.spec.category))
            || self.parent_category.is_some_and(|c| paused_categories.contains(c)))
            && !live.stopping;
        live.controls.set_paused(held);
        if !held {
            live.age += dt;
            live.fade = voice::fade_step(live.fade, live.target, live.rate, dt);
        }
        let spec = &self.spec;
        let gain = spec.gain * live.fade * category;
        let (mut left, mut right) = (gain, gain);
        let (mut wet_left, mut wet_right) = (gain, gain);
        if let Some(s) = &spec.spatial {
            let (l, r, d) = spatial_gains(listener, s);
            // FMOD's dry gain under a direct occlusion (INFERRED, occlusion.rs); the reverb occlusion is always 0.
            let open = 1.0 - self.occlusion.applied();
            let reverb = spec.reverb_envelope.as_ref().map_or(1.0, |env| {
                envelope_value(env, d / s.reach().max(f32::EPSILON)).clamp(0.0, 1.0)
            });
            left *= l * open;
            right *= r * open;
            wet_left *= l * reverb;
            wet_right *= r * reverb;
        } else if let Some(env) = &spec.reverb_envelope {
            let reverb = envelope_value(env, 0.0).clamp(0.0, 1.0);
            wet_left *= reverb;
            wet_right *= reverb;
        }
        live.controls.set(left, right);
        let send = groups.map_or(NO_SEND, |g| {
            send_of(&spec.reverb_path, &spec.reverb_preset, spec.music, g)
        });
        live.controls.set_wet(wet_left, wet_right, send);
        let length = voice::voice_seconds(live.seconds, live.start, 2f32.powf(spec.pitch), live.lead);
        let done = !spec.looping && live.age >= length;
        (done || (live.stopping && live.fade <= 0.0)).then_some(live.entity)
    }
}
