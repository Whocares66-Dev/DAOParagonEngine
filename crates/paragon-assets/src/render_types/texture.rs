use paragon_formats::dds;

use crate::{Error, Result, mip_skip, profile, skipped_side};

/// A texture's picture decoded to plain pixels: rows of red, green, blue, alpha from the top.
#[derive(Clone, Debug)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    /// Decodes a DDS file's largest picture less the texture quality's mip skip ([`mip_skip`]). With `normals`, a
    /// normal map in the game's layout (x in alpha, y in green) comes out as x, y, z in red, green and blue.
    pub fn decode(dds: &[u8], normals: bool) -> Result<Self> {
        let _phase = profile::phase("core Picture::decode");
        let side = skipped_side(dds, mip_skip());
        let decoded = dds::decode(dds, side).ok_or_else(|| Error("not a DDS file this reads".into()))?;
        let image = if normals { dds::normals(&decoded) } else { decoded };
        Ok(Self {
            width: image.width,
            height: image.height,
            rgba: image.rgba,
        })
    }
}

/// A cube map (core's dds::DecodeCube): its largest picture's side, and each face's pictures (red,
/// green, blue, alpha), largest first, in Direct3D's order: +X, -X, +Y, -Y, +Z, -Z.
#[derive(Clone, Debug)]
pub struct Cube {
    pub side: u32,
    pub faces: [Vec<Vec<u8>>; 6],
}

impl Cube {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Cube::decode");
        let cube = dds::decode_cube(bytes).ok_or_else(|| Error("not a cube map this reads".into()))?;
        // As many pictures a face as the face with fewest has.
        let pictures = cube.faces.iter().map(Vec::len).min().unwrap_or(0);
        let side = if pictures == 0 { 0 } else { cube.faces[0][0].width };
        let faces = cube
            .faces
            .map(|face| face.into_iter().take(pictures).map(|image| image.rgba).collect());
        Ok(Self { side, faces })
    }
}
