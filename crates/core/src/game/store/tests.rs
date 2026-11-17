//! The store's rules asked case by case through its interface: the trade's two messages, the visit's close and the
//! store's terms.

use super::trade::{buy, sell};
use super::visit::close;
use super::*;
use crate::scripting::commands::items::store_tests_support::tests::{Scene, scene, stock_of};

/// An item's mark as the movie reads it: 0, 1 bought, 2 sold.
fn trade_of(world: &World, item: u32) -> i32 {
    mark_of(world, item).flag()
}

/// An item given the mark the movie reads as `flag`.
fn set_trade(world: &mut World, item: u32, flag: i32) {
    let mark = match flag {
        1 => StoreMark::Bought,
        2 => StoreMark::Sold,
        _ => StoreMark::Unmarked,
    };
    set_mark(world, item, mark);
}

/// An item's stack, 1 for one of no stack.
fn stack(world: &World, item: u32) -> i32 {
    world
        .get(item)
        .and_then(|o| o.item.as_ref())
        .map_or(1, |i| i.stack.max(1))
}
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::state::object::ObjectType;

#[test]
fn a_store_with_ninety_six_items_still_takes_a_sale() {
    let mut s = scene(stock_of(&[], |_| {}));
    let (store, hero) = (s.store, s.hero);
    for _ in 0..crate::game::items::loot::BACKPACK_MAX {
        s.with(|f| f.create_items("sword", store, 1, "", true));
    }
    let sword = s.with(|f| f.create_items("sword", hero, 1, "", true));
    assert!(s.with(|f| sell(f, store, hero, sword, 1)).is_ok());
    assert_eq!(s.held(store).len(), crate::game::items::loot::BACKPACK_MAX + 1);
}

#[test]
fn prices_follow_the_trade_state_and_truncate_before_the_count() {
    let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
    let sword = s.world.get(s.store).unwrap().inventory[0];
    // trunc(1.5 * 7) = 10, trunc(0.25 * 7) = 1, and a count of 0 is one.
    assert_eq!(charges(&s.world, s.store, sword, 3), 30);
    assert_eq!(pays(&s.world, s.store, sword, 3), 3);
    assert_eq!(pays(&s.world, s.store, sword, 0), 1);
    // Bought from a store: it sells back at the mark-up; sold to one: it buys back at the mark-down.
    set_trade(&mut s.world, sword, 1);
    assert_eq!(pays(&s.world, s.store, sword, 1), 10);
    set_trade(&mut s.world, sword, 2);
    assert_eq!(charges(&s.world, s.store, sword, 1), 1);
    assert_eq!(marks(&s.world, s.store), (150, 25));
    assert_eq!(marks(&s.world, s.hero), (100, 100));
}

#[test]
fn a_purchase_and_a_sale_move_the_item_and_the_money() {
    let mut s = scene(stock_of(&[("sword", 1, false)], |d| d.money = Some(500)));
    let (store, hero) = (s.store, s.hero);
    let sword = s.world.get(store).unwrap().inventory[0];
    assert_eq!(s.with(|f| buy(f, store, hero, sword, 1)), Ok(10));
    assert_eq!((s.purse(), s.gold()), (990, 510));
    assert!(s.held(store).is_empty());
    assert_eq!(s.held(hero), [("sword".to_owned(), 1)]);
    assert_eq!(trade_of(&s.world, sword), 1);
    // It goes back at what was paid (the mark-up), as its state says.
    assert_eq!(s.with(|f| sell(f, store, hero, sword, 1)), Ok(10));
    assert_eq!((s.purse(), s.gold()), (1000, 500));
    assert_eq!(trade_of(&s.world, sword), 0);
    // Sold again it is the store's to sell at the mark-down's price: state 2 buys back cheaply.
    assert_eq!(s.with(|f| buy(f, store, hero, sword, 1)), Ok(10));
    assert_eq!(s.with(|f| sell(f, store, hero, sword, 1)), Ok(10));
}

#[test]
fn closing_the_store_clears_the_trade_state_and_merges_what_was_sold() {
    let mut s = scene(stock_of(&[("potion", 1, false)], |d| d.money = Some(500)));
    let (store, hero) = (s.store, s.hero);
    let potion = s.with(|f| f.create_items("potion", hero, 1, "", true));
    assert!(s.with(|f| sell(f, store, hero, potion, 1)).is_ok());
    assert_eq!(trade_of(&s.world, potion), 2);
    let (events, flags) = (s.world.pending_events().len(), s.world.inventory_flags);
    s.world.interface.store = Some(store);
    s.with(close);
    // 0x007ECB09: the removes and adds run with the flags |= 6, no inventory events and no alert, and the flags are put back.
    assert_eq!(
        s.world.pending_events().len(),
        events,
        "no INVENTORY_REMOVED or INVENTORY_ADDED"
    );
    assert_eq!(s.world.inventory_flags, flags);
    assert_eq!(trade_of(&s.world, potion), 0);
    // The sold potion was taken out and added again, so it stacks with the store's own if the base item allows.
    assert_eq!(s.world.backpack(store).len(), s.held(store).len());
    for i in s.world.backpack(store) {
        assert_eq!(trade_of(&s.world, *i), 0);
    }
}

/// 0x00729878-0x0072989D: the close sends CloseStoreMessage to the bound store, whose handler clears the trade states and
/// merges what was sold into the store's stacks.
#[test]
fn close_sends_close_store_message_to_the_bound_store() {
    let mut s = scene(stock_of(&[("arrows", 10, false)], |d| d.money = Some(500)));
    let (store, hero) = (s.store, s.hero);
    let arrows = s.with(|f| f.create_items("arrows", hero, 5, "", true));
    assert!(s.with(|f| sell(f, store, hero, arrows, 5)).is_ok());
    s.world.interface.store = Some(store);
    s.with(close);
    for i in s.world.backpack(store) {
        assert_eq!(trade_of(&s.world, *i), 0);
    }
    // The five sold arrows, added again, join the store's own ten.
    assert_eq!(s.held(store), vec![("arrows".to_string(), 15)]);
}

/// A scene with the party (`GetParty()`+0x20C, whose backpack the close walks) made.
fn party_scene(template: StoreTemplate) -> (Scene, u32) {
    let mut s = scene(template);
    s.world.create_party();
    let party = s.world.party();
    (s, party)
}

/// A separate stack made in `to`, under the no-merge flag, so it joins no stack already there.
fn make(s: &mut Scene, resref: &str, to: u32, n: i32) -> u32 {
    s.with(|f| {
        f.with_flags(crate::game::items::NO_MERGE, |f| {
            f.create_items(resref, to, n, "", true)
        })
    })
}

fn state(s: &Scene, item: u32) -> i32 {
    trade_of(&s.world, item)
}

fn put_state(s: &mut Scene, item: u32, v: i32) {
    set_trade(&mut s.world, item, v);
}

/// 0x007EC9B5-0x007EC9C5: each store item's trade state is set to 0 (slot +0x54 with 0), whatever it was.
#[test]
fn close_store_clears_every_store_items_trade_state() {
    let (mut s, _) = party_scene(stock_of(
        &[("sword", 1, false), ("potion", 1, false), ("arrows", 3, false)],
        |_| {},
    ));
    let items = s.world.backpack(s.store).to_vec();
    for (i, v) in items.iter().zip([0, 1, 2]) {
        put_state(&mut s, *i, v);
    }
    let store = s.store;
    s.world.interface.store = Some(store);
    s.with(close);
    for i in s.world.backpack(store) {
        assert_eq!(state(&s, *i), 0);
    }
}

/// 0x007ECACA-0x007ECAD6: each item in the party's backpack has its trade state set to 0.
#[test]
fn close_store_clears_every_party_items_trade_state() {
    let (mut s, party) = party_scene(stock_of(&[], |_| {}));
    let sword = make(&mut s, "sword", party, 1);
    let potion = make(&mut s, "potion", party, 1);
    let arrows = make(&mut s, "arrows", party, 3);
    put_state(&mut s, sword, 1);
    put_state(&mut s, potion, 2);
    put_state(&mut s, arrows, 0);
    let store = s.store;
    s.world.interface.store = Some(store);
    s.with(close);
    for i in s.world.backpack(party) {
        assert_eq!(state(&s, *i), 0);
    }
}

/// 0x007EC976, 0x007ECDCE, 0x007ECE33: a store item in state 2 (sold) is taken out and added back into the store, where it
/// merges with the store's matching stack.
#[test]
fn close_store_re_adds_a_sold_item_to_the_store_and_merges_it() {
    let (mut s, _) = party_scene(stock_of(&[("arrows", 10, false)], |_| {}));
    let store = s.store;
    let own = s.world_first(store);
    let sold = make(&mut s, "arrows", store, 5);
    put_state(&mut s, sold, 2);
    s.world.interface.store = Some(store);
    s.with(close);
    assert_eq!(s.held(store), vec![("arrows".to_string(), 15)]);
    assert_eq!(s.world.backpack(store), [own]);
}

/// 0x007ECA4E, 0x007ECCE6, 0x007ECD6D: a party item in state 1 (bought) is taken out and added back into the party's
/// backpack, where it merges with the party's matching stack.
#[test]
fn close_store_re_adds_a_bought_item_to_the_party_and_merges_it() {
    let (mut s, party) = party_scene(stock_of(&[], |_| {}));
    let own = make(&mut s, "arrows", party, 10);
    let bought = make(&mut s, "arrows", party, 5);
    put_state(&mut s, bought, 1);
    let store = s.store;
    s.world.interface.store = Some(store);
    s.with(close);
    assert_eq!(s.held(party), vec![("arrows".to_string(), 15)]);
    assert_eq!(s.world.backpack(party), [own]);
}

/// 0x007EC979, 0x007ECA51: only state 2 in the store and state 1 in the party are moved; a store item in state 1 and a
/// party item in state 2 stay as separate stacks, only cleared.
#[test]
fn close_store_moves_only_the_stores_sold_and_the_partys_bought() {
    let (mut s, party) = party_scene(stock_of(&[("arrows", 10, false)], |_| {}));
    let store = s.store;
    let in_store = make(&mut s, "arrows", store, 5);
    put_state(&mut s, in_store, 1);
    let own = make(&mut s, "arrows", party, 10);
    let in_party = make(&mut s, "arrows", party, 5);
    put_state(&mut s, in_party, 2);
    s.world.interface.store = Some(store);
    s.with(close);
    assert_eq!(
        s.world.backpack(store).len(),
        2,
        "the store's state-1 stack is not merged"
    );
    assert!(s.world.backpack(store).contains(&in_store));
    // Neither party stack is moved, so the backpack keeps its own order; only that both are still there is pinned.
    let pack = s.world.backpack(party);
    assert_eq!(pack.len(), 2, "the party's state-2 stack is not merged");
    assert!(pack.contains(&own) && pack.contains(&in_party));
    assert_eq!((state(&s, in_store), state(&s, in_party)), (0, 0));
}

/// 0x007ECCC5 then 0x007ECD12, 0x007ECDA0 then 0x007ECDF0: both groups are handled, each back into its own holder, and
/// within a group every item is out before any comes back: two bought stacks both end in the party's untraded stack.
#[test]
fn close_store_re_adds_both_groups_each_into_its_own_holder() {
    let (mut s, party) = party_scene(stock_of(&[("arrows", 10, false)], |_| {}));
    let store = s.store;
    let shelf = s.world_first(store);
    let sold = make(&mut s, "arrows", store, 4);
    put_state(&mut s, sold, 2);
    let a = make(&mut s, "arrows", party, 5);
    let b = make(&mut s, "arrows", party, 5);
    let own = make(&mut s, "arrows", party, 10);
    put_state(&mut s, a, 1);
    put_state(&mut s, b, 1);
    s.world.interface.store = Some(store);
    s.with(close);
    assert_eq!(s.world.backpack(party), [own]);
    assert_eq!(s.held(party), vec![("arrows".to_string(), 20)]);
    assert_eq!(s.world.backpack(store), [shelf]);
    assert_eq!(s.held(store), vec![("arrows".to_string(), 14)]);
}

/// 0x007ECB06-0x007ECB09: the removes and adds run with the flags |= 6 : no inventory events.
#[test]
fn close_store_raises_no_inventory_events() {
    let (mut s, party) = party_scene(stock_of(&[("arrows", 10, false)], |_| {}));
    let store = s.store;
    let sold = make(&mut s, "arrows", store, 4);
    put_state(&mut s, sold, 2);
    let bought = make(&mut s, "arrows", party, 5);
    put_state(&mut s, bought, 1);
    let events = s.world.pending_events().len();
    s.world.interface.store = Some(store);
    s.with(close);
    assert_eq!(s.world.pending_events().len(), events);
}

/// 0x007ECD23: each add runs with the flags |= 0x10, no can-add check: a bought stack merged in part into a full backpack
/// still has its rest placed.
#[test]
fn close_store_places_the_rest_of_a_partial_merge_into_a_full_pack() {
    let (mut s, party) = party_scene(stock_of(&[], |_| {}));
    let own = make(&mut s, "arrows", party, 95);
    let bought = make(&mut s, "arrows", party, 10);
    put_state(&mut s, bought, 1);
    s.world.set_max_slots(party, 1);
    let store = s.store;
    s.world.interface.store = Some(store);
    s.with(close);
    assert_eq!(s.world.backpack(party), [own, bought]);
    assert_eq!(
        s.held(party),
        vec![("arrows".to_string(), 99), ("arrows".to_string(), 6)]
    );
}

/// 0x007ECB02 saved, 0x007ECEB8 restored: the global inventory flags are as before once the close returns.
#[test]
fn close_store_restores_the_inventory_flags() {
    let (mut s, party) = party_scene(stock_of(&[("arrows", 10, false)], |_| {}));
    let bought = make(&mut s, "arrows", party, 5);
    put_state(&mut s, bought, 1);
    s.world.inventory_flags = 0x1;
    let store = s.store;
    s.world.interface.store = Some(store);
    s.with(close);
    assert_eq!(s.world.inventory_flags, 0x1);
}

/// 0x007ECCCE, 0x007ECD1D, 0x007ECDB3, 0x007ECDFB: with nothing sold or bought no item moves; the states are cleared.
#[test]
fn close_store_with_nothing_traded_moves_nothing() {
    let (mut s, party) = party_scene(stock_of(&[("arrows", 10, false), ("sword", 1, false)], |_| {}));
    let store = s.store;
    let mine = make(&mut s, "arrows", party, 5);
    let (shelf, pack) = (s.world.backpack(store).to_vec(), s.world.backpack(party).to_vec());
    s.world.interface.store = Some(store);
    s.with(close);
    assert_eq!(s.world.backpack(store), shelf);
    assert_eq!(s.world.backpack(party), pack);
    assert_eq!(s.held(party), vec![("arrows".to_string(), 5)]);
    assert_eq!(state(&s, mine), 0);
}

/// 0x007298F4: after the message the `Store` binding is cleared.
#[test]
fn close_clears_the_store_binding() {
    let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
    s.world.interface.store = Some(s.store);
    s.with(close);
    assert_eq!(s.world.interface.store, None);
    assert!(
        s.world.get(s.store).is_some(),
        "the store itself is only let go, not destroyed"
    );
}

/// 0x004D20C6: with nothing bound no message is delivered; the stock keeps its trade states and the clear still leaves
/// nothing bound.
#[test]
fn close_with_nothing_bound_delivers_nothing() {
    let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
    let sword = s.world_first(s.store);
    set_trade(&mut s.world, sword, 2);
    s.world.interface.store = None;
    s.with(close);
    assert_eq!(trade_of(&s.world, sword), 2);
    assert_eq!(s.world.interface.store, None);
}

#[test]
fn a_part_of_a_stack_is_a_copy_that_keeps_the_rest_and_the_properties() {
    let mut s = scene(stock_of(&[("arrows", 20, false)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let arrows = s.world.get(store).unwrap().inventory[0];
    s.world.get_mut(arrows).unwrap().item.as_mut().unwrap().props.properties = vec![5];
    assert_eq!(s.with(|f| buy(f, store, hero, arrows, 8)), Ok(8 * 16));
    // The store keeps 12 in the original item; the buyer has a new item of 8 with the same properties.
    assert_eq!(s.world.get(arrows).unwrap().item.as_ref().unwrap().stack, 12);
    let bought = s.world.backpack(hero)[0];
    assert_ne!(bought, arrows);
    let i = s.world.get(bought).unwrap().item.as_ref().unwrap();
    assert_eq!((i.stack, i.props.properties.clone()), (8, vec![5]));
    // Sold back 3: they were bought from a store, so they go back at the mark-up; the copy of 3 has its state set to 0
    // before the move (0x007EC2C0), which `CanStack` (0x00755A70) compares, so it merges into the store's 12; the
    // buyer's stack is 5.
    assert_eq!(s.with(|f| sell(f, store, hero, bought, 3)), Ok(3 * 16));
    assert_eq!(s.world.get(bought).unwrap().item.as_ref().unwrap().stack, 5);
    assert_eq!(s.held(store), [("arrows".to_owned(), 15)]);
}

#[test]
fn an_infinite_item_gives_one_copy_of_the_whole_count_and_a_failed_buy_destroys_it() {
    let mut s = scene(stock_of(&[("arrows", 1, true)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    s.world.get_mut(hero).unwrap().state.insert("money", 100_000);
    let arrows = s.world.get(store).unwrap().inventory[0];
    // 250 arrows of a base item that stacks to 99: one item of 250, the original untouched (0x00759740).
    assert_eq!(s.with(|f| buy(f, store, hero, arrows, 250)), Ok(250 * 16));
    assert_eq!(s.held(hero), [("arrows".to_owned(), 250)]);
    assert_eq!(s.held(store), [("arrows".to_owned(), 1)]);
    assert!(s.item_infinite(arrows));
    // A finite stack splits only for 0 < n < its stack: n at the stack takes the item itself.
    let finite = s.with(|f| f.create_items("arrows", store, 4, "finite", true));
    assert_eq!(s.with(|f| f.split_off(finite, 4)), None);
    assert_eq!(s.with(|f| f.split_off(finite, 0)), None);
    assert!(s.with(|f| f.split_off(finite, 3)).is_some());
}

/// `HandleMessage_SellItemMessage` 0x007EC740 and `BuyItemMessage` 0x007ED340: a count of several items that do not stack is
/// one of each item of the group, so the count asked is the count that changes hands (and no more, whatever the group holds).
#[test]
fn a_count_of_unstackable_items_changes_hands_one_by_one_up_to_the_count() {
    let mut s = scene(stock_of(
        &[("sword", 1, false), ("sword", 1, false), ("sword", 1, false)],
        |d| {
            d.money = Some(500);
        },
    ));
    let (store, hero) = (s.store, s.hero);
    for i in s.world.get(store).unwrap().inventory.clone() {
        s.world.get_mut(i).unwrap().item.as_mut().unwrap().props.stacking_group = 7.0;
    }
    let first = s.world_first(store);
    assert!(s.with(|f| buy(f, store, hero, first, 2)).is_ok());
    assert_eq!(s.held(hero).len(), 2);
    assert_eq!(s.held(store).len(), 1);
    // Asked for more than the group holds: what there is, and the walk ends well.
    let rest = s.world_first(store);
    assert!(s.with(|f| buy(f, store, hero, rest, 5)).is_ok());
    assert_eq!(s.held(hero).len(), 3);
    // Sold back, two of the three.
    let mine = s.world_first(hero);
    for i in s.world.backpack(hero).to_vec() {
        s.world.get_mut(i).unwrap().item.as_mut().unwrap().props.stacking_group = 9.0;
    }
    assert!(s.with(|f| sell(f, store, hero, mine, 2)).is_ok());
    assert_eq!((s.held(hero).len(), s.held(store).len()), (1, 2));
}

#[test]
fn an_infinite_item_is_bought_as_a_copy_and_stays() {
    let mut s = scene(stock_of(&[("potion", 1, true)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let potion = s.world.get(store).unwrap().inventory[0];
    assert!(s.item_infinite(potion));
    assert_eq!(s.with(|f| buy(f, store, hero, potion, 1)), Ok(150));
    assert_eq!(s.with(|f| buy(f, store, hero, potion, 1)), Ok(150));
    // The store still has it, infinite; the copies are not.
    assert_eq!(s.held(store), [("potion".to_owned(), 1)]);
    assert!(s.item_infinite(potion));
    let copies = s.world.backpack(hero).to_vec();
    assert_eq!(copies.len(), 2);
    assert!(
        copies
            .iter()
            .all(|c| !s.item_infinite(*c) && trade_of(&s.world, *c) == 1)
    );
    assert_eq!(s.purse(), 700);
}

#[test]
fn a_purchase_over_the_purse_is_refused_and_changes_nothing() {
    let mut s = scene(stock_of(&[("arrows", 3, false)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let arrows = s.world.get(store).unwrap().inventory[0];
    s.world.get_mut(hero).unwrap().state.insert("money", 40);
    assert_eq!(s.with(|f| buy(f, store, hero, arrows, 3)), Err(Refused::TooDear));
    assert_eq!((s.purse(), stack(&s.world, arrows)), (40, 3));
    assert_eq!(s.with(|f| buy(f, store, hero, arrows, 2)), Ok(32));
    assert_eq!(s.purse(), 8);
}

/// `Store::BuyItem` (0x007ECF00) prices the count as it came (0x007ECF64), not cut to the stack: 5 of a stack of 3 at 16
/// each costs 80, which a purse of 60 does not cover.
#[test]
fn buy_item_prices_the_uncut_count() {
    let mut s = scene(stock_of(&[("arrows", 3, false)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let arrows = s.world.get(store).unwrap().inventory[0];
    s.world.get_mut(hero).unwrap().state.insert("money", 60);
    assert_eq!(s.with(|f| buy(f, store, hero, arrows, 5)), Err(Refused::TooDear));
    s.world.get_mut(hero).unwrap().state.insert("money", 100);
    assert_eq!(s.with(|f| buy(f, store, hero, arrows, 5)), Ok(80));
    assert!(s.held(store).is_empty());
}

/// `Store::BuyItem` (0x007ECF00) puts a whole stack that did not fit back at the trade state it had (0x007ED0EC).
#[test]
fn buy_item_restores_a_whole_stack_the_backpack_refused() {
    let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    for _ in 0..crate::game::items::loot::BACKPACK_MAX {
        s.with(|f| f.create_items("sword", hero, 1, "", true));
    }
    let sword = s.world.get(store).unwrap().inventory[0];
    set_trade(&mut s.world, sword, 2);
    assert_eq!(s.with(|f| buy(f, store, hero, sword, 1)), Err(Refused::NoRoom));
    assert_eq!(trade_of(&s.world, sword), 2);
    // Moved back into the store (0x007ED107), no money changing hands.
    assert_eq!(s.world.backpack(store), [sword]);
    assert_eq!(s.world.get(sword).unwrap().item.as_ref().unwrap().owner, store);
    assert_eq!(s.purse(), 1000);
    assert_eq!(s.held(hero).len(), crate::game::items::loot::BACKPACK_MAX);
}

/// The store's stock given stacking groups (+0x600), in list order.
fn grouped(s: &mut Scene, groups: &[f32]) -> Vec<u32> {
    let items = s.world.backpack(s.store).to_vec();
    for (i, g) in items.iter().zip(groups) {
        s.world.get_mut(*i).unwrap().item.as_mut().unwrap().props.stacking_group = *g;
    }
    items
}

/// `Store::HandleMessage_BuyItemMessage` (0x007ED391..0x007ED39A): a missing creature refuses, nothing bought.
#[test]
fn buy_item_message_needs_its_creature() {
    let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
    let store = s.store;
    let sword = s.world_first(store);
    assert_eq!(
        s.with(|f| buy(f, store, OBJECT_INVALID, sword, 1)),
        Err(Refused::Missing)
    );
    assert_eq!(
        s.with(|f| buy(f, store, store, sword, 1)),
        Err(Refused::Missing),
        "the store is no creature"
    );
    assert_eq!(s.world.backpack(store), [sword]);
}

/// `Store::HandleMessage_BuyItemMessage` (0x007ED3A2): a missing item refuses, nothing bought.
#[test]
fn buy_item_message_needs_its_item() {
    let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    assert_eq!(s.with(|f| buy(f, store, hero, 99_999, 2)), Err(Refused::Missing));
    assert_eq!(s.held(store).len(), 1);
    assert_eq!(s.purse(), 1000);
}

/// `Store::HandleMessage_BuyItemMessage` (0x007ED3A8..0x007ED4F2): an item that stacks, or a count of one, is one
/// `BuyItem` of the count.
#[test]
fn buy_item_message_buys_a_stack_in_one_purchase_of_the_count() {
    let mut s = scene(stock_of(&[("arrows", 5, false)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let arrows = s.world_first(store);
    assert!(s.with(|f| buy(f, store, hero, arrows, 3)).is_ok());
    assert_eq!(s.held(store), [("arrows".to_owned(), 2)]);
    assert_eq!(s.held(hero), [("arrows".to_owned(), 3)]);
    assert_eq!(s.purse(), 1000 - 3 * 16);
}

/// `Store::HandleMessage_BuyItemMessage` (0x007ED3EB..0x007ED480): the walk is from the list's start, one of each item of
/// the message item's stacking group, the others passed over, until the count is bought.
#[test]
fn buy_item_message_walks_the_group_from_the_lists_start() {
    let mut s = scene(stock_of(
        &[
            ("sword", 1, false),
            ("potion", 1, false),
            ("sword", 1, false),
            ("sword", 1, false),
        ],
        |_| {},
    ));
    let (store, hero) = (s.store, s.hero);
    let items = grouped(&mut s, &[7.0, 8.0, 7.0, 7.0]);
    // The message names the last sword; the first two of the group are bought.
    assert!(s.with(|f| buy(f, store, hero, items[3], 2)).is_ok());
    // Which were bought, wherever the buyer's pack puts them (the move's own rule).
    let mut got = s.world.backpack(hero).to_vec();
    got.sort_unstable();
    let mut want = [items[0], items[2]];
    want.sort_unstable();
    assert_eq!(got, want);
    assert_eq!(s.world.backpack(store), [items[1], items[3]]);
}

/// `Store::HandleMessage_BuyItemMessage` (0x007ED402): a count over what the group holds buys the group and answers true.
#[test]
fn buy_item_message_buys_the_whole_group_for_a_larger_count() {
    let mut s = scene(stock_of(&[("sword", 1, false), ("sword", 1, false)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let items = grouped(&mut s, &[7.0, 7.0]);
    assert!(s.with(|f| buy(f, store, hero, items[0], 5)).is_ok());
    assert_eq!(s.world.backpack(hero).len(), 2);
    assert!(s.world.backpack(store).is_empty());
}

/// `Store::HandleMessage_BuyItemMessage` (0x007ED454, 0x007ED4A0..0x007ED4CE): the group's first infinite item is bought
/// one at a time for the rest of the count, and the walk ends there.
#[test]
fn buy_item_message_buys_the_rest_from_an_infinite_item_and_stops() {
    let mut s = scene(stock_of(
        &[("sword", 1, false), ("potion", 1, true), ("arrows", 1, false)],
        |_| {},
    ));
    let (store, hero) = (s.store, s.hero);
    let items = grouped(&mut s, &[7.0, 7.0, 7.0]);
    assert!(s.with(|f| buy(f, store, hero, items[0], 4)).is_ok());
    let names: Vec<String> = s.held(hero).into_iter().map(|(r, _)| r).collect();
    assert_eq!(names, ["sword", "potion", "potion", "potion"]);
    // The arrows after it are not reached; the infinite potion stays.
    assert_eq!(s.world.backpack(store), [items[1], items[2]]);
    assert_eq!(s.purse(), 1000 - 10 - 3 * 150);
}

/// `Store::HandleMessage_BuyItemMessage` (0x007ED478 to 0x007ED4D2): a refused purchase ends the walk with false; those
/// bought before it stay bought.
#[test]
fn buy_item_message_ends_the_walk_at_a_refusal() {
    let mut s = scene(stock_of(
        &[("sword", 1, false), ("sword", 1, false), ("sword", 1, false)],
        |_| {},
    ));
    let (store, hero) = (s.store, s.hero);
    let items = grouped(&mut s, &[7.0, 7.0, 7.0]);
    s.world.get_mut(hero).unwrap().state.insert("money", 15);
    assert_eq!(s.with(|f| buy(f, store, hero, items[0], 3)), Err(Refused::TooDear));
    assert_eq!(s.world.backpack(hero), [items[0]]);
    assert_eq!(s.world.backpack(store), [items[1], items[2]]);
    assert_eq!(s.purse(), 5);
}

/// `Store::HandleMessage_BuyItemMessage` (0x007641D0, `ArrayItemIteratorImpl::Current` 0x00764250): the walk is over a copy
/// of the list taken at its start, so the items bought out of it do not make the walk pass any by.
#[test]
fn buy_item_message_walks_a_copy_of_the_list() {
    let mut s = scene(stock_of(
        &[("sword", 1, false), ("sword", 1, false), ("sword", 1, false)],
        |_| {},
    ));
    let (store, hero) = (s.store, s.hero);
    let items = grouped(&mut s, &[7.0, 7.0, 7.0]);
    assert!(s.with(|f| buy(f, store, hero, items[0], 3)).is_ok());
    // All three, wherever the buyer's pack puts them (the move's own rule).
    let mut got = s.world.backpack(hero).to_vec();
    got.sort_unstable();
    let mut want = items.clone();
    want.sort_unstable();
    assert_eq!(got, want);
    assert!(s.world.backpack(store).is_empty());
}

/// `Store::HandleMessage_BuyItemMessage` (0x007ED3AC, `JLE`): a count of one is not walked: the message's own item is
/// bought, whatever its place in its group.
#[test]
fn buy_item_message_buys_the_named_item_for_a_count_of_one() {
    let mut s = scene(stock_of(&[("sword", 1, false), ("sword", 1, false)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let items = grouped(&mut s, &[7.0, 7.0]);
    assert!(s.with(|f| buy(f, store, hero, items[1], 1)).is_ok());
    assert_eq!(s.world.backpack(hero), [items[1]]);
    assert_eq!(s.world.backpack(store), [items[0]]);
}

/// `Store::HandleMessage_BuyItemMessage` (0x007ED4C6 to 0x007ED4D2): a refusal among the purchases of an infinite item
/// ends them with false; those bought before it stay bought.
#[test]
fn buy_item_message_ends_an_infinite_items_purchases_at_a_refusal() {
    let mut s = scene(stock_of(&[("potion", 1, true)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let potion = s.world_first(store);
    s.world.get_mut(hero).unwrap().state.insert("money", 200);
    assert_eq!(s.with(|f| buy(f, store, hero, potion, 3)), Err(Refused::TooDear));
    assert_eq!(s.held(hero), [("potion".to_owned(), 1)]);
    assert_eq!(s.world.backpack(store), [potion]);
    assert_eq!(s.purse(), 50);
}

/// `Store::BuyItem` (0x007ECF8F, `JG`): only a price above the purse refuses; one equal to it is paid, the purse left at 0.
#[test]
fn buy_item_buys_at_a_price_equal_to_the_purse() {
    let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let sword = s.world_first(store);
    s.world.get_mut(hero).unwrap().state.insert("money", 10);
    assert_eq!(s.with(|f| buy(f, store, hero, sword, 1)), Ok(10));
    assert_eq!(s.purse(), 0);
    assert_eq!(s.world.backpack(hero), [sword]);
}

/// `Store::BuyItem` (0x007ECFD6, `ForScript_RemoveItem`): a count at or over a finite stack takes the item itself, which
/// leaves the store for the buyer.
#[test]
fn buy_item_takes_the_whole_stack_for_a_count_at_or_over_it() {
    for n in [3, 4] {
        let mut s = scene(stock_of(&[("arrows", 3, false)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        let arrows = s.world_first(store);
        assert_eq!(s.with(|f| buy(f, store, hero, arrows, n)), Ok(n * 16), "n {n}");
        assert!(s.world.backpack(store).is_empty(), "n {n}");
        assert_eq!(s.world.backpack(hero), [arrows], "n {n}");
        assert_eq!(stack(&s.world, arrows), 3, "n {n}");
    }
}

/// `Store::BuyItem` (0x007ED025..0x007ED030): the bought item's state is `was != 2`, 0 for an item sold to a store and 1
/// for any other, read off the store's item before the removal.
#[test]
fn buy_item_sets_the_state_to_was_not_two() {
    for (was, now) in [(0, 1), (1, 1), (2, 0)] {
        let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        let sword = s.world_first(store);
        set_trade(&mut s.world, sword, was);
        assert!(s.with(|f| buy(f, store, hero, sword, 1)).is_ok(), "was {was}");
        assert_eq!(trade_of(&s.world, sword), now, "was {was}");
    }
}

/// `Store::BuyItem` (0x007ED07F..0x007ED090): a store whose money is -1 keeps -1; the buyer still pays.
#[test]
fn buy_item_leaves_a_stores_money_of_minus_one() {
    let mut s = scene(stock_of(&[("sword", 1, false)], |d| d.money = Some(-1)));
    let (store, hero) = (s.store, s.hero);
    let sword = s.world_first(store);
    assert_eq!(s.with(|f| buy(f, store, hero, sword, 1)), Ok(10));
    assert_eq!((s.gold(), s.purse()), (-1, 990));
}

/// `Store::BuyItem` (0x007ED0B8..0x007ED0D8): a copy of an infinite item the buyer cannot take is destroyed (slot +0x198);
/// the store keeps its item as it was and no money moves.
#[test]
fn buy_item_destroys_an_infinite_items_copy_the_backpack_refused() {
    let mut s = scene(stock_of(&[("potion", 1, true)], |d| d.money = Some(500)));
    let (store, hero) = (s.store, s.hero);
    for _ in 0..crate::game::items::loot::BACKPACK_MAX {
        s.with(|f| f.create_items("sword", hero, 1, "", true));
    }
    let potion = s.world_first(store);
    assert_eq!(s.with(|f| buy(f, store, hero, potion, 1)), Err(Refused::NoRoom));
    assert_eq!(s.world.backpack(store), [potion]);
    assert!(s.item_infinite(potion));
    assert!(
        s.world
            .backpack(hero)
            .iter()
            .all(|i| s.world.get(*i).unwrap().resref == "sword"),
        "no potion reached the buyer"
    );
    assert_eq!((s.purse(), s.gold()), (1000, 500));
}

/// `Store::BuyItem` (0x007ED0DC..0x007ED107): a part of a finite stack the buyer cannot take gets its state back and moves
/// into the store again, merging onto the stack it was split from.
#[test]
fn buy_item_merges_a_refused_part_back_onto_its_stack() {
    let mut s = scene(stock_of(&[("arrows", 20, false)], |d| d.money = Some(500)));
    let (store, hero) = (s.store, s.hero);
    for _ in 0..crate::game::items::loot::BACKPACK_MAX {
        s.with(|f| f.create_items("sword", hero, 1, "", true));
    }
    let arrows = s.world_first(store);
    assert_eq!(s.with(|f| buy(f, store, hero, arrows, 8)), Err(Refused::NoRoom));
    assert_eq!(s.held(store), [("arrows".to_owned(), 20)]);
    assert_eq!(trade_of(&s.world, s.world_first(store)), 0);
    assert_eq!((s.purse(), s.gold()), (1000, 500));
}

/// `Store::BuyItem` (0x007ECFA2, 0x007ED1D4): the global item flags are or'd with 0x404 for the purchase and put back.
#[test]
fn buy_item_puts_the_inventory_flags_back() {
    let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let sword = s.world_first(store);
    s.world.inventory_flags = crate::game::items::NO_MERGE;
    assert!(s.with(|f| buy(f, store, hero, sword, 1)).is_ok());
    assert_eq!(s.world.inventory_flags, crate::game::items::NO_MERGE);
}

/// `Store::BuyItem` (0x007ED1D4): the flags are put back after a purchase the buyer's backpack refused too, the restore
/// being past the failure's branch.
#[test]
fn buy_item_puts_the_inventory_flags_back_after_a_refused_move() {
    let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    for _ in 0..crate::game::items::loot::BACKPACK_MAX {
        s.with(|f| f.create_items("sword", hero, 1, "", true));
    }
    let sword = s.world_first(store);
    let before = s.world.inventory_flags;
    assert_eq!(s.with(|f| buy(f, store, hero, sword, 1)), Err(Refused::NoRoom));
    assert_eq!(s.world.inventory_flags, before);
}

/// `Store::BuyItem` (0x007ECFA2): the 0x4 of the flags 0x404 holds back the party's "Items received" alert (`CCParty`
/// OnItemAdded 0x006313A0), which an add into the party's inventory without it raises.
#[test]
fn buy_item_raises_no_items_received_alert() {
    let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    crate::game::party::membership::set_follower_state(&mut s.world, hero, 1);
    s.with(|f| f.create_items("arrows", hero, 1, "", true));
    assert!(s.world.interface.items_alert, "an add without 0x4 raises it");
    s.world.interface.items_alert = false;
    s.world.set_money(hero, 1000);
    let sword = s.world_first(store);
    assert_eq!(s.with(|f| buy(f, store, hero, sword, 1)), Ok(10));
    assert!(s.world.backpack(hero).contains(&sword));
    assert!(!s.world.interface.items_alert);
    assert_eq!(s.purse(), 990);
}

/// `Store::BuyItem` (0x007ECF64, 0x007ECFD6): a count under 1 is priced as one (`GetBuyPrice` 0x007EB7D5) and the removal
/// takes the whole item (`ItemLocation::Remove`, the `JLE` at 0x00761AA5; -1 is the stack, 0x00761A94).
#[test]
fn buy_item_of_a_count_under_one_takes_the_whole_item_at_the_price_of_one() {
    for n in [0, -1] {
        let mut s = scene(stock_of(&[("arrows", 3, false)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        let arrows = s.world_first(store);
        assert_eq!(s.with(|f| buy(f, store, hero, arrows, n)), Ok(16), "n {n}");
        assert!(s.world.backpack(store).is_empty(), "n {n}");
        assert_eq!(s.world.backpack(hero), [arrows], "n {n}");
        assert_eq!(stack(&s.world, arrows), 3, "n {n}");
        assert_eq!(s.purse(), 984, "n {n}");
    }
}

/// `Store::HandleMessage_SellItemMessage` (0x007EC740) refuses a message whose creature is missing (0x007EC883).
#[test]
fn sell_item_message_needs_its_creature() {
    let mut s = scene(stock_of(&[], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let sword = s.with(|f| f.create_items("sword", hero, 1, "", true));
    assert_eq!(s.with(|f| sell(f, store, 0x7fff_0001, sword, 1)), Err(Refused::Missing));
    assert!(s.with(|f| sell(f, store, hero, sword, 1)).is_ok());
}

/// `Store::SellItem` (0x007EC329-0x007EC330): a sale WillBuy refuses returns before anything moves.
#[test]
fn a_sale_will_buy_refuses_moves_neither_the_item_nor_the_money() {
    let mut s = scene(stock_of(&[], |d| {
        d.will_not_buy = vec![2];
        d.money = Some(500);
    }));
    let (store, hero) = (s.store, s.hero);
    let sword = s.with(|f| f.create_items("sword", hero, 1, "", true));
    assert_eq!(s.with(|f| sell(f, store, hero, sword, 1)), Err(Refused::WillNotBuy));
    assert_eq!((s.purse(), s.gold()), (1000, 500));
    assert_eq!(s.held(hero), [("sword".to_owned(), 1)]);
    assert!(s.held(store).is_empty());
    assert_eq!(trade_of(&s.world, sword), 0);
}

/// A store paying an item's value (mark-down 100), with the money given, and `n` arrows (worth 11 each) the hero holds.
fn arrows_for_sale(gold: i32, n: i32) -> (Scene, u32) {
    let mut s = scene(stock_of(&[], |d| {
        d.markdown = Some(100);
        d.money = Some(gold);
    }));
    let hero = s.hero;
    let arrows = s.with(|f| f.create_items("arrows", hero, n, "", true));
    (s, arrows)
}

fn owner_of(s: &Scene, item: u32) -> u32 {
    s.world.get(item).unwrap().item.as_ref().unwrap().owner
}

/// `Store::SellItem` (0x007EC319): no item, no sale, and nothing changes.
#[test]
fn sell_item_of_no_item_is_refused_and_changes_nothing() {
    let (mut s, _) = arrows_for_sale(500, 3);
    let (store, hero) = (s.store, s.hero);
    assert!(s.with(|f| sell(f, store, hero, 987_654, 1)).is_err());
    assert_eq!((s.purse(), s.gold()), (1000, 500));
    assert_eq!(s.held(hero), [("arrows".to_owned(), 3)]);
}

/// 0x007EC349: the price is for the count as it came, not cut to the stack: 5 of a stack of 3 are paid as 5, and the
/// limit is checked at that total.
#[test]
fn sell_item_pays_a_count_over_the_stack_in_full() {
    let (mut s, arrows) = arrows_for_sale(-1, 3);
    let (store, hero) = (s.store, s.hero);
    assert_eq!(s.with(|f| sell(f, store, hero, arrows, 5)), Ok(55));
    assert_eq!(s.purse(), 1055);
    assert!(s.held(hero).is_empty());
    assert_eq!(s.held(store), [("arrows".to_owned(), 3)]);
    // A limit of 40 covers the 3 held (33) but not the 5 asked (55).
    let (mut s, arrows) = arrows_for_sale(-1, 3);
    let (store, hero) = (s.store, s.hero);
    get_mut(&mut s.world, store).unwrap().set_max_buy_price(40);
    assert_eq!(s.with(|f| sell(f, store, hero, arrows, 5)), Err(Refused::WillNotBuy));
    assert_eq!(s.held(hero), [("arrows".to_owned(), 3)]);
}

/// GetSellPrice prices a count under 1 as one; `ItemLocation::Remove` (0x00761AA3) takes the whole item for it.
#[test]
fn sell_item_of_a_count_under_one_sells_the_whole_stack_at_one_price() {
    for n in [0, -1] {
        let (mut s, arrows) = arrows_for_sale(-1, 3);
        let (store, hero) = (s.store, s.hero);
        assert_eq!(s.with(|f| sell(f, store, hero, arrows, n)), Ok(11), "count {n}");
        assert!(s.held(hero).is_empty(), "count {n}");
        assert_eq!(s.held(store), [("arrows".to_owned(), 3)], "count {n}");
        assert_eq!(s.purse(), 1011, "count {n}");
    }
}

/// 0x007EC37E -> `ItemLocation::Remove` 0x00761AAB: 0 < n < the stack sells a split-off part; the original stays with the
/// seller, holding the rest.
#[test]
fn sell_item_of_part_of_a_stack_sells_a_split_off_part() {
    let (mut s, arrows) = arrows_for_sale(-1, 10);
    let (store, hero) = (s.store, s.hero);
    assert_eq!(s.with(|f| sell(f, store, hero, arrows, 4)), Ok(44));
    assert_eq!(owner_of(&s, arrows), hero);
    assert_eq!(stack(&s.world, arrows), 6);
    assert_eq!(s.held(store), [("arrows".to_owned(), 4)]);
    assert!(!s.world.backpack(store).contains(&arrows));
}

/// `ItemLocation::Remove` 0x00761A7F to 0x00761A88: an infinite item counts as a stack of 0x7FFFFFFF, so a count at its
/// stack or over it sells a split-off copy of the count and the seller keeps the item as it was.
#[test]
fn sell_item_of_an_infinite_item_sells_a_copy_and_keeps_the_item() {
    for n in [3, 5] {
        let (mut s, arrows) = arrows_for_sale(-1, 3);
        let (store, hero) = (s.store, s.hero);
        s.world.get_mut(arrows).unwrap().item.as_mut().unwrap().props.infinite = true;
        assert_eq!(s.with(|f| sell(f, store, hero, arrows, n)), Ok(11 * n), "count {n}");
        assert_eq!(owner_of(&s, arrows), hero, "count {n}");
        assert_eq!(stack(&s.world, arrows), 3, "count {n}");
        assert_eq!(s.held(hero), [("arrows".to_owned(), 3)], "count {n}");
        assert_eq!(s.held(store), [("arrows".to_owned(), n)], "count {n}");
        assert!(!s.world.backpack(store).contains(&arrows), "count {n}");
    }
}

/// `ItemLocation::Remove` 0x00761AA7: a count at the stack sells the item itself.
#[test]
fn sell_item_of_the_whole_stack_sells_the_item_itself() {
    let (mut s, arrows) = arrows_for_sale(-1, 3);
    let (store, hero) = (s.store, s.hero);
    assert_eq!(s.with(|f| sell(f, store, hero, arrows, 3)), Ok(33));
    assert_eq!(owner_of(&s, arrows), store);
    assert_eq!(s.world.backpack(store), [arrows]);
}

/// 0x007EC3AF-0x007EC3BA: what is sold goes to state 0 if it was bought from a store (1), else to 2.
#[test]
fn sell_item_sets_the_trade_state_before_the_move() {
    for (was, now) in [(0, 2), (1, 0), (2, 2)] {
        let (mut s, arrows) = arrows_for_sale(-1, 1);
        let (store, hero) = (s.store, s.hero);
        set_trade(&mut s.world, arrows, was);
        assert!(s.with(|f| sell(f, store, hero, arrows, 1)).is_ok(), "state {was}");
        assert_eq!(trade_of(&s.world, arrows), now, "state {was}");
    }
}

/// 0x007EC40F-0x007EC444: on a sale the item is the store's, the store's money falls by the price and the purse rises.
#[test]
fn sell_item_moves_the_item_and_the_money() {
    let (mut s, arrows) = arrows_for_sale(500, 2);
    let (store, hero) = (s.store, s.hero);
    assert_eq!(s.with(|f| sell(f, store, hero, arrows, 2)), Ok(22));
    assert_eq!((s.gold(), s.purse()), (478, 1022));
    assert_eq!(owner_of(&s, arrows), store);
}

/// 0x007EC415: a store whose money is -1 keeps -1; the seller is paid all the same.
#[test]
fn sell_item_to_an_infinite_store_keeps_its_money_and_pays() {
    let (mut s, arrows) = arrows_for_sale(-1, 2);
    let (store, hero) = (s.store, s.hero);
    assert_eq!(s.with(|f| sell(f, store, hero, arrows, 2)), Ok(22));
    assert_eq!((s.gold(), s.purse()), (-1, 1022));
}

/// 0x007EC424-0x007EC444: the money goes to the message's creature (+0xBF0 -> +0x28), not to whoever held the item.
#[test]
fn sell_item_pays_the_messages_creature_not_the_holder() {
    let (mut s, _) = arrows_for_sale(-1, 1);
    let (store, hero) = (s.store, s.hero);
    let area = s.world.get(hero).unwrap().area;
    let other = s.world.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
    s.world.get_mut(other).unwrap().state.insert("money", 0);
    let arrows = s.with(|f| f.create_items("arrows", other, 2, "", true));
    assert_eq!(s.with(|f| sell(f, store, hero, arrows, 2)), Ok(22));
    assert_eq!((s.purse(), s.world.money(other)), (1022, 0));
}

/// A store paying an item's value (mark-down 100) with the money given.
fn paying_store(gold: i32) -> Scene {
    scene(stock_of(&[], |d| {
        d.markdown = Some(100);
        d.money = Some(gold);
    }))
}

/// Swords (worth 7, not stacking) made in `who`'s backpack in order, each in the stacking group given.
fn swords(s: &mut Scene, who: u32, groups: &[f32]) -> Vec<u32> {
    groups
        .iter()
        .map(|g| {
            let sword = s.with(|f| f.create_items("sword", who, 1, "", true));
            s.world
                .get_mut(sword)
                .unwrap()
                .item
                .as_mut()
                .unwrap()
                .props
                .stacking_group = *g;
            sword
        })
        .collect()
}

/// `HandleMessage_SellItemMessage` (0x007EC79D): an item that is not there refuses the message.
#[test]
fn sell_item_message_needs_its_item() {
    let mut s = paying_store(-1);
    let (store, hero) = (s.store, s.hero);
    swords(&mut s, hero, &[7.0]);
    assert!(s.with(|f| sell(f, store, hero, 987_654, 1)).is_err());
    assert!(s.held(store).is_empty());
    assert_eq!(s.purse(), 1000);
}

/// 0x007EC7A3 JLE: a count of 1 or less is one SellItem of the count as given; 0 sells the whole stack at one's price.
#[test]
fn sell_item_message_of_one_or_less_is_one_sale_of_the_count() {
    let mut s = paying_store(-1);
    let (store, hero) = (s.store, s.hero);
    let arrows = s.with(|f| f.create_items("arrows", hero, 5, "", true));
    assert!(s.with(|f| sell(f, store, hero, arrows, 0)).is_ok());
    assert_eq!(s.held(store), [("arrows".to_owned(), 5)]);
    assert_eq!(s.purse(), 1011);
    let sword = swords(&mut s, hero, &[7.0])[0];
    assert!(s.with(|f| sell(f, store, hero, sword, 1)).is_ok());
    assert_eq!(s.purse(), 1018);
    assert!(s.held(hero).is_empty());
}

/// 0x007EC7AF: a count of several of an item that stacks is one SellItem of the count: a part of the stack.
#[test]
fn sell_item_message_of_a_stacking_item_sells_part_of_its_stack() {
    let mut s = paying_store(-1);
    let (store, hero) = (s.store, s.hero);
    let arrows = s.with(|f| f.create_items("arrows", hero, 10, "", true));
    assert!(s.with(|f| sell(f, store, hero, arrows, 4)).is_ok());
    assert_eq!(s.held(store), [("arrows".to_owned(), 4)]);
    assert_eq!(s.held(hero), [("arrows".to_owned(), 6)]);
    assert_eq!(s.purse(), 1044);
}

/// 0x007EC8A8: the single sale's result is the message's.
#[test]
fn sell_item_message_of_one_sale_answers_its_refusal() {
    let mut s = scene(stock_of(&[], |d| d.will_not_buy = vec![27]));
    let (store, hero) = (s.store, s.hero);
    let arrows = s.with(|f| f.create_items("arrows", hero, 3, "", true));
    assert_eq!(s.with(|f| sell(f, store, hero, arrows, 3)), Err(Refused::WillNotBuy));
    assert_eq!(s.held(hero), [("arrows".to_owned(), 3)]);
}

/// 0x007EC7E1-0x007EC85B: several of an item that does not stack are the items of its group in the backpack, from its
/// start, one at a time, until the count; another group's are not sold, though the message named a later item.
#[test]
fn sell_item_message_walks_the_items_group_from_the_backpacks_start() {
    let mut s = paying_store(-1);
    let (store, hero) = (s.store, s.hero);
    let made = swords(&mut s, hero, &[7.0, 9.0, 7.0, 7.0]);
    // The backpack's own order, which the walk follows (not the order the swords were made in).
    let list = s.world.backpack(hero).to_vec();
    let group: Vec<u32> = list.iter().copied().filter(|i| *i != made[1]).collect();
    // The message names the group's last item in the list: the walk still starts at the list's start.
    let named = *group.last().unwrap();
    assert!(s.with(|f| sell(f, store, hero, named, 2)).is_ok());
    let mut sold = s.world.backpack(store).to_vec();
    sold.sort_unstable();
    let mut first_two = group[..2].to_vec();
    first_two.sort_unstable();
    assert_eq!(sold, first_two);
    let kept: Vec<u32> = list.iter().copied().filter(|i| !first_two.contains(i)).collect();
    assert_eq!(s.world.backpack(hero), kept);
    assert!(kept.contains(&made[1]) && kept.contains(&named));
    assert_eq!(s.purse(), 1014);
}

/// The walk's iterator copies the backpack's list (0x007644DE): items sold during it skip none of the group.
#[test]
fn sell_item_message_walk_skips_none_as_items_leave() {
    let mut s = paying_store(-1);
    let (store, hero) = (s.store, s.hero);
    let made = swords(&mut s, hero, &[7.0, 7.0, 7.0, 7.0]);
    assert!(s.with(|f| sell(f, store, hero, made[0], 4)).is_ok());
    assert!(s.held(hero).is_empty());
    assert_eq!(s.world.backpack(store), made);
}

/// 0x007EC85D: a group with fewer items than the count is sold whole, and the message succeeds.
#[test]
fn sell_item_message_of_more_than_the_group_sells_it_all_and_succeeds() {
    let mut s = paying_store(-1);
    let (store, hero) = (s.store, s.hero);
    let made = swords(&mut s, hero, &[7.0, 7.0]);
    assert!(s.with(|f| sell(f, store, hero, made[0], 5)).is_ok());
    assert_eq!(s.held(store).len(), 2);
    assert_eq!(s.purse(), 1014);
}

/// 0x007EC840 JZ: the first refused sale ends the walk refused; what was sold before it stays sold.
#[test]
fn sell_item_message_walk_ends_at_the_first_refusal() {
    // 10 copper pays for one sword of 7, not a second.
    let mut s = paying_store(10);
    let (store, hero) = (s.store, s.hero);
    let made = swords(&mut s, hero, &[7.0, 7.0, 7.0]);
    // The walk follows the backpack's own order: its first item is the one sold.
    let list = s.world.backpack(hero).to_vec();
    assert_eq!(s.with(|f| sell(f, store, hero, made[0], 3)), Err(Refused::WillNotBuy));
    assert_eq!(s.world.backpack(store), [list[0]]);
    assert_eq!(s.world.backpack(hero), &list[1..]);
    assert_eq!((s.gold(), s.purse()), (3, 1007));
}

/// 0x007EC838, 0x007EC8A0: every sale pays the message's creature; the walk is over the item's holder's backpack.
#[test]
fn sell_item_message_pays_its_creature_for_another_holders_items() {
    let mut s = paying_store(-1);
    let (store, hero) = (s.store, s.hero);
    let area = s.world.get(hero).unwrap().area;
    let other = s.world.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
    s.world.get_mut(other).unwrap().state.insert("money", 0);
    let made = swords(&mut s, other, &[7.0, 7.0]);
    assert!(s.with(|f| sell(f, store, hero, made[0], 2)).is_ok());
    assert_eq!((s.purse(), s.world.money(other)), (1014, 0));
    assert!(s.world.backpack(other).is_empty());
    // A single sale too.
    let one = swords(&mut s, other, &[7.0])[0];
    assert!(s.with(|f| sell(f, store, hero, one, 1)).is_ok());
    assert_eq!((s.purse(), s.world.money(other)), (1021, 0));
}

/// A file's fields over a store (`ReadFields` 0x007EBDD0, `LoadFromStruct` 0x007EC0B0, each number read with the value held
/// as its default, `GetRawDword` 0x0047C8E0; each row appended, `push_back` 0x007EC1A9): a number the file has replaces the
/// store's, 0 included; one it lacks leaves it; rows are appended in order, a row already listed listed again.
#[test]
fn a_files_fields_replace_the_numbers_it_has_and_append_its_rows() {
    let mut store = Store::from_fields(&StoreFields {
        markup: Some(150),
        money: Some(500),
        will_not_buy: vec![2, 30],
        ..Default::default()
    });
    store.read_fields(&StoreFields {
        markup: Some(0),
        max_buy_price: Some(40),
        will_not_buy: vec![30, 9],
        will_only_buy: vec![27],
        ..Default::default()
    });
    assert_eq!(
        store.fields(),
        StoreFields {
            markup: Some(0),
            markdown: Some(100),
            money: Some(500),
            max_buy_price: Some(40),
            will_not_buy: vec![2, 30, 30, 9],
            will_only_buy: vec![27],
        }
    );
}

/// A template's stock (`LoadItemsFromTemplate` 0x00761EC0 through `ReadEntryFields` 0x00753710): each entry made in the
/// store in order with its StackSize and Infinite, none droppable, and the stock with no limit (0x007EC082).
#[test]
fn a_templates_stock_is_made_in_order_with_its_stack_and_supply() {
    let s = scene(stock_of(
        &[("arrows", 40, false), ("potion", 1, true), ("sword", 1, false)],
        |_| {},
    ));
    assert_eq!(
        s.held(s.store),
        [
            ("arrows".to_owned(), 40),
            ("potion".to_owned(), 1),
            ("sword".to_owned(), 1)
        ]
    );
    let stock = s.world.backpack(s.store).to_vec();
    assert_eq!(
        stock.iter().map(|i| s.item_infinite(*i)).collect::<Vec<_>>(),
        [false, true, false]
    );
    assert!(
        stock
            .iter()
            .all(|i| !s.world.get(*i).unwrap().item.as_ref().unwrap().droppable)
    );
    assert_eq!(s.world.max_slots(s.store), crate::game::items::NO_ITEM_LIMIT);
}
