//! Window HDR is independent of the camera's float working buffers. Grade, movies and the
//! gamma ramp all operate in multiples of SDR white. Convert to the compositor's units once,
//! at the end of the display pass, so the UI follows the desktop white level too.
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use wgpu::{SurfaceColorSpace, SurfaceColorSpaces, TextureFormat};

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
mod capture;
#[cfg(any(test, target_os = "linux"))]
mod linux;
#[cfg(any(test, target_os = "macos"))]
mod macos;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
mod surface;
#[cfg(any(test, target_os = "windows"))]
mod windows;

pub const MAX_HDR_HEADROOM: f32 = 4.0;
const HDR_FORMAT: TextureFormat = TextureFormat::Rgba16Float;
const SCRGB_WHITE_NITS: f32 = 80.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum HdrOutputPreference {
    #[default]
    Auto,
    Off,
}

impl HdrOutputPreference {
    pub fn parse_env(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" | "1" | "on" => Some(Self::Auto),
            "off" | "0" => Some(Self::Off),
            _ => None,
        }
    }

    pub fn from_bool(enabled: bool) -> Self {
        if enabled { Self::Auto } else { Self::Off }
    }

    pub fn is_enabled(self) -> bool {
        self == Self::Auto
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HdrBackend {
    Sdr,
    Metal,
    Dxgi,
    Wayland,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayHdrCapabilities {
    pub supported: bool,
    pub current_headroom: f32,
    pub max_headroom: f32,
    /// Nominal scRGB white for platforms that only report relative headroom.
    pub sdr_white_nits: f32,
    pub backend: HdrBackend,
}

impl DisplayHdrCapabilities {
    pub fn sdr() -> Self {
        Self {
            supported: false,
            current_headroom: 1.0,
            max_headroom: 1.0,
            sdr_white_nits: SCRGB_WHITE_NITS,
            backend: HdrBackend::Sdr,
        }
    }

    #[cfg(any(test, target_os = "macos", target_os = "linux"))]
    fn from_headroom(backend: HdrBackend, info: wgpu::DisplayHdrInfo) -> Self {
        let Some(h) = info.headroom else { return Self::sdr() };
        Self::relative(backend, h.current.unwrap_or_default(), h.potential.unwrap_or_default())
    }

    /// Normalize live and potential multipliers from a relative display API.
    pub fn relative(backend: HdrBackend, current: f32, potential: f32) -> Self {
        let current = valid_headroom(current);
        let max_headroom = valid_headroom(potential).max(current);
        Self {
            supported: max_headroom > 1.0,
            current_headroom: current,
            max_headroom,
            backend,
            ..Self::sdr()
        }
    }
}

fn valid_headroom(value: f32) -> f32 {
    if value.is_finite() { value.max(1.0) } else { 1.0 }
}

/// Read the display *hosting this window*. Call on the window thread. The adapter's
/// presentation capabilities are checked separately when the surface is created.
pub fn detect_display_hdr(info: &wgpu::DisplayHdrInfo) -> DisplayHdrCapabilities {
    #[cfg(target_os = "macos")]
    return macos::detect(info.clone());
    #[cfg(target_os = "windows")]
    return windows::detect(info.clone());
    #[cfg(target_os = "linux")]
    return linux::detect(info.clone());
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = info;
        DisplayHdrCapabilities::sdr()
    }
}

/// Why `detect_display_hdr` calls this display SDR, for the log. None when it accepts the display.
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn display_rejection(info: &wgpu::DisplayHdrInfo) -> Option<&'static str> {
    #[cfg(target_os = "windows")]
    return windows::rejection(info);
    #[cfg(not(target_os = "windows"))]
    return (!detect_display_hdr(info).supported).then_some("the display reports no HDR headroom");
}

/// Resolved once per display sample, then extracted alongside the frame it describes.
#[derive(Resource, Clone, Copy, Debug, PartialEq, ExtractResource)]
#[extract_app(RenderApp)]
pub struct HdrOutputState {
    peak: f32,
    white: f32,
    format: TextureFormat,
}

impl Default for HdrOutputState {
    fn default() -> Self {
        Self {
            peak: 1.0,
            white: 1.0,
            format: TextureFormat::Bgra8UnormSrgb,
        }
    }
}

impl HdrOutputState {
    pub fn resolve(
        preference: HdrOutputPreference,
        display: DisplayHdrCapabilities,
        caps: &wgpu::SurfaceCapabilities,
    ) -> Self {
        let peak = valid_headroom(display.current_headroom).min(MAX_HDR_HEADROOM);
        if preference == HdrOutputPreference::Auto
            && display.supported
            && peak > 1.0
            && display.sdr_white_nits.is_finite()
            && display.sdr_white_nits > 0.0
            && supports_hdr(caps)
        {
            Self {
                peak,
                white: display.sdr_white_nits / SCRGB_WHITE_NITS,
                format: HDR_FORMAT,
            }
        } else {
            Self {
                format: caps
                    .formats
                    .iter()
                    .copied()
                    .find(TextureFormat::is_srgb)
                    .unwrap_or(TextureFormat::Bgra8UnormSrgb),
                ..default()
            }
        }
    }

    pub fn is_active(self) -> bool {
        self.format == HDR_FORMAT
    }

    pub fn effective_peak(self) -> f32 {
        self.peak
    }

    /// Value of a diffuse white pixel in the final linear drawable.
    pub fn sdr_reference_white(self) -> f32 {
        self.white
    }

    pub fn surface_format(self) -> TextureFormat {
        self.format
    }

    pub fn color_space(self) -> SurfaceColorSpace {
        if self.is_active() {
            SurfaceColorSpace::ExtendedSrgbLinear
        } else {
            SurfaceColorSpace::Auto
        }
    }
}

fn supports_hdr(caps: &wgpu::SurfaceCapabilities) -> bool {
    caps.color_spaces(HDR_FORMAT)
        .contains(SurfaceColorSpaces::EXTENDED_SRGB_LINEAR)
}

/// Why a surface with these capabilities cannot carry HDR output. None when it can.
#[cfg(any(test, target_os = "macos", target_os = "windows", target_os = "linux"))]
fn surface_rejection(caps: &wgpu::SurfaceCapabilities) -> Option<&'static str> {
    if !supports_hdr(caps) {
        Some("the driver offers no Rgba16Float surface in extended linear sRGB (scRGB)")
    } else if !caps.formats.iter().any(TextureFormat::is_srgb) {
        Some("the driver offers no sRGB surface format to fall back to")
    } else if !caps.usages.contains(wgpu::TextureUsages::COPY_SRC) {
        Some("the surface cannot be copied from, which screenshots need")
    } else {
        None
    }
}

pub(crate) struct HdrOutputPlugin;

impl Plugin for HdrOutputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HdrOutputState>()
            .add_plugins(ExtractResourcePlugin::<HdrOutputState>::default());
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        app.add_plugins(surface::SurfacePlugin);
    }
}

#[cfg(target_os = "macos")]
const POLL_INTERVAL: std::time::Duration = std::time::Duration::ZERO;
#[cfg(any(target_os = "windows", target_os = "linux"))]
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);

#[cfg(test)]
pub(super) mod tests;
