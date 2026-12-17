//! `EC::WorldTimer`, the world clock, with `ObjectTimer`, each holder's own step of it: the calendar functions, the
//! clock's reading and setting, the stop of the clocks and the pause, held in [`WorldClock`], a resource of its own.

use crate::world::World;
use bevy_ecs::change_detection::DetectChangesMut;

/// The real minutes a game hour lasts, the only count the world timer is ever given: the constructor's argument to
/// `SetMinutesPerHour` (`PUSH 0x5` at 0x00A35F5D in `EC::WorldTimer::WorldTimer` 0x00A35F30).
pub const MINUTES_PER_HOUR: u8 = 5;

/// The milliseconds a day has per minute of a game hour, 1,440,000 (`IMUL EAX,EAX,0x15f900` at 0x00A35E6A).
const DAY_MS_PER_HOUR_MINUTE: i32 = 0x15F900;

/// The seconds a day has per minute of a game hour, 1,440 (`IMUL EDX,EDX,0x5a0` at 0x00A35E70).
const DAY_SECONDS_PER_HOUR_MINUTE: i32 = 0x5A0;

/// The minutes an hour has when it is given none (`MOV dword ptr [ECX+0x48],0x1` at 0x00A35E5E).
const MINUTES_PER_HOUR_AT_LEAST: i32 = 1;

/// The world timer's hour and day lengths (`WorldTimer` +0x48, +0x4C and +0x50).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HourLength {
    /// The real minutes a game hour lasts (+0x48), never 0.
    pub minutes_per_hour: i32,
    /// A day in milliseconds (+0x4C).
    pub day_ms: i32,
    /// A day in seconds (+0x50).
    pub day_seconds: i32,
}

/// `EC::WorldTimer::SetMinutesPerHour` (0x00A35E50): a game hour of `minutes` real minutes, 0 counting as 1, and the
/// day's length from it: the minutes times 1,440,000 milliseconds and times 1,440 seconds.
pub const fn set_minutes_per_hour(minutes: u8) -> HourLength {
    let minutes_per_hour = if minutes == 0 {
        MINUTES_PER_HOUR_AT_LEAST
    } else {
        minutes as i32
    };
    HourLength {
        minutes_per_hour,
        day_ms: minutes_per_hour * DAY_MS_PER_HOUR_MINUTE,
        day_seconds: minutes_per_hour * DAY_SECONDS_PER_HOUR_MINUTE,
    }
}

/// The world timer's hour as its constructor sets it (`EC::WorldTimer::WorldTimer` 0x00A35F30, CALL 0x00A35F73), the
/// only time it is set.
pub const HOUR_LENGTH: HourLength = set_minutes_per_hour(MINUTES_PER_HOUR);

/// A day of the world timer in milliseconds: 5 x 1,440,000, set only by the constructor (`WorldTimer` +0x4C; DAOLib
/// dev/SAVES.md; the constructor 0x00A35F30, through `SetMinutesPerHour` 0x00A35E50). One game hour is 5 minutes.
pub const DAY_MS: i64 = HOUR_LENGTH.day_ms as i64;

/// A day of the world timer in seconds: the minutes an hour has (5, `SetMinutesPerHour` 0x00A35E50) times 1,440
/// (`WorldTimer` +0x50, the float the two conversions below divide by).
pub const DAY_SECONDS: f32 = HOUR_LENGTH.day_seconds as f32;

/// The milliseconds of a second the timer's conversions multiply by (the double 1000.0 at 0x00AEBC00).
const SECOND_MS_F: f64 = 1000.0;

/// What `_ftol2_sse` (0x008E34F0, `CVTTSD2SI` at 0x008E3505) answers for a NaN: the integer indefinite, 0x80000000.
const FTOL_INDEFINITE: i32 = i32::MIN;

/// The milliseconds into a day that `seconds` come to (`EC::WorldTimer::SecondsToDayMilliseconds` 0x00A35CF0): none for
/// a negative count (0x00A35CFF); otherwise the count less whole days, taken off one at a time as a float while a day
/// is not above what is left (0x00A35D1A, 0x00A35D3D and the loop to 0x00A35D54), times 1,000 and truncated. A count of
/// exactly one day is reduced to 0 (the tests let an equal count into the loop). A NaN is not negative and takes no day
/// off, so it answers the truncation's indefinite (0x00A35D68). An infinite count, or one so large that a day's
/// subtraction does not change it, never leaves the loop, as in the exe.
pub fn seconds_to_day_milliseconds(seconds: f32) -> i32 {
    if seconds < 0.0 {
        return 0;
    }
    let mut rest = seconds;
    while DAY_SECONDS <= rest {
        rest -= DAY_SECONDS;
    }
    if rest.is_nan() {
        return FTOL_INDEFINITE;
    }
    (f64::from(rest) * SECOND_MS_F) as i32
}

/// The whole days in `seconds` (`EC::WorldTimer::SecondsToDays` 0x00A35D80): days taken off one at a time, the rest
/// kept as a float, while a day is not above what is left (0x00A35D95, 0x00A35DB4 and the loop to 0x00A35DCE), counted.
/// An equal count enters the loop, so exactly one day's seconds is one day, as in [`seconds_to_day_milliseconds`]; a
/// count below a day, a negative one or a NaN is none. An infinite count, or one so large that a day's subtraction does
/// not change it, never leaves the loop, as in the exe.
pub fn seconds_to_days(seconds: f32) -> i32 {
    let mut days = 0;
    let mut rest = seconds;
    while DAY_SECONDS <= rest {
        rest -= DAY_SECONDS;
        days += 1;
    }
    days
}

/// The highest year `DayNumber` counts (`CMP EAX,0x7d00 / JA` at 0x00A35C44).
const DAY_NUMBER_LAST_YEAR: u32 = 0x7D00;
/// The days a year has (`IMUL EAX,EAX,0x150` at 0x00A35C4B).
const DAYS_PER_YEAR: i32 = 0x150;
/// The days a year past the last counts as, 1340 years' (`MOV EAX,0x6dec0` at 0x00A35C53).
const DAYS_OF_A_YEAR_PAST_THE_LAST: i32 = 0x6DEC0;
/// The months a year has, less one (`CMP EDX,0xb / JA` at 0x00A35C5F).
const LAST_MONTH_INDEX: u32 = 0xB;
/// The month index's first scale, x8 (`LEA EDX,[ECX*0x8 + 0x0]` at 0x00A35C67), less the index once (`SUB EDX,ECX` at
/// 0x00A35C6E): 7 a month.
const MONTH_INDEX_SCALE: i32 = 8;
/// The month index's second scale, x4 (`LEA EAX,[EAX + EDX*0x4]` at 0x00A35C70), on the 7 a month.
const MONTH_INDEX_SCALE_AFTER: i32 = 4;
/// The days a month has, 28: the month index x8, less it once, x4 (0x00A35C67-0x00A35C70).
const DAYS_PER_MONTH: i32 = (MONTH_INDEX_SCALE - 1) * MONTH_INDEX_SCALE_AFTER;
/// The days less one a day may count (`CMP EDX,0x1b / JA` at 0x00A35C81).
const LAST_DAY_INDEX: u32 = 0x1B;
/// The days a month outside 1 to 12 counts as, month 6's (`ADD EAX,0x8c` at 0x00A35C75).
const DAYS_OF_A_MONTH_OUT_OF_RANGE: i32 = 0x8C;

/// `EC::WorldTimer::DayNumber` (0x00A35C40): the world timer's day of a calendar date, 12 months of 28 days and 336 a
/// year. A year above 32,000 counts as 1340, a month outside 1 to 12 as 6, and a day outside 1 to 28 adds nothing (the
/// tests are unsigned, so 0 is outside).
pub const fn day_number(year: u32, month: u32, day: u32) -> i32 {
    let mut days = if year > DAY_NUMBER_LAST_YEAR {
        DAYS_OF_A_YEAR_PAST_THE_LAST
    } else {
        year as i32 * DAYS_PER_YEAR
    };
    days += if month.wrapping_sub(1) > LAST_MONTH_INDEX {
        DAYS_OF_A_MONTH_OUT_OF_RANGE
    } else {
        (month as i32 - 1) * DAYS_PER_MONTH
    };
    if day.wrapping_sub(1) <= LAST_DAY_INDEX {
        days += day as i32 - 1;
    }
    days
}

/// The milliseconds of a minute (`IMUL 0xEA60` at 0x00A35C9F and 0x00A35CB6).
const MINUTE_MS: i32 = 60_000;

/// An hour above 23, counted as 23 hours of 60,000 ms each times the minutes an hour has (`IMUL 0x150EA0` at
/// 0x00A35CA7).
const HOUR_OVER_MS: i32 = 0x15_0EA0;

/// A minute above 59, counted as 59 minutes (`ADD 0x360420` at 0x00A35CC0).
const MINUTE_OVER_MS: i32 = 0x36_0420;

/// The milliseconds of a second (`IMUL 0x3E8` at 0x00A35CCE).
const SECOND_MS: i32 = 1000;

/// A second above 59, counted as 56 s (`ADD 0xDAC0` at 0x00A35CE3).
const SECOND_OVER_MS: i32 = 56_000;

/// The last hour counted as given (`CMP EDX, 0x17` / `JA` at 0x00A35C94).
const LAST_HOUR: u32 = 0x17;

/// The last minute counted as given (`CMP ECX, 0x3B` / `JA` at 0x00A35CB1).
const LAST_MINUTE: u32 = 0x3B;

/// The last second counted as given (`CMP ECX, 0x3B` / `JA` at 0x00A35CC9).
const LAST_SECOND: u32 = 0x3B;

/// The milliseconds into a day of a time (`EC::WorldTimer::MillisecondsOfDay` 0x00A35C90): the hour counts the minutes
/// an hour has (5) x 60,000 ms and the minute 60,000 ms, as the exe has them; an hour above 23 counts as 23, a minute
/// above 59 as 59 and a second above 59 as 56 s; `ms` is added as it is. The sum is the exe's 32-bit one, wrapping.
pub const fn milliseconds_of_day(hour: u32, minute: u32, second: u32, ms: i32) -> i32 {
    let mut of_day = if hour <= LAST_HOUR {
        HOUR_LENGTH
            .minutes_per_hour
            .wrapping_mul(hour as i32)
            .wrapping_mul(MINUTE_MS)
    } else {
        HOUR_LENGTH.minutes_per_hour.wrapping_mul(HOUR_OVER_MS)
    };
    of_day = of_day.wrapping_add(if minute <= LAST_MINUTE {
        (minute as i32).wrapping_mul(MINUTE_MS)
    } else {
        MINUTE_OVER_MS
    });
    of_day = of_day.wrapping_add(if second <= LAST_SECOND {
        (second as i32).wrapping_mul(SECOND_MS)
    } else {
        SECOND_OVER_MS
    });
    of_day.wrapping_add(ms)
}

/// The date the constructor (`EC::WorldTimer::WorldTimer` 0x00A35F30) passes `SetDateTime`: year 1340 (`PUSH 0x53c` at
/// 0x00A35F96), month 6 (`PUSH 0x6` at 0x00A35F91), day 1 (`PUSH 0x1` at 0x00A35F88).
const NEW_GAME_DATE: (u32, u32, u32) = (0x53C, 6, 1);
/// The time of day the constructor (`EC::WorldTimer::WorldTimer` 0x00A35F30) passes `SetDateTime`: 23:59:56 (`PUSH
/// 0x17` at 0x00A35F86, `PUSH 0x3b` at 0x00A35F84, `PUSH 0x38` at 0x00A35F82) and 0 ms (`PUSH 0x0` at 0x00A35F80).
const NEW_GAME_TIME: (u32, u32, u32, i32) = (0x17, 0x3B, 0x38, 0);

/// The timer a new game starts at, as (day, ms of day): the constructor's date (`EC::WorldTimer::SetDateTime`
/// 0x00A35E80: [`day_number`] and [`milliseconds_of_day`]), which `WorldTime` reads as day 450,381 and 3,296,000 ms.
const NEW_GAME_TIMER: (i32, i32) = (
    day_number(NEW_GAME_DATE.0, NEW_GAME_DATE.1, NEW_GAME_DATE.2),
    milliseconds_of_day(NEW_GAME_TIME.0, NEW_GAME_TIME.1, NEW_GAME_TIME.2, NEW_GAME_TIME.3),
);

/// The microseconds in a millisecond by which `SetWorldTime` (0x00A35A80) divides the timer's running total (`__alldiv`
/// by 1,000) before setting the offsets.
const TIMER_US_PER_MS: i64 = 1000;

/// The double at 0x00AEBC00 (1,000) that `WorldTimer::Advance` (0x00A35A10) multiplies the timer's total seconds by
/// twice (`FMUL` 0x00A35A3E, `FMULP` 0x00A35A40), seconds to milliseconds to microseconds.
const TIMER_THOUSAND: f64 = 1000.0;

/// `EC::WorldTimer::Advance` (0x00A35A10): the running total (+0x28) set from the timer's total seconds
/// (`GetTotalSeconds` 0x004CB250, the +0x18 that `Update` 0x00A358F0 has just added the frame to), in whole
/// microseconds, truncated (`__ftol2` 0x008E3526): the seconds times 1,000 and that times 1,000 again, the two products
/// in the exe's order, each rounded as a double is. The total seconds are `seconds`: the host's clock, which steps the
/// frame as `Update` does (capped and scaled, paragon's `frame::world_clock`) and stands while the timer is frozen
/// ([`World::tick`]).
///
/// Left: the total before the advance kept at +0x30 (0x00A35A27), which only the timer's own frame delta reads, the
/// host's here; and the fixed step of 1,000,000 / +0x24 microseconds when the byte +0x20 is set (0x00A35A50), which the
/// constructor clears (0x00A35F6F) and nothing sets.
pub fn world_timer_advance(seconds: f64) -> i64 {
    (seconds * TIMER_THOUSAND * TIMER_THOUSAND) as i64
}

/// The milliseconds from `then` to `now` as `EC::WorldTimer::SubtractTimes` (0x00A35ED0) answers them to
/// `ObjectTimer::Update` (0x006FA1D0), as world-timer (day, ms of day) pairs. None where `now` is earlier
/// (`CompareTimes` 0x00A35BE0 answering -1: SubtractTimes returns -2 and writes nothing). Otherwise the day and the
/// milliseconds, a negative difference of milliseconds borrowing a day (the unsigned test against the day's length
/// +0x2C). The caller keeps only the milliseconds (`ObjectTimer` +8): whole days apart drop out.
pub fn subtract_times(now: (i32, i32), then: (i32, i32)) -> Option<(i32, i32)> {
    if now < then {
        return None;
    }
    let (mut days, mut ms) = (now.0 - then.0, now.1.wrapping_sub(then.1));
    if ms < 0 {
        days -= 1;
        ms += DAY_MS as i32;
    }
    Some((days, ms))
}

/// An object's update timer (`ObjectTimer`, 12 bytes: the world-timer day and milliseconds of its last update, and the
/// milliseconds since the one before). `ObjectTimer::Update` (0x006FA1D0): the first update, the stamp unset (both
/// words 0), only stamps the world time and gives 0; every later one gives [`subtract_times`]' milliseconds from the
/// stamp, 0 where the world time is now earlier than it (SubtractTimes' -2 leaves the result 0), and stamps the time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObjectTimer {
    stamp: Option<(i32, i32)>,
    /// The milliseconds the last update gave (+8), which the object's effects read as their step of time
    /// (`EffectsManager::AgeEffect` 0x007A0B10 through the holder's slot 0x2C).
    step_ms: u32,
}

impl ObjectTimer {
    /// `ObjectTimer::Update` (0x006FA1D0) at the world time `now` (`WorldTimer::WorldTime` 0x00A35AF0): the
    /// milliseconds since the last update.
    pub fn update(&mut self, now: (i32, i32)) -> u32 {
        // The first update only stamps (0x006FA211): +8 keeps the 0 the timer was made with.
        let Some(then) = self.stamp.replace(now) else { return 0 };
        self.step_ms = subtract_times(now, then).map_or(0, |(_, ms)| ms as u32);
        self.step_ms
    }

    /// The milliseconds the last update gave (+8): 0 for a timer updated once or never.
    pub fn step_ms(&self) -> u32 {
        self.step_ms
    }
}

/// The world timer as the client app makes it at its start (`EC::WorldTimer::WorldTimer` 0x00A35F30), given the
/// machine's `Clock::Microseconds` (`EngineServices::GetMicroseconds` 0x004BFF40, `QueryPerformanceCounter` scaled to
/// microseconds, the time since Windows started) at that moment:
/// - `ITimer`'s constructor keeps that clock reading (`ITimer` +4), and the timer's running total starts at it (+0x28
///   and +0x30, copied in the constructor);
/// - `SetDateTime` (CALL 0x00A35FA3) then sets the offsets as the new-game date less that total, in whole milliseconds
///   (`SetWorldTime` 0x00A35A80, the total over 1,000);
/// - the first `Advance` (0x00A35A10) puts the total at the seconds the timer has run since.
///
/// So the main menu's world time is the date less the machine's time since it started, plus the seconds run since. On a
/// machine up about a hundred hours that is 50 days (of two hours) before the date: vanilla showed day 450331 at the
/// menu (#428). A load from the menu then sets the save's time (`WorldTimer::Load` 0x00A36010), and an object timer
/// last stamped at the menu gives the whole gap on its next update. The host reads the machine's clock; the rest is
/// this.
pub fn world_timer(clock: &mut WorldClock, clock_us: i64) {
    clock.set_timer(NEW_GAME_TIMER.0, NEW_GAME_TIMER.1);
    let (days, ms) = split_world_time(clock_us);
    clock.timer_offset.0 -= days;
    clock.timer_offset.1 -= ms;
}

/// A running total of microseconds as `SplitWorldTime` cuts it for `SetWorldTime` (0x00A35A80) and `WorldTime`
/// (0x00A35AF0): its whole milliseconds (`__alldiv` by 1,000) as whole days of [`DAY_MS`] and the milliseconds left.
fn split_world_time(us: i64) -> (i32, i32) {
    let ms = us / TIMER_US_PER_MS;
    ((ms / DAY_MS) as i32, (ms % DAY_MS) as i32)
}

/// The world's clock: the world timer (`EC::WorldTimer`, the app's +0xD4) with what stops it, held once. One resource
/// of the Bevy world under [`World`]. A system that only
/// reads the time, the pause or the hold takes it alone (`Res<WorldClock>`), and the rules reach it through
/// [`World::clock`] and [`World::clock_mut`].
#[derive(Clone, Debug, bevy_ecs::resource::Resource)]
pub struct WorldClock {
    /// The game's time in seconds, which the host moves on.
    pub now: f64,
    /// The world timer's offsets (`EC::WorldTimer` +0x10 days, +0x14 milliseconds; DAOLib dev/SAVES.md "the world
    /// timer"), which `WorldTime` adds to the running total's days and milliseconds ([`Self::timer_after`]). A load sets
    /// them (`SetWorldTime`, 0xA35A80: the time less the running total, which is the host's `now`, left alone). The first
    /// world's are the constructor's date ([`world_timer`]); a new game's goes on from it, the unload keeping the
    /// application's ([`Self::keep_world_timer`]).
    timer_offset: (i32, i32),
    /// The world timer's frozen reading, (day, milliseconds), while it is frozen (`WorldTimer::Freeze` 0x00A35DE0 saves
    /// `WorldTime` at +0x38/+0x3C and sets the flag; `SetWorldTime` 0x00A35A80 keeps it up to date while frozen).
    timer_frozen: Option<(i32, i32)>,
    /// The frame clock's total seconds (`EclipseGame` +0xB4, `ITimer::GetTotalSeconds` 0x004CB250), as the host last
    /// gave it ([`WorldClock::set_frame_clock`]): never paused and never capped (`ITimer::Update` 0x004CB160). None
    /// where the host keeps no frame clock (a test, a tool), whose own clock, the one [`WorldClock::advance`] follows,
    /// stands for it.
    frame_clock: Option<f64>,
    /// The world held: a script's cutscene (game mode 5) is playing. Its enter (0x00692980) calls 0x005D5540(1) at
    /// 0x00692B17, which pauses the world timer (app+0xD4) and sets app+0x100, then unpauses the animation manager and
    /// the renderer again (0x00692B29, 0x00692B5B); its leave (0x00692450) calls 0x005D5540(0) at 0x006925F5,
    /// unconditionally, after the end script (DAOLib dev/CUTSCENES.md, "What 0x005D5540 does and what a cut holds" and
    /// "The leave"; FRAME_EFFECTS.md). While held: `now` and the world timer stand ([`World::tick`]), the delayed
    /// events wait ([`World::next_due_to`]) and no creature is updated ([`World::update_held`]). A conversation (mode
    /// 4), a line's cut included, holds nothing (DAOLib dev/CUTSCENES.md, a line's cut in dialogue mode).
    held: bool,
    /// The game paused (`CClientExoApp::SetPaused` 0x005D6740, which calls SetWorldClocksStopped 0x005D5540 as the
    /// cut's enter does): no creature is updated, so no command begins ([`World::update_held`]). The host sets it from
    /// its clock ([`World::set_paused`]), and the frame drains no event (`events::frame_drains`).
    paused: bool,
    /// Whether the last pause change came from the player (`CClientExoApp::SetPaused` +0xE8 `UserPaused`, stored from
    /// `byPlayer` at 0x005D69FA): read by `floatylayer.gfx` (`Client.UserPaused`) to play the pause border and text
    /// outro smoothly when the player unpauses versus snapping closed on a system unpause.
    user_paused: bool,
    /// How far `now` is behind the host's clock: the seconds the world's clocks have been stopped so far
    /// ([`WorldClock::advance`]).
    held_for: f64,
    /// The world clocks' stop (the app's +0x100, which `SetWorldClocksStopped` 0x005D5540 sets) and the animation
    /// manager's pause byte (`AnimationManager` +0x94) it hands each change to, which character creation also unpauses
    /// ([`AnimationPause`](crate::app::time_scale::AnimationPause)).
    pub animation_pause: crate::app::time_scale::AnimationPause,
    /// The frame clock's reading at which the play time read 0 (`CCPlayer` +0x84, the sample `ResetPlayTime` 0x0069D2B0
    /// takes, less +0x88, the total a load brings): a load puts the play time to the seconds played the save kept
    /// ([`World::play_time`]).
    pub(crate) play_zero: f64,
    /// What `now` was at the last perception update, for the stealth countdowns' milliseconds
    /// ([`crate::game::combat::perception::begin_perception`]).
    pub(crate) perceive_clock: f64,
}

impl Default for WorldClock {
    /// The clock of a world before anything is made in it: at 0, running, the world timer at the constructor's date.
    fn default() -> Self {
        Self {
            now: 0.0,
            timer_offset: NEW_GAME_TIMER,
            timer_frozen: None,
            frame_clock: None,
            held: false,
            paused: false,
            user_paused: false,
            held_for: 0.0,
            animation_pause: Default::default(),
            play_zero: 0.0,
            perceive_clock: 0.0,
        }
    }
}

impl WorldClock {
    /// Whether the world is held: a script's cutscene plays (`held`).
    pub fn world_held(&self) -> bool {
        self.held
    }

    /// Whether the game is paused.
    pub fn paused(&self) -> bool {
        self.paused
    }

    /// Whether the last pause transition was initiated by the player (`Client.UserPaused`, +0xE8).
    pub fn user_paused(&self) -> bool {
        self.user_paused
    }

    /// The app's byte +0x100 ([`Self::set_world_clocks_stopped`]): the world's clocks are stopped, by a pause or a
    /// cutscene's hold.
    pub fn world_clocks_stopped(&self) -> bool {
        self.animation_pause.clocks_are_stopped()
    }

    /// The clock moved to the host's (`elapsed`, its seconds): `now` follows it, less the time the world's clocks have
    /// been stopped. While they are stopped ([`Self::world_clocks_stopped`], the one state `SetWorldClocksStopped`
    /// 0x005D5540 sets: the game's pause, a cut's hold, or the stop asked directly) `now` (and so the day clock, the
    /// effects' ends and the events' due times) stands, as `WorldTimer::Freeze` (0x00A35DE0) freezes the timer (read
    /// through 0x00A35AF0), whatever the host's clock does; the frame goes on, and with it the play time, which
    /// GetPlayTime reads off the frame's clock (`g_eclipseGame`+0xB4, DAOLib dev/script_commands/item_prop.md,
    /// GetPlayTime), not the world timer. Started again (`Unfreeze` 0x00A35E20), `now` goes on from where it stood.
    pub fn advance(&mut self, elapsed: f64) {
        if self.world_clocks_stopped() {
            self.held_for = elapsed - self.now;
        } else {
            self.now = elapsed - self.held_for;
        }
    }

    /// The frame clock's total seconds as the host reads it at the frame's head (`EclipseGame` +0xB4, which `FrameStep`
    /// 0x004025C0 steps after `FrameUpdate`): the clock the time played counts by ([`World::play_time`]).
    pub fn set_frame_clock(&mut self, total: f64) {
        self.frame_clock = Some(total);
    }

    /// The frame clock of `gone`, the clock of the world this one replaces, where the host has given this one none: the
    /// clock is the application's, not the module's.
    pub(crate) fn keep_frame_clock(&mut self, gone: &Self) {
        if self.frame_clock.is_none() {
            self.frame_clock = gone.frame_clock;
        }
    }

    /// The world timer of `gone`, the clock of the world this one replaces: the application's (`CClientExoApp` +0xD4,
    /// made once by `EC::WorldTimer::WorldTimer` 0x00A35F30), which `UnloadModule` (0x005D6A50) does not touch, so it
    /// reads on from where it stood. This clock takes `gone`'s time (`now`, and how far it is behind the host's clock)
    /// and its reading, set at that time as `SetWorldTime` (0x00A35A80) sets it, frozen or not as this clock's own stop
    /// says.
    pub(crate) fn keep_world_timer(&mut self, gone: &Self) {
        self.now = gone.now;
        self.held_for = gone.held_for;
        let (day, ms) = gone.world_timer();
        self.set_timer(day, ms);
    }

    /// The frame clock's total seconds (`ITimer::GetTotalSeconds` 0x004CB250): the host's, or where it keeps none the
    /// host's own clock, the world's time and the time its clocks have been stopped.
    pub fn frame_clock(&self) -> f64 {
        self.frame_clock.unwrap_or(self.now + self.held_for)
    }

    /// The world held or let go by a script's cutscene: its enter (0x00692980) stops the world clocks
    /// (`SetWorldClocksStopped(1)` at 0x00692B17, [`Self::set_world_clocks_stopped`]) and then unpauses the animation
    /// manager again (`SetPaused(0)` through slot 0x14, 0x00692B29), so the cut's figures move while the world stands;
    /// its leave (0x00692450) lets the clocks go (`SetWorldClocksStopped(0)` at 0x006925F5). Only a change is made: the
    /// mode switch asks this for every mode, and only the cutscene's enter and leave call 0x005D5540.
    pub fn set_held(&mut self, held: bool) {
        if self.held == held {
            return;
        }
        self.held = held;
        self.set_world_clocks_stopped(held);
        if held {
            self.animation_pause.set_paused(false);
        }
    }

    /// `CClientExoApp::SetWorldClocksStopped` (0x005D5540): the one state (the app's +0x100) the game's pause and a
    /// cutscene's hold both set, and nothing is done when it is already as asked (0x005D5548). A change stops the world
    /// timer (`WorldTimer::Freeze` 0x00A35DE0, which keeps the reading it stands at, and does nothing if it is frozen
    /// already) or lets it go (`Unfreeze` 0x00A35E20: when frozen, the timer is set to the kept day and milliseconds,
    /// and thawed), and hands the new state to the animation manager (`SetPaused` through slot 0x14, 0x005D55AD). So a
    /// pause taken in a cut leaves the cut's figures moving, and a cut's leave lets the clocks go under a pause that
    /// stands.
    ///
    /// The host's: the `Advance` calls around the freeze and the running total kept at +0x30 (0x005D5560..0x005D5592),
    /// which are the host's clock (`now`, [`Self::advance`]); the scene's physics paused or resumed (slots 0x60 and
    /// 0x64, 0x005D55D7..0x005D55DF) and the renderer's own pause (slot 0x6C, 0x005D55E9).
    pub fn set_world_clocks_stopped(&mut self, stopped: bool) {
        if !self.animation_pause.clocks_stopped(stopped) {
            return;
        }
        if stopped {
            if self.timer_frozen.is_none() {
                self.timer_frozen = Some(self.world_timer());
            }
        } else if let Some((day, ms)) = self.timer_frozen.take() {
            self.set_timer(day, ms);
        }
    }

    /// `WorldTimer::SetWorldTime` (0x00A35A80): the offsets are the given time less the running total; a frozen timer's
    /// kept reading is the given time too.
    fn set_timer(&mut self, day: i32, time_ms: i32) {
        let (days, ms) = split_world_time(world_timer_advance(self.now));
        self.timer_offset = (day - days, time_ms - ms);
        if self.timer_frozen.is_some() {
            self.timer_frozen = Some((day, time_ms));
        }
    }

    /// The world timer as a save writes it (`WorldTimer::Save`, 0x00A35FD0, writes `WorldTime`, 0xA35AF0): the day and
    /// the milliseconds into it, below [`DAY_MS`]. A frozen timer answers the reading its freeze kept (0x00A35AFB),
    /// however `now` moves.
    pub fn world_timer(&self) -> (i32, i32) {
        self.timer_frozen.unwrap_or_else(|| self.timer_after(0.0))
    }

    /// The world timer now as one count of whole milliseconds, its day times [`DAY_MS`] and its milliseconds of the day
    /// (`WorldTime` 0x00A35AF0, a frozen timer's kept reading included): the moment the AI master's queue keys its
    /// events by and asks them due against (`AIMaster::AddEventDeltaTime` 0x0064ACE0 and `EventPending` 0x0064A850 read
    /// it).
    pub fn world_ms(&self) -> i64 {
        let (day, ms) = self.world_timer();
        i64::from(day) * DAY_MS + i64::from(ms)
    }

    /// The world timer `seconds` from now: what an event due then is saved with (`WorldTime` 0x00A35AF0). The running
    /// total there is [`world_timer_advance`]'s whole microseconds, split into days and milliseconds ([`split_world_time`],
    /// `__alldiv` by 1,000 at 0x00A35B25) and each added to its offset; the milliseconds are summed as an unsigned word,
    /// which borrows a day only while within a day of wrapping and then carries whole days, so an offset more than a day
    /// below zero reads as a count near 2^32 carried forward.
    pub fn timer_after(&self, seconds: f64) -> (i32, i32) {
        let (days, ms) = split_world_time(world_timer_advance(self.now + seconds));
        let day_ms = DAY_MS as u32;
        let mut day = self.timer_offset.0.wrapping_add(days);
        let mut elapsed = self.timer_offset.1.wrapping_add(ms) as u32;
        while elapsed > u32::MAX - day_ms {
            day = day.wrapping_sub(1);
            elapsed = elapsed.wrapping_add(day_ms);
        }
        day = day.wrapping_add((elapsed / day_ms) as i32);
        (day, (elapsed % day_ms) as i32)
    }
}

impl World {
    /// Whether the world is held: a script's cutscene plays ([`WorldClock::world_held`]).
    pub fn world_held(&self) -> bool {
        self.clock().world_held()
    }

    /// Whether the game is paused ([`WorldClock::paused`]).
    pub fn paused(&self) -> bool {
        self.clock().paused()
    }

    /// Whether the last pause transition was initiated by the player ([`WorldClock::user_paused`]).
    pub fn user_paused(&self) -> bool {
        self.clock().user_paused()
    }

    /// The world's clock moved to the host's (`elapsed`, its seconds, [`WorldClock::advance`]).
    ///
    /// The exe advances the clock at the head of `CClientExoApp::FrameUpdate` (0x005D7560, `EC::WorldTimer::Advance`
    /// 0x00A35A10) and then runs the controller's update (0x00641F90), whose switch comes first: the app's frame makes
    /// the two calls itself, this one then [`Self::update_game_mode`] with the host that holds the modes' parts.
    pub fn advance_clock(&mut self, elapsed: f64) {
        self.clock_mut().advance(elapsed);
    }

    /// The frame clock's total seconds as the host reads it at the frame's head ([`WorldClock::set_frame_clock`]).
    pub fn set_frame_clock(&mut self, total: f64) {
        self.clock_mut().set_frame_clock(total);
    }

    /// A frame of a world whose modes hold nothing outside it (no conversation, no cut's player: tests and tools): the
    /// clock advanced ([`Self::advance_clock`]), then the controller's switch with no host
    /// (`GameModeController::Update` 0x00641F90, the CALL to `SwitchMode` 0x00641D30 at 0x00641F9A).
    pub fn tick(&mut self, elapsed: f64) {
        self.advance_clock(elapsed);
        self.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
    }

    /// The world held or let go by a script's cutscene ([`WorldClock::set_held`]).
    pub fn set_held(&mut self, held: bool) {
        self.clock_mut().set_held(held);
    }

    /// `ObjectTimer::Update` (0x006FA1D0) on an object's own timer (`CCObject` +0x2B8, an area's its own), at the world
    /// timer's reading now: the timer's step is the world time since its last update. Called where the exe calls it: at
    /// the head of the object's update ([`crate::ai::ai_slice::next_creature`]), at each change of its
    /// active byte (`CCObject::SetActive` 0x00698CD0, at 0x00698E17) and at its release from a conversation
    /// (`Conversation::ReleaseObjectFromScene` 0x007F2800, at 0x007F2B0B and 0x007F2B50); the last two so that the time
    /// an object spent inactive or held is not in the step of its next update. Answers the step (+8), what the update
    /// reads (0x006BE59A): the one timer its commands, its AI and its effects are given.
    pub(crate) fn update_object_timer(&mut self, object: u32) -> f32 {
        let now = self.world_timer();
        let Some(mut o) = self
            .entity_of(object)
            .and_then(|e| self.0.get_mut::<crate::world::state::activity::Activity>(e))
        else {
            return 0.0;
        };
        o.bypass_change_detection().timer.update(now) as f32
    }

    /// The app's byte +0x100 ([`WorldClock::world_clocks_stopped`]): the world's clocks are stopped, by a pause or a
    /// cutscene's hold.
    pub fn world_clocks_stopped(&self) -> bool {
        self.clock().world_clocks_stopped()
    }

    /// The milliseconds the creature's update is given this frame: the time since its last update (`ObjectTimer` +8,
    /// read at 0x006BE58D), which is the frame's when the slice has not been run. 0 for a creature the pass skipped.
    pub fn update_ms(&self, id: u32, frame_ms: f32) -> f32 {
        self.slice().update_ms(id, frame_ms)
    }

    /// [`World::update_ms`] in seconds.
    pub fn update_secs(&self, id: u32, frame_secs: f32) -> f32 {
        self.slice().update_secs(id, frame_secs)
    }

    /// `CClientExoApp::SetPaused` (0x005D6740): the game paused or not (the host's clock), `by_player` its byPlayer, recorded
    /// in `UserPaused` (+0xE8, 0x005D69FA) when the state changes: a paused world updates no
    /// creature, so a command queued in a pause (the save's own: the module's GAMEMODE_CHANGE handler gives the party a
    /// Wait) begins when the game goes on, as the original's saves hold it queued.
    ///
    /// A change is `CClientExoApp::SetPaused`'s: it tells the current mode (`GameModeController::OnPausedChanged`
    /// 0x006402F0, the mode's slot +0x3C). Every mode's, `GameMode::OnPausedChanged` (0x006946E0), clears the tutorial
    /// control's byte +0x84 (`ActionPlayAnimation::Reset` 0x007CD350 is the folded `mov byte [ecx+0x84], 0`, called on
    /// the module's +0x498, the `TutorialControl`: its `paused`) when the game goes on, so a tutorial's popup left open
    /// over a pause the player lifted no longer unpauses at its consume
    /// ([`crate::gui::tutorials::TutorialControl::consume_in`]). The explore and combat modes' own addition,
    /// `StopIfNoInput`, is the host's (steer.rs). What the change does to the sound (the `OnGamePause` duck and the
    /// speech categories, 0x005D67E8..0x005D69CF) is [`crate::audio::ducking::Ducking::pause_changed`], which the host
    /// gives each change told ([`PauseChanged`]).
    ///
    /// **A training mode refuses every unpause** (0x005D6780..0x005D67AF, DAOLib dev/PLOTS.md, "Training mode"): while
    /// the tutorial control's mode (+0x88, `interface.training_mode`) is set, an unpause is not made and the answer is
    /// false (the popup is refreshed instead, 0x005D68F1: [`crate::gui::tutorials::refresh_popup`]). The one exception
    /// is the player's own unpause for a step that waits for it,
    /// [`crate::gui::tutorials::user_set_paused`]: every other caller (`ToggleGamePause`, the dialogue,
    /// the GUI and loading) passes byPlayer 0. A call that changes nothing is dropped first (0x005D6757)
    /// and answers true. The answer is whether the game is now as asked.
    ///
    /// This flag is the game's one pause: every caller of the exe's `SetPaused` calls this, and the host's world clock
    /// follows it at the head of each frame, never the other way. Its parts: the player's unpause of a training step
    /// ([`crate::gui::tutorials::user_set_paused`]) and the sound's share, from [`PauseChanged`].
    pub fn set_paused(&mut self, paused: bool, by_player: bool) -> bool {
        if self.paused() == paused {
            return true;
        }
        if !paused && self.interface().training_mode != 0 {
            crate::gui::tutorials::refresh_popup(self);
            return false;
        }
        self.apply_paused(paused, by_player);
        true
    }

    /// The pause set (`SetWorldClocksStopped` and the mode's `OnPausedChanged`, 0x005D67D9 on), once `SetPaused` has
    /// let it, and told the host with the mode then current ([`PauseChanged`]).
    pub(crate) fn apply_paused(&mut self, paused: bool, by_player: bool) {
        let clock = self.clock_mut();
        clock.set_world_clocks_stopped(paused);
        clock.paused = paused;
        clock.user_paused = by_player;
        if !paused {
            self.interface_mut().tutorials.paused = false;
        }
        let mode = self.game_mode_controller().mode();
        self.0.trigger(PauseChanged { paused, mode });
    }

    /// Puts the clocks to a save's, as of `now`: the world timer at its day and milliseconds (`WorldTimer::Load`,
    /// 0x00A36010: 16701, 16702, then `SetTime`, `SetWorldTime` 0x00A35A80: the offsets are the loaded time less the
    /// running total; the total moves on by `Advance`, 0x00A35A10, which the host's clock does), the play time at the
    /// seconds played. The time played is `CCPlayer::ResetPlayTime`'s (0x0069D2B0, which the load runs, 0x0069D2B0's
    /// caller `UpdateGameLoad`) sample of the clock's whole seconds and the save's total on top: GetPlayTime
    /// (0x0069D340) then gives the total plus the whole seconds the clock has moved past the sample, so the clock's
    /// fraction at the load is counted as [`Self::reset_play_time`] does.
    pub fn set_clocks(&mut self, day: i32, time_ms: i32, played: f64) {
        let clock = self.clock_mut();
        clock.set_timer(day, time_ms);
        clock.play_zero = clock.frame_clock().trunc() - played;
    }

    /// `EC::WorldTimer::SetDateTime` (0x00A35E80): the world timer set to a calendar date and time, as `SetWorldTime`
    /// (0x00A35A80) with the date's [`day_number`] and the time's [`milliseconds_of_day`] (at the timer's minutes per
    /// hour), the two passed as they come, the milliseconds not reduced to a day. A frozen timer keeps that pair as its
    /// reading. `SetWorldTime`'s flag to `Advance` (0x00A35A10) the running total first is the host's clock here, which
    /// `now` already is.
    pub fn set_date_time(&mut self, year: u32, month: u32, day: u32, hour: u32, minute: u32, second: u32, ms: i32) {
        let of_day = milliseconds_of_day(hour, minute, second, ms);
        self.clock_mut().set_timer(day_number(year, month, day), of_day);
    }

    /// The world timer as a save writes it ([`WorldClock::world_timer`]).
    pub fn world_timer(&self) -> (i32, i32) {
        self.clock().world_timer()
    }

    /// The world timer now as one count of whole milliseconds ([`WorldClock::world_ms`]).
    pub fn world_ms(&self) -> i64 {
        self.clock().world_ms()
    }

    /// The world timer `seconds` from now ([`WorldClock::timer_after`]).
    pub fn timer_after(&self, seconds: f64) -> (i32, i32) {
        self.clock().timer_after(seconds)
    }
}

/// A `CClientExoApp::SetPaused` (0x005D6740) that changed the pause, with the mode current at the call, triggered at the
/// change: the host's observers carry out its effects inside the call, as the exe does, the mode told
/// (`GameModeExplore::OnPausedChanged` 0x0070B950, the steering stopped on an unpause) and the sound (the `OnGamePause`
/// duck and the speech categories, 0x005D67E8..0x005D69CF, [`crate::audio::ducking::Ducking::pause_changed`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::event::Event)]
pub struct PauseChanged {
    pub paused: bool,
    pub mode: crate::gui::GameMode,
}
