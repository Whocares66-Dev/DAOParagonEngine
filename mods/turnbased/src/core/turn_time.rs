//! Exact `DAOTurnBased` turn-clock and time-bar accounting (`TurnTime` & `TurnBudget`).
//!
//! Keeps two distinct quantities cleanly separated:
//! - **Capacity (`capacity_ms`)**: the creature's spendable bar for this turn (`4000 ms +
//!   Combat Tactics bonus + rollover`). Actions, movement, and pending overflow spend capacity.
//! - **Own clock (`turn_ms = 4000 ms`)**: how much time passes on the creature's own cooldowns,
//!   buffs, debuffs, regeneration, and DoT timers during this turn. Regardless of Combat Tactics
//!   bonus or rollover, a creature's own clock always advances **exactly `4000 ms`** across one
//!   turn (`progress / capacity_ms`).

use crate::core::rules::{BASE_TURN_MS, rollover_cap_ms, tactics_bonus_ms};

/// Combat Tactics bonus capacity and rollover cap for one fighter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TacticsTime {
    pub bonus_ms: u32,
    pub rollover_cap_ms: u32,
}

pub const fn time_from_tactics(rank: i32) -> TacticsTime {
    TacticsTime {
        bonus_ms: tactics_bonus_ms(rank) as u32,
        rollover_cap_ms: rollover_cap_ms(rank) as u32,
    }
}

/// Capacity spent and corresponding clock advance from one `TurnTime::spend` call.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimePayment {
    pub capacity_ms: u32,
    pub clock_ms: u32,
}

/// Rollover banked and remaining clock share at the end of a turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TurnTimeEnd {
    pub rollover_ms: u32,
    pub clock_ms: u32,
}

/// Exact fixed-point ratio between spendable bar capacity (`capacity_ms`) and the creature's
/// turn clock (`turn_ms`, normally `4000 ms`).
///
/// One capacity millisecond equals `turn_ms` internal units; one clock millisecond equals
/// `capacity_ms` internal units. Products of two `u32` values never overflow `u64`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnTime {
    turn_ms: u32,
    capacity_ms: u32,
    progress: u64,
}

impl Default for TurnTime {
    fn default() -> Self {
        Self::new(BASE_TURN_MS as u32, 0, 0)
    }
}

impl TurnTime {
    pub fn new(turn_ms: u32, bonus_ms: u32, rollover_ms: u32) -> Self {
        let turn_ms = turn_ms.max(1);
        let cap = (u64::from(turn_ms) + u64::from(bonus_ms) + u64::from(rollover_ms)).min(u64::from(u32::MAX)) as u32;
        Self {
            turn_ms,
            capacity_ms: cap,
            progress: 0,
        }
    }

    #[inline]
    fn total(&self) -> u64 {
        u64::from(self.capacity_ms) * u64::from(self.turn_ms)
    }

    pub const fn turn_ms(&self) -> u32 {
        self.turn_ms
    }

    pub const fn capacity(&self) -> u32 {
        self.capacity_ms
    }

    pub fn capacity_left(&self) -> u32 {
        ((self.total() - self.progress) / u64::from(self.turn_ms)) as u32
    }

    pub fn clock_elapsed(&self) -> u32 {
        (self.progress / u64::from(self.capacity_ms)) as u32
    }

    pub fn clock_left(&self) -> u32 {
        self.turn_ms.saturating_sub(self.clock_elapsed())
    }

    /// Spends up to `capacity_ms` of the bar; returns the amount actually paid and the resulting
    /// whole-millisecond advance on the creature's own clock.
    pub fn spend(&mut self, capacity_ms: u32) -> TimePayment {
        let before = self.clock_elapsed();
        let paid = capacity_ms.min(self.capacity_left());
        self.progress += u64::from(paid) * u64::from(self.turn_ms);
        TimePayment {
            capacity_ms: paid,
            clock_ms: self.clock_elapsed() - before,
        }
    }

    /// Consumes `clock_ms` of the creature's own clock (and the proportional share of the bar).
    /// Used for conditions (partial-turn stun/paralyze) and involuntary holds (knockdown get-up).
    pub fn hold(&mut self, clock_ms: u32) -> u32 {
        let before = self.clock_elapsed();
        let add = (u64::from(clock_ms) * u64::from(self.capacity_ms)).min(self.total() - self.progress);
        self.progress += add;
        self.clock_elapsed() - before
    }

    /// Refunds `capacity_ms` for an action that failed without running.
    pub fn refund(&mut self, capacity_ms: u32) {
        let sub = (u64::from(capacity_ms) * u64::from(self.turn_ms)).min(self.progress);
        self.progress -= sub;
    }

    /// Finishes the turn, returning rollover banked (capped at `rollover_cap_ms`) and the clock
    /// share left to advance. Calling twice is inert.
    pub fn finish(&mut self, rollover_cap_ms: u32) -> TurnTimeEnd {
        let result = TurnTimeEnd {
            rollover_ms: rollover_cap_ms.min(self.capacity_left()),
            clock_ms: self.clock_left(),
        };
        self.progress = self.total();
        result
    }
}

/// Complete time & movement budget for a single active turn (exact port of `tb::TurnBudget`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TurnBudget {
    bar: bool,
    time: TurnTime,
    pace_mps: f32,
    free_m: f32,
    walked_m: f32,
    free_walked_m: f32,
    owed_meters: f32,
    overwalked_m: f32,
    credit_m: f32,
}

impl TurnBudget {
    /// Empty budget for a turn that is passed over (lost to condition, frozen, fallen, or charging).
    pub fn empty() -> Self {
        Self::default()
    }

    /// Active bar of time with walking pace `pace_mps` and free repositioning step `free_meters`.
    pub fn new_bar(time: TurnTime, pace_mps: f32, free_meters: f32) -> Self {
        Self {
            bar: true,
            time,
            pace_mps: if pace_mps.is_finite() && pace_mps > 0.0 {
                pace_mps
            } else {
                1.0
            },
            free_m: free_meters.max(0.0),
            walked_m: 0.0,
            free_walked_m: 0.0,
            owed_meters: 0.0,
            overwalked_m: 0.0,
            credit_m: 0.0,
        }
    }

    pub const fn has_bar(&self) -> bool {
        self.bar
    }

    pub fn time_left(&self) -> bool {
        self.bar && self.time.capacity_left() > 0
    }

    /// Spends `cost_ms` of the bar for an action; returns any unpaid remainder owed to next turn.
    pub fn spend_action(&mut self, cost_ms: u32) -> u32 {
        if !self.bar {
            return 0;
        }
        let paid = self.time.spend(cost_ms);
        cost_ms.saturating_sub(paid.capacity_ms)
    }

    /// Refunds `charged_ms` for an action that failed without running.
    pub fn give_action_back(&mut self, charged_ms: u32) {
        if self.bar {
            self.time.refund(charged_ms);
        }
    }

    /// Exhausts the entire remaining bar, free meter, and prepaid walking credit.
    pub fn spend_all_actions(&mut self) {
        if !self.bar {
            return;
        }
        let left = self.time.capacity_left();
        let _ = self.time.spend(left);
        self.free_walked_m = self.free_walked_m.max(self.free_m);
        self.credit_m = 0.0;
        self.owed_meters = 0.0;
    }

    pub fn free_step_left(&self) -> f32 {
        if !self.bar {
            0.0
        } else {
            (self.free_m - self.free_walked_m).max(0.0)
        }
    }

    pub fn movement_left(&self) -> f32 {
        if !self.bar {
            return 0.0;
        }
        let free_left = self.free_step_left();
        let timed = (self.time.capacity_left() as f32 / 1000.0 * self.pace_mps) - self.owed_meters;
        self.credit_m + free_left + timed.max(0.0)
    }

    pub const fn walked(&self) -> f32 {
        self.walked_m
    }

    pub const fn overwalked(&self) -> f32 {
        if self.bar { self.overwalked_m } else { self.walked_m }
    }

    /// Charges `meters` walked: prepaid credit first, then free meter, then bar time at `pace_mps`.
    pub fn walk(&mut self, mut meters: f32) {
        if !meters.is_finite() || meters <= 0.0 {
            return;
        }
        self.walked_m += meters;
        if !self.bar {
            return;
        }
        let credited = meters.min(self.credit_m);
        self.credit_m -= credited;
        meters -= credited;
        if meters <= 0.0 {
            return;
        }
        let freed = meters.min((self.free_m - self.free_walked_m).max(0.0));
        self.free_walked_m += freed;
        self.owed_meters += meters - freed;
        let whole_ms = (self.owed_meters / self.pace_mps * 1000.0).floor() as u32;
        if whole_ms == 0 {
            return;
        }
        let paid = self.time.spend(whole_ms);
        self.owed_meters = (self.owed_meters - (whole_ms as f32 / 1000.0) * self.pace_mps).max(0.0);
        if paid.capacity_ms < whole_ms {
            self.overwalked_m += ((whole_ms - paid.capacity_ms) as f32 / 1000.0) * self.pace_mps;
        }
    }

    pub fn walk_cost_ms(&self, meters: f32) -> u32 {
        if !self.bar {
            return 0;
        }
        let rest = meters - self.credit_m - self.free_step_left();
        if !rest.is_finite() || rest <= 0.0 {
            return 0;
        }
        (rest / self.pace_mps * 1000.0).ceil() as u32
    }

    pub fn set_pace(&mut self, pace_mps: f32) {
        if self.bar && pace_mps.is_finite() && pace_mps > 0.0 {
            self.pace_mps = pace_mps;
        }
    }

    pub const fn pace_mps(&self) -> f32 {
        if self.bar { self.pace_mps } else { 0.0 }
    }

    /// Holds `clock_ms` of the creature's own clock, consuming the proportional share of the bar.
    pub fn hold_clock(&mut self, clock_ms: u32) -> u32 {
        if self.bar { self.time.hold(clock_ms) } else { 0 }
    }

    pub fn clock_elapsed_ms(&self) -> u32 {
        if self.bar { self.time.clock_elapsed() } else { 0 }
    }

    pub fn capacity_ms(&self) -> u32 {
        if self.bar { self.time.capacity() } else { 0 }
    }

    pub fn capacity_left_ms(&self) -> u32 {
        if self.bar { self.time.capacity_left() } else { 0 }
    }

    pub fn finish(&mut self, rollover_cap_ms: u32) -> u32 {
        if !self.bar {
            return 0;
        }
        self.time.finish(rollover_cap_ms).rollover_ms
    }
}
