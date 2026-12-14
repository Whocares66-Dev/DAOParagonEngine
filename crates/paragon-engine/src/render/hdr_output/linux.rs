use super::{DisplayHdrCapabilities, HdrBackend};

/// A Wayland compositor may advertise VK_COLOR_SPACE_EXTENDED_SRGB_LINEAR_EXT on
/// an SDR monitor. Require live headroom too. wgpu 30 currently leaves it unknown
/// on Linux, so there is no guessed peak based solely on a Vulkan format.
pub(super) fn detect(info: wgpu::DisplayHdrInfo) -> DisplayHdrCapabilities {
    DisplayHdrCapabilities::from_headroom(HdrBackend::Wayland, info)
}

#[cfg(target_os = "linux")]
pub(super) fn wayland_vulkan(handle: &bevy::window::RawHandleWrapper, adapter: &wgpu::Adapter) -> bool {
    matches!(handle.get_window_handle(), wgpu::rwh::RawWindowHandle::Wayland(_))
        && adapter.get_info().backend == wgpu::Backend::Vulkan
}
