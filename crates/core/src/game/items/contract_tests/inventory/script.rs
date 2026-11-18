//! What a script reads and does through the inventory's commands: counting and finding by tag, the backpack's size, moving,
//! making items on an object, and the pool a follower joins.

use super::*;
use crate::gui::GameMode;
use crate::scripting::commands::names::{
    CREATE_ITEM_ON_OBJECT, GET_CREATURE_MONEY, GET_ITEM_POSSESSED_BY, MOVE_ALL_ITEMS, MOVE_ITEM,
    RESTORE_PARTY_INVENTORY, STORE_PARTY_INVENTORY,
};

/// One row of CountItemsByTag over a holder of ten arrows and a sword whose stack field is 4: the tag and the count.
struct Asked {
    tag: &'static str,
    count: i32,
}

impl Asked {
    const fn new(tag: &'static str, count: i32) -> Self {
        Self { tag, count }
    }
}

const ASKED: [Asked; 4] = [
    Asked::new("arrows", 10),
    Asked::new("sword", 1),
    Asked::new("ARROWS", 0),
    Asked::new("shield", 0),
];

/// When CountItemsByTag is run on a holder, the item script commands shall immediately answer the count of its items of
/// the exact tag, a stack counting its size and any other item 1. [`ItemPossessor::CountItemsByTag` 0x007630D0,
/// `Backpack::CountByTag` 0x007615F0 at 0x00761657, 0x00761671, 0x0076167A]
#[test]
fn count_items_by_tag_counts_a_stack_by_its_size_and_a_lone_item_as_one() {
    let mut g = Bench::new();
    let caller = g.stranger();
    for (kind, holder) in holders(&mut g) {
        put(&mut g, "arrows", 10, holder);
        let sword = put(&mut g, "sword", 1, holder);
        g.data(sword).stack = 4;
        for Asked { tag, count: want } in ASKED {
            assert_eq!(count(&mut g, caller, holder, tag), [I(want)], "{kind:?} {tag}");
        }
    }
}

/// If CountItemsByTag is run on what holds no items, then the item script commands shall immediately answer 0 and push
/// one int. [`ScriptCommand::COUNTITEMSBYTAG` 0x00666210 at 0x00666267, 0x006662A0, 0x006662B9]
#[test]
fn count_items_by_tag_on_a_non_possessor_answers_0() {
    let mut g = Bench::new();
    let c = g.stranger();
    let sword = g.create("sword", c, 1);
    let area = g.area;
    for o in [area, sword, OBJECT_INVALID] {
        assert_eq!(count(&mut g, c, o, "sword"), [I(0)]);
    }
    assert_eq!(count(&mut g, c, c, "sword"), [I(1)]);
}

/// When CountItemsByTag is run on a creature or the party, the inventory shall immediately count its backpack and plot
/// items, never its money. [`Inventory::CreateIterator` 0x00740530; `Inventory::FindLocationFor` 0x0073F710 at
/// 0x0073F714, 0x0073F739]
#[test]
fn count_items_by_tag_leaves_out_the_money_and_counts_plot_items() {
    let mut g = Bench::new();
    let caller = g.stranger();
    for holder in [caller, g.w.party()] {
        let copper = put(&mut g, "sword", 50, holder);
        g.w.get_mut(copper).unwrap().tag = "coin".into();
        g.data(copper).base_item = crate::game::items::loot::COPPER;
        let plot = put(&mut g, "sword", 1, holder);
        g.data(plot).plot = true;
        g.w.get_mut(plot).unwrap().tag = "coin".into();
        assert_eq!(count(&mut g, caller, holder, "coin"), [I(1)]);
    }
}

/// When CountItemsByTag is run on a placeable or a store, the item location shall immediately count its one list whole,
/// a copper item included. [`ItemPossessor::CountItemsByTag` 0x007630D0: only an Inventory's iterator 0x00740530 leaves
/// the money out]
#[test]
fn count_items_by_tag_counts_a_placeables_and_a_stores_copper() {
    let mut g = Bench::new();
    let caller = g.stranger();
    let chest = g.chest();
    let shop = g.w.add(ObjectType::Store, "shop", "shop", g.area, Vec3::ZERO);
    for holder in [chest, shop] {
        let copper = put(&mut g, "copper", 50, holder);
        g.w.get_mut(copper).unwrap().tag = "coin".into();
        assert_eq!(count(&mut g, caller, holder, "coin"), [I(1)]);
    }
}

/// When GetItemPossessedBy is run on a creature, the item script commands shall immediately answer its first item of the
/// tag in this order: backpack, plot items, worn items, each weapon set's storage. [`ItemPossessor::GetItemByTag`
/// 0x00761640; `EquipmentItemIteratorImpl` 0x00797510 at 0x00797561]
#[test]
fn get_item_possessed_by_answers_in_the_order_of_the_inventorys_lists() {
    let mut g = Bench::new();
    let c = g.stranger();
    let packed = g.create("sword", c, 1);
    let plot = g.loose("sword");
    g.data(plot).plot = true;
    assert!(moved(&mut g, plot, c, NO_CAN_ADD));
    let worn = g.loose("sword");
    assert!(g.equip_item(c, worn, MAIN, -1));
    let stored = g.loose("sword");
    assert!(g.equip_item(c, stored, MAIN, 1));
    for expected in [packed, plot, worn, stored] {
        assert_eq!(g.call(c, GET_ITEM_POSSESSED_BY, &[O(c), s("sword")]), [O(expected)]);
        g.with(|f| crate::game::items::inventory::take_item(&mut f.game, expected));
    }
    assert_eq!(
        g.call(c, GET_ITEM_POSSESSED_BY, &[O(c), s("sword")]),
        [O(OBJECT_INVALID)]
    );
}

/// When GetItemPossessedBy is run, the item script commands shall immediately answer no item for a tag of another case
/// and for what holds no items. [`ItemPossessor::GetItemByTag` 0x00761640; `GetItemPossessorById` 0x005D5C20]
#[test]
fn get_item_possessed_by_answers_no_item_for_another_case_or_a_non_possessor() {
    let mut g = Bench::new();
    let c = g.stranger();
    g.create("sword", c, 1);
    let area = g.area;
    assert_eq!(
        g.call(c, GET_ITEM_POSSESSED_BY, &[O(c), s("SWORD")]),
        [O(OBJECT_INVALID)]
    );
    assert_eq!(
        g.call(c, GET_ITEM_POSSESSED_BY, &[O(area), s("sword")]),
        [O(OBJECT_INVALID)]
    );
}

/// bIgnorePlotItems of GetItemsInInventory.
const KEEP_PLOT: i32 = 0;
const IGNORE_PLOT: i32 = 1;

/// One row of GetItemsInInventory on a creature holding a robe tagged "Bag" and a plot sword tagged "bag": the tag
/// asked, bIgnorePlotItems, and the items listed (indices into [robe, sword]).
struct Listing {
    case: &'static str,
    tag: &'static str,
    ignore_plot: i32,
    want: &'static [usize],
}

impl Listing {
    const fn new(case: &'static str, tag: &'static str, ignore_plot: i32, want: &'static [usize]) -> Self {
        Self {
            case,
            tag,
            ignore_plot,
            want,
        }
    }
}

const LISTINGS: [Listing; 3] = [
    Listing::new("the exact tag", "Bag", KEEP_PLOT, &[0]),
    Listing::new("no tag", "", KEEP_PLOT, &[0, 1]),
    Listing::new("plot items left out", "", IGNORE_PLOT, &[0]),
];

/// When GetItemsInInventory is run on a creature, the item script commands shall immediately list its backpack and plot
/// items of the exact tag asked, never its copper. [`ScriptCommand::GETITEMSININVENTORY` 0x00672410;
/// `Inventory::CreateIterator` 0x00740530]
#[test]
fn get_items_in_inventory_filters_by_exact_tag_plot_and_never_lists_copper() {
    let mut g = Bench::new();
    let c = g.stranger();
    let robe = g.create("robe", c, 1);
    g.w.get_mut(robe).unwrap().tag = "Bag".into();
    let sword = g.create("sword", c, 1);
    g.w.get_mut(sword).unwrap().tag = "bag".into();
    g.data(sword).plot = true;
    g.create("copper", c, 1);
    for Listing {
        case,
        tag,
        ignore_plot,
        want,
    } in LISTINGS
    {
        let listed = g.call(c, GET_ITEMS_IN_INVENTORY, &[O(c), I(0), I(0), s(tag), I(ignore_plot)]);
        let [Value::Array(_, items)] = &listed[..] else {
            panic!("{listed:?}")
        };
        let items_want: Vec<Value> = want.iter().map(|&i| O([robe, sword][i])).collect();
        assert_eq!(items.to_vec(), items_want, "{case}");
    }
}

/// When GetItemsInInventory is run on a placeable, the item location shall immediately list its items by the tag alone,
/// whatever the base type and option asked, and none on what holds no items. [`ScriptCommand::GETITEMSININVENTORY`
/// 0x00672410]
#[test]
fn get_items_in_inventory_lists_a_placeables_items_by_tag_alone() {
    let mut g = Bench::new();
    let c = g.stranger();
    let chest = g.chest();
    let robe = g.create("robe", chest, 1);
    g.w.get_mut(robe).unwrap().tag = "Bag".into();
    let wrong_base = g.data(robe).base_item + 1;
    let listed = g.call(
        c,
        GET_ITEMS_IN_INVENTORY,
        &[O(chest), I(2), I(wrong_base), s("Bag"), I(1)],
    );
    let [Value::Array(_, items)] = &listed[..] else {
        panic!("{listed:?}")
    };
    assert_eq!(items.to_vec(), [O(robe)]);
    let module = g.w.module();
    let listed = g.call(c, GET_ITEMS_IN_INVENTORY, &[O(module), I(0), I(0), s(""), I(0)]);
    let [Value::Array(_, items)] = &listed[..] else {
        panic!("{listed:?}")
    };
    assert!(items.is_empty());
}

/// One row of a backpack size: the case and the size asked, with the size a creature then answers.
struct Size {
    case: &'static str,
    asked: i32,
    size: i32,
}

impl Size {
    const fn new(case: &'static str, asked: i32, size: i32) -> Self {
        Self { case, asked, size }
    }
}

const SIZES: [Size; 7] = [
    Size::new("500 is 125", 500, 125),
    Size::new("125", 125, 125),
    Size::new("124", 124, 124),
    Size::new("60", 60, 60),
    Size::new("1", 1, 1),
    Size::new("0 is 1", 0, 1),
    Size::new("-4 is 1", -4, 1),
];

/// When SetMaxInventorySize is run on a creature outside the pool, the item script commands shall immediately set its
/// backpack's size to the size asked clamped to 1 through 125, not the hero's. [`ScriptCommand::SETMAXINVENTORYSIZE`
/// 0x0066C340 at 0x0066C3A3, 0x0066C3A8, 0x0066C3E2]
#[test]
fn set_max_inventory_size_clamps_to_1_through_125() {
    for Size { case, asked, size } in SIZES {
        let mut g = Bench::new();
        let (c, hero) = (g.stranger(), g.w.hero());
        g.call(c, SET_MAX_INVENTORY_SIZE, &[I(asked), O(c)]);
        assert_eq!(g.call(c, GET_MAX_INVENTORY_SIZE, &[O(c)]), [I(size)], "{case}");
        assert_eq!(g.w.max_slots(hero), DEFAULT_BACKPACK, "{case}");
    }
}

/// When GetMaxInventorySize is run on a pool member, the item script commands shall immediately answer the party's
/// backpack size, one set through any member being every member's. [`ScriptCommand::GETMAXINVENTORYSIZE` 0x0066C2A0 at
/// 0x0066C309: +0xBF0 is the party's Inventory]
#[test]
fn a_pool_members_backpack_size_is_the_partys() {
    let mut g = Bench::new();
    let (hero, follower) = (g.w.hero(), g.stranger());
    g.call(hero, SET_FOLLOWER_STATE, &[O(follower), I(1)]);
    g.call(hero, SET_MAX_INVENTORY_SIZE, &[I(40), O(hero)]);
    assert_eq!(g.call(hero, GET_MAX_INVENTORY_SIZE, &[O(follower)]), [I(40)]);
    g.call(hero, SET_MAX_INVENTORY_SIZE, &[I(50), O(follower)]);
    assert_eq!(g.call(hero, GET_MAX_INVENTORY_SIZE, &[O(hero)]), [I(50)]);
}

/// When GetMaxInventorySize or SetMaxInventorySize is given OBJECT_INVALID, the item script commands shall immediately
/// take the controlled creature, and with none controlled answer -1 and set nothing.
/// [`ScriptCommand::GETMAXINVENTORYSIZE` 0x0066C2A0 at 0x0066C2D5; `SETMAXINVENTORYSIZE` 0x0066C340 at 0x0066C394,
/// 0x0066C3BF; `GetControlledCreatureId` 0x005D5CA0 at 0x005D5CAE]
#[test]
fn object_invalid_is_the_controlled_creature_or_none() {
    let mut g = Bench::new();
    let (hero, c) = (g.w.hero(), g.stranger());
    g.w.party_state.selection.put(&[c]);
    g.call(hero, SET_MAX_INVENTORY_SIZE, &[I(30), O(OBJECT_INVALID)]);
    assert_eq!((g.w.max_slots(c), g.w.max_slots(hero)), (30, DEFAULT_BACKPACK));
    assert_eq!(g.call(hero, GET_MAX_INVENTORY_SIZE, &[O(OBJECT_INVALID)]), [I(30)]);
    g.w.party_state.selection.put(&[]);
    g.call(hero, SET_MAX_INVENTORY_SIZE, &[I(10), O(OBJECT_INVALID)]);
    assert_eq!(
        (g.w.max_slots(c), g.w.max_slots(hero)),
        (30, DEFAULT_BACKPACK),
        "nothing set"
    );
    assert_eq!(g.call(hero, GET_MAX_INVENTORY_SIZE, &[O(OBJECT_INVALID)]), [I(-1)]);
}

/// When GetMaxInventorySize or SetMaxInventorySize is given what is no creature, the item script commands shall
/// immediately answer -1 and leave it as it was. [`ScriptCommand::GETMAXINVENTORYSIZE` 0x0066C2A0 at 0x0066C2EC;
/// `SETMAXINVENTORYSIZE` 0x0066C340 at 0x0066C3BF]
#[test]
fn the_backpack_size_of_what_is_no_creature_is_minus_1_and_not_set() {
    let mut g = Bench::new();
    let c = g.stranger();
    let chest = g.chest();
    let sword = g.create("sword", c, 1);
    let area = g.area;
    for o in [chest, sword, area] {
        let before = g.w.max_slots(o);
        g.call(c, SET_MAX_INVENTORY_SIZE, &[I(30), O(o)]);
        assert_eq!(g.w.max_slots(o), before);
        assert_eq!(g.call(c, GET_MAX_INVENTORY_SIZE, &[O(o)]), [I(-1)]);
    }
}

/// When SetMaxInventorySize sets a size below the count, the item script commands shall immediately keep every item
/// held, the size reading as set. [`ListItemLocation::SetMaxInventorySize` 0x007CA4F0: the attribute alone is stored]
#[test]
fn a_size_below_the_count_drops_nothing() {
    let mut g = Bench::new();
    let c = g.stranger();
    let (sword, arrows) = (g.create("sword", c, 1), g.create("arrows", c, 5));
    g.call(c, SET_MAX_INVENTORY_SIZE, &[I(1), O(c)]);
    assert_eq!(g.w.max_slots(c), 1);
    assert!(g.w.backpack(c).contains(&sword) && g.w.backpack(c).contains(&arrows));
}

/// When MoveItem is run, the item script commands shall immediately move the third object into the second, whoever holds
/// it and whatever source is given, into a target with no room too, pushing nothing. [`ScriptCommand::MOVEITEM`
/// 0x00665EF0 at 0x00665FCF, `ForScript_MoveItem` 0x007633F0 at 0x00763417]
#[test]
fn move_item_moves_the_item_from_whoever_holds_it_ignoring_the_targets_room() {
    let mut g = Bench::new();
    let (from, to, bystander) = (g.chest(), g.chest(), g.chest());
    g.w.set_max_slots(to, 0);
    let sword = g.create("sword", from, 1);
    assert!(g.call(from, MOVE_ITEM, &[O(bystander), O(to), O(sword)]).is_empty());
    assert_eq!(held(&g, to), [sword]);
    assert!(held(&g, from).is_empty() && held(&g, bystander).is_empty());
}

/// If MoveItem is given a source or target that holds no items, or a third object that is no item, then the item script
/// commands shall immediately move nothing. [`ScriptCommand::MOVEITEM` 0x00665EF0 at 0x00665FB6, 0x00665FBA, 0x00665FBE]
#[test]
fn move_item_moves_nothing_for_a_non_possessor_or_a_non_item() {
    let mut g = Bench::new();
    let (from, to) = (g.chest(), g.chest());
    let sword = g.create("sword", from, 1);
    let area = g.area;
    for bad in [area, sword, OBJECT_INVALID] {
        g.call(from, MOVE_ITEM, &[O(bad), O(to), O(sword)]);
        g.call(from, MOVE_ITEM, &[O(from), O(bad), O(sword)]);
    }
    g.call(from, MOVE_ITEM, &[O(from), O(to), O(to)]);
    assert_eq!(held(&g, from), [sword]);
    assert_eq!(g.w.get(sword).unwrap().item.as_ref().unwrap().owner, from);
    assert!(held(&g, to).is_empty());
}

/// When MoveAllItems is run, the item script commands shall immediately move the first object's items into the second's,
/// its worn items staying, pushing nothing. [`ScriptCommand::MOVEALLITEMS` 0x00666020 at 0x00666099,
/// `ForScript_MoveAllItems` 0x00763570 at 0x007635CC]
#[test]
fn move_all_items_moves_the_backpack_and_leaves_what_is_worn() {
    let mut g = Bench::new();
    let c = g.stranger();
    let chest = g.chest();
    let worn = g.loose("sword");
    assert!(g.equip_item(c, worn, MAIN, -1));
    let carried = g.create("shield", c, 1);
    assert!(g.call(c, MOVE_ALL_ITEMS, &[O(c), O(chest)]).is_empty());
    assert_eq!(held(&g, chest), [carried]);
    assert_eq!(g.slot(c, MAIN), Some(worn));
}

/// If MoveAllItems is given a source or target that holds no items, then the item script commands shall immediately move
/// nothing, the source keeping its items. [`ScriptCommand::MOVEALLITEMS` 0x00666020 at 0x0066608A, 0x0066608E]
#[test]
fn move_all_items_moves_nothing_for_a_non_possessor() {
    let mut g = Bench::new();
    let (from, to) = (g.chest(), g.chest());
    let sword = g.create("sword", from, 1);
    let area = g.area;
    for bad in [area, sword, OBJECT_INVALID] {
        g.call(from, MOVE_ALL_ITEMS, &[O(bad), O(to)]);
        g.call(from, MOVE_ALL_ITEMS, &[O(from), O(bad)]);
    }
    assert_eq!(held(&g, from), [sword]);
    assert!(held(&g, to).is_empty());
}

/// When MoveAllItems is run into a target with room for one, the item script commands shall immediately move the
/// backpack's items in order, then the plot items, up to the target's room. [`ItemLocation::MoveAllItems` 0x00762E90,
/// `MoveItemList` 0x00762D60; `Inventory::CreateIterator` 0x00740530 at 0x00740566, 0x00740582]
#[test]
fn move_all_items_moves_what_fits_backpack_first_and_keeps_the_rest() {
    let mut g = Bench::new();
    let c = g.stranger();
    let plot = g.create("sword", c, 1);
    g.data(plot).plot = true;
    let plain = g.create("shield", c, 1);
    let chest = g.chest();
    g.w.set_max_slots(chest, 1);
    g.call(c, MOVE_ALL_ITEMS, &[O(c), O(chest)]);
    assert_eq!(held(&g, chest), [plain], "the backpack's item goes first");
    assert_eq!(g.w.backpack(c).to_vec(), [plot], "the refused plot item stays");
}

/// When MoveAllItems is run on a creature or the party, the item script commands shall immediately move its backpack and
/// plot items but not its copper, and on a placeable its copper too. [`ForScript_MoveAllItems` 0x00763570;
/// `Inventory::CreateIterator` 0x00740530]
#[test]
fn move_all_items_leaves_an_inventorys_copper_and_moves_a_placeables() {
    let mut g = Bench::new();
    for (kind, from) in holders(&mut g).into_iter().take(3) {
        let plain = put(&mut g, "sword", 1, from);
        let copper = put(&mut g, "copper", 50, from);
        let to = g.chest();
        g.call(from, MOVE_ALL_ITEMS, &[O(from), O(to)]);
        let moved_items = held(&g, to);
        assert!(moved_items.contains(&plain), "{kind:?}");
        assert_eq!(moved_items.contains(&copper), kind == ObjectType::Placeable, "{kind:?}");
    }
}

/// One row of CreateItemOnObject: the resref, the count, and the stacks left in the creature's backpack.
struct Make {
    case: &'static str,
    resref: &'static str,
    count: i32,
    stacks: &'static [i32],
}

impl Make {
    const fn new(case: &'static str, resref: &'static str, count: i32, stacks: &'static [i32]) -> Self {
        Self {
            case,
            resref,
            count,
            stacks,
        }
    }
}

const MAKES: [Make; 4] = [
    Make::new("three that do not stack", "sword", 3, &[1, 1, 1]),
    Make::new("full stacks", "arrows", 150, &[ARROWS_STACK, 51]),
    Make::new("a count of 0", "sword", 0, &[]),
    Make::new("a negative count", "sword", -2, &[]),
];

/// When CreateItemOnObject is run on a creature, the item script commands shall immediately make count items of the
/// template in its backpack, in full stacks for a stacking item. [`ScriptCommand::CREATEITEMONOBJECT` 0x00673630,
/// `ForScript_MoveItemList` 0x007634B0, `CreateItemsFromTemplate` 0x00759612]
#[test]
fn create_item_on_object_makes_count_items_in_full_stacks() {
    for Make {
        case,
        resref,
        count,
        stacks,
    } in MAKES
    {
        let mut g = Bench::new();
        let c = g.stranger();
        g.call(
            c,
            CREATE_ITEM_ON_OBJECT,
            &[r(resref), O(c), I(count), s(""), I(0), I(1)],
        );
        let mut got: Vec<i32> = g.w.backpack(c).iter().map(|&i| g.stack(i)).collect();
        got.sort_unstable_by(|a, b| b.cmp(a));
        assert_eq!(got, stacks, "{case}");
    }
}

/// When CreateItemOnObject is run, the item script commands shall immediately give every item made the droppable flag
/// asked and answer one of them; the tag each gets is the item's requirement (item/make.rs).
/// [`ScriptCommand::CREATEITEMONOBJECT` 0x00673630]
#[test]
fn create_item_on_object_sets_every_items_droppable_flag_and_answers_one() {
    let mut g = Bench::new();
    let c = g.stranger();
    let made = g.call(c, CREATE_ITEM_ON_OBJECT, &[r("sword"), O(c), I(3), s("x"), I(0), I(0)]);
    let items = g.w.backpack(c).to_vec();
    assert_eq!(items.len(), 3);
    for &i in &items {
        assert!(!g.data(i).droppable);
    }
    let [O(last)] = made[..] else { panic!("{made:?}") };
    assert!(items.contains(&last));
}

/// If CreateItemOnObject is run on what holds no items, then the item script commands shall immediately make nothing and
/// answer no object. [`ScriptBackend::ForScript_MoveItemList` 0x007634B0 at 0x00763519]
#[test]
fn create_item_on_object_makes_nothing_on_a_non_possessor() {
    let mut g = Bench::new();
    let c = g.stranger();
    let area = g.area;
    let made = g.call(
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("sword"), O(area), I(1), s(""), I(0), I(1)],
    );
    assert_eq!(made, [O(OBJECT_INVALID)]);
    assert!(held(&g, area).is_empty());
}

/// When CreateItemOnObject is run on a creature or a placeable whose backpack is full, the item script commands shall
/// immediately add the items made all the same, and make a placeable interactive. [`ScriptCommand::CREATEITEMONOBJECT`
/// 0x00673630: the flag 0x10; `SetObjectInteractive` 0x0069BA70 at 0x00673896]
#[test]
fn create_item_on_object_ignores_a_full_backpack_and_makes_a_placeable_interactive() {
    let mut g = Bench::new();
    let c = g.stranger();
    g.w.set_max_slots(c, 1);
    g.create("sword", c, 1);
    let shield = g.create("shield", c, 1);
    assert!(g.w.backpack(c).contains(&shield), "a full backpack takes the item made");
    let chest = g.chest();
    g.create("sword", chest, 1);
    assert_eq!(g.w.get(chest).unwrap().state.get("interactive"), Some(&1));
}

/// What an alert row makes an item on, whether the notification is suppressed, and the game's state.
#[derive(Clone, Copy)]
enum Maker {
    Member,
    Stranger,
}

const NOTIFY: i32 = 0;
const SUPPRESS: i32 = 1;
const PLAYING: bool = false;
const LOADING: bool = true;
const ALERTS: bool = true;
const NO_ALERTS: bool = false;

/// One row of the "Items received" alert: who the item is made on, bSuppressNotification, whether the game is loading,
/// and whether the alert is raised.
struct Made {
    case: &'static str,
    on: Maker,
    suppress: i32,
    loading: bool,
    alert: bool,
}

impl Made {
    const fn new(case: &'static str, on: Maker, suppress: i32, loading: bool, alert: bool) -> Self {
        Self {
            case,
            on,
            suppress,
            loading,
            alert,
        }
    }
}

const MADE: [Made; 4] = [
    Made::new("a party member", Maker::Member, NOTIFY, PLAYING, ALERTS),
    Made::new("suppressed", Maker::Member, SUPPRESS, PLAYING, NO_ALERTS),
    Made::new("outside the party", Maker::Stranger, NOTIFY, PLAYING, NO_ALERTS),
    Made::new("while loading", Maker::Member, NOTIFY, LOADING, NO_ALERTS),
];

/// When CreateItemOnObject is run on a party member, the party shall immediately raise the "Items received" alert unless
/// the notification is suppressed or the game is loading. [`CCParty::OnItemAdded` 0x006313A0, 0x00629620;
/// `CREATEITEMONOBJECT` 0x00673630] Lodged here, the party's at its rollout.
#[test]
fn items_made_for_the_party_raise_the_alert_unless_suppressed_or_loading() {
    for Made {
        case,
        on,
        suppress,
        loading,
        alert,
    } in MADE
    {
        let mut g = Bench::new();
        let hero = g.w.hero();
        let to = match on {
            Maker::Member => hero,
            Maker::Stranger => g.stranger(),
        };
        if loading {
            g.w.game_mode_controller.set_mode_for_test(GameMode::Loading);
        }
        g.w.interface.items_alert = false;
        g.call(
            hero,
            CREATE_ITEM_ON_OBJECT,
            &[r("boots"), O(to), I(1), s(""), I(suppress), I(1)],
        );
        assert_eq!(g.w.interface.items_alert, alert, "{case}");
    }
}

/// When a creature joins the party's pool, the party shall immediately move its backpack into the party's, its money
/// into the purse and leave its own inventory empty. [`CCCreature::ChangePartyMembership` 0x006A8C10, 0x006A29A0] Lodged
/// here, the party's at its rollout.
#[test]
fn a_creature_joining_the_pool_moves_its_pack_and_money_into_the_partys() {
    let mut g = Bench::new();
    let (hero, follower, party) = (g.w.hero(), g.stranger(), g.w.party());
    let mine = g.create("robe", hero, 1);
    let spare = g.create("shield", follower, 1);
    let plot = g.create("sword", follower, 1);
    g.data(plot).plot = true;
    g.call(hero, SET_CREATURE_MONEY, &[I(7500), O(hero), I(0)]);
    g.call(hero, SET_CREATURE_MONEY, &[I(40), O(follower), I(0)]);
    g.call(hero, SET_FOLLOWER_STATE, &[O(follower), I(2)]);
    assert!(held(&g, follower).is_empty());
    assert_eq!(held(&g, party), [mine, spare, plot]);
    assert_eq!(g.w.get(spare).unwrap().item.as_ref().unwrap().owner, party);
    assert_eq!(g.w.money(party), 7540);
    assert!(!g.w.get(follower).unwrap().state.contains_key("money"));
    assert_eq!(g.call(hero, GET_CREATURE_MONEY, &[O(follower)]), [I(7540)]);
}

/// When a creature leaves the party's pool, the party shall immediately leave everything with the party and give it an
/// empty inventory. [`CCCreature::ChangePartyMembership` 0x006A29A0: a new empty Inventory] Lodged here, the party's at
/// its rollout.
#[test]
fn a_creature_leaving_the_pool_leaves_everything_with_the_party() {
    let mut g = Bench::new();
    let (hero, follower) = (g.w.hero(), g.stranger());
    let mine = g.create("robe", hero, 1);
    g.call(hero, SET_FOLLOWER_STATE, &[O(follower), I(2)]);
    g.call(hero, SET_FOLLOWER_STATE, &[O(follower), I(0)]);
    assert_eq!(g.w.backpack(hero), [mine]);
    assert!(g.w.backpack(follower).is_empty());
    assert_eq!(g.call(hero, GET_CREATURE_MONEY, &[O(follower)]), [I(0)]);
}

/// When a creature joins the party's pool, the party shall immediately merge its stacks onto the party's, keep the
/// party's limit and delete what fits nowhere, raising no inventory event. [`CCCreature::ChangePartyMembership`
/// 0x006A8C10: the old Inventory deleted at 0x006A8CCF] Lodged here, the party's at its rollout.
#[test]
fn a_pool_join_merges_stacks_keeps_the_limit_and_raises_no_event() {
    let mut g = Bench::new();
    let (hero, follower, party) = (g.w.hero(), g.stranger(), g.w.party());
    let quiver = g.create("arrows", hero, 5);
    let theirs = g.create("arrows", follower, 3);
    let (sword, shield) = (g.create("sword", follower, 1), g.create("shield", follower, 1));
    g.w.set_max_slots(party, 2);
    let events = (queued(&g, ADDED).len(), queued(&g, REMOVED).len());
    g.call(hero, SET_FOLLOWER_STATE, &[O(follower), I(1)]);
    assert_eq!(held(&g, party), [quiver, sword]);
    assert_eq!(g.stack(quiver), 8);
    assert!(g.gone(theirs));
    assert!(held(&g, follower).is_empty() && !held(&g, party).contains(&shield));
    assert_eq!((queued(&g, ADDED).len(), queued(&g, REMOVED).len()), events);
}

/// One row of an operation that sets a global item flag around its work.
struct Flagged {
    case: &'static str,
    run: fn(&mut Bench, u32, u32),
}

impl Flagged {
    const fn new(case: &'static str, run: fn(&mut Bench, u32, u32)) -> Self {
        Self { case, run }
    }
}

const FLAGGED: [Flagged; 5] = [
    Flagged::new("MoveItem", |g, c, chest| {
        let sword = g.create("sword", c, 1);
        g.call(c, MOVE_ITEM, &[O(c), O(chest), O(sword)]);
    }),
    Flagged::new("MoveAllItems", |g, c, chest| {
        g.create("sword", c, 1);
        g.call(c, MOVE_ALL_ITEMS, &[O(c), O(chest)]);
    }),
    Flagged::new("CreateItemOnObject", |g, c, _| {
        g.create("sword", c, 1);
    }),
    Flagged::new("StorePartyInventory", |g, c, chest| {
        g.call(c, STORE_PARTY_INVENTORY, &[O(chest)]);
    }),
    Flagged::new("RestorePartyInventory", |g, c, chest| {
        g.call(c, RESTORE_PARTY_INVENTORY, &[O(chest)]);
    }),
];

/// After an inventory command that holds item flags for its work, the item flags shall be as they were before it, a bit
/// set before kept. [`MOVEITEM` 0x00665EF0 at 0x00665FF2; `STOREPARTYINVENTORY` 0x00638D10 at 0x00638E8A;
/// `RESTOREPARTYINVENTORY` 0x00639070 at 0x00639267]
#[test]
fn an_inventory_command_puts_the_item_flags_back() {
    for Flagged { case, run } in FLAGGED {
        let mut g = Bench::new();
        let (c, chest) = (g.stranger(), g.chest());
        g.w.inventory_flags = NO_ALERT;
        run(&mut g, c, chest);
        assert_eq!(g.w.inventory_flags, NO_ALERT, "{case}");
    }
}
