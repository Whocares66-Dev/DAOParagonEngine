//! Decoded bytecode and precomputed branch targets.

use std::collections::HashMap;

use crate::scripting::value::{Kind, Value};

/// The types of a binary instruction's operands, by its type byte (NWN's): 0x20 int and int,
/// 0x21 floats, 0x22 objects, 0x23 strings, 0x24 two structs of a size, 0x25 int and float,
/// 0x26 float and int, 0x30 and up two engine structures, 0x3A vectors, 0x3B vector and float,
/// 0x3C float and vector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pair {
    IntInt,
    FloatFloat,
    ObjectObject,
    StringString,
    /// Two structs of this many bytes each.
    Structs(u16),
    IntFloat,
    FloatInt,
    /// Two engine structures of a type byte (0x30 and up, less 0x20 for the type).
    Engines(u8),
    VectorVector,
    VectorFloat,
    FloatVector,
}

/// An instruction, decoded. Stack offsets and sizes are in bytes, as the file has them (a cell is
/// four); a jump's is from the jump's own offset.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// Copies `size` bytes from the top over the cells `offset` below the top.
    CpDownSp {
        offset: i32,
        size: u16,
    },
    /// Reserves a cell of a type's default value.
    RsAdd(Kind),
    /// Pushes a copy of `size` bytes from `offset` below the top.
    CpTopSp {
        offset: i32,
        size: u16,
    },
    Const(Value),
    /// The script's OBJECT_SELF constant: the run's own object (-1 with none).
    SelfObject,
    /// Calls the engine's command `command` with `args` arguments on the stack.
    Action {
        command: u16,
        args: u8,
    },
    LogAnd,
    LogOr,
    IncOr,
    ExcOr,
    BoolAnd,
    Equal(Pair),
    NotEqual(Pair),
    Geq(Pair),
    Gt(Pair),
    Lt(Pair),
    Leq(Pair),
    ShLeft,
    ShRight,
    UShRight,
    Add(Pair),
    Sub(Pair),
    Mul(Pair),
    Div(Pair),
    Mod,
    Neg(Kind),
    Comp,
    MovSp(i32),
    Jmp(i32),
    Jsr(i32),
    Jz(i32),
    Jnz(i32),
    Retn,
    /// Removes `size` bytes from the top but for `keep_size` of them at `keep_offset` into them.
    Destruct {
        size: u16,
        keep_offset: u16,
        keep_size: u16,
    },
    Not,
    DecISp(i32),
    IncISp(i32),
    CpDownBp {
        offset: i32,
        size: u16,
    },
    CpTopBp {
        offset: i32,
        size: u16,
    },
    DecIBp(i32),
    IncIBp(i32),
    /// Pushes the base pointer and sets it to the top: the globals' frame.
    SaveBp,
    RestoreBp,
    /// Saves the frame a delayed action will run in: `bp` bytes of the globals below the base
    /// pointer, `sp` bytes of the top, and the code `resume` bytes on (its type byte in NWN,
    /// 0x10: past this instruction and the jump over the action's code).
    StoreState {
        resume: u8,
        bp: i32,
        sp: i32,
    },
    Nop,
    /// Dragon Age's: waits `seconds` (popped) and then runs the state the `STORE_STATE` before it
    /// saved, through the host (the client's implementer schedules it).
    WaitFor,
    /// Dragon Age's: pops an int index and stores the value of `size` bytes on the top in that
    /// element of the array `offset` bytes from the top (CPSPTOAL) or the base (CPBPTOAL).
    CpSpToAl {
        offset: i32,
        size: u16,
    },
    CpBpToAl {
        offset: i32,
        size: u16,
    },
    /// Dragon Age's: pops an int index and pushes that element of the array `offset` bytes from
    /// the top (CPALTOPSP) or the base (CPALTOPBP).
    CpAlToPSp {
        offset: i32,
        size: u16,
    },
    CpAlToPBp {
        offset: i32,
        size: u16,
    },
    /// Dragon Age's: ends the run with success.
    AbortScript,
}

impl Op {
    /// Its length in a file, NWN's layout (an opcode and a type byte, then its operands): for
    /// laying out a script by hand.
    pub fn encoded_size(&self) -> u32 {
        match self {
            Self::CpDownSp { .. } | Self::CpTopSp { .. } | Self::CpDownBp { .. } | Self::CpTopBp { .. } => 8,
            Self::Const(Value::String(s)) => 4 + s.len() as u32,
            Self::Const(_) => 6,
            Self::Action { .. } => 5,
            Self::Equal(Pair::Structs(_)) | Self::NotEqual(Pair::Structs(_)) => 4,
            Self::MovSp(_)
            | Self::Jmp(_)
            | Self::Jsr(_)
            | Self::Jz(_)
            | Self::Jnz(_)
            | Self::DecISp(_)
            | Self::IncISp(_)
            | Self::DecIBp(_)
            | Self::IncIBp(_) => 6,
            Self::Destruct { .. } => 8,
            Self::StoreState { .. } => 10,
            Self::CpSpToAl { .. } | Self::CpBpToAl { .. } | Self::CpAlToPSp { .. } | Self::CpAlToPBp { .. } => 8,
            _ => 2,
        }
    }
}

/// An instruction and where it is, in bytes from the code's start.
#[derive(Clone, Debug, PartialEq)]
pub struct Instruction {
    pub offset: u32,
    pub op: Op,
}

const INVALID_TARGET: u32 = u32::MAX;

#[derive(Debug)]
pub(super) struct DecodedInstruction {
    pub(super) offset: u32,
    pub(super) op: Op,
    /// Instruction index for a branch or STORE_STATE, resolved before execution.
    target: u32,
}

impl DecodedInstruction {
    fn new(offset: u32, op: Op) -> Self {
        Self {
            offset,
            op,
            target: INVALID_TARGET,
        }
    }

    fn displacement(&self) -> Option<i32> {
        match self.op {
            Op::Jmp(by) | Op::Jsr(by) | Op::Jz(by) | Op::Jnz(by) => Some(by),
            Op::StoreState { resume, .. } => Some(i32::from(resume)),
            _ => None,
        }
    }

    /// Invalid targets fail only if the instruction actually takes the branch.
    pub(super) fn target(&self, by: i32) -> Result<usize, String> {
        if self.target == INVALID_TARGET {
            let target = i64::from(self.offset) + i64::from(by);
            Err(format!("a jump to {target}, no instruction there"))
        } else {
            Ok(self.target as usize)
        }
    }
}

/// A compiled script's instructions, in order.
#[derive(Debug)]
pub struct Script {
    pub name: String,
    pub(super) code: Vec<DecodedInstruction>,
}

impl Script {
    pub fn new(name: impl Into<String>, code: Vec<Instruction>) -> Self {
        let code = code
            .into_iter()
            .map(|Instruction { offset, op }| DecodedInstruction::new(offset, op))
            .collect();
        Self::from_code(name.into(), code)
    }

    fn from_code(name: String, mut code: Vec<DecodedInstruction>) -> Self {
        let sorted = code.windows(2).all(|w| w[0].offset < w[1].offset);
        let at_map = (!sorted).then(|| {
            code.iter()
                .enumerate()
                .map(|(i, c)| (c.offset, i))
                .collect::<HashMap<u32, usize>>()
        });
        let resolve = |code: &[DecodedInstruction], from: u32, by: i32| -> u32 {
            let Ok(target) = u32::try_from(i64::from(from) + i64::from(by)) else {
                return INVALID_TARGET;
            };
            let idx = if let Some(map) = &at_map {
                map.get(&target).copied()
            } else {
                code.binary_search_by_key(&target, |c| c.offset).ok()
            };
            idx.and_then(|i| u32::try_from(i).ok())
                .filter(|&i| i != INVALID_TARGET)
                .unwrap_or(INVALID_TARGET)
        };
        for at in 0..code.len() {
            let instruction = &code[at];
            if let Some(by) = instruction.displacement() {
                code[at].target = resolve(&code, instruction.offset, by);
            }
        }
        Self { name, code }
    }

    /// A script laid out from its instructions alone, each after the last (for tests).
    pub fn assemble(name: impl Into<String>, ops: Vec<Op>) -> Self {
        let mut offset = 0;
        let code = ops
            .into_iter()
            .map(|op| {
                let here = offset;
                offset += op.encoded_size();
                DecodedInstruction::new(here, op)
            })
            .collect();
        Self::from_code(name.into(), code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::machine::{Host, Machine};
    use std::sync::Arc;

    struct NoCommands;

    impl Host for NoCommands {
        fn call(&mut self, _: &mut Machine, _: u16, _: u8) -> Result<(), String> {
            panic!("this script has no commands");
        }
    }

    #[test]
    fn duplicate_offsets_resolve_to_last_instruction() {
        let script = Script::new(
            "duplicate",
            vec![
                Instruction {
                    offset: 10,
                    op: Op::Jmp(-8),
                },
                Instruction {
                    offset: 2,
                    op: Op::AbortScript,
                },
                Instruction {
                    offset: 2,
                    op: Op::Const(Value::Int(42)),
                },
                Instruction {
                    offset: 8,
                    op: Op::Retn,
                },
            ],
        );
        let mut machine = Machine::default();
        machine.run(&Arc::new(script), &mut NoCommands).unwrap();
        assert_eq!(machine.return_integer(), Some(42));
    }

    #[test]
    fn invalid_branch_errors_only_when_taken() {
        for condition in [0, 1] {
            let script = Script::assemble("branch", vec![Op::Const(Value::Int(condition)), Op::Jz(-8), Op::Retn]);
            let result = Machine::default().run(&Arc::new(script), &mut NoCommands);
            if condition == 0 {
                let error = result.unwrap_err();
                assert_eq!(error.offset, 6);
                assert_eq!(error.what, "a jump to -2, no instruction there");
            } else {
                result.unwrap();
            }
        }
    }
}
