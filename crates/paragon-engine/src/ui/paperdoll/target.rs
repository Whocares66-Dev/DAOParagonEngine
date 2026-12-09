use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::texture::GpuImage;
use paragon_gui::player::wgpu;
use std::sync::{Arc, Mutex};

/// The target's size in pixels, the inventory's and the record's (0x00731280 and 0x0073C1D0 push 0x10E and 0x1CB).
pub(super) const SIZE: (u32, u32) = (270, 459);
/// The movies' picture the target is given as (0x007BC600's name).
pub(crate) const PICTURE: &str = "paperdoll";

/// The paperdoll's render target, which the page's movies are given as their picture `paperdoll` (gui.rs), shared by
/// the main world and the render world: the texture (Rgba8Unorm, gamma as the movies' pictures are), and the camera's
/// image copied into it while a page with a paperdoll is up.
#[derive(Resource, Clone, Default)]
pub(crate) struct FigureTarget(pub(super) Arc<Mutex<Target>>);

#[derive(Default)]
pub(super) struct Target {
    pub(super) texture: Option<wgpu::Texture>,
    pub(super) figure: Option<AssetId<Image>>,
}

impl FigureTarget {
    /// The texture, made on `device` the first time it is asked for (the one target serves both pages: one is up at a
    /// time).
    pub(crate) fn texture(&self, device: &wgpu::Device) -> wgpu::Texture {
        self.0
            .lock()
            .unwrap()
            .texture
            .get_or_insert_with(|| device.create_texture(&Self::descriptor()))
            .clone()
    }

    /// What the texture is made as: the paperdoll's size (+0x2D4, +0x2D8 passed to `GuiMovie::BindRenderTargetImage`
    /// 0x0051A5D0 at 0x007BC667), Rgba8Unorm, sampled by the movie and copied into.
    pub(super) fn descriptor() -> wgpu::TextureDescriptor<'static> {
        wgpu::TextureDescriptor {
            label: Some("paragon paperdoll"),
            size: wgpu::Extent3d {
                width: SIZE.0,
                height: SIZE.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        }
    }

    pub(super) fn set_figure(&self, figure: Option<AssetId<Image>>) {
        self.0.lock().unwrap().figure = figure;
    }
}

/// Copy the camera's sRGB bytes into the movie's unorm bitmap. The GPU copy preserves the bytes
/// between the sRGB and unorm variants of the same format.
pub(super) fn copy_figure(
    target: Res<FigureTarget>,
    images: Res<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let Some((texture, figure)) = ({
        let target = target.0.lock().unwrap();
        target
            .figure
            .and_then(|figure| target.texture.clone().map(|texture| (texture, figure)))
    }) else {
        return;
    };
    let Some(image) = images.get(figure) else {
        return;
    };
    let size = texture.size();
    if image.texture.size() != size {
        return;
    }
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_texture(image.texture.as_image_copy(), texture.as_image_copy(), size);
    queue.submit([encoder.finish()]);
}
