//! A visual effect's phase clip as the host plays it, and the events it raises (`VfxManager::DispatchAnimationEvents`
//! 0x0079EB00): event 16 fires the named burst emitters (`DetonateEmitter` 0x0079D850 to
//! `CCObject::OnAnimEventDetonateEmitter` 0x006958A0 and `Object::TriggerEmitterBurst` 0x00549800). A clip's end, event
//! 13, is the phases' ([`paragon_rendering::visual_effect::phases::EffectLife::clip_ended`]).

use crate::animation::clip_set::Sampling;
use crate::animation::controllers::Channel;

pub use paragon_rendering::visual_effect::clip::{BURST_EMIT_TYPE, trigger_emitter_burst};

/// The steps a clip's keys quantise its length to: a key's time is a 16-bit share of the length.
const KEY_TIME_STEPS: f32 = 65535.0;

/// A phase's clip: its length, the channels bound to what they drive, its events' emitters.
#[derive(Clone, Debug, PartialEq)]
pub struct PhaseClip {
    pub length: f32,
    /// As the file gives it: `GetStopMode` (0x007E9AD0) and FitDurationToVisual (0x0079FA70) count a clip of no length
    /// as none.
    pub seconds: f32,
    pub channels: Vec<Channel>,
    /// Event 16's bursts: when, and the emitter name the event's text gives (empty: every burst emitter), matched as it
    /// fires ([`trigger_emitter_burst`]).
    pub events: Vec<(f32, String)>,
    /// The list its flags put it in (`Sampling::of`, 0x008149D0): the normal tree, the override list or the additive
    /// one.
    pub sampling: Sampling,
}

impl PhaseClip {
    /// Time quantised to a 16-bit share of the clip's length, as its keys are.
    pub fn quantised(&self, time: f32) -> f32 {
        (time / self.length * KEY_TIME_STEPS).floor() / KEY_TIME_STEPS * self.length
    }

    /// Its value for what a channel drives, where it keys that.
    pub fn value(&self, item: usize, parameter: u32, time: f32) -> Option<[f32; 4]> {
        self.channels
            .iter()
            .find(|c| c.item == item && c.parameter == parameter)
            .map(|c| c.sample(time))
    }
}
