//! Event-instance orders, category pauses, ducking counts, and stops.

use super::limits::{PlaybackLimit, USE_MAX_PLAYBACKS_FIX};
use super::voice::Entry;
use super::{Mixer, VoiceId};
use crate::audio::soundbank::EventRef;
use paragon_core::audio::event::{MODE_3D, MODE_HEAD_RELATIVE, start_track};
use paragon_core::audio::mixer::pause_names;
use paragon_core::audio::music_ducks::stop_sound_matches;
use paragon_core::audio::playback_limits::limited_fade_in_ms;
use paragon_core::audio::voice;
use std::sync::Arc;

/// Whether an event has a `#duck:` order among its parameter names (`ParseEventParameters` 0x005B9750 finds the prefix
/// anywhere in a name, `paragon_core::audio::mixer::order_rest`).
fn has_duck_orders(event: &EventRef) -> bool {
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

    /// `SoundEventInstance::OnStart` (0x005B9170) for an event started on these voices, whatever started it (an effect,
    /// a creature, a sound object, a script, a cut, a line): its ducks (`SoundDuck::OnStart` for each `#duck:` order
    /// the instance holds, the walk 0x005B917A..0x005B91BF), which ducking.rs runs while the event's first voice sounds
    /// and lets hold and release once it ends (`OnStop` 0x005B9250 → `SoundDuck::OnStop`); then its pauses
    /// (`begin_pauses`). Each voice takes the instance's name, which [`Mixer::stop_sound`] compares
    /// ([`EventRef::event_path`]). A voice line played through a template first stops every other instance of the asked
    /// path (`StopByPath` 0x005BA100 in `Resolve`'s fallback, 0x005BA530), here where the instance starts, as each
    /// caller resolves and starts in one call.
    pub fn on_start(&mut self, voices: &[VoiceId], event: &EventRef) {
        if event.line.is_some() {
            self.stop_sound(&event.asked);
        }
        let e = event.event();
        if let Some(&instance) = voices.first() {
            let event_path: Arc<str> = event.event_path().into();
            // `Resolve` registers the instance for its event's limit, and raises a 3-D event's fade-in to at least 100 ms
            // (0x005BAB36-0x005BAB5F): the event's own fade-in where it is longer, which FMOD plays in the exe.
            let limited = paragon_data::sound_files::event_property(e, USE_MAX_PLAYBACKS_FIX) == Some(1);
            let limit_fade_in = limited.then(|| {
                let three_d = e.mode & MODE_3D != 0;
                let relative = e.mode & MODE_HEAD_RELATIVE != 0;
                limited_fade_in_ms(three_d, relative, e.fade_in_ms as i32).max(0) as f32 / 1000.0
            });
            for &v in voices {
                if let Some(entry) = self.voices.get_mut(&v) {
                    entry.event = Some(event_path.clone());
                    entry.instance = instance;
                    if let Some(fade_in) = limit_fade_in {
                        entry.spec.fade_in = fade_in;
                    }
                }
            }
            if let Some(first) = self.voices.get_mut(&instance) {
                if limited {
                    first.limit = Some(PlaybackLimit {
                        path: event.asked.clone(),
                        max_playbacks: e.max_playbacks as i32,
                        max_distance: event.effective_max_distance(),
                    });
                }
                // `SoundEventInstance::Start` raises its category's ducking count once the event plays (0x005BAE7E).
                if !e.category.is_empty() {
                    first.counted = Some((e.category.clone(), true));
                    self.category_ducking.started(&e.category);
                }
            }
            if has_duck_orders(event) {
                self.ducking.push((instance, event.clone()));
            }
            self.begin_pauses(voices, super::pause_orders(event));
        }
        // `SoundEventInstance::Start` (0x005BAC80): after `OnStart`, a non-empty track goes to `PlayTrack`
        // (0x005BACD7..0x005BAD02), whether or not the event then sounds.
        if let Some(order) = start_track(e.parameters.iter().map(|p| p.name.as_str())) {
            self.music.push(order);
        }
    }

    /// The events whose ducks run ([`Mixer::on_start`]), each by its first voice, those whose voice has ended let go:
    /// their ducks are ducking.rs's to hold and release.
    pub fn ducking_events(&mut self) -> &[(VoiceId, EventRef)] {
        let voices = &self.voices;
        self.ducking.retain(|(v, _)| voices.contains_key(v));
        &self.ducking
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

    /// `SoundEventInstance::OnStart` (0x005B9170), the `#pause:` half: each of the event's categories is paused as it
    /// starts (0x005B9235: `SetCategoryPaused(category, true)`), and given back as its instance ends (`OnStop`
    /// 0x005B9250, from 0x005BD880's sweep), the categories its `#pause:` orders name ([`pause_orders`]). The event's
    /// first voice stands for its instance.
    pub(super) fn begin_pauses(&mut self, voices: &[VoiceId], categories: Vec<String>) {
        let Some(&first) = voices.first().filter(|v| self.voices.contains_key(v)) else {
            return;
        };
        for c in &categories {
            self.set_category_paused(c, true);
        }
        if let Some(entry) = self.voices.get_mut(&first) {
            entry.pauses = categories;
        }
    }

    /// A voice's instance ends: `SoundEventInstance::OnStop` (0x005B9250) resumes each category its event paused
    /// (0x005B930F: `SetCategoryPaused(category, false)`), the list is then cleared with the instance. The sweep
    /// (0x005BD880) gives an instance that ended by itself `OnStop` only where its length is known and above 0; an
    /// instance here has a wave, so a length. The game's `#pause:` orders are all on `audio_categories`' `OnGamePause`
    /// and `OnGameloading`, which hold no wave (length 0) and are let go by their stop alone.
    pub(super) fn end_voice(&mut self, id: VoiceId) {
        if let Some(entry) = self.voices.remove(&id) {
            for category in entry.pauses {
                self.set_category_paused(&category, false);
            }
            // The instance's deletion stops it (`~SoundEventInstance` 0x005BA350 calls `Stop`), which lowers the count
            // only if this voice is still counted active (not already stopped or limited).
            if let Some((category, true)) = entry.counted {
                self.category_ducking.stopped(&category);
            }
        }
    }

    /// Raises an instance's category ducking count once, on a `false -> true` transition.
    pub(super) fn count_start(&mut self, id: VoiceId) {
        if let Some(category) = self.voices.get_mut(&id).and_then(Entry::mark_counted_start) {
            self.category_ducking.started(category);
        }
    }

    /// A stop asked of an instance (`SoundEventInstance::Stop` 0x005B9330) lowers its category's ducking count
    /// (0x005B93D0) once, on a `true -> false` transition.
    pub(super) fn count_stop(&mut self, id: VoiceId) {
        if let Some(category) = self.voices.get_mut(&id).and_then(Entry::mark_counted_stop) {
            self.category_ducking.stopped(category);
        }
    }

    /// Stops the voice as the game stops an event: by its own fade-out (`Event::stop(e, false)`).
    pub fn stop_event(&mut self, id: VoiceId) {
        self.count_stop(id);
        let fade = self.voices.get(&id).map(|e| e.spec.fade_out);
        if let Some(fade) = fade {
            self.fade_out(id, fade);
        } else {
            self.timelines.remove(&id);
        }
    }

    /// `ScriptBackend::ForScript_StopSound` (0x005BA100): every instance the manager holds (+0xAC), whoever started it,
    /// whose name is the one asked ([`paragon_core::audio::music_ducks::stop_sound_matches`]) is stopped with its fade
    /// (`Stop(false)`, 0x005BA1D9: [`Mixer::stop_event`]).
    pub fn stop_sound(&mut self, name: &str) {
        self.timelines.retain(|_, t| !t.stops_silent_path(name));
        for entry in self.voices.values_mut() {
            if entry.event.as_deref().is_some_and(|ev| stop_sound_matches(ev, name)) {
                if let Some(category) = entry.mark_counted_stop() {
                    self.category_ducking.stopped(category);
                }
                entry.fade_out(entry.spec.fade_out);
            }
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
