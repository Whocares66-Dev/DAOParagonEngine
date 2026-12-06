//! The world timer: its reading as the host's clock runs, its start, a save's load of it, the stop of the clocks by the
//! pause and a cut's hold, the pause itself, and each object's own step of the time.

use super::*;
use crate::gui::GameMode;
use crate::world::state::timer::DAY_MS;

/// A day of the world timer in milliseconds, as an `i32` reading holds it.
const DAY: i32 = DAY_MS as i32;
/// A day of the world timer in seconds of the host's clock.
const DAY_S: f64 = (DAY_MS / 1000) as f64;
/// The host's clock reading at which a row's timer is set.
const SET_AT: f64 = 100.0;
/// The world timer of a new game (`EC::WorldTimer::WorldTimer` 0x00A35F30: 1340, month 6, day 1, 23:59:56, read by
/// `WorldTime` as the next day's 3,296,000 ms).
const NEW_GAME: (i32, i32) = (450_381, 3_296_000);

/// Where a row's timer starts: set as a save's load sets it, or made by the app with the machine's clock.
#[derive(Clone, Copy, Debug)]
enum Start {
    Loaded(i32, i32),
    Made(i64),
}

/// The world timer started as `start` at the host's [`SET_AT`].
fn started(start: Start) -> World {
    let mut w = bare_world();
    frame(&mut w, SET_AT);
    match start {
        Start::Loaded(day, ms) => loaded_clock(&mut w, day, ms, 0.0),
        Start::Made(clock_us) => made_timer(&mut w, clock_us),
    }
    w
}

#[derive(Debug)]
struct RunsOn {
    name: &'static str,
    start: Start,
    run_s: f64,
    reads: (i32, i32),
}

/// When the host's clock runs on with the clocks going, the world timer shall immediately read its reading plus the
/// whole milliseconds run, a day being 7,200,000 ms and whole days carried into the day. [`EC::WorldTimer::Advance`
/// 0x00A35A10, `WorldTime` 0x00A35AF0 (0x00A35B25, 0x00A35B43, 0x00A35B6B), `SetMinutesPerHour` 0x00A35E50 called with 5
/// by the constructor 0x00A35F30]
#[test]
fn the_world_timer_runs_on_with_the_hosts_clock() {
    #[rustfmt::skip]
    let rows = [
        RunsOn { name: "a day's seconds is the next day at the same millisecond", start: Start::Loaded(450_300, 1_000_000), run_s: DAY_S, reads: (450_301, 1_000_000) },
        RunsOn { name: "a day and a second", start: Start::Loaded(450_300, 1_000_000), run_s: DAY_S + 1.0, reads: (450_301, 1_001_000) },
        RunsOn { name: "three days and two seconds", start: Start::Loaded(450_400, 1_000), run_s: 3.0 * DAY_S + 2.0, reads: (450_403, 3_000) },
        RunsOn { name: "a second short of midnight reads the next day at zero", start: Start::Loaded(450_400, DAY - 1_000), run_s: 1.0, reads: (450_401, 0) },
        RunsOn { name: "ten and a half seconds", start: Start::Loaded(450_280, 5_610_030), run_s: 10.5, reads: (450_280, 5_620_530) },
        RunsOn { name: "a fraction of a millisecond reads the millisecond it is in", start: Start::Loaded(450_300, 1_000_000), run_s: 2f64.powi(-10), reads: (450_300, 1_000_000) },
        RunsOn { name: "a second and a fraction of a millisecond", start: Start::Loaded(450_300, 1_000_000), run_s: 1.0 + 2f64.powi(-10), reads: (450_300, 1_001_000) },
        RunsOn { name: "a hair short of a second reads the millisecond before it", start: Start::Loaded(450_300, 0), run_s: 1.0 - 2f64.powi(-30), reads: (450_300, 999) },
        RunsOn { name: "the app's timer runs on from its making", start: Start::Made(5_000_000), run_s: 2.5, reads: (450_381, 3_293_500) },
        RunsOn { name: "the app's timer an hour on", start: Start::Made(5_000_000), run_s: 3_610.0, reads: (450_381, 6_901_000) },
        RunsOn { name: "the app's timer into the next day", start: Start::Made(5_000_000), run_s: 3_910.0, reads: (450_382, 1_000) },
    ];
    for row in rows {
        let mut w = started(row.start);
        frame(&mut w, SET_AT + row.run_s);
        assert_eq!(clock(&w), row.reads, "{}", row.name);
    }
}

#[derive(Debug)]
struct Made {
    name: &'static str,
    host_s: f64,
    clock_us: i64,
    reads: (i32, i32),
}

/// When the app makes the world timer, the world timer shall immediately read the new game's date, day 450,381 at
/// 3,296,000 ms, less the machine clock's whole milliseconds, whatever the host's clock. [`EC::WorldTimer::WorldTimer`
/// 0x00A35F30: `SetDateTime` 0x00A35E80 at 0x00A35FA3, `SetWorldTime` 0x00A35A80's division by 1,000]
#[test]
fn the_world_timer_starts_at_the_new_games_date_less_the_machines_clock() {
    #[rustfmt::skip]
    let rows = [
        Made { name: "a clock at zero", host_s: 0.0, clock_us: 0, reads: NEW_GAME },
        Made { name: "a host clock run on", host_s: 1_234.5, clock_us: 0, reads: NEW_GAME },
        Made { name: "a host clock at ten", host_s: 10.0, clock_us: 0, reads: NEW_GAME },
        Made { name: "under a millisecond is dropped", host_s: 0.0, clock_us: 999, reads: NEW_GAME },
        Made { name: "a second", host_s: 0.0, clock_us: 1_000_000, reads: (450_381, 3_295_000) },
        Made { name: "the microseconds below a millisecond dropped", host_s: 0.0, clock_us: 1_999_999, reads: (450_381, 3_294_001) },
        Made { name: "a day's clock is a day before", host_s: 0.0, clock_us: DAY_MS * 1000, reads: (450_380, 3_296_000) },
        Made { name: "a clock past the time of day borrows a day", host_s: 0.0, clock_us: 3_296_001_000, reads: (450_380, DAY - 1) },
        Made { name: "vanilla's menu on a machine up 99.6 hours", host_s: 0.0, clock_us: 358_445_523_000, reads: (450_331, 4_850_477) },
    ];
    assert_eq!(
        clock(&bare_world()),
        NEW_GAME,
        "a new game's world, made at a clock of zero"
    );
    for row in rows {
        let mut w = bare_world();
        frame(&mut w, row.host_s);
        made_timer(&mut w, row.clock_us);
        assert_eq!(clock(&w), row.reads, "{}", row.name);
    }
}

#[derive(Debug)]
struct Loaded {
    name: &'static str,
    host_s: f64,
    saved: (i32, i32),
    reads: (i32, i32),
}

/// When a save's load sets the world timer, the world timer shall immediately read the saved day and milliseconds,
/// whatever the host's clock, a day's milliseconds or more carried and below zero borrowed. [`WorldTimer::Load`
/// 0x00A36010, `SetWorldTime` 0x00A35A80, `WorldTime` 0x00A35AF0 at 0x00A35B60 and 0x00A35B70]
#[test]
fn a_loaded_world_timer_reads_the_saved_pair_at_once() {
    #[rustfmt::skip]
    let rows = [
        Loaded { name: "at a host clock of zero", host_s: 0.0, saved: (450_280, 5_610_030), reads: (450_280, 5_610_030) },
        Loaded { name: "at a host clock run on", host_s: 120.0, saved: (450_280, 5_610_030), reads: (450_280, 5_610_030) },
        Loaded { name: "at a host clock between milliseconds", host_s: 987.654_3, saved: (450_280, 5_610_030), reads: (450_280, 5_610_030) },
        Loaded { name: "at a fraction of a millisecond", host_s: SET_AT + 2f64.powi(-10), saved: (450_300, 5), reads: (450_300, 5) },
        Loaded { name: "a day's milliseconds and seven carry a day", host_s: 50.0, saved: (450_280, DAY + 7), reads: (450_281, 7) },
        Loaded { name: "a whole day's milliseconds is the next day at zero", host_s: 50.0, saved: (450_400, DAY), reads: (450_401, 0) },
        Loaded { name: "three days of milliseconds and nine", host_s: 50.0, saved: (450_400, 3 * DAY + 9), reads: (450_403, 9) },
        Loaded { name: "five below zero borrows a day", host_s: 50.0, saved: (450_280, -5), reads: (450_279, DAY - 5) },
        Loaded { name: "two days and five below zero", host_s: 50.0, saved: (450_400, -2 * DAY - 5), reads: (450_397, DAY - 5) },
    ];
    for row in rows {
        let mut w = bare_world();
        frame(&mut w, row.host_s);
        loaded_clock(&mut w, row.saved.0, row.saved.1, 0.0);
        assert_eq!(clock(&w), row.reads, "{}", row.name);
        frame(&mut w, row.host_s + 2.0);
        let (day, ms) = row.reads;
        let on = (day as i64 * DAY_MS + ms as i64 + 2_000).div_euclid(DAY_MS);
        let on_ms = (day as i64 * DAY_MS + ms as i64 + 2_000).rem_euclid(DAY_MS);
        assert_eq!(clock(&w), (on as i32, on_ms as i32), "{}: two seconds on", row.name);
    }
}

/// What stops the clocks in a row.
#[derive(Clone, Copy, Debug)]
enum Stop {
    /// A cut's hold (`GameModeCutscene::Enter` 0x00692980).
    Hold,
    /// The game's pause (`CClientExoApp::SetPaused` 0x005D6740).
    Pause,
    /// `SetWorldClocksStopped` asked directly.
    Direct,
    /// The cutscene mode entered by the controller's switch.
    CutsceneMode,
}

/// The clocks stopped or started by `stop`.
fn stopped_by(w: &mut World, stop: Stop, on: bool) {
    match stop {
        Stop::Hold => hold(w, on),
        Stop::Pause => assert!(pause(w, on)),
        Stop::Direct => stop_clocks(w, on),
        Stop::CutsceneMode => switch_mode(w, if on { GameMode::Cutscene } else { GameMode::Explore }),
    }
}

#[derive(Debug)]
struct Stands {
    name: &'static str,
    stop: Stop,
    stopped_at_s: f64,
    asked_twice: bool,
    reads: (i32, i32),
}

/// While the clocks are stopped, the world timer shall read what it read when they stopped, however long the host's
/// clock runs; a second stop changes nothing. [`WorldTimer::Freeze` 0x00A35DE0 (0x00A35DE6), `WorldTime` 0x00A35AF0 at
/// 0x00A35AFB, `SetWorldClocksStopped` 0x005D5540]
#[test]
fn the_world_timer_stands_while_the_clocks_are_stopped() {
    #[rustfmt::skip]
    let rows = [
        Stands { name: "a cut's hold", stop: Stop::Hold, stopped_at_s: 2.5, asked_twice: false, reads: (450_300, 1_002_500) },
        Stands { name: "the pause", stop: Stop::Pause, stopped_at_s: 1.0, asked_twice: false, reads: (450_300, 1_001_000) },
        Stands { name: "the stop asked directly", stop: Stop::Direct, stopped_at_s: 2.5, asked_twice: false, reads: (450_300, 1_002_500) },
        Stands { name: "the cutscene mode", stop: Stop::CutsceneMode, stopped_at_s: 0.0, asked_twice: false, reads: (450_300, 1_000_000) },
        Stands { name: "a second hold keeps the first's reading", stop: Stop::Hold, stopped_at_s: 0.0, asked_twice: true, reads: (450_300, 1_000_000) },
        Stands { name: "a second direct stop keeps the first's reading", stop: Stop::Direct, stopped_at_s: 0.0, asked_twice: true, reads: (450_300, 1_000_000) },
    ];
    for row in rows {
        let mut w = started(Start::Loaded(450_300, 1_000_000));
        frame(&mut w, SET_AT + row.stopped_at_s);
        stopped_by(&mut w, row.stop, true);
        if row.asked_twice {
            frame(&mut w, SET_AT + 40.0);
            stopped_by(&mut w, row.stop, true);
        }
        for host in [SET_AT + 50.0, 200.0, 3_700.0, 10_000.0] {
            frame(&mut w, host);
            assert_eq!(clock(&w), row.reads, "{} at {host}", row.name);
        }
    }
}

#[derive(Debug)]
struct Started {
    name: &'static str,
    stop: Option<Stop>,
    stopped_at_s: f64,
    started_at_s: f64,
    reads: (i32, i32),
}

/// When the clocks start again, the world timer shall immediately read what it read when they stopped, the time stopped
/// not counted, and run on from it; starting clocks that run changes nothing. [`WorldTimer::Unfreeze` 0x00A35E20 at
/// 0x005D559B (0x00A35E23), `SetWorldTime` 0x00A35A80]
#[test]
fn the_world_timer_goes_on_from_its_stop_when_the_clocks_start() {
    #[rustfmt::skip]
    let rows = [
        Started { name: "a cut's hold of ten minutes", stop: Some(Stop::Hold), stopped_at_s: 1.0, started_at_s: 501.0, reads: (450_300, 1_001_000) },
        Started { name: "a cut's hold of an hour", stop: Some(Stop::Hold), stopped_at_s: 2.0, started_at_s: 3_602.0, reads: (450_300, 1_002_000) },
        Started { name: "the pause", stop: Some(Stop::Pause), stopped_at_s: 1.0, started_at_s: 60.0, reads: (450_300, 1_001_000) },
        Started { name: "the stop asked directly", stop: Some(Stop::Direct), stopped_at_s: 1.0, started_at_s: 501.0, reads: (450_300, 1_001_000) },
        Started { name: "the cutscene mode's four seconds", stop: Some(Stop::CutsceneMode), stopped_at_s: 0.0, started_at_s: 4.0, reads: (450_300, 1_000_000) },
        Started { name: "clocks never stopped", stop: None, stopped_at_s: 0.0, started_at_s: 5.0, reads: (450_300, 1_005_000) },
    ];
    for row in rows {
        let mut w = started(Start::Loaded(450_300, 1_000_000));
        frame(&mut w, SET_AT + row.stopped_at_s);
        let stop = row.stop.unwrap_or(Stop::Hold);
        if row.stop.is_some() {
            stopped_by(&mut w, stop, true);
        }
        frame(&mut w, SET_AT + row.started_at_s);
        stopped_by(&mut w, stop, false);
        assert_eq!(clock(&w), row.reads, "{}", row.name);
        frame(&mut w, SET_AT + row.started_at_s + 3.0);
        assert_eq!(
            clock(&w),
            (row.reads.0, row.reads.1 + 3_000),
            "{}: three seconds on",
            row.name
        );
    }
}

#[derive(Debug)]
struct SetStopped {
    name: &'static str,
    stop: Stop,
    set: (i32, i32),
    stopped_reads: (i32, i32),
    two_seconds_after: (i32, i32),
}

/// If the world timer is set while the clocks are stopped, then the world timer shall read the pair set, as it is, until
/// they start, and run on from that pair after. [`SetWorldTime` 0x00A35A80 at 0x00A35AD5 and 0x00A35AE0, `WorldTime`
/// 0x00A35AF0 at 0x00A35AFB, `Unfreeze` 0x00A35E20; a load under `UpdateGameLoad`'s pause 0x006C76F0]
#[test]
fn a_time_set_while_the_clocks_are_stopped_is_where_they_start_from() {
    #[rustfmt::skip]
    let rows = [
        SetStopped { name: "a load under the load's pause", stop: Stop::Pause, set: (450_280, 5_610_030), stopped_reads: (450_280, 5_610_030), two_seconds_after: (450_280, 5_612_030) },
        SetStopped { name: "a load in a cut", stop: Stop::Hold, set: (450_310, 7), stopped_reads: (450_310, 7), two_seconds_after: (450_310, 2_007) },
        SetStopped { name: "milliseconds below zero read as set", stop: Stop::Hold, set: (450_400, -5), stopped_reads: (450_400, -5), two_seconds_after: (450_400, 1_995) },
        SetStopped { name: "a day's milliseconds and seven read as set", stop: Stop::Hold, set: (450_400, DAY + 7), stopped_reads: (450_400, DAY + 7), two_seconds_after: (450_401, 2_007) },
    ];
    for row in rows {
        let mut w = started(Start::Loaded(450_300, 1_000_000));
        stopped_by(&mut w, row.stop, true);
        frame(&mut w, SET_AT + 50.0);
        loaded_clock(&mut w, row.set.0, row.set.1, 0.0);
        frame(&mut w, SET_AT + 70.0);
        assert_eq!(clock(&w), row.stopped_reads, "{}", row.name);
        stopped_by(&mut w, row.stop, false);
        frame(&mut w, SET_AT + 72.0);
        assert_eq!(clock(&w), row.two_seconds_after, "{}", row.name);
    }
}

/// When the clocks stop or start, the world timer shall immediately tell the animation manager to pause or to go on.
/// [`SetWorldClocksStopped` 0x005D5540, `SetPaused` through slot 0x14 at 0x005D55AD; `SetPaused` 0x005D6740 at 0x005D67D7]
#[test]
fn the_animation_manager_is_told_when_the_clocks_stop_or_start() {
    for stop in [Stop::Direct, Stop::Pause] {
        let mut w = started(Start::Loaded(450_300, 1_000_000));
        assert!(!animation_paused(&w), "{stop:?}: running");
        stopped_by(&mut w, stop, true);
        assert!(animation_paused(&w), "{stop:?}: stopped");
        stopped_by(&mut w, stop, false);
        assert!(!animation_paused(&w), "{stop:?}: started");
    }
}

/// What a row of the one-state requirement does after the clocks are set going.
#[derive(Clone, Copy, Debug)]
enum OneState {
    /// Stopped, the manager unpaused by a direct call, stopped again.
    StopTwice,
    /// Stopped, started, the manager paused by a direct call, started again.
    StartTwice,
    /// A cut's hold (whose enter unpauses the manager), then the game paused.
    PauseInACut,
    /// The game paused, then a hold let go that was never taken (a switch to a mode other than the cut's leave).
    UnheldUnderAPause,
}

#[derive(Debug)]
struct OneStateRow {
    name: &'static str,
    case: OneState,
    animation_paused: bool,
    reads_after_three_s: (i32, i32),
}

/// When the clocks are asked to stop or start as they already are, the world timer shall change nothing, the kept
/// reading nor the animation manager's pause; a pause and a cut's hold are one state. [`SetWorldClocksStopped`
/// 0x005D5540 (0x005D5548, the app's +0x100 at 0x005D55EB), the cut's enter 0x00692B17 and 0x00692B29]
#[test]
fn a_stop_or_start_of_clocks_already_so_changes_nothing() {
    #[rustfmt::skip]
    let rows = [
        OneStateRow { name: "a second stop", case: OneState::StopTwice, animation_paused: false, reads_after_three_s: (450_300, 1_000_000) },
        OneStateRow { name: "a second start", case: OneState::StartTwice, animation_paused: true, reads_after_three_s: (450_300, 1_003_000) },
        OneStateRow { name: "a pause in a held cut", case: OneState::PauseInACut, animation_paused: false, reads_after_three_s: (450_300, 1_000_000) },
        OneStateRow { name: "a hold let go that was not taken, under a pause", case: OneState::UnheldUnderAPause, animation_paused: true, reads_after_three_s: (450_300, 1_000_000) },
    ];
    for row in rows {
        let mut w = started(Start::Loaded(450_300, 1_000_000));
        match row.case {
            OneState::StopTwice => {
                stop_clocks(&mut w, true);
                set_animation_paused(&mut w, false);
                stop_clocks(&mut w, true);
            }
            OneState::StartTwice => {
                stop_clocks(&mut w, true);
                stop_clocks(&mut w, false);
                set_animation_paused(&mut w, true);
                stop_clocks(&mut w, false);
            }
            OneState::PauseInACut => {
                hold(&mut w, true);
                assert!(pause(&mut w, true));
            }
            OneState::UnheldUnderAPause => {
                assert!(pause(&mut w, true));
                hold(&mut w, false);
            }
        }
        assert_eq!(animation_paused(&w), row.animation_paused, "{}", row.name);
        frame(&mut w, SET_AT + 3.0);
        assert_eq!(clock(&w), row.reads_after_three_s, "{}", row.name);
    }
}

/// If the game is paused while a cut holds the clocks, then at the cut's leave the world timer shall start the clocks
/// though the game stays paused, and the later unpause shall change nothing of them. [`SetWorldClocksStopped`
/// 0x005D5540, one state at the app's +0x100; the cut's leave 0x00692450 at 0x006925F5; `SetPaused` 0x005D6740]
#[test]
fn a_cuts_leave_starts_the_clocks_under_a_pause_taken_in_it() {
    let mut w = started(Start::Loaded(450_300, 1_000_000));
    hold(&mut w, true);
    assert!(pause(&mut w, true));
    hold(&mut w, false);
    assert!(paused(&w), "the game stays paused");
    frame(&mut w, SET_AT + 3.0);
    assert_eq!(clock(&w), (450_300, 1_003_000), "the clocks run under the pause");
    set_animation_paused(&mut w, true);
    assert!(pause(&mut w, false));
    assert!(animation_paused(&w), "the unpause is no change of the clocks");
}

/// If the game is paused and unpaused while a cut holds the clocks, then the unpause shall start the clocks and the world
/// timer run on though the cut still holds the world: the pause and the hold are one state, which the unpause clears.
/// [`CClientExoApp::SetPaused` 0x005D6740 hands every change to `SetWorldClocksStopped` 0x005D5540 (0x005D67D7), which
/// tests only the app's +0x100 and thaws the timer (`Unfreeze` 0x00A35E20); the world timer's `Advance` 0x00A35A10]
#[test]
fn an_unpause_in_a_held_cut_starts_the_clocks() {
    let mut w = started(Start::Loaded(450_300, 1_000_000));
    hold(&mut w, true);
    assert!(pause(&mut w, true));
    frame(&mut w, SET_AT + 10.0);
    assert_eq!(clock(&w), (450_300, 1_000_000), "held and paused: the timer stands");
    assert!(pause(&mut w, false));
    assert!(world_held(&w), "the cut still holds the world");
    frame(&mut w, SET_AT + 13.0);
    assert_eq!(clock(&w), (450_300, 1_003_000), "unpaused in the cut: three seconds on");
}

#[derive(Debug)]
struct Played {
    name: &'static str,
    loaded_played: Option<f64>,
    held: bool,
    run_s: f64,
    whole_seconds: i64,
}

/// While a cut holds the clocks, the world timer shall leave the time played running: GetPlayTime counts on with the
/// host's clock from what a load set. [`SetWorldClocksStopped` 0x005D5540; `CCPlayer::ResetPlayTime` 0x0069D2B0,
/// `GetPlayTime` 0x0069D340]
#[test]
fn a_cut_does_not_stop_the_time_played() {
    #[rustfmt::skip]
    let rows = [
        Played { name: "a new game in a cut", loaded_played: None, held: true, run_s: 4.0, whole_seconds: SET_AT as i64 + 4 },
        Played { name: "a new game running", loaded_played: None, held: false, run_s: 4.0, whole_seconds: SET_AT as i64 + 4 },
        Played { name: "a load's time played, held", loaded_played: Some(4_241.0), held: true, run_s: 10.5, whole_seconds: 4_251 },
        Played { name: "a load's time played, running", loaded_played: Some(4_241.0), held: false, run_s: 10.5, whole_seconds: 4_251 },
    ];
    for row in rows {
        let mut w = bare_world();
        frame(&mut w, SET_AT);
        if let Some(seconds) = row.loaded_played {
            loaded_clock(&mut w, 450_280, 5_610_030, seconds);
            assert_eq!(played(&w) as i64, seconds as i64, "{}: at the load", row.name);
        }
        hold(&mut w, row.held);
        frame(&mut w, SET_AT + row.run_s);
        assert_eq!(played(&w) as i64, row.whole_seconds, "{}", row.name);
    }
}

#[derive(Debug)]
struct Step {
    name: &'static str,
    readings: &'static [(i32, i32)],
    steps: &'static [u32],
}

/// When an object's update steps its own timer, the world timer shall give the milliseconds since its last step: 0 at
/// the first, whole days dropped, and 0 where the reading is now earlier. [`ObjectTimer::Update` 0x006FA1D0 (0x006FA211,
/// 0x006FA252), `SubtractTimes` 0x00A35ED0 (0x00A35EEF), `CompareTimes` 0x00A35BE0]
#[test]
fn an_objects_timer_steps_by_the_milliseconds_since_its_last_step() {
    #[rustfmt::skip]
    let rows = [
        Step { name: "the first only stamps", readings: &[(10, 1_000), (10, 1_300)], steps: &[0, 300] },
        Step { name: "since the stamp, stamped again", readings: &[(10, 1_000), (10, 1_250), (10, 1_250), (10, 2_000)], steps: &[0, 250, 0, 750] },
        Step { name: "whole days drop out", readings: &[(10, 1_000), (12, 1_500), (13, 1_500)], steps: &[0, 500, 0] },
        Step { name: "past midnight borrows a day", readings: &[(13, DAY - 100), (14, 50)], steps: &[0, 150] },
        Step { name: "the end of a day and the start of the next", readings: &[(4, DAY - 1), (5, 0)], steps: &[0, 1] },
        Step { name: "a day and four milliseconds on", readings: &[(5, DAY - 1), (7, 3)], steps: &[0, 4] },
        Step { name: "an earlier reading gives 0 and stamps, and the next day counts from it", readings: &[(10, 5_000), (10, 4_000), (10, 4_100), (11, 0), (10, 9_000)], steps: &[0, 0, 100, 7_195_900, 0] },
        Step { name: "an earlier day gives 0", readings: &[(5, 100), (5, 50), (4, 7_000), (4, 7_010)], steps: &[0, 0, 0, 10] },
        Step { name: "the menu's timer to a save: the gap vanilla measured", readings: &[(450_331, 4_766_930), (450_379, 2_047_577)], steps: &[0, 4_480_647] },
        Step { name: "the app's made timer to a save", readings: &[(450_331, 4_850_477), (450_379, 2_047_577)], steps: &[0, 4_397_100] },
        Step { name: "the day before, later in its day", readings: &[(450_378, 5_000_000), (450_379, 2_047_577)], steps: &[0, 4_247_577] },
        Step { name: "a session run on past the save gives 0", readings: &[(450_379, 2_120_000), (450_379, 2_047_577)], steps: &[0, 0] },
        Step { name: "two days on at the same time of day", readings: &[(450_379, 2_047_577), (450_381, 2_047_577)], steps: &[0, 0] },
    ];
    for row in rows {
        let mut w = bare_world();
        let module = w.module();
        let p = object(&mut w, module, ObjectType::Placeable, "p", Vec3::ZERO);
        let steps: Vec<u32> = row
            .readings
            .iter()
            .map(|&(day, ms)| {
                loaded_clock(&mut w, day, ms, 0.0);
                // The object's own timer stepped as its update steps it (`ObjectTimer::Update` 0x006FA1D0).
                w.update_object_timer(p);
                w.activity(p).expect("the object").timer.step_ms()
            })
            .collect();
        assert_eq!(steps, row.steps, "{}", row.name);
    }
}

#[derive(Debug)]
struct PauseAsk {
    name: &'static str,
    training: i32,
    paused_before: bool,
    ask: bool,
    answer: bool,
    paused_after: bool,
}

/// If an unpause is asked while a training mode is set, then the world timer shall immediately refuse it: SetPaused
/// answers 0 and the game stays paused; every other ask is made and answers 1. [`CClientExoApp::SetPaused` 0x005D6740:
/// 0x005D6757, 0x005D6780..0x005D67AF]
#[test]
fn a_training_mode_refuses_an_unpause() {
    #[rustfmt::skip]
    let rows = [
        PauseAsk { name: "an unpause in a training mode", training: 1, paused_before: true, ask: false, answer: false, paused_after: true },
        PauseAsk { name: "a pause in a training mode", training: 2, paused_before: false, ask: true, answer: true, paused_after: true },
        PauseAsk { name: "an unpause outside training", training: 0, paused_before: true, ask: false, answer: true, paused_after: false },
        PauseAsk { name: "a pause outside training", training: 0, paused_before: false, ask: true, answer: true, paused_after: true },
        PauseAsk { name: "an unpause of a running game", training: 1, paused_before: false, ask: false, answer: true, paused_after: false },
    ];
    for row in rows {
        let mut w = bare_world();
        if row.paused_before {
            assert!(pause(&mut w, true));
        }
        training(&mut w, row.training);
        assert_eq!(pause(&mut w, row.ask), row.answer, "{}", row.name);
        assert_eq!(paused(&w), row.paused_after, "{}", row.name);
    }
}

/// When the game is unpaused, the world timer shall immediately clear the tutorial control's pause byte, in every game
/// mode, and change no other field of the control. [`SetPaused` 0x005D6740, `GameModeController::OnPausedChanged`
/// 0x006402F0 (slot +0x3C at 0x006402FC), `GameMode::OnPausedChanged` 0x006946E0, the clear 0x007CD350]
#[test]
fn an_unpause_clears_the_tutorial_controls_pause_in_every_mode() {
    for mode in [
        GameMode::Explore,
        GameMode::Combat,
        GameMode::Dead,
        GameMode::Gui,
        GameMode::Dialog,
        GameMode::Cutscene,
        GameMode::FlyCam,
        GameMode::Fixed,
        GameMode::Pregame,
        GameMode::Loading,
        GameMode::Movie,
        GameMode::CharGen,
        GameMode::PartyPicker,
    ] {
        let mut w = bare_world();
        in_mode(&mut w, mode);
        assert!(pause(&mut w, true));
        set_tutorial_paused(&mut w, true);
        w.interface_mut().tutorials.enabled = false;
        w.interface_mut().tutorials.show = false;
        let entries = tutorial_control(&w).entries.len();
        assert!(pause(&mut w, false), "{mode:?}");
        assert!(!tutorial_paused(&w), "{mode:?}");
        let t = tutorial_control(&w);
        assert!(
            !t.enabled && !t.show && t.waiting.is_none(),
            "{mode:?}: the rest as it was"
        );
        assert_eq!(t.entries.len(), entries, "{mode:?}");
    }
}

#[derive(Debug)]
struct Kept {
    name: &'static str,
    paused_before: bool,
    training: i32,
    ask: bool,
}

/// If SetPaused is a pause, a refused unpause or no change, then the world timer shall leave the tutorial control's pause
/// byte set. [`SetPaused` 0x005D6740: 0x005D6757, 0x005D6780; `GameMode::OnPausedChanged` 0x006946E0 clears it on an
/// unpause alone]
#[test]
fn only_an_unpause_made_clears_the_tutorial_controls_pause() {
    let rows = [
        Kept {
            name: "a pause",
            paused_before: false,
            training: 0,
            ask: true,
        },
        Kept {
            name: "an unpause a training mode refuses",
            paused_before: true,
            training: 1,
            ask: false,
        },
        Kept {
            name: "an unpause of a running game",
            paused_before: false,
            training: 0,
            ask: false,
        },
    ];
    for row in rows {
        let mut w = bare_world();
        if row.paused_before {
            assert!(pause(&mut w, true));
        }
        set_tutorial_paused(&mut w, true);
        training(&mut w, row.training);
        pause(&mut w, row.ask);
        assert!(tutorial_paused(&w), "{}", row.name);
    }
}

/// When the controller switches into the cutscene mode, the world timer shall immediately stop the clocks, which explore
/// does not. [`GameModeCutscene::Enter` 0x00692980, `SetWorldClocksStopped(1)` at 0x00692B17]
#[test]
fn the_cutscene_modes_enter_stops_the_clocks() {
    let mut w = bare_world();
    switch_mode(&mut w, GameMode::Explore);
    assert!(!world_held(&w), "explore");
    switch_mode(&mut w, GameMode::Cutscene);
    assert!(world_held(&w), "the cut");
    assert_eq!(mode(&w), GameMode::Cutscene);
}

#[derive(Debug)]
struct Leave {
    name: &'static str,
    conversation_waits: bool,
    after: GameMode,
}

/// When the cutscene mode is left, the world timer shall start the clocks after the cut's end script, which runs in mode
/// 5 with the clocks stopped, whatever mode follows. [`GameModeCutscene::Leave` 0x00692450: the end script at 0x006925E9,
/// then `SetWorldClocksStopped(0)` at 0x006925F5]
#[test]
fn the_cutscene_modes_leave_starts_the_clocks_after_its_end_script() {
    let rows = [
        Leave {
            name: "to explore",
            conversation_waits: false,
            after: GameMode::Explore,
        },
        Leave {
            name: "to a conversation waiting",
            conversation_waits: true,
            after: GameMode::Dialog,
        },
    ];
    for row in rows {
        let mut w = bare_world();
        switch_mode(&mut w, GameMode::Explore);
        switch_mode(&mut w, GameMode::Cutscene);
        if row.conversation_waits {
            ask_conversation(&mut w);
        }
        assert!(world_held(&w), "{}: the end script's mode is held", row.name);
        assert_eq!(
            mode(&w),
            GameMode::Cutscene,
            "{}: the end script runs in mode 5",
            row.name
        );
        end_cutscene(&mut w);
        assert!(!world_held(&w), "{}", row.name);
        assert_eq!(mode(&w), row.after, "{}", row.name);
    }
}
