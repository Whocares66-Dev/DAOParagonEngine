//! A model's mesh (`.msh`): one vertex buffer and one index buffer for the whole file, cut into chunks, each with a
//! Direct3D 9 vertex declaration of its own; and a vertex element's values per vertex, decoded from its format.
//!
//! Sources: the game's files (DAOLib's survey of all 12,139 `.msh` the game takes, 2026-10-14, every chunk and
//! declarator); DAOLib's reading (`src/dao/core/Model.cpp`, `Model.h`, `ModelNodes.h` at daa5266), which this follows
//! and which is its oracle; and the exe's own reader, `GraphicsStructures::ReadMesh` (0x0057EEE0, DAODecomp
//! `src/Rendering/MeshBuilderGFF.cpp`) and `MeshBuilderGFF::ReadMeshChunk` (0x0057E7D0, `src/Rendering/MeshChunk.cpp`),
//! for the fields' labels and what each is.
//!
//! # The file
//!
//! A GFF4 ([`crate::gff4`]) whose top struct holds:
//!
//! | Label | What |
//! |---|---|
//! | 2 | the mesh's name |
//! | 8021 | the chunks, a list of structs |
//! | 8022 | the vertices: a list of U8, every chunk's vertices one after another |
//! | 8023 | the indices: a list of U8 too, 16- or 32-bit indices by each chunk's index format |
//!
//! A chunk's fields, each a whole number of whatever width the file gave it (the exe reads each by its slot's word,
//! `ReadUInt`):
//!
//! | Label | What |
//! |---|---|
//! | 2 | its name, which a model's mesh node names it by |
//! | 8000 | the bytes of one vertex |
//! | 8001 | its vertices |
//! | 8002 | its indices |
//! | 8003 | the primitive: 0, a triangle list, in every chunk the game has |
//! | 8004 | the index format: 1 for 32-bit indices, else 16-bit (3 chunks of the game's are 32-bit) |
//! | 8005 | the base vertex, added to each index |
//! | 8006 | where its vertices start in the file's vertices, in bytes |
//! | 8007 | the least index |
//! | 8008 | the vertices its indices reach |
//! | 8009 | where its indices start in the file's indices, in indices |
//! | 8020 | its bounds, a struct: the box's least corner (8017) and most (8018), four floats each, and the sphere (8019): its centre and radius |
//! | 8025 | its declaration, a list of structs, each a `D3DVERTEXELEMENT9`: stream (8026), offset in the vertex (8027), type (8028, `D3DDECLTYPE`), usage (8029, `D3DDECLUSAGE`), usage index (8030), method (8031) |
//!
//! The declaration ends with `D3DDECL_END`, whose type is the file's null (0xFFFFFFFF); an element whose type or
//! usage is no Direct3D 9 one is that end marker, and is left out. Every element of the game's is in stream 0.
//!
//! # Reading
//!
//! A chunk whose vertices or indices run out of the file's is left out, as DAOLib leaves it. A chunk's vertices and
//! indices are copied out of the file, so a [`Mesh`] owns them. An element's value per vertex is four floats, the
//! components its format lacks filled as Direct3D fills them, (0, 0, 0, 1); a normalised format is scaled to [0, 1]
//! or [-1, 1].
//!
//! The exe reads two fields of the top struct DAOLib does not: 8032, which `ReadMesh` hands `CreateIndexStream` as
//! the whole index buffer's format (DAOLib's survey found it read by nothing, and 0x006F0074 in 91 files), and 8033,
//! a flag of the vertex stream; and a chunk's 8034, its instance count. None of them is read here yet.

use crate::bytes::{self, ReadError};
use crate::gff4::{self, Type};

const NAME: u32 = 2;
const CHUNK_VERTEX_SIZE: u32 = 8000;
/// ChunkVertexCount: a chunk's vertices. A cloth's unused mesh group has the file's null here.
pub(crate) const CHUNK_VERTEX_COUNT: u32 = 8001;
const CHUNK_INDEX_COUNT: u32 = 8002;
const CHUNK_PRIMITIVE: u32 = 8003;
const CHUNK_INDEX_FORMAT: u32 = 8004;
const CHUNK_BASE_VERTEX: u32 = 8005;
const CHUNK_VERTEX_OFFSET: u32 = 8006;
const CHUNK_MIN_INDEX: u32 = 8007;
const CHUNK_VERTICES_REFERENCED: u32 = 8008;
const CHUNK_START_INDEX: u32 = 8009;
const BOUNDS_BOX_MIN: u32 = 8017;
const BOUNDS_BOX_MAX: u32 = 8018;
const BOUNDS_SPHERE: u32 = 8019;
const CHUNK_BOUNDS: u32 = 8020;
const MESH_CHUNKS: u32 = 8021;
/// MeshVertexData: the vertices, a list of bytes. A cloth's mesh at rest has a list of its own under this label.
pub(crate) const MESH_VERTICES: u32 = 8022;
/// MeshIndexData: the indices, a list of bytes.
pub(crate) const MESH_INDICES: u32 = 8023;
const CHUNK_DECLARATORS: u32 = 8025;
const DECLARATOR_STREAM: u32 = 8026;
const DECLARATOR_OFFSET: u32 = 8027;
const DECLARATOR_TYPE: u32 = 8028;
const DECLARATOR_USAGE: u32 = 8029;
const DECLARATOR_USAGE_INDEX: u32 = 8030;
const DECLARATOR_METHOD: u32 = 8031;

/// The index format that makes a chunk's indices 32-bit; any other is 16-bit.
const INDEX_FORMAT_32: u32 = 1;

/// What a vertex element is for: Direct3D 9's `D3DDECLUSAGE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Usage {
    Position = 0,
    BlendWeight = 1,
    BlendIndices = 2,
    Normal = 3,
    PointSize = 4,
    TexCoord = 5,
    Tangent = 6,
    Binormal = 7,
    TessFactor = 8,
    PositionT = 9,
    Color = 10,
    Fog = 11,
    Depth = 12,
    Sample = 13,
}

impl Usage {
    /// The usage a declarator's number names; none for a number Direct3D 9 has no usage of (the end marker's).
    pub fn of(raw: i64) -> Option<Self> {
        Some(match raw {
            0 => Self::Position,
            1 => Self::BlendWeight,
            2 => Self::BlendIndices,
            3 => Self::Normal,
            4 => Self::PointSize,
            5 => Self::TexCoord,
            6 => Self::Tangent,
            7 => Self::Binormal,
            8 => Self::TessFactor,
            9 => Self::PositionT,
            10 => Self::Color,
            11 => Self::Fog,
            12 => Self::Depth,
            13 => Self::Sample,
            _ => return None,
        })
    }
}

/// How a vertex element is kept: Direct3D 9's `D3DDECLTYPE`. The game's meshes use Float2, Float3, Float4, Short4,
/// Float16x2 and Float16x4.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Format {
    Float1 = 0,
    Float2 = 1,
    Float3 = 2,
    Float4 = 3,
    /// A `D3DCOLOR`: ARGB in a little-endian word, so the bytes blue, green, red, alpha.
    D3DColor = 4,
    UByte4 = 5,
    Short2 = 6,
    Short4 = 7,
    UByte4N = 8,
    Short2N = 9,
    Short4N = 10,
    UShort2N = 11,
    UShort4N = 12,
    UDec3 = 13,
    Dec3N = 14,
    Float16x2 = 15,
    Float16x4 = 16,
}

impl Format {
    /// The format a declarator's number names; none for a number Direct3D 9 has no type of (the end marker's).
    pub fn of(raw: i64) -> Option<Self> {
        Some(match raw {
            0 => Self::Float1,
            1 => Self::Float2,
            2 => Self::Float3,
            3 => Self::Float4,
            4 => Self::D3DColor,
            5 => Self::UByte4,
            6 => Self::Short2,
            7 => Self::Short4,
            8 => Self::UByte4N,
            9 => Self::Short2N,
            10 => Self::Short4N,
            11 => Self::UShort2N,
            12 => Self::UShort4N,
            13 => Self::UDec3,
            14 => Self::Dec3N,
            15 => Self::Float16x2,
            16 => Self::Float16x4,
            _ => return None,
        })
    }

    /// The bytes an element of the format takes.
    pub fn size(self) -> usize {
        match self {
            Self::Float1
            | Self::D3DColor
            | Self::UByte4
            | Self::UByte4N
            | Self::Short2
            | Self::Short2N
            | Self::UShort2N
            | Self::UDec3
            | Self::Dec3N
            | Self::Float16x2 => 4,
            Self::Float2 | Self::Short4 | Self::Short4N | Self::UShort4N | Self::Float16x4 => 8,
            Self::Float3 => 12,
            Self::Float4 => 16,
        }
    }

    /// The components an element of the format holds.
    pub fn components(self) -> usize {
        match self {
            Self::Float1 => 1,
            Self::Float2 | Self::Short2 | Self::Short2N | Self::UShort2N | Self::Float16x2 => 2,
            Self::Float3 | Self::UDec3 | Self::Dec3N => 3,
            _ => 4,
        }
    }
}

/// One element of a chunk's vertex declaration, as the file has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Element {
    pub stream: u16,
    /// Where it is in the vertex, in bytes.
    pub offset: u16,
    pub format: Format,
    pub method: u8,
    pub usage: Usage,
    pub usage_index: u8,
}

/// A chunk's bounds as the file keeps them: the box of its places, and the sphere about the box's centre.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    pub box_min: [f32; 3],
    pub box_max: [f32; 3],
    pub centre: [f32; 3],
    pub radius: f32,
}

/// One chunk of a mesh: its declaration, its counts and offsets as the file has them, and its own vertices and
/// indices, copied out of the file's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chunk {
    pub name: String,
    /// The declaration without its end marker, in the file's order.
    pub declaration: Vec<Element>,
    pub vertex_size: u32,
    pub vertex_count: u32,
    pub index_count: u32,
    /// 0, a triangle list, in every chunk the game has.
    pub primitive: u32,
    /// 1 for 32-bit indices, else 16-bit.
    pub index_format: u32,
    pub base_vertex: u32,
    /// Where its vertices start in the file's, in bytes.
    pub vertex_offset: u32,
    pub min_index: u32,
    pub vertices_referenced: u32,
    /// Where its indices start in the file's, in indices.
    pub start_index: u32,
    /// Its vertices: `vertex_count` of `vertex_size` bytes.
    pub vertices: Vec<u8>,
    /// Its indices: `index_count` of 2 or 4 bytes.
    pub indices: Vec<u8>,
    /// None where the chunk has no bounds, or they are not whole.
    pub bounds: Option<Bounds>,
}

/// A mesh file: its name and its chunks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub name: String,
    pub chunks: Vec<Chunk>,
}

/// A whole-number field of whatever width and sign the file gave it (U32, S32, U16, S16, U8 or S8), widened: how
/// DAOLib reads a model's numbers. None for a field that is none of those.
pub(crate) fn number(s: &gff4::Struct<'_>, label: u32) -> Option<i64> {
    s.u32(label)
        .map(i64::from)
        .or_else(|| s.i32(label).map(i64::from))
        .or_else(|| s.u16(label).map(i64::from))
        .or_else(|| s.i16(label).map(i64::from))
        .or_else(|| s.u8(label).map(i64::from))
        .or_else(|| s.i8(label).map(i64::from))
}

/// A whole-number field as a 32-bit word, 0 where there is none.
pub(crate) fn word(s: &gff4::Struct<'_>, label: u32) -> u32 {
    number(s, label).unwrap_or(0) as u32
}

/// A declarator's element; none for the end marker or a type or usage Direct3D 9 has not.
fn element_of(declarator: &gff4::Struct<'_>) -> Option<Element> {
    let end = i64::from(gff4::NULL);
    let format = Format::of(number(declarator, DECLARATOR_TYPE).unwrap_or(end))?;
    let usage = Usage::of(number(declarator, DECLARATOR_USAGE).unwrap_or(end))?;
    Some(Element {
        stream: number(declarator, DECLARATOR_STREAM).unwrap_or(0) as u16,
        offset: number(declarator, DECLARATOR_OFFSET).unwrap_or(0) as u16,
        format,
        method: number(declarator, DECLARATOR_METHOD).unwrap_or(0) as u8,
        usage,
        usage_index: number(declarator, DECLARATOR_USAGE_INDEX).unwrap_or(0) as u8,
    })
}

/// The first three of a field's floats, where it has at least three.
fn three(s: &gff4::Struct<'_>, label: u32) -> Option<[f32; 3]> {
    let f = s.floats(label).filter(|f| f.len() >= 3)?;
    Some([f[0], f[1], f[2]])
}

/// A chunk's bounds: none where the struct or any of its three vectors is missing or short.
fn bounds_of(chunk: &gff4::Struct<'_>) -> Option<Bounds> {
    let bounds = chunk.child(CHUNK_BOUNDS)?;
    let box_min = three(&bounds, BOUNDS_BOX_MIN)?;
    let box_max = three(&bounds, BOUNDS_BOX_MAX)?;
    let sphere = bounds.floats(BOUNDS_SPHERE).filter(|f| f.len() >= 4)?;
    Some(Bounds {
        box_min,
        box_max,
        centre: [sphere[0], sphere[1], sphere[2]],
        radius: sphere[3],
    })
}

/// `len` bytes of `from` at `at`, none where they run out of it or the sum overflows.
fn cut(from: &[u8], at: usize, len: usize) -> Option<&[u8]> {
    from.get(at..at.checked_add(len)?)
}

/// A chunk's struct read, its vertices and indices cut from the buffers given (the file's, or a cloth's own). None
/// where they run out of the buffers.
pub(crate) fn chunk_of(s: &gff4::Struct<'_>, vertices: &[u8], indices: &[u8]) -> Option<Chunk> {
    let mut chunk = Chunk {
        name: s.string(NAME).unwrap_or_default(),
        vertex_size: word(s, CHUNK_VERTEX_SIZE),
        vertex_count: word(s, CHUNK_VERTEX_COUNT),
        index_count: word(s, CHUNK_INDEX_COUNT),
        primitive: word(s, CHUNK_PRIMITIVE),
        index_format: word(s, CHUNK_INDEX_FORMAT),
        base_vertex: word(s, CHUNK_BASE_VERTEX),
        vertex_offset: word(s, CHUNK_VERTEX_OFFSET),
        min_index: word(s, CHUNK_MIN_INDEX),
        vertices_referenced: word(s, CHUNK_VERTICES_REFERENCED),
        start_index: word(s, CHUNK_START_INDEX),
        bounds: bounds_of(s),
        declaration: s.structs(CHUNK_DECLARATORS).iter().filter_map(element_of).collect(),
        ..Chunk::default()
    };
    let vertex_bytes = (chunk.vertex_size as usize).checked_mul(chunk.vertex_count as usize)?;
    let index_size = chunk.index_size();
    let index_start = (chunk.start_index as usize).checked_mul(index_size)?;
    let index_bytes = (chunk.index_count as usize).checked_mul(index_size)?;
    chunk.vertices = cut(vertices, chunk.vertex_offset as usize, vertex_bytes)?.to_vec();
    chunk.indices = cut(indices, index_start, index_bytes)?.to_vec();
    Some(chunk)
}

/// A half float widened to a float, exactly: a subnormal half is its fraction times 2^-24, an exponent of 31 an
/// infinity or a NaN.
pub fn half(bits: u16) -> f32 {
    /// A subnormal half's step, 2^-24.
    const SUBNORMAL_STEP: f32 = 1.0 / 16_777_216.0;
    /// The difference of a float's exponent bias (127) and a half's (15).
    const BIAS_DIFFERENCE: u32 = 127 - 15;
    let sign = u32::from(bits >> 15);
    let exponent = u32::from((bits >> 10) & 0x1F);
    let fraction = u32::from(bits & 0x3FF);
    let value = match exponent {
        0 => fraction as f32 * SUBNORMAL_STEP,
        31 if fraction == 0 => f32::INFINITY,
        31 => f32::NAN,
        _ => f32::from_bits(((exponent + BIAS_DIFFERENCE) << 23) | (fraction << 13)),
    };
    if sign != 0 { -value } else { value }
}

/// One component of an element of a vertex, as a float, normalised where the format is. The element lies in the
/// vertex ([`Chunk::floats`] checks it), so a read past it gives 0 only on bytes the check let through.
fn component(vertex: &[u8], at: usize, format: Format, i: usize) -> f32 {
    /// The bytes of a `D3DCOLOR` holding red, green, blue and alpha, in that order.
    const COLOUR_BYTE: [usize; 4] = [2, 1, 0, 3];
    let what = "a vertex element";
    let byte = |k: usize| bytes::u8_at(vertex, at + k, what).unwrap_or(0);
    let short = |k: usize| bytes::i16_at(vertex, at + k * 2, what).unwrap_or(0);
    let ushort = |k: usize| bytes::u16_at(vertex, at + k * 2, what).unwrap_or(0);
    match format {
        Format::Float1 | Format::Float2 | Format::Float3 | Format::Float4 => {
            bytes::f32_at(vertex, at + i * 4, what).unwrap_or(0.0)
        }
        Format::Float16x2 | Format::Float16x4 => half(ushort(i)),
        Format::UByte4 => f32::from(byte(i)),
        Format::UByte4N => f32::from(byte(i)) / 255.0,
        Format::D3DColor => f32::from(byte(COLOUR_BYTE[i & 3])) / 255.0,
        Format::Short2 | Format::Short4 => f32::from(short(i)),
        Format::Short2N | Format::Short4N => (f32::from(short(i)) / 32767.0).max(-1.0),
        Format::UShort2N | Format::UShort4N => f32::from(ushort(i)) / 65535.0,
        Format::UDec3 | Format::Dec3N => {
            let word = bytes::u32_at(vertex, at, what).unwrap_or(0);
            let bits = (word >> (10 * i)) & 0x3FF;
            if format == Format::UDec3 {
                bits as f32
            } else {
                let value = if bits >= 512 { bits as i32 - 1024 } else { bits as i32 };
                (value as f32 / 511.0).max(-1.0)
            }
        }
    }
}

impl Chunk {
    /// The element of a usage and usage index: the first the declaration has. None for none.
    pub fn find(&self, usage: Usage, usage_index: u8) -> Option<&Element> {
        self.declaration
            .iter()
            .find(|e| e.usage == usage && e.usage_index == usage_index)
    }

    /// The bytes of one index: 4 for the 32-bit format, else 2.
    pub fn index_size(&self) -> usize {
        if self.index_format == INDEX_FORMAT_32 { 4 } else { 2 }
    }

    /// An element's value for each vertex as four floats, the components its format lacks filled as Direct3D fills
    /// them, (0, 0, 0, 1): a normalised format scaled to [0, 1] or [-1, 1] (a signed one clamped at -1), a
    /// `D3DCOLOR` as red, green, blue, alpha, a half float widened. None where the element does not lie in the
    /// vertex, or the vertex has no size.
    pub fn floats(&self, element: &Element) -> Option<Vec<[f32; 4]>> {
        let size = self.vertex_size as usize;
        if size == 0 || element.offset as usize + element.format.size() > size {
            return None;
        }
        let components = element.format.components();
        Some(
            self.vertices
                .chunks_exact(size)
                .map(|vertex| {
                    let mut value = [0.0, 0.0, 0.0, 1.0];
                    for (i, slot) in value.iter_mut().enumerate().take(components) {
                        *slot = component(vertex, element.offset as usize, element.format, i);
                    }
                    value
                })
                .collect(),
        )
    }

    /// A Short2 or Short4 element for each vertex as four integers, the rest 0: the blend indices, each an index into
    /// the mesh node's bones used. None for another format, or an element that does not lie in the vertex.
    pub fn shorts(&self, element: &Element) -> Option<Vec<[i16; 4]>> {
        if !matches!(element.format, Format::Short2 | Format::Short4) {
            return None;
        }
        let size = self.vertex_size as usize;
        let components = element.format.components();
        if size == 0 || element.offset as usize + components * 2 > size {
            return None;
        }
        Some(
            self.vertices
                .chunks_exact(size)
                .map(|vertex| {
                    let mut value = [0; 4];
                    for (i, slot) in value.iter_mut().enumerate().take(components) {
                        let at = element.offset as usize + i * 2;
                        *slot = bytes::i16_at(vertex, at, "a blend index").unwrap_or(0);
                    }
                    value
                })
                .collect(),
        )
    }

    /// The chunk's indices into its own vertices: each the file's, 16- or 32-bit, with the base vertex added (as a
    /// 32-bit sum, which wraps as the C++ reader's does).
    pub fn indices(&self) -> Vec<u32> {
        let base = self.base_vertex;
        if self.index_size() == 4 {
            self.indices
                .as_chunks::<4>()
                .0
                .iter()
                .map(|i| u32::from_le_bytes(*i).wrapping_add(base))
                .collect()
        } else {
            self.indices
                .as_chunks::<2>()
                .0
                .iter()
                .map(|i| u32::from(u16::from_le_bytes(*i)).wrapping_add(base))
                .collect()
        }
    }
}

/// Reads a mesh file. Refuses bytes that are no GFF4, or whose top struct has no chunk list; a chunk whose vertices
/// or indices run out of the file's is left out.
pub fn read(bytes: &[u8]) -> Result<Mesh, ReadError> {
    let file = gff4::File::parse(bytes)?;
    let root = file.root().filter(|r| r.has(MESH_CHUNKS)).ok_or(ReadError {
        at: 0,
        what: "a mesh: a top struct with chunks",
    })?;
    let vertices = root.list_bytes(MESH_VERTICES, Type::U8).unwrap_or_default();
    let indices = root.list_bytes(MESH_INDICES, Type::U8).unwrap_or_default();
    Ok(Mesh {
        name: root.string(NAME).unwrap_or_default(),
        chunks: root
            .structs(MESH_CHUNKS)
            .iter()
            .filter_map(|c| chunk_of(c, vertices, indices))
            .collect(),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::gff4::{GENERIC, LIST, REFERENCE, STRUCT};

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
        pub(crate) fn new(file_type: &[u8; 4]) -> Self {
            Self {
                file_type: *file_type,
                templates: Vec::new(),
                data: Vec::new(),
            }
        }

        /// Adds a template of fields (label, type or template, flags) and gives its index.
        pub(crate) fn template(&mut self, label: &[u8; 4], fields: &[(u32, u16, u16)]) -> u16 {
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
            self.templates.push((*label, laid, offset));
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
    pub(crate) fn chunk_templates(g: &mut Gff, extra: &[(u32, u16, u16)]) -> (u16, u16, u16) {
        let declarator = g.template(
            b"decl",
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
            b"bnds",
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
        let chunk = g.template(b"chnk", &fields);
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
        let mut g = Gff::new(b"MESH");
        let top = g.template(
            b"mesh",
            &[
                (NAME, STRING, 0),
                (MESH_CHUNKS, GENERIC, GENERIC_REFS),
                (MESH_VERTICES, U8, LIST),
                (MESH_INDICES, U8, LIST),
            ],
        );
        let templates = chunk_templates(&mut g, &[]);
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
        let mut g = Gff::new(b"MESH");
        let top = g.template(b"mesh", &[(NAME, STRING, 0)]);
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
}
