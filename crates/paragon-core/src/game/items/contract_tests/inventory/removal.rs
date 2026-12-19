//! What taking items out of a holder does: a count off a stack, the copy a part makes, the item taken whole, the script
//! commands that remove, and the drop of the interface.

use super::*;
use crate::game::effects::EffectData;
use crate::world::destroy::{DESTROY_EVENT, due_at};

/// Whether a stack is infinite.
const FINITE: bool = false;
const INFINITE: bool = true;

/// One row of a removal: the stack held, whether it is infinite, the count asked, the count answered and what stays
/// (the stack left, or none where the whole item went). An infinite stack keeps its count and gives any count above 0.
struct Take {
    case: &'static str,
    stack: i32,
    infinite: bool,
    n: i32,
    count: i32,
    left: Option<i32>,
}

impl Take {
    const fn new(case: &'static str, stack: i32, infinite: bool, n: i32, count: i32, left: Option<i32>) -> Self {
        Self {
            case,
            stack,
            infinite,
            n,
            count,
            left,
        }
    }
}

const TAKES: [Take; 10] = [
    Take::new("one of ten", 10, FINITE, 1, 1, Some(9)),
    Take::new("four of ten", 10, FINITE, 4, 4, Some(6)),
    Take::new("nine of ten", 10, FINITE, 9, 9, Some(1)),
    Take::new("-1 is all of it", 10, FINITE, -1, 10, None),
    Take::new("the whole stack", 10, FINITE, 10, 10, None),
    Take::new("more than the stack", 10, FINITE, 11, 10, None),
    Take::new("0 is the whole item", 10, FINITE, 0, 10, None),
    Take::new("another negative count", 10, FINITE, -2, 10, None),
    Take::new("three of an infinite five", 5, INFINITE, 3, 3, Some(5)),
    Take::new("more than an infinite stack", 5, INFINITE, 500, 500, Some(5)),
];

/// When a count is removed from a held stack, the item location shall immediately take that many off it as an item of
/// their own, or the whole item for a count outside the stack. [`ItemLocation::Remove` 0x007619E0 at
/// 0x00761A94..0x00761AC5, `SplitOff` 0x00759740]
#[test]
fn a_count_removed_from_a_stack_is_a_part_or_the_whole_item() {
    for Take {
        case,
        stack,
        infinite,
        n,
        count,
        left,
    } in TAKES
    {
        let mut g = Bench::new();
        let (chest, item) = chest_of_arrows(&mut g, stack);
        g.data(item).props.infinite = infinite;
        assert_eq!(
            g.with(|f| crate::game::items::inventory::remove_item(&mut f.game, item, n)),
            count,
            "{case}"
        );
        match left {
            Some(rest) => {
                assert_eq!((g.stack(item), held(&g, chest)), (rest, vec![item]), "{case}");
            }
            None => assert!(g.gone(item) && held(&g, chest).is_empty(), "{case}"),
        }
    }
    let mut g = Bench::new();
    let (_, endless) = chest_of_arrows(&mut g, 5);
    g.data(endless).props.infinite = true;
    g.with(|f| crate::game::items::inventory::remove_item(&mut f.game, endless, -1));
    assert!(g.gone(endless), "-1 takes an infinite item whole");
}

/// When a removal takes a part of a stack, the item location shall immediately tell the holder INVENTORY_REMOVED with
/// the part as object 0, and for the whole item with the item. [`ItemLocation::Remove` 0x007619E0 at
/// 0x00761B01..0x00761B04]
#[test]
fn a_removal_tells_the_holder_of_the_item_taken() {
    let mut g = Bench::new();
    let (chest, arrows) = chest_of_arrows(&mut g, 10);
    g.with(|f| crate::game::items::inventory::remove_item(&mut f.game, arrows, 3));
    let told = queued(&g, REMOVED);
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].0, chest);
    assert_ne!(told[0].1, arrows, "the part, not the stack");
    assert!(g.gone(told[0].1), "the part is destroyed");
    g.with(|f| crate::game::items::inventory::remove_item(&mut f.game, arrows, -1));
    assert_eq!(queued(&g, REMOVED).last(), Some(&(chest, arrows, 0)));
}

/// When nothing is asked to be removed, the item location shall immediately take nothing and tell no one.
/// [`ItemLocation::Remove` 0x007619E0 at 0x00761A34]
#[test]
fn a_removal_of_no_item_takes_nothing() {
    let mut g = Bench::new();
    let (chest, arrows) = chest_of_arrows(&mut g, 10);
    assert_eq!(
        g.with(|f| crate::game::items::inventory::remove_item(&mut f.game, OBJECT_INVALID, -1)),
        0
    );
    assert_eq!(held(&g, chest), [arrows]);
    assert!(queued(&g, REMOVED).is_empty());
}

/// A count past the arrows' StackSize.
const PAST_STACK: i32 = ARROWS_STACK + 1;

/// One row of a split: whether the stack is infinite, the count, the copy's stack (none where no copy is made), and the
/// stack left.
struct Split {
    case: &'static str,
    infinite: bool,
    n: i32,
    copy: Option<i32>,
    left: i32,
}

impl Split {
    const fn new(case: &'static str, infinite: bool, n: i32, copy: Option<i32>, left: i32) -> Self {
        Self {
            case,
            infinite,
            n,
            copy,
            left,
        }
    }
}

const SPLITS: [Split; 11] = [
    Split::new("one of ten", FINITE, 1, Some(1), 9),
    Split::new("four of ten", FINITE, 4, Some(4), 6),
    Split::new("nine of ten", FINITE, 9, Some(9), 1),
    Split::new("-1 of ten", FINITE, -1, None, 10),
    Split::new("0 of ten", FINITE, 0, None, 10),
    Split::new("the whole ten", FINITE, 10, None, 10),
    Split::new("more than ten", FINITE, 11, None, 10),
    Split::new("one of an infinite ten", INFINITE, 1, Some(1), 10),
    Split::new("ten of an infinite ten", INFINITE, 10, Some(10), 10),
    Split::new("an infinite ten past ten", INFINITE, 250, Some(250), 10),
    Split::new("past StackSize", INFINITE, PAST_STACK, Some(PAST_STACK), 10),
];

/// When n is split off a held stack, the item shall immediately make a new item of n and leave the stack less n, an
/// infinite one losing none; for n outside the stack of a finite item it makes none. [`CCItem::SplitOff` 0x00759740 at
/// 0x0075976D, 0x007597DA, 0x007597EB, 0x0075982C] The copy starts unattached, ready to be moved or destroyed.
#[test]
fn a_split_makes_an_item_of_n_and_takes_n_from_a_finite_stack() {
    for Split {
        case,
        infinite,
        n,
        copy,
        left,
    } in SPLITS
    {
        let mut g = Bench::new();
        let (chest, item) = chest_of_arrows(&mut g, 10);
        g.data(item).props.infinite = infinite;
        let made = g.with(|f| crate::game::items::stacking::split_off(&mut f.game, item, n));
        assert_eq!(made.map(|c| g.stack(c)), copy, "{case}");
        assert!(made != Some(item), "{case}: a new item");
        assert_eq!(g.stack(item), left, "{case}");
        assert_eq!(held(&g, chest), [item], "{case}");
        if let Some(copy) = made {
            assert_eq!(g.data(copy).owner, OBJECT_INVALID, "{case}");
        }
    }
}

/// When an item is copied, the item shall immediately give the copy the source's tag, name, resref, script and
/// attributes, none held by anyone. [`CCItem::CopyFrom` 0x007589D0 at 0x00758A42..0x00758DDC]
#[test]
fn a_copy_takes_the_sources_identity_and_attributes() {
    let mut g = Bench::new();
    let chest = g.chest();
    let source = g.create("arrows", chest, 7);
    g.w.script_state_mut(source).unwrap().script = "itm_ev".into();
    let o = g.w.get_mut(source).unwrap();
    o.resref = "res".into();
    o.name.text = Some("Blade".into());
    g.w.standing_mut(source).unwrap().protection.plot = true;
    let d = g.w.item_mut(source).unwrap();
    d.plot = true;
    d.droppable = true;
    d.stealable = true;
    d.material = 4;
    d.damaged = 1;
    d.newly_acquired = true;
    d.irremovable = true;
    d.indestructible = true;
    d.props.infinite = true;
    d.ability = 12;
    d.base_cost = 30;
    d.value = 777;
    d.store_mark = crate::game::store::StoreMark::Sold;
    d.sub_group = 6;
    d.props.properties = vec![5, 6];
    d.props.powers = vec![2, 3];
    d.material_progress = 3;
    d.unique = true;
    d.props.crafting_recipe = 9;
    let copy = g
        .with(|f| crate::game::items::inventory::copy_from(&mut f.game, source))
        .unwrap();
    assert_ne!(copy, source);
    let (a, b) = (g.w.get(source).unwrap(), g.w.get(copy).unwrap());
    let (sa, sb) = (g.w.script_state(source).unwrap(), g.w.script_state(copy).unwrap());
    assert_eq!(
        (&b.tag, &b.resref, &sb.script, &b.name),
        (&a.tag, &a.resref, &sa.script, &a.name)
    );
    let (a, b) = (g.w.item(source).unwrap(), g.w.item(copy).unwrap());
    assert_eq!(
        (b.plot, b.droppable, b.stealable, b.base_item, b.stack, b.material),
        (true, true, true, a.base_item, 7, 4)
    );
    assert_eq!(
        (
            b.damaged,
            b.newly_acquired,
            b.irremovable,
            b.indestructible,
            b.props.infinite
        ),
        (1, true, true, true, true)
    );
    assert_eq!(
        (b.ability, b.base_cost, b.value, b.store_mark, b.sub_group),
        (12, 30, 777, crate::game::store::StoreMark::Sold, 6)
    );
    assert_eq!((&b.props.properties, &b.props.powers), (&vec![5, 6], &vec![2, 3]));
    assert_eq!((b.material_progress, b.unique, b.props.crafting_recipe), (3, true, 9));
    assert_eq!(b.owner, OBJECT_INVALID, "held by no one");
    assert_eq!(held(&g, chest), [source], "the source stays where it was");
}

/// When an item is copied, the item shall immediately give the copy none of the source's script variables, runes, made
/// ammunition mark or reservations. [`CCItem::CopyFrom` 0x007589D0 at 0x00758A87, 0x00756DA0]
#[test]
fn a_copy_has_no_script_variables_runes_or_reservations() {
    let mut g = Bench::new();
    let source = g.loose("sword");
    let rune = g.loose("sword");
    let l = &mut g.w.script_state_mut(source).unwrap().locals;
    l.ints.insert("x".into(), 1);
    l.strings.insert("s".into(), "v".into());
    l.ints.insert(crate::game::items::runes::RUNE_ENABLED.into(), 1);
    let d = g.w.item_mut(source).unwrap();
    d.runes = vec![rune, OBJECT_INVALID];
    d.made = true;
    d.reservations = vec![42];
    let copy = g
        .with(|f| crate::game::items::inventory::copy_from(&mut f.game, source))
        .unwrap();
    let l = &g.w.script_state(copy).unwrap().locals;
    assert!(l.ints.is_empty() && l.strings.is_empty());
    let d = g.w.item(copy).unwrap();
    assert!(d.runes.is_empty() && !d.made && d.reservations.is_empty());
    assert_eq!(
        g.w.script_state(source).unwrap().locals.ints.get("x"),
        Some(&1),
        "the source keeps its own"
    );
    assert_eq!(g.w.item(source).unwrap().runes, [rune, OBJECT_INVALID]);
}

/// When an item is copied, the item shall immediately give the copy the source's name, its strref and its text.
/// [`CCItem::CopyFrom` 0x007589D0: the name attribute (+0xD4, a TlkString) assigned from the source's]
#[test]
fn a_copy_takes_the_sources_name() {
    let mut g = Bench::new();
    let source = g.loose("sword");
    g.w.get_mut(source).unwrap().name = crate::world::state::object::TlkString {
        strref: Some(1234),
        text: Some("Blade".into()),
    };
    let copy = g
        .with(|f| crate::game::items::inventory::copy_from(&mut f.game, source))
        .unwrap();
    assert_eq!(g.w.get(copy).unwrap().name, g.w.get(source).unwrap().name);
}

/// When an item is copied, the item shall immediately give the copy the source's plot flag.
/// [`CCItem::CopyFrom` 0x007589D0: the byte +0x2C4 copied at 0x00758A8C..0x00758A92]
#[test]
fn a_copy_takes_the_sources_plot_flag() {
    for plot in [false, true] {
        let mut g = Bench::new();
        let source = g.loose("sword");
        g.w.standing_mut(source).unwrap().protection.plot = plot;
        let copy = g
            .with(|f| crate::game::items::inventory::copy_from(&mut f.game, source))
            .unwrap();
        assert_eq!(g.w.standing(copy).unwrap().protection.plot, plot, "plot {plot}");
        assert_eq!(g.w.item(copy).unwrap().plot, plot, "item plot {plot}");
    }
}

/// When an item is copied, the item shall immediately give the copy the source's valid effects only, in their order.
/// [`CCItem::CopyFrom` 0x007589D0 at 0x00758B19..0x00758B52]
#[test]
fn a_copy_takes_only_the_sources_valid_effects() {
    let mut g = Bench::new();
    let source = g.loose("sword");
    *g.w.effects_mut(source).unwrap() = [(1, false), (2, true), (3, false)]
        .map(|(id, invalid)| EffectData {
            id,
            invalid,
            ..Default::default()
        })
        .into_iter()
        .collect();
    let copy = g
        .with(|f| crate::game::items::inventory::copy_from(&mut f.game, source))
        .unwrap();
    let ids: Vec<i32> = g.w.effects(copy).unwrap().iter().map(|e| e.id).collect();
    assert_eq!(ids, [1, 3]);
}

/// When an item is copied, the item shall immediately give each of the copy's properties no kept effect and no visual,
/// the source's own staying. [`CCItem::CopyFrom` 0x007589D0 at 0x00758EB3..0x00758FA3]
#[test]
fn a_copys_properties_have_no_kept_effect_or_visual() {
    let mut g = Bench::new();
    let source = g.loose("sword");
    let d = g.data(source);
    d.props.properties = vec![5, 6];
    d.props.powers = vec![1, 1];
    d.props.property_effects = vec![900, 901];
    d.property_vfx.effects = vec![70, 71];
    let copy = g
        .with(|f| crate::game::items::inventory::copy_from(&mut f.game, source))
        .unwrap();
    let b = g.data(copy);
    assert_eq!(
        (&b.props.property_effects, &b.property_vfx.effects),
        (&vec![-1, -1], &vec![-1, -1])
    );
    assert_eq!(g.data(source).props.property_effects, [900, 901]);
}

/// When a held item is taken out of its holder, the inventory shall immediately remove it from its list, leave it
/// existing and held by no one, and tell the holder INVENTORY_REMOVED. [`ForScript_RemoveItem` 0x00762100 at
/// 0x0076218F, `Remove` 0x007619E0]
#[test]
fn an_item_taken_from_its_holder_exists_held_by_no_one() {
    let mut g = Bench::new();
    let chest = g.chest();
    let sword = g.create("sword", chest, 1);
    assert_eq!(
        g.with(|f| crate::game::items::inventory::take_item(&mut f.game, sword)),
        chest,
        "the holder is answered"
    );
    assert!(held(&g, chest).is_empty());
    assert_eq!(g.w.item(sword).unwrap().owner, OBJECT_INVALID);
    assert!(g.w.item(sword).is_some(), "not destroyed");
    assert_eq!(queued(&g, REMOVED), [(chest, sword, 0)]);
}

/// When a worn item is taken, the inventory shall immediately take it out of its slot, held by no one.
/// [`ForScript_RemoveItem` 0x00762100: the equipment's `Remove`]
#[test]
fn a_worn_item_taken_leaves_its_slot() {
    let mut g = Bench::new();
    let c = g.stranger();
    let sword = g.loose("sword");
    assert!(g.equip_item(c, sword, MAIN, -1));
    assert_eq!(
        g.with(|f| crate::game::items::inventory::take_item(&mut f.game, sword)),
        c
    );
    assert_eq!(g.slot(c, MAIN), None);
    assert!(!g.w.holdings(c).unwrap().inventory.contains(&sword));
    assert_eq!(g.w.item(sword).unwrap().owner, OBJECT_INVALID);
}

/// When an item held by no one, or no item, is taken, the inventory shall immediately do nothing and tell no one.
/// [`ForScript_RemoveItem` 0x00762100 at 0x00762161, 0x007621B6]
#[test]
fn taking_an_item_held_by_no_one_does_nothing() {
    let mut g = Bench::new();
    let loose = g.loose("sword");
    assert_eq!(
        g.with(|f| crate::game::items::inventory::take_item(&mut f.game, loose)),
        OBJECT_INVALID
    );
    assert_eq!(
        g.with(|f| crate::game::items::inventory::take_item(&mut f.game, OBJECT_INVALID)),
        OBJECT_INVALID
    );
    assert!(g.w.get(loose).is_some());
    assert!(queued(&g, REMOVED).is_empty());
}

/// When a held item is destroyed, the item shall immediately leave its holder with the events of a removal first, and a
/// consume takes one of a stack, the last destroying the item. [`CCItem::EventHandler` 0x00753B10, event 0x10]
#[test]
fn a_consumed_item_leaves_its_holder_one_at_a_time() {
    let mut g = Bench::new();
    let (chest, potion) = chest_of_arrows(&mut g, 2);
    g.with(|f| crate::game::items::inventory::consume_one(&mut f.game, potion));
    assert_eq!(g.stack(potion), 1);
    g.with(|f| crate::game::items::inventory::consume_one(&mut f.game, potion));
    assert!(g.gone(potion));
    assert!(held(&g, chest).is_empty());
    assert_eq!(queued(&g, REMOVED).last().map(|e| (e.0, e.1)), Some((chest, potion)));
}

/// Whether an item is destroyed.
const GONE: bool = true;
const KEPT: bool = false;

/// One row of RemoveItem's arguments: the case, the arguments after the item, and whether the item is gone.
struct RemoveItem {
    case: &'static str,
    extra: &'static [Value],
    gone: bool,
}

impl RemoveItem {
    const fn new(case: &'static str, extra: &'static [Value], gone: bool) -> Self {
        Self { case, extra, gone }
    }
}

const REMOVE_ITEM_ARGS: [RemoveItem; 4] = [
    RemoveItem::new("no count", &[], GONE),
    RemoveItem::new("the whole stack", &[I(5)], GONE),
    RemoveItem::new("-1", &[I(-1)], GONE),
    RemoveItem::new("a part of the stack", &[I(3)], KEPT),
];

/// When RemoveItem is run on a held stack, the item script commands shall immediately destroy the item, or with a count
/// below the stack take that many off it, pushing nothing. [`ScriptCommand::REMOVEITEMFROMINVENTORY` 0x0066C400 at
/// 0x0066C45D, `ForScript_RemoveItem` 0x00762100]
#[test]
fn remove_item_takes_the_whole_item_or_a_count_off_the_stack() {
    for RemoveItem { case, extra, gone } in REMOVE_ITEM_ARGS {
        let mut g = Bench::new();
        let (chest, arrows) = chest_of_arrows(&mut g, 5);
        let args: Vec<Value> = std::iter::once(O(arrows)).chain(extra.iter().cloned()).collect();
        assert!(g.call(chest, REMOVE_ITEM, &args).is_empty(), "{case}");
        assert_eq!(g.gone(arrows), gone, "{case}");
        assert_eq!(held(&g, chest).contains(&arrows), !gone, "{case}");
        if !gone {
            assert_eq!(g.stack(arrows), 2, "{case}");
        }
    }
}

/// When RemoveItem is run on a held item, the item script commands shall immediately tell the holder INVENTORY_REMOVED
/// with the item, before the item's destruction is queued. [`ScriptCommand::REMOVEITEMFROMINVENTORY` 0x0066C400 at
/// 0x0066C4A3, slot 0x198 at 0x0066C4CC]
#[test]
fn remove_item_tells_the_holder_before_the_destroy() {
    let mut g = Bench::new();
    let (chest, arrows) = chest_of_arrows(&mut g, 5);
    g.call(chest, REMOVE_ITEM, &[O(arrows)]);
    let queued_events = g.w.pending_events();
    let told = queued_events
        .iter()
        .position(|(to, q)| *to == chest && q.event.kind == REMOVED && q.event.data.objects() == [arrows])
        .expect("the holder is told");
    let destroy = queued_events
        .iter()
        .position(|(to, q)| *to == arrows && q.event.plain == Some(DESTROY_EVENT));
    assert!(
        destroy.is_none_or(|d| told < d),
        "the destruction is queued after the told event"
    );
    assert!(g.gone(arrows));
}

/// When RemoveItem is run on an item held by no one, the item script commands shall immediately destroy it whole even
/// when a partial count is requested, without splitting a copy. [`ScriptCommand::REMOVEITEMFROMINVENTORY` 0x0066C400
/// at 0x0066C4CC, `ForScript_RemoveItem` 0x00762100 at 0x00762127..0x00762140]
#[test]
fn remove_item_destroys_an_item_held_by_no_one() {
    /// The loose stack's count, more than the count asked of it.
    const STACK: i32 = 5;
    let mut g = Bench::new();
    let c = g.stranger();
    let loose = g.loose("sword");
    assert!(g.call(c, REMOVE_ITEM, &[O(loose)]).is_empty());
    assert!(g.gone(loose));

    // The whole stack is asked its destroy, which waits for its event (`ForScript_DestroyObject(0)`, 0x0066C400's
    // call): the item is an object still, its stack as it was, and no copy was split off beside it.
    let loose_arrows = loose_stack(&mut g, "arrows", STACK);
    let ids_before = g.w.ids().len();
    assert!(g.call(c, REMOVE_ITEM, &[O(loose_arrows), I(2)]).is_empty());
    assert!(g.gone(loose_arrows));
    assert_eq!(g.w.ids().len(), ids_before, "unowned stack is not split");
    assert_eq!(
        g.w.item(loose_arrows).map(|i| i.stack),
        Some(STACK),
        "nor is its count taken"
    );
}

/// If RemoveItem is run on what is no item or on made ammunition, then the item script commands shall immediately leave
/// it as it was. [`ScriptCommand::REMOVEITEMFROMINVENTORY` 0x0066C400 at 0x0066C487, 0x0066C496]
#[test]
fn remove_item_leaves_what_is_no_item_and_made_ammunition() {
    let mut g = Bench::new();
    let (chest, arrows) = chest_of_arrows(&mut g, 5);
    for target in [chest, OBJECT_INVALID] {
        assert!(g.call(chest, REMOVE_ITEM, &[O(target), I(2)]).is_empty());
    }
    g.data(arrows).made = true;
    g.call(chest, REMOVE_ITEM, &[O(arrows)]);
    assert!(!g.gone(chest) && !g.gone(arrows));
    assert_eq!((held(&g, chest), g.stack(arrows)), (vec![arrows], 5));
}

const BY_TAG: [(&str, &str, Option<i32>, usize); 7] = [
    ("no count is all", "sword", None, 3),
    ("-1 is all", "sword", Some(-1), 3),
    ("a count of two", "sword", Some(2), 2),
    ("a zero count", "sword", Some(0), 0),
    ("another negative count", "sword", Some(-2), 0),
    ("a tag of another case", "SWORD", Some(-1), 0),
    ("another tag", "bolts", Some(-1), 0),
];

/// When RemoveItemsByTag is run on a creature, the item script commands shall immediately destroy up to the count of
/// the backpack's items of the exact tag, pushing nothing. [`ScriptCommand::REMOVEITEMSBYTAG` 0x006660C0 at 0x00666161,
/// `ItemLocation::RemoveByTag` 0x00761B30 at 0x00761B9D, 0x00761BFD]
#[test]
fn remove_items_by_tag_destroys_up_to_the_count_of_the_exact_tag() {
    for (case, tag, count, destroyed) in BY_TAG {
        let mut g = Bench::new();
        let c = g.stranger();
        let swords: Vec<u32> = (0..3).map(|_| g.create("sword", c, 1)).collect();
        let shield = g.create("shield", c, 1);
        let mut args = vec![O(c), s(tag)];
        args.extend(count.map(I));
        assert!(
            g.call(c, REMOVE_ITEMS_BY_TAG, &args).is_empty(),
            "{case}: pushes nothing"
        );
        assert_eq!(swords.iter().filter(|&&i| g.gone(i)).count(), destroyed, "{case}");
        assert!(!g.gone(shield), "{case}: another tag stays");
    }
}

/// If RemoveItemsByTag is run on what holds no items, then the item script commands shall immediately remove nothing
/// and push nothing. [`ScriptCommand::REMOVEITEMSBYTAG` 0x006660C0 at 0x00666189, 0x006661D9]
#[test]
fn remove_items_by_tag_on_a_non_possessor_removes_nothing() {
    let mut g = Bench::new();
    let c = g.stranger();
    let sword = g.create("sword", c, 1);
    let area = g.area;
    for o in [area, sword, OBJECT_INVALID] {
        assert!(g.call(c, REMOVE_ITEMS_BY_TAG, &[O(o), s("sword"), I(-1)]).is_empty());
    }
    assert!(!g.gone(sword));
}

/// A positive count can take worn items to fill a shortfall. Every detached item is queued for
/// destruction, including the inventory move discarded by vanilla at 0x006B34CF: an improvement over the exe (#534).
#[test]
fn remove_items_by_tag_destroys_backpack_matches_and_only_the_requested_worn_matches() {
    let mut g = Bench::new();
    let c = g.stranger();
    let main = g.loose("sword");
    assert!(g.equip_item(c, main, MAIN, -1));
    let off = g.loose("sword");
    assert!(g.equip_item(c, off, OFF_HAND, -1));
    let packed = g.create("sword", c, 1);
    g.call(c, REMOVE_ITEMS_BY_TAG, &[O(c), s("sword")]);
    assert!(
        g.gone(packed) && !g.gone(main) && !g.gone(off),
        "no count: the backpack's alone"
    );
    let packed = g.create("sword", c, 1);
    g.call(c, REMOVE_ITEMS_BY_TAG, &[O(c), s("sword"), I(2)]);
    assert_eq!(due_at(&g.w, packed), Some(g.w.world_ms()));
    g.w.destroy_due();
    assert!(g.w.get(packed).is_none());
    assert_eq!([main, off].iter().filter(|&&i| g.w.get(i).is_none()).count(), 1);
}

const WALKS: [(&str, i32, bool, bool); 2] = [
    ("-1 takes both lists", -1, GONE, GONE),
    ("a count the backpack fills", 1, GONE, KEPT),
];

/// When RemoveItemsByTag is run on a party member, the inventory shall immediately take the matches of its backpack,
/// then those of its plot items, never party money copper; on a non-party creature, copper is in its backpack and is
/// removed too. [`Inventory::RemoveByTag` 0x00740430; `Inventory::Add` 0x00740950]
#[test]
fn remove_items_by_tag_walks_the_backpack_then_the_plot_items_and_never_party_money() {
    for (case, count, plain_gone, plot_gone) in WALKS {
        let mut g = Bench::new();
        let hero = g.w.hero();
        let party = g.w.party();
        let plain = g.create("sword", hero, 1);
        let plot = g.loose("sword");
        g.data(plot).plot = true;
        assert!(moved(&mut g, plot, hero, NO_CAN_ADD));
        let copper = put(&mut g, "sword", 1, party);
        g.data(copper).base_item = crate::game::items::loot::COPPER;
        g.call(hero, REMOVE_ITEMS_BY_TAG, &[O(hero), s("sword"), I(count)]);
        assert_eq!((g.gone(plain), g.gone(plot)), (plain_gone, plot_gone), "party: {case}");
        assert!(!g.gone(copper), "party: {case}: party money is not walked");
    }

    let mut g = Bench::new();
    let npc = g.stranger();
    let plain = g.create("sword", npc, 1);
    let copper = g.create("copper", npc, 1);
    g.w.get_mut(copper).unwrap().tag = "sword".into();
    let plot = g.loose("sword");
    g.data(plot).plot = true;
    assert!(moved(&mut g, plot, npc, NO_CAN_ADD));
    g.call(npc, REMOVE_ITEMS_BY_TAG, &[O(npc), s("sword"), I(-1)]);
    assert!(g.gone(plain) && g.gone(copper) && g.gone(plot));
}

/// When RemoveItemsByTag is run on a placeable or a store, the item location shall immediately take every match of its
/// one list however short of the count, another tag staying. [`ItemPossessor::TakeItemsByTag` 0x00763070 at 0x007630A6]
#[test]
fn remove_items_by_tag_takes_a_placeables_and_a_stores_matches_whole() {
    for kind in [ObjectType::Placeable, ObjectType::Store] {
        let mut g = Bench::new();
        let c = g.stranger();
        let holder = g.w.add(kind, "h", "h", g.area, Vec3::ZERO);
        let (a, b) = (g.create("sword", holder, 1), g.create("sword", holder, 1));
        let other = g.create("shield", holder, 1);
        g.call(c, REMOVE_ITEMS_BY_TAG, &[O(holder), s("sword"), I(5)]);
        assert!(g.gone(a) && g.gone(b), "{kind:?}: every match destroyed");
        assert!(
            !g.gone(other) && held(&g, holder).contains(&other),
            "{kind:?}: another tag stays"
        );
    }
}

/// One row of the walk over a stack of arrows: who holds it, the stack, whether it is infinite or made ammunition, and
/// the stack left where it stays held.
struct Stacked {
    case: &'static str,
    holder: fn(&mut Bench) -> u32,
    stack: i32,
    infinite: bool,
    made: bool,
    left: i32,
}

const STACKED: [Stacked; 2] = [
    Stacked {
        case: "made ammunition in a chest: two split off",
        holder: |g| g.chest(),
        stack: 5,
        infinite: FINITE,
        made: true,
        left: 3,
    },
    Stacked {
        case: "an infinite stack of one in a creature's backpack: two given, the stack kept",
        holder: |g| g.stranger(),
        stack: 1,
        infinite: INFINITE,
        made: false,
        left: 1,
    },
];

/// When RemoveItemsByTag with a count of 2 is run, the item location shall immediately take each match for what is left
/// of the count, splitting it off a larger stack, an infinite one (which keeps its stack) and made ammunition alike:
/// the walk asks an item nothing but its stack. [`ItemLocation::RemoveByTag` 0x00761B30, `ItemLocation::Remove`
/// 0x007619E0 at 0x00761A88, 0x00761AAE; made ammunition is passed over by RemoveItem's handler alone, 0x0066C496]
#[test]
fn remove_items_by_tag_splits_the_count_off_an_infinite_or_made_stack() {
    for Stacked {
        case,
        holder,
        stack,
        infinite,
        made,
        left,
    } in STACKED
    {
        let mut g = Bench::new();
        let caller = g.stranger();
        let holder = holder(&mut g);
        let arrows = g.create("arrows", holder, stack);
        g.w.get_mut(arrows).unwrap().tag = "arrows".into();
        g.data(arrows).props.infinite = infinite;
        g.data(arrows).made = made;
        g.call(caller, REMOVE_ITEMS_BY_TAG, &[O(holder), s("arrows"), I(2)]);
        assert_eq!(
            (held(&g, holder).contains(&arrows), g.stack(arrows)),
            (true, left),
            "{case}"
        );
    }
}

/// When RemoveItemsByTag is run on a placeable, the item script commands shall immediately take each match out of the
/// chest and destroy it by an event due now, delivered at the next drain. [`ScriptBackend::ForScript_RemoveItemsByTag`
/// 0x007621E0 at 0x00762220, `CCItem::ForScript_DestroyObject` 0x00752C90]
#[test]
fn remove_items_by_tag_destroys_each_match_by_an_event_due_now() {
    let mut g = Bench::new();
    let c = g.stranger();
    let chest = g.chest();
    let sword = g.create("sword", chest, 1);
    g.call(c, REMOVE_ITEMS_BY_TAG, &[O(chest), s("sword"), I(-1)]);
    assert!(held(&g, chest).is_empty(), "out of the chest at once");
    let o = g.w.activity(sword).expect("not destroyed before its event");
    assert!(o.destroy_pending);
    assert_eq!(due_at(&g.w, sword), Some(g.w.world_ms()));
    g.w.destroy_due();
    assert!(g.w.get(sword).is_none(), "its event 0xB destroys it");
}

/// If an item is not destroyable, then the item script commands shall immediately take it out of its holder, its
/// destroy event destroying nothing. [`ScriptBackend::ForScript_RemoveItemsByTag` 0x007621E0,
/// `CCItem::ForScript_DestroyObject` 0x00752C90 at 0x00752CA7]
#[test]
fn an_item_not_destroyable_is_taken_out_and_kept() {
    let mut g = Bench::new();
    let chest = g.chest();
    let sword = g.create("sword", chest, 1);
    g.w.standing_mut(sword).unwrap().removal.destroyable = false;
    g.with(|f| crate::game::items::inventory::for_script_remove_items_by_tag(&mut f.game, vec![sword]));
    assert!(held(&g, chest).is_empty());
    g.w.destroy_due();
    assert!(g.w.get(sword).is_some());
}

/// Whether an item is in the pack before it is dropped.
const PACKED: bool = true;
const NOT_PACKED: bool = false;

/// When the interface drops an item, the inventory shall immediately take it out of its pack or slot and delete it, and
/// answer done; an id that is no item is refused. [`CCCreature::HandleMessage_DropItemMessage` 0x006A72E0 at
/// 0x006A732A, 0x006A735B, 0x006A738F]
#[test]
fn a_dropped_item_is_deleted_wherever_it_is() {
    for (case, slot, packed) in [
        ("in the pack", None, PACKED),
        ("worn", Some(MAIN), NOT_PACKED),
        ("held by no one", None, NOT_PACKED),
    ] {
        let mut g = Bench::new();
        let hero = g.w.hero();
        let sword = g.loose("sword");
        if packed {
            assert!(
                g.with(|f| crate::game::items::inventory::add_item(&mut f.game, sword, hero)),
                "{case}"
            );
        }
        if let Some(slot) = slot {
            assert!(g.equip_item(hero, sword, slot, -1), "{case}");
        }
        assert!(
            g.with(|f| crate::game::items::drop_item_gui(&mut f.game, hero, sword))
                .done,
            "{case}"
        );
        assert!(g.w.get(sword).is_none(), "{case}");
        assert!(
            !g.w.backpack(hero).contains(&sword) && g.slot(hero, MAIN).is_none(),
            "{case}"
        );
    }
    let mut g = Bench::new();
    let hero = g.w.hero();
    let sword = g.create("sword", hero, 1);
    assert!(
        !g.with(|f| crate::game::items::drop_item_gui(&mut f.game, hero, 99_999))
            .done,
        "an id that is no item"
    );
    assert!(g.w.backpack(hero).contains(&sword));
}

/// When the interface drops an item, the inventory shall immediately deliver the holder's INVENTORY_REMOVED inside the
/// call, none left queued. [`CCCreature::HandleMessage_DropItemMessage` 0x006A72E0 at 0x006A7338: the flag 0x400]
#[test]
fn a_drops_removal_is_told_to_the_holder_at_once() {
    let mut g = Bench::new();
    let hero = g.w.hero();
    let (plain, dropped) = (g.create("sword", hero, 1), g.create("sword", hero, 1));
    g.with(|f| crate::game::items::inventory::take_item(&mut f.game, plain));
    let queued_by_a_plain_removal = queued(&g, REMOVED).len();
    assert_eq!(
        queued_by_a_plain_removal, 1,
        "fixture: a plain removal queues its event"
    );
    assert!(
        g.with(|f| crate::game::items::drop_item_gui(&mut f.game, hero, dropped))
            .done
    );
    assert_eq!(queued(&g, REMOVED).len(), queued_by_a_plain_removal);
}

/// `ItemMove::ItemMove` 0x007617F0 leaves the moved items empty (+0x20, 0x0076183D) and the merge byte 0 (+0x30,
/// 0x00761849): a move that stops at the default moves nothing, so the screen gets no click and no full overlay.
/// The drop of an id that is no item (`GetItemById` answering 0, 0x006A732A) stops there, for an id naming no
/// object and for an object of another kind alike.
#[test]
fn dropping_a_missing_or_non_item_id_reports_no_move_sound_or_overlay() {
    use crate::game::items::{GuiItemMove, drop_item_gui};
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let placeable = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let mut f = crate::scripting::delivery::functions(&mut w);
    for item in [0x7FFF_0000, placeable] {
        assert_eq!(
            drop_item_gui(&mut f.game, 0x7FFF_0001, item),
            GuiItemMove {
                done: false,
                sound_row: None,
                flash_full: false,
            },
            "item {item}"
        );
    }
}

/// One row of a holder of an inventory: a creature outside the party, and the party.
struct Owner {
    case: &'static str,
    of: fn(&mut Bench) -> u32,
}

impl Owner {
    const fn new(case: &'static str, of: fn(&mut Bench) -> u32) -> Self {
        Self { case, of }
    }
}

const OWNERS: [Owner; 2] = [
    Owner::new("a creature", super::super::Bench::stranger),
    Owner::new("the party", |g| g.w.party()),
];

/// The plot list gets the remaining count on both a creature and the party. Vanilla passes the
/// full requested count to it at 0x007404CF: an improvement over the exe (#534).
#[test]
fn remove_items_by_tag_splits_only_the_remainder_from_the_plot_stack() {
    for Owner { case, of } in OWNERS {
        let mut g = Bench::new();
        let holder = of(&mut g);
        let plot = loose_stack(&mut g, "arrows", 5);
        g.data(plot).plot = true;
        g.w.get_mut(plot).unwrap().tag = "sword".into();
        assert!(moved(&mut g, plot, holder, NO_CAN_ADD | NO_EVENTS | NO_MERGE), "{case}");
        let plain = put(&mut g, "sword", 1, holder);
        let caller = g.stranger();
        g.call(caller, REMOVE_ITEMS_BY_TAG, &[O(holder), s("sword"), I(3)]);
        g.w.destroy_due();
        assert!(g.w.get(plain).is_none(), "{case}: the backpack match was destroyed");
        assert_eq!(g.stack(plot), 3, "{case}: the plot stack supplied two");
        assert!(held(&g, holder).contains(&plot), "{case}");
    }
}

/// Plot items count toward the equipment shortfall. If all three locations run short, every
/// match is still destroyed.
#[test]
fn remove_items_by_tag_counts_plot_matches_before_equipment() {
    for (count, worn_destroyed) in [(2, false), (3, true), (4, true)] {
        let mut g = Bench::new();
        let holder = g.stranger();
        let worn = g.loose("sword");
        assert!(g.equip_item(holder, worn, MAIN, -1));
        let plain = g.create("sword", holder, 1);
        let plot = g.loose("sword");
        g.data(plot).plot = true;
        assert!(moved(&mut g, plot, holder, NO_CAN_ADD | NO_EVENTS | NO_MERGE));

        g.call(holder, REMOVE_ITEMS_BY_TAG, &[O(holder), s("sword"), I(count)]);
        g.w.destroy_due();
        assert!(g.w.get(plain).is_none(), "count {count}: backpack match");
        assert!(g.w.get(plot).is_none(), "count {count}: plot match");
        assert_eq!(g.w.get(worn).is_none(), worn_destroyed, "count {count}: worn match");
    }
}
