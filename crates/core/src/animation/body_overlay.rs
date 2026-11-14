//! The body overlay's weights (animation row 99's blend; `AnimWeightRequests`, the animation object's request list at
//! +0x208): slots of (mode, weight) combined into the one weight of the overlay clip, and the creature's rules that set slots
//! 0 and 1 (the bust and the like, by race, gender and the chest armour). The animation object is the app's: it applies
//! [`Applied`]. Nothing in the app plays the overlay clip yet, so these have no caller there (reading: the GOG exe).

/// A request's mode: 1 raises the overlay's weight (the largest of those wins), 2 scales it (the product of those, each
/// floored at 0). Any other mode is stored and never counted (`Apply` 0x007F4A50).
pub const MODE_MAX: i32 = 1;
pub const MODE_SCALE: i32 = 2;

/// What `Apply` asks of the animation object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Applied {
    /// First time: add the overlay clip (vtable slot 23: weight 1.0 is its scale, the weight and the blend) and
    /// report whether it was added through [`WeightRequests::clip_added`].
    AddClip { weight: f32, blend: f32 },
    /// Afterwards: `AnimBase::SetWeightById`.
    SetWeight { weight: f32, blend: f32 },
}

/// The request list: a slot's request is `(weight, mode)`, a slot never set is `(0, 0)`.
#[derive(Clone, Debug, Default)]
pub struct WeightRequests {
    slots: Vec<(f32, i32)>,
    /// +0x18: the clip has been added.
    added: bool,
}

impl WeightRequests {
    /// The weight the requests give together: the largest mode-1 weight (0 if none) times each mode-2 weight (floored at 0),
    /// clamped to 0..=1 (`Apply` 0x007F4A50). A NaN weight counts as 0 either way, and so does a product that is NaN (an
    /// infinite weight times 0) or not above 0: the clamp's 0 is always +0.
    pub fn combined(&self) -> f32 {
        let mut largest = 0.0f32;
        let mut scale = 1.0f32;
        for &(weight, mode) in &self.slots {
            match mode {
                MODE_MAX if largest < weight => largest = weight,
                MODE_SCALE => scale *= if 0.0 < weight { weight } else { 0.0 },
                _ => {}
            }
        }
        let product = scale * largest;
        if 0.0 < product { product.min(1.0) } else { 0.0 }
    }

    /// `AnimWeightRequests::SetRequest` (0x007F4D10): file `weight` and `mode` under `slot` (the list grows to hold it) and
    /// apply, with the blend `blend` (a rate in units a second, `SetLinear` 0x00815130; negative: the animation's own).
    /// `attached` is whether the animation object has a request target at all (`Apply` returns at once without).
    pub fn set_request(&mut self, slot: usize, mode: i32, weight: f32, blend: f32, attached: bool) -> Option<Applied> {
        if self.slots.len() <= slot {
            self.slots.resize(slot + 1, (0.0, 0));
        }
        self.slots[slot] = (weight, mode);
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

    /// The result of the clip's adding (`Apply` stores it at +0x18): until it is true each apply adds the clip again.
    pub fn clip_added(&mut self, added: bool) {
        self.added = added;
    }
}

/// The blend `SetCombatTrees` (0x006A7F30) asks both slots again with (`SetBodyOverlayWeightSlot0(3.0)` 0x006A6D90 and
/// `...Slot1(3.0)` 0x006A6F60, the float 0x00AE7130): the overlay's weight fades at it, units a second, as the combat trees go on or off,
/// the combat flag (`CCCreature` +0xB29) being what gives both slots 0 while set.
pub const COMBAT_TREES_BLEND: f32 = 3.0;

/// What `CCCreature::SetBodyOverlayWeightSlot0` (0x006A6D90) reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct Slot0 {
    /// The appearance's race is human (+0x58 == 3) and its gender female (2).
    pub human_female: bool,
    /// The creature's +0xB29 (what it is was not read; a set byte zeroes the weight).
    pub flag_b29: bool,
    /// The chest slot's (inventory slot 4) item's +0x464 (its armour class), where it holds one.
    pub chest: Option<ChestItem>,
    /// `CRules::GetGlobalFloat(0x13, 0x3fc13de1, 0.1)`.
    pub global_13: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct ChestItem {
    pub armour_class: u16,
    /// `CRules::GetString(6, class, 0x543cc507)` is not empty.
    pub row_named: bool,
}

/// Slot 0's weight (`SetBodyOverlayWeightSlot0` 0x006A6D90), set as mode 1 with the caller's blend: a human female with chest
/// armour gets 0.1 (class below 9, or above 12), 0.15 (9 to 11) or 0.2 (12); any other creature with chest armour whose class
/// names a row gets the global; all else 0. A creature with +0xB29 set gets 0 throughout.
pub fn slot0_weight(s: &Slot0) -> f32 {
    if s.human_female {
        match s.chest {
            Some(c) if !s.flag_b29 => match c.armour_class {
                9..=11 => 0.15,
                12 => 0.2,
                _ => 0.1,
            },
            _ => 0.0,
        }
    } else {
        match s.chest {
            Some(c) if c.row_named && !s.flag_b29 => s.global_13,
            _ => 0.0,
        }
    }
}

/// Slot 1's weight (`SetBodyOverlayWeightSlot1` 0x006A6F60, blend -1): a human with +0xB29 clear gets the global
/// `GetGlobalFloat(0x14, .., 0.2)` if male (gender 1) and 0.1 otherwise; all else 0.
pub fn slot1_weight(human: bool, male: bool, flag_b29: bool, global_14: f32) -> f32 {
    match (human && !flag_b29, male) {
        (true, true) => global_14,
        (true, false) => 0.1,
        _ => 0.0,
    }
}

/// apr_base's human row.
pub const HUMAN: i32 = 3;

/// The two slots' weights for a creature, as `SetBodyOverlayWeightSlot0` and `...Slot1` give them.
pub fn weights(
    appearance: i32,
    gender: i32,
    chest: Option<ChestItem>,
    flag_b29: bool,
    global_13: f32,
    global_14: f32,
) -> (f32, f32) {
    let human = appearance == HUMAN;
    let slot0 = slot0_weight(&Slot0 {
        human_female: human && gender == 2,
        flag_b29,
        chest,
        global_13,
    });
    (slot0, slot1_weight(human, gender == 1, flag_b29, global_14))
}

/// The blend `BuildModel` and `ApplyWieldModelTrees` ask slot 0 with (0x00B0F26C).
pub const BLEND: f32 = 0.05;

/// What an apply asks of the overlay's clip: its first weight and blend, to be made if there is none.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// Nothing to do.
    None,
    /// The clip is wanted, at this weight over this blend: made, then [`OverlayAsks::clip_made`].
    Make { weight: f32, blend: f32 },
}

/// A creature's overlay as its asks leave it: its request list, the two slots' weights last asked for, and the weight on its
/// way.
#[derive(Default)]
pub struct OverlayAsks {
    requests: WeightRequests,
    /// The two slots' weights last asked for.
    last: Option<(f32, f32)>,
    /// The combat flag (`CCCreature` +0xB29) the weights were last worked out under.
    combat: bool,
    pub tween: super::clip_set::WeightTween,
}

impl OverlayAsks {
    /// Asks for both slots' weights if they are not the ones last asked for: slot 0 at [`BLEND`], slot 1 at -1.
    ///
    /// `combat` is the combat flag `SetCombatTrees` set (0x006A7F30): a change of it asks again at its own blend, both slots
    /// (slot 1's blend is its own, -1).
    ///
    /// `wield`: `ApplyWieldModelTrees` (0x006B78D0, for an item whose EquippableSlots has bit 0x10) asked slot 0 for the creature
    /// (`CreatureData::wield_overlay_ask`): asked again at [`BLEND`] though the weights are as they were.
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
            match self.requests.set_request(slot, MODE_MAX, weight, blend, true) {
                Some(Applied::SetWeight { weight, blend }) => {
                    // Both slots are filed by now: the weight is what they give together.
                    let _ = weight;
                    // A negative blend is the animation's own, which this keeps to what slot 0's just began.
                    if blend >= 0.0 || !faded {
                        self.tween.set_weight(self.requests.combined(), blend);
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

    /// The clip is made (or could not be): the exe stores the result of its adding (+0x18).
    pub fn clip_made(&mut self, made: bool, weight: f32, blend: f32) {
        self.requests.clip_added(made);
        if made {
            self.tween = super::clip_set::WeightTween::at(0.0);
            // Both slots are filed by now: the weight is what they give together.
            let _ = weight;
            self.tween.set_weight(self.requests.combined(), blend);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `BuildModel` (0x006BDC70) asks slot 0 at the blend at 0x00B0F26C (0x006BE21D): a creature with weight asks for the
    /// overlay clip at [`BLEND`], and the same weights asked again change nothing.
    #[test]
    fn build_model_0x006bdc70_asks_slot0_at_its_blend() {
        let mut asks = OverlayAsks::default();
        match asks.ask(0.1, 0.2, false, false) {
            Step::Make { blend, .. } => assert_eq!(blend, BLEND),
            step => panic!("{step:?}"),
        }
        assert_eq!(asks.ask(0.1, 0.2, false, false), Step::None);
    }

    fn requests(slots: &[(i32, f32)]) -> WeightRequests {
        let mut r = WeightRequests::default();
        for (i, &(mode, weight)) in slots.iter().enumerate() {
            r.set_request(i, mode, weight, 0.0, false);
        }
        r
    }

    /// Without an animation object Apply does nothing: no clip added, no weight set (0x007F4A56).
    #[test]
    fn without_an_animation_object_nothing_is_applied() {
        let mut r = WeightRequests::default();
        assert_eq!(r.set_request(0, MODE_MAX, 0.4, 0.3, false), None);
        r.clip_added(true);
        assert_eq!(r.set_request(0, MODE_MAX, 0.4, 0.3, false), None);
    }

    /// No request, or no mode-1 request, gives the weight 0 (0x007F4A5F).
    #[test]
    fn no_raise_gives_weight_zero() {
        assert_eq!(WeightRequests::default().combined().to_bits(), 0.0f32.to_bits());
        assert_eq!(requests(&[(MODE_SCALE, 0.5)]).combined().to_bits(), 0.0f32.to_bits());
    }

    /// The largest mode-1 weight wins; a negative or NaN one never does (0x007F4AD0).
    #[test]
    fn the_largest_raise_wins() {
        assert_eq!(
            requests(&[(MODE_MAX, 0.4), (MODE_MAX, 0.8), (MODE_MAX, 0.6)]).combined(),
            0.8
        );
        assert_eq!(requests(&[(MODE_MAX, 0.3), (MODE_MAX, f32::NAN)]).combined(), 0.3);
        assert_eq!(requests(&[(MODE_MAX, -0.5)]).combined().to_bits(), 0.0f32.to_bits());
    }

    /// Each mode-2 weight scales the result, one not above 0 (NaN too) scaling it to 0 (0x007F4B57).
    #[test]
    fn each_scaler_multiplies_floored_at_zero() {
        assert_eq!(
            requests(&[(MODE_MAX, 0.8), (MODE_SCALE, 0.5), (MODE_SCALE, 0.5)]).combined(),
            0.2
        );
        assert_eq!(
            requests(&[(MODE_MAX, 0.8), (MODE_SCALE, -3.0)]).combined().to_bits(),
            0.0f32.to_bits()
        );
        assert_eq!(
            requests(&[(MODE_MAX, 0.8), (MODE_SCALE, -0.0)]).combined().to_bits(),
            0.0f32.to_bits()
        );
        assert_eq!(
            requests(&[(MODE_MAX, 0.8), (MODE_SCALE, f32::NAN)])
                .combined()
                .to_bits(),
            0.0f32.to_bits()
        );
    }

    /// A slot of any other mode is stored and never counted (0x007F4B38).
    #[test]
    fn other_modes_are_not_counted() {
        assert_eq!(
            requests(&[(MODE_MAX, 0.5), (0, 0.9), (5, 0.1), (3, 0.0)]).combined(),
            0.5
        );
    }

    /// The product is clamped to 0..=1, anything not above 0 (NaN included) giving +0 (0x007F4B9D).
    #[test]
    fn the_product_is_clamped_to_unit() {
        assert_eq!(requests(&[(MODE_MAX, 0.8), (MODE_SCALE, 9.0)]).combined(), 1.0);
        assert_eq!(requests(&[(MODE_MAX, 1.0)]).combined(), 1.0);
        assert_eq!(requests(&[(MODE_MAX, 0.25)]).combined(), 0.25);
        let nan = requests(&[(MODE_MAX, f32::INFINITY), (MODE_SCALE, 0.0)]).combined();
        assert_eq!(nan.to_bits(), 0.0f32.to_bits());
    }

    /// Until the clip is added, each apply asks to add it with the weight and blend; a failed add is tried again
    /// (0x007F4C03).
    #[test]
    fn a_clip_not_added_is_tried_again() {
        let mut r = WeightRequests::default();
        assert_eq!(
            r.set_request(0, MODE_MAX, 0.4, 0.3, true),
            Some(Applied::AddClip {
                weight: 0.4,
                blend: 0.3
            })
        );
        r.clip_added(false);
        assert_eq!(
            r.set_request(1, MODE_MAX, 0.6, 0.05, true),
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
        r.set_request(3, MODE_MAX, 0.6, 0.0, false);
        assert_eq!(r.combined(), 0.6);
        r.set_request(1, MODE_SCALE, 0.5, 0.0, false);
        assert_eq!(r.combined(), 0.3);
    }

    /// The slot's request is replaced outright, and the other slots keep theirs (0x007F4D5B, 0x007F4D85).
    #[test]
    fn a_request_replaces_its_slot_only() {
        let mut r = WeightRequests::default();
        r.set_request(0, MODE_MAX, 0.8, 0.0, false);
        r.set_request(1, MODE_MAX, 0.5, 0.0, false);
        assert_eq!(r.combined(), 0.8);
        r.set_request(0, MODE_MAX, 0.2, 0.0, false);
        assert_eq!(r.combined(), 0.5);
    }

    /// The apply that follows counts the new request and carries the caller's blend unchanged (0x007F4D8D).
    #[test]
    fn the_apply_counts_the_new_request_with_the_callers_blend() {
        let mut r = WeightRequests::default();
        assert_eq!(
            r.set_request(0, MODE_MAX, 0.7, -1.0, true),
            Some(Applied::AddClip {
                weight: 0.7,
                blend: -1.0
            })
        );
        r.clip_added(true);
        assert_eq!(
            r.set_request(1, MODE_SCALE, 0.5, 3.0, true),
            Some(Applied::SetWeight {
                weight: 0.35,
                blend: 3.0
            })
        );
    }

    /// Without a request target the request is still filed, nothing applied; a later apply counts it (Apply 0x007F4A56).
    #[test]
    fn a_request_without_a_target_is_kept_for_later() {
        let mut r = WeightRequests::default();
        assert_eq!(r.set_request(0, MODE_MAX, 0.9, 0.0, false), None);
        assert_eq!(
            r.set_request(1, MODE_SCALE, 0.5, 0.0, true),
            Some(Applied::AddClip {
                weight: 0.45,
                blend: 0.0
            })
        );
    }

    /// A mode other than 1 or 2 is filed as given (replacing the slot's request) and counts for nothing.
    #[test]
    fn an_unknown_mode_is_filed_and_not_counted() {
        let mut r = WeightRequests::default();
        r.set_request(0, MODE_MAX, 0.5, 0.0, false);
        r.set_request(0, 5, 0.9, 0.0, false);
        assert_eq!(r.combined(), 0.0);
    }

    /// Once added, every apply only moves the clip's weight, with the blend given, and the clip stays added (0x007F4BE8).
    #[test]
    fn an_added_clip_only_has_its_weight_set() {
        let mut r = WeightRequests::default();
        r.set_request(0, MODE_MAX, 0.8, 0.3, true);
        r.clip_added(true);
        assert_eq!(
            r.set_request(1, MODE_SCALE, 0.5, -1.0, true),
            Some(Applied::SetWeight {
                weight: 0.4,
                blend: -1.0
            })
        );
        assert_eq!(
            r.set_request(1, MODE_SCALE, 0.0, 3.0, true),
            Some(Applied::SetWeight {
                weight: 0.0,
                blend: 3.0
            })
        );
    }

    /// A human female in chest armour of the class given, the class naming no row and +0xB29 clear.
    fn female_in(class: u16) -> Slot0 {
        Slot0 {
            human_female: true,
            chest: Some(ChestItem {
                armour_class: class,
                row_named: false,
            }),
            global_13: 0.7,
            ..Default::default()
        }
    }

    /// A creature that is not a human female, in chest armour whose class names a row or not, +0xB29 clear.
    fn other_in(row_named: bool) -> Slot0 {
        Slot0 {
            chest: Some(ChestItem {
                armour_class: 3,
                row_named,
            }),
            global_13: 0.7,
            ..Default::default()
        }
    }

    /// A human female's chest class below 9 gives 0.1 (0x006A6EEF -> 0x006A6F0B).
    #[test]
    fn a_human_female_below_class_9_gets_a_tenth() {
        for class in [0, 1, 5, 8] {
            assert_eq!(slot0_weight(&female_in(class)), 0.1, "class {class}");
        }
    }

    /// A human female's chest class 9 to 11 gives 0.15 (0x006A6EF4 -> 0x006A6F03).
    #[test]
    fn a_human_female_of_class_9_to_11_gets_0_15() {
        for class in [9, 10, 11] {
            assert_eq!(slot0_weight(&female_in(class)), 0.15, "class {class}");
        }
    }

    /// A human female's chest class 12 gives 0.2 (0x006A6EFB).
    #[test]
    fn a_human_female_of_class_12_gets_0_2() {
        assert_eq!(slot0_weight(&female_in(12)), 0.2);
    }

    /// A human female's chest class above 12 falls back to 0.1 (0x006A6EF9 JNZ -> 0x006A6F0B).
    #[test]
    fn a_human_female_above_class_12_gets_a_tenth() {
        for class in [13, 20, 255, u16::MAX] {
            assert_eq!(slot0_weight(&female_in(class)), 0.1, "class {class}");
        }
    }

    /// A human female with no chest item gets 0 (0x006A6EE3).
    #[test]
    fn a_human_female_without_a_chest_item_gets_nothing() {
        let mut s = female_in(12);
        s.chest = None;
        assert_eq!(slot0_weight(&s), 0.0);
    }

    /// +0xB29 zeroes a human female's weight, even in the heaviest armour (0x006A6EDF).
    #[test]
    fn the_combat_flag_zeroes_a_human_female() {
        for class in [5, 10, 12, 13] {
            let mut s = female_in(class);
            s.flag_b29 = true;
            assert_eq!(slot0_weight(&s), 0.0, "class {class}");
        }
    }

    /// Anyone else whose chest class names a row gets the global 0x13 as it is (0x006A6E5A-0x006A6E99).
    #[test]
    fn anyone_else_with_a_named_row_gets_the_global() {
        assert_eq!(slot0_weight(&other_in(true)), 0.7);
        let mut s = other_in(true);
        s.global_13 = 0.25;
        assert_eq!(slot0_weight(&s), 0.25);
    }

    /// Anyone else whose chest class names no row gets 0, whatever the global (0x006A6E5F -> 0x006A6EB9).
    #[test]
    fn anyone_else_without_a_named_row_gets_nothing() {
        assert_eq!(slot0_weight(&other_in(false)), 0.0);
    }

    /// +0xB29 zeroes anyone else's weight though the row is named (0x006A6E66 -> 0x006A6EB9).
    #[test]
    fn the_combat_flag_zeroes_anyone_else() {
        let mut s = other_in(true);
        s.flag_b29 = true;
        assert_eq!(slot0_weight(&s), 0.0);
    }

    /// Anyone else with no chest item gets 0 (0x006A6E21 -> 0x006A6EB9).
    #[test]
    fn anyone_else_without_a_chest_item_gets_nothing() {
        let mut s = other_in(true);
        s.chest = None;
        assert_eq!(slot0_weight(&s), 0.0);
    }

    /// A human female's weight is the class's alone: a named row neither adds the global nor changes it (the branch at
    /// 0x006A6EC8 never asks GetString).
    #[test]
    fn a_human_female_ignores_the_named_row() {
        for class in [5, 10, 12, 13] {
            let mut named = female_in(class);
            named.chest = Some(ChestItem {
                armour_class: class,
                row_named: true,
            });
            assert_eq!(slot0_weight(&named), slot0_weight(&female_in(class)), "class {class}");
        }
    }

    /// Only a human (apr_base row 3) of gender 2 takes the class rule; a human male or a female of another race with a named
    /// row takes the global, and a human of gender 0 does too (0x006A6DDA, 0x006A6DEA).
    #[test]
    fn the_class_rule_is_a_human_females_only() {
        let named = Some(ChestItem {
            armour_class: 12,
            row_named: true,
        });
        assert_eq!(weights(HUMAN, 2, named, false, 0.7, 0.2).0, 0.2);
        assert_eq!(weights(HUMAN, 1, named, false, 0.7, 0.2).0, 0.7);
        assert_eq!(weights(HUMAN, 0, named, false, 0.7, 0.2).0, 0.7);
        assert_eq!(weights(1, 2, named, false, 0.7, 0.2).0, 0.7);
        assert_eq!(weights(HUMAN, 2, named, true, 0.7, 0.2).0, 0.0);
    }

    /// Slot 0's weight is filed as a mode-1 request: it raises the overlay to the larger of it and slot 1's, and goes out at
    /// the caller's blend (0x006A6F2D, 0x006A6F2F).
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
        o.clip_made(true, 0.1, BLEND);
        o.tween.update(100.0);
        assert!((o.tween.weight() - 0.3).abs() < 1e-6, "{}", o.tween.weight());
        let mut o = OverlayAsks::default();
        assert_eq!(
            o.ask(0.2, 0.0, true, false),
            Step::Make {
                weight: 0.2,
                blend: COMBAT_TREES_BLEND
            }
        );
    }

    /// Slot 1: a human male (gender 1) with +0xB29 clear gets the global 0x14 as the table gives it (0x006A6F95-0x006A6FA8).
    #[test]
    fn slot1_a_human_male_gets_the_global() {
        assert_eq!(slot1_weight(true, true, false, 0.2), 0.2);
        assert_eq!(slot1_weight(true, true, false, 0.45), 0.45);
        assert_eq!(weights(HUMAN, 1, None, false, 0.7, 0.45).1, 0.45);
    }

    /// Slot 1: a human of any gender but 1 (2, or 0) gets 0.1, whatever the global (0x006A6FB2).
    #[test]
    fn slot1_a_human_not_male_gets_a_tenth() {
        assert_eq!(slot1_weight(true, false, false, 0.45), 0.1);
        assert_eq!(weights(HUMAN, 2, None, false, 0.7, 0.45).1, 0.1);
        assert_eq!(weights(HUMAN, 0, None, false, 0.7, 0.45).1, 0.1);
    }

    /// Slot 1: any other race gets 0, male or not (0x006A6F8C -> 0x006A6FBC).
    #[test]
    fn slot1_another_race_gets_nothing() {
        assert_eq!(slot1_weight(false, true, false, 0.45), 0.0);
        assert_eq!(slot1_weight(false, false, false, 0.45), 0.0);
        assert_eq!(weights(1, 1, None, false, 0.7, 0.45).1, 0.0);
        assert_eq!(weights(1, 2, None, false, 0.7, 0.45).1, 0.0);
    }

    /// Slot 1: +0xB29 gives everyone 0, a human male included (0x006A6F7A -> 0x006A6FBC).
    #[test]
    fn slot1_the_combat_flag_zeroes_it() {
        assert_eq!(slot1_weight(true, true, true, 0.45), 0.0);
        assert_eq!(slot1_weight(true, false, true, 0.45), 0.0);
        assert_eq!(weights(HUMAN, 1, None, true, 0.7, 0.45).1, 0.0);
        assert_eq!(weights(HUMAN, 2, None, true, 0.7, 0.45).1, 0.0);
    }

    /// Slot 1 is a mode-1 request beside slot 0's: the overlay settles at the larger, not their sum or product (0x006A6FDE).
    #[test]
    fn slot1_is_a_raise_beside_slot0() {
        let mut o = OverlayAsks::default();
        assert!(matches!(o.ask(0.3, 0.1, false, false), Step::Make { .. }));
        o.clip_made(true, 0.3, BLEND);
        o.tween.update(100.0);
        assert!((o.tween.weight() - 0.3).abs() < 1e-6, "{}", o.tween.weight());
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

    fn chest(class: u16) -> Option<ChestItem> {
        Some(ChestItem {
            armour_class: class,
            row_named: false,
        })
    }

    /// A human woman in heavy chest armour gets the largest overlay, a man none from the chest and the global from slot 1; a
    /// dwarf nothing (0x006A6D90, 0x006A6F60).
    #[test]
    fn the_slots_follow_race_gender_and_chest() {
        assert_eq!(weights(3, 2, chest(12), false, 0.1, 0.2), (0.2, 0.1));
        assert_eq!(weights(3, 2, None, false, 0.1, 0.2), (0.0, 0.1));
        assert_eq!(weights(3, 1, chest(12), false, 0.1, 0.25), (0.0, 0.25));
        assert_eq!(weights(1, 2, chest(12), false, 0.1, 0.2), (0.0, 0.0));
    }

    /// The clip is wanted at the first apply with a weight, then only its weight moves; a change asks again, an unchanged
    /// pair does not.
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
        o.clip_made(true, 0.2, BLEND);
        assert_eq!(o.ask(0.2, 0.1, false, false), Step::None);
        // Taken off: the weight goes back to slot 1's alone, at the blend: `SetWeight`'s blend is a rate (`SetLinear`
        // 0x00815130), so the tenth from the clip's 0 takes two seconds at 0.05 a second, half of it in the first.
        assert_eq!(o.ask(0.0, 0.1, false, false), Step::None);
        for _ in 0..10 {
            o.tween.update(0.1);
        }
        let w = o.tween.weight();
        assert!((w - 0.05).abs() < 1e-5, "half way in a second: {w}");
        for _ in 0..11 {
            o.tween.update(0.1);
        }
        let w = o.tween.weight();
        assert!((w - 0.1).abs() < 1e-6, "there in two: {w}");
    }

    /// An equip's ask of slot 0 (0x006B79C0) goes out whatever the weights are: a clip that could not be made is tried again
    /// by it, where the same weights asked for by the frame's own check would not.
    #[test]
    fn a_wield_ask_is_made_though_the_weights_are_the_same() {
        let mut o = OverlayAsks::default();
        assert!(matches!(o.ask(0.2, 0.1, false, false), Step::Make { .. }));
        o.clip_made(false, 0.2, BLEND);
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
        o.clip_made(false, 0.2, BLEND);
        assert!(matches!(o.ask(0.15, 0.0, false, false), Step::Make { .. }));
    }
}
