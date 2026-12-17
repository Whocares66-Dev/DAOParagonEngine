//! The store's requirements (the store as the exe has it, GOG 1.05), each the description of the one test that checks
//! it, a file a mechanism under `contract_tests/`: the prices and what the store buys, a purchase, a sale, the visit,
//! and the store's records (the script commands, the save, the load). A test trades as the screen's messages do
//! ([`buy`], [`sell`], [`close`]) or as a script does, and reads what a script, the player, the interface or a save is
//! given.
//!
//! Each requirement is in the crate's form ([contract tests](crate#contract-tests)). A price is an integer and the rest
//! are memberships and counts, so every requirement here is exact. The area's open list is the items' contract file's
//! head (crates/core/src/game/items/contract_tests.rs).

use super::visit::{close, open};
use super::*;
use crate::game::items::contract_tests::{Scene, scene, sorted, stock_of};

mod buy;
mod prices;
mod records;
mod sell;
mod visit;

/// The sword's cost (the items bench's `StoreTables`): 7, it stacks with nothing; the arrows cost 11 and stack to 99;
/// the potion costs 100.
const SWORD_COST: i32 = 7;
/// The template's percentages unless a test sets them (the items bench's `stock_of`): MarkUp 150, MarkDown 25. So the
/// store charges 10 for a sword, 16 an arrow and 150 a potion, and pays 1 for a sword and 2 an arrow.
const SWORD_CHARGED: i32 = 10;
const ARROW_CHARGED: i32 = 16;
const POTION_CHARGED: i32 = 150;
/// The hero's purse in every scene (the items bench's `scene`).
const PURSE: i32 = 1000;
/// The size of a backpack, so a pack of this many swords is full.
const FULL: usize = crate::game::items::loot::BACKPACK_MAX;

#[test]
fn selectable_counts_price_only_the_units_available_in_each_stack() {
    let mut s = scene(stock_of(&[("arrows", 3, false)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let stock = s.b.w.backpack(store)[0];
    let held = s.b.give(hero, "arrows", 1);
    let sword = s.b.give(hero, "sword", 1);
    s.b.with(|f| {
        assert_eq!(trade::selectable_count(&f.game, sword, 2), 2);
        assert_eq!(trade::selectable_count(&f.game, stock, 2), 2);
        let sale = trade::selectable_count(&f.game, held, 99);
        assert_eq!(
            trade::sell(&mut f.game, store, hero, held, sale),
            trade::TradeOutcome::completed(1, 2)
        );
        let purchase = trade::selectable_count(&f.game, stock, 99);
        assert_eq!(
            trade::buy(&mut f.game, store, hero, stock, purchase),
            trade::TradeOutcome::completed(3, 3 * ARROW_CHARGED)
        );
    });
    assert_eq!(s.purse(), PURSE + 2 - 3 * ARROW_CHARGED);

    let mut s = scene(stock_of(&[("arrows", 1, true)], |_| {}));
    let endless = s.b.w.backpack(s.store)[0];
    s.b.with(|f| assert_eq!(trade::selectable_count(&f.game, endless, 99), 99));
}

#[test]
fn store_selections_follow_the_item_after_each_trade() {
    use trade::TradeOutcome;
    let mut s = paying_store(500);
    // The regular price fixture trades as a standalone creature. Use the active party here.
    s.hero = s.b.w.hero();
    s.b.w.set_money(s.hero, PURSE);
    let (store, hero, party) = (s.store, s.hero, s.b.w.party());
    let swords = swords(&mut s, party, &[7.0, 7.0]);
    let quest = s.b.give(party, "potion", 1);
    s.b.w.item_mut(quest).unwrap().plot = true;
    let missing = TradeOutcome::refused(Refused::Missing);
    s.b.with(|f| {
        assert_eq!(trade::sell_selected(&mut f.game, store, hero, quest, 1), missing);
        assert_eq!(trade::buy_selected(&mut f.game, store, hero, swords[0], 1), missing);
        assert_eq!(
            trade::sell_selected(&mut f.game, store, hero, swords[0], 99),
            TradeOutcome::completed(2, 2 * SWORD_COST)
        );
    });
    let stock = s.b.w.backpack(store).to_vec();
    assert_eq!(sorted(stock.clone()), sorted(swords.clone()));
    for &item in &swords {
        assert_eq!(
            s.b.with(|f| trade::sell_selected(&mut f.game, store, hero, item, 99)),
            missing
        );
    }
    assert_eq!(s.b.w.backpack(store), stock);
    assert_eq!(s.b.w.backpack(party), [quest]);
    assert_eq!((s.purse(), s.gold()), (PURSE + 2 * SWORD_COST, 500 - 2 * SWORD_COST));
    s.b.with(|f| {
        assert_eq!(
            trade::buy_selected(&mut f.game, store, hero, swords[0], 1),
            TradeOutcome::completed(1, SWORD_COST)
        );
        assert_eq!(trade::buy_selected(&mut f.game, store, hero, swords[0], 1), missing);
    });
    assert_eq!(s.b.w.backpack(store), [swords[1]]);
    assert_eq!(s.b.w.party_backpack(), [swords[0]]);
    assert_eq!((s.purse(), s.gold()), (PURSE + SWORD_COST, 500 - SWORD_COST));
}

fn mark(s: &Scene, item: u32) -> StoreMark {
    mark_of(&s.b.w, item)
}

/// An item's stack, 1 for one of no stack.
fn stack(s: &Scene, item: u32) -> i32 {
    s.b.w.item(item).map_or(1, |i| i.stack.max(1))
}

/// A separate stack made in `to`, under the no-merge flag, so it joins no stack already there.
fn make(s: &mut Scene, resref: &str, to: u32, n: i32) -> u32 {
    s.b.with(|f| {
        crate::game::items::inventory::with_flags(&mut f.game, crate::game::items::NO_MERGE, |f| {
            crate::game::items::inventory::create_items(f, resref, to, n, "", true)
        })
    })
}

/// The hero's backpack filled with swords.
fn fill_pack(s: &mut Scene) {
    let hero = s.hero;
    for _ in 0..FULL {
        s.b.give(hero, "sword", 1);
    }
}

/// The stock given stacking groups (+0x600), in list order.
fn grouped(s: &mut Scene, groups: &[f32]) -> Vec<u32> {
    let items = s.b.w.backpack(s.store).to_vec();
    for (i, g) in items.iter().zip(groups) {
        s.b.w.item_mut(*i).unwrap().props.stacking_group = *g;
    }
    items
}

/// Swords made in `who`'s backpack in order, each in the stacking group given.
fn swords(s: &mut Scene, who: u32, groups: &[f32]) -> Vec<u32> {
    groups
        .iter()
        .map(|g| {
            let sword = s.b.give(who, "sword", 1);
            s.b.w.item_mut(sword).unwrap().props.stacking_group = *g;
            sword
        })
        .collect()
}

/// A store paying an item's value (MarkDown 100), with the money given, and nothing in stock.
fn paying_store(gold: i32) -> Scene {
    scene(stock_of(&[], |d| {
        d.markdown = Some(100);
        d.money = Some(gold);
    }))
}
