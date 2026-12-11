use super::value::plain_string;
use super::{Field, File, Floats, GENERIC, LIST, NULL, REFERENCE, STRUCT, Template, TlkString, Type, Value};
use crate::bytes;

/// A struct in the file: its template and where it sits. It borrows the file and is cheap to copy.
#[derive(Clone, Copy, Debug)]
pub struct Struct<'f> {
    file: &'f File<'f>,
    template: usize,
    at: usize,
}

/// One value's place: its own type and flags (a generic field's are its element's) and where it is.
struct Place {
    kind: u16,
    flags: u16,
    at: usize,
}

impl<'f> Struct<'f> {
    pub(super) fn new(file: &'f File<'f>, template: usize, at: usize) -> Self {
        Self { file, template, at }
    }

    pub fn template(&self) -> &'f Template {
        &self.file.templates[self.template]
    }

    /// The template's index among the file's: a generic list's element names it.
    pub fn template_index(&self) -> usize {
        self.template
    }

    /// The template's label without trailing spaces.
    pub fn label(&self) -> &'f str {
        self.template().name()
    }

    /// Where the struct is in the file's bytes.
    pub fn offset(&self) -> usize {
        self.at
    }

    /// The struct's fields as its template lists them, in its order.
    pub fn fields(&self) -> &'f [Field] {
        &self.template().fields
    }

    pub fn field(&self, label: u32) -> Option<&'f Field> {
        self.template().find(label)
    }

    /// Whether the struct's template has a field of the label (`Gff4::BlockRef::HasField` 0x004D9F90's question).
    pub fn has(&self, label: u32) -> bool {
        self.field(label).is_some()
    }

    /// Whether a field holds nothing: it is not in the template, or every byte of its slot is 0xFF, which is how the
    /// game's writer leaves a field it never set (`Gff4::BlockRef::IsFieldUnset` 0x004DB240, `Block::IsUnset`
    /// 0x004DACD0, over `GetTypeSize` bytes; a null list, string or reference is such a slot). A slot out of the bytes
    /// counts as unset.
    pub fn is_unset(&self, label: u32) -> bool {
        let Some(field) = self.field(label) else { return true };
        let Some(size) = self.file.size_of(field.kind, field.flags) else {
            return true;
        };
        let slot = self.at.checked_add(field.offset as usize);
        match slot.and_then(|at| bytes::slice(self.file.bytes, at, size, "GFF4 slot").ok()) {
            Some(slot) => slot.iter().all(|b| *b == 0xFF),
            None => true,
        }
    }

    fn slot(&self, field: &Field) -> Option<usize> {
        self.at.checked_add(field.offset as usize)
    }

    /// Where a field's one value is, and of what type: the slot itself, the place a reference names, or for a generic
    /// field the value its 8 bytes name. None for a list and for a null reference.
    fn place(&self, field: &Field) -> Option<Place> {
        if field.is_list() {
            return None;
        }
        let slot = self.slot(field)?;
        if field.is_generic() {
            return element(self.file, slot, field.is_reference());
        }
        let at = if field.is_reference() && !plain_string(field.kind, field.flags) {
            self.file.follow(slot)?
        } else {
            slot
        };
        Some(Place {
            kind: field.kind,
            flags: field.flags & STRUCT,
            at,
        })
    }

    /// Where the value of a field of exactly this type is; a generic field holding the type counts.
    fn scalar(&self, label: u32, kind: Type) -> Option<usize> {
        let place = self.place(self.field(label)?)?;
        (place.flags & STRUCT == 0 && place.kind == kind as u16).then_some(place.at)
    }

    /// A field's value whatever its type: a list as a [`List`], a struct, or the value. None where the struct has no
    /// such field, its reference is null, or the value is out of the bytes.
    pub fn value(&self, label: u32) -> Option<Value<'f>> {
        self.value_of(self.field(label)?)
    }

    /// As [`Struct::value`], of a field of this struct's template (from [`Struct::fields`]).
    pub fn value_of(&self, field: &Field) -> Option<Value<'f>> {
        if field.is_list() {
            return self.list_of(field).map(Value::List);
        }
        let place = self.place(field)?;
        self.file.value_at(place.kind, place.flags, place.at)
    }

    pub fn u8(&self, label: u32) -> Option<u8> {
        bytes::u8_at(self.file.bytes, self.scalar(label, Type::U8)?, "GFF4 U8").ok()
    }

    pub fn i8(&self, label: u32) -> Option<i8> {
        bytes::u8_at(self.file.bytes, self.scalar(label, Type::S8)?, "GFF4 S8")
            .ok()
            .map(|b| b as i8)
    }

    pub fn u16(&self, label: u32) -> Option<u16> {
        bytes::u16_at(self.file.bytes, self.scalar(label, Type::U16)?, "GFF4 U16").ok()
    }

    pub fn i16(&self, label: u32) -> Option<i16> {
        bytes::i16_at(self.file.bytes, self.scalar(label, Type::S16)?, "GFF4 S16").ok()
    }

    pub fn u32(&self, label: u32) -> Option<u32> {
        bytes::u32_at(self.file.bytes, self.scalar(label, Type::U32)?, "GFF4 U32").ok()
    }

    pub fn i32(&self, label: u32) -> Option<i32> {
        bytes::i32_at(self.file.bytes, self.scalar(label, Type::S32)?, "GFF4 S32").ok()
    }

    pub fn u64(&self, label: u32) -> Option<u64> {
        bytes::u64_at(self.file.bytes, self.scalar(label, Type::U64)?, "GFF4 U64").ok()
    }

    pub fn i64(&self, label: u32) -> Option<i64> {
        bytes::i64_at(self.file.bytes, self.scalar(label, Type::S64)?, "GFF4 S64").ok()
    }

    pub fn f32(&self, label: u32) -> Option<f32> {
        bytes::f32_at(self.file.bytes, self.scalar(label, Type::F32)?, "GFF4 F32").ok()
    }

    pub fn f64(&self, label: u32) -> Option<f64> {
        bytes::f64_at(self.file.bytes, self.scalar(label, Type::F64)?, "GFF4 F64").ok()
    }

    /// A whole-number field of any width and sign, widened; a U64 past the signed range wraps. None for a field that
    /// is no whole number.
    pub fn int(&self, label: u32) -> Option<i64> {
        let Place { kind, flags, at } = self.place(self.field(label)?)?;
        if flags & (LIST | STRUCT) != 0 {
            return None;
        }
        let b = self.file.bytes();
        let what = "GFF4 integer";
        Some(match Type::of(kind)? {
            Type::U8 => i64::from(bytes::u8_at(b, at, what).ok()?),
            Type::S8 => i64::from(bytes::u8_at(b, at, what).ok()? as i8),
            Type::U16 => i64::from(bytes::u16_at(b, at, what).ok()?),
            Type::S16 => i64::from(bytes::i16_at(b, at, what).ok()?),
            Type::U32 => i64::from(bytes::u32_at(b, at, what).ok()?),
            Type::S32 => i64::from(bytes::i32_at(b, at, what).ok()?),
            Type::U64 => bytes::u64_at(b, at, what).ok()? as i64,
            Type::S64 => bytes::i64_at(b, at, what).ok()?,
            _ => return None,
        })
    }

    /// The floats of a field made of them (an F32's one, a Vector3's three, a Vector4's, Quaternion's or Color's
    /// four, a Matrix's sixteen), a generic field holding one of those with them. None for a field of another type.
    pub fn floats(&self, label: u32) -> Option<Floats> {
        let place = self.place(self.field(label)?)?;
        if place.flags & STRUCT != 0 {
            return None;
        }
        match Type::of(place.kind)?.floats() {
            0 => None,
            count => self.file.floats_at(place.at, count),
        }
    }

    pub fn vector3(&self, label: u32) -> Option<[f32; 3]> {
        let f = self.file.floats_at(self.scalar(label, Type::Vector3)?, 3)?;
        Some([f[0], f[1], f[2]])
    }

    pub fn vector4(&self, label: u32) -> Option<[f32; 4]> {
        self.file.four_floats(self.scalar(label, Type::Vector4)?)
    }

    pub fn quaternion(&self, label: u32) -> Option<[f32; 4]> {
        self.file.four_floats(self.scalar(label, Type::Quaternion)?)
    }

    pub fn color(&self, label: u32) -> Option<[f32; 4]> {
        self.file.four_floats(self.scalar(label, Type::Color)?)
    }

    pub fn matrix(&self, label: u32) -> Option<[f32; 16]> {
        Some(self.file.floats_at(self.scalar(label, Type::Matrix)?, 16)?.values)
    }

    /// A string field's text; empty for a field whose offset is null.
    pub fn string(&self, label: u32) -> Option<String> {
        self.file.string_at(self.scalar(label, Type::String)?)
    }

    /// A talk-table string field: its id and the offset of its own text.
    pub fn tlk(&self, label: u32) -> Option<TlkString> {
        let at = self.scalar(label, Type::TlkString)?;
        Some(TlkString {
            strref: self.file.u32(at)?,
            text: self.file.u32(at.checked_add(4)?)?,
        })
    }

    /// A talk-table string field's own text (a character's name in a save); empty where the field has none. The text
    /// word is 0 there, not [`NULL`]: the data's first bytes are the top struct, never a string.
    pub fn tlk_text(&self, label: u32) -> Option<String> {
        let at = self.scalar(label, Type::TlkString)?.checked_add(4)?;
        if self.file.u32(at)? == 0 {
            return Some(String::new());
        }
        self.file.string_at(at)
    }

    /// A struct field, held in place or by reference, or a generic field holding a struct. None for a null reference
    /// and for a template the file lacks.
    pub fn child(&self, label: u32) -> Option<Self> {
        let place = self.place(self.field(label)?)?;
        if place.flags & STRUCT == 0 {
            return None;
        }
        self.file.struct_at(place.kind as usize, place.at)
    }

    /// A list field's elements. None where the struct has no such field, the field is no list, its offset is null,
    /// or the count and elements run out of the bytes; an empty list that is there is `Some` and empty.
    pub fn list(&self, label: u32) -> Option<List<'f>> {
        self.list_of(self.field(label)?)
    }

    fn list_of(&self, field: &Field) -> Option<List<'f>> {
        if !field.is_list() {
            return None;
        }
        let at = self.file.follow(self.slot(field)?)?;
        let count = self.file.u32(at)? as usize;
        if count > self.file.bytes.len() {
            return None;
        }
        let flags = field.flags & !LIST;
        let stride = self.file.size_of(field.kind, flags)?;
        let first = at.checked_add(4)?;
        // The whole list lies in the bytes, so no element's place can overflow later.
        bytes::slice(self.file.bytes, first, count.checked_mul(stride)?, "GFF4 list").ok()?;
        Some(List {
            file: self.file,
            kind: field.kind,
            flags,
            first,
            count,
            stride,
        })
    }

    /// Whether the struct has a list field of the label that points at a list, empty or not.
    pub fn has_list(&self, label: u32) -> bool {
        self.field(label)
            .filter(|f| f.is_list())
            .and_then(|f| self.file.u32(self.slot(f)?))
            .is_some_and(|offset| offset != NULL)
    }

    /// A list's structs: of one template, in place or by reference, or a generic list's elements that are structs. A
    /// reference that names none is left out. Empty for a field that is no such list.
    pub fn structs(&self, label: u32) -> Vec<Self> {
        self.structs_iter(label).collect()
    }

    pub(crate) fn structs_iter(&self, label: u32) -> impl Iterator<Item = Self> + use<'f> {
        self.list(label).into_iter().flat_map(List::into_structs)
    }

    /// A list of U32 or S32 values, as 32-bit words. Empty for a field that is no such list.
    pub fn numbers(&self, label: u32) -> Vec<u32> {
        let bytes = self
            .list_bytes(label, Type::U32)
            .or_else(|| self.list_bytes(label, Type::S32))
            .unwrap_or_default();
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
            .collect()
    }

    /// A list of strings (a campaign's package list): each element a string's slot. A string that fails to read ends
    /// the list there. Empty for a field that is no such list.
    pub fn strings(&self, label: u32) -> Vec<String> {
        let Some(list) = self.list(label) else {
            return Vec::new();
        };
        if !plain_string(list.kind, list.flags & !REFERENCE) {
            return Vec::new();
        }
        (0..list.count)
            .map_while(|i| self.file.string_at(list.first + i * list.stride))
            .collect()
    }

    /// The elements of a list of numbers or vectors as the file has them, little-endian and one after another (a
    /// Vector3 in 16 bytes, its fourth float junk): a mesh's vertices and indices are such lists a megabyte long, and
    /// this copies nothing. None for a field that is no list of exactly this type held in place.
    pub fn list_bytes(&self, label: u32, element: Type) -> Option<&'f [u8]> {
        let list = self.list(label)?;
        if list.kind != element as u16 || list.flags != 0 || matches!(element, Type::String | Type::TlkString) {
            return None;
        }
        bytes::slice(self.file.bytes, list.first, list.count * list.stride, "GFF4 list").ok()
    }

    /// The floats of a list of F32. Empty for a field that is no such list.
    pub fn float_list(&self, label: u32) -> Vec<f32> {
        self.list_bytes(label, Type::F32)
            .unwrap_or_default()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect()
    }
}

/// A generic value's 8 bytes at `slot`: its type and flags, and where its value is: right after them, or with
/// `reference` at the data offset held there (a plain string never: its slot is its offset either way).
fn element(file: &File<'_>, slot: usize, reference: bool) -> Option<Place> {
    let word = file.u32(slot)?;
    let (kind, flags) = ((word & 0xFFFF) as u16, (word >> 16) as u16);
    let value = slot.checked_add(4)?;
    let at = if reference && !plain_string(kind, flags) {
        file.follow(value)?
    } else {
        value
    };
    Some(Place { kind, flags, at })
}

/// A list's elements: a count of values one after another, each of the list's type, a reference to one, or a generic
/// value naming its own.
#[derive(Clone, Copy, Debug)]
pub struct List<'f> {
    file: &'f File<'f>,
    kind: u16,
    /// The field's flags without [`LIST`].
    flags: u16,
    first: usize,
    count: usize,
    stride: usize,
}

impl<'f> List<'f> {
    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// The elements' type: a [`Type`] as its number, a template's index for a list of structs, or [`GENERIC`].
    pub fn element_kind(&self) -> u16 {
        self.kind
    }

    /// The elements' flags: [`STRUCT`], [`REFERENCE`].
    pub fn element_flags(&self) -> u16 {
        self.flags
    }

    /// The bytes one element takes in the list.
    pub fn stride(&self) -> usize {
        self.stride
    }

    fn place(&self, index: usize) -> Option<Place> {
        if index >= self.count {
            return None;
        }
        let slot = self.first + index * self.stride;
        let reference = self.flags & REFERENCE != 0;
        if self.kind == GENERIC && self.flags & STRUCT == 0 {
            return element(self.file, slot, reference);
        }
        let at = if reference && !plain_string(self.kind, self.flags & STRUCT) {
            self.file.follow(slot)?
        } else {
            slot
        };
        Some(Place {
            kind: self.kind,
            flags: self.flags & STRUCT,
            at,
        })
    }

    /// The element at an index. None past the end, for a null reference, and for a value out of the bytes.
    pub fn get(&self, index: usize) -> Option<Value<'f>> {
        let place = self.place(index)?;
        self.file.value_at(place.kind, place.flags, place.at)
    }

    /// Every element in order, a null reference or an unreadable one as `None`.
    pub fn iter(&self) -> impl Iterator<Item = Option<Value<'f>>> + '_ {
        (0..self.count).map(|i| self.get(i))
    }

    /// The elements that are structs, in order: a null reference, and a generic element that is no struct, left out.
    pub fn structs(&self) -> impl Iterator<Item = Struct<'f>> + '_ {
        self.into_structs()
    }

    fn into_structs(self) -> impl Iterator<Item = Struct<'f>> {
        (0..self.count).filter_map(move |i| {
            let place = self.place(i)?;
            if place.flags & STRUCT == 0 {
                return None;
            }
            self.file.struct_at(place.kind as usize, place.at)
        })
    }
}
