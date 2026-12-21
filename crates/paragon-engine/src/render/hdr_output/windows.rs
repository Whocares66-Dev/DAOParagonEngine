use super::{DisplayHdrCapabilities, HdrBackend};

/// wgpu's shared DXGI source (DX12 and Vulkan) resolves the HWND's monitor, checks
/// IDXGIOutput6::GetDesc1 for RGB_FULL_G2084_NONE_P2020 or RGB_FULL_G10_NONE_P709,
/// and reads DISPLAYCONFIG_SDR_WHITE_LEVEL. ExtendedSrgbLinear selects scRGB
/// (DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709) on the DX12 swapchain.
pub(super) fn detect(info: wgpu::DisplayHdrInfo) -> DisplayHdrCapabilities {
    let Ok((max, white)) = usable_luminance(&info) else {
        return DisplayHdrCapabilities::sdr();
    };
    let ratio = max / white;
    DisplayHdrCapabilities {
        sdr_white_nits: white,
        ..DisplayHdrCapabilities::relative(HdrBackend::Dxgi, ratio, ratio)
    }
}

/// Why `detect` calls this display SDR, for the log. None when it accepts the display.
pub(super) fn rejection(info: &wgpu::DisplayHdrInfo) -> Option<&'static str> {
    usable_luminance(info).err()
}

/// The display's peak and the desktop's SDR white, in nits, or why the display cannot be used for HDR.
fn usable_luminance(info: &wgpu::DisplayHdrInfo) -> Result<(f32, f32), &'static str> {
    match info.coarse.and_then(|range| range.high_dynamic_range) {
        Some(true) => {}
        Some(false) => return Err("Windows has HDR off for the window's display"),
        None => return Err("DXGI did not describe the window's display"),
    }
    let luminance = info.luminance.ok_or("DXGI did not report the display's luminance")?;
    let max = luminance
        .max_nits
        .filter(|nits| nits.is_finite())
        .ok_or("the display's peak luminance is unknown")?;
    let white = luminance
        .sdr_white_nits
        .filter(|nits| nits.is_finite() && *nits > 0.0)
        .ok_or("the desktop's SDR white level is unknown")?;
    if max <= white {
        return Err("the display's peak luminance is not above the desktop's SDR white level");
    }
    Ok((max, white))
}
