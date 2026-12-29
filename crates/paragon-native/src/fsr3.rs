//! Safe Rust bindings to AMD FidelityFX FSR 3.1.4 Upscaler (Vulkan backend) via `native/fsr3.cpp`.

use crate::{Error, Result};
use std::ffi::{CStr, c_char, c_int, c_void};

#[repr(C)]
struct DlFsr3 {
    _private: [u8; 0],
}

/// Quality preset matching `FfxFsr3UpscalerQualityMode` / `dl_fsr3_quality_mode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Fsr3QualityMode {
    /// 1.0x per axis (100% native resolution temporal anti-aliasing).
    NativeAa = 0,
    /// 1.5x per axis (~67% render resolution).
    Quality = 1,
    /// 1.7x per axis (~59% render resolution).
    Balanced = 2,
    /// 2.0x per axis (50% render resolution).
    Performance = 3,
    /// 3.0x per axis (~33% render resolution).
    UltraPerformance = 4,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Fsr3CreateDesc {
    pub vk_device: u64,
    pub vk_physical_device: u64,
    pub vk_get_device_proc_addr: *mut c_void,
    pub max_render_width: u32,
    pub max_render_height: u32,
    pub max_upscale_width: u32,
    pub max_upscale_height: u32,
    pub enable_hdr: i32,
    pub depth_inverted: i32,
    pub depth_infinite: i32,
    pub auto_exposure: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Fsr3ImageDesc {
    pub vk_image: u64,
    pub vk_format: u32,
    pub width: u32,
    pub height: u32,
    pub mip_levels: u32,
    pub is_depth: i32,
    pub is_uav: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Fsr3DispatchDesc {
    pub vk_command_buffer: u64,
    pub color: Fsr3ImageDesc,
    pub depth: Fsr3ImageDesc,
    pub motion_vectors: Fsr3ImageDesc,
    pub output: Fsr3ImageDesc,
    pub render_width: u32,
    pub render_height: u32,
    pub upscale_width: u32,
    pub upscale_height: u32,
    pub jitter_x: f32,
    pub jitter_y: f32,
    pub motion_vector_scale_x: f32,
    pub motion_vector_scale_y: f32,
    pub frame_time_delta_ms: f32,
    pub camera_near: f32,
    pub camera_far: f32,
    pub camera_fov_y_radians: f32,
    pub pre_exposure: f32,
    pub enable_sharpening: i32,
    pub sharpness: f32,
    pub reset: i32,
}

unsafe extern "C" {
    fn dl_fsr3_is_compiled() -> c_int;
    fn dl_fsr3_last_error() -> *const c_char;
    fn dl_fsr3_get_render_resolution(
        display_width: u32,
        display_height: u32,
        quality_mode: u32,
        out_render_width: *mut u32,
        out_render_height: *mut u32,
    );
    fn dl_fsr3_get_jitter_phase_count(render_width: i32, display_width: i32) -> i32;
    fn dl_fsr3_get_jitter_offset(index: i32, phase_count: i32, out_x: *mut f32, out_y: *mut f32);
    fn dl_fsr3_create(desc: *const Fsr3CreateDesc) -> *mut DlFsr3;
    fn dl_fsr3_destroy(ctx: *mut DlFsr3);
    fn dl_fsr3_dispatch(ctx: *mut DlFsr3, desc: *const Fsr3DispatchDesc) -> c_int;
}

fn last_error(default: &str) -> Error {
    let ptr = unsafe { dl_fsr3_last_error() };
    if ptr.is_null() {
        return Error(default.to_owned());
    }
    let msg = unsafe { CStr::from_ptr(ptr) }.to_string_lossy();
    if msg.is_empty() {
        Error(default.to_owned())
    } else {
        Error(msg.into_owned())
    }
}

/// Returns `true` when the native FidelityFX FSR 3.1.4 Vulkan backend was compiled into this binary.
pub fn fsr3_is_compiled() -> bool {
    unsafe { dl_fsr3_is_compiled() != 0 }
}

/// Computes AMD's recommended internal render resolution `(width, height)` for `display_size` and `mode`.
pub fn fsr3_render_resolution(display_width: u32, display_height: u32, mode: Fsr3QualityMode) -> (u32, u32) {
    let mut rw = 0u32;
    let mut rh = 0u32;
    unsafe {
        dl_fsr3_get_render_resolution(display_width, display_height, mode as u32, &mut rw, &mut rh);
    }
    (rw.max(1), rh.max(1))
}

/// Computes AMD's recommended Halton jitter phase count for `render_width` -> `display_width`.
pub fn fsr3_jitter_phase_count(render_width: u32, display_width: u32) -> i32 {
    unsafe { dl_fsr3_get_jitter_phase_count(render_width as i32, display_width as i32) }.max(1)
}

/// Computes the Halton jitter offset `(x, y)` in `[-0.5, 0.5]` pixels for `index` within `phase_count`.
pub fn fsr3_jitter_offset(index: i32, phase_count: i32) -> (f32, f32) {
    let mut x = 0.0f32;
    let mut y = 0.0f32;
    unsafe {
        dl_fsr3_get_jitter_offset(index, phase_count, &mut x, &mut y);
    }
    (x, y)
}

/// Computes AMD's recommended texture mip LOD bias for `render_width` -> `display_width`.
///
/// Matches the FidelityFX FSR 3.1 programming guide: `log2(render_width / display_width) - 1.0`.
pub fn fsr3_mip_bias(render_width: u32, display_width: u32) -> f32 {
    let ratio = (render_width.max(1) as f32) / (display_width.max(1) as f32);
    ratio.log2() - 1.0
}

/// Owns a native FidelityFX FSR 3.1.4 Vulkan upscaler context (`FfxFsr3UpscalerContext`).
pub struct Fsr3Context {
    raw: *mut DlFsr3,
}

// SAFETY: Access is serialized by external synchronization (Mutex in Bevy's render world);
// the underlying Vulkan handles and FfxFsr3UpscalerContext have no thread-local affinity.
unsafe impl Send for Fsr3Context {}

impl Fsr3Context {
    /// Creates an FSR 3.1.4 Vulkan upscaler context bound to the caller's Vulkan device.
    ///
    /// # Safety
    /// `desc.vk_device`, `desc.vk_physical_device`, and `desc.vk_get_device_proc_addr` must be
    /// valid Vulkan handles/pointers that outlive the returned [`Fsr3Context`].
    pub unsafe fn create(desc: &Fsr3CreateDesc) -> Result<Self> {
        let raw = unsafe { dl_fsr3_create(desc) };
        if raw.is_null() {
            return Err(last_error("dl_fsr3_create failed"));
        }
        Ok(Self { raw })
    }

    /// Records the FSR 3.1.4 compute passes into `desc.vk_command_buffer`.
    ///
    /// # Safety
    /// `desc.vk_command_buffer` must be an actively recording Vulkan command buffer on the same
    /// device used to create this context, and all `VkImage` handles must be valid and in their
    /// expected layouts (`SHADER_READ_ONLY_OPTIMAL` for color/motion vectors,
    /// `DEPTH_STENCIL_READ_ONLY_OPTIMAL` for depth, `GENERAL` for storage output).
    pub unsafe fn dispatch(&mut self, desc: &Fsr3DispatchDesc) -> Result<()> {
        let ok = unsafe { dl_fsr3_dispatch(self.raw, desc) };
        if ok == 0 {
            return Err(last_error("dl_fsr3_dispatch failed"));
        }
        Ok(())
    }
}

impl Drop for Fsr3Context {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe { dl_fsr3_destroy(self.raw) };
            self.raw = std::ptr::null_mut();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_resolution_matches_amd_presets() {
        assert_eq!(
            fsr3_render_resolution(3840, 2160, Fsr3QualityMode::NativeAa),
            (3840, 2160)
        );
        assert_eq!(
            fsr3_render_resolution(3840, 2160, Fsr3QualityMode::Quality),
            (2560, 1440)
        );
        assert_eq!(
            fsr3_render_resolution(3840, 2160, Fsr3QualityMode::Performance),
            (1920, 1080)
        );
        assert_eq!(
            fsr3_render_resolution(3840, 2160, Fsr3QualityMode::UltraPerformance),
            (1280, 720)
        );
    }

    #[test]
    fn jitter_phase_and_offsets_stay_within_half_pixel() {
        let phases = fsr3_jitter_phase_count(1920, 3840);
        assert_eq!(phases, 32);
        for i in 0..phases {
            let (jx, jy) = fsr3_jitter_offset(i, phases);
            assert!((-0.5..=0.5).contains(&jx), "jx out of range: {jx}");
            assert!((-0.5..=0.5).contains(&jy), "jy out of range: {jy}");
        }
    }

    #[test]
    fn mip_bias_matches_fsr3_formula() {
        assert!((fsr3_mip_bias(3840, 3840) - (-1.0)).abs() < 1e-5);
        assert!((fsr3_mip_bias(1920, 3840) - (-2.0)).abs() < 1e-5);
    }

    #[cfg(windows)]
    #[test]
    fn windows_with_vulkan_sdk_compiles_fsr3() {
        if std::env::var_os("VULKAN_SDK").is_some() {
            assert!(fsr3_is_compiled(), "expected PARAGON_HAS_FSR3=1 when VULKAN_SDK is set");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_with_vulkan_and_glslang_compiles_fsr3() {
        let has_vulkan_h = std::env::var_os("VULKAN_SDK")
            .is_some_and(|sdk| std::path::PathBuf::from(sdk).join("include/vulkan/vulkan.h").is_file())
            || std::path::Path::new("/usr/include/vulkan/vulkan.h").is_file()
            || std::path::Path::new("/usr/local/include/vulkan/vulkan.h").is_file();
        let has_glslang = std::env::var_os("PATH").is_some_and(|paths| {
            std::env::split_paths(&paths)
                .any(|dir| dir.join("glslangValidator").is_file() || dir.join("glslang").is_file())
        });
        if has_vulkan_h && has_glslang {
            assert!(
                fsr3_is_compiled(),
                "expected PARAGON_HAS_FSR3=1 when Vulkan headers and glslangValidator are installed"
            );
        }
    }
}
