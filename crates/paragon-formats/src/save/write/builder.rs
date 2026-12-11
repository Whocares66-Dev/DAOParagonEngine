//! Low-level GFF4 writer over static template tables.

use crate::gff4::{self, GENERIC, LIST, NULL, REFERENCE, STRUCT, Type};
use crate::save::{NO_OBJECT, labels as l};

const HEADER_SIZE: usize = 0x1C;
const TEMPLATE_BYTES: usize = 16;
const FIELD_BYTES: usize = 12;
const WORD: usize = 4;

fn is_object_id_field(label: u32) -> bool {
    matches!(
        label,
        l::OBJECT_ID
            | l::BODYBAG_ID
            | l::LOOTABLE_OBJECT
            | l::AOE_CREATOR
            | l::EFF_CREATOR
            | l::EFF_RESOURCE2
            | l::TE_TARGET_OBJECT
            | l::TE_CONDITION_OBJECT
            | l::EVENT_CALLER
            | l::EVENT_TARGET
            | l::SE_CREATOR
            | l::SE_TARGET
            | l::SELECTED
            | l::LEADER
    )
}

#[derive(Clone, Copy)]
pub(super) struct RawField {
    label: u32,
    kind: u16,
    flags: u16,
    offset: u32,
}

#[derive(Clone, Copy)]
pub(super) struct RawTemplate {
    label: [u8; 4],
    size: u32,
    first: usize,
    count: usize,
}

impl RawTemplate {
    fn fields(self, all: &'static [RawField]) -> &'static [RawField] {
        &all[self.first..self.first + self.count]
    }

    fn find(self, all: &'static [RawField], label: u32) -> Option<RawField> {
        self.fields(all).iter().copied().find(|f| f.label == label)
    }
}

pub(super) const fn rf(label: u32, kind: u16, flags: u16, offset: u32) -> RawField {
    RawField {
        label,
        kind,
        flags,
        offset,
    }
}

pub(super) const fn rt(label: [u8; 4], size: u32, first: usize, count: usize) -> RawTemplate {
    RawTemplate {
        label,
        size,
        first,
        count,
    }
}

#[derive(Clone, Copy)]
pub(super) struct Node {
    template: usize,
    /// Byte offset from the start of the file.
    at: usize,
}

pub(super) struct Builder {
    templates: &'static [RawTemplate],
    fields: &'static [RawField],
    data_start: usize,
    bytes: Vec<u8>,
}

impl Builder {
    pub(super) fn new(
        file_type: [u8; 4],
        templates: &'static [RawTemplate],
        fields: &'static [RawField],
        end_word: bool,
    ) -> Self {
        let fields_at = HEADER_SIZE + templates.len() * TEMPLATE_BYTES;
        let data_start = fields_at + fields.len() * FIELD_BYTES + usize::from(end_word) * 4;
        let mut bytes = Vec::with_capacity(data_start + 512);
        bytes.extend_from_slice(b"GFF V4.0PC  ");
        bytes.extend_from_slice(&file_type);
        bytes.extend_from_slice(b"V1.1");
        bytes.extend_from_slice(&(templates.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&(data_start as u32).to_le_bytes());
        for t in templates {
            bytes.extend_from_slice(&t.label);
            bytes.extend_from_slice(&(t.count as u32).to_le_bytes());
            let field_off = if t.count == 0 {
                NULL
            } else {
                (fields_at + t.first * FIELD_BYTES) as u32
            };
            bytes.extend_from_slice(&field_off.to_le_bytes());
            bytes.extend_from_slice(&t.size.to_le_bytes());
        }
        for f in fields {
            bytes.extend_from_slice(&f.label.to_le_bytes());
            let word = u32::from(f.kind) | (u32::from(f.flags) << 16);
            bytes.extend_from_slice(&word.to_le_bytes());
            bytes.extend_from_slice(&f.offset.to_le_bytes());
        }
        if end_word {
            bytes.extend_from_slice(&NULL.to_le_bytes());
        }
        Self {
            templates,
            fields,
            data_start,
            bytes,
        }
    }

    pub(super) fn finish(self) -> Vec<u8> {
        self.bytes
    }

    fn find(&self, n: Node, label: u32) -> Option<(RawField, usize)> {
        let f = self.templates[n.template].find(self.fields, label)?;
        Some((f, n.at + f.offset as usize))
    }

    /// Appends `len` zeroed bytes aligned to `WORD`, returning the data-relative offset.
    fn alloc_zero(&mut self, len: usize) -> u32 {
        let rem = (self.bytes.len() - self.data_start) % WORD;
        if rem != 0 {
            self.bytes.resize(self.bytes.len() + (WORD - rem), 0);
        }
        let at = self.bytes.len() - self.data_start;
        self.bytes.resize(self.bytes.len() + len, 0);
        at as u32
    }

    fn write_u32_at(&mut self, at: usize, value: u32) {
        self.bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    /// Initializes a struct at `at` the way DAOLib's `Editor::New` / `NewBlank` does: lists, references, strings and
    /// talk-table strrefs set to `NULL` (`0xFFFFFFFF`, with talk-table text word `0`), inline child structs blanked
    /// recursively, and scalar object-ID fields set to `NO_OBJECT` (`0xFFFFFFFF`).
    fn blank_in_place(&mut self, at: usize, template: usize) {
        let tmpl = self.templates[template];
        for f in tmpl.fields(self.fields) {
            let slot = at + f.offset as usize;
            let is_inline_struct = (f.flags & STRUCT) != 0 && (f.flags & (LIST | REFERENCE)) == 0;
            if is_inline_struct {
                if (f.kind as usize) < self.templates.len() {
                    self.blank_in_place(slot, f.kind as usize);
                }
            } else if (f.flags & (LIST | REFERENCE)) != 0
                || f.kind == Type::String as u16
                || f.kind == Type::TlkString as u16
            {
                self.write_u32_at(slot, NULL);
            } else if is_object_id_field(f.label) && (f.kind == Type::U32 as u16 || f.kind == Type::S32 as u16) {
                self.write_u32_at(slot, NO_OBJECT);
            }
        }
    }

    pub(super) fn new_struct(&mut self, template: usize) -> Node {
        let size = self.templates[template].size as usize;
        let off = self.alloc_zero(size);
        let at = self.data_start + off as usize;
        self.blank_in_place(at, template);
        Node { template, at }
    }

    pub(super) fn inline_child(&self, n: Node, label: u32) -> Option<Node> {
        let (f, slot) = self.find(n, label)?;
        if (f.flags & (STRUCT | LIST | REFERENCE)) != STRUCT {
            return None;
        }
        Some(Node {
            template: f.kind as usize,
            at: slot,
        })
    }

    pub(super) fn alloc_ref_child(&mut self, n: Node, label: u32) -> Option<Node> {
        let (f, slot) = self.find(n, label)?;
        if (f.flags & (STRUCT | LIST | REFERENCE)) != (STRUCT | REFERENCE) {
            return None;
        }
        let child = self.new_struct(f.kind as usize);
        let rel = (child.at - self.data_start) as u32;
        self.write_u32_at(slot, rel);
        Some(child)
    }

    /// Fills a field's entire slot with `0xFF`, marking it unset for `IsFieldUnset` / `fields::unset_aware`.
    pub(super) fn unset(&mut self, n: Node, label: u32) {
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        let size = if (f.flags & (LIST | REFERENCE)) != 0 {
            4
        } else if (f.flags & STRUCT) != 0 {
            self.templates[f.kind as usize].size as usize
        } else {
            gff4::primitive_size(f.kind)
        };
        self.bytes[slot..slot + size].fill(0xFF);
    }

    pub(super) fn put_u8(&mut self, n: Node, label: u32, value: u8) {
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if (f.flags & (LIST | STRUCT | REFERENCE)) != 0 {
            return;
        }
        if f.kind == Type::U8 as u16 || f.kind == Type::S8 as u16 {
            self.bytes[slot] = value;
        }
    }

    pub(super) fn put_i8(&mut self, n: Node, label: u32, value: i8) {
        self.put_u8(n, label, value as u8);
    }

    pub(super) fn put_bool(&mut self, n: Node, label: u32, value: bool) {
        self.put_u8(n, label, u8::from(value));
    }

    pub(super) fn put_u16(&mut self, n: Node, label: u32, value: u16) {
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if (f.flags & (LIST | STRUCT | REFERENCE)) != 0 {
            return;
        }
        if f.kind == Type::U16 as u16 || f.kind == Type::S16 as u16 {
            self.bytes[slot..slot + 2].copy_from_slice(&value.to_le_bytes());
        }
    }

    pub(super) fn put_u32(&mut self, n: Node, label: u32, value: u32) {
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if (f.flags & (LIST | STRUCT | REFERENCE)) != 0 {
            return;
        }
        if f.kind == Type::U32 as u16 || f.kind == Type::S32 as u16 {
            self.write_u32_at(slot, value);
        }
    }

    pub(super) fn put_i32(&mut self, n: Node, label: u32, value: i32) {
        self.put_u32(n, label, value as u32);
    }

    pub(super) fn put_u64(&mut self, n: Node, label: u32, value: u64) {
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if (f.flags & (LIST | STRUCT | REFERENCE)) != 0 {
            return;
        }
        if f.kind == Type::U64 as u16 || f.kind == Type::S64 as u16 {
            self.bytes[slot..slot + 8].copy_from_slice(&value.to_le_bytes());
        }
    }

    pub(super) fn put_f32(&mut self, n: Node, label: u32, value: f32) {
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if (f.flags & (LIST | STRUCT | REFERENCE)) != 0 || f.kind != Type::F32 as u16 {
            return;
        }
        self.bytes[slot..slot + 4].copy_from_slice(&value.to_le_bytes());
    }

    pub(super) fn put_vec3(&mut self, n: Node, label: u32, value: [f32; 3]) {
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if (f.flags & (LIST | STRUCT | REFERENCE)) != 0 || f.kind != Type::Vector3 as u16 {
            return;
        }
        for (i, v) in value.into_iter().enumerate() {
            self.bytes[slot + 4 * i..slot + 4 * i + 4].copy_from_slice(&v.to_le_bytes());
        }
    }

    pub(super) fn put_quat(&mut self, n: Node, label: u32, value: [f32; 4]) {
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if (f.flags & (LIST | STRUCT | REFERENCE)) != 0 || f.kind != Type::Quaternion as u16 {
            return;
        }
        for (i, v) in value.into_iter().enumerate() {
            self.bytes[slot + 4 * i..slot + 4 * i + 4].copy_from_slice(&v.to_le_bytes());
        }
    }

    fn store_string(&mut self, text: &str) -> u32 {
        if text.is_empty() {
            return NULL;
        }
        let off = self.alloc_zero(4);
        let at = self.data_start + off as usize;
        for unit in text.encode_utf16() {
            self.bytes.extend_from_slice(&unit.to_le_bytes());
        }
        self.bytes.extend_from_slice(&0u16.to_le_bytes());
        let count = (self.bytes.len() - at - 4) / 2;
        self.write_u32_at(at, count as u32);
        off
    }

    pub(super) fn put_str(&mut self, n: Node, label: u32, text: &str) {
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if (f.flags & (LIST | STRUCT)) != 0 || f.kind != Type::String as u16 {
            return;
        }
        let off = self.store_string(text);
        self.write_u32_at(slot, off);
    }

    pub(super) fn put_tlk(&mut self, n: Node, label: u32, strref: u32, own_text: Option<&str>) {
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if (f.flags & (LIST | STRUCT | REFERENCE)) != 0 || f.kind != Type::TlkString as u16 {
            return;
        }
        let text_off = match own_text {
            Some(t) if !t.is_empty() => self.store_string(t),
            _ => 0,
        };
        self.write_u32_at(slot, strref);
        self.write_u32_at(slot + 4, text_off);
    }

    pub(super) fn put_u8_list(&mut self, n: Node, label: u32, values: &[u8]) {
        if let Some(payload) = self.alloc_u8_list(n, label, values.len()) {
            payload.copy_from_slice(values);
        }
    }

    pub(super) fn put_truncated_u8_list(&mut self, n: Node, label: u32, values: &[i32]) {
        if let Some(payload) = self.alloc_u8_list(n, label, values.len()) {
            for (byte, &value) in payload.iter_mut().zip(values) {
                *byte = value as u8;
            }
        }
    }

    fn alloc_u8_list(&mut self, n: Node, label: u32, count: usize) -> Option<&mut [u8]> {
        if count == 0 {
            return None;
        }
        let (f, slot) = self.find(n, label)?;
        if (f.flags & (LIST | STRUCT | REFERENCE)) != LIST || f.kind != Type::U8 as u16 {
            return None;
        }
        let off = self.alloc_zero(4 + count);
        let at = self.data_start + off as usize;
        self.write_u32_at(at, count as u32);
        self.write_u32_at(slot, off);
        Some(&mut self.bytes[at + 4..at + 4 + count])
    }

    pub(super) fn put_u32_list(&mut self, n: Node, label: u32, values: &[u32]) {
        self.put_word_list(n, label, values.iter().copied());
    }

    pub(super) fn put_i32_list(&mut self, n: Node, label: u32, values: &[i32]) {
        self.put_word_list(n, label, values.iter().map(|&v| v as u32));
    }

    fn put_word_list(&mut self, n: Node, label: u32, values: impl ExactSizeIterator<Item = u32>) {
        let count = values.len();
        if count == 0 {
            return;
        }
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if (f.flags & (LIST | STRUCT | REFERENCE)) != LIST || (f.kind != Type::U32 as u16 && f.kind != Type::S32 as u16)
        {
            return;
        }
        let off = self.alloc_zero(4 + count * 4);
        let at = self.data_start + off as usize;
        self.write_u32_at(at, count as u32);
        for (i, v) in values.enumerate() {
            self.write_u32_at(at + 4 + 4 * i, v);
        }
        self.write_u32_at(slot, off);
    }

    pub(super) fn put_f32_list(&mut self, n: Node, label: u32, values: &[f32]) {
        if values.is_empty() {
            return;
        }
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if (f.flags & (LIST | STRUCT | REFERENCE)) != LIST || f.kind != Type::F32 as u16 {
            return;
        }
        let off = self.alloc_zero(4 + values.len() * 4);
        let at = self.data_start + off as usize;
        self.write_u32_at(at, values.len() as u32);
        for (i, &v) in values.iter().enumerate() {
            self.bytes[at + 4 + 4 * i..at + 4 + 4 * i + 4].copy_from_slice(&v.to_le_bytes());
        }
        self.write_u32_at(slot, off);
    }

    pub(super) fn put_str_list(&mut self, n: Node, label: u32, values: &[String]) {
        if values.is_empty() {
            return;
        }
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if (f.flags & (LIST | STRUCT)) != LIST || f.kind != Type::String as u16 {
            return;
        }
        let off = self.alloc_zero(4 + values.len() * 4);
        let at = self.data_start + off as usize;
        self.write_u32_at(at, values.len() as u32);
        for (i, s) in values.iter().enumerate() {
            let s_off = self.store_string(s);
            self.write_u32_at(at + 4 + 4 * i, s_off);
        }
        self.write_u32_at(slot, off);
    }

    pub(super) fn put_vec3_list(&mut self, n: Node, label: u32, values: &[[f32; 3]]) {
        if values.is_empty() {
            return;
        }
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if (f.flags & (LIST | STRUCT | REFERENCE)) != LIST || f.kind != Type::Vector3 as u16 {
            return;
        }
        let off = self.alloc_zero(4 + values.len() * 16);
        let at = self.data_start + off as usize;
        self.write_u32_at(at, values.len() as u32);
        for (i, &[x, y, z]) in values.iter().enumerate() {
            let base = at + 4 + 16 * i;
            for (j, v) in [x, y, z, 0.0f32].into_iter().enumerate() {
                self.bytes[base + 4 * j..base + 4 * j + 4].copy_from_slice(&v.to_le_bytes());
            }
        }
        self.write_u32_at(slot, off);
    }

    pub(super) fn put_quat_list(&mut self, n: Node, label: u32, values: &[[f32; 4]]) {
        if values.is_empty() {
            return;
        }
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if (f.flags & (LIST | STRUCT | REFERENCE)) != LIST || f.kind != Type::Quaternion as u16 {
            return;
        }
        let off = self.alloc_zero(4 + values.len() * 16);
        let at = self.data_start + off as usize;
        self.write_u32_at(at, values.len() as u32);
        for (i, &q) in values.iter().enumerate() {
            let base = at + 4 + 16 * i;
            for (j, v) in q.into_iter().enumerate() {
                self.bytes[base + 4 * j..base + 4 * j + 4].copy_from_slice(&v.to_le_bytes());
            }
        }
        self.write_u32_at(slot, off);
    }

    /// Allocates an inline struct list (`LIST | STRUCT`) of `count` blank elements.
    pub(super) fn alloc_struct_list(
        &mut self,
        n: Node,
        label: u32,
        count: usize,
    ) -> impl Iterator<Item = Node> + use<> {
        self.find(n, label)
            .filter(|(f, _)| count != 0 && (f.flags & (LIST | STRUCT | REFERENCE)) == (LIST | STRUCT))
            .map(|(f, slot)| {
                let template = f.kind as usize;
                let stride = self.templates[template].size as usize;
                let off = self.alloc_zero(4 + count * stride);
                let at = self.data_start + off as usize;
                self.write_u32_at(at, count as u32);
                self.write_u32_at(slot, off);
                let nodes = (0..count).map(move |i| Node {
                    template,
                    at: at + 4 + i * stride,
                });
                for node in nodes.clone() {
                    self.blank_in_place(node.at, node.template);
                }
                nodes
            })
            .into_iter()
            .flatten()
    }

    /// Writes a generic reference list. Reserve the aligned structs and table before writing any nested payloads.
    pub(super) fn write_generic_list<T>(
        &mut self,
        n: Node,
        label: u32,
        values: &[T],
        template_of: impl Fn(&T) -> usize,
        mut write: impl FnMut(&mut Self, Node, &T),
    ) {
        if values.is_empty() {
            return;
        }
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if f.kind != GENERIC || (f.flags & (LIST | STRUCT | REFERENCE)) != (LIST | REFERENCE) {
            return;
        }
        let templates = self.templates;
        let stride = |template: usize| (templates[template].size as usize).next_multiple_of(WORD);
        let struct_bytes: usize = values.iter().map(|value| stride(template_of(value))).sum();
        let off = self.alloc_zero(struct_bytes + 4 + values.len() * 8);
        let mut at = self.data_start + off as usize;
        let table = at + struct_bytes;
        self.write_u32_at(slot, (table - self.data_start) as u32);
        self.write_u32_at(table, values.len() as u32);
        for (i, value) in values.iter().enumerate() {
            let template = template_of(value);
            let entry = table + 4 + i * 8;
            let type_word = (template as u32) | (u32::from(STRUCT) << 16);
            let rel = (at - self.data_start) as u32;
            self.write_u32_at(entry, type_word);
            self.write_u32_at(entry + 4, rel);
            self.blank_in_place(at, template);
            write(self, Node { template, at }, value);
            at += stride(template);
        }
    }

    // Helpers for `Option` fields whose reader uses `fields::unset_aware`.

    pub(super) fn put_opt_unset_i32(&mut self, n: Node, label: u32, value: Option<i32>) {
        match value {
            Some(v) => self.put_i32(n, label, v),
            None => self.unset(n, label),
        }
    }

    pub(super) fn put_opt_unset_bool(&mut self, n: Node, label: u32, value: Option<bool>) {
        match value {
            Some(v) => self.put_bool(n, label, v),
            None => self.unset(n, label),
        }
    }

    pub(super) fn put_opt_unset_u8(&mut self, n: Node, label: u32, value: Option<u8>) {
        match value {
            Some(v) => self.put_u8(n, label, v),
            None => self.unset(n, label),
        }
    }

    pub(super) fn put_opt_unset_f32(&mut self, n: Node, label: u32, value: Option<f32>) {
        match value {
            Some(v) => self.put_f32(n, label, v),
            None => self.unset(n, label),
        }
    }

    pub(super) fn put_opt_unset_vec3(&mut self, n: Node, label: u32, value: Option<[f32; 3]>) {
        match value {
            Some(v) => self.put_vec3(n, label, v),
            None => self.unset(n, label),
        }
    }

    pub(super) fn put_opt_unset_str(&mut self, n: Node, label: u32, value: Option<&str>) {
        match value {
            Some(v) => self.put_str(n, label, v),
            None => self.unset(n, label),
        }
    }
}
