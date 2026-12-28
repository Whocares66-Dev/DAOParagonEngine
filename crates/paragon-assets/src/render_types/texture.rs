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

/// A volume texture (`dds::decode_volume`): its largest mip's dimensions and each mip's slices laid out slice by slice
/// as RGBA8 pixels, largest mip first.
#[derive(Clone, Debug)]
pub struct Volume {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub mips: Vec<Vec<u8>>,
}

impl Volume {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Volume::decode");
        let volume = dds::decode_volume(bytes).ok_or_else(|| Error("not a volume texture this reads".into()))?;
        let first = volume
            .mips
            .first()
            .ok_or_else(|| Error("volume texture has no mips".into()))?;
        Ok(Self {
            width: first.width,
            height: first.height,
            depth: first.depth,
            mips: volume.mips.into_iter().map(|mip| mip.rgba).collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Volume;

    #[test]
    fn volume_decode_extracts_dimensions_and_mips() {
        let mut dds = vec![0u8; 128];
        dds[..4].copy_from_slice(b"DDS ");
        for (offset, value) in [
            (4, 124u32),
            (12, 2),
            (16, 2),
            (24, 2),
            (28, 2),
            (76, 32),
            (80, 0x41),
            (88, 32),
            (112, 0x20_0000),
        ] {
            dds[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        // Mip 0: 2x2x2 BGRA8 -> 32 bytes; Mip 1: 1x1x1 BGRA8 -> 4 bytes
        for i in 0..8u8 {
            dds.extend_from_slice(&[i, i + 10, i + 20, 255]);
        }
        dds.extend_from_slice(&[1, 2, 3, 4]);

        let vol = Volume::decode(&dds).expect("volume decode");
        assert_eq!((vol.width, vol.height, vol.depth), (2, 2, 2));
        assert_eq!(vol.mips.len(), 2);
        assert_eq!(vol.mips[0].len(), 32);
        assert_eq!(&vol.mips[0][0..4], &[20, 10, 0, 255]);
        assert_eq!(vol.mips[1], vec![3, 2, 1, 4]);
        assert!(Volume::decode(b"bad").is_err());
    }
}
