use paragon_formats::{dds, tga};

use crate::{Error, Result, mip_skip, profile, skipped_side};

/// A texture's picture decoded to plain pixels: rows of red, green, blue, alpha from the top.
#[derive(Clone, Debug)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    /// Decodes a DDS or TGA texture file to RGBA8 pixels (for DDS, taking the largest picture less the texture
    /// quality's mip skip [`mip_skip`]). With `normals`, a normal map in the game's layout (x in alpha, y in green)
    /// comes out as x, y, z in red, green and blue.
    pub fn decode(bytes: &[u8], normals: bool) -> Result<Self> {
        let _phase = profile::phase("core Picture::decode");
        let decoded = if bytes.starts_with(b"DDS ") {
            let side = skipped_side(bytes, mip_skip());
            dds::decode(bytes, side).ok_or_else(|| Error("not a DDS file this reads".into()))?
        } else {
            tga::decode(bytes).ok_or_else(|| Error("not a DDS or TGA file this reads".into()))?
        };
        let image = if normals { dds::normals(&decoded) } else { decoded };
        Ok(Self {
            width: image.width,
            height: image.height,
            rgba: image.rgba,
        })
    }
}
