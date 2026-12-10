//! Minimal 1×1 placeholder image for [`NEAR_COVER_IMAGE`], retained only so unowned
//! `DaoStatic` and `DaoTerrain` bind groups keep compiling until their unused near-cover bindings
//! are removed during integration. No compute pipelines or blur passes are created or dispatched.

use bevy::asset::uuid_handle;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::*;
use bevy::render::renderer::RenderDevice;
use bevy::render::texture::GpuImage;
use bevy::render::{Render, RenderApp, RenderSystems};

/// Reserved render-world image ID kept for `DaoStatic` / `DaoTerrain` bind group compatibility.
pub(crate) static NEAR_COVER_IMAGE: Handle<Image> = uuid_handle!("0418786d-da6c-4d3b-a76e-0a5eb3ef017c");

pub(super) struct ShadowBlurPlugin;

impl Plugin for ShadowBlurPlugin {
    fn build(&self, app: &mut App) {
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app.add_systems(
            Render,
            allocate_placeholder
                .after(RenderSystems::ExtractCommands)
                .before(RenderSystems::PrepareAssets),
        );
    }
}

fn allocate_placeholder(device: Res<RenderDevice>, mut images: ResMut<RenderAssets<GpuImage>>, mut ready: Local<bool>) {
    if *ready && images.get(NEAR_COVER_IMAGE.id()).is_some() {
        return;
    }
    let texture_descriptor = TextureDescriptor {
        label: Some("dao_shadow_placeholder"),
        size: Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    };
    let texture = device.create_texture(&texture_descriptor);
    let texture_view = texture.create_view(&TextureViewDescriptor::default());
    let sampler = device.create_sampler(&SamplerDescriptor {
        label: Some("dao_shadow_placeholder_sampler"),
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..default()
    });
    images.insert(
        NEAR_COVER_IMAGE.id(),
        GpuImage {
            texture,
            texture_view,
            sampler,
            texture_descriptor,
            texture_view_descriptor: None,
            had_data: false,
        },
    );
    *ready = true;
}
