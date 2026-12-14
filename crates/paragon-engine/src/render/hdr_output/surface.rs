//! Bevy 0.20 keeps SurfaceData private and always configures sRGB. Own configuration
//! and acquisition for the primary window once it needs HDR. Keep Bevy's extraction,
//! camera attachments and presentation, and leave secondary windows alone.
use super::{DisplayHdrCapabilities, HdrOutputPreference, HdrOutputState, capture, detect_display_hdr, supports_hdr};
use crate::render::enhancements::{GraphicsEnhancements, sync_graphics_options};
use bevy::ecs::system::NonSendMarker;
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::renderer::{RenderAdapter, RenderDevice, RenderInstance};
use bevy::render::view::window::{ExtractedWindow, SurfaceData, create_surfaces};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderSystems};
use bevy::window::{CompositeAlphaMode, PresentMode, PrimaryWindow, RawHandleWrapper};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use wgpu::{CurrentSurfaceTexture, SurfaceConfiguration, TextureUsages};

pub(super) struct SurfacePlugin;

struct Surface {
    window: wgpu::Surface<'static>,
    caps: wgpu::SurfaceCapabilities,
    failed: AtomicBool,
    needs_reconfigure: AtomicBool,
}

impl Drop for Surface {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        super::macos::detach_sublayer(&self.window);
    }
}

#[derive(Resource, Clone, Default, ExtractResource)]
#[extract_app(RenderApp)]
pub(super) struct Presentation {
    surface: Option<Arc<Surface>>,
    request: bool,
    #[cfg(test)]
    managed_override: bool,
}

impl Presentation {
    pub(super) fn managed(&self) -> bool {
        #[cfg(test)]
        if self.managed_override {
            return true;
        }
        self.surface.is_some()
    }

    #[cfg(test)]
    pub(super) fn managed_for_test() -> Self {
        Self {
            surface: None,
            request: false,
            managed_override: true,
        }
    }
}

impl Plugin for SurfacePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Presentation>()
            .add_plugins(ExtractResourcePlugin::<Presentation>::default())
            .add_systems(
                Update,
                sample_screen
                    .after(sync_graphics_options)
                    .before(crate::render::display_gamma::give_cameras_the_ramp),
            );
        capture::register(app);
        app.sub_app_mut(RenderApp)
            .add_systems(ExtractSchedule, configure_on_main_thread.after(capture::extract))
            .add_systems(
                Render,
                (claim, acquire)
                    .chain()
                    .after(RenderSystems::ExtractCommands)
                    .before(create_surfaces),
            );
    }

    fn finish(&self, app: &mut App) {
        let instance = app.sub_app(RenderApp).world().resource::<RenderInstance>().clone();
        app.insert_resource(instance);
    }
}

fn open(handle: &RawHandleWrapper, instance: &RenderInstance, adapter: &RenderAdapter) -> Option<Arc<Surface>> {
    #[cfg(target_os = "linux")]
    if !super::linux::wayland_vulkan(handle, adapter) {
        return None;
    }
    // SAFETY: sample_screen runs on the window thread. wgpu owns the wrapper for
    // the entire surface lifetime, retaining the underlying native window.
    let window = instance.create_surface(unsafe { handle.get_handle() }).ok()?;
    let caps = window.get_capabilities(adapter);
    if !supports_hdr(&caps)
        || !caps.formats.iter().any(wgpu::TextureFormat::is_srgb)
        || !caps.usages.contains(TextureUsages::COPY_SRC)
    {
        return None;
    }
    Some(Arc::new(Surface {
        window,
        caps,
        failed: AtomicBool::new(false),
        needs_reconfigure: AtomicBool::new(true),
    }))
}

#[derive(Default)]
struct Probe {
    attempted: bool,
    // Keep sampling the same native window after an SDR start. A Vulkan or DXGI
    // probe needs no swapchain until the desktop actually enables HDR.
    candidate: Option<Arc<Surface>>,
    previous: Option<DisplayHdrCapabilities>,
    logged: Option<DisplayHdrCapabilities>,
    preference: Option<HdrOutputPreference>,
    last_sample: Option<std::time::Instant>,
}

fn sample_screen(
    _main: NonSendMarker,
    windows: Query<Ref<RawHandleWrapper>, With<PrimaryWindow>>,
    instance: Res<RenderInstance>,
    adapter: Res<RenderAdapter>,
    settings: Res<GraphicsEnhancements>,
    mut presentation: ResMut<Presentation>,
    mut output: ResMut<HdrOutputState>,
    mut probe: Local<Probe>,
) {
    let handle = windows.single().ok();
    if handle.as_ref().is_none_or(DetectChanges::is_changed) {
        *presentation = default();
        *probe = default();
        output.set_if_neq(default());
    }
    let Some(handle) = handle else { return };
    let preference = settings.hdr_output;
    let changed = probe.preference != Some(preference);
    probe.preference = Some(preference);
    if preference == HdrOutputPreference::Off && !changed {
        return;
    }
    if preference == HdrOutputPreference::Auto && !probe.attempted {
        probe.attempted = true;
        probe.candidate = open(&handle, &instance, &adapter);
    }
    let Some(surface) = &probe.candidate else {
        if changed {
            info!("HDR output preference={preference:?}, using Bevy SDR");
        }
        return;
    };
    // DXGI walks the adapter list and reads DisplayConfig. Avoid polling that on
    // every draw. Metal's relative headroom can change throughout the EDR ramp.
    let failed = surface.failed.load(Ordering::Relaxed);
    if !changed && !failed && probe.last_sample.is_some_and(|t| t.elapsed() < super::POLL_INTERVAL) {
        return;
    }
    let screen = if preference == HdrOutputPreference::Auto && !failed {
        detect_display_hdr(&surface.window, &adapter)
    } else {
        DisplayHdrCapabilities::sdr()
    };
    let next = HdrOutputState::resolve(preference, screen, &surface.caps);
    // Metal binds a layer when creating the surface. Keep that layer visible
    // even at 1x so it can request headroom on a subsequent screen change.
    if !presentation.managed() && (screen.supported || cfg!(target_os = "macos")) {
        presentation.surface = Some(surface.clone());
    }
    probe.last_sample = Some(std::time::Instant::now());
    if changed
        || output.is_active() != next.is_active()
        || (probe.logged != Some(screen) && probe.previous == Some(screen))
    {
        info!(
            "HDR output preference={preference:?} screen={screen:?} active={} peak={} reference_white={} format={:?}",
            next.is_active(),
            next.effective_peak(),
            next.sdr_reference_white(),
            next.surface_format()
        );
        probe.logged = Some(screen);
    }
    probe.previous = Some(screen);
    if presentation.request != screen.supported {
        presentation.request = screen.supported;
    }
    output.set_if_neq(next);
}

// Remove only the extracted handle, before Bevy's create_surfaces. Switching from
// Off to Auto must also release an existing Bevy swapchain before configuring ours.
fn claim(
    mut commands: Commands,
    presentation: Res<Presentation>,
    mut windows: Query<(Entity, &mut ExtractedWindow), (With<PrimaryWindow>, With<RawHandleWrapper>)>,
) {
    if presentation.managed()
        && let Ok((entity, mut window)) = windows.single_mut()
    {
        window.swap_chain_texture = None;
        window.swap_chain_texture_view = None;
        commands.entity(entity).remove::<(RawHandleWrapper, SurfaceData)>();
    }
}

fn surface_config(
    width: u32,
    height: u32,
    present_mode: PresentMode,
    desired_maximum_frame_latency: Option<std::num::NonZeroU32>,
    alpha_mode: CompositeAlphaMode,
    output: HdrOutputState,
    copy_src: bool,
) -> SurfaceConfiguration {
    let mut usage = TextureUsages::RENDER_ATTACHMENT;
    // Leave the drawable framebuffer-only until a screenshot actually needs a copy.
    if copy_src {
        usage |= TextureUsages::COPY_SRC;
    }
    SurfaceConfiguration {
        usage,
        format: output.surface_format(),
        color_space: output.color_space(),
        width: width.max(1),
        height: height.max(1),
        present_mode: match present_mode {
            PresentMode::AutoNoVsync | PresentMode::Immediate | PresentMode::Mailbox => wgpu::PresentMode::AutoNoVsync,
            _ => wgpu::PresentMode::Fifo,
        },
        desired_maximum_frame_latency: desired_maximum_frame_latency.map_or(2, std::num::NonZeroU32::get),
        alpha_mode: match alpha_mode {
            CompositeAlphaMode::Auto => wgpu::CompositeAlphaMode::Auto,
            CompositeAlphaMode::Opaque => wgpu::CompositeAlphaMode::Opaque,
            CompositeAlphaMode::PreMultiplied => wgpu::CompositeAlphaMode::PreMultiplied,
            CompositeAlphaMode::PostMultiplied => wgpu::CompositeAlphaMode::PostMultiplied,
            CompositeAlphaMode::Inherit => wgpu::CompositeAlphaMode::Inherit,
        },
        view_formats: vec![],
    }
}

fn configure_surface(device: &RenderDevice, surface: &Surface, config: &SurfaceConfiguration, request: bool) -> bool {
    let run = || {
        // Native surface configuration is synchronous. A driver can reject a
        // previously advertised color space (e.g. SetColorSpace1 after hotplug).
        let validation = device.wgpu_device().push_error_scope(wgpu::ErrorFilter::Validation);
        let internal = device.wgpu_device().push_error_scope(wgpu::ErrorFilter::Internal);
        device.configure_surface(&surface.window, config);
        let error = bevy::tasks::block_on(internal.pop()).or(bevy::tasks::block_on(validation.pop()));
        if let Some(error) = error {
            warn!(
                "Surface configuration failed for {:?}, falling back to SDR: {error}",
                config.format
            );
            surface.failed.store(true, Ordering::Relaxed);
            return false;
        }
        #[cfg(target_os = "macos")]
        super::macos::attach(&surface.window, request);
        #[cfg(not(target_os = "macos"))]
        let _ = request;
        true
    };
    #[cfg(target_os = "macos")]
    let ok = super::macos::with_transaction(run);
    #[cfg(not(target_os = "macos"))]
    let ok = run();
    if ok {
        surface.needs_reconfigure.store(false, Ordering::Relaxed);
    } else {
        surface.needs_reconfigure.store(true, Ordering::Relaxed);
    }
    ok
}

/// Configures the managed primary surface during `ExtractSchedule`, which runs on the OS main thread
/// while the pipelined render thread is idle. On macOS this prevents `CAMetalLayer` mutations
/// (`setDrawableSize`, `setColorspace`, `setPixelFormat`, `wantsExtendedDynamicRangeContent`) from
/// running on the background render thread without a `CFRunLoop` or racing with AppKit's resize
/// `CATransaction`.
#[expect(clippy::too_many_arguments, reason = "Bevy extract system parameters")]
fn configure_on_main_thread(
    // NonSendMarker pins this ExtractSchedule system to the OS main thread (AppKit main thread on
    // macOS) rather than a ComputeTaskPool worker thread.
    _main: NonSendMarker,
    presentation: Extract<Res<Presentation>>,
    output: Extract<Res<HdrOutputState>>,
    primary_windows: Extract<Query<&Window, With<PrimaryWindow>>>,
    pending: Res<capture::Pending>,
    device: Res<RenderDevice>,
    mut extracted_windows: Query<&mut ExtractedWindow, With<PrimaryWindow>>,
    mut last_request: Local<Option<bool>>,
) {
    let Some(surface) = &presentation.surface else {
        *last_request = None;
        return;
    };
    if output.is_active() && surface.failed.load(Ordering::Relaxed) {
        return;
    }
    let Ok(window) = primary_windows.single() else { return };
    let config = surface_config(
        window.resolution.physical_width(),
        window.resolution.physical_height(),
        window.present_mode,
        window.desired_maximum_frame_latency,
        window.composite_alpha_mode,
        **output,
        !pending.0.is_empty(),
    );
    let dirty = surface.needs_reconfigure.load(Ordering::Relaxed)
        || surface.window.get_configuration().as_ref() != Some(&config)
        || *last_request != Some(presentation.request);
    if !dirty {
        return;
    }
    if let Ok(mut extracted) = extracted_windows.single_mut() {
        extracted.swap_chain_texture = None;
        extracted.swap_chain_texture_view = None;
    }
    if configure_surface(&device, surface, &config, presentation.request) {
        *last_request = Some(presentation.request);
    }
}

fn acquire(
    _main: NonSendMarker,
    presentation: Res<Presentation>,
    output: Res<HdrOutputState>,
    device: Res<RenderDevice>,
    mut windows: Query<&mut ExtractedWindow, With<PrimaryWindow>>,
    pending: Res<capture::Pending>,
) {
    let Some(surface) = &presentation.surface else { return };
    let Ok(mut window) = windows.single_mut() else { return };
    // The main world may already have extracted a second frame for a rejected
    // configuration. Never acquire from it while waiting for the SDR frame.
    if output.is_active() && surface.failed.load(Ordering::Relaxed) {
        return;
    }
    let format = output.surface_format();
    let config = surface_config(
        window.physical_width,
        window.physical_height,
        window.present_mode,
        window.desired_maximum_frame_latency,
        window.alpha_mode,
        *output,
        !pending.0.is_empty(),
    );
    let needs_config = surface.needs_reconfigure.load(Ordering::Relaxed)
        || surface.window.get_configuration().as_ref() != Some(&config);
    if needs_config {
        window.swap_chain_texture = None;
        window.swap_chain_texture_view = None;
        // On macOS, CAMetalLayer must only be configured on the AppKit main thread inside
        // ExtractSchedule; never mutate it from the pipelined render thread.
        if cfg!(target_os = "macos") {
            surface.needs_reconfigure.store(true, Ordering::Relaxed);
            return;
        }
        if !configure_surface(&device, surface, &config, presentation.request) {
            return;
        }
    }
    if window.swap_chain_texture.is_some() {
        return;
    }
    let mut frame = surface.window.get_current_texture();
    if matches!(frame, CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Lost) {
        if cfg!(target_os = "macos") {
            surface.needs_reconfigure.store(true, Ordering::Relaxed);
            return;
        }
        if !configure_surface(&device, surface, &config, presentation.request) {
            return;
        }
        frame = surface.window.get_current_texture();
    }
    match frame {
        CurrentSurfaceTexture::Success(frame) | CurrentSurfaceTexture::Suboptimal(frame) => {
            window.swap_chain_texture_format = Some(format);
            window.swap_chain_texture_view_format = Some(format);
            window.swap_chain_texture_view = Some(frame.texture.create_view(&default()).into());
            window.swap_chain_texture = Some(frame.into());
        }
        CurrentSurfaceTexture::Occluded | CurrentSurfaceTexture::Timeout => {}
        other => warn!("Primary surface acquisition failed: {other:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_config_clamps_zero_dimensions_and_preserves_alpha_and_copy_usage() {
        let output = HdrOutputState::default();
        let cfg = surface_config(
            0,
            0,
            PresentMode::AutoNoVsync,
            None,
            CompositeAlphaMode::Opaque,
            output,
            false,
        );
        assert_eq!((cfg.width, cfg.height), (1, 1));
        assert_eq!(cfg.alpha_mode, wgpu::CompositeAlphaMode::Opaque);
        assert_eq!(cfg.present_mode, wgpu::PresentMode::AutoNoVsync);
        assert_eq!(cfg.usage, TextureUsages::RENDER_ATTACHMENT);

        let shot = surface_config(
            1920,
            1080,
            PresentMode::Fifo,
            std::num::NonZeroU32::new(3),
            CompositeAlphaMode::Opaque,
            output,
            true,
        );
        assert_eq!((shot.width, shot.height), (1920, 1080));
        assert_eq!(shot.present_mode, wgpu::PresentMode::Fifo);
        assert_eq!(shot.desired_maximum_frame_latency, 3);
        assert_eq!(shot.usage, TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC);
    }
}
