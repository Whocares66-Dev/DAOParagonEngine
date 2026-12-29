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
/// spell it `time` (859 events) and `Time` (1,128); `fmod_event.dll` `EventImplComplex::getParameter` (`0x100166d8`,
/// `0x10016ba1`, `0x10016c91`) compares parameter names with ASCII `_stricmp` (`0x10030790`).
pub const TIME_PARAMETER: &str = "time";

/// How long past the end of its `time` parameter's range a playing instance the manager owns is let play before the
/// manager stops it, seconds (the double 3.0 at 0x00AF0C38, `FADD` at 0x005BDB57).
pub const TIME_STOP_SLACK_SECONDS: f32 = 3.0;

/// How long the manager waits for the first sound of an instance it owns before it deletes it for its silence, seconds
/// (the float 2.0 at 0x00AE1998, `FCOMP` at 0x005BDA48).
pub const FIRST_SOUND_SECONDS: f32 = 2.0;

/// What `ActionSound::Update` adds to a curve's value and then divides by (the double at 0x00AED110, loaded at
/// 0x007D3193): a curve of -100 to 0 is a parameter of 0 to 1.
const CURVE_UNIT: f32 = 100.0;

/// `FMOD_EVENTPARAMETER_LOOP_LOOP` (`0x8`), verified in `fmod_event.dll` `EventParameterI::update`
/// (`0x1001e82a..0x1001e85b`): bit `0x8` wraps the normalized parameter value around `[0, 1]`, bit `0x2` clamps at the
/// bound (`ONESHOT`), and bit `0x4` stops the event at the bound (`ONESHOT_STOP`).
pub const PARAMETER_LOOPS: u32 = 8;

/// `fmod_event.dll` `EventEnvelopeDef::getValue` (`0x10009770..0x10009a50`) curve flag for linear segments (`0x2`;
/// `0x1` is smoothstep Bezier, `0x4` is logarithmic, `0x8` is inverse S-curve — see [`crate::event::envelope_curve_at`]).
pub const SHAPE_LINEAR: u32 = 2;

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
    ///
    /// FMOD normalizes and clamps every parameter — both explicit (`fmod_event.dll` `EventParameterI::setValue`
    /// `0x1001e8e9..0x1001e924`) and automatic `(distance)` (`EventParameterI::setValueInternal`
    /// `0x1001d160..0x1001d1ae`, called at `0x1001e6ee`) — to `[min, max]`, so values past the range edge hold the
    /// endpoint instead of falling outside full-range layer intervals (`[0.0, 1.0]`).
    pub fn set(&mut self, design: &ParameterDesign, value: f32, at_once: bool) {
        let value = if design.min <= design.max {
            value.clamp(design.min, design.max)
        } else {
            value
        };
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

    /// Whether this parameter can still enter the interval without another setter. One that loops comes back to every
    /// interval but one as long as its range, which it never leaves.
    pub fn approaches_interval(&self, design: &ParameterDesign, start: f32, length: f32) -> bool {
        let low = design.min + start * design.range();
        let high = low + length * design.range();
        if design.moves_by_itself() {
            return (design.loops && (start > 0.0 || start + length < 1.0))
                || (design.velocity > 0.0 && self.value < low)
                || (design.velocity < 0.0 && self.value > high);
        }
        (self.value < low && self.target >= low) || (self.value > high && self.target <= high)
    }
}

/// The value a cutscene's sound action sets on its event's parameter `i` from its curve `i` (`ActionSound::Update`
/// 0x007D3100, for each curve that has vertices while the action has an instance): the curve's value plus 100, over 100
/// (0x007D318F..0x007D319D), then brought down to the parameter's most
/// where it is above it (0x007D31A1..0x007D31B4) and up to its least where below (0x007D31BC..0x007D31CD), in that
/// order. A value that is not a number passes both tests and is set as it is. The set is by index
/// (`SetParameterByIndex` 0x005BF820), with the parameter's own seek speed and velocity handed back unchanged:
/// [`ParameterState::set`] not at once.
pub fn cut_curve_value(curve: f32, min: f32, max: f32) -> f32 {
    let mut value = (curve + CURVE_UNIT) / CURVE_UNIT;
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

/// Whether the manager deletes an instance it owns (+0xBE) that no longer plays (`SoundManager::Update` 0x005BD880,
/// 0x005BDA13..0x005BDB10): at the first frame none of its channels is active where one ever was (`heard`, +0xC not
/// negative), else once [`FIRST_SOUND_SECONDS`] have passed since its start; and never while its `time` keeps it
/// ([`keeps_silent_instance`]). What the event's other parameters may still bring is not asked: an instance let go to
/// play out sounds once more at no wrap of a looping one (#673).
///
/// Left: the two other things that keep it, a duck not yet released (0x005BDACC) and a category it holds paused
/// (0x005BDAE0). An instance with a length has given both back just before (`OnStop`, 0x005BDA0C), and the host fades
/// the ducks of one already gone.
pub fn deletes_silent_instance(seconds_since_start: f32, heard: bool, time_range_max: Option<f32>) -> bool {
    (heard || seconds_since_start >= FIRST_SOUND_SECONDS) && !keeps_silent_instance(seconds_since_start, time_range_max)
}

/// Whether the manager stops a playing instance it owns (+0xBE), for its `time` parameter (`SoundManager::Update`
/// 0x005BD880, 0x005BDB2F..0x005BDB6A, then `Stop(0)` 0x005B9330): the seconds since its start have reached the end of
/// the `time` parameter's range and [`TIME_STOP_SLACK_SECONDS`] more (the compare is unordered-safe:
/// `JP` at 0x005BDB64, so a time that is not a number stops nothing). An event that would sound on (a loop) is thereby
/// cut 3 s after its `time` has run out; one with no `time` parameter plays as long as it does.
pub fn stops_playing_instance(seconds_since_start: f32, time_range_max: Option<f32>) -> bool {
    time_range_max.is_some_and(|max| seconds_since_start >= max + TIME_STOP_SLACK_SECONDS)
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

        // FMOD clamps set values to [min, max] (fmod_event.dll 0x1001e8e9, 0x1001d160).
        let dist = ParameterDesign {
            min: 0.0,
            max: 30.0,
            velocity: 0.0,
            seek_speed: 0.0,
            loops: false,
        };
        let mut d = ParameterState::started(&dist);
        d.set(&dist, 31.94, true);
        assert_eq!(d.value(), 30.0, "distance beyond max clamps to max");
        d.set(&dist, -5.0, true);
        assert_eq!(d.value(), 0.0, "value below min clamps to min");
    }

    /// A parameter that starts again at its range's end shall be taken to come back to an interval over part of its
    /// range, and never to enter one over the whole of it, which it never leaves (`demon_spacialize`, #673).
    #[test]
    fn a_looping_parameter_comes_back_only_to_an_interval_it_leaves() {
        let cycle = ParameterDesign { loops: true, ..TIME };
        let mut state = ParameterState::started(&cycle);
        state.advance(&cycle, 4.0);
        assert!(state.approaches_interval(&cycle, 0.0, 0.5));
        assert!(state.approaches_interval(&cycle, 0.5, 0.5));
        assert!(!state.approaches_interval(&cycle, 0.0, 1.0));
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
