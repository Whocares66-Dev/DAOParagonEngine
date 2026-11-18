//! The party's requirements: approval, one record an id in the list `CCParty` +0x300 (`PartyMemberApproval`).

use super::*;
use crate::game::party::membership::write_to_save;
use crate::game::party::tests_support::{approval_of, approval_rows, approving, restore_rows};
use crate::gui::interface_queues::take_approval_notices;
use crate::scripting::commands::names::SET_FOLLOWER_APPROVAL_DESCRIPTION;
use crate::scripting::commands::party::tests_support::tests::adjust_approval_on;
use crate::scripting::machine::{Host, Machine};
use crate::scripting::value::Value;

/// Fixture: an id no object has, as a save's record for a follower whose area is not loaded.
const NOT_LOADED: u32 = 0x7FFF_0001;

/// A script command run on a machine holding `stack` (its last cell on top) with `args` arguments, as the exe's handler
/// is entered: what it answered and what the stack holds after.
fn run_on(w: &mut World, command: u16, stack: &[Value], args: u8) -> (Result<(), String>, Vec<Value>) {
    let mut m = Machine::default();
    for v in stack {
        m.push(v.clone());
    }
    let r = Host::call(&mut crate::scripting::delivery::functions(w), &mut m, command, args);
    (r, m.stack().to_vec())
}

/// The ids of the records, in the list's order.
fn ids(w: &World) -> Vec<u32> {
    approval_records(w).iter().map(|r| r.follower).collect()
}

/// When a script enables approval for an id with no record, the party shall immediately append a record for it at
/// approval 0 with no description; for an id with a record it shall change nothing.
/// [ForScript_SetFollowerApprovalEnabled 0x00635960, PartyMemberApproval 0x00630580]
#[test]
fn enabling_approval_appends_a_record_at_0_for_an_id_without_one() {
    let (mut w, hero) = hero_alone();
    let [a, b, c] = ["a", "b", "c"].map(|t| stranger(&mut w, t));
    for o in [c, a, NOT_LOADED, b] {
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(o), I(1)]);
    }
    assert_eq!(ids(&w), [c, a, NOT_LOADED, b], "appended in the order enabled, any id");
    assert!(
        approval_records(&w)
            .iter()
            .all(|r| r.approval == 0 && r.description.is_none())
    );
    call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(a), I(-35), I(0)]);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(a), I(88)]);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(a), I(1)]);
    assert_eq!(ids(&w), [c, a, NOT_LOADED, b], "enabling again moves nothing");
    assert_eq!(approval_rows(&w)[1], (a as i32, -35, Some(88)));
}

/// When a script disables approval for an id, the party shall immediately delete that id's record, the other records
/// and their order kept; with no record it shall change nothing. [ForScript_SetFollowerApprovalEnabled 0x00635960,
/// 0x00635A32]
#[test]
fn disabling_approval_deletes_the_ids_record() {
    let (mut w, hero) = hero_alone();
    let [a, b, c, never] = ["a", "b", "c", "never"].map(|t| stranger(&mut w, t));
    for (o, approval, desc) in [(a, 10, 71), (b, 20, 72), (c, 30, 73)] {
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(o), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(o), I(approval), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(o), I(desc)]);
    }
    for o in [never, NOT_LOADED] {
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(o), I(0)]);
    }
    assert_eq!(approval_records(&w).len(), 3, "no record, nothing changes");
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(b), I(0)]);
    assert_eq!(approval_rows(&w), [(a as i32, 10, Some(71)), (c as i32, 30, Some(73))]);
    assert_eq!(ask(&mut w, GET_FOLLOWER_APPROVAL, b), 0);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(b), I(1)]);
    assert_eq!(approval_rows(&w)[2], (b as i32, 0, None), "a new record, last");
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(NOT_LOADED), I(1)]);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(NOT_LOADED), I(0)]);
    assert_eq!(ids(&w), [a, c, b], "an id of no creature is deleted alike");
}

/// When a script adjusts an id's approval, the party shall immediately set its record's approval to the 32-bit
/// wrapping sum held within -100..100; with no record it shall change nothing. [ModifyFollowerApproval 0x006311A0,
/// 0x0063122A, 0x0063122C, 0x0063123A]
#[test]
fn adjusting_approval_adds_the_amount_held_within_its_range() {
    // (case, approval before, amount, approval after)
    const CASES: [(&str, i32, i32, i32); 10] = [
        ("adds", 10, 5, 15),
        ("adds a negative", -40, 10, -30),
        ("reaches the top", 90, 10, 100),
        ("held at the top", 100, 50, 100),
        ("leaves the top", 100, -1, 99),
        ("reaches the bottom", -90, -10, -100),
        ("held at the bottom", -100, -500, -100),
        ("leaves the bottom", -100, 1, -99),
        ("wraps past the top to the bottom", 1, i32::MAX, -100),
        ("wraps past the bottom to the top", -1, i32::MIN, 100),
    ];
    for (case, before, amount, after) in CASES {
        let (mut w, hero, f) = approving(before);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(amount), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(after)], "{case}");
    }
    let (mut w, hero) = hero_alone();
    let f = follower(&mut w, "f", AVAILABLE);
    call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(25), I(0)]);
    assert_eq!(ask(&mut w, GET_FOLLOWER_APPROVAL, f), 0, "no record");
    assert!(approval_records(&w).is_empty(), "none made");
}

/// When a script asks an id's approval, the party shall immediately answer one int, its record's approval or 0 with
/// no record, and change nothing. [ForScript_GetFollowerApproval 0x006341C0, GetFollowerApproval 0x00661190]
#[test]
fn asking_approval_answers_the_records_approval_or_0() {
    let (mut w, hero, f) = approving(12);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(77)]);
    restore_rows(&mut w, &[(NOT_LOADED as i32, -20, None)]);
    let never = w.add(ObjectType::Creature, "never", "", w.module(), Vec3::ZERO);
    let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
    // (case, id asked, answer)
    let cases = [
        ("a creature's record", f, 12),
        ("a record with no creature", NOT_LOADED, -20),
        ("a creature with no record", never, 0),
        ("a placeable", thing, 0),
        ("no object", OBJECT_INVALID, 0),
    ];
    let records = approval_rows(&w);
    for (case, o, answer) in cases {
        assert_eq!(approval_of(&mut w, hero, o), [I(answer)], "{case}");
    }
    assert_eq!(approval_rows(&w), records, "asking changes nothing");
}

/// When a script sets an id's approval description, the party shall immediately write it to that id's record, its
/// approval and place kept; with no record it shall write nothing. [ForScript_SetFollowerApprovalDescription
/// 0x00631290, 0x00631319]
#[test]
fn a_description_is_written_only_to_a_record() {
    let (mut w, hero, f) = approving(-15);
    let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
    for (o, strref) in [(f, 500), (g, 600), (OBJECT_INVALID, 700)] {
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(o), I(strref)]);
    }
    assert_eq!(approval_rows(&w), [(f as i32, -15, Some(500))]);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(g), I(1)]);
    assert_eq!(
        approval_rows(&w)[1],
        (g as i32, 0, None),
        "none from the call made without a record"
    );
}

/// When a script adjusts a pool member's approval by an amount not 0 asking for the notice, the party shall immediately
/// queue one notice of the id and the raw amount. [AdjustFollowerApproval 0x006610D0, the party's alerts +0x330]
#[test]
fn the_approval_notice_is_queued_for_a_pool_member() {
    let (mut w, hero) = hero_alone();
    let f = follower(&mut w, "f", AVAILABLE);
    let s = stranger(&mut w, "s");
    for o in [f, s] {
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(o), I(1)]);
    }
    let g = follower(&mut w, "g", AVAILABLE);
    // (case, who, amount, notify, the notice queued); the calls run in this order, on one world.
    let cases = [
        ("a member's raw amount", f, 3, 1, Some((f, 3))),
        ("a second call, its own notice", f, -3, 1, Some((f, -3))),
        ("an amount of 0", f, 0, 1, None),
        ("not asked", f, 6, 0, None),
        ("a creature outside the pool", s, 7, 1, None),
        ("a member with no record", g, 8, 1, Some((g, 8))),
    ];
    for (case, o, amount, notify, notice) in cases {
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(o), I(amount), I(notify)]);
        assert_eq!(
            take_approval_notices(&mut w),
            notice.into_iter().collect::<Vec<_>>(),
            "{case}"
        );
    }
}

/// When a game is saved, the save shall immediately hold the approval records in the list's order, each its id,
/// approval and description. [WriteToSave 0x006343A0]
#[test]
fn a_save_holds_the_approval_records_in_order() {
    let (mut w, hero) = hero_alone();
    let [a, b] = ["a", "b"].map(|t| follower(&mut w, t, AVAILABLE));
    for (o, approval, desc) in [(b, -12, 371), (a, 55, 372)] {
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(o), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(o), I(approval), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(o), I(desc)]);
    }
    let saved = write_to_save(&w).approval;
    let record = |follower, approval, description| ApprovalRecord {
        follower,
        approval,
        description,
    };
    assert_eq!(saved, [record(b, -12, Some(371)), record(a, 55, Some(372))]);
}

/// When a load restores the approval records, the party shall immediately, for each in the file's order, enable its id,
/// adjust it by the saved approval and set the saved description. [Load 0x00637D50: 0x0063835C, 0x00638365, 0x00638375]
#[test]
fn a_load_enables_adjusts_and_describes_each_saved_record() {
    let (mut w, _) = hero_alone();
    let [a, b] = ["a", "b"].map(|t| follower(&mut w, t, AVAILABLE));
    let record = |follower, approval, description| ApprovalRecord {
        follower,
        approval,
        description,
    };
    let saved = [record(b, -12, Some(371)), record(a, 55, Some(372))];
    let (mut fresh, _) = hero_alone();
    let [a2, b2] = ["a", "b"].map(|t| stranger(&mut fresh, t));
    assert_eq!((a2, b2), (a, b), "the same ids");
    crate::game::party::approval::restore_approval(&mut fresh, &saved);
    assert_eq!(approval_records(&fresh), saved, "made again as saved");

    let a_id = a as i32;
    let b_id = b as i32;
    let not_loaded = NOT_LOADED as i32;
    // (case, approval of a's record before, or none; the saved rows; the records after)
    let cases: [(
        &str,
        Option<i32>,
        Vec<(i32, i32, Option<u32>)>,
        Vec<(i32, i32, Option<u32>)>,
    ); 4] = [
        (
            "a record of no creature kept",
            None,
            vec![(not_loaded, -20, Some(4))],
            vec![(not_loaded, -20, Some(4))],
        ),
        (
            "added to a record there",
            Some(10),
            vec![(a_id, 25, None)],
            vec![(a_id, 35, None)],
        ),
        (
            "held to the range",
            None,
            vec![(a_id, 150, None)],
            vec![(a_id, 100, None)],
        ),
        (
            "a second record adds",
            None,
            vec![(b_id, 20, None), (b_id, 30, Some(7))],
            vec![(b_id, 50, Some(7))],
        ),
    ];
    for (case, start, rows, after) in cases {
        let (mut w, hero) = hero_alone();
        let [a, _] = ["a", "b"].map(|t| stranger(&mut w, t));
        if let Some(start) = start {
            call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(a), I(1)]);
            call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(a), I(start), I(0)]);
        }
        restore_rows(&mut w, &rows);
        assert_eq!(approval_rows(&w), after, "{case}");
    }
}

/// If there is no party, then the approval commands shall immediately change no record and queue no notice, and
/// GetFollowerApproval shall answer 0, though a record holds another value. [AdjustFollowerApproval 0x0066112E,
/// GetFollowerApproval 0x006611B3, SetFollowerApprovalEnabled 0x0066122B, SetFollowerApprovalDescription 0x006612BA]
#[test]
fn without_a_party_the_approval_commands_change_nothing() {
    let (mut w, hero, f) = approving(30);
    let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
    let party = w.party();
    w.destroy(party);
    assert_eq!(crate::game::party::membership::get_party(&w), None);
    call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(5), I(1)]);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(0)]);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(g), I(1)]);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(42)]);
    assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
    assert_eq!(approval_rows(&w), [(f as i32, 30, None)]);
    assert!(take_approval_notices(&mut w).is_empty());
}

/// When a script runs an approval command, the command shall immediately pop the object, then its ints, and push one
/// int for GetFollowerApproval and nothing for the others. [GetFollowerApproval 0x00661190, SetFollowerApprovalEnabled
/// 0x006611F0, SetFollowerApprovalDescription 0x00661250, AdjustFollowerApproval 0x006610D0]
#[test]
fn the_approval_commands_pop_their_arguments_and_push_their_answer() {
    let (mut w, _, f) = approving(12);
    // (command, the stack, its last cell on top; args; the stack after)
    let cases: [(u16, Vec<Value>, u8, Vec<Value>); 4] = [
        (GET_FOLLOWER_APPROVAL, vec![I(5), O(f)], 1, vec![I(5), I(12)]),
        (SET_FOLLOWER_APPROVAL_ENABLED, vec![I(5), I(1), O(f)], 2, vec![I(5)]),
        (
            SET_FOLLOWER_APPROVAL_DESCRIPTION,
            vec![I(5), I(42), O(f)],
            2,
            vec![I(5)],
        ),
        (ADJUST_FOLLOWER_APPROVAL, vec![I(5), I(0), I(3), O(f)], 3, vec![I(5)]),
    ];
    for (command, stack, args, after) in cases {
        assert_eq!(run_on(&mut w, command, &stack, args), (Ok(()), after), "{command}");
    }
    assert_eq!(
        approval_rows(&w),
        [(f as i32, 15, Some(42))],
        "the ints popped after the object"
    );
    let (r, _) = adjust_approval_on(&mut w, &[I(0), I(5), O(OBJECT_INVALID)], 3);
    assert_eq!(r, Ok(()), "no object is no error");
}

/// If an approval command's pop finds no cell or a cell of another type, then the command shall immediately fail with
/// an error and change no record. [GetFollowerApproval 0x0066119B, SetFollowerApprovalEnabled 0x006611FE,
/// SetFollowerApprovalDescription 0x00661288]
#[test]
fn an_approval_commands_failed_pop_is_an_error() {
    let (mut w, _, f) = approving(12);
    let before = approval_rows(&w);
    // (case, command, the stack, its last cell on top; args)
    let failing: [(&str, u16, Vec<Value>, u8); 6] = [
        ("Get, an empty stack", GET_FOLLOWER_APPROVAL, vec![], 1),
        ("Get, an int for the object", GET_FOLLOWER_APPROVAL, vec![I(7)], 1),
        ("Enabled, the int missing", SET_FOLLOWER_APPROVAL_ENABLED, vec![O(f)], 2),
        (
            "Enabled, an int for the object",
            SET_FOLLOWER_APPROVAL_ENABLED,
            vec![O(f), I(0)],
            2,
        ),
        (
            "Description, an empty stack",
            SET_FOLLOWER_APPROVAL_DESCRIPTION,
            vec![],
            2,
        ),
        (
            "Description, an int for the object",
            SET_FOLLOWER_APPROVAL_DESCRIPTION,
            vec![O(f), I(42)],
            2,
        ),
    ];
    for (case, command, stack, args) in failing {
        assert!(run_on(&mut w, command, &stack, args).0.is_err(), "{case}");
    }
    assert_eq!(approval_rows(&w), before, "a failed pop changes nothing");
}
