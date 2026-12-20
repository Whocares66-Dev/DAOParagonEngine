//! AMD FidelityFX Super Resolution 3.1.4 (FSR 3.1) temporal upscaling and Native AA for Vulkan.
//!
//! Runs in `Core3dSystems::EarlyPostProcess` (after XeGTAO and Sun Shafts, before HDR Bloom,
//! DAO frame effects, tonemapping, and Flash UI) using `wgpu-hal` Vulkan interop into the
//! MIT-licensed FidelityFX SDK statically linked by `paragon-native`.
//!
//! - Uses Bevy's `DepthPrepass`, `MotionVectorPrepass`, `TemporalJitter`, `MipBias`, and
//!   `MainPassResolutionOverride` (same render-graph pattern as Bevy 0.20's `bevy_anti_alias::dlss`).
//! - On non-Vulkan platforms (e.g. macOS Metal) or builds without Vulkan SDK, `Fsr3Supported`
//!   reports `false` and the plugin cleanly no-ops.

use bevy::camera::{Camera, Hdr, MainPassResolutionOverride, Projection};
#[cfg(any(target_os = "windows", target_os = "linux"))]
use bevy::camera::{Camera3d, CameraMainTextureUsages};
#[cfg(any(target_os = "windows", target_os = "linux"))]
use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::core_pipeline::prepass::{DepthPrepass, MotionVectorPrepass};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
#[cfg(any(target_os = "windows", target_os = "linux"))]
use bevy::diagnostic::FrameCount;
use bevy::prelude::*;
use bevy::render::camera::{MipBias, TemporalJitter};
#[cfg(any(target_os = "windows", target_os = "linux"))]
use bevy::render::render_resource::TextureUsages;
use bevy::render::renderer::RenderDevice;
#[cfg(any(target_os = "windows", target_os = "linux"))]
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::sync_world::RenderEntity;
use bevy::render::view::prepare_view_targets;
#[cfg(any(target_os = "windows", target_os = "linux"))]
use bevy::render::view::{ExtractedView, ViewTarget};
use bevy::render::{ExtractSchedule, MainWorld, Render, RenderApp, RenderStartup, RenderSystems};
use paragon_native::{Fsr3QualityMode, fsr3_is_compiled};
#[cfg(any(target_os = "windows", target_os = "linux"))]
use paragon_native::{fsr3_jitter_offset, fsr3_jitter_phase_count, fsr3_mip_bias, fsr3_render_resolution};
use std::collections::HashMap;
#[cfg(any(target_os = "windows", target_os = "linux"))]
use std::sync::Mutex;

/// User-facing FSR 3.1 mode exposed in Paragon Graphics options and `PARAGON_FSR`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
pub enum Fsr3Mode {
    /// Disabled (uses vanilla MSAA + SMAA).
    #[default]
    Off,
    /// 1.0x per axis (100% native resolution temporal anti-aliasing).
    NativeAa,
    /// 1.5x per axis (~67% internal render resolution).
    Quality,
    /// 1.7x per axis (~59% internal render resolution).
    Balanced,
    /// 2.0x per axis (50% internal render resolution).
    Performance,
    /// 3.0x per axis (~33% internal render resolution; available via `PARAGON_FSR=ultra`).
    UltraPerformance,
}

impl Fsr3Mode {
    pub fn from_choice(index: usize) -> Self {
        match index {
            1 => Self::NativeAa,
            2 => Self::Quality,
            3 => Self::Balanced,
            4 => Self::Performance,
            5 => Self::UltraPerformance,
            _ => Self::Off,
        }
    }

    pub fn to_choice(self) -> usize {
        match self {
            Self::Off => 0,
            Self::NativeAa => 1,
            Self::Quality => 2,
            Self::Balanced => 3,
            Self::Performance => 4,
            Self::UltraPerformance => 5,
        }
    }

    pub fn parse_env(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" | "none" => Some(Self::Off),
            "1" | "on" | "true" | "native" | "native_aa" | "nativeaa" | "aa" => Some(Self::NativeAa),
            "quality" | "q" => Some(Self::Quality),
            "balanced" | "bal" | "b" => Some(Self::Balanced),
            "performance" | "perf" | "p" => Some(Self::Performance),
            "ultra" | "ultra_performance" | "ultraperformance" | "up" => Some(Self::UltraPerformance),
            _ => None,
        }
    }

    pub fn is_active(self) -> bool {
        self != Self::Off
    }

    pub fn native_quality(self) -> Option<Fsr3QualityMode> {
        match self {
            Self::Off => None,
            Self::NativeAa => Some(Fsr3QualityMode::NativeAa),
            Self::Quality => Some(Fsr3QualityMode::Quality),
            Self::Balanced => Some(Fsr3QualityMode::Balanced),
            Self::Performance => Some(Fsr3QualityMode::Performance),
            Self::UltraPerformance => Some(Fsr3QualityMode::UltraPerformance),
        }
    }
}

/// Whether FSR 3.1 is compiled and supported on the active graphics backend (Vulkan).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fsr3Supported(pub bool);

impl Fsr3Supported {
    pub fn is_supported(self) -> bool {
        self.0
    }
}

/// Per-camera FSR 3.1 configuration component.
///
/// Inserting this on a perspective `Hdr` camera enables `DepthPrepass`, `MotionVectorPrepass`,
/// `TemporalJitter`, and `MipBias`, and dispatches FidelityFX FSR 3.1.4 in `EarlyPostProcess`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[require(DepthPrepass, MotionVectorPrepass, TemporalJitter, MipBias, Hdr)]
pub struct Fsr3Upscaler {
    pub mode: Fsr3QualityMode,
    /// Optional built-in RCAS sharpening strength (`0.0..=1.0`), or `None` to disable RCAS.
    pub sharpness: Option<f32>,
    /// Set `true` for one frame to discard temporal history (cleared automatically after extraction).
    pub reset: bool,
}

#[derive(Component, Clone, Copy, Debug)]
#[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
pub(crate) struct ExtractedFsr3 {
    mode: Fsr3QualityMode,
    sharpness: Option<f32>,
    reset: bool,
    frame_time_delta_ms: f32,
    camera_near: f32,
    camera_far: f32,
    camera_fov_y_radians: f32,
    depth_infinite: bool,
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
#[derive(Component)]
pub(crate) struct Fsr3RenderContext {
    context: Mutex<paragon_native::Fsr3Context>,
    display_size: UVec2,
    render_size: UVec2,
    mode: Fsr3QualityMode,
    depth_infinite: bool,
}

#[derive(Resource, Clone, Copy, Debug, Default)]
struct RenderFsr3Supported(bool);

pub struct Fsr3Plugin;

impl Plugin for Fsr3Plugin {
    fn build(&self, app: &mut App) {
        let compiled = fsr3_is_compiled();
        app.register_type::<Fsr3Mode>().insert_resource(Fsr3Supported(compiled));

        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<RenderFsr3Supported>()
            .add_systems(RenderStartup, detect_vulkan_fsr3_support)
            .add_systems(ExtractSchedule, extract_fsr3)
            .add_systems(
                Render,
                prepare_fsr3
                    .in_set(RenderSystems::PrepareViews)
                    .before(prepare_view_targets),
            )
            .add_systems(Core3d, fsr3_upscale.in_set(Core3dSystems::EarlyPostProcess));
    }
}

fn detect_vulkan_fsr3_support(device: Res<RenderDevice>, mut supported: ResMut<RenderFsr3Supported>) {
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        let is_vulkan = unsafe { device.wgpu_device().as_hal::<wgpu_hal::api::Vulkan>() }.is_some();
        let ok = fsr3_is_compiled() && is_vulkan;
        supported.0 = ok;
        if ok {
            info!("fsr3: FidelityFX FSR 3.1.4 Vulkan upscaler ready");
        } else if fsr3_is_compiled() {
            info!("fsr3: compiled, but active wgpu backend is not Vulkan; disabled");
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = &device;
        supported.0 = false;
    }
}

/// Camera pose threshold for automatic temporal-history reset on teleports or dialogue cuts.
const CUT_TRANSLATION_SQ_M: f32 = 16.0;
/// Minimum dot product between consecutive camera forward vectors before treating as a cut (~60 deg).
const CUT_FORWARD_DOT_MIN: f32 = 0.5;

fn camera_cut_detected(prev: Option<(Vec3, Vec3)>, cur_pos: Vec3, cur_fwd: Vec3) -> bool {
    let Some((prev_pos, prev_fwd)) = prev else {
        return true;
    };
    (cur_pos - prev_pos).length_squared() > CUT_TRANSLATION_SQ_M || cur_fwd.dot(prev_fwd) < CUT_FORWARD_DOT_MIN
}

fn projection_params(projection: &Projection) -> Option<(f32, f32, f32, bool)> {
    let Projection::Perspective(persp) = projection else {
        return None;
    };
    let near = persp.near.max(0.01);
    let fov_y = persp.fov.clamp(0.05, std::f32::consts::PI - 0.05);
    // Bevy 0.20's perspective projection uses reverse-Z infinite far plane (`far` ignored when
    // `PerspectiveProjection` builds `Mat4::perspective_infinite_reverse_rh`).
    // FidelityFX requires `cameraNear = FLT_MAX` and `cameraFar = near_plane` for inverted infinite depth.
    Some((f32::MAX, near, fov_y, true))
}

#[allow(clippy::type_complexity)]
fn extract_fsr3(
    mut commands: Commands,
    mut main_world: ResMut<MainWorld>,
    supported: Res<RenderFsr3Supported>,
    cleanup_query: Query<Has<ExtractedFsr3>>,
    mut last_poses: Local<HashMap<Entity, (Vec3, Vec3)>>,
) {
    if !supported.0 {
        return;
    }
    let dt_ms = main_world
        .get_resource::<Time>()
        .map_or(16.667, |t| (t.delta_secs() * 1000.0).clamp(0.1, 250.0));

    let mut cameras = main_world.query_filtered::<(
        RenderEntity,
        &Camera,
        &Projection,
        &GlobalTransform,
        Option<&mut Fsr3Upscaler>,
    ), With<Hdr>>();

    for (render_entity, camera, projection, transform, mut fsr3) in cameras.iter_mut(&mut main_world) {
        let Ok(mut entity_commands) = commands.get_entity(render_entity) else {
            continue;
        };
        // Ultrawide dialogue/cutscene pillarbox places the camera viewport at a non-zero X origin;
        // skip FSR 3.1 for non-zero origins so the sub-rect stays aligned.
        let zero_origin = camera
            .viewport
            .as_ref()
            .is_none_or(|vp| vp.physical_position == UVec2::ZERO);

        if let (Some(fsr3), true, true, Some((camera_near, camera_far, camera_fov_y_radians, depth_infinite))) = (
            fsr3.as_deref_mut(),
            camera.is_active,
            zero_origin,
            projection_params(projection),
        ) {
            let cur_pos = transform.translation();
            let cur_fwd = transform.forward().as_vec3();
            let cut = camera_cut_detected(last_poses.insert(render_entity, (cur_pos, cur_fwd)), cur_pos, cur_fwd);
            entity_commands.insert(ExtractedFsr3 {
                mode: fsr3.mode,
                sharpness: fsr3.sharpness,
                reset: fsr3.reset || cut,
                frame_time_delta_ms: dt_ms,
                camera_near,
                camera_far,
                camera_fov_y_radians,
                depth_infinite,
            });
            fsr3.reset = false;
        } else {
            last_poses.remove(&render_entity);
            if cleanup_query.get(render_entity) == Ok(true) {
                #[cfg(any(target_os = "windows", target_os = "linux"))]
                entity_commands.remove::<(ExtractedFsr3, Fsr3RenderContext, MainPassResolutionOverride)>();
                #[cfg(not(any(target_os = "windows", target_os = "linux")))]
                entity_commands.remove::<(ExtractedFsr3, MainPassResolutionOverride)>();
            }
        }
    }
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
#[allow(clippy::type_complexity)]
fn prepare_fsr3(
    mut query: Query<
        (
            Entity,
            &ExtractedView,
            &ExtractedFsr3,
            &mut Camera3d,
            &mut CameraMainTextureUsages,
            &mut TemporalJitter,
            &mut MipBias,
            Option<&mut Fsr3RenderContext>,
        ),
        (
            With<Camera3d>,
            With<TemporalJitter>,
            With<DepthPrepass>,
            With<MotionVectorPrepass>,
        ),
    >,
    supported: Res<RenderFsr3Supported>,
    render_device: Res<RenderDevice>,
    frame_count: Res<FrameCount>,
    mut commands: Commands,
) {
    if !supported.0 {
        return;
    }

    for (entity, view, fsr3, mut camera_3d, mut main_usages, mut temporal_jitter, mut mip_bias, existing_ctx) in
        &mut query
    {
        let display_size = view.viewport.zw();
        if display_size.x == 0 || display_size.y == 0 {
            continue;
        }
        let (rw, rh) = fsr3_render_resolution(display_size.x, display_size.y, fsr3.mode);
        let render_size = UVec2::new(rw.min(display_size.x), rh.min(display_size.y));

        main_usages.0 |= TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING;
        let mut depth_usages = TextureUsages::from(camera_3d.depth_texture_usages);
        depth_usages |= TextureUsages::TEXTURE_BINDING;
        camera_3d.depth_texture_usages = depth_usages.into();

        let phase_count = fsr3_jitter_phase_count(render_size.x, display_size.x);
        let (jx, jy) = fsr3_jitter_offset(frame_count.0 as i32, phase_count);
        temporal_jitter.offset = Vec2::new(jx, jy);
        mip_bias.0 = fsr3_mip_bias(render_size.x, display_size.x);

        let needs_rebuild = match existing_ctx.as_deref() {
            Some(ctx) => {
                ctx.display_size != display_size
                    || ctx.render_size != render_size
                    || ctx.mode != fsr3.mode
                    || ctx.depth_infinite != fsr3.depth_infinite
            }
            None => true,
        };

        if needs_rebuild {
            match create_vk_fsr3_context(&render_device, render_size, display_size, fsr3.depth_infinite) {
                Ok(native_ctx) => {
                    info!(
                        "fsr3: created {:?} context ({}x{} -> {}x{}, mip_bias={:.2})",
                        fsr3.mode, render_size.x, render_size.y, display_size.x, display_size.y, mip_bias.0
                    );
                    commands.entity(entity).insert((
                        Fsr3RenderContext {
                            context: Mutex::new(native_ctx),
                            display_size,
                            render_size,
                            mode: fsr3.mode,
                            depth_infinite: fsr3.depth_infinite,
                        },
                        MainPassResolutionOverride(render_size),
                    ));
                }
                Err(err) => {
                    error!("fsr3: failed to create context: {err}");
                    commands
                        .entity(entity)
                        .remove::<(Fsr3RenderContext, MainPassResolutionOverride)>();
                }
            }
        } else {
            commands.entity(entity).insert(MainPassResolutionOverride(render_size));
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn prepare_fsr3() {}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn create_vk_fsr3_context(
    render_device: &RenderDevice,
    render_size: UVec2,
    display_size: UVec2,
    depth_infinite: bool,
) -> paragon_native::Result<paragon_native::Fsr3Context> {
    use ash::vk::Handle as _;
    use std::ffi::c_void;

    let hal_dev = unsafe { render_device.wgpu_device().as_hal::<wgpu_hal::api::Vulkan>() }
        .ok_or_else(|| paragon_native::Error("active wgpu backend is not Vulkan".to_owned()))?;

    let vk_device = hal_dev.raw_device().handle().as_raw();
    let vk_physical_device = hal_dev.raw_physical_device().as_raw();
    let vk_get_device_proc_addr =
        hal_dev.shared_instance().raw_instance().fp_v1_0().get_device_proc_addr as *mut c_void;

    let desc = paragon_native::Fsr3CreateDesc {
        vk_device,
        vk_physical_device,
        vk_get_device_proc_addr,
        max_render_width: render_size.x,
        max_render_height: render_size.y,
        max_upscale_width: display_size.x,
        max_upscale_height: display_size.y,
        enable_hdr: 1,
        depth_inverted: 1,
        depth_infinite: i32::from(depth_infinite),
        auto_exposure: 1,
    };
    unsafe { paragon_native::Fsr3Context::create(&desc) }
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn wgpu_format_to_vk(format: wgpu::TextureFormat) -> Option<u32> {
    use ash::vk::Format;
    let vk = match format {
        wgpu::TextureFormat::Rgba16Float => Format::R16G16B16A16_SFLOAT,
        wgpu::TextureFormat::Rgba32Float => Format::R32G32B32A32_SFLOAT,
        wgpu::TextureFormat::Rg16Float => Format::R16G16_SFLOAT,
        wgpu::TextureFormat::Rg32Float => Format::R32G32_SFLOAT,
        wgpu::TextureFormat::R32Float => Format::R32_SFLOAT,
        wgpu::TextureFormat::Depth32Float => Format::D32_SFLOAT,
        wgpu::TextureFormat::Depth24Plus | wgpu::TextureFormat::Depth24PlusStencil8 => Format::D24_UNORM_S8_UINT,
        wgpu::TextureFormat::Depth32FloatStencil8 => Format::D32_SFLOAT_S8_UINT,
        wgpu::TextureFormat::Rgba8Unorm => Format::R8G8B8A8_UNORM,
        wgpu::TextureFormat::Rgba8UnormSrgb => Format::R8G8B8A8_SRGB,
        wgpu::TextureFormat::Bgra8Unorm => Format::B8G8R8A8_UNORM,
        wgpu::TextureFormat::Bgra8UnormSrgb => Format::B8G8R8A8_SRGB,
        wgpu::TextureFormat::Rgb10a2Unorm => Format::A2B10G10R10_UNORM_PACK32,
        wgpu::TextureFormat::Rg11b10Ufloat => Format::B10G11R11_UFLOAT_PACK32,
        _ => return None,
    };
    Some(vk.as_raw() as u32)
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn wrap_vk_image(texture: &wgpu::Texture, is_depth: bool, is_uav: bool) -> Option<paragon_native::Fsr3ImageDesc> {
    use ash::vk::Handle as _;
    let vk_format = wgpu_format_to_vk(texture.format())?;
    let hal_tex = unsafe { texture.as_hal::<wgpu_hal::api::Vulkan>() }?;
    let vk_image = unsafe { hal_tex.raw_handle() }.as_raw();
    let size = texture.size();
    Some(paragon_native::Fsr3ImageDesc {
        vk_image,
        vk_format,
        width: size.width,
        height: size.height,
        mip_levels: texture.mip_level_count(),
        is_depth: i32::from(is_depth),
        is_uav: i32::from(is_uav),
    })
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
pub(crate) fn fsr3_upscale(
    view: ViewQuery<(
        &ExtractedFsr3,
        &Fsr3RenderContext,
        &MainPassResolutionOverride,
        &TemporalJitter,
        &ViewTarget,
        &ViewPrepassTextures,
    )>,
    render_device: Res<RenderDevice>,
    mut ctx: RenderContext,
) {
    use ash::vk::Handle as _;

    let (fsr3, fsr3_ctx, resolution_override, temporal_jitter, view_target, prepass_textures) = view.into_inner();
    let (Some(prepass_depth), Some(prepass_mv)) = (&prepass_textures.depth, &prepass_textures.motion_vectors) else {
        return;
    };

    let post_write = view_target.post_process_write();
    let color_tex: &wgpu::Texture = post_write.source_texture;
    let output_tex: &wgpu::Texture = post_write.destination_texture;
    let depth_tex: &wgpu::Texture = &prepass_depth.texture.texture;
    let mv_tex: &wgpu::Texture = &prepass_mv.texture.texture;

    let (Some(color_desc), Some(depth_desc), Some(mv_desc), Some(output_desc)) = (
        wrap_vk_image(color_tex, false, false),
        wrap_vk_image(depth_tex, true, false),
        wrap_vk_image(mv_tex, false, false),
        wrap_vk_image(output_tex, false, true),
    ) else {
        warn_once!("fsr3: unsupported texture format or non-Vulkan handle; skipping dispatch");
        return;
    };

    // Transition all four textures into their exact expected Vulkan layouts on Bevy's active encoder.
    // `ctx.add_command_buffer` flushes this encoder first so the barriers execute before FSR runs.
    ctx.command_encoder().transition_resources(
        std::iter::empty(),
        [
            wgpu::TextureTransition {
                texture: color_tex,
                selector: None,
                state: wgpu::TextureUses::RESOURCE,
            },
            wgpu::TextureTransition {
                texture: depth_tex,
                selector: None,
                state: wgpu::TextureUses::RESOURCE,
            },
            wgpu::TextureTransition {
                texture: mv_tex,
                selector: None,
                state: wgpu::TextureUses::RESOURCE,
            },
            wgpu::TextureTransition {
                texture: output_tex,
                selector: None,
                state: wgpu::TextureUses::STORAGE_READ_WRITE,
            },
        ]
        .into_iter(),
    );

    let render_size = resolution_override.0;
    let upscale_size = fsr3_ctx.display_size;
    let (enable_sharpening, sharpness) = match fsr3.sharpness {
        Some(s) if s > 0.0 => (1, s.clamp(0.0, 1.0)),
        _ => (0, 0.0),
    };

    let mut fsr_encoder = render_device
        .wgpu_device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("paragon_fsr3_upscale"),
        });

    let dispatch_result = unsafe {
        fsr_encoder.as_hal_mut::<wgpu_hal::api::Vulkan, _, _>(|hal_enc| {
            let Some(hal_enc) = hal_enc else {
                return Err(paragon_native::Error(
                    "could not open Vulkan HAL command encoder".to_owned(),
                ));
            };
            let vk_cmd = hal_enc.raw_handle().as_raw();
            let dispatch_desc = paragon_native::Fsr3DispatchDesc {
                vk_command_buffer: vk_cmd,
                color: color_desc,
                depth: depth_desc,
                motion_vectors: mv_desc,
                output: output_desc,
                render_width: render_size.x,
                render_height: render_size.y,
                upscale_width: upscale_size.x,
                upscale_height: upscale_size.y,
                // Matches Bevy's `TemporalJitter::jitter_projection` sign convention (see `dlss/node.rs`).
                jitter_x: -temporal_jitter.offset.x,
                jitter_y: -temporal_jitter.offset.y,
                // Bevy prepass writes `(current_uv - previous_uv)`; FSR expects `(previous_uv - current_uv)`
                // scaled by `motionVectorScale / renderSize`.
                motion_vector_scale_x: -(render_size.x as f32),
                motion_vector_scale_y: -(render_size.y as f32),
                frame_time_delta_ms: fsr3.frame_time_delta_ms,
                camera_near: fsr3.camera_near,
                camera_far: fsr3.camera_far,
                camera_fov_y_radians: fsr3.camera_fov_y_radians,
                pre_exposure: 1.0,
                enable_sharpening,
                sharpness,
                reset: i32::from(fsr3.reset),
            };
            let mut guard = fsr3_ctx.context.lock().expect("fsr3 context lock");
            guard.dispatch(&dispatch_desc)
        })
    };

    match dispatch_result {
        Ok(()) => {
            ctx.add_command_buffer(fsr_encoder.finish());
        }
        Err(err) => {
            error_once!("fsr3: dispatch failed: {err}");
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub(crate) fn fsr3_upscale() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fsr3_mode_roundtrips_choices_and_env_values() {
        for (idx, mode) in [
            (0, Fsr3Mode::Off),
            (1, Fsr3Mode::NativeAa),
            (2, Fsr3Mode::Quality),
            (3, Fsr3Mode::Balanced),
            (4, Fsr3Mode::Performance),
            (5, Fsr3Mode::UltraPerformance),
        ] {
            assert_eq!(mode.to_choice(), idx);
            assert_eq!(Fsr3Mode::from_choice(idx), mode);
        }
        assert_eq!(Fsr3Mode::parse_env("off"), Some(Fsr3Mode::Off));
        assert_eq!(Fsr3Mode::parse_env("native"), Some(Fsr3Mode::NativeAa));
        assert_eq!(Fsr3Mode::parse_env("native_aa"), Some(Fsr3Mode::NativeAa));
        assert_eq!(Fsr3Mode::parse_env("quality"), Some(Fsr3Mode::Quality));
        assert_eq!(Fsr3Mode::parse_env("balanced"), Some(Fsr3Mode::Balanced));
        assert_eq!(Fsr3Mode::parse_env("performance"), Some(Fsr3Mode::Performance));
        assert_eq!(Fsr3Mode::parse_env("ultra"), Some(Fsr3Mode::UltraPerformance));
        assert_eq!(Fsr3Mode::parse_env("invalid"), None);
    }

    #[test]
    fn camera_cut_detector_resets_on_first_frame_teleport_or_sharp_turn() {
        assert!(camera_cut_detected(None, Vec3::ZERO, Vec3::NEG_Z));
        assert!(!camera_cut_detected(
            Some((Vec3::ZERO, Vec3::NEG_Z)),
            Vec3::new(0.5, 0.0, 0.0),
            Vec3::NEG_Z
        ));
        assert!(camera_cut_detected(
            Some((Vec3::ZERO, Vec3::NEG_Z)),
            Vec3::new(5.0, 0.0, 0.0),
            Vec3::NEG_Z
        ));
        assert!(camera_cut_detected(
            Some((Vec3::ZERO, Vec3::NEG_Z)),
            Vec3::ZERO,
            Vec3::X
        ));
    }
}
