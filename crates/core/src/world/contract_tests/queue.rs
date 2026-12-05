//! The AI master's event queue: what it accepts, when an event is due and where it goes among those due with it, which
//! frames drain it and how much, what a delivery at once does, an event no object answers, and the queue's save and load.

use super::*;
use crate::gui::GameMode;
use crate::world::state::timer::DAY_MS;

/// A day of the world timer in milliseconds, as an `i32` reading holds it.
const DAY: i32 = DAY_MS as i32;
/// A day of the world timer in seconds of the host's clock.
const DAY_S: f64 = (DAY_MS / 1000) as f64;
/// The engine's id of a script's event (`SignalEvent` 0x00657E40, `DelayEvent` 0x00657F30 queue type 10).
const SCRIPT: i32 = 10;
/// The engine's id 0x18 a save holds with its data (`CCCreature::EventHandler` 0x006A25C0 at 0x006A2633).
const LOCATION: i32 = 0x18;
/// The destroy `DestroyObject` queues (0xB, `CCObject::ForScript_DestroyObject` 0x00696A60).
const DESTROY: i32 = 0xB;
/// The plain ids a save's load keeps without data (`CAIEvent::ReadFromSave` 0x0079C0C0, its cases at 0x0079C0F0).
const KEPT_PLAIN: [i32; 7] = [6, 7, 0xB, 0xC, 0xD, 0x10, 0x1B];
/// The ids a save's load keeps with their script event (the same switch's cases 10 and 0x18).
const KEPT_WITH_DATA: [i32; 2] = [SCRIPT, LOCATION];
/// An object a row's events are queued to, which the tests need not make.
const TO: u32 = 42;
/// The creator of a row's queued events.
const CREATOR: u32 = 5;
/// The caller and the object of a row's saved records.
const CALLER: u32 = 41;
/// A script event's struct in a row's saved records names this script.
const SAVED_SCRIPT: &str = "gen00pt_test";

/// One step of a row: an event put on the queue by an engine caller at the host's `now`, or a save's record loaded.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// `AddEventDeltaTime` at the host's `now` (seconds), with the delay's days and milliseconds, an event of `kind`.
    Put(f64, i32, i32, i32),
    /// A save's record of id 10 due (day, ms) holding an event of `kind`.
    Saved(i32, (i32, i32)),
    /// A save's record of `id` due (day, ms) from [`CALLER`] to [`TO`], with its script event of `kind` for ids 10 and
    /// 0x18.
    Record(i32, (i32, i32), i32),
}
use Step::{Put, Record, Saved};

/// A world whose timer reads day 0 at 0 ms at the host's clock of 0, so a host second is a thousand of its milliseconds,
/// with `steps` made in order.
fn made(steps: &[Step]) -> World {
    let mut w = bare_world();
    loaded_clock(&mut w, 0, 0, 0.0);
    take(&mut w, steps);
    w
}

/// `steps` made in order on `w`.
fn take(w: &mut World, steps: &[Step]) {
    for &step in steps {
        match step {
            Put(now, days, ms, kind) => {
                frame(w, now);
                assert!(queue_event(w, TO, (days, ms), script_event(kind, CREATOR, TO), None));
            }
            Saved(kind, due) => {
                let data = saved_data(kind, CREATOR, TO, SAVED_SCRIPT);
                load_queue(w, vec![saved_event(due, CALLER, TO, SCRIPT, Some(data))]);
            }
            Record(id, due, kind) => {
                let data = KEPT_WITH_DATA
                    .contains(&id)
                    .then(|| saved_data(kind, CREATOR, TO, SAVED_SCRIPT));
                load_queue(w, vec![saved_event(due, CALLER, TO, id, data)]);
            }
        }
    }
}

#[derive(Debug)]
struct Refused {
    name: &'static str,
    delay: (i32, i32),
    queued: bool,
}

/// If an engine caller queues an event with milliseconds not below a day's, then the AI master shall immediately refuse
/// it: AddEventDeltaTime answers 0, nothing is queued and the queue stays as it was. [`AIMaster::AddEventDeltaTime`
/// 0x0064ACE0 at 0x0064AD32, `WorldTimer::AddTime` 0x00A35B90 at 0x00A35BA2; the client's 0x0064A230 at 0x0064A280]
#[test]
fn milliseconds_of_a_day_or_more_are_refused() {
    let rows = [
        Refused {
            name: "a day's milliseconds",
            delay: (0, DAY),
            queued: false,
        },
        Refused {
            name: "three days and a day's milliseconds and one",
            delay: (3, DAY + 1),
            queued: false,
        },
        Refused {
            name: "two days and a day's milliseconds and five",
            delay: (2, DAY + 5),
            queued: false,
        },
        Refused {
            name: "the largest count, a day back",
            delay: (-1, i32::MAX),
            queued: false,
        },
        Refused {
            name: "a day less a millisecond",
            delay: (0, DAY - 1),
            queued: true,
        },
        Refused {
            name: "a millisecond back",
            delay: (0, -1),
            queued: true,
        },
        Refused {
            name: "none",
            delay: (0, 0),
            queued: true,
        },
        Refused {
            name: "two days and ten milliseconds",
            delay: (2, 10),
            queued: true,
        },
    ];
    for row in rows {
        let mut w = made(&[Put(0.0, 0, 100, 1)]);
        assert_eq!(queue_kind(&mut w, row.delay, 2), row.queued, "{}", row.name);
        let expected: &[i32] = if row.queued { &[1, 2] } else { &[1] };
        let mut kinds = waiting_kinds(&w);
        kinds.sort_unstable();
        assert_eq!(kinds, expected, "{}", row.name);
    }
}

#[derive(Debug)]
struct DueAt {
    name: &'static str,
    clock: (i32, i32),
    delay: (i32, i32),
    due: (i32, i32),
}

/// When an engine caller queues an event, the AI master shall immediately file it due the world timer's reading plus the
/// delay's days and milliseconds, a day carried where the milliseconds reach one. [`AIMaster::AddEventDeltaTime`
/// 0x0064ACE0, `WorldTime` 0x00A35AF0, `WorldTimer::AddTime` 0x00A35B90 (0x00A35BAD..0x00A35BB9)]
#[test]
fn a_queued_event_is_due_its_delay_after_the_world_timers_reading() {
    #[rustfmt::skip]
    let rows = [
        DueAt { name: "a day and half a second", clock: (450_300, 10_000), delay: (1, 500), due: (450_301, 10_500) },
        DueAt { name: "no delay", clock: (450_300, 10_000), delay: (0, 0), due: (450_300, 10_000) },
        DueAt { name: "half a second back", clock: (450_300, 10_000), delay: (0, -500), due: (450_300, 9_500) },
        DueAt { name: "a second back to the day's start", clock: (10, 1_000), delay: (0, -1_000), due: (10, 0) },
        DueAt { name: "a day less a millisecond", clock: (450_300, 2_000), delay: (0, DAY - 1), due: (450_301, 1_999) },
        DueAt { name: "four days and a day less a millisecond", clock: (450_300, 2_000), delay: (4, DAY - 1), due: (450_305, 1_999) },
        DueAt { name: "before midnight", clock: (10, DAY - 100), delay: (0, 50), due: (10, DAY - 50) },
        DueAt { name: "across midnight", clock: (10, DAY - 100), delay: (0, 500), due: (11, 400) },
        DueAt { name: "further across midnight", clock: (10, DAY - 100), delay: (0, 900), due: (11, 800) },
        DueAt { name: "a day and a carry", clock: (10, DAY - 100), delay: (1, 500), due: (12, 400) },
        DueAt { name: "two days and a carry", clock: (3, DAY - 200), delay: (2, 700), due: (6, 500) },
        DueAt { name: "short of midnight", clock: (3, DAY - 200), delay: (0, 100), due: (3, DAY - 100) },
    ];
    for row in rows {
        let mut w = bare_world();
        frame(&mut w, 50.0);
        loaded_clock(&mut w, row.clock.0, row.clock.1, 0.0);
        assert!(queue_kind(&mut w, row.delay, 1), "{}", row.name);
        assert_eq!(written(&w)[0].due, row.due, "{}", row.name);
    }
}

#[derive(Debug)]
struct Delay {
    name: &'static str,
    seconds: f32,
    delay_ms: i64,
}

/// When a script's DelayEvent gives a delay in seconds, the AI master shall immediately file the event due that many
/// whole days and truncated milliseconds later, a negative count none. [`ScriptCommand::DELAYEVENT` 0x00657F30,
/// `SecondsToDays` 0x00A35D80, `SecondsToDayMilliseconds` 0x00A35CF0 (0x00A35CFF, 0x00A35D45, 0x00A35D68)]
#[test]
fn delay_event_files_the_event_its_seconds_later() {
    let day = DAY_MS;
    #[rustfmt::skip]
    let rows = [
        Delay { name: "none", seconds: 0.0, delay_ms: 0 },
        Delay { name: "half a second", seconds: 0.5, delay_ms: 500 },
        Delay { name: "a second and a half", seconds: 1.5, delay_ms: 1_500 },
        Delay { name: "under a millisecond is none", seconds: 0.000_976_562_5, delay_ms: 0 },
        Delay { name: "a second and under a millisecond", seconds: 1.000_976_6, delay_ms: 1_000 },
        Delay { name: "half a second short of a day", seconds: 7_199.5, delay_ms: 7_199_500 },
        Delay { name: "exactly a day", seconds: 7_200.0, delay_ms: day },
        Delay { name: "a day and half a second", seconds: 7_200.5, delay_ms: day + 500 },
        Delay { name: "a day and a second", seconds: 7_201.0, delay_ms: day + 1_000 },
        Delay { name: "a day and nearly another", seconds: 14_399.75, delay_ms: day + 7_199_750 },
        Delay { name: "exactly two days", seconds: 14_400.0, delay_ms: 2 * day },
        Delay { name: "two days and more", seconds: 20_000.0, delay_ms: 2 * day + 5_600_000 },
        Delay { name: "exactly ten days", seconds: 72_000.0, delay_ms: 10 * day },
        Delay { name: "ten days and a quarter second more", seconds: 72_100.25, delay_ms: 10 * day + 100_250 },
        Delay { name: "a million seconds", seconds: 1_000_000.0, delay_ms: 138 * day + 6_400_000 },
        Delay { name: "2^30 seconds, each day's rest rounded to a float", seconds: 1_073_741_824.0, delay_ms: 149_463 * day + 4_960_000 },
        Delay { name: "three seconds back is none", seconds: -3.0, delay_ms: 0 },
        Delay { name: "half a second back is none", seconds: -0.5, delay_ms: 0 },
        Delay { name: "a day back is none", seconds: -7_200.0, delay_ms: 0 },
        Delay { name: "minus infinity is none", seconds: f32::NEG_INFINITY, delay_ms: 0 },
        Delay { name: "minus zero is none", seconds: -0.0, delay_ms: 0 },
        // The indefinite (-2^31) added to the time of day as an unsigned count is not below a day's: the timer carries
        // a day and keeps the count less a day's milliseconds, 32 bits wide, so the pair filed reads 2^31 ms on.
        Delay { name: "a NaN is the truncation's indefinite, carried as an unsigned count", seconds: f32::NAN, delay_ms: -i64::from(i32::MIN) },
    ];
    /// The world timer's reading when the script runs, far enough on that the NaN's delay back stays within it.
    const CLOCK: (i32, i32) = (1_000, 0);
    for row in rows {
        let mut w = bare_world();
        loaded_clock(&mut w, CLOCK.0, CLOCK.1, 0.0);
        let hero = w.hero();
        let event = event_cell(&mut w, 0);
        let args = [Value::Float(row.seconds), Value::Object(hero), event];
        call(&mut w, hero, crate::scripting::commands::names::DELAY_EVENT, &args);
        let (day, ms) = written(&w)[0].due;
        let since = (i64::from(day) - i64::from(CLOCK.0)) * DAY_MS + i64::from(ms) - i64::from(CLOCK.1);
        assert_eq!(since, row.delay_ms, "{}", row.name);
    }
}

#[derive(Debug)]
struct Insert {
    name: &'static str,
    steps: &'static [Step],
    order: &'static [i32],
}

/// When an engine caller queues an event, the AI master shall immediately put it, if its delay has 0 ms, behind every
/// event due by its time, and else in front of every event due from its time on. [`AddEventDeltaTime` 0x0064ACE0 at
/// 0x0064AD56, `AddEventNow` 0x0064A630, `AddEventLater` 0x0064A740, `CompareTimes` 0x00A35BE0; the client's
/// 0x00649E40, 0x00649FA0]
#[test]
fn a_queued_event_goes_behind_or_in_front_of_those_due_with_it() {
    #[rustfmt::skip]
    let rows = [
        Insert { name: "no delay goes behind its time, in the order queued", steps: &[Put(0.0, 1, 0, 1), Put(0.0, 1, 0, 2), Put(0.0, 1, 0, 3), Put(0.0, 0, 0, 4), Put(0.0, 0, 0, 5)], order: &[4, 5, 1, 2, 3] },
        Insert { name: "three with no delay in the order queued", steps: &[Put(10.0, 0, 0, 1), Put(10.0, 0, 0, 2), Put(10.0, 0, 0, 3), Put(10.0, 0, 1_000, 4), Put(10.0, 0, 1_000, 5), Put(10.0, 0, 500, 6)], order: &[1, 2, 3, 6, 5, 4] },
        Insert { name: "a delay goes in front of its time, newest first", steps: &[Put(1.0, 0, 500, 1), Put(1.0, 0, 500, 2), Put(1.0, 0, -100, 3), Put(1.0, 0, -100, 4)], order: &[4, 3, 2, 1] },
        Insert { name: "both ends of one time", steps: &[Put(1.0, 0, 0, 1), Put(0.5, 0, 500, 2), Put(1.0, 0, 0, 3)], order: &[2, 1, 3] },
        Insert { name: "a delay newest first, then no delay oldest first", steps: &[Put(20.0, 0, 0, 10), Put(20.0, 0, 2_000, 11), Put(20.0, 0, 2_000, 12), Put(20.0, 0, 0, 13)], order: &[10, 13, 12, 11] },
        Insert { name: "delays newest first", steps: &[Put(10.0, 0, 2_000, 1), Put(10.0, 0, 2_000, 2), Put(10.0, 0, 1_000, 3)], order: &[3, 2, 1] },
        Insert { name: "the earlier delay first", steps: &[Put(30.0, 0, 1_000, 20), Put(30.0, 0, 1_000, 21), Put(30.0, 0, 0, 22)], order: &[22, 21, 20] },
        Insert { name: "no delay at a later time goes behind a delay queued before for it", steps: &[Put(31.0, 0, 2_000, 30), Put(33.0, 0, 0, 31), Put(33.0, 0, 1_000, 32), Put(33.0, 0, 0, 33)], order: &[30, 31, 33, 32] },
        Insert { name: "no delay a day on goes behind an earlier delay", steps: &[Put(DAY_S - 1.0, 0, 1_000, 1), Put(0.0, 1, 0, 2), Put(0.0, 1, 0, 3)], order: &[1, 2, 3] },
        Insert { name: "the client's: other milliseconds in front of their time", steps: &[Put(3.0, 0, 0, 1), Put(2.0, 0, 1_000, 2), Put(4.0, 0, -1_000, 3)], order: &[3, 2, 1] },
        Insert { name: "no delay by days alone", steps: &[Put(0.0, 2, 0, 1), Put(0.0, 3, 0, 2), Put(0.0, 1, 0, 3)], order: &[3, 1, 2] },
        Insert { name: "no delay behind every event due with it", steps: &[Put(1.0, 0, 1_000, 1), Put(2.0, 0, 0, 2), Put(1.5, 0, 500, 3), Put(3.0, 0, 0, 4), Put(2.0, 0, 0, 5)], order: &[3, 1, 2, 5, 4] },
        Insert { name: "a delay in front of every event due with it", steps: &[Put(1.0, 0, 0, 1), Put(2.0, 0, 0, 2), Put(1.0, 0, 1_000, 3), Put(1.0, 0, 1_000, 4), Put(3.0, 0, 0, 5)], order: &[1, 4, 3, 2, 5] },
        Insert { name: "delays from the back", steps: &[Put(0.0, 0, 2_000, 1), Put(0.0, 0, 3_000, 2), Put(0.0, 0, 1_000, 3), Put(0.0, 0, 2_500, 4)], order: &[3, 1, 4, 2] },
        Insert { name: "no delay: before the first later from the front of a loaded queue", steps: &[Saved(1, (0, 2_000)), Saved(2, (0, 6_000)), Saved(3, (0, 1_000)), Saved(4, (0, 8_000)), Put(4.0, 0, 0, 5)], order: &[1, 5, 2, 3, 4] },
        Insert { name: "no delay: the earlier one behind the first later passed by", steps: &[Saved(1, (0, 1_000)), Saved(2, (0, 5_000)), Saved(3, (0, 2_000)), Put(3.0, 0, 0, 4)], order: &[1, 4, 2, 3] },
        Insert { name: "no delay appended where none is later", steps: &[Put(7.0, 0, 0, 1), Saved(2, (0, 6_000)), Saved(3, (0, 2_000)), Put(7.0, 0, 0, 4)], order: &[1, 2, 3, 4] },
        Insert { name: "no delay appended past a loaded tail", steps: &[Put(4.0, 0, 0, 1), Saved(2, (0, 3_000)), Saved(3, (0, 1_000)), Put(4.0, 0, 0, 4)], order: &[1, 2, 3, 4] },
        Insert { name: "no delay behind a loaded one due with it", steps: &[Put(0.5, 0, 500, 1), Put(1.0, 0, 0, 2), Put(1.0, 0, 0, 3), Saved(4, (0, 1_000)), Saved(5, (0, 9_000)), Put(1.0, 0, 0, 6)], order: &[1, 2, 3, 4, 6, 5] },
        Insert { name: "a delay: after the first earlier from the back of a loaded queue", steps: &[Saved(1, (0, 7_000)), Saved(2, (0, 1_000)), Saved(3, (0, 6_000)), Saved(4, (0, 9_000)), Put(3.0, 0, 1_000, 5)], order: &[1, 2, 5, 3, 4] },
        Insert { name: "a delay: the later one before the first earlier passed by", steps: &[Saved(1, (0, 5_000)), Saved(2, (0, 1_000)), Saved(3, (0, 4_000)), Put(2.5, 0, 500, 4)], order: &[1, 2, 4, 3] },
        Insert { name: "a delay to the front where none is earlier", steps: &[Put(0.0, 0, 500, 1), Saved(2, (0, 4_000)), Saved(3, (0, 8_000)), Put(0.0, 0, 200, 4)], order: &[4, 1, 2, 3] },
        Insert { name: "a delay to the front of a loaded later one", steps: &[Put(0.0, 0, 3_000, 1), Saved(2, (0, 5_000)), Put(2.0, 0, 1_000, 3)], order: &[3, 1, 2] },
        Insert { name: "a delay in front of a loaded and a queued one due with it", steps: &[Saved(5, (0, 200)), Put(1.0, 0, 0, 6), Put(0.5, 0, 500, 1), Put(0.5, 0, 500, 2)], order: &[5, 2, 1, 6] },
        Insert { name: "no delay compares the day first", steps: &[Put(0.0, 1, 100, 1), Put(DAY_S - 1.0, 0, 0, 2), Put(DAY_S + 0.05, 0, 0, 3), Put(DAY_S + 0.2, 0, 0, 4)], order: &[2, 3, 1, 4] },
        Insert { name: "a delay compares the day first", steps: &[Put(0.0, 1, 100, 1), Put(DAY_S - 2.0, 0, 1_000, 2), Put(DAY_S, 0, 50, 3), Put(DAY_S, 0, 200, 4)], order: &[2, 3, 1, 4] },
    ];
    for row in rows {
        let w = made(row.steps);
        assert_eq!(waiting_kinds(&w), row.order, "{}", row.name);
    }
}

#[derive(Debug)]
struct Delivered {
    name: &'static str,
    steps: &'static [Step],
    at_s: f64,
    delivered: &'static [i32],
    left: &'static [i32],
}

/// When the AI master drains its queue, it shall immediately deliver the front while it is due (at or before the world
/// timer's reading, day first), so a due event behind one not yet due waits. [`AIMaster::UpdateState` 0x0064AE30,
/// `EventPending` 0x0064A850 (0x0064A894), `PopEvent` 0x0064A8A0; the client's `IsFrontEventDue` 0x006499D0,
/// `PopFrontEvent` 0x00649A20; `CompareTimes` 0x00A35BE0]
#[test]
fn the_drain_delivers_from_the_front_while_it_is_due() {
    #[rustfmt::skip]
    let rows = [
        Delivered { name: "an empty queue delivers nothing", steps: &[], at_s: 5.0, delivered: &[], left: &[] },
        Delivered { name: "a front earlier than now", steps: &[Saved(1, (0, 2_000))], at_s: 3.0, delivered: &[1], left: &[] },
        Delivered { name: "a front due exactly now", steps: &[Put(1.0, 0, 1_000, 1)], at_s: 2.0, delivered: &[1], left: &[] },
        Delivered { name: "a loaded front due exactly now", steps: &[Saved(1, (0, 4_000))], at_s: 4.0, delivered: &[1], left: &[] },
        Delivered { name: "a front later than now waits", steps: &[Put(1.0, 0, 1_000, 1)], at_s: 1.5, delivered: &[], left: &[1] },
        Delivered { name: "a front a millisecond later waits", steps: &[Saved(1, (0, 4_000))], at_s: 3.999, delivered: &[], left: &[1] },
        Delivered { name: "every due one in turn", steps: &[Saved(1, (0, 1_000)), Saved(2, (0, 2_000))], at_s: 10.0, delivered: &[1, 2], left: &[] },
        Delivered { name: "one at a time, those behind in their order", steps: &[Saved(1, (0, 1_000)), Saved(2, (0, 1_000)), Saved(3, (0, 1_000))], at_s: 2.0, delivered: &[1, 2, 3], left: &[] },
        Delivered { name: "a due event behind a later front waits", steps: &[Saved(1, (0, 5_000)), Saved(2, (0, 1_000))], at_s: 2.0, delivered: &[], left: &[1, 2] },
        Delivered { name: "a due event behind a front not yet due waits", steps: &[Saved(1, (0, 8_000)), Saved(2, (0, 0))], at_s: 7.0, delivered: &[], left: &[1, 2] },
        Delivered { name: "both go once the front is due", steps: &[Saved(1, (0, 5_000)), Saved(2, (0, 1_000))], at_s: 5.0, delivered: &[1, 2], left: &[] },
        Delivered { name: "the front first though the one behind is earlier", steps: &[Saved(1, (0, 2_000)), Saved(2, (0, 1_000))], at_s: 3.0, delivered: &[1, 2], left: &[] },
        Delivered { name: "late on day 0, before either", steps: &[Put(DAY_S - 2.0, 0, 1_000, 1), Put(DAY_S, 0, 100, 2)], at_s: DAY_S - 1.5, delivered: &[], left: &[1, 2] },
        Delivered { name: "early on day 1, the day before's is due", steps: &[Put(DAY_S - 2.0, 0, 1_000, 1), Put(DAY_S, 0, 100, 2)], at_s: DAY_S + 0.05, delivered: &[1], left: &[2] },
        Delivered { name: "day 1's at its time", steps: &[Put(DAY_S - 2.0, 0, 1_000, 1), Put(DAY_S, 0, 100, 2)], at_s: DAY_S + 0.1, delivered: &[1, 2], left: &[] },
        Delivered { name: "a loaded day 0's due early on day 1", steps: &[Saved(1, (0, DAY - 1_000)), Saved(2, (1, 500))], at_s: DAY_S + 0.1, delivered: &[1], left: &[2] },
        Delivered { name: "a loaded day 1's not due late on day 0", steps: &[Saved(1, (0, DAY - 1_000)), Saved(2, (1, 500))], at_s: DAY_S - 2.0, delivered: &[], left: &[1, 2] },
        Delivered { name: "earliest first, then the insert's order", steps: &[Put(10.0, 0, 0, 1), Put(10.0, 0, 0, 2), Put(10.0, 0, 0, 3), Put(10.0, 0, 1_000, 4), Put(10.0, 0, 1_000, 5), Put(10.0, 0, 500, 6)], at_s: 11.0, delivered: &[1, 2, 3, 6, 5, 4], left: &[] },
    ];
    for row in rows {
        let mut w = made(row.steps);
        frame(&mut w, row.at_s);
        let delivered: Vec<i32> = due(&mut w).into_iter().map(|(_, kind, _)| kind).collect();
        assert_eq!(delivered, row.delivered, "{}", row.name);
        assert_eq!(waiting_kinds(&w), row.left, "{}", row.name);
    }
}

/// When two events are due in the same millisecond of the world timer, the AI master shall hold them due together,
/// whatever fraction of a millisecond the clock stood at when each was queued: an `AddEventLater` event goes in front of
/// one already queued for that millisecond, an `AddEventNow` event behind it, and each is due once the timer's
/// millisecond reaches its own. [`AIMaster::AddEventDeltaTime` 0x0064ACE0 keys an event by `WorldTime` 0x00A35AF0's
/// whole (day, ms) plus its delay (`WorldTimer::AddTime` 0x00A35B90); `AddEventLater` 0x0064A740, `AddEventNow`
/// 0x0064A630 and `EventPending` 0x0064A850 compare those pairs (`CompareTimes` 0x00A35BE0); `Advance` 0x00A35A10
/// truncates the clock to whole microseconds and `WorldTime` to whole milliseconds]
#[test]
fn events_due_in_one_millisecond_are_due_together() {
    #[rustfmt::skip]
    let inserts = [
        Insert { name: "a delay in front of one queued for its millisecond a fraction earlier", steps: &[Put(1.0, 0, 1_000, 1), Put(1.0006, 0, 1_000, 2)], order: &[2, 1] },
        Insert { name: "no delay behind one due in its millisecond, queued at a fraction past it", steps: &[Put(1.0006, 0, 1_000, 1), Put(2.0, 0, 0, 2)], order: &[1, 2] },
    ];
    for row in inserts {
        let w = made(row.steps);
        assert_eq!(waiting_kinds(&w), row.order, "{}", row.name);
    }
    #[rustfmt::skip]
    let drains = [
        Delivered { name: "due at its millisecond, though queued at a fraction past one", steps: &[Put(1.0006, 0, 1_000, 1)], at_s: 2.0, delivered: &[1], left: &[] },
        Delivered { name: "not due in the millisecond before", steps: &[Put(1.0006, 0, 1_000, 1)], at_s: 1.9999, delivered: &[], left: &[1] },
    ];
    for row in drains {
        let mut w = made(row.steps);
        frame(&mut w, row.at_s);
        let delivered: Vec<i32> = due(&mut w).into_iter().map(|(_, kind, _)| kind).collect();
        assert_eq!(delivered, row.delivered, "{}", row.name);
        assert_eq!(waiting_kinds(&w), row.left, "{}", row.name);
    }
}

/// When an engine caller queues an event whose delay takes the world timer's time of day below 0, the AI master shall
/// immediately file it the day after with its milliseconds still below 0, a time it orders against no other: the event
/// goes to the very front and is due at once; an event queued later with other milliseconds, and nothing earlier behind
/// it, goes in front of it and holds it back until due itself; one with no delay goes behind it. A save's record whose
/// milliseconds are outside a day is taken so too. [`WorldTimer::AddTime` 0x00A35B90 (the unsigned carry,
/// 0x00A35BB1..0x00A35BB9), `CompareTimes` 0x00A35BE0 (its range test answers -2), `AddEventLater` 0x0064A740 (stops
/// at -1 alone, else `PushFront` at 0x0064A82E), `AddEventNow` 0x0064A630 (stops at 1 alone), `EventPending`
/// 0x0064A850 (`SETLE`)]
#[test]
fn an_event_timed_outside_the_day_is_ordered_against_no_other() {
    /// Fixture: a delay that takes the time of day below 0 from the second the rows queue at, ms.
    const BELOW: i32 = -5_000;
    #[rustfmt::skip]
    let inserts = [
        Insert { name: "to the very front, past one timed earlier still", steps: &[Put(1.0, 0, BELOW - 1_000, 1), Put(1.0, 0, BELOW, 2)], order: &[2, 1] },
        Insert { name: "a later delay with nothing earlier behind it goes in front", steps: &[Put(1.0, 0, BELOW, 1), Put(1.0, 0, 3_000, 2)], order: &[2, 1] },
        Insert { name: "a later delay stops behind an earlier event past it", steps: &[Put(1.0, 0, BELOW, 1), Put(1.0, 0, 0, 2), Put(1.0, 0, 3_000, 3)], order: &[1, 2, 3] },
        Insert { name: "no delay goes behind it", steps: &[Put(1.0, 0, BELOW, 1), Put(1.0, 0, 0, 2)], order: &[1, 2] },
    ];
    for row in inserts {
        let w = made(row.steps);
        assert_eq!(waiting_kinds(&w), row.order, "{}", row.name);
    }
    #[rustfmt::skip]
    let drains = [
        Delivered { name: "due at once", steps: &[Put(1.0, 0, BELOW, 1)], at_s: 1.0, delivered: &[1], left: &[] },
        Delivered { name: "held back by the later delay in front of it", steps: &[Put(1.0, 0, BELOW, 1), Put(1.0, 0, 3_000, 2)], at_s: 3.5, delivered: &[], left: &[2, 1] },
        Delivered { name: "both once that one is due", steps: &[Put(1.0, 0, BELOW, 1), Put(1.0, 0, 3_000, 2)], at_s: 4.0, delivered: &[2, 1], left: &[] },
        Delivered { name: "a save's record a day's milliseconds and more is due though days on", steps: &[Saved(1, (5, DAY + 10))], at_s: 1.0, delivered: &[1], left: &[] },
        Delivered { name: "a save's record below 0 is due", steps: &[Saved(1, (0, -5))], at_s: 0.0, delivered: &[1], left: &[] },
    ];
    for row in drains {
        let mut w = made(row.steps);
        frame(&mut w, row.at_s);
        let delivered: Vec<i32> = due(&mut w).into_iter().map(|(_, kind, _)| kind).collect();
        assert_eq!(delivered, row.delivered, "{}", row.name);
        assert_eq!(waiting_kinds(&w), row.left, "{}", row.name);
    }
    // The pair a save writes: the day after, the milliseconds the sum less a day's.
    let w = made(&[Put(1.0, 0, BELOW, 1)]);
    assert_eq!(written(&w)[0].due, (1, 1_000 + BELOW - DAY));
    let w = made(&[Saved(1, (5, DAY + 10))]);
    assert_eq!(written(&w)[0].due, (5, DAY + 10), "a record read so is written as read");
}

#[derive(Debug)]
struct AsGiven {
    name: &'static str,
    to_placeable: bool,
    delay_ms: i32,
}

/// When a queued event falls due, the AI master shall hand it as queued to the object it was queued to, whatever its
/// target field: its type, creator, target, ints and script. [`AddEventNow` 0x0064A630 and `AddEventLater` 0x0064A740
/// (node +0xC..+0x18), `ProcessEvent` 0x0064A8C0; `CCPlaceable::EventHandler` 0x0074D030 at 0x0074D08B]
#[test]
fn a_due_event_is_handed_as_queued_to_its_object() {
    let rows = [
        AsGiven {
            name: "to the hero, two seconds on",
            to_placeable: false,
            delay_ms: 2_000,
        },
        AsGiven {
            name: "to the hero, no delay",
            to_placeable: false,
            delay_ms: 0,
        },
        AsGiven {
            name: "to a placeable, as to any object",
            to_placeable: true,
            delay_ms: 0,
        },
    ];
    for row in rows {
        let mut w = made(&[]);
        let to = if row.to_placeable {
            let module = w.module();
            object(&mut w, module, ObjectType::Placeable, "p", Vec3::ZERO)
        } else {
            w.hero()
        };
        let mut event = script_event(1001, 7, 8);
        event.data.set_ints(vec![1, 2]);
        assert!(
            queue_event(&mut w, to, (0, row.delay_ms), event, Some("s")),
            "{}",
            row.name
        );
        if row.delay_ms > 0 {
            assert!(next_due(&mut w).is_none(), "{}: not due yet", row.name);
            frame(&mut w, f64::from(row.delay_ms) / 1000.0);
        }
        let (got, q) = next_due(&mut w).expect("due");
        assert_eq!(got, to, "{}", row.name);
        assert_eq!(
            (q.event.kind, q.event.creator, q.event.target),
            (1001, 7, 8),
            "{}",
            row.name
        );
        assert_eq!(q.event.data.ints(), [1, 2], "{}", row.name);
        assert_eq!(q.script.as_deref(), Some("s"), "{}", row.name);
    }
}

/// A frame that does not drain, by what holds it.
#[derive(Clone, Copy, Debug)]
enum NoDrain {
    /// A cut holds the clocks.
    Held,
    /// The game is paused.
    Paused,
    /// A mode that does not run the world (a movie).
    Movie,
}

/// What a row puts on the queue for now.
#[derive(Clone, Copy, Debug)]
enum Waits {
    /// A script's event through `AddEventDeltaTime(0, 0, ..)`.
    Queued,
    /// The engine's SPAWN for now.
    Spawn,
    /// A save's event, its due time the world timer's reading.
    Loaded,
}

#[derive(Debug)]
struct Gate {
    name: &'static str,
    held_by: NoDrain,
    waits: Waits,
}

/// If the frame does not drain (the clocks stopped by a pause or a cut, or a mode that does not run the world), then
/// the AI master shall deliver no queued event until a frame that drains. [`AIMaster::UpdateObjects` 0x0064B010 at
/// 0x0064B01C, `GameModeController::Update` 0x00641F90 at 0x00641FA8, `AIMaster::Load` 0x0064AAD0]
#[test]
fn a_frame_that_does_not_drain_delivers_nothing_queued() {
    let rows = [
        Gate {
            name: "a cut's hold, a script's event",
            held_by: NoDrain::Held,
            waits: Waits::Queued,
        },
        Gate {
            name: "the pause, a script's event",
            held_by: NoDrain::Paused,
            waits: Waits::Queued,
        },
        Gate {
            name: "a movie, the engine's SPAWN",
            held_by: NoDrain::Movie,
            waits: Waits::Spawn,
        },
        Gate {
            name: "a movie, a save's event already due",
            held_by: NoDrain::Movie,
            waits: Waits::Loaded,
        },
        Gate {
            name: "a cut's hold, a save's event already due",
            held_by: NoDrain::Held,
            waits: Waits::Loaded,
        },
    ];
    for row in rows {
        let mut w = bare_world();
        drain(&mut w);
        match row.waits {
            Waits::Queued => assert!(queue_kind(&mut w, (0, 0), 100)),
            Waits::Spawn => assert!(queue_kind(&mut w, (0, 0), crate::scripting::events::SPAWN)),
            Waits::Loaded => {
                let hero = w.hero();
                let (data, now) = (saved_data(100, hero, hero, SAVED_SCRIPT), clock(&w));
                load_queue(&mut w, vec![saved_event(now, hero, hero, SCRIPT, Some(data))]);
            }
        }
        match row.held_by {
            NoDrain::Held => hold(&mut w, true),
            NoDrain::Paused => assert!(pause(&mut w, true)),
            NoDrain::Movie => in_mode(&mut w, GameMode::Movie),
        }
        drain(&mut w);
        assert_eq!(queued(&w), 1, "{}: waits", row.name);
        match row.held_by {
            NoDrain::Held => hold(&mut w, false),
            NoDrain::Paused => assert!(pause(&mut w, false)),
            NoDrain::Movie => in_mode(&mut w, GameMode::Explore),
        }
        drain(&mut w);
        assert_eq!(queued(&w), 0, "{}: delivered by the next frame that drains", row.name);
    }
}

/// While a conversation plays, the AI master shall go on delivering what falls due: the dialogue mode holds no clock.
/// [`GameModeController::Update` 0x00641F90 at 0x00641FA8 (the dialogue mode runs the world), the dialogue never calls
/// `SetWorldClocksStopped` 0x005D5540]
#[test]
fn a_conversation_holds_no_queued_event() {
    let mut w = made(&[]);
    frame(&mut w, 10.0);
    switch_mode(&mut w, GameMode::Dialog);
    assert!(!world_held(&w));
    assert!(queue_kind(&mut w, (0, 1_000), 2));
    frame(&mut w, 11.0);
    let delivered: Vec<i32> = due(&mut w).into_iter().map(|(_, kind, _)| kind).collect();
    assert_eq!(delivered, [2]);
}

/// While a cut holds the clocks, the AI master shall time a delay from the frozen reading, so the event falls due its
/// whole delay after the cut's leave, after any due earlier. [`AddEventDeltaTime` 0x0064ACE0 with `WorldTime` 0x00A35AF0
/// frozen at 0x00A35AFB; the cut's enter 0x00692B17 and leave 0x006925F5]
#[test]
fn a_delay_queued_in_a_cut_counts_from_its_frozen_time() {
    let mut w = made(&[]);
    frame(&mut w, 10.0);
    assert!(queue_kind(&mut w, (0, 1_000), 1));
    switch_mode(&mut w, GameMode::Cutscene);
    assert!(queue_kind(&mut w, (0, 0), 2));
    assert!(queue_kind(&mut w, (0, 2_000), 4));
    frame(&mut w, 20.0);
    switch_mode(&mut w, GameMode::Explore);
    let delivered = |w: &mut World| -> Vec<i32> { due(w).into_iter().map(|(_, kind, _)| kind).collect() };
    frame(&mut w, 20.5);
    assert_eq!(delivered(&mut w), [2], "the one due at the frozen time");
    frame(&mut w, 21.0);
    assert_eq!(delivered(&mut w), [1], "the one due a second after the cut began");
    frame(&mut w, 21.9);
    assert!(delivered(&mut w).is_empty(), "not before its whole delay");
    frame(&mut w, 22.0);
    assert_eq!(delivered(&mut w), [4]);
}

#[derive(Debug)]
struct AtOnce {
    name: &'static str,
    mode: GameMode,
    paused: bool,
    held: bool,
}

/// When an engine call delivers an event at once, the AI master shall run the target's handler inside the call in every
/// mode, paused or held, and leave nothing for the queue. [`AIMaster::DeliverNow` 0x0064AD80; the switch's event 60 at
/// 0x00641F72 in `GameModeController::SwitchMode` 0x00641D30]
#[test]
fn a_delivery_at_once_is_made_inside_the_call_and_never_queued() {
    let rows = [
        AtOnce {
            name: "the switch to the dead mode",
            mode: GameMode::Dead,
            paused: false,
            held: false,
        },
        AtOnce {
            name: "the switch to a movie",
            mode: GameMode::Movie,
            paused: false,
            held: false,
        },
        AtOnce {
            name: "the switch to the party picker",
            mode: GameMode::PartyPicker,
            paused: false,
            held: false,
        },
        AtOnce {
            name: "the switch to the dead mode while paused",
            mode: GameMode::Dead,
            paused: true,
            held: false,
        },
        AtOnce {
            name: "the switch to explore in a held cut",
            mode: GameMode::Explore,
            paused: false,
            held: true,
        },
    ];
    for row in rows {
        let mut w = bare_world();
        drain(&mut w);
        if row.paused {
            assert!(pause(&mut w, true));
        }
        if row.held {
            hold(&mut w, true);
        }
        assert!(queue_kind(&mut w, (0, 0), 100));
        ask_mode(&mut w, row.mode);
        frame(&mut w, 1.0);
        assert_eq!(mode(&w), row.mode, "{}", row.name);
        deliver_now(&mut w, 101);
        assert_eq!(waiting_kinds(&w), [100], "{}: only what was queued waits", row.name);
    }
}

/// abi_base as the paused-queueing test reads it: every ability in condition group 7.
static ABILITIES: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[(crate::TABLE_ABILITIES, "Condition_Group", crate::test_support::ANY, 7)],
    ..crate::test_support::Tables::NONE
};

/// While the game is paused, when a use of an ability is queued to a creature in a mode of the same condition group, the
/// object shall immediately run the creature's script for the mode's switch-off. [`CCObject::QueueCommand` 0x0073CD10,
/// `CheckModalAbilities` called at 0x0073CEF3, `SwitchModalAbilityOff` 0x006B9970, `AIMaster::DeliverNow` 0x0064AD80]
#[test]
fn a_queued_abilitys_modal_check_runs_in_a_pause() {
    /// The ability ordered and the mode in force, two rows of abi_base.
    const ORDERED: i32 = 1;
    const MODE: i32 = 2;
    let mut w = bare_world();
    let hero = w.hero();
    let asked = install_asked(&mut w, Some(&ABILITIES));
    with_script(&mut w, hero, "hero_core");
    in_modes(&mut w, hero, &[MODE]);
    assert!(pause(&mut w, true));
    asked.inner().0.clear();
    assert!(queue_use_ability(&mut w, hero, ORDERED));
    assert_eq!(asked.inner().0, ["hero_core"]);
}

#[derive(Debug)]
struct Dropped {
    name: &'static str,
    id: i32,
    to_placeable: bool,
}

/// When a loaded plain event falls due, the AI master shall immediately free it and hand it to no script, the object it
/// goes to kept. [`ProcessEvent` 0x0064A8C0; `CCObject::EventHandler` 0x00698A50 (0x00698BA4); `CCPlaceable::EventHandler`
/// 0x0074D030; `CCItem::EventHandler` 0x00753B10 acts on 0x10 for an item alone]
#[test]
fn a_due_plain_event_is_freed_and_runs_no_script() {
    let rows = [
        Dropped {
            name: "an inventory event to the hero",
            id: 6,
            to_placeable: false,
        },
        Dropped {
            name: "an item's use of its stack to a placeable",
            id: 0x10,
            to_placeable: true,
        },
        Dropped {
            name: "id 0xC to the hero",
            id: 0xC,
            to_placeable: false,
        },
    ];
    for row in rows {
        let mut w = made(&[]);
        let to = if row.to_placeable {
            let module = w.module();
            object(&mut w, module, ObjectType::Placeable, "p", Vec3::ZERO)
        } else {
            w.hero()
        };
        load_queue(&mut w, vec![saved_event((0, 1_000), CALLER, to, row.id, None)]);
        frame(&mut w, 2.0);
        assert!(next_due(&mut w).is_none(), "{}: handed to no script", row.name);
        assert_eq!(queued(&w), 0, "{}: freed", row.name);
        assert!(exists(&w, to), "{}", row.name);
    }
}

/// When an event falls due whose object is gone, the AI master shall immediately take it off the queue and run nothing.
/// [`AIMaster::ProcessEvent` 0x0064A8C0 at 0x0064A9B5]
#[test]
fn an_event_for_an_object_that_is_gone_runs_nothing() {
    let mut w = bare_world();
    let module = w.module();
    let c = object(&mut w, module, ObjectType::Creature, "c", Vec3::ZERO);
    drain(&mut w);
    assert!(queue_event(&mut w, c, (0, 0), script_event(100, c, c), None));
    unloaded(&mut w, &[c]);
    let done = drain(&mut w);
    assert!(done.ran.is_empty());
    assert_eq!(queued(&w), 0);
}

#[derive(Debug)]
struct Budget {
    name: &'static str,
    count: usize,
    loading: bool,
    left_after_frames: &'static [usize],
}

/// When the drain's real time runs out, the AI master shall deliver the first due event and leave the rest to later
/// frames, unless loading or with more than 500 queued, when all due go. [`AIMaster::UpdateState` 0x0064AE30:
/// 0x0064AE33, 0x0064AE4A, the budget 1,000 + 100 x (queued / 10) us at 0x0064AE65..0x0064AE76]
#[test]
fn a_drain_out_of_time_delivers_one_event_a_frame() {
    let rows = [
        Budget {
            name: "three due, out of time",
            count: 3,
            loading: false,
            left_after_frames: &[2, 1, 0],
        },
        Budget {
            name: "the loading mode has no budget",
            count: 3,
            loading: true,
            left_after_frames: &[0],
        },
        Budget {
            name: "500 queued are still budgeted",
            count: 500,
            loading: false,
            left_after_frames: &[499],
        },
        Budget {
            name: "more than 500 queued: all due",
            count: 501,
            loading: false,
            left_after_frames: &[0],
        },
    ];
    for row in rows {
        let mut w = out_of_time(row.count, 100);
        if row.loading {
            loading(&mut w);
        }
        for &left in row.left_after_frames {
            drain(&mut w);
            assert_eq!(queued(&w), left, "{}", row.name);
        }
    }
}

#[derive(Debug)]
struct WriteOrder {
    name: &'static str,
    steps: &'static [Step],
    ids: &'static [i32],
}

/// When a save writes the queue, the AI master shall write one record an event, whatever its id, in the queue's order
/// from the front, a queue out of time order as it stands. [`AIMaster::WriteEventQueue` 0x0064A9D0 (0x0064AA11,
/// 0x0064AA22, 0x0064AA2D, 0x0064AAA7, 0x0064AAB5)]
#[test]
fn a_save_writes_every_queued_event_in_the_queues_order() {
    #[rustfmt::skip]
    let rows = [
        WriteOrder { name: "an empty queue writes none", steps: &[], ids: &[] },
        WriteOrder { name: "every id, two of one id among them", steps: &[Put(0.0, 0, 0, 1001), Record(6, (0, 1_000), 0), Record(LOCATION, (0, 2_000), 1004), Record(DESTROY, (0, 3_000), 0), Record(6, (0, 4_000), 0)], ids: &[SCRIPT, 6, LOCATION, DESTROY, 6] },
        WriteOrder { name: "a loaded queue out of time order, as it stands", steps: &[Record(6, (0, 9_000), 0), Record(LOCATION, (0, 4_000), 1004), Record(DESTROY, (0, 1_000), 0), Put(0.0, 0, 500, 1001)], ids: &[SCRIPT, 6, LOCATION, DESTROY] },
        WriteOrder { name: "by due time, the front first", steps: &[Put(10.0, 0, 2_000, 2), Put(10.0, 0, 1_000, 1), Put(10.0, 0, 3_000, 3)], ids: &[SCRIPT, SCRIPT, SCRIPT] },
    ];
    for row in rows {
        let w = made(row.steps);
        let ids: Vec<i32> = written(&w).into_iter().map(|e| e.id).collect();
        assert_eq!(ids, row.ids, "{}", row.name);
    }
    let w = made(&[Put(10.0, 0, 2_000, 2), Put(10.0, 0, 1_000, 1), Put(10.0, 0, 3_000, 3)]);
    assert_eq!(waiting_kinds(&w), [1, 2, 3], "the front first");
}

#[derive(Debug)]
struct WrittenRow {
    name: &'static str,
    clock: (i32, i32),
    steps: &'static [Step],
    written: Written,
}

/// When a save writes the queue, the AI master shall write each record's due time as it stands, its caller, object and
/// id, the script template for id 10 alone and data for ids 10 and 0x18 alone. [`CAIEvent::WriteToSave` 0x0079BF10,
/// `GetSaveStructType` 0x0079BDF0, `WriteBaseToSave` 0x0079BE40, `WriteToSaveWithData` 0x0079BED0]
#[test]
fn a_save_writes_each_events_time_caller_object_and_id() {
    #[rustfmt::skip]
    let rows = [
        WrittenRow { name: "a script's event two days on, its creator the caller", clock: (3, 1_000), steps: &[Put(0.0, 2, 250, 1001)], written: Written { id: SCRIPT, script_template: true, due: (5, 1_250), caller: CREATOR, target: TO, data: Some(1001) } },
        WrittenRow { name: "a loaded plain event past due keeps its past time", clock: (3, 1_000), steps: &[Record(6, (3, 500), 0)], written: Written { id: 6, script_template: false, due: (3, 500), caller: CALLER, target: TO, data: None } },
        WrittenRow { name: "a destroy, without data", clock: (3, 1_000), steps: &[Record(DESTROY, (3, 2_000), 0)], written: Written { id: DESTROY, script_template: false, due: (3, 2_000), caller: CALLER, target: TO, data: None } },
        WrittenRow { name: "id 0xD with the caller it was read with", clock: (3, 1_000), steps: &[Record(0xD, (3, 2_000), 0)], written: Written { id: 0xD, script_template: false, due: (3, 2_000), caller: CALLER, target: TO, data: None } },
        WrittenRow { name: "id 0x18 with its data, on the base template", clock: (3, 1_000), steps: &[Record(LOCATION, (3, 2_000), 1004)], written: Written { id: LOCATION, script_template: false, due: (3, 2_000), caller: CALLER, target: TO, data: Some(1004) } },
        WrittenRow { name: "a loaded script event with its caller, not its creator", clock: (3, 0), steps: &[Record(SCRIPT, (3, 9_000), 81)], written: Written { id: SCRIPT, script_template: true, due: (3, 9_000), caller: CALLER, target: TO, data: Some(81) } },
    ];
    for row in rows {
        let mut w = bare_world();
        loaded_clock(&mut w, row.clock.0, row.clock.1, 0.0);
        take(&mut w, row.steps);
        assert_eq!(written(&w), [row.written], "{}", row.name);
    }
}

/// When a save's queue is loaded, the AI master shall keep a record by its id alone: 6, 7, 0xB, 0xC, 0xD, 0x10 and 0x1B
/// without data, 10 and 0x18 with their event; any other is deleted. [`CAIEvent::ReadFromSave` 0x0079C0C0 (0x0079C0E4,
/// 0x0079C0F0, 0x0079C112), `AIMaster::Load` 0x0064AAD0 at 0x0064ABCD]
#[test]
fn a_loaded_record_is_kept_by_its_id_alone() {
    let ids = (-3..=0x30).chain([i32::MIN, i32::MAX]);
    for id in ids {
        for with_struct in [false, true] {
            let mut w = made(&[]);
            let data = with_struct.then(|| saved_data(81, CREATOR, TO, SAVED_SCRIPT));
            load_queue(&mut w, vec![saved_event((0, 2_000), CALLER, TO, id, data)]);
            let written: Vec<(i32, Option<i32>)> = written(&w).into_iter().map(|e| (e.id, e.data)).collect();
            let expected = if KEPT_PLAIN.contains(&id) {
                vec![(id, None)]
            } else if KEPT_WITH_DATA.contains(&id) {
                vec![(id, Some(if with_struct { 81 } else { 0 }))]
            } else {
                vec![]
            };
            assert_eq!(written, expected, "id {id}, struct {with_struct}");
        }
    }
    let mut w = made(&[Put(0.0, 0, 500, 1001)]);
    load_queue(&mut w, Vec::new());
    load_queue(&mut w, vec![saved_event((0, 0), TO, TO, 99, None)]);
    assert_eq!(
        queued(&w),
        1,
        "an empty list, or a deleted record, leaves the queue as it was"
    );
}

#[derive(Debug)]
struct LoadOrder {
    name: &'static str,
    clock: (i32, i32),
    steps: &'static [Step],
    dues: &'static [(i32, i32)],
}

/// When a save's queue is loaded, the AI master shall append each kept record behind what the queue holds, in file order,
/// due the day and milliseconds as read, not sorted. [`AIMaster::Load` 0x0064AAD0 (`PushBack` at 0x0064ABD9),
/// `CAIEvent::ReadBaseFromSave` 0x0079BF60 (fields 0x40F7, 0x40F8)]
#[test]
fn a_loaded_queue_is_appended_in_file_order_at_its_times() {
    #[rustfmt::skip]
    let rows = [
        LoadOrder { name: "behind a queued event, out of time order", clock: (3, 1_000), steps: &[Put(0.0, 0, 20_000, 1001), Record(6, (3, 9_000), 0), Record(6, (3, 2_000), 0), Record(6, (3, 5_000), 0)], dues: &[(3, 21_000), (3, 9_000), (3, 2_000), (3, 5_000)] },
        LoadOrder { name: "past and days on, kept as read", clock: (3, 1_000), steps: &[Record(6, (3, 500), 0), Record(6, (2, 0), 0), Record(6, (5, 1_250), 0)], dues: &[(3, 500), (2, 0), (5, 1_250)] },
        LoadOrder { name: "three days back and today", clock: (4, 3_000), steps: &[Record(7, (1, 7), 0), Record(7, (4, 2_500), 0)], dues: &[(1, 7), (4, 2_500)] },
        LoadOrder { name: "a later delay walks the loaded order as it stands", clock: (3, 0), steps: &[Record(6, (3, 9_000), 0), Record(6, (3, 2_000), 0), Put(0.0, 0, 5_000, 1001)], dues: &[(3, 9_000), (3, 2_000), (3, 5_000)] },
        LoadOrder { name: "every kept id in the file's order", clock: (3, 1_000), steps: &[Record(6, (3, 2_000), 0), Record(7, (3, 2_000), 0), Record(0xB, (3, 2_000), 0), Record(0xC, (3, 2_000), 0), Record(0xD, (3, 2_000), 0), Record(0x10, (3, 2_000), 0), Record(0x1B, (3, 2_000), 0), Record(SCRIPT, (3, 2_000), 81), Record(LOCATION, (3, 2_000), 81)], dues: &[(3, 2_000); 9] },
    ];
    for row in rows {
        let mut w = bare_world();
        loaded_clock(&mut w, row.clock.0, row.clock.1, 0.0);
        take(&mut w, row.steps);
        let dues: Vec<(i32, i32)> = written(&w).into_iter().map(|e| e.due).collect();
        assert_eq!(dues, row.dues, "{}", row.name);
    }
    let mut w = made(&[
        Record(6, (0, 2_000), 0),
        Record(SCRIPT, (0, 2_000), 81),
        Record(LOCATION, (0, 2_000), 81),
    ]);
    let ids: Vec<i32> = written(&w).into_iter().map(|e| e.id).collect();
    assert_eq!(ids, [6, SCRIPT, LOCATION]);
    frame(&mut w, 1.5);
    assert!(next_due(&mut w).is_none(), "due as read, two seconds into the day");
}

#[derive(Debug)]
struct LoadedFields {
    name: &'static str,
    id: i32,
    data: bool,
    to: u32,
    kind: i32,
    creator: u32,
    target: u32,
    script: Option<&'static str>,
}

/// When a save's queue is loaded, the AI master shall queue each kept record for its object with its caller as read, and
/// a record of id 10 or 0x18 with its event's type, creator, target, script and data as its struct holds them: a record
/// with no struct has the constructor's event, which names no creator and no target (the record's target is the queue
/// entry's alone). [`CAIEvent::ReadBaseFromSave` 0x0079BF60 (fields 0x40F9, 0x40FA), `ReadFromSaveWithData` 0x0079C000
/// (`new CScriptEvent()`, then 0x0079C02E, 0x0079C07F), `CScriptEvent::ReadFromSave` 0x0069CDC0]
#[test]
fn a_loaded_record_is_queued_for_its_object_with_its_event() {
    let invalid = crate::scripting::value::OBJECT_INVALID;
    #[rustfmt::skip]
    let rows = [
        LoadedFields { name: "a plain id, a struct beside it ignored", id: 6, data: true, to: TO, kind: 6, creator: CALLER, target: TO, script: None },
        LoadedFields { name: "a script event with its struct", id: SCRIPT, data: true, to: TO, kind: 81, creator: CREATOR, target: TO, script: Some(SAVED_SCRIPT) },
        LoadedFields { name: "id 0x18 with its struct", id: LOCATION, data: true, to: TO, kind: 81, creator: CREATOR, target: TO, script: Some(SAVED_SCRIPT) },
        LoadedFields { name: "a script event without a struct: the constructor's event", id: SCRIPT, data: false, to: TO, kind: 0, creator: invalid, target: invalid, script: None },
        LoadedFields { name: "id 0x18 without a struct", id: LOCATION, data: false, to: TO, kind: 0, creator: invalid, target: invalid, script: None },
    ];
    for row in rows {
        let mut w = made(&[]);
        let data = row.data.then(|| saved_data(81, CREATOR, TO, SAVED_SCRIPT));
        load_queue(&mut w, vec![saved_event((0, 2_000), CALLER, TO, row.id, data)]);
        let (to, event, script) = waiting_event(&w, 0);
        assert_eq!(to, row.to, "{}", row.name);
        assert_eq!(
            (event.kind, event.creator, event.target),
            (row.kind, row.creator, row.target),
            "{}",
            row.name
        );
        assert_eq!(script.as_deref(), row.script, "{}", row.name);
        let floats: &[f32] = if row.data && row.id != 6 { &[1.5] } else { &[] };
        assert_eq!(event.data.floats(), floats, "{}", row.name);
        assert_eq!(
            written(&w)[0].caller,
            CALLER,
            "{}: the caller read is written back",
            row.name
        );
    }
    let mut w = made(&[]);
    load_queue(
        &mut w,
        vec![
            saved_event((0, 0), invalid, invalid, 6, None),
            saved_event((-1, -5), 0, 0, SCRIPT, None),
        ],
    );
    assert_eq!(
        queued(&w),
        2,
        "any fields, an invalid object or a time before the day, are kept"
    );
}
