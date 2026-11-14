//! What an FMOD event plays, as read from the projects (DAOLib dev/AUDIO.md, section 2, and dev/PARAGON_AUDIO.md, "The
//! answers"): which of a layer's instances its parameter's value takes, how an instance repeats, which entry of a
//! definition is played next, and the orders an event's parameters carry. FMOD's own code is closed: these are the host's
//! rules for the files' fields, over plain values the host reads from a project.

/// FMOD_MODE's 3-D bit (`FMOD_3D`): the event is heard from a place, else as it is.
pub const MODE_3D: u32 = 0x10;

/// FMOD_MODE's head-relative bit (`FMOD_3D_HEADRELATIVE`, the instance's +0x1C; `GetEventProperties` 0x005BE8E0 tests
/// property 19 for 0x40000): the position is an offset from the listener.
pub const MODE_HEAD_RELATIVE: u32 = 0x0004_0000;

/// FMOD_MODE's custom rolloff bit (`FMOD_3D_CUSTOMROLLOFF`): the event rolls off along its own curve out to its farthest
/// distance; any other kind (log, linear) by the usual law from the nearest, which fades but does not end (DAOLib
/// dev/AUDIO.md, "VO is 3-D at its speaker").
pub const MODE_CUSTOM_ROLLOFF: u32 = 0x0400_0000;

/// The least distance an event out of earshot is judged against, metres: a reach below it is taken as it.
const LEAST_REACH: f32 = 1.0;

/// The slack a parameter's value is given at the ends of an instance's range.
const RANGE_SLACK: f32 = 1e-4;

/// The least range a parameter is taken to have when a value's place along it is asked.
const LEAST_RANGE: f32 = 1e-6;

/// How often a random entry is drawn again where the play mode forbids the last one, before the first is taken.
const PICK_TRIES: usize = 8;

/// How a part repeats once started.
#[derive(Clone, Copy, Debug, PartialEq)]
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
    /// stop (not told apart here), and 1 for a one-shot, the only mode that spawns: its `loop_mode` of 1 chains the next
    /// spawn without a gap (the main music's seamless loop), else it starts the definition's waves again at random
    /// between the definition's spawn times whenever the most is above 1 (a one-shot spawning between 1 and 1 ms plays
    /// once in the game: jowan_mage, mage_end, beraht).
    pub fn of(simple: bool, mode: u32, loop_mode: u32, spawn_min: u32, spawn_max: u32) -> Self {
        if simple {
            return Repeat::Once;
        }
        if mode != 1 || loop_mode == 1 {
            return Repeat::Loop;
        }
        if spawn_max > 1 {
            return Repeat::Spawn {
                min_ms: spawn_min,
                max_ms: spawn_max,
            };
        }
        Repeat::Once
    }

    /// The wait before a spawning part's next wave, seconds: at random (`rand` in [0, 1)) between its two times.
    pub fn spawn_wait(min_ms: u32, max_ms: u32, rand: f32) -> f32 {
        (min_ms as f32 + rand * max_ms.saturating_sub(min_ms) as f32) / 1000.0
    }
}

/// The entry of a sound definition to play, its index among `weights` (each entry's weight, 0 counted as 1): by the play
/// mode (0 sequential, 1 random, 2 random no repeat, 3 sequential no repeat) the next after `last`, or one drawn by weight
/// (`rand` in [0, 1)), not `last` where the mode says so and there is a choice. None for no entries.
pub fn pick_entry(
    play_mode: u32,
    weights: &[u32],
    last: Option<usize>,
    mut rand: impl FnMut() -> f32,
) -> Option<usize> {
    let n = weights.len();
    if n == 0 {
        return None;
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

/// The least fade-out of any event, ms: `CContent_FMOD::LoadEvent` (0x005C3390) sets a fade-out (event property 0x25)
/// under 0x22 to it (the `MOV EAX, 0x22` at 0x005C3466; `sound_settings` row 5's "force minimum fadeout", hard-coded).
pub const MIN_FADE_OUT_MS: u32 = 34;

/// An event's fade-out as it is loaded, ms: never under [`MIN_FADE_OUT_MS`] (`LoadEvent` 0x005C3390).
pub fn load_event_fade_out_ms(fade_out_ms: u32) -> u32 {
    fade_out_ms.max(MIN_FADE_OUT_MS)
}

/// [`load_event_fade_out_ms`] in the seconds the host's mixer fades by.
pub fn fade_out_seconds(fade_out_ms: u32) -> f32 {
    load_event_fade_out_ms(fade_out_ms) as f32 / 1000.0
}

/// How far an event of this mode is heard: its farthest distance where it rolls off along its own curve
/// ([`MODE_CUSTOM_ROLLOFF`]), else without end.
pub fn max_distance(mode: u32, max_distance: f32) -> f32 {
    if mode & MODE_CUSTOM_ROLLOFF != 0 {
        max_distance
    } else {
        f32::MAX
    }
}

/// Whether an event heard from a place is not started for its distance: beyond its reach, a reach under a metre taken as
/// one. The host's bound in place of FMOD's virtual voices: an event out of earshot is not played at all.
pub fn out_of_earshot(distance: f32, reach: f32) -> bool {
    distance > reach.max(LEAST_REACH)
}

/// A `#music:` order of an event's parameters (DAOLib dev/AUDIO.md, "Music" section 6; `ParseEventParameters` 0x005B9750
/// parses them as the instance is made, 0x005BAC80 gives the track to the controller's PlayTrack, 0x005B70C0, as it
/// starts).
#[derive(Clone, Debug, PartialEq)]
pub struct MusicOrder {
    pub track: String,
    /// The track hands back to `main` when it ends (the instance's +0xB4).
    pub return_to_main: bool,
    /// The delay before the switch, seconds (+0xB8).
    pub delay: f32,
}

/// The order a parameter's name carries, none for a name that is no `#music:` order: `#music:<track>[,<n>[,<ms>]]`,
/// spaces removed, n above 0 handing back to `main` when the track ends (unless the track is `main` or `combat`), ms the
/// delay before the switch, kept in seconds (0x005B9750).
pub fn parse_music_order(name: &str) -> Option<MusicOrder> {
    let order: String = name.strip_prefix("#music:")?.chars().filter(|c| *c != ' ').collect();
    let mut fields = order.split(',');
    let track = fields.next().unwrap_or_default().to_owned();
    let n: i32 = fields.next().and_then(|f| f.parse().ok()).unwrap_or(0);
    let ms: f32 = fields.next().and_then(|f| f.parse().ok()).unwrap_or(0.0);
    let plain = track.eq_ignore_ascii_case(super::MAIN_TRACK) || track.eq_ignore_ascii_case(super::COMBAT_TRACK);
    Some(MusicOrder {
        track,
        return_to_main: n > 0 && !plain,
        delay: ms / 1000.0,
    })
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
        assert_eq!(pick_entry(0, &[1, 1, 1], None, never), Some(0));
        assert_eq!(pick_entry(0, &[1, 1, 1], Some(2), never), Some(0));
        assert_eq!(pick_entry(3, &[1, 1, 1], Some(0), never), Some(1));
        assert_eq!(pick_entry(0, &[], None, never), None);
    }

    #[test]
    fn a_random_definition_draws_by_weight_and_not_the_last_where_it_may_not_repeat() {
        // Weights 1 and 3 (a 0 counts as 1): a draw under a quarter is the first.
        assert_eq!(pick_entry(1, &[0, 3], None, || 0.2), Some(0));
        assert_eq!(pick_entry(1, &[0, 3], None, || 0.3), Some(1));
        assert_eq!(pick_entry(1, &[1, 3], Some(1), || 0.9), Some(1), "random may repeat");
        // No repeat: the draws that give the last are thrown away.
        let mut draws = [0.9, 0.9, 0.1].into_iter();
        assert_eq!(pick_entry(2, &[1, 3], Some(1), || draws.next().unwrap()), Some(0));
        assert_eq!(
            pick_entry(2, &[1, 3], Some(1), || 0.9),
            Some(0),
            "after eight tries, the first"
        );
        assert_eq!(pick_entry(2, &[5], Some(0), || 0.5), Some(0), "one entry is no choice");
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

    /// `LoadEvent` 0x005C3390: a fade-out under 0x22 ms is set to it.
    #[test]
    fn a_fade_out_is_at_least_the_forced_minimum() {
        assert_eq!(load_event_fade_out_ms(0), 34);
        assert_eq!(load_event_fade_out_ms(33), 34);
        assert_eq!(load_event_fade_out_ms(35), 35);
        assert_eq!(fade_out_seconds(0), 0.034);
        assert_eq!(fade_out_seconds(500), 0.5);
    }

    #[test]
    fn only_a_custom_rolloff_ends_and_earshot_is_at_least_a_metre() {
        assert_eq!(max_distance(MODE_3D | MODE_CUSTOM_ROLLOFF, 30.0), 30.0);
        assert_eq!(max_distance(MODE_3D, 30.0), f32::MAX);
        assert!(out_of_earshot(31.0, 30.0));
        assert!(!out_of_earshot(30.0, 30.0));
        assert!(!out_of_earshot(0.9, 0.2), "a reach under a metre is a metre");
    }

    /// 0x005B9750: the track, whether it hands back to `main` (never for `main` or `combat` themselves), the delay in
    /// seconds.
    #[test]
    fn a_music_order_names_its_track_its_hand_back_and_its_delay() {
        assert_eq!(parse_music_order("volume"), None);
        assert_eq!(
            parse_music_order("#music: stinger , 1 , 500"),
            Some(MusicOrder {
                track: "stinger".into(),
                return_to_main: true,
                delay: 0.5
            })
        );
        let combat = parse_music_order("#music:combat,1").unwrap();
        assert!(!combat.return_to_main && combat.delay == 0.0);
        assert!(!parse_music_order("#music:Main,2").unwrap().return_to_main);
        assert!(!parse_music_order("#music:death").unwrap().return_to_main);
    }
}
