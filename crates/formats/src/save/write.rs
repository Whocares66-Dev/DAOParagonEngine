//! Writing a saved game (`.das`, GFF4 type `SAVE`) and its metadata (`.das.met`, GFF4 type `SVMT`).
//!
//! Sources: DAOLib's `SavegameWrite.cpp`, `SavegameBlank.cpp`, `SaveMeta.cpp`, `generated/SaveTemplates.h` and
//! `generated/SaveMetaTemplates.h`, and the engine's own save writer (`dev/SAVE_WRITER.md`).
//!
//! # Layout
//!
//! A `.das` file is a GFF4 V4.0 PC file of type `"SAVE"` version `"V1.1"` with the engine's 78 struct templates and
//! 700 fields, followed by a closing `0xFFFF_FFFF` word and then the data block starting with the top struct (template
//! 0). A `.das.met` file is a GFF4 V4.0 PC file of type `"SVMT"` version `"V1.1"` with 1 struct template and 12 fields
//! and no closing `0xFFFF_FFFF` word (data starts at offset `0xBC`).
//!
//! Every `Option` field whose reader checks `IsFieldUnset` (every byte of the slot `0xFF`) is written as `0xFF` bytes
//! when `None` so that [`Save::parse`] reads it back as `None`.

use super::area::{SavedAoe, SavedArea, SavedSound, SavedStore, SavedWaypoint};
use super::campaign::{SavedBark, SavedCampaign};
use super::creature::{Quickslot, SavedAppearance, SavedCreature, SavedPortrait, SavedTacticEntry, SavedTactics, Stat};
use super::effect::{DataArrays, SavedCommand, SavedEffect, SavedSubaction};
use super::events::{SavedEvent, SavedScriptEvent};
use super::item::SavedItem;
use super::journal::{SavedJournalGroup, SavedPlot, SavedQuest};
use super::labels as l;
use super::meta::{ADD_IN_LANGUAGES, Meta, SavedAddIn};
use super::party::{SavedParty, SavedStoredItem};
use super::placeable::SavedPlaceable;
use super::story::{StoryEvent, StoryItem, StoryLevelUp, StorySoFar};
use super::trigger::SavedTrigger;
use super::variables::{Var, VarValue};
use super::world_map::SavedWorldMapMap;
use super::{NO_OBJECT, Save};
use crate::gff4::{self, GENERIC, LIST, NULL, REFERENCE, STRUCT, Type};

/// The game build number written into a blank save (`1.05.13263`), above `IsSupportedVersion`'s minimum of 8183.
pub const DEFAULT_BUILD_NUMBER: i32 = 13263;
/// The internal save version written into a blank save (`SaveVersionInternal`), required to be `>= 0`.
pub const DEFAULT_SAVE_VERSION: i32 = 1;

/// Unmodeled `GME1` field `SavegameEffectResource2` (16625); the engine's effect constructor defaults it to `-1`.
const EFF_RESOURCE2: u32 = 16625;

const HEADER_SIZE: usize = 0x1C;
const TEMPLATE_BYTES: usize = 16;
const FIELD_BYTES: usize = 12;
const WORD: usize = 4;

// Template indices in `SAVE_TEMPLATES`.
const TMPL_SVI1: usize = 1;
const TMPL_SVF1: usize = 2;
const TMPL_SVS1: usize = 3;
const TMPL_SVO1: usize = 4;
const TMPL_SVR1: usize = 5;
const TMPL_SMPL: usize = 28;
const TMPL_ATTR: usize = 29;
const TMPL_DPLT: usize = 30;
const TMPL_TRGR: usize = 35;
const TMPL_TRTP: usize = 36;
const TMPL_TRAT: usize = 37;
const TMPL_TRAR: usize = 38;
const TMPL_TRAV: usize = 40;
const TMPL_TRAM: usize = 41;
const TMPL_ARE1: usize = 45;
const TMPL_EBAS: usize = 63;
const TMPL_ESCR: usize = 65;

/// The quick bars' list labels, indexed by bar (`0..5`).
const QUICKBARS: [u32; 5] = [
    l::QUICKSLOTS,
    l::QUICKSLOTS_1,
    l::QUICKSLOTS_2,
    l::QUICKSLOTS_3,
    l::QUICKSLOTS_4,
];

#[derive(Clone, Copy)]
struct RawField {
    label: u32,
    kind: u16,
    flags: u16,
    offset: u32,
}

#[derive(Clone, Copy)]
struct RawTemplate {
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

/// Builds a blank `.das` save matching DAOLib's `savegame::Blank()`: all 78 templates, a blank top struct, and `VERS`
/// set to [`DEFAULT_BUILD_NUMBER`] and [`DEFAULT_SAVE_VERSION`].
pub fn blank() -> Vec<u8> {
    let mut b = Builder::new(*b"SAVE", &SAVE_TEMPLATES, &SAVE_FIELDS, true);
    let top = b.new_struct(0);
    if let Some(vers) = b.inline_child(top, l::VERSION) {
        b.put_i32(vers, l::BUILD_NUMBER, DEFAULT_BUILD_NUMBER);
        b.put_i32(vers, l::SAVE_VERSION, DEFAULT_SAVE_VERSION);
    }
    b.finish()
}

/// Builds a blank `.das.met` metadata file matching DAOLib's `SaveMeta::Blank()`: the `SVMT` template with
/// `modules = "single player;"` and `module_overrides = "SP;"`, and all other fields empty or `0`.
pub fn blank_metadata() -> Vec<u8> {
    let meta = Meta {
        modules: "single player;".to_owned(),
        module_overrides: "SP;".to_owned(),
        ..Meta::default()
    };
    write_metadata(&meta)
}

/// Writes a `.das.met` GFF4 metadata file (`SVMT` `V1.1`) from `meta`.
pub fn write_metadata(meta: &Meta) -> Vec<u8> {
    let mut b = Builder::new(*b"SVMT", &META_TEMPLATES, &META_FIELDS, false);
    let root = b.new_struct(0);
    b.put_str(root, l::META_STORY, &meta.story);
    b.put_str(root, l::META_AREA, &meta.area);
    b.put_i32(root, l::META_TIME_PLAYED, meta.seconds_played);
    b.put_i32(root, l::META_LEVEL, meta.level);
    b.put_i32(root, l::META_CLASS, meta.class);
    b.put_i32(root, l::META_GENDER, meta.gender);
    b.put_i32(root, l::META_RACE, meta.race);
    b.put_i32(root, l::META_BACKGROUND, meta.background);
    b.put_str(root, l::META_CHARACTER, &meta.character);
    b.put_str(root, l::META_NAME, &meta.name);
    b.put_str(root, l::META_MODULES, &meta.modules);
    b.put_str(root, l::META_MODULE_OVERRIDES, &meta.module_overrides);
    b.finish()
}

/// Writes a `.das` GFF4 saved game (`SAVE` `V1.1`) from `save` using the engine's 78 templates.
pub fn write_save(save: &Save) -> Vec<u8> {
    let mut b = Builder::new(*b"SAVE", &SAVE_TEMPLATES, &SAVE_FIELDS, true);
    let top = b.new_struct(0);
    write_top(&mut b, top, save);
    b.finish()
}

// ---------------------------------------------------------------------------
// Low-level GFF4 builder over a static template table
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Node {
    template: usize,
    /// Byte offset from the start of the file.
    at: usize,
}

struct Builder {
    templates: &'static [RawTemplate],
    fields: &'static [RawField],
    data_start: usize,
    bytes: Vec<u8>,
}

impl Builder {
    fn new(file_type: [u8; 4], templates: &'static [RawTemplate], fields: &'static [RawField], end_word: bool) -> Self {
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

    fn finish(self) -> Vec<u8> {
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
    /// recursively, and scalar `OBJECT_ID` set to `-1`.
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
            } else if f.label == l::OBJECT_ID && (f.kind == Type::U32 as u16 || f.kind == Type::S32 as u16) {
                self.write_u32_at(slot, NO_OBJECT);
            }
        }
    }

    fn new_struct(&mut self, template: usize) -> Node {
        let size = self.templates[template].size as usize;
        let off = self.alloc_zero(size);
        let at = self.data_start + off as usize;
        self.blank_in_place(at, template);
        Node { template, at }
    }

    fn inline_child(&self, n: Node, label: u32) -> Option<Node> {
        let (f, slot) = self.find(n, label)?;
        if (f.flags & (STRUCT | LIST | REFERENCE)) != STRUCT {
            return None;
        }
        Some(Node {
            template: f.kind as usize,
            at: slot,
        })
    }

    fn alloc_ref_child(&mut self, n: Node, label: u32) -> Option<Node> {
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
    fn unset(&mut self, n: Node, label: u32) {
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

    fn put_u8(&mut self, n: Node, label: u32, value: u8) {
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

    fn put_i8(&mut self, n: Node, label: u32, value: i8) {
        self.put_u8(n, label, value as u8);
    }

    fn put_bool(&mut self, n: Node, label: u32, value: bool) {
        self.put_u8(n, label, u8::from(value));
    }

    fn put_u16(&mut self, n: Node, label: u32, value: u16) {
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

    fn put_u32(&mut self, n: Node, label: u32, value: u32) {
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

    fn put_i32(&mut self, n: Node, label: u32, value: i32) {
        self.put_u32(n, label, value as u32);
    }

    fn put_u64(&mut self, n: Node, label: u32, value: u64) {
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

    fn put_f32(&mut self, n: Node, label: u32, value: f32) {
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if (f.flags & (LIST | STRUCT | REFERENCE)) != 0 || f.kind != Type::F32 as u16 {
            return;
        }
        self.bytes[slot..slot + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn put_vec3(&mut self, n: Node, label: u32, value: [f32; 3]) {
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

    fn put_quat(&mut self, n: Node, label: u32, value: [f32; 4]) {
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
        let units: Vec<u16> = text.encode_utf16().collect();
        let count = units.len() + 1;
        let off = self.alloc_zero(4 + count * 2);
        let at = self.data_start + off as usize;
        self.write_u32_at(at, count as u32);
        for (i, unit) in units.into_iter().enumerate() {
            let pos = at + 4 + 2 * i;
            self.bytes[pos..pos + 2].copy_from_slice(&unit.to_le_bytes());
        }
        off
    }

    fn put_str(&mut self, n: Node, label: u32, text: &str) {
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if (f.flags & (LIST | STRUCT)) != 0 || f.kind != Type::String as u16 {
            return;
        }
        let off = self.store_string(text);
        self.write_u32_at(slot, off);
    }

    fn put_tlk(&mut self, n: Node, label: u32, strref: u32, own_text: Option<&str>) {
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

    fn put_u8_list(&mut self, n: Node, label: u32, values: &[u8]) {
        if values.is_empty() {
            return;
        }
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if (f.flags & (LIST | STRUCT | REFERENCE)) != LIST || f.kind != Type::U8 as u16 {
            return;
        }
        let off = self.alloc_zero(4 + values.len());
        let at = self.data_start + off as usize;
        self.write_u32_at(at, values.len() as u32);
        self.bytes[at + 4..at + 4 + values.len()].copy_from_slice(values);
        self.write_u32_at(slot, off);
    }

    fn put_u32_list(&mut self, n: Node, label: u32, values: &[u32]) {
        if values.is_empty() {
            return;
        }
        let Some((f, slot)) = self.find(n, label) else {
            return;
        };
        if (f.flags & (LIST | STRUCT | REFERENCE)) != LIST || (f.kind != Type::U32 as u16 && f.kind != Type::S32 as u16)
        {
            return;
        }
        let off = self.alloc_zero(4 + values.len() * 4);
        let at = self.data_start + off as usize;
        self.write_u32_at(at, values.len() as u32);
        for (i, &v) in values.iter().enumerate() {
            self.write_u32_at(at + 4 + 4 * i, v);
        }
        self.write_u32_at(slot, off);
    }

    fn put_i32_list(&mut self, n: Node, label: u32, values: &[i32]) {
        if values.is_empty() {
            return;
        }
        let words: Vec<u32> = values.iter().map(|&v| v as u32).collect();
        self.put_u32_list(n, label, &words);
    }

    fn put_f32_list(&mut self, n: Node, label: u32, values: &[f32]) {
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

    fn put_str_list(&mut self, n: Node, label: u32, values: &[String]) {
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

    fn put_vec3_list(&mut self, n: Node, label: u32, values: &[[f32; 3]]) {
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

    fn put_quat_list(&mut self, n: Node, label: u32, values: &[[f32; 4]]) {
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
    fn alloc_struct_list(&mut self, n: Node, label: u32, count: usize) -> Vec<Node> {
        if count == 0 {
            return Vec::new();
        }
        let Some((f, slot)) = self.find(n, label) else {
            return Vec::new();
        };
        if (f.flags & (LIST | STRUCT | REFERENCE)) != (LIST | STRUCT) {
            return Vec::new();
        }
        let template = f.kind as usize;
        let stride = self.templates[template].size as usize;
        let off = self.alloc_zero(4 + count * stride);
        let at = self.data_start + off as usize;
        self.write_u32_at(at, count as u32);
        self.write_u32_at(slot, off);
        let mut nodes = Vec::with_capacity(count);
        for i in 0..count {
            let elem_at = at + 4 + i * stride;
            self.blank_in_place(elem_at, template);
            nodes.push(Node { template, at: elem_at });
        }
        nodes
    }

    /// Allocates a generic reference list (`GENERIC`, `LIST | REFERENCE`) with each element's template given by
    /// `templates`.
    fn alloc_generic_list(&mut self, n: Node, label: u32, templates: &[usize]) -> Vec<Node> {
        if templates.is_empty() {
            return Vec::new();
        }
        let Some((f, slot)) = self.find(n, label) else {
            return Vec::new();
        };
        if f.kind != GENERIC || (f.flags & (LIST | STRUCT | REFERENCE)) != (LIST | REFERENCE) {
            return Vec::new();
        }
        let mut nodes = Vec::with_capacity(templates.len());
        for &tmpl in templates {
            nodes.push(self.new_struct(tmpl));
        }
        let off = self.alloc_zero(4 + nodes.len() * 8);
        let at = self.data_start + off as usize;
        self.write_u32_at(at, nodes.len() as u32);
        for (i, node) in nodes.iter().enumerate() {
            let entry = at + 4 + i * 8;
            let type_word = (node.template as u32) | (u32::from(STRUCT) << 16);
            let rel = (node.at - self.data_start) as u32;
            self.write_u32_at(entry, type_word);
            self.write_u32_at(entry + 4, rel);
        }
        self.write_u32_at(slot, off);
        nodes
    }

    // Helpers for `Option` fields whose reader uses `fields::unset_aware`.

    fn put_opt_unset_i32(&mut self, n: Node, label: u32, value: Option<i32>) {
        match value {
            Some(v) => self.put_i32(n, label, v),
            None => self.unset(n, label),
        }
    }

    fn put_opt_unset_bool(&mut self, n: Node, label: u32, value: Option<bool>) {
        match value {
            Some(v) => self.put_bool(n, label, v),
            None => self.unset(n, label),
        }
    }

    fn put_opt_unset_u8(&mut self, n: Node, label: u32, value: Option<u8>) {
        match value {
            Some(v) => self.put_u8(n, label, v),
            None => self.unset(n, label),
        }
    }

    fn put_opt_unset_f32(&mut self, n: Node, label: u32, value: Option<f32>) {
        match value {
            Some(v) => self.put_f32(n, label, v),
            None => self.unset(n, label),
        }
    }

    fn put_opt_unset_vec3(&mut self, n: Node, label: u32, value: Option<[f32; 3]>) {
        match value {
            Some(v) => self.put_vec3(n, label, v),
            None => self.unset(n, label),
        }
    }

    fn put_opt_unset_str(&mut self, n: Node, label: u32, value: Option<&str>) {
        match value {
            Some(v) => self.put_str(n, label, v),
            None => self.unset(n, label),
        }
    }
}

// ---------------------------------------------------------------------------
// Struct writers, mirroring `crates/formats/src/save/` and DAOLib's `SavegameWrite.cpp`
// ---------------------------------------------------------------------------

fn write_top(b: &mut Builder, top: Node, save: &Save) {
    if let Some(camp) = b.inline_child(top, l::CAMPAIGN) {
        write_campaign(b, camp, &save.campaign);
    }
    let area_templates = vec![TMPL_ARE1; save.areas.len()];
    let area_nodes = b.alloc_generic_list(top, l::AREA_LIST, &area_templates);
    for (node, area) in area_nodes.into_iter().zip(&save.areas) {
        write_area(b, node, area);
    }
    if let Some(plyr) = b.inline_child(top, l::PLAYERCHAR) {
        if let Some(hero) = &save.hero
            && let Some(h) = b.alloc_ref_child(plyr, l::PLAYER_CHAR)
        {
            write_creature(b, h, hero);
        }
        if let Some(zoom) = save.map_zoom {
            b.put_f32(plyr, l::MAP_ZOOM, zoom);
        }
        if let Some(legend) = save.map_legend {
            b.put_bool(plyr, l::MAP_LEGEND, legend);
        }
        b.put_i32(plyr, l::TIME_PLAYED, save.seconds_played);
    }
    if let Some(party) = &save.party
        && let Some(prty) = b.inline_child(top, l::PARTY_LIST)
    {
        write_party(b, prty, party);
    }
    if let Some(vers) = b.inline_child(top, l::VERSION) {
        b.put_bool(vers, l::CHEAT_USED, save.version.cheat_used);
        b.put_i32(vers, l::BUILD_NUMBER, save.version.build);
        b.put_i32(vers, l::SAVE_VERSION, save.version.save_version);
    }
    if let Some(gmst) = b.inline_child(top, l::GAME_STATE) {
        b.put_opt_unset_i32(gmst, l::EFFECT_STARTING_ID, save.next_effect_id);
        if let Some(aims) = b.inline_child(gmst, l::AI_MASTER) {
            write_events(b, aims, &save.events);
        }
        if let Some(timer) = b.inline_child(gmst, l::WORLD_TIMER) {
            b.put_i32(timer, l::WORLD_DAY, save.world_timer.0);
            b.put_i32(timer, l::WORLD_TIME, save.world_timer.1);
        }
    }
    write_add_ins(b, top, &save.add_ins);
    if let Some(ssf) = b.inline_child(top, l::STORY_SO_FAR) {
        write_story(b, ssf, &save.story);
    }
    let pool_nodes = b.alloc_struct_list(top, l::WORLD_DATABASE, save.id_pools.len());
    for (node, &(group, last_id)) in pool_nodes.into_iter().zip(&save.id_pools) {
        b.put_u32(node, l::WD_GROUP, group);
        b.put_u32(node, l::WD_LAST_ID, last_id);
    }
}

fn write_add_ins(b: &mut Builder, top: Node, add_ins: &[SavedAddIn]) {
    let nodes = b.alloc_struct_list(top, l::ADD_INS_LIST, add_ins.len());
    for (node, add_in) in nodes.into_iter().zip(add_ins) {
        b.put_str(node, l::ADD_IN_UID, &add_in.uid);
        for (i, name) in add_in.names.iter().take(ADD_IN_LANGUAGES).enumerate() {
            b.put_str(node, l::ADD_IN_FIRST_NAME + i as u32, name);
        }
    }
}

fn write_story(b: &mut Builder, ssf: Node, story: &StorySoFar) {
    let ev_nodes = b.alloc_struct_list(ssf, l::SSF_EVENT_LIST, story.events.len());
    for (node, ev) in ev_nodes.into_iter().zip(&story.events) {
        write_story_event(b, node, ev);
    }
    let lu_nodes = b.alloc_struct_list(ssf, l::SSF_LEVEL_UP_LIST, story.level_ups.len());
    for (node, lu) in lu_nodes.into_iter().zip(&story.level_ups) {
        write_story_level_up(b, node, lu);
    }
}

fn write_story_event(b: &mut Builder, n: Node, ev: &StoryEvent) {
    b.put_u32(n, l::SSF_EVENT_ID, ev.id);
    b.put_u32(n, l::SSF_GAME_TIME, ev.play_time);
    b.put_u64(n, l::SSF_UTC, ev.logged_at);
    b.put_str(n, l::SSF_SCREENSHOT, &ev.screenshot);
}

fn write_story_level_up(b: &mut Builder, n: Node, lu: &StoryLevelUp) {
    b.put_u32(n, l::SSF_EVENT_ID, lu.id);
    b.put_u32(n, l::SSF_GAME_TIME, lu.play_time);
    b.put_u64(n, l::SSF_UTC, lu.logged_at);
    b.put_str(n, l::SSF_AREA, &lu.area);
    b.put_i32(n, l::SSF_LEVEL, lu.level);
    b.put_i32(n, l::SSF_MONEY, lu.money);
    b.put_i32(n, l::SSF_CURRENT_HEALTH, lu.current_health);
    b.put_i32(n, l::SSF_TOTAL_HEALTH, lu.total_health);
    b.put_i32(n, l::SSF_CURRENT_STAMINA, lu.current_stamina);
    b.put_i32(n, l::SSF_TOTAL_STAMINA, lu.total_stamina);
    b.put_i32(n, l::SSF_CURRENT_XP, lu.current_xp);
    b.put_u32_list(n, l::SSF_SPELL_LIST, &lu.spells);
    b.put_u32_list(n, l::SSF_TALENT_LIST, &lu.talents);
    b.put_u32_list(n, l::SSF_SKILL_LIST, &lu.skills);
    let attr_nodes = b.alloc_struct_list(n, l::SSF_ATTRIBUTE_LIST, lu.attributes.len());
    for (node, &(base, modifier)) in attr_nodes.into_iter().zip(&lu.attributes) {
        b.put_i32(node, l::SSF_ATTRIBUTE_BASE, base);
        b.put_i32(node, l::SSF_ATTRIBUTE_MODIFIER, modifier);
    }
    let eq_nodes = b.alloc_struct_list(n, l::SSF_EQUIPMENT_LIST, lu.equipment.len());
    for (node, item) in eq_nodes.into_iter().zip(&lu.equipment) {
        write_story_item(b, node, item);
    }
}

fn write_story_item(b: &mut Builder, n: Node, item: &StoryItem) {
    b.put_u32(n, l::SSF_EQUIPMENT_SLOT_ID, item.slot);
    b.put_str(n, l::SSF_EQUIPMENT_RESREF, &item.resref);
    b.put_i32(n, l::SSF_EQUIPMENT_STACK_SIZE, item.stack);
    let prop_nodes = b.alloc_struct_list(n, l::SSF_ITEM_DATA, item.properties.len());
    for (node, &(prop, power)) in prop_nodes.into_iter().zip(&item.properties) {
        b.put_u32(node, l::SSF_ITEM_PROPERTY, prop);
        b.put_u32(node, l::SSF_ITEM_POWER, power);
    }
}

fn write_variables(b: &mut Builder, n: Node, vars: &[Var]) {
    let templates: Vec<usize> = vars
        .iter()
        .map(|v| match v.value {
            VarValue::Int(_) => TMPL_SVI1,
            VarValue::Float(_) => TMPL_SVF1,
            VarValue::Text(_) => TMPL_SVS1,
            VarValue::Object(_) => TMPL_SVO1,
            VarValue::Resource(_) => TMPL_SVR1,
        })
        .collect();
    let nodes = b.alloc_generic_list(n, l::VARIABLES, &templates);
    for (node, var) in nodes.into_iter().zip(vars) {
        b.put_str(node, l::VAR_NAME, &var.name);
        match &var.value {
            VarValue::Int(v) => b.put_i32(node, l::VAR_VALUE, *v),
            VarValue::Float(v) => b.put_f32(node, l::VAR_VALUE, *v),
            VarValue::Text(v) | VarValue::Resource(v) => b.put_str(node, l::VAR_VALUE, v),
            VarValue::Object(v) => b.put_u32(node, l::VAR_VALUE, *v),
        }
    }
}

fn write_data_arrays(b: &mut Builder, n: Node, data: &DataArrays) {
    b.put_i32_list(n, l::ARR_INT, &data.ints);
    b.put_f32_list(n, l::ARR_FLOAT, &data.floats);
    if !data.bools.is_empty() {
        let bools: Vec<u8> = data.bools.iter().map(|&v| v as u8).collect();
        b.put_u8_list(n, l::ARR_BOOL, &bools);
    }
    b.put_u32_list(n, l::ARR_OID, &data.objects);
    b.put_str_list(n, l::ARR_STRING, &data.strings);
    b.put_vec3_list(n, l::ARR_VECTOR, &data.vectors);
    b.put_quat_list(n, l::ARR_QUATERNION, &data.quaternions);
}

fn write_effects(b: &mut Builder, n: Node, effects: &[SavedEffect]) {
    let nodes = b.alloc_struct_list(n, l::EFFECT_LIST, effects.len());
    for (node, eff) in nodes.into_iter().zip(effects) {
        b.put_i32(node, l::EFF_ID, eff.id);
        b.put_i32(node, l::EFF_TYPE, eff.kind);
        b.put_i32(node, l::EFF_DURATION_TYPE, eff.duration_type);
        b.put_i32(node, l::EFF_DURATION, eff.duration_ms);
        b.put_i32(node, l::EFF_TIME_INDEX, eff.elapsed_ms);
        b.put_i32(node, l::EFF_ANIMATION, eff.animation);
        if let Some(p) = eff.saved_priority {
            b.put_i32(node, l::EFF_PRIORITY, p);
        }
        b.put_u32(node, l::EFF_CREATOR, eff.creator);
        b.put_i32(node, l::EFF_ABILITY, eff.ability);
        if let Some(eng) = b.inline_child(node, l::EFF_ENGINE_DATA) {
            write_data_arrays(b, eng, &eff.engine);
        }
        b.put_i32(node, EFF_RESOURCE2, -1);
        b.put_opt_unset_i32(node, l::EFF_FLAGS, eff.flags);
        if let Some(d) = b.inline_child(node, l::EFF_DATAARRAY) {
            write_data_arrays(b, d, &eff.data);
        }
    }
}

fn write_command(b: &mut Builder, n: Node, cmd: &SavedCommand) {
    b.put_u8(n, l::CMD_COMMAND_ID, cmd.kind);
    b.put_bool(n, l::CMD_STATIC, cmd.is_static);
    if let Some(d) = b.inline_child(n, l::CMD_DATA) {
        write_data_arrays(b, d, &cmd.data);
    }
    b.put_bool(n, l::CMD_PLAYER_ISSUED, cmd.player_issued);
}

fn write_commands(b: &mut Builder, n: Node, commands: &[SavedCommand]) {
    let nodes = b.alloc_struct_list(n, l::COMMAND_LIST, commands.len());
    for (node, cmd) in nodes.into_iter().zip(commands) {
        write_command(b, node, cmd);
    }
}

fn write_action_queue(b: &mut Builder, n: Node, current: Option<&SavedCommand>, subactions: Option<&[SavedSubaction]>) {
    let Some(queue) = b.inline_child(n, l::CURRENT_ACTION_QUEUE) else {
        return;
    };
    if let Some(cmd) = current
        && let Some(c) = b.alloc_ref_child(queue, l::CURRENT_COMMAND)
    {
        write_command(b, c, cmd);
    }
    if let Some(subs) = subactions {
        let nodes = b.alloc_struct_list(queue, l::SUBACTION_LIST, subs.len());
        for (node, sub) in nodes.into_iter().zip(subs) {
            b.put_u32(node, l::SUB_ID, sub.kind);
            b.put_bool(node, l::SUB_CORE, sub.flag);
            b.put_u8(node, l::SUB_INTERRUPTABLE, sub.interruptable);
            b.put_i32(node, l::SUB_TIME_INDEX, sub.elapsed_ms);
            b.put_i32(node, l::SUB_LAST_TIME_INDEX, sub.last_ms);
            b.put_i32(node, l::SUB_LENGTH, sub.length_ms);
            b.put_i32(node, l::SUB_START_TIME, sub.delay_ms);
            if let Some(d) = b.inline_child(node, l::SUB_DATA) {
                write_data_arrays(b, d, &sub.data);
            }
        }
    }
}

fn write_items(b: &mut Builder, n: Node, label: u32, items: &[SavedItem]) {
    let nodes = b.alloc_struct_list(n, label, items.len());
    for (node, item) in nodes.into_iter().zip(items) {
        write_item(b, node, item);
    }
}

fn write_item(b: &mut Builder, n: Node, item: &SavedItem) {
    if let Some(v) = &item.template {
        b.put_str(n, l::TEMPLATE_RESREF, v);
    }
    if let Some(v) = item.position {
        b.put_vec3(n, l::POSITION, v);
    }
    if let Some(v) = item.id {
        b.put_u32(n, l::OBJECT_ID, v);
    }
    if let Some(v) = item.cost {
        b.put_i32(n, l::ITEM_COST, v);
    }
    if let Some(v) = item.stack {
        b.put_i32(n, l::ITEM_STACK_SIZE, v);
    }
    if let Some(v) = item.ability {
        b.put_i32(n, l::ITEM_ABILITY_ID, v);
    }
    b.put_i32_list(n, l::ITEM_PROPERTIES, &item.properties);
    b.put_i32_list(n, l::ITEM_POWERS, &item.powers);
    b.put_i32_list(n, l::ITEM_EFFECT_IDS, &item.property_effects);
    b.put_i32_list(n, l::ITEM_VFX_IDS, &item.property_vfx);
    b.put_str_list(n, l::ITEM_SUBITEMS, &item.subitems);
    if let Some(v) = item.crafting_recipe {
        b.put_i32(n, l::ITEM_RECIPE, v);
    }
    if let Some(v) = item.base_cost {
        b.put_i32(n, l::ITEM_BASE_COST, v);
    }
    if let Some(v) = &item.tag {
        b.put_str(n, l::OBJECT_TAG, v);
    }
    if let Some(v) = item.droppable {
        b.put_bool(n, l::ITEM_DROPPABLE, v);
    }
    if let Some(v) = item.damaged {
        b.put_bool(n, l::ITEM_DAMAGED, v);
    }
    if let Some(v) = item.irremovable {
        b.put_bool(n, l::ITEM_IRREMOVABLE, v);
    }
    if let Some(v) = item.indestructible {
        b.put_bool(n, l::ITEM_INDESTRUCTIBLE, v);
    }
    if let Some(v) = item.material {
        b.put_i32(n, l::ITEM_MATERIAL, v);
    }
    if let Some(v) = item.stealable {
        b.put_bool(n, l::ITEM_STEALABLE, v);
    }
    b.put_opt_unset_bool(n, l::ITEM_INFINITE, item.infinite);
    b.put_opt_unset_i32(n, l::ITEM_VFX_PROPERTY_ID, item.current_vfx);
    b.put_opt_unset_i32(n, l::ITEM_VFX_PROPERTY_POWER, item.current_vfx_power);
    b.put_opt_unset_u8(n, l::ITEM_HERALDRY, item.heraldry.map(|v| v as u8));
    if let Some(v) = item.plot {
        b.put_bool(n, l::OBJECT_PLOT, v);
    }
    write_effects(b, n, &item.effects);
    write_variables(b, n, &item.vars);
}

fn stat_template(s: &Stat) -> usize {
    if s.current.is_some() || s.regen.is_some() || s.combat_regen.is_some() {
        TMPL_DPLT
    } else if s.modifier.is_some() {
        TMPL_ATTR
    } else {
        TMPL_SMPL
    }
}

fn write_stat_list(b: &mut Builder, n: Node, label: u32, stats: &[Stat]) {
    let templates: Vec<usize> = stats.iter().map(stat_template).collect();
    let nodes = b.alloc_generic_list(n, label, &templates);
    for (node, stat) in nodes.into_iter().zip(stats) {
        b.put_u16(node, l::STAT_INDEX, stat.property as u16);
        if let Some(v) = stat.base {
            b.put_f32(node, l::STAT_BASE, v);
        }
        if let Some(v) = stat.modifier {
            b.put_f32(node, l::STAT_MODIFIER, v);
        }
        if let Some(v) = stat.current {
            b.put_f32(node, l::STAT_CURRENT, v);
        }
        if let Some(v) = stat.combat_regen {
            b.put_i32(node, l::STAT_COM_REGEN, v);
        }
        if let Some(v) = stat.regen {
            b.put_i32(node, l::STAT_REGEN, v);
        }
    }
}

fn write_appearance(b: &mut Builder, n: Node, app: &SavedAppearance) {
    if let Some(v) = app.kind {
        b.put_u16(n, l::APP_TYPE, v as u16);
    }
    if let Some(v) = app.gender {
        b.put_u8(n, l::APP_GENDER, v as u8);
    }
    if let Some(v) = app.gore {
        b.put_f32(n, l::APP_GORE, v);
    }
    if let Some(v) = app.decapitated {
        b.put_bool(n, l::APP_DECAPITATED, v);
    }
    if let Some(heraldry) = &app.heraldry {
        let bytes: Vec<u8> = heraldry.iter().map(|&v| v as u8).collect();
        b.put_u8_list(n, l::APP_HERALDRY, &bytes);
    }
    if let Some(v) = app.original {
        b.put_u16(n, l::APP_ORIGINAL_TYPE, v as u16);
    }
    if let Some(v) = &app.morph_name {
        b.put_str(n, l::APP_MORPH_NAME, v);
    }
}

fn write_portrait(b: &mut Builder, n: Node, portrait: Option<&SavedPortrait>) {
    let p = portrait.copied().unwrap_or_default();
    b.put_opt_unset_f32(n, l::PORTRAIT_PITCH, p.pitch);
    b.put_opt_unset_f32(n, l::PORTRAIT_YAW, p.yaw);
    b.put_opt_unset_f32(n, l::PORTRAIT_TINT, p.tint);
    b.put_opt_unset_f32(n, l::PORTRAIT_EXPRESSION, p.expression);
    b.put_opt_unset_f32(n, l::PORTRAIT_DISTANCE, p.distance);
    b.put_opt_unset_f32(n, l::PORTRAIT_POSITION_H, p.position_h);
    b.put_opt_unset_f32(n, l::PORTRAIT_POSITION_V, p.position_v);
}

fn write_tactic_entries(b: &mut Builder, n: Node, entries: &[SavedTacticEntry]) {
    let nodes = b.alloc_struct_list(n, l::TACTICS_LIST, entries.len());
    for (node, entry) in nodes.into_iter().zip(entries) {
        b.put_u32(node, l::TE_TARGET_OBJECT, entry.target_object);
        b.put_u32(node, l::TE_CONDITION_OBJECT, entry.condition_object);
        b.put_bool(node, l::TE_ENABLED, entry.enabled);
        b.put_u8(node, l::TE_TARGET, entry.target);
        b.put_u16(node, l::TE_CONDITION, entry.condition);
        b.put_i32(node, l::TE_COMMAND, entry.command);
        b.put_i32(node, l::TE_PARAM, entry.command_param);
        b.put_str(node, l::TE_ITEM_TAG, &entry.item_tag);
        b.put_str(node, l::TE_ITEM_RESREF, &entry.item_resref);
    }
}

fn write_tactics(b: &mut Builder, n: Node, tactics: &SavedTactics) {
    b.put_bool(n, l::TACTICS_ENABLED, tactics.enabled);
    write_tactic_entries(b, n, &tactics.entries);
    b.put_bool(n, l::TACTICS_DIRTY, tactics.dirty);
    b.put_u8(n, l::TACTICS_PRESET_TYPE, tactics.preset_type);
    b.put_u8(n, l::TACTICS_PRESET_INDEX, tactics.preset_index);
    b.put_u8_list(n, l::TACTICS_PRESET_LIST, &tactics.preset_list);
    let custom_nodes = b.alloc_struct_list(n, l::TACTICS_CUSTOM_LIST, tactics.custom.len());
    for (node, entries) in custom_nodes.into_iter().zip(&tactics.custom) {
        write_tactic_entries(b, node, entries);
    }
}

fn write_creature(b: &mut Builder, n: Node, c: &SavedCreature) {
    if let Some(v) = &c.template {
        b.put_str(n, l::TEMPLATE_RESREF, v);
    }
    if let Some(v) = &c.tag {
        b.put_str(n, l::OBJECT_TAG, v);
    }
    if let Some(v) = c.position {
        b.put_vec3(n, l::POSITION, v);
    }
    if let Some(v) = c.orientation {
        b.put_quat(n, l::ORIENTATION, v);
    }
    if let Some(v) = c.id {
        b.put_u32(n, l::OBJECT_ID, v);
    }
    if let Some(v) = c.active {
        b.put_bool(n, l::OBJECT_ACTIVE, v);
    }
    if let Some(v) = c.follower_state {
        b.put_i8(n, l::PARTY_MEMBERS, v as i8);
    }
    if let Some(v) = c.non_party {
        b.put_i8(n, l::NON_PARTY_MEMBERS, i8::from(v));
    }
    if let Some(v) = c.follower_substate {
        b.put_i32(n, l::PARTY_SUBSTATE, v);
    }
    if let Some(v) = c.follower_locked {
        b.put_bool(n, l::PARTY_LOCKED, v);
    }
    if let Some(v) = c.follower_follow {
        b.put_bool(n, l::PARTY_FOLLOW, v);
    }
    if c.has_stats
        && let Some(st) = b.alloc_ref_child(n, l::CREATURE_STATS)
    {
        b.put_i32_list(st, l::SPELL_LIST, &c.spells);
        b.put_i32_list(st, l::TALENT_LIST, &c.talents);
        b.put_i32_list(st, l::SKILL_LIST, &c.skills);
        write_stat_list(b, st, l::STAT_LIST, &c.stats);
        write_stat_list(b, st, l::HEROIC_STAT_LIST, &c.heroic_stats);
        write_stat_list(b, st, l::HEROIC_PARTY_STAT_LIST, &c.heroic_party_stats);
        b.put_i32_list(st, l::MODAL_ABILITIES, &c.modal_abilities);
        for (bar, &label) in QUICKBARS.iter().enumerate() {
            let slots: Vec<&Quickslot> = c.quickslots.iter().filter(|q| q.bar == bar as i32).collect();
            let nodes = b.alloc_struct_list(st, label, slots.len());
            for (node, q) in nodes.into_iter().zip(slots) {
                b.put_i32(node, l::QS_ABILITY, q.ability);
                b.put_str(node, l::QS_ITEM_TAG, &q.item_tag);
                b.put_str(node, l::QS_TEMPLATE, &q.template);
                if let Some(num) = q.number {
                    b.put_i8(node, l::QS_NUMBER, num as i8);
                }
            }
        }
        if let Some(v) = c.current_quickbar {
            b.put_i32(st, l::CURRENT_QBAR, v);
        }
        if let Some(v) = c.quickbar_locked {
            b.put_i8(st, l::LOCK_QBAR, i8::from(v));
        }
        if let Some(v) = c.auto_level_up {
            b.put_i8(st, l::AUTO_LEVEL_UP, v as i8);
        }
        if let Some(v) = &c.module_names {
            b.put_str(st, l::MODULE_NAMES, v);
        }
        if let Some(v) = &c.module_overrides {
            b.put_str(st, l::MODULE_OVERRIDES, v);
        }
    }
    if let Some(items) = &c.backpack {
        write_items(b, n, l::BACKPACK, items);
    }
    if let Some(items) = &c.plot_items {
        write_items(b, n, l::PLOT_ITEMS, items);
    }
    if let Some(v) = c.money {
        b.put_i32(n, l::MONEY, v);
    }
    if let Some(v) = c.equipment_set {
        b.put_i32(n, l::EQUIPMENT_ACTIVE_SET, v);
    }
    if let Some(items) = &c.equipment {
        write_items(b, n, l::EQUIPMENT_ITEMS, items);
    }
    if let Some(v) = c.immortal {
        b.put_bool(n, l::OBJECT_IMMORTAL, v);
    }
    if let Some(v) = &c.event_script {
        b.put_str(n, l::OBJECT_EVENT_SCRIPT, v);
    }
    if let Some(v) = c.plot {
        b.put_bool(n, l::OBJECT_PLOT, v);
    }
    if c.name_strref.is_some() || c.name.is_some() {
        b.put_tlk(n, l::OBJECT_NAME, c.name_strref.unwrap_or(NULL), c.name.as_deref());
    }
    if let Some(v) = c.looping_animation {
        b.put_u32(n, l::OBJECT_LOOPING_ANIMATION, v);
    }
    b.put_opt_unset_i32(n, l::IMPORTANCE, c.importance);
    if let Some(app) = b.inline_child(n, l::APPEARANCE) {
        write_appearance(b, app, &c.appearance);
    }
    write_portrait(b, n, c.portrait.as_ref());
    if let Some(v) = c.group {
        b.put_i32(n, l::GROUP_ID, v);
    }
    if let Some(v) = c.team {
        b.put_i32(n, l::TEAM_ID, v);
    }
    if let Some(v) = c.stealth {
        b.put_u8(n, l::STEALTH, v as u8);
    }
    if let Some(v) = c.plot_giver {
        b.put_bool(n, l::IS_PLOT_GIVER, v);
    }
    if let Some(v) = c.can_level_up {
        b.put_i8(n, l::CAN_LEVEL_UP, v as i8);
    }
    if let Some(v) = c.trackable {
        b.put_bool(n, l::TRACKABLE, v);
    }
    if let Some(v) = c.controllable {
        b.put_bool(n, l::CONTROLLABLE, v);
    }
    if let Some(v) = c.interactive {
        b.put_bool(n, l::INTERACTIVE, v);
    }
    if let Some(v) = c.race {
        b.put_u8(n, l::RACE, v as u8);
    }
    if let Some(ranks) = &c.class_ranks {
        let nodes = b.alloc_struct_list(n, l::CLASS_RANK_LIST, ranks.len());
        for (node, &(class_id, rank)) in nodes.into_iter().zip(ranks) {
            b.put_i32(node, l::CLASS_ID, class_id);
            b.put_i32(node, l::CLASS_RANK, rank);
        }
    }
    if let Some(v) = c.items_scaled {
        b.put_bool(n, l::ITEMS_SCALED, v);
    }
    b.put_opt_unset_f32(n, l::ROAM_RADIUS, c.roam_radius);
    b.put_opt_unset_vec3(n, l::ROAM_CENTER, c.roam_center);
    b.put_opt_unset_str(n, l::POOL_NAME, c.pool_name.as_deref());
    if let Some(v) = c.pool_available {
        b.put_bool(n, l::POOL_AVAILABLE, v);
    }
    b.put_opt_unset_bool(n, l::NO_PERM_DEATH, c.no_perm_death);
    b.put_opt_unset_i32(n, l::TIME_SINCE_DEATH, c.time_since_death);
    if let Some(v) = c.body_bag_id {
        b.put_u32(n, l::BODYBAG_ID, v);
    }
    if let Some(v) = c.rank {
        b.put_i32(n, l::CREATURE_RANK, v);
    }
    write_effects(b, n, &c.effects);
    write_commands(b, n, &c.commands);
    write_action_queue(b, n, c.current_command.as_ref(), c.current_subactions.as_deref());
    if let Some(tactics) = &c.tactics {
        b.put_bool(n, l::TACTICS_HAS_TABLE, true);
        if let Some(t) = b.inline_child(n, l::TACTICS_TABLE) {
            write_tactics(b, t, tactics);
        }
    } else {
        b.put_bool(n, l::TACTICS_HAS_TABLE, false);
    }
    b.put_u8_list(n, l::PLAYER_MORPH, &c.morph);
    if let Some(v) = &c.sound_set {
        b.put_str(n, l::PLAYER_SOUND_SET, v);
    }
    write_variables(b, n, &c.vars);
}

fn write_placeable(b: &mut Builder, n: Node, p: &SavedPlaceable) {
    if let Some(v) = &p.template {
        b.put_str(n, l::TEMPLATE_RESREF, v);
    }
    if let Some(v) = &p.tag {
        b.put_str(n, l::OBJECT_TAG, v);
    }
    if let Some(v) = p.position {
        b.put_vec3(n, l::POSITION, v);
    }
    if let Some(v) = p.orientation {
        b.put_quat(n, l::ORIENTATION, v);
    }
    if let Some(v) = p.id {
        b.put_u32(n, l::OBJECT_ID, v);
    }
    if let Some(v) = p.state {
        b.put_u16(n, l::PLACEABLE_STATE, v as u16);
    }
    if let Some(v) = p.useable {
        b.put_bool(n, l::PLACEABLE_USEABLE, v);
    }
    if let Some(v) = p.active {
        b.put_bool(n, l::OBJECT_ACTIVE, v);
    }
    if let Some(v) = p.immortal {
        b.put_bool(n, l::OBJECT_IMMORTAL, v);
    }
    if let Some(v) = &p.event_script {
        b.put_str(n, l::OBJECT_EVENT_SCRIPT, v);
    }
    write_items(b, n, l::ITEMS, &p.items);
    if let Some(v) = p.max_items {
        b.put_i32(n, l::MAX_ITEMS, v);
    }
    if let Some(v) = p.plot {
        b.put_bool(n, l::OBJECT_PLOT, v);
    }
    if let Some(v) = p.health {
        b.put_i32(n, l::OBJECT_HEALTH, v);
    }
    if let Some(v) = p.max_health {
        b.put_i32(n, l::OBJECT_MAX_HEALTH, v);
    }
    if let Some(v) = p.rank {
        b.put_i32(n, l::OBJECT_RANK, v);
    }
    if let Some(v) = p.treasure_group {
        b.put_i32(n, l::OBJECT_TREASURE_GROUP, v);
    }
    if let Some(sr) = p.name_strref {
        b.put_tlk(n, l::OBJECT_NAME, sr, None);
    }
    if let Some(v) = p.lootable_appearance {
        b.put_u16(n, l::LOOTABLE_APPEARANCE, v);
    }
    if let Some(v) = p.pick_lock {
        b.put_i32(n, l::OBJECT_PICK_LOCK, v);
    }
    if let Some(v) = p.trap_detected {
        b.put_bool(n, l::TRAP_DETECTED, v);
    }
    if let Some(v) = p.detect_check {
        b.put_i32(n, l::DETECT_CHECK, v);
    }
    if let Some(v) = p.disarm_check {
        b.put_i32(n, l::DISARM_CHECK, v);
    }
    if let Some(v) = p.interaction_radius {
        b.put_f32(n, l::INTERACTION_RADIUS, v);
    }
    if let Some(v) = p.team {
        b.put_i32(n, l::TEAM_ID, v);
    }
    if let Some(v) = p.plot_giver {
        b.put_bool(n, l::IS_PLOT_GIVER, v);
    }
    if let Some(v) = p.body_bag {
        b.put_bool(n, l::IS_BODYBAG, v);
    }
    if let Some(v) = p.lootable_object {
        b.put_u32(n, l::LOOTABLE_OBJECT, v);
    }
    write_effects(b, n, &p.effects);
    write_commands(b, n, &p.commands);
    write_action_queue(b, n, p.current_command.as_ref(), p.current_subactions.as_deref());
    write_variables(b, n, &p.vars);
}

fn write_sound(b: &mut Builder, n: Node, s: &SavedSound) {
    b.put_vec3(n, l::POSITION, s.position);
    b.put_u32(n, l::OBJECT_ID, s.id);
    b.put_str(n, l::OBJECT_TAG, &s.tag);
    b.put_str(n, l::SOUND_TAG, &s.tag);
    b.put_i32(n, l::SOUND_ACTIVE, i32::from(s.active));
    b.put_str(n, l::SOUND_NAME, &s.event);
    b.put_f32(n, l::SOUND_X, s.position[0]);
    b.put_f32(n, l::SOUND_Y, s.position[1]);
    b.put_f32(n, l::SOUND_Z, s.position[2]);
    b.put_f32(n, l::SOUND_OX, s.orientation[0]);
    b.put_f32(n, l::SOUND_OY, s.orientation[1]);
    b.put_f32(n, l::SOUND_OZ, s.orientation[2]);
    // 0x420D (`SOUND_OW`): `SaveToStruct` (0x007C2A32) always writes `1.0` (`fld1`) whatever the sound holds.
    b.put_f32(n, l::SOUND_OW, 1.0);
    b.put_f32(n, l::SOUND_VOLUME, s.volume);
    b.put_f32(n, l::SOUND_PITCH, s.pitch);
    b.put_i32(n, l::SOUND_FADE_IN, s.fade_in_ms);
    b.put_i32(n, l::SOUND_FADE_OUT, s.fade_out_ms);
    b.put_f32(n, l::SOUND_MAX_DISTANCE, s.max_distance_mult);
    b.put_f32(n, l::SOUND_CONE_INSIDE, s.cone_inside);
    b.put_f32(n, l::SOUND_CONE_OUTSIDE, s.cone_outside);
    b.put_f32(n, l::SOUND_CONE_VOLUME, s.cone_volume);
    b.put_i32(n, l::SOUND_PRIORITY, s.priority);
    b.put_i32(n, l::SOUND_OCCLUDABLE, i32::from(s.occludable));
}

fn trigger_template(t: &SavedTrigger) -> usize {
    match t.kind.as_str() {
        "TRGR" => TMPL_TRGR,
        "TRAT" => TMPL_TRAT,
        "TRTP" => TMPL_TRTP,
        "TRAR" => TMPL_TRAR,
        "TRAV" => TMPL_TRAV,
        "TRAM" => TMPL_TRAM,
        _ => match t.trigger_type.unwrap_or(0) {
            1 => TMPL_TRAT,
            2 => TMPL_TRTP,
            3 => TMPL_TRAR,
            4 => TMPL_TRAV,
            5 => TMPL_TRAM,
            _ => TMPL_TRGR,
        },
    }
}

fn write_trigger(b: &mut Builder, n: Node, t: &SavedTrigger) {
    if let Some(v) = &t.template {
        b.put_str(n, l::TEMPLATE_RESREF, v);
    }
    if let Some(v) = &t.tag {
        b.put_str(n, l::OBJECT_TAG, v);
    }
    if let Some(v) = t.position {
        b.put_vec3(n, l::POSITION, v);
    }
    if let Some(v) = t.orientation {
        b.put_quat(n, l::ORIENTATION, v);
    }
    if let Some(v) = t.id {
        b.put_u32(n, l::OBJECT_ID, v);
    }
    b.put_vec3_list(n, l::TRIG_GEOMETRY, &t.geometry);
    if let Some(v) = t.trigger_type {
        b.put_i32(n, l::TRIG_TYPE, v);
    }
    if let Some(v) = t.active {
        b.put_bool(n, l::OBJECT_ACTIVE, v);
    }
    if let Some(v) = &t.event_script {
        b.put_str(n, l::OBJECT_EVENT_SCRIPT, v);
    }
    write_commands(b, n, &t.commands);
    write_action_queue(b, n, t.current_command.as_ref(), t.current_subactions.as_deref());
    write_variables(b, n, &t.vars);
    if let Some(v) = &t.reverb {
        b.put_str(n, l::TRIG_REVERB, v);
    }
    let sound_nodes = b.alloc_struct_list(n, l::TRIG_SOUNDS, t.sounds.len());
    for (node, sound) in sound_nodes.into_iter().zip(&t.sounds) {
        write_sound(b, node, sound);
    }
    if let Some(m) = &t.music {
        if let Some(v) = m.enter_state {
            b.put_i32(n, l::TRIG_MUSIC_ENTER, v);
        }
        if let Some(v) = m.exit_state {
            b.put_i32(n, l::TRIG_MUSIC_EXIT, v);
        }
        if let Some(v) = m.enter_delay_s {
            b.put_f32(n, l::TRIG_MUSIC_ENTER_DELAY, v);
        }
        if let Some(v) = m.exit_delay_s {
            b.put_f32(n, l::TRIG_MUSIC_EXIT_DELAY, v);
        }
    }
}

fn write_aoe(b: &mut Builder, n: Node, a: &SavedAoe) {
    if let Some(v) = a.position {
        b.put_vec3(n, l::POSITION, v);
    }
    if let Some(v) = a.orientation {
        b.put_quat(n, l::ORIENTATION, v);
    }
    if let Some(v) = a.id {
        b.put_u32(n, l::OBJECT_ID, v);
    }
    if let Some(v) = &a.event_script {
        b.put_str(n, l::OBJECT_EVENT_SCRIPT, v);
    }
    if let Some(v) = &a.tag {
        b.put_str(n, l::OBJECT_TAG, v);
    }
    if let Some(v) = a.row {
        b.put_i32(n, l::AOE_ID, v);
    }
    if let Some(v) = a.shape {
        b.put_u8(n, l::AOE_SHAPE, v);
    }
    if let Some(v) = a.radius {
        b.put_f32(n, l::AOE_RADIUS, v);
    }
    if let Some(v) = a.width {
        b.put_f32(n, l::AOE_WIDTH, v);
    }
    if let Some(v) = a.length {
        b.put_f32(n, l::AOE_LENGTH, v);
    }
    if let Some(v) = a.creator {
        b.put_u32(n, l::AOE_CREATOR, v);
    }
    if let Some(v) = a.duration_ms {
        b.put_u32(n, l::AOE_DURATION, v);
    }
    if let Some(v) = a.duration_type {
        b.put_u8(n, l::AOE_DURATION_TYPE, v as u8);
    }
    if let Some(v) = a.linked {
        b.put_bool(n, l::AOE_LINKED, v);
    }
    if let Some(v) = a.ability {
        b.put_i32(n, l::AOE_ABILITY, v);
    }
    if let Some(v) = a.flags {
        b.put_i32(n, l::AOE_FLAGS, v);
    }
    if let Some(v) = a.stationary {
        b.put_bool(n, l::AOE_STATIONARY, v);
    }
}

fn write_waypoint(b: &mut Builder, n: Node, w: &SavedWaypoint) {
    if let Some(v) = w.position {
        b.put_vec3(n, l::POSITION, v);
    }
    if let Some(v) = w.orientation {
        b.put_quat(n, l::ORIENTATION, v);
    }
    if let Some(v) = w.id {
        b.put_u32(n, l::OBJECT_ID, v);
    }
    if let Some(v) = w.active {
        b.put_bool(n, l::OBJECT_ACTIVE, v);
    }
    if let Some(v) = &w.tag {
        b.put_str(n, l::OBJECT_TAG, v);
    }
    if let Some(note) = &w.map_note {
        b.put_bool(n, l::WP_MAP_NOTE, true);
        b.put_bool(n, l::WP_ENABLED, note.enabled);
        b.put_str(n, l::WP_TEXT, &note.text_string);
        b.put_u32(n, l::WP_TYPE, note.kind);
        match note.text {
            Some(sr) => b.put_tlk(n, l::WP_LOC_TEXT, sr, None),
            None => b.unset(n, l::WP_LOC_TEXT),
        }
    } else {
        b.put_bool(n, l::WP_MAP_NOTE, false);
    }
}

fn write_store(b: &mut Builder, n: Node, s: &SavedStore) {
    if let Some(v) = &s.template {
        b.put_str(n, l::TEMPLATE_RESREF, v);
    }
    if let Some(v) = s.position {
        b.put_vec3(n, l::POSITION, v);
    }
    if let Some(v) = s.id {
        b.put_u32(n, l::OBJECT_ID, v);
    }
    if let Some(v) = s.markdown {
        b.put_i32(n, l::STORE_MARK_DOWN, v);
    }
    if let Some(v) = s.markup {
        b.put_i32(n, l::STORE_MARK_UP, v);
    }
    if let Some(v) = s.gold {
        b.put_i32(n, l::STORE_GOLD, v);
    }
    if let Some(v) = s.max_buy_price {
        b.put_i32(n, l::STORE_MAX_BUY, v);
    }
    b.put_u32_list(n, l::STORE_WILL_NOT_BUY, &s.will_not_buy);
    b.put_u32_list(n, l::STORE_WILL_ONLY_BUY, &s.will_only_buy);
    write_items(b, n, l::STORE_ITEM_LIST, &s.items);
    if let Some(v) = &s.event_script {
        b.put_str(n, l::OBJECT_EVENT_SCRIPT, v);
    }
    if let Some(v) = &s.tag {
        b.put_str(n, l::OBJECT_TAG, v);
    }
    if let Some(v) = s.max_items {
        b.put_i32(n, l::MAX_ITEMS, v);
    }
}

fn write_area(b: &mut Builder, n: Node, a: &SavedArea) {
    b.put_str(n, l::TAG, &a.tag);
    b.put_u32(n, l::OBJECT_ID, a.id);
    let plc_nodes = b.alloc_struct_list(n, l::AREA_PLACEABLES, a.placeables.len());
    for (node, plc) in plc_nodes.into_iter().zip(&a.placeables) {
        write_placeable(b, node, plc);
    }
    let cre_nodes = b.alloc_struct_list(n, l::AREA_CREATURES, a.creatures.len());
    for (node, cre) in cre_nodes.into_iter().zip(&a.creatures) {
        write_creature(b, node, cre);
    }
    let trig_templates: Vec<usize> = a.triggers.iter().map(trigger_template).collect();
    let trig_nodes = b.alloc_generic_list(n, l::AREA_TRIGGERS, &trig_templates);
    for (node, trig) in trig_nodes.into_iter().zip(&a.triggers) {
        write_trigger(b, node, trig);
    }
    let aoe_nodes = b.alloc_struct_list(n, l::AREA_AOES, a.aoe_objects.len());
    for (node, aoe) in aoe_nodes.into_iter().zip(&a.aoe_objects) {
        write_aoe(b, node, aoe);
    }
    let wp_nodes = b.alloc_struct_list(n, l::AREA_WAYPOINTS, a.waypoints.len());
    for (node, wp) in wp_nodes.into_iter().zip(&a.waypoints) {
        write_waypoint(b, node, wp);
    }
    b.put_u8_list(n, l::AREA_MAP, &a.explored);
    let store_nodes = b.alloc_struct_list(n, l::AREA_STORES, a.stores.len());
    for (node, store) in store_nodes.into_iter().zip(&a.stores) {
        write_store(b, node, store);
    }
    b.put_u32_list(n, l::AREA_ROOMS_VIEWED, &a.rooms_viewed);
    let sound_nodes = b.alloc_struct_list(n, l::AREA_SOUNDS, a.sound_objects.len());
    for (node, sound) in sound_nodes.into_iter().zip(&a.sound_objects) {
        write_sound(b, node, sound);
    }
    b.put_opt_unset_i32(n, l::AREA_MIN_IMPORTANCE, a.min_creature_importance);
    write_effects(b, n, &a.effects);
    write_variables(b, n, &a.vars);
}

fn write_quest(b: &mut Builder, n: Node, q: &SavedQuest) {
    if let Some(sr) = q.title {
        b.put_tlk(n, l::Q_TITLE, sr, None);
    }
    if let Some(sr) = q.text {
        b.put_tlk(n, l::Q_TEXT, sr, None);
    }
    b.put_str(n, l::Q_PARENT, &q.parent);
    b.put_str(n, l::J_RESREF, &q.resref);
    if let Some(area) = &q.area {
        b.put_str(n, l::Q_AREA_TAG, area);
    }
    b.put_bool(n, l::Q_COMPLETED, q.completed);
    b.put_str(n, l::Q_GROUP, &q.group);
    b.put_bool(n, l::Q_UPDATED, q.updated);
    b.put_opt_unset_str(n, l::Q_OFFER, q.offer_id.as_deref());
}

fn write_quests(b: &mut Builder, n: Node, label: u32, quests: &[SavedQuest]) {
    let nodes = b.alloc_struct_list(n, label, quests.len());
    for (node, q) in nodes.into_iter().zip(quests) {
        write_quest(b, node, q);
    }
}

fn write_travel_path(b: &mut Builder, n: Node, label: u32, points: &[(f32, f32)]) {
    let nodes = b.alloc_struct_list(n, label, points.len());
    for (node, &(x, y)) in nodes.into_iter().zip(points) {
        b.put_f32(node, l::WM_POS_X, x);
        b.put_f32(node, l::WM_POS_Y, y);
    }
}

fn write_campaign(b: &mut Builder, n: Node, c: &SavedCampaign) {
    b.put_u32(n, l::OBJECT_ID, c.id);
    b.put_str(n, l::CAMPAIGN_RESOURCE, &c.resource);
    let grp_nodes = b.alloc_struct_list(n, l::GROUP_LIST, c.groups.len());
    for (node, (id, hostiles)) in grp_nodes.into_iter().zip(&c.groups) {
        b.put_i32(node, l::GROUP_ID, *id);
        b.put_i32_list(node, l::GROUP_HOSTILES, hostiles);
    }
    b.put_opt_unset_i32(n, l::TIME_BEFORE_DECAY, c.creature_time_before_decay);
    if let Some(jrnl) = b.inline_child(n, l::JOURNAL) {
        write_quests(b, jrnl, l::J_ACTIVE, &c.journal_active);
        write_quests(b, jrnl, l::J_COMPLETE, &c.journal_completed);
        write_quests(b, jrnl, l::J_ORPHANS, &c.journal_bare);
        b.put_str(jrnl, l::J_RESREF, &c.journal_marked);
        if let Some(sr) = c.journal_story_text {
            b.put_tlk(jrnl, l::J_STORY_TEXT, sr, None);
        }
        let pd_nodes = b.alloc_struct_list(jrnl, l::J_PLOT_DESTINATIONS, c.plot_destinations.len());
        for (node, (tag, guids)) in pd_nodes.into_iter().zip(&c.plot_destinations) {
            b.put_str(node, l::PD_TAG, tag);
            b.put_str_list(node, l::PD_GUIDS, guids);
        }
        let conv_nodes = b.alloc_struct_list(jrnl, l::J_CONVERSATIONS, c.journal_conversations.len());
        for (node, lines) in conv_nodes.into_iter().zip(&c.journal_conversations) {
            let line_nodes = b.alloc_struct_list(node, l::CONV_LINES, lines.len());
            for (ln, &[speaker, text, reply]) in line_nodes.into_iter().zip(lines) {
                b.put_u32(ln, l::CL_SPEAKER, speaker);
                b.put_u32(ln, l::CL_TEXT, text);
                b.put_u8(ln, l::CL_REPLY, reply as u8);
            }
        }
        let jg_nodes = b.alloc_struct_list(jrnl, l::J_GROUPS, c.journal_groups.len());
        for (node, g) in jg_nodes.into_iter().zip(&c.journal_groups) {
            write_journal_group(b, node, g);
        }
    }
    let bark_nodes = b.alloc_struct_list(n, l::AMBIENT_DIALOGS, c.ambient_dialogs.len());
    for (node, bark) in bark_nodes.into_iter().zip(&c.ambient_dialogs) {
        write_bark(b, node, bark);
    }
    if let Some(wm) = b.inline_child(n, l::WORLDMAP) {
        b.put_str(wm, l::WM_PRIMARY, &c.world_map);
        b.put_str(wm, l::WM_SECONDARY, &c.world_map_secondary);
        let map_nodes = b.alloc_struct_list(wm, l::WM_MAPS, c.world_map_maps.len());
        for (node, map) in map_nodes.into_iter().zip(&c.world_map_maps) {
            write_world_map(b, node, map, c);
        }
        b.put_i32(wm, l::WM_GUI, c.world_map_gui);
        b.put_u32(wm, l::WM_LAST_PIN, c.world_map_last_pin);
    }
    if let Some(pa) = b.inline_child(n, l::PLOT_ACTIONS) {
        b.put_u16(pa, l::PA_ENABLED, u16::from(c.plot_actions_enabled));
        b.put_u16(pa, l::PA_CURRENT_SET, c.plot_actions_set as u16);
        let pa_nodes = b.alloc_struct_list(pa, l::PA_LIST, c.plot_actions.len());
        for (node, &[id, state, count, updated]) in pa_nodes.into_iter().zip(&c.plot_actions) {
            b.put_u16(node, l::PA_ID, id as u16);
            b.put_u16(node, l::PA_STATE, state as u16);
            b.put_i32(node, l::PA_COUNT, count);
            b.put_i8(node, l::PA_UPDATED, updated as i8);
        }
    }
    write_variables(b, n, &c.vars);
    b.put_str(n, l::ENTRY_AREA_LIST, &c.entry_area_list);
    b.put_str(n, l::ENTRY_AREA, &c.entry_area);
    b.put_vec3(n, l::ENTRY_POSITION, c.entry_position);
    b.put_vec3(n, l::ENTRY_ORIENTATION, c.entry_orientation);
}

fn write_journal_group(b: &mut Builder, n: Node, g: &SavedJournalGroup) {
    b.put_str(n, l::JG_RESREF, &g.resref);
    b.put_bool(n, l::JG_CURRENT, g.open_in_current);
    b.put_bool(n, l::JG_COMPLETED, g.open_in_completed);
    b.put_u16(n, l::JG_PRIORITY, g.priority);
}

fn write_bark(b: &mut Builder, n: Node, bark: &SavedBark) {
    b.put_u32(n, l::AMB_OWNER, bark.owner);
    b.put_u32(n, l::AMB_SPEAKER, bark.speaker);
    b.put_str(n, l::AMB_RESREF, &bark.conversation);
    b.put_u32(n, l::AMB_LINE, bark.line);
}

fn write_world_map(b: &mut Builder, n: Node, map: &SavedWorldMapMap, c: &SavedCampaign) {
    b.put_str(n, l::WM_TAG, &map.tag);
    b.put_str(n, l::WM_PLAYER_LOC, &map.player);
    let pins: Vec<&(String, String, i32)> = c.world_map_pins.iter().filter(|(m, _, _)| m == &map.tag).collect();
    let pin_nodes = b.alloc_struct_list(n, l::WM_PINS, pins.len());
    for (pnode, (map_tag, pin_tag, state)) in pin_nodes.into_iter().zip(pins) {
        b.put_str(pnode, l::WM_PIN_TAG, pin_tag);
        b.put_i8(pnode, l::WM_PIN_STATE, *state as i8);
        let activated = c.world_map_activated.iter().any(|(m, p)| m == map_tag && p == pin_tag);
        if activated {
            b.put_i8(pnode, l::WM_PIN_PREVIOUS, 1);
        }
        let flashing = c.world_map_flashing.iter().any(|(m, p)| m == map_tag && p == pin_tag);
        if flashing {
            b.put_i8(pnode, l::WM_PIN_RECENT, 1);
        }
        if let Some(&(_, _, last)) = c
            .world_map_pin_last_states
            .iter()
            .find(|(m, p, _)| m == map_tag && p == pin_tag)
        {
            b.put_i8(pnode, l::WM_PIN_LAST, last as i8);
        }
        if let Some(&(_, _, strref)) = c
            .world_map_pin_names
            .iter()
            .find(|(m, p, _)| m == map_tag && p == pin_tag)
        {
            // `world_map::read` records a pin name only when its own text is non-empty.
            let own = if pin_tag.is_empty() { " " } else { pin_tag.as_str() };
            b.put_tlk(pnode, l::WM_PIN_NAME, strref, Some(own));
        }
    }
    write_travel_path(b, n, l::WM_PATH_BEFORE, &map.before);
    write_travel_path(b, n, l::WM_PATH_AFTER, &map.after);
}

fn write_party(b: &mut Builder, n: Node, p: &SavedParty) {
    b.put_u32(n, l::OBJECT_ID, p.id);
    let pool_nodes = b.alloc_struct_list(n, l::POOL_MEMBERS, p.pool.len());
    for (node, member) in pool_nodes.into_iter().zip(&p.pool) {
        write_creature(b, node, member);
    }
    if let Some(items) = &p.backpack {
        write_items(b, n, l::BACKPACK, items);
    }
    if let Some(items) = &p.plot_items {
        write_items(b, n, l::PLOT_ITEMS, items);
    }
    if let Some(v) = p.money {
        b.put_i32(n, l::MONEY, v);
    }
    if let Some(v) = p.max_items {
        b.put_i32(n, l::MAX_ITEMS, v);
    }
    if let Some(recipes) = &p.recipes {
        b.put_i32_list(n, l::CRAFTING_RECIPES, recipes);
    }
    b.put_u32(n, l::SELECTED, p.selected);
    b.put_i32(n, l::PICKER_GUI, p.picker_gui_status);
    let app_nodes = b.alloc_struct_list(n, l::APPROVALS, p.approval.len());
    for (node, &(follower, level)) in app_nodes.into_iter().zip(&p.approval) {
        b.put_i32(node, l::APPROVAL_ID, follower);
        b.put_i32(node, l::APPROVAL_LEVEL, level);
        match p.approval_desc.iter().find(|&&(f, _)| f == follower) {
            Some(&(_, sr)) => b.put_tlk(node, l::APPROVAL_DESC, sr, None),
            None => b.unset(node, l::APPROVAL_DESC),
        }
    }
    if let Some(v) = p.leader {
        b.put_u32(n, l::LEADER, v);
    }
    let stored_nodes = b.alloc_struct_list(n, l::ITEM_STORAGE, p.stored_items.len());
    for (node, item) in stored_nodes.into_iter().zip(&p.stored_items) {
        write_stored_item(b, node, *item);
    }
    let new_nodes = b.alloc_struct_list(n, l::NEW_ITEMS, p.new_items.len());
    for (node, &id) in new_nodes.into_iter().zip(&p.new_items) {
        b.put_u32(node, l::NEW_ITEM_ID, id);
    }
    if let Some(v) = p.auto_level_default {
        b.put_bool(n, l::AUTO_LEVEL_DEFAULT, v);
    }
    if let Some(v) = p.quickbar_locked {
        b.put_bool(n, l::QUICKBAR_LOCKED, v);
    }
    if let Some(v) = p.hold_positions {
        b.put_bool(n, l::HOLD_POSITIONS, v);
    }
    b.put_opt_unset_bool(n, l::RUN_IN_DRIVE_MODE, p.run_in_drive_mode);
    b.put_opt_unset_u8(n, l::BACKPACK_SORT, p.backpack_sort.map(|v| v as u8));
    b.put_opt_unset_f32(n, l::QBAR_EXPANSION, p.quickbar_expand);
    if let Some(pm) = b.inline_child(n, l::PLOT_MANAGER) {
        let plot_nodes = b.alloc_struct_list(pm, l::PLOT_LIST, p.plots.len());
        for (node, plot) in plot_nodes.into_iter().zip(&p.plots) {
            write_plot(b, node, plot);
        }
        b.put_str_list(pm, l::UNREAD_CODEX, &p.unread_codex);
    }
    b.put_u32_list(n, l::SEEN_LINES, &p.seen_lines);
}

fn write_stored_item(b: &mut Builder, n: Node, s: SavedStoredItem) {
    b.put_u32(n, l::ST_ITEM, s.item);
    b.put_u32(n, l::ST_OWNER, s.owner);
    b.put_u32(n, l::ST_SLOT, s.slot);
    b.put_u32(n, l::ST_WEAPONSET, s.weapon_set);
}

fn write_plot(b: &mut Builder, n: Node, plot: &SavedPlot) {
    b.put_str(n, l::PLOT_GUID, &plot.guid);
    for (i, &word) in plot.words.iter().enumerate() {
        b.put_u32(n, l::PLOT_FLAGS_1 + i as u32, word);
    }
}

fn write_events(b: &mut Builder, aims: Node, events: &[SavedEvent]) {
    let templates: Vec<usize> = events
        .iter()
        .map(|e| if e.script.is_some() { TMPL_ESCR } else { TMPL_EBAS })
        .collect();
    let nodes = b.alloc_generic_list(aims, l::EVENT_QUEUE, &templates);
    for (node, ev) in nodes.into_iter().zip(events) {
        b.put_i32(node, l::EVENT_DAY, ev.day);
        b.put_i32(node, l::EVENT_TIME, ev.time);
        b.put_u32(node, l::EVENT_CALLER, ev.caller);
        b.put_u32(node, l::EVENT_TARGET, ev.target);
        b.put_i32(node, l::EVENT_ID, ev.id);
        if let Some(se) = &ev.script
            && let Some(sc) = b.inline_child(node, l::EVENT_SCRIPT)
        {
            write_script_event(b, sc, se);
        }
    }
}

fn write_script_event(b: &mut Builder, n: Node, se: &SavedScriptEvent) {
    b.put_i32(n, l::SE_TYPE, se.kind);
    b.put_u32(n, l::SE_CREATOR, se.creator);
    b.put_u32(n, l::SE_TARGET, se.target);
    if let Some(d) = b.inline_child(n, l::SE_DATA) {
        write_data_arrays(b, d, &se.data);
    }
    b.put_str(n, l::SE_SCRIPT_NAME, &se.script);
}

// ---------------------------------------------------------------------------
// Exact GFF4 templates from DAOLib's `SaveMetaTemplates.h` and `SaveTemplates.h`
// ---------------------------------------------------------------------------

const fn rf(label: u32, kind: u16, flags: u16, offset: u32) -> RawField {
    RawField {
        label,
        kind,
        flags,
        offset,
    }
}

const fn rt(label: [u8; 4], size: u32, first: usize, count: usize) -> RawTemplate {
    RawTemplate {
        label,
        size,
        first,
        count,
    }
}

const META_FIELDS: [RawField; 12] = [
    rf(16511, 14, 0x0000, 0),
    rf(16800, 14, 0x0000, 4),
    rf(16801, 5, 0x0000, 8),
    rf(16802, 5, 0x0000, 12),
    rf(16803, 5, 0x0000, 16),
    rf(16804, 5, 0x0000, 20),
    rf(16805, 5, 0x0000, 24),
    rf(16806, 5, 0x0000, 28),
    rf(16807, 14, 0x0000, 32),
    rf(16808, 14, 0x0000, 36),
    rf(16809, 14, 0x0000, 40),
    rf(16810, 14, 0x0000, 44),
];

const META_TEMPLATES: [RawTemplate; 1] = [rt([0, 0, 0, 0], 48, 0, 12)];

const SAVE_FIELDS: [RawField; 700] = [
    rf(16000, 20, 0x4000, 0),
    rf(16001, 65535, 0xA000, 128),
    rf(16002, 54, 0x4000, 132),
    rf(16003, 62, 0x4000, 148),
    rf(16004, 69, 0x4000, 224),
    rf(16005, 68, 0x4000, 236),
    rf(16006, 71, 0xC000, 252),
    rf(16008, 77, 0x4000, 256),
    rf(16500, 70, 0xC000, 264),
    rf(17001, 14, 0x0000, 0),
    rf(17003, 5, 0x0000, 4),
    rf(17001, 14, 0x0000, 0),
    rf(17003, 8, 0x0000, 4),
    rf(17001, 14, 0x0000, 0),
    rf(17003, 14, 0x0000, 4),
    rf(17001, 14, 0x0000, 0),
    rf(17003, 4, 0x0000, 4),
    rf(17001, 14, 0x0000, 0),
    rf(17003, 14, 0x0000, 4),
    rf(16451, 4, 0x0000, 0),
    rf(16452, 4, 0x8000, 4),
    rf(16507, 17, 0x0000, 0),
    rf(16508, 17, 0x0000, 8),
    rf(16509, 14, 0x0000, 16),
    rf(16510, 14, 0x0000, 20),
    rf(16512, 14, 0x0000, 24),
    rf(16523, 0, 0x0000, 36),
    rf(16524, 14, 0x0000, 28),
    rf(16540, 0, 0x0000, 37),
    rf(16541, 14, 0x0000, 32),
    rf(16514, 14, 0x0000, 0),
    rf(16515, 14, 0x8000, 4),
    rf(16518, 4, 0x0000, 0),
    rf(16519, 4, 0x0000, 4),
    rf(16520, 0, 0x0000, 8),
    rf(16517, 9, 0xC000, 0),
    rf(16526, 14, 0x0000, 0),
    rf(16527, 0, 0x0000, 6),
    rf(16528, 0, 0x0000, 7),
    rf(16529, 2, 0x0000, 4),
    rf(16505, 7, 0xC000, 0),
    rf(16506, 7, 0xC000, 4),
    rf(16510, 14, 0x0000, 8),
    rf(16511, 17, 0x0000, 12),
    rf(16513, 8, 0xC000, 20),
    rf(16516, 10, 0xC000, 24),
    rf(16522, 7, 0xC000, 28),
    rf(16525, 11, 0xC000, 32),
    rf(23, 5, 0x0000, 0),
    rf(16787, 14, 0x0000, 4),
    rf(16788, 1, 0x0000, 16),
    rf(16789, 1, 0x0000, 17),
    rf(16792, 1, 0x0000, 18),
    rf(16793, 1, 0x0000, 19),
    rf(16798, 17, 0x0000, 8),
    rf(16794, 8, 0x0000, 0),
    rf(16795, 8, 0x0000, 4),
    rf(23, 5, 0x0000, 0),
    rf(16784, 14, 0x0000, 4),
    rf(16785, 14, 0x0000, 8),
    rf(16786, 13, 0xC000, 12),
    rf(16796, 14, 0xC000, 16),
    rf(16797, 14, 0xC000, 20),
    rf(16781, 14, 0x0000, 0),
    rf(16782, 14, 0x0000, 4),
    rf(16783, 15, 0xC000, 8),
    rf(16790, 4, 0x0000, 12),
    rf(16791, 4, 0x0000, 16),
    rf(16844, 2, 0x0000, 4),
    rf(16845, 2, 0x0000, 6),
    rf(16846, 5, 0x0000, 0),
    rf(16847, 1, 0x0000, 8),
    rf(16841, 2, 0x0000, 4),
    rf(16842, 2, 0x0000, 6),
    rf(16843, 17, 0xC000, 0),
    rf(16531, 4, 0x0000, 0),
    rf(16532, 4, 0x0000, 4),
    rf(16533, 14, 0x0000, 8),
    rf(16534, 4, 0x0000, 12),
    rf(23, 5, 0x0000, 32),
    rf(16014, 14, 0x0000, 36),
    rf(16450, 6, 0xC000, 40),
    rf(16499, 5, 0x0000, 44),
    rf(16504, 12, 0x4000, 48),
    rf(16530, 19, 0xC000, 84),
    rf(16780, 16, 0x4000, 88),
    rf(16840, 18, 0x4000, 108),
    rf(17000, 65535, 0xA000, 116),
    rf(17100, 14, 0x0000, 120),
    rf(17101, 14, 0x0000, 124),
    rf(17102, 10, 0x0000, 0),
    rf(17103, 10, 0x0000, 16),
    rf(16641, 5, 0x8000, 0),
    rf(16642, 8, 0x8000, 4),
    rf(16643, 0, 0x8000, 8),
    rf(16644, 4, 0x8000, 12),
    rf(16645, 14, 0x8000, 16),
    rf(16646, 10, 0x8000, 20),
    rf(16647, 13, 0x8000, 24),
    rf(16613, 5, 0x0000, 0),
    rf(16614, 5, 0x0000, 4),
    rf(16615, 5, 0x0000, 8),
    rf(16616, 5, 0x0000, 12),
    rf(16618, 5, 0x0000, 16),
    rf(16619, 5, 0x0000, 20),
    rf(16620, 5, 0x0000, 24),
    rf(16621, 4, 0x0000, 28),
    rf(16622, 5, 0x0000, 32),
    rf(16624, 21, 0x4000, 36),
    rf(16625, 5, 0x0000, 64),
    rf(16627, 5, 0x0000, 68),
    rf(16640, 21, 0x4000, 72),
    rf(16722, 0, 0x0000, 30),
    rf(16723, 2, 0x0000, 28),
    rf(16724, 0, 0x0000, 31),
    rf(16725, 21, 0x4000, 0),
    rf(16726, 0, 0x0000, 32),
    rf(16731, 4, 0x0000, 0),
    rf(16732, 0, 0x0000, 48),
    rf(16733, 0, 0x0000, 49),
    rf(16734, 5, 0x0000, 4),
    rf(16735, 5, 0x0000, 8),
    rf(16736, 5, 0x0000, 12),
    rf(16737, 5, 0x0000, 16),
    rf(16738, 21, 0x4000, 20),
    rf(16720, 23, 0x6000, 0),
    rf(16730, 24, 0xC000, 4),
    rf(3, 14, 0x0000, 16),
    rf(4, 10, 0x0000, 0),
    rf(23, 5, 0x0000, 20),
    rf(1001, 5, 0x0000, 24),
    rf(1002, 5, 0x0000, 28),
    rf(1011, 4, 0x0000, 32),
    rf(1013, 5, 0x8000, 36),
    rf(1014, 5, 0x8000, 40),
    rf(1015, 5, 0x8000, 44),
    rf(1018, 5, 0x8000, 48),
    rf(1019, 14, 0x8000, 52),
    rf(1020, 5, 0x0000, 56),
    rf(1021, 5, 0x0000, 60),
    rf(16222, 14, 0x0000, 64),
    rf(16224, 0, 0x0000, 88),
    rf(16225, 0, 0x0000, 89),
    rf(16228, 0, 0x0000, 90),
    rf(16229, 0, 0x0000, 91),
    rf(16230, 5, 0x0000, 68),
    rf(16231, 0, 0x0000, 92),
    rf(16232, 0, 0x0000, 93),
    rf(16233, 5, 0x0000, 72),
    rf(16234, 4, 0x0000, 76),
    rf(16237, 0, 0x0000, 94),
    rf(16250, 0, 0x0000, 95),
    rf(16623, 22, 0xC000, 80),
    rf(17000, 65535, 0xA000, 84),
    rf(16465, 4, 0x0000, 0),
    rf(16466, 4, 0x0000, 4),
    rf(16300, 8, 0x0000, 0),
    rf(16353, 2, 0x0000, 4),
    rf(16300, 8, 0x0000, 0),
    rf(16301, 8, 0x0000, 4),
    rf(16353, 2, 0x0000, 8),
    rf(16300, 8, 0x0000, 0),
    rf(16301, 8, 0x0000, 4),
    rf(16302, 8, 0x0000, 8),
    rf(16303, 5, 0x0000, 12),
    rf(16304, 5, 0x0000, 16),
    rf(16353, 2, 0x0000, 20),
    rf(16305, 4, 0x8000, 0),
    rf(16306, 4, 0x8000, 4),
    rf(16307, 4, 0x8000, 8),
    rf(16350, 65535, 0xA000, 12),
    rf(16351, 65535, 0xA000, 16),
    rf(16352, 65535, 0xA000, 20),
    rf(16468, 5, 0x8000, 24),
    rf(16324, 8, 0x0000, 0),
    rf(16325, 0, 0x0000, 8),
    rf(16326, 0, 0x8000, 4),
    rf(3, 14, 0x0000, 48),
    rf(4, 10, 0x0000, 0),
    rf(5, 13, 0x0000, 16),
    rf(23, 5, 0x0000, 52),
    rf(16201, 0, 0x0000, 180),
    rf(16209, 31, 0x6000, 56),
    rf(16210, 26, 0xC000, 60),
    rf(16211, 26, 0xC000, 64),
    rf(16212, 5, 0x0000, 68),
    rf(16218, 4, 0x0000, 72),
    rf(16219, 26, 0xC000, 76),
    rf(16220, 0, 0x0000, 181),
    rf(16221, 14, 0x0000, 80),
    rf(16222, 14, 0x0000, 84),
    rf(16226, 5, 0x0000, 88),
    rf(16227, 5, 0x8000, 92),
    rf(16250, 0, 0x0000, 182),
    rf(16254, 5, 0x0000, 96),
    rf(16256, 4, 0x0000, 100),
    rf(16262, 8, 0x0000, 104),
    rf(16263, 5, 0x0000, 108),
    rf(16279, 1, 0x0000, 183),
    rf(16320, 32, 0x4000, 112),
    rf(16451, 4, 0x0000, 124),
    rf(16453, 5, 0x0000, 128),
    rf(16454, 0, 0x0000, 184),
    rf(16455, 0, 0x0000, 185),
    rf(16457, 0, 0x0000, 186),
    rf(16458, 0, 0x0000, 187),
    rf(16459, 0, 0x0000, 188),
    rf(16460, 0, 0x0000, 189),
    rf(16463, 0, 0x0000, 190),
    rf(16464, 27, 0xC000, 132),
    rf(16467, 0, 0x0000, 191),
    rf(16469, 1, 0x0000, 192),
    rf(16470, 0, 0x0000, 193),
    rf(16474, 0, 0x0000, 194),
    rf(16475, 8, 0x0000, 136),
    rf(16476, 8, 0x0000, 140),
    rf(16477, 10, 0x0000, 32),
    rf(16478, 14, 0x0000, 144),
    rf(16479, 0, 0x0000, 195),
    rf(16480, 0, 0x0000, 196),
    rf(16481, 5, 0x0000, 148),
    rf(16600, 4, 0x0000, 152),
    rf(16612, 4, 0x0000, 156),
    rf(16623, 22, 0xC000, 160),
    rf(16721, 23, 0xC000, 164),
    rf(16740, 25, 0x4000, 168),
    rf(17000, 65535, 0xA000, 176),
    rf(3, 14, 0x0000, 32),
    rf(4, 10, 0x0000, 0),
    rf(5, 13, 0x0000, 16),
    rf(23, 5, 0x0000, 36),
    rf(16100, 2, 0x0000, 124),
    rf(16102, 0, 0x0000, 128),
    rf(16201, 0, 0x0000, 129),
    rf(16220, 0, 0x0000, 130),
    rf(16221, 14, 0x0000, 40),
    rf(16222, 14, 0x0000, 44),
    rf(16223, 26, 0xC000, 48),
    rf(16226, 5, 0x0000, 52),
    rf(16250, 0, 0x0000, 131),
    rf(16251, 5, 0x0000, 56),
    rf(16252, 5, 0x0000, 60),
    rf(16253, 5, 0x0000, 64),
    rf(16254, 5, 0x0000, 68),
    rf(16255, 17, 0x0000, 72),
    rf(16257, 2, 0x0000, 126),
    rf(16258, 5, 0x0000, 80),
    rf(16259, 0, 0x0000, 132),
    rf(16260, 5, 0x0000, 84),
    rf(16261, 5, 0x0000, 88),
    rf(16262, 8, 0x0000, 92),
    rf(16453, 5, 0x0000, 96),
    rf(16455, 0, 0x0000, 133),
    rf(16601, 0, 0x0000, 134),
    rf(16602, 4, 0x0000, 100),
    rf(16623, 22, 0xC000, 104),
    rf(16721, 23, 0xC000, 108),
    rf(16740, 25, 0x4000, 112),
    rf(17000, 65535, 0xA000, 120),
    rf(3, 14, 0x0000, 32),
    rf(4, 10, 0x0000, 0),
    rf(5, 13, 0x0000, 16),
    rf(23, 5, 0x0000, 36),
    rf(16101, 10, 0x8000, 40),
    rf(16112, 5, 0x0000, 44),
    rf(16201, 0, 0x0000, 72),
    rf(16221, 14, 0x0000, 48),
    rf(16222, 14, 0x0000, 52),
    rf(16721, 23, 0xC000, 56),
    rf(16740, 25, 0x4000, 60),
    rf(17000, 65535, 0xA000, 68),
    rf(3, 14, 0x0000, 32),
    rf(4, 10, 0x0000, 0),
    rf(5, 13, 0x0000, 16),
    rf(23, 5, 0x0000, 36),
    rf(16101, 10, 0x8000, 40),
    rf(16103, 0, 0x0000, 84),
    rf(16104, 0, 0x0000, 85),
    rf(16105, 5, 0x0000, 44),
    rf(16106, 5, 0x0000, 48),
    rf(16107, 5, 0x0000, 52),
    rf(16112, 5, 0x0000, 56),
    rf(16201, 0, 0x0000, 86),
    rf(16221, 14, 0x0000, 60),
    rf(16222, 14, 0x0000, 64),
    rf(16721, 23, 0xC000, 68),
    rf(16740, 25, 0x4000, 72),
    rf(17000, 65535, 0xA000, 80),
    rf(3, 14, 0x0000, 32),
    rf(4, 10, 0x0000, 0),
    rf(5, 13, 0x0000, 16),
    rf(23, 5, 0x0000, 36),
    rf(16101, 10, 0x8000, 40),
    rf(16110, 5, 0x0000, 44),
    rf(16112, 5, 0x0000, 48),
    rf(16201, 0, 0x0000, 76),
    rf(16221, 14, 0x0000, 52),
    rf(16222, 14, 0x0000, 56),
    rf(16721, 23, 0xC000, 60),
    rf(16740, 25, 0x4000, 64),
    rf(17000, 65535, 0xA000, 72),
    rf(3, 14, 0x0000, 32),
    rf(4, 10, 0x0000, 0),
    rf(5, 13, 0x0000, 16),
    rf(23, 5, 0x0000, 36),
    rf(16101, 10, 0x8000, 40),
    rf(16108, 14, 0x0000, 44),
    rf(16112, 5, 0x0000, 48),
    rf(16201, 0, 0x0000, 76),
    rf(16221, 14, 0x0000, 52),
    rf(16222, 14, 0x0000, 56),
    rf(16721, 23, 0xC000, 60),
    rf(16740, 25, 0x4000, 64),
    rf(17000, 65535, 0xA000, 72),
    rf(4, 10, 0x0000, 0),
    rf(23, 5, 0x0000, 16),
    rf(16222, 14, 0x0000, 20),
    rf(16900, 14, 0x0000, 24),
    rf(16901, 5, 0x0000, 28),
    rf(16902, 14, 0x0000, 32),
    rf(16903, 8, 0x0000, 36),
    rf(16904, 8, 0x0000, 40),
    rf(16905, 8, 0x0000, 44),
    rf(16906, 8, 0x0000, 48),
    rf(16907, 8, 0x0000, 52),
    rf(16908, 8, 0x0000, 56),
    rf(16909, 8, 0x0000, 60),
    rf(16910, 8, 0x0000, 64),
    rf(16911, 8, 0x0000, 68),
    rf(16912, 5, 0x0000, 72),
    rf(16913, 5, 0x0000, 76),
    rf(16914, 8, 0x0000, 80),
    rf(16915, 8, 0x0000, 84),
    rf(16916, 8, 0x0000, 88),
    rf(16917, 8, 0x0000, 92),
    rf(16918, 5, 0x0000, 96),
    rf(16919, 5, 0x0000, 100),
    rf(3, 14, 0x0000, 32),
    rf(4, 10, 0x0000, 0),
    rf(5, 13, 0x0000, 16),
    rf(23, 5, 0x0000, 36),
    rf(16101, 10, 0x8000, 40),
    rf(16108, 14, 0x0000, 44),
    rf(16111, 39, 0xC000, 48),
    rf(16112, 5, 0x0000, 52),
    rf(16201, 0, 0x0000, 80),
    rf(16221, 14, 0x0000, 56),
    rf(16222, 14, 0x0000, 60),
    rf(16721, 23, 0xC000, 64),
    rf(16740, 25, 0x4000, 68),
    rf(17000, 65535, 0xA000, 76),
    rf(3, 14, 0x0000, 32),
    rf(4, 10, 0x0000, 0),
    rf(5, 13, 0x0000, 16),
    rf(23, 5, 0x0000, 36),
    rf(16101, 10, 0x8000, 40),
    rf(16112, 5, 0x0000, 44),
    rf(16113, 5, 0x0000, 48),
    rf(16114, 5, 0x0000, 52),
    rf(16115, 8, 0x0000, 56),
    rf(16116, 8, 0x0000, 60),
    rf(16201, 0, 0x0000, 88),
    rf(16221, 14, 0x0000, 64),
    rf(16222, 14, 0x0000, 68),
    rf(16721, 23, 0xC000, 72),
    rf(16740, 25, 0x4000, 76),
    rf(17000, 65535, 0xA000, 84),
    rf(4, 10, 0x0000, 0),
    rf(5, 13, 0x0000, 16),
    rf(23, 5, 0x0000, 32),
    rf(16221, 14, 0x0000, 36),
    rf(16222, 14, 0x0000, 40),
    rf(16603, 5, 0x0000, 44),
    rf(16604, 0, 0x0000, 76),
    rf(16605, 8, 0x0000, 48),
    rf(16606, 8, 0x0000, 52),
    rf(16607, 8, 0x0000, 56),
    rf(16608, 5, 0x0000, 60),
    rf(16609, 4, 0x0000, 64),
    rf(16610, 0, 0x0000, 77),
    rf(16611, 0, 0x0000, 78),
    rf(16750, 5, 0x0000, 68),
    rf(16751, 5, 0x0000, 72),
    rf(16752, 0, 0x0000, 79),
    rf(4, 10, 0x0000, 0),
    rf(5, 13, 0x0000, 16),
    rf(23, 5, 0x0000, 32),
    rf(16201, 0, 0x0000, 56),
    rf(16222, 14, 0x0000, 36),
    rf(16710, 0, 0x0000, 57),
    rf(16711, 0, 0x0000, 58),
    rf(16712, 14, 0x0000, 40),
    rf(16713, 4, 0x0000, 44),
    rf(16714, 17, 0x0000, 48),
    rf(3, 14, 0x0000, 16),
    rf(4, 10, 0x0000, 0),
    rf(23, 5, 0x0000, 20),
    rf(16150, 5, 0x0000, 24),
    rf(16151, 5, 0x0000, 28),
    rf(16152, 5, 0x0000, 32),
    rf(16153, 5, 0x0000, 36),
    rf(16154, 4, 0x8000, 40),
    rf(16155, 4, 0x8000, 44),
    rf(16156, 26, 0xC000, 48),
    rf(16221, 14, 0x0000, 52),
    rf(16222, 14, 0x0000, 56),
    rf(16226, 5, 0x0000, 60),
    rf(1, 14, 0x0000, 0),
    rf(23, 4, 0x0000, 4),
    rf(16010, 34, 0xC000, 8),
    rf(16011, 33, 0xC000, 12),
    rf(16012, 65535, 0xA000, 16),
    rf(16013, 42, 0xC000, 20),
    rf(16015, 43, 0xC000, 24),
    rf(16016, 0, 0x8000, 28),
    rf(16017, 44, 0xC000, 32),
    rf(16018, 5, 0x8000, 36),
    rf(16019, 39, 0xC000, 40),
    rf(16020, 5, 0x0000, 44),
    rf(16623, 22, 0xC000, 48),
    rf(17000, 65535, 0xA000, 52),
    rf(16311, 4, 0x0000, 0),
    rf(16312, 14, 0x0000, 4),
    rf(16319, 14, 0x0000, 8),
    rf(16331, 1, 0x0000, 12),
    rf(16305, 4, 0x8000, 0),
    rf(16306, 4, 0x8000, 4),
    rf(16307, 4, 0x8000, 8),
    rf(16308, 46, 0xC000, 12),
    rf(16313, 46, 0xC000, 16),
    rf(16314, 46, 0xC000, 20),
    rf(16315, 46, 0xC000, 24),
    rf(16316, 46, 0xC000, 28),
    rf(16317, 4, 0x0000, 32),
    rf(16318, 1, 0x0000, 60),
    rf(16329, 1, 0x0000, 61),
    rf(16339, 14, 0x0000, 36),
    rf(16340, 14, 0x0000, 40),
    rf(16350, 65535, 0xA000, 44),
    rf(16351, 65535, 0xA000, 48),
    rf(16352, 65535, 0xA000, 52),
    rf(16468, 5, 0x8000, 56),
    rf(16818, 4, 0x0000, 0),
    rf(16819, 4, 0x0000, 4),
    rf(16825, 0, 0x0000, 26),
    rf(16826, 0, 0x0000, 27),
    rf(16827, 2, 0x0000, 24),
    rf(16828, 5, 0x0000, 8),
    rf(16829, 5, 0x0000, 12),
    rf(16837, 14, 0x0000, 16),
    rf(16838, 14, 0x0000, 20),
    rf(16824, 48, 0xC000, 0),
    rf(16823, 0, 0x0000, 12),
    rf(16824, 48, 0xC000, 0),
    rf(16832, 0, 0x0000, 13),
    rf(16833, 0, 0x0000, 14),
    rf(16834, 0, 0x0000, 15),
    rf(16835, 0, 0x8000, 4),
    rf(16836, 49, 0xC000, 8),
    rf(16473, 3, 0x0000, 0),
    rf(16321, 2, 0x0000, 12),
    rf(16322, 0, 0x0000, 16),
    rf(16324, 8, 0x0000, 0),
    rf(16325, 0, 0x0000, 17),
    rf(16326, 0, 0x8000, 4),
    rf(16327, 2, 0x0000, 14),
    rf(16328, 14, 0x0000, 8),
    rf(3, 14, 0x0000, 32),
    rf(4, 10, 0x0000, 0),
    rf(5, 13, 0x0000, 16),
    rf(23, 5, 0x0000, 36),
    rf(16201, 0, 0x0000, 236),
    rf(16203, 1, 0x0000, 237),
    rf(16209, 47, 0x6000, 40),
    rf(16210, 26, 0xC000, 44),
    rf(16211, 26, 0xC000, 48),
    rf(16212, 5, 0x0000, 52),
    rf(16218, 4, 0x0000, 56),
    rf(16219, 26, 0xC000, 60),
    rf(16220, 0, 0x0000, 238),
    rf(16221, 14, 0x0000, 64),
    rf(16222, 14, 0x0000, 68),
    rf(16226, 5, 0x0000, 72),
    rf(16227, 5, 0x8000, 76),
    rf(16250, 0, 0x0000, 239),
    rf(16254, 5, 0x0000, 80),
    rf(16255, 17, 0x0000, 84),
    rf(16256, 4, 0x0000, 92),
    rf(16262, 8, 0x0000, 96),
    rf(16263, 5, 0x0000, 100),
    rf(16279, 1, 0x0000, 240),
    rf(16280, 5, 0x0000, 104),
    rf(16281, 0, 0x0000, 241),
    rf(16282, 0, 0x0000, 242),
    rf(16320, 52, 0x4000, 108),
    rf(16332, 8, 0x0000, 128),
    rf(16333, 8, 0x0000, 132),
    rf(16334, 8, 0x0000, 136),
    rf(16335, 8, 0x0000, 140),
    rf(16336, 8, 0x0000, 144),
    rf(16337, 8, 0x0000, 148),
    rf(16338, 8, 0x0000, 152),
    rf(16451, 4, 0x0000, 156),
    rf(16453, 5, 0x0000, 160),
    rf(16454, 0, 0x0000, 243),
    rf(16455, 0, 0x0000, 244),
    rf(16456, 1, 0x0000, 245),
    rf(16457, 0, 0x0000, 246),
    rf(16458, 0, 0x0000, 247),
    rf(16459, 0, 0x0000, 248),
    rf(16460, 0, 0x0000, 249),
    rf(16463, 0, 0x0000, 250),
    rf(16464, 27, 0xC000, 164),
    rf(16467, 0, 0x0000, 251),
    rf(16469, 1, 0x0000, 252),
    rf(16470, 0, 0x0000, 253),
    rf(16471, 51, 0xC000, 168),
    rf(16472, 51, 0xC000, 172),
    rf(16474, 0, 0x0000, 254),
    rf(16475, 8, 0x0000, 176),
    rf(16600, 4, 0x0000, 180),
    rf(16612, 4, 0x0000, 184),
    rf(16623, 22, 0xC000, 188),
    rf(16721, 23, 0xC000, 192),
    rf(16740, 25, 0x4000, 196),
    rf(16821, 0, 0x0000, 255),
    rf(16822, 50, 0x4000, 204),
    rf(16950, 0, 0x8000, 220),
    rf(16951, 14, 0x0000, 224),
    rf(16952, 14, 0x0000, 228),
    rf(17000, 65535, 0xA000, 232),
    rf(16208, 53, 0x6000, 0),
    rf(16295, 8, 0x0000, 4),
    rf(16296, 0, 0x0000, 12),
    rf(16298, 5, 0x0000, 8),
    rf(16321, 2, 0x0000, 8),
    rf(16322, 0, 0x0000, 12),
    rf(16324, 8, 0x0000, 0),
    rf(16325, 0, 0x0000, 13),
    rf(16326, 0, 0x8000, 4),
    rf(16327, 2, 0x0000, 10),
    rf(3, 14, 0x0000, 32),
    rf(4, 10, 0x0000, 0),
    rf(5, 13, 0x0000, 16),
    rf(23, 5, 0x0000, 36),
    rf(16201, 0, 0x0000, 192),
    rf(16203, 1, 0x0000, 193),
    rf(16209, 47, 0x6000, 40),
    rf(16210, 26, 0xC000, 44),
    rf(16211, 26, 0xC000, 48),
    rf(16212, 5, 0x0000, 52),
    rf(16218, 4, 0x0000, 56),
    rf(16219, 26, 0xC000, 60),
    rf(16220, 0, 0x0000, 194),
    rf(16221, 14, 0x0000, 64),
    rf(16222, 14, 0x0000, 68),
    rf(16226, 5, 0x0000, 72),
    rf(16227, 5, 0x8000, 76),
    rf(16250, 0, 0x0000, 195),
    rf(16254, 5, 0x0000, 80),
    rf(16255, 17, 0x0000, 84),
    rf(16256, 4, 0x0000, 92),
    rf(16262, 8, 0x0000, 96),
    rf(16263, 5, 0x0000, 100),
    rf(16279, 1, 0x0000, 196),
    rf(16280, 5, 0x0000, 104),
    rf(16281, 0, 0x0000, 197),
    rf(16282, 0, 0x0000, 198),
    rf(16320, 55, 0x4000, 108),
    rf(16451, 4, 0x0000, 124),
    rf(16453, 5, 0x0000, 128),
    rf(16454, 0, 0x0000, 199),
    rf(16455, 0, 0x0000, 200),
    rf(16456, 1, 0x0000, 201),
    rf(16457, 0, 0x0000, 202),
    rf(16458, 0, 0x0000, 203),
    rf(16459, 0, 0x0000, 204),
    rf(16460, 0, 0x0000, 205),
    rf(16463, 0, 0x0000, 206),
    rf(16464, 27, 0xC000, 132),
    rf(16467, 0, 0x0000, 207),
    rf(16469, 1, 0x0000, 208),
    rf(16470, 0, 0x0000, 209),
    rf(16471, 51, 0xC000, 136),
    rf(16472, 51, 0xC000, 140),
    rf(16474, 0, 0x0000, 210),
    rf(16475, 8, 0x0000, 144),
    rf(16600, 4, 0x0000, 148),
    rf(16612, 4, 0x0000, 152),
    rf(16623, 22, 0xC000, 156),
    rf(16721, 23, 0xC000, 160),
    rf(16740, 25, 0x4000, 164),
    rf(16821, 0, 0x0000, 211),
    rf(16822, 50, 0x4000, 172),
    rf(17000, 65535, 0xA000, 188),
    rf(16402, 14, 0x0000, 0),
    rf(16403, 4, 0x0000, 4),
    rf(16404, 4, 0x0000, 8),
    rf(16405, 4, 0x0000, 12),
    rf(16406, 4, 0x0000, 16),
    rf(16401, 57, 0xC000, 0),
    rf(16521, 14, 0x8000, 4),
    rf(16276, 4, 0x0000, 0),
    rf(16277, 5, 0x0000, 4),
    rf(16297, 17, 0x0000, 8),
    rf(16284, 4, 0x0000, 0),
    rf(16285, 4, 0x0000, 4),
    rf(16286, 4, 0x0000, 8),
    rf(16287, 4, 0x0000, 12),
    rf(16289, 4, 0x0000, 0),
    rf(23, 5, 0x0000, 0),
    rf(16204, 56, 0xC000, 4),
    rf(16210, 26, 0xC000, 8),
    rf(16211, 26, 0xC000, 12),
    rf(16212, 5, 0x0000, 16),
    rf(16226, 5, 0x0000, 20),
    rf(16227, 5, 0x8000, 24),
    rf(16270, 4, 0x0000, 28),
    rf(16274, 4, 0x0000, 32),
    rf(16275, 59, 0xC000, 36),
    rf(16278, 4, 0x0000, 40),
    rf(16288, 60, 0xC000, 44),
    rf(16290, 61, 0xC000, 48),
    rf(16291, 0, 0x0000, 68),
    rf(16292, 0, 0x0000, 69),
    rf(16293, 0, 0x0000, 70),
    rf(16294, 0, 0x0000, 71),
    rf(16299, 0, 0x0000, 72),
    rf(16310, 8, 0x0000, 52),
    rf(16400, 58, 0x4000, 56),
    rf(16503, 4, 0x8000, 64),
    rf(16631, 4, 0x0000, 0),
    rf(16632, 4, 0x0000, 4),
    rf(16633, 4, 0x0000, 8),
    rf(16634, 4, 0x0000, 12),
    rf(16635, 4, 0x0000, 16),
    rf(16670, 5, 0x0000, 0),
    rf(16671, 4, 0x0000, 4),
    rf(16672, 4, 0x0000, 8),
    rf(16673, 21, 0x4000, 12),
    rf(16674, 14, 0x0000, 40),
    rf(16675, 14, 0x8000, 44),
    rf(16631, 4, 0x0000, 0),
    rf(16632, 4, 0x0000, 4),
    rf(16633, 4, 0x0000, 8),
    rf(16634, 4, 0x0000, 12),
    rf(16635, 4, 0x0000, 16),
    rf(16650, 64, 0x4000, 20),
    rf(16630, 65535, 0xA000, 0),
    rf(16701, 5, 0x0000, 0),
    rf(16702, 5, 0x0000, 4),
    rf(16626, 5, 0x0000, 0),
    rf(16636, 66, 0x4000, 4),
    rf(16700, 67, 0x4000, 8),
    rf(16007, 0, 0x0000, 8),
    rf(16770, 5, 0x0000, 0),
    rf(16771, 5, 0x0000, 4),
    rf(16501, 4, 0x0000, 0),
    rf(16502, 4, 0x0000, 4),
    rf(16420, 14, 0x0000, 0),
    rf(16421, 14, 0x0000, 4),
    rf(16422, 14, 0x0000, 8),
    rf(16423, 14, 0x0000, 12),
    rf(16424, 14, 0x0000, 16),
    rf(16425, 14, 0x0000, 20),
    rf(16426, 14, 0x0000, 24),
    rf(16427, 14, 0x0000, 28),
    rf(16428, 14, 0x0000, 32),
    rf(16429, 14, 0x0000, 36),
    rf(16430, 14, 0x0000, 40),
    rf(16971, 4, 0x0000, 8),
    rf(16972, 4, 0x0000, 12),
    rf(16973, 6, 0x0000, 0),
    rf(16974, 14, 0x0000, 16),
    rf(16988, 5, 0x0000, 0),
    rf(16989, 5, 0x0000, 4),
    rf(16994, 4, 0x0000, 0),
    rf(16995, 4, 0x0000, 4),
    rf(16991, 4, 0x0000, 0),
    rf(16992, 14, 0x0000, 4),
    rf(16993, 5, 0x0000, 8),
    rf(16996, 74, 0xC000, 12),
    rf(16971, 4, 0x0000, 8),
    rf(16972, 4, 0x0000, 12),
    rf(16973, 6, 0x0000, 0),
    rf(16976, 14, 0x0000, 16),
    rf(16977, 5, 0x0000, 20),
    rf(16978, 5, 0x0000, 24),
    rf(16979, 5, 0x0000, 28),
    rf(16980, 5, 0x0000, 32),
    rf(16981, 5, 0x0000, 36),
    rf(16982, 5, 0x0000, 40),
    rf(16983, 5, 0x0000, 44),
    rf(16984, 4, 0x8000, 48),
    rf(16985, 4, 0x8000, 52),
    rf(16986, 4, 0x8000, 56),
    rf(16987, 73, 0xC000, 60),
    rf(16990, 75, 0xC000, 64),
    rf(16970, 72, 0xC000, 0),
    rf(16975, 76, 0xC000, 4),
];

const SAVE_TEMPLATES: [RawTemplate; 78] = [
    rt([0, 0, 0, 0], 272, 0, 9),
    rt(*b"SVI1", 8, 9, 2),
    rt(*b"SVF1", 8, 11, 2),
    rt(*b"SVS1", 8, 13, 2),
    rt(*b"SVO1", 8, 15, 2),
    rt(*b"SVR1", 8, 17, 2),
    rt(*b"GMG1", 8, 19, 2),
    rt(*b"QEST", 40, 21, 9),
    rt(*b"PDST", 8, 30, 2),
    rt(*b"CLIN", 12, 32, 3),
    rt(*b"CONV", 4, 35, 1),
    rt(*b"GROU", 8, 36, 4),
    rt(*b"JRNL", 36, 40, 8),
    rt(*b"MAPL", 20, 48, 7),
    rt(*b"MAPR", 8, 55, 2),
    rt(*b"MAPO", 24, 57, 6),
    rt(*b"WRLD", 20, 63, 5),
    rt(*b"PTAI", 12, 68, 4),
    rt(*b"PTAA", 8, 72, 3),
    rt(*b"AMBD", 16, 75, 4),
    rt(*b"MODU", 128, 79, 13),
    rt(*b"DTA1", 28, 92, 7),
    rt(*b"GME1", 100, 99, 13),
    rt(*b"CMD1", 36, 112, 5),
    rt(*b"SAC1", 52, 117, 8),
    rt(*b"CAQ1", 8, 125, 2),
    rt(*b"ITL1", 96, 127, 27),
    rt(*b"CSR1", 8, 154, 2),
    rt(*b"SMPL", 8, 156, 2),
    rt(*b"ATTR", 12, 158, 3),
    rt(*b"DPLT", 24, 161, 6),
    rt(*b"CRS1", 28, 167, 7),
    rt(*b"APC1", 12, 174, 3),
    rt(*b"CRE1", 208, 177, 50),
    rt(*b"PLC1", 144, 227, 32),
    rt(*b"TRGR", 80, 259, 12),
    rt(*b"TRTP", 96, 271, 17),
    rt(*b"TRAT", 80, 288, 13),
    rt(*b"TRAR", 80, 301, 13),
    rt(*b"SND1", 112, 314, 23),
    rt(*b"TRAV", 96, 337, 14),
    rt(*b"TRAM", 96, 351, 16),
    rt(*b"AOE1", 80, 367, 17),
    rt(*b"WPT1", 64, 384, 10),
    rt(*b"STO1", 64, 394, 13),
    rt(*b"ARE1", 56, 407, 14),
    rt(*b"CQS1", 16, 421, 4),
    rt(*b"CPS1", 64, 425, 17),
    rt(*b"PTE1", 28, 442, 9),
    rt(*b"PTL1", 4, 451, 1),
    rt(*b"PTT1", 16, 452, 7),
    rt(*b"CMA1", 2, 459, 1),
    rt(*b"APP1", 20, 460, 7),
    rt(*b"CRP1", 256, 467, 64),
    rt(*b"PLYR", 16, 531, 4),
    rt(*b"APL1", 16, 535, 6),
    rt(*b"CRL1", 224, 541, 54),
    rt(*b"PLEN", 20, 595, 5),
    rt(*b"PLMR", 8, 600, 2),
    rt(*b"APRV", 16, 602, 3),
    rt(*b"PTIT", 16, 605, 4),
    rt(*b"PTNI", 4, 609, 1),
    rt(*b"PRTY", 76, 610, 21),
    rt(*b"EBAS", 20, 631, 5),
    rt(*b"SCE1", 48, 636, 6),
    rt(*b"ESCR", 68, 642, 6),
    rt(*b"AIMS", 4, 648, 1),
    rt(*b"WLDT", 8, 649, 2),
    rt(*b"GMST", 16, 651, 3),
    rt(*b"VERS", 12, 654, 3),
    rt(*b"WDBE", 8, 657, 2),
    rt(*b"ADIN", 44, 659, 11),
    rt(*b"SSFE", 24, 670, 4),
    rt(*b"SSFA", 8, 674, 2),
    rt(*b"SSFI", 8, 676, 2),
    rt(*b"SEQP", 16, 678, 4),
    rt(*b"SSFL", 72, 682, 16),
    rt(*b"SSF1", 8, 698, 2),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::File;
    use crate::save::area::SavedMapNote;
    use crate::save::meta::Version;
    use crate::save::trigger::SavedMusic;

    #[test]
    fn blank_save_has_valid_header_and_supported_version() {
        let bytes = blank();
        let file = File::parse(&bytes).expect("valid GFF4");
        assert_eq!(file.file_type(), "SAVE");
        assert_eq!(file.type_version(), "V1.1");
        assert_eq!(file.templates().len(), 78);

        let parsed = Save::parse(&bytes).expect("valid Save");
        assert_eq!(parsed.version.build, DEFAULT_BUILD_NUMBER);
        assert_eq!(parsed.version.save_version, DEFAULT_SAVE_VERSION);
        assert!(parsed.version.supported());
        assert!(!parsed.version.cheat_used);
        assert!(parsed.hero.is_none());
        assert!(parsed.areas.is_empty());
        assert!(parsed.events.is_empty());
        assert!(parsed.add_ins.is_empty());
        assert_eq!(parsed.story, StorySoFar::default());
    }

    #[test]
    fn blank_metadata_matches_engine_layout() {
        let bytes = blank_metadata();
        let file = File::parse(&bytes).expect("valid GFF4");
        assert_eq!(file.file_type(), "SVMT");
        assert_eq!(file.type_version(), "V1.1");
        assert_eq!(file.data_offset(), 0xBC);

        let parsed = Meta::parse(&bytes).expect("valid Meta");
        assert_eq!(parsed.modules, "single player;");
        assert_eq!(parsed.module_overrides, "SP;");
        assert!(parsed.area.is_empty());
        assert!(parsed.character.is_empty());
        assert_eq!(parsed.seconds_played, 0);
        assert_eq!(parsed.level, 0);
    }

    #[test]
    fn metadata_round_trips() {
        let meta = Meta {
            area: "Castle Cousland".to_owned(),
            character: "Aedan".to_owned(),
            name: "Before the feast".to_owned(),
            seconds_played: 1234,
            level: 3,
            class: 1,
            gender: 1,
            race: 3,
            background: 5,
            story: "The journey begins.".to_owned(),
            modules: "single player;".to_owned(),
            module_overrides: "SP;".to_owned(),
        };
        let bytes = write_metadata(&meta);
        let parsed = Meta::parse(&bytes).expect("valid Meta");
        assert_eq!(parsed, meta);
    }

    #[test]
    fn full_save_round_trips() {
        let sample_data = DataArrays {
            ints: vec![1, -2, 3],
            floats: vec![0.5, -1.25],
            bools: vec![0, 1],
            objects: vec![10, 20],
            strings: vec!["alpha".to_owned(), "beta".to_owned()],
            vectors: vec![[1.0, 2.0, 3.0]],
            quaternions: vec![[0.0, 0.0, 0.0, 1.0]],
        };
        let sample_vars = vec![
            Var {
                name: "v_int".to_owned(),
                value: VarValue::Int(-42),
            },
            Var {
                name: "v_flt".to_owned(),
                value: VarValue::Float(2.5),
            },
            Var {
                name: "v_str".to_owned(),
                value: VarValue::Text("hello".to_owned()),
            },
            Var {
                name: "v_obj".to_owned(),
                value: VarValue::Object(999),
            },
            Var {
                name: "v_res".to_owned(),
                value: VarValue::Resource("gen00pt_main".to_owned()),
            },
        ];
        let sample_effect = SavedEffect {
            id: 7,
            kind: 101,
            duration_type: 1,
            duration_ms: 5000,
            elapsed_ms: 1200,
            animation: 3,
            saved_priority: Some(10),
            creator: 42,
            ability: 4001,
            flags: Some(5),
            engine: DataArrays::default(),
            data: sample_data.clone(),
        };
        let sample_item = SavedItem {
            id: Some(500),
            template: Some("gen_im_wep_mel_lsw_lsw".to_owned()),
            tag: Some("my_sword".to_owned()),
            position: Some([0.0, 0.0, 0.0]),
            cost: Some(1500),
            base_cost: Some(1000),
            stack: Some(1),
            ability: Some(0),
            properties: vec![1001],
            powers: vec![5],
            property_effects: vec![12],
            property_vfx: vec![0],
            subitems: vec!["rune_fire".to_owned()],
            crafting_recipe: Some(0),
            droppable: Some(true),
            damaged: Some(false),
            irremovable: Some(false),
            indestructible: Some(true),
            stealable: Some(false),
            infinite: None,
            plot: Some(false),
            material: Some(4),
            vars: vec![Var {
                name: "blade".to_owned(),
                value: VarValue::Int(1),
            }],
            effects: vec![sample_effect.clone()],
            current_vfx: None,
            current_vfx_power: Some(2),
            heraldry: None,
        };
        let hero = SavedCreature {
            plot_giver: Some(false),
            id: Some(100),
            template: Some("player".to_owned()),
            tag: Some("player".to_owned()),
            position: Some([10.0, 20.0, 1.5]),
            orientation: Some([0.0, 0.0, 0.0, 1.0]),
            looping_animation: Some(0),
            active: Some(true),
            follower_state: Some(1),
            event_script: Some("player_core".to_owned()),
            name_strref: Some(NULL),
            name: Some("Aedan".to_owned()),
            immortal: Some(false),
            plot: Some(false),
            group: Some(1),
            team: Some(1),
            race: Some(3),
            rank: Some(1),
            importance: None,
            no_perm_death: None,
            time_since_death: None,
            body_bag_id: Some(NO_OBJECT),
            stealth: Some(0),
            items_scaled: Some(false),
            can_level_up: Some(1),
            controllable: Some(true),
            interactive: Some(true),
            trackable: Some(true),
            non_party: Some(false),
            follower_substate: Some(0),
            follower_locked: Some(false),
            follower_follow: Some(true),
            roam_radius: None,
            roam_center: None,
            pool_name: None,
            pool_available: None,
            has_stats: true,
            spells: vec![10001],
            talents: vec![20001, 20002],
            skills: vec![30001],
            modal_abilities: vec![40001],
            stats: vec![
                Stat {
                    property: 1,
                    base: Some(15.0),
                    modifier: None,
                    current: None,
                    regen: None,
                    combat_regen: None,
                },
                Stat {
                    property: 2,
                    base: Some(12.0),
                    modifier: Some(3.0),
                    current: None,
                    regen: None,
                    combat_regen: None,
                },
                Stat {
                    property: 3,
                    base: Some(100.0),
                    modifier: Some(10.0),
                    current: Some(85.0),
                    regen: Some(2),
                    combat_regen: Some(1),
                },
            ],
            heroic_stats: vec![],
            heroic_party_stats: vec![],
            quickslots: vec![Quickslot {
                ability: 20001,
                item_tag: String::new(),
                template: String::new(),
                number: Some(0),
                bar: 0,
            }],
            has_quickbar: true,
            current_quickbar: Some(0),
            quickbar_locked: Some(true),
            auto_level_up: Some(0),
            module_names: Some("single player;".to_owned()),
            module_overrides: Some("SP;".to_owned()),
            appearance: SavedAppearance {
                kind: Some(10),
                gender: Some(1),
                original: Some(10),
                gore: Some(0.25),
                decapitated: Some(false),
                heraldry: Some(vec![0, 1, 2]),
                morph_name: Some("hm_cps_p01.mop".to_owned()),
            },
            equipment_set: Some(0),
            equipment: Some(vec![sample_item.clone()]),
            backpack: Some(vec![]),
            plot_items: Some(vec![]),
            money: Some(0),
            effects: vec![sample_effect],
            vars: sample_vars.clone(),
            morph: vec![0x47, 0x46, 0x46, 0x20],
            sound_set: Some("ss_pc_m_suave".to_owned()),
            class_ranks: Some(vec![(1, 3)]),
            commands: vec![SavedCommand {
                kind: 4,
                is_static: false,
                player_issued: true,
                data: DataArrays::default(),
            }],
            current_command: Some(SavedCommand {
                kind: 2,
                is_static: true,
                player_issued: false,
                data: DataArrays::default(),
            }),
            current_subactions: Some(vec![SavedSubaction {
                kind: 14,
                flag: true,
                interruptable: 1,
                elapsed_ms: 100,
                last_ms: 50,
                length_ms: 500,
                delay_ms: 0,
                data: DataArrays::default(),
            }]),
            tactics: Some(SavedTactics {
                enabled: true,
                dirty: false,
                preset_type: 2,
                preset_index: 1,
                entries: vec![SavedTacticEntry {
                    target_object: NO_OBJECT,
                    condition_object: NO_OBJECT,
                    enabled: true,
                    target: 1,
                    condition: 2,
                    command: 3,
                    command_param: 4,
                    item_tag: String::new(),
                    item_resref: String::new(),
                }],
                preset_list: vec![1, 2],
                custom: vec![vec![]],
            }),
            portrait: Some(SavedPortrait {
                pitch: Some(0.1),
                yaw: Some(-0.2),
                tint: None,
                expression: None,
                distance: Some(1.5),
                position_h: None,
                position_v: None,
            }),
        };

        let save = Save {
            campaign: SavedCampaign {
                id: 1,
                resource: "single player".to_owned(),
                creature_time_before_decay: None,
                vars: sample_vars,
                entry_area: "bhn100ar_castle_cousland".to_owned(),
                entry_area_list: "bhn100al_castle_cousland".to_owned(),
                entry_position: [1.0, 2.0, 3.0],
                entry_orientation: [0.0, 1.0, 0.0],
                groups: vec![(1, vec![2, 3])],
                journal_active: vec![SavedQuest {
                    resref: "bhn100pt_main".to_owned(),
                    parent: String::new(),
                    group: "main".to_owned(),
                    completed: false,
                    title: Some(1000),
                    text: Some(1001),
                    updated: true,
                    area: Some("bhn100ar_castle_cousland".to_owned()),
                    offer_id: None,
                }],
                journal_completed: vec![],
                journal_bare: vec![],
                plot_actions: vec![[10, 2, 1, 0]],
                plot_actions_enabled: true,
                plot_actions_set: 1,
                world_map: "ferelden".to_owned(),
                world_map_secondary: String::new(),
                world_map_gui: 2,
                world_map_pins: vec![("ferelden".to_owned(), "denerim".to_owned(), 2)],
                world_map_activated: vec![("ferelden".to_owned(), "denerim".to_owned())],
                world_map_maps: vec![SavedWorldMapMap {
                    tag: "ferelden".to_owned(),
                    player: "denerim".to_owned(),
                    before: vec![(1.0, 2.0)],
                    after: vec![(3.0, 4.0)],
                }],
                world_map_flashing: vec![("ferelden".to_owned(), "denerim".to_owned())],
                world_map_pin_names: vec![("ferelden".to_owned(), "denerim".to_owned(), 5555)],
                world_map_pin_last_states: vec![("ferelden".to_owned(), "denerim".to_owned(), 1)],
                world_map_last_pin: 7,
                plot_destinations: vec![("dest_tag".to_owned(), vec!["0123456789abcdef".to_owned()])],
                journal_groups: vec![SavedJournalGroup {
                    resref: "main".to_owned(),
                    priority: 1,
                    open_in_current: true,
                    open_in_completed: false,
                }],
                journal_conversations: vec![vec![[0, 12345, 1]]],
                journal_marked: "bhn100pt_main".to_owned(),
                journal_story_text: Some(9999),
                ambient_dialogs: vec![SavedBark {
                    owner: 10,
                    speaker: 11,
                    conversation: "bark_dlg".to_owned(),
                    line: 42,
                }],
            },
            hero: Some(hero),
            party: Some(SavedParty {
                id: 50,
                pool: vec![],
                backpack: Some(vec![sample_item]),
                plot_items: Some(vec![]),
                money: Some(25000),
                max_items: Some(70),
                recipes: Some(vec![101, 102]),
                selected: 100,
                leader: Some(100),
                approval: vec![(1, 50), (2, -10)],
                approval_desc: vec![(1, 7777)],
                picker_gui_status: 2,
                hold_positions: Some(false),
                run_in_drive_mode: None,
                quickbar_locked: Some(true),
                auto_level_default: Some(false),
                backpack_sort: Some(1),
                quickbar_expand: None,
                stored_items: vec![SavedStoredItem {
                    item: 500,
                    owner: 100,
                    slot: 0,
                    weapon_set: 0,
                }],
                new_items: vec![500],
                plots: vec![SavedPlot {
                    guid: "0123456789abcdef0123456789abcdef".to_owned(),
                    words: [1, 2, 3, 4],
                }],
                seen_lines: vec![10, 20, 30],
                unread_codex: vec!["cod_01".to_owned()],
            }),
            areas: vec![SavedArea {
                tag: "bhn100ar_castle_cousland".to_owned(),
                id: 200,
                placeables: vec![SavedPlaceable {
                    plot_giver: Some(false),
                    id: Some(201),
                    template: Some("plc_chest".to_owned()),
                    tag: Some("chest_1".to_owned()),
                    position: Some([1.0, 2.0, 3.0]),
                    orientation: Some([0.0, 0.0, 0.0, 1.0]),
                    state: Some(1),
                    useable: Some(true),
                    active: Some(true),
                    immortal: Some(false),
                    plot: Some(false),
                    health: Some(100),
                    max_health: Some(100),
                    event_script: Some("placeable_core".to_owned()),
                    items: vec![],
                    max_items: Some(10),
                    treasure_group: Some(0),
                    rank: Some(0),
                    team: Some(0),
                    pick_lock: Some(10),
                    trap_detected: Some(false),
                    detect_check: Some(0),
                    disarm_check: Some(0),
                    name_strref: Some(NULL),
                    body_bag: Some(false),
                    lootable_object: Some(NO_OBJECT),
                    lootable_appearance: Some(0),
                    interaction_radius: Some(1.5),
                    effects: vec![],
                    vars: vec![],
                    commands: vec![],
                    current_command: None,
                    current_subactions: Some(vec![]),
                    source: Default::default(),
                }],
                creatures: vec![],
                triggers: vec![SavedTrigger {
                    id: Some(202),
                    kind: "TRAM".to_owned(),
                    template: Some("trg_music".to_owned()),
                    tag: Some("music_1".to_owned()),
                    position: Some([0.0, 0.0, 0.0]),
                    orientation: Some([0.0, 0.0, 0.0, 1.0]),
                    active: Some(true),
                    event_script: Some(String::new()),
                    geometry: vec![[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [5.0, 5.0, 0.0]],
                    vars: vec![],
                    commands: vec![],
                    current_command: None,
                    current_subactions: Some(vec![]),
                    reverb: None,
                    sounds: vec![],
                    music: Some(SavedMusic {
                        enter_state: Some(1),
                        exit_state: Some(2),
                        enter_delay_s: Some(0.5),
                        exit_delay_s: Some(1.0),
                    }),
                    trigger_type: Some(5),
                }],
                waypoints: vec![SavedWaypoint {
                    id: Some(203),
                    tag: Some("wp_start".to_owned()),
                    position: Some([1.0, 2.0, 3.0]),
                    orientation: Some([0.0, 0.0, 0.0, 1.0]),
                    active: Some(true),
                    map_note: Some(SavedMapNote {
                        enabled: true,
                        kind: 2,
                        text: None,
                        text_string: "Great Hall".to_owned(),
                    }),
                }],
                rooms_viewed: vec![1, 2],
                effects: vec![],
                vars: vec![],
                aoe_objects: vec![SavedAoe {
                    id: Some(204),
                    position: Some([4.0, 5.0, 0.0]),
                    orientation: Some([0.0, 0.0, 0.0, 1.0]),
                    event_script: Some(String::new()),
                    tag: Some("aoe_fire".to_owned()),
                    row: Some(12),
                    shape: Some(1),
                    radius: Some(5.0),
                    width: Some(0.0),
                    length: Some(0.0),
                    creator: Some(100),
                    duration_ms: Some(3000),
                    duration_type: Some(1),
                    linked: Some(false),
                    ability: Some(10001),
                    flags: Some(0),
                    stationary: Some(true),
                }],
                sound_objects: vec![SavedSound {
                    id: 205,
                    tag: "snd_fire".to_owned(),
                    event: "amb/fire".to_owned(),
                    position: [1.0, 2.0, 3.0],
                    orientation: [0.0, 0.0, 0.0, 1.0],
                    active: true,
                    volume: 0.0,
                    pitch: 1.0,
                    fade_in_ms: 100,
                    fade_out_ms: 200,
                    max_distance_mult: 1.0,
                    cone_inside: 360.0,
                    cone_outside: 360.0,
                    cone_volume: 0.0,
                    priority: 5,
                    occludable: true,
                }],
                stores: vec![SavedStore {
                    id: Some(206),
                    template: Some("sto_merch".to_owned()),
                    tag: Some("merchant".to_owned()),
                    position: Some([2.0, 3.0, 0.0]),
                    event_script: Some(String::new()),
                    markup: Some(100),
                    markdown: Some(25),
                    gold: Some(-1),
                    max_buy_price: Some(-1),
                    will_not_buy: vec![1],
                    will_only_buy: vec![2],
                    items: vec![],
                    max_items: Some(50),
                }],
                explored: vec![0xFF, 0x0F],
                min_creature_importance: None,
            }],
            seconds_played: 3600,
            version: Version {
                build: DEFAULT_BUILD_NUMBER,
                save_version: DEFAULT_SAVE_VERSION,
                cheat_used: false,
            },
            map_zoom: Some(1.25),
            map_legend: Some(true),
            add_ins: vec![SavedAddIn {
                uid: "dao_prc_cp_1".to_owned(),
                names: vec!["The Stone Prisoner".to_owned(); ADD_IN_LANGUAGES],
            }],
            world_timer: (3, 45_000),
            next_effect_id: None,
            id_pools: vec![(1, 0x4000_0005), (0, 500), (2, 0x8000_0001)],
            events: vec![
                SavedEvent {
                    kind: "EBAS".to_owned(),
                    day: 3,
                    time: 50_000,
                    caller: 100,
                    target: 200,
                    id: 6,
                    script: None,
                },
                SavedEvent {
                    kind: "ESCR".to_owned(),
                    day: 3,
                    time: 60_000,
                    caller: 100,
                    target: 201,
                    id: 10,
                    script: Some(SavedScriptEvent {
                        kind: 5000,
                        creator: 100,
                        target: 201,
                        script: "my_script".to_owned(),
                        data: sample_data,
                    }),
                },
            ],
            story: StorySoFar {
                events: vec![StoryEvent {
                    id: 1,
                    play_time: 100,
                    logged_at: 1_700_000_000,
                    screenshot: "shot1.tga".to_owned(),
                }],
                level_ups: vec![StoryLevelUp {
                    id: 2,
                    play_time: 200,
                    logged_at: 1_700_000_100,
                    area: "bhn100ar_castle_cousland".to_owned(),
                    level: 2,
                    money: 1000,
                    current_health: 100,
                    total_health: 100,
                    current_stamina: 80,
                    total_stamina: 80,
                    current_xp: 2000,
                    spells: vec![],
                    talents: vec![20001],
                    skills: vec![30001],
                    attributes: vec![(15, 2)],
                    equipment: vec![StoryItem {
                        slot: 0,
                        resref: "gen_im_wep_mel_lsw_lsw".to_owned(),
                        stack: 1,
                        properties: vec![(1001, 5)],
                    }],
                }],
            },
        };

        let bytes = write_save(&save);
        let mut parsed = Save::parse(&bytes).expect("valid written Save");
        // `SavedPlaceable::source` records the struct's file offset; normalize before equality check.
        for area in &mut parsed.areas {
            for plc in &mut area.placeables {
                plc.source = Default::default();
            }
        }
        assert_eq!(parsed, save);
    }
}
