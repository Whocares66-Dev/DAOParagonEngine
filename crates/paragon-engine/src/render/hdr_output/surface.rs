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
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::window::{PresentMode, PrimaryWindow, RawHandleWrapper};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use wgpu::{CurrentSurfaceTexture, SurfaceConfiguration, TextureUsages};

pub(super) struct SurfacePlugin;

struct Surface {
    window: wgpu::Surface<'static>,
    caps: wgpu::SurfaceCapabilities,
    failed: AtomicBool,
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
        app.sub_app_mut(RenderApp).add_systems(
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

fn acquire(
    _main: NonSendMarker,
    presentation: Res<Presentation>,
    output: Res<HdrOutputState>,
    device: Res<RenderDevice>,
    mut windows: Query<&mut ExtractedWindow, With<PrimaryWindow>>,
    pending: Res<capture::Pending>,
    mut retry: Local<bool>,
) {
    let Some(surface) = &presentation.surface else { return };
    let Ok(mut window) = windows.single_mut() else { return };
    // The main world may already have extracted a second frame for a rejected
    // configuration. Never acquire from it while waiting for the SDR frame.
    if output.is_active() && surface.failed.load(Ordering::Relaxed) {
        return;
    }
    let format = output.surface_format();
    let mut usage = TextureUsages::RENDER_ATTACHMENT;
    // Leave the drawable framebuffer-only until a screenshot actually needs a copy.
    if !pending.0.is_empty() {
        usage |= TextureUsages::COPY_SRC;
    }
    let config = SurfaceConfiguration {
        usage,
        format,
        color_space: output.color_space(),
        width: window.physical_width,
        height: window.physical_height,
        present_mode: match window.present_mode {
            PresentMode::AutoNoVsync | PresentMode::Immediate | PresentMode::Mailbox => wgpu::PresentMode::AutoNoVsync,
            _ => wgpu::PresentMode::Fifo,
        },
        desired_maximum_frame_latency: window
            .desired_maximum_frame_latency
            .map_or(2, std::num::NonZeroU32::get),
        alpha_mode: wgpu::CompositeAlphaMode::Auto,
        view_formats: vec![],
    };
    let configure = || {
        // Native surface configuration is synchronous. A driver can reject a
        // previously advertised color space (e.g. SetColorSpace1 after hotplug).
        let validation = device.wgpu_device().push_error_scope(wgpu::ErrorFilter::Validation);
        let internal = device.wgpu_device().push_error_scope(wgpu::ErrorFilter::Internal);
        device.configure_surface(&surface.window, &config);
        let error = bevy::tasks::block_on(internal.pop()).or(bevy::tasks::block_on(validation.pop()));
        if let Some(error) = error {
            warn!("Surface configuration failed for {format:?}, falling back to SDR: {error}");
            surface.failed.store(true, Ordering::Relaxed);
            return false;
        }
        #[cfg(target_os = "macos")]
        super::macos::attach(&surface.window, presentation.request);
        true
    };
    if *retry || surface.window.get_configuration().as_ref() != Some(&config) || presentation.is_changed() {
        window.swap_chain_texture = None;
        window.swap_chain_texture_view = None;
        *retry = !configure();
        if *retry {
            return;
        }
    }
    if window.swap_chain_texture.is_some() {
        return;
    }
    let mut frame = surface.window.get_current_texture();
    if matches!(frame, CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Lost) {
        *retry = !configure();
        if *retry {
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
