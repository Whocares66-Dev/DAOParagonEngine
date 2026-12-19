//! Baked SpeedTree wind tables and the instance wind counter.
use super::bake::{
    baker, baker_command, baker_path_arg, cache_dir, cache_hash, legacy_cache_hash, publish_file, speedtree_dll,
    staging_path,
};
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension},
};
use paragon_assets::{Index, LevelLayout};
use std::path::Path;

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

/// The wind table the baker made for the area's wind (tools/spt_bake's `--wind`), as an array of five winds, each a
/// texture of one sample a row at 30 Hz: dao_tree.wesl reads it by Bevy's time. With no wind file, or no baker, the
/// matrices are the identity and the leaves still.
pub fn wind_table(install: &Index, game: &Path, layout: &LevelLayout) -> Image {
    wind_table_with_baker(install, game, layout, baker().as_deref())
}

pub(crate) fn wind_table_with_baker(install: &Index, game: &Path, layout: &LevelLayout, baker: Option<&Path>) -> Image {
    wind_table_in(&cache_dir(game), install, game, layout, baker)
}

pub(super) fn wind_table_in(
    dir: &Path,
    install: &Index,
    game: &Path,
    layout: &LevelLayout,
    baker: Option<&Path>,
) -> Image {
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
    let table = values.and_then(|values| bake_wind_values(dir, game, &values, baker));
    table.unwrap_or_else(still_wind)
}

/// Reads or bakes the `.pwnd` wind table for `values` inside `dir` (`<game>/paragon/speedtree`).
pub(super) fn bake_wind_values(dir: &Path, game: &Path, values: &[f32; 9], baker: Option<&Path>) -> Option<Image> {
    let hash = cache_hash(values.iter().flat_map(|v| v.to_bits().to_le_bytes()));
    let path = dir.join(format!("wind-{hash:016x}.pwnd"));
    if let Ok(bytes) = std::fs::read(&path) {
        if let Some(image) = wind_image(bytes) {
            return Some(image);
        }
        warn!("wind cache {} invalid; rebuilding", path.display());
        let _ = std::fs::remove_file(&path);
    }
    let Some(baker) = baker else {
        // Offline pre-baked fallback: reuse previous revision's `.pwnd` if present when no baker is available.
        let legacy_hash = legacy_cache_hash(values.iter().flat_map(|v| v.to_bits().to_le_bytes()));
        let legacy_path = dir.join(format!("wind-{legacy_hash:016x}.pwnd"));
        return std::fs::read(&legacy_path).ok().and_then(wind_image);
    };
    let _phase = paragon_assets::profile::phase("trees: wind baker process");
    std::fs::create_dir_all(dir).ok()?;
    let staged = staging_path(dir, &format!("wind-{hash:016x}"), "pwnd");
    let dll = speedtree_dll(game);
    let output = baker_command(baker)
        .arg("--wind")
        .arg(baker_path_arg(baker, &dll))
        .arg(baker_path_arg(baker, &staged))
        .args(values.iter().map(ToString::to_string))
        .output()
        .map_err(|e| warn!("wind baker: {e}"))
        .ok()?;
    if !output.status.success() {
        warn!("wind baker: {}", String::from_utf8_lossy(&output.stdout).trim());
        let _ = std::fs::remove_file(&staged);
        return None;
    }
    let bytes = match std::fs::read(&staged) {
        Ok(bytes) => bytes,
        Err(e) => {
            warn!("wind baker output {}: {e}", staged.display());
            let _ = std::fs::remove_file(&staged);
            return None;
        }
    };
    let Some(image) = wind_image(bytes) else {
        warn!("wind baker produced invalid {}; discarding", staged.display());
        let _ = std::fs::remove_file(&staged);
        return None;
    };
    if let Err(e) = publish_file(&staged, &path) {
        warn!("wind cache {}: {e}", path.display());
        let _ = std::fs::remove_file(&staged);
    }
    Some(image)
}

/// A baked wind file ("PWND", version 1, winds, samples, texels, then float4 texels) as the array texture.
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
