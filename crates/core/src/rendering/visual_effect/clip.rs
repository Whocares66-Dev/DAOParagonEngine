//! A visual effect's phase clip as the host plays it, and the events it raises (`VfxManager::DispatchAnimationEvents`
//! 0x0079EB00): event 16 fires the named burst emitters (`DetonateEmitter` 0x0079D850 to
//! `CCObject::OnAnimEventDetonateEmitter` 0x006958A0 and `Object::TriggerEmitterBurst` 0x00549800). A clip's end, event
//! 13, is the phases' ([`super::phases::EffectLife::clip_ended`]).

use crate::animation::clip_set::Sampling;
use crate::animation::controllers::Channel;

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

/// The emit type of a burst emitter, the only kind `TriggerEmitterBurst` arms (the emitter's +0x414 compared with 1 at
/// 0x005498A1 and 0x0054992D).
pub const BURST_EMIT_TYPE: u32 = 1;

/// `GraphicsStructures::Object::TriggerEmitterBurst` (0x00549800): which of the effect's emitters (in order, each given
/// as its emit type and its name) a burst event naming `name` arms (their byte +0x410 set, 0x005498AA, 0x0054994C).
/// Only a burst emitter ([`BURST_EMIT_TYPE`]) is armed. An empty name (0x00549808) arms every one; another name every
/// one whose name equals it with ASCII case ignored (`EqualsNoCase` 0x004C0AA0), each match and not only the first. An
/// emitter armed before stays armed.
pub fn trigger_emitter_burst<'a>(
    emitters: impl IntoIterator<Item = (u32, &'a str)>,
    name: &str,
) -> impl Iterator<Item = usize> {
    let name = name.to_owned();
    emitters
        .into_iter()
        .enumerate()
        .filter(move |(_, (emit_type, own))| {
            *emit_type == BURST_EMIT_TYPE && (name.is_empty() || own.eq_ignore_ascii_case(&name))
        })
        .map(|(at, _)| at)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The positions `trigger_emitter_burst` (0x00549800) arms of the emitters given as (emit type, name).
    fn burst(emitters: &[(u32, &str)], name: &str) -> Vec<usize> {
        trigger_emitter_burst(emitters.iter().copied(), name).collect()
    }

    /// An empty name (0x00549808) arms every burst emitter (+0x414 == 1, 0x005498A1), whatever its name.
    #[test]
    fn trigger_emitter_burst_0x00549800_empty_name_arms_every_burst_emitter() {
        let emitters = [
            (BURST_EMIT_TYPE, "spark"),
            (BURST_EMIT_TYPE, ""),
            (BURST_EMIT_TYPE, "Smoke"),
        ];
        assert_eq!(burst(&emitters, ""), [0, 1, 2]);
    }

    /// An emitter of another emit type is never armed, by an empty name or by its own name (0x005498A8, 0x00549934).
    #[test]
    fn trigger_emitter_burst_0x00549800_never_arms_another_emit_type() {
        let emitters = [(0, "spark"), (BURST_EMIT_TYPE, "spark"), (2, "spark"), (3, "glow")];
        assert_eq!(burst(&emitters, ""), [1]);
        assert_eq!(burst(&emitters, "spark"), [1]);
        assert!(burst(&emitters, "glow").is_empty());
    }

    /// A name arms the burst emitter whose name equals it, case aside (`EqualsNoCase` 0x004C0AA0), and no other.
    #[test]
    fn trigger_emitter_burst_0x00549800_name_arms_its_own_ignoring_case() {
        let emitters = [(BURST_EMIT_TYPE, "Spark"), (BURST_EMIT_TYPE, "smoke")];
        assert_eq!(burst(&emitters, "spark"), [0]);
        assert_eq!(burst(&emitters, "SPARK"), [0]);
        assert_eq!(burst(&emitters, "SmOkE"), [1]);
    }

    /// Every burst emitter of the name is armed, not only the first: the walk goes on to the end (0x00549953). A
    /// non-burst one of the same name before them does not stop it.
    #[test]
    fn trigger_emitter_burst_0x00549800_arms_every_match() {
        let emitters = [
            (0, "spark"),
            (BURST_EMIT_TYPE, "spark"),
            (BURST_EMIT_TYPE, "smoke"),
            (BURST_EMIT_TYPE, "SPARK"),
        ];
        assert_eq!(burst(&emitters, "Spark"), [1, 3]);
    }

    /// A name no burst emitter has arms nothing, even one a non-burst emitter has.
    #[test]
    fn trigger_emitter_burst_0x00549800_unknown_name_arms_nothing() {
        let emitters = [(BURST_EMIT_TYPE, "spark"), (0, "smoke")];
        assert!(burst(&emitters, "flare").is_empty());
        assert!(burst(&emitters, "smoke").is_empty());
    }

    /// The lengths must agree before the characters are compared (0x004C0AC6): a prefix, a longer name or one letter
    /// off is no match.
    #[test]
    fn trigger_emitter_burst_0x00549800_no_prefix_or_near_match() {
        let emitters = [(BURST_EMIT_TYPE, "spark")];
        assert!(burst(&emitters, "spar").is_empty());
        assert!(burst(&emitters, "sparks").is_empty());
        assert!(burst(&emitters, "spork").is_empty());
        assert!(burst(&emitters, "spark ").is_empty());
    }

    /// The byte is only set (0x005498AA, 0x0054994C): the picks ORed onto the emitters' armed bytes leave one already
    /// armed armed, and no emitter is picked that the event does not arm.
    #[test]
    fn trigger_emitter_burst_0x00549800_only_sets_the_armed_byte() {
        let emitters = [(BURST_EMIT_TYPE, "spark"), (BURST_EMIT_TYPE, "smoke"), (0, "glow")];
        let mut armed = [false, true, true];
        for at in trigger_emitter_burst(emitters.iter().copied(), "spark") {
            armed[at] = true;
        }
        assert_eq!(armed, [true, true, true]);
        let mut armed = [true, false, false];
        for at in trigger_emitter_burst(emitters.iter().copied(), "spark") {
            armed[at] = true;
        }
        assert_eq!(armed, [true, false, false]);
    }

    /// An object with no emitters (0x00549821-0x0054982F) arms nothing, with or without a name.
    #[test]
    fn trigger_emitter_burst_0x00549800_no_emitters_arms_nothing() {
        assert!(burst(&[], "").is_empty());
        assert!(burst(&[], "spark").is_empty());
    }
}
