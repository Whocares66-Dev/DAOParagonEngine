use super::*;
use HdrOutputPreference::{Auto, Off};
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
            assert_eq!(state.color_space(), SurfaceColorSpace::ExtendedSrgbLinear);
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
    assert_eq!(state.color_space(), SurfaceColorSpace::Auto);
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
fn dxgi_rejection_names_the_check_that_failed() {
    assert_eq!(windows::rejection(&dxgi_info(true, 600.0, Some(200.0))), None);
    for (info, reason) in [
        (default(), "did not describe"),
        (dxgi_info(false, 600.0, Some(80.0)), "HDR off"),
        (dxgi_info(true, f32::INFINITY, Some(80.0)), "peak luminance is unknown"),
        (dxgi_info(true, 600.0, None), "white level is unknown"),
        (dxgi_info(true, 600.0, Some(0.0)), "white level is unknown"),
        (dxgi_info(true, 270.0, Some(280.0)), "not above"),
    ] {
        let rejection = windows::rejection(&info).expect("rejected");
        assert!(rejection.contains(reason), "{rejection}");
        assert_eq!(windows::detect(info), DisplayHdrCapabilities::sdr());
    }
}

#[test]
fn surface_rejection_names_the_missing_capability() {
    let mut caps = surface();
    caps.usages = wgpu::TextureUsages::RENDER_ATTACHMENT;
    assert!(surface_rejection(&caps).expect("rejected").contains("copied from"));
    caps.usages |= wgpu::TextureUsages::COPY_SRC;
    assert_eq!(surface_rejection(&caps), None);
    // A driver that offers HDR10 (PQ) alone has no format this output can use.
    caps.format_capabilities = vec![SurfaceFormatCapabilities {
        format: TextureFormat::Rgb10a2Unorm,
        color_spaces: SurfaceColorSpaces::BT2100_PQ,
    }];
    assert!(surface_rejection(&caps).expect("rejected").contains("scRGB"));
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
    for screen in [
        dxgi(false, 600.0, Some(80.0)),
        dxgi(true, 600.0, None),
        dxgi(true, 600.0, Some(0.0)),
        dxgi(true, f32::INFINITY, Some(80.0)),
        dxgi(true, 600.0, Some(f32::NAN)),
        dxgi(true, 100.0, Some(200.0)),
    ] {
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
