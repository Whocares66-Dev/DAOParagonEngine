use super::{DisplayHdrCapabilities, HdrBackend};

/// wgpu's shared DXGI source (DX12 and Vulkan) resolves the HWND's monitor, checks
/// IDXGIOutput6::GetDesc1 for RGB_FULL_G2084_NONE_P2020 or RGB_FULL_G10_NONE_P709,
/// and reads DISPLAYCONFIG_SDR_WHITE_LEVEL. ExtendedSrgbLinear selects scRGB
/// (DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709) on the DX12 swapchain.
pub(super) fn detect(info: wgpu::DisplayHdrInfo) -> DisplayHdrCapabilities {
    let Some(luminance) = info.luminance else {
        return DisplayHdrCapabilities::sdr();
    };
    let (Some(max), Some(white)) = (luminance.max_nits, luminance.sdr_white_nits) else {
        return DisplayHdrCapabilities::sdr();
    };
    if info.coarse.and_then(|range| range.high_dynamic_range) != Some(true)
        || !white.is_finite()
        || white <= 0.0
        || !max.is_finite()
        || max <= white
    {
        return DisplayHdrCapabilities::sdr();
    }
    let ratio = max / white;
    DisplayHdrCapabilities {
        sdr_white_nits: white,
        ..DisplayHdrCapabilities::relative(HdrBackend::Dxgi, ratio, ratio)
    }
}
