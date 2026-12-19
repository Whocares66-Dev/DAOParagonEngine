//! A GFF4 V4.0 for the PC made in a test, shared across `paragon-formats` unit tests: templates whose fields are laid
//! one after another, each its slot's size as [`crate::gff4`] reads it, and structs appended to the data one after
//! another, the first the top struct.

use super::{GENERIC, LIST, NULL, REFERENCE, STRUCT, Type, primitive_size};

/// A list of structs of a template, each held by reference.
pub(crate) const STRUCT_REFS: u16 = LIST | STRUCT | REFERENCE;
/// A struct of a template held by reference.
pub(crate) const STRUCT_REF: u16 = STRUCT | REFERENCE;
/// A list whose elements name their own templates, each struct held by reference (the type is [`GENERIC`]).
pub(crate) const GENERIC_REFS: u16 = LIST | REFERENCE;

pub(crate) const U8: u16 = Type::U8 as u16;
pub(crate) const S8: u16 = Type::S8 as u16;
pub(crate) const U16: u16 = Type::U16 as u16;
pub(crate) const S16: u16 = Type::S16 as u16;
pub(crate) const U32: u16 = Type::U32 as u16;
pub(crate) const S32: u16 = Type::S32 as u16;
pub(crate) const U64: u16 = Type::U64 as u16;
pub(crate) const F32: u16 = Type::F32 as u16;
pub(crate) const F64: u16 = Type::F64 as u16;
pub(crate) const VECTOR3: u16 = Type::Vector3 as u16;
pub(crate) const VECTOR4: u16 = Type::Vector4 as u16;
pub(crate) const QUATERNION: u16 = Type::Quaternion as u16;
pub(crate) const COLOR: u16 = Type::Color as u16;
pub(crate) const STRING: u16 = Type::String as u16;
pub(crate) const TLK: u16 = Type::TlkString as u16;

/// A template: its label, its fields (label, type, flags, offset) and a struct's size.
struct Shape {
    label: [u8; 4],
    fields: Vec<(u32, u16, u16, u32)>,
    size: u32,
}

/// A struct added to a [`Gff4`]: its template and its data offset.
#[derive(Clone, Copy)]
pub(crate) struct At {
    pub(crate) template: u16,
    pub(crate) offset: u32,
}

pub(crate) struct Gff4 {
    file_type: [u8; 4],
    type_version: [u8; 4],
    templates: Vec<Shape>,
    data: Vec<u8>,
}

impl Gff4 {
    pub(crate) fn new(file_type: [u8; 4], type_version: [u8; 4]) -> Self {
        Self {
            file_type,
            type_version,
            templates: Vec::new(),
            data: Vec::new(),
        }
    }

    /// Adds a template of fields `(label, type_or_template, flags)` and gives its index. A struct held in place names a
    /// template added before it.
    pub(crate) fn template(&mut self, label: [u8; 4], fields: &[(u32, u16, u16)]) -> u16 {
        let mut offset = 0;
        let mut laid = Vec::new();
        for &(field, kind, flags) in fields {
            laid.push((field, kind, flags, offset));
            offset += if flags & LIST != 0 {
                4
            } else if kind == GENERIC && flags & STRUCT == 0 {
                8
            } else if flags & REFERENCE != 0 {
                4
            } else if flags & STRUCT != 0 {
                self.templates.get(usize::from(kind)).map_or(0, |t| t.size)
            } else {
                primitive_size(kind) as u32
            };
        }
        // The exe's writer lists a template's fields by label, their slots laid first (`MakeSortedStruct` 0x00A2B720).
        laid.sort_by_key(|f| f.0);
        self.templates.push(Shape {
            label,
            fields: laid,
            size: offset,
        });
        (self.templates.len() - 1) as u16
    }

    /// Adds a struct of a template, every byte 0.
    pub(crate) fn add(&mut self, template: u16) -> At {
        let offset = self.data.len() as u32;
        let size = self.templates[usize::from(template)].size as usize;
        self.data.resize(self.data.len() + size, 0);
        At { template, offset }
    }

    /// Adds a struct of a template: numbers 0, and every list, string or non-generic reference slot set to [`NULL`],
    /// as the game's writer leaves an unset pointer slot.
    pub(crate) fn add_unset(&mut self, template: u16) -> At {
        let offset = self.data.len() as u32;
        let shape = &self.templates[usize::from(template)];
        let mut bytes = vec![0; shape.size as usize];
        for &(_, kind, flags, at) in &shape.fields {
            let pointer = flags & (LIST | REFERENCE) != 0 || (kind == STRING && flags & STRUCT == 0);
            if pointer && !(kind == GENERIC && flags & LIST == 0) {
                bytes[at as usize..at as usize + 4].copy_from_slice(&NULL.to_le_bytes());
            }
        }
        self.data.extend_from_slice(&bytes);
        At { template, offset }
    }

    fn slot(&self, at: At, label: u32) -> usize {
        let field = self.templates[usize::from(at.template)]
            .fields
            .iter()
            .find(|f| f.0 == label)
            .expect("a field of the template");
        (at.offset + field.3) as usize
    }

    fn append(&mut self, bytes: &[u8]) -> u32 {
        let offset = self.data.len() as u32;
        self.data.extend_from_slice(bytes);
        offset
    }

    /// Writes bytes at a field's slot.
    pub(crate) fn put(&mut self, at: At, label: u32, bytes: &[u8]) {
        let slot = self.slot(at, label);
        self.data[slot..slot + bytes.len()].copy_from_slice(bytes);
    }

    pub(crate) fn u8(&mut self, at: At, label: u32, value: u8) {
        self.put(at, label, &[value]);
    }

    pub(crate) fn u16(&mut self, at: At, label: u32, value: u16) {
        self.put(at, label, &value.to_le_bytes());
    }

    pub(crate) fn u32(&mut self, at: At, label: u32, value: u32) {
        self.put(at, label, &value.to_le_bytes());
    }

    pub(crate) fn i32(&mut self, at: At, label: u32, value: i32) {
        self.put(at, label, &value.to_le_bytes());
    }

    pub(crate) fn f32(&mut self, at: At, label: u32, value: f32) {
        self.put(at, label, &value.to_le_bytes());
    }

    /// Floats one after another at a field's slot (a float, a vector, a quaternion, a colour).
    pub(crate) fn floats(&mut self, at: At, label: u32, values: &[f32]) {
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.put(at, label, &bytes);
    }

    /// A word appended to the data: its data offset, for a reference to it.
    pub(crate) fn data_word(&mut self, word: u32) -> u32 {
        self.append(&word.to_le_bytes())
    }

    /// A string's UTF-16 units appended to the data; its data offset, for a slot or a list of strings.
    pub(crate) fn text(&mut self, text: &str) -> u32 {
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut bytes = (units.len() as u32).to_le_bytes().to_vec();
        bytes.extend(units.iter().flat_map(|u| u.to_le_bytes()));
        self.append(&bytes)
    }

    /// A string's units appended to the data and the slot pointed at them.
    pub(crate) fn string(&mut self, at: At, label: u32, text: &str) {
        let offset = self.text(text);
        self.u32(at, label, offset);
    }

    /// A list of strings (empty strings encoded as [`NULL`]), appended to the data and the slot pointed at it.
    pub(crate) fn string_list(&mut self, at: At, label: u32, items: &[&str]) {
        let mut offsets = Vec::with_capacity(items.len());
        for item in items {
            if item.is_empty() {
                offsets.push(NULL);
            } else {
                offsets.push(self.text(item));
            }
        }
        self.words(at, label, &offsets);
    }

    /// A talk-table string: its id and no text of its own.
    pub(crate) fn tlk(&mut self, at: At, label: u32, strref: u32) {
        let mut bytes = [0u8; 8];
        bytes[..4].copy_from_slice(&strref.to_le_bytes());
        self.put(at, label, &bytes);
    }

    /// A list of `count` elements, as their bytes, appended to the data and the slot pointed at it.
    pub(crate) fn list(&mut self, at: At, label: u32, count: u32, elements: &[u8]) {
        let mut bytes = count.to_le_bytes().to_vec();
        bytes.extend_from_slice(elements);
        let offset = self.append(&bytes);
        self.u32(at, label, offset);
    }

    /// A list of 32-bit words (numbers, string offsets, or struct offsets) appended to the data.
    pub(crate) fn words(&mut self, at: At, label: u32, words: &[u32]) {
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        self.list(at, label, words.len() as u32, &bytes);
    }

    /// A list of structs held by reference: each element its struct's data offset.
    pub(crate) fn structs(&mut self, at: At, label: u32, elements: &[At]) {
        let offsets: Vec<u32> = elements.iter().map(|e| e.offset).collect();
        self.words(at, label, &offsets);
    }

    /// A generic list of structs held by reference, each element its template and its data offset.
    pub(crate) fn generic_structs(&mut self, at: At, label: u32, elements: &[At]) {
        let words: Vec<u8> = elements
            .iter()
            .flat_map(|e| [u32::from(e.template) | (u32::from(STRUCT) << 16), e.offset])
            .flat_map(u32::to_le_bytes)
            .collect();
        self.list(at, label, elements.len() as u32, &words);
    }

    /// A list of `count` structs of a template held in place, appended to the data and the slot pointed at it,
    /// every byte of each 0: the structs.
    pub(crate) fn inline_list(&mut self, at: At, label: u32, template: u16, count: u32) -> Vec<At> {
        let offset = self.data.len() as u32;
        self.data.extend_from_slice(&count.to_le_bytes());
        let structs = (0..count).map(|_| self.add(template)).collect();
        self.u32(at, label, offset);
        structs
    }

    /// A struct held by reference: the slot holds its data offset.
    pub(crate) fn child(&mut self, at: At, label: u32, to: At) {
        self.u32(at, label, to.offset);
    }

    /// A generic field's eight bytes: its value's type and flags word, then its value or the value's data offset.
    pub(crate) fn generic_value(&mut self, at: At, label: u32, type_word: u32, word: u32) {
        let mut bytes = [0u8; 8];
        bytes[..4].copy_from_slice(&type_word.to_le_bytes());
        bytes[4..].copy_from_slice(&word.to_le_bytes());
        self.put(at, label, &bytes);
    }

    /// A generic field by reference holding a struct: its template and its data offset.
    pub(crate) fn generic(&mut self, at: At, label: u32, to: At) {
        self.generic_value(at, label, u32::from(to.template) | (u32::from(STRUCT) << 16), to.offset);
    }

    pub(crate) fn bytes(&self) -> Vec<u8> {
        const HEADER: usize = 28;
        const TEMPLATE: usize = 16;
        const FIELD: usize = 12;
        let mut fields_at = HEADER + self.templates.len() * TEMPLATE;
        let field_count: usize = self.templates.iter().map(|t| t.fields.len()).sum();
        let data_at = fields_at + field_count * FIELD;
        let mut out = Vec::new();
        out.extend_from_slice(b"GFF V4.0PC  ");
        out.extend_from_slice(&self.file_type);
        out.extend_from_slice(&self.type_version);
        out.extend_from_slice(&(self.templates.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data_at as u32).to_le_bytes());
        for t in &self.templates {
            out.extend_from_slice(&t.label);
            out.extend_from_slice(&(t.fields.len() as u32).to_le_bytes());
            out.extend_from_slice(&(fields_at as u32).to_le_bytes());
            out.extend_from_slice(&t.size.to_le_bytes());
            fields_at += t.fields.len() * FIELD;
        }
        for t in &self.templates {
            for (label, kind, flags, offset) in &t.fields {
                out.extend_from_slice(&label.to_le_bytes());
                out.extend_from_slice(&(u32::from(*kind) | (u32::from(*flags) << 16)).to_le_bytes());
                out.extend_from_slice(&offset.to_le_bytes());
            }
        }
        out.extend_from_slice(&self.data);
        out
    }
}
