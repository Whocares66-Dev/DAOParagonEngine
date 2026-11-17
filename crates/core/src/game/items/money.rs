//! `Money`: a purse's total and its three coins.

use crate::world::World;

/// The state key of a creature's or the party's purse, in copper (`World::money`).
pub(crate) const MONEY: &str = "money";
/// The coppers in a gold coin: `Money::UpdateDenominations`' divisor of the total (0x007C9F6B, the reciprocal 0x68DB8BAD
/// shifted by 12; the IDIV's 0x2710 at 0x007C9F92).
pub const COPPERS_PER_GOLD: i32 = 10_000;
/// The coppers in a silver coin: `Money::UpdateDenominations`' divisor (0x007C9F99, the reciprocal 0x51EB851F shifted
/// by 5; the IDIV's 0x64 at 0x007C9FC6).
pub const COPPERS_PER_SILVER: i32 = 100;

/// The three coins a purse's total is shown as (the `Money` object's `Gold`, `Silver` and `Copper` attributes, +0x60,
/// +0x70 and +0x80, named by `Money::Money` 0x007CA240).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Denominations {
    pub gold: i32,
    pub silver: i32,
    pub copper: i32,
}

/// `Money::UpdateDenominations` (0x007C9F50): the total (+0x90) split into gold `total / 10000`, silver
/// `(total % 10000) / 100` and copper `total % 100`, each a signed division truncated toward zero (so a negative total
/// gives coins of its sign). The exe sets the three attributes after every write of the total (its callers `Money::Add`
/// 0x007C9FE0, `Money::Subtract` 0x007CA020 and `Money::Load` 0x007CA0C0, the only writers), so the coins are always
/// this of the total and are derived from it here.
pub fn update_denominations(total: i32) -> Denominations {
    Denominations {
        gold: total / COPPERS_PER_GOLD,
        silver: (total % COPPERS_PER_GOLD) / COPPERS_PER_SILVER,
        copper: total % COPPERS_PER_SILVER,
    }
}

impl World {
    /// A creature's or the party's money in copper (the Inventory's purse, +0x28 -> +0x90): the party's for a pool
    /// member.
    pub fn money(&self, who: u32) -> i32 {
        self.get(self.pack_of(who))
            .and_then(|p| p.state.get(MONEY).copied())
            .unwrap_or(0)
    }

    /// The purse set as given (no clamp).
    pub fn set_money(&mut self, who: u32, coppers: i32) {
        let purse = self.pack_of(who);
        if let Some(p) = self.get_mut(purse) {
            p.state.insert(MONEY, coppers);
            // The attribute's change byte (+0x5C), set by every write, equal value or not.
            self.party_state.money_changed.insert(purse);
        }
    }

    /// The purse raised by `by` (lowered by a negative one): `Money::Add` (0x007C9FE0), a plain 32-bit sum with no clamp
    /// (`Money::Subtract` 0x007CA020 the same lowered). The denominations the interface shows are derived from the total
    /// ([`update_denominations`], 0x007C9F50).
    pub fn purse_add(&mut self, who: u32, by: i32) {
        self.set_money(who, self.money(who).wrapping_add(by));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    /// `Money::UpdateDenominations` (0x007C9F50): gold is the total / 10000 truncated (the reciprocal 0x68DB8BAD
    /// shifted by 12 with the sign bit added, 0x007C9F6B..0x007C9F7A).
    #[test]
    fn update_denominations_0x007c9f50_gold_is_the_total_over_ten_thousand() {
        assert_eq!(update_denominations(1_234_567).gold, 123);
        assert_eq!(update_denominations(9_999).gold, 0);
        assert_eq!(update_denominations(10_000).gold, 1);
    }

    /// Silver is (total % 10000) / 100: the IDIV by 0x2710 (0x007C9F97), then the reciprocal 0x51EB851F shifted by 5.
    #[test]
    fn update_denominations_0x007c9f50_silver_is_the_rest_over_a_hundred() {
        assert_eq!(update_denominations(1_234_567).silver, 45);
        assert_eq!(update_denominations(99).silver, 0);
        assert_eq!(update_denominations(10_000).silver, 0);
        assert_eq!(update_denominations(9_999).silver, 99);
    }

    /// Copper is total % 100, the IDIV by 0x64's remainder (0x007C9FCB, EDX pushed at 0x007C9FCF).
    #[test]
    fn update_denominations_0x007c9f50_copper_is_the_total_mod_a_hundred() {
        assert_eq!(update_denominations(1_234_567).copper, 67);
        assert_eq!(update_denominations(100).copper, 0);
        assert_eq!(update_denominations(99).copper, 99);
    }

    /// CDQ/IDIV and the sign-bit correction truncate toward zero: a negative total's coins all take its sign, none
    /// floored.
    #[test]
    fn update_denominations_0x007c9f50_negative_total_truncates_toward_zero() {
        assert_eq!(
            update_denominations(-12_345),
            Denominations {
                gold: -1,
                silver: -23,
                copper: -45
            }
        );
        assert_eq!(
            update_denominations(-1),
            Denominations {
                gold: 0,
                silver: 0,
                copper: -1
            }
        );
    }

    /// No divisor is -1, so the largest total splits without a trap.
    #[test]
    fn update_denominations_0x007c9f50_largest_total() {
        assert_eq!(
            update_denominations(i32::MAX),
            Denominations {
                gold: 214_748,
                silver: 36,
                copper: 47
            }
        );
    }

    /// The smallest total splits without a trap either (IDIV of 0x80000000 by 10000 and by 100 is in range).
    #[test]
    fn update_denominations_0x007c9f50_smallest_total() {
        assert_eq!(
            update_denominations(i32::MIN),
            Denominations {
                gold: -214_748,
                silver: -36,
                copper: -48
            }
        );
    }

    /// The three coins split the total exactly: gold * 10000 + silver * 100 + copper is the total, for any total.
    #[test]
    fn update_denominations_0x007c9f50_coins_add_back_to_the_total() {
        for total in [
            0,
            1,
            99,
            100,
            101,
            9_999,
            10_000,
            1_234_567,
            -1,
            -100,
            -10_001,
            -1_234_567,
            i32::MAX,
            i32::MIN,
        ] {
            let d = update_denominations(total);
            let sum = i64::from(d.gold) * i64::from(COPPERS_PER_GOLD)
                + i64::from(d.silver) * i64::from(COPPERS_PER_SILVER)
                + i64::from(d.copper);
            assert_eq!(sum, i64::from(total), "total {total}");
            assert!(d.silver.abs() < COPPERS_PER_GOLD / COPPERS_PER_SILVER && d.copper.abs() < COPPERS_PER_SILVER);
        }
    }

    /// `Money::Add` (0x007C9FE0), `Money::Subtract` (0x007CA020) and `Money::Load` (0x007CA0C0) each call
    /// UpdateDenominations after writing the total, and SETGOLD (0x0066AA00) goes through Subtract then Add: the coins
    /// shown are always the split of the purse's current total, after a set, an add and a subtract (wrapping, no clamp).
    #[test]
    fn update_denominations_0x007c9f50_follows_every_write_of_the_purse() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_money(c, 10_203);
        assert_eq!(
            update_denominations(w.money(c)),
            Denominations {
                gold: 1,
                silver: 2,
                copper: 3
            }
        );
        w.purse_add(c, 9_798);
        assert_eq!(
            update_denominations(w.money(c)),
            Denominations {
                gold: 2,
                silver: 0,
                copper: 1
            }
        );
        w.purse_add(c, -20_002);
        assert_eq!(
            update_denominations(w.money(c)),
            Denominations {
                gold: 0,
                silver: 0,
                copper: -1
            }
        );
        w.set_money(c, i32::MAX);
        w.purse_add(c, 1);
        assert_eq!(update_denominations(w.money(c)), update_denominations(i32::MIN));
    }

    /// `Money::Add` (0x007C9FE0) writes the old total plus the amount (`ADD EAX, [ESP+0x10]` at 0x007C9FF8) with no clamp:
    /// a negative amount lowers the purse, below 0 if it is larger than the total.
    #[test]
    fn money_add_0x007c9fe0_adds_the_amount_with_no_clamp() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.purse_add(c, 150);
        assert_eq!(w.money(c), 150);
        w.purse_add(c, -50);
        assert_eq!(w.money(c), 100);
        w.purse_add(c, -500);
        assert_eq!(w.money(c), -400);
        w.purse_add(c, 0);
        assert_eq!(w.money(c), -400);
    }

    /// The sum is a 32-bit `ADD` (0x007C9FF8): past `i32::MAX` it wraps to a negative total, below `i32::MIN` to a positive one.
    #[test]
    fn money_add_0x007c9fe0_wraps_at_32_bits() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_money(c, i32::MAX);
        w.purse_add(c, 2);
        assert_eq!(w.money(c), i32::MIN + 1);
        w.purse_add(c, -3);
        assert_eq!(w.money(c), i32::MAX - 1);
    }

    /// `Money::Add` sets the purse's change byte (`MOV byte [ESI+0x5C], 1` at 0x007CA00C) on every call, an amount of 0
    /// included: the next pass that tests and clears it sees the purse as written.
    #[test]
    fn money_add_0x007c9fe0_sets_the_change_byte_on_every_call() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_money(c, 5);
        assert!(crate::game::party::member_gui_stats::take_money_changed(&mut w, c));
        assert!(
            !crate::game::party::member_gui_stats::take_money_changed(&mut w, c),
            "tested and cleared"
        );
        w.purse_add(c, 0);
        assert!(
            crate::game::party::member_gui_stats::take_money_changed(&mut w, c),
            "an amount of 0 sets it too"
        );
        w.purse_add(c, -7);
        assert!(crate::game::party::member_gui_stats::take_money_changed(&mut w, c));
        assert_eq!(w.money(c), -2);
    }

    /// `Money::Money` (0x007CA240) builds the total (+0x90) from 0 (0x007CA303): a new creature's purse, and a new
    /// party's, holds 0 copper.
    #[test]
    fn money_0x007ca240_a_new_purse_holds_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert_eq!(w.money(c), 0);
        assert_eq!(w.money(w.party()), 0);
    }

    /// `Money::Money` builds the gold, silver and copper (+0x60, +0x70, +0x80) from 0 (0x007CA2CA, 0x007CA2DB, 0x007CA2EF):
    /// the split of the new purse's total.
    #[test]
    fn money_0x007ca240_a_new_purses_coins_are_zero() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert_eq!(update_denominations(w.money(c)), Denominations::default());
        assert_eq!(
            Denominations::default(),
            Denominations {
                gold: 0,
                silver: 0,
                copper: 0
            }
        );
    }

    /// `Money::Money` clears the change byte (+0x5C, `MOV byte [EBP+0x4], BL` at 0x007CA28C): a new purse reads as not
    /// written until its first write.
    #[test]
    fn money_0x007ca240_a_new_purses_change_byte_is_clear() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert!(!crate::game::party::member_gui_stats::take_money_changed(&mut w, c));
        w.purse_add(c, 1);
        assert!(crate::game::party::member_gui_stats::take_money_changed(&mut w, c));
    }

    /// `Money::Subtract` (0x007CA020) writes the old total minus the amount (`SUB EAX, [ESP+0x10]` at 0x007CA038) with no
    /// clamp: taking more than the purse holds leaves it below 0, and a negative amount raises it.
    #[test]
    fn money_subtract_0x007ca020_takes_the_amount_with_no_clamp() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_money(c, 100);
        w.purse_add(c, -30);
        assert_eq!(w.money(c), 70);
        w.purse_add(c, -200);
        assert_eq!(w.money(c), -130);
        let amount: i32 = -40;
        w.purse_add(c, amount.wrapping_neg());
        assert_eq!(w.money(c), -90);
    }

    /// The difference is a 32-bit `SUB` (0x007CA038): below `i32::MIN` it wraps to a positive total, and subtracting
    /// `i32::MIN` gives the wrapping difference too.
    #[test]
    fn money_subtract_0x007ca020_wraps_at_32_bits() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_money(c, i32::MIN);
        w.purse_add(c, 1i32.wrapping_neg());
        assert_eq!(w.money(c), i32::MAX);
        w.set_money(c, 5);
        w.purse_add(c, i32::MIN.wrapping_neg());
        assert_eq!(w.money(c), 5i32.wrapping_sub(i32::MIN));
        assert_eq!(w.money(c), i32::MIN + 5);
    }

    /// `Money::Subtract` sets the purse's change byte (`MOV byte [ESI+0x5C], 1` at 0x007CA04C) on every call, an amount of 0
    /// included.
    #[test]
    fn money_subtract_0x007ca020_sets_the_change_byte_on_every_call() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_money(c, 9);
        assert!(crate::game::party::member_gui_stats::take_money_changed(&mut w, c));
        w.purse_add(c, 0i32.wrapping_neg());
        assert!(
            crate::game::party::member_gui_stats::take_money_changed(&mut w, c),
            "an amount of 0 sets it too"
        );
        w.purse_add(c, -4);
        assert!(crate::game::party::member_gui_stats::take_money_changed(&mut w, c));
        assert!(!crate::game::party::member_gui_stats::take_money_changed(&mut w, c));
        assert_eq!(w.money(c), 5);
    }
}
