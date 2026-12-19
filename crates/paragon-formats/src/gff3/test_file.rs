//! A GFF3 V3.2 builder shared across `paragon-formats` unit tests.

use super::Type;
use super::file::{FIELD_SIZE, HEADER_SIZE, LABEL_SIZE, STRUCT_SIZE};

/// A test file's raw field: its label, its type, and its word (the value, an index or an offset).
pub(crate) type FieldOf<'a> = (&'a str, Type, u32);

/// Encodes a GFF3 V3.2 file from raw sections: `structs` are `(id, field_indices)`.
pub(crate) fn raw_file(
    magic: [u8; 8],
    structs: &[(u32, Vec<u32>)],
    fields: &[FieldOf<'_>],
    data: &[u8],
    lists: &[u8],
) -> Vec<u8> {
    let mut labels: Vec<&str> = Vec::new();
    let mut field_bytes = Vec::new();
    for (label, kind, word) in fields {
        let index = labels.iter().position(|l| l == label).unwrap_or_else(|| {
            labels.push(label);
            labels.len() - 1
        });
        field_bytes.extend_from_slice(&(*kind as u32).to_le_bytes());
        field_bytes.extend_from_slice(&(index as u32).to_le_bytes());
        field_bytes.extend_from_slice(&word.to_le_bytes());
    }
    let mut label_bytes = Vec::new();
    for label in &labels {
        let mut padded = [0u8; LABEL_SIZE];
        padded[..label.len()].copy_from_slice(label.as_bytes());
        label_bytes.extend_from_slice(&padded);
    }
    let (mut struct_bytes, mut indices) = (Vec::new(), Vec::new());
    for (id, of) in structs {
        struct_bytes.extend_from_slice(&id.to_le_bytes());
        let word = if of.len() == 1 { of[0] } else { indices.len() as u32 };
        if of.len() != 1 {
            for index in of {
                indices.extend_from_slice(&index.to_le_bytes());
            }
        }
        struct_bytes.extend_from_slice(&word.to_le_bytes());
        struct_bytes.extend_from_slice(&(of.len() as u32).to_le_bytes());
    }
    let parts: [(&[u8], usize); 6] = [
        (&struct_bytes, STRUCT_SIZE),
        (&field_bytes, FIELD_SIZE),
        (&label_bytes, LABEL_SIZE),
        (data, 1),
        (&indices, 1),
        (lists, 1),
    ];
    let mut out = magic.to_vec();
    let mut at = HEADER_SIZE;
    for (part, entry) in &parts {
        out.extend_from_slice(&(at as u32).to_le_bytes());
        out.extend_from_slice(&((part.len() / entry) as u32).to_le_bytes());
        at += part.len();
    }
    for (part, _) in &parts {
        out.extend_from_slice(part);
    }
    out
}

/// A GFF3 V3.2 made in a test: structs of fields, the field data, and the list indices.
pub(crate) struct Builder {
    file_type: [u8; 4],
    structs: Vec<(u32, Vec<u32>)>,
    fields: Vec<(String, Type, u32)>,
    data: Vec<u8>,
    lists: Vec<u8>,
}

impl Builder {
    pub(crate) fn new(file_type: [u8; 4]) -> Self {
        Self {
            file_type,
            structs: Vec::new(),
            fields: Vec::new(),
            data: Vec::new(),
            lists: Vec::new(),
        }
    }

    /// Adds a struct with id 0 and gives its index; the first is the top struct.
    pub(crate) fn add(&mut self) -> usize {
        self.add_typed(0)
    }

    /// Adds a struct with `id` and gives its index; the first is the top struct.
    pub(crate) fn add_typed(&mut self, id: u32) -> usize {
        self.structs.push((id, Vec::new()));
        self.structs.len() - 1
    }

    pub(crate) fn field(&mut self, s: usize, label: &str, kind: Type, word: u32) {
        self.fields.push((label.to_owned(), kind, word));
        let index = (self.fields.len() - 1) as u32;
        self.structs[s].1.push(index);
    }

    pub(crate) fn byte(&mut self, s: usize, label: &str, v: u8) {
        self.field(s, label, Type::Byte, u32::from(v));
    }

    pub(crate) fn word(&mut self, s: usize, label: &str, v: u16) {
        self.field(s, label, Type::Word, u32::from(v));
    }

    pub(crate) fn short(&mut self, s: usize, label: &str, v: i16) {
        self.field(s, label, Type::Short, u32::from(v as u16));
    }

    pub(crate) fn int(&mut self, s: usize, label: &str, v: i32) {
        self.field(s, label, Type::Int, v as u32);
    }

    pub(crate) fn dword(&mut self, s: usize, label: &str, v: u32) {
        self.field(s, label, Type::Dword, v);
    }

    pub(crate) fn float(&mut self, s: usize, label: &str, v: f32) {
        self.field(s, label, Type::Float, v.to_bits());
    }

    pub(crate) fn text(&mut self, s: usize, label: &str, v: &str) {
        let at = self.data.len() as u32;
        self.data.extend_from_slice(&(v.len() as u32).to_le_bytes());
        self.data.extend_from_slice(v.as_bytes());
        self.field(s, label, Type::String, at);
    }

    pub(crate) fn resref(&mut self, s: usize, label: &str, v: &str) {
        let at = self.data.len() as u32;
        self.data.push(v.len() as u8);
        self.data.extend_from_slice(v.as_bytes());
        self.field(s, label, Type::ResRef, at);
    }

    /// A localised string of a string id and no strings of its own.
    pub(crate) fn loc(&mut self, s: usize, label: &str, strref: u32) {
        let at = self.data.len() as u32;
        for word in [8, strref, 0] {
            self.data.extend_from_slice(&word.to_le_bytes());
        }
        self.field(s, label, Type::LocString, at);
    }

    pub(crate) fn child(&mut self, s: usize, label: &str, child: usize) {
        self.field(s, label, Type::Struct, child as u32);
    }

    pub(crate) fn list(&mut self, s: usize, label: &str, entries: &[usize]) {
        let at = self.lists.len() as u32;
        self.lists.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        for entry in entries {
            self.lists.extend_from_slice(&(*entry as u32).to_le_bytes());
        }
        self.field(s, label, Type::List, at);
    }

    /// A struct of a VarTable entry: its name, type and value field.
    pub(crate) fn variable(&mut self, name: &str, kind: u8, value: impl FnOnce(&mut Self, usize)) -> usize {
        let v = self.add();
        self.text(v, "Name", name);
        self.byte(v, "Type", kind);
        value(self, v);
        v
    }

    pub(crate) fn bytes(&self) -> Vec<u8> {
        let magic = [
            self.file_type[0],
            self.file_type[1],
            self.file_type[2],
            self.file_type[3],
            b'V',
            b'3',
            b'.',
            b'2',
        ];
        let fields: Vec<FieldOf<'_>> = self.fields.iter().map(|(l, k, w)| (l.as_str(), *k, *w)).collect();
        raw_file(magic, &self.structs, &fields, &self.data, &self.lists)
    }
}
