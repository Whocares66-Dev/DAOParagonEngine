//! `EC::WorldTimer`, the world clock, with `ObjectTimer`, each holder's own step of it: the calendar functions, the
//! clock's reading and setting, the stop of the clocks and the pause.

use crate::world::World;

/// Every object, by id; the engine structures the scripts hold, by handle; the events waiting.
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

/// `EC::WorldTimer::SetMinutesPerHour` (0x00A35E50): a game hour of `minutes` real minutes, 0 counting as 1, and the day's
/// length from it: the minutes times 1,440,000 milliseconds and times 1,440 seconds.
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

/// The world timer's hour as its constructor sets it (`EC::WorldTimer::WorldTimer` 0x00A35F30, CALL 0x00A35F73), the only
/// time it is set.
pub const HOUR_LENGTH: HourLength = set_minutes_per_hour(MINUTES_PER_HOUR);

/// A day of the world timer in milliseconds: 5 x 1,440,000, set only by the constructor (`WorldTimer` +0x4C; DAOLib
/// dev/SAVES.md; the constructor 0x00A35F30, through `SetMinutesPerHour` 0x00A35E50). One game hour is 5 minutes.
pub const DAY_MS: i64 = HOUR_LENGTH.day_ms as i64;

/// A day of the world timer in seconds: the minutes an hour has (5, `SetMinutesPerHour` 0x00A35E50) times 1,440 (`WorldTimer`
/// +0x50, the float the two conversions below divide by).
pub const DAY_SECONDS: f32 = HOUR_LENGTH.day_seconds as f32;

/// The milliseconds of a second the timer's conversions multiply by (the double 1000.0 at 0x00AEBC00).
const SECOND_MS_F: f64 = 1000.0;

/// What `_ftol2_sse` (0x008E34F0, `CVTTSD2SI` at 0x008E3505) answers for a NaN: the integer indefinite, 0x80000000.
const FTOL_INDEFINITE: i32 = i32::MIN;

/// The milliseconds into a day that `seconds` come to (`EC::WorldTimer::SecondsToDayMilliseconds` 0x00A35CF0): none for a
/// negative count (0x00A35CFF); otherwise the count less whole days, taken off one at a time as a float while a day is not
/// above what is left (0x00A35D1A, 0x00A35D3D and the loop to 0x00A35D54), times 1,000 and truncated. A count of exactly one
/// day is reduced to 0 (the tests let an equal count into the loop). A NaN is not negative and takes no day off, so it
/// answers the truncation's indefinite (0x00A35D68). An infinite count, or one so large that a day's subtraction does not
/// change it, never leaves the loop, as in the exe.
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

/// The whole days in `seconds` (`EC::WorldTimer::SecondsToDays` 0x00A35D80): days taken off one at a time, the rest kept as a
/// float, while a day is not above what is left (0x00A35D95, 0x00A35DB4 and the loop to 0x00A35DCE), counted. An equal count
/// enters the loop, so exactly one day's seconds is one day, as in [`seconds_to_day_milliseconds`]; a count below a day, a
/// negative one or a NaN is none. An infinite count, or one so large that a day's subtraction does not change it, never
/// leaves the loop, as in the exe.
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

/// `EC::WorldTimer::DayNumber` (0x00A35C40): the world timer's day of a calendar date, 12 months of 28 days and 336 a year.
/// A year above 32,000 counts as 1340, a month outside 1 to 12 as 6, and a day outside 1 to 28 adds nothing (the tests are
/// unsigned, so 0 is outside).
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

/// An hour above 23, counted as 23 hours of 60,000 ms each times the minutes an hour has (`IMUL 0x150EA0` at 0x00A35CA7).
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

/// The milliseconds into a day of a time (`EC::WorldTimer::MillisecondsOfDay` 0x00A35C90): the hour counts the minutes an
/// hour has (5) x 60,000 ms and the minute 60,000 ms, as the exe has them; an hour above 23 counts as 23, a minute above 59 as
/// 59 and a second above 59 as 56 s; `ms` is added as it is. The sum is the exe's 32-bit one, wrapping.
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

/// A calendar date and time as the world timer's total milliseconds: [`day_number`] days of [`DAY_MS`] and
/// [`milliseconds_of_day`] at the constructor's hour, the time `EC::WorldTimer::SetDateTime` (0x00A35E80) sets.
pub const fn date_time_ms(year: u32, month: u32, day: u32, hour: u32, minute: u32, second: u32, ms: i32) -> i64 {
    day_number(year, month, day) as i64 * DAY_MS + milliseconds_of_day(hour, minute, second, ms) as i64
}

/// The date the constructor (`EC::WorldTimer::WorldTimer` 0x00A35F30) passes `SetDateTime`: year 1340 (`PUSH 0x53c` at
/// 0x00A35F96), month 6 (`PUSH 0x6` at 0x00A35F91), day 1 (`PUSH 0x1` at 0x00A35F88).
const NEW_GAME_DATE: (u32, u32, u32) = (0x53C, 6, 1);
/// The time of day the constructor (`EC::WorldTimer::WorldTimer` 0x00A35F30) passes `SetDateTime`: 23:59:56 (`PUSH 0x17` at
/// 0x00A35F86, `PUSH 0x3b` at 0x00A35F84, `PUSH 0x38` at 0x00A35F82) and 0 ms (`PUSH 0x0` at 0x00A35F80).
const NEW_GAME_TIME: (u32, u32, u32, i32) = (0x17, 0x3B, 0x38, 0);

/// The timer a new game starts at: the constructor's date, which `WorldTime` reads as day 450,381 and 3,296,000 ms.
pub(crate) const NEW_GAME_TIMER_MS: f64 = date_time_ms(
    NEW_GAME_DATE.0,
    NEW_GAME_DATE.1,
    NEW_GAME_DATE.2,
    NEW_GAME_TIME.0,
    NEW_GAME_TIME.1,
    NEW_GAME_TIME.2,
    NEW_GAME_TIME.3,
) as f64;

/// The microseconds in a millisecond by which `SetWorldTime` (0x00A35A80) divides the timer's running total (`__alldiv` by
/// 1,000) before setting the offsets.
const TIMER_US_PER_MS: i64 = 1000;

/// The double at 0x00AEBC00 (1,000) that `WorldTimer::Advance` (0x00A35A10) multiplies the timer's total seconds by twice
/// (`FMUL` 0x00A35A3E, `FMULP` 0x00A35A40), seconds to milliseconds to microseconds.
const TIMER_THOUSAND: f64 = 1000.0;

/// `EC::WorldTimer::Advance` (0x00A35A10): the running total (+0x28) set from the timer's total seconds (`GetTotalSeconds`
/// 0x004CB250, the +0x18 that `Update` 0x00A358F0 has just added the frame to), in whole microseconds, truncated
/// (`__ftol2` 0x008E3526): the seconds times 1,000 and that times 1,000 again, the two products in the exe's order, each
/// rounded as a double is. The total seconds are `seconds`: the host's clock, which steps the frame as `Update` does
/// (capped and scaled, paragon's `frame::world_clock`) and stands while the timer is frozen ([`World::tick`]).
///
/// Left: the total before the advance kept at +0x30 (0x00A35A27), which only the timer's own frame delta reads, the host's
/// here; and the fixed step of 1,000,000 / +0x24 microseconds when the byte +0x20 is set (0x00A35A50), which the
/// constructor clears (0x00A35F6F) and nothing sets.
pub fn world_timer_advance(seconds: f64) -> i64 {
    (seconds * TIMER_THOUSAND * TIMER_THOUSAND) as i64
}

/// The milliseconds from `then` to `now` as `EC::WorldTimer::SubtractTimes` (0x00A35ED0) answers them to
/// `ObjectTimer::Update` (0x006FA1D0), as world-timer (day, ms of day) pairs. None where `now` is earlier
/// (`CompareTimes` 0x00A35BE0 answering -1: SubtractTimes returns -2 and writes nothing). Otherwise the day and the
/// milliseconds, a negative difference of milliseconds borrowing a day (the unsigned test against the day's length +0x2C).
/// The caller keeps only the milliseconds (`ObjectTimer` +8): whole days apart drop out.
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
/// milliseconds since the one before). `ObjectTimer::Update` (0x006FA1D0): the first update, the stamp unset (both words 0),
/// only stamps the world time and gives 0; every later one gives [`subtract_times`]' milliseconds from the stamp, 0 where the
/// world time is now earlier than it (SubtractTimes' -2 leaves the result 0), and stamps the time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObjectTimer {
    stamp: Option<(i32, i32)>,
    /// The milliseconds the last update gave (+8), which the object's effects read as their step of time
    /// (`EffectsManager::AgeEffect` 0x007A0B10 through the holder's slot 0x2C).
    step_ms: u32,
}

impl ObjectTimer {
    /// `ObjectTimer::Update` (0x006FA1D0) at the world time `now` (`WorldTimer::WorldTime` 0x00A35AF0): the milliseconds since
    /// the last update.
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

/// The world timer as the client app makes it at its start (`EC::WorldTimer::WorldTimer` 0x00A35F30), given the machine's
/// `Clock::Microseconds` (`EngineServices::GetMicroseconds` 0x004BFF40, `QueryPerformanceCounter` scaled to microseconds, the time since Windows started)
/// at that moment:
/// - `ITimer`'s constructor keeps that clock reading (`ITimer` +4), and the timer's running total starts at it (+0x28
///   and +0x30, copied in the constructor);
/// - `SetDateTime` (CALL 0x00A35FA3) then sets the offsets as the new-game date less that total, in whole milliseconds
///   (`SetWorldTime` 0x00A35A80, the total over 1,000);
/// - the first `Advance` (0x00A35A10) puts the total at the seconds the timer has run since.
///
/// So the main menu's world time is the date less the machine's time since it started, plus the seconds run since. On a
/// machine up about a hundred hours that is 50 days (of two hours) before the date: vanilla showed day 450331 at the menu
/// (#428). A load from the menu then sets the save's time (`WorldTimer::Load` 0x00A36010), and an object timer last
/// stamped at the menu gives the whole gap on its next update.
pub fn world_timer(world: &mut World, clock_us: i64) {
    let ((year, month, day), (hour, minute, second, ms)) = (NEW_GAME_DATE, NEW_GAME_TIME);
    world.set_date_time(year, month, day, hour, minute, second, ms);
    world.timer_offset_ms -= (clock_us / TIMER_US_PER_MS) as f64;
}

impl World {
    /// The world's clock moved to the host's (`elapsed`, its seconds): `now` follows it, less the time the world has been
    /// held. While held `now` (and so the world timer, the day clock, the effects' ends and the events' due times) stands,
    /// as the world timer's +0x58 hold freezes its time (0x00A35DE0, read through 0x00A35AF0); the frame goes on, and
    /// with it the play time, which GetPlayTime reads off the frame's clock (`g_eclipseGame`+0xB4, DAOLib
    /// dev/script_commands/item_prop.md, GetPlayTime), not the world timer. Let go, `now` goes on from where it stood.
    ///
    /// The exe advances the clock at the head of `CClientExoApp::FrameUpdate` (0x005D7560, `EC::WorldTimer::Advance`
    /// 0x00A35A10) and then runs the controller's update (0x00641F90), whose switch comes first: the app's frame makes the
    /// two calls itself, this one then [`Self::update_game_mode`] with the host that holds the modes' parts.
    pub fn advance_clock(&mut self, elapsed: f64) {
        self.step += 1;
        if self.held {
            let behind = elapsed - self.now;
            self.play_zero -= behind - self.held_for;
            self.held_for = behind;
        } else {
            self.now = elapsed - self.held_for;
        }
    }

    /// A frame of a world whose modes hold nothing outside it (no conversation, no cut's player: tests and tools): the
    /// clock advanced ([`Self::advance_clock`]), then the controller's switch with no host
    /// (`GameModeController::Update` 0x00641F90, the CALL to `SwitchMode` 0x00641D30 at 0x00641F9A).
    pub fn tick(&mut self, elapsed: f64) {
        self.advance_clock(elapsed);
        self.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
    }

    /// The world held or let go by a script's cutscene: its enter (0x00692980) stops the world clocks
    /// (`SetWorldClocksStopped(1)` at 0x00692B17, [`Self::set_world_clocks_stopped`]) and then unpauses the animation
    /// manager again (`SetPaused(0)` through slot 0x14, 0x00692B29), so the cut's figures move while the world stands; its
    /// leave (0x00692450) lets the clocks go (`SetWorldClocksStopped(0)` at 0x006925F5). Only a change is made: the mode
    /// switch asks this for every mode, and only the cutscene's enter and leave call 0x005D5540.
    pub fn set_held(&mut self, held: bool) {
        if self.held == held {
            return;
        }
        self.held = held;
        self.set_world_clocks_stopped(held);
        if held {
            self.interface.animation_pause.set_paused(false);
        }
    }

    /// `CClientExoApp::SetWorldClocksStopped` (0x005D5540): the one state (the app's +0x100) the game's pause and a
    /// cutscene's hold both set, and nothing is done when it is already as asked (0x005D5548). A change stops the world timer
    /// (`WorldTimer::Freeze` 0x00A35DE0, which keeps the reading it stands at, and does nothing if it is frozen already) or
    /// lets it go (`Unfreeze` 0x00A35E20: when frozen, the timer is set to the kept day and milliseconds, and thawed), and
    /// hands the new state to the animation manager (`SetPaused` through slot 0x14, 0x005D55AD). So a pause taken in a cut
    /// leaves the cut's figures moving, and a cut's leave lets the clocks go under a pause that stands.
    ///
    /// The host's: the `Advance` calls around the freeze and the running total kept at +0x30 (0x005D5560..0x005D5592), which
    /// are the host's clock (`now`, [`Self::tick`]); the scene's physics paused or resumed (slots 0x60 and 0x64,
    /// 0x005D55D7..0x005D55DF) and the renderer's own pause (slot 0x6C, 0x005D55E9).
    pub fn set_world_clocks_stopped(&mut self, stopped: bool) {
        if !self.interface.animation_pause.clocks_stopped(stopped) {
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

    /// `ObjectTimer::Update` (0x006FA1D0) on an object's own timer (`CCObject` +0x2B8, an area's its own), at the world
    /// timer's reading now: the timer's step is the world time since its last update. Called where the exe calls it: by
    /// the object's update before its effects' ([`crate::game::effects::age::age_effects`]), at each change of its active
    /// byte (`CCObject::SetActive` 0x00698CD0, at 0x00698E17) and at its release from a conversation
    /// (`Conversation::ReleaseObjectFromScene` 0x007F2800, at 0x007F2B0B and 0x007F2B50); the last two so that the time
    /// an object spent inactive or held is not in the step of its next update.
    pub(crate) fn update_object_timer(&mut self, object: u32) {
        let now = self.world_timer();
        if let Some(o) = self.get_mut(object) {
            o.timer.update(now);
        }
    }

    /// Whether the world is held: a script's cutscene plays (`held`).
    pub fn world_held(&self) -> bool {
        self.held
    }

    /// The milliseconds the creature's update is given this frame: the time since its last update (`ObjectTimer` +8, read at
    /// 0x006BE58D), which is the frame's when the slice has not been run. 0 for a creature the pass skipped.
    pub fn update_ms(&self, id: u32, frame_ms: f32) -> f32 {
        self.slice.update_ms(id, frame_ms)
    }

    /// [`World::update_ms`] in seconds.
    pub fn update_secs(&self, id: u32, frame_secs: f32) -> f32 {
        self.slice.update_secs(id, frame_secs)
    }

    /// Whether the game is paused.
    pub fn paused(&self) -> bool {
        self.paused
    }

    /// The game is paused or not (the host's clock; `CClientExoApp::SetPaused` 0x005D6740): a paused world updates no
    /// creature, so a command queued in a pause (the save's own: the module's GAMEMODE_CHANGE handler gives the party a
    /// Wait) begins when the game goes on, as the original's saves hold it queued.
    ///
    /// A change is `CClientExoApp::SetPaused`'s: it tells the current mode (`GameModeController::OnPausedChanged` 0x006402F0,
    /// the mode's slot +0x3C). Every mode's, `GameMode::OnPausedChanged` (0x006946E0), clears the tutorial control's byte +0x84
    /// (`ActionPlayAnimation::Reset` 0x007CD350 is the folded `mov byte [ecx+0x84], 0`, called on the module's +0x498, the
    /// `TutorialControl`: its `paused`) when the game goes on, so a tutorial's popup left open over a pause the player lifted
    /// no longer unpauses at its consume ([`crate::gui::tutorials::TutorialControl::consume_in`]). The explore and combat modes'
    /// own addition, `StopIfNoInput`, is the host's (steer.rs). What the change does to the sound (the `OnGamePause` duck
    /// and the speech categories, 0x005D67E8..0x005D69CF) is [`crate::audio::ducking::Ducking::set_paused`], which the host gives
    /// this flag as it changes.
    ///
    /// **A training mode refuses every unpause** (0x005D6780..0x005D67AF, DAOLib dev/PLOTS.md, "Training mode"): while the
    /// tutorial control's mode (+0x88, `interface.training_mode`) is set, an unpause is not made and the answer is false (the
    /// popup is refreshed instead, 0x005D68F1: [`crate::gui::tutorials::refresh_popup`]). The one exception is the player's own
    /// unpause for a step that waits for it, [`crate::scripting::commands::Functions::user_set_paused`]: every other caller (`ToggleGamePause`, the
    /// dialogue, the GUI and loading) passes byPlayer 0, the case here. A call that changes nothing is dropped first
    /// (0x005D6757) and answers true. The answer is whether the game is now as asked, so a host whose clock went on first puts
    /// it back where the world stays paused.
    pub fn set_paused(&mut self, paused: bool) -> bool {
        if self.paused == paused {
            return true;
        }
        if !paused && self.interface.training_mode != 0 {
            crate::gui::tutorials::refresh_popup(self);
            return false;
        }
        self.apply_paused(paused);
        true
    }

    /// The pause set (`SetWorldClocksStopped` and the mode's `OnPausedChanged`, 0x005D67D9 on), once `SetPaused` has let it.
    pub(crate) fn apply_paused(&mut self, paused: bool) {
        self.set_world_clocks_stopped(paused);
        self.paused = paused;
        if !paused {
            self.interface.tutorials.paused = false;
        }
    }

    /// Puts the clocks to a save's, as of `now`: the world timer at its day and milliseconds (`WorldTimer::Load`,
    /// 0x00A36010: 16701, 16702, then `SetTime`, `SetWorldTime` 0x00A35A80: the offsets are the loaded time less the running total;
    /// the total moves on by `Advance`, 0x00A35A10, which the host's clock does), the play time at the seconds played.
    /// The time played is `CCPlayer::ResetPlayTime`'s (0x0069D2B0, which the load runs, 0x0069D2B0's caller `UpdateGameLoad`) sample
    /// of the clock's whole seconds and the save's total on top: GetPlayTime (0x0069D340) then gives the total plus the whole
    /// seconds the clock has moved past the sample, so the clock's fraction at the load is counted as [`Self::reset_play_time`] does.
    pub fn set_clocks(&mut self, day: i32, time_ms: i32, played: f64) {
        self.set_timer(day, time_ms);
        let clock = self.now + self.held_for;
        self.play_zero = self.now - played - clock.fract();
    }

    /// `EC::WorldTimer::SetDateTime` (0x00A35E80): the world timer set to a calendar date and time, as `SetWorldTime`
    /// (0x00A35A80) with the date's [`day_number`] and the time's [`milliseconds_of_day`] (at the timer's minutes per
    /// hour), the two passed as they come, the milliseconds not reduced to a day. A frozen timer keeps that pair as its
    /// reading. `SetWorldTime`'s flag to `Advance` (0x00A35A10) the running total first is the host's clock here, which
    /// `now` already is.
    pub fn set_date_time(&mut self, year: u32, month: u32, day: u32, hour: u32, minute: u32, second: u32, ms: i32) {
        let of_day = milliseconds_of_day(hour, minute, second, ms);
        self.set_timer(day_number(year, month, day), of_day);
    }

    /// `WorldTimer::SetWorldTime` (0x00A35A80): the offsets are the given time less the running total; a frozen timer's kept
    /// reading is the given time too.
    fn set_timer(&mut self, day: i32, time_ms: i32) {
        let total_ms = world_timer_advance(self.now) / TIMER_US_PER_MS;
        self.timer_offset_ms = f64::from(day) * DAY_MS as f64 + f64::from(time_ms) - total_ms as f64;
        if self.timer_frozen.is_some() {
            self.timer_frozen = Some((day, time_ms));
        }
    }

    /// The world timer as a save writes it (`WorldTimer::Save`, 0x00A35FD0, writes `WorldTime`, 0xA35AF0): the day and the milliseconds into it,
    /// below [`DAY_MS`]. A frozen timer answers the reading its freeze kept (0x00A35AFB), however `now` moves.
    pub fn world_timer(&self) -> (i32, i32) {
        self.timer_frozen.unwrap_or_else(|| self.timer_after(0.0))
    }

    /// The world timer `seconds` from now: what an event due then is saved with. The running total there is
    /// [`world_timer_advance`]'s whole microseconds, of which `WorldTime` (0x00A35AF0) takes the whole milliseconds
    /// (`__alldiv` by 1,000 at 0x00A35B25).
    pub fn timer_after(&self, seconds: f64) -> (i32, i32) {
        let total_ms = world_timer_advance(self.now + seconds) / TIMER_US_PER_MS;
        let total = self.timer_offset_ms as i64 + total_ms;
        (total.div_euclid(DAY_MS) as i32, total.rem_euclid(DAY_MS) as i32)
    }
}

#[cfg(test)]
mod date_tests {
    use super::*;

    /// Fixture: Ladder Slot_8's saved world time (SavegameWorldTimerDay 450379, SavegameWorldTimerTime 2047577).
    const SAVED: (i32, i32) = (450_379, 2_047_577);

    /// `WorldTimer::WorldTimer` (0x00A35F30) at the app's start: the menu's world time is the new-game date less the machine's
    /// clock at that moment. Vanilla's menu, read live (#428): offsets day 450331 and 4,850,477 ms with the total near 0, the
    /// date (450381, 3,296,000) less a clock of 358,445,523 ms, a machine up about 99.6 hours. A load from that menu sets the
    /// save's time, and the client timer stamped at the menu gives the gap the trace measured.
    #[test]
    fn world_timer_0x00a35f30_starts_the_menu_at_the_date_less_the_machines_clock() {
        /// Fixture: the machine's `Clock::Microseconds` when vanilla's timer was made, in microseconds.
        const CLOCK_US: i64 = 358_445_523_000;
        /// Fixture: the world time vanilla's menu read with the total near 0.
        const MENU_START: (i32, i32) = (450_331, 4_850_477);
        let mut world = World::default();
        world_timer(&mut world, CLOCK_US);
        assert_eq!(world.world_timer(), MENU_START);
        let mut client = ObjectTimer::default();
        client.update(world.world_timer());
        world.set_clocks(SAVED.0, SAVED.1, 0.0);
        let gap = client.update(world.world_timer());
        let expected = subtract_times(SAVED, MENU_START).map(|(_, ms)| ms as u32);
        assert_eq!(
            Some(gap),
            expected,
            "the menu load's gap is the save's time less the menu's, in milliseconds"
        );
    }

    /// `ObjectTimer::Update` (0x006FA1D0) across a load, as vanilla measured on Ladder Slot_8 (#428, Eluvian's call_trace):
    /// `ClientAIMaster`'s timer, last stamped at the main menu's clock before the save's time was set, gives the whole gap on its
    /// next update (4,480,647 ms there: the corpses decay at once). A timer last stamped later than the save's time (a load in
    /// the session that ran on from it) gives 0.
    #[test]
    fn object_timer_update_0x006fa1d0_gives_the_gap_across_a_load_or_0_when_the_save_is_earlier() {
        /// Fixture: the main menu's clock where the menu-load trace's timer was last stamped (its gap 4,480,647 ms).
        const MENU: (i32, i32) = (450_331, 4_766_930);
        /// Fixture: a session's clock run on past the save's time.
        const LATER: (i32, i32) = (450_379, 2_120_000);
        /// Fixture: the menu load's measured gap, ms.
        const MENU_GAP: u32 = 4_480_647;
        let mut menu = ObjectTimer::default();
        assert_eq!(menu.update(MENU), 0, "the first update only stamps");
        assert_eq!(menu.update(SAVED), MENU_GAP);
        let mut session = ObjectTimer::default();
        session.update(LATER);
        assert_eq!(session.update(SAVED), 0, "SubtractTimes answers -2 and the gap stays 0");
    }

    /// `ClientAIMaster::Update` (0x0064A2D0) hands every listed object's slot 0x160 its own timer's milliseconds since its last
    /// update (`ObjectTimer::Update` 0x006FA1D0, CALL at 0x0064A2D9) times 0.001 (FMUL at 0x0064A2F1): one value for the frame,
    /// none on the first update.
    #[test]
    fn client_update_0x0064a2d0_gives_its_timers_milliseconds_as_seconds() {
        let mut client = ObjectTimer::default();
        assert_eq!(crate::ai::ai_slice::secs_of_ms(client.update((10, 1_000)) as f32), 0.0);
        assert_eq!(crate::ai::ai_slice::secs_of_ms(client.update((10, 1_250)) as f32), 0.25);
        assert_eq!(crate::ai::ai_slice::secs_of_ms(client.update((10, 3_250)) as f32), 2.0);
    }

    /// `ObjectTimer::Update` (0x006FA1D0): a timer not yet set is only stamped (0x006FA211, +8 unwritten) and gives 0; the
    /// next update counts from that stamp.
    #[test]
    fn object_timer_update_0x006fa1d0_first_update_only_stamps() {
        let mut timer = ObjectTimer::default();
        assert_eq!(timer.update((10, 1_000)), 0);
        assert_eq!(timer.update((10, 1_300)), 300);
    }

    /// `ObjectTimer::Update` (0x006FA1D0): a set timer gives the milliseconds since its stamp (`SubtractTimes` at 0x006FA240,
    /// +8 at 0x006FA252) and is stamped again with now (0x006FA255..0x006FA258).
    #[test]
    fn object_timer_update_0x006fa1d0_gives_the_time_since_its_stamp_and_restamps() {
        let mut timer = ObjectTimer::default();
        timer.update((10, 1_000));
        assert_eq!(timer.update((10, 1_250)), 250);
        assert_eq!(timer.update((10, 1_250)), 0);
        assert_eq!(timer.update((10, 2_000)), 750);
    }

    /// `ObjectTimer::Update` (0x006FA1D0) keeps only `SubtractTimes`' milliseconds (outMs, 0x006FA252): whole days apart drop
    /// out, and a time past midnight borrows a day and gives all its milliseconds.
    #[test]
    fn object_timer_update_0x006fa1d0_drops_whole_days() {
        let mut timer = ObjectTimer::default();
        timer.update((10, 1_000));
        assert_eq!(timer.update((12, 1_500)), 500);
        assert_eq!(timer.update((13, 1_500)), 0);
        timer.update((13, DAY_MS as i32 - 100));
        assert_eq!(timer.update((14, 50)), 150);
    }

    /// `ObjectTimer::Update` (0x006FA1D0): a world time earlier than the stamp makes `SubtractTimes` answer -2 and write
    /// nothing, so +8 is the zeroed local (0x006FA1EF): 0. The timer is stamped with the earlier time all the same.
    #[test]
    fn object_timer_update_0x006fa1d0_gives_0_for_an_earlier_time_and_restamps() {
        let mut timer = ObjectTimer::default();
        timer.update((10, 5_000));
        assert_eq!(timer.update((10, 4_000)), 0);
        assert_eq!(timer.update((10, 4_100)), 100);
        timer.update((11, 0));
        assert_eq!(timer.update((10, 9_000)), 0, "an earlier day");
    }

    /// `SubtractTimes` (0x00A35ED0): a negative difference of milliseconds borrows a day; a later day with fewer milliseconds
    /// is still later; an earlier time answers none.
    #[test]
    fn subtract_times_0x00a35ed0_borrows_a_day() {
        /// Fixture: a stamp the day before the save, later in its day.
        const DAY_BEFORE: (i32, i32) = (450_378, 5_000_000);
        /// Fixture: the days between the save and [`TWO_DAYS_ON`].
        const DAYS_ON: i32 = 2;
        /// Fixture: a stamp two days after the save at the same time of day.
        const TWO_DAYS_ON: (i32, i32) = (450_381, 2_047_577);
        /// Fixture: a stamp the day before the save, earlier than it.
        const EARLIER: (i32, i32) = (450_378, 9);
        assert_eq!(
            subtract_times(SAVED, DAY_BEFORE),
            Some((0, SAVED.1 + DAY_MS as i32 - DAY_BEFORE.1))
        );
        assert_eq!(subtract_times(TWO_DAYS_ON, SAVED), Some((DAYS_ON, 0)));
        assert_eq!(subtract_times(EARLIER, SAVED), None);
    }

    /// The new game's date is the day and time the save format reads it as (DAOLib dev/SAVES.md).
    #[test]
    fn the_new_game_date_is_the_timers_start() {
        assert_eq!(date_time_ms(1340, 6, 1, 23, 59, 56, 0), 450_381 * DAY_MS + 3_296_000);
    }
}

#[cfg(test)]
mod clock_tests {
    use super::*;
    use crate::gui::GameMode;
    use crate::scripting::events::Queued;

    /// A day's seconds into the timer's day and whole days (`WorldTimer::SecondsToDayMilliseconds` 0x00A35CF0, `SecondsToDays`
    /// 0x00A35D80): the two split a count so that days times a day plus the milliseconds is the count.
    #[test]
    fn seconds_split_into_days_and_milliseconds() {
        for seconds in [0.0_f32, 1.5, 7_199.0, 7_200.0, 7_200.5, 14_400.0, 20_000.0, 72_100.25] {
            let (d, ms) = (seconds_to_days(seconds), seconds_to_day_milliseconds(seconds));
            assert!((0..DAY_MS as i32).contains(&ms), "{seconds}");
            let back = f64::from(d) * DAY_MS as f64 + f64::from(ms);
            assert!(
                (back - f64::from(seconds) * 1000.0).abs() < 1.0,
                "{seconds}: {d} days {ms} ms"
            );
        }
        assert_eq!(seconds_to_day_milliseconds(-3.0), 0, "a negative count is none");
        assert_eq!(
            seconds_to_days(7_200.0),
            1,
            "an equal count enters the loop (0x00A35D95): one day's seconds is one day"
        );
        assert_eq!(
            seconds_to_day_milliseconds(7_200.0),
            0,
            "and no milliseconds (0x00A35D1A)"
        );
    }

    /// A held world's timer stands and is the same when let go (Freeze 0x00A35DE0, Unfreeze 0x00A35E20); a time set while it is
    /// frozen (a load) is what it is let go at.
    #[test]
    fn a_held_timer_is_let_go_where_it_was_frozen() {
        let mut w = World {
            now: 120.0,
            ..World::default()
        };
        w.set_clocks(450_280, 5_610_030, 10.0);
        w.set_held(true);
        let at = w.world_timer();
        w.tick(w.now + 50.0);
        assert_eq!(w.world_timer(), at);
        w.set_held(false);
        assert_eq!(w.world_timer(), at, "let go where it was frozen");
        w.set_held(true);
        w.set_clocks(450_300, 100, 10.0);
        w.set_held(false);
        assert_eq!(w.world_timer(), (450_300, 100), "a time set while frozen is kept");
    }

    /// A load puts the world timer and the time played to the save's whatever the host's clock says, and the clocks
    /// go on from there; the queue is read back in the list's order (time first).
    #[test]
    fn the_clocks_go_on_from_a_save() {
        let mut w = World {
            now: 120.0,
            ..World::default()
        };
        w.set_clocks(450_280, 5_610_030, 4_241.0);
        assert_eq!(w.world_timer(), (450_280, 5_610_030));
        assert_eq!(w.play_time() as i32, 4_241);
        w.now = 130.5;
        assert_eq!(w.world_timer(), (450_280, 5_620_530));
        // WorldTime carries the milliseconds into days of 7,200,000.
        assert_eq!(w.timer_after(1_600.0), (450_281, 20_530));
        assert_eq!(
            World::default().world_timer(),
            (450_381, 3_296_000),
            "a new game's date"
        );
        assert_eq!(w.play_time() as i32, 4_251);
        let event = |kind: i32, at: f64| Queued {
            at,
            event: crate::scripting::events::EventData::new(kind),
            script: None,
        };
        w.queue_to(7, event(1, 140.0));
        w.queue_to(8, event(2, 135.0));
        let pending = w.pending_events();
        assert_eq!(
            pending.iter().map(|(to, q)| (*to, q.event.kind)).collect::<Vec<_>>(),
            [(8, 2), (7, 1)],
            "the list is ordered by time: what a save writes is the order of delivery"
        );
    }

    /// A script's cutscene (mode 5) holds the world as 0x005D5540(1) does at its enter (0x00692B17): `now`, the world
    /// timer and so the day clock stand while the host's clock goes on, and the play time, read off the frame's clock,
    /// goes on. Its leave (0x005D5540(0), 0x006925F5) lets it go and `now` goes on from where it stood.
    #[test]
    fn a_cutscene_holds_the_worlds_clock_and_not_the_play_time() {
        let mut w = World::default();
        w.tick(10.0);
        assert_eq!(w.now, 10.0);
        let timer = w.world_timer();
        w.switch_mode_at_once(GameMode::Cutscene, true);
        assert!(w.world_held());
        w.tick(10.5);
        w.tick(14.0);
        assert_eq!(w.now, 10.0, "the world's time stands");
        assert_eq!(w.world_timer(), timer, "and the day clock with it");
        assert_eq!(w.play_time(), 14.0, "the play time goes on");
        w.switch_mode_at_once(GameMode::Explore, true);
        assert!(!w.world_held(), "the leave lets go unconditionally");
        w.tick(15.0);
        assert_eq!(w.now, 11.0, "on from where it stood, less the 4 s held");
        assert_eq!(w.play_time(), 15.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::GameMode;
    use crate::scripting::events::EventData;
    use crate::world::state::tests_support::due;
    use crate::world::state::tests_support::kinds;

    /// `SetMinutesPerHour` (0x00A35E50) keeps a nonzero count as the hour's minutes (+0x48).
    #[test]
    fn set_minutes_per_hour_0x00a35e50_keeps_a_nonzero_count() {
        assert_eq!(set_minutes_per_hour(5).minutes_per_hour, 5);
        assert_eq!(set_minutes_per_hour(1).minutes_per_hour, 1);
        assert_eq!(set_minutes_per_hour(255).minutes_per_hour, 255);
    }

    /// `SetMinutesPerHour` (0x00A35E50) keeps 0 as 1 (0x00A35E5E), and the day's lengths are one minute's.
    #[test]
    fn set_minutes_per_hour_0x00a35e50_counts_zero_as_one() {
        assert_eq!(set_minutes_per_hour(0), set_minutes_per_hour(1));
        assert_eq!(set_minutes_per_hour(0).minutes_per_hour, MINUTES_PER_HOUR_AT_LEAST);
        assert_eq!(set_minutes_per_hour(0).day_ms, 1_440_000);
        assert_eq!(set_minutes_per_hour(0).day_seconds, 1_440);
    }

    /// `SetMinutesPerHour` (0x00A35E50): a day in milliseconds (+0x4C) is the minutes times 1,440,000.
    #[test]
    fn set_minutes_per_hour_0x00a35e50_day_ms_is_minutes_times_1440000() {
        assert_eq!(set_minutes_per_hour(1).day_ms, DAY_MS_PER_HOUR_MINUTE);
        assert_eq!(set_minutes_per_hour(3).day_ms, 4_320_000);
        assert_eq!(set_minutes_per_hour(255).day_ms, 367_200_000);
    }

    /// `SetMinutesPerHour` (0x00A35E50): a day in seconds (+0x50) is the minutes times 1,440.
    #[test]
    fn set_minutes_per_hour_0x00a35e50_day_seconds_is_minutes_times_1440() {
        assert_eq!(set_minutes_per_hour(1).day_seconds, DAY_SECONDS_PER_HOUR_MINUTE);
        assert_eq!(set_minutes_per_hour(3).day_seconds, 4_320);
        assert_eq!(set_minutes_per_hour(255).day_seconds, 367_200);
    }

    /// The constructor (0x00A35F30) calls `SetMinutesPerHour` with 5: a day of 7,200,000 ms and 7,200 s, the lengths
    /// every world-timer conversion uses.
    #[test]
    fn set_minutes_per_hour_0x00a35e50_from_the_constructor_gives_the_timers_day() {
        assert_eq!(MINUTES_PER_HOUR, 5);
        assert_eq!(HOUR_LENGTH, set_minutes_per_hour(MINUTES_PER_HOUR));
        assert_eq!(HOUR_LENGTH.day_ms, 7_200_000);
        assert_eq!(HOUR_LENGTH.day_seconds, 7_200);
        assert_eq!(DAY_MS, 7_200_000);
        assert_eq!(DAY_SECONDS, 7_200.0);
        // One day's seconds and a second more: a day is taken off, a second's milliseconds remain.
        assert_eq!(seconds_to_days(7_201.0), 1);
        assert_eq!(seconds_to_day_milliseconds(7_201.0), 1_000);
    }

    /// The world timer `World::set_date_time` leaves, read at `now` 0.
    fn timer_at_date(year: u32, month: u32, day: u32, hour: u32, minute: u32, second: u32, ms: i32) -> (i32, i32) {
        let mut w = World {
            now: 0.0,
            ..World::default()
        };
        w.set_date_time(year, month, day, hour, minute, second, ms);
        w.world_timer()
    }

    /// `SetDateTime` (0x00A35E80) sets the timer to `DayNumber`'s day: year x 336 + (month - 1) x 28 + day - 1.
    #[test]
    fn set_date_time_0x00a35e80_sets_the_dates_day_number() {
        assert_eq!(day_number(0, 1, 1), 0);
        assert_eq!(day_number(2, 3, 4), 2 * DAYS_PER_YEAR + 2 * DAYS_PER_MONTH + 3);
        assert_eq!(day_number(2, 3, 4), 731);
        assert_eq!(day_number(10, 12, 28), 3_695);
        assert_eq!(timer_at_date(2, 3, 4, 0, 0, 0, 0), (731, 0));
        assert_eq!(timer_at_date(1340, 6, 1, 0, 0, 0, 0), (450_380, 0));
    }

    /// `DayNumber` (0x00A35C40): a year above 32,000 counts as 1340, a month outside 1..12 (0 too) as 6, a day outside 1..28
    /// adds nothing.
    #[test]
    fn set_date_time_0x00a35e80_counts_a_date_out_of_range_as_the_exe_does() {
        assert_eq!(day_number(32_000, 1, 1), 32_000 * 336);
        assert_eq!(day_number(32_001, 1, 1), 1340 * 336);
        assert_eq!(day_number(u32::MAX, 1, 1), DAYS_OF_A_YEAR_PAST_THE_LAST);
        assert_eq!(day_number(0, 0, 1), 5 * 28);
        assert_eq!(day_number(0, 13, 1), 5 * 28);
        assert_eq!(day_number(0, 12, 1), 11 * 28);
        assert_eq!(day_number(0, 1, 0), 0);
        assert_eq!(day_number(0, 1, 29), 0);
        assert_eq!(day_number(0, 1, 28), 27);
        assert_eq!(timer_at_date(40_000, 13, 30, 0, 0, 0, 0), (450_380, 0));
    }

    /// `MillisecondsOfDay` (0x00A35C90): hour x minutes-per-hour x 60,000 + minute x 60,000 + second x 1,000 + ms; at 5
    /// minutes an hour is 300,000 ms and 24 of them a day.
    #[test]
    fn set_date_time_0x00a35e80_sets_the_times_milliseconds_of_day() {
        assert_eq!(milliseconds_of_day(0, 0, 0, 0), 0);
        assert_eq!(milliseconds_of_day(1, 0, 0, 0), 300_000);
        assert_eq!(
            milliseconds_of_day(2, 3, 4, 5),
            2 * 300_000 + 3 * MINUTE_MS + 4 * SECOND_MS + 5
        );
        assert_eq!(milliseconds_of_day(2, 3, 4, 5), 784_005);
        assert_eq!(i64::from(milliseconds_of_day(1, 0, 0, 0)) * 24, DAY_MS);
        assert_eq!(timer_at_date(0, 1, 1, 2, 3, 4, 5), (0, 784_005));
        assert_eq!(timer_at_date(0, 1, 2, 0, 0, 0, 0), (1, 0));
    }

    /// `MillisecondsOfDay` (0x00A35C90): an hour above 23 counts as 23, a minute above 59 as 59, a second above 59 as 56 s,
    /// and the ms are added either way.
    #[test]
    fn set_date_time_0x00a35e80_counts_a_time_out_of_range_as_the_exe_does() {
        assert_eq!(milliseconds_of_day(24, 0, 0, 0), milliseconds_of_day(23, 0, 0, 0));
        assert_eq!(milliseconds_of_day(24, 0, 0, 0), 6_900_000);
        assert_eq!(milliseconds_of_day(0, 60, 0, 0), 59 * 60_000);
        assert_eq!(milliseconds_of_day(0, 0, 60, 0), 56_000);
        assert_eq!(milliseconds_of_day(0, 0, 59, 0), 59_000);
        assert_eq!(milliseconds_of_day(0, 0, 60, 7), 56_007);
        assert_eq!(milliseconds_of_day(0, 0, 1, -7), 993);
    }

    /// `SetDateTime` (0x00A35E80) passes the day and the milliseconds as they come: a time past the day's length runs into
    /// the next day, and a frozen timer let go reads the same.
    #[test]
    fn set_date_time_0x00a35e80_does_not_reduce_the_milliseconds_to_a_day() {
        assert_eq!(milliseconds_of_day(23, 59, 59, 0), 10_499_000);
        assert_eq!(timer_at_date(0, 1, 1, 23, 59, 59, 0), (1, 3_299_000));
        let mut w = World {
            now: 0.0,
            ..World::default()
        };
        w.set_held(true);
        w.set_date_time(0, 1, 1, 23, 59, 59, 0);
        w.set_held(false);
        assert_eq!(
            w.world_timer(),
            (1, 3_299_000),
            "set while frozen, let go at the date's time"
        );
    }

    /// The constructor (0x00A35F30) sets 1340, month 6, day 1, 23:59:56: day 450,380 and 10,496,000 ms, read as day
    /// 450,381 and 3,296,000 ms, less the machine's clock.
    #[test]
    fn set_date_time_0x00a35e80_from_the_constructor_starts_the_new_game_date() {
        assert_eq!(day_number(NEW_GAME_DATE.0, NEW_GAME_DATE.1, NEW_GAME_DATE.2), 450_380);
        let (hour, minute, second, ms) = NEW_GAME_TIME;
        assert_eq!(milliseconds_of_day(hour, minute, second, ms), 10_496_000);
        let mut w = World {
            now: 0.0,
            ..World::default()
        };
        world_timer(&mut w, 0);
        assert_eq!(w.world_timer(), (450_381, 3_296_000));
        world_timer(&mut w, 1_000_000);
        assert_eq!(w.world_timer(), (450_381, 3_295_000), "less the machine's clock");
    }

    /// The constructor (0x00A35F30) reads the date right after it is made, whatever the host's clock stands at: the
    /// running total it subtracts is the one it starts with (+0x28 from ITimer's +8, 0x00A35F8C), not a later one.
    #[test]
    fn world_timer_0x00a35f30_reads_the_date_whatever_the_hosts_clock_stands_at() {
        for now in [0.0, 10.0, 1_234.5] {
            let mut w = World {
                now,
                ..World::default()
            };
            world_timer(&mut w, 0);
            assert_eq!(w.world_timer(), (450_381, 3_296_000), "now {now}");
        }
    }

    /// The constructor (0x00A35F30) takes the clock off in whole milliseconds (`SetWorldTime` 0x00A35A80, `__alldiv` by
    /// 1,000): the microseconds below a millisecond are dropped, and a clock past a day takes days off.
    #[test]
    fn world_timer_0x00a35f30_takes_the_clock_off_in_whole_milliseconds() {
        let mut w = World {
            now: 0.0,
            ..World::default()
        };
        world_timer(&mut w, 999);
        assert_eq!(w.world_timer(), (450_381, 3_296_000), "under a millisecond");
        world_timer(&mut w, 1_999_999);
        assert_eq!(w.world_timer(), (450_381, 3_294_001));
        world_timer(&mut w, DAY_MS * TIMER_US_PER_MS);
        assert_eq!(w.world_timer(), (450_380, 3_296_000), "a day's clock, a day before");
        world_timer(&mut w, 3_296_001_000);
        assert_eq!(w.world_timer(), (450_380, DAY_MS as i32 - 1), "borrowing a day");
    }

    /// After the constructor (0x00A35F30) the timer counts on with the host's clock (`Advance` 0x00A35A10): the
    /// constructed reading plus the milliseconds run since.
    #[test]
    fn world_timer_0x00a35f30_runs_on_from_the_constructed_reading() {
        let mut w = World {
            now: 0.0,
            ..World::default()
        };
        world_timer(&mut w, 5_000_000);
        assert_eq!(w.world_timer(), (450_381, 3_291_000));
        w.now = 2.5;
        assert_eq!(w.world_timer(), (450_381, 3_293_500));
        w.now = 3_610.0;
        assert_eq!(w.world_timer(), (450_381, 6_901_000));
        w.now = 3_910.0;
        assert_eq!(w.world_timer(), (450_382, 1_000), "into the next day");
    }

    /// `WorldTimer::Load` (0x00A36010) sets the saved day (16701) and milliseconds (16702) through `SetWorldTime(day, ms,
    /// false)` (0x00A36054): the timer reads the saved pair at once, whatever the host's clock stands at.
    #[test]
    fn load_0x00a36010_reads_the_saved_pair_at_once() {
        for now in [0.0, 120.0, 987.654_3] {
            let mut w = World {
                now,
                ..World::default()
            };
            w.set_clocks(450_280, 5_610_030, 0.0);
            assert_eq!(w.world_timer(), (450_280, 5_610_030), "now {now}");
        }
    }

    /// `WorldTimer::Load` (0x00A36010) passes the milliseconds as read (0x00A36050): a day's worth or more carries into the
    /// day, a negative count borrows from the day before.
    #[test]
    fn load_0x00a36010_does_not_reduce_the_saved_milliseconds() {
        let mut w = World {
            now: 50.0,
            ..World::default()
        };
        w.set_clocks(450_280, DAY_MS as i32 + 7, 0.0);
        assert_eq!(w.world_timer(), (450_281, 7));
        w.set_clocks(450_280, -5, 0.0);
        assert_eq!(w.world_timer(), (450_279, DAY_MS as i32 - 5));
    }

    /// After `WorldTimer::Load` (0x00A36010) the timer runs on from the saved pair with the host's clock: N seconds later it
    /// reads the pair plus N x 1,000 ms.
    #[test]
    fn load_0x00a36010_runs_on_from_the_saved_pair() {
        let mut w = World {
            now: 120.0,
            ..World::default()
        };
        w.set_clocks(450_280, 5_610_030, 0.0);
        w.tick(123.0);
        assert_eq!(w.world_timer(), (450_280, 5_613_030));
        w.tick(130.5);
        assert_eq!(w.world_timer(), (450_280, 5_620_530));
    }

    /// The load runs under `UpdateGameLoad`'s `SetPaused(1)` (0x006C76F0), so `WorldTimer::Load` (0x00A36010) sets a frozen
    /// timer: the pair is kept as its reading (0x00A35AE0), its two `Advance`s add nothing, and the unpause at the load's end
    /// lets it go at the saved pair, from which it runs on.
    #[test]
    fn load_0x00a36010_under_the_loads_pause_keeps_the_pair_until_let_go() {
        let mut w = World {
            now: 100.0,
            ..World::default()
        };
        assert!(w.set_paused(true));
        w.set_clocks(450_280, 5_610_030, 0.0);
        assert_eq!(w.world_timer(), (450_280, 5_610_030));
        w.tick(160.0);
        assert_eq!(
            w.world_timer(),
            (450_280, 5_610_030),
            "the clock moved, the timer stood"
        );
        assert!(w.set_paused(false));
        assert_eq!(w.world_timer(), (450_280, 5_610_030), "let go at the saved pair");
        w.tick(161.0);
        assert_eq!(w.world_timer(), (450_280, 5_611_030));
    }

    /// What `WorldTimer::Save` (0x00A35FD0) writes is `WorldTime`, [`World::world_timer`]: right after
    /// `WorldTimer::Load` (0x00A36010) it is the pair loaded, and loaded again at another clock, the same pair again.
    #[test]
    fn load_0x00a36010_then_save_writes_the_pair_loaded() {
        let mut w = World {
            now: 40.0,
            ..World::default()
        };
        w.set_clocks(450_280, 5_610_030, 0.0);
        let saved = w.world_timer();
        assert_eq!(saved, (450_280, 5_610_030));
        let mut again = World {
            now: 900.0,
            ..World::default()
        };
        again.set_clocks(saved.0, saved.1, 0.0);
        assert_eq!(again.world_timer(), saved);
        again.tick(905.0);
        assert_eq!(
            again.world_timer(),
            (450_280, 5_615_030),
            "a later save, the clock run since"
        );
    }

    /// The constructor (0x00A35F30) leaves the timer unfrozen (+0x58 cleared at 0x00A35FAD): its reading moves with the
    /// clock, and a freeze afterwards stands it where it has come to.
    #[test]
    fn world_timer_0x00a35f30_starts_the_timer_unfrozen() {
        let mut w = World {
            now: 0.0,
            ..World::default()
        };
        world_timer(&mut w, 0);
        w.now = 1.0;
        assert_eq!(w.world_timer(), (450_381, 3_297_000), "not frozen at the date");
        w.set_held(true);
        w.now = 5.0;
        assert_eq!(w.world_timer(), (450_381, 3_297_000), "frozen where it came to");
        w.set_held(false);
        assert_eq!(w.world_timer(), (450_381, 3_297_000));
    }

    /// `SetDateTime` (0x00A35E80) counts an hour as the minutes per hour the constructor set: 24 hours make the day.
    #[test]
    fn set_minutes_per_hour_0x00a35e50_sets_the_hour_set_date_time_counts() {
        let midnight = date_time_ms(0, 1, 1, 0, 0, 0, 0);
        assert_eq!(date_time_ms(0, 1, 1, 1, 0, 0, 0) - midnight, 300_000);
        assert_eq!((date_time_ms(0, 1, 1, 1, 0, 0, 0) - midnight) * 24, DAY_MS);
        assert_eq!(date_time_ms(0, 1, 2, 0, 0, 0, 0) - midnight, DAY_MS);
    }

    /// `WorldTimer::AddTime` (0x00A35B90): milliseconds one below the day pass its signed check (0x00A35BA2) whatever the
    /// days, and are due that long after now.
    #[test]
    fn add_time_0x00a35b90_accepts_a_day_less_one_millisecond() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 2.0;
        assert!(w.add_event_delta_time(to, 0, DAY_MS as i32 - 1, EventData::new(1), None));
        assert!(w.add_event_delta_time(to, 4, DAY_MS as i32 - 1, EventData::new(2), None));
        assert_eq!(due(&w, 1), 2.0 + (DAY_MS - 1) as f64 / 1000.0);
        assert_eq!(due(&w, 2), 2.0 + (5 * DAY_MS - 1) as f64 / 1000.0);
    }

    /// `WorldTimer::AddTime` (0x00A35B90): a time of day plus milliseconds reaching a day carries a day and takes a day off
    /// the milliseconds (0x00A35BB6..0x00A35BB9): the event is due at the next day's remainder, the delay after now, and
    /// sits after an event due before midnight and before one due later the next day.
    #[test]
    fn add_time_0x00a35b90_carries_a_day_across_midnight() {
        let mut w = World::default();
        let to = w.hero();
        w.set_clocks(10, DAY_MS as i32 - 100, 0.0);
        w.add_event_delta_time(to, 0, 900, EventData::new(3), None);
        w.add_event_delta_time(to, 0, 50, EventData::new(1), None);
        w.add_event_delta_time(to, 0, 500, EventData::new(2), None);
        assert_eq!(kinds(&w), [1, 2, 3]);
        assert_eq!(w.timer_after(due(&w, 2) - w.now), (11, 400));
        assert_eq!(w.timer_after(due(&w, 1) - w.now), (10, DAY_MS as i32 - 50));
        assert_eq!(w.timer_after(due(&w, 3) - w.now), (11, 800));
        // Days and milliseconds both: one day and the carry.
        w.add_event_delta_time(to, 1, 500, EventData::new(4), None);
        assert_eq!(w.timer_after(due(&w, 4) - w.now), (12, 400));
    }

    /// `WorldTimer::AddTime` (0x00A35B90): a negative count passes the signed check (0x00A35BA2); with the time of day plus it
    /// still at or above 0 there is no carry (`JC` at 0x00A35BB4), so the event is due that far in the past and is the
    /// next delivered.
    #[test]
    fn add_time_0x00a35b90_a_negative_delay_within_the_day_is_due_in_the_past() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 5.0;
        w.set_clocks(10, 1000, 0.0);
        assert!(w.add_event_delta_time(to, 0, -1000, EventData::new(1), None));
        assert_eq!(due(&w, 1), 4.0);
        assert_eq!(w.timer_after(due(&w, 1) - w.now), (10, 0));
        assert_eq!(w.next_due_to().map(|(_, q)| q.event.kind), Some(1));
    }

    /// A world at `now` 100 s with its timer set to day 450,300 and 1,000,000 ms.
    fn timed_world() -> World {
        let mut w = World {
            now: 100.0,
            ..World::default()
        };
        w.set_clocks(450_300, 1_000_000, 0.0);
        w
    }

    /// `CompareTimes` (0x00A35BE0) orders different days by the day alone (JNZ at 0x00A35C06, SETG at 0x00A35C29): the end
    /// of one day is earlier than the start of the next, so SubtractTimes (0x00A35ED0) answers a difference one way only.
    #[test]
    fn compare_times_0x00a35be0_orders_different_days_by_the_day() {
        let late = DAY_MS as i32 - 1;
        assert_eq!(subtract_times((5, 0), (4, late)), Some((0, 1)));
        assert_eq!(subtract_times((4, late), (5, 0)), None);
        assert_eq!(subtract_times((7, 3), (5, late)), Some((1, 4)));
    }

    /// On the same day the milliseconds order the times (0x00A35C08..0x00A35C19).
    #[test]
    fn compare_times_0x00a35be0_orders_one_days_times_by_the_milliseconds() {
        assert_eq!(subtract_times((5, 10), (5, 20)), None);
        assert_eq!(subtract_times((5, 20), (5, 10)), Some((0, 10)));
    }

    /// Equal times compare 0 (SETGE at 0x00A35C19 then SUB 1 gives 0): SubtractTimes goes on and answers no difference.
    #[test]
    fn compare_times_0x00a35be0_equal_times_compare_equal() {
        assert_eq!(subtract_times((5, 1_234), (5, 1_234)), Some((0, 0)));
        assert_eq!(subtract_times((0, 0), (0, 0)), Some((0, 0)));
    }

    /// An earlier world time answers -1, which SubtractTimes turns into -2 and no difference (0x00A35EEF): an object timer
    /// stamped later reports 0 ms, and takes the earlier time as its stamp.
    #[test]
    fn compare_times_0x00a35be0_an_earlier_time_gives_the_object_timer_nothing() {
        let mut timer = ObjectTimer::default();
        assert_eq!(timer.update((5, 100)), 0);
        assert_eq!(timer.update((5, 50)), 0);
        assert_eq!(timer.update((4, 7_000)), 0);
        assert_eq!(timer.update((4, 7_010)), 10);
    }

    /// `WorldTime` (0x00A35AF0) on a frozen timer (0x00A35AFB) answers the kept pair as it is (+0x38/+0x3C): not reduced,
    /// even with milliseconds below zero.
    #[test]
    fn world_time_0x00a35af0_answers_a_frozen_timers_kept_pair_as_it_is() {
        let mut w = timed_world();
        w.set_held(true);
        w.set_clocks(450_400, -5, 0.0);
        assert_eq!(w.world_timer(), (450_400, -5));
        w.tick(300.0);
        assert_eq!(w.world_timer(), (450_400, -5));
    }

    /// A running timer answers the offsets plus the running total's whole days and leftover milliseconds (0x00A35B43,
    /// 0x00A35B4E), the milliseconds within a day.
    #[test]
    fn world_time_0x00a35af0_adds_the_running_totals_days_and_milliseconds() {
        let mut w = timed_world();
        w.set_clocks(450_400, 1_000, 0.0);
        let day_seconds = (DAY_MS / 1000) as f64;
        w.tick(100.0 + 3.0 * day_seconds + 2.0);
        assert_eq!(w.world_timer(), (450_403, 3_000));
    }

    /// Milliseconds below zero borrow from the day, a day at a time (0x00A35B60): they read at the end of the day before.
    #[test]
    fn world_time_0x00a35af0_borrows_a_day_for_milliseconds_below_zero() {
        let mut w = timed_world();
        w.set_clocks(450_400, -5, 0.0);
        assert_eq!(w.world_timer(), (450_399, DAY_MS as i32 - 5));
        w.set_clocks(450_400, -2 * DAY_MS as i32 - 5, 0.0);
        assert_eq!(w.world_timer(), (450_397, DAY_MS as i32 - 5));
    }

    /// Milliseconds of a day or more carry into the day, however many days they make (0x00A35B70).
    #[test]
    fn world_time_0x00a35af0_carries_whole_days_of_milliseconds() {
        let mut w = timed_world();
        w.set_clocks(450_400, 3 * DAY_MS as i32 + 9, 0.0);
        assert_eq!(w.world_timer(), (450_403, 9));
    }

    /// The milliseconds are below a day (JC at 0x00A35B6B only for ms < day): a day's milliseconds exactly read as the next
    /// day at 0, set so or run up to.
    #[test]
    fn world_time_0x00a35af0_reads_a_whole_day_as_the_next_day_at_zero() {
        let mut w = timed_world();
        w.set_clocks(450_400, DAY_MS as i32, 0.0);
        assert_eq!(w.world_timer(), (450_401, 0));
        w.set_clocks(450_400, DAY_MS as i32 - 1_000, 0.0);
        w.tick(101.0);
        assert_eq!(w.world_timer(), (450_401, 0));
    }

    /// `SetWorldTime` (0x00A35A80): the offsets are the time given less the running total (0x00A35AC8, 0x00A35AD3), so the
    /// timer reads that time at once.
    #[test]
    fn set_world_time_0x00a35a80_reads_the_time_given_at_once() {
        let mut w = timed_world();
        w.tick(137.25);
        w.set_clocks(450_400, 12_345, 0.0);
        assert_eq!(w.world_timer(), (450_400, 12_345));
    }

    /// The offsets stand and the running total grows: N seconds after the set the timer reads the time given plus N s.
    #[test]
    fn set_world_time_0x00a35a80_runs_on_from_the_time_given() {
        let mut w = timed_world();
        w.tick(120.0);
        w.set_clocks(450_400, 12_345, 0.0);
        w.tick(123.0);
        assert_eq!(w.world_timer(), (450_400, 15_345));
        w.tick(130.5);
        assert_eq!(w.world_timer(), (450_400, 22_845));
    }

    /// The milliseconds given are not reduced (0x00A35AD3 subtracts as given): `WorldTime` reduces the sum, so a day's
    /// milliseconds and more carry into the day.
    #[test]
    fn set_world_time_0x00a35a80_carries_milliseconds_past_a_day_into_the_day() {
        let mut w = timed_world();
        w.set_clocks(450_400, DAY_MS as i32 + 7, 0.0);
        assert_eq!(w.world_timer(), (450_401, 7));
    }

    /// On a frozen timer (0x00A35AD5) the pair given, unreduced, is the kept reading (0x00A35AE0), which the timer answers
    /// while frozen however the clock moves.
    #[test]
    fn set_world_time_0x00a35a80_on_a_frozen_timer_keeps_the_pair_given() {
        let mut w = timed_world();
        w.set_held(true);
        w.set_clocks(450_400, DAY_MS as i32 + 7, 0.0);
        assert_eq!(w.world_timer(), (450_400, DAY_MS as i32 + 7));
        w.tick(500.0);
        assert_eq!(w.world_timer(), (450_400, DAY_MS as i32 + 7));
    }

    /// `Advance` (0x00A35A10): the running total is the total seconds times 1,000 twice (0x00AEBC00 at 0x00A35A38..0x00A35A40),
    /// in whole microseconds.
    #[test]
    fn world_timer_advance_0x00a35a10_counts_the_seconds_in_microseconds() {
        assert_eq!(world_timer_advance(0.0), 0);
        assert_eq!(world_timer_advance(2.0), 2_000_000);
        assert_eq!(world_timer_advance(0.5), 500_000);
        assert_eq!(world_timer_advance(102.5), 102_500_000);
    }

    /// `__ftol2` (0x008E3526) truncates: a total a hair below a whole microsecond gives the one below, never the next.
    #[test]
    fn world_timer_advance_0x00a35a10_drops_a_fraction_of_a_microsecond() {
        let just_under_a_second = 1.0 - 2f64.powi(-30);
        assert_eq!(world_timer_advance(just_under_a_second), 999_999);
        assert_eq!(world_timer_advance(0.000_001_5), 1);
    }

    /// `WorldTime` (0x00A35AF0) takes the total's whole milliseconds (`__alldiv` by 1,000 at 0x00A35B25): a clock just under
    /// a millisecond past reads the millisecond it is in, not the next.
    #[test]
    fn world_timer_advance_0x00a35a10_is_read_in_whole_milliseconds() {
        let mut w = timed_world();
        // 2^-10 s, 0.9765625 ms past the set time.
        w.tick(100.0 + 2f64.powi(-10));
        assert_eq!(w.world_timer(), (450_300, 1_000_000));
        w.tick(101.0 + 2f64.powi(-10));
        assert_eq!(w.world_timer(), (450_300, 1_001_000));
    }

    /// `SetWorldTime` (0x00A35A80) sets the offsets against the same whole milliseconds of the total: set at a fraction of a
    /// millisecond, the timer reads the time given and runs on from it.
    #[test]
    fn world_timer_advance_0x00a35a10_sets_a_time_against_its_whole_milliseconds() {
        let mut w = timed_world();
        w.tick(100.0 + 2f64.powi(-10));
        w.set_clocks(450_300, 5, 0.0);
        assert_eq!(w.world_timer(), (450_300, 5));
        w.tick(100.5 + 2f64.powi(-10));
        assert_eq!(w.world_timer(), (450_300, 505));
    }

    /// A frozen timer's `Update` (0x00A358F0) adds nothing (0x00A358F6), so `Advance` leaves the total: while the world is
    /// held the clock that feeds it stands, and let go the timer goes on from the same total.
    #[test]
    fn world_timer_advance_0x00a35a10_stands_while_the_timer_is_frozen() {
        let mut w = timed_world();
        w.set_held(true);
        w.tick(250.0);
        assert_eq!(w.now, 100.0);
        assert_eq!(world_timer_advance(w.now), 100_000_000);
        w.set_held(false);
        w.tick(251.0);
        assert_eq!(w.now, 101.0);
        assert_eq!(w.world_timer(), (450_300, 1_001_000));
    }

    /// `SetWorldClocksStopped` (0x005D5540) asked for the state the clocks are in does nothing (0x005D5548 JZ 0x005D55F2):
    /// no second freeze or thaw, and the animation manager's byte left as a direct `SetPaused(0)` put it.
    #[test]
    fn set_world_clocks_stopped_0x005d5540_does_nothing_for_the_same_state() {
        let mut w = timed_world();
        w.set_world_clocks_stopped(true);
        w.interface.animation_pause.set_paused(false);
        w.tick(140.0);
        w.set_world_clocks_stopped(true);
        assert!(!w.interface.animation_pause.paused(), "the manager's byte is left");
        assert_eq!(
            w.world_timer(),
            (450_300, 1_000_000),
            "the first freeze's reading is kept"
        );
        w.set_world_clocks_stopped(false);
        w.set_world_clocks_stopped(false);
        w.tick(141.0);
        assert_eq!(w.world_timer(), (450_300, 1_001_000), "one thaw, from the kept reading");
        assert!(!w.interface.animation_pause.paused());
    }

    /// Stopping running clocks freezes the world timer (`Freeze` 0x00A35DE0 at 0x005D5560): it reads what it read then,
    /// however long the clock runs.
    #[test]
    fn set_world_clocks_stopped_0x005d5540_stopping_freezes_the_world_timer() {
        let mut w = timed_world();
        w.tick(102.5);
        w.set_world_clocks_stopped(true);
        for host in [103.0, 200.0, 10_000.0] {
            w.tick(host);
            assert_eq!(w.world_timer(), (450_300, 1_002_500), "{host}");
        }
    }

    /// Starting stopped clocks unfreezes the world timer at its kept reading (`Unfreeze` 0x00A35E20 at 0x005D559B): the time
    /// stopped is not counted, and it runs on from there.
    #[test]
    fn set_world_clocks_stopped_0x005d5540_starting_thaws_at_the_kept_reading() {
        let mut w = timed_world();
        w.tick(101.0);
        w.set_world_clocks_stopped(true);
        w.tick(601.0);
        w.set_world_clocks_stopped(false);
        assert_eq!(w.world_timer(), (450_300, 1_001_000));
        w.tick(604.0);
        assert_eq!(w.world_timer(), (450_300, 1_004_000));
    }

    /// A change is handed to the animation manager as `SetPaused(state)` (slot 0x14 at 0x005D55AD).
    #[test]
    fn set_world_clocks_stopped_0x005d5540_hands_a_change_to_the_animation_manager() {
        let mut w = timed_world();
        assert!(!w.interface.animation_pause.paused());
        w.set_world_clocks_stopped(true);
        assert!(w.interface.animation_pause.paused());
        w.set_world_clocks_stopped(false);
        assert!(!w.interface.animation_pause.paused());
    }

    /// The new state is kept (0x005D55EB MOV [EDI+0x100],BL): after a stop, starting is a change even with the manager's
    /// byte cleared directly, and stopping again is one too.
    #[test]
    fn set_world_clocks_stopped_0x005d5540_keeps_the_new_state() {
        let mut w = timed_world();
        w.set_world_clocks_stopped(true);
        w.interface.animation_pause.set_paused(true);
        w.set_world_clocks_stopped(false);
        assert!(!w.interface.animation_pause.paused(), "starting is a change");
        w.interface.animation_pause.set_paused(true);
        w.set_world_clocks_stopped(false);
        assert!(w.interface.animation_pause.paused(), "starting again is not");
        w.set_world_clocks_stopped(true);
        assert!(w.interface.animation_pause.paused());
        w.interface.animation_pause.set_paused(false);
        w.set_world_clocks_stopped(true);
        assert!(!w.interface.animation_pause.paused(), "stopping again is not");
    }

    /// The game's pause stops the clocks (`SetPaused` 0x005D6740 calls 0x005D5540 at 0x005D67D7): the world timer freezes
    /// and the animation manager pauses; the unpause lets both go.
    #[test]
    fn set_paused_0x005d6740_stops_and_starts_the_world_clocks() {
        let mut w = timed_world();
        w.tick(101.0);
        assert!(w.set_paused(true));
        assert!(w.interface.animation_pause.paused());
        w.tick(160.0);
        assert_eq!(w.world_timer(), (450_300, 1_001_000));
        assert!(w.set_paused(false));
        assert!(!w.interface.animation_pause.paused());
        w.tick(161.0);
        assert_eq!(w.world_timer(), (450_300, 1_002_000));
    }

    /// A pause and a cut share the one state (the app's +0x100): a pause taken in a held cut changes nothing, so the cut's
    /// figures, unpaused by its enter (0x00692B29), go on moving; the cut's leave (0x006925F5) starts the clocks under the
    /// pause that stands, and the later unpause changes nothing.
    #[test]
    fn set_world_clocks_stopped_0x005d5540_is_one_state_for_the_pause_and_the_cut() {
        let mut w = timed_world();
        w.set_held(true);
        assert!(
            !w.interface.animation_pause.paused(),
            "the cut's enter unpauses the manager"
        );
        assert!(w.set_paused(true));
        assert!(!w.interface.animation_pause.paused(), "a pause in the cut is no change");
        w.set_held(false);
        assert!(w.paused());
        assert!(!w.interface.animation_pause.paused());
        w.tick(103.0);
        assert_eq!(w.world_timer(), (450_300, 1_003_000), "the clocks run under the pause");
        w.interface.animation_pause.set_paused(true);
        assert!(w.set_paused(false));
        assert!(
            w.interface.animation_pause.paused(),
            "the unpause is no change of the clocks"
        );
    }

    /// Only the cut's enter and leave call 0x005D5540: a switch to any other mode, which asks `set_held(false)` of a world
    /// that is not held, leaves a pause's stopped clocks stopped.
    #[test]
    fn set_held_leaves_a_pauses_clocks_when_the_hold_does_not_change() {
        let mut w = timed_world();
        assert!(w.set_paused(true));
        w.set_held(false);
        assert!(w.interface.animation_pause.paused());
        w.tick(150.0);
        assert_eq!(w.world_timer(), (450_300, 1_000_000));
    }

    /// Freezing a running timer keeps the world time it reads then (`WorldTime` 0x00A35AF0, kept at +0x38/+0x3C).
    #[test]
    fn freeze_0x00a35de0_keeps_the_world_time_it_reads() {
        let mut w = timed_world();
        w.tick(102.5);
        assert_eq!(w.world_timer(), (450_300, 1_002_500));
        w.set_held(true);
        assert_eq!(w.world_timer(), (450_300, 1_002_500));
    }

    /// A frozen timer answers the kept reading however long the clock goes on (0x00A35AFB).
    #[test]
    fn freeze_0x00a35de0_leaves_the_timer_standing() {
        let mut w = timed_world();
        w.set_held(true);
        for host in [130.0, 160.0, 190.0, 220.0, 10_000.0] {
            w.tick(host);
            assert_eq!(w.world_timer(), (450_300, 1_000_000), "{host}");
        }
    }

    /// A second freeze does nothing (0x00A35DE6): the first freeze's reading is kept, and one let-go thaws it.
    #[test]
    fn freeze_0x00a35de0_does_nothing_when_frozen_already() {
        let mut w = timed_world();
        w.set_held(true);
        w.tick(140.0);
        w.set_held(true);
        assert_eq!(w.world_timer(), (450_300, 1_000_000));
        w.set_held(false);
        assert_eq!(w.world_timer(), (450_300, 1_000_000));
        w.tick(141.0);
        assert_eq!(w.world_timer(), (450_300, 1_001_000), "thawed by one let-go");
    }

    /// `Unfreeze` (0x00A35E20) sets the timer to the reading the freeze kept: the time held does not count, and the timer goes
    /// on from there.
    #[test]
    fn freeze_0x00a35de0_keeps_what_unfreeze_lets_go_at() {
        let mut w = timed_world();
        w.tick(101.0);
        w.set_held(true);
        w.tick(601.0);
        w.set_held(false);
        assert_eq!(w.world_timer(), (450_300, 1_001_000));
        w.tick(604.0);
        assert_eq!(w.world_timer(), (450_300, 1_004_000));
    }

    /// Unfreezing sets the timer to the kept reading (`SetWorldTime` 0x00A35A80 with +0x38/+0x3C): the time held is not counted.
    #[test]
    fn unfreeze_0x00a35e20_sets_the_timer_to_the_kept_reading() {
        let mut w = timed_world();
        w.tick(102.0);
        w.set_held(true);
        w.tick(3_702.0);
        w.set_held(false);
        assert_eq!(w.world_timer(), (450_300, 1_002_000));
    }

    /// After the unfreeze the timer runs again from the kept reading as the clock moves (slot +0x1c with 0).
    #[test]
    fn unfreeze_0x00a35e20_lets_the_timer_run_again() {
        let mut w = timed_world();
        w.set_held(true);
        w.tick(200.0);
        w.set_held(false);
        for (host, ms) in [(201.0, 1_001_000), (210.5, 1_010_500), (300.0, 1_100_000)] {
            w.tick(host);
            assert_eq!(w.world_timer(), (450_300, ms), "{host}");
        }
    }

    /// A time set while frozen (`SetWorldTime` writes the kept reading, 0x00A35AE0) is the time the unfreeze lets go at.
    #[test]
    fn unfreeze_0x00a35e20_lets_go_at_a_time_set_while_frozen() {
        let mut w = timed_world();
        w.set_held(true);
        w.tick(150.0);
        w.set_clocks(450_310, 7, 0.0);
        w.tick(170.0);
        w.set_held(false);
        assert_eq!(w.world_timer(), (450_310, 7));
        w.tick(172.0);
        assert_eq!(w.world_timer(), (450_310, 2_007));
    }

    /// Unfreezing a timer that is not frozen does nothing (0x00A35E23): no old reading is put back, and the timer runs on.
    #[test]
    fn unfreeze_0x00a35e20_does_nothing_when_not_frozen() {
        let mut w = timed_world();
        w.tick(105.0);
        w.set_held(false);
        assert_eq!(w.world_timer(), (450_300, 1_005_000));
        w.set_held(true);
        w.set_held(false);
        w.tick(110.0);
        w.set_held(false);
        assert_eq!(w.world_timer(), (450_300, 1_010_000));
        w.tick(111.0);
        assert_eq!(w.world_timer(), (450_300, 1_011_000));
    }

    /// A negative count gives none (0x00A35CFF), before any day is taken off; -0.0 is not negative and gives 0 as well.
    #[test]
    fn seconds_to_day_milliseconds_0x00a35cf0_gives_none_for_a_negative_count() {
        for seconds in [-3.0_f32, -0.5, -DAY_SECONDS, -100_000.0, f32::NEG_INFINITY, -0.0] {
            assert_eq!(seconds_to_day_milliseconds(seconds), 0, "{seconds}");
        }
    }

    /// A count below a day is not reduced: its seconds x 1000.0, truncated toward zero.
    #[test]
    fn seconds_to_day_milliseconds_0x00a35cf0_truncates_a_count_below_a_day() {
        assert_eq!(seconds_to_day_milliseconds(0.0), 0);
        assert_eq!(seconds_to_day_milliseconds(0.5), 500);
        assert_eq!(seconds_to_day_milliseconds(1.5), 1500);
        assert_eq!(seconds_to_day_milliseconds(0.000_976_562_5), 0);
        assert_eq!(seconds_to_day_milliseconds(1.000_976_6), 1000);
        assert_eq!(seconds_to_day_milliseconds(7_199.5), 7_199_500);
    }

    /// A count of a day or more has whole days taken off; what is left is below a day.
    #[test]
    fn seconds_to_day_milliseconds_0x00a35cf0_takes_whole_days_off() {
        assert_eq!(seconds_to_day_milliseconds(7_200.5), 500);
        assert_eq!(seconds_to_day_milliseconds(20_000.0), 5_600_000);
        assert_eq!(seconds_to_day_milliseconds(72_100.25), 100_250);
        assert_eq!(seconds_to_day_milliseconds(DAY_SECONDS + 7_199.5), 7_199_500);
        for seconds in [7_200.5_f32, 14_399.75, 100_000.0, 1_000_000.0] {
            assert!(
                (0..DAY_MS as i32).contains(&seconds_to_day_milliseconds(seconds)),
                "{seconds}"
            );
        }
    }

    /// A count of exactly one day, or of whole days, gives 0: the tests at 0x00A35D1A and 0x00A35D3D let an equal count
    /// into the loop, which takes it off.
    #[test]
    fn seconds_to_day_milliseconds_0x00a35cf0_gives_0_for_exactly_whole_days() {
        assert_eq!(seconds_to_day_milliseconds(DAY_SECONDS), 0);
        assert_eq!(seconds_to_day_milliseconds(2.0 * DAY_SECONDS), 0);
        assert_eq!(seconds_to_day_milliseconds(10.0 * DAY_SECONDS), 0);
    }

    /// Each subtraction's rest is stored as a 32-bit float (0x00A35D45). 2^29 + 7,232 less a day is 2^29 + 32, a tie that
    /// rounds to 2^29, and the subtractions after it are exact: the rest is 2^29's, 2,912 s, not the exact 2,944 s.
    #[test]
    fn seconds_to_day_milliseconds_0x00a35cf0_reduces_in_f32() {
        assert_eq!(seconds_to_day_milliseconds(536_878_144.0), 2_912_000);
        assert_eq!(seconds_to_day_milliseconds(536_870_912.0), 2_912_000);
    }

    /// A NaN is not negative and takes no day off: `_ftol2_sse` (0x008E34F0) gives its indefinite, 0x80000000.
    #[test]
    fn seconds_to_day_milliseconds_0x00a35cf0_gives_the_indefinite_for_a_nan() {
        assert_eq!(seconds_to_day_milliseconds(f32::NAN), FTOL_INDEFINITE);
        assert_eq!(seconds_to_day_milliseconds(-f32::NAN), FTOL_INDEFINITE);
        assert_eq!(FTOL_INDEFINITE, i32::MIN);
    }

    /// A count below a day, a negative one included, is no day (0x00A35D95 not taken).
    #[test]
    fn seconds_to_days_0x00a35d80_gives_none_below_a_day() {
        for seconds in [
            0.0_f32,
            -0.0,
            1.5,
            7_199.0,
            7_199.999,
            -3.0,
            -DAY_SECONDS,
            -100_000.0,
            f32::NEG_INFINITY,
        ] {
            assert_eq!(seconds_to_days(seconds), 0, "{seconds}");
        }
    }

    /// A day or more counts the whole days taken off while a day is not above what is left (0x00A35DBA..0x00A35DCE).
    #[test]
    fn seconds_to_days_0x00a35d80_counts_the_whole_days() {
        assert_eq!(seconds_to_days(7_200.5), 1);
        assert_eq!(seconds_to_days(14_399.75), 1);
        assert_eq!(seconds_to_days(20_000.0), 2);
        assert_eq!(seconds_to_days(72_100.25), 10);
        assert_eq!(seconds_to_days(1_000_000.0), 138);
    }

    /// An equal count enters the loop (0x00A35D95, 0x00A35DB4): exactly n days' seconds is n days.
    #[test]
    fn seconds_to_days_0x00a35d80_counts_exactly_whole_days() {
        assert_eq!(seconds_to_days(DAY_SECONDS), 1);
        assert_eq!(seconds_to_days(2.0 * DAY_SECONDS), 2);
        assert_eq!(seconds_to_days(10.0 * DAY_SECONDS), 10);
    }

    /// Each rest is stored as a 32-bit float (0x00A35DBF). From 2^30 down to 2^29 + 4,960 every subtraction of a day rounds
    /// to 7,168 s (74,898 of them), and the 74,565 below are exact: 149,463 days, where 2^30 holds 149,130 exact days.
    #[test]
    fn seconds_to_days_0x00a35d80_counts_in_f32() {
        assert_eq!(seconds_to_days(1_073_741_824.0), 149_463);
        assert_eq!(seconds_to_days(536_872_960.0), 74_565);
    }

    /// A NaN is unordered: the JP at 0x00A35DB4 skips the loop, no day.
    #[test]
    fn seconds_to_days_0x00a35d80_gives_none_for_a_nan() {
        assert_eq!(seconds_to_days(f32::NAN), 0);
        assert_eq!(seconds_to_days(-f32::NAN), 0);
    }

    /// `DELAYEVENT` (0x00657F30) and its kin take `SecondsToDays` and `SecondsToDayMilliseconds` (0x00A35CF0) of one count:
    /// the two take the same days off, in f32, so the days and the milliseconds together are the count's.
    #[test]
    fn seconds_to_days_0x00a35d80_takes_off_the_days_seconds_to_day_milliseconds_does() {
        assert_eq!(
            (seconds_to_days(DAY_SECONDS), seconds_to_day_milliseconds(DAY_SECONDS)),
            (1, 0)
        );
        assert_eq!(
            (seconds_to_days(7_200.5), seconds_to_day_milliseconds(7_200.5)),
            (1, 500)
        );
        assert_eq!(
            (seconds_to_days(7_199.5), seconds_to_day_milliseconds(7_199.5)),
            (0, 7_199_500)
        );
        assert_eq!(
            (
                seconds_to_days(1_073_741_824.0),
                seconds_to_day_milliseconds(1_073_741_824.0)
            ),
            (149_463, 4_960_000)
        );
    }

    /// A year up to 32,000 counts 336 days (the IMUL by 0x150 at 0x00A35C4B, the bound at 0x00A35C44).
    #[test]
    fn day_number_0x00a35c40_counts_336_days_a_year_up_to_32000() {
        assert_eq!(day_number(0, 1, 1), 0);
        assert_eq!(day_number(1, 1, 1), 336);
        assert_eq!(day_number(1340, 1, 1), 450_240);
        assert_eq!(day_number(32_000, 1, 1), 10_752_000);
    }

    /// A year above 32,000 counts 0x6DEC0 days, year 1340's (0x00A35C53).
    #[test]
    fn day_number_0x00a35c40_counts_a_year_above_32000_as_1340() {
        assert_eq!(day_number(32_001, 1, 1), 450_240);
        assert_eq!(day_number(100_000, 1, 1), 450_240);
        assert_eq!(day_number(u32::MAX, 1, 1), 450_240);
    }

    /// A month 1 to 12 adds 28 days for each before it (0x00A35C64..0x00A35C70).
    #[test]
    fn day_number_0x00a35c40_adds_28_days_a_month() {
        assert_eq!(day_number(0, 1, 1), 0);
        assert_eq!(day_number(0, 2, 1), 28);
        assert_eq!(day_number(0, 6, 1), 140);
        assert_eq!(day_number(0, 12, 1), 308);
    }

    /// A month outside 1 to 12, 0 included (its month - 1 wraps past the bound at 0x00A35C62), adds 0x8C days, month 6's
    /// (0x00A35C75).
    #[test]
    fn day_number_0x00a35c40_counts_a_month_outside_1_to_12_as_6() {
        for month in [0, 13, 99, u32::MAX] {
            assert_eq!(day_number(0, month, 1), 140, "month {month}");
            assert_eq!(day_number(2, month, 3), 2 * 336 + 140 + 2, "month {month}");
        }
    }

    /// A day 1 to 28 adds day - 1 (0x00A35C86).
    #[test]
    fn day_number_0x00a35c40_adds_the_day_less_one() {
        assert_eq!(day_number(0, 1, 1), 0);
        assert_eq!(day_number(0, 1, 2), 1);
        assert_eq!(day_number(0, 1, 28), 27);
    }

    /// A day outside 1 to 28, 0 included (its day - 1 wraps), adds nothing (0x00A35C84 to the RET): the date counts as the
    /// month's first.
    #[test]
    fn day_number_0x00a35c40_adds_nothing_for_a_day_outside_1_to_28() {
        for day in [0, 29, 31, u32::MAX] {
            assert_eq!(day_number(0, 3, day), 56, "day {day}");
            assert_eq!(day_number(5, 3, day), day_number(5, 3, 1), "day {day}");
        }
    }

    /// The year's days, the month's and the day's add up, and `SetDateTime` (0x00A35E80) takes the sum as whole days
    /// before the time of day.
    #[test]
    fn day_number_0x00a35c40_adds_the_three_parts() {
        assert_eq!(day_number(1340, 6, 1), 450_380);
        assert_eq!(day_number(3, 4, 5), 3 * 336 + 3 * 28 + 4);
        assert_eq!(day_number(40_000, 0, 0), 450_240 + 140);
        assert_eq!(
            date_time_ms(3, 4, 5, 1, 0, 0, 7),
            (3 * 336 + 3 * 28 + 4) * DAY_MS + 300_000 + 7
        );
    }

    /// An hour below 24 adds hour x the minutes an hour has x 60,000 ms (0x00A35C9C, 0x00A35C9F).
    #[test]
    fn milliseconds_of_day_0x00a35c90_counts_an_hour_as_minutes_per_hour_minutes() {
        assert_eq!(milliseconds_of_day(0, 0, 0, 0), 0);
        assert_eq!(
            milliseconds_of_day(1, 0, 0, 0),
            HOUR_LENGTH.minutes_per_hour * MINUTE_MS
        );
        assert_eq!(milliseconds_of_day(1, 0, 0, 0), 300_000);
        assert_eq!(milliseconds_of_day(23, 0, 0, 0), 6_900_000);
    }

    /// An hour of 24 or more counts as hour 23 (0x00A35CA7).
    #[test]
    fn milliseconds_of_day_0x00a35c90_counts_an_hour_above_23_as_23() {
        for hour in [24, 25, 1000, u32::MAX] {
            assert_eq!(milliseconds_of_day(hour, 0, 0, 0), 6_900_000, "hour {hour}");
            assert_eq!(
                milliseconds_of_day(hour, 0, 0, 0),
                milliseconds_of_day(23, 0, 0, 0),
                "hour {hour}"
            );
        }
    }

    /// A minute below 60 adds 60,000 ms each (0x00A35CB6).
    #[test]
    fn milliseconds_of_day_0x00a35c90_adds_60000_ms_a_minute() {
        assert_eq!(milliseconds_of_day(0, 1, 0, 0), 60_000);
        assert_eq!(milliseconds_of_day(0, 59, 0, 0), 3_540_000);
    }

    /// A minute of 60 or more counts as minute 59 (0x00A35CC0).
    #[test]
    fn milliseconds_of_day_0x00a35c90_counts_a_minute_above_59_as_59() {
        for minute in [60, 61, 1000, u32::MAX] {
            assert_eq!(milliseconds_of_day(0, minute, 0, 0), 3_540_000, "minute {minute}");
        }
    }

    /// A second below 60 adds 1,000 ms each (0x00A35CCE).
    #[test]
    fn milliseconds_of_day_0x00a35c90_adds_1000_ms_a_second() {
        assert_eq!(milliseconds_of_day(0, 0, 1, 0), 1000);
        assert_eq!(milliseconds_of_day(0, 0, 59, 0), 59_000);
    }

    /// A second of 60 or more counts as 56 s, not 59 (0x00A35CE3): less than second 59.
    #[test]
    fn milliseconds_of_day_0x00a35c90_counts_a_second_above_59_as_56() {
        for second in [60, 61, 1000, u32::MAX] {
            assert_eq!(milliseconds_of_day(0, 0, second, 0), 56_000, "second {second}");
        }
        assert!(milliseconds_of_day(0, 0, 60, 0) < milliseconds_of_day(0, 0, 59, 0));
    }

    /// The parts and the milliseconds, signed, add as 32-bit and wrap (0x00A35CDA, 0x00A35CE8).
    #[test]
    fn milliseconds_of_day_0x00a35c90_adds_ms_signed_and_wraps() {
        assert_eq!(milliseconds_of_day(1, 2, 3, 4), 300_000 + 120_000 + 3000 + 4);
        assert_eq!(milliseconds_of_day(99, 99, 99, 5), 6_900_000 + 3_540_000 + 56_000 + 5);
        assert_eq!(milliseconds_of_day(0, 0, 1, -1500), -500);
        assert_eq!(milliseconds_of_day(0, 0, 0, i32::MAX), i32::MAX);
        assert_eq!(milliseconds_of_day(0, 0, 1, i32::MAX), i32::MIN + 999);
        assert_eq!(
            milliseconds_of_day(23, 59, 59, i32::MAX),
            i32::MAX.wrapping_add(6_900_000 + 3_540_000 + 59_000)
        );
    }

    /// `SetDateTime` (0x00A35E80) puts the time of day after the date's whole days; a negative time of day takes from them.
    #[test]
    fn milliseconds_of_day_0x00a35c90_follows_the_days_in_set_date_time() {
        assert_eq!(
            date_time_ms(1340, 6, 1, 23, 59, 56, 0),
            450_380 * DAY_MS + i64::from(milliseconds_of_day(23, 59, 56, 0))
        );
        assert_eq!(date_time_ms(0, 1, 2, 0, 0, 0, -1), DAY_MS - 1);
        assert_eq!(
            date_time_ms(0, 1, 1, 24, 60, 60, 7),
            i64::from(6_900_000 + 3_540_000 + 56_000 + 7)
        );
    }

    /// `Stub::ClearByte_0x84` (0x007CD350), called by `GameMode::OnPausedChanged` (0x006946E0) on the module's tutorial
    /// control (+0x498) as the game goes on, clears the control's +0x84: it no longer holds the pause.
    #[test]
    fn clear_byte_0x84_0x007cd350_clears_the_tutorial_controls_pause_on_an_unpause() {
        let mut w = World::default();
        w.set_paused(true);
        w.interface.tutorials.paused = true;
        assert!(w.set_paused(false));
        assert!(!w.paused());
        assert!(!w.interface.tutorials.paused);
    }

    /// The one byte +0x84 is written (0x007CD350) and nothing else of the control: its pages, `Enabled` (+0x74), the
    /// `ShowTutorials` option and the training step it waits on are as they were.
    #[test]
    fn clear_byte_0x84_0x007cd350_writes_nothing_else_of_the_control() {
        let mut w = World::default();
        w.set_paused(true);
        w.interface.tutorials.paused = true;
        w.interface.tutorials.enabled = false;
        w.interface.tutorials.show = false;
        let entries = w.interface.tutorials.entries.len();
        assert!(w.set_paused(false));
        assert!(!w.interface.tutorials.paused);
        assert!(!w.interface.tutorials.enabled);
        assert!(!w.interface.tutorials.show);
        assert_eq!(w.interface.tutorials.entries.len(), entries);
        assert!(w.interface.tutorials.waiting.is_none());
        assert_eq!(w.interface.training_mode, 0);
    }

    /// `GameMode::OnPausedChanged` (0x006946E0) reaches it only when `paused` is false: a pause leaves the byte set, and
    /// an unpause `SetPaused` refuses in a training mode (0x005D6780..0x005D67AF) never reaches the mode, so leaves it too.
    #[test]
    fn clear_byte_0x84_0x007cd350_is_reached_only_on_an_unpause() {
        let mut w = World::default();
        w.interface.tutorials.paused = true;
        assert!(w.set_paused(true));
        assert!(w.paused());
        assert!(w.interface.tutorials.paused);
        w.interface.training_mode = 1;
        assert!(!w.set_paused(false));
        assert!(w.paused());
        assert!(w.interface.tutorials.paused);
    }

    /// `GameModeController::OnPausedChanged` (0x006402F0) forwards to the current mode (slot +0x3C at 0x006402FC). Every
    /// shipped mode inherits `GameMode::OnPausedChanged` (0x006946E0) or calls it (explore's 0x0070B950), so an unpause
    /// clears the tutorial control's +0x84 in every mode.
    #[test]
    fn on_paused_changed_0x006402f0_clears_the_tutorial_pause_in_every_mode() {
        use crate::gui::GameMode;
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
            let mut w = World::default();
            w.game_mode_controller.set_mode_for_test(mode);
            w.set_paused(true);
            w.interface.tutorials.paused = true;
            assert!(w.set_paused(false), "{mode:?}");
            assert!(!w.interface.tutorials.paused, "{mode:?}");
        }
    }

    /// `CClientExoApp::SetPaused` drops a call that changes nothing (0x005D677A) before it reaches
    /// `GameModeController::OnPausedChanged` (0x006402F0): asking a running game to go on leaves the tutorial control's
    /// +0x84 as it was.
    #[test]
    fn on_paused_changed_0x006402f0_is_not_reached_without_a_change() {
        let mut w = World::default();
        assert!(!w.paused());
        w.interface.tutorials.paused = true;
        assert!(w.set_paused(false));
        assert!(w.interface.tutorials.paused);
    }

    /// `CClientExoApp::SetPaused` 0x005D6740: a pause that goes through stops the world (SetWorldClocksStopped 0x005D67D7):
    /// no creature and no client update runs; the unpause lets them go again. The flag is stored (slot +0x54 at
    /// 0x005D69E4), so the next call compares against it.
    #[test]
    fn set_paused_0x005d6740_stops_and_restarts_the_world() {
        let mut w = World::default();
        assert!(!w.update_held(1) && !w.client_update_held());
        assert!(w.set_paused(true));
        assert!(w.paused());
        assert!(w.update_held(1) && w.client_update_held());
        assert!(w.set_paused(false));
        assert!(!w.paused());
        assert!(!w.update_held(1) && !w.client_update_held());
    }

    /// 0x005D6782: the training mode's refusal is only of an unpause; a pause in one goes through.
    #[test]
    fn set_paused_0x005d6740_a_training_mode_never_refuses_a_pause() {
        let mut w = World::default();
        w.interface.training_mode = 2;
        assert!(w.set_paused(true));
        assert!(w.paused());
        assert!(w.interface.movie_calls.is_empty(), "no popup refreshed");
    }

    /// 0x005D6791..0x005D67AF: with no training mode an unpause goes through, the tutorial control untouched but its
    /// paused byte (the mode's OnPausedChanged).
    #[test]
    fn set_paused_0x005d6740_an_unpause_outside_training_goes_through() {
        let mut w = World::default();
        w.set_paused(true);
        assert!(w.set_paused(false));
        assert!(!w.paused());
        assert!(w.interface.movie_calls.is_empty());
    }

    /// `GameModeCutscene::Leave` (0x00692450) runs the end script (0x006925E9) before it lets the world go (0x005D5540(0) at
    /// 0x006925F5): until the host's word at the cut's end the world is held and the mode is 5, which the script sees; after
    /// it the world runs again in the mode taken.
    #[test]
    fn leave_0x00692450_lets_the_world_go_after_the_end_script() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Cutscene, true);
        assert!(w.world_held());
        assert_eq!(
            w.game_mode_controller.mode(),
            GameMode::Cutscene,
            "the script runs in mode 5"
        );
        w.leave_cutscene();
        assert!(!w.world_held());
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
    }

    /// `GameModeCutscene::Enter` (0x00692980) holds the world (`SetWorldClocksStopped(1)` at 0x00692B17): explore holds
    /// nothing, the cut does, and a delayed event waits through it.
    #[test]
    fn enter_0x00692980_holds_the_world() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Explore, true);
        assert!(!w.world_held());
        w.switch_mode_at_once(GameMode::Cutscene, true);
        assert!(w.world_held());
        assert_eq!(w.game_mode_controller.mode(), GameMode::Cutscene);
    }

    /// 0x006925F5 lets the world go unconditionally: a conversation the cut's end takes from the stack runs with the world
    /// let go too (the dialogue mode holds nothing).
    #[test]
    fn leave_0x00692450_lets_the_world_go_into_a_conversation_too() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Cutscene, true);
        crate::world::state::tests_support::ask_conversation(&mut w);
        assert!(w.world_held());
        w.leave_cutscene();
        assert_eq!(w.game_mode_controller.mode(), GameMode::Dialog);
        assert!(!w.world_held());
    }
}
