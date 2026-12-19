//! Event-instance orders, category pauses, ducking counts, and stops.

use super::limits::PlaybackLimit;
use super::voice::Entry;
use super::{Mixer, VoiceId};
use crate::audio::soundbank::EventRef;
use paragon_core::audio::event::start_track;
use paragon_core::audio::mixer::pause_names;
use paragon_core::audio::music_ducks::stop_sound_matches;
use paragon_core::audio::playback_limits::{
    ActivePlayback, PlaybackLimitDecision, USE_MAX_PLAYBACKS_FIX, resolve_max_playbacks,
};
use paragon_core::audio::voice;

/// An event instance (`SoundEventInstance`), by its first voice or silent timeline: its event, the `#pause:`
/// categories it holds (+0x88, which `OnStop` clears), whether it has `#duck:` orders, and whether it is between its
/// `OnStart` and its `OnStop`, when its ducks run (ducking.rs).
pub(super) struct Instance {
    event: EventRef,
    /// TestOcclusion and SmoothOcclusion operate once per event, across layer changes.
    pub(super) occlusion: paragon_core::audio::occlusion::OcclusionState,
    /// GetEventPath (0x005B6860) uses the loaded folder and line name for template VO.
    pub(super) path: String,
    pauses: Vec<String>,
    ducks: bool,
    started: bool,
    /// The project its pin holds (`holdsProject`, `PinProject` 0x005BAF30), let go as it is deleted (0x005BA350).
    pub(super) project: Option<String>,
    /// Last known audibility of this event instance for FMOD native `max_playbacks` stealing (`StealQuietest` /
    /// `JustFailIfQuietest`).
    pub(super) last_audibility: f32,
    /// Whether this instance received the conversation/cutscene `"cutscene"` parameter (`SoundEventInstance::Start`
    /// 0x005BAC80), including non-spatial events so `restore_scales` (0x005BD970) resets `"cutscene"` to `0.0`.
    pub(super) cutscene_scaled: bool,
}

/// Whether an event has a `#duck:` order among its parameter names (`ParseEventParameters` 0x005B9750 finds the prefix
/// anywhere in a name, `paragon_core::audio::mixer::order_rest`).
pub(super) fn has_duck_orders(event: &EventRef) -> bool {
    event
        .event()
        .parameters
        .iter()
        .any(|p| paragon_core::audio::mixer::order_rest(&p.name, paragon_core::audio::mixer::DUCK_PREFIX).is_some())
}

/// The categories an event's `#pause:<category>[,...]` parameters name, the first field of each, once each
/// (`ParseEventParameters`: added once to the instance's list at +0x88; DAOLib dev/AUDIO.md).
pub fn pause_orders(event: &EventRef) -> Vec<String> {
    pause_names(event.event().parameters.iter().map(|p| p.name.as_str()))
}

impl Mixer {
    /// The tracks the events started since the last call hand the music, in their starts' order.
    pub fn take_music_orders(&mut self) -> Vec<paragon_core::audio::event::MusicOrder> {
        std::mem::take(&mut self.music)
    }

    /// Keep all layers stoppable together, including themes played directly through FMOD.
    pub(super) fn link_layers(&mut self, instance: VoiceId, voices: &[VoiceId]) {
        for &v in voices {
            if let Some(entry) = self.voices.get_mut(&v) {
                entry.instance = instance;
            }
        }
    }

    /// Part of `SoundEventInstance::Resolve` (0x005BA530), then the instance's first `Start` ([`Mixer::start`]), for an
    /// event started on these voices, whatever started it (an effect, a creature, a sound object, a script, a cut, a
    /// line): the instance is made ([`Instance`]); with no voice, its track alone is handed to the music, as `Start`
    /// hands it whether or not the event then sounds (0x005BACD7..0x005BAD02). The instance keeps the name that
    /// [`Mixer::stop_sound`] compares ([`EventRef::event_path`]). A voice line played through a template first stops
    /// every other instance of the asked path (`StopByPath` 0x005BA100 in `Resolve`'s fallback, 0x005BA530), here where
    /// the instance starts, as each caller resolves and starts in one call.
    pub fn on_start(&mut self, voices: &[VoiceId], event: &EventRef) {
        if event.line.is_some() {
            self.stop_sound(&event.asked);
        }
        let e = event.event();
        if let Some(&instance) = voices.first() {
            // `Resolve` registers the instance for its event's limit (its fade-in is the voices' own,
            // `EventRef::properties`).
            let limited = paragon_data::sound_files::event_property(e, USE_MAX_PLAYBACKS_FIX) == Some(1);
            self.link_layers(instance, voices);
            if limited && let Some(first) = self.voices.get_mut(&instance) {
                self.limit_groups.entry(event.asked.clone()).or_default().push(instance);
                first.limit = Some(PlaybackLimit {
                    path: event.asked.clone(),
                    max_playbacks: e.max_playbacks as i32,
                    // The instance's own maximum (+0x10), a sound object's overridden one included.
                    max_distance: first
                        .spec
                        .spatial
                        .as_ref()
                        .map_or_else(|| event.effective_max_distance(), |s| s.max),
                });
            }
            let instance_record = Instance {
                event: event.clone(),
                occlusion: Default::default(),
                path: event.event_path(),
                pauses: pause_orders(event),
                ducks: has_duck_orders(event),
                started: false,
                project: None,
                last_audibility: 1.0,
                cutscene_scaled: false,
            };
            self.instances.insert(instance, instance_record);
            self.start(instance);
        } else if let Some(order) = start_track(e.parameters.iter().map(|p| p.name.as_str())) {
            self.music.push(order);
        }
    }

    /// Enforces native FMOD Ex `max_playbacks` / `max_playbacks_behaviour` (`fmod_event.dll` `0x1000a960..0x1000abd7`)
    /// for events not registered under DAO's distance-based `UseMaxPlaybacksFix`. Returns `false` when the behaviour
    /// refuses the new instance (`JustFail` / `JustFailIfQuietest`).
    pub(super) fn enforce_max_playbacks(&mut self, event: &EventRef, new_audibility: f32) -> bool {
        let e = event.event();
        if e.max_playbacks == 0 || paragon_data::sound_files::event_property(e, USE_MAX_PLAYBACKS_FIX) == Some(1) {
            return true;
        }
        let target = event.path();
        loop {
            let active: Vec<ActivePlayback> = self
                .instances
                .iter()
                .filter_map(|(&id, inst)| {
                    (inst.started && inst.event.path().eq_ignore_ascii_case(target)).then_some(ActivePlayback {
                        id,
                        audibility: inst.last_audibility,
                    })
                })
                .collect();
            match resolve_max_playbacks(e.max_playbacks, e.max_playbacks_behaviour, &active, new_audibility) {
                PlaybackLimitDecision::Allow => return true,
                PlaybackLimitDecision::Steal(victim) => self.stop_event(victim, true),
                PlaybackLimitDecision::Fail => return false,
            }
        }
    }

    /// Marks an instance as having received the cutscene parameter (`SoundEventInstance::Start` 0x005BAC80),
    /// so `restore_scales` resets its `"cutscene"` parameter when leaving Dialog/Cutscene even for 2D events.
    pub(crate) fn mark_cutscene_scaled(&mut self, id: VoiceId) {
        let instance = self.voices.get(&id).map_or(id, |e| e.instance);
        if let Some(inst) = self.instances.get_mut(&instance) {
            inst.cutscene_scaled = true;
        }
    }

    /// Sets the owner volume factor on every layer of an event instance (`SoundEventInstance::SetVolume` 0x005B9450).
    pub fn set_event_volume(&mut self, id: VoiceId, volume: f32) {
        let instance = self.voices.get(&id).map_or(id, |e| e.instance);
        for entry in self.instance_voices(instance) {
            entry.volume = volume;
        }
    }

    /// `SoundEventInstance::Start` (0x005BAC80), of an instance made ([`Mixer::on_start`]) or one the playback limits
    /// stopped: its `OnStart` ([`Mixer::instance_on_start`]), its track handed to the music's `PlayTrack`
    /// (0x005BACD7..0x005BAD02), its category's ducking count raised (0x005BAE7E) and its voices sounding again from
    /// their start.
    pub(super) fn start(&mut self, id: VoiceId) {
        self.instance_on_start(id);
        let track = self
            .instances
            .get(&id)
            .and_then(|i| start_track(i.event.event().parameters.iter().map(|p| p.name.as_str())));
        self.music.extend(track);
        for e in self.instance_voices(id).filter(|e| e.limited) {
            e.limited = false;
            if let super::voice::State::Live(l) = &mut e.state {
                l.restart(&e.spec);
            }
        }
    }

    /// The instances whose ducks run, between their `OnStart` and `OnStop`, each by its first voice: a stopped or ended
    /// one's are ducking.rs's to hold and release (`SoundDuck::OnStop`).
    pub fn ducking_events(&self) -> Vec<(VoiceId, &EventRef)> {
        self.instances
            .iter()
            .filter(|(_, i)| i.started && i.ducks)
            .map(|(&id, i)| (id, &i.event))
            .collect()
    }

    /// `SoundManager::SetCategoryPaused` (0x005B7540): with the backend up (+0x90, 0x005B7583) the category is held or
    /// let go. The exe does it twice: the backend's category (`EventCategory::setPaused`, 0x005B7684, 0x005C1A70)
    /// always, and, for the names `ambient` (0x005B75A7), `vfxamb_combat` (0x005B75B7) and those starting `VO`
    /// (0x005B75BB), each of its instances whose category is the name (0x005B763C: `Pause` or `Resume`, 0x005B7645).
    /// Both reach the voices of that name, so the gate's effect cannot be heard here: one set of held names gives what
    /// is heard, looked up per voice instead of walking the instances. A voice sounds while its category is not in the
    /// set, whether it began before the pause or after.
    ///
    /// A pause reaches the category's children (`paragon_core::audio::categories::parent_category`): a voice is held by
    /// its category's own pause or its parent's, as a channel group is beneath its parent's.
    pub fn set_category_paused(&mut self, category: &str, paused: bool) {
        if self.off {
            return;
        }
        if category.bytes().any(|c| c.is_ascii_uppercase()) {
            if paused {
                self.paused_categories.insert(category.to_ascii_lowercase());
            } else {
                self.paused_categories.retain(|c| !c.eq_ignore_ascii_case(category));
            }
        } else if paused {
            if !self.paused_categories.contains(category) {
                self.paused_categories.insert(category.to_owned());
            }
        } else {
            self.paused_categories.remove(category);
        }
    }

    /// `SoundEventInstance::OnStart` (0x005B9170): its ducks started (`SoundDuck::OnStart` for each, the walk
    /// 0x005B917A..0x005B91BF: ducking.rs runs them while the instance is started) and each category its `#pause:`
    /// orders name held (0x005B9235: `SetCategoryPaused(category, true)`).
    pub(super) fn instance_on_start(&mut self, id: VoiceId) {
        let Some(instance) = self.instances.get_mut(&id) else {
            return;
        };
        if !instance.started {
            self.category_ducking.started(instance.event.event().category_name());
            instance.started = true;
        }
        for category in instance.pauses.clone() {
            self.set_category_paused(&category, true);
        }
    }

    /// `SoundEventInstance::OnStop` (0x005B9250): its ducks released (`SoundDuck::OnStop`, ducking.rs holds and
    /// releases them), each category it paused given back and its list cleared, so a later `Start` pauses nothing.
    pub(super) fn on_stop(&mut self, id: VoiceId) {
        let Some(instance) = self.instances.get_mut(&id) else {
            return;
        };
        // Stop (0x005B93D0) releases the count once, even if a fade ends after an explicit stop.
        if instance.started {
            self.category_ducking.stopped(instance.event.event().category_name());
            instance.started = false;
        }
        for category in std::mem::take(&mut instance.pauses) {
            self.set_category_paused(&category, false);
        }
    }

    /// A voice that no longer plays let go, as the manager's update sweeps it (`SoundManager::Update` 0x005BD880): the
    /// instance it stands for is given its `OnStop` (0x005BDA0C) and deleted. Silent timelines end at their time limit or on an explicit stop.
    pub(super) fn end_voice(&mut self, id: VoiceId) {
        self.on_stop(id);
        if let Some(project) = self.instances.remove(&id).and_then(|i| i.project) {
            self.projects.unload_project(&project); // ~SoundEventInstance 0x005BA350
        }
        if let Some(limit) = self.voices.remove(&id).and_then(|entry| entry.limit)
            && let Some(group) = self.limit_groups.get_mut(&limit.path)
        {
            group.retain(|&v| v != id);
            if group.is_empty() {
                self.limit_groups.remove(&limit.path);
            }
        }
    }

    /// play_fev reserves all layers together. A finished layer remains dormant until the whole event ends.
    pub(super) fn instance_voices(&mut self, id: VoiceId) -> impl Iterator<Item = &mut Entry> {
        self.voices
            .range_mut(id..)
            .map(|(_, e)| e)
            .take_while(move |e| e.instance == id)
    }

    /// `SoundEventInstance::Stop` (0x005B9330), asked of any voice of the instance: `OnStop` (0x005B9250,
    /// [`Mixer::on_stop`]: its ducks released, its pauses given back) at once, its category's ducking count lowered
    /// (0x005B93D0), then the content's stop of every voice of it: at once where `immediate`, else by the event's own
    /// fade-out, which plays as the tail. A silent timeline ends at once.
    pub fn stop_event(&mut self, id: VoiceId, immediate: bool) {
        let instance = self.voices.get(&id).map_or(id, |e| e.instance);
        self.on_stop(instance);
        self.fade_layers(instance, immediate.then_some(0.0));
    }

    pub(super) fn fade_layers(&mut self, instance: VoiceId, fade: Option<f32>) {
        for entry in self.instance_voices(instance) {
            entry.fade_out(fade.unwrap_or(entry.spec.fade_out));
        }
        if !self.voices.contains_key(&instance) && self.timelines.remove(&instance).is_some() {
            self.end_voice(instance);
        }
    }

    /// `ScriptBackend::ForScript_StopSound` (0x005BA100): every instance the manager holds (+0xAC), whoever started it,
    /// whose name is the one asked ([`paragon_core::audio::music_ducks::stop_sound_matches`]) is stopped with its fade
    /// (`Stop(false)`, 0x005BA1D9: [`Mixer::stop_event`]).
    pub fn stop_sound(&mut self, name: &str) {
        let matched: Vec<_> = self
            .instances
            .iter()
            .filter_map(|(&id, instance)| {
                (stop_sound_matches(&instance.path, name)
                    && (instance.started || self.voices.get(&id).is_some_and(|e| e.limited)))
                .then_some(id)
            })
            .collect();
        for id in matched {
            self.stop_event(id, false);
        }
    }

    /// Whether the event is refused at its start ([`voice::refuses_ambient_vo`], the resolver, 0x005BA66C): a voice
    /// event of its own path ([`EventRef::own_category`]) of the ambient VO categories while the instances counted last
    /// frame have reached row 1's limit.
    pub fn refuses_ambient_vo(&self, event: &EventRef) -> bool {
        let full = voice::ambient_vo_full(self.settings.ambient_vo_limit, self.ambient_vo);
        voice::refuses_ambient_vo(&event.asked, event.own_category(), full)
    }
}
