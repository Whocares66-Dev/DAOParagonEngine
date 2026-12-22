//! A Bink movie's picture (ui/video.rs plays it), drawn by the interface's pass from the decoder's planes.

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;
use paragon_assets::{Planes, VideoInfo};

/// A movie's picture: the decoder's planes as textures, which dao_bink.wesl makes the colours of on the GPU, as the
/// game's Bink pixel shaders do.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug, Default)]
pub struct BinkPicture {
    #[texture(0)]
    #[sampler(1)]
    y: Handle<Image>,
    /// The V plane.
    #[texture(2)]
    cr: Handle<Image>,
    /// The U plane.
    #[texture(3)]
    cb: Handle<Image>,
    /// The alpha plane, one opaque texel for a movie without.
    #[texture(4)]
    alpha: Handle<Image>,
}

pub struct BinkPicturePlugin;

impl Plugin for BinkPicturePlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "shaders/dao_bink.wesl");
        app.add_plugins(UiMaterialPlugin::<BinkPicture>::default());
    }
}

impl UiMaterial for BinkPicture {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_bink.wesl".into()
    }
}

/// A plane of `value` all over.
fn plane((width, height): (u32, u32), value: u8) -> Image {
    let mut image = Image::new_fill(
        Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[value],
        TextureFormat::R8Unorm,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::linear();
    image
}

impl BinkPicture {
    /// The textures of a movie's frames, black until the first is shown: a luma of 16 and a chroma of 128.
    pub(crate) fn blank(info: &VideoInfo, images: &mut Assets<Image>) -> Self {
        let size = (info.width, info.height);
        Self {
            y: images.add(plane(size, 16)),
            cr: images.add(plane(info.chroma_size(), 128)),
            cb: images.add(plane(info.chroma_size(), 128)),
            alpha: images.add(plane(if info.alpha { size } else { (1, 1) }, 255)),
        }
    }

    /// Shows a frame. The textures stay the same ones on the GPU (their size does not change), so the material that
    /// binds them needs no change.
    pub(crate) fn show(&self, planes: Planes, images: &mut Assets<Image>) {
        let shown = [
            (&self.y, Some(planes.y)),
            (&self.cr, Some(planes.v)),
            (&self.cb, Some(planes.u)),
            (&self.alpha, planes.alpha),
        ];
        for (handle, bytes) in shown {
            if let Some(bytes) = bytes
                && let Some(mut image) = images.get_mut(handle)
            {
                image.data = Some(bytes);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn planes(&self) -> [&Handle<Image>; 4] {
        [&self.y, &self.cr, &self.cb, &self.alpha]
    }
}

#[cfg(test)]
mod tests {
    /// binkNoAlpha.psh's rows (shaders.erf): video black, white and the primary red in Y, cR, cB make the display's, and what
    /// is past them is clamped as the 8-bit back buffer clamps it.
    #[test]
    fn the_picture_shader_makes_the_bink_shaders_colours() {
        let shader = include_str!("shaders/dao_bink.wesl");
        let body = crate::render::shader_fn_body(shader, "bink_colour")
            .split_once('{')
            .unwrap()
            .1
            .replace("return ", "let result = ");
        for ([y, cr, cb], [r, g, b]) in [
            ([16, 128, 128], [0, 0, 0]),
            ([235, 128, 128], [255, 255, 255]),
            ([81, 240, 90], [255, 0, 0]),
            ([255, 128, 128], [255, 255, 255]),
            ([0, 128, 128], [0, 0, 0]),
        ] {
            crate::render::shader_validation::check_constants(&format!(
                "const y = {y}.0 / 255.0; const cr = {cr}.0 / 255.0; const cb = {cb}.0 / 255.0; {body} \
                 const_assert all(abs(result * 255.0 - vec3f({r}.0, {g}.0, {b}.0)) <= vec3f(2.0));"
            ));
        }
    }

    /// The shader links with Bevy's interface vertex output, and decodes the display's colour to linear light once.
    #[test]
    fn the_picture_shader_links_and_decodes_to_linear_light() {
        let shader = include_str!("shaders/dao_bink.wesl");
        let module = crate::render::shader_validation::link_shader("dao_bink.wesl", shader, &[]);
        assert_eq!(module.call_list("fragment"), ["bink_colour", "iec_srgb_to_linear"]);
    }
}
