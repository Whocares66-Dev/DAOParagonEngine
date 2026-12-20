//! SpeedTree wind table generation (`CSpeedWind`) and the instance wind counter.
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension},
};
use paragon_assets::{Index, LevelLayout};

/// The wind matrices' counter (0x00C31868), retained across level loads in this app.
#[derive(Resource, Default)]
pub struct WindCounter(pub(super) u32);

impl WindCounter {
    pub(super) fn next(&mut self) -> u32 {
        let n = self.0;
        self.0 = self.0.wrapping_add(1);
        n
    }
}

/// The leaf angles of the exe's wind text (`NumWindMatricesAndLeafAngles 6 8`, 0x005369C0).
pub(super) const WIND_LEAF_ANGLES: usize = 8;

/// A wind table's texels a sample: six matrices of four rows, then the eight leaf angles two to a texel.
pub(super) const WIND_TEXELS: u32 = 28;

/// Generates the area's SpeedTree wind table in memory (`CSpeedWind`), as an array of five winds,
/// each a texture of one sample a row at 30 Hz (`dao_tree.wesl` reads it by Bevy's time).
/// With no wind file, the matrices are the identity and the leaves still.
pub fn wind_table(install: &Index, layout: &LevelLayout) -> Image {
    let values = (!layout.wind.is_empty())
        .then(|| {
            let mut name = layout.wind.to_ascii_lowercase();
            if !name.ends_with(".wnd") {
                name.push_str(".wnd");
            }
            install.read(&name).ok()
        })
        .flatten()
        .and_then(|bytes| paragon_assets::wind_read(&bytes));
    values.map_or_else(still_wind, |values| {
        let _phase = paragon_assets::profile::phase("trees: wind generate");
        let bytes = paragon_formats::speedtree::wind::generate_wind_table_bytes(&values);
        wind_array(paragon_formats::speedtree::wind::WIND_SAMPLES as u32, bytes)
    })
}

/// Converts a wind table buffer ("PWND", version 1, winds, samples, texels, then float4 texels) into the array texture.
#[cfg(test)]
pub(super) fn wind_image(mut bytes: Vec<u8>) -> Option<Image> {
    const HEADER_LEN: usize = 20;
    let word = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let (winds, samples, texels) = (word(8)?, word(12)?, word(16)?);
    if bytes.get(..4)? != b"PWND" || word(4)? != 1 || winds != 5 || texels != WIND_TEXELS || samples == 0 {
        return None;
    }
    let data_len = bytes.len() - HEADER_LEN;
    if data_len != (winds * samples * texels) as usize * 16 {
        return None;
    }
    bytes.copy_within(HEADER_LEN.., 0);
    bytes.truncate(data_len);
    Some(wind_array(samples, bytes))
}

fn wind_array(samples: u32, data: Vec<u8>) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: WIND_TEXELS,
            height: samples,
            depth_or_array_layers: 5,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba32Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::D2Array),
        ..default()
    });
    image
}

/// No wind: the identity for every matrix, the leaves at rest.
pub(super) fn still_wind() -> Image {
    let mut texels = Vec::with_capacity(5 * WIND_TEXELS as usize * 16);
    for texel in 0..WIND_TEXELS {
        let mut v = [0f32; 4];
        if texel < 24 {
            v[(texel % 4) as usize] = 1.0;
        }
        texels.extend(v.iter().flat_map(|f| f.to_le_bytes()));
    }
    let wind_bytes = texels.len();
    for _ in 1..5 {
        texels.extend_from_within(..wind_bytes);
    }
    wind_array(1, texels)
}
