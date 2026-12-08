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

mod declaration;
mod geometry;
mod reader;
#[cfg(test)]
pub(crate) mod tests;

pub use geometry::half;
pub use reader::read;
pub(crate) use reader::{CHUNK_VERTEX_COUNT, MESH_INDICES, MESH_VERTICES, chunk_of, number, word};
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
