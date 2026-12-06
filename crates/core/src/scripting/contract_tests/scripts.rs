//! The script command's requirements of the machine's own commands: a script run by another (Deprecated_ExecuteScript
//! 0x00653DE0), the random numbers (Random 0x0064EAB0, RandomFloat 0x0064EB20) and IsPackageLoaded (0x006657B0).

use super::*;
use crate::scripting::commands::names::{
    DEPRECATED_EXECUTE_SCRIPT, IS_PACKAGE_LOADED, PRINT_OBJECT, PRINT_STRING, RANDOM, RANDOM_FLOAT,
};

/// A script printing OBJECT_SELF (PrintObject's line: the id in hex).
fn who() -> Vec<Op> {
    vec![i(0), Op::SelfObject, action(PRINT_OBJECT, 2), Op::Retn]
}

/// When a script executes another for a target, Deprecated_ExecuteScript shall immediately run it nested with
/// OBJECT_SELF the target, OBJECT_INVALID where the target names no object, the caller going on after. [ExecuteScript
/// 0x00653DE0; RunScript 0x00A31E70]
#[test]
fn execute_script_runs_the_script_for_its_target() {
    let mut w = world();
    let dog = creature(&mut w, "");
    /// An id no object has.
    const NOBODY: u32 = 0x1234;
    for (case, target, seen) in [("an object", dog, dog), ("an id of nothing", NOBODY, OBJECT_INVALID)] {
        let mut book = Book::default().with("who", who());
        let ops = [executing("who", target), say("after"), vec![Op::Retn]].concat();
        let ran = run_with(&mut w, &mut book, OBJECT_INVALID, ops);
        assert_eq!(
            ran.printed,
            [format!("{seen:x}"), "after".to_owned()],
            "{case}: {ran:?}"
        );
    }
}

/// When the script Deprecated_ExecuteScript ran ends, whatever it left or however it ended, the script command shall
/// immediately leave the caller's cells under its arguments as they were and push nothing. [ExecuteScript 0x00653DE0:
/// RunScript's answer dropped, `XOR EAX,EAX` at 0x00653ECC; RunScript 0x00A31E70 truncates at 0x00A3203F;
/// RunLoadedScript's Truncate 0x00A31DFE]
#[test]
fn execute_script_leaves_the_callers_stack_as_it_was() {
    #[rustfmt::skip]
    let cases = [
        ("a script that leaves two cells", vec![i(99), i(98), Op::Retn]),
        ("a script that fails with two cells pushed", vec![i(99), i(98), action(PRINT_OBJECT, 2), Op::Retn]),
    ];
    for (case, nested) in cases {
        let mut book = Book::default().with("nested", nested);
        let ops = [vec![i(7)], executing("nested", OBJECT_INVALID), vec![Op::Retn]].concat();
        let ran = run_with(&mut world(), &mut book, OBJECT_INVALID, ops);
        assert!(ran.ok(), "{case}: {ran:?}");
        assert_eq!(ran.stack, [I(7)], "{case}");
    }
}

/// If the script Deprecated_ExecuteScript ran fails, then the caller shall go on to its end, what the nested script did
/// before its failure kept. [ExecuteScript 0x00653DE0: the CALL at 0x00653EA8, its answer unread]
#[test]
fn a_failing_nested_script_does_not_end_its_caller() {
    // broken: prints "inner", then PrintString on an empty stack, which fails it.
    let broken = [
        say("inner"),
        vec![action(PRINT_STRING, 2)],
        say("not reached"),
        vec![Op::Retn],
    ]
    .concat();
    let mut book = Book::default().with("broken", broken);
    let ops = [executing("broken", OBJECT_INVALID), say("after"), vec![Op::Retn]].concat();
    let ran = run_with(&mut world(), &mut book, OBJECT_INVALID, ops);
    assert!(ran.ok(), "{ran:?}");
    assert_eq!(ran.printed.first().map(String::as_str), Some("inner"));
    assert_eq!(ran.printed.last().map(String::as_str), Some("after"));
    assert!(!ran.printed.iter().any(|l| l == "not reached"), "{:?}", ran.printed);
}

/// If Deprecated_ExecuteScript's name, popped first, is not a string, or its target, popped second, is not an object,
/// then the script command shall immediately end the run, running nothing. [ExecuteScript 0x00653DE0: StackPopString
/// at 0x00653E2A, StackPopObject at 0x00653E59, -639 at 0x00653E44]
#[test]
fn execute_script_with_a_cell_of_another_type_ends_the_run() {
    let mut w = world();
    let dog = creature(&mut w, "");
    #[rustfmt::skip]
    let cases = [
        ("the object where the name goes", vec![Op::Const(st("bark")), Op::Const(O(dog))]),
        ("an int where the object goes", vec![i(0), s("bark")]),
    ];
    for (case, cells) in cases {
        let mut book = Book::default().with("bark", [say("bark"), vec![Op::Retn]].concat());
        let ops = [
            cells,
            vec![action(DEPRECATED_EXECUTE_SCRIPT, 2)],
            say("after"),
            vec![Op::Retn],
        ]
        .concat();
        let ran = run_with(&mut w, &mut book, OBJECT_INVALID, ops);
        assert!(!ran.ok(), "{case}");
        assert!(ran.printed.is_empty(), "{case}: {:?}", ran.printed);
    }
}

/// The int Random pushes for `n` and the stream's next word, as the handler makes it: no draw for 0, else the word
/// modulo `n` taken unsigned, negated for a negative `n`.
fn random_of(n: i32, word: u32) -> i32 {
    let remainder = (word % n as u32) as i32;
    if n < 0 { remainder.wrapping_neg() } else { remainder }
}

/// When a script calls Random(n), the script command shall immediately draw the world's next word, unless n is 0, and push
/// the word modulo n taken unsigned, negated for a negative n, the cell under n kept. [RANDOM 0x0064EAB0: `JZ 0x0064eaf4`
/// at 0x0064EAD6, `DIV ECX` at 0x0064EAEA, the negation at 0x0064EAF2; RandomGenerator::Next 0x004E7050]
#[test]
fn random_draws_the_next_word_modulo_n() {
    let mut w = world();
    let mut twin = *w.random();
    for n in [1, 2, 6, 100, 7919, i32::MAX, -10, i32::MIN, 0, 6] {
        let expected = if n == 0 { 0 } else { random_of(n, twin.next_word()) };
        let ran = call(&mut w, OBJECT_INVALID, RANDOM, &[I(n), st("below")]);
        assert_eq!(ran.stack, [st("below"), I(expected)], "Random({n})");
    }
    assert_eq!(
        w.random_mut().next_word(),
        twin.next_word(),
        "one word drawn a call, none for 0, run after run"
    );
}

/// When a script calls RandomFloat, the script command shall immediately push the world's RandomFloat stream's next
/// float, popping nothing, each call the next in order. [RANDOMFLOAT 0x0064EB20: StackPushFloat at 0x0064EB5D]
#[test]
fn random_float_pushes_the_streams_next_float_in_order() {
    let mut w = world();
    let mut expected = *w.random();
    let ran = run(
        &mut w,
        OBJECT_INVALID,
        vec![i(7), action(RANDOM_FLOAT, 0), action(RANDOM_FLOAT, 0), Op::Retn],
    );
    let (first, second) = (expected.unit(), expected.unit());
    assert_eq!(ran.stack, [I(7), F(first), F(second)]);
    assert_eq!(*w.random(), expected, "the stream left where the two draws put it");
}

/// A campaign's packages, a name asked, and the answer.
struct Package {
    case: &'static str,
    packages: &'static [&'static str],
    name: &'static str,
    loaded: i32,
}

/// When a script asks IsPackageLoaded of a name, the script command shall immediately push 1 where the running campaign
/// lists it whole in any ASCII case, else 0. [ISPACKAGELOADED 0x006657B0 -> 0x005FBC10; ESI zeroed at 0x006657F2]
#[test]
fn is_package_loaded_answers_the_campaigns_list() {
    #[rustfmt::skip]
    let cases = [
        Package { case: "a listed package", packages: &["alpha", "beta"], name: "beta", loaded: 1 },
        Package { case: "a name not listed", packages: &["alpha"], name: "gamma", loaded: 0 },
        Package { case: "no list", packages: &[], name: "alpha", loaded: 0 },
        Package { case: "the empty name", packages: &[], name: "", loaded: 0 },
        Package { case: "another ASCII case", packages: &["Core_EP1"], name: "CORE_ep1", loaded: 1 },
        Package { case: "a part of a name", packages: &["Core_EP1"], name: "core", loaded: 0 },
    ];
    for Package {
        case,
        packages,
        name,
        loaded,
    } in cases
    {
        let mut w = world();
        w.set_packages(packages.iter().map(|p| (*p).to_owned()));
        let ran = call(&mut w, OBJECT_INVALID, IS_PACKAGE_LOADED, &[st(name)]);
        assert_eq!(ran.stack, [I(loaded)], "{case}");
    }
}

/// When a script calls IsPackageLoaded with any count, the script command shall immediately pop one string and push one
/// int, the cells under it kept. [ISPACKAGELOADED 0x006657B0: StackPopString at 0x006657F9, no count read]
#[test]
fn is_package_loaded_pops_one_string_whatever_the_count() {
    for count in [1, 2] {
        let mut w = world();
        w.set_packages(["alpha".to_owned()]);
        let ran = call_counted(
            &mut w,
            OBJECT_INVALID,
            IS_PACKAGE_LOADED,
            count,
            &[st("alpha"), st("other"), I(7)],
        );
        assert_eq!(ran.stack, [I(7), st("other"), I(1)], "count {count}");
    }
}
