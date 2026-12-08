//! The animation's overlay weight request list (`AnimWeightRequests` at `AnimBase+0x208`).

/// Inline slot count covering the creature's own slots (0, 1) and cutscene actor slots without heap allocation.
const INLINE_SLOTS: usize = 4;

/// What a slot's request does to the overlay's weight. The exe files a kind as a number (1 and 2); the creature's
/// slots ask 1, a cutscene's actor 2, and `Apply` counts no other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestKind {
    /// 1: raises it; the largest raise is the weight.
    Raise,
    /// 2: scales it; every scale, floored at 0, multiplies the weight.
    Scale,
}

/// What `Apply` asks of the animation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Applied {
    /// First time: play the overlay clip (vtable slot 23: weight 1.0 is its scale, the weight and the blend) and
    /// report whether it was played through [`WeightRequests::clip_added`].
    AddClip { weight: f32, blend: f32 },
    /// Afterwards: `AnimBase::SetWeightById`.
    SetWeight { weight: f32, blend: f32 },
}

/// The request list: a slot's request, none for a slot never asked.
#[derive(Clone, Debug, Default)]
pub struct WeightRequests {
    inline: [Option<(f32, RequestKind)>; INLINE_SLOTS],
    overflow: Vec<Option<(f32, RequestKind)>>,
    /// +0x18: the clip has been played.
    added: bool,
}

impl WeightRequests {
    /// The weight the requests give together: the largest raise (0 if none) times each scale (floored at 0), clamped
    /// to 0..=1 (`Apply` 0x007F4A50). A NaN weight counts as 0 either way, and so does a product that is NaN (an
    /// infinite weight times 0) or not above 0: the clamp's 0 is always +0.
    pub fn combined(&self) -> f32 {
        let mut largest = 0.0f32;
        let mut scale = 1.0f32;
        for &(weight, kind) in self.inline.iter().chain(&self.overflow).flatten() {
            match kind {
                RequestKind::Raise if largest < weight => largest = weight,
                RequestKind::Raise => {}
                RequestKind::Scale => scale *= if 0.0 < weight { weight } else { 0.0 },
            }
        }
        let product = scale * largest;
        if 0.0 < product { product.min(1.0) } else { 0.0 }
    }

    /// `AnimWeightRequests::SetRequest` (0x007F4D10): `weight` of `kind` filed under `slot` (the list grows to hold
    /// it) and applied with the blend `blend` (a rate in units a second, `SetLinear` 0x00815130; negative: the
    /// animation's own). `attached` is whether there is an animation to apply to at all (`Apply` returns at once
    /// without).
    pub fn set_request(
        &mut self,
        slot: usize,
        kind: RequestKind,
        weight: f32,
        blend: f32,
        attached: bool,
    ) -> Option<Applied> {
        if slot < INLINE_SLOTS {
            self.inline[slot] = Some((weight, kind));
        } else {
            let overflow_slot = slot - INLINE_SLOTS;
            if self.overflow.len() <= overflow_slot {
                self.overflow.resize(overflow_slot + 1, None);
            }
            self.overflow[overflow_slot] = Some((weight, kind));
        }
        if !attached {
            return None;
        }
        let weight = self.combined();
        Some(if self.added {
            Applied::SetWeight { weight, blend }
        } else {
            Applied::AddClip { weight, blend }
        })
    }

    /// Whether the clip was played (`Apply` stores it at +0x18): until it is, each apply plays it again.
    pub fn clip_added(&mut self, added: bool) {
        self.added = added;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn requests(slots: &[(RequestKind, f32)]) -> WeightRequests {
        let mut r = WeightRequests::default();
        for (i, &(kind, weight)) in slots.iter().enumerate() {
            r.set_request(i, kind, weight, 0.0, false);
        }
        r
    }

    /// Without an animation object Apply does nothing: no clip added, no weight set (0x007F4A56).
    #[test]
    fn without_an_animation_object_nothing_is_applied() {
        let mut r = WeightRequests::default();
        assert_eq!(r.set_request(0, RequestKind::Raise, 0.4, 0.3, false), None);
        r.clip_added(true);
        assert_eq!(r.set_request(0, RequestKind::Raise, 0.4, 0.3, false), None);
    }

    /// No request, or no mode-1 request, gives the weight 0 (0x007F4A5F).
    #[test]
    fn no_raise_gives_weight_zero() {
        assert_eq!(WeightRequests::default().combined().to_bits(), 0.0f32.to_bits());
        assert_eq!(
            requests(&[(RequestKind::Scale, 0.5)]).combined().to_bits(),
            0.0f32.to_bits()
        );
    }

    /// The largest mode-1 weight wins; a negative or NaN one never does (0x007F4AD0).
    #[test]
    fn the_largest_raise_wins() {
        assert_eq!(
            requests(&[
                (RequestKind::Raise, 0.4),
                (RequestKind::Raise, 0.8),
                (RequestKind::Raise, 0.6)
            ])
            .combined(),
            0.8
        );
        assert_eq!(
            requests(&[(RequestKind::Raise, 0.3), (RequestKind::Raise, f32::NAN)]).combined(),
            0.3
        );
        assert_eq!(
            requests(&[(RequestKind::Raise, -0.5)]).combined().to_bits(),
            0.0f32.to_bits()
        );
    }

    /// Each mode-2 weight scales the result, one not above 0 (NaN too) scaling it to 0 (0x007F4B57).
    #[test]
    fn each_scaler_multiplies_floored_at_zero() {
        assert_eq!(
            requests(&[
                (RequestKind::Raise, 0.8),
                (RequestKind::Scale, 0.5),
                (RequestKind::Scale, 0.5)
            ])
            .combined(),
            0.2
        );
        assert_eq!(
            requests(&[(RequestKind::Raise, 0.8), (RequestKind::Scale, -3.0)])
                .combined()
                .to_bits(),
            0.0f32.to_bits()
        );
        assert_eq!(
            requests(&[(RequestKind::Raise, 0.8), (RequestKind::Scale, -0.0)])
                .combined()
                .to_bits(),
            0.0f32.to_bits()
        );
        assert_eq!(
            requests(&[(RequestKind::Raise, 0.8), (RequestKind::Scale, f32::NAN)])
                .combined()
                .to_bits(),
            0.0f32.to_bits()
        );
    }

    /// The product is clamped to 0..=1, anything not above 0 (NaN included) giving +0 (0x007F4B9D).
    #[test]
    fn the_product_is_clamped_to_unit() {
        assert_eq!(
            requests(&[(RequestKind::Raise, 0.8), (RequestKind::Scale, 9.0)]).combined(),
            1.0
        );
        assert_eq!(requests(&[(RequestKind::Raise, 1.0)]).combined(), 1.0);
        assert_eq!(requests(&[(RequestKind::Raise, 0.25)]).combined(), 0.25);
        let nan = requests(&[(RequestKind::Raise, f32::INFINITY), (RequestKind::Scale, 0.0)]).combined();
        assert_eq!(nan.to_bits(), 0.0f32.to_bits());
    }

    /// Until the clip is added, each apply asks to add it with the weight and blend; a failed add is tried again
    /// (0x007F4C03).
    #[test]
    fn a_clip_not_added_is_tried_again() {
        let mut r = WeightRequests::default();
        assert_eq!(
            r.set_request(0, RequestKind::Raise, 0.4, 0.3, true),
            Some(Applied::AddClip {
                weight: 0.4,
                blend: 0.3
            })
        );
        r.clip_added(false);
        assert_eq!(
            r.set_request(1, RequestKind::Raise, 0.6, 0.05, true),
            Some(Applied::AddClip {
                weight: 0.6,
                blend: 0.05
            })
        );
    }

    /// A slot past the end grows the list; the slots it passes over are empty and count for nothing (0x007F4D2F).
    #[test]
    fn a_far_slot_grows_the_list_with_empty_requests() {
        let mut r = WeightRequests::default();
        r.set_request(3, RequestKind::Raise, 0.6, 0.0, false);
        assert_eq!(r.combined(), 0.6);
        r.set_request(1, RequestKind::Scale, 0.5, 0.0, false);
        assert_eq!(r.combined(), 0.3);
        r.set_request(6, RequestKind::Raise, 0.8, 0.0, false);
        assert_eq!(r.combined(), 0.4);
        r.set_request(5, RequestKind::Scale, 0.5, 0.0, false);
        assert_eq!(r.combined(), 0.2);
    }

    /// The slot's request is replaced outright, and the other slots keep theirs (0x007F4D5B, 0x007F4D85).
    #[test]
    fn a_request_replaces_its_slot_only() {
        let mut r = WeightRequests::default();
        r.set_request(0, RequestKind::Raise, 0.8, 0.0, false);
        r.set_request(1, RequestKind::Raise, 0.5, 0.0, false);
        assert_eq!(r.combined(), 0.8);
        r.set_request(0, RequestKind::Raise, 0.2, 0.0, false);
        assert_eq!(r.combined(), 0.5);
    }

    /// The apply that follows counts the new request and carries the caller's blend unchanged (0x007F4D8D).
    #[test]
    fn the_apply_counts_the_new_request_with_the_callers_blend() {
        let mut r = WeightRequests::default();
        assert_eq!(
            r.set_request(0, RequestKind::Raise, 0.7, -1.0, true),
            Some(Applied::AddClip {
                weight: 0.7,
                blend: -1.0
            })
        );
        r.clip_added(true);
        assert_eq!(
            r.set_request(1, RequestKind::Scale, 0.5, 3.0, true),
            Some(Applied::SetWeight {
                weight: 0.35,
                blend: 3.0
            })
        );
    }

    /// Without a request target the request is still filed, nothing applied; a later apply counts it (Apply
    /// 0x007F4A56).
    #[test]
    fn a_request_without_a_target_is_kept_for_later() {
        let mut r = WeightRequests::default();
        assert_eq!(r.set_request(0, RequestKind::Raise, 0.9, 0.0, false), None);
        assert_eq!(
            r.set_request(1, RequestKind::Scale, 0.5, 0.0, true),
            Some(Applied::AddClip {
                weight: 0.45,
                blend: 0.0
            })
        );
    }

    /// Once added, every apply only moves the clip's weight, with the blend given, and the clip stays added
    /// (0x007F4BE8).
    #[test]
    fn an_added_clip_only_has_its_weight_set() {
        let mut r = WeightRequests::default();
        r.set_request(0, RequestKind::Raise, 0.8, 0.3, true);
        r.clip_added(true);
        assert_eq!(
            r.set_request(1, RequestKind::Scale, 0.5, -1.0, true),
            Some(Applied::SetWeight {
                weight: 0.4,
                blend: -1.0
            })
        );
        assert_eq!(
            r.set_request(1, RequestKind::Scale, 0.0, 3.0, true),
            Some(Applied::SetWeight {
                weight: 0.0,
                blend: 3.0
            })
        );
    }
}
