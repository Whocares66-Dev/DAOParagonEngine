//! Event-instance playback limits and restart ordering.

use super::voice::State;
use super::{Mixer, VoiceId};
use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_core::audio::playback_limits::{LimitOrder, LimitedVoice, update_playback_limits as step_playback_limits};
use paragon_core::audio::voice;

/// An instance registered for its event's playback limit (`SoundEventInstance::Resolve` 0x005BA530: the user property
/// `UseMaxPlaybacksFix` equal to 1 puts it, by the path it was asked by, in the manager's map at +0xB8).
pub(super) struct PlaybackLimit {
    pub(super) path: String,
    pub(super) max_playbacks: i32,
    pub(super) max_distance: f32,
}

/// The event's user property that registers its instances for the playback limits (the string `Resolve` 0x005BA530
/// asks).
pub(super) const USE_MAX_PLAYBACKS_FIX: &str = "UseMaxPlaybacksFix";

#[derive(Default)]
pub(super) struct LimitScratch {
    group: Vec<LimitedVoice>,
    orders: Vec<(VoiceId, bool)>,
}

impl Mixer {
    /// `SoundManager::UpdatePlaybackLimits` (0x005BBFF0), once a frame: each event's registered instances (the
    /// manager's groups by the path they were asked by, +0xB8, kept from frame to frame), ordered by distance to the
    /// listener in place ([`paragon_core::audio::playback_limits::update_playback_limits`], so a tie keeps the last
    /// frame's order); an instance past the limit is stopped with the stop's `OnStop` and count (0x005B9330) and stays
    /// wanted (silent, held), one within it that is silent is started again from its start by `Start`
    /// ([`Mixer::start`]): its `OnStart`, its track and its count.
    pub(super) fn update_playback_limits(&mut self, listener: Vec3, scratch: &mut LimitScratch) {
        let LimitScratch { group, orders } = scratch;
        for ids in self.limit_groups.values_mut() {
            group.clear();
            group.extend(ids.iter().map(|&id| {
                let e = &self.voices[&id];
                let limit = e.limit.as_ref().expect("a registered instance");
                LimitedVoice {
                    key: id,
                    at: e.spec.spatial.as_ref().map_or(Vec3::ZERO, |s| s.at).core(),
                    max_distance: limit.max_distance,
                    max_playbacks: limit.max_playbacks,
                    playing: !e.limited,
                    valid: true,
                    stopped: e.is_stopping(),
                }
            }));
            let steps = step_playback_limits(group, listener.core());
            for (id, v) in ids.iter_mut().zip(group.iter()) {
                *id = v.key;
            }
            orders.extend(steps.into_iter().map(|order| match order {
                LimitOrder::Stop(i) => (group[i].key, true),
                LimitOrder::Start(i) => (group[i].key, false),
            }));
        }
        for (instance, stop) in orders.drain(..) {
            if !stop {
                self.start(instance); // `Start(0, false)` (0x005BAC80)
                continue;
            }
            if self.voices.get(&instance).is_none_or(|e| e.limited) {
                continue;
            }
            // `Stop(false)` (0x005B9330): `OnStop` and the count, then the content silenced; the instance's +0xC0 cleared
            // again, so it stays wanted for a later pass to start.
            self.on_stop(instance);
            self.count_stop(instance);
            for e in self.voices.values_mut().filter(|e| e.instance == instance) {
                e.limited = true;
                if let State::Live(l) = &mut e.state {
                    l.target = 0.0;
                    l.rate = voice::fade_rate(Some(e.spec.fade_out), 0.0);
                }
            }
        }
    }
}
