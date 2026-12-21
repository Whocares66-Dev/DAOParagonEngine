use super::{DisplayHdrCapabilities, HdrBackend};

/// wgpu's shared DXGI source (DX12 and Vulkan) resolves the HWND's monitor, checks
/// IDXGIOutput6::GetDesc1 for RGB_FULL_G2084_NONE_P2020 or RGB_FULL_G10_NONE_P709,
/// and reads DISPLAYCONFIG_SDR_WHITE_LEVEL. ExtendedSrgbLinear selects scRGB
/// (DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709) on the DX12 swapchain.
pub(super) fn detect(info: wgpu::DisplayHdrInfo) -> DisplayHdrCapabilities {
    let Ok(luminance) = luminance(&info) else {
        return DisplayHdrCapabilities::sdr();
    };
    let ratio = luminance.peak / luminance.white;
    DisplayHdrCapabilities {
        sdr_white_nits: luminance.white,
        ..DisplayHdrCapabilities::relative(HdrBackend::Dxgi, ratio, ratio)
    }
}

/// SDR white for a desktop that does not report its own.
const DEFAULT_WHITE_NITS: f32 = 200.0;
/// Highlight headroom for a display whose peak is missing or cannot be right.
const DEFAULT_HEADROOM: f32 = 2.0;

/// How bright to draw on an HDR display, in nits.
#[derive(Debug)]
pub(super) struct Luminance {
    peak: f32,
    white: f32,
    /// Which default stands in for a reading, for the log.
    pub(super) defaulted: Option<&'static str>,
}

/// The display's luminance, or why the display is SDR. Windows saying HDR is on is what makes it HDR. The peak
/// comes from the monitor's EDID, where it is optional and often wrong, so a bad one never turns HDR off.
pub(super) fn luminance(info: &wgpu::DisplayHdrInfo) -> Result<Luminance, &'static str> {
    match info.coarse.and_then(|range| range.high_dynamic_range) {
        Some(true) => {}
        Some(false) => return Err("Windows has HDR off for the window's display"),
        None => return Err("DXGI did not describe the window's display"),
    }
    let reading = info.luminance.unwrap_or_default();
    let usable = |nits: Option<f32>| nits.filter(|nits| nits.is_finite() && *nits > 0.0);
    let known_white = usable(reading.sdr_white_nits);
    let white = known_white.unwrap_or(DEFAULT_WHITE_NITS);
    let known_peak = usable(reading.max_nits).filter(|peak| *peak > white);
    Ok(Luminance {
        peak: known_peak.unwrap_or(white * DEFAULT_HEADROOM),
        white,
        defaulted: match (known_white, known_peak) {
            (Some(_), Some(_)) => None,
            (Some(_), None) => Some("peak luminance (missing, or not above SDR white)"),
            (None, Some(_)) => Some("SDR white level (missing)"),
            (None, None) => Some("SDR white level (missing) and peak luminance (missing, or not above it)"),
        },
    })
}
