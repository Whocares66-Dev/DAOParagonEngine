//! How a saved game's field is read into a value, the same for every part: the width the engine's getter reads, and
//! none where the struct's template has no such field.
//!
//! The engine's getters (`Gff4::BlockRef::GetRawDword` 0x0047C8E0, `GetUInt8` 0x0062AB60, `GetFloat` 0x006315C0,
//! `GetTlkString` 0x00630880) find the field by its label in the struct's template and read the raw width at its
//! offset, converting nothing; a label the template lacks gives the caller's default. So a whole number here is taken
//! from a field of either signedness at the width asked (the ids are S32 in some structs and U32 in others, as DAOLib's
//! `Take` reads them), never from a wider or narrower one. A few loaders also ask `IsFieldUnset` (every byte of the
//! slot 0xFF, `Gff4::BlockRef::IsFieldUnset` 0x004DB240) and keep their own value for such a field: [`unset_aware`]
//! reads those as none.

use crate::gff4::{Struct, Type};

/// A 32-bit word, of a U32 or an S32 field.
pub(super) fn dword(s: &Struct<'_>, label: u32) -> Option<u32> {
    s.u32(label).or_else(|| s.i32(label).map(|v| v as u32))
}

/// A signed 32-bit number, of an S32 or a U32 field.
pub(super) fn int(s: &Struct<'_>, label: u32) -> Option<i32> {
    dword(s, label).map(|v| v as i32)
}

/// A byte, of a U8 or an S8 field.
pub(super) fn byte(s: &Struct<'_>, label: u32) -> Option<u8> {
    s.u8(label).or_else(|| s.i8(label).map(|v| v as u8))
}

/// A signed byte, of an S8 or a U8 field, widened with its sign.
pub(super) fn sbyte(s: &Struct<'_>, label: u32) -> Option<i32> {
    byte(s, label).map(|v| i32::from(v as i8))
}

/// A 16-bit word, of a U16 or an S16 field.
pub(super) fn word(s: &Struct<'_>, label: u32) -> Option<u16> {
    s.u16(label).or_else(|| s.i16(label).map(|v| v as u16))
}

/// A flag: a byte field, true where it is not 0 (the loaders' `!= 0`).
pub(super) fn flag(s: &Struct<'_>, label: u32) -> Option<bool> {
    byte(s, label).map(|v| v != 0)
}

pub(super) fn float(s: &Struct<'_>, label: u32) -> Option<f32> {
    s.f32(label)
}

/// A string field's text (UTF-16 in the file).
pub(super) fn text(s: &Struct<'_>, label: u32) -> Option<String> {
    s.string(label)
}

/// Three floats: a Vector3 field.
pub(super) fn vec3(s: &Struct<'_>, label: u32) -> Option<[f32; 3]> {
    let f = s.floats(label)?;
    match *f {
        [x, y, z] => Some([x, y, z]),
        _ => None,
    }
}

/// Four floats: a Quaternion (or Vector4, Color) field, x, y, z, w.
pub(super) fn quat(s: &Struct<'_>, label: u32) -> Option<[f32; 4]> {
    let f = s.floats(label)?;
    match *f {
        [x, y, z, w] => Some([x, y, z, w]),
        _ => None,
    }
}

/// A field read only where the template has it and its slot is not all 0xFF: the loaders that ask `IsFieldUnset`
/// beside `HasField` keep their own value otherwise.
pub(super) fn unset_aware<T>(
    s: &Struct<'_>,
    label: u32,
    read: impl FnOnce(&Struct<'_>, u32) -> Option<T>,
) -> Option<T> {
    if s.is_unset(label) { None } else { read(s, label) }
}

/// A list of U32 or S32 values as signed numbers; empty where there is none.
pub(super) fn ints(s: &Struct<'_>, label: u32) -> Vec<i32> {
    s.numbers(label).into_iter().map(|v| v as i32).collect()
}

/// A list of U8 values; empty where there is none.
pub(super) fn bytes(s: &Struct<'_>, label: u32) -> Vec<u8> {
    s.list_bytes(label, Type::U8).map(<[u8]>::to_vec).unwrap_or_default()
}

/// A list of Vector3 values, each element 16 bytes in the file with its fourth float junk; empty where there is none.
pub(super) fn vectors(s: &Struct<'_>, label: u32) -> Vec<[f32; 3]> {
    floats_of(s.list_bytes(label, Type::Vector3).unwrap_or_default())
        .map(|[x, y, z, _]| [x, y, z])
        .collect()
}

/// A list of Quaternion values, x, y, z, w; empty where there is none.
pub(super) fn quaternions(s: &Struct<'_>, label: u32) -> Vec<[f32; 4]> {
    floats_of(s.list_bytes(label, Type::Quaternion).unwrap_or_default()).collect()
}

/// Sixteen-byte elements as four little-endian floats each.
fn floats_of(bytes: &[u8]) -> impl Iterator<Item = [f32; 4]> + '_ {
    bytes.as_chunks::<16>().0.iter().map(|e| {
        let f = |i: usize| f32::from_le_bytes([e[i], e[i + 1], e[i + 2], e[i + 3]]);
        [f(0), f(4), f(8), f(12)]
    })
}
