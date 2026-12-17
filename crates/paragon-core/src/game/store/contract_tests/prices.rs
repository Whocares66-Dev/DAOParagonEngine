//! The store's requirements: the prices (`GetBuyPrice` 0x007EB770, `GetSellPrice` 0x007EB6F0) and what it buys
//! (`WillBuy` 0x007EBD00).

use super::*;
use StoreMark::{Bought, Sold, Unmarked};

/// A price's case: the store's percentages, the unit cost, the item's mark and the count, and what the store charges
/// and pays.
struct Price {
    case: &'static str,
    markup: i32,
    markdown: i32,
    cost: i32,
    mark: StoreMark,
    count: i32,
    charges: i32,
    pays: i32,
}

const fn price(
    case: &'static str,
    markup: i32,
    markdown: i32,
    cost: i32,
    mark: StoreMark,
    count: i32,
    charges: i32,
    pays: i32,
) -> Price {
    Price {
        case,
        markup,
        markdown,
        cost,
        mark,
        count,
        charges,
        pays,
    }
}

/// A cost that shows each percentage's truncation.
const COST: i32 = 1999;

const PRICES: [Price; 12] = [
    price(
        "Ostagar flasks at the movie price",
        115,
        25,
        100,
        Unmarked,
        10,
        1140,
        250,
    ),
    price("Garin's bracelet", 130, 25, 1500, Unmarked, 1, 1950, 375),
    price("1 at 50% is free", 50, 50, 1, Unmarked, 1, 0, 0),
    price("3 at 150% is 4", 150, 150, 3, Unmarked, 1, 4, 4),
    price("cut before the count", 150, 25, SWORD_COST, Unmarked, 3, 30, 3),
    price("0 counts as one", 150, 25, SWORD_COST, Unmarked, 0, 10, 1),
    price("-4 counts as one", 150, 25, SWORD_COST, Unmarked, -4, 10, 1),
    price("25 percent", 25, 25, COST, Unmarked, 1, 499, 499),
    price("75 percent", 75, 75, COST, Unmarked, 1, 1499, 1499),
    price("110 percent", 110, 110, COST, Unmarked, 1, 2198, 2198),
    price("bought: paid at MarkUp", 150, 25, SWORD_COST, Bought, 1, 10, 10),
    price("sold: at MarkDown", 150, 25, SWORD_COST, Sold, 1, 1, 1),
];

fn terms(markup: i32, markdown: i32) -> Store {
    Store::from_fields(&StoreFields {
        markup: Some(markup),
        markdown: Some(markdown),
        ..Default::default()
    })
}

/// When asked what it charges, the store shall immediately answer trunc(P / 100 x the unit cost) x max(count, 1), P its
/// MarkDown for an item sold in this visit and its MarkUp otherwise. [GetBuyPrice 0x007EB770, `_ftol2_sse` at
/// 0x007EB74A, IMUL 0x007EB760]
#[test]
fn the_store_charges_the_truncated_unit_price_times_the_count() {
    for Price {
        case,
        markup,
        markdown,
        cost,
        mark,
        count,
        charges,
        ..
    } in PRICES
    {
        assert_eq!(terms(markup, markdown).charges(cost, mark, count), charges, "{case}");
    }
    let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
    let sword = s.b.w.backpack(s.store)[0];
    assert_eq!(
        charges(&s.b.w, s.store, sword, 3),
        3 * SWORD_CHARGED,
        "an item in a store"
    );
    set_mark(&mut s.b.w, sword, Sold);
    assert_eq!(charges(&s.b.w, s.store, sword, 1), 1, "an item in a store, sold to it");
}

/// When asked what it pays, the store shall immediately answer trunc(P / 100 x the unit cost) x max(count, 1), P its
/// MarkUp for an item bought in this visit and its MarkDown otherwise. [GetSellPrice 0x007EB6F0, its truncation and
/// IMUL as GetBuyPrice's]
#[test]
fn the_store_pays_the_truncated_unit_price_times_the_count() {
    for Price {
        case,
        markup,
        markdown,
        cost,
        mark,
        count,
        pays,
        ..
    } in PRICES
    {
        assert_eq!(terms(markup, markdown).pays(cost, mark, count), pays, "{case}");
    }
    let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
    let sword = s.b.w.backpack(s.store)[0];
    assert_eq!(pays(&s.b.w, s.store, sword, 0), 1, "an item in a store, a count of 0");
    set_mark(&mut s.b.w, sword, Bought);
    assert_eq!(
        pays(&s.b.w, s.store, sword, 1),
        SWORD_CHARGED,
        "an item in a store, bought from it"
    );
}

/// What a store's lists hold, the base item asked, and whether the store buys it.
struct Lists {
    case: &'static str,
    not: &'static [i32],
    only: &'static [i32],
    base: i32,
    bought: bool,
}

const fn lists(case: &'static str, not: &'static [i32], only: &'static [i32], base: i32, bought: bool) -> Lists {
    Lists {
        case,
        not,
        only,
        base,
        bought,
    }
}

/// Whether the store buys, as a row says it.
const BUYS: bool = true;
const REFUSES: bool = false;

const SWORD: i32 = 2;
const POTION: i32 = 30;

/// When asked whether it buys an item, the store shall immediately refuse a base item in WillNotBuy where that list
/// has rows, and else one not in WillOnlyBuy where that list has rows. [WillBuy 0x007EBD00]
#[test]
fn the_store_buys_by_its_will_not_buy_list_first_then_its_will_only_buy_list() {
    const CASES: [Lists; 7] = [
        lists("no lists", &[], &[], SWORD, BUYS),
        lists("in WillNotBuy", &[SWORD], &[], SWORD, REFUSES),
        lists("not in WillNotBuy", &[POTION], &[], SWORD, BUYS),
        lists("WillOnlyBuy unasked", &[POTION], &[POTION], SWORD, true),
        lists("not in WillOnlyBuy", &[], &[POTION], SWORD, REFUSES),
        lists("in WillOnlyBuy", &[], &[SWORD], SWORD, BUYS),
        lists("a row of 0 is a row", &[0], &[POTION], SWORD, true),
    ];
    for Lists {
        case,
        not,
        only,
        base,
        bought,
    } in CASES
    {
        let store = Store::from_fields(&StoreFields {
            will_not_buy: not.to_vec(),
            will_only_buy: only.to_vec(),
            ..Default::default()
        });
        assert_eq!(store.will_buy(base, 1), bought, "{case}");
    }
}

/// A limit's case: the store's money and MaxBuyPrice, the total price, and whether the store buys.
struct Limit {
    case: &'static str,
    money: i32,
    most: i32,
    price: i32,
    bought: bool,
}

const fn limit(case: &'static str, money: i32, most: i32, price: i32, bought: bool) -> Limit {
    Limit {
        case,
        money,
        most,
        price,
        bought,
    }
}

/// When asked whether it buys an item, the store shall immediately refuse a total price above its money or above its
/// MaxBuyPrice, each limit -1 being none. [WillBuy 0x007EBD00]
#[test]
fn the_store_buys_within_its_money_and_its_most_for_a_sale() {
    const CASES: [Limit; 5] = [
        limit("no limits", -1, -1, 1_000_000, BUYS),
        limit("equal to the money", 7, -1, 7, BUYS),
        limit("over the money", 6, -1, 7, REFUSES),
        limit("over the most for a sale", -1, 6, 7, REFUSES),
        limit("a limit below -1 refuses all", -1, -50, 0, REFUSES),
    ];
    for Limit {
        case,
        money,
        most,
        price,
        bought,
    } in CASES
    {
        let store = Store::from_fields(&StoreFields {
            money: Some(money),
            max_buy_price: Some(most),
            ..Default::default()
        });
        assert_eq!(store.will_buy(SWORD, price), bought, "{case}");
    }
}

/// Prices use the CRT's signed conversion, then a wrapping integer multiplication.
/// [GetSellPrice 0x007EB74A, 0x007EB760; GetBuyPrice 0x007EB7CA, 0x007EB7E0;
/// _ftol2_sse CVTTSD2SI 0x008E3505]
#[test]
fn price_conversion_and_count_overflow_follow_x86_instructions() {
    for (percent, cost, count, expected) in [
        (200, i32::MAX, 1, i32::MIN),
        (-200, i32::MAX, 1, i32::MIN),
        (100, i32::MIN, 1, i32::MIN),
        (200, i32::MAX, 2, 0),
        (100, 1_500_000_000, 2, -1_294_967_296),
        (-50, 3, 3, -3),
    ] {
        let store = terms(percent, percent);
        assert_eq!(store.charges(cost, Unmarked, count), expected);
        assert_eq!(store.pays(cost, Unmarked, count), expected);
    }
}
