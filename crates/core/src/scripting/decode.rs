//! A decoded instruction (core's `ncs::Instruction`, through the shim) as the machine's [`Op`]:
//! its opcode and type byte choose the operation and its operands' types, as DAOLib's
//! dev/NCS.md lays them out.

use std::sync::Arc;

use crate::scripting::machine::{Op, Pair};
use crate::scripting::value::{Kind, Value};

/// An instruction's fields as core decodes them: its opcode, type byte and operands (a stack
/// offset, a jump's distance, CONST's int or object, ACTION's command; a size or argument count;
/// DESTRUCT's kept size; CONST's float; CONST's string or resource).
#[derive(Clone, Debug, Default)]
pub struct Fields<'a> {
    pub opcode: u8,
    pub kind: u8,
    pub value: i32,
    pub second: i32,
    pub third: i32,
    pub real: f32,
    pub text: &'a str,
}

/// The operands' types of a binary instruction by its type byte.
fn pair(kind: u8, value: i32) -> Result<Pair, String> {
    Ok(match kind {
        0x20 => Pair::IntInt,
        0x21 => Pair::FloatFloat,
        0x22 => Pair::ObjectObject,
        0x23 => Pair::StringString,
        0x24 => Pair::Structs(u16::try_from(value).map_err(|_| format!("a struct of {value} bytes"))?),
        0x25 => Pair::IntFloat,
        0x26 => Pair::FloatInt,
        0x30..=0x39 => Pair::Engines(kind - 0x30),
        0x3A => Pair::VectorVector,
        0x3B => Pair::VectorFloat,
        0x3C => Pair::FloatVector,
        _ => return Err(format!("operands of type 0x{kind:02x}")),
    })
}

fn size(second: i32) -> Result<u16, String> {
    u16::try_from(second).map_err(|_| format!("a size of {second} bytes"))
}

/// The machine's operation for a decoded instruction; an error for one it does not take.
pub fn op_of(f: &Fields<'_>) -> Result<Op, String> {
    let copy = |make: fn(i32, u16) -> Op| size(f.second).map(|s| make(f.value, s));
    Ok(match f.opcode {
        0x01 => copy(|offset, size| Op::CpDownSp { offset, size })?,
        0x02 => Op::RsAdd(Kind::of(f.kind).ok_or_else(|| format!("RSADD of type 0x{:02x}", f.kind))?),
        0x03 => copy(|offset, size| Op::CpTopSp { offset, size })?,
        // CONST of an object (`RunScriptChunk` 0x00A301B0, case 4 with type 6): the operand 0 is OBJECT_SELF, any other (1 is
        // OBJECT_INVALID) pushes -1.
        0x04 if f.kind == 6 && f.value == 0 => Op::SelfObject,
        0x04 => Op::Const(match f.kind {
            3 => Value::Int(f.value),
            4 => Value::Float(f.real),
            5 => Value::String(Arc::from(f.text)),
            6 => Value::Object(crate::scripting::value::OBJECT_INVALID), // 0x00A301B0 case 4: any operand but 0 pushes -1
            0x60 => Value::Resource(Arc::from(f.text)),
            k => return Err(format!("CONST of type 0x{k:02x}")),
        }),
        0x05 => Op::Action {
            command: u16::try_from(f.value).map_err(|_| format!("ACTION {}", f.value))?,
            args: u8::try_from(f.second).map_err(|_| format!("ACTION with {} arguments", f.second))?,
        },
        0x06 => Op::LogAnd,
        0x07 => Op::LogOr,
        0x08 => Op::IncOr,
        0x09 => Op::ExcOr,
        0x0A => Op::BoolAnd,
        0x0B => Op::Equal(pair(f.kind, f.value)?),
        0x0C => Op::NotEqual(pair(f.kind, f.value)?),
        0x0D => Op::Geq(pair(f.kind, f.value)?),
        0x0E => Op::Gt(pair(f.kind, f.value)?),
        0x0F => Op::Lt(pair(f.kind, f.value)?),
        0x10 => Op::Leq(pair(f.kind, f.value)?),
        0x11 => Op::ShLeft,
        0x12 => Op::ShRight,
        0x13 => Op::UShRight,
        0x14 => Op::Add(pair(f.kind, f.value)?),
        0x15 => Op::Sub(pair(f.kind, f.value)?),
        0x16 => Op::Mul(pair(f.kind, f.value)?),
        0x17 => Op::Div(pair(f.kind, f.value)?),
        0x18 => Op::Mod,
        0x19 => Op::Neg(Kind::of(f.kind).ok_or_else(|| format!("NEG of type 0x{:02x}", f.kind))?),
        0x1A => Op::Comp,
        0x1B => Op::MovSp(f.value),
        0x1D => Op::Jmp(f.value),
        0x1E => Op::Jsr(f.value),
        0x1F => Op::Jz(f.value),
        0x20 => Op::Retn,
        0x21 => Op::Destruct {
            size: size(f.value)?,
            keep_offset: size(f.second)?,
            keep_size: size(f.third)?,
        },
        0x22 => Op::Not,
        0x23 => Op::DecISp(f.value),
        0x24 => Op::IncISp(f.value),
        0x25 => Op::Jnz(f.value),
        0x26 => copy(|offset, size| Op::CpDownBp { offset, size })?,
        0x27 => copy(|offset, size| Op::CpTopBp { offset, size })?,
        0x28 => Op::DecIBp(f.value),
        0x29 => Op::IncIBp(f.value),
        0x2A => Op::SaveBp,
        0x2B => Op::RestoreBp,
        0x2C => Op::StoreState {
            resume: f.kind,
            bp: f.value,
            sp: f.second,
        },
        0x2D => Op::Nop,
        0x2E => Op::WaitFor,
        0x30 => copy(|offset, size| Op::CpSpToAl { offset, size })?,
        0x31 => copy(|offset, size| Op::CpBpToAl { offset, size })?,
        0x32 => copy(|offset, size| Op::CpAlToPSp { offset, size })?,
        0x33 => copy(|offset, size| Op::CpAlToPBp { offset, size })?,
        0x35 => Op::AbortScript,
        o => return Err(format!("opcode 0x{o:02x}, which this machine does not run")),
    })
}
