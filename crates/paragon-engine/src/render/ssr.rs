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
use bevy::camera::visibility::ViewVisibility;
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
use bevy::transform::TransformSystems;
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
    /// Target opaque HDR snapshot size, or `None` when SSR is disabled, no HDR `PathCamera`
    /// exists, or the active world contains no water meshes.
    size: Option<UVec2>,
    /// True when at least one water mesh is visible in the current frame and needs a scene copy.
    capture: bool,
}

type WaterMeshFilter = Or<(With<MeshMaterial3d<DaoWater>>, With<MeshMaterial3d<DaoFlowingWater>>)>;

fn desired_ssr_size(ssr_enabled: bool, has_water: bool, camera_size: Option<UVec2>) -> Option<UVec2> {
    if !ssr_enabled || !has_water {
        return None;
    }
    camera_size.filter(|size| size.x > 0 && size.y > 0)
}

fn should_capture_ssr(config: WaterSsrConfig, target_active: bool) -> bool {
    target_active && config.capture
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
            .add_systems(
                PostUpdate,
                sync_water_ssr_config
                    .after(TransformSystems::Propagate)
                    .before(AssetEventSystems),
            );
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
    water_meshes: Query<(), WaterMeshFilter>,
    mut waters: Option<ResMut<Assets<DaoWater>>>,
    mut flowing_waters: Option<ResMut<Assets<DaoFlowingWater>>>,
) {
    sync_water_ssr_config_with(
        ssr_env_enabled(),
        &mut config,
        &cameras,
        !water_meshes.is_empty(),
        waters.as_deref_mut(),
        flowing_waters.as_deref_mut(),
    );
}

fn sync_water_ssr_config_with(
    ssr_enabled: bool,
    config: &mut WaterSsrConfig,
    cameras: &Query<(&Camera, Has<Hdr>), With<PathCamera>>,
    has_water: bool,
    waters: Option<&mut Assets<DaoWater>>,
    flowing_waters: Option<&mut Assets<DaoFlowingWater>>,
) {
    let camera_size = cameras
        .iter()
        .find_map(|(camera, is_hdr)| is_hdr.then(|| camera.physical_target_size()).flatten());
    let desired = desired_ssr_size(ssr_enabled, has_water, camera_size);
    if config.size != desired {
        config.size = desired;
        // Replacing `WATER_SSR_SCENE_IMAGE` in `RenderAssets<GpuImage>` requires existing water
        // material bind groups to rebuild before `ExtractSchedule` runs.
        if let Some(waters) = waters {
            waters.iter_mut().for_each(drop);
        }
        if let Some(flowing) = flowing_waters {
            flowing.iter_mut().for_each(drop);
        }
    }
}

fn extract_water_ssr_config(
    mut dst: ResMut<WaterSsrConfig>,
    src: Extract<Res<WaterSsrConfig>>,
    water_views: Extract<Query<&ViewVisibility, WaterMeshFilter>>,
) {
    let capture = src.size.is_some() && water_views.iter().any(|v| v.get());
    dst.set_if_neq(WaterSsrConfig {
        size: src.size,
        capture,
    });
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
    config: Res<WaterSsrConfig>,
    ssr_target: Res<WaterSsrTarget>,
    mut ctx: RenderContext,
) {
    if !should_capture_ssr(*config, ssr_target.active) {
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
    use bevy::camera::RenderTargetInfo;
    use bevy::ecs::system::RunSystemOnce;

    fn hdr_camera(physical_size: UVec2) -> (Camera, Hdr, PathCamera) {
        let mut camera = Camera::default();
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size,
            scale_factor: 1.0,
        });
        (camera, Hdr, PathCamera)
    }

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
    fn desired_ssr_size_gates_on_water_presence_and_valid_hdr_size() {
        let uhd = UVec2::new(3840, 2160);
        assert_eq!(desired_ssr_size(true, false, Some(uhd)), None);
        assert_eq!(desired_ssr_size(false, true, Some(uhd)), None);
        assert_eq!(desired_ssr_size(true, true, None), None);
        assert_eq!(desired_ssr_size(true, true, Some(UVec2::new(0, 2160))), None);
        assert_eq!(desired_ssr_size(true, true, Some(uhd)), Some(uhd));
    }

    #[test]
    fn dry_area_skips_ssr_allocation_and_copy_while_visible_water_enables_both() {
        let mut main_world = bevy::render::MainWorld::default();
        main_world.init_resource::<WaterSsrConfig>();
        main_world.init_resource::<Assets<DaoWater>>();
        main_world.init_resource::<Assets<DaoFlowingWater>>();
        let uhd = UVec2::new(3840, 2160);
        main_world.spawn(hdr_camera(uhd));

        let mut render_world = World::new();
        render_world.init_resource::<WaterSsrConfig>();

        let sync_and_extract = |main_world: &mut bevy::render::MainWorld, render_world: &mut World| {
            main_world
                .run_system_once(
                    |mut config: ResMut<WaterSsrConfig>,
                     cameras: Query<(&Camera, Has<Hdr>), With<PathCamera>>,
                     water_meshes: Query<(), WaterMeshFilter>,
                     mut waters: Option<ResMut<Assets<DaoWater>>>,
                     mut flowing: Option<ResMut<Assets<DaoFlowingWater>>>| {
                        sync_water_ssr_config_with(
                            true,
                            &mut config,
                            &cameras,
                            !water_meshes.is_empty(),
                            waters.as_deref_mut(),
                            flowing.as_deref_mut(),
                        );
                    },
                )
                .unwrap();
            render_world.insert_resource(std::mem::take(main_world));
            render_world.run_system_once(extract_water_ssr_config).unwrap();
            *main_world = render_world.remove_resource::<bevy::render::MainWorld>().unwrap();
            *render_world.resource::<WaterSsrConfig>()
        };

        // Dry area: no water meshes -> neither allocates full-res target nor copies.
        let dry = sync_and_extract(&mut main_world, &mut render_world);
        assert_eq!(
            dry,
            WaterSsrConfig {
                size: None,
                capture: false
            }
        );
        assert!(!should_capture_ssr(dry, false));

        // Wet area with hidden/culled water -> allocates target once, skips per-frame copy.
        let water_entity = main_world
            .spawn((MeshMaterial3d::<DaoWater>(Handle::default()), ViewVisibility::HIDDEN))
            .id();
        let hidden_water = sync_and_extract(&mut main_world, &mut render_world);
        assert_eq!(
            hidden_water,
            WaterSsrConfig {
                size: Some(uhd),
                capture: false,
            }
        );
        assert!(!should_capture_ssr(hidden_water, true));

        // Same water becomes visible -> copy runs immediately.
        *main_world.get_mut::<ViewVisibility>(water_entity).unwrap() = ViewVisibility::VISIBLE;
        let visible_water = sync_and_extract(&mut main_world, &mut render_world);
        assert_eq!(
            visible_water,
            WaterSsrConfig {
                size: Some(uhd),
                capture: true,
            }
        );
        assert!(should_capture_ssr(visible_water, true));

        // Flowing water alone also enables allocation and copy when visible.
        main_world.despawn(water_entity);
        let flowing_entity = main_world
            .spawn((
                MeshMaterial3d::<DaoFlowingWater>(Handle::default()),
                ViewVisibility::VISIBLE,
            ))
            .id();
        let visible_flowing = sync_and_extract(&mut main_world, &mut render_world);
        assert_eq!(
            visible_flowing,
            WaterSsrConfig {
                size: Some(uhd),
                capture: true,
            }
        );

        // Transition back to dry area -> drops full-res target size and disables copy.
        main_world.despawn(flowing_entity);
        let dry_again = sync_and_extract(&mut main_world, &mut render_world);
        assert_eq!(
            dry_again,
            WaterSsrConfig {
                size: None,
                capture: false
            }
        );
        assert!(!should_capture_ssr(dry_again, false));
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
