//! Decal, distortion and volume textures bound by effect materials.

use crate::render::vfx::asset::EffectLibrary;
use crate::world::level::pictures::read_image;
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
        self.image(install, images, &texture)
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

    /// A 1x1x6 black cubemap handle for `DaoVfxMesh::reflection`, reusing `DefaultTextures::black_cube` when
    /// available and lazily creating a stand-in otherwise (e.g. minimal unit-test worlds).
    pub(super) fn blank_cube(
        &mut self,
        images: &mut Assets<Image>,
        defaults: Option<&crate::render::material::DefaultTextures>,
    ) -> Handle<Image> {
        if let Some(defaults) = defaults {
            return defaults.black_cube.clone();
        }
        self.blank_cube
            .get_or_insert_with(|| images.add(crate::render::material::black_cube_image()))
            .clone()
    }

    /// Resolves an optional texture slot from `loaded`: checks `DefaultTextures::named` first (so `.mat` defaults
    /// like `Default_Black` or `Default_SpecularMask` never trigger missing-file warnings), then loads from the
    /// install, falling back to `fallback`.
    pub(super) fn optional_slot_image(
        &mut self,
        install: &paragon_assets::Index,
        images: &mut Assets<Image>,
        defaults: Option<&crate::render::material::DefaultTextures>,
        loaded: &super::mao::LoadedMao,
        slot: &str,
        fallback: Handle<Image>,
    ) -> Handle<Image> {
        let Some(name) = loaded.texture(slot) else {
            return fallback;
        };
        if let Some(default) = defaults.and_then(|d| d.named(&name)) {
            return default.clone();
        }
        self.image(install, images, &name).unwrap_or(fallback)
    }

    /// A tiling texture, sampled as authored bytes for both colour and distortion: the file
    /// `TexManager::TextureManager::Load` (0x00845D80) takes for `name` (core's `texture_manager_load_file`: the name's
    /// own file, or with none the first of `.dds`, `.tga`, `.png` and `.jpg` the install has, else
    /// `default_missing`'s), kept under core's `texture_cache_name` (0x00845E2E: lower case, cut at its first '.').
    pub(super) fn image(
        &mut self,
        install: &paragon_assets::Index,
        images: &mut Assets<Image>,
        name: &str,
    ) -> Option<Handle<Image>> {
        use paragon_core::rendering::texture_manager::{texture_cache_name, texture_manager_load_file};
        let key = texture_cache_name(name.trim());
        if let Some(found) = self.images.get(&key) {
            return found.clone();
        }
        let made = texture_manager_load_file(name.trim(), |f| install.has(f))
            .and_then(|file| read_image(install, &file, false).map_err(|e| warn!("{file}: {e}")).ok())
            .map(|mut image| {
                image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                    address_mode_u: ImageAddressMode::Repeat,
                    address_mode_v: ImageAddressMode::Repeat,
                    address_mode_w: ImageAddressMode::Repeat,
                    ..ImageSamplerDescriptor::linear()
                });
                image
            })
            .map(|image| images.add(image));
        self.images.insert(key, made.clone());
        made
    }
}
