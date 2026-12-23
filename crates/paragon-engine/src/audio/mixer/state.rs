//! The mixer resource and its voice control API.

use super::voice::{Entry, State};
use super::{Spatial, VoiceId, VoiceSpec, Volumes};
use crate::audio::reverb::ReverbBuses;
use crate::audio::soundbank::{AudioRng, SoundBank};
use bevy::prelude::*;
#[cfg(test)]
use paragon_core::audio::categories::category_is_paused;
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
    /// The ducks' pitches on the categories now (ducking.rs, `SetCategory` 0x005C3A80's pitch), by lower-case name.
    pub pitches: HashMap<String, f32>,
    /// The `audio_categories` project's category tree (`AddCategory` 0x005C4980), loaded with the project.
    pub categories: paragon_core::audio::categories::CategoryTree,
    /// The options' `UseStereoSound` as the start gave it (`SoundManager::Initialize`'s `forceStereo`, which
    /// [`paragon_core::audio::voice::speaker_mode`] reads).
    pub force_stereo: bool,
    /// `SoundManager::occlusionEnabled` (+0x55, set by `EclipseGame::InitializeSound` 0x00404260 from
    /// `!DebugOptions.DisableSoundOcclusion`).
    pub occlusion_enabled: bool,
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
    /// The event instances, by their first voice or silent timeline ([`Mixer::on_start`]).
    pub(super) instances: BTreeMap<VoiceId, super::events::Instance>,
    /// The instances registered for their event's playback limit, by the path they were asked by (the manager's map at
    /// +0xB8: `Resolve` 0x005BA530 appends, `~SoundEventInstance` 0x005BA350 removes), each group in the order the
    /// last [`Mixer::update_playback_limits`] sorted it to.
    pub(super) limit_groups: BTreeMap<String, Vec<VoiceId>>,
    /// The manager's game mode (+0x5C), as `SoundManager::Update` 0x005BD880 is given it each frame.
    pub mode: GameMode,
    /// The tracks the events started since the last frame hand the music controller ([`Mixer::on_start`],
    /// `paragon_core::audio::event::start_track`), taken by gamesound.rs.
    pub(super) music: Vec<paragon_core::audio::event::MusicOrder>,
    /// The category ducking events and each category's count of sounds started (the manager's +0xF4), loaded once from
    /// the `audio_categories` project.
    pub category_ducking: CategoryDucking,
    /// Authored linear base volumes from `audio_categories.fev` (parent × child, lower-case name; e.g. `voambient_ss`
    /// at 0.708 / -3 dB).
    pub category_volumes: HashMap<String, f32>,
    /// Per-mixer PRNG stream for wave picks and spawn waits.
    pub rng: AudioRng,
    /// Monotonic counter bumped whenever [`Self::bank`] is swapped on campaign/install switch.
    pub(crate) bank_generation: u64,
    /// The projects the manager holds (`SoundProjectMap`, +0x94), each with its holders' count and its sound sets'
    /// shuffle bags: a creature's set (`SetSoundSet` 0x006BD0E0), an instance its pin keeps (`PinProject`
    /// 0x005BAF30).
    pub(crate) projects: paragon_core::audio::sound_set::SoundSetBags,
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
            .map(|v| v as f32)
    };
    // Internal rows 0 and 1 are the real and total channel counts (0x005B5F20).
    SoundSettings {
        limit_surround_51: value(TABLE, 20).is_none_or(|v| v > 0.0),
        ..SoundSettings::from_values(
            value(TABLE, 0),
            value(TABLE, 1),
            value(INTERNAL_TABLE, 0),
            value(INTERNAL_TABLE, 1),
            value(TABLE, 14),
            value(TABLE, 17),
        )
    }
}

impl Mixer {
    pub fn new(bank: Arc<SoundBank>) -> Self {
        Self::with_sound_off(bank, std::env::var("PARAGON_SOUND").is_ok_and(|s| s == "off"))
    }

    /// Replaces the active sound bank (e.g. after mounting another campaign) and bumps [`Self::bank_generation`].
    pub(crate) fn set_bank(&mut self, bank: Arc<SoundBank>) {
        self.bank = bank;
        self.bank_generation = self.bank_generation.wrapping_add(1);
    }

    pub(in crate::audio) fn with_sound_off(bank: Arc<SoundBank>, off: bool) -> Self {
        Self {
            bank,
            next: 1,
            timelines: BTreeMap::new(),
            voices: BTreeMap::new(),
            off,
            ducks: Default::default(),
            pitches: Default::default(),
            categories: Default::default(),
            force_stereo: false,
            occlusion_enabled: true,
            ambient_vo: 0,
            settings: SoundSettings::default(),
            buses: Arc::default(),
            paused_categories: Default::default(),
            instances: BTreeMap::new(),
            limit_groups: BTreeMap::new(),
            mode: GameMode::default(),
            music: Vec::new(),
            category_ducking: CategoryDucking::default(),
            category_volumes: HashMap::new(),
            rng: AudioRng::default(),
            bank_generation: 0,
            projects: Default::default(),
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
        category_is_paused(category, &self.categories, |c| self.paused_categories.contains(c))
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

    /// The owner volume factor currently applied to a voice (tests).
    #[cfg(test)]
    pub(crate) fn voice_volume(&self, id: VoiceId) -> Option<f32> {
        self.voices.get(&id).map(|e| e.volume)
    }

    /// `SoundManager::Update`'s restore (0x005BD970): once the mode is neither a conversation nor a cutscene, a voice
    /// left widened by its start goes back to the scale 1.0, `ApplyMaxDistanceScale` (0x005B6AF0) is run again (which
    /// here is [`Spatial::reach`] reading the scale), and `"cutscene"` returns to `0.0` for 3D and 2D events alike.
    pub(super) fn restore_scales(&mut self) {
        let mode = self.mode;
        for e in self.voices.values_mut() {
            if let Some(s) = &mut e.spec.spatial
                && let Some(scale) = scale_after_cutscene(mode, s.scale)
            {
                if let Some(t) = self.timelines.get_mut(&e.instance) {
                    t.set_named("cutscene", 0.0);
                }
                s.scale = scale;
            }
        }
        if !mode.is_dialog_or_cutscene() {
            for (&id, inst) in &mut self.instances {
                if inst.cutscene_scaled {
                    inst.cutscene_scaled = false;
                    if let Some(t) = self.timelines.get_mut(&id) {
                        t.set_named("cutscene", 0.0);
                    }
                }
            }
        }
    }

    /// TestOcclusion (0x005B7220) samples the first active layer, including a loading one so the
    /// first frame is already occluded. All layers share the event's smoothing and first-test flag.
    pub fn each_spatial(&mut self, volumes: &Volumes, mut f: impl FnMut(&Spatial, &mut OcclusionState, f32)) {
        self.each_spatial_occlusion(volumes, |spatial, state, gain, _| f(spatial, state, gain));
    }

    /// Walks the first non-dormant spatial layer of each event instance, also reporting whether the layer is actively
    /// playing (`IsPlaying(1)` in `SoundManager::Update` 0x005BD9DD: live and neither paused, category-held, nor
    /// playback-limited) so `occlusion.rs` skips `TestOcclusion(false)` and re-arms `occlusionSnap` when idle.
    pub(crate) fn each_spatial_occlusion(
        &mut self,
        volumes: &Volumes,
        mut f: impl FnMut(&Spatial, &mut OcclusionState, f32, bool),
    ) {
        let frame = super::voice::CategoryFrame {
            ducks: &self.ducks,
            pitches: &self.pitches,
            volumes: &self.category_volumes,
            paused: &self.paused_categories,
            tree: &self.categories,
        };
        for (&id, instance) in &mut self.instances {
            let layers = self.voices.range(id..).map(|(_, e)| e).take_while(|e| e.instance == id);
            for e in layers {
                let Some(spatial) = &e.spec.spatial else { continue };
                let (fade, playing) = match &e.state {
                    State::Live(l) => {
                        let held = (e.paused || e.limited || e.category_held(&frame)) && !l.stopping;
                        (l.fade, !held)
                    }
                    State::Loading(_) if e.spec.fade_in > 0.0 => (0.0, false),
                    State::Loading(_) => (1.0, false),
                    State::Dormant => continue,
                };
                let gain = e.spec.gain
                    * e.random_gain
                    * e.modulation.gain
                    * fade
                    * e.category_gain(volumes, &frame)
                    * e.volume;
                f(spatial, &mut instance.occlusion, gain, playing);
                break;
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
        let bank = self.bank.clone();
        self.reserve_with_bank(spec, start, &bank)
    }

    pub(super) fn reserve_with_bank(&mut self, mut spec: VoiceSpec, start: bool, bank: &Arc<SoundBank>) -> VoiceId {
        let id = self.allocate_id();
        if self.off {
            return id;
        }
        let state = if start {
            State::load(bank, &spec.wave)
        } else {
            State::Dormant
        };
        // A single key for authored volumes, gains, pitches and pauses. The instance keeps the FEV spelling.
        spec.category.make_ascii_lowercase();
        self.voices.insert(
            id,
            Entry {
                spec,
                state,
                modulation: Default::default(),
                stop_after: None,
                instance: id,
                paused: false,
                volume: 1.0,
                limit: None,
                limited: false,
                random_gain: 1.0,
                random_pitch: 0.0,
            },
        );
        id
    }

    /// Whether the voice has not ended (loading or sounding).
    pub fn alive(&self, id: VoiceId) -> bool {
        self.voices.contains_key(&id) || self.timelines.contains_key(&id)
    }

    /// ReleaseClipAttachments (0x00A603C0) stops the FMOD event directly. A clip release
    /// overrides every layer's fade while the instance keeps its orders until playback ends.
    pub fn fade_out(&mut self, id: VoiceId, secs: f32) {
        self.fade_layers(id, Some(secs));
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
    /// [`paragon_core::audio::occlusion::movement_instance_occludable`]'s (`PlayMovementSoundInstance` 0x006AA940, the
    /// instance's +0xBD), by whether its creature is the controlled one and its event's category. A voice heard as it
    /// is has no occlusion test.
    pub fn set_movement_instance_occludable(&mut self, id: VoiceId, controlled: bool) {
        if let Some(e) = self.voices.get_mut(&id)
            && let Some(s) = e.spec.spatial.as_mut()
        {
            s.occludable = paragon_core::audio::occlusion::movement_instance_occludable(controlled, &e.spec.category);
        }
    }

    /// FlushTransformToInstances (0x005B7710) moves every layer of the event together.
    /// Set3DOrientation (0x005B67F0) also sets the cone axis when the emitter has a facing.
    pub fn place_event(&mut self, id: VoiceId, at: Vec3, facing: Option<Vec3>) {
        let direction =
            facing.map(|axis| paragon_core::audio::voice::cone_direction(crate::vector::ToCore::core(axis)));
        for s in self.instance_voices(id).filter_map(|e| e.spec.spatial.as_mut()) {
            s.at = at;
            if let Some(direction) = direction {
                s.cone.direction = direction;
            }
        }
    }

    /// `SoundEventInstance::SetReverbPresetName` (0x005B69A0): the instance keeps the name (+0x54) and hands it to its
    /// content (slot +0x8C), whose send follows it from the next frame
    /// ([`paragon_core::audio::reverb_groups::reverb_send`]).
    pub fn set_reverb_preset_name(&mut self, id: VoiceId, name: &str) {
        for e in self.instance_voices(id) {
            name.clone_into(&mut e.spec.reverb_preset);
        }
    }
}
