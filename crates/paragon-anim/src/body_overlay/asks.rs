//! A creature's stateful overlay asks and clip weight tween.

use crate::clip_set::{BLEND_IMMEDIATE, WeightTween};

use super::requests::{Applied, RequestKind, WeightRequests};
use super::slots::COMBAT_TREES_BLEND;

/// The blend `BuildModel` and `ApplyWieldModelTrees` ask slot 0 with (0x00B0F26C).
pub const BLEND: f32 = 0.05;

/// What an ask leaves the host to do with the overlay's clip.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// Nothing.
    None,
    /// The clip is wanted, at this weight over this blend: played, then [`OverlayAsks::clip_made`].
    Make { weight: f32, blend: f32 },
}

/// A creature's overlay as its asks leave it: its request list, the two slots' weights last asked for, and the
/// weight on its way.
#[derive(Default)]
pub struct OverlayAsks {
    requests: WeightRequests,
    /// The two slots' weights last asked for.
    last: Option<(f32, f32)>,
    /// The combat speed the weights were last worked out under.
    combat: bool,
    /// The overlay clip's weight, moving at the last ask's blend.
    tween: WeightTween,
    /// Slot 1's weight, filed once the clip slot 0's apply wanted is played (or could not be).
    slot1: Option<f32>,
}

impl OverlayAsks {
    /// Asks both slots' weights if they are not the ones last asked for: slot 0 at [`BLEND`], then slot 1 at -1
    /// (`SetBodyOverlayWeightSlot1` 0x006A6F60 passes -1 whatever its caller's blend), which `SetWeight` (0x00813740)
    /// takes as the weight at once, so slot 1 ends slot 0's fade.
    ///
    /// `combat` is the combat speed `SetCombatTrees` set (0x006A7F30): a change of it asks again at its own blend,
    /// both slots.
    ///
    /// `wield`: `ApplyWieldModelTrees` (0x006B78D0, for an item whose EquippableSlots has bit 0x10) asked slot 0 for
    /// the creature (`CreatureData::wield_overlay_ask`): asked again at [`BLEND`] though the weights are as they were,
    /// slot 0 alone.
    ///
    /// `Apply` (0x007F4A50) plays the clip before the next slot is filed: a [`Step::Make`] files slot 1 at
    /// [`clip_made`](Self::clip_made).
    pub fn ask(&mut self, slot0: f32, slot1: f32, combat: bool, wield: bool) -> Step {
        let switched = combat != self.combat;
        self.combat = combat;
        let changed = self.last != Some((slot0, slot1));
        if !changed && !switched && !wield {
            return Step::None;
        }
        self.last = Some((slot0, slot1));
        self.slot1 = (changed || switched).then_some(slot1);
        let blend = if switched { COMBAT_TREES_BLEND } else { BLEND };
        match self.requests.set_request(0, RequestKind::Raise, slot0, blend, true) {
            Some(Applied::AddClip { weight, blend }) => return Step::Make { weight, blend },
            Some(Applied::SetWeight { weight, blend }) => self.tween.set_weight(weight, blend),
            None => {}
        }
        self.ask_slot1();
        Step::None
    }

    /// The clip is played (or could not be): the exe stores the result (+0x18). A played clip goes from 0 to what
    /// slot 0's ask came to at its blend; then slot 1 is filed.
    pub fn clip_made(&mut self, made: bool, blend: f32) {
        self.requests.clip_added(made);
        if made {
            self.tween = WeightTween::at(WeightTween::START);
            self.tween.set_weight(self.requests.combined(), blend);
        }
        self.ask_slot1();
    }

    /// Slot 1 filed at -1: the weight both slots come to, at once. After a play that failed, its own play (`Apply`
    /// plays again) is not asked: it fails as slot 0's did.
    fn ask_slot1(&mut self) {
        if let Some(weight) = self.slot1.take()
            && let Some(Applied::SetWeight { weight, blend }) =
                self.requests
                    .set_request(1, RequestKind::Raise, weight, BLEND_IMMEDIATE, true)
        {
            self.tween.set_weight(weight, blend);
        }
    }

    /// The overlay's weight moved on by a frame of `dt` seconds of the animation's clock
    /// (`ModelAnimationTree::UpdateWeights` 0x00814340).
    pub fn step(&mut self, dt: f32) -> f32 {
        self.tween.update(dt)
    }

    /// The overlay's weight now.
    pub fn weight(&self) -> f32 {
        self.tween.weight()
    }

    /// Reset all overlay state when a creature's figure is rebuilt.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// BuildModel (0x006BDC70) asks slot 0 at 0.05 and SetCombatTrees (0x006A7F30) at 3.
    /// Both slots raise the weight (0x006A6D90, 0x006A6F60), so the larger wins (0x007F4A50).
    #[test]
    fn first_ask_uses_slot_zero_blend_and_settles_at_the_larger_weight() {
        for (slot0, slot1, combat, blend, settled) in [
            (0.1, 0.2, false, 0.05, 0.2),
            (0.3, 0.1, false, 0.05, 0.3),
            (0.1, 0.3, false, 0.05, 0.3),
            (0.2, 0.0, true, 3.0, 0.2),
            (0.2, 0.1, false, 0.05, 0.2),
        ] {
            let mut asks = OverlayAsks::default();
            assert_eq!(
                asks.ask(slot0, slot1, combat, false),
                Step::Make { weight: slot0, blend }
            );
            assert_eq!(asks.ask(slot0, slot1, combat, false), Step::None);
            asks.clip_made(true, blend);
            assert_eq!(asks.ask(slot0, slot1, combat, false), Step::None);
            assert!((asks.step(100.0) - settled).abs() < 1e-6, "{slot0}, {slot1}");
        }
    }

    /// Apply (0x007F4A50) calls PlayAnimationById before slot 1 is filed, even if slot 0
    /// contributes nothing. Slot 1's -1 blend only applies to the subsequent weight change.
    #[test]
    fn zero_weight_still_starts_the_clip_on_the_first_request() {
        for (slot1, combat, blend) in [(0.0, false, 0.05), (0.1, false, 0.05), (0.1, true, 3.0)] {
            let mut asks = OverlayAsks::default();
            assert_eq!(asks.ask(0.0, slot1, combat, false), Step::Make { weight: 0.0, blend });
        }
    }

    /// SetCombatTrees (0x006A7F30) files both slots. Slot 1 always sends -1 (0x006A6F60),
    /// which SetWeight (0x00813740) applies immediately, replacing slot 0's ramp.
    #[test]
    fn slot_one_applies_the_combined_weight_immediately() {
        let mut asks = OverlayAsks::default();
        assert!(matches!(asks.ask(0.2, 0.1, false, false), Step::Make { .. }));
        asks.clip_made(true, 0.05);
        asks.step(100.0);
        assert_eq!(asks.ask(0.0, 0.0, true, false), Step::None);
        assert_eq!(asks.weight(), 0.0);
        assert_eq!(asks.ask(0.0, 0.1, false, false), Step::None);
        assert_eq!(asks.weight(), 0.1);
    }

    /// ApplyWieldModelTrees (0x006B78D0) asks slot 0 alone: a clip its ask plays rises at slot 0's 0.05 a second
    /// (`SetLinear` 0x00815130), with no slot 1 at -1 (0x006A6F60) after it to set the weight at once.
    #[test]
    fn a_clip_a_wield_plays_rises_at_slot_zeros_blend() {
        let mut asks = OverlayAsks::default();
        assert!(matches!(asks.ask(0.2, 0.1, false, false), Step::Make { .. }));
        asks.clip_made(false, BLEND);
        assert_eq!(
            asks.ask(0.2, 0.1, false, true),
            Step::Make {
                weight: 0.2,
                blend: BLEND
            }
        );
        asks.clip_made(true, BLEND);
        assert!((asks.step(1.0) - 0.05).abs() < 1e-6, "{}", asks.weight());
    }

    /// Apply (0x007F4A50) retries a failed play. The host asks on a change, or on wield
    /// (0x006B78D0) even when the weights are unchanged.
    #[test]
    fn a_failed_clip_is_retried_on_change_or_wield() {
        for (first, next, slot1, wield) in [(0.2, 0.2, 0.1, true), (0.2, 0.15, 0.0, false)] {
            let mut asks = OverlayAsks::default();
            assert!(matches!(asks.ask(first, slot1, false, false), Step::Make { .. }));
            asks.clip_made(false, 0.05);
            assert_eq!(asks.ask(first, slot1, false, false), Step::None);
            assert_eq!(
                asks.ask(next, slot1, false, wield),
                Step::Make {
                    weight: next,
                    blend: 0.05
                }
            );
        }
    }
}
