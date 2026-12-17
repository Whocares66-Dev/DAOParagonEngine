use std::collections::HashMap;
use std::sync::Arc;

use super::execution::BUDGET;
use super::{Error, Host, Machine, Op, Pair, SavedState, Script};
use crate::scripting::value::{Engine, INTS};
use crate::scripting::value::{Kind, Value};

#[derive(Default)]
struct TestHost {
    saved: Vec<SavedState>,
    waited: Vec<(f32, SavedState)>,
    wait_succeeds: bool,
    nested_scripts: HashMap<String, Arc<Script>>,
    out: Vec<i32>,
}

impl Host for TestHost {
    fn call(&mut self, machine: &mut Machine, command: u16, _args: u8) -> Result<(), String> {
        match command {
            1 => self.out.push(machine.pop_int()?),
            2 => {
                let s = machine.stack_pop_command()?;
                self.saved.push(s);
            }
            3 => {
                let Value::String(name) = machine.pop()? else {
                    return Err("expected script name".into());
                };
                let script = self
                    .nested_scripts
                    .get(name.as_ref())
                    .ok_or_else(|| format!("missing script {name}"))?
                    .clone();
                let mut sub = Machine::default();
                sub.run(&script, self).map_err(|e| e.to_string())?;
            }
            other => return Err(format!("unknown command {other}")),
        }
        Ok(())
    }

    fn wait_for(&mut self, seconds: f32, state: SavedState) -> bool {
        if self.wait_succeeds {
            self.waited.push((seconds, state));
        }
        self.wait_succeeds
    }
}

fn run_ops(ops: Vec<Op>) -> Result<Vec<Value>, Error> {
    let mut m = Machine::default();
    let mut host = TestHost::default();
    m.run(&Arc::new(Script::assemble("test", ops)), &mut host)?;
    Ok(m.stack().to_vec())
}

/// `DESTRUCT` (`RunScriptChunk` `0x00A3186E..0x00A3194B`) keeps `keep_size` bytes at `keep_offset`
/// within the top `size` bytes of the stack while preserving any cells underneath.
#[test]
fn destruct_extracts_struct_slices_matching_exe() {
    // 3-cell struct [10, 20, 30] above sentinel 99: extract middle field (offset 4, keep 4).
    let stack = run_ops(vec![
        Op::Const(Value::Int(99)),
        Op::Const(Value::Int(10)),
        Op::Const(Value::Int(20)),
        Op::Const(Value::Int(30)),
        Op::Destruct {
            size: 12,
            keep_offset: 4,
            keep_size: 4,
        },
        Op::Retn,
    ])
    .unwrap();
    assert_eq!(stack, [Value::Int(99), Value::Int(20)]);

    // 4-cell struct [1, 2, 3, 4]: extract 2-cell inner struct [2, 3] (offset 4, keep 8).
    let stack = run_ops(vec![
        Op::Const(Value::Int(1)),
        Op::Const(Value::Int(2)),
        Op::Const(Value::Int(3)),
        Op::Const(Value::Int(4)),
        Op::Destruct {
            size: 16,
            keep_offset: 4,
            keep_size: 8,
        },
        Op::Retn,
    ])
    .unwrap();
    assert_eq!(stack, [Value::Int(2), Value::Int(3)]);

    // Extract top slice where keep_offset + keep_size == size (`0x00A318DA` skips first truncate).
    let stack = run_ops(vec![
        Op::Const(Value::Int(1)),
        Op::Const(Value::Int(2)),
        Op::Const(Value::Int(3)),
        Op::Destruct {
            size: 12,
            keep_offset: 8,
            keep_size: 4,
        },
        Op::Retn,
    ])
    .unwrap();
    assert_eq!(stack, [Value::Int(3)]);

    // Extract bottom slice where keep_offset == 0 (`0x00A318FA` skips copy loop).
    let stack = run_ops(vec![
        Op::Const(Value::Int(1)),
        Op::Const(Value::Int(2)),
        Op::Const(Value::Int(3)),
        Op::Destruct {
            size: 12,
            keep_offset: 0,
            keep_size: 4,
        },
        Op::Retn,
    ])
    .unwrap();
    assert_eq!(stack, [Value::Int(1)]);

    // Keep entire struct and keep nothing (keep_size == 0).
    let stack = run_ops(vec![
        Op::Const(Value::Int(7)),
        Op::Const(Value::Int(8)),
        Op::Destruct {
            size: 8,
            keep_offset: 0,
            keep_size: 8,
        },
        Op::Const(Value::Int(11)),
        Op::Const(Value::Int(12)),
        Op::Destruct {
            size: 8,
            keep_offset: 4,
            keep_size: 0,
        },
        Op::Retn,
    ])
    .unwrap();
    assert_eq!(stack, [Value::Int(7), Value::Int(8)]);

    // Underflow or slice exceeding size fails cleanly.
    assert!(
        run_ops(vec![
            Op::Const(Value::Int(1)),
            Op::Destruct {
                size: 8,
                keep_offset: 0,
                keep_size: 4,
            },
            Op::Retn,
        ])
        .is_err()
    );
    assert!(
        run_ops(vec![
            Op::Const(Value::Int(1)),
            Op::Const(Value::Int(2)),
            Op::Destruct {
                size: 8,
                keep_offset: 4,
                keep_size: 8,
            },
            Op::Retn,
        ])
        .is_err()
    );
}

/// `CPTOPSP`/`CPTOPBP` (`0x00A307FD..0x00A308A0`) and `CPDOWNSP`/`CPDOWNBP` (`0x00A3057B..0x00A30638`)
/// with `SAVEBP` (`0x00A30F5A`) and `RESTOREBP` (`0x00A30F7C`): multi-cell structs, overlapping
/// downward copies, array reference aliasing (`ScriptArray_copy` `0x00A2D260`), zero-size no-ops,
/// and out-of-bounds guards.
#[test]
fn stack_and_bp_copies_handle_structs_overlaps_and_bounds() {
    // Multi-cell struct pushed via CPTOPSP and written back via CPDOWNSP, including overlapping shift.
    let stack = run_ops(vec![
        Op::Const(Value::Int(10)),
        Op::Const(Value::Int(20)),
        Op::Const(Value::Int(30)),
        Op::Const(Value::Int(40)),
        // Stack: [10, 20, 30, 40]. Copy top 8 bytes [30, 40] down to offset -12 (idx 1): [10, 30, 40, 40].
        Op::CpDownSp { offset: -12, size: 8 },
        // Push copy of bottom 8 bytes [10, 30] via CPTOPSP -16.
        Op::CpTopSp { offset: -16, size: 8 },
        // Zero-size copies are no-ops (`0x00A305ED`, `0x00A30872`).
        Op::CpDownSp { offset: -4, size: 0 },
        Op::CpTopSp { offset: -4, size: 0 },
        Op::Retn,
    ])
    .unwrap();
    assert_eq!(
        stack,
        [
            Value::Int(10),
            Value::Int(30),
            Value::Int(40),
            Value::Int(40),
            Value::Int(10),
            Value::Int(30),
        ]
    );

    // Nested SAVEBP / RESTOREBP, multi-cell CPTOPBP and CPDOWNBP, and positive offset from BP.
    let stack = run_ops(vec![
        Op::Const(Value::Int(1)),
        Op::Const(Value::Int(2)),
        Op::SaveBp, // stack: [1, 2, old_bp=0], bp = 2
        Op::Const(Value::Int(3)),
        Op::SaveBp, // stack: [1, 2, 0, 3, old_bp=2], bp = 4
        // Read global pair at bp - 12 (idx 1..3 => [2, 0] is idx 1..3; let's read [1, 2] at -16).
        Op::CpTopBp { offset: -16, size: 8 },
        // Write [100, 200] over globals at bp - 16.
        Op::Const(Value::Int(100)),
        Op::Const(Value::Int(200)),
        Op::CpDownBp { offset: -16, size: 8 },
        Op::MovSp(-8),
        // Positive offset +0 from inner bp reads saved old_bp (=2).
        Op::CpTopBp { offset: 0, size: 4 },
        // Drop inner copies and restore outer bp.
        Op::MovSp(-12),
        Op::RestoreBp,
        // Read updated globals [100, 200] via outer bp (-8).
        Op::CpTopBp { offset: -8, size: 8 },
        // Clean up saved old_bp=0 and original globals? Leave them to inspect all values.
        Op::Retn,
    ])
    .unwrap();
    assert_eq!(
        stack,
        [
            Value::Int(100),
            Value::Int(200),
            Value::Int(0),
            Value::Int(3),
            Value::Int(100),
            Value::Int(200),
        ]
    );

    // Array cell copied via CPTOPBP shares backing vector with the global array cell.
    let stack = run_ops(vec![
        Op::RsAdd(Kind::Array(INTS)),
        Op::SaveBp,
        Op::CpTopBp { offset: -4, size: 4 },
        Op::Const(Value::Int(77)),
        Op::Const(Value::Int(1)),
        Op::CpSpToAl { offset: -12, size: 4 },
        Op::MovSp(-8),
        Op::Const(Value::Int(1)),
        Op::CpAlToPBp { offset: -4, size: 4 },
        Op::Retn,
    ])
    .unwrap();
    assert_eq!(stack.last(), Some(&Value::Int(77)));

    // Out-of-bounds CPDOWNSP/CPDOWNBP/CPTOPSP/CPTOPBP fail cleanly instead of panicking.
    assert!(
        run_ops(vec![
            Op::Const(Value::Int(1)),
            Op::Const(Value::Int(2)),
            Op::CpDownSp { offset: -4, size: 8 },
            Op::Retn,
        ])
        .is_err()
    );
    assert!(
        run_ops(vec![
            Op::Const(Value::Int(1)),
            Op::CpTopSp { offset: -4, size: 8 },
            Op::Retn,
        ])
        .is_err()
    );
    assert!(
        run_ops(vec![
            Op::Const(Value::Int(1)),
            Op::CpTopBp { offset: -4, size: 4 },
            Op::Retn,
        ])
        .is_err()
    );
}

/// `EQUAL`/`NEQUAL` (`0x00A30A85..0x00A30C65`) compare structs cell-by-cell top-down (`0x00A30B18`),
/// halting at the first unequal field so an unreachable array cell does not trigger `-648` (`0x00A30BAA`),
/// compare strings/resources ASCII case-insensitively (`0x004C0A50` at `0x00A30BFE`), and treat `NaN` as unequal (`0x00A30B63`).
#[test]
fn struct_equality_and_inequality_match_exe_cell_order() {
    // Equal 3-cell structs with int, ASCII-case-differing string, and float (-0.0 == +0.0).
    let stack = run_ops(vec![
        Op::Const(Value::Int(5)),
        Op::Const(Value::String(Arc::from("Sword"))),
        Op::Const(Value::Float(-0.0)),
        Op::Const(Value::Int(5)),
        Op::Const(Value::String(Arc::from("sword"))),
        Op::Const(Value::Float(0.0)),
        Op::Equal(Pair::Structs(12)),
        Op::Retn,
    ])
    .unwrap();
    assert_eq!(stack, [Value::Int(1)]);

    // NaN field makes EQUAL return 0 and NEQUAL return 1 (`fucompp; test ah, 0x44; jp` at `0x00A30B63`).
    let stack = run_ops(vec![
        Op::Const(Value::Int(1)),
        Op::Const(Value::Float(f32::NAN)),
        Op::Const(Value::Int(1)),
        Op::Const(Value::Float(f32::NAN)),
        Op::Equal(Pair::Structs(8)),
        Op::Const(Value::Int(1)),
        Op::Const(Value::Float(f32::NAN)),
        Op::Const(Value::Int(1)),
        Op::Const(Value::Float(f32::NAN)),
        Op::NotEqual(Pair::Structs(8)),
        Op::Retn,
    ])
    .unwrap();
    assert_eq!(stack, [Value::Int(0), Value::Int(1)]);

    // Top field differs before bottom array field is inspected: no -648 error (`cmp bl, 1; jne` at `0x00A30B18`).
    let stack = run_ops(vec![
        Op::RsAdd(Kind::Array(INTS)),
        Op::Const(Value::Int(1)),
        Op::RsAdd(Kind::Array(INTS)),
        Op::Const(Value::Int(2)),
        Op::Equal(Pair::Structs(8)),
        Op::Retn,
    ])
    .unwrap();
    assert_eq!(stack, [Value::Int(0)]);

    // When top field matches and an array field is reached, fails with -648 (`UnknownTypeOnRunTimeStack`).
    let err = run_ops(vec![
        Op::RsAdd(Kind::Array(INTS)),
        Op::Const(Value::Int(1)),
        Op::RsAdd(Kind::Array(INTS)),
        Op::Const(Value::Int(1)),
        Op::Equal(Pair::Structs(8)),
        Op::Retn,
    ])
    .unwrap_err();
    assert!(err.what.contains("-648"), "{err}");

    // Zero-byte struct comparison pushes 1 for EQUAL and 0 for NEQUAL (`0x00A30AF7..0x00A30C52`).
    let stack = run_ops(vec![
        Op::Equal(Pair::Structs(0)),
        Op::NotEqual(Pair::Structs(0)),
        Op::Retn,
    ])
    .unwrap();
    assert_eq!(stack, [Value::Int(1), Value::Int(0)]);

    // Engine null structures compare unequal even to themselves (`CompareGameDefinedStructure` `0x00652CF0`).
    let stack = run_ops(vec![
        Op::Const(Value::Engine(Engine::null(0x10))),
        Op::Const(Value::Engine(Engine::null(0x10))),
        Op::Equal(Pair::Structs(4)),
        Op::Retn,
    ])
    .unwrap();
    assert_eq!(stack, [Value::Int(0)]);
}

/// Integer `DIV` (`0x00A3139E..0x00A313BC`) and `MOD` (`0x00A3167C..0x00A316D7`) fail with `-644` (`0x00A31BD8`)
/// on divisor 0, and `ADD`/`SUB`/`MUL`/`DIV` enforce `FloatFloat`/`IntFloat`/`FloatInt` stack types (`0x00A30DE5`, `0x00A3157C`).
#[test]
fn int_div_and_mod_by_zero_and_mixed_float_typing() {
    for (ops, expected) in [
        (
            vec![
                Op::Const(Value::Int(-17)),
                Op::Const(Value::Int(5)),
                Op::Div(Pair::IntInt),
                Op::Retn,
            ],
            -3,
        ),
        (
            vec![Op::Const(Value::Int(-17)), Op::Const(Value::Int(5)), Op::Mod, Op::Retn],
            -2,
        ),
        (
            vec![Op::Const(Value::Int(17)), Op::Const(Value::Int(-5)), Op::Mod, Op::Retn],
            2,
        ),
    ] {
        assert_eq!(run_ops(ops).unwrap(), [Value::Int(expected)]);
    }

    for zero_op in [Op::Div(Pair::IntInt), Op::Mod] {
        let err = run_ops(vec![
            Op::Const(Value::Int(9)),
            Op::Const(Value::Int(0)),
            zero_op,
            Op::Retn,
        ])
        .unwrap_err();
        assert!(err.what.contains("-644"), "{err}");
    }

    // Mixed int/float arithmetic must match the opcode's subtype operand order.
    let stack = run_ops(vec![
        Op::Const(Value::Int(3)),
        Op::Const(Value::Float(1.5)),
        Op::Add(Pair::IntFloat),
        Op::Const(Value::Int(2)),
        Op::Div(Pair::FloatInt),
        Op::Retn,
    ])
    .unwrap();
    assert_eq!(stack, [Value::Float(2.25)]);

    assert!(
        run_ops(vec![
            Op::Const(Value::Float(3.0)),
            Op::Const(Value::Int(2)),
            Op::Add(Pair::IntFloat),
            Op::Retn,
        ])
        .is_err()
    );
    assert!(
        run_ops(vec![
            Op::Const(Value::Int(3)),
            Op::Const(Value::Int(2)),
            Op::Mul(Pair::FloatFloat),
            Op::Retn,
        ])
        .is_err()
    );
}

/// Float comparisons (`0x00A31164..0x00A3121C`) use x87 `FCOMPP` (`0x00A311A6`, `0x00A311BF`, `0x00A311E6`,
/// `0x00A31203`), pushing 0 for all four orderings on NaN and equating `-0.0` with `+0.0`.
/// Float and vector division (`0x00A3164E`, `0x00A31541`) fail with `-644` on `+0.0` and `-0.0` (`FUCOM`),
/// while `NaN` passes the zero test (`JNP 0x00A31BD6` at `0x00A31657`) and produces `NaN`.
#[test]
fn float_nan_comparisons_and_div_zero_match_x87_flags() {
    let stack = run_ops(vec![
        Op::Const(Value::Float(-0.0)),
        Op::Const(Value::Float(0.0)),
        Op::Geq(Pair::FloatFloat),
        Op::Const(Value::Float(-0.0)),
        Op::Const(Value::Float(0.0)),
        Op::Leq(Pair::FloatFloat),
        Op::Const(Value::Float(-0.0)),
        Op::Const(Value::Float(0.0)),
        Op::Gt(Pair::FloatFloat),
        Op::Const(Value::Float(-0.0)),
        Op::Const(Value::Float(0.0)),
        Op::Lt(Pair::FloatFloat),
        Op::Const(Value::Float(f32::NAN)),
        Op::Const(Value::Float(1.0)),
        Op::Geq(Pair::FloatFloat),
        Op::Const(Value::Float(1.0)),
        Op::Const(Value::Float(f32::NAN)),
        Op::Leq(Pair::FloatFloat),
        Op::Const(Value::Float(f32::NAN)),
        Op::Const(Value::Float(f32::NAN)),
        Op::Gt(Pair::FloatFloat),
        Op::Const(Value::Float(f32::NAN)),
        Op::Const(Value::Float(f32::NAN)),
        Op::Lt(Pair::FloatFloat),
        Op::Retn,
    ])
    .unwrap();
    assert_eq!(
        stack,
        [
            Value::Int(1),
            Value::Int(1),
            Value::Int(0),
            Value::Int(0),
            Value::Int(0),
            Value::Int(0),
            Value::Int(0),
            Value::Int(0),
        ]
    );

    for zero in [0.0_f32, -0.0_f32] {
        let err = run_ops(vec![
            Op::Const(Value::Float(1.0)),
            Op::Const(Value::Float(zero)),
            Op::Div(Pair::FloatFloat),
            Op::Retn,
        ])
        .unwrap_err();
        assert!(err.what.contains("-644"), "{err}");

        let err = run_ops(vec![
            Op::Const(Value::Float(1.0)),
            Op::Const(Value::Float(2.0)),
            Op::Const(Value::Float(3.0)),
            Op::Const(Value::Float(zero)),
            Op::Div(Pair::VectorFloat),
            Op::Retn,
        ])
        .unwrap_err();
        assert!(err.what.contains("-644"), "{err}");
    }

    let stack = run_ops(vec![
        Op::Const(Value::Float(1.0)),
        Op::Const(Value::Float(f32::NAN)),
        Op::Div(Pair::FloatFloat),
        Op::Const(Value::Float(f32::NAN)),
        Op::Const(Value::Float(1.0)),
        Op::Const(Value::Float(2.0)),
        Op::Const(Value::Float(3.0)),
        Op::Div(Pair::FloatVector),
        Op::Retn,
    ])
    .unwrap();
    assert!(stack[0].float().unwrap().is_nan());
    assert!(stack[1].float().unwrap().is_nan());
    assert!(stack[2].float().unwrap().is_nan());
    assert!(stack[3].float().unwrap().is_nan());
}

/// Shift, bitwise, logical, and unary integer/float operations match `RunScriptChunk`:
/// `SHLEFT` (`0x00A31266`), `SHRIGHT` (`0x00A312BB..0x00A312D1`), `USHRIGHT` (`0x00A3131C` signed `SAR`),
/// `INCOR` (`0x00A30FE6`), `EXCOR` (`0x00A3103B`), `BOOLAND` (`0x00A31090`), `COMP` (`0x00A31774`),
/// `NOT` (`0x00A317A8..0x00A317B1`), `LOGAND` (`0x00A30E80`), `LOGOR` (`0x00A30EF3`), and `NEG` (`0x00A316FF`, `0x00A31739`).
#[test]
fn shift_and_bitwise_and_logical_ops_match_exe() {
    let stack = run_ops(vec![
        // SHLEFT masks count to 5 bits (`shl eax, cl`).
        Op::Const(Value::Int(1)),
        Op::Const(Value::Int(33)),
        Op::ShLeft,
        // SHRIGHT of negative rounds toward zero (`neg; sar; neg`), USHRIGHT keeps sign (`sar`).
        Op::Const(Value::Int(-9)),
        Op::Const(Value::Int(2)),
        Op::ShRight,
        Op::Const(Value::Int(-9)),
        Op::Const(Value::Int(2)),
        Op::UShRight,
        // Bitwise OR, XOR, AND, COMP (~x).
        Op::Const(Value::Int(0b1100)),
        Op::Const(Value::Int(0b1010)),
        Op::IncOr,
        Op::Const(Value::Int(0b1100)),
        Op::Const(Value::Int(0b1010)),
        Op::ExcOr,
        Op::Const(Value::Int(0b1100)),
        Op::Const(Value::Int(0b1010)),
        Op::BoolAnd,
        Op::Const(Value::Int(0)),
        Op::Comp,
        // Logical AND, OR, NOT normalize non-zero ints to 0/1.
        Op::Const(Value::Int(-5)),
        Op::Const(Value::Int(7)),
        Op::LogAnd,
        Op::Const(Value::Int(0)),
        Op::Const(Value::Int(-3)),
        Op::LogOr,
        Op::Const(Value::Int(42)),
        Op::Not,
        Op::Const(Value::Int(0)),
        Op::Not,
        // Unary NEG of int (wrapping i32::MIN) and float (-0.0).
        Op::Const(Value::Int(i32::MIN)),
        Op::Neg(Kind::Int),
        Op::Const(Value::Float(2.5)),
        Op::Neg(Kind::Float),
        Op::Retn,
    ])
    .unwrap();
    assert_eq!(
        stack,
        [
            Value::Int(2),
            Value::Int(-2),
            Value::Int(-3),
            Value::Int(0b1110),
            Value::Int(0b0110),
            Value::Int(0b1000),
            Value::Int(-1),
            Value::Int(1),
            Value::Int(1),
            Value::Int(0),
            Value::Int(1),
            Value::Int(i32::MIN),
            Value::Float(-2.5),
        ]
    );
}

/// `STORE_STATE` (`0x00A317E2`), `SaveStack` (`0x00A2FB90..0x00A2FCFD`), `StackPopCommand` (`0x00A2FD10`),
/// `RunScriptSituation` (`0x00A320B0`), and `WAITFOR` (`0x00A31AF4`):
/// - `bp == 0 && sp == 0` saves all globals and all locals (`0x00A2FBC5`);
/// - nonzero `bp` and `sp` slice exact global and local cell counts;
/// - stack cells are copied at `stack_pop_command` time, not `STORE_STATE` time;
/// - `WAITFOR` sets `delayed`, truncating the stack to entry height on return (`0x00A31E25`).
#[test]
fn store_state_action_closures_globals_locals_and_wait_for() {
    // Case 1: nonzero bp/sp slices globals and locals, and sees edits made after STORE_STATE before pop.
    let mut m = Machine::default();
    let mut host = TestHost::default();
    let closure = [
        Op::CpTopBp { offset: -8, size: 4 },
        Op::Action { command: 1, args: 1 },
        Op::CpTopBp { offset: -4, size: 4 },
        Op::Action { command: 1, args: 1 },
        Op::Action { command: 1, args: 1 }, // consumes saved local
        Op::Retn,
    ];
    let closure_bytes: i32 = closure.iter().map(Op::encoded_size).sum::<u32>() as i32;
    let mut ops = vec![
        Op::Const(Value::Int(10)), // global 0 (bp - 8)
        Op::Const(Value::Int(20)), // global 1 (bp - 4)
        Op::SaveBp,
        Op::Const(Value::Int(100)), // local 0 (not saved when sp=4)
        Op::Const(Value::Int(200)), // local 1 (saved when sp=4)
        Op::StoreState {
            resume: 0x10,
            bp: 8,
            sp: 4,
        },
        Op::Jmp(6 + closure_bytes),
    ];
    ops.extend(closure);
    // Mutate global 1 after STORE_STATE; StackPopCommand must capture 21.
    ops.extend([Op::IncIBp(-4), Op::Action { command: 2, args: 0 }, Op::Retn]);
    m.run(&Arc::new(Script::assemble("closure", ops)), &mut host).unwrap();
    assert_eq!(host.out, []);
    let saved = host.saved.pop().unwrap();
    m.resume(saved, &mut host).unwrap();
    assert_eq!(host.out, [10, 21, 200]);

    // Case 2: bp=0, sp=0 saves entire globals + locals (`0x00A2FBC5`), and WAITFOR clears stack on delay.
    host.wait_succeeds = true;
    host.out.clear();
    let wait_body = [
        Op::CpTopBp { offset: -4, size: 4 },
        Op::Action { command: 1, args: 1 },
        Op::Action { command: 1, args: 1 },
        Op::Retn,
    ];
    let wait_bytes: i32 = wait_body.iter().map(Op::encoded_size).sum::<u32>() as i32;
    let mut ops_wait = vec![
        Op::Const(Value::Int(55)), // global
        Op::SaveBp,
        Op::Const(Value::Int(66)), // local
        Op::StoreState {
            resume: 0x10,
            bp: 0,
            sp: 0,
        },
        Op::Jmp(6 + wait_bytes),
    ];
    ops_wait.extend(wait_body);
    ops_wait.extend([Op::Const(Value::Float(1.25)), Op::WaitFor, Op::Retn]);
    m.run(&Arc::new(Script::assemble("waiter", ops_wait)), &mut host)
        .unwrap();
    assert!(m.stack().is_empty(), "delayed run leaves empty stack (0x00A31E25)");
    let (secs, wait_state) = host.waited.pop().unwrap();
    assert_eq!(secs, 1.25);
    m.resume(wait_state, &mut host).unwrap();
    assert_eq!(host.out, [55, 66]);
}

/// Instruction limit `0x20000` (`0x00A3029B..0x00A302A6`, error `-632` at `0x00A31B95`):
/// `0x1FFFF` instructions succeed, `0x20000` fail at the `0x20000`th instruction,
/// nested runs share the outermost budget (`0x00A31EDB`), and a subsequent top-level run resets it.
#[test]
fn instruction_limit_exhaustion_and_nested_budget_sharing() {
    let mut ops_ok = vec![Op::Nop; (BUDGET as usize) - 2];
    ops_ok.push(Op::Retn);
    assert!(run_ops(ops_ok).is_ok());

    let mut ops_fail = vec![Op::Nop; (BUDGET as usize) - 1];
    ops_fail.push(Op::Retn);
    let err = run_ops(ops_fail).unwrap_err();
    assert!(err.what.contains("-632"), "{err}");

    // Nested run consumes 0x10000 instructions, leaving fewer than 0x10000 for the caller.
    let mut inner_ops = vec![Op::Nop; 0x10000 - 1];
    inner_ops.push(Op::Retn);
    let mut host = TestHost::default();
    host.nested_scripts
        .insert("inner".into(), Arc::new(Script::assemble("inner", inner_ops)));

    let mut outer_ops = vec![
        Op::Const(Value::String(Arc::from("inner"))),
        Op::Action { command: 3, args: 1 },
    ];
    outer_ops.extend(vec![Op::Nop; 0x10000]);
    outer_ops.push(Op::Retn);

    let mut m = Machine::default();
    let err = m
        .run(&Arc::new(Script::assemble("outer", outer_ops)), &mut host)
        .unwrap_err();
    assert!(err.what.contains("-632"), "{err}");

    // Fresh outermost run starts with a clean instruction budget.
    assert!(run_ops(vec![Op::Const(Value::Int(7)), Op::Retn]).is_ok());
}

/// Malformed array opcodes whose pre-pop offset points at the popped index slot must return a VM error rather
/// than panicking on an out-of-bounds stack index.
#[test]
fn array_opcodes_return_error_on_malformed_top_slot_offset() {
    for op in [
        Op::CpSpToAl { offset: -4, size: 4 },
        Op::CpAlToPSp { offset: -4, size: 4 },
        Op::CpBpToAl { offset: 4, size: 4 },
        Op::CpAlToPBp { offset: 4, size: 4 },
    ] {
        let err = run_ops(vec![Op::Const(Value::Int(0)), Op::Const(Value::Int(0)), op, Op::Retn]).unwrap_err();
        assert!(err.what.contains("array slot past the stack"), "{err}");
    }
}

/// `WAITFOR` (`RunScriptChunk` 0x00A301B0, the case at 0x00A31A07): the float and the command's frame popped, then the
/// implementer's WaitFor asked; where it refuses (the game machine's slot 11, 0x00A21F90, answers 0) the frame is
/// deleted and the run goes on with the next instruction, nothing delayed.
#[test]
fn a_refused_wait_drops_its_frame_and_the_run_goes_on() {
    let mut m = Machine::default();
    let mut host = TestHost::default();
    let body = [Op::Action { command: 1, args: 1 }, Op::Retn];
    let body_bytes: i32 = body.iter().map(Op::encoded_size).sum::<u32>() as i32;
    let mut ops = vec![
        Op::StoreState {
            resume: 0x10,
            bp: 0,
            sp: 0,
        },
        Op::Jmp(6 + body_bytes),
    ];
    ops.extend(body);
    ops.extend([
        Op::Const(Value::Float(1.0)),
        Op::WaitFor,
        Op::Const(Value::Int(9)),
        Op::Action { command: 1, args: 1 },
        Op::Retn,
    ]);
    m.run(&Arc::new(Script::assemble("refused", ops)), &mut host).unwrap();
    assert_eq!(host.out, [9]);
    assert!(host.waited.is_empty());
}

/// SUB, MUL and DIV (`RunScriptChunk`, the case at 0x00A31488): of two vectors only SUB pushes an answer, MUL and DIV
/// pop both and push nothing; of a vector and a float (either order) only MUL and DIV push one, SUB pops both and
/// pushes nothing. The run goes on in each case.
#[test]
fn vector_operations_without_an_answer_pop_their_operands_and_go_on() {
    let v = |x: f32| {
        [
            Op::Const(Value::Float(x)),
            Op::Const(Value::Float(x)),
            Op::Const(Value::Float(x)),
        ]
    };
    let cases = [
        (Op::Mul(Pair::VectorVector), true, true),
        (Op::Div(Pair::VectorVector), true, true),
        (Op::Sub(Pair::VectorFloat), true, false),
        (Op::Sub(Pair::FloatVector), false, true),
    ];
    for (op, vector_first, vector_second) in cases {
        let mut ops = vec![Op::Const(Value::Int(7))];
        for vector in [vector_first, vector_second] {
            if vector {
                ops.extend(v(2.0));
            } else {
                ops.push(Op::Const(Value::Float(2.0)));
            }
        }
        ops.extend([op.clone(), Op::Retn]);
        assert_eq!(
            run_ops(ops).map_err(|e| e.to_string()),
            Ok(vec![Value::Int(7)]),
            "{op:?}"
        );
    }
}
