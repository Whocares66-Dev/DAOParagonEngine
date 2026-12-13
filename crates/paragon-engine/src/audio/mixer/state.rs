//! The mixer resource and its voice control API.

use super::voice::{Entry, State};
use super::{Spatial, VoiceId, VoiceSpec, Volumes};
use crate::audio::reverb::ReverbBuses;
use crate::audio::soundbank::{AudioRng, EventRef, SoundBank};
use bevy::prelude::*;
#[cfg(test)]
use paragon_core::audio::categories::category_is_paused;
use paragon_core::audio::categories::parent_category;
use paragon_core::audio::ducking::CategoryDucking;
use paragon_core::audio::event_properties::{SoundPlayParams, decibels_to_gain};
use paragon_core::audio::mixer::{SoundSettings, voice_position_ms};
use paragon_core::audio::occlusion::OcclusionState;
use paragon_core::audio::sound_manager::scale_after_cutscene;
use paragon_core::gui::GameMode;
use paragon_data::tables::Tables;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

/// Every voice, and the sound files they come from.
#[derive(Resource)]
pub struct Mixer {
    pub bank: Arc<SoundBank>,
    next: VoiceId,
    pub(super) timelines: BTreeMap<VoiceId, super::timeline::Timeline>,
    pub(super) voices: BTreeMap<VoiceId, Entry>,
    /// PARAGON_SOUND=off: nothing is played.
    pub off: bool,
    /// The ducks on the categories now (ducking.rs), by lower-case name: the gain a category's voices are given.
    pub ducks: HashMap<String, f32>,
    /// The event instances of the ambient VO categories counted at the end of the last frame (the manager's +0x58,
    /// recounted by 0x005BD880 each frame, [`paragon_core::audio::voice::update_ambient_vo_count`]), which the start of another is judged
    /// against ([`Mixer::refuses_ambient_vo`]).
    pub ambient_vo: usize,
    /// The sound settings table's rows the mixer applies.
    pub settings: SoundSettings,
    /// The three reverb instances' buses, which every voice's wet send goes to (reverb.rs).
    pub buses: Arc<ReverbBuses>,
    /// The categories the backend holds paused (`EventCategory::setPaused`, asked by 0x005C1A70), lower case: a voice
    /// of one does not move on, whether it began before the pause or after.
    pub(super) paused_categories: HashSet<String>,
    /// Only instances with pause orders need an entry. A silent timeline also has an instance ID.
    pub(super) instance_pauses: BTreeMap<VoiceId, Vec<String>>,
    /// The manager's game mode (+0x5C), as `SoundManager::Update` 0x005BD880 is given it each frame.
    pub mode: GameMode,
    /// The events started as instances ([`Mixer::on_start`]) that have `#duck:` orders, each by its first voice, which
    /// stands for the instance: their ducks run while it sounds (ducking.rs).
    pub(super) ducking: Vec<(VoiceId, EventRef)>,
    /// The tracks the events started since the last frame hand the music controller ([`Mixer::on_start`],
    /// `paragon_core::audio::event::start_track`), taken by gamesound.rs.
    pub(super) music: Vec<paragon_core::audio::event::MusicOrder>,
    /// The category ducking events and each category's count of sounds started (the manager's +0xF4), loaded once from
    /// the `audio_categories` project.
    pub category_ducking: CategoryDucking,
    /// Authored linear base volumes from `audio_categories.fev` (parent × child, lower-case name; e.g. `voambient_ss`
    /// at 0.708 / -3 dB).
    pub category_volumes: HashMap<String, f32>,
    /// Per-mixer PRNG stream for wave picks, spawn waits, and occlusion rolls.
    pub rng: AudioRng,
}

/// The settings of an install's `sound_settings` table ([`SoundSettings`]).
pub fn read_sound_settings(install: &paragon_assets::Index) -> SoundSettings {
    // Settings::Load 0x005B5F20 reads sound_settings (table 273, rows 0 and 1 here).
    const TABLE: i32 = 273;
    // 0x005B5F20's second table.
    const INTERNAL_TABLE: i32 = 274;
    let value = |table: i32, row: i32| {
        install
            .worksheet_cell(table, row, "Value")
            .ok()
            .and_then(|c| c.number())
    };
    // Row 1 of INTERNAL_TABLE is the virtual channels (0x005B5F20); row 14 into +0x2C and row 17 into +0x38.
    SoundSettings::from_values(
        value(TABLE, 0),
        value(TABLE, 1),
        value(INTERNAL_TABLE, 1),
        value(TABLE, 14),
        value(TABLE, 17),
    )
}

impl Mixer {
    pub fn new(bank: Arc<SoundBank>) -> Self {
        Self::with_sound_off(bank, std::env::var("PARAGON_SOUND").is_ok_and(|s| s == "off"))
    }

    pub(in crate::audio) fn with_sound_off(bank: Arc<SoundBank>, off: bool) -> Self {
        Self {
            bank,
            next: 1,
            timelines: BTreeMap::new(),
            voices: BTreeMap::new(),
            off,
            ducks: Default::default(),
            ambient_vo: 0,
            settings: SoundSettings::default(),
            buses: Arc::default(),
            paused_categories: Default::default(),
            instance_pauses: BTreeMap::new(),
            mode: GameMode::default(),
            ducking: Vec::new(),
            music: Vec::new(),
            category_ducking: CategoryDucking::default(),
            category_volumes: HashMap::new(),
            rng: AudioRng::default(),
        }
    }

    /// Holds or lets go one voice (`Event::setPaused`), apart from its category's pause.
    pub fn set_paused(&mut self, id: VoiceId, paused: bool) {
        if let Some(e) = self.voices.get_mut(&id) {
            e.paused = paused;
        }
    }

    /// The owner's volume on a voice (a factor of its gain).
    pub fn set_volume(&mut self, id: VoiceId, volume: f32) {
        if let Some(e) = self.voices.get_mut(&id) {
            e.volume = volume;
        }
    }

    /// Whether the voice's wave is still loading (FMOD's `FMOD_EVENT_STATE_LOADING` for the event it plays).
    pub fn is_loading(&self, id: VoiceId) -> bool {
        self.voices
            .get(&id)
            .is_some_and(|e| matches!(e.state, State::Loading(_)))
    }

    /// Whether the voice has its channel (loaded and not ended; FMOD's `CHANNELSACTIVE`), held or not.
    pub fn is_sounding(&self, id: VoiceId) -> bool {
        self.voices.get(&id).is_some_and(|e| matches!(e.state, State::Live(_)))
    }

    /// Moves a voice to a place in its wave, ms (`SetChannelGroupPositionMs` 0x005BF470): one still loading starts
    /// there.
    pub fn set_position_ms(&mut self, id: VoiceId, ms: u32) {
        let Some(e) = self.voices.get_mut(&id) else { return };
        let secs = Duration::from_millis(u64::from(ms)).as_secs_f32();
        match &mut e.state {
            State::Dormant | State::Loading(_) => (e.spec.start, e.spec.lead) = (secs, 0.0),
            State::Live(l) => {
                let at = secs % l.pcm.seconds().max(0.001);
                l.controls.seek_to((at * l.pcm.rate.max(1) as f32) as usize);
                (l.start, l.lead, l.age) = (at, 0.0, 0.0);
            }
        }
    }

    /// The sync points of the voice's wave, ms, in order (`CollectSyncPoints` 0x005C47D0); none before it has loaded.
    pub fn sync_points_ms(&self, id: VoiceId) -> Vec<u32> {
        let Some(State::Live(l)) = self.voices.get(&id).map(|e| &e.state) else {
            return Vec::new();
        };
        l.pcm
            .markers
            .iter()
            .map(|m| Duration::from_secs_f32(m.max(0.0)).as_millis() as u32)
            .collect()
    }

    /// Where a voice is, in ms, as `GetChannelGroupPositionMs` (0x005BF2C0) answers for an event's channel group: the
    /// position of the first channel that gives one (`paragon_core::audio::sound_manager::channel_group_position_ms`).
    /// A voice here is the one channel of its group, so its own position is the answer, with no group built (a loop's
    /// wrapped); none before it sounds, as a group with no channel yet gives none.
    pub fn position_ms(&self, id: VoiceId) -> Option<u32> {
        let State::Live(l) = &self.voices.get(&id)?.state else {
            return None;
        };
        Some(voice_position_ms(l.age, l.start, l.lead, l.seconds))
    }

    /// The Bevy entity holding the live [`AudioSink`] of a sounding voice, or `None` while loading.
    pub fn live_entity(&self, id: VoiceId) -> Option<Entity> {
        let State::Live(l) = &self.voices.get(&id)?.state else {
            return None;
        };
        Some(l.entity)
    }

    /// Whether a category is held: paused itself or under a paused parent.
    #[cfg(test)]
    pub(super) fn category_held(&self, category: &str) -> bool {
        category_is_paused(category, |c| self.paused_categories.contains(c))
    }

    /// Whether the voice's category is held (tests).
    #[cfg(test)]
    pub(super) fn is_held(&self, id: VoiceId) -> bool {
        self.voices
            .get(&id)
            .is_some_and(|e| self.category_held(&e.spec.category))
    }

    /// Whether the voice has been asked to stop (tests): a fade-out kept for its load, or one under way.
    #[cfg(test)]
    pub(crate) fn is_stopping(&self, id: VoiceId) -> bool {
        self.voices.get(&id).is_some_and(Entry::is_stopping)
    }

    /// The place a voice is heard from and the reverb preset it was given (tests).
    #[cfg(test)]
    pub(crate) fn place_and_preset(&self, id: VoiceId) -> Option<(Option<Vec3>, String)> {
        let e = self.voices.get(&id)?;
        Some((e.spec.spatial.as_ref().map(|s| s.at), e.spec.reverb_preset.clone()))
    }

    /// `SoundManager::Update`'s restore (0x005BD970): once the mode is neither a conversation nor a cutscene, a voice
    /// left widened by its start goes back to the scale 1.0, and `ApplyMaxDistanceScale` (0x005B6AF0) is run again,
    /// which here is [`Spatial::reach`] reading the scale.
    pub(super) fn restore_scales(&mut self) {
        let mode = self.mode;
        for (id, e) in &mut self.voices {
            if let Some(s) = &mut e.spec.spatial
                && let Some(scale) = scale_after_cutscene(mode, s.scale)
            {
                if let Some(t) = self.timelines.get_mut(id) {
                    t.set_named("cutscene", 0.0);
                }
                s.scale = scale;
            }
        }
    }

    /// Every started spatial voice (both loading and live, skipping dormant timeline layers) with its occlusion and
    /// the gain it has before distance and occlusion: its volume, its fade, its category's options volume and duck
    /// (occlusion.rs). Visiting `State::Loading` voices ensures newly started spatial sounds are ray-tested on frame 1
    /// before playback begins, preventing a 1-frame un-occluded pop.
    pub fn each_spatial(
        &mut self,
        volumes: &Volumes,
        mut f: impl FnMut(&Spatial, &mut OcclusionState, f32, &mut AudioRng),
    ) {
        for e in self.voices.values_mut() {
            let fade = match &e.state {
                State::Live(l) => l.fade,
                State::Loading(_) => {
                    if e.spec.fade_in > 0.0 {
                        0.0
                    } else {
                        1.0
                    }
                }
                State::Dormant => continue,
            };
            if let Some(s) = &e.spec.spatial {
                let category = e.category_gain(volumes, &self.ducks, &self.category_volumes); // the gain SetCategory stores, 0x005B6224
                f(
                    s,
                    &mut e.occlusion,
                    e.spec.gain * e.modulation.gain * fade * category,
                    &mut self.rng,
                );
            }
        }
    }

    /// Starts a voice: its wave loads in the background and it sounds once loaded.
    pub fn play(&mut self, spec: VoiceSpec) -> VoiceId {
        self.reserve(spec, true)
    }

    pub(super) fn allocate_id(&mut self) -> VoiceId {
        let id = self.next;
        self.next += 1;
        id
    }

    pub(super) fn reserve(&mut self, spec: VoiceSpec, start: bool) -> VoiceId {
        let id = self.allocate_id();
        if self.off {
            return id;
        }
        let state = if start {
            State::load(&self.bank, &spec.wave)
        } else {
            State::Dormant
        };
        self.voices.insert(
            id,
            Entry {
                parent_category: parent_category(&spec.category),
                pause_key: spec
                    .category
                    .bytes()
                    .any(|c| c.is_ascii_uppercase())
                    .then(|| spec.category.to_ascii_lowercase()),
                spec,
                occlusion: OcclusionState::default(),
                state,
                modulation: Default::default(),
                stop_after: None,
                event: None,
                instance: id,
                paused: false,
                volume: 1.0,
                counted: None,
                limit: None,
                limited: false,
            },
        );
        id
    }

    /// Whether the voice has not ended (loading or sounding).
    pub fn alive(&self, id: VoiceId) -> bool {
        self.voices.contains_key(&id) || self.timelines.contains_key(&id)
    }

    /// Fades the voice out over `secs` and ends it.
    pub fn fade_out(&mut self, id: VoiceId, secs: f32) {
        if let Some(e) = self.voices.get_mut(&id) {
            e.fade_out(secs);
        } else if self.timelines.remove(&id).is_some() {
            self.end_voice(id);
        }
    }

    /// Ends the voice at once.
    pub fn stop(&mut self, id: VoiceId) {
        self.count_stop(id);
        self.fade_out(id, 0.0);
    }

    /// Scales a voice's gain by decibels (`SoundEventInstance::SetVolume` 0x005B9450: the gain of the dB,
    /// `DecibelsToGain` 0x005B6110, so never above 1).
    pub fn add_decibels(&mut self, id: VoiceId, db: f32) {
        if let Some(e) = self.voices.get_mut(&id) {
            e.spec.gain *= decibels_to_gain(db);
        }
    }

    /// `ForScript_PlaySound`'s settings (0x005BC7F0, [`paragon_core::audio::event_properties::SoundPlayParams`]) on the
    /// voices of the instance just started: the volume's gain on each one's, the pitch offset added to each one's
    /// pitch. The pitch is taken when a voice's wave is loaded, so this is for voices not yet sounding, as the exe sets
    /// both before `Start`.
    pub fn apply_play_params(&mut self, ids: &[VoiceId], params: &SoundPlayParams) {
        for id in ids {
            if let Some(e) = self.voices.get_mut(id) {
                e.spec.gain *= params.gain();
                e.spec.pitch += params.pitch();
            }
        }
    }

    /// A footstep's or a foley's voice, of a movement slot: whether it is tested for occlusion is
    /// [`paragon_core::audio::occlusion::play_movement_sound_instance`]'s (`PlayMovementSoundInstance` 0x006AA940, the
    /// instance's +0xBD), by whether its creature is the controlled one and its event's category. A voice heard as it
    /// is has no occlusion test.
    pub fn set_movement_instance_occludable(&mut self, id: VoiceId, controlled: bool) {
        if let Some(e) = self.voices.get_mut(&id)
            && let Some(s) = e.spec.spatial.as_mut()
        {
            s.occludable = paragon_core::audio::occlusion::play_movement_sound_instance(controlled, &e.spec.category);
        }
    }

    /// Moves a voice that is heard from a place.
    pub fn set_at(&mut self, id: VoiceId, at: Vec3) {
        if let Some(e) = self.voices.get_mut(&id)
            && let Some(s) = e.spec.spatial.as_mut()
        {
            s.at = at;
        }
    }

    /// Sets the directional cone forward axis of a 3D voice (`SoundEventInstance::Set3DOrientation` 0x005B67F0,
    /// `CContent_FMOD::Set3DOrientation` 0x005BF660).
    pub fn set_orientation(&mut self, id: VoiceId, forward: Vec3) {
        if let Some(e) = self.voices.get_mut(&id)
            && let Some(s) = e.spec.spatial.as_mut()
        {
            s.cone.direction = paragon_core::audio::voice::cone_direction(crate::vector::ToCore::core(forward));
        }
    }

    /// `SoundEventInstance::SetReverbPresetName` (0x005B69A0): the instance keeps the name (+0x54) and hands it to its
    /// content (slot +0x8C), whose send follows it from the next frame
    /// ([`paragon_core::audio::reverb_groups::reverb_send`]).
    pub fn set_reverb_preset_name(&mut self, id: VoiceId, name: &str) {
        if let Some(e) = self.voices.get_mut(&id) {
            name.clone_into(&mut e.spec.reverb_preset);
        }
    }
}
