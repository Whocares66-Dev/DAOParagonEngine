//! CanUseItem as a script runs it and as the interface asks it, and the steps of the rule that are not a requirement or a
//! restriction: a damaged item, a locked quickbar, the slots of the creature's layout, a stack used in full by others.

use super::*;
use crate::game::items::can_use::NO_ITEM_ABILITY;

/// An item state and the answer the script command gives for it.
struct Asked {
    case: &'static str,
    damaged: bool,
    answer: i32,
}

const fn asked(case: &'static str, damaged: bool, answer: i32) -> Asked {
    Asked { case, damaged, answer }
}

const ASKED: [Asked; 2] = [asked("a whole item", WHOLE, 1), asked("a damaged item", DAMAGED, 0)];

/// When CanUseItem is run with a creature and an item, the item script commands shall immediately push 1 where the
/// creature can use the item and 0 where it cannot. [`ScriptCommand::CANUSEITEM` 0x00665710 at 0x00665726, 0x0066574A,
/// 0x00665782, 0x00665796; `CCCreature::ForScript_CanUseItem` 0x006AE8B0 at 0x006AE905]
#[test]
fn can_use_item_pushes_whether_the_creature_can_use_the_item() {
    for Asked { case, damaged, answer } in ASKED {
        let mut g = usable_game();
        let (c, item) = stranger_and_item(&mut g, "plain");
        g.data(item).damaged = damaged;
        let stack = can_use_command(
            &mut g,
            &sheets(),
            &mut Conditions::default(),
            Some(I(UNDER)),
            [O(c), O(item)],
        );
        assert_eq!(stack, [I(UNDER), I(answer)], "{case}");
    }
}

/// What a cell of a command's arguments names.
#[derive(Clone, Copy)]
enum Cell {
    Creature,
    Hero,
    Item,
    Placeable,
    Missing,
}

/// The id no object has (an id the interface's movie names that is not in the world).
const NO_SUCH_OBJECT: u32 = 999_999;

/// A pair of arguments for CanUseItem, creature first: the object each names.
struct Misfit {
    case: &'static str,
    first: Cell,
    second: Cell,
}

const fn misfit(case: &'static str, first: Cell, second: Cell) -> Misfit {
    Misfit { case, first, second }
}

const MISFITS: [Misfit; 5] = [
    misfit("no creature", Cell::Missing, Cell::Item),
    misfit("a placeable", Cell::Placeable, Cell::Item),
    misfit("an item", Cell::Item, Cell::Item),
    misfit("no item", Cell::Creature, Cell::Missing),
    misfit("a creature", Cell::Creature, Cell::Creature),
];

/// If CanUseItem is given a first object that is no creature or a second that is no item, then the item script commands
/// shall immediately push 0 and run no restriction script. [`ScriptCommand::CANUSEITEM` 0x00665710 at 0x00665775,
/// 0x00665779, 0x0066577D; `GetCreatureById` 0x005D58C0, `GetItemById` 0x005D5870]
#[test]
fn can_use_item_with_an_object_that_does_not_fit_pushes_0_and_runs_no_restriction() {
    let mut g = usable_game();
    let (c, item) = stranger_and_item(&mut g, "sword");
    let placeable = g.chest();
    g.data(item).props.properties = vec![RESTRICTION_PROPERTY];
    let mut ops = vec![
        Op::Const(I(1)),
        Op::Const(s("ran")),
        Op::Const(O(item)),
        Op::Action {
            command: SET_LOCAL_INT,
            args: 3,
        },
    ];
    ops.extend(sets_can_use(c, 1));
    let mut conditions = Conditions::default().with("cond_500", ops);
    for Misfit { case, first, second } in MISFITS {
        let object = |cell| match cell {
            Cell::Creature => c,
            Cell::Hero => g.w.hero(),
            Cell::Item => item,
            Cell::Placeable => placeable,
            Cell::Missing => OBJECT_INVALID,
        };
        let cells = [O(object(first)), O(object(second))];
        let stack = can_use_command(&mut g, &sheets(), &mut conditions, None, cells);
        assert_eq!(stack, [I(0)], "{case}");
    }
    assert_eq!(g.w.get(item).unwrap().locals.ints.get("ran"), None, "no script ran");
}

/// A bar's lock, as the creature's party data has it.
#[derive(Clone, Copy)]
enum Bar {
    Locked,
    Unlocked,
    Missing,
}

/// Whether the creature may change its equipment (`SetCanChangeEquipment`, creature +0x5F4).
const CAN_CHANGE: bool = true;
const CANNOT_CHANGE: bool = false;

/// An item ability that is one (abi_base row).
const ABILITY: i32 = 11_106;

/// An item's ability, whether its creature may change its equipment, its quickbar, and the answer.
struct Lock {
    case: &'static str,
    ability: i32,
    can_change: bool,
    bar: Bar,
    usable: bool,
}

const fn lock(case: &'static str, ability: i32, can_change: bool, bar: Bar, usable: bool) -> Lock {
    Lock {
        case,
        ability,
        can_change,
        bar,
        usable,
    }
}

const LOCKS: [Lock; 7] = [
    lock("an ability", ABILITY, CANNOT_CHANGE, Bar::Locked, REFUSED),
    lock("ability 0", 0, CANNOT_CHANGE, Bar::Locked, REFUSED),
    lock("a negative ability", -1, CANNOT_CHANGE, Bar::Locked, REFUSED),
    lock("no ability", NO_ITEM_ABILITY, CANNOT_CHANGE, Bar::Locked, USABLE),
    lock("may change", ABILITY, CAN_CHANGE, Bar::Locked, USABLE),
    lock("no party data", ABILITY, CANNOT_CHANGE, Bar::Missing, USABLE),
    lock("unlocked bar", ABILITY, CANNOT_CHANGE, Bar::Unlocked, USABLE),
];

/// When CanUseItem is asked of a creature that may not change its equipment and whose quickbar is locked, the creature
/// shall immediately refuse an item that has any ability but none. [`CCCreature::ForScript_CanUseItem` 0x006AE8B0 at
/// 0x006AE916, 0x006AE91B, 0x006AE92A, 0x006AE93B, 0x006AE94D]
#[test]
fn a_locked_quickbar_keeps_a_creature_from_an_item_with_an_ability() {
    for Lock {
        case,
        ability,
        can_change,
        bar,
        usable,
    } in LOCKS
    {
        let mut g = usable_game();
        let (c, item) = stranger_and_item(&mut g, "plain");
        g.w.get_mut(c)
            .unwrap()
            .state
            .insert("can_change_equipment", i32::from(can_change));
        let quickbar = |locked| crate::gui::quickbar::Quickbar {
            locked,
            ..Default::default()
        };
        match bar {
            Bar::Locked => _ = g.w.interface.quickbars.insert(c, quickbar(true)),
            Bar::Unlocked => _ = g.w.interface.quickbars.insert(c, quickbar(false)),
            Bar::Missing => {}
        }
        g.data(item).ability = ability;
        let answer = can_use(&mut g, &sheets(), &mut Conditions::default(), c, item);
        assert_eq!(answer, usable, "{case}");
    }
}

/// A creature's tag, the item's EquippableSlots mask, and the answer.
struct Fit {
    case: &'static str,
    tag: &'static str,
    slots: i32,
    usable: bool,
}

const fn fit(case: &'static str, tag: &'static str, slots: i32, usable: bool) -> Fit {
    Fit {
        case,
        tag,
        slots,
        usable,
    }
}

/// The armour slot's bit (inventory slot 4), among the slots every creature has in [`sheets`] and not among the dog's.
const ARMOUR_SLOT_BIT: i32 = 1 << 4;

const FITS: [Fit; 5] = [
    fit("armour on a person", "gen00fl_alistair", ARMOUR_SLOT_BIT, USABLE),
    fit("armour on a dog", "dog", ARMOUR_SLOT_BIT, REFUSED),
    fit("no slot at all", "dog", 0, USABLE),
    fit("a slot nobody has", "gen00fl_alistair", 0x200, REFUSED),
    fit("one of two slots", "gen00fl_alistair", 0x202, USABLE),
];

/// When CanUseItem is asked of a creature, the creature shall immediately refuse an item with equippable slots none of
/// which its layout has. [`CCCreature::ForScript_CanUseItem` 0x006AE8B0 at 0x006AEB82..0x006AEB97;
/// `HasEquippableSlotMatch` 0x0069F110]
#[test]
fn an_item_needs_a_slot_the_creatures_layout_has() {
    for Fit {
        case,
        tag,
        slots,
        usable,
    } in FITS
    {
        let mut g = usable_game();
        let (c, item) = stranger_and_item(&mut g, "plain");
        g.w.get_mut(c).unwrap().tag = tag.into();
        let mut sheets = sheets();
        sheets
            .ints
            .insert((crate::game::items::BITM_BASE, "EquippableSlots", PLAIN_BASE), slots);
        let answer = can_use(&mut g, &sheets, &mut Conditions::default(), c, item);
        assert_eq!(answer, usable, "{case}");
    }
}

/// Which place the creature has among those held for an item's use.
#[derive(Clone, Copy)]
enum Held {
    Not,
    First,
    Last,
}

/// A stack's size, the places other creatures hold, the asking creature's own place, and the answer.
struct Places {
    case: &'static str,
    stack: i32,
    others: u32,
    held: Held,
    usable: bool,
}

const fn places(case: &'static str, stack: i32, others: u32, held: Held, usable: bool) -> Places {
    Places {
        case,
        stack,
        others,
        held,
        usable,
    }
}

const PLACES: [Places; 7] = [
    places("no place held", 1, 0, Held::Not, USABLE),
    places("fewer places than items", 3, 2, Held::Not, USABLE),
    places("places fill the stack", 2, 2, Held::Not, REFUSED),
    places("one place fills one", 1, 1, Held::Not, REFUSED),
    places("more places than items", 1, 2, Held::Not, REFUSED),
    places("a holder, last", 2, 1, Held::Last, USABLE),
    places("a holder, first", 2, 1, Held::First, USABLE),
];

/// When CanUseItem is asked of a creature, the creature shall immediately refuse an item whose stack is used in full by
/// other creatures, and reserve no place by asking. [`CCCreature::ForScript_CanUseItem` 0x006AE8B0 at
/// 0x006AEBDD..0x006AEC0A; `CCItem::GetReservationCount` 0x006A9600, `HasReservation` 0x006AE360]
#[test]
fn a_stack_used_in_full_by_others_is_free_only_to_a_creature_holding_a_place() {
    for Places {
        case,
        stack,
        others,
        held,
        usable,
    } in PLACES
    {
        let mut g = usable_game();
        let (c, item) = stranger_and_item(&mut g, "plain");
        let mut list: Vec<u32> = (0..others).map(|n| c + 1000 + n).collect();
        match held {
            Held::Not => {}
            Held::First => list.insert(0, c),
            Held::Last => list.push(c),
        }
        g.data(item).stack = stack;
        g.data(item).reservations = list.clone();
        let answer = can_use(&mut g, &sheets(), &mut Conditions::default(), c, item);
        assert_eq!(answer, usable, "{case}");
        assert_eq!(g.data(item).reservations, list, "{case}: asking reserves nothing");
    }
}

/// When CanUseItem is asked of a pool member that meets a requirement, has the item's ability, a passing restriction, a
/// slot and a free stack, the creature shall immediately accept the item. [`CCCreature::ForScript_CanUseItem` 0x006AE8B0
/// at 0x006AEC0C]
#[test]
fn an_item_that_passes_every_step_is_used() {
    let mut g = usable_game();
    let hero = g.w.hero();
    let item = g.loose("sword");
    for property in [STRENGTH, DEXTERITY] {
        set_total(&mut g, hero, property, 20.0);
    }
    g.data(item).ability = ABILITY;
    g.data(item).props.properties = vec![RESTRICTION_PROPERTY];
    let mut sheets = sheets();
    sheets.ints.insert(
        (crate::game::items::BITM_BASE, "EquippableSlots", DEMANDING_BASE),
        ARMOUR_SLOT_BIT,
    );
    let mut conditions = Conditions::default().with("cond_500", sets_can_use(hero, 1));
    assert!(can_use(&mut g, &sheets, &mut conditions, hero, item));
}

/// A pair of ids as the interface's movie sends them, the item's state and what the movie gets back.
struct Query {
    case: &'static str,
    first: Cell,
    second: Cell,
    damaged: bool,
    answer: Option<bool>,
}

const fn query(case: &'static str, first: Cell, second: Cell, damaged: bool, answer: Option<bool>) -> Query {
    Query {
        case,
        first,
        second,
        damaged,
        answer,
    }
}

const QUERIES: [Query; 9] = [
    query("outside the party", Cell::Creature, Cell::Item, WHOLE, Some(USABLE)),
    query("the hero", Cell::Hero, Cell::Item, WHOLE, Some(USABLE)),
    query("a damaged item", Cell::Creature, Cell::Item, DAMAGED, Some(REFUSED)),
    query("the ids swapped", Cell::Item, Cell::Creature, WHOLE, None),
    query("no creature", Cell::Missing, Cell::Item, WHOLE, None),
    query("a placeable", Cell::Placeable, Cell::Item, WHOLE, None),
    query("no item", Cell::Creature, Cell::Missing, WHOLE, None),
    query("a placeable item", Cell::Creature, Cell::Placeable, WHOLE, None),
    query("a creature item", Cell::Creature, Cell::Creature, WHOLE, None),
];

/// When the interface asks CreatureCanUseItem with a creature's id and an item's, the creature shall immediately answer
/// whether it can use the item. [`GuiFSCommand:: CreatureCanUseItem` 0x00715180 at 0x0071526F, 0x00715273,
/// 0x00715278..0x0071529B]
/// Lodged here, the interface's at its rollout.
#[test]
fn the_interfaces_can_use_question_names_the_creature_then_the_item() {
    for Query {
        case,
        first,
        second,
        damaged,
        answer,
    } in QUERIES
    {
        let mut g = usable_game();
        let (c, item) = stranger_and_item(&mut g, "plain");
        let placeable = g.chest();
        g.data(item).damaged = damaged;
        let id = |cell| match cell {
            Cell::Creature => c,
            Cell::Hero => g.w.hero(),
            Cell::Item => item,
            Cell::Placeable => placeable,
            Cell::Missing => NO_SUCH_OBJECT,
        };
        let args = format!("{} {}", id(first), id(second));
        assert_eq!(g.with(|f| f.creature_can_use_item(&args)), answer, "{case}");
    }
}
