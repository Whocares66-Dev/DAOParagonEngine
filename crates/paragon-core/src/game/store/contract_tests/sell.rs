//! The store's requirements: a sale, the screen's sell message (`Store::HandleMessage_SellItemMessage` 0x007EC740) and
//! the one sale it makes of an item (`Store::SellItem` 0x007EC2C0).

use super::*;
use crate::game::store::trade::TradeOutcome;
use crate::math::Vec3;
use crate::world::state::object::ObjectType;

/// The arrows' value, which a store of MarkDown 100 pays an arrow.
const ARROW: i32 = 11;

/// A sale's case: the seller's arrows and the count asked.
struct Lot {
    case: &'static str,
    held: i32,
    count: i32,
    infinite: bool,
    price: i32,
    /// The seller's stack left; None where the item itself went.
    left: Option<i32>,
    /// The store's new stack.
    sold: i32,
}

const fn lot(
    case: &'static str,
    held: i32,
    count: i32,
    infinite: bool,
    price: i32,
    left: Option<i32>,
    sold: i32,
) -> Lot {
    Lot {
        case,
        held,
        count,
        infinite,
        price,
        left,
        sold,
    }
}

/// When a sell message is answered, the store shall immediately take the count asked into its stock, the seller's purse
/// higher by what it pays and its money lower by that unless -1. [SellItem 0x007EC2C0: the price 0x007EC349, the take
/// 0x007EC37E, 0x007EC40F..0x007EC444; ItemLocation::Remove 0x00761A7F..0x00761AAB]
#[test]
fn a_sale_takes_the_count_for_its_price() {
    const CASES: [Lot; 7] = [
        lot("a part split off", 10, 4, false, 4 * ARROW, Some(6), 4),
        lot("the whole stack goes", 3, 3, false, 3 * ARROW, None, 3),
        lot("over the stack, in full", 3, 5, false, 5 * ARROW, None, 3),
        lot("a count of 0 is one", 3, 0, false, ARROW, None, 3),
        lot("a count of -1 is one", 3, -1, false, ARROW, None, 3),
        lot("infinite, at its stack", 3, 3, true, 3 * ARROW, Some(3), 3),
        lot("infinite, over its stack", 3, 5, true, 5 * ARROW, Some(3), 5),
    ];
    for Lot {
        case,
        held,
        count,
        infinite,
        price,
        left,
        sold,
    } in CASES
    {
        let mut s = paying_store(-1);
        let (store, hero) = (s.store, s.hero);
        let arrows = s.b.give(hero, "arrows", held);
        s.b.w.item_mut(arrows).unwrap().props.infinite = infinite;
        assert_eq!(
            s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, hero, arrows, count)),
            TradeOutcome::completed(sold, price),
            "{case}"
        );
        assert_eq!((s.purse(), s.gold()), (PURSE + price, -1), "{case}");
        assert_eq!(s.held(store), [("arrows".to_owned(), sold)], "{case}");
        match left {
            Some(n) => assert_eq!((s.b.owner(arrows), stack(&s, arrows)), (hero, n), "{case}"),
            None => assert_eq!(
                (s.b.owner(arrows), s.b.w.backpack(store)),
                (store, &[arrows][..]),
                "{case}"
            ),
        }
    }
    let mut s = paying_store(500);
    let (store, hero) = (s.store, s.hero);
    let arrows = s.b.give(hero, "arrows", 2);
    assert_eq!(
        s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, hero, arrows, 2)),
        TradeOutcome::completed(2, 2 * ARROW)
    );
    assert_eq!(
        (s.gold(), s.purse()),
        (500 - 2 * ARROW, PURSE + 2 * ARROW),
        "a store's money falls"
    );
    let mut s = scene(stock_of(&[], |_| {}));
    let (store, hero) = (s.store, s.hero);
    for _ in 0..FULL {
        s.b.give(store, "sword", 1);
    }
    let sword = s.b.give(hero, "sword", 1);
    assert!(
        s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, hero, sword, 1))
            .is_ok(),
        "a stock of a full pack's count still takes one"
    );
    assert_eq!(s.held(store).len(), FULL + 1);
}

/// When the store takes an item, the store shall immediately mark it Sold, or Unmarked if it was marked Bought.
/// [SellItem 0x007EC3AF..0x007EC3BA]
#[test]
fn a_sold_item_is_marked_sold_unless_it_was_bought_in_this_visit() {
    use StoreMark::{Bought, Sold, Unmarked};
    for (was, now) in [(Unmarked, Sold), (Bought, Unmarked), (Sold, Sold)] {
        for (lot, count) in [("a part", 4), ("the item itself", 10)] {
            let mut s = paying_store(-1);
            let (store, hero) = (s.store, s.hero);
            let arrows = s.b.give(hero, "arrows", 10);
            set_mark(&mut s.b.w, arrows, was);
            assert!(
                s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, hero, arrows, count))
                    .is_ok(),
                "{lot}, {was:?}"
            );
            assert_eq!(mark(&s, s.b.w.backpack(store)[0]), now, "{lot}, {was:?}");
        }
    }
}

/// When the store takes an item it sold in this visit, the store shall immediately merge it, unmarked, onto its like in
/// the stock. [SellItem 0x007EC3B4, the mark set before the move; CCItem::CanStack 0x00755A70, 0x00755AD2]
#[test]
fn an_item_bought_and_sold_back_merges_into_the_stock() {
    let mut s = scene(stock_of(&[("arrows", 20, false)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let arrows = s.b.w.backpack(store)[0];
    assert!(
        s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, arrows, 8))
            .is_ok()
    );
    let bought = s.b.w.backpack(hero)[0];
    assert_eq!(
        s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, hero, bought, 3)),
        TradeOutcome::completed(3, 3 * ARROW_CHARGED),
        "paid at MarkUp"
    );
    assert_eq!(stack(&s, bought), 5);
    assert_eq!(s.held(store), [("arrows".to_owned(), 15)]);
}

/// When the store pays for a sale, the store shall immediately pay the message's creature, not the item's holder.
/// [SellItem 0x007EC424..0x007EC444; HandleMessage_SellItemMessage 0x007EC838, 0x007EC8A0]
#[test]
fn a_sale_pays_the_messages_creature() {
    let mut s = paying_store(-1);
    let (store, hero) = (s.store, s.hero);
    let area = s.b.w.place(hero).unwrap().area;
    let other = s.b.w.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
    s.b.w.set_money(other, 0);
    let arrows = s.b.give(other, "arrows", 2);
    assert_eq!(
        s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, hero, arrows, 2)),
        TradeOutcome::completed(2, 2 * ARROW)
    );
    assert_eq!((s.purse(), s.b.w.money(other)), (PURSE + 2 * ARROW, 0), "one sale");
    let made = swords(&mut s, other, &[7.0, 7.0]);
    assert!(
        s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, hero, made[0], 2))
            .is_ok()
    );
    assert_eq!(
        (s.purse(), s.b.w.money(other)),
        (PURSE + 2 * ARROW + 2 * SWORD_COST, 0),
        "a walk"
    );
    assert!(s.b.w.backpack(other).is_empty(), "the walk is over the holder's pack");
}

/// If the store will not buy the item for the price of the count asked, then the store shall immediately answer
/// WillNotBuy and change nothing. [SellItem 0x007EC329..0x007EC330, the price of the count as it came 0x007EC349;
/// HandleMessage_SellItemMessage 0x007EC8A8]
#[test]
fn a_sale_the_store_will_not_buy_changes_nothing() {
    let cases = [
        ("a sword in WillNotBuy", vec![2], -1, "sword", 1, 1),
        ("arrows in WillNotBuy", vec![27], -1, "arrows", 3, 3),
        ("5 of 3 over a limit of 40", vec![], 40, "arrows", 3, 5),
    ];
    for (case, not, most, resref, n, count) in cases {
        let mut s = scene(stock_of(&[], |d| {
            d.will_not_buy = not;
            d.markdown = Some(100);
            d.money = Some(500);
            d.max_buy_price = Some(most);
        }));
        let (store, hero) = (s.store, s.hero);
        let item = s.b.give(hero, resref, n);
        assert_eq!(
            s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, hero, item, count)),
            TradeOutcome::refused(Refused::WillNotBuy),
            "{case}"
        );
        assert_eq!((s.purse(), s.gold()), (PURSE, 500), "{case}");
        assert_eq!(s.held(hero), [(resref.to_owned(), n)], "{case}");
        assert!(s.held(store).is_empty(), "{case}");
        assert_eq!(mark(&s, item), StoreMark::Unmarked, "{case}");
    }
}

/// If a sell message names no creature or no item, then the store shall immediately refuse it and change nothing.
/// [HandleMessage_SellItemMessage 0x007EC79D, 0x007EC883; SellItem 0x007EC319]
#[test]
fn a_sell_message_without_its_creature_or_its_item_changes_nothing() {
    let mut s = paying_store(500);
    let (store, hero) = (s.store, s.hero);
    let arrows = s.b.give(hero, "arrows", 3);
    let cases = [("no creature", 0x7fff_0001, arrows), ("no item", hero, 987_654)];
    for (case, seller, item) in cases {
        assert!(
            s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, seller, item, 1))
                .is_err(),
            "{case}"
        );
        assert_eq!((s.purse(), s.gold()), (PURSE, 500), "{case}");
        assert_eq!(s.held(hero), [("arrows".to_owned(), 3)], "{case}");
        assert!(s.held(store).is_empty(), "{case}");
    }
    assert!(
        s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, hero, arrows, 1))
            .is_ok(),
        "the same message with both"
    );
}

/// When a sell message asks more than 1 of an item that does not stack, the store shall immediately take its group's
/// items one at a time, from a copy of the holder's pack's start, until the count.
/// [HandleMessage_SellItemMessage 0x007EC7A3, 0x007EC7E1..0x007EC85D; ListItemLocation::CreateIterator 0x007CA500,
/// 0x007644DE]
#[test]
fn a_count_of_unstackable_items_is_sold_one_at_a_time_from_the_packs_start() {
    struct Walk {
        case: &'static str,
        groups: Vec<f32>,
        named: usize,
        count: i32,
        sold: usize,
    }
    let walk = |case, groups, named, count, sold| Walk {
        case,
        groups,
        named,
        count,
        sold,
    };
    let cases = [
        walk("from the start", vec![7.0, 9.0, 7.0, 7.0], 3, 2, 2),
        walk("over a copy", vec![7.0; 4], 0, 4, 4),
        walk("over the group", vec![7.0, 7.0], 0, 5, 2),
        walk("one is the named", vec![7.0, 7.0], 1, 1, 1),
    ];
    for Walk {
        case,
        groups,
        named,
        count,
        sold,
    } in cases
    {
        let mut s = paying_store(-1);
        let (store, hero) = (s.store, s.hero);
        let made = swords(&mut s, hero, &groups);
        let list = s.b.w.backpack(hero).to_vec();
        let group = groups[named];
        let named = made[named];
        assert!(
            s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, hero, named, count))
                .is_ok(),
            "{case}"
        );
        let want: Vec<u32> = if count == 1 {
            vec![named]
        } else {
            list.iter()
                .copied()
                .filter(|i| groups[made.iter().position(|m| m == i).unwrap()] == group)
                .take(sold)
                .collect()
        };
        assert_eq!(sorted(s.b.w.backpack(store).to_vec()), sorted(want.clone()), "{case}");
        let kept: Vec<u32> = list.iter().copied().filter(|i| !want.contains(i)).collect();
        assert_eq!(s.b.w.backpack(hero), kept, "{case}");
        assert_eq!(s.purse(), PURSE + sold as i32 * SWORD_COST, "{case}");
    }
    let mut s = paying_store(-1);
    let (store, hero) = (s.store, s.hero);
    let arrows = s.b.give(hero, "arrows", 10);
    assert!(
        s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, hero, arrows, 4))
            .is_ok(),
        "a stacking item: one sale of a part"
    );
    assert_eq!(
        (s.held(store), s.held(hero)),
        (vec![("arrows".to_owned(), 4)], vec![("arrows".to_owned(), 6)])
    );
}

/// A zero group loaded before the end of a pack must stay ungrouped. Giving it the
/// next group number would sell both swords when SellItemMessage (0x007EC740)
/// walks the pack from its start for two potions.
#[test]
fn a_group_sale_leaves_an_earlier_ungrouped_pair_alone() {
    let mut s = paying_store(500);
    let (store, hero) = (s.store, s.hero);
    let first = swords(&mut s, hero, &[0.0])[0];
    let arrows = s.b.give(hero, "arrows", 10);
    let second = s.b.give(hero, "sword", 1);
    let potions = s.b.give(hero, "potion", 2);
    let sale = s.b.with(|f| trade::sell(&mut f.game, store, hero, potions, 2));
    assert_eq!(sale, TradeOutcome::completed(2, 200));
    assert_eq!(s.b.w.backpack(hero), [second, first, arrows]);
    assert_eq!(s.held(store), [("potion".into(), 1), ("potion".into(), 1)]);
    assert_eq!((s.purse(), s.gold()), (PURSE + 200, 300));
}

/// If a sale in a sell message's walk is refused, then the store shall immediately end the walk refused, those sold
/// before it kept. [HandleMessage_SellItemMessage 0x007EC840]
#[test]
fn a_refusal_ends_a_sell_messages_walk() {
    // 10 copper pays for one sword of 7, not a second.
    let mut s = paying_store(10);
    let (store, hero) = (s.store, s.hero);
    let made = swords(&mut s, hero, &[7.0, 7.0, 7.0]);
    let list = s.b.w.backpack(hero).to_vec();
    assert_eq!(
        s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, hero, made[0], 3)),
        TradeOutcome::stopped(1, SWORD_COST, Refused::WillNotBuy)
    );
    assert_eq!(s.b.w.backpack(store), [list[0]]);
    assert_eq!(s.b.w.backpack(hero), &list[1..]);
    assert_eq!((s.gold(), s.purse()), (10 - SWORD_COST, PURSE + SWORD_COST));
}

/// WillBuy checks the base-item lists and price limits without testing plot, droppable or
/// stealable flags. The message may offer an item the movie omits.
/// [0x007EBD00..0x007EBDAC; SellItem removal 0x007EC37E, move 0x007EC3D7]
#[test]
fn a_sale_does_not_filter_plot_or_loot_flags() {
    for plot in [false, true] {
        for stealable in [false, true] {
            let mut s = paying_store(-1);
            let (store, hero) = (s.store, s.hero);
            let sword = s.b.give(hero, "sword", 1);
            let item = s.b.w.item_mut(sword).unwrap();
            item.plot = plot;
            item.droppable = false;
            item.stealable = stealable;
            item.irremovable = true;
            assert_eq!(
                s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, hero, sword, 1)),
                TradeOutcome::completed(1, SWORD_COST)
            );
            assert_eq!(s.b.owner(sword), store);
            assert_eq!(mark(&s, sword), StoreMark::Sold);
            assert_eq!(s.purse(), PURSE + SWORD_COST);
        }
    }
}

/// The handler keeps each completed sale when walking a group; copper totals use the same
/// 32-bit arithmetic as Money::Add, including overflow. [0x007EC838..0x007EC848;
/// Money::Add 0x007C9FF8; SellItem payout 0x007EC444]
#[test]
fn a_group_sale_wraps_the_total_copper_received() {
    let mut s = paying_store(-1);
    let (store, hero) = (s.store, s.hero);
    let made = swords(&mut s, hero, &[7.0, 7.0]);
    for &sword in &made {
        s.b.w.item_mut(sword).unwrap().value = 1_500_000_000;
    }
    assert_eq!(
        s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, hero, made[0], 2)),
        TradeOutcome::completed(2, -1_294_967_296)
    );
    assert_eq!(s.purse(), PURSE.wrapping_add(-1_294_967_296));
    assert_eq!(s.b.w.backpack(store).len(), 2);
}

#[test]
fn selling_multiple_non_stackable_items_counts_each_lot_as_one_regardless_of_stack() {
    let mut s = paying_store(-1);
    let (store, hero) = (s.store, s.hero);
    let made = swords(&mut s, hero, &[7.0, 7.0, 7.0]);
    for &id in &made {
        s.b.w.item_mut(id).unwrap().stack = 0;
    }
    assert_eq!(
        s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, hero, made[0], 2)),
        TradeOutcome::completed(2, 2 * SWORD_COST)
    );
    assert_eq!(s.b.w.backpack(store).len(), 2);
    assert_eq!(s.b.w.backpack(hero).len(), 1);
    assert_eq!(s.purse(), PURSE + 2 * SWORD_COST);
}
