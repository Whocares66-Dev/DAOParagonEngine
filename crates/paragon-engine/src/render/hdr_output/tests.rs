use super::*;
use HdrOutputPreference::{Auto, Hdr10, Off};
use wgpu::{
    DisplayCoarseRange, DisplayHdrInfo, DisplayHeadroom, DisplayLuminance, SurfaceCapabilities,
    SurfaceFormatCapabilities,
};

fn surface() -> SurfaceCapabilities {
    // HDR formats need not appear in the Auto color space's formats list.
    SurfaceCapabilities {
        formats: vec![TextureFormat::Bgra8UnormSrgb],
        format_capabilities: vec![SurfaceFormatCapabilities {
            format: TextureFormat::Rgba16Float,
            color_spaces: SurfaceColorSpaces::EXTENDED_SRGB_LINEAR,
        }],
        ..default()
    }
}

pub(in crate::render) fn hdr_state(peak: f32, white: f32) -> HdrOutputState {
    HdrOutputState::resolve(Auto, dxgi(true, peak * white, Some(white)), &surface())
}

fn relative(current: f32, potential: f32) -> DisplayHdrInfo {
    DisplayHdrInfo {
        headroom: Some(DisplayHeadroom {
            current: Some(current),
            potential: Some(potential),
            ..default()
        }),
        ..default()
    }
}

#[test]
fn auto_follows_the_window_and_clamps_only_the_rendering_peak() {
    let caps = surface();
    for (current, potential, peak) in [
        (1.0, 1.0, 1.0),
        (1.0, 16.0, 1.0),
        (1.25, 16.0, 1.25),
        (12.5, 16.0, MAX_HDR_HEADROOM),
        (1.0, 1.0, 1.0),
        (3.0, 3.0, 3.0),
    ] {
        let screen = macos::detect(relative(current, potential));
        assert_eq!(screen.current_headroom, current);
        assert_eq!(screen.max_headroom, potential);
        assert_eq!(screen.supported, potential > 1.0);
        let state = HdrOutputState::resolve(Auto, screen, &caps);
        assert_eq!(state.effective_peak(), peak);
        assert_eq!(state.sdr_reference_white(), 1.0);
        if peak > 1.0 {
            assert!(state.is_active());
            assert_eq!(state.surface_format(), TextureFormat::Rgba16Float);
            assert_eq!(
                state.swapchain(),
                (TextureFormat::Rgba16Float, SurfaceColorSpace::ExtendedSrgbLinear)
            );
        } else {
            assert_eq!(state, HdrOutputState::default());
        }
    }
}

#[test]
fn off_and_missing_surface_or_display_support_keep_srgb() {
    let screen = macos::detect(relative(2.0, 10.0));
    let mut caps = surface();
    let sdr = HdrOutputState::default();
    assert_eq!(HdrOutputState::resolve(Off, screen, &caps), sdr);
    assert_eq!(
        HdrOutputState::resolve(
            Auto,
            DisplayHdrCapabilities {
                supported: false,
                ..screen
            },
            &caps
        ),
        sdr
    );
    caps.format_capabilities[0].color_spaces = SurfaceColorSpaces::SRGB;
    assert_eq!(HdrOutputState::resolve(Auto, screen, &caps), sdr);
    caps.format_capabilities.clear();
    caps.formats = vec![TextureFormat::Rgba8UnormSrgb];
    let state = HdrOutputState::resolve(Auto, screen, &caps);
    assert!(!state.is_active());
    assert_eq!(state.surface_format(), TextureFormat::Rgba8UnormSrgb);
    assert_eq!(
        state.swapchain(),
        (TextureFormat::Rgba8UnormSrgb, SurfaceColorSpace::Auto)
    );
}

#[test]
fn invalid_live_headroom_never_activates_even_on_a_capable_panel() {
    let caps = surface();
    let screen = macos::detect(relative(1.0, 16.0));
    for current_headroom in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0, 0.99] {
        let invalid = DisplayHdrCapabilities {
            current_headroom,
            ..screen
        };
        assert_eq!(HdrOutputState::resolve(Auto, invalid, &caps), HdrOutputState::default());
    }
}

fn dxgi(hdr: bool, peak: f32, white: Option<f32>) -> DisplayHdrCapabilities {
    windows::detect(dxgi_info(hdr, peak, white))
}

fn dxgi_info(hdr: bool, peak: f32, white: Option<f32>) -> DisplayHdrInfo {
    DisplayHdrInfo {
        coarse: Some(DisplayCoarseRange {
            high_dynamic_range: Some(hdr),
            ..default()
        }),
        luminance: Some(DisplayLuminance {
            max_nits: Some(peak),
            sdr_white_nits: white,
            ..default()
        }),
        ..default()
    }
}

#[test]
fn windows_hdr_stays_on_whatever_luminance_the_display_reports() {
    let caps = surface();
    for (peak, white, headroom, used_white, defaulted) in [
        (600.0, Some(200.0), 3.0, 200.0, None),
        (270.0, Some(280.0), 2.0, 280.0, Some("peak")),
        (0.0, Some(100.0), 2.0, 100.0, Some("peak")),
        (f32::NAN, Some(80.0), 2.0, 80.0, Some("peak")),
        (f32::INFINITY, Some(80.0), 2.0, 80.0, Some("peak")),
        (600.0, None, 3.0, 200.0, Some("SDR white")),
        (600.0, Some(0.0), 3.0, 200.0, Some("SDR white")),
        (600.0, Some(f32::NAN), 3.0, 200.0, Some("SDR white")),
        (100.0, None, 2.0, 200.0, Some("SDR white")),
    ] {
        let info = dxgi_info(true, peak, white);
        let noted = windows::luminance(&info).expect("HDR is on").defaulted;
        assert_eq!(noted.is_some(), defaulted.is_some(), "{info:?}");
        assert!(
            noted.unwrap_or_default().contains(defaulted.unwrap_or_default()),
            "{noted:?}"
        );
        let state = HdrOutputState::resolve(Auto, windows::detect(info), &caps);
        assert!(state.is_active());
        assert_eq!(state.effective_peak(), headroom);
        assert_eq!(state.sdr_reference_white(), used_white / SCRGB_WHITE_NITS);
    }
    let no_luminance = DisplayHdrInfo {
        luminance: None,
        ..dxgi_info(true, 0.0, None)
    };
    assert!(HdrOutputState::resolve(Auto, windows::detect(no_luminance), &caps).is_active());
    for (info, reason) in [
        (default(), "did not describe"),
        (dxgi_info(false, 600.0, Some(80.0)), "HDR off"),
    ] {
        assert!(windows::luminance(&info).unwrap_err().contains(reason));
        assert_eq!(windows::detect(info), DisplayHdrCapabilities::sdr());
    }
}

#[test]
fn hdr10_is_used_where_scrgb_is_missing_or_when_asked_for() {
    let screen = dxgi(true, 600.0, Some(200.0));
    let hdr10 = SurfaceFormatCapabilities {
        format: TextureFormat::Rgb10a2Unorm,
        color_spaces: SurfaceColorSpaces::SRGB | SurfaceColorSpaces::BT2100_PQ,
    };
    let pq = (TextureFormat::Rgb10a2Unorm, SurfaceColorSpace::Bt2100Pq);
    let scrgb = (TextureFormat::Rgba16Float, SurfaceColorSpace::ExtendedSrgbLinear);
    let mut both = surface();
    both.format_capabilities.push(hdr10);
    let mut only_hdr10 = surface();
    only_hdr10.format_capabilities = vec![hdr10];
    for (preference, caps, swapchain) in [
        (Auto, &both, scrgb),
        (Hdr10, &both, pq),
        (Auto, &only_hdr10, pq),
        (Hdr10, &surface(), scrgb),
    ] {
        let state = HdrOutputState::resolve(preference, screen, caps);
        assert_eq!(state.swapchain(), swapchain);
        // The cameras, interface and screenshots see the same linear frame either way.
        assert!(state.is_active());
        assert_eq!(state.surface_format(), TextureFormat::Rgba16Float);
        assert_eq!(state.effective_peak(), 3.0);
        assert_eq!(state.sdr_reference_white(), 2.5);
    }
    assert!(!HdrOutputState::resolve(Off, screen, &both).is_active());
    // A 10-bit SDR surface is not HDR10.
    only_hdr10.format_capabilities[0].color_spaces = SurfaceColorSpaces::SRGB;
    assert!(!HdrOutputState::resolve(Auto, screen, &only_hdr10).is_active());
}

#[test]
fn surface_rejection_names_the_missing_capability() {
    let mut caps = surface();
    caps.usages = wgpu::TextureUsages::RENDER_ATTACHMENT;
    assert!(surface_rejection(&caps).expect("rejected").contains("copied from"));
    caps.usages |= wgpu::TextureUsages::COPY_SRC;
    assert_eq!(surface_rejection(&caps), None);
    caps.format_capabilities.clear();
    assert!(surface_rejection(&caps).expect("rejected").contains("neither"));
    // Kept all the same: the driver may offer them once the desktop is in HDR.
    assert_eq!(presentation_rejection(&caps), None);
}

#[test]
fn dxgi_uses_desktop_white_for_both_shoulder_and_scrgb_encoding() {
    let caps = surface();
    let screen = dxgi(true, 600.0, Some(200.0));
    assert_eq!(screen.current_headroom, 3.0);
    let output = HdrOutputState::resolve(Auto, screen, &caps);
    assert_eq!(output.sdr_reference_white(), 2.5);
    assert_eq!(
        output.effective_peak() * output.sdr_reference_white() * SCRGB_WHITE_NITS,
        600.0
    );
    assert_eq!(HdrOutputState::resolve(Off, screen, &caps).sdr_reference_white(), 1.0);
    for screen in [dxgi(false, 600.0, Some(80.0)), windows::detect(default())] {
        assert_eq!(HdrOutputState::resolve(Auto, screen, &caps), HdrOutputState::default());
    }
}

#[test]
fn wayland_requires_live_headroom_even_with_an_extended_linear_surface() {
    assert_eq!(linux::detect(default()), DisplayHdrCapabilities::sdr());
    let screen = linux::detect(relative(2.0, 5.0));
    assert_eq!(screen.backend, HdrBackend::Wayland);
    assert!(HdrOutputState::resolve(Auto, screen, &surface()).is_active());
}
