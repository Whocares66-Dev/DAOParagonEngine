//! Where an item arriving in a list is placed, whether the list has room for it, and the moves that bring it there.

use super::*;

/// When an item that does not stack arrives in a list, the item location shall immediately place it just before the
/// first entry alike to it, else last. [`ListItemLocation::FindLocationFor` 0x007CA5E0, `InsertItem` 0x007CAC30]
#[test]
fn an_item_arriving_is_placed_before_its_first_alike_entry_or_last() {
    let mut g = Bench::new();
    let chest = g.chest();
    let sword = g.create("sword", chest, 1);
    let shield = g.create("shield", chest, 1);
    let second_sword = g.create("sword", chest, 1);
    assert_eq!(
        held(&g, chest),
        [second_sword, sword, shield],
        "before the first alike entry"
    );
    let robe = g.create("robe", chest, 1);
    assert_eq!(
        held(&g, chest),
        [second_sword, sword, shield, robe],
        "no alike entry: last"
    );
}

/// When an item is placed in a list, the item location shall immediately give it the stacking group of the entry it
/// goes beside, else the last entry's plus 1, else 1. [`ListItemLocation::FindLocationFor` 0x007CA5E0, `InsertItem`
/// 0x007CAC30 at 0x007CAC74..0x007CAC81]
#[test]
fn a_placed_item_takes_the_stacking_group_of_its_place() {
    let mut g = Bench::new();
    let chest = g.chest();
    let group = |g: &mut Bench, item| g.data(item).props.stacking_group;
    let sword = g.create("sword", chest, 1);
    assert_eq!(group(&mut g, sword), 1.0, "an empty list's");
    let shield = g.create("shield", chest, 1);
    assert_eq!(group(&mut g, shield), 2.0, "the last entry's plus 1");
    let beside = g.create("sword", chest, 1);
    assert_eq!(group(&mut g, beside), 1.0, "the alike entry's");
}

/// When a stack arrives where the stack of its kind is full, the item location shall immediately merge it onto the next
/// entry of its kind that has room, passing the full one over. [`ListItemLocation::FindLocationFor` 0x007CA5E0 at
/// 0x007CA621, `MergeStack` 0x00755D10 at 0x00755CE6]
#[test]
fn an_arriving_stack_passes_over_a_full_stack() {
    let mut g = Bench::new();
    let (chest, full) = chest_of_arrows(&mut g, ARROWS_STACK);
    let room = g.create("arrows", chest, 5);
    assert_eq!(held(&g, chest), [full, room], "fixture: the full stack first");
    let arriving = loose_stack(&mut g, "arrows", 2);
    assert!(moved(&mut g, arriving, chest, 0));
    assert_eq!((g.stack(full), g.stack(room)), (ARROWS_STACK, 7));
    assert!(g.gone(arriving));
}

/// When a stack arrives that no entry of its kind takes, the item location shall immediately place it last, in the last
/// entry's group plus 1. [`ListItemLocation::FindLocationFor` 0x007CA5E0 at 0x007CA657, `InsertItem` 0x007CAC30]
#[test]
fn an_arriving_stack_no_entry_takes_is_placed_last() {
    let mut g = Bench::new();
    let (chest, full) = chest_of_arrows(&mut g, ARROWS_STACK);
    let shield = g.create("shield", chest, 1);
    let arriving = loose_stack(&mut g, "arrows", 2);
    assert!(moved(&mut g, arriving, chest, 0));
    assert_eq!(held(&g, chest), [full, shield, arriving]);
    assert_eq!(g.stack(arriving), 2);
    assert_eq!(g.data(arriving).props.stacking_group, 3.0);
}

/// When an item arrives under the flag NO_MERGE, the item location shall immediately place it as its own entry just
/// before the stack it could have joined, both stacks as they were. [`ItemLocation::Add` 0x00762240 at 0x0076231D]
#[test]
fn an_item_arriving_under_the_no_merge_flag_is_its_own_entry() {
    let mut g = Bench::new();
    let (chest, held_stack) = chest_of_arrows(&mut g, 3);
    let arriving = loose_stack(&mut g, "arrows", 4);
    assert!(moved(&mut g, arriving, chest, NO_MERGE));
    assert_eq!(held(&g, chest), [arriving, held_stack]);
    assert_eq!((g.stack(held_stack), g.stack(arriving)), (3, 4));
}

/// Whether a move into a list was done.
const TAKEN: bool = true;
const REFUSED: bool = false;

/// The limits with two entries held: the limit alone (the flag 0x100's and 0x10's passes included).
const ROOM: [(&str, i32, u32, bool); 7] = [
    ("one entry under the limit", 3, 0, TAKEN),
    ("at the limit", 2, 0, REFUSED),
    ("past the limit", 1, 0, REFUSED),
    ("no limit set (-1)", NO_ITEM_LIMIT, 0, TAKEN),
    ("another negative limit", -2, 0, REFUSED),
    ("the flag 0x10", 2, NO_CAN_ADD, TAKEN),
    ("the flag 0x100", 2, NO_WRAPPER_CHECK, TAKEN),
];

/// When an item that needs a new entry arrives in a list, the item location shall immediately refuse it at or past the
/// list's limit, unless the flag 0x10 or 0x100 is held, the item staying where it was. [`ListItemLocation::CanAdd`
/// 0x007CA890: 0x007CA8C3, 0x007CA8CC; `CanAddChecked` 0x007611A0]
#[test]
fn a_list_at_its_limit_refuses_an_item_needing_a_new_entry() {
    for (case, limit, bits, taken) in ROOM {
        let mut g = Bench::new();
        let (from, to) = (g.chest(), g.chest());
        g.create("sword", to, 1);
        g.create("robe", to, 1);
        g.w.set_max_slots(to, limit);
        let shield = g.create("shield", from, 1);
        assert_eq!(moved(&mut g, shield, to, bits), taken, "{case}");
        let (left, arrived) = (held(&g, from).contains(&shield), held(&g, to).contains(&shield));
        assert_eq!((left, arrived), (!taken, taken), "{case}");
    }
}

/// When an item arrives at a creature's backpack, the inventory shall immediately count only the backpack list against
/// the limit, a plot item neither counting nor refused. [`Inventory::CanAdd` 0x0073F600]
#[test]
fn a_plot_item_does_not_fill_a_creatures_backpack() {
    let mut g = Bench::new();
    let c = g.stranger();
    g.w.set_max_slots(c, 1);
    let plot = g.loose("robe");
    g.data(plot).plot = true;
    assert!(moved(&mut g, plot, c, 0));
    let sword = g.loose("sword");
    assert!(moved(&mut g, sword, c, 0), "the plot item is not counted");
    let shield = g.loose("shield");
    assert!(!moved(&mut g, shield, c, 0), "the backpack is full");
    let more_plot = g.loose("boots");
    g.data(more_plot).plot = true;
    assert!(
        moved(&mut g, more_plot, c, 0),
        "a plot item is let through a full backpack"
    );
}

/// When a creature's inventory is listed, the inventory shall immediately give its backpack's items before its plot
/// items, whatever order they arrived in. [`Inventory::CreateIterator` 0x00740530 at 0x00740566, 0x00740582]
#[test]
fn a_creatures_backpack_is_listed_before_its_plot_items() {
    let mut g = Bench::new();
    let c = g.stranger();
    let plot = g.create("sword", c, 1);
    g.data(plot).plot = true;
    let (robe, shield) = (g.create("robe", c, 1), g.create("shield", c, 1));
    let listed = g.call(c, GET_ITEMS_IN_INVENTORY, &[O(c), I(0), I(0), s(""), I(0)]);
    let [Value::Array(_, items)] = &listed[..] else {
        panic!("{listed:?}")
    };
    assert_eq!(items.to_vec(), [O(robe), O(shield), O(plot)]);
}

/// When the party's backpack or plot items are listed (the inventory's two views, `GUIInventory::OnShow` 0x00731280
/// over `GetBackpack` and `GetPlotItems`), the inventory shall give the backpack no plot item and the plot items
/// nothing else, each in its list's order. [`Inventory::FindLocationFor` 0x0073F710]
#[test]
fn the_partys_backpack_and_plot_items_are_listed_apart() {
    let p = party_scene();
    assert_eq!(p.g.w.party_backpack(), [p.sword, p.shield]);
    assert_eq!(p.g.w.party_plot_items(), [p.plot]);
}

/// When a stack arrives at a creature's inventory, the inventory shall immediately merge it only onto a stack of its
/// own list, a plot stack never taking a plain one. [`ItemLocation::Add` 0x00762240 at 0x007623F9,
/// `Inventory::FindLocationFor` 0x0073F710]
#[test]
fn a_stack_merges_only_within_the_creatures_own_list() {
    let mut g = Bench::new();
    let c = g.stranger();
    let plot = loose_stack(&mut g, "arrows", 3);
    g.data(plot).plot = true;
    assert!(moved(&mut g, plot, c, 0));
    let plain = loose_stack(&mut g, "arrows", 4);
    assert!(moved(&mut g, plain, c, 0));
    assert!(!g.gone(plain), "not merged onto the plot stack");
    assert_eq!(g.stack(plot), 3);
    let more_plot = loose_stack(&mut g, "arrows", 2);
    g.data(more_plot).plot = true;
    assert!(moved(&mut g, more_plot, c, 0));
    assert!(g.gone(more_plot), "merged onto the plot stack");
    assert_eq!((g.stack(plot), g.stack(plain)), (5, 4));
}

const PARTIAL: [(&str, u32, bool, usize); 2] = [("no flag", 0, REFUSED, 1), ("the flag 0x10", NO_CAN_ADD, TAKEN, 2)];

/// When a stack arrives in a list with room for none but a merge, the item location shall immediately fill the stack it
/// can and refuse the rest, unless the flag 0x10 is held, which places the rest. [`ItemLocation::Add` 0x00762240 at
/// 0x007623A4, 0x007625AD]
#[test]
fn the_rest_of_a_partial_merge_needs_room_or_the_flag_0x10() {
    for (case, bits, done, entries) in PARTIAL {
        let mut g = Bench::new();
        let (chest, held_stack) = chest_of_arrows(&mut g, ARROWS_STACK - 2);
        g.w.set_max_slots(chest, 1);
        let arriving = loose_stack(&mut g, "arrows", 5);
        let before = queued(&g, ADDED).len();
        assert_eq!(moved(&mut g, arriving, chest, bits), done, "{case}");
        assert_eq!((g.stack(held_stack), g.stack(arriving)), (ARROWS_STACK, 3), "{case}");
        assert_eq!(held(&g, chest).len(), entries, "{case}");
        let told: Vec<u32> = queued(&g, ADDED)[before..].iter().map(|e| e.1).collect();
        let placed = if done { vec![arriving] } else { vec![] };
        assert_eq!(told, placed, "{case}: the owner is told of the placed rest only");
    }
}

/// When a stack arrives in a full list and merges whole onto an entry, the item location shall immediately take it, the
/// list keeping its entry. [`ListItemLocation::CanAdd` 0x007CA890 at 0x007CA8DD..0x007CA902]
#[test]
fn a_full_list_takes_a_stack_that_merges_whole() {
    let mut g = Bench::new();
    let (chest, held_stack) = chest_of_arrows(&mut g, ARROWS_STACK - 5);
    g.w.set_max_slots(chest, 1);
    let arriving = loose_stack(&mut g, "arrows", 5);
    assert!(moved(&mut g, arriving, chest, 0));
    assert_eq!(g.stack(held_stack), ARROWS_STACK);
    assert_eq!(held(&g, chest), [held_stack]);
}

/// When an item that merges nowhere arrives in a full list, the item location shall immediately refuse it, a stack with
/// another tag included. [`ListItemLocation::CanAdd` 0x007CA890 at 0x007CA900]
#[test]
fn a_full_list_refuses_a_stack_no_entry_takes() {
    let mut g = Bench::new();
    let (chest, _) = chest_of_arrows(&mut g, 3);
    g.w.set_max_slots(chest, 1);
    let unlike = loose_stack(&mut g, "arrows", 2);
    g.w.get_mut(unlike).unwrap().tag = "bolts".into();
    assert!(!moved(&mut g, unlike, chest, 0));
}

/// When an item is moved into the repository it is already in and the place found for it is another entry's, the
/// inventory shall immediately take it out and add it again at that place, the holder told of both. [`MoveItemTo`
/// 0x00762990: `SameKey` at 0x00762A48 (a list's compares the indices, 0x007CA5C0) fails, so the remove at 0x00762AC5
/// and `TryAddItem` at 0x00762AEE follow; the place is `FindLocationFor`'s, 0x007CA5E0]
#[test]
fn a_move_into_the_items_own_list_at_another_entrys_place_takes_it_out_and_adds_it_again() {
    let mut g = Bench::new();
    let chest = g.chest();
    let sword = g.create("sword", chest, 1);
    let shield = g.create("shield", chest, 1);
    let alike = g.create("sword", chest, 1);
    assert_eq!(
        held(&g, chest),
        [alike, sword, shield],
        "fixture: an alike entry before it"
    );
    let (added, removed) = (queued(&g, ADDED).len(), queued(&g, REMOVED).len());
    assert!(moved(&mut g, sword, chest, 0));
    assert_eq!(
        held(&g, chest),
        [sword, alike, shield],
        "just before the first entry alike to it"
    );
    assert_eq!(
        (queued(&g, ADDED).len(), queued(&g, REMOVED).len()),
        (added + 1, removed + 1)
    );
}

/// When an item is moved into the creature's inventory that already holds it, the inventory shall immediately take it
/// out and add it again where it was, as a move from any other holder: a backpack with no room refuses it, and one
/// with room keeps its order. [`MoveItemTo` 0x00762990 at 0x00762A26 compares the item's location (+0x4E8), which is
/// the Backpack `ItemLocation::Add` 0x00762240 stored, with the `Inventory` the creature gives (0x006BA800): never the
/// same, so `CanAddChecked` at 0x00762AAD is asked with the item still in its list, and the add is given the place
/// found before it left]
#[test]
fn a_move_into_the_inventory_that_holds_the_item_is_a_move_like_any_other() {
    let mut g = Bench::new();
    let c = g.stranger();
    let sword = g.create("sword", c, 1);
    let shield = g.create("shield", c, 1);
    assert!(moved(&mut g, sword, c, 0));
    assert_eq!(g.w.backpack(c), [sword, shield], "added again at the place it had");
    g.w.set_max_slots(c, 2);
    assert!(
        !moved(&mut g, sword, c, 0),
        "no room: refused, as an item arriving would be"
    );
    assert_eq!(g.w.backpack(c), [sword, shield]);
}

/// When an item is moved into the list it is already in, the inventory shall immediately answer the move done, nothing
/// moving and no one told, even into a list with no room. [`MoveItemTo` 0x00762990 at 0x00762A26, 0x00762A79]
#[test]
fn a_move_into_the_list_the_item_is_in_is_done_and_moves_nothing() {
    let mut g = Bench::new();
    let chest = g.chest();
    let sword = g.create("sword", chest, 1);
    g.w.set_max_slots(chest, 0);
    let (added, removed) = (queued(&g, ADDED), queued(&g, REMOVED));
    assert!(moved(&mut g, sword, chest, 0));
    assert_eq!(held(&g, chest), [sword]);
    assert_eq!((queued(&g, ADDED), queued(&g, REMOVED)), (added, removed));
}

/// When a worn item is moved into its wearer's backpack, the inventory shall immediately take it out of its slot and
/// put it in the backpack. [`MoveItemTo` 0x00762990: the item's location, not its holder, is tested at 0x00762A26]
#[test]
fn a_worn_item_moved_into_its_wearers_backpack_leaves_its_slot() {
    let mut g = Bench::new();
    let c = g.stranger();
    let sword = g.loose("sword");
    assert!(g.equip_item(c, sword, MAIN, -1));
    assert!(moved(&mut g, sword, c, 0));
    assert_eq!(g.slot(c, MAIN), None);
    assert!(g.w.backpack(c).contains(&sword));
}

/// If a move's destination or item is missing, then the inventory shall immediately refuse the move, even under the
/// flags that skip the room test, the item staying where it was and no one told. [`MoveItemTo` 0x00762990 at
/// 0x00762A18, 0x00762A20]
#[test]
fn a_move_of_nothing_or_to_nowhere_is_refused() {
    let mut g = Bench::new();
    let (from, to) = (g.chest(), g.chest());
    let sword = g.create("sword", from, 1);
    let removed = queued(&g, REMOVED);
    for bits in [0, NO_CAN_ADD, NO_WRAPPER_CHECK] {
        assert!(!moved(&mut g, OBJECT_INVALID, to, bits), "no item, flags {bits:#x}");
        assert!(
            !moved(&mut g, sword, OBJECT_INVALID, bits),
            "no destination, flags {bits:#x}"
        );
    }
    assert_eq!(held(&g, from), [sword]);
    assert_eq!(g.w.item(sword).unwrap().owner, from);
    assert_eq!(queued(&g, REMOVED), removed);
}

/// If a destination refuses an item, then the inventory shall immediately leave the item in its holder and raise no
/// event. [`MoveItemTo` 0x00762990: the refused `CanAddChecked` 0x007611A0 at 0x00762AAD ends the move before the
/// remove]
#[test]
fn a_refused_move_leaves_the_item_and_tells_no_one() {
    let mut g = Bench::new();
    let (from, to) = (g.chest(), g.chest());
    let sword = g.create("sword", from, 1);
    g.w.set_max_slots(to, 0);
    let (added, removed) = (queued(&g, ADDED), queued(&g, REMOVED));
    assert!(!moved(&mut g, sword, to, 0));
    assert_eq!(held(&g, from), [sword]);
    assert!(held(&g, to).is_empty());
    assert_eq!((queued(&g, ADDED), queued(&g, REMOVED)), (added, removed));
}

/// When a held stack is moved to another holder, the inventory shall immediately move the whole stack, telling the
/// first holder INVENTORY_REMOVED and the second INVENTORY_ADDED. [`MoveItemTo` 0x00762990 at 0x00762ABA..0x00762AEE]
#[test]
fn a_move_takes_the_whole_stack_and_tells_both_holders() {
    let mut g = Bench::new();
    let (from, arrows) = chest_of_arrows(&mut g, 5);
    let to = g.chest();
    assert!(moved(&mut g, arrows, to, 0));
    assert!(held(&g, from).is_empty());
    assert_eq!((held(&g, to), g.stack(arrows)), (vec![arrows], 5));
    assert_eq!(queued(&g, REMOVED), [(from, arrows, 0)]);
    assert_eq!(queued(&g, ADDED).last(), Some(&(to, arrows, 0)));
}

/// When an item held by no one is moved into a holder, the inventory shall immediately put it in and tell the holder
/// INVENTORY_ADDED, with no removal. [`MoveItemTo` 0x00762990 at 0x00762A93]
#[test]
fn an_item_held_by_no_one_is_moved_in_without_a_removal() {
    let mut g = Bench::new();
    let chest = g.chest();
    let loose = g.loose("sword");
    assert!(moved(&mut g, loose, chest, 0));
    assert_eq!(held(&g, chest), [loose]);
    assert_eq!(queued(&g, ADDED), [(chest, loose, 0)]);
    assert!(queued(&g, REMOVED).is_empty());
}

/// When a script sets an attribute that decides whether a held item is alike to another, the item location shall
/// immediately add the item again just before its first alike entry, telling no one. [`ForScript_SetItemIrremovable`
/// 0x00752BF0 at 0x00752C1E, `ListItemLocation::ReAddItem` 0x007CA770 at 0x007CA79F: the flags 0x46 (no events, no
/// alert, no new mark)]
#[test]
fn an_attribute_set_by_a_script_places_the_item_again_beside_its_first_alike_entry_silently() {
    for kind in ["a chest", "the party"] {
        let mut g = Bench::new();
        let holder = if kind == "the party" { g.w.party() } else { g.chest() };
        let (x, y) = (g.create("sword", holder, 1), g.create("shield", holder, 1));
        let z = g.create("sword", holder, 1);
        g.w.get_mut(y).unwrap().tag = "sword".into();
        assert_eq!(held(&g, holder), [z, x, y], "{kind}: fixture");
        g.w.forget_told::<crate::gui::ItemsReceived>();
        g.data(y).newly_acquired = false;
        let events = (queued(&g, ADDED).len(), queued(&g, REMOVED).len());
        let hero = g.w.hero();
        g.call(hero, SET_ITEM_IRREMOVABLE, &[O(y), I(0)]);
        assert_eq!(held(&g, holder), [y, z, x], "{kind}");
        assert_eq!((queued(&g, ADDED).len(), queued(&g, REMOVED).len()), events, "{kind}");
        assert!(
            !crate::gui::interface_queues::items_alert_told(&g.w) && !g.data(y).newly_acquired,
            "{kind}"
        );
    }
}

/// When a script sets an attribute that makes a held stack alike to another, the item location shall immediately merge
/// the stack onto that entry and destroy it, telling no one. [`ListItemLocation::ReAddItem` 0x007CA770: the add runs
/// `ItemLocation::Add` 0x00762240 under the flags 0x46, which do not hold NO_MERGE]
#[test]
fn a_re_added_stack_merges_onto_the_entry_that_now_takes_it() {
    let mut g = Bench::new();
    let (chest, a) = chest_of_arrows(&mut g, 3);
    let b = loose_stack(&mut g, "arrows", 4);
    g.data(b).ability = 7;
    assert!(moved(&mut g, b, chest, 0));
    assert_eq!(held(&g, chest), [a, b], "fixture: unlike in ability");
    let events = (queued(&g, ADDED).len(), queued(&g, REMOVED).len());
    let (hero, ability) = (g.w.hero(), g.data(a).ability);
    g.call(hero, SET_ITEM_ABILITY_ID, &[O(b), I(ability), I(0)]);
    assert_eq!(held(&g, chest), [a]);
    assert_eq!(g.stack(a), 7);
    assert!(g.gone(b));
    assert_eq!((queued(&g, ADDED).len(), queued(&g, REMOVED).len()), events);
}

/// When a list's save is written, the item location shall set its most slots as MaxItems (16226) after its list,
/// whatever they are (a script's limit, no room, no limit), wherever the struct has the field.
/// [`ListItemLocation::SaveItemList` 0x007CA810: `SetInt32(0x3F62)` at 0x007CA840, no `HasField` before it]
#[test]
fn a_lists_save_writes_its_most_slots_as_max_items() {
    use crate::save::labels::MAX_ITEMS;
    use crate::test_support::Fields;
    use crate::world::state::record::{Label, Value as Field};
    const SCRIPTS_LIMIT: i32 = 3;
    let mut g = Bench::new();
    let chest = g.chest();
    for (case, slots) in [
        ("a script's limit", SCRIPTS_LIMIT),
        ("no room", 0),
        ("no limit", NO_ITEM_LIMIT),
    ] {
        g.w.set_max_slots(chest, slots);
        let mut save = Fields::template(&[MAX_ITEMS]);
        g.w.save_max_slots(chest, &mut save);
        assert_eq!(
            save.values[&Label::Number(MAX_ITEMS)],
            Some(Field::Int(slots)),
            "{case}"
        );
    }
    let mut lacking = Fields::template(&[]);
    g.w.save_max_slots(chest, &mut lacking);
    assert!(
        lacking.set.is_empty(),
        "a struct whose template lacks the field is left"
    );
}

#[test]
fn displaced_and_unequipped_items_regroup_with_identical_backpack_entries() {
    let mut g = Bench::new();
    let hero = g.w.hero();
    let first = g.loose("boots");
    let second = g.loose("boots");
    let filler = g.create("sword", hero, 1);

    // Equip the first item directly (stacking_group == 0.0, as with initial template gear or a loaded save),
    // then equip an identical item into the same slot to displace it, and finally unequip the second item.
    assert!(g.equip(hero, first, 6, -1));
    assert_eq!(g.data(first).props.stacking_group, 0.0);
    assert!(g.equip(hero, second, 6, -1));
    assert!(g.unequip(hero, second));

    let pack = held(&g, g.w.party());
    assert_eq!(pack, [filler, second, first]);
    let group_first = g.data(first).props.stacking_group;
    let group_second = g.data(second).props.stacking_group;
    assert!(
        group_first > 0.0,
        "displaced item must receive a non-zero stacking group"
    );
    assert_eq!(
        group_second, group_first,
        "unequipped identical item must share the same stacking group"
    );
}
