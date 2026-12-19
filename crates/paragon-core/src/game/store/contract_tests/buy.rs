//! The store's requirements: a purchase, the screen's buy message (`Store::HandleMessage_BuyItemMessage` 0x007ED340)
//! and the one purchase it makes of an item (`Store::BuyItem` 0x007ECF00).

use super::*;
use crate::game::store::trade::TradeOutcome;

/// A purchase's case.
struct Lot {
    case: &'static str,
    stock: &'static [(&'static str, i32, bool)],
    count: i32,
    price: i32,
    /// The store's stack left; None where the item itself went.
    left: Option<i32>,
    /// The buyer's new item's stack.
    got: i32,
}

const fn lot(
    case: &'static str,
    stock: &'static [(&'static str, i32, bool)],
    count: i32,
    price: i32,
    left: Option<i32>,
    got: i32,
) -> Lot {
    Lot {
        case,
        stock,
        count,
        price,
        left,
        got,
    }
}

/// When a buy message's purse covers the price, the store shall immediately give the buyer the count asked of the item,
/// the purse lower by the price and its money higher by it unless -1. [BuyItem 0x007ECF00: the price 0x007ECF64, the
/// take 0x007ECFD6, `Money::Subtract` 0x007CA020, 0x007ED07F..0x007ED090; ItemLocation::Remove 0x00761AA5]
#[test]
fn a_purchase_gives_the_count_for_its_price() {
    const ARROWS: &[(&str, i32, bool)] = &[("arrows", 20, false)];
    const THREE: &[(&str, i32, bool)] = &[("arrows", 3, false)];
    const SWORD: &[(&str, i32, bool)] = &[("sword", 1, false)];
    const CASES: [Lot; 6] = [
        lot("a part is a new item", ARROWS, 8, 8 * ARROW_CHARGED, Some(12), 8),
        lot("the whole stack goes", THREE, 3, 3 * ARROW_CHARGED, None, 3),
        lot("over the stack, uncut", THREE, 4, 4 * ARROW_CHARGED, None, 3),
        lot("a count of 0 is one", THREE, 0, ARROW_CHARGED, None, 3),
        lot("a count of -1 is one", THREE, -1, ARROW_CHARGED, None, 3),
        lot("an unstackable item", SWORD, 1, SWORD_CHARGED, None, 1),
    ];
    for Lot {
        case,
        stock,
        count,
        price,
        left,
        got,
    } in CASES
    {
        let mut s = scene(stock_of(stock, |d| d.money = Some(500)));
        let (store, hero) = (s.store, s.hero);
        let item = s.b.w.backpack(store)[0];
        assert_eq!(
            s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, item, count)),
            TradeOutcome::completed(got, price),
            "{case}"
        );
        assert_eq!((s.purse(), s.gold()), (PURSE - price, 500 + price), "{case}");
        let bought = s.b.w.backpack(hero)[0];
        assert_eq!(stack(&s, bought), got, "{case}");
        match left {
            Some(n) => assert_eq!((stack(&s, item), bought != item), (n, true), "{case}"),
            None => assert_eq!((s.b.w.backpack(store), bought), (&[][..], item), "{case}"),
        }
    }
    let mut s = scene(stock_of(&[("sword", 1, false)], |d| d.money = Some(-1)));
    let (store, hero) = (s.store, s.hero);
    let sword = s.b.w.backpack(store)[0];
    assert_eq!(
        s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, sword, 1)),
        TradeOutcome::completed(1, SWORD_CHARGED)
    );
    assert_eq!(
        (s.gold(), s.purse()),
        (-1, PURSE - SWORD_CHARGED),
        "a store of no limit keeps -1"
    );
    let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    s.b.w.set_money(hero, SWORD_CHARGED);
    let sword = s.b.w.backpack(store)[0];
    assert_eq!(
        s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, sword, 1)),
        TradeOutcome::completed(1, SWORD_CHARGED),
        "a price equal to the purse"
    );
    assert_eq!(s.purse(), 0);
}

/// When the store gives part of a stack, the store shall immediately make the buyer's item with the stack's properties.
/// [BuyItem 0x007ECFD6, CCItem::SplitOff 0x00759740]
#[test]
fn a_part_bought_keeps_the_stacks_properties() {
    let mut s = scene(stock_of(&[("arrows", 20, false)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let arrows = s.b.w.backpack(store)[0];
    s.b.w.item_mut(arrows).unwrap().props.properties = vec![5];
    assert!(
        s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, arrows, 8))
            .is_ok()
    );
    let bought = s.b.w.backpack(hero)[0];
    assert_eq!(s.b.w.item(bought).unwrap().props.properties, [5]);
}

/// When the store gives an item, the store shall immediately mark it Bought, or Unmarked if it was marked Sold.
/// [BuyItem 0x007ED025..0x007ED030]
#[test]
fn a_bought_item_is_marked_bought_unless_it_was_sold_in_this_visit() {
    use StoreMark::{Bought, Sold, Unmarked};
    for (was, now) in [(Unmarked, Bought), (Bought, Bought), (Sold, Unmarked)] {
        for (lot, count) in [("a part", 8), ("the item itself", 20)] {
            let mut s = scene(stock_of(&[("arrows", 20, false)], |_| {}));
            let (store, hero) = (s.store, s.hero);
            let arrows = s.b.w.backpack(store)[0];
            set_mark(&mut s.b.w, arrows, was);
            assert!(
                s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, arrows, count))
                    .is_ok(),
                "{lot}, {was:?}"
            );
            assert_eq!(mark(&s, s.b.w.backpack(hero)[0]), now, "{lot}, {was:?}");
        }
    }
}

/// When the store gives an item of infinite stock, the store shall immediately give a copy of the count, not infinite,
/// and keep its own item in the stock unchanged. [BuyItem 0x007ECFD6, CCItem::SplitOff 0x00759740, ItemLocation::Remove
/// 0x00761A7F..0x00761A88]
#[test]
fn an_infinite_item_is_bought_as_a_copy_of_the_count() {
    // The buyer's copy is named by `copy` and `stack`; `stocked` is the store's one item, of infinite stock.
    let cases = [
        ("one potion", ("potion", 1, true), 1, ("potion", 1), POTION_CHARGED),
        (
            "past its size",
            ("arrows", 1, true),
            250,
            ("arrows", 250),
            250 * ARROW_CHARGED,
        ),
    ];
    for (case, stocked, count, copy, price) in cases {
        let mut s = scene(stock_of(&[stocked], |_| {}));
        let (store, hero) = (s.store, s.hero);
        s.b.w.set_money(hero, 100_000);
        let item = s.b.w.backpack(store)[0];
        assert_eq!(
            s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, item, count)),
            TradeOutcome::completed(copy.1, price),
            "{case}"
        );
        assert_eq!(s.held(hero), [(copy.0.to_owned(), copy.1)], "{case}");
        assert_eq!(s.held(store), [(stocked.0.to_owned(), 1)], "{case}");
        let bought = s.b.w.backpack(hero)[0];
        assert!(
            bought != item && !s.item_infinite(bought) && s.item_infinite(item),
            "{case}"
        );
        assert_eq!(mark(&s, bought), StoreMark::Bought, "{case}");
    }
}

/// If the buyer's purse is below the price of the count asked, then the store shall immediately change nothing.
/// [BuyItem 0x007ECF8F, its JG; the price of the count as it came, 0x007ECF64]
#[test]
fn a_purchase_above_the_purse_changes_nothing() {
    let cases = [
        ("a sword", ("sword", 1, false), SWORD_CHARGED - 1, 1),
        ("3 arrows of 3", ("arrows", 3, false), 3 * ARROW_CHARGED - 8, 3),
        ("5 of a stack of 3", ("arrows", 3, false), 5 * ARROW_CHARGED - 20, 5),
    ];
    for (case, stocked, purse, count) in cases {
        let mut s = scene(stock_of(&[stocked], |d| d.money = Some(500)));
        let (store, hero) = (s.store, s.hero);
        s.b.w.set_money(hero, purse);
        let stock = s.b.w.backpack(store).to_vec();
        assert_eq!(
            s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, stock[0], count)),
            TradeOutcome::refused(Refused::TooDear),
            "{case}"
        );
        assert_eq!((s.purse(), s.gold()), (purse, 500), "{case}");
        assert_eq!(
            (s.b.w.backpack(store), stack(&s, stock[0])),
            (&stock[..], stocked.1),
            "{case}"
        );
    }
}

/// If the buyer's inventory refuses the item, then the store shall immediately answer NoRoom, its stock as before with
/// its marks, an infinite item's copy destroyed, and no money moved. [BuyItem 0x007ED0B8..0x007ED107]
#[test]
fn a_purchase_the_pack_refuses_leaves_the_stock_as_it_was() {
    let cases = [
        ("a whole item, sold", ("sword", 1, false), StoreMark::Sold, 1),
        ("a part, merged back", ("arrows", 20, false), StoreMark::Unmarked, 8),
        ("an infinite item's copy", ("potion", 1, true), StoreMark::Unmarked, 1),
    ];
    for (case, stocked, was, count) in cases {
        let mut s = scene(stock_of(&[stocked], |d| d.money = Some(500)));
        let (store, hero) = (s.store, s.hero);
        fill_pack(&mut s);
        let item = s.b.w.backpack(store)[0];
        set_mark(&mut s.b.w, item, was);
        assert_eq!(
            s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, item, count)),
            TradeOutcome::refused(Refused::NoRoom),
            "{case}"
        );
        assert_eq!(s.b.w.backpack(store), [item], "{case}");
        assert_eq!(
            (stack(&s, item), mark(&s, item), s.b.owner(item)),
            (stocked.1, was, store),
            "{case}"
        );
        assert_eq!(s.item_infinite(item), stocked.2, "{case}");
        assert_eq!((s.purse(), s.gold()), (PURSE, 500), "{case}");
        assert_eq!(s.held(hero), vec![("sword".to_owned(), 1); FULL], "{case}");
    }
}

/// When the store gives an item, the store shall immediately deliver the owners' inventory events inside the call,
/// queueing none. [BuyItem: the flags 0x404 at 0x007ECFA2, 0x400 the delivery at once]
#[test]
fn a_purchases_inventory_events_are_delivered_inside_the_call() {
    let mut s = scene(stock_of(&[("arrows", 20, false), ("potion", 1, true)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let [arrows, potion] = [0, 1].map(|i| s.b.w.backpack(store)[i]);
    let queued = s.b.w.pending_events().len();
    assert!(
        s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, arrows, 8))
            .is_ok()
    );
    assert!(
        s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, potion, 1))
            .is_ok()
    );
    assert_eq!(s.b.w.pending_events().len(), queued);
}

/// When the store gives an item to the party, the store shall never raise the party's "items received" alert. [BuyItem:
/// the 0x4 of the flags 0x404, 0x007ECFA2; CCParty::OnItemAdded 0x006313A0]
#[test]
fn a_purchase_raises_no_items_received_alert() {
    let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    crate::game::party::membership::set_follower_state(&mut s.b.w, hero, 1);
    s.b.give(hero, "arrows", 1);
    assert!(
        crate::gui::interface_queues::items_alert_told(&s.b.w),
        "an add without 0x4 raises it"
    );
    s.b.w.forget_told::<crate::gui::ItemsReceived>();
    s.b.w.set_money(hero, PURSE);
    let sword = s.world_first(store);
    assert_eq!(
        s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, sword, 1)),
        TradeOutcome::completed(1, SWORD_CHARGED)
    );
    assert!(s.b.w.backpack(hero).contains(&sword));
    assert!(!crate::gui::interface_queues::items_alert_told(&s.b.w));
}

/// After a purchase, done or refused, the store shall leave the inventory's flags as they were before it. [BuyItem:
/// or'd with 0x404 at 0x007ECFA2, put back at 0x007ED1D4 past the failure's branch]
#[test]
fn a_purchase_puts_the_inventory_flags_back() {
    for full in [false, true] {
        let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        if full {
            fill_pack(&mut s);
        }
        let sword = s.world_first(store);
        s.b.w.inventory_flags_mut().0 = crate::game::items::NO_MERGE;
        assert_eq!(
            s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, sword, 1))
                .is_ok(),
            !full
        );
        assert_eq!(s.b.w.inventory_flags().0, crate::game::items::NO_MERGE, "full {full}");
    }
}

/// If a buy message names no creature or no item, then the store shall immediately refuse it and change nothing.
/// [HandleMessage_BuyItemMessage 0x007ED391..0x007ED3A2]
#[test]
fn a_buy_message_without_its_creature_or_its_item_changes_nothing() {
    let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let sword = s.world_first(store);
    let cases = [
        ("no creature", OBJECT_INVALID_ID, sword),
        ("the store is no creature", store, sword),
        ("no item", hero, 99_999),
    ];
    for (case, buyer, item) in cases {
        assert_eq!(
            s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, buyer, item, 2)),
            TradeOutcome::refused(Refused::Missing),
            "{case}"
        );
        assert_eq!((s.b.w.backpack(store), s.purse()), (&[sword][..], PURSE), "{case}");
    }
}

const OBJECT_INVALID_ID: u32 = crate::scripting::value::OBJECT_INVALID;

/// A walk's case: the stock's resrefs and stacking groups, the item named and the count asked, by place in the stock.
struct Walk {
    case: &'static str,
    stock: &'static [&'static str],
    groups: &'static [f32],
    named: usize,
    count: i32,
    bought: &'static [usize],
}

const fn walk(
    case: &'static str,
    stock: &'static [&'static str],
    groups: &'static [f32],
    named: usize,
    count: i32,
    bought: &'static [usize],
) -> Walk {
    Walk {
        case,
        stock,
        groups,
        named,
        count,
        bought,
    }
}

/// When a buy message asks a count above 1 of an item that does not stack, the store shall immediately buy one at a
/// time the items of its stacking group, from a copy of its list's start, until the count.
/// [HandleMessage_BuyItemMessage 0x007ED3AC, 0x007ED3EB..0x007ED480; ArrayItemIteratorImpl 0x007641D0]
#[test]
fn a_count_of_unstackable_items_is_bought_one_at_a_time_from_the_lists_start() {
    const SWORDS: &[&str] = &["sword", "sword", "sword"];
    const TWO: &[&str] = &["sword", "sword"];
    const MIXED: &[&str] = &["sword", "potion", "sword", "sword"];
    const CASES: [Walk; 5] = [
        walk("from the start", MIXED, &[7.0, 8.0, 7.0, 7.0], 3, 2, &[0, 2]),
        walk("over the group", TWO, &[7.0, 7.0], 0, 5, &[0, 1]),
        walk("over a copy", SWORDS, &[7.0, 7.0, 7.0], 0, 3, &[0, 1, 2]),
        walk("one is the named", TWO, &[7.0, 7.0], 1, 1, &[1]),
        walk("2 of 3", SWORDS, &[7.0, 7.0, 7.0], 0, 2, &[0, 1]),
    ];
    for Walk {
        case,
        stock,
        groups,
        named,
        count,
        bought,
    } in CASES
    {
        let lot: Vec<(&str, i32, bool)> = stock.iter().map(|r| (*r, 1, false)).collect();
        let mut s = scene(stock_of(&lot, |_| {}));
        let (store, hero) = (s.store, s.hero);
        let items = grouped(&mut s, groups);
        assert!(
            s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, items[named], count))
                .is_ok(),
            "{case}"
        );
        let want: Vec<u32> = bought.iter().map(|i| items[*i]).collect();
        assert_eq!(sorted(s.b.w.backpack(hero).to_vec()), sorted(want.clone()), "{case}");
        let left: Vec<u32> = items.iter().copied().filter(|i| !want.contains(i)).collect();
        assert_eq!(s.b.w.backpack(store), left, "{case}");
    }
}

/// When a buy message's walk meets an item of infinite stock, the store shall immediately buy the rest of the count
/// from it one at a time and end the walk. [HandleMessage_BuyItemMessage 0x007ED454, 0x007ED4A0..0x007ED4CE]
#[test]
fn a_walk_buys_the_rest_from_an_infinite_item() {
    let mut s = scene(stock_of(
        &[("sword", 1, false), ("potion", 1, true), ("arrows", 1, false)],
        |_| {},
    ));
    let (store, hero) = (s.store, s.hero);
    let items = grouped(&mut s, &[7.0, 7.0, 7.0]);
    assert!(
        s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, items[0], 4))
            .is_ok()
    );
    let names: Vec<String> = s.held(hero).into_iter().map(|(r, _)| r).collect();
    assert_eq!(names, ["sword", "potion", "potion", "potion"]);
    assert_eq!(
        s.b.w.backpack(store),
        [items[1], items[2]],
        "the arrows after it not reached"
    );
    assert_eq!(s.purse(), PURSE - SWORD_CHARGED - 3 * POTION_CHARGED);
    let mut s = scene(stock_of(&[("sword", 1, true)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let sword = s.b.w.backpack(store)[0];
    assert_eq!(
        s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, sword, 4)),
        TradeOutcome::completed(4, 4 * SWORD_CHARGED),
        "an infinite sword"
    );
    assert_eq!((s.b.w.backpack(hero).len(), s.b.w.backpack(store)), (4, &[sword][..]));
}

/// If a purchase in a buy message's walk is refused, then the store shall immediately end the walk with the
/// stopping refusal while reporting the units and copper already committed. [HandleMessage_BuyItemMessage
/// 0x007ED478..0x007ED4D2]
#[test]
fn a_refusal_ends_a_buy_messages_walk() {
    let cases = [
        ("swords: the third too dear", &[("sword", 1, false); 3][..], 15, 3, 1, 5),
        ("swords: two of three", &[("sword", 1, false); 3][..], 25, 3, 2, 5),
        ("an infinite potion", &[("potion", 1, true)][..], 200, 3, 1, 50),
    ];
    for (case, stock, purse, count, got, left) in cases {
        let mut s = scene(stock_of(stock, |_| {}));
        let (store, hero) = (s.store, s.hero);
        let items = grouped(&mut s, &[7.0, 7.0, 7.0]);
        s.b.w.set_money(hero, purse);
        assert_eq!(
            s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, items[0], count)),
            TradeOutcome::stopped(got as i32, purse - left, Refused::TooDear),
            "{case}"
        );
        assert_eq!((s.b.w.backpack(hero).len(), s.purse()), (got, left), "{case}");
    }
    // Partial commit stopped by backpack capacity reports the committed items and NoRoom.
    let mut s = scene(stock_of(&[("sword", 1, false); 3], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let items = grouped(&mut s, &[7.0, 7.0, 7.0]);
    for _ in 0..(FULL - 2) {
        s.b.give(hero, "sword", 1);
    }
    assert_eq!(
        s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, items[0], 3)),
        TradeOutcome::stopped(2, 2 * SWORD_CHARGED, Refused::NoRoom),
        "pack fills after two swords"
    );
    assert_eq!(s.b.w.backpack(hero).len(), FULL);
    assert_eq!(s.purse(), PURSE - 2 * SWORD_CHARGED);
}

/// Improvement over the exe: `Store::BuyItem` (0x007ECF00) lets `MergeStack` (0x00755D10) fill the buyer's stack and
/// charges nothing when the rest is refused; here a lot that does not fit whole moves nothing.
#[test]
fn a_refused_partial_purchase_grants_no_units_and_changes_no_money() {
    use crate::game::store::trade::buy;
    let mut s = scene(stock_of(&[("arrows", 1, true)], |d| d.money = Some(500)));
    let (store, hero) = (s.store, s.hero);
    s.b.w.set_money(hero, 100_000);
    let item = s.b.w.backpack(store)[0];
    assert_eq!(
        s.b.with(|f| buy(&mut f.game, store, hero, item, 97)),
        TradeOutcome::completed(97, 97 * ARROW_CHARGED)
    );
    let holder = s.b.w.pack_of(hero);
    s.b.w.set_max_slots(holder, 1);
    let before = (s.purse(), s.gold(), s.held(store), s.held(hero));
    assert_eq!(
        s.b.with(|f| buy(&mut f.game, store, hero, item, 5)),
        TradeOutcome::refused(Refused::NoRoom)
    );
    assert_eq!((s.purse(), s.gold(), s.held(store), s.held(hero)), before);
    assert!(s.item_infinite(item));

    // Both a split and a whole finite lot must remain in stock on refusal.
    let stock = s.b.w.item_mut(item).unwrap();
    stock.props.infinite = false;
    stock.stack = 10;
    let before = (s.purse(), s.gold(), s.held(store), s.held(hero));
    for count in [5, 10] {
        assert_eq!(
            s.b.with(|f| buy(&mut f.game, store, hero, item, count)),
            TradeOutcome::refused(Refused::NoRoom)
        );
        assert_eq!((s.purse(), s.gold(), s.held(store), s.held(hero)), before);
    }
}

#[test]
fn buying_multiple_non_stackable_items_counts_each_lot_as_one_regardless_of_stack() {
    let mut s = scene(stock_of(&[("sword", 1, false); 3], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let items = grouped(&mut s, &[7.0, 7.0, 7.0]);
    for &id in &items {
        s.b.w.item_mut(id).unwrap().stack = 0;
    }
    assert_eq!(
        s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, items[0], 2)),
        TradeOutcome::completed(2, 2 * SWORD_CHARGED)
    );
    assert_eq!(s.b.w.backpack(hero).len(), 2);
    assert_eq!(s.b.w.backpack(store).len(), 1);
    assert_eq!(s.purse(), PURSE - 2 * SWORD_CHARGED);
}
