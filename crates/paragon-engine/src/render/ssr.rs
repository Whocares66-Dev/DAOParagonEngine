//! Real-time Screen-Space Water Reflections (SSR) infrastructure for [`DaoWater`] and
//! [`DaoFlowingWater`].
//!
//! Captures the MSAA-resolved linear HDR opaque scene snapshot right after `main_opaque_pass_3d`
//! and before `main_transparent_pass_3d` into a shared render-world texture ([`WATER_SSR_SCENE_IMAGE`])
//! bound directly by `DaoWater` and `DaoFlowingWater` (matching the `NEAR_COVER_IMAGE` pattern from
//! `render/shadow/compute.rs`). Inside `dao_ssr.wesl`, each water fragment marches its animated
//! wave-rippled reflection ray against `DepthPrepass` and smoothly fades misses/screen edges back
//! to DAO's room probe cubemap.
//!
//! Controlled by `PARAGON_SSR` (enabled by default; `0`/`off`/`false`/`vanilla` disables cleanly).

use crate::render::material::water::{DaoFlowingWater, DaoWater};
use crate::render::render_path::PathCamera;
use bevy::asset::{AssetEventSystems, embedded_asset, uuid_handle};
use bevy::camera::Hdr;
use bevy::core_pipeline::core_3d::{main_opaque_pass_3d, main_transparent_pass_3d};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    AddressMode, Extent3d, FilterMode, Sampler, SamplerDescriptor, Texture, TextureDescriptor, TextureDimension,
    TextureFormat, TextureUsages, TextureViewDescriptor,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::ViewTarget;
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::Shader;
use std::sync::OnceLock;

/// Reserved render-world image ID bound by [`DaoWater`] and [`DaoFlowingWater`] for SSR scene color.
pub(crate) static WATER_SSR_SCENE_IMAGE: Handle<Image> = uuid_handle!("9f4c1e2a-7b3d-4c8f-a1e2-5c6d8b90f312");

/// Parses `PARAGON_SSR` (default enabled; `0`/`off`/`false`/`vanilla` disables).
pub(crate) fn parse_ssr_env(value: Option<&str>) -> bool {
    !matches!(
        value.map(|v| v.trim().to_ascii_lowercase()).as_deref(),
        Some("0" | "off" | "false" | "vanilla")
    )
}

fn ssr_env_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| parse_ssr_env(std::env::var("PARAGON_SSR").ok().as_deref()))
}

/// Keeps `shaders/dao_ssr.wesl` loaded so `dao_water.wesl` and `dao_flowing_water.wesl` imports resolve.
#[derive(Resource)]
struct SsrShaderLibrary {
    _shader: Handle<Shader>,
}

/// Main/render-world synchronized SSR target configuration.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
struct WaterSsrConfig {
    /// Target opaque HDR snapshot size, or `None` when SSR is disabled or no HDR `PathCamera` exists.
    size: Option<UVec2>,
}

/// Registers the shared `dao_ssr.wesl` library, opaque scene snapshot allocation, and `Core3d`
/// pre-transparent copy pass for water SSR.
pub struct WaterSsrPlugin;

impl Plugin for WaterSsrPlugin {
    fn build(&self, app: &mut App) {
        if app
            .world()
            .contains_resource::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
        {
            embedded_asset!(app, "shaders/dao_ssr.wesl");
        }
        app.init_resource::<WaterSsrConfig>()
            .add_systems(Startup, load_ssr_library)
            .add_systems(PostUpdate, sync_water_ssr_config.before(AssetEventSystems));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<WaterSsrConfig>()
            .init_resource::<WaterSsrTarget>()
            .add_systems(RenderStartup, reset_ssr_target)
            .add_systems(ExtractSchedule, extract_water_ssr_config)
            .add_systems(
                Render,
                allocate_water_ssr_scene
                    .after(RenderSystems::ExtractCommands)
                    .before(RenderSystems::PrepareAssets),
            )
            .add_systems(
                Core3d,
                capture_water_ssr_scene
                    .after(main_opaque_pass_3d)
                    .before(main_transparent_pass_3d)
                    .in_set(Core3dSystems::MainPass),
            );
    }
}

fn load_ssr_library(mut commands: Commands, assets: Option<Res<AssetServer>>) {
    let Some(assets) = assets else {
        return;
    };
    commands.insert_resource(SsrShaderLibrary {
        _shader: assets.load("embedded://paragon_engine/render/shaders/dao_ssr.wesl"),
    });
}

fn sync_water_ssr_config(
    mut config: ResMut<WaterSsrConfig>,
    cameras: Query<(&Camera, Has<Hdr>), With<PathCamera>>,
    mut waters: Option<ResMut<Assets<DaoWater>>>,
    mut flowing_waters: Option<ResMut<Assets<DaoFlowingWater>>>,
) {
    let desired = if ssr_env_enabled() {
        cameras
            .iter()
            .find_map(|(camera, is_hdr)| is_hdr.then(|| camera.physical_target_size()).flatten())
            .filter(|size| size.x > 0 && size.y > 0)
    } else {
        None
    };
    if config.size != desired {
        config.size = desired;
        // Replacing `WATER_SSR_SCENE_IMAGE` in `RenderAssets<GpuImage>` requires existing water
        // material bind groups to rebuild before `ExtractSchedule` runs.
        if let Some(waters) = waters.as_mut() {
            waters.iter_mut().for_each(drop);
        }
        if let Some(flowing) = flowing_waters.as_mut() {
            flowing.iter_mut().for_each(drop);
        }
    }
}

fn extract_water_ssr_config(mut dst: ResMut<WaterSsrConfig>, src: Extract<Res<WaterSsrConfig>>) {
    dst.set_if_neq(**src);
}

#[derive(Resource, Default)]
struct WaterSsrTarget {
    /// Currently allocated texture size (`None` before first allocation).
    allocated: Option<Extent3d>,
    /// True when `allocated` holds a real full-resolution target (not the 1x1 fallback).
    active: bool,
    format: Option<TextureFormat>,
    texture: Option<Texture>,
    sampler: Option<Sampler>,
}

fn reset_ssr_target(mut target: ResMut<WaterSsrTarget>) {
    *target = WaterSsrTarget::default();
}

fn allocate_water_ssr_scene(
    config: Res<WaterSsrConfig>,
    mut target: ResMut<WaterSsrTarget>,
    device: Res<RenderDevice>,
    mut images: ResMut<RenderAssets<GpuImage>>,
) {
    let max_dim = device.limits().max_texture_dimension_2d.max(1);
    let (size, active) = match config.size {
        Some(dim) => (
            Extent3d {
                width: dim.x.min(max_dim).max(1),
                height: dim.y.min(max_dim).max(1),
                depth_or_array_layers: 1,
            },
            true,
        ),
        None => (
            Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            false,
        ),
    };
    let format = TextureFormat::Rgba16Float;
    if target.allocated == Some(size) && target.active == active && target.format == Some(format) {
        return;
    }

    let descriptor = TextureDescriptor {
        label: Some("dao_water_ssr_scene"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    };
    let texture = device.create_texture(&descriptor);
    let texture_view = texture.create_view(&TextureViewDescriptor::default());
    let sampler = target
        .sampler
        .get_or_insert_with(|| {
            device.create_sampler(&SamplerDescriptor {
                label: Some("dao_water_ssr_linear_clamp"),
                address_mode_u: AddressMode::ClampToEdge,
                address_mode_v: AddressMode::ClampToEdge,
                address_mode_w: AddressMode::ClampToEdge,
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                ..default()
            })
        })
        .clone();
    target.texture = Some(texture.clone());
    target.allocated = Some(size);
    target.active = active;
    target.format = Some(format);
    images.insert(
        WATER_SSR_SCENE_IMAGE.id(),
        GpuImage {
            texture,
            texture_view,
            sampler,
            texture_descriptor: descriptor,
            texture_view_descriptor: None,
            had_data: false,
        },
    );
}

fn capture_water_ssr_scene(
    view: ViewQuery<&ViewTarget, With<PathCamera>>,
    ssr_target: Res<WaterSsrTarget>,
    mut ctx: RenderContext,
) {
    if !ssr_target.active {
        return;
    }
    let (Some(dst), Some(size), Some(format)) = (&ssr_target.texture, ssr_target.allocated, ssr_target.format) else {
        return;
    };
    let target = view.into_inner();
    let src = target.main_texture();
    if src.size() != size || target.main_texture_format() != format || !src.usage().contains(TextureUsages::COPY_SRC) {
        return;
    }
    ctx.command_encoder()
        .copy_texture_to_texture(src.as_image_copy(), dst.as_image_copy(), size);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game_axes(b: Vec3) -> Vec3 {
        Vec3::new(b.x, -b.z, b.y)
    }

    fn bevy_axes(g: Vec3) -> Vec3 {
        Vec3::new(g.x, g.z, -g.y)
    }

    fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
        let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// Reference implementation of `dao_ssr.wesl::ssr_edge_fade`.
    fn ssr_edge_fade(uv: Vec2) -> f32 {
        let edge_x = uv.x.min(1.0 - uv.x);
        let edge_y = uv.y.min(1.0 - uv.y);
        smoothstep(0.0, 0.08, edge_x) * smoothstep(0.0, 0.12, edge_y)
    }

    #[test]
    fn parse_ssr_env_defaults_on_and_handles_off_flags() {
        assert!(parse_ssr_env(None));
        assert!(parse_ssr_env(Some("1")));
        assert!(parse_ssr_env(Some("on")));
        assert!(parse_ssr_env(Some("true")));
        assert!(!parse_ssr_env(Some("0")));
        assert!(!parse_ssr_env(Some("off")));
        assert!(!parse_ssr_env(Some("false")));
        assert!(!parse_ssr_env(Some("vanilla")));
    }

    #[test]
    fn bevy_axes_is_exact_inverse_of_game_axes() {
        for v in [
            Vec3::X,
            Vec3::Y,
            Vec3::Z,
            Vec3::new(0.4, -0.7, 0.58),
            Vec3::new(-1.2, 3.4, -5.6),
        ] {
            assert_eq!(bevy_axes(game_axes(v)), v);
            assert_eq!(game_axes(bevy_axes(v)), v);
        }
        // DAO's Z-up maps to Bevy's Y-up.
        assert_eq!(bevy_axes(Vec3::Z), Vec3::Y);
    }

    #[test]
    fn ssr_edge_fade_is_one_in_center_and_zero_on_all_four_borders() {
        assert_eq!(ssr_edge_fade(Vec2::new(0.5, 0.5)), 1.0);
        assert_eq!(ssr_edge_fade(Vec2::new(0.2, 0.3)), 1.0);
        assert_eq!(ssr_edge_fade(Vec2::new(0.0, 0.5)), 0.0);
        assert_eq!(ssr_edge_fade(Vec2::new(1.0, 0.5)), 0.0);
        assert_eq!(ssr_edge_fade(Vec2::new(0.5, 0.0)), 0.0);
        assert_eq!(ssr_edge_fade(Vec2::new(0.5, 1.0)), 0.0);
        let mid_top = ssr_edge_fade(Vec2::new(0.5, 0.06));
        assert!((mid_top - 0.5).abs() < 1e-6);
    }
}
