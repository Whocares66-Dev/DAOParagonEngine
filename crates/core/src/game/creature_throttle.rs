//! `CCCreature::ThrottleUpdate` (0x006A5200): the gate on a creature's per-frame update, slot 0x160 (`CCCreature::RefreshIsInParty`
//! 0x006BD4D0), which runs the movement controller (`UpdateMovement`, slot 0x110), the movement sounds, the body tilt, the look-at,
//! the corpse decay, the melee rings' centres, the quickbar and the selection ring (DAOLib dev/TURN_BASED.md, "Its other reader,
//! 0x006A5200", read 2026-11-06 by lib-agent-3).
//!
//! The rule, as the exe has it (the creature's `+0xD00` is [`UpdateThrottle`]'s accumulator, the dt a pointer in and out):
//! 1. the byte +0xCFC is made again (`flagged`'s inputs, `UpdateByte0xCFC` 0x006A42E0);
//! 2. an accumulator below zero (the wake-up value, [`UpdateThrottle::wake`]) is replaced by this frame's dt, and the update runs
//!    with it; otherwise dt is added to it;
//! 3. a creature with +0xCFC set, or in the party, or with the global byte 0x00C021C0 clear, runs;
//! 4. any other runs only when the accumulator has reached its gap by the model holder's level of detail
//!    (`CCObject::GetModelLodLevel` 0x00695DE0): level 0, 0.1 s; level 2, 0.2 s; any other (3, or -1 with no holder), 0.5 s
//!    (0x00B0F290, 0x00B0F294, 0x00B0F28C);
//! 5. a passing update is given the whole accumulated time and the accumulator goes to 0; a throttled frame returns, and the
//!    caller runs only `DispatchAnimationEvents(0)`.
//!
//! The global byte is 1 in the file's data and nothing in the image writes it ([`THROTTLE_UPDATES`]), so in the shipped game the
//! throttle is always on.

/// `CCCreature::ThrottleUpdate::s_throttleUpdates` (0x00C021C0): 1 in `.data`, its one reference the read at 0x006A5261.
pub const THROTTLE_UPDATES: bool = true;

/// The accumulator's wake-up value: `SetVisible(true)`, `SetShownInRoom(true)` and `SetStealthEnabled` store -1.0, so the next
/// frame's update runs at once with its own dt.
const WAKE: f32 = -1.0;

/// The apr_base row of the Wisp (`Cn_WISPa`), whose creature has +0xCFC set whatever its model shows.
pub const WISP_ROW: i32 = 14;

/// The gap a creature of the model's level of detail waits between updates (0x006A5200: 0x00B0F290, 0x00B0F294, 0x00B0F28C).
pub fn gap_secs(lod: i32) -> f32 {
    match lod {
        0 => 0.1,
        2 => 0.2,
        _ => 0.5,
    }
}

/// Part of `CCCreature::UpdateByte0xCFC`: `CCCreature::UpdateByte0xCFC` (0x006A42E0): a creature without a model object keeps it clear and nothing else is asked;
/// otherwise it is set when the model object's flag 0x20 (the culler's "visible this frame", DAOLib f0b732a) is (`flag_0x20`), the appearance is the Wisp's, or the selection ring's
/// effect has that flag (`ring_flag`).
pub fn byte_0xcfc_set(has_model: bool, flag_0x20: bool, apr_base: i32, ring_flag: bool) -> bool {
    has_model && (flag_0x20 || apr_base == WISP_ROW || ring_flag)
}

/// A creature's `+0xD00`: the time since its last passing update.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UpdateThrottle {
    accumulated: f32,
}

/// What the rules last stored in a creature's accumulator (+0xD00) outside its gate, a component of the creature's entity:
/// the wake-up value (-1.0) that `CCCreature::SetVisible` (0x006AA890) stores on a show (`FLD` 0x006AA8B4) and
/// `CCCreature::SetShownInRoom` (0x006A0EA0) on a turn on (0x006A0EC0), or the 0.0 `SetVisible` stores on a hide (`FLDZ`
/// 0x006AA8AA). Each store is written whatever the component held ([`store`]), so it is marked changed even where it repeats
/// the last: it puts back what the accumulator has gathered since. The accumulator is the host's, which runs the gate: it
/// takes in the store of each creature whose component changed since its last pass ([`UpdateThrottle::take_store`]), before
/// that pass's gate, so the later of two stores between passes is the one the accumulator holds, as the exe's one field does.
#[derive(bevy_ecs::component::Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThrottleStore {
    /// The wake-up value stored; else a hide's 0.0.
    pub wake: bool,
}

/// A store into the accumulator of the creature of id `creature` ([`ThrottleStore`]): the wake-up value where `wake`, else
/// 0.0. Nothing for an id with no object.
pub fn store(world: &mut crate::world::World, creature: u32, wake: bool) {
    world.insert_part(creature, ThrottleStore { wake });
}

impl Default for UpdateThrottle {
    /// The constructor's 0.
    fn default() -> Self {
        Self { accumulated: 0.0 }
    }
}

impl UpdateThrottle {
    /// `SetVisible(true)`, `SetShownInRoom(true)` or `SetStealthEnabled`: the next frame runs at once with its own dt.
    pub fn wake(&mut self) {
        self.accumulated = WAKE;
    }

    /// `CCCreature::SetVisible` (0x006AA890) on a change of the visible byte: the accumulator is stored as the wake-up value on a
    /// show (`FLD` 0x006AA8B4) and as 0.0 on a hide (`FLDZ` 0x006AA8AA, the time gathered so far dropped), at 0x006AA8BC.
    pub fn set_visible(&mut self, shown: bool) {
        self.accumulated = if shown { WAKE } else { 0.0 };
    }

    /// The rules' last store into the accumulator taken in ([`ThrottleStore`]): the wake-up value, or a hide's 0.0.
    pub fn take_store(&mut self, store: ThrottleStore) {
        self.set_visible(store.wake);
    }

    /// One frame of `ThrottleUpdate` for a frame of `dt` seconds: the time the update runs with, or `None` when it is throttled.
    /// `flagged` is +0xCFC, `in_party` the creature's party byte (+0x504), `lod` `GetModelLodLevel`'s answer.
    pub fn gate(&mut self, dt: f32, flagged: bool, in_party: bool, lod: i32) -> Option<f32> {
        // 0x006A5200 tests the accumulator as not (0 < a) and not (a == 0): below zero, or not a number.
        if self.accumulated < 0.0 || self.accumulated.is_nan() {
            self.accumulated = dt;
        } else {
            self.accumulated += dt;
            if !flagged && !in_party && THROTTLE_UPDATES && gap_secs(lod) > self.accumulated {
                return None;
            }
        }
        Some(std::mem::take(&mut self.accumulated))
    }

    /// The time a creature's slot 0x160 runs with this frame, the gate round [`UpdateThrottle::gate`]: a held world updates
    /// nothing (its systems return) and the clock stands, so nothing accumulates and `dt` is given whole; a creature off
    /// `ClientAIMaster`'s list (`listed`) has no slot 0x160, so no throttle either, `None`; coming back on the list
    /// (`SetVisible(true)` stores the throttle's wake-up value, 0x006A5200) the first update runs at once; any other frame is
    /// `gate`'s answer.
    pub fn frame_dt(
        &mut self,
        dt: f32,
        held: bool,
        listed: bool,
        was_listed: bool,
        flagged: bool,
        in_party: bool,
        lod: i32,
    ) -> Option<f32> {
        if listed && !was_listed {
            self.wake();
        }
        if held {
            Some(dt)
        } else if !listed {
            None
        } else {
            self.gate(dt, flagged, in_party, lod)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(t: &mut UpdateThrottle, frames: usize, dt: f32, lod: i32) -> Vec<(usize, f32)> {
        (0..frames)
            .filter_map(|i| t.gate(dt, false, false, lod).map(|d| (i, d)))
            .collect()
    }

    #[test]
    fn the_gaps_follow_the_level_of_detail() {
        assert_eq!(gap_secs(0), 0.1);
        assert_eq!(gap_secs(2), 0.2);
        assert_eq!(gap_secs(3), 0.5);
        assert_eq!(gap_secs(-1), 0.5);
        // Level 1 is never stored, and is any other level.
        assert_eq!(gap_secs(1), 0.5);
    }

    #[test]
    fn a_flagged_or_party_creature_runs_every_frame_with_its_own_dt() {
        let mut t = UpdateThrottle::default();
        for _ in 0..5 {
            assert_eq!(t.gate(0.016, true, false, 3), Some(0.016));
            assert_eq!(t.gate(0.016, false, true, 3), Some(0.016));
        }
    }

    #[test]
    fn another_creature_runs_when_its_gap_is_reached_and_is_given_all_the_time() {
        let mut t = UpdateThrottle::default();
        // 0.5 s at 0.1 s a frame: the fifth frame reaches 0.5 (not less than the gap) and takes all of it.
        let ran = run(&mut t, 10, 0.1, 3);
        assert_eq!(ran.len(), 2);
        assert_eq!(ran[0].0, 4);
        assert!((ran[0].1 - 0.5).abs() < 1e-5);
        assert_eq!(ran[1].0, 9);
        // The total handed out is the total elapsed: none is lost.
        assert!((ran.iter().map(|r| r.1).sum::<f32>() - 1.0).abs() < 1e-4);
    }

    #[test]
    fn a_nearer_creature_runs_oftener() {
        let (mut a, mut b) = (UpdateThrottle::default(), UpdateThrottle::default());
        let near = run(&mut a, 60, 1.0 / 60.0, 0).len();
        let mid = run(&mut b, 60, 1.0 / 60.0, 2).len();
        assert!(near > mid && mid > 1, "{near} {mid}");
    }

    #[test]
    fn waking_runs_the_next_frame_at_once_with_its_own_dt() {
        let mut t = UpdateThrottle::default();
        assert_eq!(t.gate(0.016, false, false, 3), None);
        t.wake();
        assert_eq!(t.gate(0.02, false, false, 3), Some(0.02));
        // Then throttled again from zero.
        assert_eq!(t.gate(0.016, false, false, 3), None);
    }

    /// `CCCreature::SetVisible` (0x006AA890) stores the accumulator at 0x006AA8BC: the wake-up value on a show (`FLD` 0x006AA8B4),
    /// so the next frame runs at once with its own dt; 0.0 on a hide (`FLDZ` 0x006AA8AA), the time gathered so far dropped.
    #[test]
    fn set_visible_0x006aa890_wakes_on_a_show_and_drops_the_time_on_a_hide() {
        let mut t = UpdateThrottle::default();
        t.set_visible(true);
        assert_eq!(t, UpdateThrottle { accumulated: WAKE });
        assert_eq!(t.gate(0.02, false, false, 3), Some(0.02));
        assert_eq!(
            t.gate(0.3, false, false, 3),
            None,
            "0.3 s gathered, under the 0.5 s gap"
        );
        t.set_visible(false);
        assert_eq!(t, UpdateThrottle { accumulated: 0.0 });
        assert_eq!(t.gate(0.3, false, false, 3), None, "from zero again: 0.3 s, not 0.6 s");
        assert_eq!(t.gate(0.2, false, false, 3), Some(0.5));
    }

    #[test]
    fn a_held_world_gives_the_frame_whole_and_an_unlisted_creature_nothing() {
        let mut t = UpdateThrottle::default();
        assert_eq!(t.frame_dt(0.016, true, true, true, false, false, 3), Some(0.016));
        assert_eq!(t.frame_dt(0.016, false, false, false, false, false, 3), None);
        // Held, nothing accumulates: the first frame after is throttled from zero.
        assert_eq!(t.frame_dt(0.016, false, true, true, false, false, 3), None);
    }

    #[test]
    fn coming_back_on_the_list_runs_the_first_frame_at_once() {
        let mut t = UpdateThrottle::default();
        assert_eq!(t.frame_dt(0.016, false, true, true, false, false, 3), None);
        assert_eq!(t.frame_dt(0.02, false, true, false, false, false, 3), Some(0.02));
    }

    #[test]
    fn the_flag_needs_a_model_and_then_any_of_three() {
        assert!(!byte_0xcfc_set(false, true, WISP_ROW, true));
        assert!(byte_0xcfc_set(true, true, 0, false));
        assert!(byte_0xcfc_set(true, false, WISP_ROW, false));
        assert!(byte_0xcfc_set(true, false, 0, true));
        assert!(!byte_0xcfc_set(true, false, 0, false));
    }
}
