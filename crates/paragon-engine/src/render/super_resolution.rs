//! Temporal super resolution and Native AA: Apple MetalFX on macOS Metal, AMD FidelityFX
//! Super Resolution 3.1.4 (FSR 3.1) on Windows/Linux Vulkan.
//!
//! Runs in `Core3dSystems::EarlyPostProcess` (after XeGTAO and Sun Shafts, before HDR Bloom,
//! DAO frame effects, tonemapping, and Flash UI) via `wgpu-hal` native interop:
//! - **macOS (Metal):** `MTLFXTemporalScaler` from Apple's system `MetalFX.framework` (macOS 13+).
//! - **Windows / Linux (Vulkan):** MIT-licensed AMD FidelityFX SDK v1.1.4 statically linked by `paragon-native`.
//!
//! Both backends share Bevy's `DepthPrepass`, `MotionVectorPrepass`, `TemporalJitter`, `MipBias`,
//! and `MainPassResolutionOverride` render-graph plumbing (same pattern as Bevy 0.20's DLSS).

use bevy::camera::{Camera, Hdr, MainPassResolutionOverride, Projection};
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
use bevy::camera::{Camera3d, CameraMainTextureUsages};
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::core_pipeline::prepass::{DepthPrepass, MotionVectorPrepass};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
use bevy::diagnostic::FrameCount;
use bevy::prelude::*;
use bevy::render::camera::{MipBias, TemporalJitter};
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
use bevy::render::render_resource::TextureUsages;
use bevy::render::renderer::RenderDevice;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::sync_world::RenderEntity;
use bevy::render::view::prepare_view_targets;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
use bevy::render::view::{ExtractedView, ViewTarget};
use bevy::render::{ExtractSchedule, MainWorld, Render, RenderApp, RenderStartup, RenderSystems};
use paragon_native::Fsr3QualityMode;
#[cfg(any(target_os = "windows", target_os = "linux"))]
use paragon_native::fsr3_is_compiled;
#[cfg(any(target_os = "windows", target_os = "linux"))]
use paragon_native::fsr3_render_resolution;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
use paragon_native::{fsr3_jitter_offset, fsr3_jitter_phase_count, fsr3_mip_bias};
use std::collections::HashMap;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
use std::sync::Mutex;

/// Active temporal super-resolution backend for the current platform and graphics API.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SuperResolutionBackend {
    /// Unavailable on this platform/device.
    #[default]
    None,
    /// AMD FidelityFX Super Resolution 3.1.4 (Vulkan).
    Fsr3,
    /// Apple MetalFX Temporal Scaler (Metal).
    MetalFx,
}

impl SuperResolutionBackend {
    /// Detects the backend supported by this binary and host hardware at startup.
    pub fn detect_available() -> Self {
        #[cfg(target_os = "macos")]
        {
            if metalfx::system_device_supports_metalfx() {
                Self::MetalFx
            } else {
                Self::None
            }
        }
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        {
            if fsr3_is_compiled() { Self::Fsr3 } else { Self::None }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            Self::None
        }
    }

    pub const fn is_supported(self) -> bool {
        !matches!(self, Self::None)
    }

    /// Returns `true` when the backend runs its own integrated sharpening pass (FSR 3.1 RCAS)
    /// and therefore replaces Bevy's post-process CAS pass. MetalFX does not bundle sharpening,
    /// so Bevy's CAS remains active alongside MetalFX.
    pub const fn has_built_in_sharpening(self) -> bool {
        matches!(self, Self::Fsr3)
    }

    /// User-facing option description tailored to the active backend.
    pub const fn option_description(self) -> &'static str {
        match self {
            Self::MetalFx => paragon_types::options::TOOLTIP_UPSCALING_METALFX,
            Self::Fsr3 => paragon_types::options::TOOLTIP_UPSCALING_FSR3,
            Self::None => paragon_types::options::TOOLTIP_UPSCALING_GENERIC,
        }
    }
}

pub use paragon_types::options::SuperResolutionMode;

/// Converts a shared [`SuperResolutionMode`] into the native FSR 3 / MetalFX quality preset.
pub const fn native_quality(mode: SuperResolutionMode) -> Option<Fsr3QualityMode> {
    match mode {
        SuperResolutionMode::Off => None,
        SuperResolutionMode::X1 => Some(Fsr3QualityMode::NativeAa),
        SuperResolutionMode::X1_5 => Some(Fsr3QualityMode::Quality),
        SuperResolutionMode::X2 => Some(Fsr3QualityMode::Performance),
    }
}

/// Active Super Resolution backend detected for the host device.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SuperResolutionSupport(pub SuperResolutionBackend);

impl SuperResolutionSupport {
    pub const fn backend(self) -> SuperResolutionBackend {
        self.0
    }

    pub const fn is_supported(self) -> bool {
        self.0.is_supported()
    }

    pub const fn has_built_in_sharpening(self) -> bool {
        self.0.has_built_in_sharpening()
    }
}

/// Per-camera Super Resolution configuration component.
///
/// Inserting this on a perspective `Hdr` camera enables `DepthPrepass`, `MotionVectorPrepass`,
/// `TemporalJitter`, and `MipBias`, and dispatches MetalFX (macOS) or FSR 3.1.4 (Vulkan)
/// in `EarlyPostProcess`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[require(DepthPrepass, MotionVectorPrepass, TemporalJitter, MipBias, Hdr)]
pub struct SuperResolutionUpscaler {
    pub mode: Fsr3QualityMode,
    /// Optional built-in RCAS sharpening strength (`0.0..=1.0`, FSR 3.1 only), or `None`.
    pub sharpness: Option<f32>,
    /// Set `true` for one frame to discard temporal history (cleared automatically after extraction).
    pub reset: bool,
}

#[derive(Component, Clone, Copy, Debug)]
#[cfg_attr(
    not(any(target_os = "macos", target_os = "windows", target_os = "linux")),
    allow(dead_code)
)]
pub(crate) struct ExtractedSuperResolution {
    mode: Fsr3QualityMode,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    sharpness: Option<f32>,
    reset: bool,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    frame_time_delta_ms: f32,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    camera_near: f32,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    camera_far: f32,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    camera_fov_y_radians: f32,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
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

#[cfg(target_os = "macos")]
#[derive(Component, Default)]
pub(crate) struct MetalFxRenderContext {
    state: Mutex<metalfx::MetalFxState>,
}

#[derive(Resource, Clone, Copy, Debug)]
struct RenderSuperResolutionSupport {
    backend: SuperResolutionBackend,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    min_scale: f32,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    max_scale: f32,
}

impl Default for RenderSuperResolutionSupport {
    fn default() -> Self {
        Self {
            backend: SuperResolutionBackend::None,
            min_scale: 1.0,
            max_scale: 3.0,
        }
    }
}

pub struct SuperResolutionPlugin;

impl Plugin for SuperResolutionPlugin {
    fn build(&self, app: &mut App) {
        let backend = SuperResolutionBackend::detect_available();
        app.register_type::<SuperResolutionMode>()
            .insert_resource(SuperResolutionSupport(backend));

        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<RenderSuperResolutionSupport>()
            .add_systems(RenderStartup, detect_render_super_resolution_support)
            .add_systems(ExtractSchedule, extract_super_resolution)
            .add_systems(
                Render,
                prepare_super_resolution
                    .in_set(RenderSystems::PrepareViews)
                    .before(prepare_view_targets),
            )
            .add_systems(Core3d, super_resolution_upscale.in_set(Core3dSystems::EarlyPostProcess));
    }
}

fn detect_render_super_resolution_support(
    device: Res<RenderDevice>,
    mut supported: ResMut<RenderSuperResolutionSupport>,
) {
    #[cfg(target_os = "macos")]
    {
        if let Some((min_scale, max_scale)) = metalfx::detect_on_render_device(&device) {
            supported.backend = SuperResolutionBackend::MetalFx;
            supported.min_scale = min_scale;
            supported.max_scale = max_scale;
            info!(
                "super_resolution: Apple MetalFX Temporal Scaler ready (scale range {:.2}x..={:.2}x)",
                min_scale, max_scale
            );
        } else {
            supported.backend = SuperResolutionBackend::None;
            info!("super_resolution: MetalFX Temporal Scaler not supported on this Metal device; disabled");
        }
    }
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        let is_vulkan = unsafe { device.wgpu_device().as_hal::<wgpu_hal::api::Vulkan>() }.is_some();
        if fsr3_is_compiled() && is_vulkan {
            supported.backend = SuperResolutionBackend::Fsr3;
            info!("super_resolution: FidelityFX FSR 3.1.4 Vulkan upscaler ready");
        } else {
            supported.backend = SuperResolutionBackend::None;
            if fsr3_is_compiled() {
                info!("super_resolution: FSR 3.1 compiled, but active wgpu backend is not Vulkan; disabled");
            } else {
                info!("super_resolution: FSR 3.1 not compiled into this binary; disabled");
            }
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = &device;
        supported.backend = SuperResolutionBackend::None;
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

/// Computes the internal render resolution for `display_size` and `mode`, clamped to `[min_scale, max_scale]`.
#[cfg(any(target_os = "macos", test))]
fn clamped_render_resolution(display_size: UVec2, mode: Fsr3QualityMode, min_scale: f32, max_scale: f32) -> UVec2 {
    let (rw, rh) = paragon_native::fsr3_render_resolution(display_size.x, display_size.y, mode);
    let min_scale = min_scale.max(1.0);
    let max_scale = max_scale.max(min_scale);
    let min_w = ((display_size.x as f32) / max_scale).ceil().max(1.0) as u32;
    let min_h = ((display_size.y as f32) / max_scale).ceil().max(1.0) as u32;
    let max_w = ((display_size.x as f32) / min_scale).floor().max(1.0) as u32;
    let max_h = ((display_size.y as f32) / min_scale).floor().max(1.0) as u32;
    UVec2::new(
        rw.clamp(min_w.min(max_w), max_w).min(display_size.x).max(1),
        rh.clamp(min_h.min(max_h), max_h).min(display_size.y).max(1),
    )
}

#[allow(clippy::type_complexity)]
fn extract_super_resolution(
    mut commands: Commands,
    mut main_world: ResMut<MainWorld>,
    supported: Res<RenderSuperResolutionSupport>,
    cleanup_query: Query<Has<ExtractedSuperResolution>>,
    mut last_poses: Local<HashMap<Entity, (Vec3, Vec3)>>,
) {
    if !supported.backend.is_supported() {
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
        Option<&mut SuperResolutionUpscaler>,
    ), With<Hdr>>();

    for (render_entity, camera, projection, transform, mut upscaler) in cameras.iter_mut(&mut main_world) {
        let Ok(mut entity_commands) = commands.get_entity(render_entity) else {
            continue;
        };
        // Ultrawide dialogue/cutscene pillarbox places the camera viewport at a non-zero X origin;
        // skip temporal upscaling for non-zero origins so the sub-rect stays aligned.
        let zero_origin = camera
            .viewport
            .as_ref()
            .is_none_or(|vp| vp.physical_position == UVec2::ZERO);

        if let (Some(sr), true, true, Some((camera_near, camera_far, camera_fov_y_radians, depth_infinite))) = (
            upscaler.as_deref_mut(),
            camera.is_active,
            zero_origin,
            projection_params(projection),
        ) {
            let cur_pos = transform.translation();
            let cur_fwd = transform.forward().as_vec3();
            let cut = camera_cut_detected(last_poses.insert(render_entity, (cur_pos, cur_fwd)), cur_pos, cur_fwd);
            entity_commands.insert(ExtractedSuperResolution {
                mode: sr.mode,
                sharpness: sr.sharpness,
                reset: sr.reset || cut,
                frame_time_delta_ms: dt_ms,
                camera_near,
                camera_far,
                camera_fov_y_radians,
                depth_infinite,
            });
            sr.reset = false;
        } else {
            last_poses.remove(&render_entity);
            if cleanup_query.get(render_entity) == Ok(true) {
                #[cfg(any(target_os = "windows", target_os = "linux"))]
                entity_commands.remove::<(ExtractedSuperResolution, Fsr3RenderContext, MainPassResolutionOverride)>();
                #[cfg(target_os = "macos")]
                entity_commands.remove::<(
                    ExtractedSuperResolution,
                    MetalFxRenderContext,
                    MainPassResolutionOverride,
                )>();
                #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
                entity_commands.remove::<(ExtractedSuperResolution, MainPassResolutionOverride)>();
            }
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn apply_super_resolution_view_state(
    camera_3d: &mut Camera3d,
    temporal_jitter: &mut TemporalJitter,
    mip_bias: &mut MipBias,
    render_size: UVec2,
    display_size: UVec2,
    frame_index: u32,
) {
    let mut depth_usages = TextureUsages::from(camera_3d.depth_texture_usages);
    depth_usages |= TextureUsages::TEXTURE_BINDING;
    camera_3d.depth_texture_usages = depth_usages.into();

    let phase_count = fsr3_jitter_phase_count(render_size.x, display_size.x);
    let (jx, jy) = fsr3_jitter_offset(frame_index as i32, phase_count);
    temporal_jitter.offset = Vec2::new(jx, jy);
    mip_bias.0 = fsr3_mip_bias(render_size.x, display_size.x);
}

#[cfg(target_os = "macos")]
#[allow(clippy::type_complexity)]
fn prepare_super_resolution(
    mut query: Query<
        (
            Entity,
            &ExtractedView,
            &ExtractedSuperResolution,
            &mut Camera3d,
            &mut CameraMainTextureUsages,
            &mut TemporalJitter,
            &mut MipBias,
            Has<MetalFxRenderContext>,
        ),
        (
            With<Camera3d>,
            With<TemporalJitter>,
            With<DepthPrepass>,
            With<MotionVectorPrepass>,
        ),
    >,
    supported: Res<RenderSuperResolutionSupport>,
    frame_count: Res<FrameCount>,
    mut commands: Commands,
) {
    if supported.backend != SuperResolutionBackend::MetalFx {
        return;
    }

    for (entity, view, sr, mut camera_3d, mut main_usages, mut temporal_jitter, mut mip_bias, has_ctx) in &mut query {
        let display_size = view.viewport.zw();
        if display_size.x == 0 || display_size.y == 0 {
            continue;
        }
        let render_size = clamped_render_resolution(display_size, sr.mode, supported.min_scale, supported.max_scale);

        // Keep `STORAGE_BINDING` off Bevy's ping-pong `ViewTarget` on macOS: `MTLFXTemporalScaler`
        // only requires `ShaderRead` on its color input, and setting `MTLTextureUsageShaderWrite`
        // disables Apple Silicon lossless framebuffer compression across the entire 3D pipeline.
        // MetalFX writes into a private `output_tex` in `MetalFxState` and blits into `ViewTarget`.
        main_usages.0 |= TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
        apply_super_resolution_view_state(
            &mut camera_3d,
            &mut temporal_jitter,
            &mut mip_bias,
            render_size,
            display_size,
            frame_count.0,
        );

        if has_ctx {
            commands.entity(entity).insert(MainPassResolutionOverride(render_size));
        } else {
            commands
                .entity(entity)
                .insert((MetalFxRenderContext::default(), MainPassResolutionOverride(render_size)));
        }
    }
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
#[allow(clippy::type_complexity)]
fn prepare_super_resolution(
    mut query: Query<
        (
            Entity,
            &ExtractedView,
            &ExtractedSuperResolution,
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
    supported: Res<RenderSuperResolutionSupport>,
    render_device: Res<RenderDevice>,
    frame_count: Res<FrameCount>,
    mut commands: Commands,
) {
    if supported.backend != SuperResolutionBackend::Fsr3 {
        return;
    }

    for (entity, view, sr, mut camera_3d, mut main_usages, mut temporal_jitter, mut mip_bias, existing_ctx) in
        &mut query
    {
        let display_size = view.viewport.zw();
        if display_size.x == 0 || display_size.y == 0 {
            continue;
        }
        let (rw, rh) = fsr3_render_resolution(display_size.x, display_size.y, sr.mode);
        let render_size = UVec2::new(rw.min(display_size.x), rh.min(display_size.y));

        main_usages.0 |= TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING;
        apply_super_resolution_view_state(
            &mut camera_3d,
            &mut temporal_jitter,
            &mut mip_bias,
            render_size,
            display_size,
            frame_count.0,
        );

        let needs_rebuild = match existing_ctx.as_deref() {
            Some(ctx) => {
                ctx.display_size != display_size
                    || ctx.render_size != render_size
                    || ctx.mode != sr.mode
                    || ctx.depth_infinite != sr.depth_infinite
            }
            None => true,
        };

        if needs_rebuild {
            match create_vk_fsr3_context(&render_device, render_size, display_size, sr.depth_infinite) {
                Ok(native_ctx) => {
                    info!(
                        "super_resolution: created FSR 3.1 {:?} context ({}x{} -> {}x{}, mip_bias={:.2})",
                        sr.mode, render_size.x, render_size.y, display_size.x, display_size.y, mip_bias.0
                    );
                    commands.entity(entity).insert((
                        Fsr3RenderContext {
                            context: Mutex::new(native_ctx),
                            display_size,
                            render_size,
                            mode: sr.mode,
                            depth_infinite: sr.depth_infinite,
                        },
                        MainPassResolutionOverride(render_size),
                    ));
                }
                Err(err) => {
                    error!("super_resolution: failed to create FSR 3.1 context: {err}");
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

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn prepare_super_resolution() {}

#[cfg(target_os = "macos")]
mod metalfx {
    use super::*;
    use objc2::Message as _;
    use objc2::rc::Retained;
    use objc2::runtime::ProtocolObject;
    use objc2_metal::{MTLCreateSystemDefaultDevice, MTLDevice, MTLPixelFormat, MTLTexture};
    use objc2_metal_fx::{MTLFXTemporalScaler, MTLFXTemporalScalerBase, MTLFXTemporalScalerDescriptor};

    /// Wraps an Objective-C `MTLFXTemporalScaler` for storage inside Bevy's render-world `Mutex`.
    ///
    /// SAFETY: All accesses are serialized through the owning `Mutex` in `MetalFxRenderContext`.
    pub(super) struct SendScaler(Retained<ProtocolObject<dyn MTLFXTemporalScaler>>);

    impl std::ops::Deref for SendScaler {
        type Target = ProtocolObject<dyn MTLFXTemporalScaler>;

        fn deref(&self) -> &Self::Target {
            &self.0
        }
    }

    unsafe impl Send for SendScaler {}
    unsafe impl Sync for SendScaler {}

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct ScalerKey {
        input_tex_size: UVec2,
        output_tex_size: UVec2,
        color_fmt: MTLPixelFormat,
        depth_fmt: MTLPixelFormat,
        motion_fmt: MTLPixelFormat,
        output_fmt: MTLPixelFormat,
    }

    #[derive(Default)]
    pub(super) struct MetalFxState {
        scaler: Option<SendScaler>,
        output_tex: Option<wgpu::Texture>,
        key: Option<ScalerKey>,
        last_render_size: Option<UVec2>,
    }

    pub(super) fn system_device_supports_metalfx() -> bool {
        let Some(device) = MTLCreateSystemDefaultDevice() else {
            return false;
        };
        unsafe { MTLFXTemporalScalerDescriptor::supportsDevice(device.as_ref()) }
    }

    pub(super) fn detect_on_render_device(render_device: &RenderDevice) -> Option<(f32, f32)> {
        let hal_dev = unsafe { render_device.wgpu_device().as_hal::<wgpu_hal::api::Metal>() }?;
        let mtl_dev = hal_dev.raw_device();
        let supported = unsafe { MTLFXTemporalScalerDescriptor::supportsDevice(mtl_dev.as_ref()) };
        if !supported {
            return None;
        }
        let min_scale =
            unsafe { MTLFXTemporalScalerDescriptor::supportedInputContentMinScaleForDevice(mtl_dev.as_ref()) }.max(1.0);
        let max_scale =
            unsafe { MTLFXTemporalScalerDescriptor::supportedInputContentMaxScaleForDevice(mtl_dev.as_ref()) }
                .max(min_scale);
        Some((min_scale, max_scale))
    }

    pub(super) fn wgpu_format_to_mtl(format: wgpu::TextureFormat) -> Option<MTLPixelFormat> {
        Some(match format {
            wgpu::TextureFormat::Rgba16Float => MTLPixelFormat::RGBA16Float,
            wgpu::TextureFormat::Rgba32Float => MTLPixelFormat::RGBA32Float,
            wgpu::TextureFormat::Rg16Float => MTLPixelFormat::RG16Float,
            wgpu::TextureFormat::Rg32Float => MTLPixelFormat::RG32Float,
            wgpu::TextureFormat::R32Float => MTLPixelFormat::R32Float,
            wgpu::TextureFormat::Depth32Float => MTLPixelFormat::Depth32Float,
            wgpu::TextureFormat::Depth32FloatStencil8 => MTLPixelFormat::Depth32Float_Stencil8,
            wgpu::TextureFormat::Depth24Plus | wgpu::TextureFormat::Depth24PlusStencil8 => {
                MTLPixelFormat::Depth24Unorm_Stencil8
            }
            wgpu::TextureFormat::Rgba8Unorm => MTLPixelFormat::RGBA8Unorm,
            wgpu::TextureFormat::Rgba8UnormSrgb => MTLPixelFormat::RGBA8Unorm_sRGB,
            wgpu::TextureFormat::Bgra8Unorm => MTLPixelFormat::BGRA8Unorm,
            wgpu::TextureFormat::Bgra8UnormSrgb => MTLPixelFormat::BGRA8Unorm_sRGB,
            wgpu::TextureFormat::Rgb10a2Unorm => MTLPixelFormat::RGB10A2Unorm,
            wgpu::TextureFormat::Rg11b10Ufloat => MTLPixelFormat::RG11B10Float,
            _ => return None,
        })
    }

    pub(super) fn create_scaler(
        mtl_dev: &ProtocolObject<dyn MTLDevice>,
        input_tex_size: UVec2,
        output_tex_size: UVec2,
        color_fmt: MTLPixelFormat,
        depth_fmt: MTLPixelFormat,
        motion_fmt: MTLPixelFormat,
        output_fmt: MTLPixelFormat,
    ) -> Option<SendScaler> {
        let min_scale =
            unsafe { MTLFXTemporalScalerDescriptor::supportedInputContentMinScaleForDevice(mtl_dev) }.max(1.0);
        let max_scale =
            unsafe { MTLFXTemporalScalerDescriptor::supportedInputContentMaxScaleForDevice(mtl_dev) }.max(min_scale);

        let desc = unsafe { MTLFXTemporalScalerDescriptor::new() };
        unsafe {
            desc.setColorTextureFormat(color_fmt);
            desc.setDepthTextureFormat(depth_fmt);
            desc.setMotionTextureFormat(motion_fmt);
            desc.setOutputTextureFormat(output_fmt);
            desc.setInputWidth(input_tex_size.x as usize);
            desc.setInputHeight(input_tex_size.y as usize);
            desc.setOutputWidth(output_tex_size.x as usize);
            desc.setOutputHeight(output_tex_size.y as usize);
            // Paragon passes `preExposure = 1.0` without an exposure texture; disabling MetalFX's
            // internal auto-exposure luminance reduction pass saves ~0.4 ms/frame at 4K on Apple Silicon.
            desc.setAutoExposureEnabled(false);
            desc.setInputContentPropertiesEnabled(true);
            desc.setInputContentMinScale(min_scale);
            desc.setInputContentMaxScale(max_scale);
        }
        let scaler = unsafe { desc.newTemporalScalerWithDevice(mtl_dev) }?;
        Some(SendScaler(scaler))
    }

    /// The texture's own `MTLTexture`, retained rather than borrowed from the guard `as_hal` answers: each guard
    /// read-locks the device's one snatch lock, which a thread must not hold twice (#672).
    pub(super) fn metal_texture(texture: &wgpu::Texture) -> Option<Retained<ProtocolObject<dyn MTLTexture>>> {
        // SAFETY: the texture is only read or written by the GPU here, never destroyed.
        let hal_texture = unsafe { texture.as_hal::<wgpu_hal::api::Metal>() }?;
        Some(hal_texture.raw_handle().retain())
    }

    pub(super) fn upscale(
        view: ViewQuery<(
            &ExtractedSuperResolution,
            &MetalFxRenderContext,
            &MainPassResolutionOverride,
            &TemporalJitter,
            &ViewTarget,
            &ViewPrepassTextures,
        )>,
        render_device: Res<RenderDevice>,
        mut ctx: RenderContext,
    ) {
        let (sr, mfx_ctx, resolution_override, temporal_jitter, view_target, prepass_textures) = view.into_inner();
        let (Some(prepass_depth), Some(prepass_mv)) = (&prepass_textures.depth, &prepass_textures.motion_vectors)
        else {
            return;
        };

        let depth_tex: &wgpu::Texture = &prepass_depth.texture.texture;
        let mv_tex: &wgpu::Texture = &prepass_mv.texture.texture;
        let main_format = view_target.main_texture_format();

        // Validate formats before flipping `view_target.post_process_write()`.
        let (Some(color_fmt), Some(depth_fmt), Some(motion_fmt), Some(output_fmt)) = (
            wgpu_format_to_mtl(main_format),
            wgpu_format_to_mtl(depth_tex.format()),
            wgpu_format_to_mtl(mv_tex.format()),
            wgpu_format_to_mtl(main_format),
        ) else {
            warn_once!("super_resolution: unsupported MetalFX texture format; skipping dispatch");
            return;
        };

        let Some(hal_dev) = (unsafe { render_device.wgpu_device().as_hal::<wgpu_hal::api::Metal>() }) else {
            return;
        };

        let post_write = view_target.post_process_write();
        let color_tex: &wgpu::Texture = post_write.source_texture;
        let output_tex: &wgpu::Texture = post_write.destination_texture;

        let color_size = color_tex.size();
        let output_size = output_tex.size();
        let input_tex_size = UVec2::new(color_size.width, color_size.height);
        let output_tex_size = UVec2::new(output_size.width, output_size.height);
        let render_size = UVec2::new(
            resolution_override.0.x.clamp(1, input_tex_size.x),
            resolution_override.0.y.clamp(1, input_tex_size.y),
        );

        let key = ScalerKey {
            input_tex_size,
            output_tex_size,
            color_fmt,
            depth_fmt,
            motion_fmt,
            output_fmt,
        };

        let mut state = mfx_ctx.state.lock().expect("metalfx context lock");
        let mut rebuilt = false;
        if state.key != Some(key) || state.scaler.is_none() || state.output_tex.is_none() {
            if let Some(scaler) = create_scaler(
                hal_dev.raw_device().as_ref(),
                input_tex_size,
                output_tex_size,
                color_fmt,
                depth_fmt,
                motion_fmt,
                output_fmt,
            ) {
                let mfx_output = render_device.wgpu_device().create_texture(&wgpu::TextureDescriptor {
                    label: Some("paragon_metalfx_output"),
                    size: output_size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: main_format,
                    usage: TextureUsages::STORAGE_BINDING
                        | TextureUsages::TEXTURE_BINDING
                        | TextureUsages::RENDER_ATTACHMENT
                        | TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                info!(
                    "super_resolution: created MetalFX scaler (tex {}x{} -> {}x{}, content {}x{}, mode={:?})",
                    input_tex_size.x,
                    input_tex_size.y,
                    output_tex_size.x,
                    output_tex_size.y,
                    render_size.x,
                    render_size.y,
                    sr.mode
                );
                state.scaler = Some(scaler);
                state.output_tex = Some(mfx_output);
                state.key = Some(key);
                rebuilt = true;
            } else {
                error_once!("super_resolution: MetalFX failed to create MTLFXTemporalScaler");
                return;
            }
        }

        let size_changed = state.last_render_size != Some(render_size);
        state.last_render_size = Some(render_size);
        let reset = sr.reset || rebuilt || size_changed;

        let (Some(scaler), Some(mfx_output)) = (state.scaler.as_deref(), state.output_tex.as_ref()) else {
            return;
        };

        let (Some(mtl_color), Some(mtl_depth), Some(mtl_mv), Some(mtl_output)) = (
            metal_texture(color_tex),
            metal_texture(depth_tex),
            metal_texture(mv_tex),
            metal_texture(mfx_output),
        ) else {
            warn_once!("super_resolution: could not acquire Metal textures; skipping dispatch");
            return;
        };

        let mut mfx_encoder = render_device
            .wgpu_device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("paragon_metalfx_upscale"),
            });

        let encoded = unsafe {
            mfx_encoder.as_hal_mut::<wgpu_hal::api::Metal, _, _>(|hal_enc| {
                let Some(hal_enc) = hal_enc else {
                    return false;
                };
                let Some(cmd_buf) = hal_enc.raw_command_buffer() else {
                    return false;
                };
                scaler.setInputContentWidth(render_size.x as usize);
                scaler.setInputContentHeight(render_size.y as usize);
                scaler.setColorTexture(Some(&mtl_color));
                scaler.setDepthTexture(Some(&mtl_depth));
                scaler.setMotionTexture(Some(&mtl_mv));
                scaler.setOutputTexture(Some(&mtl_output));
                scaler.setDepthReversed(true);
                scaler.setPreExposure(1.0);
                // Matches Bevy's `TemporalJitter::jitter_projection` sign convention (see `dlss/node.rs`).
                scaler.setJitterOffsetX(-temporal_jitter.offset.x);
                scaler.setJitterOffsetY(-temporal_jitter.offset.y);
                // Bevy prepass writes `(current_uv - previous_uv)`; MetalFX expects `(previous - current)`
                // in input-content pixel coordinates (see `MTLFXTemporalScalerBase::motionVectorScaleX`).
                scaler.setMotionVectorScaleX(-(render_size.x as f32));
                scaler.setMotionVectorScaleY(-(render_size.y as f32));
                scaler.setReset(reset);
                scaler.encodeToCommandBuffer(cmd_buf);
                // Release transient texture references after encoding into the command buffer.
                scaler.setColorTexture(None);
                scaler.setDepthTexture(None);
                scaler.setMotionTexture(None);
                scaler.setOutputTexture(None);
                true
            })
        };

        if encoded {
            ctx.add_command_buffer(mfx_encoder.finish());
            ctx.command_encoder().copy_texture_to_texture(
                mfx_output.as_image_copy(),
                output_tex.as_image_copy(),
                output_size,
            );
        } else {
            error_once!("super_resolution: failed to obtain Metal command buffer for MetalFX encode");
        }
    }
}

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

#[cfg(target_os = "macos")]
pub(crate) fn super_resolution_upscale(
    view: ViewQuery<(
        &ExtractedSuperResolution,
        &MetalFxRenderContext,
        &MainPassResolutionOverride,
        &TemporalJitter,
        &ViewTarget,
        &ViewPrepassTextures,
    )>,
    render_device: Res<RenderDevice>,
    ctx: RenderContext,
) {
    metalfx::upscale(view, render_device, ctx);
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
pub(crate) fn super_resolution_upscale(
    view: ViewQuery<(
        &ExtractedSuperResolution,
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

    let (sr, fsr3_ctx, resolution_override, temporal_jitter, view_target, prepass_textures) = view.into_inner();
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
        warn_once!("super_resolution: unsupported texture format or non-Vulkan handle; skipping dispatch");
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
    let (enable_sharpening, sharpness) = match sr.sharpness {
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
                frame_time_delta_ms: sr.frame_time_delta_ms,
                camera_near: sr.camera_near,
                camera_far: sr.camera_far,
                camera_fov_y_radians: sr.camera_fov_y_radians,
                pre_exposure: 1.0,
                enable_sharpening,
                sharpness,
                reset: i32::from(sr.reset),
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
            error_once!("super_resolution: FSR 3.1 dispatch failed: {err}");
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub(crate) fn super_resolution_upscale() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn super_resolution_mode_roundtrips_choices_and_env_values() {
        for (idx, mode) in [
            (0, SuperResolutionMode::Off),
            (1, SuperResolutionMode::X1),
            (2, SuperResolutionMode::X1_5),
            (3, SuperResolutionMode::X2),
        ] {
            assert_eq!(mode.to_choice(), idx);
            assert_eq!(SuperResolutionMode::from_choice(idx), mode);
        }
        assert_eq!(SuperResolutionMode::parse_env("off"), Some(SuperResolutionMode::Off));
        assert_eq!(SuperResolutionMode::parse_env("1x"), Some(SuperResolutionMode::X1));
        assert_eq!(SuperResolutionMode::parse_env("native"), Some(SuperResolutionMode::X1));
        assert_eq!(SuperResolutionMode::parse_env("1.5x"), Some(SuperResolutionMode::X1_5));
        assert_eq!(SuperResolutionMode::parse_env("2x"), Some(SuperResolutionMode::X2));
        assert_eq!(SuperResolutionMode::parse_env("invalid"), None);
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

    #[test]
    fn clamped_render_resolution_respects_scale_bounds() {
        let display = UVec2::new(3840, 2160);
        assert_eq!(
            clamped_render_resolution(display, Fsr3QualityMode::NativeAa, 1.0, 3.0),
            UVec2::new(3840, 2160)
        );
        assert_eq!(
            clamped_render_resolution(display, Fsr3QualityMode::Quality, 1.0, 3.0),
            UVec2::new(2560, 1440)
        );
        assert_eq!(
            clamped_render_resolution(display, Fsr3QualityMode::Performance, 1.0, 3.0),
            UVec2::new(1920, 1080)
        );
        // UltraPerformance (3.0x) clamped to a 2.0x device ceiling stays at 1920x1080.
        assert_eq!(
            clamped_render_resolution(display, Fsr3QualityMode::UltraPerformance, 1.0, 2.0),
            UVec2::new(1920, 1080)
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn metalfx_creates_temporal_scaler_on_system_metal_device() {
        use objc2_metal::{MTLCreateSystemDefaultDevice, MTLPixelFormat};
        use objc2_metal_fx::MTLFXTemporalScalerDescriptor;

        let Some(device) = MTLCreateSystemDefaultDevice() else {
            return;
        };
        if !unsafe { MTLFXTemporalScalerDescriptor::supportsDevice(device.as_ref()) } {
            return;
        }
        assert_eq!(
            SuperResolutionBackend::detect_available(),
            SuperResolutionBackend::MetalFx
        );
        assert!(!SuperResolutionBackend::MetalFx.has_built_in_sharpening());

        let scaler = metalfx::create_scaler(
            device.as_ref(),
            UVec2::new(1920, 1080),
            UVec2::new(1920, 1080),
            MTLPixelFormat::RGBA16Float,
            MTLPixelFormat::Depth32Float,
            MTLPixelFormat::RG16Float,
            MTLPixelFormat::RGBA16Float,
        );
        assert!(
            scaler.is_some(),
            "MTLFXTemporalScaler must initialize for Bevy's RGBA16Float + Depth32Float + RG16Float targets"
        );
    }

    /// The upscaler holds four textures of one device at once, which wgpu's debug build refuses of its own guards (#672).
    #[cfg(target_os = "macos")]
    #[test]
    fn metal_textures_of_one_device_are_held_together() {
        use objc2_metal::MTLTexture as _;

        let Some(gpu) = crate::render::test_gpu::resources() else {
            return;
        };
        let textures = [1, 2, 3, 4].map(|width| {
            gpu.0.wgpu_device().create_texture(&wgpu::TextureDescriptor {
                label: Some("metal_texture_test"),
                size: wgpu::Extent3d {
                    width,
                    ..Default::default()
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        });
        let held = textures.each_ref().map(metalfx::metal_texture);
        assert_eq!(held.map(|texture| texture.map(|t| t.width())), [1, 2, 3, 4].map(Some));
    }
}
