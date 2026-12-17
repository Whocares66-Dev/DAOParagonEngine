use super::{GENERIC, LIST, REFERENCE, STRUCT};

/// A value's type, as a field's type word names it where the field is no struct.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum Type {
    U8 = 0,
    S8 = 1,
    U16 = 2,
    S16 = 3,
    U32 = 4,
    S32 = 5,
    U64 = 6,
    S64 = 7,
    F32 = 8,
    F64 = 9,
    Vector3 = 10,
    Vector4 = 12,
    Quaternion = 13,
    /// UTF-16 text: the slot holds the data offset of a count of units and the units.
    String = 14,
    Color = 15,
    Matrix = 16,
    /// A talk-table string: its id, then the data offset of a text of its own (0 where it has none).
    TlkString = 17,
}

impl Type {
    /// The type a raw type word names; none for a number the game's files do not use (11, 18 and up) and for
    /// [`GENERIC`].
    pub fn of(raw: u16) -> Option<Self> {
        Some(match raw {
            0 => Self::U8,
            1 => Self::S8,
            2 => Self::U16,
            3 => Self::S16,
            4 => Self::U32,
            5 => Self::S32,
            6 => Self::U64,
            7 => Self::S64,
            8 => Self::F32,
            9 => Self::F64,
            10 => Self::Vector3,
            12 => Self::Vector4,
            13 => Self::Quaternion,
            14 => Self::String,
            15 => Self::Color,
            16 => Self::Matrix,
            17 => Self::TlkString,
            _ => return None,
        })
    }

    /// How many floats a value of the type is made of: 1 for an F32, 3 for a Vector3, 4 for a Vector4, a Quaternion
    /// or a Color, 16 for a Matrix; 0 for a type that is not floats.
    pub fn floats(self) -> usize {
        match self {
            Self::F32 => 1,
            Self::Vector3 => 3,
            Self::Vector4 | Self::Quaternion | Self::Color => 4,
            Self::Matrix => 16,
            _ => 0,
        }
    }
}

/// The bytes a value of a raw type takes where it stands by itself (a list's element, a referenced value):
/// `Gff4::GetPrimitiveSize` (0x004D92C0). A Vector3 takes 16, its fourth float junk; a talk-table string 8; whatever
/// the function does not name, the strings and the unknown types with it, takes 4.
pub fn primitive_size(raw: u16) -> usize {
    match Type::of(raw) {
        Some(Type::U8 | Type::S8) => 1,
        Some(Type::U16 | Type::S16) => 2,
        Some(Type::U64 | Type::S64 | Type::F64 | Type::TlkString) => 8,
        Some(Type::Vector3 | Type::Vector4 | Type::Quaternion | Type::Color) => 16,
        Some(Type::Matrix) => 64,
        _ => 4,
    }
}

/// A field of a template: its label, its type and flags, and where it sits in the struct.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    /// The field's numeric label (DAOLib's dev/gff4_fields.csv names them).
    pub label: u32,
    /// A [`Type`] as its number, a template's index where the flags say [`STRUCT`], or [`GENERIC`].
    pub kind: u16,
    /// [`LIST`], [`STRUCT`], [`REFERENCE`].
    pub flags: u16,
    /// The field's offset from the start of its struct.
    pub offset: u32,
}

impl Field {
    pub fn is_list(&self) -> bool {
        self.flags & LIST != 0
    }

    pub fn is_struct(&self) -> bool {
        self.flags & STRUCT != 0
    }

    pub fn is_reference(&self) -> bool {
        self.flags & REFERENCE != 0
    }

    /// Whether the field names its value's type in the value: the type [`GENERIC`] with no struct flag.
    pub fn is_generic(&self) -> bool {
        self.kind == GENERIC && !self.is_struct()
    }
}

/// A struct template: what every struct of it is laid out as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    /// The four letters as the file has them.
    pub label: [u8; 4],
    /// A struct's size in the data.
    pub size: u32,
    /// The fields in the file's order.
    pub fields: Vec<Field>,
}

impl Template {
    /// The label without its trailing spaces and NULs (`"TLK"`, `"CONV"`); empty where it is not ASCII.
    pub fn name(&self) -> &str {
        letters(&self.label)
    }

    /// `Gff4::TemplateView::FindFieldById` (0x004D5230): the field of a label by a binary search over the fields as
    /// the file orders them (the middle of `lo..=hi` probed first), so a label out of order may not be found.
    pub fn find(&self, label: u32) -> Option<&Field> {
        let (mut lo, mut hi) = (0, self.fields.len() as isize - 1);
        while lo <= hi {
            let mid = (lo + hi) / 2;
            let field = &self.fields[mid as usize];
            match label.cmp(&field.label) {
                std::cmp::Ordering::Equal => return Some(field),
                std::cmp::Ordering::Less => hi = mid - 1,
                std::cmp::Ordering::Greater => lo = mid + 1,
            }
        }
        None
    }
}

/// Four letters without their trailing spaces and NULs; empty where they are not ASCII.
pub(super) fn letters(four: &[u8; 4]) -> &str {
    let end = four.iter().rposition(|b| *b != b' ' && *b != 0).map_or(0, |i| i + 1);
    match std::str::from_utf8(&four[..end]) {
        Ok(text) if text.is_ascii() => text,
        _ => "",
    }
}
