//! The store's requirements: the visit, from the screen's open (`Store::HandleMessage_OpenStoreMessage` 0x007EB9D0) to
//! its close (`GUI::GUIStore::Close` 0x00729820, `Store::HandleMessage_CloseStoreMessage` 0x007EC8B0).

use super::*;
use StoreMark::{Bought, Sold, Unmarked};

/// A scene with the party (`GetParty()`+0x20C, whose backpack the close walks) made.
fn party_scene(stock: &[(&str, i32, bool)]) -> (Scene, u32) {
    let mut s = scene(stock_of(stock, |d| d.money = Some(500)));
    s.b.w.create_party();
    let party = s.b.w.party();
    (s, party)
}

/// The screen closed over the store it shows.
fn close_bound(s: &mut Scene) {
    s.b.w.interface_mut().store = Some(s.store);
    s.b.with(|f| close(&mut f.game));
}

/// When a script opens a store, the store shall immediately be the one the interface shows. [OPENSTORE 0x0065A8B0,
/// HandleMessage_OpenStoreMessage 0x007EB9D0]
#[test]
fn opening_a_store_binds_it_to_the_screen() {
    let mut s = scene(stock_of(&[], |_| {}));
    let (store, hero) = (s.store, s.hero);
    assert!(!open(&mut s.b.w, hero), "a creature is no store");
    assert_eq!(s.b.w.interface().store, None);
    assert!(open(&mut s.b.w, store));
    assert_eq!(s.b.w.interface().store, Some(store));
}

/// When an item is bought and sold back, or sold and bought back, in one visit, the store shall immediately trade it at
/// the first trade's price, so the purse ends where it began. [GetBuyPrice 0x007EB796, GetSellPrice 0x007EB716, SellItem
/// 0x007EC3B4, BuyItem 0x007ED02A]
#[test]
fn a_trade_undone_in_the_same_visit_returns_the_purse() {
    struct Undone {
        case: &'static str,
        resref: &'static str,
        n: i32,
        buy_first: bool,
    }
    let undone = |case, resref, n, buy_first| Undone {
        case,
        resref,
        n,
        buy_first,
    };
    let cases = [
        undone("a sword bought, sold back", "sword", 1, true),
        undone("arrows bought, sold back", "arrows", 5, true),
        undone("a sword sold, bought back", "sword", 1, false),
        undone("arrows sold, bought back", "arrows", 5, false),
    ];
    for Undone {
        case,
        resref,
        n,
        buy_first,
    } in cases
    {
        let mut s = scene(stock_of(&[(resref, n, false)], |d| d.money = Some(500)));
        let (store, hero) = (s.store, s.hero);
        let item = if buy_first {
            let shelf = s.b.w.backpack(store)[0];
            let price =
                s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, shelf, n))
                    .unwrap();
            assert_eq!(
                s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, hero, shelf, n)),
                Ok(price),
                "{case}"
            );
            shelf
        } else {
            let own = give(&mut s, resref, hero, n);
            let price =
                s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, hero, own, n))
                    .unwrap();
            assert_eq!(
                s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, own, n)),
                Ok(price),
                "{case}"
            );
            own
        };
        assert_eq!((s.purse(), s.gold(), mark(&s, item)), (PURSE, 500, Unmarked), "{case}");
    }
}

/// Whenever an item is marked in a visit, the store shall keep it an entry apart from the unmarked items of its kind.
/// [CCItem::CanStack 0x00755A70, the mark compared at 0x00755AD2]
#[test]
fn a_marked_item_is_an_entry_apart_from_its_like() {
    let mut s = scene(stock_of(&[("arrows", 10, false)], |d| d.money = Some(500)));
    let (store, hero) = (s.store, s.hero);
    let shelf = s.b.w.backpack(store)[0];
    let own = give(&mut s, "arrows", hero, 5);
    assert!(
        s.b.with(|f| crate::game::store::trade::sell(&mut f.game, store, hero, own, 5))
            .is_ok()
    );
    assert_eq!(s.b.w.backpack(store), [shelf, own], "sold arrows beside the store's");
    assert!(
        s.b.with(|f| crate::game::store::trade::buy(&mut f.game, store, hero, shelf, 4))
            .is_ok()
    );
    give(&mut s, "arrows", hero, 1);
    assert_eq!(s.b.w.backpack(hero).len(), 2, "the hero's own arrows beside the bought");
}

/// When the screen closes, the store shall immediately unmark every item of its stock and of the party's backpack.
/// [HandleMessage_CloseStoreMessage 0x007EC9B5..0x007EC9C5, 0x007ECACA..0x007ECAD6]
#[test]
fn closing_the_screen_unmarks_the_stock_and_the_partys_backpack() {
    let (mut s, party) = party_scene(&[("sword", 1, false), ("potion", 1, false), ("arrows", 3, false)]);
    let stock = s.b.w.backpack(s.store).to_vec();
    for (i, m) in stock.iter().zip([Unmarked, Bought, Sold]) {
        set_mark(&mut s.b.w, *i, m);
    }
    let pack: Vec<u32> = ["sword", "potion", "arrows"]
        .iter()
        .map(|r| make(&mut s, r, party, 1))
        .collect();
    for (i, m) in pack.iter().zip([Bought, Sold, Unmarked]) {
        set_mark(&mut s.b.w, *i, m);
    }
    close_bound(&mut s);
    let store = s.store;
    for i in s.b.w.backpack(store).iter().chain(s.b.w.backpack(party)) {
        assert_eq!(mark(&s, *i), Unmarked);
    }
}

/// A close's case: the store's own arrows, the stacks made beside them (`Extra`), the party's room, the stacks after.
struct Close {
    case: &'static str,
    own: i32,
    extra: &'static [Extra],
    room: i32,
    store_after: &'static [i32],
    party_after: &'static [i32],
}

const fn close_case(
    case: &'static str,
    own: i32,
    extra: &'static [Extra],
    room: i32,
    store_after: &'static [i32],
    party_after: &'static [i32],
) -> Close {
    Close {
        case,
        own,
        extra,
        room,
        store_after,
        party_after,
    }
}

/// A stack made for a close: in the party's backpack or the stock, its count and its mark.
#[derive(Clone, Copy)]
struct Extra {
    in_party: bool,
    n: i32,
    mark: StoreMark,
}

const fn party(n: i32, mark: StoreMark) -> Extra {
    Extra {
        in_party: true,
        n,
        mark,
    }
}

const fn stock(n: i32, mark: StoreMark) -> Extra {
    Extra {
        in_party: false,
        n,
        mark,
    }
}

/// When the screen closes, the store shall immediately add again its Sold items to its stock and the party's Bought
/// items to the party's backpack, each merged onto its like, with no room asked.
/// [HandleMessage_CloseStoreMessage 0x007EC976, 0x007ECA4E, 0x007ECCC5..0x007ECE33, the flags 0x10 at 0x007ECD23]
#[test]
fn closing_the_screen_merges_what_was_traded_into_its_like() {
    const ROOM: i32 = 96;
    const SOLD: &[Extra] = &[stock(5, Sold)];
    const BOUGHT: &[Extra] = &[party(10, Unmarked), party(5, Bought)];
    const BOTH: &[Extra] = &[stock(4, Sold), party(5, Bought), party(5, Bought), party(10, Unmarked)];
    const OTHERS: &[Extra] = &[stock(5, Bought), party(10, Unmarked), party(5, Sold)];
    const FULL_PACK: &[Extra] = &[party(95, Unmarked), party(10, Bought)];
    const UNTRADED: &[Extra] = &[party(5, Unmarked)];
    const CASES: [Close; 6] = [
        close_case("sold join the store's", 10, SOLD, ROOM, &[15], &[]),
        close_case("bought join the party's", 0, BOUGHT, ROOM, &[], &[15]),
        close_case("each into its holder", 10, BOTH, ROOM, &[14], &[20]),
        close_case("the others stay apart", 10, OTHERS, ROOM, &[10, 5], &[10, 5]),
        close_case("the rest placed, pack full", 0, FULL_PACK, 1, &[], &[99, 6]),
        close_case("nothing traded, none moved", 10, UNTRADED, ROOM, &[10], &[5]),
    ];
    for Close {
        case,
        own,
        extra,
        room,
        store_after,
        party_after,
    } in CASES
    {
        let stock: &[(&str, i32, bool)] = if own > 0 { &[("arrows", own, false)] } else { &[] };
        let (mut s, party_id) = party_scene(stock);
        let store = s.store;
        let mut moved = Vec::new();
        for Extra {
            in_party: to_party,
            n,
            mark: m,
        } in extra
        {
            let item = make(&mut s, "arrows", if *to_party { party_id } else { store }, *n);
            set_mark(&mut s.b.w, item, *m);
            if matches!((*to_party, *m), (true, Bought) | (false, Sold)) {
                moved.push(item);
            }
        }
        s.b.w.set_max_slots(party_id, room);
        close_bound(&mut s);
        let stacks = |who| sorted_stacks(&s, who);
        assert_eq!(
            (stacks(store), stacks(party_id)),
            (sorted_counts(store_after), sorted_counts(party_after)),
            "{case}"
        );
        for who in [store, party_id] {
            if s.b.w.backpack(who).len() == 1 {
                assert!(
                    !moved.contains(&s.b.w.backpack(who)[0]),
                    "{case}: merged onto the untraded entry"
                );
            }
        }
    }
}

/// The stacks `who` holds, sorted.
fn sorted_stacks(s: &Scene, who: u32) -> Vec<i32> {
    sorted_counts(&s.held(who).into_iter().map(|(_, n)| n).collect::<Vec<_>>())
}

fn sorted_counts(counts: &[i32]) -> Vec<i32> {
    let mut counts = counts.to_vec();
    counts.sort_unstable();
    counts
}

/// When the screen closes, the store shall never raise an inventory event; its moves run under the flags 6, put back
/// after. [HandleMessage_CloseStoreMessage: the flags |= 6 at 0x007ECB06..0x007ECB09, put back at 0x007ECEB8]
#[test]
fn closing_the_screen_raises_no_inventory_event() {
    let (mut s, party) = party_scene(&[("arrows", 10, false)]);
    let store = s.store;
    let sold = make(&mut s, "arrows", store, 4);
    set_mark(&mut s.b.w, sold, Sold);
    let bought = make(&mut s, "arrows", party, 5);
    set_mark(&mut s.b.w, bought, Bought);
    s.b.w.inventory_flags = 0x1;
    s.b.w.forget_told::<crate::gui::ItemsReceived>();
    let events = s.b.w.pending_events().len();
    close_bound(&mut s);
    assert_eq!(s.b.w.pending_events().len(), events);
    assert_eq!(s.b.w.inventory_flags, 0x1);
    assert!(!crate::gui::interface_queues::items_alert_told(&s.b.w), "no notice");
}

/// When the screen closes, the store shall immediately be shown no more, itself kept; with none shown, nothing changes.
/// [GUIStore::Close 0x00729878..0x007298F4; Messages::Send 0x004D20C6]
#[test]
fn closing_the_screen_lets_the_store_go() {
    let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
    let sword = s.world_first(s.store);
    set_mark(&mut s.b.w, sword, Sold);
    s.b.with(|f| close(&mut f.game));
    assert_eq!(
        (s.b.w.interface().store, mark(&s, sword)),
        (None, Sold),
        "nothing shown: no message"
    );
    close_bound(&mut s);
    assert_eq!(s.b.w.interface().store, None);
    assert!(s.b.w.get(s.store).is_some(), "let go, not destroyed");
    assert_eq!(mark(&s, sword), Unmarked);
}
