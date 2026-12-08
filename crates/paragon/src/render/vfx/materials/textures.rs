//! Decal, distortion and volume textures bound by effect materials.

use super::ensure_ext;
use crate::render::vfx::asset::EffectLibrary;
use crate::world::level::pictures::{decode_color_as_srgb, read_image};
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;

impl EffectLibrary {
    /// Reads the diffuse/decal texture referenced by `mao`'s `mml_tDiffuse` or `mml_tDecal` slot.
    pub(super) fn load_mao_decal(
        &mut self,
        install: &paragon_assets::Index,
        images: &mut Assets<Image>,
        object: &str,
        mao: &paragon_assets::Mao,
    ) -> Result<Handle<Image>, String> {
        let texture = mao
            .textures()
            .into_iter()
            .find(|t| t.slot.eq_ignore_ascii_case("mml_tdiffuse") || t.slot.eq_ignore_ascii_case("mml_tdecal"))
            .map(|t| t.resource)
            .ok_or_else(|| format!("{object}.mao has no decal"))?;
        self.image(install, images, &texture, decode_color_as_srgb())
            .ok_or_else(|| format!("{object}.mao: {texture} not read"))
    }

    /// A white texel of each dimension, bound where a family samples the other.
    pub(super) fn blanks(&mut self, images: &mut Assets<Image>) -> (Handle<Image>, Handle<Image>) {
        use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

        if let Some(made) = &self.blanks {
            return made.clone();
        }
        let mut blank = |dimension| {
            images.add(Image::new_fill(
                Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                dimension,
                &[255, 255, 255, 255],
                TextureFormat::Rgba8Unorm,
                RenderAssetUsages::RENDER_WORLD,
            ))
        };
        let made = (blank(TextureDimension::D2), blank(TextureDimension::D3));
        self.blanks = Some(made.clone());
        made
    }

    /// A tiling texture, with sRGB decoding for authored colour in the HDR frame.
    pub(super) fn image(
        &mut self,
        install: &paragon_assets::Index,
        images: &mut Assets<Image>,
        name: &str,
        srgb: bool,
    ) -> Option<Handle<Image>> {
        let file = ensure_ext(name, ".dds");
        // A resource can be used as both a decal and distortion data.
        let key = if srgb { format!("srgb:{file}") } else { file };
        if let Some(found) = self.images.get(&key) {
            return found.clone();
        }
        // A volume's frames loop through its depth.
        let file = if srgb { &key["srgb:".len()..] } else { &key };
        let made = read_image(install, file, srgb)
            .map(|mut image| {
                image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                    address_mode_u: ImageAddressMode::Repeat,
                    address_mode_v: ImageAddressMode::Repeat,
                    address_mode_w: ImageAddressMode::Repeat,
                    ..ImageSamplerDescriptor::linear()
                });
                image
            })
            .map(|image| images.add(image))
            .map_err(|e| warn!("{file}: {e}"))
            .ok();
        self.images.insert(key, made.clone());
        made
    }
}
