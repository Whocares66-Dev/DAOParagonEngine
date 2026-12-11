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
    instances: Vec<VoiceId>,
    group: Vec<LimitedVoice>,
    orders: Vec<(VoiceId, bool)>,
}

impl Mixer {
    /// `SoundManager::UpdatePlaybackLimits` (0x005BBFF0), once a frame: each event's registered instances, by the path
    /// they were asked by, ordered by distance to the listener
    /// ([`paragon_core::audio::playback_limits::update_playback_limits`]); an instance past the limit is stopped and
    /// stays wanted (silent, held), one within it that is silent is started again from its start. Each stop and start
    /// moves its category's ducking count as the instance's own do (0x005B93D0, 0x005BAE7E).
    pub(super) fn update_playback_limits(&mut self, listener: Vec3, scratch: &mut LimitScratch) {
        let LimitScratch {
            instances,
            group,
            orders,
        } = scratch;
        instances.clear();
        instances.extend(self.voices.iter().filter_map(|(&id, e)| e.limit.as_ref().map(|_| id)));
        let path = |id: VoiceId| self.voices[&id].limit.as_ref().unwrap().path.as_str();
        // The limit pass reads the last positive max-playbacks value and breaks distance ties from this order.
        instances.sort_unstable_by(|&a, &b| path(a).cmp(path(b)).then_with(|| a.cmp(&b)));
        for ids in instances.chunk_by(|&a, &b| path(a) == path(b)) {
            group.clear();
            group.extend(ids.iter().map(|&id| {
                let e = &self.voices[&id];
                let limit = e.limit.as_ref().unwrap();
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
            orders.extend(
                step_playback_limits(group, listener.core())
                    .into_iter()
                    .map(|order| match order {
                        LimitOrder::Stop(i) => (group[i].key, true),
                        LimitOrder::Start(i) => (group[i].key, false),
                    }),
            );
        }
        for (instance, stop) in orders.drain(..) {
            if stop {
                if self.voices.get(&instance).is_none_or(|e| e.limited) {
                    continue;
                }
                self.count_stop(instance);
            } else {
                self.count_start(instance);
            }
            for e in self.voices.values_mut().filter(|e| e.instance == instance) {
                e.limited = stop;
                if let State::Live(l) = &mut e.state {
                    if stop {
                        l.target = 0.0;
                        l.rate = voice::fade_rate(Some(e.spec.fade_out), 0.0);
                    } else {
                        l.restart(&e.spec);
                    }
                }
            }
        }
    }
}
