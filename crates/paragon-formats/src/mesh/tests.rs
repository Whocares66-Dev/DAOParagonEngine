use super::reader::*;
use super::*;
use crate::gff4::{self, GENERIC, LIST, REFERENCE, STRUCT, Type};

/// A GFF4 V4.0 for the PC made in a test: templates whose fields are laid one after another, each its slot's size,
/// and structs added to the data one after another, the first the top struct. Shared with the model's, clip's,
/// root motion's and blend tree's tests.
pub(crate) struct Gff {
    file_type: [u8; 4],
    templates: Vec<([u8; 4], Vec<(u32, u16, u16, u32)>, u32)>,
    data: Vec<u8>,
}

/// A struct added to a [`Gff`]: its template and its data offset.
#[derive(Clone, Copy)]
pub(crate) struct At {
    pub(crate) template: u16,
    pub(crate) offset: u32,
}

pub(crate) const U8: u16 = Type::U8 as u16;
pub(crate) const U16: u16 = Type::U16 as u16;
pub(crate) const U32: u16 = Type::U32 as u16;
pub(crate) const U64: u16 = Type::U64 as u16;
pub(crate) const F64: u16 = Type::F64 as u16;
pub(crate) const S32: u16 = Type::S32 as u16;
pub(crate) const F32: u16 = Type::F32 as u16;
pub(crate) const VECTOR3: u16 = Type::Vector3 as u16;
pub(crate) const VECTOR4: u16 = Type::Vector4 as u16;
pub(crate) const QUATERNION: u16 = Type::Quaternion as u16;
pub(crate) const STRING: u16 = Type::String as u16;
/// A list of structs of one template held by reference: (the template, these flags).
pub(crate) const STRUCT_REFS: u16 = LIST | STRUCT | REFERENCE;
/// A list whose elements name their own templates, each held by reference: (GENERIC, these flags).
pub(crate) const GENERIC_REFS: u16 = LIST | REFERENCE;
/// A field holding one struct by reference: (the template, these flags).
pub(crate) const STRUCT_REF: u16 = STRUCT | REFERENCE;

impl Gff {
    pub(crate) fn new(file_type: [u8; 4]) -> Self {
        Self {
            file_type,
            templates: Vec::new(),
            data: Vec::new(),
        }
    }

    /// Adds a template of fields (label, type or template, flags) and gives its index.
    pub(crate) fn template(&mut self, label: [u8; 4], fields: &[(u32, u16, u16)]) -> u16 {
        let mut offset = 0;
        let mut laid = Vec::new();
        for &(field, kind, flags) in fields {
            laid.push((field, kind, flags, offset));
            offset += if kind == GENERIC && flags & LIST == 0 {
                8
            } else if flags & (LIST | REFERENCE) != 0 {
                4
            } else {
                gff4::primitive_size(kind) as u32
            };
        }
        // The exe's writer lists a template's fields by label, their slots laid first (`MakeSortedStruct` 0x00A2B720).
        laid.sort_by_key(|f| f.0);
        self.templates.push((label, laid, offset));
        (self.templates.len() - 1) as u16
    }

    /// Adds a struct of a template, every byte 0.
    pub(crate) fn add(&mut self, template: u16) -> At {
        let offset = self.data.len() as u32;
        let size = self.templates[template as usize].2 as usize;
        self.data.resize(self.data.len() + size, 0);
        At { template, offset }
    }

    fn slot(&self, at: At, label: u32) -> usize {
        let field = self.templates[at.template as usize]
            .1
            .iter()
            .find(|f| f.0 == label)
            .expect("a field");
        (at.offset + field.3) as usize
    }

    /// Bytes put in a field's slot.
    pub(crate) fn put(&mut self, at: At, label: u32, bytes: &[u8]) {
        let slot = self.slot(at, label);
        self.data[slot..slot + bytes.len()].copy_from_slice(bytes);
    }

    pub(crate) fn u32(&mut self, at: At, label: u32, value: u32) {
        self.put(at, label, &value.to_le_bytes());
    }

    pub(crate) fn f32s(&mut self, at: At, label: u32, values: &[f32]) {
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.put(at, label, &bytes);
    }

    /// A string's units appended to the data and the slot pointed at them.
    pub(crate) fn string(&mut self, at: At, label: u32, text: &str) {
        let offset = self.data.len() as u32;
        let units: Vec<u16> = text.encode_utf16().collect();
        self.data.extend_from_slice(&(units.len() as u32).to_le_bytes());
        for unit in units {
            self.data.extend_from_slice(&unit.to_le_bytes());
        }
        self.u32(at, label, offset);
    }

    /// A list of `count` elements, their bytes given, appended to the data and the slot pointed at it.
    pub(crate) fn list(&mut self, at: At, label: u32, count: u32, elements: &[u8]) {
        let offset = self.data.len() as u32;
        self.data.extend_from_slice(&count.to_le_bytes());
        self.data.extend_from_slice(elements);
        self.u32(at, label, offset);
    }

    /// A list of structs of one template by reference, each element its offset.
    pub(crate) fn refs(&mut self, at: At, label: u32, elements: &[At]) {
        let words: Vec<u8> = elements.iter().flat_map(|e| e.offset.to_le_bytes()).collect();
        self.list(at, label, elements.len() as u32, &words);
    }

    /// A generic list of structs by reference, each element its template and its offset.
    pub(crate) fn generic_refs(&mut self, at: At, label: u32, elements: &[At]) {
        let words: Vec<u8> = elements
            .iter()
            .flat_map(|e| [u32::from(e.template) | (u32::from(STRUCT) << 16), e.offset])
            .flat_map(u32::to_le_bytes)
            .collect();
        self.list(at, label, elements.len() as u32, &words);
    }

    /// A generic field by reference holding a struct: its template and its offset.
    pub(crate) fn generic(&mut self, at: At, label: u32, to: At) {
        let word = u32::from(to.template) | (u32::from(STRUCT) << 16);
        let mut bytes = word.to_le_bytes().to_vec();
        bytes.extend_from_slice(&to.offset.to_le_bytes());
        self.put(at, label, &bytes);
    }

    pub(crate) fn bytes(&self) -> Vec<u8> {
        const HEADER: usize = 28;
        const TEMPLATE: usize = 16;
        const FIELD: usize = 12;
        let mut fields_at = HEADER + self.templates.len() * TEMPLATE;
        let field_count: usize = self.templates.iter().map(|t| t.1.len()).sum();
        let data_at = fields_at + field_count * FIELD;
        let mut out = Vec::new();
        out.extend_from_slice(b"GFF V4.0PC  ");
        out.extend_from_slice(&self.file_type);
        out.extend_from_slice(b"V0.1");
        out.extend_from_slice(&(self.templates.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data_at as u32).to_le_bytes());
        for (label, fields, size) in &self.templates {
            out.extend_from_slice(label);
            out.extend_from_slice(&(fields.len() as u32).to_le_bytes());
            out.extend_from_slice(&(fields_at as u32).to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            fields_at += fields.len() * FIELD;
        }
        for (_, fields, _) in &self.templates {
            for (label, kind, flags, offset) in fields {
                out.extend_from_slice(&label.to_le_bytes());
                out.extend_from_slice(&(u32::from(*kind) | (u32::from(*flags) << 16)).to_le_bytes());
                out.extend_from_slice(&offset.to_le_bytes());
            }
        }
        out.extend_from_slice(&self.data);
        out
    }
}

/// The fields of a chunk's struct as the tests lay them: name, the ten counts and offsets as U32, the bounds, the
/// declaration.
pub(crate) const CHUNK_COUNTS: [u32; 10] = [
    CHUNK_VERTEX_SIZE,
    CHUNK_VERTEX_COUNT,
    CHUNK_INDEX_COUNT,
    CHUNK_PRIMITIVE,
    CHUNK_INDEX_FORMAT,
    CHUNK_BASE_VERTEX,
    CHUNK_VERTEX_OFFSET,
    CHUNK_MIN_INDEX,
    CHUNK_VERTICES_REFERENCED,
    CHUNK_START_INDEX,
];

/// The templates of a mesh file's parts: (declarator, bounds, chunk).
pub(crate) fn chunk_templates(g: &mut Gff, label: [u8; 4], extra: &[(u32, u16, u16)]) -> (u16, u16, u16) {
    let declarator = g.template(
        *b"decl",
        &[
            (DECLARATOR_STREAM, S32, 0),
            (DECLARATOR_OFFSET, S32, 0),
            (DECLARATOR_TYPE, U32, 0),
            (DECLARATOR_USAGE, U32, 0),
            (DECLARATOR_USAGE_INDEX, U32, 0),
            (DECLARATOR_METHOD, U32, 0),
        ],
    );
    let bounds = g.template(
        *b"bnds",
        &[
            (BOUNDS_BOX_MIN, VECTOR4, 0),
            (BOUNDS_BOX_MAX, VECTOR4, 0),
            (BOUNDS_SPHERE, VECTOR4, 0),
        ],
    );
    let mut fields = vec![(NAME, STRING, 0)];
    fields.extend(CHUNK_COUNTS.iter().map(|&label| (label, U32, 0)));
    fields.push((CHUNK_BOUNDS, bounds, STRUCT_REF));
    fields.push((CHUNK_DECLARATORS, declarator, STRUCT_REFS));
    fields.extend_from_slice(extra);
    let chunk = g.template(label, &fields);
    (declarator, bounds, chunk)
}

/// A declarator: (type, usage, usage index, offset).
pub(crate) fn declarator(g: &mut Gff, template: u16, format: u32, usage: u32, usage_index: u32, offset: u32) -> At {
    let d = g.add(template);
    g.u32(d, DECLARATOR_TYPE, format);
    g.u32(d, DECLARATOR_USAGE, usage);
    g.u32(d, DECLARATOR_USAGE_INDEX, usage_index);
    g.u32(d, DECLARATOR_OFFSET, offset);
    d
}

/// A chunk's struct with its counts and offsets: [vertex size, vertex count, index count, primitive, index
/// format, base vertex, vertex offset, min index, vertices referenced, start index], its declaration and bounds.
pub(crate) fn chunk(g: &mut Gff, templates: (u16, u16, u16), name: &str, counts: [u32; 10], decl: &[At]) -> At {
    let (_, bounds_template, chunk_template) = templates;
    let c = g.add(chunk_template);
    g.string(c, NAME, name);
    for (label, value) in CHUNK_COUNTS.iter().zip(counts) {
        g.u32(c, *label, value);
    }
    let bounds = g.add(bounds_template);
    g.f32s(bounds, BOUNDS_BOX_MIN, &[-1.0, -2.0, -3.0, 1.0]);
    g.f32s(bounds, BOUNDS_BOX_MAX, &[1.0, 2.0, 3.0, 1.0]);
    g.f32s(bounds, BOUNDS_SPHERE, &[0.0, 0.0, 0.0, 4.0]);
    g.u32(c, CHUNK_BOUNDS, bounds.offset);
    g.refs(c, CHUNK_DECLARATORS, decl);
    c
}

/// A mesh of one chunk "body": two vertices of 20 bytes (a Float3 position, a Float16x4 normal), two 16-bit
/// indices after one of another chunk's, a base vertex of 10; then an end marker in the declaration.
fn one_chunk_mesh(vertex_bytes: &[u8], index_bytes: &[u8], vertex_count: u32) -> Vec<u8> {
    let mut g = Gff::new(*b"MESH");
    let top = g.template(
        *b"mesh",
        &[
            (NAME, STRING, 0),
            (MESH_CHUNKS, GENERIC, GENERIC_REFS),
            (MESH_VERTICES, U8, LIST),
            (MESH_INDICES, U8, LIST),
        ],
    );
    let templates = chunk_templates(&mut g, *b"chnk", &[]);
    let root = g.add(top);
    g.string(root, NAME, "a_mesh");
    let position = declarator(&mut g, templates.0, Format::Float3 as u32, Usage::Position as u32, 0, 0);
    let normal = declarator(
        &mut g,
        templates.0,
        Format::Float16x4 as u32,
        Usage::Normal as u32,
        0,
        12,
    );
    let end = declarator(&mut g, templates.0, gff4::NULL, gff4::NULL, 0, 0);
    let c = chunk(
        &mut g,
        templates,
        "body",
        [20, vertex_count, 2, 0, 0, 10, 0, 0, 2, 1],
        &[position, normal, end],
    );
    g.generic_refs(root, MESH_CHUNKS, &[c]);
    g.list(root, MESH_VERTICES, vertex_bytes.len() as u32, vertex_bytes);
    g.list(root, MESH_INDICES, index_bytes.len() as u32, index_bytes);
    g.bytes()
}

fn vertex(position: [f32; 3], normal: [u16; 4]) -> Vec<u8> {
    let mut v: Vec<u8> = position.iter().flat_map(|f| f.to_le_bytes()).collect();
    v.extend(normal.iter().flat_map(|h| h.to_le_bytes()));
    v
}

/// A half 1.0, -2.0, 0.5 and 0.
const NORMAL: [u16; 4] = [0x3C00, 0xC000, 0x3800, 0];

/// A chunk shall be read with its counts, offsets and bounds as the file has them and its declaration without
/// the end marker; an element's floats shall be each vertex's, a half float widened; and an index shall be the
/// file's with the base vertex added, from the chunk's start index.
#[test]
fn a_chunk_reads_its_declaration_vertices_and_indices() {
    let mut vertices = vertex([1.0, 2.0, 3.0], NORMAL);
    vertices.extend(vertex([4.0, 5.0, 6.0], NORMAL));
    let indices: Vec<u8> = [9u16, 0, 1].iter().flat_map(|i| i.to_le_bytes()).collect();
    let mesh = read(&one_chunk_mesh(&vertices, &indices, 2)).unwrap();
    assert_eq!(mesh.name, "a_mesh");
    let [chunk] = mesh.chunks.as_slice() else {
        panic!("one chunk")
    };
    assert_eq!(
        (chunk.name.as_str(), chunk.vertex_count, chunk.base_vertex),
        ("body", 2, 10)
    );
    assert_eq!(chunk.declaration.len(), 2);
    assert_eq!(
        chunk.bounds,
        Some(Bounds {
            box_min: [-1.0, -2.0, -3.0],
            box_max: [1.0, 2.0, 3.0],
            centre: [0.0; 3],
            radius: 4.0
        })
    );
    let position = chunk.find(Usage::Position, 0).unwrap();
    assert_eq!(
        chunk.floats(position),
        Some(vec![[1.0, 2.0, 3.0, 1.0], [4.0, 5.0, 6.0, 1.0]])
    );
    let normal = chunk.find(Usage::Normal, 0).unwrap();
    assert_eq!(chunk.floats(normal).unwrap()[0], [1.0, -2.0, 0.5, 0.0]);
    assert_eq!(chunk.indices(), vec![10, 11]);
    assert!(chunk.find(Usage::TexCoord, 0).is_none());
}

/// A chunk whose vertices or indices run out of the file's shall be left out, and the mesh still read.
#[test]
fn a_chunk_that_runs_out_of_the_buffers_is_left_out() {
    let vertices = vertex([1.0, 2.0, 3.0], NORMAL);
    let indices = [0u8; 6];
    assert!(read(&one_chunk_mesh(&vertices, &indices, 2)).unwrap().chunks.is_empty());
    let both = [vertices.clone(), vertices].concat();
    assert!(read(&one_chunk_mesh(&both, &[0u8; 4], 2)).unwrap().chunks.is_empty());
}

/// Bytes that are no GFF4, are cut short, or whose top struct has no chunk list shall be refused.
#[test]
fn no_mesh_is_refused() {
    let vertices = [vertex([1.0, 2.0, 3.0], NORMAL), vertex([0.0; 3], NORMAL)].concat();
    let whole = one_chunk_mesh(&vertices, &[0u8; 6], 2);
    assert!(read(&whole[..20]).is_err());
    assert!(read(b"not a mesh at all, not even close").is_err());
    let mut g = Gff::new(*b"MESH");
    let top = g.template(*b"mesh", &[(NAME, STRING, 0)]);
    g.add(top);
    assert!(read(&g.bytes()).is_err());
}

/// A half float shall widen exactly: normal, subnormal, zero of either sign, infinity and NaN.
#[test]
fn a_half_widens_exactly() {
    assert_eq!(half(0x3C00), 1.0);
    assert_eq!(half(0xC000), -2.0);
    assert_eq!(half(0x7BFF), 65504.0);
    assert_eq!(half(0x0001), 1.0 / 16_777_216.0);
    assert_eq!(half(0x8000).to_bits(), (-0.0f32).to_bits());
    assert_eq!(half(0x7C00), f32::INFINITY);
    assert!(half(0x7E00).is_nan());
}

/// A normalised format shall be scaled (signed ones clamped at -1), a D3DCOLOR read as red, green, blue, alpha
/// from its blue-first bytes, and a format's missing components filled (0, 0, 0, 1).
#[test]
fn the_formats_decode_as_direct3d_does() {
    let chunk = |bytes: Vec<u8>| Chunk {
        vertex_size: bytes.len() as u32,
        vertex_count: 1,
        vertices: bytes,
        ..Chunk::default()
    };
    let element = |format| Element {
        stream: 0,
        offset: 0,
        format,
        method: 0,
        usage: Usage::Color,
        usage_index: 0,
    };
    let colour = chunk(vec![0, 51, 255, 255]);
    assert_eq!(
        colour.floats(&element(Format::D3DColor)),
        Some(vec![[1.0, 0.2, 0.0, 1.0]])
    );
    let shorts = chunk([i16::MIN, 32767].iter().flat_map(|s| s.to_le_bytes()).collect());
    assert_eq!(
        shorts.floats(&element(Format::Short2N)),
        Some(vec![[-1.0, 1.0, 0.0, 1.0]])
    );
    assert_eq!(
        shorts.shorts(&element(Format::Short2)),
        Some(vec![[i16::MIN, 32767, 0, 0]])
    );
    assert_eq!(shorts.shorts(&element(Format::Short2N)), None);
    let dec = chunk((511u32 | (512 << 10) | (1 << 20)).to_le_bytes().to_vec());
    assert_eq!(
        dec.floats(&element(Format::Dec3N)),
        Some(vec![[1.0, -1.0, 1.0 / 511.0, 1.0]])
    );
    assert_eq!(
        dec.floats(&element(Format::UDec3)),
        Some(vec![[511.0, 512.0, 1.0, 1.0]])
    );
    assert_eq!(
        dec.floats(&element(Format::Float1))
            .map(|v| [v[0][1], v[0][2], v[0][3]]),
        Some([0.0, 0.0, 1.0])
    );
}

/// An element that does not lie in the vertex shall give no values, and a 32-bit chunk's indices shall be read
/// four bytes each.
#[test]
fn an_element_past_the_vertex_gives_none_and_wide_indices_are_read_whole() {
    let chunk = Chunk {
        vertex_size: 8,
        vertex_count: 1,
        vertices: vec![0; 8],
        index_format: 1,
        base_vertex: 1,
        indices: 0x0001_0000u32.to_le_bytes().to_vec(),
        ..Chunk::default()
    };
    let element = Element {
        stream: 0,
        offset: 4,
        format: Format::Float2,
        method: 0,
        usage: Usage::TexCoord,
        usage_index: 0,
    };
    assert_eq!(chunk.floats(&element), None);
    assert_eq!(chunk.indices(), vec![0x0001_0001]);
}
