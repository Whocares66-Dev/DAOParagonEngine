//! The store's requirements: what a script reads and writes of a store (0x0065A8B0..0x0065ABC0, registered at
//! 0x0067786B..0x00677936), what a save keeps (`Store::SaveToStruct` 0x007EB510) and what a load makes
//! (`Store::LoadFromAreaStruct` 0x007EB7F0, `ReadFields` 0x007EBDD0, `LoadFromStruct` 0x007EC0B0).

use super::super::load::{SavedStore, Source};
use super::*;
use crate::game::items::saved::SavedItem;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    GET_STORE_MARK_DOWN, GET_STORE_MARK_UP, GET_STORE_MAX_BUY_PRICE, GET_STORE_MONEY, SET_STORE_MARK_DOWN,
    SET_STORE_MARK_UP, SET_STORE_MAX_BUY_PRICE, SET_STORE_MONEY,
};
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::world::state::object::ObjectType;

/// A script command's case: the command, its arguments and what it leaves on the stack.
struct Call {
    case: &'static str,
    command: u16,
    args: Vec<crate::scripting::value::Value>,
    left: Vec<crate::scripting::value::Value>,
}

fn call_case(
    case: &'static str,
    command: u16,
    args: Vec<crate::scripting::value::Value>,
    left: Vec<crate::scripting::value::Value>,
) -> Call {
    Call {
        case,
        command,
        args,
        left,
    }
}

/// When a script sets a store's MarkUp, MarkDown or MaxBuyPrice, the store shall immediately hold the value given,
/// unclamped, and the next price or will-buy answer shall use it. [SetStoreMarkUp 453, SetStoreMarkDown 314,
/// SetStoreMaxBuyPrice 451: 0x0065A8B0..0x0065ABC0]
#[test]
fn a_scripts_terms_are_held_unclamped_and_used_at_once() {
    let mut s = scene(stock_of(&[("sword", 1, false)], |d| d.money = Some(500)));
    let (store, hero) = (s.store, s.hero);
    let sword = s.b.w.backpack(store)[0];
    s.b.call(hero, SET_STORE_MARK_UP, &[O(store), I(200)]);
    s.b.call(hero, SET_STORE_MARK_DOWN, &[O(store), I(-20)]);
    s.b.call(hero, SET_STORE_MAX_BUY_PRICE, &[O(store), I(90)]);
    assert_eq!(marks(&s.b.w, store), (200, -20));
    assert_eq!(
        (charges(&s.b.w, store, sword, 1), pays(&s.b.w, store, sword, 1)),
        (14, -1)
    );
    assert_eq!(s.b.w.store(store).unwrap().max_buy_price(), 90);
    assert!(
        !s.b.w.store(store).unwrap().will_buy(2, 91),
        "over the new most for a sale"
    );
}

/// When a script asks a store's numbers, the store shall immediately answer GetStoreMoney with its money, and
/// GetStoreMaxBuyPrice, GetStoreMarkUp and GetStoreMarkDown with MaxBuyPrice. [GetStoreMoney 448,
/// GetStoreMaxBuyPrice 450, GetStoreMarkUp 452, GetStoreMarkDown 313: 0x0065A8B0..0x0065ABC0]
#[test]
fn a_scripts_store_getters_answer_the_money_or_the_most_for_a_sale() {
    let mut s = scene(stock_of(&[], |d| {
        d.money = Some(500);
        d.max_buy_price = Some(90);
    }));
    let (store, hero) = (s.store, s.hero);
    let cases = [
        call_case("the money", GET_STORE_MONEY, vec![O(store)], vec![I(500)]),
        call_case("the most", GET_STORE_MAX_BUY_PRICE, vec![O(store)], vec![I(90)]),
        call_case(
            "GetStoreMarkUp: the most",
            GET_STORE_MARK_UP,
            vec![O(store)],
            vec![I(90)],
        ),
        call_case(
            "GetStoreMarkDown: the most",
            GET_STORE_MARK_DOWN,
            vec![O(store)],
            vec![I(90)],
        ),
    ];
    for Call {
        case,
        command,
        args,
        left,
    } in cases
    {
        assert_eq!(s.b.call(hero, command, &args), left, "{case}");
    }
}

/// Improvement over the exe (#449): SetStoreMoney sets the money, where the exe's 449 is GetStoreMoney's handler
/// (0x0065A980).
#[test]
fn a_scripts_store_money_changes_what_the_store_can_afford() {
    let mut s = scene(stock_of(&[], |d| d.money = Some(500)));
    let (store, hero) = (s.store, s.hero);
    for (money, can_afford) in [(7, false), (-1, true), (0, false)] {
        assert!(s.b.call(hero, SET_STORE_MONEY, &[O(store), I(money)]).is_empty());
        assert_eq!(s.b.call(hero, GET_STORE_MONEY, &[O(store)]), [I(money)]);
        assert_eq!(s.b.w.store(store).unwrap().will_buy(2, 8), can_afford);
    }
}

/// If a script's store command names an object that is no store, then the item script commands shall immediately answer
/// -1 (100 for GetStoreMarkUp and GetStoreMarkDown) and change nothing. [0x0065A8B0..0x0065ABC0]
#[test]
fn a_scripts_store_command_on_no_store_answers_its_default() {
    let mut s = scene(stock_of(&[], |d| d.money = Some(500)));
    let (store, hero) = (s.store, s.hero);
    let cases = [
        call_case("no money", GET_STORE_MONEY, vec![O(hero)], vec![I(-1)]),
        call_case("no limit", GET_STORE_MAX_BUY_PRICE, vec![O(hero)], vec![I(-1)]),
        call_case("100 percent up", GET_STORE_MARK_UP, vec![O(hero)], vec![I(100)]),
        call_case("100 percent down", GET_STORE_MARK_DOWN, vec![O(hero)], vec![I(100)]),
        call_case("a setter: nothing", SET_STORE_MARK_UP, vec![O(hero), I(1)], vec![]),
    ];
    for Call {
        case,
        command,
        args,
        left,
    } in cases
    {
        assert_eq!(s.b.call(hero, command, &args), left, "{case}");
    }
    assert_eq!(marks(&s.b.w, store), (150, 25), "the store's own untouched");
    assert_eq!(
        marks(&s.b.w, hero),
        (100, 100),
        "what is no store has the percentages of no store"
    );
    assert!(!open(&mut s.b.w, hero), "OpenStore on no store");
}

/// When a store is saved, the store shall immediately write its MarkUp, MarkDown, money, MaxBuyPrice and both lists
/// whole. [Store::SaveToStruct 0x007EB510]
#[test]
fn a_saved_store_keeps_its_four_numbers_and_both_lists() {
    let mut s = scene(stock_of(&[("arrows", 10, false)], |d| {
        d.money = Some(500);
        d.will_not_buy = vec![30];
    }));
    s.b.w.store_mut(s.store).unwrap().set_markup(120);
    let want = StoreFields {
        markup: Some(120),
        markdown: Some(25),
        money: Some(500),
        max_buy_price: Some(-1),
        will_not_buy: vec![30],
        will_only_buy: Vec::new(),
    };
    assert_eq!(s.b.w.store(s.store).unwrap().fields(), want);
}

/// A saved store's load: the template's stock (arrows) with WillNotBuy 30, the save's numbers, rows and stock (a
/// sword).
fn loaded() -> (Scene, u32, usize) {
    let template = stock_of(&[("arrows", 10, false)], |d| d.will_not_buy = vec![30]);
    let fields = StoreFields {
        markup: Some(120),
        markdown: Some(25),
        money: Some(500),
        max_buy_price: Some(-1),
        will_not_buy: vec![30],
        will_only_buy: Vec::new(),
    };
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
    let mut s = scene(StoreTemplate::default());
    let module = s.b.w.module();
    let store = s.b.w.add(ObjectType::Store, "s", "s", module, Vec3::ZERO);
    let queued = s.b.w.pending_events().len();
    assert!(s.b.with(|f| crate::game::store::load::load(&mut f.game, store, Some(&template), Source::Save(&saved))));
    (s, store, queued)
}

/// When a saved store is loaded, the store shall immediately hold its template's numbers and rows, then the save's
/// numbers, distinct purchase restrictions and its event script. [LoadFromAreaStruct 0x007EB7F0, LoadFromStruct 0x007EC0B0,
/// push_back 0x007EC1A9]
#[test]
fn a_loaded_store_is_its_templates_terms_then_its_saves() {
    let (s, store, _) = loaded();
    let fields = s.b.w.store(store).unwrap().fields();
    assert_eq!((fields.markup, fields.money), (Some(120), Some(500)));
    assert_eq!(fields.will_not_buy, [30], "the save already contains the template row");
    assert_eq!(s.b.w.script_state(store).unwrap().script, "store_saved");
}

/// Lloyd's tavern store can save the same 70 exclusions once per visit. Restore each
/// restriction once, keeping template order and any rows exclusive to the save.
#[test]
fn saved_store_buy_lists_stay_stable_across_reloads() {
    let template = stock_of(&[], |d| {
        d.will_not_buy = vec![30, 5];
        d.will_only_buy = vec![9, 30];
    });
    let mut saved = SavedStore::default();
    saved.fields.will_not_buy = vec![5, 2, 5, 2];
    saved.fields.will_only_buy = vec![30, 7, 30, 7];
    let mut s = scene(StoreTemplate::default());
    let module = s.b.w.module();
    for _ in 0..3 {
        let id = s.b.w.add(ObjectType::Store, "s", "s", module, Vec3::ZERO);
        assert!(s.b.with(|f| load::load(&mut f.game, id, Some(&template), Source::Save(&saved))));
        let store = s.b.w.store(id).unwrap();
        saved.fields = store.fields();
        assert_eq!(saved.fields.will_not_buy, [30, 5, 2]);
        assert_eq!(saved.fields.will_only_buy, [9, 30, 7]);
        assert_eq!([30, 2, 8].map(|row| store.will_buy(row, 1)), [false, false, true]);
    }
    saved.fields.will_not_buy.clear();
    let only = Store::from_fields(&saved.fields);
    assert_eq!([9, 7, 8].map(|row| only.will_buy(row, 1)), [true, true, false]);
}

/// When a saved store is loaded, the store shall immediately hold the save's items alone, unmarked, with no limit on
/// its stock, and raise no inventory event. [LoadFromAreaStruct 0x007EB7F0: the flag 0x2 at 0x007EB862, no limit
/// 0x007EC082; SaveToStruct 0x007EB510 writes no mark]
#[test]
fn a_loaded_stores_stock_is_the_saves_alone() {
    let (s, store, queued) = loaded();
    assert_eq!(s.held(store), [("sword".to_owned(), 1)]);
    assert_eq!(mark(&s, s.b.w.backpack(store)[0]), StoreMark::Unmarked);
    assert_eq!(s.b.w.max_slots(store), crate::game::items::NO_ITEM_LIMIT);
    assert_eq!(s.b.w.pending_events().len(), queued, "no event");
}

/// If a store has no template, then the store shall immediately not be made. [LoadFromAreaStruct 0x007EB7F0]
#[test]
fn a_store_without_a_template_is_not_made() {
    let mut s = scene(StoreTemplate::default());
    let module = s.b.w.module();
    let store = s.b.w.add(ObjectType::Store, "s", "s", module, Vec3::ZERO);
    assert!(!s.b.with(|f| crate::game::store::load::load(
        &mut f.game,
        store,
        None,
        Source::Area(&StoreTemplate::default())
    )));
}

/// When a new store is made, the store shall immediately stock its template's entries in order by the ordinary add,
/// like entries merged, each with its StackSize and Infinite, none droppable. [LoadItemsFromTemplate 0x00761EC0,
/// ReadEntryFields 0x00753710, 0x007EC082]
#[test]
fn a_new_store_is_stocked_from_its_template_in_order() {
    let s = scene(stock_of(
        &[("arrows", 40, false), ("potion", 1, true), ("sword", 1, false)],
        |_| {},
    ));
    let held = [
        ("arrows".to_owned(), 40),
        ("potion".to_owned(), 1),
        ("sword".to_owned(), 1),
    ];
    assert_eq!(s.held(s.store), held);
    let stock = s.b.w.backpack(s.store).to_vec();
    let infinite: Vec<bool> = stock.iter().map(|i| s.item_infinite(*i)).collect();
    assert_eq!(infinite, [false, true, false]);
    assert!(stock.iter().all(|i| !s.b.w.item(*i).unwrap().droppable));
    assert_eq!(s.b.w.max_slots(s.store), crate::game::items::NO_ITEM_LIMIT);
    let s = scene(stock_of(&[("arrows", 10, false), ("arrows", 5, false)], |_| {}));
    assert_eq!(s.held(s.store), [("arrows".to_owned(), 15)], "like entries merged");
}

/// When a new store is stocked, the store shall immediately queue INVENTORY_ADDED (6) to itself for each entry added.
/// [LoadItemsFromTemplate 0x00761EC0 through the ordinary add, ItemPossessor::OnItemAdded 0x00763100]
#[test]
fn a_new_store_hears_each_entry_stocked() {
    let template = stock_of(&[("arrows", 10, false), ("arrows", 5, false)], |_| {});
    let mut s = scene(StoreTemplate::default());
    let module = s.b.w.module();
    let store = s.b.w.add(ObjectType::Store, "s", "s", module, Vec3::ZERO);
    let queued = s.b.w.pending_events().len();
    assert!(s.b.with(|f| crate::game::store::load::load(
        &mut f.game,
        store,
        Some(&template),
        Source::Area(&StoreTemplate::default())
    )));
    // The second entry merged whole onto the first: its destroy is queued too (`ItemLocation::Add` 0x00762354), and
    // only INVENTORY_ADDED is counted here.
    let added = s.b.w.pending_events()[queued..]
        .iter()
        .filter(|(to, q)| *to == store && q.event.kind == crate::game::items::EVENT_INVENTORY_ADDED)
        .count();
    assert_eq!(added, 2, "one INVENTORY_ADDED an entry");
}

/// When fields are read over a store, the store shall immediately take each number they have, 0 included, keep each
/// they lack, and append their rows in order, a row listed already listed again. [ReadFields 0x007EBDD0,
/// GetRawDword 0x0047C8E0, push_back 0x007EC1A9]
#[test]
fn fields_read_over_a_store_replace_its_numbers_and_append_its_rows() {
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
    let want = StoreFields {
        markup: Some(0),
        markdown: Some(100),
        money: Some(500),
        max_buy_price: Some(40),
        will_not_buy: vec![2, 30, 30, 9],
        will_only_buy: vec![27],
    };
    assert_eq!(store.fields(), want);
    let template = stock_of(&[], |_| {});
    let mut s = scene(StoreTemplate::default());
    let module = s.b.w.module();
    let id = s.b.w.add(ObjectType::Store, "s", "s", module, Vec3::ZERO);
    let area = StoreTemplate {
        fields: StoreFields {
            markdown: Some(60),
            will_only_buy: vec![27],
            ..Default::default()
        },
        items: Vec::new(),
    };
    assert!(s.b.with(|f| crate::game::store::load::load(&mut f.game, id, Some(&template), Source::Area(&area))));
    assert_eq!(
        marks(&s.b.w, id),
        (150, 60),
        "a new store: the area's fields over the template's"
    );
    let made = s.b.w.store(id).unwrap();
    assert!(made.will_buy(27, 1) && !made.will_buy(2, 1));
}
