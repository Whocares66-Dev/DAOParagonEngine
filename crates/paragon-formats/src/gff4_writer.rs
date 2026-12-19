//! A GFF4 file written from nothing, laid out byte for byte as the game's own writer lays one out: the saved hero
//! (`.chr`) and the shipped morphs (`.mop`).
//!
//! Sources: DAOLib's writer (`src/dao/core/Gff4Writer.h`, `Gff4Writer.cpp`), checked against `chargen.rim`'s
//! `hm_cps_p01.mop` and three `.chr` files the game wrote in character creation, and the exe's writer (`0x00A2xxxx`).
//!
//! # Layout rules
//!
//! - A template's fields are laid out (`0x00A2BB00`) in a stable sort by alignment, largest first, and placed in that
//!   order, each at its alignment; the struct's size is rounded up to its first field's alignment, which is also the
//!   struct's own. The file lists them sorted stably by label (`0x00A2B720`).
//! - The data block grows as values are written (`Alloc` `0x00A2B800`), new bytes `0xFF`: a struct at its alignment; a
//!   list as a count followed by its elements, the count placed at a multiple of 4 so that the elements land at their
//!   alignment; a string (`0x0056B220`) as a list of UTF-16LE code units with its NUL, written once and its offset
//!   reused for identical text.
//! - The data starts after the header, the templates and their fields, rounded up to the largest alignment any value
//!   took (at least 4 once a list is written), padded with `0xFF`; nothing follows the last value.
//! - Templates are in the order added, with the root's at index 0 (`0x0056AE80`); a template identical to one already
//!   added is deduplicated (`0x004DBA20`).

use std::collections::BTreeMap;

use crate::gff4::{self, Type};

const NONE: u32 = gff4::NULL;
const HEADER_SIZE: usize = 28;
const TEMPLATE_SIZE: usize = 16;
const FIELD_SIZE: usize = 12;
/// A list, a reference or a string: a 4-byte data offset.
const REFERENCE_SIZE: u32 = 4;
/// A non-list `GENERIC | REFERENCE` field (`GetTypeSize` 0x004DA630): a 4-byte runtime type word plus a 4-byte offset.
const GENERIC_REFERENCE_SIZE: u32 = 8;

/// A template's field, as it is added: its label, its type (or a template's index, with [`gff4::STRUCT`]) and its
/// flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FieldSpec {
    pub label: u32,
    pub kind: u16,
    pub flags: u16,
}

impl FieldSpec {
    /// A field of a primitive [`Type`] with no flags.
    pub const fn scalar(label: u32, kind: Type) -> Self {
        Self {
            label,
            kind: kind as u16,
            flags: 0,
        }
    }

    /// A field of a primitive [`Type`] with explicit flags (e.g. [`gff4::LIST`], [`gff4::REFERENCE`]).
    pub const fn typed(label: u32, kind: Type, flags: u16) -> Self {
        Self {
            label,
            kind: kind as u16,
            flags,
        }
    }

    /// A field holding a struct of the template at `index`, or a list of them with [`gff4::LIST`].
    pub const fn of_struct(label: u32, index: u16, flags: u16) -> Self {
        Self {
            label,
            kind: index,
            flags: flags | gff4::STRUCT,
        }
    }
}

/// A struct being written: where it is in the data block and its template index.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StructAt {
    pub at: usize,
    pub shape: u16,
}

#[derive(Clone, Copy, Debug)]
struct Measure {
    size: u32,
    align: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Laid {
    spec: FieldSpec,
    offset: u32,
}

#[derive(Clone, Debug, Default)]
struct Shape {
    label: [u8; 4],
    /// In the order added.
    fields: Vec<Laid>,
    size: u32,
    align: u32,
}

/// A type's size and alignment as the game's writer gives them (`0x004D9370`, `0x004D92F4`).
fn measure_of(raw: u16) -> Measure {
    match Type::of(raw) {
        Some(Type::U8 | Type::S8) => Measure { size: 1, align: 1 },
        Some(Type::U16 | Type::S16) => Measure { size: 2, align: 2 },
        Some(Type::U64 | Type::S64 | Type::F64) => Measure { size: 8, align: 8 },
        Some(Type::TlkString) => Measure { size: 8, align: 4 },
        Some(Type::Matrix) => Measure { size: 64, align: 16 },
        Some(Type::Vector3 | Type::Vector4 | Type::Quaternion | Type::Color) => Measure { size: 16, align: 16 },
        // U32, S32, F32, String, and type 11 / unknown types.
        _ => Measure { size: 4, align: 4 },
    }
}

fn round_up(value: usize, align: usize) -> usize {
    value.div_ceil(align) * align
}

fn four_letters(text: &str) -> [u8; 4] {
    let mut out = [b' '; 4];
    let bytes = text.as_bytes();
    let n = bytes.len().min(4);
    out[..n].copy_from_slice(&bytes[..n]);
    out
}

fn put_u32(out: &mut [u8], at: usize, value: u32) {
    out[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

/// Builds a GFF4 V4.0 PC file byte for byte as the game's writer does.
///
/// Templates are added first, then [`Writer::root`] places the root struct at index 0, and fields are filled in the
/// game's order. Finally [`Writer::save`] emits the complete file bytes.
#[derive(Clone, Debug)]
pub struct Writer {
    file_type: [u8; 4],
    version: [u8; 4],
    shapes: Vec<Shape>,
    data: Vec<u8>,
    max_align: usize,
    strings: BTreeMap<String, u32>,
}

impl Writer {
    /// A file of the type and version given, four letters each (`"CHAR"`, `"V0.1"`), for the PC.
    pub fn new(file_type: &str, version: &str) -> Self {
        Self {
            file_type: four_letters(file_type),
            version: four_letters(version),
            // Slot 0 is reserved for the root template, which `root` fills.
            shapes: vec![Shape {
                label: [b' '; 4],
                fields: Vec::new(),
                size: 0,
                align: 1,
            }],
            data: Vec::new(),
            max_align: 1,
            strings: BTreeMap::new(),
        }
    }

    fn lay(&self, label: &str, fields: &[FieldSpec]) -> Shape {
        let mut laid = Vec::with_capacity(fields.len());
        let mut measures = Vec::with_capacity(fields.len());
        for &spec in fields {
            laid.push(Laid { spec, offset: 0 });
            if spec.flags & gff4::LIST != 0 {
                measures.push(Measure {
                    size: REFERENCE_SIZE,
                    align: REFERENCE_SIZE,
                });
            } else if spec.flags & gff4::REFERENCE != 0 {
                let size = if spec.kind == gff4::GENERIC && (spec.flags & gff4::STRUCT) == 0 {
                    GENERIC_REFERENCE_SIZE
                } else {
                    REFERENCE_SIZE
                };
                measures.push(Measure {
                    size,
                    align: REFERENCE_SIZE,
                });
            } else if spec.flags & gff4::STRUCT != 0 {
                let held = &self.shapes[spec.kind as usize];
                measures.push(Measure {
                    size: held.size,
                    align: held.align,
                });
            } else {
                measures.push(measure_of(spec.kind));
            }
        }
        let mut order: Vec<usize> = (0..fields.len()).collect();
        order.sort_by(|&a, &b| measures[b].align.cmp(&measures[a].align));
        let mut offset = 0usize;
        for &i in &order {
            offset = round_up(offset, measures[i].align as usize);
            laid[i].offset = offset as u32;
            offset += measures[i].size as usize;
        }
        let align = order.first().map_or(1, |&i| measures[i].align);
        let size = round_up(offset, align as usize) as u32;
        Shape {
            label: four_letters(label),
            fields: laid,
            size,
            align,
        }
    }

    /// Adds a template, or returns the index of an identical template added before. Index 0 is kept for the root's,
    /// which [`Writer::root`] adds.
    pub fn add_template(&mut self, label: &str, fields: &[FieldSpec]) -> u16 {
        let shape = self.lay(label, fields);
        for (i, old) in self.shapes.iter().enumerate().skip(1) {
            if old.label == shape.label && old.size == shape.size && old.fields == shape.fields {
                return i as u16;
            }
        }
        self.shapes.push(shape);
        (self.shapes.len() - 1) as u16
    }

    /// Adds the root's template as index 0 and places the root struct at the data's start.
    ///
    /// Call once, after the templates its fields hold and before anything is written.
    pub fn root(&mut self, label: &str, fields: &[FieldSpec]) -> StructAt {
        let shape = self.lay(label, fields);
        let size = shape.size as usize;
        let align = shape.align as usize;
        self.shapes[0] = shape;
        let at = self.alloc(size, align, false, 0);
        StructAt { at, shape: 0 }
    }

    fn field_of(&self, in_struct: StructAt, label: u32) -> Laid {
        self.shapes[in_struct.shape as usize]
            .fields
            .iter()
            .copied()
            .find(|f| f.spec.label == label)
            .unwrap_or_else(|| panic!("gff4_writer::Writer: no such field {label} in the struct's template"))
    }

    /// Returns the struct a struct field holds in place.
    pub fn child(&self, in_struct: StructAt, label: u32) -> StructAt {
        let field = self.field_of(in_struct, label);
        StructAt {
            at: in_struct.at + field.offset as usize,
            shape: field.spec.kind,
        }
    }

    fn alloc(&mut self, size: usize, align: usize, list: bool, count: usize) -> usize {
        let align = align.max(1);
        let (start, end) = if list {
            let mut start = round_up(self.data.len(), 4);
            while !(start + 4).is_multiple_of(align) {
                start += 4;
            }
            self.max_align = self.max_align.max(align).max(4);
            (start, start + 4 + size * count)
        } else {
            let start = round_up(self.data.len(), align);
            self.max_align = self.max_align.max(align);
            (start, start + size)
        };
        self.data.resize(end, 0xFF);
        if list {
            self.put_u32(start, count as u32);
        }
        start
    }

    fn put_u8(&mut self, at: usize, value: u8) {
        self.data[at] = value;
    }

    fn put_u16(&mut self, at: usize, value: u16) {
        self.data[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u32(&mut self, at: usize, value: u32) {
        self.data[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn put_i32(&mut self, at: usize, value: i32) {
        self.data[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn put_f32(&mut self, at: usize, value: f32) {
        self.data[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    pub fn u8(&mut self, in_struct: StructAt, label: u32, value: u8) {
        let at = in_struct.at + self.field_of(in_struct, label).offset as usize;
        self.put_u8(at, value);
    }

    pub fn u32(&mut self, in_struct: StructAt, label: u32, value: u32) {
        let at = in_struct.at + self.field_of(in_struct, label).offset as usize;
        self.put_u32(at, value);
    }

    pub fn i32(&mut self, in_struct: StructAt, label: u32, value: i32) {
        let at = in_struct.at + self.field_of(in_struct, label).offset as usize;
        self.put_i32(at, value);
    }

    pub fn f32(&mut self, in_struct: StructAt, label: u32, value: f32) {
        let at = in_struct.at + self.field_of(in_struct, label).offset as usize;
        self.put_f32(at, value);
    }

    pub fn vector3(&mut self, in_struct: StructAt, label: u32, value: [f32; 3]) {
        let at = in_struct.at + self.field_of(in_struct, label).offset as usize;
        for (i, &v) in value.iter().enumerate() {
            self.put_f32(at + 4 * i, v);
        }
        self.put_f32(at + 12, 0.0);
    }

    pub fn vector4(&mut self, in_struct: StructAt, label: u32, value: [f32; 4]) {
        let at = in_struct.at + self.field_of(in_struct, label).offset as usize;
        for (i, &v) in value.iter().enumerate() {
            self.put_f32(at + 4 * i, v);
        }
    }

    fn store_string(&mut self, value: &str) -> u32 {
        if value.is_empty() {
            return NONE;
        }
        if let Some(&existing) = self.strings.get(value) {
            return existing;
        }
        let units: Vec<u16> = value.encode_utf16().collect();
        let at = self.alloc(2, 2, true, units.len() + 1);
        for (i, &unit) in units.iter().enumerate() {
            self.put_u16(at + 4 + 2 * i, unit);
        }
        self.put_u16(at + 4 + 2 * units.len(), 0);
        self.strings.insert(value.to_owned(), at as u32);
        at as u32
    }

    /// Writes a string, or reuses the offset of one written before in the same file; an empty string writes [`gff4::NULL`].
    pub fn string(&mut self, in_struct: StructAt, label: u32, value: &str) {
        let slot = in_struct.at + self.field_of(in_struct, label).offset as usize;
        let at = self.store_string(value);
        self.put_u32(slot, at);
    }

    fn scalar_list(&mut self, in_struct: StructAt, label: u32, count: usize) -> usize {
        let slot = in_struct.at + self.field_of(in_struct, label).offset as usize;
        let list = self.alloc(4, 4, true, count);
        self.put_u32(slot, list as u32);
        list
    }

    /// Writes a list of strings, the list before its strings; an empty list writes nothing, an empty element writes
    /// [`gff4::NULL`].
    pub fn strings<S: AsRef<str>>(&mut self, in_struct: StructAt, label: u32, values: &[S]) {
        if values.is_empty() {
            return;
        }
        let list = self.scalar_list(in_struct, label, values.len());
        for (i, value) in values.iter().enumerate() {
            let at = self.store_string(value.as_ref());
            self.put_u32(list + 4 + 4 * i, at);
        }
    }

    /// Writes a list of `i32` values; an empty slice writes nothing.
    pub fn numbers(&mut self, in_struct: StructAt, label: u32, values: &[i32]) {
        if values.is_empty() {
            return;
        }
        let list = self.scalar_list(in_struct, label, values.len());
        for (i, &v) in values.iter().enumerate() {
            self.put_i32(list + 4 + 4 * i, v);
        }
    }

    /// Writes a list of `f32` values; an empty slice writes nothing.
    pub fn floats(&mut self, in_struct: StructAt, label: u32, values: &[f32]) {
        if values.is_empty() {
            return;
        }
        let list = self.scalar_list(in_struct, label, values.len());
        for (i, &v) in values.iter().enumerate() {
            self.put_f32(list + 4 + 4 * i, v);
        }
    }

    /// Writes a list of `Vector4` (`[f32; 4]`) values (16-byte stride and 16-byte aligned elements); an empty slice
    /// writes nothing.
    pub fn vector4s(&mut self, in_struct: StructAt, label: u32, values: &[[f32; 4]]) {
        if values.is_empty() {
            return;
        }
        let slot = in_struct.at + self.field_of(in_struct, label).offset as usize;
        let list = self.alloc(16, 16, true, values.len());
        self.put_u32(slot, list as u32);
        for (i, vec) in values.iter().enumerate() {
            let base = list + 4 + 16 * i;
            for (c, &v) in vec.iter().enumerate() {
                self.put_f32(base + 4 * c, v);
            }
        }
    }

    /// Writes a list of structs of the field's template and returns its elements, to be filled in order; no list for a
    /// count of 0.
    pub fn structs(&mut self, in_struct: StructAt, label: u32, count: usize) -> Vec<StructAt> {
        let mut elements = Vec::new();
        if count == 0 {
            return elements;
        }
        let field = self.field_of(in_struct, label);
        let slot = in_struct.at + field.offset as usize;
        let shape_size = self.shapes[field.spec.kind as usize].size as usize;
        let shape_align = self.shapes[field.spec.kind as usize].align as usize;
        let list = self.alloc(shape_size, shape_align, true, count);
        self.put_u32(slot, list as u32);
        elements.reserve(count);
        for i in 0..count {
            elements.push(StructAt {
                at: list + 4 + shape_size * i,
                shape: field.spec.kind,
            });
        }
        elements
    }

    /// Returns the complete GFF4 file bytes: its header, templates, fields, padding and data.
    pub fn save(&self) -> Vec<u8> {
        let field_count: usize = self.shapes.iter().map(|s| s.fields.len()).sum();
        let fields_at = HEADER_SIZE + TEMPLATE_SIZE * self.shapes.len();
        let header_end = fields_at + FIELD_SIZE * field_count;
        let data_at = round_up(header_end, self.max_align);
        let mut out = vec![0xFFu8; data_at + self.data.len()];

        out[0..4].copy_from_slice(b"GFF ");
        out[4..8].copy_from_slice(b"V4.0");
        out[8..12].copy_from_slice(b"PC  ");
        out[12..16].copy_from_slice(&self.file_type);
        out[16..20].copy_from_slice(&self.version);
        put_u32(&mut out, 20, self.shapes.len() as u32);
        put_u32(&mut out, 24, data_at as u32);

        let mut field_at = fields_at;
        for (i, shape) in self.shapes.iter().enumerate() {
            let at = HEADER_SIZE + TEMPLATE_SIZE * i;
            out[at..at + 4].copy_from_slice(&shape.label);
            put_u32(&mut out, at + 4, shape.fields.len() as u32);
            put_u32(&mut out, at + 8, field_at as u32);
            put_u32(&mut out, at + 12, shape.size);

            let mut sorted = shape.fields.clone();
            sorted.sort_by_key(|f| f.spec.label);
            for field in sorted {
                put_u32(&mut out, field_at, field.spec.label);
                put_u32(
                    &mut out,
                    field_at + 4,
                    u32::from(field.spec.kind) | (u32::from(field.spec.flags) << 16),
                );
                put_u32(&mut out, field_at + 8, field.offset);
                field_at += FIELD_SIZE;
            }
        }
        out[data_at..].copy_from_slice(&self.data);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::{File, LIST, Type, Version};

    /// A file written with scalars, a vector, a nested struct, lists and deduplicated strings shall parse back with
    /// every value intact and its templates laid out by alignment.
    #[test]
    fn round_trip_scalars_structs_lists_and_deduplicated_strings() {
        let mut w = Writer::new("CHAR", "V0.1");
        let entry = w.add_template(
            "ABLT",
            &[
                FieldSpec::scalar(0x3D0FE, Type::U32),
                FieldSpec::scalar(0x3D0FF, Type::S32),
                FieldSpec::scalar(0x3D100, Type::U8),
            ],
        );
        // Adding an identical template returns the same index.
        let entry_dup = w.add_template(
            "ABLT",
            &[
                FieldSpec::scalar(0x3D0FE, Type::U32),
                FieldSpec::scalar(0x3D0FF, Type::S32),
                FieldSpec::scalar(0x3D100, Type::U8),
            ],
        );
        assert_eq!(entry, 1);
        assert_eq!(entry_dup, 1);

        let child_tmpl = w.add_template("CHLD", &[FieldSpec::scalar(10, Type::F32)]);
        let root = w.root(
            "TOP",
            &[
                FieldSpec::scalar(1, Type::U8),
                FieldSpec::scalar(2, Type::Vector4),
                FieldSpec::scalar(3, Type::String),
                FieldSpec::scalar(4, Type::String),
                FieldSpec::typed(5, Type::String, LIST),
                FieldSpec::typed(6, Type::S32, LIST),
                FieldSpec::typed(7, Type::F32, LIST),
                FieldSpec::of_struct(8, entry, LIST),
                FieldSpec::of_struct(9, child_tmpl, 0),
                FieldSpec::scalar(11, Type::String),
            ],
        );

        w.u8(root, 1, 7);
        w.vector4(root, 2, [1.0, 2.0, 3.0, 4.0]);
        w.string(root, 3, "EF_CPS_P01.mop");
        w.string(root, 4, "EF_CPS_P01.mop");
        w.strings(root, 5, &["alpha", "", "EF_CPS_P01.mop"]);
        w.numbers(root, 6, &[-10, 0, 42]);
        w.floats(root, 7, &[0.5, -1.25]);
        let items = w.structs(root, 8, 2);
        w.u32(items[0], 0x3D0FE, 100);
        w.i32(items[0], 0x3D0FF, -5);
        w.u8(items[0], 0x3D100, 1);
        w.u32(items[1], 0x3D0FE, 200);
        w.i32(items[1], 0x3D0FF, 9);
        let child = w.child(root, 9);
        w.f32(child, 10, 3.5);
        w.string(root, 11, "");

        let bytes = w.save();
        let file = File::parse(&bytes).expect("valid GFF4");
        assert_eq!(file.version(), Version::V40);
        assert_eq!(file.file_type(), "CHAR");
        assert_eq!(file.type_version(), "V0.1");
        assert_eq!(file.templates().len(), 3);
        // Data offset is aligned to 16 because of Vector4.
        assert_eq!(file.data_offset() % 16, 0);

        let r = file.root().expect("root struct");
        assert_eq!(r.label(), "TOP");
        assert_eq!(r.u8(1), Some(7));
        assert_eq!(r.vector4(2), Some([1.0, 2.0, 3.0, 4.0]));
        assert_eq!(r.string(3).as_deref(), Some("EF_CPS_P01.mop"));
        assert_eq!(r.string(4).as_deref(), Some("EF_CPS_P01.mop"));
        assert_eq!(r.strings(5), vec!["alpha", "", "EF_CPS_P01.mop"]);
        assert_eq!(r.numbers(6), vec![(-10i32) as u32, 0, 42]);
        assert_eq!(r.float_list(7), vec![0.5, -1.25]);
        assert_eq!(r.string(11).as_deref(), Some(""));
        assert!(r.is_unset(11));

        // Verify string deduplication: field 3 and field 4 hold the exact same data offset.
        let off3 = r.field(3).unwrap().offset as usize;
        let off4 = r.field(4).unwrap().offset as usize;
        let ptr3 = u32::from_le_bytes(bytes[r.offset() + off3..r.offset() + off3 + 4].try_into().unwrap());
        let ptr4 = u32::from_le_bytes(bytes[r.offset() + off4..r.offset() + off4 + 4].try_into().unwrap());
        assert_eq!(ptr3, ptr4);

        let structs = r.structs(8);
        assert_eq!(structs.len(), 2);
        assert_eq!(structs[0].u32(0x3D0FE), Some(100));
        assert_eq!(structs[0].i32(0x3D0FF), Some(-5));
        assert_eq!(structs[0].u8(0x3D100), Some(1));
        assert_eq!(structs[1].u32(0x3D0FE), Some(200));
        assert_eq!(structs[1].i32(0x3D0FF), Some(9));
        // Unwritten field stays 0xFF (unset).
        assert!(structs[1].is_unset(0x3D100));

        let c = r.child(9).expect("inline child");
        assert_eq!(c.f32(10), Some(3.5));
    }

    /// A list of 16-byte-aligned structs shall place its 4-byte count so that the first element lands on a 16-byte
    /// boundary, and empty lists shall leave their slots unset (`0xFF`).
    #[test]
    fn aligned_struct_list_and_empty_lists() {
        let mut w = Writer::new("TEST", "V1.0");
        let vec_tmpl = w.add_template("VECS", &[FieldSpec::scalar(1, Type::Vector4)]);
        let root = w.root(
            "ROOT",
            &[
                FieldSpec::of_struct(1, vec_tmpl, LIST),
                FieldSpec::typed(2, Type::S32, LIST),
                FieldSpec::typed(3, Type::F32, LIST),
                FieldSpec::typed(4, Type::String, LIST),
                FieldSpec::of_struct(5, vec_tmpl, LIST),
            ],
        );

        let elems = w.structs(root, 1, 2);
        assert_eq!(elems.len(), 2);
        w.vector4(elems[0], 1, [1.0, 0.0, 0.0, 0.0]);
        w.vector4(elems[1], 1, [0.0, 1.0, 0.0, 0.0]);

        w.numbers(root, 2, &[]);
        w.floats(root, 3, &[]);
        w.strings::<&str>(root, 4, &[]);
        assert!(w.structs(root, 5, 0).is_empty());

        let bytes = w.save();
        let file = File::parse(&bytes).expect("valid GFF4");
        let r = file.root().unwrap();
        let list = r.structs(1);
        assert_eq!(list.len(), 2);
        // The consumer steps through the saved list by template size (0x004D5470).
        assert_eq!(list[0].offset() % 16, 0);
        assert_eq!(list[1].offset(), list[0].offset() + 16);
        assert_eq!(list[0].vector4(1), Some([1.0, 0.0, 0.0, 0.0]));
        assert_eq!(list[1].vector4(1), Some([0.0, 1.0, 0.0, 0.0]));
        assert!(r.is_unset(2));
        assert!(r.is_unset(3));
        assert!(r.is_unset(4));
        assert!(r.is_unset(5));
    }

    /// TemplateView::FindFieldById (0x004D5230) binary-searches labels. The saved order must
    /// differ here from both insertion order and the alignment order of the values.
    #[test]
    fn fields_sorted_by_label_with_alignment_offsets() {
        let mut w = Writer::new("T", "V1");
        let root = w.root(
            "R",
            &[
                FieldSpec::scalar(30, Type::U8),
                FieldSpec::scalar(20, Type::U64),
                FieldSpec::scalar(10, Type::U16),
            ],
        );
        w.u8(root, 30, 3);
        let bytes = w.save();
        let file = File::parse(&bytes).unwrap();
        let tmpl = &file.templates()[0];
        assert_eq!(tmpl.size, 16); // 8 (u64) + 2 (u16) + 1 (u8) = 11 -> rounded to 16
        let labels: Vec<(u32, u32)> = tmpl.fields.iter().map(|f| (f.label, f.offset)).collect();
        assert_eq!(labels, vec![(10, 8), (20, 0), (30, 10)]);
    }

    /// A `GENERIC | REFERENCE` field occupies 8 bytes (align 4) per `Gff4::File::GetTypeSize` (0x004DA630), whereas a
    /// `GENERIC | LIST | REFERENCE` field occupies 4 bytes (align 4).
    #[test]
    fn generic_reference_field_reserves_eight_bytes() {
        let mut w = Writer::new("TEST", "V1");
        let root = w.root(
            "GEN ",
            &[
                FieldSpec {
                    label: 1,
                    kind: gff4::GENERIC,
                    flags: gff4::REFERENCE,
                },
                FieldSpec::scalar(2, Type::U32),
                FieldSpec {
                    label: 3,
                    kind: gff4::GENERIC,
                    flags: gff4::LIST | gff4::REFERENCE,
                },
                FieldSpec::scalar(4, Type::U32),
            ],
        );
        w.u32(root, 2, 0x1234_5678);
        w.u32(root, 4, 0x9ABC_DEF0);

        let bytes = w.save();
        let file = File::parse(&bytes).expect("valid GFF4");
        let tmpl = &file.templates()[0];
        assert_eq!(tmpl.size, 20); // 8 + 4 + 4 + 4
        let offsets: Vec<(u32, u32)> = tmpl.fields.iter().map(|f| (f.label, f.offset)).collect();
        assert_eq!(offsets, vec![(1, 0), (2, 8), (3, 12), (4, 16)]);
        let r = file.root().expect("root");
        assert_eq!(r.u32(2), Some(0x1234_5678));
        assert_eq!(r.u32(4), Some(0x9ABC_DEF0));
    }
}
