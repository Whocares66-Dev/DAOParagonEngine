//! The purse: a total of copper, the three coins it is shown as, and what writes it.

use super::*;
use crate::game::items::money::{Denominations, update_denominations};
use crate::game::party::member_gui_stats::take_money_changed;

/// One row of the coins: the total and the gold, silver and copper it is shown as.
struct Coins {
    case: &'static str,
    total: i32,
    gold: i32,
    silver: i32,
    copper: i32,
}

impl Coins {
    const fn new(case: &'static str, total: i32, gold: i32, silver: i32, copper: i32) -> Self {
        Self {
            case,
            total,
            gold,
            silver,
            copper,
        }
    }
}

const COINS: [Coins; 9] = [
    Coins::new("a mixed total", 1_234_567, 123, 45, 67),
    Coins::new("just under a gold", 9_999, 0, 99, 99),
    Coins::new("a gold", 10_000, 1, 0, 0),
    Coins::new("a silver", 100, 0, 1, 0),
    Coins::new("nothing", 0, 0, 0, 0),
    Coins::new("a negative total", -12_345, -1, -23, -45),
    Coins::new("one copper owed", -1, 0, 0, -1),
    Coins::new("the largest total", i32::MAX, 214_748, 36, 47),
    Coins::new("the smallest total", i32::MIN, -214_748, -36, -48),
];

/// When a purse's total is shown, the inventory shall immediately give gold as the total over 10000, silver as the rest
/// over 100 and copper as the total mod 100, each truncated toward zero. [`Money::UpdateDenominations` 0x007C9F50 at
/// 0x007C9F6B, 0x007C9F97, 0x007C9FCB]
#[test]
fn a_totals_coins_are_gold_silver_and_copper_truncated_toward_zero() {
    for Coins {
        case,
        total,
        gold,
        silver,
        copper,
    } in COINS
    {
        let mut g = Bench::new();
        let c = g.stranger();
        g.w.set_money(c, total);
        assert_eq!(
            update_denominations(g.w.money(c)),
            Denominations { gold, silver, copper },
            "{case}"
        );
    }
}

/// One row of a purse write: the total before, the amount added (a subtract is the negated amount), and the total after.
struct Write {
    case: &'static str,
    before: i32,
    by: i32,
    after: i32,
}

impl Write {
    const fn new(case: &'static str, before: i32, by: i32, after: i32) -> Self {
        Self {
            case,
            before,
            by,
            after,
        }
    }
}

const WRITES: [Write; 7] = [
    Write::new("an add", 0, 150, 150),
    Write::new("a subtract", 100, -30, 70),
    Write::new("a subtract past nothing", 100, -500, -400),
    Write::new("an amount of 0", -400, 0, -400),
    Write::new("past the largest", i32::MAX, 2, i32::MIN + 1),
    Write::new("below the smallest", i32::MIN, -1, i32::MAX),
    Write::new("the smallest amount", 5, i32::MIN, i32::MIN + 5),
];

/// When a purse is added to or subtracted from, the inventory shall immediately set the purse to the 32-bit sum, with no
/// clamp. [`Money::Add` 0x007C9FE0 at 0x007C9FF8; `Money::Subtract` 0x007CA020 at 0x007CA038]
#[test]
fn a_purse_holds_the_wrapping_sum_with_no_clamp() {
    for Write {
        case,
        before,
        by,
        after,
    } in WRITES
    {
        let mut g = Bench::new();
        let c = g.stranger();
        g.w.set_money(c, before);
        g.w.purse_add(c, by);
        assert_eq!(g.w.money(c), after, "{case}");
    }
}

/// When a purse is written by an add or a subtract, the inventory shall immediately mark the purse changed, an amount of
/// 0 too, until the mark is read. [`Money::Add` 0x007C9FE0 at 0x007CA00C; `Money::Subtract` 0x007CA020 at 0x007CA04C]
#[test]
fn every_write_of_the_purse_marks_it_changed_until_read() {
    let mut g = Bench::new();
    let c = g.stranger();
    assert!(!take_money_changed(&mut g.w, c), "a new purse reads as not written");
    for by in [5, 0, -7] {
        g.w.purse_add(c, by);
        assert!(take_money_changed(&mut g.w, c), "an amount of {by}");
        assert!(!take_money_changed(&mut g.w, c), "tested and cleared");
    }
}

/// When a purse is made, the inventory shall immediately hold 0 copper, a new creature's and a new party's alike.
/// [`Money::Money` 0x007CA240 at 0x007CA303]
#[test]
fn a_new_purse_holds_nothing() {
    let mut g = Bench::new();
    let c = g.stranger();
    assert_eq!(g.w.money(c), 0);
    assert_eq!(g.w.money(g.w.party()), 0);
}
