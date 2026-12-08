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

/// A compiled script's instructions, in order.
#[derive(Debug)]
pub struct Script {
    pub name: String,
    pub(super) code: Vec<Instruction>,
    /// Pre-resolved target instruction index for jump/store-state instructions (`INVALID_TARGET` if invalid or unused).
    targets: Vec<u32>,
}

impl Script {
    pub fn new(name: impl Into<String>, code: Vec<Instruction>) -> Self {
        let sorted = code.windows(2).all(|w| w[0].offset < w[1].offset);
        let at_map = (!sorted).then(|| {
            code.iter()
                .enumerate()
                .map(|(i, c)| (c.offset, i))
                .collect::<HashMap<u32, usize>>()
        });
        let resolve = |from: u32, by: i32| -> u32 {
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
        let targets = code
            .iter()
            .map(|c| match &c.op {
                Op::Jmp(by) | Op::Jsr(by) | Op::Jz(by) | Op::Jnz(by) => resolve(c.offset, *by),
                Op::StoreState { resume, .. } => resolve(c.offset, i32::from(*resume)),
                _ => INVALID_TARGET,
            })
            .collect();
        Self {
            name: name.into(),
            code,
            targets,
        }
    }

    /// Resolves the precomputed jump target for instruction `at`, or formats the invalid-jump error.
    pub(super) fn target(&self, at: usize, from: u32, by: i32) -> Result<usize, String> {
        let idx = self.targets[at];
        if idx == INVALID_TARGET {
            let target = i64::from(from) + i64::from(by);
            Err(format!("a jump to {target}, no instruction there"))
        } else {
            Ok(idx as usize)
        }
    }

    /// A script laid out from its instructions alone, each after the last (for tests).
    pub fn assemble(name: impl Into<String>, ops: Vec<Op>) -> Self {
        let mut offset = 0;
        let code = ops
            .into_iter()
            .map(|op| {
                let here = offset;
                offset += op.encoded_size();
                Instruction { offset: here, op }
            })
            .collect();
        Self::new(name, code)
    }
}
