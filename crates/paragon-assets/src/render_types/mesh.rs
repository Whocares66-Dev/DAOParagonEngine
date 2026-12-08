use paragon_formats::mesh as fmt_mesh;

use crate::{Error, Result, profile};

/// D3DDECLUSAGE: what a vertex element is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Usage {
    Position = 0,
    BlendWeight = 1,
    BlendIndices = 2,
    Normal = 3,
    TexCoord = 5,
    Tangent = 6,
    Binormal = 7,
    Color = 10,
}

impl Usage {
    fn of(self) -> fmt_mesh::Usage {
        match self {
            Self::Position => fmt_mesh::Usage::Position,
            Self::BlendWeight => fmt_mesh::Usage::BlendWeight,
            Self::BlendIndices => fmt_mesh::Usage::BlendIndices,
            Self::Normal => fmt_mesh::Usage::Normal,
            Self::TexCoord => fmt_mesh::Usage::TexCoord,
            Self::Tangent => fmt_mesh::Usage::Tangent,
            Self::Binormal => fmt_mesh::Usage::Binormal,
            Self::Color => fmt_mesh::Usage::Color,
        }
    }
}

/// A model's mesh (`.msh`): its chunks, each with its vertex declaration, vertices and indices.
pub struct Mesh(fmt_mesh::Mesh);

impl Mesh {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Mesh::parse");
        fmt_mesh::read(bytes)
            .map(Self)
            .map_err(|e| Error(format!("not a mesh file: {e}")))
    }

    fn chunk(&self, chunk: u32) -> Option<&fmt_mesh::Chunk> {
        self.0.chunks.get(chunk as usize)
    }

    pub fn chunk_count(&self) -> u32 {
        self.0.chunks.len() as u32
    }

    pub fn chunk_name(&self, chunk: u32) -> String {
        self.chunk(chunk).map_or_default(|c| c.name.clone())
    }

    pub fn vertex_count(&self, chunk: u32) -> u32 {
        self.chunk(chunk).map_or(0, |c| c.vertex_count)
    }

    /// An element's value per vertex as four floats, or None if the chunk has none.
    pub fn floats(&self, chunk: u32, usage: Usage, usage_index: u8) -> Option<Vec<[f32; 4]>> {
        let c = self.chunk(chunk)?;
        let element = c.find(usage.of(), usage_index)?;
        c.floats(element).filter(|v| v.len() == c.vertex_count as usize)
    }

    /// The chunk's box as the file keeps it (the least corner, the most), none where the chunk has none.
    pub fn bounds(&self, chunk: u32) -> Option<([f32; 3], [f32; 3])> {
        self.chunk(chunk)?.bounds.map(|b| (b.box_min, b.box_max))
    }

    /// An element's D3DDECLTYPE, or None if the chunk has none.
    pub fn format(&self, chunk: u32, usage: Usage, usage_index: u8) -> Option<u8> {
        Some(self.chunk(chunk)?.find(usage.of(), usage_index)?.format as u8)
    }

    pub fn blend_indices(&self, chunk: u32) -> Option<Vec<[i16; 4]>> {
        let c = self.chunk(chunk)?;
        let element = c.find(fmt_mesh::Usage::BlendIndices, 0)?;
        c.shorts(element).filter(|v| v.len() == c.vertex_count as usize)
    }

    /// The chunk's triangles, three indices each into its own vertices.
    pub fn indices(&self, chunk: u32) -> Result<Vec<u32>> {
        let c = self
            .chunk(chunk)
            .ok_or_else(|| Error(format!("the mesh has no chunk {chunk}")))?;
        let indices = c.indices();
        if indices.len() == c.index_count as usize {
            Ok(indices)
        } else {
            Err(Error("the chunk's indices stop short".into()))
        }
    }
}
