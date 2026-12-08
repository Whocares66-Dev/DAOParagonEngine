use crate::{bytes, gff4};

use super::slot_word;

const GENERIC_SLOT_BYTES: usize = 8;

/// A list read as structs, keeping the index of every slot. Primitive elements
/// are skipped before decoding, since strings could otherwise allocate.
pub(crate) struct StructList<'f> {
    list: gff4::List<'f>,
    kind: Kind<'f>,
}

enum Kind<'f> {
    Struct,
    Generic(&'f [[u8; GENERIC_SLOT_BYTES]]),
    Primitive,
}

impl<'f> StructList<'f> {
    pub(crate) fn of(file: &gff4::File<'f>, s: &gff4::Struct<'f>, label: u32) -> Option<Self> {
        let list = s.list(label)?;
        let kind = if list.element_flags() & gff4::STRUCT != 0 {
            Kind::Struct
        } else if list.element_kind() == gff4::GENERIC {
            let offset = slot_word(file.bytes(), s, label)? as usize;
            let first = file.data_offset().checked_add(offset)?.checked_add(4)?;
            let len = list.len().checked_mul(GENERIC_SLOT_BYTES)?;
            let slots = bytes::slice(file.bytes(), first, len, "GFF4 generic list slots").ok()?;
            Kind::Generic(slots.as_chunks::<GENERIC_SLOT_BYTES>().0)
        } else {
            Kind::Primitive
        };
        Some(Self { list, kind })
    }

    pub(crate) fn get(&self, index: usize) -> Option<gff4::Struct<'f>> {
        match self.kind {
            Kind::Struct => {}
            Kind::Generic(slots) => {
                let slot = slots.get(index)?;
                let flags = u16::from_le_bytes([slot[2], slot[3]]);
                if flags & gff4::STRUCT == 0 {
                    return None;
                }
            }
            Kind::Primitive => return None,
        }
        match self.list.get(index)? {
            gff4::Value::Struct(s) => Some(s),
            _ => None,
        }
    }

    pub(crate) fn iter(&self) -> impl ExactSizeIterator<Item = Option<gff4::Struct<'f>>> + '_ {
        (0..self.list.len()).map(|index| self.get(index))
    }
}
