//! The machine's requirements: a compiled script run by name over the one stack its nested runs share, the opcodes'
//! results, a failure's end, the limits on nesting, instructions and calls, and what a run answers (`CVirtualMachine`:
//! `RunScript` 0x00A31E70, `LoadScript` 0x00A2DC10, `RunLoadedScript` 0x00A31D00, `RunScriptChunk` 0x00A301B0).

use super::*;
use crate::scripting::commands::names::{INT_TO_STRING, PRINT_STRING};
use crate::scripting::value::Kind;

/// `RunScriptChunk`'s instruction limit for the outermost run and every run nested in it (`CMP [ESI+0x60],0x20000` at
/// 0x00A3029B).
const INSTRUCTION_LIMIT: usize = 0x20000;
/// The return stack's depth (`PushReturnAddress` 0x00A2D180, `CMP ECX,0x80` at 0x00A2D1A0).
const RETURN_DEPTH: usize = 0x80;

/// The bytes `ops` take in a script: what a jump over them counts.
fn size(ops: &[Op]) -> i32 {
    ops.iter().map(Op::encoded_size).sum::<u32>() as i32
}

/// A script of `depth` calls one inside another, `body` run in the innermost: each JSR jumps over the RETN its call
/// returns to.
fn calls_deep(depth: usize, body: Vec<Op>) -> Vec<Op> {
    let over = size(&[Op::Jsr(0), Op::Retn]);
    let mut ops = Vec::new();
    for _ in 0..depth {
        ops.extend([Op::Jsr(over), Op::Retn]);
    }
    ops.extend(body);
    ops.push(Op::Retn);
    ops
}

/// Whether a run's error is the code given.
fn ended_with(ran: &Ran, code: &str) -> bool {
    ran.result.as_ref().is_err_and(|e| e.what.contains(code))
}

/// A name a script asks the machine to run, and whether a script runs.
struct Named {
    case: &'static str,
    name: &'static str,
    runs: bool,
}

/// When a script is run by name, the machine shall immediately run nothing for an empty name, a name no source has, or
/// a name given with its `.ncs`, the caller going on. [RunScript 0x00A31E70: `JZ` at 0x00A31EAD; LoadScript 0x00A2DC10
/// appends ".ncs"; `Resources::Find` 0x004D5BA0, FindNoWait 0x004D5A5D]
#[test]
fn a_script_runs_by_its_name_alone() {
    #[rustfmt::skip]
    let cases = [
        Named { case: "a name the install has", name: "bark", runs: true },
        Named { case: "an empty name", name: "", runs: false },
        Named { case: "a name the install lacks", name: "nothing", runs: false },
        Named { case: "the name with its extension", name: "bark.ncs", runs: false },
    ];
    for Named { case, name, runs } in cases {
        let mut book = Book::default()
            .with("bark", [say("bark"), vec![Op::Retn]].concat())
            .with("", [say("empty"), vec![Op::Retn]].concat());
        let ops = [executing(name, OBJECT_INVALID), say("after"), vec![Op::Retn]].concat();
        let ran = run_with(&mut world(), &mut book, OBJECT_INVALID, ops);
        assert!(ran.ok(), "{case}: {ran:?}");
        let expected: &[&str] = if runs { &["bark", "after"] } else { &["after"] };
        assert_eq!(ran.printed, expected, "{case}");
    }
}

/// When runs nest ten deep, the machine shall immediately refuse the eleventh, the ten running going on to their ends.
/// [LoadScript 0x00A2DC10: `CMP EAX,0xa` at 0x00A2DC53, -633; RunScript 0x00A31E70: `JNZ` at 0x00A31EEE; the count
/// lowered at 0x00A2DCE4 and as each run ends]
#[test]
fn the_eleventh_running_script_is_refused() {
    // again: ExecuteScript("again"), then a print of "back"; the test's script is the first of the ten.
    let again = [executing("again", OBJECT_INVALID), say("back"), vec![Op::Retn]].concat();
    let mut w = world();
    let mut book = Book::default().with("again", again);
    for run_number in ["the first run", "the next run, its slots given back"] {
        let ops = [executing("again", OBJECT_INVALID), say("after"), vec![Op::Retn]].concat();
        let ran = run_with(&mut w, &mut book, OBJECT_INVALID, ops);
        assert!(ran.ok(), "{run_number}: {ran:?}");
        let backs = ran.printed.iter().filter(|l| *l == "back").count();
        assert_eq!(backs, 9, "{run_number}: nine nested under the first, {:?}", ran.printed);
        assert_eq!(ran.printed.last().map(String::as_str), Some("after"), "{run_number}");
    }
}

/// A failing instruction, and the code the run ends with.
struct Failing {
    case: &'static str,
    ops: Vec<Op>,
    code: &'static str,
}

/// If an instruction fails, then the machine shall immediately end the run at it with its code, what the script did
/// before kept and the stack cut to its height at entry. [RunScriptChunk 0x00A301B0: DIV and MOD by zero 0x00A313A2,
/// 0x00A316BA, the FUCOM at 0x00A3164E, 0x00A31598, 0x00A31541, -644 at 0x00A31BD8; RunLoadedScript 0x00A31D00, the
/// Truncate at 0x00A31DFE]
#[test]
fn a_failing_instruction_ends_the_run_there() {
    let float = |f| Op::Const(F(f));
    let vector = || [1.0, 2.0, 3.0].map(float).to_vec();
    let cases = vec![
        Failing {
            case: "int / 0",
            ops: vec![i(7), i(0), Op::Div(Pair::IntInt)],
            code: "-644",
        },
        Failing {
            case: "int % 0",
            ops: vec![i(7), i(0), Op::Mod],
            code: "-644",
        },
        Failing {
            case: "float / 0.0",
            ops: vec![float(7.0), float(0.0), Op::Div(Pair::FloatFloat)],
            code: "-644",
        },
        Failing {
            case: "float / -0.0",
            ops: vec![float(7.0), float(-0.0), Op::Div(Pair::FloatFloat)],
            code: "-644",
        },
        Failing {
            case: "float / int 0",
            ops: vec![float(7.0), i(0), Op::Div(Pair::FloatInt)],
            code: "-644",
        },
        Failing {
            case: "int / 0.0",
            ops: vec![i(7), float(0.0), Op::Div(Pair::IntFloat)],
            code: "-644",
        },
        Failing {
            case: "vector / 0.0",
            ops: [vector(), vec![float(0.0), Op::Div(Pair::VectorFloat)]].concat(),
            code: "-644",
        },
        Failing {
            case: "0.0 and a vector",
            ops: [vec![float(0.0)], vector(), vec![Op::Div(Pair::FloatVector)]].concat(),
            code: "-644",
        },
        Failing {
            case: "a jump into an instruction",
            ops: vec![Op::Jsr(12), Op::Nop, action(PRINT_STRING, 0)],
            code: "no instruction there",
        },
    ];
    for Failing { case, ops, code } in cases {
        let script = [say("before"), vec![i(5)], ops, say("after"), vec![Op::Retn]].concat();
        let ran = run(&mut world(), OBJECT_INVALID, script);
        assert!(ended_with(&ran, code), "{case}: {ran:?}");
        assert_eq!(ran.printed, ["before"], "{case}: the script stops at the instruction");
        assert!(
            ran.stack.is_empty(),
            "{case}: the stack cut to its height at entry: {:?}",
            ran.stack
        );
    }
}

/// When a float is divided by a NaN or by a float not zero, the machine shall immediately push the quotient and go on,
/// a vector divided by a float whichever is on top. [RunScriptChunk 0x00A301B0: `JNP 0x00A31BD6` at 0x00A31657 not
/// taken for a NaN; 0x00A31488]
#[test]
fn a_division_by_a_nan_or_a_float_not_zero_goes_on() {
    let ops = [7.0, f32::NAN]
        .map(|f| Op::Const(F(f)))
        .into_iter()
        .chain([Op::Div(Pair::FloatFloat)])
        .chain([2.0, 4.0, 6.0, 2.0].map(|f| Op::Const(F(f))))
        .chain([Op::Div(Pair::VectorFloat)])
        .chain([4.0, 2.0, 4.0, 6.0].map(|f| Op::Const(F(f))))
        .chain([Op::Div(Pair::FloatVector), Op::Retn])
        .collect();
    let ran = run(&mut world(), OBJECT_INVALID, ops);
    assert!(ran.ok(), "{ran:?}");
    let floats: Vec<f32> = ran.stack.iter().map(|v| v.float().unwrap()).collect();
    assert!(floats[0].is_nan(), "7 / NaN is made, not refused");
    assert_eq!(floats[1..], [1.0, 2.0, 3.0, 0.5, 1.0, 1.5]);
}

/// When a script orders two floats of which either is a NaN, the machine shall immediately push 0 for each of GEQ, GT,
/// LT and LEQ and go on; two floats in order are ordered. [RunScriptChunk 0x00A301B0: `FCOMPP` at 0x00A311A6,
/// 0x00A311E6, 0x00A31203 and 0x00A311BF, the unordered flags taking the push of 0 at 0x00A30EE2]
#[test]
fn an_order_with_a_nan_is_false_and_the_run_goes_on() {
    let orders: [(&str, fn(Pair) -> Op, [i32; 2]); 4] = [
        ("GEQ", Op::Geq, [1, 0]),
        ("GT", Op::Gt, [1, 0]),
        ("LT", Op::Lt, [0, 1]),
        ("LEQ", Op::Leq, [0, 1]),
    ];
    for (name, order, ordered) in orders {
        let pairs = [
            (f32::NAN, 1.0),
            (1.0, f32::NAN),
            (f32::NAN, f32::NAN),
            (2.0, 1.0),
            (1.0, 2.0),
        ];
        let ops = pairs
            .iter()
            .flat_map(|&(a, b)| [Op::Const(F(a)), Op::Const(F(b)), order(Pair::FloatFloat)])
            .chain([Op::Retn])
            .collect();
        let ran = run(&mut world(), OBJECT_INVALID, ops);
        assert!(ran.ok(), "{name}: {ran:?}");
        let answers: Vec<i32> = ran.stack.iter().map(|v| v.int().unwrap()).collect();
        assert_eq!(answers, [0, 0, 0, ordered[0], ordered[1]], "{name}");
    }
}

/// When a script shifts an int right, the machine shall immediately push, for SHRIGHTII, the number shifted where it is
/// at or above 0 and the negation of its negation shifted where it is below (so toward zero), and for USHRIGHTII the
/// number shifted with its sign kept, each by the low five bits of the count. [RunScriptChunk 0x00A301B0: `NEG; SAR;
/// NEG` at 0x00A312BB, `SAR EAX, CL` at 0x00A312D1, `SAR EDX, CL` at 0x00A3131C]
#[test]
fn a_right_shift_keeps_the_sign_and_shrightii_rounds_toward_zero() {
    #[rustfmt::skip]
    let cases: [(i32, i32, i32, i32); 8] = [
        // a, count, SHRIGHTII, USHRIGHTII
        (20, 2, 5, 5),
        (-5, 1, -2, -3),
        (-1, 1, 0, -1),
        (-8, 2, -2, -2),
        (-7, 0, -7, -7),
        (-5, 33, -2, -3),
        (i32::MIN, 1, 0x4000_0000, -0x4000_0000),
        (i32::MAX, 31, 0, 0),
    ];
    for (a, count, signed, unsigned) in cases {
        let ops = vec![i(a), i(count), Op::ShRight, i(a), i(count), Op::UShRight, Op::Retn];
        let ran = run(&mut world(), OBJECT_INVALID, ops);
        assert!(ran.ok(), "{a} >> {count}: {ran:?}");
        let answers: Vec<i32> = ran.stack.iter().map(|v| v.int().unwrap()).collect();
        assert_eq!(answers, [signed, unsigned], "{a} >> {count}");
    }
}

/// When a script steps a cell that holds no int, or moves the stack pointer by an operand above 0, the machine shall
/// immediately leave the stack as it is and go on to the next instruction. [AddToInteger 0x00A2D110: `CMP [EDX+EAX*4],
/// 3; JNZ` at 0x00A2D121; MOVSP's `Truncate` 0x00A2F390 does nothing for a count not below the stack's]
#[test]
fn a_step_of_a_cell_that_is_no_int_and_a_movsp_upward_change_nothing() {
    let ops = vec![
        Op::Const(F(1.5)),
        Op::IncISp(-4),
        Op::DecISp(-4),
        i(7),
        Op::MovSp(4),
        Op::IncISp(-4),
        Op::Retn,
    ];
    let ran = run(&mut world(), OBJECT_INVALID, ops);
    assert!(ran.ok(), "{ran:?}");
    assert_eq!(ran.stack, [Value::Float(1.5), Value::Int(8)]);
}

/// A run's instructions, and whether it reaches the limit.
struct Counted {
    case: &'static str,
    ops: Vec<Op>,
    stopped: bool,
}

/// When a run has counted 0x20000 instructions, the machine shall immediately end it with -632 at the instruction that
/// reaches the count, a run of one fewer ending whole. [RunScriptChunk 0x00A301B0: the count added before each
/// instruction, `JGE 0x00A31B95` at 0x00A302A6]
#[test]
fn a_run_ends_at_its_0x20000th_instruction() {
    let nops = |n: usize| [vec![Op::Nop; n - 1], vec![Op::Retn]].concat();
    let cases = [
        Counted {
            case: "one instruction short of the limit",
            ops: nops(INSTRUCTION_LIMIT - 1),
            stopped: false,
        },
        Counted {
            case: "as many instructions as the limit",
            ops: nops(INSTRUCTION_LIMIT),
            stopped: true,
        },
        Counted {
            case: "a loop without end",
            ops: vec![Op::Nop, Op::Jmp(-size(&[Op::Nop]))],
            stopped: true,
        },
    ];
    for Counted { case, ops, stopped } in cases {
        let ran = run(&mut world(), OBJECT_INVALID, ops);
        assert_eq!(ended_with(&ran, "-632"), stopped, "{case}: {:?}", ran.result);
    }
}

/// When a run nests others, the machine shall count the outermost run's instructions and theirs as one count toward
/// 0x20000, a new outermost run beginning anew. [the machine's +0x60, zeroed by RunScript 0x00A31E70 at level -1 only,
/// 0x00A31EDB; tested at 0x00A3029B]
#[test]
fn nested_runs_count_toward_the_outermost_runs_limit() {
    /// The nested script's instructions: its NOPs, a print of "i" (three instructions) and its RETN.
    const INNER: usize = 1001;
    /// The outer loop's own instructions each time round: the target and the name pushed, the ACTION, the JMP back.
    const OUTER: usize = 4;
    let inner = [vec![Op::Nop; INNER - 4], say("i"), vec![Op::Retn]].concat();
    let round = executing("inner", OBJECT_INVALID);
    let outer = [round.clone(), vec![Op::Jmp(-size(&round))]].concat();
    // A round's print is its (3 + INNER - 1)th instruction; the limit's own instruction does not run.
    let print_in_round = (OUTER - 1) + (INNER - 1);
    let printed_rounds = (INSTRUCTION_LIMIT - 1 - print_in_round) / (OUTER + INNER) + 1;
    let mut w = world();
    let mut book = Book::default().with("inner", inner);
    for run_number in ["the first outermost run", "the next, counting anew"] {
        let ran = run_with(&mut w, &mut book, OBJECT_INVALID, outer.clone());
        assert!(ended_with(&ran, "-632"), "{run_number}: {:?}", ran.result);
        let rounds = ran.printed.iter().filter(|l| *l == "i").count();
        assert_eq!(rounds, printed_rounds, "{run_number}");
    }
}

/// A depth of calls, and whether the innermost body is reached.
struct Deep {
    case: &'static str,
    outer_calls: usize,
    inner_calls: Option<usize>,
    reached: bool,
}

/// When a JSR would bring the return stack to 0x80 addresses, the machine shall immediately end the run with -638, a
/// nested run counting on the depth of the run that started it. [PushReturnAddress 0x00A2D180: `CMP ECX,0x80` at
/// 0x00A2D1A0; `JZ 0x00A31BBA` at 0x00A30A75; the machine's +0x1750 zeroed at level -1 alone, 0x00A31EDE]
#[test]
fn the_return_stack_holds_fewer_than_0x80_addresses() {
    /// The outer script's calls when it starts the nested run.
    const OUTER_CALLS: usize = 100;
    // Held when a nested script makes its first call: the outer run's -1 and its calls, and the nested run's -1.
    let fits = RETURN_DEPTH - 1 - (1 + OUTER_CALLS + 1);
    #[rustfmt::skip]
    let cases = [
        Deep { case: "126 calls deep", outer_calls: RETURN_DEPTH - 2, inner_calls: None, reached: true },
        Deep { case: "127 calls deep", outer_calls: RETURN_DEPTH - 1, inner_calls: None, reached: false },
        Deep { case: "a nested run that fits above its caller's", outer_calls: OUTER_CALLS, inner_calls: Some(fits), reached: true },
        Deep { case: "a nested run one call past it", outer_calls: OUTER_CALLS, inner_calls: Some(fits + 1), reached: false },
    ];
    for Deep {
        case,
        outer_calls,
        inner_calls,
        reached,
    } in cases
    {
        let mut book = Book::default();
        let body = match inner_calls {
            Some(depth) => {
                book = book.with("inner", calls_deep(depth, say("deep")));
                executing("inner", OBJECT_INVALID)
            }
            None => say("deep"),
        };
        let ran = run_with(&mut world(), &mut book, OBJECT_INVALID, calls_deep(outer_calls, body));
        assert_eq!(ran.printed.iter().any(|l| l == "deep"), reached, "{case}: {ran:?}");
        match inner_calls {
            None => assert_eq!(ended_with(&ran, "-638"), !reached, "{case}"),
            Some(_) => assert!(ran.ok(), "{case}: the caller goes on"),
        }
    }
}

/// An instruction case, what it leaves on the stack and what it printed.
struct Computed {
    case: &'static str,
    ops: Vec<Op>,
    left: Vec<Value>,
    printed: Vec<&'static str>,
}

/// When a script runs the arithmetic, call, branch and base-pointer instructions, the machine shall immediately leave
/// on the stack what their opcode cases compute, in order. [RunScriptChunk 0x00A301B0; SAVEBP's base pointer
/// 0x00A30F5A]
#[test]
fn the_instructions_leave_what_their_cases_compute() {
    let over_retn = size(&[Op::Jsr(0), Op::Retn]);
    // for (i = 3; i; i--) print(i): the test, the print of the counter (now at -8 under the print's 0), the step.
    let print_counter = vec![
        i(0),
        Op::CpTopSp { offset: -8, size: 4 },
        action(INT_TO_STRING, 1),
        action(PRINT_STRING, 2),
        Op::DecISp(-4),
    ];
    let jz_to_end = size(&[Op::Jz(0)]) + size(&print_counter) + size(&[Op::Jmp(0)]);
    let jmp_to_test = -(size(&[Op::CpTopSp { offset: -4, size: 4 }, Op::Jz(0)]) + size(&print_counter));
    let print_global = vec![
        i(0),
        Op::CpTopBp { offset: -4, size: 4 },
        action(INT_TO_STRING, 1),
        action(PRINT_STRING, 2),
    ];
    let cases = vec![
        Computed {
            case: "int + int",
            ops: vec![i(2), i(3), Op::Add(Pair::IntInt)],
            left: vec![I(5)],
            printed: vec![],
        },
        Computed {
            case: "float * int",
            ops: vec![Op::Const(F(1.5)), i(2), Op::Mul(Pair::FloatInt)],
            left: vec![F(3.0)],
            printed: vec![],
        },
        Computed {
            case: "string + string",
            ops: vec![s("Lyna"), s(" of Highever"), Op::Add(Pair::StringString)],
            left: vec![st("Lyna of Highever")],
            printed: vec![],
        },
        Computed {
            case: "a subroutine puts its result in the caller's cell",
            ops: vec![
                Op::RsAdd(Kind::Int),
                Op::Jsr(over_retn),
                Op::Retn,
                i(42),
                Op::CpDownSp { offset: -8, size: 4 },
                Op::MovSp(-4),
                Op::Retn,
            ],
            left: vec![I(42)],
            printed: vec![],
        },
        Computed {
            case: "a loop counting down from 3",
            ops: [
                vec![i(3), Op::CpTopSp { offset: -4, size: 4 }, Op::Jz(jz_to_end)],
                print_counter.clone(),
                vec![Op::Jmp(jmp_to_test), Op::MovSp(-4)],
            ]
            .concat(),
            left: vec![],
            printed: vec!["3", "2", "1"],
        },
        Computed {
            case: "a global read and raised through the base pointer",
            ops: [
                vec![i(7), Op::SaveBp],
                print_global.clone(),
                vec![Op::IncIBp(-4)],
                print_global,
                vec![Op::RestoreBp, Op::MovSp(-4)],
            ]
            .concat(),
            left: vec![],
            printed: vec!["7", "8"],
        },
        Computed {
            case: "a vector times a float compared with a vector",
            ops: [1.0, 2.0, 3.0, 2.0]
                .map(|f| Op::Const(F(f)))
                .into_iter()
                .chain([Op::Mul(Pair::VectorFloat)])
                .chain([2.0, 4.0, 6.0].map(|f| Op::Const(F(f))))
                .chain([Op::Equal(Pair::VectorVector)])
                .collect(),
            left: vec![I(1)],
            printed: vec![],
        },
        Computed {
            case: "SAVEBP then RETN keeps the saved base pointer",
            ops: vec![Op::SaveBp],
            left: vec![I(0)],
            printed: vec![],
        },
    ];
    for Computed {
        case,
        ops,
        left,
        printed,
    } in cases
    {
        let ran = run(&mut world(), OBJECT_INVALID, [ops, vec![Op::Retn]].concat());
        assert!(ran.ok(), "{case}: {ran:?}");
        assert_eq!(ran.stack, left, "{case}");
        assert_eq!(ran.printed, printed, "{case}");
    }
}

/// Two texts compared, and the int EQUAL or NEQUAL leaves.
struct Compared {
    case: &'static str,
    ops: Vec<Op>,
    answer: i32,
}

/// When a script compares two strings or resources, the machine shall immediately answer by their texts, of one length
/// and with A to Z alone folded, whichever cell is the resource. [RunScriptChunk 0x00A301B0: tags 5 and 0x60 at
/// 0x00A30B93, 0x00A30B98; `EqualsNoCase` 0x004C0A50 at 0x00A30BFE; `WideEqualNoCase` 0x004C0350]
#[test]
fn strings_and_resources_compare_by_text_without_ascii_case() {
    let eq = || Op::Equal(Pair::StringString);
    let ne = || Op::NotEqual(Pair::StringString);
    let cases = vec![
        Compared {
            case: "a tag in another case",
            ops: vec![s("GEN00FL_Alistair"), s("gen00fl_alistair"), eq()],
            answer: 1,
        },
        Compared {
            case: "!= of a tag in another case",
            ops: vec![s("GEN00FL_Alistair"), s("gen00fl_alistair"), ne()],
            answer: 0,
        },
        Compared {
            case: "a resource against a string",
            ops: vec![r("None"), s("NONE"), eq()],
            answer: 1,
        },
        Compared {
            case: "an override left at none (gen00tr_talk)",
            ops: vec![r("none"), s("NONE"), ne()],
            answer: 0,
        },
        Compared {
            case: "an override set",
            ops: vec![r("bhm700_firstdoor.dlg"), s("NONE"), ne()],
            answer: 1,
        },
        Compared {
            case: "the resource on top",
            ops: vec![s("None"), r("NONE"), eq()],
            answer: 1,
        },
        Compared {
            case: "two resources",
            ops: vec![r("BHM700_FirstDoor.dlg"), r("bhm700_firstdoor.dlg"), eq()],
            answer: 1,
        },
        Compared {
            case: "a struct's string field",
            ops: vec![i(1), s("Door"), i(1), s("door"), Op::Equal(Pair::Structs(8))],
            answer: 1,
        },
        Compared {
            case: "letters outside A to Z",
            ops: vec![s("\u{c9}t\u{e9}"), s("\u{e9}t\u{e9}"), eq()],
            answer: 0,
        },
        Compared {
            case: "another length",
            ops: vec![s("door"), s("doors"), eq()],
            answer: 0,
        },
        Compared {
            case: "another text",
            ops: vec![s("door"), s("moor"), eq()],
            answer: 0,
        },
    ];
    for Compared { case, ops, answer } in cases {
        let ran = run(&mut world(), OBJECT_INVALID, [ops, vec![Op::Retn]].concat());
        assert_eq!(ran.stack, [I(answer)], "{case}: {:?}", ran.result);
    }
}

/// When a script is run for an object, the machine shall immediately push that object for OBJECT_SELF, OBJECT_INVALID
/// for a run for none. [RunScript 0x00A31E70, the slot's object stored at 0x00A31F35; RunScriptChunk 0x00A301B0 op 4]
#[test]
fn object_self_is_the_object_the_run_is_for() {
    let mut w = world();
    let c = creature(&mut w, "");
    for (case, caller) in [("an object", c), ("none", OBJECT_INVALID)] {
        let ran = run(&mut w, caller, vec![Op::SelfObject, Op::Retn]);
        assert_eq!(ran.stack, [O(caller)], "{case}");
    }
}

/// What a run leaves, and the int it answers.
struct Left {
    case: &'static str,
    cells: Vec<Value>,
    answer: Option<i32>,
}

/// When a run ends with one int left, the machine shall immediately answer that int; any other leaving answers none.
/// [GetReturnInteger 0x00A2D1B0; RunScript 0x00A31E70: `CMP [EDX+EBX*4],3` at 0x00A32023, 0x00A3202F; RunLoadedScript
/// zeroes the type at 0x00A31D53]
#[test]
fn a_run_answers_the_one_int_it_left() {
    let cases = vec![
        Left {
            case: "one int",
            cells: vec![I(4)],
            answer: Some(4),
        },
        Left {
            case: "a negative int",
            cells: vec![I(-3)],
            answer: Some(-3),
        },
        Left {
            case: "a float",
            cells: vec![F(4.0)],
            answer: None,
        },
        Left {
            case: "a string",
            cells: vec![st("4")],
            answer: None,
        },
        Left {
            case: "an object",
            cells: vec![O(2)],
            answer: None,
        },
        Left {
            case: "nothing",
            cells: vec![],
            answer: None,
        },
        Left {
            case: "two ints",
            cells: vec![I(4), I(5)],
            answer: None,
        },
    ];
    for Left { case, cells, answer } in cases {
        let ops = cells.into_iter().map(Op::Const).chain([Op::Retn]).collect();
        assert_eq!(answered(&mut world(), ops).1, answer, "{case}");
    }
}

/// When a run ends, the machine shall immediately count it as run where it left the stack as it began or one cell more,
/// and not otherwise. [RunScript 0x00A31E70: the compares at 0x00A3201B and 0x00A32061, 1 at 0x00A32051, 0 at
/// 0x00A32075; the call depth, not SAVEBP's base pointer, 0x00A31DB9]
#[test]
fn a_run_counts_as_run_when_it_leaves_one_cell_at_most() {
    let cases = [
        ("void main", vec![Op::Retn], true),
        ("a returned value", vec![i(0), Op::Retn], true),
        ("a saved base pointer", vec![Op::SaveBp, Op::Retn], true),
        ("two cells", vec![i(0), i(1), Op::Retn], false),
    ];
    for (case, ops, balanced) in cases {
        assert_eq!(answered(&mut world(), ops).0, balanced, "{case}");
    }
}

/// A host standing for the commands that take a stored state (6 AssignFunction, 7 DelayFunction, 585
/// CommandDoFunction), which Paragon's table does not hold (the root's open item 12): its command 1 prints the int on
/// top, its command 3 takes the state as their handlers do.
#[derive(Default)]
struct Taker {
    printed: Vec<String>,
    taken: Vec<crate::scripting::machine::SavedState>,
}

impl crate::scripting::machine::Host for Taker {
    fn call(&mut self, m: &mut Machine, command: u16, _: u8) -> Result<(), String> {
        match command {
            1 => {
                let n = m.pop_int()?;
                self.printed.push(n.to_string());
            }
            3 => self.taken.push(m.stack_pop_command()?),
            other => return Err(format!("no command {other}")),
        }
        Ok(())
    }
}

/// A case of a stored state: the script's instructions, what the run printed, what the resumed state printed after it.
struct Stored {
    case: &'static str,
    ops: fn() -> Vec<Op>,
    ran: &'static [&'static str],
    resumed: &'static [&'static str],
}

/// `before`, then STORE_STATE marking `marked` (the code the state resumes at) with `locals` bytes of the stack on top,
/// a jump over the action, then `between` and the command taking the state.
fn storing(before: Vec<Op>, locals: i32, marked: Vec<Op>, between: Vec<Op>) -> Vec<Op> {
    let mut ops = before;
    ops.push(Op::StoreState {
        resume: 0x10,
        bp: 0,
        sp: locals,
    });
    ops.push(Op::Jmp(6 + size(&marked) + 2));
    ops.extend(marked);
    ops.push(Op::Retn);
    ops.extend(between);
    ops.push(action(3, 0));
    ops.push(Op::Retn);
    ops
}

/// When a script stores its state and a command takes it, the machine shall resume it later at the code STORE_STATE
/// marked, on the cells as the command found them, returning into the run's callers. [STORE_STATE in RunScriptChunk
/// 0x00A301B0; `StackPopCommand` 0x00A2FD10: 0x00A2FE07..0x00A2FE6E; `RunScriptSituation` 0x00A320B0:
/// 0x00A32141..0x00A3219D]
#[test]
fn open_12_a_stored_state_resumes_at_its_mark_on_the_cells_taken() {
    #[rustfmt::skip]
    let cases = [
        Stored { case: "the action's code is jumped over, then run alone", ops: || storing(vec![i(1), action(1, 1)], 0, vec![i(7), action(1, 1)], vec![]), ran: &["1"], resumed: &["1", "7"] },
        Stored { case: "the cells as the command found them", ops: || storing(vec![i(5)], 4, vec![action(1, 1)], vec![Op::IncISp(-4)]), ran: &[], resumed: &["6"] },
        Stored { case: "the action returns into its caller", ops: || vec![Op::Jsr(19), i(1), action(1, 1), Op::Retn, Op::StoreState { resume: 0x10, bp: 0, sp: 0 }, Op::Jmp(19), i(2), action(1, 1), Op::Retn, action(3, 0), Op::Retn], ran: &["1"], resumed: &["1", "2", "1"] },
    ];
    for Stored {
        case,
        ops,
        ran,
        resumed,
    } in cases
    {
        let mut host = Taker::default();
        let mut m = Machine::default();
        m.run(&script("stored", ops()), &mut host).unwrap();
        assert_eq!(host.printed, ran, "{case}: the run");
        let taken = host.taken.pop().expect("the state taken");
        m.resume(taken, &mut host).unwrap();
        assert_eq!(host.printed, resumed, "{case}: resumed");
    }
}

/// Two structure cells compared, and whether EQUAL finds them equal.
struct Structures {
    case: &'static str,
    a: Value,
    b: Value,
    equal: bool,
}

/// The type bytes of an event and of a location cell.
const EVENT_TYPE: u8 = 0x10;
const LOCATION_TYPE: u8 = crate::game::commands::LOCATION;

/// A location cell in `area` at `position`, its orientation vector `toward`.
fn location_cell(area: u32, position: Vec3, toward: Vec3) -> Value {
    let l = crate::game::commands::Location {
        area,
        position,
        ..Default::default()
    }
    .with_vector(toward);
    crate::game::commands::script_commands::location_value(l)
}

/// An event cell of `kind` from `creator` to `target`, its ints `ints`, carrying `effects` effects.
fn event_cell(kind: i32, creator: u32, target: u32, ints: &[i32], effects: usize) -> Value {
    let mut e = event(kind, creator, target);
    for (i, v) in ints.iter().enumerate() {
        e.data.set_int(i, *v);
    }
    e.effects = vec![crate::game::effects::EffectData::default(); effects];
    Value::Engine(Engine::new(EVENT_TYPE, EngineData::Event(e)))
}

/// An effect cell of id `id` and effect type `kind`.
fn effect_cell(id: i32, kind: i32) -> Value {
    crate::game::effects::script_commands::effect_value(crate::game::effects::EffectData {
        id,
        kind,
        ..Default::default()
    })
}

/// When a script compares two engine structures with EQUAL or NEQUAL, the machine shall immediately answer by their
/// contents as their type compares them, a null structure equal to none: an event by its type, creator, target and data
/// (not the effects it carries; two data lists of different lengths passing as equal, a list had on one side only
/// not), a location by its area, orientation and position, an effect by its id, a player by itself.
/// [RunScriptChunk 0x00A301B0: the implementer's slot +0x1C at 0x00A30BE0, `CompareGameDefinedStructure` 0x00652CF0;
/// `CScriptEvent::Equals` 0x0069BBA0; `CDataArrays::Equals` 0x00A5A3A0; `CScriptLocation::Equals` 0x007ABCB0]
#[test]
fn engine_structures_compare_by_their_contents() {
    let here = Vec3::new(1.0, 2.0, 3.0);
    let null_location = Value::Engine(Engine::null(LOCATION_TYPE));
    let row = |case, a, b, equal| Structures { case, a, b, equal };
    let rows = vec![
        row(
            "two copies of one location",
            location_cell(7, here, Vec3::Y),
            location_cell(7, here, Vec3::Y),
            true,
        ),
        row(
            "another area",
            location_cell(7, here, Vec3::Y),
            location_cell(8, here, Vec3::Y),
            false,
        ),
        row(
            "another orientation",
            location_cell(7, here, Vec3::Y),
            location_cell(7, here, Vec3::X),
            false,
        ),
        row(
            "another position",
            location_cell(7, here, Vec3::Y),
            location_cell(7, Vec3::ZERO, Vec3::Y),
            false,
        ),
        row(
            "two null locations",
            null_location.clone(),
            null_location.clone(),
            false,
        ),
        row(
            "a null location and a location",
            null_location,
            location_cell(7, here, Vec3::Y),
            false,
        ),
        row(
            "two events alike",
            event_cell(5, 1, 2, &[3, 4], 0),
            event_cell(5, 1, 2, &[3, 4], 0),
            true,
        ),
        row(
            "events of another type",
            event_cell(5, 1, 2, &[3], 0),
            event_cell(6, 1, 2, &[3], 0),
            false,
        ),
        row(
            "events of another target",
            event_cell(5, 1, 2, &[3], 0),
            event_cell(5, 1, 9, &[3], 0),
            false,
        ),
        row(
            "an int apart",
            event_cell(5, 1, 2, &[3, 4], 0),
            event_cell(5, 1, 2, &[3, 9], 0),
            false,
        ),
        row(
            "int lists of different lengths",
            event_cell(5, 1, 2, &[3], 0),
            event_cell(5, 1, 2, &[3, 4], 0),
            true,
        ),
        row(
            "ints on one side only",
            event_cell(5, 1, 2, &[3], 0),
            event_cell(5, 1, 2, &[], 0),
            false,
        ),
        row(
            "apart only in their effects",
            event_cell(5, 1, 2, &[3], 0),
            event_cell(5, 1, 2, &[3], 2),
            true,
        ),
        row(
            "copies of one effect, another type",
            effect_cell(11, 1),
            effect_cell(11, 2),
            true,
        ),
        row("two effects", effect_cell(11, 1), effect_cell(12, 1), false),
        row(
            "one player",
            Value::Engine(Engine::player(9)),
            Value::Engine(Engine::player(9)),
            true,
        ),
        row(
            "two players",
            Value::Engine(Engine::player(9)),
            Value::Engine(Engine::player(10)),
            false,
        ),
    ];
    for row in rows {
        let kind = match &row.a {
            Value::Engine(e) => e.kind - 0x10,
            other => panic!("{other:?}"),
        };
        let ops = vec![
            Op::Const(row.a.clone()),
            Op::Const(row.b.clone()),
            Op::Equal(Pair::Engines(kind)),
            Op::Const(row.a),
            Op::Const(row.b),
            Op::NotEqual(Pair::Engines(kind)),
            Op::Retn,
        ];
        let ran = run(&mut world(), OBJECT_INVALID, ops);
        assert!(ran.ok(), "{}: {ran:?}", row.case);
        let equal = i32::from(row.equal);
        assert_eq!(ran.stack, [I(equal), I(1 - equal)], "{}", row.case);
    }
}
