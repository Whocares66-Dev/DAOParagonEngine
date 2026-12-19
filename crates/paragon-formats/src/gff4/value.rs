use super::{File, LIST, List, STRUCT, Struct, Type};
use crate::bytes;

/// A talk-table string as a field holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TlkString {
    /// The string's id in the talk tables ([`NULL`](super::NULL) for none).
    pub strref: u32,
    /// The data offset of a text of the field's own; 0 where it has none, as the game's files leave it.
    pub text: u32,
}

/// The floats of a field made of floats: 1, 3, 4 or 16 of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Floats {
    pub(super) values: [f32; 16],
    len: usize,
}

impl std::ops::Deref for Floats {
    type Target = [f32];

    fn deref(&self) -> &[f32] {
        &self.values[..self.len]
    }
}

/// A value read without knowing its type beforehand: what a walk of a whole file meets.
#[derive(Clone, Debug)]
pub enum Value<'f> {
    U8(u8),
    S8(i8),
    U16(u16),
    S16(i16),
    U32(u32),
    S32(i32),
    U64(u64),
    S64(i64),
    F32(f32),
    F64(f64),
    Vector3([f32; 3]),
    Vector4([f32; 4]),
    Quaternion([f32; 4]),
    Color([f32; 4]),
    Matrix([f32; 16]),
    String(String),
    Tlk(TlkString),
    Struct(Struct<'f>),
    List(List<'f>),
}

impl File<'_> {
    pub(super) fn floats_at(&self, at: usize, count: usize) -> Option<Floats> {
        let raw = bytes::slice(self.bytes, at, count.checked_mul(4)?, "GFF4 floats").ok()?;
        let mut values = [0.0; 16];
        for (value, four) in values.iter_mut().zip(raw.as_chunks::<4>().0) {
            *value = f32::from_le_bytes(*four);
        }
        Some(Floats { values, len: count })
    }

    /// The value of a type and flags at a place: a list where [`LIST`] is set, a struct where [`STRUCT`] is set, else
    /// the type's own reading. None for a type the files do not use, or for a value out of the bytes.
    pub(super) fn value_at(&self, kind: u16, flags: u16, at: usize) -> Option<Value<'_>> {
        if flags & LIST != 0 {
            return self.list_at(kind, flags, at).map(Value::List);
        }
        if flags & STRUCT != 0 {
            return self.struct_at(kind as usize, at).map(Value::Struct);
        }
        let b = self.bytes();
        let what = "GFF4 value";
        Some(match Type::of(kind)? {
            Type::U8 => Value::U8(bytes::u8_at(b, at, what).ok()?),
            Type::S8 => Value::S8(bytes::u8_at(b, at, what).ok()? as i8),
            Type::U16 => Value::U16(bytes::u16_at(b, at, what).ok()?),
            Type::S16 => Value::S16(bytes::i16_at(b, at, what).ok()?),
            Type::U32 => Value::U32(bytes::u32_at(b, at, what).ok()?),
            Type::S32 => Value::S32(bytes::i32_at(b, at, what).ok()?),
            Type::U64 => Value::U64(bytes::u64_at(b, at, what).ok()?),
            Type::S64 => Value::S64(bytes::i64_at(b, at, what).ok()?),
            Type::F32 => Value::F32(bytes::f32_at(b, at, what).ok()?),
            Type::F64 => Value::F64(bytes::f64_at(b, at, what).ok()?),
            Type::Vector3 => {
                let f = self.floats_at(at, 3)?;
                Value::Vector3([f[0], f[1], f[2]])
            }
            Type::Vector4 => Value::Vector4(self.four_floats(at)?),
            Type::Quaternion => Value::Quaternion(self.four_floats(at)?),
            Type::Color => Value::Color(self.four_floats(at)?),
            Type::Matrix => Value::Matrix(self.floats_at(at, 16)?.values),
            Type::String => Value::String(self.string_at(at)?),
            Type::TlkString => Value::Tlk(TlkString {
                strref: self.u32(at)?,
                text: self.u32(at.checked_add(4)?)?,
            }),
        })
    }

    pub(super) fn four_floats(&self, at: usize) -> Option<[f32; 4]> {
        let f = self.floats_at(at, 4)?;
        Some([f[0], f[1], f[2], f[3]])
    }
}

/// Whether a value of a type and flags is a plain string. Its slot holds the string's offset whether or not the field
/// is flagged a reference, so a string is never followed through one: every one of the install's string variables
/// (a campaign's .cif) has its string at the data plus the slot's own value (DAOLib #106).
pub(super) fn plain_string(kind: u16, flags: u16) -> bool {
    kind == Type::String as u16 && flags & (LIST | STRUCT) == 0
}
