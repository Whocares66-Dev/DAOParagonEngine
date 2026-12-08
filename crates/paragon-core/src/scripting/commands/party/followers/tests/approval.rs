use super::newcomer;

use crate::game::party::approval::APPROVAL;
use crate::game::party::membership::AVAILABLE;
use crate::game::party::tests_support::run_on;
use crate::game::party::tests_support::{approval_of, approval_rows, approving};
use crate::gui::interface_queues::take_approval_notices;
use crate::scripting::commands::names::{
    ADJUST_FOLLOWER_APPROVAL, GET_FOLLOWER_APPROVAL, SET_FOLLOWER_APPROVAL_DESCRIPTION, SET_FOLLOWER_APPROVAL_ENABLED,
    SET_FOLLOWER_STATE,
};
use crate::scripting::commands::party::tests_support::tests::{approving_follower, record_ids};
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::call;
use crate::world::World;

/// AdjustFollowerApproval(bNotify) queues the notice for a pool member, record or not, with the raw amount, past
/// the clamp (0x0066115F-0x00661182); a creature outside the pool gets none (Party.md), nor does bNotify 0
/// (0x00661147-0x0066114C), though the approval changes, nor an amount of 0. Each call is its own notice, in order:
/// the merging is AddApprovalChange's (0x006298F0), which takes them one at a time.
#[test]
fn approval_notices() {
    let mut w = World::default();
    let hero = w.hero();
    let f = newcomer(&mut w, "f");
    let stranger = newcomer(&mut w, "s");
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(2)]);
    // No record: nothing changes, the notice is queued all the same. No notify, no zero amount: none.
    call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(5), I(1)]);
    call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(7), I(0)]);
    call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(0), I(1)]);
    call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(stranger), I(9), I(1)]);
    assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(0)]);
    assert_eq!(crate::gui::interface_queues::approval_notices_told(&w), [(f, 5)]);
    // The raw amount past the clamp, each call queued as it came.
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
    call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(200), I(1)]);
    assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(APPROVAL)]);
    call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-205), I(1)]);
    call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(8), I(0)]);
    assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(8 - APPROVAL)]);
    assert_eq!(take_approval_notices(&mut w), [(f, 5), (f, 200), (f, -205)]);
    assert!(take_approval_notices(&mut w).is_empty());
}

/// 0x006610E5-0x0066110B: the object then the amount; either pop failing is 0xFFFFFD81, an error, and nothing
/// changes.
#[test]
fn adjustfollowerapproval_0x006610d0_a_failed_pop_is_an_error_and_changes_nothing() {
    let (mut w, hero, f) = approving_follower();
    // Nothing on the stack: the object's pop fails.
    let (r, _) = run_on(&mut w, ADJUST_FOLLOWER_APPROVAL, &[], 3);
    assert!(r.is_err());
    // The object alone: the amount's pop fails.
    let (r, _) = run_on(&mut w, ADJUST_FOLLOWER_APPROVAL, &[O(f)], 2);
    assert!(r.is_err());
    // An int where the object is popped first.
    let (r, _) = run_on(&mut w, ADJUST_FOLLOWER_APPROVAL, &[I(1), O(f), I(5)], 3);
    assert!(r.is_err());
    assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(0)]);
    assert!(take_approval_notices(&mut w).is_empty());
}

/// 0x0066110D `CMP argc,2 / JLE`: with 2 arguments bNotify is not popped and stays 0 (0x006610DD): the approval
/// changes, no notice; with 3 its pop failing is the error.
#[test]
fn adjustfollowerapproval_0x006610d0_bnotify_is_popped_only_past_two_arguments() {
    let (mut w, hero, f) = approving_follower();
    let (r, stack) = run_on(&mut w, ADJUST_FOLLOWER_APPROVAL, &[I(5), O(f)], 2);
    assert_eq!(r, Ok(()));
    assert!(stack.is_empty());
    assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(5)]);
    assert!(take_approval_notices(&mut w).is_empty(), "bNotify 0 by default");
    // Three arguments, the third missing: StackPopInteger fails.
    let (r, _) = run_on(&mut w, ADJUST_FOLLOWER_APPROVAL, &[I(5), O(f)], 3);
    assert!(r.is_err());
}

/// 0x00661142 `ModifyFollowerApproval(id, amount)`: an enabled follower's approval moves by the amount within
/// -APPROVAL..APPROVAL; one with approval not enabled keeps 0.
#[test]
fn adjustfollowerapproval_0x006610d0_modifies_an_enabled_followers_approval_within_its_range() {
    let (mut w, hero, f) = approving_follower();
    let g = newcomer(&mut w, "g");
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(AVAILABLE)]);
    for (amount, approval) in [(30, 30), (-45, -15), (500, APPROVAL), (-500, -APPROVAL)] {
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(amount), I(0)]);
        assert_eq!(
            call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]),
            [I(approval)],
            "{amount}"
        );
    }
    call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(g), I(10), I(0)]);
    assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(g)]), [I(0)]);
}

/// 0x0066123C `SETNZ`: any non-zero int (-1, 2) enables; a follower with no record gets one at 0, one with a record
/// keeps it and its approval.
#[test]
fn setfollowerapprovalenabled_0x006611f0_enabling_makes_a_record_at_0_or_keeps_one() {
    let (mut w, hero, f) = approving(30);
    let g = newcomer(&mut w, "g");
    let h = newcomer(&mut w, "h");
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(g), I(-1)]);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(h), I(2)]);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
    assert_eq!(record_ids(&w), [f as i32, g as i32, h as i32]);
    assert_eq!(
        approval_of(&mut w, hero, f),
        [I(30)],
        "a kept record keeps its approval"
    );
    assert_eq!(approval_of(&mut w, hero, g), [I(0)]);
    call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(h), I(7), I(0)]);
    assert_eq!(approval_of(&mut w, hero, h), [I(7)], "the new record takes adjustments");
}

/// 0x00661243 with 0: the record is deleted; GetFollowerApproval answers 0 and AdjustFollowerApproval no longer
/// changes it.
#[test]
fn setfollowerapprovalenabled_0x006611f0_disabling_deletes_the_record() {
    let (mut w, hero, f) = approving(30);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(0)]);
    assert!(record_ids(&w).is_empty());
    assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
    call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(10), I(0)]);
    assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
    // Enabled again, the record starts over at 0.
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
    assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
}

/// The follower's record gets the strref as its description (the LocString copied into +0x78,
/// 0x0063134B..0x00631382); a second call replaces it: the last strref given is kept. Only the description changes:
/// the record's approval and its place in the list stay, and only the named follower's record changes (the walk
/// stops at the id equal to the one given, 0x0063130C).
#[test]
fn set_follower_approval_description_0x00631290_writes_the_named_records_description() {
    let (mut w, hero, f) = approving(-40);
    let g = newcomer(&mut w, "g");
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(g), I(1)]);
    call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(g), I(25), I(0)]);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(1234)]);
    assert_eq!(approval_rows(&w), [(f as i32, -40, Some(1234)), (g as i32, 25, None)]);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(g), I(5)]);
    assert_eq!(
        approval_rows(&w),
        [(f as i32, -40, Some(1234)), (g as i32, 25, Some(5))],
        "setting g's leaves f's"
    );
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(6)]);
    assert_eq!(approval_of(&mut w, hero, f), [I(-40)]);
    assert_eq!(approval_of(&mut w, hero, g), [I(25)]);
    assert_eq!(approval_rows(&w), [(f as i32, -40, Some(6)), (g as i32, 25, Some(5))]);
}

/// A record kept for an id no creature has is in the exe's list (+0x300) too: the match at 0x0063130C finds it and
/// its description is written, its approval and place kept.
#[test]
fn set_follower_approval_description_0x00631290_reaches_an_unplaced_record() {
    let (mut w, hero, f) = approving(10);
    let none: i32 = 9999;
    assert!(w.get(none as u32).is_none());
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(none as u32), I(1)]);
    call(
        &mut w,
        hero,
        SET_FOLLOWER_APPROVAL_DESCRIPTION,
        &[O(none as u32), I(88)],
    );
    assert_eq!(approval_rows(&w), [(f as i32, 10, None), (none, 0, Some(88))]);
}
