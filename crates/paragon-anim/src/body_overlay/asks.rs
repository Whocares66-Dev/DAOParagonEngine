//! A creature's stateful overlay asks and clip weight tween.

use crate::clip_set::WeightTween;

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
}

impl OverlayAsks {
    /// Asks both slots' weights if they are not the ones last asked for: slot 0 at [`BLEND`], slot 1 at -1.
    ///
    /// `combat` is the combat speed `SetCombatTrees` set (0x006A7F30): a change of it asks again at its own blend,
    /// both slots (slot 1's blend is its own, -1).
    ///
    /// `wield`: `ApplyWieldModelTrees` (0x006B78D0, for an item whose EquippableSlots has bit 0x10) asked slot 0 for
    /// the creature (`CreatureData::wield_overlay_ask`): asked again at [`BLEND`] though the weights are as they were.
    pub fn ask(&mut self, slot0: f32, slot1: f32, combat: bool, wield: bool) -> Step {
        let switched = combat != self.combat;
        self.combat = combat;
        if self.last == Some((slot0, slot1)) && !switched && !wield {
            return Step::None;
        }
        self.last = Some((slot0, slot1));
        let blend0 = if switched { COMBAT_TREES_BLEND } else { BLEND };
        let mut step = Step::None;
        let mut faded = false;
        for (slot, weight, blend) in [(0, slot0, blend0), (1, slot1, -1.0)] {
            match self.requests.set_request(slot, RequestKind::Raise, weight, blend, true) {
                Some(Applied::SetWeight { weight, blend }) => {
                    // A negative blend is the animation's own, which keeps to what slot 0's just began.
                    if blend >= 0.0 || !faded {
                        self.tween.set_weight(weight, blend);
                    }
                    faded = true;
                }
                // A clip of weight 0 changes nothing: it waits until there is some.
                Some(Applied::AddClip { weight, blend }) if weight > 0.0 && step == Step::None => {
                    step = Step::Make { weight, blend }
                }
                _ => {}
            }
        }
        step
    }

    /// The clip is played (or could not be): the exe stores the result (+0x18). A played clip rises from 0 to what
    /// both slots, filed by now, come to, at the blend of the ask that wanted it.
    pub fn clip_made(&mut self, made: bool, blend: f32) {
        self.requests.clip_added(made);
        if made {
            self.tween = WeightTween::at(0.0);
            self.tween.set_weight(self.requests.combined(), blend);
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
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `BuildModel` (0x006BDC70) asks slot 0 at the blend at 0x00B0F26C (0x006BE21D): a creature with weight asks for
    /// the overlay clip at [`BLEND`], and the same weights asked again change nothing.
    #[test]
    fn build_model_0x006bdc70_asks_slot0_at_its_blend() {
        let mut asks = OverlayAsks::default();
        match asks.ask(0.1, 0.2, false, false) {
            Step::Make { blend, .. } => assert_eq!(blend, BLEND),
            step => panic!("{step:?}"),
        }
        assert_eq!(asks.ask(0.1, 0.2, false, false), Step::None);
    }

    /// Slot 0's weight is filed as a mode-1 request: it raises the overlay to the larger of it and slot 1's, and goes
    /// out at the caller's blend (0x006A6F2D, 0x006A6F2F).
    #[test]
    fn slot0_is_a_raise_at_the_callers_blend() {
        let mut o = OverlayAsks::default();
        assert_eq!(
            o.ask(0.3, 0.1, false, false),
            Step::Make {
                weight: 0.3,
                blend: BLEND
            }
        );
        // Below slot 1's weight it raises nothing: the clip settles at slot 1's.
        let mut o = OverlayAsks::default();
        assert!(matches!(o.ask(0.1, 0.3, false, false), Step::Make { .. }));
        o.clip_made(true, BLEND);
        o.step(100.0);
        assert!((o.weight() - 0.3).abs() < 1e-6, "{}", o.weight());
        let mut o = OverlayAsks::default();
        assert_eq!(
            o.ask(0.2, 0.0, true, false),
            Step::Make {
                weight: 0.2,
                blend: COMBAT_TREES_BLEND
            }
        );
    }

    /// Slot 1 is a mode-1 request beside slot 0's: the overlay settles at the larger, not their sum or product
    /// (0x006A6FDE).
    #[test]
    fn slot1_is_a_raise_beside_slot0() {
        let mut o = OverlayAsks::default();
        assert!(matches!(o.ask(0.3, 0.1, false, false), Step::Make { .. }));
        o.clip_made(true, BLEND);
        o.step(100.0);
        assert!((o.weight() - 0.3).abs() < 1e-6, "{}", o.weight());
    }

    /// Slot 1's blend is always -1, whatever the caller's: a combat change asks it at -1, not at 3.0 (0x006A6FBC).
    #[test]
    fn slot1_is_asked_at_minus_one_whatever_the_caller() {
        let mut o = OverlayAsks::default();
        assert_eq!(
            o.ask(0.0, 0.1, false, false),
            Step::Make {
                weight: 0.1,
                blend: -1.0
            }
        );
        let mut o = OverlayAsks::default();
        assert_eq!(
            o.ask(0.0, 0.1, true, false),
            Step::Make {
                weight: 0.1,
                blend: -1.0
            }
        );
    }

    /// The clip is wanted at the first apply with a weight, then only its weight moves; a change asks again, an
    /// unchanged pair does not.
    #[test]
    fn the_clip_is_made_once_and_then_weighed() {
        let mut o = OverlayAsks::default();
        assert_eq!(o.ask(0.0, 0.0, false, false), Step::None, "a clip of weight 0 waits");
        assert_eq!(
            o.ask(0.2, 0.1, false, false),
            Step::Make {
                weight: 0.2,
                blend: BLEND
            }
        );
        o.clip_made(true, BLEND);
        assert_eq!(o.ask(0.2, 0.1, false, false), Step::None);
        // Taken off: the weight goes back to slot 1's alone, at the blend: `SetWeight`'s blend is a rate (`SetLinear`
        // 0x00815130), so the tenth from the clip's 0 takes two seconds at 0.05 a second, half of it in the first.
        assert_eq!(o.ask(0.0, 0.1, false, false), Step::None);
        for _ in 0..10 {
            o.step(0.1);
        }
        let w = o.weight();
        assert!((w - 0.05).abs() < 1e-5, "half way in a second: {w}");
        for _ in 0..11 {
            o.step(0.1);
        }
        let w = o.weight();
        assert!((w - 0.1).abs() < 1e-6, "there in two: {w}");
    }

    /// An equip's ask of slot 0 (0x006B79C0) goes out whatever the weights are: a clip that could not be made is tried
    /// again by it, where the same weights asked for by the frame's own check would not.
    #[test]
    fn a_wield_ask_is_made_though_the_weights_are_the_same() {
        let mut o = OverlayAsks::default();
        assert!(matches!(o.ask(0.2, 0.1, false, false), Step::Make { .. }));
        o.clip_made(false, BLEND);
        assert_eq!(
            o.ask(0.2, 0.1, false, false),
            Step::None,
            "the same weights ask nothing"
        );
        assert!(
            matches!(o.ask(0.2, 0.1, false, true), Step::Make { .. }),
            "an equip asks anyway"
        );
    }

    /// A clip that could not be made is asked for again at the next change.
    #[test]
    fn a_clip_that_failed_is_tried_again() {
        let mut o = OverlayAsks::default();
        assert!(matches!(o.ask(0.2, 0.0, false, false), Step::Make { .. }));
        o.clip_made(false, BLEND);
        assert!(matches!(o.ask(0.15, 0.0, false, false), Step::Make { .. }));
    }
}
