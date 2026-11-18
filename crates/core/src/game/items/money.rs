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
            p.insert_state(MONEY, coppers);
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
mod tests {}
