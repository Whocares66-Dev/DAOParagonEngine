//! What an FMOD event plays, as read from the projects (DAOLib dev/AUDIO.md, section 2, and dev/PARAGON_AUDIO.md, "The
//! answers"): which of a layer's instances its parameter's value takes, how an instance repeats, which entry of a
//! definition is played next, and the orders an event's parameters carry. FMOD's own code is closed: these are the
//! host's rules for the files' fields, over plain values the host reads from a project.

/// FMOD_MODE's 3-D bit (`FMOD_3D`): the event is heard from a place, else as it is.
pub const MODE_3D: u32 = 0x10;

/// FMOD_MODE's head-relative bit (`FMOD_3D_HEADRELATIVE`, the instance's +0x1C; `GetEventProperties` 0x005BE8E0 tests
/// property 19 for 0x40000): the position is an offset from the listener.
pub const MODE_HEAD_RELATIVE: u32 = 0x0004_0000;

/// FMOD_MODE's linear rolloff bit (`FMOD_3D_LINEARROLLOFF`, `fmodex.dll` `0x1000b9b1..0x1000ba0d`): linear
/// attenuation from 1.0 at `min_distance` to 0.0 at `max_distance`.
pub const MODE_LINEAR_ROLLOFF: u32 = 0x0020_0000;

/// FMOD_MODE's custom rolloff bit (`FMOD_3D_CUSTOMROLLOFF`): the event rolls off along its own curve out to its
/// farthest distance; any other kind (log, linear) by the usual law from the nearest, which fades but does not end
/// (DAOLib dev/AUDIO.md, "VO is 3-D at its speaker").
pub const MODE_CUSTOM_ROLLOFF: u32 = 0x0400_0000;

/// The slack a parameter's value is given at the ends of an instance's range.
const RANGE_SLACK: f32 = 1e-4;

/// The least range a parameter is taken to have when a value's place along it is asked.
const LEAST_RANGE: f32 = 1e-6;

/// The least distance along x two of an envelope's points are taken to be apart when a value between them is asked.
const LEAST_SPAN: f32 = 1e-9;

/// The play mode of a sound definition whose entry the game chooses ("programmer selected"): the VO projects'
/// templates' definitions, their property set 0 (DAOLib dev/AUDIO.md, "VO as the engine plays it"; the value read from
/// the files, its meaning from the select-index callback 0x005BF000 the template's content registers).
pub const PROGRAMMER_SELECTED: u32 = 5;

/// How often a random entry is drawn again where the play mode forbids the last one, before the first is taken.
const PICK_TRIES: usize = 8;

/// How a part repeats once started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Once,
    /// The wave again from its start, without a gap.
    Loop,
    /// A wave again at random between the two times (ms) after the last began.
    Spawn {
        min_ms: u32,
        max_ms: u32,
    },
}

impl Repeat {
    /// How an instance repeats (lib-agent, read in fmod_event.dll and BioWare's FMOD notes): a simple event plays once;
    /// the instance's loop mode (`mode`) is 0 for a loop cut off at its stop, 2 for a loop that plays to its end at its
    /// stop (not told apart here), and 1 for a one-shot, the only mode that spawns: its `loop_mode` of 1 chains the
    /// next spawn without a gap (the main music's seamless loop), else it starts the definition's waves again at random
    /// between the definition's spawn times whenever the most is above 1 (a one-shot spawning between 1 and 1 ms plays
    /// once in the game: jowan_mage, mage_end, beraht).
    pub fn of(simple: bool, mode: u32, loop_mode: u32, spawn_min: u32, spawn_max: u32) -> Self {
        if simple {
            return Self::Once;
        }
        if mode != 1 || loop_mode == 1 {
            return Self::Loop;
        }
        if spawn_max > 1 {
            return Self::Spawn {
                min_ms: spawn_min,
                max_ms: spawn_max,
            };
        }
        Self::Once
    }

    /// The wait before a spawning part's next wave, seconds: at random (`rand` in [0, 1)) between its two times.
    pub fn spawn_wait(min_ms: u32, max_ms: u32, rand: f32) -> f32 {
        (min_ms as f32 + rand * max_ms.saturating_sub(min_ms) as f32) / 1000.0
    }
}

/// The entry of a sound definition to play, its index among `weights` (each entry's weight, 0 counted as 1): by the
/// play mode (0 sequential, 1 random, 2 random no repeat, 3 sequential no repeat) the next after `last`, or one drawn
/// by weight (`rand` in [0, 1)), not `last` where the mode says so and there is a choice. A [`PROGRAMMER_SELECTED`]
/// definition plays the entry the event's content chose, `selected` (a template's line, `SetSoundDefIndex` 0x005BEFA0,
/// handed to FMOD by the callback 0x005BF000 for every such definition of the event), none where it has no such entry
/// (no list of the game's is longer than its definition: DAOLib's census over the 1,378 VO projects); with no line
/// chosen it is drawn as mode 1. None for no entries.
pub fn pick_entry(
    play_mode: u32,
    weights: &[u32],
    last: Option<usize>,
    selected: Option<usize>,
    mut rand: impl FnMut() -> f32,
) -> Option<usize> {
    let n = weights.len();
    if n == 0 {
        return None;
    }
    if play_mode == PROGRAMMER_SELECTED
        && let Some(i) = selected
    {
        return (i < n).then_some(i);
    }
    let avoid = matches!(play_mode, 2 | 3) && n > 1;
    if matches!(play_mode, 0 | 3) {
        return Some(last.map_or(0, |l| (l + 1) % n));
    }
    let total: u32 = weights.iter().map(|w| (*w).max(1)).sum();
    for _ in 0..PICK_TRIES {
        let mut at = (rand() * total as f32) as u32;
        let mut chosen = n - 1;
        for (i, w) in weights.iter().enumerate() {
            let w = (*w).max(1);
            if at < w {
                chosen = i;
                break;
            }
            at -= w;
        }
        if !(avoid && Some(chosen) == last) {
            return Some(chosen);
        }
    }
    Some(0)
}

/// Whether a layer's instance plays at its parameter's `value`: the instance lies from `start` to `start + length`,
/// fractions of the parameter's range (`min` to `max`), and takes a value within it.
pub fn instance_plays(min: f32, max: f32, start: f32, length: f32, value: f32) -> bool {
    let (lo, hi) = (min + start * (max - min), min + (start + length) * (max - min));
    value >= lo - RANGE_SLACK && value <= hi + RANGE_SLACK
}

/// Where a parameter's `value` lies along its range, as a layer's own volume envelope is asked.
pub fn parameter_fraction(min: f32, max: f32, value: f32) -> f32 {
    (value - min) / (max - min).max(LEAST_RANGE)
}

/// The value of an envelope's curve at `x`, with points given as `(x, y)` in x order (linear segments).
pub fn envelope_at(points: impl IntoIterator<Item = (f32, f32)>, x: f32) -> f32 {
    envelope_curve_at(points.into_iter().map(|(px, py)| (px, py, 0x2)), x)
}

/// Evaluates an FMOD Designer envelope at `x`, with points given as `(x, y, curve)` in x order, matching
/// `fmod_event.dll` `EventEnvelopeDef::getValue` (`0x10009770..0x10009a50`):
/// - `curve & 0x1` (`FLATENDED` cubic Bezier `0x1000ce60` with horizontal tangents): `y0 + (y1 - y0) * (3t^2 - 2t^3)`
/// - `curve & 0x2` (`LINEAR` `0x100098c0`): `y0 + (y1 - y0) * t`
/// - `curve & 0x4` (`LOG` / exponential `0x100098eb..0x100099ba`): `lo + |dy| * (1025^u - 1) / 1024`
/// - `curve & 0x8` (`POW` inverted cubic `0x100099bf..0x10009a3a`): `lo + |dy| * (0.5 - 4 * (u - 0.5)^3)`
pub fn envelope_curve_at(points: impl IntoIterator<Item = (f32, f32, u32)>, x: f32) -> f32 {
    let mut points = points.into_iter();
    let Some(mut before) = points.next() else { return 1.0 };
    if x <= before.0 {
        return before.1;
    }
    for after in points {
        if x <= after.0 {
            let span = (after.0 - before.0).max(LEAST_SPAN);
            let t = ((x - before.0) / span).clamp(0.0, 1.0);
            let (y0, y1, flags) = (before.1, after.1, after.2);
            if flags & 0x1 != 0 {
                let s = t * t * (3.0 - 2.0 * t);
                return y0 + (y1 - y0) * s;
            }
            if flags & 0x2 != 0 {
                return y0 + (y1 - y0) * t;
            }
            if flags & 0x4 != 0 {
                let (lo, dy, u) = if y0 <= y1 {
                    (y0, y1 - y0, t)
                } else {
                    (y1, y0 - y1, 1.0 - t)
                };
                return lo + dy * ((1025.0f64.powf(f64::from(u)) - 1.0) / 1024.0) as f32;
            }
            if flags & 0x8 != 0 {
                let (lo, dy, u) = if y0 <= y1 {
                    (y0, y1 - y0, 1.0 - t)
                } else {
                    (y1, y0 - y1, t)
                };
                let d = u - 0.5;
                return lo + dy * (0.5 - 4.0 * d * d * d);
            }
            return y0 + (y1 - y0) * t;
        }
        before = after;
    }
    before.1
}

/// The least fade-out of any event, ms: `CContent_FMOD::LoadEvent` (0x005C3390) sets a fade-out (event property 0x25)
/// under 0x22 to it (the `MOV EAX, 0x22` at 0x005C3466; `sound_settings` row 5's "force minimum fadeout", hard-coded).
pub const MIN_FADE_OUT_MS: u32 = 34;

/// One raw FMOD pitch unit (`FMOD_EVENT_PITCHUNITS_RAW`) equals four octaves (`speed = 2^(4 * raw)`), verified in
/// GOG `fmod_event.dll` (`0x1000f850`, `0x10011b99`, `0x1002eb21`).
pub const OCTAVES_PER_PITCH_UNIT: f32 = 4.0;

/// Per-instance FEV event volume randomization (`fmod_event.dll` `0x10011b08..0x10011b58`): uniform linear factor in
/// `[1 - randomization, 1]`, returning `1.0` without drawing from `rand` when inactive.
pub fn event_volume_randomization(randomization: f32, mut rand: impl FnMut() -> f32) -> f32 {
    if !randomization.is_finite() || randomization <= 0.0 {
        return 1.0;
    }
    ((1.0 - randomization) + rand() * randomization).clamp(0.0, 1.0)
}

/// Per-instance FEV event pitch randomization in octaves (`fmod_event.dll` `0x1000f790`, `0x10011b88..0x10011bad`):
/// bipolar offset in `[-randomization, +randomization]` raw pitch units (`* OCTAVES_PER_PITCH_UNIT` octaves),
/// returning `0.0` without drawing from `rand` when inactive.
pub fn event_pitch_randomization_octaves(randomization: f32, mut rand: impl FnMut() -> f32) -> f32 {
    if !randomization.is_finite() || randomization == 0.0 {
        return 0.0;
    }
    (2.0 * rand() - 1.0) * randomization * OCTAVES_PER_PITCH_UNIT
}

/// Per-instance FEV 3D position randomization offset in metres (`fmod_event.dll` `0x1000f6b0..0x1000f78e`):
/// axis-aligned cube offset in `[-radius, +radius]` along each axis, returning `[0.0; 3]` without drawing from
/// `rand` when `0`.
pub fn event_position_randomization(radius: u32, mut rand: impl FnMut() -> f32) -> [f32; 3] {
    if radius == 0 {
        return [0.0; 3];
    }
    let r = radius as f32;
    [
        (1.0 - 2.0 * rand()) * r,
        (1.0 - 2.0 * rand()) * r,
        (1.0 - 2.0 * rand()) * r,
    ]
}

/// Per-spawn sound-definition template volume randomization (`fmod_event.dll` `0x1002e9f0..0x1002eac4`): mode `1`
/// draws uniformly in `[randomization, 1.0]`, returning `1.0` without drawing from `rand` when inactive.
pub fn template_volume_randomization(mode: u32, randomization: f32, mut rand: impl FnMut() -> f32) -> f32 {
    if mode != 1 || !randomization.is_finite() || randomization == 1.0 {
        return 1.0;
    }
    let min = randomization.clamp(0.0, 1.0);
    min + rand() * (1.0 - min)
}

/// Per-spawn sound-definition template pitch randomization in octaves (`fmod_event.dll` `0x1002eb00..0x1002eb8b`):
/// mode `1` draws bipolar in `[-randomization, +randomization]` raw pitch units (`* OCTAVES_PER_PITCH_UNIT` octaves),
/// returning `0.0` without drawing from `rand` when inactive.
pub fn template_pitch_randomization_octaves(mode: u32, randomization: f32, mut rand: impl FnMut() -> f32) -> f32 {
    if mode != 1 || !randomization.is_finite() || randomization == 0.0 {
        return 0.0;
    }
    (2.0 * rand() - 1.0) * randomization * OCTAVES_PER_PITCH_UNIT
}

/// Per-spawn sound-definition template 3D position randomization offset in metres (`fmod_event.dll`
/// `0x1002ecc0..0x1002ed68`): axis-aligned cube offset in `[-radius, +radius]` along each axis, returning `[0.0; 3]`
/// without drawing from `rand` when inactive.
pub fn template_position_randomization(radius: f32, mut rand: impl FnMut() -> f32) -> [f32; 3] {
    if !radius.is_finite() || radius <= 0.0 {
        return [0.0; 3];
    }
    [
        (1.0 - 2.0 * rand()) * radius,
        (1.0 - 2.0 * rand()) * radius,
        (1.0 - 2.0 * rand()) * radius,
    ]
}

/// How an event's fade-out is loaded, ms: never under [`MIN_FADE_OUT_MS`] (`LoadEvent` 0x005C3390).
pub fn load_event_fade_out_ms(fade_out_ms: u32) -> u32 {
    fade_out_ms.max(MIN_FADE_OUT_MS)
}

/// [`load_event_fade_out_ms`] in the seconds the host's mixer fades by.
pub fn fade_out_seconds(fade_out_ms: u32) -> f32 {
    load_event_fade_out_ms(fade_out_ms) as f32 / 1000.0
}

/// A `#music:` order of an event's parameters (DAOLib dev/AUDIO.md, "Music" section 6; `ParseEventParameters`
/// 0x005B9750 parses them as the instance is made, 0x005BAC80 gives the track to the controller's PlayTrack,
/// 0x005B70C0, as it starts).
#[derive(Clone, Debug, PartialEq)]
pub struct MusicOrder {
    pub track: String,
    /// The track hands back to `main` when it ends (the instance's +0xB4).
    pub return_to_main: bool,
    /// The delay before the switch, seconds (+0xB8).
    pub delay: f32,
}

/// The order a parameter's name carries, none for a name that is no `#music:` order, as `ParseEventParameters`
/// (0x005B9750) reads `#music:<track>[,<n>[,<ms>]]` onto the instance; `delay` is the instance's delay (+0xB8) before
/// it.
///
/// The first comma's place in the order's rest ([`crate::mixer::order_rest`]) is found before the rest's spaces
/// are removed (0x005B9D90, then `ReplaceAll` at 0x005B9DDA), and the track (+0x98) is as many characters of the
/// spaceless rest (`Left` at 0x005B9E14; all of it where there is no comma, `Left` 0x004C30F0 clamping -1 to the
/// length), so a space before the comma keeps as many characters past it. The hand-back to `main` (+0xB4) is cleared
/// (0x005B9E51) and, past the first comma of the spaceless rest, set where the number there (`ForScript_StringToInt`
/// 0x004C0950, [`paragon_math::parse::wcstol`]) is 1 or more (`JLE` at 0x005B9EBD) and the track is neither
/// `combat` nor `main` (`FUN_004c0e50`, a case-sensitive not-equal, at 0x005B9EE1 and 0x005B9F15). Past the next comma
/// the number there (`ForScript_StringToFloat`, [`paragon_math::parse::wcstod_f32`]) times 0.001 (0x00AE7118) is
/// the delay in seconds; with no comma there the delay is left as it was (0x005B9F87).
pub fn parse_music_order(name: &str, delay: f32) -> Option<MusicOrder> {
    let rest = crate::mixer::order_rest(name, crate::mixer::MUSIC_PREFIX)?;
    let cut = rest.chars().position(|c| c == ',');
    let spaceless = crate::mixer::without_spaces(rest);
    let track: String = match cut {
        Some(n) => spaceless.chars().take(n).collect(),
        None => spaceless.clone(),
    };
    let mut field = spaceless.as_str();
    let mut return_to_main = false;
    if let Some(i) = field.find(',') {
        field = &field[i + 1..];
        return_to_main = paragon_math::parse::wcstol(field) >= 1
            && track != crate::music_theme::COMBAT
            && track != crate::music_theme::MAIN;
    }
    let delay = field.find(',').map_or(delay, |i| {
        paragon_math::parse::wcstod_f32(&field[i + 1..]) * crate::ducking::MS_TO_SECONDS
    });
    Some(MusicOrder {
        track,
        return_to_main,
        delay,
    })
}

/// The music order an event's instance holds once `ParseEventParameters` (0x005B9750) has read all its parameter names:
/// each `#music:` order writes the instance's one track, hand-back and delay over the last ([`parse_music_order`]), so
/// the last order stands, with an earlier order's delay where it gives none. The instance's delay is 0 before any (the
/// constructor's `FLDZ` stored at 0x005BA2C2, `SoundEventInstance::SoundEventInstance` 0x005BA240).
pub fn music_order<'a>(parameters: impl Iterator<Item = &'a str>) -> Option<MusicOrder> {
    parameters.fold(None, |held: Option<MusicOrder>, name| {
        let delay = held.as_ref().map_or(0.0, |o| o.delay);
        parse_music_order(name, delay).or(held)
    })
}

/// What `SoundEventInstance::Start` (0x005BAC80) hands the music controller's `PlayTrack` (0x005B70C0) as an instance
/// starts, whoever starts it: the instance's music order ([`music_order`]) where its track is not empty (the track's
/// length, +0xAC, tested at 0x005BACD7), right after `OnStart` (0x005BACD2) and before the event itself is started, so
/// an event that then fails to start has handed its track all the same.
pub fn start_track<'a>(parameters: impl Iterator<Item = &'a str>) -> Option<MusicOrder> {
    music_order(parameters).filter(|o| !o.track.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_simple_event_plays_once_a_loop_mode_loops_and_only_a_one_shot_spawns() {
        assert_eq!(Repeat::of(true, 0, 0, 0, 5000), Repeat::Once);
        assert_eq!(Repeat::of(false, 0, 0, 0, 5000), Repeat::Loop);
        assert_eq!(Repeat::of(false, 2, 0, 0, 5000), Repeat::Loop);
        assert_eq!(Repeat::of(false, 1, 1, 0, 5000), Repeat::Loop, "a chained one-shot");
        assert_eq!(
            Repeat::of(false, 1, 0, 2000, 5000),
            Repeat::Spawn {
                min_ms: 2000,
                max_ms: 5000
            }
        );
        assert_eq!(
            Repeat::of(false, 1, 0, 1, 1),
            Repeat::Once,
            "between 1 and 1 ms plays once"
        );
        assert_eq!(Repeat::spawn_wait(2000, 5000, 0.5), 3.5);
        assert_eq!(
            Repeat::spawn_wait(5000, 2000, 0.5),
            5.0,
            "a most below the least adds nothing"
        );
    }

    #[test]
    fn a_sequential_definition_takes_the_next_entry_and_wraps() {
        let never = || -> f32 { panic!("a sequential mode draws nothing") };
        assert_eq!(pick_entry(0, &[1, 1, 1], None, None, never), Some(0));
        assert_eq!(pick_entry(0, &[1, 1, 1], Some(2), None, never), Some(0));
        assert_eq!(pick_entry(3, &[1, 1, 1], Some(0), None, never), Some(1));
        assert_eq!(pick_entry(0, &[], None, None, never), None);
    }

    #[test]
    fn a_random_definition_draws_by_weight_and_not_the_last_where_it_may_not_repeat() {
        // Weights 1 and 3 (a 0 counts as 1): a draw under a quarter is the first.
        assert_eq!(pick_entry(1, &[0, 3], None, None, || 0.2), Some(0));
        assert_eq!(pick_entry(1, &[0, 3], None, None, || 0.3), Some(1));
        assert_eq!(
            pick_entry(1, &[1, 3], Some(1), None, || 0.9),
            Some(1),
            "random may repeat"
        );
        // No repeat: the draws that give the last are thrown away.
        let mut draws = [0.9, 0.9, 0.1].into_iter();
        assert_eq!(pick_entry(2, &[1, 3], Some(1), None, || draws.next().unwrap()), Some(0));
        assert_eq!(
            pick_entry(2, &[1, 3], Some(1), None, || 0.9),
            Some(0),
            "after eight tries, the first"
        );
        assert_eq!(
            pick_entry(2, &[5], Some(0), None, || 0.5),
            Some(0),
            "one entry is no choice"
        );
    }

    // SetSoundDefIndex 0x005BEFA0 and the select-index callback 0x005BF000: a programmer-selected definition plays the
    // entry of the line's place in its template's list, whatever was played last, and draws nothing; an entry it lacks,
    // none.
    #[test]
    fn a_programmer_selected_definition_plays_the_lines_own_entry() {
        let never = || -> f32 { panic!("a chosen entry draws nothing") };
        assert_eq!(pick_entry(5, &[100; 4], Some(2), Some(2), never), Some(2));
        assert_eq!(pick_entry(5, &[100; 4], None, Some(0), never), Some(0));
        assert_eq!(pick_entry(5, &[100; 4], None, Some(4), never), None);
        assert_eq!(pick_entry(5, &[1, 3], None, None, || 0.3), Some(1));
        assert_eq!(
            pick_entry(3, &[1, 1, 1], Some(0), Some(0), never),
            Some(1),
            "only that mode reads the choice"
        );
    }

    #[test]
    fn an_instance_plays_while_the_value_is_in_its_stretch_of_the_range() {
        // A parameter from 0 to 4; an instance over its second quarter.
        assert!(instance_plays(0.0, 4.0, 0.25, 0.25, 1.5));
        assert!(instance_plays(0.0, 4.0, 0.25, 0.25, 1.0));
        assert!(instance_plays(0.0, 4.0, 0.25, 0.25, 2.0));
        assert!(!instance_plays(0.0, 4.0, 0.25, 0.25, 2.5));
        assert!(!instance_plays(0.0, 4.0, 0.25, 0.25, 0.5));
        assert_eq!(parameter_fraction(2.0, 6.0, 3.0), 0.25);
        assert_eq!(parameter_fraction(2.0, 2.0, 2.0), 0.0, "a parameter with no range");
    }

    /// An envelope's curve shall be linear between the two points x falls between, held at the first point's value at
    /// and before it and at the last's after it, and 1 where the curve has no point.
    #[test]
    fn an_envelope_is_linear_between_its_points_and_held_beyond_them() {
        let points = [(0.0, 1.0), (0.5, 0.5), (1.0, 0.0)];
        assert_eq!(envelope_at(points, 0.25), 0.75);
        assert_eq!(envelope_at(points, 0.75), 0.25);
        assert_eq!(envelope_at(points, 0.5), 0.5);
        assert_eq!(envelope_at(points, -1.0), 1.0, "before the first point");
        assert_eq!(envelope_at(points, 2.0), 0.0, "after the last point");
        assert_eq!(envelope_at([(0.2, 0.3)], 0.9), 0.3, "one point is a constant");
        assert_eq!(envelope_at(Vec::<(f32, f32)>::new(), 0.5), 1.0, "no point");
    }

    /// All four FMOD Designer curve types (`fmod_event.dll` `EventEnvelopeDef::getValue` `0x10009770..0x10009a50`):
    /// the segment `[p0, p1]` takes `p1`'s curve flag — smoothstep Bezier (`0x1`), linear (`0x2`), logarithmic (`0x4`),
    /// and inverse S-curve (`0x8`).
    #[test]
    fn envelope_curve_at_matches_all_four_fmod_curve_types() {
        // 0x1: smoothstep 3t^2 - 2t^3: at t=0.25 -> 0.15625, at t=0.5 -> 0.5, at t=0.75 -> 0.84375.
        let bezier = [(0.0, 0.0, 0x2), (1.0, 1.0, 0x1)];
        assert!((envelope_curve_at(bezier, 0.25) - 0.15625).abs() < 1e-6);
        assert!((envelope_curve_at(bezier, 0.5) - 0.5).abs() < 1e-6);
        assert!((envelope_curve_at(bezier, 0.75) - 0.84375).abs() < 1e-6);

        // 0x2: linear.
        let linear = [(0.0, 1.0, 0x2), (1.0, 0.0, 0x2)];
        assert!((envelope_curve_at(linear, 0.25) - 0.75).abs() < 1e-6);

        // 0x4: logarithmic (1025^u - 1) / 1024; at u=0.5 -> (sqrt(1025) - 1) / 1024 ≈ 0.0302887.
        let log_rise = [(0.0, 0.0, 0x2), (1.0, 1.0, 0x4)];
        let expected_mid = (1025.0_f64.sqrt() - 1.0) / 1024.0;
        assert!((f64::from(envelope_curve_at(log_rise, 0.5)) - expected_mid).abs() < 1e-6);
        let log_fall = [(0.0, 1.0, 0x2), (1.0, 0.0, 0x4)];
        assert!((f64::from(envelope_curve_at(log_fall, 0.5)) - expected_mid).abs() < 1e-6);

        // 0x8: 0.5 - 4*(u - 0.5)^3; at t=0.25 rising -> u=0.75 -> 0.5 - 4*(0.25)^3 = 0.4375.
        let s_rise = [(0.0, 0.0, 0x2), (1.0, 1.0, 0x8)];
        assert!((envelope_curve_at(s_rise, 0.25) - 0.4375).abs() < 1e-6);
        assert!((envelope_curve_at(s_rise, 0.5) - 0.5).abs() < 1e-6);
        let s_fall = [(0.0, 1.0, 0x2), (1.0, 0.0, 0x8)];
        assert!((envelope_curve_at(s_fall, 0.25) - 0.5625).abs() < 1e-6);
    }

    /// `LoadEvent` 0x005C3390: a fade-out under 0x22 ms is set to it.
    #[test]
    fn a_fade_out_is_at_least_the_forced_minimum() {
        assert_eq!(load_event_fade_out_ms(0), 34);
        assert_eq!(load_event_fade_out_ms(33), 34);
        assert_eq!(load_event_fade_out_ms(35), 35);
        assert_eq!(fade_out_seconds(0), 0.034);
        assert_eq!(fade_out_seconds(500), 0.5);
    }

    /// 0x005B9D90, 0x005B9DDA, 0x005B9E14: the track is as many characters of the spaceless rest as the first comma's
    /// place before the spaces were removed, so a space before the comma keeps a character past it; with no comma, all
    /// of it.
    #[test]
    fn a_music_track_is_cut_at_the_commas_place_before_the_spaces_went() {
        assert_eq!(parse_music_order("volume", 0.0), None);
        assert_eq!(parse_music_order("#music:stinger,1,500", 0.0).unwrap().track, "stinger");
        assert_eq!(
            parse_music_order("#music: stinger , 1 , 500", 0.0).unwrap().track,
            "stinger,1"
        );
        assert_eq!(parse_music_order("#music: st inger", 0.0).unwrap().track, "stinger");
        assert_eq!(parse_music_order("x#music:stinger", 0.0).unwrap().track, ":stinger");
    }

    /// 0x005B9E51..0x005B9F6B: the hand-back is cleared, then set where the integer past the first comma (`wcstol`) is
    /// 1 or more and the track is, case and all, neither `combat` nor `main` (the not-equal tests at 0x005B9EE1 and
    /// 0x005B9F15).
    #[test]
    fn a_music_order_hands_back_for_a_count_of_one_or_more_on_a_track_not_combat_or_main() {
        let back = |name: &str| parse_music_order(name, 0.0).unwrap().return_to_main;
        assert!(back("#music:stinger,1"));
        assert!(back("#music:stinger,7x"));
        assert!(!back("#music:stinger,0"));
        assert!(!back("#music:stinger,-1"));
        assert!(!back("#music:stinger,x"));
        assert!(!back("#music:stinger"));
        assert!(!back("#music:combat,1"));
        assert!(!back("#music:main,1"));
        assert!(back("#music:Main,1"), "the compare is case-sensitive");
        assert!(back("#music:COMBAT,2"));
    }

    /// 0x005B9F87 and 0x005B9FD9: past the next comma the number times 0.001 (0x00AE7118) is the delay in seconds; with
    /// no comma there the instance's delay is kept.
    #[test]
    fn a_music_delay_is_its_third_field_in_thousandths_or_the_one_before() {
        let delay = |name: &str, held: f32| parse_music_order(name, held).unwrap().delay;
        assert_eq!(delay("#music:stinger,1,1500", 0.0), 1.500_000_1);
        assert_eq!(delay("#music:stinger,0,250ms", 9.0), 0.25);
        assert_eq!(delay("#music:stinger,1", 2.0), 2.0);
        assert_eq!(delay("#music:stinger", 2.0), 2.0);
        assert_eq!(delay("#music:stinger,1,", 2.0), 0.0, "an empty field is wcstod's 0");
    }

    /// SoundEventInstance::Start 0x005BACD7..0x005BAD02: an instance whose track is not empty hands its order to
    /// `PlayTrack`; an empty track (`JZ` at 0x005BACDE on its length) or no order hands nothing.
    #[test]
    fn a_start_hands_a_non_empty_track_and_nothing_else() {
        assert_eq!(
            start_track(["volume", "#music:stinger,1,500"].into_iter()),
            Some(MusicOrder {
                track: "stinger".into(),
                return_to_main: true,
                delay: 0.5
            })
        );
        assert_eq!(start_track(["#music:"].into_iter()), None);
        assert_eq!(
            start_track(["#music: "].into_iter()),
            None,
            "the spaces go, the track is empty"
        );
        assert_eq!(start_track(["#music:,1,500"].into_iter()), None);
        assert_eq!(start_track(["volume", "#duck:music,1,1,1,-6"].into_iter()), None);
        assert_eq!(start_track(std::iter::empty()), None);
    }

    /// 0x005BACF9: the order handed is the instance's one (+0x98, +0xB4, +0xB8): the last `#music:` order, an earlier
    /// delay kept; a last order with an empty track hands nothing even where an earlier had one.
    #[test]
    fn a_start_hands_the_last_music_order_with_an_earlier_delay() {
        let order = start_track(["#music:first,0,250", "#music:second,1"].into_iter()).unwrap();
        assert_eq!(
            (order.track.as_str(), order.return_to_main, order.delay),
            ("second", true, 0.25)
        );
        assert_eq!(start_track(["#music:first,1", "#music:"].into_iter()), None);
    }

    /// 0x005B9E2A..0x005B9FDF over the walk: each order writes the instance's one track, hand-back and delay, so the
    /// last stands, keeping an earlier delay where it gives none; names that are no order change nothing.
    #[test]
    fn the_last_music_order_of_an_event_stands_with_an_earlier_delay() {
        assert_eq!(music_order(["volume"].into_iter()), None);
        // A fresh instance's delay is 0 (the constructor, 0x005BA2C2).
        assert_eq!(music_order(["#music:stinger,1"].into_iter()).unwrap().delay, 0.0);
        let order = music_order(["#music:first,1,500", "volume", "#music:main,1"].into_iter()).unwrap();
        assert_eq!(
            order,
            MusicOrder {
                track: "main".into(),
                return_to_main: false,
                delay: 0.5
            }
        );
        let order = music_order(["#music:main,1,500", "#music:stinger,1,0"].into_iter()).unwrap();
        assert_eq!(
            (order.track.as_str(), order.return_to_main, order.delay),
            ("stinger", true, 0.0)
        );
    }

    #[test]
    fn inactive_randomization_returns_identity_without_drawing_rng() {
        let mut draws = 0usize;
        let mut draw = || {
            draws += 1;
            0.5
        };
        assert_eq!(event_volume_randomization(0.0, &mut draw), 1.0);
        assert_eq!(event_volume_randomization(-0.2, &mut draw), 1.0);
        assert_eq!(event_volume_randomization(f32::NAN, &mut draw), 1.0);
        assert_eq!(event_pitch_randomization_octaves(0.0, &mut draw), 0.0);
        assert_eq!(event_pitch_randomization_octaves(f32::NAN, &mut draw), 0.0);
        assert_eq!(event_position_randomization(0, &mut draw), [0.0; 3]);
        assert_eq!(template_volume_randomization(0, 0.5, &mut draw), 1.0);
        assert_eq!(template_volume_randomization(1, 1.0, &mut draw), 1.0);
        assert_eq!(template_pitch_randomization_octaves(0, 0.1, &mut draw), 0.0);
        assert_eq!(template_pitch_randomization_octaves(1, 0.0, &mut draw), 0.0);
        assert_eq!(template_position_randomization(0.0, &mut draw), [0.0; 3]);
        assert_eq!(template_position_randomization(-3.0, &mut draw), [0.0; 3]);
        assert_eq!(draws, 0);
    }

    #[test]
    fn event_and_template_randomization_match_fmod_bounds() {
        assert!((event_volume_randomization(0.5, || 0.0) - 0.5).abs() < 1e-6);
        assert!((event_volume_randomization(0.5, || 0.5) - 0.75).abs() < 1e-6);
        assert!((event_volume_randomization(0.5, || 1.0) - 1.0).abs() < 1e-6);

        assert!((event_pitch_randomization_octaves(0.125, || 0.0) + 0.5).abs() < 1e-6);
        assert!(event_pitch_randomization_octaves(0.125, || 0.5).abs() < 1e-6);
        assert!((event_pitch_randomization_octaves(0.125, || 1.0) - 0.5).abs() < 1e-6);

        let mut seq = [0.0_f32, 0.5, 1.0].into_iter();
        assert_eq!(
            event_position_randomization(10, || seq.next().unwrap()),
            [10.0, 0.0, -10.0]
        );

        assert!((template_volume_randomization(1, 0.5, || 0.0) - 0.5).abs() < 1e-6);
        assert!((template_volume_randomization(1, 0.5, || 1.0) - 1.0).abs() < 1e-6);
        assert!((template_pitch_randomization_octaves(1, 0.05, || 0.0) + 0.2).abs() < 1e-6);
        assert!((template_pitch_randomization_octaves(1, 0.05, || 1.0) - 0.2).abs() < 1e-6);
        let mut seq = [0.25_f32, 0.75, 0.5].into_iter();
        assert_eq!(
            template_position_randomization(4.0, || seq.next().unwrap()),
            [2.0, -2.0, 0.0]
        );
    }
}
