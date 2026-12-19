use crate::render::pre_render::PreRenderEncoder;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::texture::GpuImage;
use paragon_gui::player::wgpu;
use std::sync::{Arc, Mutex};

/// The target's size in pixels, the inventory's and the record's (0x00731280 and 0x0073C1D0 push 0x10E and 0x1CB).
pub(crate) const SIZE: (u32, u32) = (270, 459);
/// The movie's picture bound as the paperdoll render target: `GUIPaperdoll::BindToMovie` (0x007BC600) passes
/// the wide string `"paperdoll"` (0x00AECC9C, pushed at 0x007BC659) to `GuiMovie::BindRenderTargetImage` (0x0051A5D0).
pub(crate) const PICTURE: &str = "paperdoll";

/// The paperdoll's render target, which the page's movies are given as their picture `paperdoll` (gui.rs), shared by
/// the main world and the render world: the texture (Rgba8Unorm, gamma as the movies' pictures are), and the camera's
/// image copied into it while a page with a paperdoll is up.
#[derive(Resource, Clone, Default)]
pub(crate) struct FigureTarget(pub(super) Arc<Mutex<Target>>);

#[derive(Default)]
pub(super) struct Target {
    pub(super) texture: Option<wgpu::Texture>,
    pub(super) size: (u32, u32),
    pub(super) figure: Option<AssetId<Image>>,
}

impl FigureTarget {
    /// The texture at `size`, made on `device` the first time it is asked for or recreated whenever a newly opened
    /// paperdoll movie requests a different physical resolution (the one target serves both pages: one is up at a
    /// time).
    pub(crate) fn texture_for(&self, device: &wgpu::Device, size: (u32, u32)) -> wgpu::Texture {
        let size = (size.0.max(SIZE.0), size.1.max(SIZE.1));
        let mut guard = self.0.lock().unwrap();
        if guard.texture.is_none() || guard.size != size {
            guard.texture = Some(device.create_texture(&Self::descriptor_for(size)));
            guard.size = size;
        }
        guard.texture.clone().expect("created above")
    }

    /// Physical pixel size of the currently bound movie texture, if one has been created.
    pub(super) fn bound_size(&self) -> Option<(u32, u32)> {
        let guard = self.0.lock().unwrap();
        guard.texture.as_ref().map(|_| guard.size)
    }

    /// What the texture is made as at vanilla's base size (`SIZE`).
    #[cfg(test)]
    pub(super) fn descriptor() -> wgpu::TextureDescriptor<'static> {
        Self::descriptor_for(SIZE)
    }

    /// What the texture is made as: `size` pixels (scaled from vanilla's 270×459 to match the game's physical UI
    /// resolution), Rgba8Unorm, sampled by the movie and copied into.
    pub(super) fn descriptor_for(size: (u32, u32)) -> wgpu::TextureDescriptor<'static> {
        wgpu::TextureDescriptor {
            label: Some("paragon paperdoll"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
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
    mut pre_render: Option<ResMut<PreRenderEncoder>>,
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
    if let Some(shared) = pre_render.as_deref_mut() {
        shared
            .encoder(&device)
            .copy_texture_to_texture(image.texture.as_image_copy(), texture.as_image_copy(), size);
    } else {
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_texture(image.texture.as_image_copy(), texture.as_image_copy(), size);
        queue.submit([encoder.finish()]);
    }
}
