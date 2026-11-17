//! The store's contract (the trade page, part 5): what a player, a script or a save can observe of a store, one test or one
//! table a property, each asked at the store's interface and naming the exe's addresses. Every property here is exact: a
//! price is an integer, the rest are memberships and counts.

use super::load::{SavedStore, Source, load};
use super::trade::{buy, sell};
use super::visit::{close, open};
use super::*;
use crate::game::items::saved::SavedItem;
use crate::math::Vec3;
use crate::scripting::commands::items::store_tests_support::tests::{Scene, scene, stock_of};
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::world::state::object::ObjectType;

/// The sword's cost (store_tests_support's `Tables`); the arrows' is 11 and they stack to 99.
const SWORD_COST: i32 = 7;

fn mark(s: &Scene, item: u32) -> StoreMark {
    mark_of(&s.world, item)
}

fn stack(s: &Scene, item: u32) -> i32 {
    s.world.get(item).and_then(|o| o.item.as_ref()).map_or(0, |i| i.stack)
}

/// Property 1, the price: `trunc(P / 100 x C) x max(n, 1)`, P the mark-down for an item sold in this visit and the mark-up
/// otherwise when the store sells, the mark-up for an item bought in this visit and the mark-down otherwise when it buys;
/// the per-unit product truncated toward zero before the count (`GetBuyPrice` 0x007EB770, `GetSellPrice` 0x007EB6F0,
/// `_ftol2_sse` at 0x007EB74A, `IMUL` 0x007EB760), at the game thread's 24-bit precision.
#[test]
fn a_price_is_the_truncated_unit_price_times_the_count() {
    let store = |markup, markdown| {
        Store::from_fields(&StoreFields {
            markup: Some(markup),
            markdown: Some(markdown),
            ..Default::default()
        })
    };
    use StoreMark::{Bought, Sold, Unmarked};
    // (case, mark-up, mark-down, cost, mark, count, what the store charges, what it pays)
    let cases = [
        ("cost 1 at 50 percent is free", 50, 50, 1, Unmarked, 1, 0, 0),
        ("cost 3 at 150 percent is 4", 150, 150, 3, Unmarked, 1, 4, 4),
        (
            "the unit price is cut before the count",
            150,
            25,
            SWORD_COST,
            Unmarked,
            3,
            30,
            3,
        ),
        ("a count of 0 is one", 150, 25, SWORD_COST, Unmarked, 0, 10, 1),
        ("a negative count is one", 150, 25, SWORD_COST, Unmarked, -4, 10, 1),
        ("25 percent", 25, 25, 1999, Unmarked, 1, 499, 499),
        ("75 percent", 75, 75, 1999, Unmarked, 1, 1499, 1499),
        ("110 percent", 110, 110, 1999, Unmarked, 1, 2198, 2198),
        ("115 percent of 100 at 24 bits", 115, 115, 100, Unmarked, 1, 115, 115),
        (
            "bought in this visit: sold back at the mark-up",
            150,
            25,
            SWORD_COST,
            Bought,
            1,
            10,
            10,
        ),
        (
            "sold in this visit: bought back at the mark-down",
            150,
            25,
            SWORD_COST,
            Sold,
            1,
            1,
            1,
        ),
    ];
    for (case, markup, markdown, cost, mark, count, charges, pays) in cases {
        let s = store(markup, markdown);
        assert_eq!(
            (s.charges(cost, mark, count), s.pays(cost, mark, count)),
            (charges, pays),
            "{case}"
        );
    }
}

/// Property 2, a purchase (`Store::BuyItem` 0x007ECF00): the buyer holds the count asked, marked bought (unmarked where it
/// had been sold in this visit) and not endless; its purse is lower by the price and the store's money higher unless it
/// has no limit; an endless entry stays in the stock as it was; the owners' events were delivered inside the call and no
/// "items received" notice made (the flags 0x404, 0x007ECFA2).
#[test]
fn a_purchase_moves_the_count_its_price_and_its_mark() {
    let mut s = scene(stock_of(&[("arrows", 20, false), ("potion", 1, true)], |d| {
        d.money = Some(500)
    }));
    let (store, hero) = (s.store, s.hero);
    let [arrows, potion] = [0, 1].map(|i| s.world.backpack(store)[i]);
    let queued = s.world.pending_events().len();
    // 8 arrows at trunc(1.5 x 11) = 16 each.
    assert_eq!(s.with(|f| buy(f, store, hero, arrows, 8)), Ok(8 * 16));
    assert_eq!((s.purse(), s.gold()), (1000 - 128, 500 + 128));
    let bought = s.world.backpack(hero)[0];
    assert_eq!((stack(&s, bought), mark(&s, bought)), (8, StoreMark::Bought));
    assert_eq!(stack(&s, arrows), 12, "the rest stays in the stock");
    assert_eq!(s.with(|f| buy(f, store, hero, potion, 1)), Ok(150));
    let copy = *s.world.backpack(hero).last().unwrap();
    assert!(copy != potion && !s.item_infinite(copy) && s.item_infinite(potion));
    assert!(s.world.backpack(store).contains(&potion));
    assert_eq!(s.world.pending_events().len(), queued, "delivered inside the call");
    assert!(!s.world.interface.items_alert);
    // An item sold in this visit and bought back is unmarked again.
    set_mark(&mut s.world, arrows, StoreMark::Sold);
    assert!(s.with(|f| buy(f, store, hero, arrows, 12)).is_ok());
    assert_eq!(mark(&s, arrows), StoreMark::Unmarked);
}

/// Property 2, its refusals: a purse below the price changes nothing (0x007ECF8F); a buyer with no room changes nothing
/// and the host is told so (the full-pack flash, 0x007ED0B8), an endless entry's part destroyed and anything else back in
/// the stock with its mark.
#[test]
fn a_purchase_refused_changes_nothing() {
    let mut s = scene(stock_of(&[("sword", 1, false), ("potion", 1, true)], |d| {
        d.money = Some(500)
    }));
    let (store, hero) = (s.store, s.hero);
    let stock = s.world.backpack(store).to_vec();
    s.world.set_money(hero, 9);
    assert_eq!(s.with(|f| buy(f, store, hero, stock[0], 1)), Err(Refused::TooDear));
    assert_eq!(
        (s.purse(), s.gold(), s.world.backpack(store).to_vec()),
        (9, 500, stock.clone())
    );
    s.world.set_money(hero, 1000);
    s.world.set_max_slots(hero, 0);
    set_mark(&mut s.world, stock[0], StoreMark::Sold);
    for item in &stock {
        assert_eq!(s.with(|f| buy(f, store, hero, *item, 1)), Err(Refused::NoRoom));
    }
    // Back in the stock (the sword at the place the stock finds for it, after the potion).
    let mut back = s.world.backpack(store).to_vec();
    back.sort_unstable();
    assert_eq!(back, stock);
    assert_eq!(mark(&s, stock[0]), StoreMark::Sold);
    assert!(s.world.backpack(hero).is_empty());
    assert_eq!((s.purse(), s.gold()), (1000, 500));
}

/// Property 3, a sale (`Store::SellItem` 0x007EC2C0): the stock holds the count sold, marked sold (unmarked where it had
/// been bought in this visit); the seller's purse is higher by what the store pays for the count asked, the store's money
/// lower unless it has no limit.
#[test]
fn a_sale_moves_the_count_its_price_and_its_mark() {
    let mut s = scene(stock_of(&[], |d| d.money = Some(500)));
    let (store, hero) = (s.store, s.hero);
    let arrows = s.with(|f| f.create_items("arrows", hero, 10, "", true));
    // 4 arrows at trunc(0.25 x 11) = 2 each.
    assert_eq!(s.with(|f| sell(f, store, hero, arrows, 4)), Ok(8));
    assert_eq!((s.purse(), s.gold()), (1008, 492));
    let sold = s.world.backpack(store)[0];
    assert_eq!(
        (stack(&s, sold), mark(&s, sold), stack(&s, arrows)),
        (4, StoreMark::Sold, 6)
    );
    // Bought in this visit and sold back: unmarked, at the mark-up.
    set_mark(&mut s.world, arrows, StoreMark::Bought);
    assert_eq!(s.with(|f| sell(f, store, hero, arrows, 6)), Ok(6 * 16));
    assert_eq!(mark(&s, arrows), StoreMark::Unmarked);
}

/// Property 3, what a store buys (`WillBuy` 0x007EBD00): the base item not in WillNotBuy where that has rows (WillOnlyBuy
/// then not asked), else in WillOnlyBuy where that has rows; and the total price within its money and within the most it
/// pays for one sale, -1 being no limit. A refused sale changes nothing.
#[test]
fn what_a_store_buys() {
    const SWORD: i32 = 2;
    const POTION: i32 = 30;
    let store = |not: &[i32], only: &[i32], money: i32, most: i32| {
        Store::from_fields(&StoreFields {
            money: Some(money),
            max_buy_price: Some(most),
            will_not_buy: not.to_vec(),
            will_only_buy: only.to_vec(),
            ..Default::default()
        })
    };
    // (case, WillNotBuy, WillOnlyBuy, money, most for a sale, base item, price, bought)
    let cases = [
        ("no lists, no limits", &[][..], &[][..], -1, -1, SWORD, 1_000_000, true),
        ("in WillNotBuy", &[SWORD][..], &[][..], -1, -1, SWORD, 1, false),
        ("not in WillNotBuy", &[POTION][..], &[][..], -1, -1, SWORD, 1, true),
        (
            "WillOnlyBuy is not asked while WillNotBuy has rows",
            &[POTION][..],
            &[POTION][..],
            -1,
            -1,
            SWORD,
            1,
            true,
        ),
        ("not in WillOnlyBuy", &[][..], &[POTION][..], -1, -1, SWORD, 1, false),
        ("in WillOnlyBuy", &[][..], &[SWORD][..], -1, -1, SWORD, 1, true),
        (
            "a row of 0 is a row: WillNotBuy decides alone",
            &[0][..],
            &[POTION][..],
            -1,
            -1,
            SWORD,
            1,
            true,
        ),
        ("the price equal to the money", &[][..], &[][..], 7, -1, SWORD, 7, true),
        ("the price over the money", &[][..], &[][..], 6, -1, SWORD, 7, false),
        (
            "the price over the most for a sale",
            &[][..],
            &[][..],
            -1,
            6,
            SWORD,
            7,
            false,
        ),
        (
            "a negative limit refuses everything",
            &[][..],
            &[][..],
            -1,
            -50,
            SWORD,
            0,
            false,
        ),
    ];
    for (case, not, only, money, most, base, price, bought) in cases {
        assert_eq!(store(not, only, money, most).will_buy(base, price), bought, "{case}");
    }
    let mut s = scene(stock_of(&[], |d| d.will_not_buy = vec![SWORD]));
    let (store, hero) = (s.store, s.hero);
    let sword = s.with(|f| f.create_items("sword", hero, 1, "", true));
    assert_eq!(s.with(|f| sell(f, store, hero, sword, 1)), Err(Refused::WillNotBuy));
    assert_eq!((s.world.backpack(hero), s.purse()), (&[sword][..], 1000));
}

/// Property 4, the visit: an item bought and sold back returns the purse to where it was and is unmarked again
/// (0x007EB796, 0x007EC3B4); while marked it is an entry apart from its like (0x00755AD2); the screen's close unmarks every
/// item and merges what was kept apart, with no inventory event (0x007EC8B0), and lets the store go (0x00729820).
#[test]
fn a_visit_is_undone_at_its_own_price_and_merged_at_its_close() {
    let mut s = scene(stock_of(&[("arrows", 10, false)], |d| d.money = Some(500)));
    let (store, hero) = (s.store, s.hero);
    let shelf = s.world.backpack(store)[0];
    assert!(open(&mut s.world, store));
    assert_eq!(s.world.interface.store, Some(store));
    let own = s.with(|f| f.create_items("arrows", hero, 5, "", true));
    let price = s.with(|f| sell(f, store, hero, own, 5)).unwrap();
    assert_eq!(s.world.backpack(store), [shelf, own], "sold arrows are an entry apart");
    assert_eq!(
        s.with(|f| buy(f, store, hero, own, 5)),
        Ok(price),
        "bought back for what they fetched"
    );
    assert_eq!((s.purse(), mark(&s, own)), (1000, StoreMark::Unmarked));
    // What a visit leaves: arrows the party bought beside its own, arrows sold beside the store's.
    s.world.create_party();
    let party = s.world.party();
    let mine = s.with(|f| f.create_items("arrows", party, 3, "", true));
    let bought = s.with(|f| {
        f.with_flags(crate::game::items::NO_MERGE, |f| {
            f.create_items("arrows", party, 4, "", true)
        })
    });
    set_mark(&mut s.world, bought, StoreMark::Bought);
    let sold = s.with(|f| {
        f.with_flags(crate::game::items::NO_MERGE, |f| {
            f.create_items("arrows", store, 2, "", true)
        })
    });
    set_mark(&mut s.world, sold, StoreMark::Sold);
    let queued = s.world.pending_events().len();
    s.with(close);
    assert_eq!(s.world.interface.store, None);
    assert_eq!(s.world.pending_events().len(), queued, "no inventory event");
    assert_eq!((s.world.backpack(party), stack(&s, mine)), (&[mine][..], 7));
    assert_eq!((s.world.backpack(store), stack(&s, shelf)), (&[shelf][..], 12));
    assert_eq!(mark(&s, mine), StoreMark::Unmarked);
}

/// Property 5, counts of things that do not stack (0x007ED340, 0x007EC740): items of one stacking group change hands one at
/// a time, each at its own price, until the count is met or one is refused, those before staying traded; an endless entry
/// gives the whole rest (0x007ED4A4).
#[test]
fn a_count_of_unstackable_items_changes_hands_one_at_a_time() {
    let mut s = scene(stock_of(
        &[("sword", 1, false), ("sword", 1, false), ("sword", 1, false)],
        |d| d.money = Some(500),
    ));
    let (store, hero) = (s.store, s.hero);
    let swords = s.world.backpack(store).to_vec();
    s.world.set_money(hero, 25);
    // Two at 10 each, the third refused for the purse.
    assert_eq!(s.with(|f| buy(f, store, hero, swords[0], 3)), Err(Refused::TooDear));
    assert_eq!((s.world.backpack(hero).len(), s.purse()), (2, 5));
    let mut s = scene(stock_of(&[("sword", 1, true)], |_| {}));
    let (store, hero) = (s.store, s.hero);
    let sword = s.world.backpack(store)[0];
    assert_eq!(s.with(|f| buy(f, store, hero, sword, 4)), Ok(40));
    assert_eq!(
        (s.world.backpack(hero).len(), s.world.backpack(store)),
        (4, &[sword][..])
    );
}

/// Property 6, the scripts (0x0065A8B0..0x0065ABC0): SetStoreMarkUp, SetStoreMarkDown and SetStoreMaxBuyPrice write the
/// value unclamped and the next price uses it; GetStoreMoney and GetStoreMaxBuyPrice read; SetStoreMoney reads the money
/// and sets nothing; GetStoreMarkUp and GetStoreMarkDown answer the most for a sale; for an object that is no store a
/// getter answers -1 (100 for the two percentages' getters) and a setter does nothing.
#[test]
fn what_a_script_reads_and_writes_of_a_store() {
    use crate::scripting::commands::names::{
        GET_STORE_MARK_DOWN, GET_STORE_MARK_UP, GET_STORE_MAX_BUY_PRICE, GET_STORE_MONEY, SET_STORE_MARK_DOWN,
        SET_STORE_MARK_UP, SET_STORE_MAX_BUY_PRICE, SET_STORE_MONEY,
    };
    use crate::test_support::call;
    let mut s = scene(stock_of(&[("sword", 1, false)], |d| d.money = Some(500)));
    let (store, hero) = (s.store, s.hero);
    let sword = s.world.backpack(store)[0];
    call(&mut s.world, hero, SET_STORE_MARK_UP, &[O(store), I(200)]);
    call(&mut s.world, hero, SET_STORE_MARK_DOWN, &[O(store), I(-20)]);
    call(&mut s.world, hero, SET_STORE_MAX_BUY_PRICE, &[O(store), I(90)]);
    assert_eq!(
        (charges(&s.world, store, sword, 1), pays(&s.world, store, sword, 1)),
        (14, -1)
    );
    // (case, command, arguments, what it leaves)
    let cases = [
        ("the money", GET_STORE_MONEY, vec![O(store)], vec![I(500)]),
        (
            "the most for a sale",
            GET_STORE_MAX_BUY_PRICE,
            vec![O(store)],
            vec![I(90)],
        ),
        (
            "SetStoreMoney reads",
            SET_STORE_MONEY,
            vec![O(store), I(7)],
            vec![I(7), I(500)],
        ),
        (
            "GetStoreMarkUp answers the most for a sale",
            GET_STORE_MARK_UP,
            vec![O(store)],
            vec![I(90)],
        ),
        (
            "GetStoreMarkDown answers the most for a sale",
            GET_STORE_MARK_DOWN,
            vec![O(store)],
            vec![I(90)],
        ),
        ("no store: no money", GET_STORE_MONEY, vec![O(hero)], vec![I(-1)]),
        (
            "no store: no limit",
            GET_STORE_MAX_BUY_PRICE,
            vec![O(hero)],
            vec![I(-1)],
        ),
        ("no store: 100 percent", GET_STORE_MARK_UP, vec![O(hero)], vec![I(100)]),
    ];
    for (case, command, args, left) in cases {
        assert_eq!(call(&mut s.world, hero, command, &args), left, "{case}");
    }
    assert_eq!(s.gold(), 500, "SetStoreMoney set nothing");
    call(&mut s.world, hero, SET_STORE_MARK_UP, &[O(hero), I(1)]);
    assert_eq!(marks(&s.world, store), (200, -20));
}

/// Property 7, the save (`Store::SaveToStruct` 0x007EB510, `Store::LoadFromAreaStruct` 0x007EB7F0, `Store::LoadFromStruct`
/// 0x007EC0B0): a store saves its four numbers and both lists whole; loaded, it is its template's numbers and rows, then
/// the save's numbers, rows appended and stock, with none of the template's stock and no inventory event; its stock has no
/// limit and no item is marked.
#[test]
fn a_store_saved_and_loaded_is_its_template_then_its_save() {
    let mut s = scene(stock_of(&[("arrows", 10, false)], |d| {
        d.money = Some(500);
        d.will_not_buy = vec![30];
    }));
    let store = s.store;
    get_mut(&mut s.world, store).unwrap().set_markup(120);
    let fields = get(&s.world, store).unwrap().fields();
    assert_eq!(
        fields,
        StoreFields {
            markup: Some(120),
            markdown: Some(25),
            money: Some(500),
            max_buy_price: Some(-1),
            will_not_buy: vec![30],
            will_only_buy: Vec::new(),
        }
    );
    let template = stock_of(&[("arrows", 10, false)], |d| d.will_not_buy = vec![30]);
    let items = [SavedItem {
        resref: "sword".into(),
        stack: 1,
        ..Default::default()
    }];
    let saved = SavedStore {
        event_script: "store_saved",
        fields,
        max_items: Some(20),
        items: &items,
    };
    let mut again = scene(StoreTemplate::default());
    let module = again.world.module();
    let store = again.world.add(ObjectType::Store, "s", "s", module, Vec3::ZERO);
    let queued = again.world.pending_events().len();
    assert!(again.with(|f| load(f, store, Some(&template), Source::Save(&saved))));
    let loaded = get(&again.world, store).unwrap().fields();
    assert_eq!((loaded.markup, loaded.money), (Some(120), Some(500)));
    assert_eq!(loaded.will_not_buy, [30, 30], "the template's row, then the save's");
    assert_eq!(again.held(store), [("sword".to_owned(), 1)], "the save's stock alone");
    assert_eq!(again.world.get(store).unwrap().script, "store_saved");
    assert_eq!(again.world.max_slots(store), crate::game::items::NO_ITEM_LIMIT);
    assert_eq!(again.world.pending_events().len(), queued);
    assert_eq!(
        mark_of(&again.world, again.world.backpack(store)[0]),
        StoreMark::Unmarked
    );
    // Without a template the store is not made.
    assert!(!again.with(|f| load(f, store, None, Source::Area(&StoreFields::default()))));
}

/// Property 7, a new store (0x007EB7F0 with no save, `ReadFields` 0x007EBDD0, `LoadItemsFromTemplate` 0x00761EC0): its
/// template's stock made by the ordinary add, like entries merging, the store hearing INVENTORY_ADDED of each; then the
/// area's fields over the template's.
#[test]
fn a_new_store_is_stocked_from_its_template_and_hears_it() {
    let template = stock_of(&[("arrows", 10, false), ("arrows", 5, false)], |_| {});
    let mut s = scene(StoreTemplate::default());
    let module = s.world.module();
    let store = s.world.add(ObjectType::Store, "s", "s", module, Vec3::ZERO);
    let queued = s.world.pending_events().len();
    let area = StoreFields {
        markdown: Some(60),
        will_only_buy: vec![27],
        ..Default::default()
    };
    assert!(s.with(|f| load(f, store, Some(&template), Source::Area(&area))));
    assert_eq!(s.held(store), [("arrows".to_owned(), 15)]);
    assert_eq!(
        s.world.pending_events().len(),
        queued + 2,
        "INVENTORY_ADDED of each entry"
    );
    assert_eq!(marks(&s.world, store), (150, 60));
    assert!(get(&s.world, store).unwrap().will_buy(27, 1) && !get(&s.world, store).unwrap().will_buy(2, 1));
}
