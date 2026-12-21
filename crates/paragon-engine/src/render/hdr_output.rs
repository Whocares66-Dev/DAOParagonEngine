//! Window HDR is independent of the camera's float working buffers. Grade, movies and the
//! gamma ramp all operate in multiples of SDR white. Convert to the compositor's units once,
//! at the end of the display pass, so the UI follows the desktop white level too.
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use wgpu::{SurfaceColorSpace, SurfaceColorSpaces, TextureFormat};

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
mod capture;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
mod hdr10;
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
const HDR10_FORMAT: TextureFormat = TextureFormat::Rgb10a2Unorm;
const SCRGB_WHITE_NITS: f32 = 80.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum HdrOutputPreference {
    #[default]
    Auto,
    /// Auto, with the HDR10 swapchain used even where the driver offers scRGB, to test it (`PARAGON_HDR_OUTPUT=hdr10`).
    Hdr10,
    Off,
}

impl HdrOutputPreference {
    pub fn parse_env(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" | "1" | "on" => Some(Self::Auto),
            "hdr10" => Some(Self::Hdr10),
            "off" | "0" => Some(Self::Off),
            _ => None,
        }
    }

    pub fn from_bool(enabled: bool) -> Self {
        if enabled { Self::Auto } else { Self::Off }
    }

    pub fn is_enabled(self) -> bool {
        self != Self::Off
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

/// What `detect_display_hdr` made of this reading, for the log: why it calls the display SDR, or which default it
/// gave an HDR one.
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn display_verdict(info: &wgpu::DisplayHdrInfo) -> Result<Option<&'static str>, &'static str> {
    #[cfg(target_os = "windows")]
    return windows::luminance(info).map(|luminance| luminance.defaulted);
    #[cfg(not(target_os = "windows"))]
    return if detect_display_hdr(info).supported {
        Ok(None)
    } else {
        Err("the display reports no HDR headroom")
    };
}

/// Resolved once per display sample, then extracted alongside the frame it describes.
#[derive(Resource, Clone, Copy, Debug, PartialEq, ExtractResource)]
#[extract_app(RenderApp)]
pub struct HdrOutputState {
    peak: f32,
    white: f32,
    format: TextureFormat,
    encoding: HdrEncoding,
}

impl Default for HdrOutputState {
    fn default() -> Self {
        Self {
            peak: 1.0,
            white: 1.0,
            format: TextureFormat::Bgra8UnormSrgb,
            encoding: HdrEncoding::ScRgb,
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
        if let Some(encoding) = hdr_encoding(caps, preference)
            && display.supported
            && peak > 1.0
            && display.sdr_white_nits.is_finite()
            && display.sdr_white_nits > 0.0
        {
            Self {
                peak,
                white: display.sdr_white_nits / SCRGB_WHITE_NITS,
                format: HDR_FORMAT,
                encoding,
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

    /// What the cameras draw the window's frame in. HDR is always linear scRGB here, whatever the swapchain holds.
    pub fn surface_format(self) -> TextureFormat {
        self.format
    }

    /// The swapchain's own format and color space.
    pub fn swapchain(self) -> (TextureFormat, SurfaceColorSpace) {
        match self.encoding {
            _ if !self.is_active() => (self.format, SurfaceColorSpace::Auto),
            HdrEncoding::ScRgb => (HDR_FORMAT, SurfaceColorSpace::ExtendedSrgbLinear),
            HdrEncoding::Hdr10 => (HDR10_FORMAT, SurfaceColorSpace::Bt2100Pq),
        }
    }
}

/// How the swapchain carries HDR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HdrEncoding {
    /// Linear light in BT.709 primaries, 1.0 being 80 nits. The frame as it is drawn.
    ScRgb,
    /// BT.2020 primaries and the PQ curve in 10 bits, which hdr10.rs encodes the frame to.
    Hdr10,
}

/// The encoding this surface takes. scRGB first, needing no conversion.
fn hdr_encoding(caps: &wgpu::SurfaceCapabilities, preference: HdrOutputPreference) -> Option<HdrEncoding> {
    let scrgb = caps
        .color_spaces(HDR_FORMAT)
        .contains(SurfaceColorSpaces::EXTENDED_SRGB_LINEAR)
        .then_some(HdrEncoding::ScRgb);
    let hdr10 = caps
        .color_spaces(HDR10_FORMAT)
        .contains(SurfaceColorSpaces::BT2100_PQ)
        .then_some(HdrEncoding::Hdr10);
    match preference {
        HdrOutputPreference::Off => None,
        HdrOutputPreference::Auto => scrgb.or(hdr10),
        HdrOutputPreference::Hdr10 => hdr10.or(scrgb),
    }
}

/// Why a surface with these capabilities cannot carry HDR output now. None when it can.
#[cfg(any(test, target_os = "macos", target_os = "windows", target_os = "linux"))]
fn surface_rejection(caps: &wgpu::SurfaceCapabilities) -> Option<&'static str> {
    presentation_rejection(caps).or_else(|| {
        hdr_encoding(caps, HdrOutputPreference::Auto)
            .is_none()
            .then_some("the driver offers neither scRGB (Rgba16Float) nor HDR10 (Rgb10a2Unorm)")
    })
}

/// Why `surface.rs` cannot present to such a surface at all, in HDR or SDR. None when it can.
#[cfg(any(test, target_os = "macos", target_os = "windows", target_os = "linux"))]
fn presentation_rejection(caps: &wgpu::SurfaceCapabilities) -> Option<&'static str> {
    if !caps.formats.iter().any(TextureFormat::is_srgb) {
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
