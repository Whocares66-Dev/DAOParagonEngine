use super::{DisplayHdrCapabilities, HdrBackend};

/// wgpu Metal follows CAMetalLayer -> NSWindow.screen on each main-thread query and reads
/// maximumExtendedDynamicRangeColorComponentValue and its maximumPotential counterpart.
pub(super) fn detect(info: wgpu::DisplayHdrInfo) -> DisplayHdrCapabilities {
    DisplayHdrCapabilities::from_headroom(HdrBackend::Metal, info)
}

#[cfg(target_os = "macos")]
pub(super) fn with_transaction<R>(f: impl FnOnce() -> R) -> R {
    objc2::rc::autoreleasepool(|_| {
        objc2_quartz_core::CATransaction::begin();
        objc2_quartz_core::CATransaction::setDisableActions(true);
        let result = f();
        objc2_quartz_core::CATransaction::commit();
        // Safeguard: threads without a CFRunLoop never commit implicit Core Animation transactions
        // unless flushed explicitly.
        if objc2::MainThreadMarker::new().is_none() {
            objc2_quartz_core::CATransaction::flush();
        }
        result
    })
}

#[cfg(target_os = "macos")]
pub(super) fn attach(surface: &wgpu::Surface<'_>, request: bool) {
    use objc2_core_graphics::CGColorSpace;
    // SAFETY: borrow the layer under wgpu-hal's lock. Called inside `with_transaction` from
    // `ExtractSchedule` on macOS's main thread. wgpu sets kCGColorSpaceExtendedLinearSRGB and the
    // EDR flag for ExtendedSrgbLinear.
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
            "HDR CAMetalLayer pixelFormat={} colorSpace={} wantsEDR={} drawable={}x{} main_thread={}",
            layer.pixelFormat().0,
            space
                .as_deref()
                .map_or_else(|| "default".to_owned(), ToString::to_string),
            layer.wantsExtendedDynamicRangeContent(),
            drawable.width as u32,
            drawable.height as u32,
            objc2::MainThreadMarker::new().is_some(),
        );
    }
}

/// Removes a sublayer created by `raw-window-metal` from its superlayer when discarding a surface,
/// so an orphaned `CAMetalLayer` cannot remain stacked on the `NSView`.
#[cfg(target_os = "macos")]
pub(super) fn detach_sublayer(surface: &wgpu::Surface<'_>) {
    with_transaction(|| {
        if let Some(metal) = unsafe { surface.as_hal::<wgpu::hal::api::Metal>() } {
            let layer = metal.render_layer().lock();
            if layer.superlayer().is_some() {
                layer.removeFromSuperlayer();
            }
        }
    });
}
