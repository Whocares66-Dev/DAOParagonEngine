//! A talk table (`.tlk`): the game's text by string id, one file of one language (and gender).
//!
//! Sources: the game's files (all 1,501 of the GOG install are GFF V4.0 of type `TLK ` and version `V0.2`; none is the
//! Huffman-coded version 0.5, which is recognised and refused); DAOLib's reading (`TalkTable.cpp` at daa5266); and the
//! exe's own search, `TlkFile::FindString` (0x004E47F0, DAODecomp `src/Resources/TlkFile.cpp`), which this follows.
//!
//! # The file
//!
//! The top struct's field 19001 is a list of structs held in place, each a slot of an open hash table: field 19002 the
//! slot's string id (a U32, [`EMPTY`] for a free slot) and field 19003 its text (a String: a data offset, [`NULL`]
//! for none). A table of no strings has a null list.
//!
//! # The search
//!
//! `FindString` starts at the slot [`hash`] of the id modulo the slot count and goes one slot on at a time, wrapping,
//! until a slot of the id (its text answered), a free slot or the start again (nothing). Every id of the install's
//! tables is found by it at its own slot. The id is read as the field's word, 0 where the slot lacks the field; the
//! text as the word's data offset to a NUL-ended text, the empty string for a null offset, and nothing where the slot
//! lacks the field: an id whose text is null is found and empty, and hides any later table's text for it. The search
//! takes the first slot of an id it meets, which differs from DAOLib's (the last of a repeated id kept); no table of
//! the install repeats an id. An id of [`EMPTY`] is found in the first free slot the search meets, with its empty
//! text, as the exe finds it.

use std::sync::Arc;

use crate::bytes::{self, ReadError};
use crate::gff4::{self, NULL, Value};

/// The top struct's list of slots.
const SLOT_LIST: u32 = 19001;
/// A slot's string id.
const SLOT_ID: u32 = 19002;
/// A slot's text.
const SLOT_TEXT: u32 = 19003;
/// The id of a free slot.
pub const EMPTY: u32 = 0xFFFF_FFFF;
/// The Huffman-coded type version, refused.
const VERSION_HUFFMAN: &str = "V0.5";

/// The exe's hash of a string id (`TlkFile::FindString` 0x004E47F0): a 32-bit integer mix, `(id << 15) + !id`, then
/// three shift-and-xor steps, the first two followed by a multiply by 5 and by 0x809, all wrapping. Its remainder by
/// the slot count is the slot the search starts at.
pub fn hash(id: u32) -> u32 {
    let mut h = (id << 15).wrapping_add(!id);
    h = ((h >> 12) ^ h).wrapping_mul(5);
    h = ((h >> 4) ^ h).wrapping_mul(0x809);
    (h >> 16) ^ h
}

/// What a slot's text field holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Text {
    /// The slot has no text field (or its word lies outside the bytes): the search answers nothing for it.
    Missing,
    /// A null offset: the empty text.
    Empty,
    /// The first unit's place in the bytes.
    At(usize),
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    id: u32,
    text: Text,
}

/// One talk table over its bytes, which it shares.
#[derive(Clone, Debug)]
pub struct Table {
    bytes: Arc<[u8]>,
    slots: Vec<Slot>,
}

impl Table {
    /// The table in `bytes`, whatever its file type and version: `CTlkTable::LoadFile` (0x004E5810) keeps the image and
    /// `TlkFile::FindString` (0x004E47F0) searches its top struct's list of slots, a file without the list finding
    /// nothing. An error for bytes that are no GFF4 and for a file with no top struct, and, a deliberate defensive
    /// difference (malformed talk tables fail safely), for the Huffman-coded version 0.5, whose texts this does not
    /// decode.
    pub fn parse(bytes: impl Into<Arc<[u8]>>) -> Result<Self, ReadError> {
        let bytes: Arc<[u8]> = bytes.into();
        let slots = {
            let file = gff4::File::parse(&bytes[..])?;
            if file.type_version() == VERSION_HUFFMAN {
                return Err(ReadError {
                    at: 16,
                    what: "a Huffman-coded talk table (TLK V0.5), which is refused",
                });
            }
            let root = file.root().ok_or(ReadError {
                at: file.data_offset(),
                what: "a talk table with no top struct",
            })?;
            match root.list(SLOT_LIST) {
                Some(list) => list.iter().map(|element| slot_of(&file, element)).collect(),
                None => Vec::new(),
            }
        };
        Ok(Self { bytes, slots })
    }

    /// How many slots the table has, free ones with them.
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Every slot's id in the file's order, a free slot's [`EMPTY`] with them.
    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.slots.iter().map(|s| s.id)
    }

    /// An id's text as `TlkFile::FindString` (0x004E47F0) finds it. None where the search meets no slot of the id,
    /// where that slot has no text field, and where its text runs out of the bytes before its NUL (the exe would read
    /// on); a table of no slots finds nothing (the exe would divide by zero).
    pub fn find_string(&self, id: u32) -> Option<String> {
        let count = u32::try_from(self.slots.len()).ok().filter(|&c| c != 0)?;
        let first = hash(id) % count;
        let mut slot = first;
        loop {
            let found = self.slots.get(slot as usize)?;
            if found.id == id {
                return self.text(found.text);
            }
            if found.id == EMPTY {
                return None;
            }
            slot = (slot + 1) % count;
            if slot == first {
                return None;
            }
        }
    }

    /// A slot's text: the units from its place to the first NUL (`Gff4::ReadStringPtrAt` 0x00456140 gives the
    /// pointer, the caller copies to the NUL).
    fn text(&self, text: Text) -> Option<String> {
        let at = match text {
            Text::Missing => return None,
            Text::Empty => return Some(String::new()),
            Text::At(at) => at,
        };
        let mut units = Vec::new();
        for pair in self.bytes.get(at..)?.as_chunks::<2>().0 {
            let unit = u16::from_le_bytes(*pair);
            if unit == 0 {
                return Some(
                    char::decode_utf16(units)
                        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                        .collect(),
                );
            }
            units.push(unit);
        }
        None
    }
}

/// A list element as a slot. Its id is the field's word, 0 where the struct lacks the field or the word lies outside
/// the bytes (the exe's `ReadDword` falls back on 0); an element that is no struct (a null reference, which no table
/// of the install has) reads as such a slot with no text.
fn slot_of(file: &gff4::File<'_>, element: Option<Value<'_>>) -> Slot {
    let Some(Value::Struct(entry)) = element else {
        return Slot {
            id: 0,
            text: Text::Missing,
        };
    };
    let word = |label: u32| {
        let field = entry.field(label)?;
        let at = entry.offset().checked_add(field.offset as usize)?;
        bytes::u32_at(file.bytes(), at, "talk table slot").ok()
    };
    let text = match word(SLOT_TEXT) {
        None => Text::Missing,
        Some(NULL) => Text::Empty,
        Some(offset) => file
            .data_offset()
            .checked_add(offset as usize)
            .and_then(|at| at.checked_add(4))
            .map_or(Text::Missing, Text::At),
    };
    Slot {
        id: word(SLOT_ID).unwrap_or(0),
        text,
    }
}

/// Encodes `(id, text)` entries into a GFF V4.0 `TLK V0.2` open-addressed hash table, with `None` written as a null
/// text offset (matching empty text).
pub fn encode(strings: &[(u32, Option<&str>)]) -> Vec<u8> {
    encode_with_slots(strings.len() + 2, strings)
}

fn encode_with_slots(slot_count: usize, strings: &[(u32, Option<&str>)]) -> Vec<u8> {
    let mut slots: Vec<(u32, Option<&str>)> = vec![(EMPTY, None); slot_count];
    for &(id, text) in strings {
        let mut at = hash(id) as usize % slot_count;
        while slots[at].0 != EMPTY {
            at = (at + 1) % slot_count;
        }
        slots[at] = (id, text);
    }
    encode_raw(&slots)
}

fn encode_raw(slots: &[(u32, Option<&str>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let words = |out: &mut Vec<u8>, values: &[u32]| {
        for v in values {
            out.extend_from_slice(&v.to_le_bytes());
        }
    };
    out.extend_from_slice(b"GFF V4.0PC  TLK V0.2");
    words(&mut out, &[2, 96]);
    out.extend_from_slice(b"TLK ");
    words(&mut out, &[1, 60, 4]);
    out.extend_from_slice(b"STRN");
    words(&mut out, &[2, 72, 8]);
    let list = (u32::from(gff4::LIST | gff4::STRUCT) << 16) | 1;
    words(&mut out, &[SLOT_LIST, list, 0]);
    words(&mut out, &[SLOT_ID, gff4::Type::U32 as u32, 0]);
    words(&mut out, &[SLOT_TEXT, gff4::Type::String as u32, 4]);
    debug_assert_eq!(out.len(), 96);
    // The top struct, the list, the texts.
    words(&mut out, &[4, slots.len() as u32]);
    let texts_at = 8 + 8 * slots.len() as u32;
    let mut texts = Vec::new();
    for (id, text) in slots {
        let offset = match text {
            None => NULL,
            Some(text) => {
                let at = texts_at + texts.len() as u32;
                let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
                texts.extend_from_slice(&(units.len() as u32).to_le_bytes());
                for u in units {
                    texts.extend_from_slice(&u.to_le_bytes());
                }
                texts.resize(texts.len().next_multiple_of(4), 0xFF);
                at
            }
        };
        words(&mut out, &[*id, offset]);
    }
    out.extend_from_slice(&texts);
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn proof_tlk_lookup_uses_the_slot_list_without_a_version_gate() {
        // CTlkTable::LoadFile (0x004E5810) stores the image. TlkFile::FindString
        // (0x004E47F0) probes field 0x4a39 without checking the TLK-specific version.
        let mut bytes = tlk_bytes(3, &[(73, Some("Found"))]);
        bytes[16..20].copy_from_slice(b"V0.3");
        let text = Table::parse(bytes).ok().and_then(|table| table.find_string(73));
        assert_eq!(text.as_deref(), Some("Found"));
    }

    /// A talk table as the game lays one out: the header, the templates `TLK ` (its list held in place) and `STRN`
    /// (an id and a text by offset), the data at 96: the top struct, the list of `slots.len()` slots each put where
    /// the game's search would put it, then the texts. A text of none is a null offset.
    pub(crate) fn tlk_bytes(slot_count: usize, strings: &[(u32, Option<&str>)]) -> Vec<u8> {
        encode_with_slots(slot_count, strings)
    }

    /// A talk table of these slots in this order.
    pub(crate) fn raw_tlk(slots: &[(u32, Option<&str>)]) -> Vec<u8> {
        encode_raw(slots)
    }

    /// The hash shall be the exe's: the slot the search starts at for an id.
    #[test]
    fn the_hash_is_the_exes_integer_mix() {
        let reference = |id: u32| {
            let a = (id << 15).wrapping_add(!id);
            let c = (a >> 12) ^ a;
            let a = c.wrapping_mul(5);
            let c = ((a >> 4) ^ a).wrapping_mul(0x809);
            (c >> 16) ^ c
        };
        for id in [0, 1, 238_912, 0x7FFF_FFFF, EMPTY] {
            assert_eq!(hash(id), reference(id));
        }
        assert_ne!(hash(1), hash(2));
    }

    /// An id shall be found from its hash's slot on, past slots of other ids, and its text answered; an id the table
    /// lacks shall be found nowhere.
    #[test]
    fn an_id_is_found_from_its_hashs_slot_and_an_absent_id_is_not() {
        let mut strings: Vec<(u32, Option<&str>)> = (0..12).map(|i| (1000 + i, Some("text"))).collect();
        strings[3].1 = Some("three");
        let t = Table::parse(tlk_bytes(16, &strings)).unwrap();
        assert_eq!(t.len(), 16);
        assert_eq!(t.find_string(1003).as_deref(), Some("three"));
        for (id, _) in &strings {
            assert!(t.find_string(*id).is_some(), "{id}");
        }
        assert_eq!(t.find_string(5), None);
    }

    /// An id whose text is a null offset shall be found with the empty text, not passed over.
    #[test]
    fn an_id_with_a_null_text_is_found_empty() {
        let t = Table::parse(tlk_bytes(4, &[(7, None), (8, Some("eight"))])).unwrap();
        assert_eq!(t.find_string(7).as_deref(), Some(""));
        assert_eq!(t.find_string(8).as_deref(), Some("eight"));
    }

    /// The search shall stop at the first free slot it meets: an id placed beyond a free slot from its hash's slot
    /// is not found, and of two slots of one id the first the search meets answers.
    #[test]
    fn the_search_stops_at_a_free_slot_and_takes_the_first_slot_of_an_id() {
        let id = 42;
        let start = hash(id) as usize % 4;
        let mut slots: Vec<(u32, Option<&str>)> = vec![(EMPTY, None); 4];
        slots[(start + 1) % 4] = (id, Some("beyond"));
        let t = Table::parse(raw_tlk(&slots)).unwrap();
        assert_eq!(t.find_string(id), None);
        slots[start] = (id, Some("first"));
        let t = Table::parse(raw_tlk(&slots)).unwrap();
        assert_eq!(t.find_string(id).as_deref(), Some("first"));
    }

    /// A table with no free slot shall be searched whole, once round.
    #[test]
    fn a_full_table_is_searched_once_round() {
        let t = Table::parse(tlk_bytes(3, &[(1, Some("a")), (2, Some("b")), (3, Some("c"))])).unwrap();
        assert_eq!(t.find_string(2).as_deref(), Some("b"));
        assert_eq!(t.find_string(4), None);
    }

    /// An id of 0xFFFFFFFF shall be found in the first free slot the search meets, empty, as the exe finds it.
    #[test]
    fn the_free_slots_id_finds_a_free_slot() {
        let t = Table::parse(tlk_bytes(4, &[(1, Some("a"))])).unwrap();
        assert_eq!(t.find_string(EMPTY).as_deref(), Some(""));
        assert_eq!(t.ids().filter(|&i| i == EMPTY).count(), 3);
    }

    /// A table of no strings, its list null, shall find nothing.
    #[test]
    fn a_table_of_no_strings_finds_nothing() {
        let mut bytes = tlk_bytes(1, &[]);
        bytes[96..100].copy_from_slice(&NULL.to_le_bytes());
        let t = Table::parse(bytes).unwrap();
        assert!(t.is_empty());
        assert_eq!(t.find_string(0), None);
    }

    /// The reader shall search a file of another type as the exe does (0x004E47F0), refuse the Huffman-coded version
    /// 0.5 and bytes cut short, and find nothing, with no panic, for a text whose offset runs past the bytes.
    #[test]
    fn another_type_version_05_or_a_cut_file_is_refused_and_a_text_past_the_end_is_nothing() {
        let good = tlk_bytes(2, &[(9, Some("nine"))]);
        let mut other = good.clone();
        other[12..16].copy_from_slice(b"G2DA");
        assert_eq!(Table::parse(other).unwrap().find_string(9).as_deref(), Some("nine"));
        let mut huffman = good.clone();
        huffman[16..20].copy_from_slice(b"V0.5");
        assert_eq!(Table::parse(huffman).err().map(|e| e.at), Some(16));
        assert!(Table::parse(good[..40].to_vec()).is_err());
        // Every text offset made to point far past the end.
        let t = Table::parse(good.clone()).unwrap();
        let mut far = good;
        for slot in 0..t.len() {
            let at = 96 + 8 + 8 * slot + 4;
            if far[at..at + 4] != NULL.to_le_bytes() {
                far[at..at + 4].copy_from_slice(&0x7FFF_0000u32.to_le_bytes());
            }
        }
        let t = Table::parse(far).unwrap();
        assert_eq!(t.find_string(9), None);
    }
}
