//! The places held for an item's use: a stack is not used by more creatures than it has items. A place is made where an item
//! ability's use is pending and let go where it ends.

use super::*;
use crate::game::items::can_use::{release_for_use, reserve_for_use};

/// Where the creature stands among the places held for an item.
#[derive(Clone, Copy)]
enum Held {
    Absent,
    First,
    Middle,
    Last,
}

/// The places other creatures hold, the creature's own, the stack, and what the use gets: its answer and whether the creature
/// joined the list.
struct Joins {
    case: &'static str,
    others: u32,
    held: Held,
    stack: i32,
    allowed: bool,
    joins: bool,
}

const fn joins(case: &'static str, others: u32, held: Held, stack: i32, allowed: bool, joins: bool) -> Joins {
    Joins {
        case,
        others,
        held,
        stack,
        allowed,
        joins,
    }
}

/// A stack larger than any list of the rows.
const BIG_STACK: i32 = 10;
const ALLOWED: bool = true;
const FAILS: bool = false;
const JOINS: bool = true;
const NO_CHANGE: bool = false;

const JOINS_ROWS: [Joins; 6] = [
    joins("an absent creature", 2, Held::Absent, BIG_STACK, ALLOWED, JOINS),
    joins("first in the list", 1, Held::First, BIG_STACK, ALLOWED, NO_CHANGE),
    joins("amid the list", 2, Held::Middle, BIG_STACK, ALLOWED, NO_CHANGE),
    joins("last in the list", 1, Held::Last, BIG_STACK, ALLOWED, NO_CHANGE),
    joins("a holder, a full stack", 1, Held::Last, 2, ALLOWED, NO_CHANGE),
    joins("another, a full stack", 2, Held::Absent, 2, FAILS, NO_CHANGE),
];

/// The places held for an item: `others` other creatures' and the creature `hero`'s own as `held` says.
fn list_of(hero: u32, others: u32, held: Held) -> Vec<u32> {
    let mut list: Vec<u32> = (0..others).map(|n| hero + 1000 + n).collect();
    match held {
        Held::Absent => {}
        Held::First => list.insert(0, hero),
        Held::Middle => list.insert(1, hero),
        Held::Last => list.push(hero),
    }
    list
}

/// When an item ability's use reaches its pending step, the item shall immediately hold a place for the creature at the
/// end of its list unless it holds one. [`CSSubActionHandler::UseAbilityPending` 0x007A8600;
/// `CCItem::AddReservationIfAbsent` 0x007A83C0 at 0x007A83D6, 0x007A83DF]
#[test]
fn a_use_holds_a_place_for_the_creature_at_the_end_of_the_list() {
    for Joins {
        case,
        others,
        held,
        stack,
        joins,
        ..
    } in JOINS_ROWS
    {
        let mut g = usable_game();
        let hero = g.w.hero();
        let item = g.create("sword", hero, 1);
        let mut list = list_of(hero, others, held);
        g.data(item).stack = stack;
        g.data(item).reservations = list.clone();
        reserve_for_use(&mut g.w, hero, item);
        if joins {
            list.push(hero);
        }
        assert_eq!(g.data(item).reservations, list, "{case}");
    }
}

/// When an item ability's use reaches its pending step with the stack used in full by other creatures, the item shall
/// immediately fail the use for a creature that holds no place. [`CSSubActionHandler::UseAbilityPending` 0x007A8600 at
/// 0x007A8612..0x007A861B]
#[test]
fn a_use_fails_where_others_use_the_stack_in_full() {
    for Joins {
        case,
        others,
        held,
        stack,
        allowed,
        ..
    } in JOINS_ROWS
    {
        let mut g = usable_game();
        let hero = g.w.hero();
        let item = g.create("sword", hero, 1);
        g.data(item).stack = stack;
        g.data(item).reservations = list_of(hero, others, held);
        assert_eq!(reserve_for_use(&mut g.w, hero, item), allowed, "{case}");
    }
}

/// When a creature reserves the same item twice, the item shall hold one place for it, leaving a stack of two free to
/// another creature. [`CCItem::AddReservationIfAbsent` 0x007A83C0; `GetReservationCount` 0x006A9600]
#[test]
fn a_creature_reserving_twice_holds_one_place() {
    let mut g = usable_game();
    let hero = g.w.hero();
    let item = g.create("sword", hero, 1);
    g.data(item).stack = 2;
    assert!(reserve_for_use(&mut g.w, hero, item));
    assert!(reserve_for_use(&mut g.w, hero, item));
    assert_eq!(g.data(item).reservations, [hero]);
    let other = g.stranger();
    assert!(can_use(&mut g, &sheets(), &mut Conditions::default(), other, item));
}

/// When an item that is not the creature's own is pending for a use, the item shall fail the use and hold no place.
/// [`CSSubActionHandler:: UseAbilityPending` 0x007A8600 at 0x007A8715..0x007A8790]
#[test]
fn a_use_of_an_item_that_is_not_the_creatures_own_fails() {
    let mut g = usable_game();
    let hero = g.w.hero();
    let item = g.create("sword", hero, 1);
    let stranger = g.stranger();
    assert!(!reserve_for_use(&mut g.w, stranger, item));
    assert!(g.data(item).reservations.is_empty());
}

/// The creature whose places the release rows let go of.
const LETTING_GO: u32 = 7;

/// The places held, and those left when the creature [`LETTING_GO`] lets go.
struct Release {
    case: &'static str,
    before: &'static [u32],
    after: &'static [u32],
}

const fn release(case: &'static str, before: &'static [u32], after: &'static [u32]) -> Release {
    Release { case, before, after }
}

const RELEASES: [Release; 4] = [
    release("its place", &[7], &[]),
    release("the others in order", &[3, 7, 5, 9], &[3, 5, 9]),
    release("every copy", &[7, 3, 7, 7], &[3]),
    release("holding none", &[3, 5], &[3, 5]),
];

/// When an item ability's use ends, the item shall immediately let go of every place of the creature, keeping the others'
/// in their order. [`Commands::UseAbilityEnd` 0x00746BA0 at 0x00746CDE; `CCItem::ReleaseReservation` 0x006AEC10]
#[test]
fn a_use_that_ends_lets_go_of_every_place_of_the_creature() {
    for Release { case, before, after } in RELEASES {
        let mut g = usable_game();
        let item = g.loose("sword");
        g.data(item).reservations = before.to_vec();
        release_for_use(&mut g.w, LETTING_GO, item);
        assert_eq!(g.data(item).reservations, after, "{case}");
    }
}
