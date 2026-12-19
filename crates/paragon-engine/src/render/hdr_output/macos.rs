use super::{DisplayHdrCapabilities, HdrBackend};

/// wgpu Metal follows CAMetalLayer -> NSWindow.screen on each main-thread query and reads
/// maximumExtendedDynamicRangeColorComponentValue and its maximumPotential counterpart.
pub(super) fn detect(info: wgpu::DisplayHdrInfo) -> DisplayHdrCapabilities {
    DisplayHdrCapabilities::from_headroom(HdrBackend::Metal, info)
}

#[cfg(target_os = "macos")]
pub(super) fn attach(surface: &wgpu::Surface<'_>, request: bool) {
    use objc2_core_graphics::CGColorSpace;
    // SAFETY: borrow the layer under wgpu-hal's lock on the main thread. wgpu sets
    // kCGColorSpaceExtendedLinearSRGB and the EDR flag for ExtendedSrgbLinear.
    if let Some(metal) = unsafe { surface.as_hal::<wgpu::hal::api::Metal>() } {
        let layer = metal.render_layer().lock();
        // A capable screen may initially report 1 until a visible layer requests EDR.
        // Keep the normal sRGB drawable during adaptation. Off cancels this request.
        if layer.wantsExtendedDynamicRangeContent() != request {
            layer.setWantsExtendedDynamicRangeContent(request);
        }
        let space = layer.colorspace().and_then(|s| CGColorSpace::name(Some(&s)));
        let drawable = layer.drawableSize();
        bevy::log::info!(
            "HDR CAMetalLayer drawable={}x{} pixelFormat={} colorSpace={} wantsEDR={}",
            drawable.width,
            drawable.height,
            layer.pixelFormat().0,
            space
                .as_deref()
                .map_or_else(|| "default".to_owned(), ToString::to_string),
            layer.wantsExtendedDynamicRangeContent()
        );
    }
}
