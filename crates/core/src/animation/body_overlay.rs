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
    /// First time: add the overlay clip (vtable slot 23: weight 1.0 is its scale, the weight and the blend time) and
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
    /// clamped to 0..=1 (`Apply` 0x007F4A50).
    pub fn combined(&self) -> f32 {
        let mut largest = 0.0f32;
        let mut scale = 1.0f32;
        for &(weight, mode) in &self.slots {
            match mode {
                MODE_MAX if largest < weight => largest = weight,
                MODE_SCALE => scale *= weight.max(0.0),
                _ => {}
            }
        }
        (scale * largest).clamp(0.0, 1.0)
    }

    /// `AnimWeightRequests::SetRequest` (0x007F4D10): file `weight` and `mode` under `slot` (the list grows to hold it) and
    /// apply, with the blend time `blend` (negative: the animation's own). `attached` is whether the animation object has a
    /// request target at all (`Apply` returns at once without).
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
/// `...Slot1(3.0)` 0x006A6F60, the float 0x00AE7130): the overlay's weight fades over it as the combat trees go on or off,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The overlay's weight is the strongest raise, scaled down by every scaler, never past 1 or below 0; the first apply
    /// adds the clip and later ones only move its weight (Apply 0x007F4A50).
    #[test]
    fn requests_combine_to_one_clamped_weight() {
        let mut r = WeightRequests::default();
        assert_eq!(r.set_request(0, MODE_MAX, 0.4, 0.3, false), None);
        let first = r.set_request(2, MODE_MAX, 0.8, 0.3, true);
        assert_eq!(
            first,
            Some(Applied::AddClip {
                weight: 0.8,
                blend: 0.3
            })
        );
        r.clip_added(true);
        let w = |a: Option<Applied>| match a {
            Some(Applied::SetWeight { weight, .. }) => weight,
            other => panic!("{other:?}"),
        };
        assert_eq!(w(r.set_request(1, MODE_SCALE, 0.5, -1.0, true)), 0.4);
        assert_eq!(w(r.set_request(1, MODE_SCALE, -3.0, -1.0, true)), 0.0);
        assert_eq!(w(r.set_request(1, MODE_SCALE, 9.0, -1.0, true)), 1.0);
        assert_eq!(w(r.set_request(7, 5, 9.0, -1.0, true)), 1.0);
    }

    /// A clip that failed to be added is added again at the next apply.
    #[test]
    fn a_clip_not_added_is_tried_again() {
        let mut r = WeightRequests::default();
        r.set_request(0, MODE_MAX, 0.1, 0.0, true);
        r.clip_added(false);
        assert!(matches!(
            r.set_request(0, MODE_MAX, 0.1, 0.0, true),
            Some(Applied::AddClip { .. })
        ));
    }

    /// Heavier chest armour gives a human female a larger overlay; none or +0xB29 gives none (0x006A6D90).
    #[test]
    fn heavier_armour_weighs_more_on_a_human_female() {
        let at = |class| Slot0 {
            human_female: true,
            chest: Some(ChestItem {
                armour_class: class,
                row_named: false,
            }),
            ..Default::default()
        };
        assert!(slot0_weight(&at(5)) < slot0_weight(&at(10)) && slot0_weight(&at(10)) < slot0_weight(&at(12)));
        assert_eq!(
            slot0_weight(&Slot0 {
                human_female: true,
                ..Default::default()
            }),
            0.0
        );
        let mut worn = at(12);
        worn.flag_b29 = true;
        assert_eq!(slot0_weight(&worn), 0.0);
        let other = Slot0 {
            chest: Some(ChestItem {
                armour_class: 3,
                row_named: true,
            }),
            global_13: 0.1,
            ..Default::default()
        };
        assert_eq!(slot0_weight(&other), 0.1);
        assert_eq!(slot1_weight(true, true, false, 0.2), 0.2);
        assert_eq!(slot1_weight(true, false, false, 0.2), 0.1);
        assert_eq!(slot1_weight(false, true, false, 0.2), 0.0);
    }
}
