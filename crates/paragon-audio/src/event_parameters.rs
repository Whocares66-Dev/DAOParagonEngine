//! An FMOD event's parameters while the event plays: how a parameter's value moves, what the game sets on one, what a
//! layer's envelope gives at a value, and how long the sound manager lets an event with a `time` parameter live (#556).
//!
//! Two kinds of rule are here, and the docs say which is which:
//! - the game's own, read in the exe: the setters (`CContent_FMOD::SetParameter` 0x005C3530, `SetParameterByIndex`
//!   0x005BF820), the cutscene sound action's curve (`ActionSound::Update` 0x007D3100) and the manager's `time` rule
//!   (`SoundManager::Update` 0x005BD880);
//! - FMOD's, whose code is closed: how a parameter with a velocity advances and what an envelope's points mean. Those
//!   are the host's rules for the project files' fields, as [`crate::event`]'s are, taken from the files (a
//!   census of the install's 2,049 projects of one language, 18,287 events) and from what the game's own rule implies.
//!
//! The census found 2,408 events have a parameter with a velocity; in 1,382 of them a layer lies
//! along that parameter with an instance that starts after the range's start (448 events) or an envelope that varies
//! over it (1,373), so they sound different once the parameter moves. 1,987 events have a parameter named `time` or
//! `Time`; in 974 of them it controls no layer, and is there for the manager's rule alone.

/// The name the sound manager asks an event's parameters for as its instance is resolved (`SoundEventInstance::Resolve`
/// 0x005BA530: `GetParameterIndex(L"time")` at 0x005BAA4A, kept at the instance's +0x20, -1 for none). The projects
/// spell it `time` (859 events) and `Time` (1,128); FMOD's lookup by name is taken to ignore case, as its other name
/// lookups do (inferred: `Event::getParameter` is FMOD's).
pub const TIME_PARAMETER: &str = "time";

/// How long past the end of its `time` parameter's range a playing instance the manager owns is let play before the
/// manager stops it, seconds (the double 3.0 at 0x00AF0C38, `FADD` at 0x005BDB57).
pub const TIME_STOP_SLACK_SECONDS: f64 = 3.0;

/// What `ActionSound::Update` adds to a curve's value and then divides by (the double at 0x00AED110, loaded at
/// 0x007D3193): a curve of -100 to 0 is a parameter of 0 to 1.
const CURVE_UNIT: f64 = 100.0;

/// The bit of a parameter's flags word in a project file that is set on the parameters that cycle (`demon_spacialize`,
/// `Spatialization Time`, `ogre on/off`, a `Time` of eight events: 401 parameters) and on no other; the word is 3 on an
/// event's first parameter and 2 on the rest otherwise. Inferred from the files: every one of the 401 has a velocity.
pub const PARAMETER_LOOPS: u32 = 8;

/// The curve shape of an envelope's point that is a straight line to the next point: 202,246 of the install's 204,102
/// points. The shapes 2, 4 and 8 are not known and are taken as straight too.
pub const SHAPE_LINEAR: u32 = 1;

/// Whether `name` is the manager's `time` parameter ([`TIME_PARAMETER`]).
pub fn is_time_parameter(name: &str) -> bool {
    name.eq_ignore_ascii_case(TIME_PARAMETER)
}

/// A parameter as its project file designs it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParameterDesign {
    /// The least and the most of its range (`EventParameter::getRange`).
    pub min: f32,
    pub max: f32,
    /// How fast it moves by itself, as the file holds it: the share of its range it covers in a second. A `time` from 0
    /// to 5 has 0.2, one from 0 to 1 has 1.0, one from 0 to 20 has 0.05: a unit a second for 1,952 of the 1,987 `time`
    /// parameters, which is what the manager's rule takes it for ([`stops_playing_instance`] compares the range's end
    /// with seconds). 0 for a parameter that only the game moves.
    pub velocity: f32,
    /// How fast it goes to a value set on it, in the same measure; 0 for at once. No parameter the game itself sets
    /// (`music_state`, `walk/run`, `cutscene`, a cutscene's `param00` to `param03`) has one in the shipped projects.
    pub seek_speed: f32,
    /// [`PARAMETER_LOOPS`]: at its range's end it starts again from its least, else it stays there.
    pub loops: bool,
}

impl ParameterDesign {
    /// The design a project file's fields give: its range, its velocity, its flags word and its seek speed.
    pub fn of_file(min: f32, max: f32, velocity: f32, flags: u32, seek_speed: f32) -> Self {
        Self {
            min,
            max,
            velocity,
            seek_speed,
            loops: flags & PARAMETER_LOOPS != 0,
        }
    }

    /// The width of its range.
    pub fn range(&self) -> f32 {
        self.max - self.min
    }

    /// Whether it moves without being set.
    pub fn moves_by_itself(&self) -> bool {
        self.velocity != 0.0
    }
}

/// A parameter of one playing event.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParameterState {
    /// Its value now (`EventParameter::getValue`).
    value: f32,
    /// The value last set on it, which a seek speed takes it to.
    target: f32,
}

impl ParameterState {
    /// As an event starts: at its least, where a layer's instances that begin at the range's start play (the host's
    /// rule for a parameter not given, as `parts` has it).
    pub fn started(design: &ParameterDesign) -> Self {
        Self {
            value: design.min,
            target: design.min,
        }
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    /// The game sets a value on the parameter by its name (`SoundEventInstance::SetParameter` 0x005B66B0 to
    /// `CContent_FMOD::SetParameter` 0x005C3530): with `at_once` the seek speed is read, set to 0 for the set and put
    /// back (0x005C3557..0x005C3583), so the parameter is there now; without it the value is set as it is
    /// (`EventParameter::setValue`, 0x005C358E), and a parameter with a seek speed goes there at that speed
    /// ([`Self::advance`]). Every caller in the exe passes it clear (`cutscene` 1.0 and 0.0, `walk/run`, the play
    /// parameters' named value).
    pub fn set(&mut self, design: &ParameterDesign, value: f32, at_once: bool) {
        self.target = value;
        if at_once || design.seek_speed == 0.0 {
            self.value = value;
        }
    }

    /// A second and a part of one passes on the playing event: a parameter with a velocity covers that share of its
    /// range each second and at the range's end starts again from its least where it loops, else stays at the end; one
    /// without goes toward the value last set at its seek speed and does not pass it. FMOD's own rule, whose code is
    /// closed: the host's rule for the file's fields (the module's head).
    pub fn advance(&mut self, design: &ParameterDesign, seconds: f32) {
        let range = design.range();
        if design.moves_by_itself() {
            let moved = self.value + design.velocity * range * seconds;
            self.value = if design.loops && range > 0.0 {
                design.min + (moved - design.min).rem_euclid(range)
            } else {
                moved.max(design.min).min(design.max)
            };
            self.target = self.value;
        } else if design.seek_speed != 0.0 && self.value != self.target {
            let step = (design.seek_speed * range * seconds).abs();
            let gap = self.target - self.value;
            self.value = if gap.abs() <= step {
                self.target
            } else {
                self.value + step.copysign(gap)
            };
        }
    }
    /// Did continuous motion cross the entrance of this interval, including during
    /// a long frame or across a wrap? Instantaneous setters use endpoint membership.
    pub fn crossed_interval(
        &self,
        design: &ParameterDesign,
        previous: f32,
        seconds: f32,
        start: f32,
        length: f32,
    ) -> bool {
        use crate::event::parameter_fraction;
        let from = parameter_fraction(design.min, design.max, previous);
        let to = parameter_fraction(design.min, design.max, self.value);
        let travel = if design.loops && design.moves_by_itself() {
            design.velocity * seconds
        } else {
            to - from
        };
        let edge = if travel < 0.0 { start + length } else { start };
        let mut gap = if travel < 0.0 { from - edge } else { edge - from };
        if gap <= 0.0 && design.loops {
            gap += 1.0;
        }
        gap > 0.0 && travel.abs() >= gap
    }

    /// Whether this parameter can still enter the interval without another setter.
    pub fn approaches_interval(&self, design: &ParameterDesign, start: f32, length: f32) -> bool {
        let low = design.min + start * design.range();
        let high = low + length * design.range();
        if design.moves_by_itself() {
            return design.loops
                || (design.velocity > 0.0 && self.value < low)
                || (design.velocity < 0.0 && self.value > high);
        }
        (self.value < low && self.target >= low) || (self.value > high && self.target <= high)
    }
}

/// The value a cutscene's sound action sets on its event's parameter `i` from its curve `i` (`ActionSound::Update`
/// 0x007D3100, for each curve that has vertices while the action has an instance): the curve's value plus 100, over 100
/// (in double, 0x007D318F..0x007D319B, rounded to a float at 0x007D319D), then brought down to the parameter's most
/// where it is above it (0x007D31A1..0x007D31B4) and up to its least where below (0x007D31BC..0x007D31CD), in that
/// order. A value that is not a number passes both tests and is set as it is. The set is by index
/// (`SetParameterByIndex` 0x005BF820), with the parameter's own seek speed and velocity handed back unchanged:
/// [`ParameterState::set`] not at once.
pub fn cut_curve_value(curve: f32, min: f32, max: f32) -> f32 {
    let mut value = ((f64::from(curve) + CURVE_UNIT) / CURVE_UNIT) as f32;
    if value > max {
        value = max;
    }
    if value < min {
        value = min;
    }
    value
}

/// Whether the manager keeps an instance it owns that no longer plays, for its `time` parameter (`SoundManager::Update`
/// 0x005BD880, the branch at 0x005BDA6E..0x005BDA85): the seconds since its start (+0x8) are under the end of the
/// `time` parameter's range (`FCOMPP`, `TEST AH, 0x41` at 0x005BDA82). Such an instance is silent between the sounds
/// laid along its `time` and is not deleted while more may come; one with no `time` parameter is not kept by this. A
/// time that is not a number keeps nothing.
pub fn keeps_silent_instance(seconds_since_start: f32, time_range_max: Option<f32>) -> bool {
    time_range_max.is_some_and(|max| seconds_since_start < max)
}

/// Whether the manager stops a playing instance it owns (+0xBE), for its `time` parameter (`SoundManager::Update`
/// 0x005BD880, 0x005BDB2F..0x005BDB6A, then `Stop(0)` 0x005B9330): the seconds since its start have reached the end of
/// the `time` parameter's range and [`TIME_STOP_SLACK_SECONDS`] more (the sum in double, the compare unordered-safe:
/// `JP` at 0x005BDB64, so a time that is not a number stops nothing). An event that would sound on (a loop) is thereby
/// cut 3 s after its `time` has run out; one with no `time` parameter plays as long as it does.
pub fn stops_playing_instance(seconds_since_start: f32, time_range_max: Option<f32>) -> bool {
    time_range_max.is_some_and(|max| f64::from(seconds_since_start) >= f64::from(max) + TIME_STOP_SLACK_SECONDS)
}

/// Whether a layer's instance begins to play as its parameter goes from `was` to `now`: it did not take the old value
/// and takes the new ([`crate::event::instance_plays`]). A parameter that moves by itself brings in the
/// instances laid later along it this way; a host that picks an event's parts once, at its start, never plays them.
pub fn instance_enters(min: f32, max: f32, start: f32, length: f32, was: f32, now: f32) -> bool {
    use crate::event::instance_plays;
    !instance_plays(min, max, start, length, was) && instance_plays(min, max, start, length, now)
}

/// An envelope's value at `x`, the place along its parameter's range from 0 to 1 (every envelope of the install has its
/// points' x within that; a layer's envelope that names no parameter is over the layer's own): straight between its
/// points ([`SHAPE_LINEAR`]), the first point's value before it and the last's after. None for an envelope of no
/// points. `points` are (x, y) in the file's order, which rises in x.
pub fn envelope_at(points: &[(f32, f32)], x: f32) -> Option<f32> {
    (!points.is_empty()).then(|| crate::event::envelope_at(points.iter().copied(), x))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `time` parameter from 0 to 5, a unit a second, as 1,043 of the install's events have it.
    const TIME: ParameterDesign = ParameterDesign {
        min: 0.0,
        max: 5.0,
        velocity: 0.2,
        seek_speed: 0.0,
        loops: false,
    };

    /// While an event plays, a parameter with a velocity shall cover that share of its range each second, and at the
    /// range's end shall stay there, or start again from its least where its flags say it loops. [the projects' fields;
    /// FMOD's rule, taken from the files and from the manager's `time` rule, 0x005BDB2F]
    #[test]
    fn a_parameter_with_a_velocity_runs_along_its_range_and_stops_or_loops_at_its_end() {
        let mut time = ParameterState::started(&TIME);
        time.advance(&TIME, 2.0);
        assert_eq!(time.value(), 2.0, "a unit a second");
        time.advance(&TIME, 10.0);
        assert_eq!(time.value(), 5.0, "held at the range's end");

        let cycle = ParameterDesign { loops: true, ..TIME };
        let mut turning = ParameterState::started(&cycle);
        turning.advance(&cycle, 6.0);
        assert_eq!(turning.value(), 1.0, "past the end it starts again");

        let still = ParameterDesign { velocity: 0.0, ..TIME };
        let mut held = ParameterState::started(&still);
        held.advance(&still, 6.0);
        assert_eq!(held.value(), 0.0, "one without a velocity moves only when set");
    }

    /// When the game sets a value on a parameter, the parameter shall take it at once where it has no seek speed or the
    /// set is at once, and otherwise go to it at its seek speed without passing it. [CContent_FMOD::SetParameter
    /// 0x005C3530: 0x005C3557..0x005C358E; SetParameterByIndex 0x005BF820]
    #[test]
    fn a_set_value_is_taken_at_once_or_sought_at_the_parameters_seek_speed() {
        let plain = ParameterDesign { velocity: 0.0, ..TIME };
        let mut state = ParameterState::started(&plain);
        state.set(&plain, 3.0, false);
        assert_eq!(state.value(), 3.0, "no seek speed: there now");

        let seeking = ParameterDesign {
            seek_speed: 0.2,
            ..plain
        };
        let mut state = ParameterState::started(&seeking);
        state.set(&seeking, 3.0, false);
        assert_eq!(state.value(), 0.0, "sought, not jumped to");
        state.advance(&seeking, 2.0);
        assert_eq!(state.value(), 2.0);
        state.advance(&seeking, 2.0);
        assert_eq!(state.value(), 3.0, "it does not pass the value set");
        state.set(&seeking, 1.0, true);
        assert_eq!(state.value(), 1.0, "at once whatever the seek speed");
    }

    /// When a cutscene's sound action has a curve for a parameter, it shall set the parameter to the curve's value plus
    /// 100, over 100, held within the parameter's range. [ActionSound::Update 0x007D3100: 0x007D318F..0x007D31D1]
    #[test]
    fn a_cutscenes_curve_of_minus_100_to_0_is_a_parameter_of_0_to_1_within_its_range() {
        assert_eq!(cut_curve_value(-100.0, 0.0, 1.0), 0.0);
        assert_eq!(cut_curve_value(-25.0, 0.0, 1.0), 0.75);
        assert_eq!(cut_curve_value(0.0, 0.0, 1.0), 1.0);
        assert_eq!(cut_curve_value(50.0, 0.0, 1.0), 1.0, "above the range: its most");
        assert_eq!(cut_curve_value(-150.0, 0.0, 1.0), 0.0, "below the range: its least");
        assert_eq!(
            cut_curve_value(0.0, 0.0, 5.0),
            1.0,
            "a wider range is not stretched over"
        );
    }

    /// While an instance the manager owns has a `time` parameter, the manager shall keep it though it is silent until
    /// its seconds since the start reach the end of that parameter's range, and shall stop it while it plays once they
    /// reach 3 s past that end; an instance with no `time` parameter is neither kept nor stopped for it.
    /// [SoundManager::Update 0x005BD880: 0x005BDA6E..0x005BDA85, 0x005BDB2F..0x005BDB6A; the double 3.0 at 0x00AF0C38]
    #[test]
    fn an_instance_lives_to_the_end_of_its_time_parameter_and_is_stopped_three_seconds_past_it() {
        let end = Some(5.0);
        assert!(keeps_silent_instance(4.9, end));
        assert!(!keeps_silent_instance(5.0, end), "at the end it is no longer kept");
        assert!(!stops_playing_instance(7.9, end));
        assert!(stops_playing_instance(8.0, end), "at 3 s past the end");
        assert!(!keeps_silent_instance(0.0, None) && !stops_playing_instance(1000.0, None));
        assert!(!keeps_silent_instance(f32::NAN, end) && !stops_playing_instance(f32::NAN, end));
        assert!(is_time_parameter("Time") && is_time_parameter("time") && !is_time_parameter("timer"));
    }

    /// While a parameter moves along a layer, an instance laid later along it shall begin to play when the value comes
    /// into its stretch of the range, and not again while it stays there. [the projects' layers: an instance's start
    /// and length are shares of its layer's parameter's range]
    #[test]
    fn an_instance_laid_later_along_a_moving_parameter_begins_when_the_value_reaches_it() {
        // A `time` from 0 to 3; an instance over its second half, as the broodmother's event has two.
        assert!(!instance_enters(0.0, 3.0, 0.5, 0.5, 0.0, 1.0), "not yet");
        assert!(instance_enters(0.0, 3.0, 0.5, 0.5, 1.0, 1.6));
        assert!(!instance_enters(0.0, 3.0, 0.5, 0.5, 1.6, 2.0), "already playing");
        assert!(
            !instance_enters(0.0, 3.0, 0.0, 1.0, 0.0, 1.0),
            "one from the range's start began with the event"
        );
    }

    /// An envelope shall give, at a place along its parameter's range, the value on the straight line between the
    /// points on either side, and beyond its first and last points their values. [the projects' envelopes]
    #[test]
    fn an_envelope_is_straight_between_its_points_and_held_beyond_them() {
        let points = [(0.0, 0.25), (0.5, 0.75), (1.0, 0.25)];
        assert_eq!(envelope_at(&points, 0.25), Some(0.5));
        assert_eq!(envelope_at(&points, 0.5), Some(0.75));
        assert_eq!(envelope_at(&points, 0.75), Some(0.5));
        assert_eq!(envelope_at(&points, -1.0), Some(0.25));
        assert_eq!(envelope_at(&points, 2.0), Some(0.25));
        assert_eq!(envelope_at(&[(0.0, 0.5)], 0.9), Some(0.5), "one point is a constant");
        assert_eq!(envelope_at(&[], 0.5), None);
    }
    #[test]
    fn a_reverse_loop_crosses_the_far_edge_of_a_short_interval() {
        let design = ParameterDesign {
            velocity: -0.2,
            loops: true,
            ..TIME
        };
        let mut state = ParameterState::started(&design);
        state.advance(&design, 2.0);
        assert_eq!(state.value(), 3.0);
        assert!(state.crossed_interval(&design, 0.0, 2.0, 0.8, 0.1));
        assert!(!state.crossed_interval(&design, 0.0, 2.0, 0.2, 0.1));
    }
}
