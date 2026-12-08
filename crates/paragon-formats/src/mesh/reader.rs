use super::{Bounds, Chunk, Element, Format, Mesh, Usage};
use crate::bytes::ReadError;
use crate::gff4::{self, Type};

pub(super) const NAME: u32 = 2;
pub(super) const CHUNK_VERTEX_SIZE: u32 = 8000;
/// ChunkVertexCount: a chunk's vertices. A cloth's unused mesh group has the file's null here.
pub(crate) const CHUNK_VERTEX_COUNT: u32 = 8001;
pub(super) const CHUNK_INDEX_COUNT: u32 = 8002;
pub(super) const CHUNK_PRIMITIVE: u32 = 8003;
pub(super) const CHUNK_INDEX_FORMAT: u32 = 8004;
pub(super) const CHUNK_BASE_VERTEX: u32 = 8005;
pub(super) const CHUNK_VERTEX_OFFSET: u32 = 8006;
pub(super) const CHUNK_MIN_INDEX: u32 = 8007;
pub(super) const CHUNK_VERTICES_REFERENCED: u32 = 8008;
pub(super) const CHUNK_START_INDEX: u32 = 8009;
pub(super) const BOUNDS_BOX_MIN: u32 = 8017;
pub(super) const BOUNDS_BOX_MAX: u32 = 8018;
pub(super) const BOUNDS_SPHERE: u32 = 8019;
pub(super) const CHUNK_BOUNDS: u32 = 8020;
pub(super) const MESH_CHUNKS: u32 = 8021;
/// MeshVertexData: the vertices, a list of bytes. A cloth's mesh at rest has a list of its own under this label.
pub(crate) const MESH_VERTICES: u32 = 8022;
/// MeshIndexData: the indices, a list of bytes.
pub(crate) const MESH_INDICES: u32 = 8023;
pub(super) const CHUNK_DECLARATORS: u32 = 8025;
pub(super) const DECLARATOR_STREAM: u32 = 8026;
pub(super) const DECLARATOR_OFFSET: u32 = 8027;
pub(super) const DECLARATOR_TYPE: u32 = 8028;
pub(super) const DECLARATOR_USAGE: u32 = 8029;
pub(super) const DECLARATOR_USAGE_INDEX: u32 = 8030;
pub(super) const DECLARATOR_METHOD: u32 = 8031;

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
        ..Chunk::default()
    };
    let vertex_bytes = (chunk.vertex_size as usize).checked_mul(chunk.vertex_count as usize)?;
    let index_size = chunk.index_size();
    let index_start = (chunk.start_index as usize).checked_mul(index_size)?;
    let index_bytes = (chunk.index_count as usize).checked_mul(index_size)?;
    let vertices = cut(vertices, chunk.vertex_offset as usize, vertex_bytes)?;
    let indices = cut(indices, index_start, index_bytes)?;
    chunk.vertices = vertices.to_vec();
    chunk.indices = indices.to_vec();
    chunk.name = s.string(NAME).unwrap_or_default();
    chunk.bounds = bounds_of(s);
    if let Some(declarators) = s.list(CHUNK_DECLARATORS) {
        chunk.declaration = declarators.structs().filter_map(|d| element_of(&d)).collect();
    }
    Some(chunk)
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
    let chunks = root.list(MESH_CHUNKS).map_or_else(Vec::new, |list| {
        list.structs().filter_map(|c| chunk_of(&c, vertices, indices)).collect()
    });
    Ok(Mesh {
        name: root.string(NAME).unwrap_or_default(),
        chunks,
    })
}
