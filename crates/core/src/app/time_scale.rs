//! The game's time scale (`CClientExoApp` +0x2BC..+0x2E8): what a deathblow's slow motion changes, read in the GOG exe.
//!
//! - **The state** is a `Math::SineFade` (`CClientExoApp` +0x2BC: from, to, duration, current, elapsed, progress) and a
//!   list of creature ids that hold the scale (+0x2DC). At first it is 1.0 to 1.0, no duration, current 1.0.
//! - **Holding** (`AcquireTimeScale` 0x00745DF0, from `DeathblowStart` 0x0074641C): the creature's id is pushed;
//!   `ReleaseTimeScale` (0x005D8240, from `DeathblowEnd` 0x007473DE) removes it and, once the list is empty, sets 1.0 at once.
//! - **Setting** (`SetTimeScale` 0x005D81C0): a call that names a creature that doesn't hold the scale is dropped (-1 names
//!   none and always goes through). Else from = the current value, to = the scale, the duration the ramp, the elapsed time
//!   0; with no ramp the current value is the scale at once, with one it stays and the frame's advance moves it.
//!   `ResetTimeScale` (0x005D8E50) empties the holder list (the vector clear 0x005198D0 on +0x2DC), then is
//!   `SetTimeScale(1.0, 0, -1)`.
//! - **The event** (`CCObject::OnAnimEventGameSpeed` 0x00696D20, animation event 33 `GameSpeed`): the event's text read as
//!   a float, and where it is above 0 a `SetTimeScale(value, 0.1 s, the creature)` (the ramp is the float at 0x00C02088).
//! - **The frame** (`CClientExoApp::FrameUpdate` 0x005D7560): the fade advances by the frame's seconds (0 where the world
//!   timer's speed is 0: a pause), and a current value of 0 or more is the world timer's scale (+0x54) and the animation
//!   manager's (slot 0x18). [`TimeScale::advance`] and [`TimeScale::current`] are those.
//! - **The fade** (`Math::SineFade::Advance` 0x005CC4D0): only while the duration is above 0 and the elapsed time under it;
//!   the elapsed time clamped to the duration, the progress its fraction, the value `SineEase` (0x005CBC90) of it:
//!   `from + (to - from) * (sin(pi t - pi / 2) + 1) / 2`.

/// The ramp the game speed event asks for (0x00C02088), seconds.
pub const EVENT_RAMP: f32 = 0.1;

/// The scale and the creatures that hold it.
#[derive(Clone, Debug, PartialEq)]
pub struct TimeScale {
    from: f32,
    to: f32,
    duration: f32,
    current: f32,
    elapsed: f32,
    holders: Vec<u32>,
}

impl Default for TimeScale {
    fn default() -> Self {
        Self {
            from: 1.0,
            to: 1.0,
            duration: 0.0,
            current: 1.0,
            elapsed: 0.0,
            holders: Vec::new(),
        }
    }
}

impl TimeScale {
    /// The scale now (+0x2C8).
    pub fn current(&self) -> f32 {
        self.current
    }

    /// A creature takes hold of the scale (`AcquireTimeScale` 0x00745DF0).
    pub fn acquire(&mut self, creature: u32) {
        self.holders.push(creature);
    }

    /// A creature lets go (`ReleaseTimeScale` 0x005D8240): every entry of it taken off (`Core::VectorRemoveValue` 0x004E9640,
    /// `std::remove` and erase), and the scale 1.0 again once nobody holds it.
    pub fn release(&mut self, creature: u32) {
        if !self.holders.contains(&creature) {
            return;
        }
        self.holders.retain(|&c| c != creature);
        if self.holders.is_empty() {
            self.set_time_scale(1.0, 0.0, None);
        }
    }

    /// `CClientExoApp::ResetTimeScale` (0x005D8E50), from the game's load (`GameModeLoading::UpdateGameLoad` 0x006C76F0):
    /// every hold let go (the vector clear 0x005198D0 on +0x2DC, at 0x005D8E5B), then the scale 1.0 at once.
    pub fn reset_time_scale(&mut self) {
        self.holders.clear();
        self.set_time_scale(1.0, 0.0, None);
    }

    /// `SetTimeScale` (0x005D81C0): `by` is the creature asking, `None` for the engine's own (-1).
    pub fn set_time_scale(&mut self, scale: f32, ramp: f32, by: Option<u32>) {
        if by.is_some_and(|c| !self.holders.contains(&c)) {
            return;
        }
        self.from = self.current;
        self.to = scale;
        self.duration = ramp;
        self.elapsed = 0.0;
        if ramp <= 0.0 {
            self.current = scale;
        }
    }

    /// The game speed animation event (`OnAnimEventGameSpeed` 0x00696D20): the event's text as a float, above 0 only.
    pub fn animation_event(&mut self, text: &str, creature: u32) {
        let value = text.trim().parse::<f32>().unwrap_or(0.0);
        if value > 0.0 {
            self.set_time_scale(value, EVENT_RAMP, Some(creature));
        }
    }

    /// The fade a frame on (`SineFade::Advance` 0x005CC4D0): `dt` is the frame's seconds, 0 while the world timer is stopped.
    pub fn advance(&mut self, dt: f32) {
        if self.duration <= 0.0 || self.elapsed >= self.duration {
            return;
        }
        self.elapsed = (self.elapsed + dt).min(self.duration);
        let t = self.elapsed / self.duration;
        self.current = crate::math::ease::sine_ease(self.from, self.to, t);
    }
}

/// The longest step the animation clock takes: the double at 0x00AE7D70 (0.1) that `AnimationManager::Update` (0x0080E280)
/// caps `now - last` with. The world timer caps its own frame with the same constant (`WorldTimer::Update` 0x00A358F0, over it
/// 0x00AE7BD8, 0.1 as a float), so both clocks stand at 0.1 s a frame.
pub const ANIMATION_STEP_MAX: f32 = 0.1;

/// The animation manager's pause byte (`AnimationManager` +0x94, written by `SetPaused` 0x00810300, its vftable slot 0x14:
/// `MOV byte ptr [ECX + 0x94], AL`), which `Update` (0x0080E280) tests. It is not the game's pause itself but the last value
/// handed to it: `CClientExoApp::SetWorldClocksStopped` (0x005D5540) hands it the clocks' new state only when that state changes
/// (its test of the app's +0x100 byte at the head), and character creation's enter unpauses it with the game paused
/// (`GameModeCharGen::Enter` 0x00719540, the CALL through slot 0x14 at 0x0071966D), so the creation's figure moves while the
/// world stands, until the clocks next change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnimationPause {
    /// The world clocks' state as `SetWorldClocksStopped` last set it (the app's +0x100).
    clocks_stopped: bool,
    /// The manager's byte (+0x94).
    paused: bool,
}

impl AnimationPause {
    /// `CClientExoApp::SetWorldClocksStopped` (0x005D5540) as it reaches the manager: a change of the clocks' state is handed
    /// on (`SetPaused(stopped)` through slot 0x14); the same state again does nothing, the manager's byte left as it is.
    /// Answers whether the state changed, for the rest of the function (`World::set_world_clocks_stopped`).
    pub fn clocks_stopped(&mut self, stopped: bool) -> bool {
        if self.clocks_stopped == stopped {
            return false;
        }
        self.clocks_stopped = stopped;
        self.paused = stopped;
        true
    }

    /// The world clocks' state (the app's +0x100), which `World_Update` (0x0064B010) tests first (0x0064B01C).
    pub fn clocks_are_stopped(&self) -> bool {
        self.clocks_stopped
    }

    /// `AnimationManager::SetPaused` (0x00810300) called directly, as creation's enter does with 0.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// The manager's byte, which [`animation_step`] takes.
    pub fn paused(&self) -> bool {
        self.paused
    }
}

/// The animation clock's step for a frame (`AnimationManager::Update` 0x0080E280, called by `EclipseGame::FrameStep` 0x004025C0
/// after `CClientExoApp::FrameUpdate` has set the manager's scale, `SetTimeScale` slot 0x18, from the fade's current value in
/// the same frame): the real seconds since the last frame, capped at [`ANIMATION_STEP_MAX`], times the scale just set; the
/// frame delta is 0 while the manager is paused (its byte set, [`AnimationPause::paused`], which leaves 0x68 at 0). The world
/// timer takes the speed `FrameUpdate` stores (+0x54) only at its next `Advance`, a frame later.
pub fn animation_step(real: f32, scale: f32, paused: bool) -> f32 {
    if paused {
        0.0
    } else {
        real.min(ANIMATION_STEP_MAX) * scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x0080E28F-0x0080E29C: a real step under 0.1 s is kept whole (JZ when 0.1 is above it), then multiplied by the
    /// scale (0x0080E2A5 FMUL [ECX+0x98]).
    #[test]
    fn a_short_frame_is_kept_whole_and_scaled() {
        assert_eq!(animation_step(0.0625, 0.5, false), 0.03125);
        assert_eq!(animation_step(0.0625, 1.0, false), 0.0625);
        assert_eq!(animation_step(0.0, 1.0, false), 0.0);
    }

    /// 0x0080E298 FSTP ST1 keeps the 0.1 at 0x00AE7D70 when it is not above the delta: a long frame, or one of exactly
    /// 0.1 s, steps 0.1 x scale.
    #[test]
    fn a_long_frame_is_cut_to_the_most_step() {
        assert_eq!(animation_step(0.5, 1.0, false), ANIMATION_STEP_MAX);
        assert_eq!(animation_step(0.5, 0.5, false), ANIMATION_STEP_MAX * 0.5);
        assert_eq!(animation_step(ANIMATION_STEP_MAX, 0.5, false), ANIMATION_STEP_MAX * 0.5);
        assert_eq!(animation_step(30.0, 0.25, false), ANIMATION_STEP_MAX * 0.25);
    }

    /// The cap is taken before the scale (FCOM at 0x0080E28F, FMUL at 0x0080E2A5): a long frame at a scale above 1 steps
    /// more than 0.1 s.
    #[test]
    fn the_cap_comes_before_the_scale() {
        assert_eq!(animation_step(0.5, 2.0, false), ANIMATION_STEP_MAX * 2.0);
        assert!(animation_step(0.5, 2.0, false) > ANIMATION_STEP_MAX);
        assert_eq!(animation_step(0.0625, 2.0, false), 0.125);
    }

    /// 0x0080E2B9-0x0080E2BF: with the pause byte (+0x94) set, the game delta (+0x88) is 0, whatever the frame and scale.
    #[test]
    fn a_paused_manager_steps_nothing() {
        assert_eq!(animation_step(0.5, 0.5, true), 0.0);
        assert_eq!(animation_step(0.0625, 1.0, true), 0.0);
        assert_eq!(animation_step(0.0625, 2.0, true), 0.0);
    }

    /// 0x0080E2CB FST [ECX+0x88]: unpaused, the game delta is the capped, scaled step itself.
    #[test]
    fn an_unpaused_manager_steps_the_capped_scaled_frame() {
        assert_eq!(
            animation_step(0.0625, 0.5, false),
            0.0625_f32.min(ANIMATION_STEP_MAX) * 0.5
        );
        assert_eq!(animation_step(0.5, 0.5, false), 0.5_f32.min(ANIMATION_STEP_MAX) * 0.5);
    }

    /// `Update` tests the manager's own byte (0x0080E29E CMP [ECX+0x94]), not the world clocks: after creation's
    /// `SetPaused(0)` (0x0071966D) with the clocks stopped the clips step; once the clocks stop afresh they do not.
    #[test]
    fn the_step_follows_the_managers_byte_not_the_clocks() {
        let mut pause = AnimationPause::default();
        pause.clocks_stopped(true);
        assert_eq!(animation_step(0.0625, 1.0, pause.paused()), 0.0);
        pause.set_paused(false);
        pause.clocks_stopped(true);
        assert_eq!(animation_step(0.0625, 1.0, pause.paused()), 0.0625);
        pause.clocks_stopped(false);
        pause.clocks_stopped(true);
        assert_eq!(animation_step(0.0625, 1.0, pause.paused()), 0.0);
    }

    /// `SetWorldClocksStopped` (0x005D5540) hands the manager a change of the clocks only; creation's enter (0x0071966D) unpauses
    /// the manager with the clocks stopped, and it stays so until the clocks next change (the leave's unpause, or a pause after
    /// a stop that stayed).
    #[test]
    fn the_animation_pause_follows_the_clocks_changes_and_creations_unpause_outlives_them() {
        let mut pause = AnimationPause::default();
        pause.clocks_stopped(true);
        assert!(pause.paused());
        pause.set_paused(false);
        // The clocks stopped again (no change): the manager's byte is left as creation set it.
        pause.clocks_stopped(true);
        assert!(!pause.paused());
        // The clocks go on, then stop: both handed on.
        pause.clocks_stopped(false);
        assert!(!pause.paused());
        pause.clocks_stopped(true);
        assert!(pause.paused());
    }

    /// `SetPaused(1)` (0x00810304 MOV [ECX+0x94],AL) sets the manager's byte with the clocks running, and `Update`
    /// (0x0080E280) then steps nothing.
    #[test]
    fn set_paused_true_sets_the_byte_and_stops_the_step() {
        let mut pause = AnimationPause::default();
        assert!(!pause.paused());
        pause.set_paused(true);
        assert!(pause.paused());
        assert_eq!(animation_step(0.0625, 1.0, pause.paused()), 0.0);
        assert_eq!(animation_step(0.5, 2.0, pause.paused()), 0.0);
    }

    /// `SetPaused(0)` clears the byte even with the world clocks stopped (creation's enter, 0x0071966D): the clock steps
    /// the capped real delta times the scale.
    #[test]
    fn set_paused_false_clears_the_byte_with_the_clocks_stopped() {
        let mut pause = AnimationPause::default();
        pause.clocks_stopped(true);
        assert!(pause.paused());
        pause.set_paused(false);
        assert!(!pause.paused());
        assert_eq!(animation_step(0.0625, 0.5, pause.paused()), 0.03125);
        assert_eq!(animation_step(0.5, 0.5, pause.paused()), ANIMATION_STEP_MAX * 0.5);
    }

    /// The store is unconditional (no test before 0x00810304): each call leaves its own value, whatever the byte held,
    /// and it does not touch the clocks' state, so `SetWorldClocksStopped` (0x005D5540) with an unchanged state leaves the
    /// byte as `SetPaused` set it, while a change is still handed on.
    #[test]
    fn set_paused_overwrites_the_byte_and_leaves_the_clocks_state() {
        let mut pause = AnimationPause::default();
        pause.set_paused(true);
        pause.set_paused(true);
        assert!(pause.paused());
        pause.set_paused(false);
        pause.set_paused(false);
        assert!(!pause.paused());
        // Clocks running (default): SetPaused(1) does not make them stopped, so running again is no change.
        pause.set_paused(true);
        pause.clocks_stopped(false);
        assert!(pause.paused());
        // A real change of the clocks is still handed on.
        pause.clocks_stopped(true);
        assert!(pause.paused());
        pause.set_paused(false);
        pause.clocks_stopped(false);
        assert!(!pause.paused());
        pause.set_paused(true);
        pause.clocks_stopped(true);
        assert!(pause.paused());
    }

    /// Only a creature that holds the scale (a deathblow's) changes it, and when the last lets go the world is at full
    /// speed at once (0x005D81C0, 0x005D8240).
    #[test]
    fn only_a_holder_slows_the_world_and_the_last_to_let_go_restores_it() {
        let mut s = TimeScale::default();
        s.animation_event("0.2", 7);
        assert_eq!(s.current(), 1.0);
        s.acquire(7);
        s.animation_event("0.2", 7);
        s.advance(1.0);
        assert!((s.current() - 0.2).abs() < 1e-6);
        s.acquire(8);
        s.release(7);
        assert!((s.current() - 0.2).abs() < 1e-6);
        s.release(8);
        assert_eq!(s.current(), 1.0);
    }

    /// A creature that took hold twice lets go of both at once (0x005D8240 through 0x004E9640: std::remove takes every
    /// entry equal to it), while another holder keeps the world slowed.
    #[test]
    fn letting_go_takes_every_hold_of_the_creature() {
        let mut s = TimeScale::default();
        s.acquire(7);
        s.acquire(8);
        s.acquire(7);
        s.set_time_scale(0.5, 0.0, Some(7));
        s.release(7);
        assert_eq!(s.current(), 0.5, "8 still holds it: no reset");
        s.set_time_scale(0.2, 0.0, Some(7));
        assert_eq!(s.current(), 0.5, "7 holds it no more: its call is dropped");
        s.set_time_scale(0.3, 0.0, Some(8));
        assert_eq!(s.current(), 0.3);
        s.release(8);
        assert_eq!(s.current(), 1.0);
    }

    /// 0x005D81C0 through 0x008663A0 with nobody holding the scale: the empty list contains no creature, so every
    /// creature's call is dropped; the engine's own (-1) still goes through.
    #[test]
    fn with_no_holder_no_creature_sets_the_scale() {
        let mut s = TimeScale::default();
        s.set_time_scale(0.5, 0.0, Some(7));
        s.set_time_scale(0.5, 0.0, Some(0));
        assert_eq!(s.current(), 1.0);
        s.set_time_scale(0.5, 0.0, None);
        assert_eq!(s.current(), 0.5);
    }

    /// 0x008663A0 finds a holder wherever it sits in the list: first, middle and last each set the scale.
    #[test]
    fn a_holder_anywhere_in_the_list_sets_the_scale() {
        let mut s = TimeScale::default();
        s.acquire(4);
        s.acquire(5);
        s.acquire(6);
        s.set_time_scale(0.4, 0.0, Some(4));
        assert_eq!(s.current(), 0.4);
        s.set_time_scale(0.5, 0.0, Some(5));
        assert_eq!(s.current(), 0.5);
        s.set_time_scale(0.6, 0.0, Some(6));
        assert_eq!(s.current(), 0.6);
    }

    /// 0x008663A0 scans the whole list and answers false for a creature not in it: its call is dropped.
    #[test]
    fn a_creature_not_in_the_list_does_not_set_the_scale() {
        let mut s = TimeScale::default();
        s.acquire(4);
        s.acquire(5);
        s.acquire(6);
        s.set_time_scale(0.3, 0.0, Some(7));
        s.set_time_scale(0.3, 0.0, Some(3));
        assert_eq!(s.current(), 1.0);
    }

    /// 0x008663A0 compares whole 32-bit values (`CMP dword ptr [ESI],ECX`): 0 and 0xFFFFFFFF match only themselves, and a
    /// creature held twice is found.
    #[test]
    fn the_holder_test_is_exact_equality() {
        let mut s = TimeScale::default();
        s.acquire(0);
        s.acquire(0xFFFF_FFFF);
        s.acquire(9);
        s.acquire(9);
        s.set_time_scale(0.3, 0.0, Some(1));
        s.set_time_scale(0.3, 0.0, Some(0xFFFF_FFFE));
        s.set_time_scale(0.3, 0.0, Some(0x7FFF_FFFF));
        assert_eq!(s.current(), 1.0);
        s.set_time_scale(0.4, 0.0, Some(0));
        assert_eq!(s.current(), 0.4);
        s.set_time_scale(0.5, 0.0, Some(0xFFFF_FFFF));
        assert_eq!(s.current(), 0.5);
        s.set_time_scale(0.6, 0.0, Some(9));
        assert_eq!(s.current(), 0.6);
    }

    /// 0x005D8240 asks 0x008663A0 first (`005d8251 CALL 0x008663a0 / TEST AL,AL / JZ 0x005d8288`): a creature that
    /// doesn't hold the scale lets go of nothing, so even with the list empty the scale is not reset to 1.0.
    #[test]
    fn letting_go_without_holding_resets_nothing() {
        let mut s = TimeScale::default();
        s.set_time_scale(0.5, 0.0, None);
        s.release(7);
        assert_eq!(s.current(), 0.5);
        s.acquire(8);
        s.release(7);
        s.set_time_scale(0.3, 0.0, Some(8));
        assert_eq!(s.current(), 0.3, "8 still holds it");
    }

    /// 0x005D8240 with another holder left (`005d8268 CALL 0x0086bee0 / TEST AL,AL / JZ 0x005d8288`): no reset, so a
    /// ramp under way keeps easing to its scale.
    #[test]
    fn letting_go_with_another_holder_leaves_the_ramp_running() {
        let mut s = TimeScale::default();
        s.acquire(1);
        s.acquire(2);
        s.set_time_scale(0.5, 0.1, Some(1));
        s.advance(0.05);
        s.release(1);
        assert!((s.current() - 0.75).abs() < 1e-5);
        s.advance(10.0);
        assert!((s.current() - 0.5).abs() < 1e-6);
    }

    /// The last to let go sets 1.0 with no ramp (`SetTimeScale(1.0, 0.0, -1)` at 0x005D8283): full speed at once, the ramp
    /// under way given up, and later frames leave it at 1.0.
    #[test]
    fn the_last_to_let_go_restores_full_speed_at_once_cancelling_a_ramp() {
        let mut s = TimeScale::default();
        s.acquire(1);
        s.set_time_scale(0.5, 0.1, Some(1));
        s.advance(0.05);
        assert!((s.current() - 0.75).abs() < 1e-5);
        s.release(1);
        assert_eq!(s.current(), 1.0);
        s.advance(0.02);
        assert_eq!(s.current(), 1.0);
        s.advance(10.0);
        assert_eq!(s.current(), 1.0);
    }

    /// 0x005D8E50 empties the holder list (0x005198D0 on +0x2DC, at 0x005D8E5B): every creature that held the scale,
    /// once or twice, has its calls dropped afterwards.
    #[test]
    fn a_reset_lets_go_of_every_hold() {
        let mut s = TimeScale::default();
        s.acquire(7);
        s.acquire(8);
        s.acquire(7);
        s.reset_time_scale();
        s.set_time_scale(0.5, 0.0, Some(7));
        s.set_time_scale(0.4, 0.0, Some(8));
        assert_eq!(s.current(), 1.0);
    }

    /// 0x005D8E72 `SetTimeScale(1.0, 0.0, -1)`: full speed at once, a ramp under way given up, later frames leave it.
    #[test]
    fn a_reset_restores_full_speed_at_once_cancelling_a_ramp() {
        let mut s = TimeScale::default();
        s.acquire(1);
        s.set_time_scale(0.5, 0.1, Some(1));
        s.advance(0.05);
        assert!((s.current() - 0.75).abs() < 1e-5);
        s.reset_time_scale();
        assert_eq!(s.current(), 1.0);
        s.advance(0.02);
        assert_eq!(s.current(), 1.0);
        s.advance(10.0);
        assert_eq!(s.current(), 1.0);
    }

    /// The reset names no creature (-1), so 0x005D81C0 never drops it: it goes through with holders, and with none.
    #[test]
    fn a_reset_always_goes_through() {
        let mut s = TimeScale::default();
        s.acquire(3);
        s.set_time_scale(0.3, 0.0, Some(3));
        s.reset_time_scale();
        assert_eq!(s.current(), 1.0);
        s.set_time_scale(0.6, 0.0, None);
        assert_eq!(s.current(), 0.6);
        s.reset_time_scale();
        assert_eq!(s.current(), 1.0);
    }

    /// After the reset a creature that takes hold again (`AcquireTimeScale` 0x00745DF0) sets the scale, and its release
    /// as the only holder restores 1.0 (0x005D8240).
    #[test]
    fn after_a_reset_a_new_hold_sets_the_scale_again() {
        let mut s = TimeScale::default();
        s.acquire(7);
        s.reset_time_scale();
        s.acquire(7);
        s.set_time_scale(0.5, 0.0, Some(7));
        assert_eq!(s.current(), 0.5);
        s.release(7);
        assert_eq!(s.current(), 1.0);
    }

    /// The reset emptied the list, so a release by a former holder finds nothing (0x008663A0) and resets nothing.
    #[test]
    fn a_release_after_a_reset_changes_nothing() {
        let mut s = TimeScale::default();
        s.acquire(7);
        s.reset_time_scale();
        s.set_time_scale(0.4, 0.0, None);
        s.release(7);
        assert_eq!(s.current(), 0.4);
    }

    /// 0x00745DF0 pushes the creature's id (0x00745DFB): from then its calls go through, and an earlier holder's still do.
    #[test]
    fn taking_hold_lets_the_creature_set_the_scale() {
        let mut s = TimeScale::default();
        s.acquire(4);
        s.set_time_scale(0.5, 0.0, Some(5));
        assert_eq!(s.current(), 1.0, "5 holds nothing yet");
        s.acquire(5);
        s.set_time_scale(0.5, 0.0, Some(5));
        assert_eq!(s.current(), 0.5);
        s.set_time_scale(0.4, 0.0, Some(4));
        assert_eq!(s.current(), 0.4, "4 still holds it");
    }

    /// 0x00745DF0 only pushes: the scale stays as it is, and a ramp under way runs on to its scale.
    #[test]
    fn taking_hold_leaves_the_scale_and_its_ramp() {
        let mut s = TimeScale::default();
        s.acquire(1);
        s.set_time_scale(0.5, 0.1, Some(1));
        s.advance(0.05);
        s.acquire(2);
        assert!((s.current() - 0.75).abs() < 1e-5);
        s.advance(10.0);
        assert!((s.current() - 0.5).abs() < 1e-6);
        s.acquire(3);
        assert!((s.current() - 0.5).abs() < 1e-6);
    }

    /// The ramp eases between the scales and ends on the asked one, never past it.
    #[test]
    fn the_ramp_eases_to_the_asked_scale() {
        let mut s = TimeScale::default();
        s.acquire(1);
        s.set_time_scale(0.5, 0.1, Some(1));
        assert_eq!(s.current(), 1.0);
        s.advance(0.05);
        assert!((s.current() - 0.75).abs() < 1e-5);
        s.advance(10.0);
        assert!((s.current() - 0.5).abs() < 1e-6);
        s.advance(1.0);
        assert!((s.current() - 0.5).abs() < 1e-6);
    }

    /// 0x005D81DC JZ 0x005D8235: a call from a creature that holds nothing returns before any write, so a ramp under way
    /// is neither restarted nor redirected and runs on to its own scale.
    #[test]
    fn a_dropped_call_leaves_a_running_ramp() {
        let mut s = TimeScale::default();
        s.acquire(1);
        s.set_time_scale(0.5, 0.1, Some(1));
        s.advance(0.05);
        s.set_time_scale(0.2, 0.0, Some(9));
        s.set_time_scale(0.2, 0.4, Some(9));
        assert!((s.current() - 0.75).abs() < 1e-5);
        s.advance(0.05);
        assert!((s.current() - 0.5).abs() < 1e-6);
    }

    /// 0x005D8206-0x005D820D jumps to 0x005D8228 for a ramp of 0 or less: the scale is the current value at once, and the
    /// frame's advance (duration not above 0, 0x005CC4DD) leaves it there.
    #[test]
    fn no_ramp_or_a_negative_one_sets_the_scale_at_once() {
        let mut s = TimeScale::default();
        s.set_time_scale(0.5, 0.0, None);
        assert_eq!(s.current(), 0.5);
        s.advance(1.0);
        assert_eq!(s.current(), 0.5);
        s.set_time_scale(0.25, -1.0, None);
        assert_eq!(s.current(), 0.25);
        s.advance(1.0);
        assert_eq!(s.current(), 0.25);
    }

    /// 0x005D820F-0x005D821E: with a ramp above 0 the current value stays as it was until the frame advances it, and then
    /// it eases from that value (from = +0x2C8 at 0x005D81DE) to the scale over the ramp.
    #[test]
    fn a_positive_ramp_leaves_the_scale_until_the_frame_moves_it() {
        let mut s = TimeScale::default();
        s.set_time_scale(0.5, 0.0, None);
        s.set_time_scale(1.5, 2.0, None);
        assert_eq!(s.current(), 0.5);
        s.advance(0.0);
        assert!((s.current() - 0.5).abs() < 1e-6);
        s.advance(1.0);
        assert!((s.current() - 1.0).abs() < 1e-5);
        s.advance(1.0);
        assert!((s.current() - 1.5).abs() < 1e-6);
    }

    /// A call mid-ramp restarts the fade (elapsed 0 at 0x005D8200) from where the scale stands now (0x005D81DE-0x005D81E4),
    /// not from the earlier ramp's start or end, over the new ramp.
    #[test]
    fn a_call_mid_ramp_eases_on_from_where_the_scale_stands() {
        let mut s = TimeScale::default();
        s.set_time_scale(0.5, 0.1, None);
        s.advance(0.05);
        assert!((s.current() - 0.75).abs() < 1e-5);
        s.set_time_scale(0.25, 0.2, None);
        assert!((s.current() - 0.75).abs() < 1e-5);
        s.advance(0.1);
        assert!((s.current() - 0.5).abs() < 1e-5);
        s.advance(0.1);
        assert!((s.current() - 0.25).abs() < 1e-6);
    }

    /// A text that isn't above zero changes nothing (0x00696D20).
    #[test]
    fn a_game_speed_event_needs_a_positive_number() {
        let mut s = TimeScale::default();
        s.acquire(3);
        s.animation_event("", 3);
        s.animation_event("-1", 3);
        s.animation_event("0", 3);
        s.advance(1.0);
        assert_eq!(s.current(), 1.0);
    }
}
