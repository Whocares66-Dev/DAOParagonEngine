//! Bevy 0.20 keeps SurfaceData private and always configures sRGB. Own configuration
//! and acquisition for the primary window once it needs HDR. Keep Bevy's extraction,
//! camera attachments and presentation, and leave secondary windows alone.
use super::{
    DisplayHdrCapabilities, HDR10_FORMAT, HdrOutputPreference, HdrOutputState, capture, detect_display_hdr,
    display_verdict, hdr_encoding, hdr10, presentation_rejection, surface_rejection,
};
use crate::render::enhancements::{GraphicsEnhancements, sync_graphics_options};
use bevy::ecs::system::NonSendMarker;
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::renderer::{RenderAdapter, RenderDevice, RenderInstance};
use bevy::render::view::window::{ExtractedWindow, SurfaceData, create_surfaces};
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::window::{Monitor, OnMonitor, PresentMode, PrimaryMonitor, PrimaryWindow, RawHandleWrapper};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use wgpu::{CurrentSurfaceTexture, SurfaceConfiguration, TextureUsages};

pub(super) struct SurfacePlugin;

struct Surface {
    window: wgpu::Surface<'static>,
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
        hdr10::register(app);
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

fn open(
    handle: &RawHandleWrapper,
    instance: &RenderInstance,
    adapter: &RenderAdapter,
) -> Option<(Arc<Surface>, wgpu::SurfaceCapabilities)> {
    #[cfg(target_os = "linux")]
    if !super::linux::wayland_vulkan(handle, adapter) {
        info!("HDR surface unavailable: not a Wayland window on Vulkan");
        return None;
    }
    // SAFETY: sample_screen runs on the window thread. wgpu owns the wrapper for
    // the entire surface lifetime, retaining the underlying native window.
    let window = instance
        .create_surface(unsafe { handle.get_handle() })
        .inspect_err(|error| warn!("HDR surface unavailable: {error}"))
        .ok()?;
    let caps = window.get_capabilities(adapter);
    log_surface(&window, &caps, adapter);
    // A driver may add its HDR formats only while the desktop is in HDR. Keep a surface without them and look again.
    if presentation_rejection(&caps).is_some() {
        return None;
    }
    let surface = Surface {
        window,
        failed: AtomicBool::new(false),
    };
    Some((Arc::new(surface), caps))
}

fn log_surface(window: &wgpu::Surface<'_>, caps: &wgpu::SurfaceCapabilities, adapter: &RenderAdapter) {
    let gpu = adapter.get_info();
    info!(
        "HDR surface rejection={:?} gpu={:?} driver={:?} {:?} backend={:?} formats={:?} usages={:?} \
         display={:?}",
        surface_rejection(caps),
        gpu.name,
        gpu.driver,
        gpu.driver_info,
        gpu.backend,
        caps.format_capabilities,
        caps.usages,
        window.display_hdr_info(adapter)
    );
}

const FAILED_PROBE_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);

fn same_failed_mode(failed: DisplayHdrCapabilities, live: DisplayHdrCapabilities) -> bool {
    if failed.backend == super::HdrBackend::Metal && live.backend == super::HdrBackend::Metal {
        // Falling back to SDR clears wantsExtendedDynamicRangeContent, which ramps
        // current_headroom down on the same panel. Compare the panel's capability instead.
        failed.supported == live.supported
            && failed.max_headroom == live.max_headroom
            && failed.sdr_white_nits == live.sdr_white_nits
    } else {
        failed == live
    }
}

struct SampleOutcome {
    screen: DisplayHdrCapabilities,
    should_log: bool,
}

#[derive(Default)]
struct ProbeState {
    previous: Option<DisplayHdrCapabilities>,
    logged: Option<DisplayHdrCapabilities>,
    preference: Option<HdrOutputPreference>,
    last_sample: Option<std::time::Instant>,
    failed_screen: Option<DisplayHdrCapabilities>,
}

impl ProbeState {
    fn sample(
        &mut self,
        preference: HdrOutputPreference,
        failed: &AtomicBool,
        now: std::time::Instant,
        poll_interval: std::time::Duration,
        detect: impl FnOnce() -> DisplayHdrCapabilities,
    ) -> Option<SampleOutcome> {
        let changed = self.preference != Some(preference);
        self.preference = Some(preference);
        if preference == HdrOutputPreference::Off {
            self.failed_screen = None;
            if !changed {
                return None;
            }
            let screen = DisplayHdrCapabilities::sdr();
            self.last_sample = Some(now);
            self.previous = Some(screen);
            return Some(SampleOutcome {
                screen,
                should_log: true,
            });
        }
        // Switching preference to Auto clears any latched configure failure and resets probe throttling.
        if changed {
            self.failed_screen = None;
            self.last_sample = None;
            failed.store(false, Ordering::Release);
        }
        let surface_failed = failed.load(Ordering::Acquire);
        if surface_failed && self.failed_screen.is_none() {
            // Surface configuration just failed on the render thread: drop to SDR immediately
            // without waiting for the poll interval, and record the display mode that failed.
            self.failed_screen = Some(self.previous.unwrap_or_else(DisplayHdrCapabilities::sdr));
            self.last_sample = Some(now);
            let screen = DisplayHdrCapabilities::sdr();
            let should_log = self.logged != Some(screen) && self.previous == Some(screen);
            self.previous = Some(screen);
            return Some(SampleOutcome { screen, should_log });
        }
        // DXGI walks the adapter list and reads DisplayConfig. Avoid polling that on
        // every draw. Metal's relative headroom can change throughout the EDR ramp, while
        // failed probes stay throttled to avoid hammering the same failing display/mode.
        let interval = if self.failed_screen.is_some() {
            poll_interval.max(FAILED_PROBE_INTERVAL)
        } else {
            poll_interval
        };
        if !changed
            && self
                .last_sample
                .is_some_and(|t| now.saturating_duration_since(t) < interval)
        {
            return None;
        }
        let live = detect();
        self.last_sample = Some(now);
        let screen = if let Some(failed_mode) = self.failed_screen {
            if same_failed_mode(failed_mode, live) {
                DisplayHdrCapabilities::sdr()
            } else {
                // Display or HDR mode changed since the configure failure: retry HDR cleanly.
                self.failed_screen = None;
                failed.store(false, Ordering::Release);
                live
            }
        } else {
            live
        };
        let should_log = changed || (self.logged != Some(screen) && self.previous == Some(screen));
        self.previous = Some(screen);
        Some(SampleOutcome { screen, should_log })
    }
}

#[derive(Default)]
struct Probe {
    attempted: bool,
    // Keep sampling the same native window after an SDR start. A Vulkan or DXGI
    // probe needs no swapchain until the desktop actually enables HDR.
    candidate: Option<Arc<Surface>>,
    caps: wgpu::SurfaceCapabilities,
    // Whether the last sample had an HDR display, which the capabilities were then read for.
    display_hdr: bool,
    state: ProbeState,
    // The last reading's verdict and the window's monitor. Either can change while the
    // result stays the same, which ProbeState does not log.
    verdict: Option<Result<Option<&'static str>, &'static str>>,
    monitor: Option<Entity>,
}

fn sample_screen(
    _main: NonSendMarker,
    windows: Query<Ref<RawHandleWrapper>, With<PrimaryWindow>>,
    on_monitor: Query<&OnMonitor, With<PrimaryWindow>>,
    monitors: Query<(&Monitor, Has<PrimaryMonitor>)>,
    instance: Res<RenderInstance>,
    adapter: Res<RenderAdapter>,
    settings: Res<GraphicsEnhancements>,
    mut presentation: ResMut<Presentation>,
    mut output: ResMut<HdrOutputState>,
    mut probe: Local<Probe>,
) {
    let handle = windows.single().ok();
    let probe = &mut *probe;
    if handle.as_ref().is_none_or(DetectChanges::is_changed) {
        *presentation = default();
        *probe = default();
        output.set_if_neq(default());
    }
    let Some(handle) = handle else { return };
    let preference = settings.hdr_output;
    let changed = probe.state.preference != Some(preference);
    if preference == HdrOutputPreference::Off && !changed {
        return;
    }
    if preference.is_enabled() && (!probe.attempted || (changed && probe.candidate.is_none())) {
        probe.attempted = true;
        if let Some((surface, caps)) = open(&handle, &instance, &adapter) {
            probe.candidate = Some(surface);
            probe.caps = caps;
        }
    }
    let Some(surface) = &probe.candidate else {
        probe.state.preference = Some(preference);
        if changed {
            info!("HDR output preference={preference:?}, using Bevy SDR");
        }
        return;
    };
    let mut reading = None;
    let Some(outcome) = probe.state.sample(
        preference,
        &surface.failed,
        std::time::Instant::now(),
        super::POLL_INTERVAL,
        || detect_display_hdr(reading.insert(surface.window.display_hdr_info(&adapter))),
    ) else {
        return;
    };
    let monitor = on_monitor.single().ok().map(|on| on.0);
    let mut display_changed = false;
    if let Some(info) = &reading {
        let verdict = Some(display_verdict(info));
        display_changed = (probe.verdict, probe.monitor) != (verdict, monitor);
        (probe.verdict, probe.monitor) = (verdict, monitor);
    }
    let screen = outcome.screen;
    if screen.supported && (!probe.display_hdr || hdr_encoding(&probe.caps, preference).is_none()) {
        let caps = surface.window.get_capabilities(&adapter);
        if caps.format_capabilities != probe.caps.format_capabilities {
            log_surface(&surface.window, &caps, &adapter);
        }
        probe.caps = caps;
    }
    probe.display_hdr = screen.supported;
    let next = HdrOutputState::resolve(preference, screen, &probe.caps);
    // Metal binds a layer when creating the surface. Keep that layer visible
    // even at 1x so it can request headroom on a subsequent screen change.
    if !presentation.managed() && (next.is_active() || cfg!(target_os = "macos")) {
        presentation.surface = Some(surface.clone());
    }
    if outcome.should_log || display_changed || output.is_active() != next.is_active() {
        let monitor = monitor.and_then(|monitor| monitors.get(monitor).ok());
        info!(
            "HDR output preference={preference:?} screen={screen:?} active={} peak={} reference_white={} format={:?} \
             swapchain={:?} rejection={:?} defaulted={:?} monitor={:?} primary={:?} display={reading:?}",
            next.is_active(),
            next.effective_peak(),
            next.sdr_reference_white(),
            next.surface_format(),
            next.swapchain(),
            reading.as_ref().and(probe.verdict).and_then(Result::err),
            reading.as_ref().and(probe.verdict).and_then(Result::ok).flatten(),
            monitor.and_then(|(monitor, _)| monitor.name.as_deref()),
            monitor.map(|(_, primary)| primary)
        );
        probe.state.logged = Some(screen);
    }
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
    mut hdr10: ResMut<hdr10::Hdr10>,
    mut retry: Local<bool>,
) {
    let Some(surface) = &presentation.surface else { return };
    let Ok(mut window) = windows.single_mut() else { return };
    // The main world may already have extracted a second frame for a rejected
    // configuration. Never acquire from it while waiting for the SDR frame.
    if output.is_active() && surface.failed.load(Ordering::Acquire) {
        return;
    }
    let (format, color_space) = output.swapchain();
    let mut usage = TextureUsages::RENDER_ATTACHMENT;
    // Leave the drawable framebuffer-only until a screenshot actually needs a copy. HDR10 copies its linear frame.
    if !pending.0.is_empty() && format != HDR10_FORMAT {
        usage |= TextureUsages::COPY_SRC;
    }
    let config = SurfaceConfiguration {
        usage,
        format,
        color_space,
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
            if output.is_active() {
                surface.failed.store(true, Ordering::Release);
            }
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
            let linear = hdr10.frame_for(device.wgpu_device(), &frame.texture);
            let drawn = linear.unwrap_or(&frame.texture);
            window.swap_chain_texture_format = Some(drawn.format());
            window.swap_chain_texture_view_format = Some(drawn.format());
            window.swap_chain_texture_view = Some(drawn.create_view(&default()).into());
            window.swap_chain_texture = Some(frame.into());
        }
        CurrentSurfaceTexture::Occluded | CurrentSurfaceTexture::Timeout => {}
        other => warn!("Primary surface acquisition failed: {other:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn dxgi_hdr(max_nits: f32, white_nits: f32) -> DisplayHdrCapabilities {
        let ratio = max_nits / white_nits;
        DisplayHdrCapabilities {
            sdr_white_nits: white_nits,
            ..DisplayHdrCapabilities::relative(super::super::HdrBackend::Dxgi, ratio, ratio)
        }
    }

    #[test]
    fn configure_failure_throttles_same_mode_and_recovers_on_preference_toggle() {
        let mut probe = ProbeState::default();
        let failed = AtomicBool::new(false);
        let t0 = Instant::now();
        let hdr_a = dxgi_hdr(600.0, 200.0);
        let mut detect_calls = 0usize;

        // Initial Auto sample activates HDR.
        let first = probe
            .sample(
                HdrOutputPreference::Auto,
                &failed,
                t0,
                Duration::from_millis(500),
                || {
                    detect_calls += 1;
                    hdr_a
                },
            )
            .expect("initial sample");
        assert_eq!(first.screen, hdr_a);
        assert_eq!(detect_calls, 1);

        // Render-thread configure failure drops to SDR immediately without waiting for poll_interval.
        failed.store(true, Ordering::Release);
        let fallback = probe
            .sample(
                HdrOutputPreference::Auto,
                &failed,
                t0 + Duration::from_millis(16),
                Duration::from_millis(500),
                || {
                    detect_calls += 1;
                    hdr_a
                },
            )
            .expect("immediate SDR fallback on configure failure");
        assert_eq!(fallback.screen, DisplayHdrCapabilities::sdr());
        assert_eq!(detect_calls, 1, "initial failure fallback does not re-probe");

        // Subsequent frames inside the throttle window skip probing instead of hammering every frame.
        assert!(
            probe
                .sample(
                    HdrOutputPreference::Auto,
                    &failed,
                    t0 + Duration::from_millis(100),
                    Duration::from_millis(500),
                    || {
                        detect_calls += 1;
                        hdr_a
                    },
                )
                .is_none()
        );
        assert_eq!(detect_calls, 1);

        // Even with a zero base poll interval (macOS), failed probes stay throttled.
        assert!(
            probe
                .sample(
                    HdrOutputPreference::Auto,
                    &failed,
                    t0 + Duration::from_millis(200),
                    Duration::ZERO,
                    || {
                        detect_calls += 1;
                        hdr_a
                    },
                )
                .is_none()
        );
        assert_eq!(detect_calls, 1);

        // After FAILED_PROBE_INTERVAL on the same display/mode, stay in SDR and keep failed latched.
        let still_failed = probe
            .sample(
                HdrOutputPreference::Auto,
                &failed,
                t0 + Duration::from_millis(600),
                Duration::from_millis(500),
                || {
                    detect_calls += 1;
                    hdr_a
                },
            )
            .expect("throttled probe runs");
        assert_eq!(still_failed.screen, DisplayHdrCapabilities::sdr());
        assert_eq!(detect_calls, 2);
        assert!(failed.load(Ordering::Acquire));

        // Toggling Off -> Auto clears the failure latch immediately and recovers HDR.
        let off = probe
            .sample(
                HdrOutputPreference::Off,
                &failed,
                t0 + Duration::from_millis(650),
                Duration::from_millis(500),
                || {
                    detect_calls += 1;
                    hdr_a
                },
            )
            .expect("Off transition");
        assert_eq!(off.screen, DisplayHdrCapabilities::sdr());
        assert_eq!(detect_calls, 2);

        let recovered = probe
            .sample(
                HdrOutputPreference::Auto,
                &failed,
                t0 + Duration::from_millis(666),
                Duration::from_millis(500),
                || {
                    detect_calls += 1;
                    hdr_a
                },
            )
            .expect("Auto recovery");
        assert_eq!(recovered.screen, hdr_a);
        assert_eq!(detect_calls, 3);
        assert!(!failed.load(Ordering::Acquire));
    }

    #[test]
    fn configure_failure_recovers_when_display_or_mode_changes() {
        let mut probe = ProbeState::default();
        let failed = AtomicBool::new(false);
        let t0 = Instant::now();
        let hdr_a = dxgi_hdr(600.0, 200.0);
        let hdr_b = dxgi_hdr(1000.0, 240.0);

        let first = probe
            .sample(
                HdrOutputPreference::Auto,
                &failed,
                t0,
                Duration::from_millis(500),
                || hdr_a,
            )
            .expect("initial sample");
        assert_eq!(first.screen, hdr_a);

        // Fail on hdr_a and fall back to SDR.
        failed.store(true, Ordering::Release);
        let fallback = probe
            .sample(
                HdrOutputPreference::Auto,
                &failed,
                t0 + Duration::from_millis(16),
                Duration::from_millis(500),
                || hdr_a,
            )
            .expect("fallback");
        assert_eq!(fallback.screen, DisplayHdrCapabilities::sdr());

        // Switching to a different display/mode (hdr_b) clears failed and activates HDR.
        let switched = probe
            .sample(
                HdrOutputPreference::Auto,
                &failed,
                t0 + Duration::from_millis(600),
                Duration::from_millis(500),
                || hdr_b,
            )
            .expect("display change recovery");
        assert_eq!(switched.screen, hdr_b);
        assert!(!failed.load(Ordering::Acquire));

        // Fail on hdr_b, then toggle desktop HDR Off -> On (hdr_b -> sdr -> hdr_b) to verify
        // transient desktop HDR toggles also clear the latch and recover.
        failed.store(true, Ordering::Release);
        let fallback_b = probe
            .sample(
                HdrOutputPreference::Auto,
                &failed,
                t0 + Duration::from_millis(616),
                Duration::from_millis(500),
                || hdr_b,
            )
            .expect("second fallback");
        assert_eq!(fallback_b.screen, DisplayHdrCapabilities::sdr());

        let desktop_sdr = probe
            .sample(
                HdrOutputPreference::Auto,
                &failed,
                t0 + Duration::from_millis(1200),
                Duration::from_millis(500),
                DisplayHdrCapabilities::sdr,
            )
            .expect("desktop HDR turned off");
        assert_eq!(desktop_sdr.screen, DisplayHdrCapabilities::sdr());
        assert!(!failed.load(Ordering::Acquire));

        let desktop_hdr_again = probe
            .sample(
                HdrOutputPreference::Auto,
                &failed,
                t0 + Duration::from_millis(1800),
                Duration::from_millis(500),
                || hdr_b,
            )
            .expect("desktop HDR turned back on");
        assert_eq!(desktop_hdr_again.screen, hdr_b);
        assert!(!failed.load(Ordering::Acquire));
    }
}
