//! A compiled script (`.ncs`) read into its instructions, over bytes, as the game's virtual machine reads them: each
//! instruction's place, opcode, type byte and operands, and the whole disassembled one instruction a line.
//!
//! Sources: DAOLib's reading (`dao::core::ncs`, `src/dao/core/Ncs.h` and `Ncs.cpp`).
//!
//! The format is Neverwinter Nights' NCS V1.0 with Dragon Age's additions: opcodes `0x2E` to `0x36` (waits, array
//! element copies, full state storage, script abort), plus arrays and resources among the type bytes. Every operand is
//! big-endian.

use std::fmt::Write as _;

/// The code begins at byte 13 (after `"NCS V<maj>.<min><B><4-byte size>"`).
const CODE_OFFSET: usize = 13;

/// Type byte for an `int`.
pub const INT: u8 = 0x03;
/// Type byte for a `float`.
pub const FLOAT: u8 = 0x04;
/// Type byte for a `string`.
pub const STRING: u8 = 0x05;
/// Type byte for an `object`.
pub const OBJECT: u8 = 0x06;
/// Type byte for a `resource`.
pub const RESOURCE: u8 = 0x60;
/// Type byte for an `EQUAL` or `NEQUAL` of two structures (its size follows the type byte).
pub const STRUCTURES: u8 = 0x24;

/// A compiled script VM opcode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Op {
    CpDownSp = 0x01,
    RsAdd = 0x02,
    CpTopSp = 0x03,
    Const = 0x04,
    Action = 0x05,
    LogAnd = 0x06,
    LogOr = 0x07,
    IncOr = 0x08,
    ExcOr = 0x09,
    BoolAnd = 0x0A,
    Equal = 0x0B,
    NEqual = 0x0C,
    Geq = 0x0D,
    Gt = 0x0E,
    Lt = 0x0F,
    Leq = 0x10,
    ShLeft = 0x11,
    ShRight = 0x12,
    UShRight = 0x13,
    Add = 0x14,
    Sub = 0x15,
    Mul = 0x16,
    Div = 0x17,
    Mod = 0x18,
    Neg = 0x19,
    Comp = 0x1A,
    MovSp = 0x1B,
    StoreStateAll = 0x1C,
    Jmp = 0x1D,
    Jsr = 0x1E,
    Jz = 0x1F,
    Retn = 0x20,
    Destruct = 0x21,
    NotI = 0x22,
    DecISp = 0x23,
    IncISp = 0x24,
    Jnz = 0x25,
    CpDownBp = 0x26,
    CpTopBp = 0x27,
    DecIBp = 0x28,
    IncIBp = 0x29,
    SaveBp = 0x2A,
    RestoreBp = 0x2B,
    StoreState = 0x2C,
    #[default]
    Nop = 0x2D,
    WaitFor = 0x2E,
    WaitUntil = 0x2F,
    CpSpToAl = 0x30,
    CpBpToAl = 0x31,
    CpAlToPSp = 0x32,
    CpAlToPBp = 0x33,
    StoreFullState = 0x34,
    AbortScript = 0x35,
    StoreWaitUntilTimer = 0x36,
}

const NAMES: [&str; 0x37] = [
    "",
    "CPDOWNSP",
    "RSADD",
    "CPTOPSP",
    "CONST",
    "ACTION",
    "LOGAND",
    "LOGOR",
    "INCOR",
    "EXCOR",
    "BOOLAND",
    "EQUAL",
    "NEQUAL",
    "GEQ",
    "GT",
    "LT",
    "LEQ",
    "SHLEFT",
    "SHRIGHT",
    "USHRIGHT",
    "ADD",
    "SUB",
    "MUL",
    "DIV",
    "MOD",
    "NEG",
    "COMP",
    "MOVSP",
    "STORE_STATEALL",
    "JMP",
    "JSR",
    "JZ",
    "RETN",
    "DESTRUCT",
    "NOTI",
    "DECISP",
    "INCISP",
    "JNZ",
    "CPDOWNBP",
    "CPTOPBP",
    "DECIBP",
    "INCIBP",
    "SAVEBP",
    "RESTOREBP",
    "STORE_STATE",
    "NOP",
    "WAITFOR",
    "WAITUNTIL",
    "CPSPTOAL",
    "CPBPTOAL",
    "CPALTOPSP",
    "CPALTOPBP",
    "STORE_FULL_STATE",
    "ABORTSCRIPT",
    "STOREWAITUNTILTIMER",
];

const STRUCTURE_NAMES: [&str; 10] = [
    "event",
    "location",
    "command",
    "effect",
    "itemproperty",
    "player",
    "structure 6",
    "structure 7",
    "structure 8",
    "structure 9",
];

const STRUCTURE_PAIRS: [&str; 10] = [
    "event, event",
    "location, location",
    "command, command",
    "effect, effect",
    "itemproperty, itemproperty",
    "player, player",
    "structure 6, structure 6",
    "structure 7, structure 7",
    "structure 8, structure 8",
    "structure 9, structure 9",
];

const STRUCTURE_ARRAYS: [&str; 10] = [
    "event[]",
    "location[]",
    "command[]",
    "effect[]",
    "itemproperty[]",
    "player[]",
    "structure 6[]",
    "structure 7[]",
    "structure 8[]",
    "structure 9[]",
];

impl Op {
    /// Decodes a raw opcode byte, returning `None` for 0 or values past `0x36`.
    pub fn from_u8(code: u8) -> Option<Self> {
        Some(match code {
            0x01 => Self::CpDownSp,
            0x02 => Self::RsAdd,
            0x03 => Self::CpTopSp,
            0x04 => Self::Const,
            0x05 => Self::Action,
            0x06 => Self::LogAnd,
            0x07 => Self::LogOr,
            0x08 => Self::IncOr,
            0x09 => Self::ExcOr,
            0x0A => Self::BoolAnd,
            0x0B => Self::Equal,
            0x0C => Self::NEqual,
            0x0D => Self::Geq,
            0x0E => Self::Gt,
            0x0F => Self::Lt,
            0x10 => Self::Leq,
            0x11 => Self::ShLeft,
            0x12 => Self::ShRight,
            0x13 => Self::UShRight,
            0x14 => Self::Add,
            0x15 => Self::Sub,
            0x16 => Self::Mul,
            0x17 => Self::Div,
            0x18 => Self::Mod,
            0x19 => Self::Neg,
            0x1A => Self::Comp,
            0x1B => Self::MovSp,
            0x1C => Self::StoreStateAll,
            0x1D => Self::Jmp,
            0x1E => Self::Jsr,
            0x1F => Self::Jz,
            0x20 => Self::Retn,
            0x21 => Self::Destruct,
            0x22 => Self::NotI,
            0x23 => Self::DecISp,
            0x24 => Self::IncISp,
            0x25 => Self::Jnz,
            0x26 => Self::CpDownBp,
            0x27 => Self::CpTopBp,
            0x28 => Self::DecIBp,
            0x29 => Self::IncIBp,
            0x2A => Self::SaveBp,
            0x2B => Self::RestoreBp,
            0x2C => Self::StoreState,
            0x2D => Self::Nop,
            0x2E => Self::WaitFor,
            0x2F => Self::WaitUntil,
            0x30 => Self::CpSpToAl,
            0x31 => Self::CpBpToAl,
            0x32 => Self::CpAlToPSp,
            0x33 => Self::CpAlToPBp,
            0x34 => Self::StoreFullState,
            0x35 => Self::AbortScript,
            0x36 => Self::StoreWaitUntilTimer,
            _ => return None,
        })
    }

    /// Returns the opcode's name as the toolset's compiler writes it (`"CPDOWNSP"`).
    pub fn name(self) -> &'static str {
        NAMES[self as usize]
    }
}

/// Returns a type byte's name (`"int"`, `"string, string"`, `"location"`, `"effect[]"`), or `""` for none.
pub fn type_name(ty: u8) -> &'static str {
    match ty {
        0x01 => "stack",
        INT => "int",
        FLOAT => "float",
        STRING => "string",
        OBJECT => "object",
        0x20 => "int, int",
        0x21 => "float, float",
        0x22 => "object, object",
        0x23 => "string, string",
        STRUCTURES => "structure, structure",
        0x25 => "int, float",
        0x26 => "float, int",
        0x3A => "vector, vector",
        0x3B => "vector, float",
        0x3C => "float, vector",
        0x40 => "int[]",
        0x41 => "float[]",
        0x42 => "string[]",
        0x43 => "object[]",
        0x44 => "resource[]",
        RESOURCE => "resource",
        0x10..=0x19 => STRUCTURE_NAMES[(ty - 0x10) as usize],
        0x30..=0x39 => STRUCTURE_PAIRS[(ty - 0x30) as usize],
        0x50..=0x59 => STRUCTURE_ARRAYS[(ty - 0x50) as usize],
        _ => "",
    }
}

#[derive(Clone, Copy)]
enum Layout {
    None,
    OffsetSize, // i32, u16
    Offset,     // i32
    Const,
    Action,     // u16, u8
    Compare,    // none, or u16 size for two structures
    Destruct,   // u16, i16, u16
    StoreState, // i32, i32
}

fn layout_of(op: Op) -> Layout {
    match op {
        Op::CpDownSp
        | Op::CpTopSp
        | Op::CpDownBp
        | Op::CpTopBp
        | Op::CpSpToAl
        | Op::CpBpToAl
        | Op::CpAlToPSp
        | Op::CpAlToPBp => Layout::OffsetSize,
        Op::MovSp | Op::Jmp | Op::Jsr | Op::Jz | Op::Jnz | Op::DecISp | Op::IncISp | Op::DecIBp | Op::IncIBp => {
            Layout::Offset
        }
        Op::Const => Layout::Const,
        Op::Action => Layout::Action,
        Op::Equal | Op::NEqual => Layout::Compare,
        Op::Destruct => Layout::Destruct,
        Op::StoreState => Layout::StoreState,
        _ => Layout::None,
    }
}

/// One instruction, its operands as its opcode and type byte have them, all others 0.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Instruction {
    /// Offset in the file; the code starts at 13, where the VM starts.
    pub offset: u32,
    pub opcode: Op,
    /// The operands' types; for `STORE_STATE` and `STORE_STATEALL`, how many bytes on the code a stored state resumes
    /// at.
    pub op_type: u8,
    /// In bytes, opcode and type byte included.
    pub length: u32,
    /// First operand: stack offset (copies, `MOVSP`, increments), jump distance (`JMP`, `JSR`, `JZ`, `JNZ`), `CONST`
    /// int/object id, `ACTION` command, `STORE_STATE` first stack size, `DESTRUCT` bytes to remove, or structure
    /// `EQUAL` size.
    pub value: i32,
    /// Second operand: copy size in bytes, `ACTION` argument count, `STORE_STATE` second stack size, or `DESTRUCT`
    /// offset of the part to keep.
    pub second: i32,
    /// `DESTRUCT` size of the part to keep.
    pub third: i32,
    /// `CONST` float.
    pub real: f32,
    /// `CONST` string or resource.
    pub text: String,
}

impl Instruction {
    /// Returns where a jump goes: its offset plus its signed distance (`JMP`, `JSR`, `JZ`, `JNZ`).
    pub fn target(&self) -> u32 {
        self.offset.wrapping_add(self.value as u32)
    }
}

/// A decoded compiled script.
#[derive(Clone, Debug, PartialEq)]
pub struct Script {
    pub major: u8,
    pub minor: u8,
    pub code: Vec<Instruction>,
    /// Whether every byte decoded; `false` where an instruction was unknown or ran past the end, which is then at
    /// `stopped`.
    pub whole: bool,
    pub stopped: u32,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            major: 1,
            minor: 0,
            code: Vec::new(),
            whole: true,
            stopped: 0,
        }
    }
}

fn big(file: &[u8], at: usize, len: usize) -> Option<u32> {
    if at > file.len() || file.len() - at < len {
        return None;
    }
    let mut value = 0u32;
    for &b in &file[at..at + len] {
        value = (value << 8) | u32::from(b);
    }
    Some(value)
}

fn read_const(file: &[u8], at: usize, inst: &mut Instruction) -> bool {
    if matches!(inst.op_type, INT | OBJECT | FLOAT) {
        let Some(word) = big(file, at, 4) else {
            return false;
        };
        if inst.op_type == FLOAT {
            inst.value = 0;
            inst.real = f32::from_bits(word);
        } else {
            inst.value = word as i32;
            inst.real = 0.0;
        }
        inst.length = 6;
        return true;
    }
    if matches!(inst.op_type, STRING | RESOURCE) {
        let Some(count) = big(file, at, 2) else {
            return false;
        };
        let count_usize = count as usize;
        if file.len() - at - 2 < count_usize {
            return false;
        }
        inst.text = String::from_utf8_lossy(&file[at + 2..at + 2 + count_usize]).into_owned();
        inst.length = 4 + count;
        return true;
    }
    false
}

fn decode(file: &[u8], at: usize) -> Option<Instruction> {
    if file.len() - at < 2 {
        return None;
    }
    let opcode = Op::from_u8(file[at])?;
    let mut inst = Instruction {
        offset: at as u32,
        opcode,
        op_type: file[at + 1],
        length: 2,
        ..Instruction::default()
    };
    let from = at + 2;
    match layout_of(opcode) {
        Layout::None => Some(inst),
        Layout::OffsetSize => {
            let offset = big(file, from, 4)?;
            let size = big(file, from + 4, 2)?;
            inst.value = offset as i32;
            inst.second = size as i32;
            inst.length = 8;
            Some(inst)
        }
        Layout::Offset => {
            let offset = big(file, from, 4)?;
            inst.value = offset as i32;
            inst.length = 6;
            Some(inst)
        }
        Layout::Const => read_const(file, from, &mut inst).then_some(inst),
        Layout::Action => {
            let command = big(file, from, 2)?;
            let count = big(file, from + 2, 1)?;
            inst.value = command as i32;
            inst.second = count as i32;
            inst.length = 5;
            Some(inst)
        }
        Layout::Compare => {
            if inst.op_type != STRUCTURES {
                return Some(inst);
            }
            let size = big(file, from, 2)?;
            inst.value = size as i32;
            inst.length = 4;
            Some(inst)
        }
        Layout::Destruct => {
            let remove = big(file, from, 2)?;
            let keep = big(file, from + 2, 2)?;
            let keep_size = big(file, from + 4, 2)?;
            inst.value = remove as i32;
            inst.second = i32::from(keep as i16);
            inst.third = keep_size as i32;
            inst.length = 8;
            Some(inst)
        }
        Layout::StoreState => {
            let first = big(file, from, 4)?;
            let second = big(file, from + 4, 4)?;
            inst.value = first as i32;
            inst.second = second as i32;
            inst.length = 10;
            Some(inst)
        }
    }
}

/// Returns a compiled script's instructions, or `None` for bytes that are not one.
pub fn read(file: &[u8]) -> Option<Script> {
    if file.len() < CODE_OFFSET
        || &file[..5] != b"NCS V"
        || !file[5].is_ascii_digit()
        || file[6] != b'.'
        || !file[7].is_ascii_digit()
    {
        return None;
    }
    let major = file[5] - b'0';
    let minor = file[7] - b'0';
    if (major != 1 || minor != 0) && file[8] != b'B' {
        return None;
    }
    let mut script = Script {
        major,
        minor,
        code: Vec::new(),
        whole: true,
        stopped: 0,
    };
    let mut at = CODE_OFFSET;
    while at < file.len() {
        let Some(instruction) = decode(file, at) else {
            script.whole = false;
            script.stopped = at as u32;
            break;
        };
        at += instruction.length as usize;
        script.code.push(instruction);
    }
    Some(script)
}

/// Returns a script's instructions one a line: the offset in hex, the name and type, the operands, and where a jump goes.
pub fn disassemble(script: &Script) -> String {
    // Eight offset digits, two spaces, and a newline per instruction.
    let mut out = String::with_capacity(script.code.len() * 11);
    for i in &script.code {
        let _ = write!(out, "{:08x}  {}", i.offset, i.opcode.name());
        if matches!(i.opcode, Op::StoreState | Op::StoreStateAll) {
            let _ = write!(out, " resume -> {:08x}", i.offset.wrapping_add(u32::from(i.op_type)));
        } else {
            let ty = type_name(i.op_type);
            if !ty.is_empty() && i.op_type != 0x01 {
                let _ = write!(out, " {ty}");
            }
        }
        match layout_of(i.opcode) {
            Layout::OffsetSize => {
                let _ = write!(out, " {}, {}", i.value, i.second);
            }
            Layout::Offset => {
                if matches!(i.opcode, Op::Jmp | Op::Jsr | Op::Jz | Op::Jnz) {
                    let _ = write!(out, " {:+} -> {:08x}", i.value, i.target());
                } else {
                    let _ = write!(out, " {}", i.value);
                }
            }
            Layout::Const => {
                if i.op_type == FLOAT {
                    let _ = write!(out, " {}", i.real);
                } else if matches!(i.op_type, STRING | RESOURCE) {
                    let _ = write!(out, " \"{}\"", i.text);
                } else {
                    let _ = write!(out, " {}", i.value);
                }
            }
            Layout::Action => {
                let _ = write!(out, " {} ({} arguments)", i.value, i.second);
            }
            Layout::Compare => {
                if i.op_type == STRUCTURES {
                    let _ = write!(out, " {}", i.value);
                }
            }
            Layout::Destruct => {
                let _ = write!(out, " {}, {}, {}", i.value, i.second, i.third);
            }
            Layout::StoreState => {
                let _ = write!(out, " {}, {}", i.value, i.second);
            }
            Layout::None => {}
        }
        out.push('\n');
    }
    if !script.whole {
        let _ = writeln!(out, "{:08x}  (not decoded)", script.stopped);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> Vec<u8> {
        let mut out = b"NCS V1.0B".to_vec();
        out.extend_from_slice(&0u32.to_be_bytes());
        out
    }

    #[test]
    fn decodes_instructions_and_disassembles() {
        let mut file = header();
        // 0x0d: CONST int 42
        file.extend_from_slice(&[Op::Const as u8, INT]);
        file.extend_from_slice(&42i32.to_be_bytes());
        // 0x13: CONST string "hi"
        file.extend_from_slice(&[Op::Const as u8, STRING, 0, 2, b'h', b'i']);
        // 0x19: ACTION 188 (1 arg)
        file.extend_from_slice(&[Op::Action as u8, 0x00, 0, 188, 1]);
        // 0x1e: JMP -17 -> 0x0d
        file.extend_from_slice(&[Op::Jmp as u8, 0x00]);
        file.extend_from_slice(&(-17i32).to_be_bytes());
        // 0x24: DESTRUCT 12, -4, 4
        file.extend_from_slice(&[Op::Destruct as u8, 0x01]);
        file.extend_from_slice(&12u16.to_be_bytes());
        file.extend_from_slice(&(-4i16).to_be_bytes());
        file.extend_from_slice(&4u16.to_be_bytes());
        // 0x2c: RETN
        file.extend_from_slice(&[Op::Retn as u8, 0x00]);

        let script = read(&file).expect("script");
        assert!(script.whole);
        assert_eq!(script.major, 1);
        assert_eq!(script.minor, 0);
        assert_eq!(script.code.len(), 6);
        assert_eq!(script.code[0].value, 42);
        assert_eq!(script.code[1].text, "hi");
        assert_eq!(script.code[2].value, 188);
        assert_eq!(script.code[2].second, 1);
        assert_eq!(script.code[3].target(), 0x0d);
        assert_eq!(script.code[4].second, -4);

        let text = disassemble(&script);
        assert!(text.contains("0000000d  CONST int 42\n"));
        assert!(text.contains("00000013  CONST string \"hi\"\n"));
        assert!(text.contains("00000019  ACTION 188 (1 arguments)\n"));
        assert!(text.contains("0000001e  JMP -17 -> 0000000d\n"));
        assert!(text.contains("00000024  DESTRUCT 12, -4, 4\n"));
        assert!(text.contains("0000002c  RETN\n"));
    }

    #[test]
    fn stops_gracefully_on_unknown_opcode_and_rejects_bad_header() {
        assert!(read(b"not ncs").is_none());
        let mut bad_v2 = b"NCS V2.0X".to_vec();
        bad_v2.extend_from_slice(&[0; 4]);
        assert!(read(&bad_v2).is_none());

        let mut file = header();
        file.extend_from_slice(&[Op::Nop as u8, 0x00, 0xFF, 0x00]);
        let script = read(&file).expect("partial");
        assert!(!script.whole);
        assert_eq!(script.code.len(), 1);
        assert_eq!(script.stopped, 15);
        assert!(disassemble(&script).contains("0000000f  (not decoded)\n"));
    }
}
