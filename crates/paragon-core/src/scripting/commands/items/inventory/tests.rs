use crate::game::items::ItemData;
use crate::game::items::ItemTemplate;
use crate::game::items::loot::COPPER;
use crate::math::Vec3;
use crate::scripting::commands::names::COUNT_ITEMS_BY_TAG;
use crate::scripting::commands::names::GET_ITEMS_IN_INVENTORY;
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Int as I, Object as O, String as S};
use crate::test_support::{call, creature, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// 0x006A2EB7: the tag is matched exactly, by `std::operator==`: not lowered, and not the item's resref.
#[test]
fn count_items_by_tag_0x006a2ea0_matches_the_tag_exactly() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    // Tagged "Foo", its resref "foo": the lowercase query is the resref, which is not matched.
    let item = w.add(ObjectType::Item, "Foo", "foo", c, Vec3::ZERO);
    let mut data = ItemData::of(&ItemTemplate {
        base_item: 1,
        stack: 1,
        ..Default::default()
    });
    data.owner = c;
    w.insert_part(item, data);
    let pack = w.pack_of(c);
    w.holdings_mut(pack).unwrap().inventory.push(item);
    assert_eq!(call(&mut w, c, COUNT_ITEMS_BY_TAG, &[O(c), S("Foo".into())]), [I(1)]);
    assert_eq!(call(&mut w, c, COUNT_ITEMS_BY_TAG, &[O(c), S("foo".into())]), [I(0)]);
}

/// An item of `base` tagged `tag` held by `holder`, its plot flag `plot`.
fn item(w: &mut World, holder: u32, tag: &str, base: i32, plot: bool) -> u32 {
    let item = w.add(ObjectType::Item, tag, "i", holder, Vec3::ZERO);
    let mut data = ItemData::of(&ItemTemplate {
        base_item: base,
        stack: 1,
        ..Default::default()
    });
    data.owner = holder;
    data.plot = plot;
    w.insert_part(item, data);
    item
}

/// An item of `base` tagged `tag` in `holder`'s pack, its plot flag `plot`.
fn carried(w: &mut World, holder: u32, tag: &str, base: i32, plot: bool) -> u32 {
    let item = item(w, holder, tag, base, plot);
    let pack = w.pack_of(holder);
    w.holdings_mut(pack).unwrap().inventory.push(item);
    item
}

/// An item of `base` tagged `tag` worn by `c` in `slot`.
fn worn(w: &mut World, c: u32, slot: i32, tag: &str, base: i32) -> u32 {
    let item = item(w, c, tag, base, false);
    w.holdings_mut(c).unwrap().equipped.insert(slot, item);
    item
}

/// GetItemsInInventory's list for `of`, with the option, base type, tag and bIgnorePlotItems given.
fn list(w: &mut World, of: u32, option: i32, base: i32, tag: &str, ignore_plot: i32) -> Vec<Value> {
    let got = call(
        w,
        of,
        GET_ITEMS_IN_INVENTORY,
        &[O(of), I(option), I(base), S(tag.into()), I(ignore_plot)],
    );
    let [Value::Array(_, items)] = got.as_slice() else {
        panic!("{got:?}")
    };
    items.to_vec()
}

/// By the option: 0 or below skips the equipment (0x0067255C, `JLE`) and lists the Inventory, its Backpack's
/// items before its PlotItems' (`Inventory::CreateIterator` 0x00740530); 1 lists the equipment, then the Inventory
/// (0x0067255C then 0x00672655); 2 lists the equipment and ends before the Inventory (0x00672655).
#[test]
fn get_items_in_inventory_0x00672410_lists_by_the_option() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let wearing = worn(&mut w, c, 1, "w", 1);
    let plot = carried(&mut w, c, "p", 1, true);
    let plain = carried(&mut w, c, "b", 1, false);
    for (option, listed) in [
        (0, vec![O(plain), O(plot)]),
        (-1, vec![O(plain), O(plot)]),
        (1, vec![O(wearing), O(plain), O(plot)]),
        (2, vec![O(wearing)]),
    ] {
        assert_eq!(list(&mut w, c, option, 0, "", 0), listed, "option {option}");
    }
}

/// `Inventory::Add` (0x00740950) routes non-plot copper to Money only when `IsPartyInventory(ownerId)`; on the party
/// it is not listed, while on a non-party creature copper lives in Backpack and is listed.
#[test]
fn get_items_in_inventory_0x00672410_hides_party_money_copper_and_lists_npc_copper() {
    let (mut w, area) = world();
    let hero = w.hero();
    carried(&mut w, hero, "c", COPPER, false);
    let hero_plain = carried(&mut w, hero, "b", 1, false);
    assert_eq!(list(&mut w, hero, 0, 0, "", 0), [O(hero_plain)]);
    assert_eq!(list(&mut w, hero, 0, 0, "", 1), [O(hero_plain)]);
    assert!(list(&mut w, hero, 0, COPPER, "", 0).is_empty());

    let npc = creature(&mut w, area, 0, Vec3::ZERO);
    let npc_coin = carried(&mut w, npc, "c", COPPER, false);
    let npc_plain = carried(&mut w, npc, "b", 1, false);
    assert_eq!(list(&mut w, npc, 0, 0, "", 0), [O(npc_coin), O(npc_plain)]);
    assert_eq!(list(&mut w, npc, 0, 0, "", 1), [O(npc_coin), O(npc_plain)]);
    assert_eq!(list(&mut w, npc, 0, COPPER, "", 0), [O(npc_coin)]);
}

/// `Inventory::FindLocationFor` (0x0073F710) tests the plot byte first: a plot copper item is a PlotItems' item,
/// and is listed after the Backpack's without bIgnorePlotItems.
#[test]
fn get_items_in_inventory_0x00672410_lists_plot_copper_with_the_plot_items() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let coin = carried(&mut w, c, "c", COPPER, true);
    let plain = carried(&mut w, c, "b", 1, false);
    assert_eq!(list(&mut w, c, 0, 0, "", 0), [O(plain), O(coin)]);
    assert_eq!(list(&mut w, c, 0, 0, "", 1), [O(plain)]);
}

/// 0x0067266B, 0x00672676: with bIgnorePlotItems the Inventory's Backpack (+0x8) alone is walked; the equipment is
/// listed as ever.
#[test]
fn get_items_in_inventory_0x00672410_ignore_plot_walks_the_backpack_alone() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let plain = carried(&mut w, c, "b", 1, false);
    carried(&mut w, c, "p", 1, true);
    let wearing = worn(&mut w, c, 1, "w", 1);
    assert_eq!(list(&mut w, c, 1, 0, "", 1), [O(wearing), O(plain)]);
}

/// 0x006725B3..0x006725DC: a base type of 0 matches anything, another only an item of that base type, worn or
/// carried.
#[test]
fn get_items_in_inventory_0x00672410_filters_by_base_type() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let a = carried(&mut w, c, "a", 3, false);
    let b = carried(&mut w, c, "b", 4, false);
    let wa = worn(&mut w, c, 1, "w", 3);
    let wb = worn(&mut w, c, 2, "x", 4);
    assert_eq!(list(&mut w, c, 1, 0, "", 0), [O(wa), O(wb), O(a), O(b)]);
    assert_eq!(list(&mut w, c, 1, 3, "", 0), [O(wa), O(a)]);
    assert!(list(&mut w, c, 1, 5, "", 0).is_empty());
}

/// 0x006725DE and `std::operator==` (0x004C0DE0): an empty tag matches anything, another only that tag, case and
/// all.
#[test]
fn get_items_in_inventory_0x00672410_matches_the_tag_exactly() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let upper = carried(&mut w, c, "Bag", 1, false);
    let lower = carried(&mut w, c, "bag", 1, false);
    let wearing = worn(&mut w, c, 1, "Bag", 1);
    assert_eq!(list(&mut w, c, 1, 0, "Bag", 0), [O(wearing), O(upper)]);
    assert_eq!(list(&mut w, c, 0, 0, "bag", 0), [O(lower)]);
    assert_eq!(list(&mut w, c, 0, 0, "", 0), [O(upper), O(lower)]);
}

/// 0x0067283A..0x006729FF: a placeable's and a store's items are filtered by the tag alone, whatever the option,
/// base type and bIgnorePlotItems; a plot item and copper are listed too.
#[test]
fn get_items_in_inventory_0x00672410_lists_a_placeable_or_store_by_tag_alone() {
    let (mut w, area) = world();
    for kind in [ObjectType::Placeable, ObjectType::Store] {
        let o = w.add(kind, "o", "o", area, Vec3::ZERO);
        let plot = carried(&mut w, o, "t", 1, true);
        let coin = carried(&mut w, o, "t", COPPER, false);
        carried(&mut w, o, "T", 1, false);
        assert_eq!(list(&mut w, o, 2, 99, "t", 1), [O(plot), O(coin)], "{kind:?}");
        assert_eq!(list(&mut w, o, 0, 0, "", 0).len(), 3, "{kind:?}");
    }
}

/// 0x00672A12: an object that is no creature, placeable or store, or no object at all, gets an empty array.
#[test]
fn get_items_in_inventory_0x00672410_lists_nothing_for_any_other_object() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let item = carried(&mut w, c, "b", 1, false);
    let module = w.module();
    assert!(list(&mut w, area, 1, 0, "", 0).is_empty());
    assert!(list(&mut w, module, 1, 0, "", 0).is_empty());
    assert!(list(&mut w, item, 1, 0, "", 0).is_empty());
    assert!(list(&mut w, 0x7FFF_0000, 1, 0, "", 0).is_empty());
}
