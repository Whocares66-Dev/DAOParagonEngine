//! A Direct3D 9 shader's constant table, read from its bytecode: what each constant the shader takes is called, which
//! registers it fills, and what type it is.
//!
//! Sources: DAOLib's reading (`dao::core::ctab`, `src/dao/core/Ctab.h` and `Ctab.cpp`).
//!
//! The table is the compiler's: a comment token in the bytecode, right after the version token, that begins with
//! `"CTAB"` (`D3DXSHADER_CONSTANTTABLE`). Offsets inside the table are from the byte after `"CTAB"`.

use crate::bytes;

const COMMENT_OPCODE: u32 = 0xFFFE; // low word; high word is length in dwords
const END_TOKEN: u32 = 0x0000_FFFF;
const FOURCC: u32 = 0x4241_5443; // "CTAB"
const HEADER_SIZE: u32 = 0x1C; // D3DXSHADER_CONSTANTTABLE
const INFO_SIZE: usize = 0x14; // D3DXSHADER_CONSTANTINFO
const TYPE_SIZE: usize = 0x10; // D3DXSHADER_TYPEINFO

/// The registers a constant is put in (`D3DXREGISTER_SET`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u16)]
pub enum RegisterSet {
    Bool = 0,
    Int4 = 1,
    #[default]
    Float4 = 2,
    Sampler = 3,
}

impl RegisterSet {
    fn from_u16(raw: u16) -> Option<Self> {
        Some(match raw {
            0 => Self::Bool,
            1 => Self::Int4,
            2 => Self::Float4,
            3 => Self::Sampler,
            _ => return None,
        })
    }
}

/// What a constant's type is (`D3DXPARAMETER_CLASS`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u16)]
pub enum Class {
    #[default]
    Scalar = 0,
    Vector = 1,
    MatrixRows = 2,
    MatrixColumns = 3,
    Object = 4,
    Struct = 5,
}

impl Class {
    fn from_u16(raw: u16) -> Option<Self> {
        Some(match raw {
            0 => Self::Scalar,
            1 => Self::Vector,
            2 => Self::MatrixRows,
            3 => Self::MatrixColumns,
            4 => Self::Object,
            5 => Self::Struct,
            _ => return None,
        })
    }
}

/// One constant of the table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Constant {
    pub name: String,
    pub set: RegisterSet,
    /// Its first register.
    pub index: u16,
    /// How many registers it takes.
    pub count: u16,
    pub kind: Class,
    /// `D3DXPARAMETER_TYPE`: 1 bool, 2 int, 3 float, 10–14 the samplers.
    pub param_type: u16,
    pub rows: u16,
    pub columns: u16,
    /// An array's length, 1 for one that is not an array.
    pub elements: u16,
}

/// A shader's constant table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// The shader's version token: `0xFFFF0300` is `ps_3_0`, `0xFFFE0300` `vs_3_0`.
    pub version: u32,
    /// E.g. `"ps_3_0"`.
    pub target: String,
    /// The compiler's name.
    pub creator: String,
    pub constants: Vec<Constant>,
}

impl Table {
    /// Returns the constant whose registers of a set include `reg`, or `None`.
    pub fn at(&self, set: RegisterSet, reg: u16) -> Option<&Constant> {
        self.constants
            .iter()
            .find(|c| c.set == set && reg >= c.index && reg - c.index < c.count)
    }
}

/// A NUL-terminated string in the table at `offset`, or `None` if it runs past the table.
fn string_at(table: &[u8], offset: u32) -> Option<String> {
    let offset = offset as usize;
    let rest = table.get(offset..)?;
    let end = rest.iter().position(|&b| b == 0)?;
    Some(String::from_utf8_lossy(&rest[..end]).into_owned())
}

fn constant_at(table: &[u8], at: usize) -> Option<Constant> {
    let name_off = bytes::u32_at(table, at, "CTAB constant name").ok()?;
    let set = RegisterSet::from_u16(bytes::u16_at(table, at + 4, "CTAB register set").ok()?)?;
    let index = bytes::u16_at(table, at + 6, "CTAB register index").ok()?;
    let count = bytes::u16_at(table, at + 8, "CTAB register count").ok()?;
    let type_off = bytes::u32_at(table, at + 12, "CTAB type offset").ok()? as usize;
    // The whole of the type's record must be in the table, though only its first five words are read.
    if type_off > table.len() || table.len() - type_off < TYPE_SIZE {
        return None;
    }
    let kind = Class::from_u16(bytes::u16_at(table, type_off, "CTAB type class").ok()?)?;
    let param_type = bytes::u16_at(table, type_off + 2, "CTAB param type").ok()?;
    let rows = bytes::u16_at(table, type_off + 4, "CTAB rows").ok()?;
    let columns = bytes::u16_at(table, type_off + 6, "CTAB columns").ok()?;
    let elements = bytes::u16_at(table, type_off + 8, "CTAB elements").ok()?;
    let name = string_at(table, name_off)?;
    Some(Constant {
        name,
        set,
        index,
        count,
        kind,
        param_type,
        rows,
        columns,
        elements,
    })
}

fn table_of(table: &[u8], version: u32) -> Option<Table> {
    let size = bytes::u32_at(table, 0, "CTAB size").ok()?;
    let creator_off = bytes::u32_at(table, 4, "CTAB creator").ok()?;
    let count = bytes::u32_at(table, 12, "CTAB count").ok()? as usize;
    let infos = bytes::u32_at(table, 16, "CTAB infos").ok()? as usize;
    let target_off = bytes::u32_at(table, 24, "CTAB target").ok()?;
    if size != HEADER_SIZE || infos > table.len() || (table.len() - infos) / INFO_SIZE < count {
        return None;
    }
    let mut constants = Vec::with_capacity(count);
    for i in 0..count {
        constants.push(constant_at(table, infos + i * INFO_SIZE)?);
    }
    Some(Table {
        version,
        target: string_at(table, target_off).unwrap_or_default(),
        creator: string_at(table, creator_off).unwrap_or_default(),
        constants,
    })
}

/// Returns a shader's constant table from its bytecode, or `None` for bytecode with no table or one that does not read
/// as one.
pub fn read(bytecode: &[u8]) -> Option<Table> {
    let version = bytes::u32_at(bytecode, 0, "CTAB version").ok()?;
    // The comments come straight after the version token; the first instruction ends the search.
    let mut at = 4;
    while let Ok(token) = bytes::u32_at(bytecode, at, "CTAB token") {
        if token == END_TOKEN {
            break;
        }
        if (token & 0xFFFF) != COMMENT_OPCODE {
            return None;
        }
        let length = ((token >> 16) as usize) * 4;
        let body = at + 4;
        if body > bytecode.len() || bytecode.len() - body < length {
            return None;
        }
        if length >= 4 && bytes::u32_at(bytecode, body, "CTAB fourcc").ok() == Some(FOURCC) {
            return table_of(&bytecode[body + 4..body + length], version);
        }
        at = body + length;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_u16(out: &mut Vec<u8>, v: u16) {
        out.extend_from_slice(&v.to_le_bytes());
    }

    fn push_u32(out: &mut Vec<u8>, v: u32) {
        out.extend_from_slice(&v.to_le_bytes());
    }

    fn make_ctab_bytecode() -> Vec<u8> {
        let mut tbl = vec![0u8; 0x1C];
        let infos_off = tbl.len() as u32;
        // One ConstantInfo (20 bytes)
        tbl.resize(tbl.len() + INFO_SIZE, 0);
        // TypeInfo (16 bytes): Vector, float (3), 1x4, 1 element
        let type_off = tbl.len() as u32;
        push_u16(&mut tbl, Class::Vector as u16);
        push_u16(&mut tbl, 3);
        push_u16(&mut tbl, 1);
        push_u16(&mut tbl, 4);
        push_u16(&mut tbl, 1);
        tbl.resize(tbl.len() + 6, 0);

        let name_off = tbl.len() as u32;
        tbl.extend_from_slice(b"g_vColor\0");
        let target_off = tbl.len() as u32;
        tbl.extend_from_slice(b"ps_3_0\0");
        let creator_off = tbl.len() as u32;
        tbl.extend_from_slice(b"Microsoft (R) HLSL\0");
        while !tbl.len().is_multiple_of(4) {
            tbl.push(0);
        }

        // Fill header
        tbl[0..4].copy_from_slice(&HEADER_SIZE.to_le_bytes());
        tbl[4..8].copy_from_slice(&creator_off.to_le_bytes());
        tbl[12..16].copy_from_slice(&1u32.to_le_bytes());
        tbl[16..20].copy_from_slice(&infos_off.to_le_bytes());
        tbl[24..28].copy_from_slice(&target_off.to_le_bytes());

        // Fill ConstantInfo
        let i = infos_off as usize;
        tbl[i..i + 4].copy_from_slice(&name_off.to_le_bytes());
        tbl[i + 4..i + 6].copy_from_slice(&(RegisterSet::Float4 as u16).to_le_bytes());
        tbl[i + 6..i + 8].copy_from_slice(&4u16.to_le_bytes());
        tbl[i + 8..i + 10].copy_from_slice(&2u16.to_le_bytes());
        tbl[i + 12..i + 16].copy_from_slice(&type_off.to_le_bytes());

        let mut bc = Vec::new();
        push_u32(&mut bc, 0xFFFF_0300); // ps_3_0
        // Preceding non-CTAB comment (1 dword)
        push_u32(&mut bc, COMMENT_OPCODE | (1 << 16));
        push_u32(&mut bc, 0x1234_5678);
        // CTAB comment
        let dwords = (4 + tbl.len()) / 4;
        push_u32(&mut bc, COMMENT_OPCODE | ((dwords as u32) << 16));
        push_u32(&mut bc, FOURCC);
        bc.extend_from_slice(&tbl);
        push_u32(&mut bc, END_TOKEN);
        bc
    }

    #[test]
    fn reads_constant_table_and_looks_up_register() {
        let bc = make_ctab_bytecode();
        let table = read(&bc).expect("ctab");
        assert_eq!(table.version, 0xFFFF_0300);
        assert_eq!(table.target, "ps_3_0");
        assert_eq!(table.creator, "Microsoft (R) HLSL");
        assert_eq!(table.constants.len(), 1);
        let c = &table.constants[0];
        assert_eq!(c.name, "g_vColor");
        assert_eq!(c.set, RegisterSet::Float4);
        assert_eq!(c.index, 4);
        assert_eq!(c.count, 2);
        assert_eq!(c.kind, Class::Vector);
        assert_eq!(c.param_type, 3);
        assert_eq!(c.rows, 1);
        assert_eq!(c.columns, 4);
        assert_eq!(c.elements, 1);

        assert_eq!(table.at(RegisterSet::Float4, 3), None);
        assert_eq!(table.at(RegisterSet::Float4, 4), Some(c));
        assert_eq!(table.at(RegisterSet::Float4, 5), Some(c));
        assert_eq!(table.at(RegisterSet::Float4, 6), None);
        assert_eq!(table.at(RegisterSet::Sampler, 4), None);
    }

    #[test]
    fn missing_or_truncated_ctab_returns_none() {
        assert!(read(&[]).is_none());
        let mut no_ctab = Vec::new();
        push_u32(&mut no_ctab, 0xFFFF_0300);
        push_u32(&mut no_ctab, END_TOKEN);
        assert!(read(&no_ctab).is_none());

        let bc = make_ctab_bytecode();
        assert!(read(&bc[..bc.len() - 8]).is_none());
    }
}
