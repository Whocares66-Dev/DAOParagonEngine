//! A visual effect's phases and its clips' values (`CCVisualEffect`): which phase a tree goes to, how long an effect's
//! visual makes it last, and what a phase's clip gives a channel at a time. The effect's nodes, emitters and drawing are
//! the app's (render/vfx).

use crate::emitter::tag;
use crate::math::Quat;

/// The cast's phase, in the machine's order (the animation table at 0x00B23D94: vfxcast, vfximpact, vfxduration,
/// vfxcessation).
pub const CAST: usize = 0;
/// The impact's phase.
pub const IMPACT: usize = 1;
/// The duration's phase.
pub const DURATION: usize = 2;
/// The cessation's phase.
pub const CESSATION: usize = 3;
/// Past the last phase: the effect is done.
pub const DONE: usize = 4;

/// The first phase from `from` the tree has (`CCVisualEffect::AdvancePhase` 0x007EAC30 advances past the ones it lacks);
/// a stopping effect skips to its cessation. An effect whose tree has no phase at all keeps a clipless duration while it
/// lasts (its emitters at their blueprint's values). `has` says which of the four phases the tree has a clip for.
pub fn next_phase(has: [bool; DONE], from: usize, stopping: bool) -> usize {
    if has.iter().all(|h| !h) {
        return if stopping { DONE } else { DURATION };
    }
    let from = if stopping { from.max(CESSATION) } else { from };
    (from..DONE).find(|&p| has[p]).unwrap_or(DONE)
}

/// `CCVisualEffect::AdvancePhase` (0x007EAC30) asked from outside the update: an unstarted effect (`held`, the exe's
/// phase 0) starts at the first phase its tree has, the cast among them (`SetPhase(1)` at 0x007EAC40, then 2, 3, 4); a
/// started one goes on to the first later phase it has. The phase it goes to, and whether the duration's clip, left for
/// the cessation, fades out (`FadeOutPhaseAnimation` 0x007EACFD) where the cast's and the impact's stop outright
/// (`StopPhaseAnimation` 0x007EAC68, 0x007EACA0, 0x007EACE5, 0x007EACF1).
pub fn advance_phase(has: [bool; DONE], phase: usize, held: bool) -> (usize, bool) {
    let in_duration = !held && phase == DURATION;
    let from = if held { CAST } else { phase + 1 };
    let next = next_phase(has, from, false);
    (next, in_duration && next == CESSATION && has[DURATION])
}

/// `GetStopMode` (0x007E9AD0) answering 1: a tree with an impact and no duration, a clip of no length counting as none.
/// `seconds` is each phase's clip's length as its file gives it, 0 for a phase the tree lacks.
pub fn impact_only(seconds: [f32; DONE]) -> bool {
    seconds[DURATION] <= 0.0 && seconds[IMPACT] > 0.0
}

/// An effect's duration type for one that ends at once (`DurationType` 1).
const INSTANT: i32 = 1;

/// What FitDurationToVisual (0x0079FA70, once the effect has started; AgeEffect 0x007A0B10) makes of an effect's duration
/// for its visual, for a visual effect (type 4) without its flag 5 (0x0079F380): instant with a duration clip, or
/// lasting with an impact only, it becomes temporary, for the impact and duration clips; temporary, it ends the
/// cessation's length early, an impact-only one no later than its clips. None: unchanged.
pub fn fitted_duration(seconds: [f32; DONE], duration_type: i32, duration: f32) -> Option<(i32, f32)> {
    let only = impact_only(seconds);
    match duration_type {
        INSTANT if only => return None,
        INSTANT | crate::DURATION_TEMPORARY => {}
        _ if !only => return None,
        _ => {}
    }
    let length = |phase: usize| seconds[phase].max(0.0);
    let clips = length(IMPACT) + length(DURATION);
    if duration_type != crate::DURATION_TEMPORARY {
        return Some((crate::DURATION_TEMPORARY, clips));
    }
    let lasting = if only { duration.min(clips) } else { duration };
    Some((crate::DURATION_TEMPORARY, (lasting - length(CESSATION)).max(0.0)))
}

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
    /// fires ([`crate::scene_object::trigger_emitter_burst`]).
    pub events: Vec<(f32, String)>,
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

/// One channel of a clip: the item and the export it drives, and its keys in time's order.
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub item: usize,
    pub parameter: u32,
    pub keys: Vec<(f32, [f32; 4])>,
}

/// The least span between two keys a time is shared over.
const LEAST_KEY_SPAN: f32 = 1e-6;

impl Channel {
    /// The value at a time: linear between the keys, flat past the ends; a rotation's by `Quaternion::Slerp`
    /// (0x004CBC10), which blends them as rotations.
    pub fn sample(&self, t: f32) -> [f32; 4] {
        let keys = &self.keys;
        let Some(first) = keys.first() else { return [0.0; 4] };
        if t <= first.0 || keys.len() == 1 {
            return first.1;
        }
        let at = keys.partition_point(|k| k.0 <= t);
        if at >= keys.len() {
            return keys[keys.len() - 1].1;
        }
        let (a, b) = (keys[at - 1], keys[at]);
        let s = ((t - a.0) / (b.0 - a.0).max(LEAST_KEY_SPAN)).clamp(0.0, 1.0);
        if matches!(self.parameter, tag::ROTATION | tag::GOB_ROTATION) {
            return Quat::from_array(a.1).slerp(Quat::from_array(b.1), s).to_array();
        }
        std::array::from_fn(|i| a.1[i] + (b.1[i] - a.1[i]) * s)
    }
}

/// One step of the tree's weighted mean of a channel (0x00810E30: (acc W + v w) / (W + w); a rotation's by the running
/// slerp, 0x00811130, `Quaternion::Slerp` 0x004CBC10).
pub fn blend_value(parameter: u32, acc: [f32; 4], v: [f32; 4], total: f32, w: f32) -> [f32; 4] {
    let s = w / (total + w);
    if matches!(parameter, tag::ROTATION | tag::GOB_ROTATION) {
        return Quat::from_array(acc).slerp(Quat::from_array(v), s).to_array();
    }
    std::array::from_fn(|i| acc[i] + (v[i] - acc[i]) * s)
}

/// A colour byte's greatest value, which a tint's channels are shares of.
const BYTE_MOST: f32 = 255.0;

/// vfx_base's Tint as the row loader takes it (0x007E9EF2, 0x007EA5D5): `wcstoul(s, 0, 0)`, so decimal, `0x` hex or `0`
/// octal, read as 0xAARRGGBB and made (R, G, B, A) / 255; none for 0.
pub fn tint_of(text: &str) -> Option<[f32; 4]> {
    let s = text.trim();
    let value = if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok()?
    } else if s.len() > 1 && s.starts_with('0') {
        u32::from_str_radix(&s[1..], 8).ok()?
    } else {
        s.parse::<u32>().ok()?
    };
    (value != 0).then(|| {
        let [a, r, g, b] = value.to_be_bytes();
        [r, g, b, a].map(|channel| f32::from(channel) / BYTE_MOST)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_tint() {
        // Heal (90091) 4283203583 = 0xFF4C7FFF, light blue; War Cry 0xFFCC0000; none.
        let heal = tint_of("4283203583").unwrap();
        assert_eq!(heal.map(|c| (c * 255.0).round()), [76.0, 127.0, 255.0, 255.0]);
        assert_eq!(tint_of("0xFFCC0000").unwrap(), [0.8, 0.0, 0.0, 1.0]);
        assert_eq!(tint_of("0"), None);
        assert_eq!(tint_of(""), None);
    }

    /// The tree's weighted mean: a lone clip is itself whatever its weight; the fade moves between two.
    #[test]
    fn channels_blend_by_weight() {
        let v = blend_value(tag::BIRTH_RATE, [10.0, 0.0, 0.0, 0.0], [0.0; 4], 0.75, 0.25);
        assert!((v[0] - 7.5).abs() < 1e-5);
    }

    /// A rotation's channel is blended as a rotation (`Quaternion::Slerp` 0x004CBC10): halfway from no turn to a quarter
    /// turn about z is an eighth turn about z, a unit quaternion, where the plain mean of the four numbers is not one.
    #[test]
    fn a_rotations_channel_is_slerped() {
        /// How near the exe's slerp, made of its own sine and arc tangent (0x004CB3E0, 0x004CB930), is held to the turn.
        const NEAR: f32 = 1e-2;
        let none = [0.0, 0.0, 0.0, 1.0];
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2).to_array();
        let channel = Channel {
            item: 0,
            parameter: tag::ROTATION,
            keys: vec![(0.0, none), (1.0, quarter)],
        };
        let half = channel.sample(0.5);
        let eighth = Quat::from_rotation_z(std::f32::consts::FRAC_PI_4).to_array();
        for i in 0..4 {
            assert!((half[i] - eighth[i]).abs() < NEAR, "{half:?} against {eighth:?}");
        }
        let blended = blend_value(tag::GOB_ROTATION, none, quarter, 1.0, 1.0);
        for i in 0..4 {
            assert!((blended[i] - eighth[i]).abs() < NEAR, "{blended:?}");
        }
    }

    /// A channel is flat before its first key and after its last, and linear between two.
    #[test]
    fn a_channel_is_linear_between_its_keys_and_flat_past_them() {
        let channel = Channel {
            item: 0,
            parameter: tag::BIRTH_RATE,
            keys: vec![(1.0, [2.0, 0.0, 0.0, 0.0]), (3.0, [6.0, 0.0, 0.0, 0.0])],
        };
        assert_eq!(channel.sample(0.0)[0], 2.0);
        assert_eq!(channel.sample(2.0)[0], 4.0);
        assert_eq!(channel.sample(9.0)[0], 6.0);
    }

    /// `AdvancePhase` (0x007EAC30): the phases a tree lacks are passed over; a stopping effect goes to its cessation or is
    /// done; a tree with no phase at all keeps a clipless duration until it stops.
    #[test]
    fn the_next_phase_is_the_first_the_tree_has() {
        let impact_and_cessation = [false, true, false, true];
        assert_eq!(next_phase(impact_and_cessation, CAST, false), IMPACT);
        assert_eq!(next_phase(impact_and_cessation, DURATION, false), CESSATION);
        assert_eq!(next_phase(impact_and_cessation, CAST, true), CESSATION);
        assert_eq!(next_phase([true, true, true, false], IMPACT, true), DONE);
        assert_eq!(next_phase([false; 4], CAST, false), DURATION);
        assert_eq!(next_phase([false; 4], CAST, true), DONE);
    }

    /// `AdvancePhase` (0x007EAC30) from outside the update: a held effect starts at its first phase, the cast among them;
    /// a started one goes on; only the duration's clip, left for the cessation, fades out (0x007EACFD).
    #[test]
    fn advancing_starts_a_held_effect_and_fades_only_the_durations_clip() {
        let all = [true; 4];
        assert_eq!(
            advance_phase(all, DURATION, true),
            (CAST, false),
            "held: its phase plays no part"
        );
        assert_eq!(advance_phase(all, CAST, false), (IMPACT, false));
        assert_eq!(advance_phase(all, DURATION, false), (CESSATION, true));
        assert_eq!(advance_phase([true, true, true, false], DURATION, false), (DONE, false));
        assert_eq!(advance_phase(all, IMPACT, false), (DURATION, false));
    }

    /// `GetStopMode` (0x007E9AD0) and FitDurationToVisual (0x0079FA70): an instant effect with a duration clip lasts its
    /// impact and duration clips; an impact-only instant one is left; a temporary one ends its cessation's length early.
    #[test]
    fn a_visuals_clips_fit_the_effects_duration() {
        let with_duration = [0.0, 1.0, 2.0, 0.5];
        let impact_alone = [0.0, 1.0, 0.0, 0.0];
        assert!(!impact_only(with_duration) && impact_only(impact_alone));
        assert_eq!(
            fitted_duration(with_duration, INSTANT, 0.0),
            Some((crate::DURATION_TEMPORARY, 3.0))
        );
        assert_eq!(fitted_duration(impact_alone, INSTANT, 0.0), None);
        assert_eq!(
            fitted_duration(with_duration, crate::DURATION_TEMPORARY, 10.0),
            Some((crate::DURATION_TEMPORARY, 9.5))
        );
        assert_eq!(
            fitted_duration(impact_alone, crate::DURATION_TEMPORARY, 10.0),
            Some((crate::DURATION_TEMPORARY, 1.0)),
            "an impact-only one no later than its clips"
        );
        const PERMANENT: i32 = 3;
        assert_eq!(fitted_duration(with_duration, PERMANENT, 0.0), None);
        assert_eq!(
            fitted_duration(impact_alone, PERMANENT, 0.0),
            Some((crate::DURATION_TEMPORARY, 1.0))
        );
    }
}
