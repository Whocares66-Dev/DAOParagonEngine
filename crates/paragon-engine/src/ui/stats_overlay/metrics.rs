//! Lightweight cross-platform OS and GPU metrics sampler for the performance stats overlay.
//!
//! Queries process RAM, device RAM, process VRAM, device VRAM, process CPU %, and system CPU %
//! directly from native OS and GPU APIs with zero background work when the overlay is disabled.

use std::time::Instant;

use bevy::render::renderer::{RenderAdapter, RenderDevice};

/// Snapshot of process and whole-device resource usage sampled while the stats overlay is visible.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct MetricsSnapshot {
    /// Current process RAM usage in bytes (non-GPU memory on unified-memory platforms).
    pub process_ram_bytes: Option<u64>,
    /// Whole-device physical RAM `(used_bytes, total_bytes)`.
    pub device_ram_bytes: Option<(u64, u64)>,
    /// Current process VRAM / GPU memory usage in bytes.
    pub process_vram_bytes: Option<u64>,
    /// Whole-device VRAM / GPU memory `(used_bytes, total_bytes)`.
    pub device_vram_bytes: Option<(u64, u64)>,
    /// Total device VRAM capacity in bytes when known even if whole-device usage is unavailable.
    pub device_vram_total_bytes: Option<u64>,
    /// Process CPU usage normalized across all logical cores (`0.0..=100.0`).
    pub process_cpu_pct: Option<f32>,
    /// Overall system CPU usage (`0.0..=100.0`).
    pub system_cpu_pct: Option<f32>,
}

/// Lightweight cross-platform GPU VRAM `(used_bytes, budget_bytes)` query used to evict cached
/// textures under OS/driver VRAM pressure before `wgpu` hits out-of-memory errors (`#657`, `#658`).
pub(crate) fn query_vram_budget(
    render_device: Option<&RenderDevice>,
    render_adapter: Option<&RenderAdapter>,
) -> Option<(u64, u64)> {
    platform::vram_budget(render_device, render_adapter)
}

/// Process and whole-device GPU memory sample.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct VramSample {
    process_used: Option<u64>,
    device_used: Option<u64>,
    device_total: Option<u64>,
}

/// Whether the active GPU's memory is dedicated discrete VRAM or unified system RAM shared with CPU/OS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GpuMemory {
    Dedicated(u64),
    Unified(u64),
}

impl std::fmt::Display for GpuMemory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        const MIB: u64 = 1024 * 1024;
        match *self {
            Self::Dedicated(bytes) => write!(f, "dedicated {} MiB", bytes / MIB),
            Self::Unified(bytes) => write!(f, "unified {} MiB", bytes / MIB),
        }
    }
}

fn is_unified_device_type(device_type: Option<wgpu::DeviceType>) -> bool {
    matches!(
        device_type,
        Some(
            wgpu::DeviceType::IntegratedGpu
                | wgpu::DeviceType::VirtualGpu
                | wgpu::DeviceType::Cpu
                | wgpu::DeviceType::Other
        )
    )
}

/// Classifies memory for the active `wgpu` adapter from its reported [`wgpu::DeviceType`],
/// active-device dedicated VRAM query, adapter shared memory, and total system RAM.
pub(crate) fn classify_gpu_memory(
    device_type: Option<wgpu::DeviceType>,
    dedicated_vram: Option<u64>,
    shared_vram: Option<u64>,
    system_ram: Option<u64>,
) -> Option<GpuMemory> {
    let unified = || system_ram.or(shared_vram).filter(|&b| b > 0).map(GpuMemory::Unified);
    if is_unified_device_type(device_type) {
        return unified();
    }
    dedicated_vram
        .filter(|&b| b > 0)
        .map(GpuMemory::Dedicated)
        .or_else(unified)
}

/// Returns the largest `DEVICE_LOCAL` heap size from `(is_device_local, size_bytes)` pairs.
///
/// Discrete GPUs without Resizable BAR expose both the full VRAM heap and a smaller 256 MiB
/// PCIe BAR heap with `DEVICE_LOCAL`; taking the maximum avoids double-counting the BAR window.
#[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
fn largest_device_local_heap(heaps: impl IntoIterator<Item = (bool, u64)>) -> Option<u64> {
    heaps
        .into_iter()
        .filter_map(|(device_local, size)| (device_local && size > 0).then_some(size))
        .max()
}

/// Selects `(process_used, budget, total)` from the primary (largest) `DEVICE_LOCAL` heap so
/// non-ReBAR GPUs do not inflate reported VRAM budget/total by adding the 256 MiB PCIe BAR heap.
#[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
fn primary_device_local_budget(heaps: impl IntoIterator<Item = (bool, u64, u64, u64)>) -> Option<(u64, u64, u64)> {
    heaps
        .into_iter()
        .filter(|&(device_local, _, _, size)| device_local && size > 0)
        .max_by_key(|&(_, _, _, size)| size)
        .map(|(_, used, budget, size)| (used, budget, size))
}

/// Queries dedicated or unified GPU memory for the active `wgpu` adapter/device (`#675`).
pub(crate) fn query_active_gpu_memory(
    render_device: Option<&RenderDevice>,
    render_adapter: Option<&RenderAdapter>,
) -> Option<GpuMemory> {
    platform::active_gpu_memory(render_device, render_adapter)
}

/// Stateful sampler that tracks previous CPU counters and optional OS GPU query handles.
pub(super) struct SystemMetricsSampler {
    prev_process_cpu: Option<(Instant, f64)>,
    prev_system_cpu: Option<(u64, u64)>,
    logical_cores: f64,
    gpu_state: platform::GpuSamplerState,
}

impl Default for SystemMetricsSampler {
    fn default() -> Self {
        let cores = std::thread::available_parallelism().map_or(1.0, |n| n.get() as f64);
        Self {
            prev_process_cpu: None,
            prev_system_cpu: None,
            logical_cores: cores.max(1.0),
            gpu_state: platform::GpuSamplerState::default(),
        }
    }
}

impl SystemMetricsSampler {
    /// Clears cached CPU baselines and releases any lazily opened GPU monitoring handles.
    pub(super) fn reset(&mut self) {
        self.prev_process_cpu = None;
        self.prev_system_cpu = None;
        self.gpu_state.reset();
    }

    /// Captures a new [`MetricsSnapshot`] at `now`.
    pub(super) fn sample(
        &mut self,
        now: Instant,
        render_device: Option<&RenderDevice>,
        render_adapter: Option<&RenderAdapter>,
    ) -> MetricsSnapshot {
        let (process_ram_bytes, vram) = platform::memory_and_vram(&mut self.gpu_state, render_device, render_adapter);
        let device_ram_bytes = platform::device_ram_bytes();
        let process_cpu_pct =
            platform::process_cpu_seconds().and_then(|cpu_secs| self.update_process_cpu(now, cpu_secs));
        let system_cpu_pct = platform::system_cpu_ticks().and_then(|ticks| self.update_system_cpu(ticks));

        let device_vram_bytes = match (vram.device_used, vram.device_total) {
            (Some(used), Some(total)) if total > 0 => Some((used, total)),
            _ => None,
        };

        MetricsSnapshot {
            process_ram_bytes,
            device_ram_bytes,
            process_vram_bytes: vram.process_used,
            device_vram_bytes,
            device_vram_total_bytes: vram.device_total.filter(|&t| t > 0),
            process_cpu_pct,
            system_cpu_pct,
        }
    }

    fn update_process_cpu(&mut self, now: Instant, cpu_secs: f64) -> Option<f32> {
        let prev = self.prev_process_cpu.replace((now, cpu_secs))?;
        let wall_secs = now.saturating_duration_since(prev.0).as_secs_f64();
        compute_process_cpu_pct(prev.1, cpu_secs, wall_secs, self.logical_cores)
    }

    fn update_system_cpu(&mut self, current: (u64, u64)) -> Option<f32> {
        let prev = self.prev_system_cpu.replace(current)?;
        compute_system_cpu_pct(prev, current)
    }
}

fn compute_process_cpu_pct(prev_cpu: f64, curr_cpu: f64, wall_secs: f64, logical_cores: f64) -> Option<f32> {
    if wall_secs <= 1e-6 || logical_cores <= 0.0 || curr_cpu < prev_cpu {
        return None;
    }
    let pct = ((curr_cpu - prev_cpu) / (wall_secs * logical_cores)) * 100.0;
    Some((pct as f32).clamp(0.0, 100.0))
}

fn compute_system_cpu_pct(prev: (u64, u64), curr: (u64, u64)) -> Option<f32> {
    let delta_total = curr.1.checked_sub(prev.1)?;
    if delta_total == 0 {
        return None;
    }
    let delta_busy = curr.0.saturating_sub(prev.0).min(delta_total);
    let pct = (delta_busy as f64 / delta_total as f64) * 100.0;
    Some((pct as f32).clamp(0.0, 100.0))
}

/// Estimates whole-device VRAM usage when only per-process usage and OS memory budget are available
/// (e.g. DXGI `Budget`/`CurrentUsage` or Vulkan `VK_EXT_memory_budget`).
///
/// `budget` includes `process_used`, so `budget.saturating_sub(process_used)` is the remaining
/// headroom available on the device, and `total - headroom` approximates total used VRAM.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn estimate_device_used_from_budget(total: u64, budget: u64, process_used: u64) -> u64 {
    let headroom = budget.saturating_sub(process_used);
    total.saturating_sub(headroom).min(total)
}

/// Parses a `drm-memory-vram:` value from a Linux `/proc/self/fdinfo/*` entry (`"<num> <unit>"`).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_drm_size_bytes(raw: &str) -> Option<u64> {
    let mut parts = raw.split_whitespace();
    let value: u64 = parts.next()?.parse().ok()?;
    let mult = match parts.next() {
        None | Some("B") => 1,
        Some("KiB") => 1024,
        Some("MiB") => 1024 * 1024,
        Some("GiB") => 1024 * 1024 * 1024,
        _ => return None,
    };
    Some(value.saturating_mul(mult))
}

/// Extracts `(drm_client_id, vram_bytes)` from the contents of one `/proc/self/fdinfo/<fd>` file.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_drm_fdinfo_vram(content: &str) -> Option<(Option<u64>, u64)> {
    let mut client_id = None;
    let mut vram_bytes = None;
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("drm-client-id:") {
            client_id = rest.trim().parse::<u64>().ok();
        } else if let Some(rest) = line.strip_prefix("drm-memory-vram:") {
            vram_bytes = parse_drm_size_bytes(rest);
        }
    }
    vram_bytes.map(|bytes| (client_id, bytes))
}

/// Parses a `0x`-prefixed or plain hexadecimal PCI ID file (e.g. `/sys/class/drm/card0/device/vendor`).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_hex_id(text: &str) -> Option<u32> {
    let trimmed = text.trim();
    let hex = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    u32::from_str_radix(hex, 16).ok()
}

/// Checks whether a Windows PDH `\GPU Adapter Memory(*)` instance name matches a DXGI adapter LUID
/// (`luid_0x{HighPart:08x}_0x{LowPart:08x}_phys_...`).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn pdh_instance_matches_luid(instance_name: &str, high_part: i32, low_part: u32) -> bool {
    let expected = format!("luid_0x{:08x}_0x{:08x}_phys", high_part as u32, low_part);
    instance_name.to_ascii_lowercase().starts_with(&expected)
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
#[derive(Clone, Copy, Debug)]
struct VulkanVramBudget {
    process_used: u64,
    budget: u64,
    total: u64,
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn vulkan_device_local_vram(render_device: &RenderDevice) -> Option<u64> {
    use ash::vk;

    // SAFETY: `wgpu_device().as_hal::<Vulkan>()` returns `None` when another backend is active.
    let hal_dev = unsafe { render_device.wgpu_device().as_hal::<wgpu_hal::api::Vulkan>() }?;
    // SAFETY: `raw_physical_device()` is valid for the lifetime of `shared_instance()`.
    let memory = unsafe {
        hal_dev
            .shared_instance()
            .raw_instance()
            .get_physical_device_memory_properties(hal_dev.raw_physical_device())
    };
    let heap_count = (memory.memory_heap_count as usize).min(vk::MAX_MEMORY_HEAPS);
    largest_device_local_heap(
        memory.memory_heaps[..heap_count]
            .iter()
            .map(|heap| (heap.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL), heap.size)),
    )
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn vulkan_vram_budget(render_device: &RenderDevice) -> Option<VulkanVramBudget> {
    use ash::vk;

    // SAFETY: `wgpu_device().as_hal::<Vulkan>()` returns `None` when another backend is active.
    let hal_dev = unsafe { render_device.wgpu_device().as_hal::<wgpu_hal::api::Vulkan>() }?;
    if !hal_dev
        .enabled_device_extensions()
        .contains(&ash::ext::memory_budget::NAME)
    {
        return None;
    }
    let shared_instance = hal_dev.shared_instance();
    if shared_instance.instance_api_version() < vk::API_VERSION_1_1 {
        return None;
    }

    let mut budget_props = vk::PhysicalDeviceMemoryBudgetPropertiesEXT::default();
    let mut mem_props = vk::PhysicalDeviceMemoryProperties2::default().push_next(&mut budget_props);
    // SAFETY: `instance_api_version() >= 1.1` guarantees `get_physical_device_memory_properties2` is
    // loaded, and `VK_EXT_memory_budget` is enabled on the physical/logical device.
    unsafe {
        shared_instance
            .raw_instance()
            .get_physical_device_memory_properties2(hal_dev.raw_physical_device(), &mut mem_props);
    }
    // Copied out, which ends the borrow of `budget_props`.
    let memory = mem_props.memory_properties;

    let heap_count = (memory.memory_heap_count as usize).min(vk::MAX_MEMORY_HEAPS);
    let (process_used, budget, total) = primary_device_local_budget((0..heap_count).map(|i| {
        let heap = memory.memory_heaps[i];
        (
            heap.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL),
            budget_props.heap_usage[i],
            budget_props.heap_budget[i],
            heap.size,
        )
    }))?;
    Some(VulkanVramBudget {
        process_used,
        budget,
        total,
    })
}

#[cfg(target_os = "macos")]
mod platform {
    use std::ffi::{CStr, c_char, c_void};

    use bevy::render::renderer::{RenderAdapter, RenderDevice};
    use objc2_metal::{MTLCreateSystemDefaultDevice, MTLDevice};

    use super::{GpuMemory, VramSample, classify_gpu_memory};

    const KERN_SUCCESS: i32 = 0;
    const TASK_VM_INFO: i32 = 22;
    /// `sizeof(task_vm_info_data_t) / sizeof(natural_t)` on macOS (`#pragma pack(push, 4)` -> 372 bytes).
    const TASK_VM_INFO_COUNT: u32 = 93;
    const TASK_VM_INFO_REV1_COUNT: u32 = 38;
    const TASK_VM_INFO_GFX_LEDGER_END: u32 = 72;
    const HOST_CPU_LOAD_INFO: i32 = 3;
    const HOST_CPU_LOAD_INFO_COUNT: u32 = 4;
    const HOST_VM_INFO64: i32 = 4;
    const HOST_VM_INFO64_COUNT: u32 = 38;
    const RUSAGE_SELF: i32 = 0;

    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    const K_CF_NUMBER_SINT64_TYPE: isize = 4;

    #[derive(Default)]
    pub(super) struct GpuSamplerState {
        cached_default_device: Option<(u64, u64)>,
    }

    impl GpuSamplerState {
        pub(super) fn reset(&mut self) {
            self.cached_default_device = None;
        }
    }

    #[repr(C, align(8))]
    struct VmStats64([u32; HOST_VM_INFO64_COUNT as usize]);

    #[repr(C)]
    struct Timeval {
        tv_sec: i64,
        tv_usec: i32,
    }

    #[repr(C)]
    struct Rusage {
        ru_utime: Timeval,
        ru_stime: Timeval,
        _rest: [i64; 14],
    }

    unsafe extern "C" {
        static mach_task_self_: u32;
        fn mach_host_self() -> u32;
        fn mach_port_deallocate(task: u32, name: u32) -> i32;
        fn host_page_size(host: u32, out_page_size: *mut usize) -> i32;
        fn task_info(target_task: u32, flavor: i32, task_info_out: *mut i32, task_info_out_cnt: *mut u32) -> i32;
        fn host_statistics(host: u32, flavor: i32, host_info_out: *mut i32, host_info_out_cnt: *mut u32) -> i32;
        fn host_statistics64(host: u32, flavor: i32, host_info_out: *mut i32, host_info_out_cnt: *mut u32) -> i32;
        fn getrusage(who: i32, usage: *mut Rusage) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *const c_void);
        fn CFGetTypeID(cf: *const c_void) -> usize;
        fn CFDictionaryGetTypeID() -> usize;
        fn CFNumberGetTypeID() -> usize;
        fn CFStringCreateWithCString(alloc: *const c_void, c_str: *const c_char, encoding: u32) -> *const c_void;
        fn CFDictionaryGetValue(the_dict: *const c_void, key: *const c_void) -> *const c_void;
        fn CFNumberGetValue(number: *const c_void, the_type: isize, value_ptr: *mut c_void) -> bool;
    }

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IORegistryEntryIDMatching(entry_id: u64) -> *mut c_void;
        fn IOServiceMatching(name: *const c_char) -> *mut c_void;
        fn IOServiceGetMatchingService(main_port: u32, matching: *mut c_void) -> u32;
        fn IORegistryEntryCreateCFProperty(
            entry: u32,
            key: *const c_void,
            allocator: *const c_void,
            options: u32,
        ) -> *const c_void;
        fn IOObjectRelease(object: u32) -> i32;
    }

    #[derive(Clone, Copy, Default)]
    struct TaskVmSnapshot {
        resident_size: u64,
        phys_footprint: u64,
        graphics_in_footprint: u64,
    }

    fn read_u64_words(words: &[u32], word_index: usize) -> u64 {
        let mut bytes = [0u8; 8];
        bytes[..4].copy_from_slice(&words[word_index].to_ne_bytes());
        bytes[4..].copy_from_slice(&words[word_index + 1].to_ne_bytes());
        u64::from_ne_bytes(bytes)
    }

    fn task_vm_snapshot() -> Option<TaskVmSnapshot> {
        let mut words = [0u32; TASK_VM_INFO_COUNT as usize];
        let mut count = TASK_VM_INFO_COUNT;
        // SAFETY: `words` is sized to `TASK_VM_INFO_COUNT` (`natural_t` words) matching macOS's
        // `#pragma pack(push, 4)` `task_vm_info_data_t` layout.
        let kr = unsafe { task_info(mach_task_self_, TASK_VM_INFO, words.as_mut_ptr().cast(), &raw mut count) };
        if kr != KERN_SUCCESS || count < 6 {
            return None;
        }
        // `resident_size` starts at byte offset 16 (word 4).
        let resident_size = read_u64_words(&words, 4);
        // `phys_footprint` (rev1) starts at byte offset 144 (word 36).
        let phys_footprint = if count >= TASK_VM_INFO_REV1_COUNT {
            read_u64_words(&words, 36)
        } else {
            0
        };
        // `ledger_tag_graphics_footprint` (byte 272, word 68) and
        // `ledger_tag_graphics_footprint_compressed` (byte 280, word 70) are signed `i64` ledger balances.
        let graphics_in_footprint = if count >= TASK_VM_INFO_GFX_LEDGER_END {
            let active = (read_u64_words(&words, 68) as i64).max(0) as u64;
            let compressed = (read_u64_words(&words, 70) as i64).max(0) as u64;
            active.saturating_add(compressed)
        } else {
            0
        };
        Some(TaskVmSnapshot {
            resident_size,
            phys_footprint,
            graphics_in_footprint,
        })
    }

    fn cf_dict_get_u64(dict: *const c_void, key: &CStr) -> Option<u64> {
        // SAFETY: `key` is a valid NUL-terminated UTF-8 string and `dict` is a valid `CFDictionaryRef`.
        unsafe {
            let cf_key = CFStringCreateWithCString(std::ptr::null(), key.as_ptr(), K_CF_STRING_ENCODING_UTF8);
            if cf_key.is_null() {
                return None;
            }
            let val = CFDictionaryGetValue(dict, cf_key);
            CFRelease(cf_key);
            if val.is_null() || CFGetTypeID(val) != CFNumberGetTypeID() {
                return None;
            }
            let mut out: i64 = 0;
            let ok = CFNumberGetValue(val, K_CF_NUMBER_SINT64_TYPE, (&raw mut out).cast());
            (ok && out >= 0).then_some(out as u64)
        }
    }

    /// Reads whole-device GPU memory `(used, optional_total)` from IOKit's `IOAccelerator`
    /// `PerformanceStatistics` dictionary.
    fn ioaccelerator_vram(registry_id: Option<u64>) -> Option<(u64, Option<u64>)> {
        // SAFETY: Matching dictionaries are consumed by `IOServiceGetMatchingService`, and both the
        // returned service port and `PerformanceStatistics` CF object are released before returning.
        unsafe {
            let mut service = 0u32;
            if let Some(id) = registry_id.filter(|&id| id != 0) {
                let matching = IORegistryEntryIDMatching(id);
                if !matching.is_null() {
                    service = IOServiceGetMatchingService(0, matching);
                }
            }
            if service == 0 {
                let matching = IOServiceMatching(c"IOAccelerator".as_ptr());
                if !matching.is_null() {
                    service = IOServiceGetMatchingService(0, matching);
                }
            }
            if service == 0 {
                return None;
            }

            let prop_key = CFStringCreateWithCString(
                std::ptr::null(),
                c"PerformanceStatistics".as_ptr(),
                K_CF_STRING_ENCODING_UTF8,
            );
            if prop_key.is_null() {
                IOObjectRelease(service);
                return None;
            }
            let stats = IORegistryEntryCreateCFProperty(service, prop_key, std::ptr::null(), 0);
            CFRelease(prop_key);
            IOObjectRelease(service);
            if stats.is_null() {
                return None;
            }

            let result = if CFGetTypeID(stats) == CFDictionaryGetTypeID() {
                if let Some(vram_used) = cf_dict_get_u64(stats, c"vramUsedBytes").filter(|&v| v > 0) {
                    let total = cf_dict_get_u64(stats, c"vramFreeBytes")
                        .map(|free| vram_used.saturating_add(free))
                        .filter(|&t| t > 0);
                    Some((vram_used, total))
                } else {
                    cf_dict_get_u64(stats, c"Alloc system memory")
                        .or_else(|| cf_dict_get_u64(stats, c"In use system memory"))
                        .map(|used| (used, None))
                }
            } else {
                None
            };
            CFRelease(stats);
            result
        }
    }

    pub(super) fn active_gpu_memory(
        render_device: Option<&RenderDevice>,
        render_adapter: Option<&RenderAdapter>,
    ) -> Option<GpuMemory> {
        let device_type = render_adapter.map(|a| a.get_info().device_type);
        let dedicated = if device_type == Some(wgpu::DeviceType::DiscreteGpu) {
            render_device.and_then(|dev| {
                // SAFETY: `as_hal::<Metal>()` returns `None` when not on the Metal backend.
                let hal_dev = unsafe { dev.wgpu_device().as_hal::<wgpu_hal::api::Metal>() }?;
                let rec_max = hal_dev.raw_device().recommendedMaxWorkingSetSize();
                (rec_max > 0).then_some(rec_max)
            })
        } else {
            None
        };
        classify_gpu_memory(device_type, dedicated, None, paragon_assets::cache::system_ram_bytes())
    }

    pub(super) fn vram_budget(
        render_device: Option<&RenderDevice>,
        _render_adapter: Option<&RenderAdapter>,
    ) -> Option<(u64, u64)> {
        let dev = render_device?;
        // SAFETY: `as_hal::<Metal>()` returns `None` when not on the Metal backend.
        let hal_dev = unsafe { dev.wgpu_device().as_hal::<wgpu_hal::api::Metal>() }?;
        let raw = hal_dev.raw_device();
        let used = raw.currentAllocatedSize() as u64;
        let budget = raw.recommendedMaxWorkingSetSize();
        (budget > 0).then_some((used, budget))
    }

    pub(super) fn memory_and_vram(
        gpu_state: &mut GpuSamplerState,
        render_device: Option<&RenderDevice>,
        _render_adapter: Option<&RenderAdapter>,
    ) -> (Option<u64>, VramSample) {
        let vm = task_vm_snapshot();

        // Active Metal device from Bevy's RenderDevice (if running with a renderer).
        let active_metal = render_device.and_then(|dev| {
            // SAFETY: `as_hal::<Metal>()` returns `None` when not on the Metal backend.
            let hal_dev = unsafe { dev.wgpu_device().as_hal::<wgpu_hal::api::Metal>() }?;
            let raw = hal_dev.raw_device();
            Some((
                raw.currentAllocatedSize() as u64,
                raw.recommendedMaxWorkingSetSize(),
                raw.registryID(),
            ))
        });

        let (mtl_process_alloc, rec_max_vram, registry_id) = if let Some((alloc, rec_max, reg_id)) = active_metal {
            (Some(alloc), (rec_max > 0).then_some(rec_max), Some(reg_id))
        } else {
            let (rec_max, reg_id) = *gpu_state.cached_default_device.get_or_insert_with(|| {
                MTLCreateSystemDefaultDevice()
                    .map_or((0, 0), |dev| (dev.recommendedMaxWorkingSetSize(), dev.registryID()))
            });
            (None, (rec_max > 0).then_some(rec_max), (reg_id != 0).then_some(reg_id))
        };

        // `ledger_tag_graphics_footprint` (+ compressed) is the exact graphics slice of `phys_footprint`.
        // Subtracting it yields non-GPU CPU RAM so `RAM + VRAM` reconciles with Activity Monitor on
        // unified-memory Macs without double-counting GPU allocations.
        let (process_ram, gfx_in_footprint) = match vm {
            Some(vm) if vm.phys_footprint > 0 => (
                Some(vm.phys_footprint.saturating_sub(vm.graphics_in_footprint)),
                vm.graphics_in_footprint,
            ),
            Some(vm) if vm.resident_size > 0 => (Some(vm.resident_size), vm.graphics_in_footprint),
            _ => (None, 0),
        };

        let process_vram = match mtl_process_alloc {
            Some(mtl_alloc) => Some(gfx_in_footprint.max(mtl_alloc)),
            None if gfx_in_footprint > 0 => Some(gfx_in_footprint),
            None => None,
        };

        let (device_used, ioaccel_total) = match ioaccelerator_vram(registry_id) {
            Some((used, total)) => (Some(used), total),
            None => (None, None),
        };
        let device_total = ioaccel_total.or(rec_max_vram);

        (
            process_ram,
            VramSample {
                process_used: process_vram,
                device_used,
                device_total,
            },
        )
    }

    pub(super) fn device_ram_bytes() -> Option<(u64, u64)> {
        let total = paragon_assets::cache::system_ram_bytes()?;
        let mut page_size: usize = 0;
        let mut stats = VmStats64([0; HOST_VM_INFO64_COUNT as usize]);
        let mut count = HOST_VM_INFO64_COUNT;
        // SAFETY: `stats` matches `vm_statistics64_data_t` (152 bytes, 8-byte aligned, 38 `natural_t` words)
        // and the temporary host port right is deallocated immediately after querying.
        let (kr_page, kr_vm) = unsafe {
            let host = mach_host_self();
            let kr_page = host_page_size(host, &raw mut page_size);
            let kr_vm = host_statistics64(host, HOST_VM_INFO64, (&raw mut stats).cast(), &raw mut count);
            mach_port_deallocate(mach_task_self_, host);
            (kr_page, kr_vm)
        };
        if kr_page != KERN_SUCCESS || kr_vm != KERN_SUCCESS || page_size == 0 {
            return None;
        }
        // Activity Monitor's "Memory Used": app (internal - purgeable) + wired + compressed pages.
        let wire_count = u64::from(stats.0[3]);
        let purgeable_count = u64::from(stats.0[22]);
        let compressor_count = u64::from(stats.0[32]);
        let internal_count = u64::from(stats.0[35]);
        let used_pages = internal_count
            .saturating_sub(purgeable_count)
            .saturating_add(wire_count)
            .saturating_add(compressor_count);
        let used = used_pages.saturating_mul(page_size as u64).min(total);
        Some((used, total))
    }

    pub(super) fn process_cpu_seconds() -> Option<f64> {
        let mut usage = Rusage {
            ru_utime: Timeval { tv_sec: 0, tv_usec: 0 },
            ru_stime: Timeval { tv_sec: 0, tv_usec: 0 },
            _rest: [0; 14],
        };
        // SAFETY: `usage` matches macOS 64-bit `struct rusage` (144 bytes).
        let rc = unsafe { getrusage(RUSAGE_SELF, &raw mut usage) };
        if rc != 0 {
            return None;
        }
        let user = usage.ru_utime.tv_sec as f64 + f64::from(usage.ru_utime.tv_usec) * 1e-6;
        let sys = usage.ru_stime.tv_sec as f64 + f64::from(usage.ru_stime.tv_usec) * 1e-6;
        Some(user + sys)
    }

    pub(super) fn system_cpu_ticks() -> Option<(u64, u64)> {
        let mut ticks = [0u32; HOST_CPU_LOAD_INFO_COUNT as usize];
        let mut count = HOST_CPU_LOAD_INFO_COUNT;
        // SAFETY: `ticks` matches `host_cpu_load_info_data_t` (4 `natural_t` counters) and the host port is freed.
        let kr = unsafe {
            let host = mach_host_self();
            let kr = host_statistics(host, HOST_CPU_LOAD_INFO, ticks.as_mut_ptr().cast(), &raw mut count);
            mach_port_deallocate(mach_task_self_, host);
            kr
        };
        if kr != KERN_SUCCESS {
            return None;
        }
        // CPU_STATE_USER = 0, CPU_STATE_SYSTEM = 1, CPU_STATE_IDLE = 2, CPU_STATE_NICE = 3.
        let busy = u64::from(ticks[0])
            .saturating_add(u64::from(ticks[1]))
            .saturating_add(u64::from(ticks[3]));
        let total = busy.saturating_add(u64::from(ticks[2]));
        Some((busy, total))
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use bevy::render::renderer::{RenderAdapter, RenderDevice};
    use windows::Win32::Foundation::LUID;
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO,
        IDXGIAdapter3, IDXGIFactory1,
    };
    use windows::Win32::System::Performance::{
        PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_LARGE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW,
        PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
    };
    use windows::core::{Interface, PCWSTR};

    use super::{
        GpuMemory, VramSample, classify_gpu_memory, estimate_device_used_from_budget, is_unified_device_type,
        pdh_instance_matches_luid, vulkan_device_local_vram, vulkan_vram_budget,
    };

    #[repr(C)]
    struct ProcessMemoryCounters {
        cb: u32,
        _page_fault_count: u32,
        _peak_working_set_size: usize,
        working_set_size: usize,
        _quota_peak_paged_pool_usage: usize,
        _quota_paged_pool_usage: usize,
        _quota_peak_non_paged_pool_usage: usize,
        _quota_non_paged_pool_usage: usize,
        _pagefile_usage: usize,
        _peak_pagefile_usage: usize,
    }

    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        _dw_memory_load: u32,
        _ull_total_phys: u64,
        ull_avail_phys: u64,
        _rest: [u64; 5],
    }

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    impl FileTime {
        fn to_u64(self) -> u64 {
            (u64::from(self.high) << 32) | u64::from(self.low)
        }
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut std::ffi::c_void,
            ppsmem_counters: *mut ProcessMemoryCounters,
            cb: u32,
        ) -> i32;
        fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
        fn GetProcessTimes(
            process: *mut std::ffi::c_void,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
    }

    /// Lazily opened Windows PDH query for whole-adapter GPU memory (`\GPU Adapter Memory(*)\Dedicated Usage`).
    struct PdhVramQuery {
        query: PDH_HQUERY,
        counter: PDH_HCOUNTER,
        dedicated: bool,
    }

    // SAFETY: `PdhVramQuery` is owned exclusively by `SystemMetricsSampler` and only accessed via `&mut self`.
    unsafe impl Send for PdhVramQuery {}
    unsafe impl Sync for PdhVramQuery {}

    impl Drop for PdhVramQuery {
        fn drop(&mut self) {
            if !self.query.is_invalid() {
                // SAFETY: `self.query` was opened by `PdhOpenQueryW` and is closed once on drop.
                unsafe {
                    let _ = PdhCloseQuery(self.query);
                }
            }
        }
    }

    impl PdhVramQuery {
        fn open(dedicated: bool) -> Option<Self> {
            let mut query = PDH_HQUERY::default();
            // SAFETY: Standard Win32 PDH query creation with null real-time data source.
            if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &raw mut query) } != 0 || query.is_invalid() {
                return None;
            }
            let path = if dedicated {
                "\\GPU Adapter Memory(*)\\Dedicated Usage\0"
            } else {
                "\\GPU Adapter Memory(*)\\Shared Usage\0"
            };
            let wide: Vec<u16> = path.encode_utf16().collect();
            let mut counter = PDH_HCOUNTER::default();
            // SAFETY: `wide` is NUL-terminated UTF-16 and `query` is an open PDH query handle.
            let status = unsafe { PdhAddEnglishCounterW(query, PCWSTR(wide.as_ptr()), 0, &raw mut counter) };
            if status != 0 || counter.is_invalid() {
                // SAFETY: Close the opened query on failure.
                unsafe {
                    let _ = PdhCloseQuery(query);
                }
                return None;
            }
            Some(Self {
                query,
                counter,
                dedicated,
            })
        }

        fn sample_for_luid(&mut self, luid: Option<LUID>) -> Option<u64> {
            // SAFETY: `self.query` and `self.counter` are live PDH handles owned by `self`.
            if unsafe { PdhCollectQueryData(self.query) } != 0 {
                return None;
            }
            let mut buf_size = 0u32;
            let mut item_count = 0u32;
            let status = unsafe {
                PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_LARGE,
                    &raw mut buf_size,
                    &raw mut item_count,
                    None,
                )
            };
            if status != PDH_MORE_DATA || buf_size == 0 || item_count == 0 {
                return None;
            }
            // Allocate 8-byte-aligned backing storage for `PDH_FMT_COUNTERVALUE_ITEM_W` array + trailing strings.
            let words = (buf_size as usize).div_ceil(std::mem::size_of::<u64>());
            let mut storage = vec![0u64; words];
            let items_ptr = storage.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            let status = unsafe {
                PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_LARGE,
                    &raw mut buf_size,
                    &raw mut item_count,
                    Some(items_ptr),
                )
            };
            if status != 0 {
                return None;
            }
            // SAFETY: PDH populated `item_count` contiguous `PDH_FMT_COUNTERVALUE_ITEM_W` items in `storage`.
            let items = unsafe { std::slice::from_raw_parts(items_ptr, item_count as usize) };
            let mut matched_sum = 0u64;
            let mut matched_any = false;
            let mut total_sum = 0u64;
            let mut any_valid = false;
            for item in items {
                if item.FmtValue.CStatus != 0 {
                    continue;
                }
                // SAFETY: Requested `PDH_FMT_LARGE` populates `Anonymous.largeValue`.
                let val = unsafe { item.FmtValue.Anonymous.largeValue };
                if val < 0 {
                    continue;
                }
                let bytes = val as u64;
                any_valid = true;
                total_sum = total_sum.saturating_add(bytes);
                if let Some(target) = luid
                    && let Ok(name) = unsafe { item.szName.to_string() }
                    && pdh_instance_matches_luid(&name, target.HighPart, target.LowPart)
                {
                    matched_sum = matched_sum.saturating_add(bytes);
                    matched_any = true;
                }
            }
            if matched_any {
                Some(matched_sum)
            } else if any_valid {
                Some(total_sum)
            } else {
                None
            }
        }
    }

    #[derive(Default)]
    pub(super) struct GpuSamplerState {
        pdh: Option<PdhVramQuery>,
        pdh_unavailable: bool,
    }

    impl GpuSamplerState {
        pub(super) fn reset(&mut self) {
            self.pdh = None;
            self.pdh_unavailable = false;
        }
    }

    struct DxgiVramInfo {
        process_used: u64,
        budget: u64,
        total: u64,
        shared: u64,
        dedicated: bool,
        matched_adapter: bool,
        luid: LUID,
    }

    fn query_dxgi_vram(render_adapter: Option<&RenderAdapter>) -> Option<DxgiVramInfo> {
        let wanted_ids = render_adapter.map(|a| {
            let info = a.get_info();
            (info.vendor, info.device)
        });
        // SAFETY: Standard DXGI factory enumeration and `IDXGIAdapter3::QueryVideoMemoryInfo`.
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
            let mut best: Option<DxgiVramInfo> = None;
            let mut index = 0u32;
            while let Ok(adapter) = factory.EnumAdapters1(index) {
                index += 1;
                let Ok(desc) = adapter.GetDesc1() else {
                    continue;
                };
                if desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                    continue;
                }
                let Ok(adapter3) = adapter.cast::<IDXGIAdapter3>() else {
                    continue;
                };
                let mut local = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                if adapter3
                    .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &raw mut local)
                    .is_err()
                {
                    continue;
                }
                let dedicated = desc.DedicatedVideoMemory > 0;
                let total = if dedicated {
                    desc.DedicatedVideoMemory as u64
                } else {
                    (desc.SharedSystemMemory as u64).max(local.Budget)
                };
                let exact_match = wanted_ids.is_some_and(|(v, d)| desc.VendorId == v && desc.DeviceId == d);
                let candidate = DxgiVramInfo {
                    process_used: local.CurrentUsage,
                    budget: local.Budget,
                    total,
                    shared: desc.SharedSystemMemory as u64,
                    dedicated,
                    matched_adapter: exact_match,
                    luid: desc.AdapterLuid,
                };
                if exact_match {
                    return Some(candidate);
                }
                if best.as_ref().is_none_or(|prev| candidate.total > prev.total) {
                    best = Some(candidate);
                }
            }
            best
        }
    }

    fn process_ram_bytes() -> Option<u64> {
        let mut counters = ProcessMemoryCounters {
            cb: std::mem::size_of::<ProcessMemoryCounters>() as u32,
            _page_fault_count: 0,
            _peak_working_set_size: 0,
            working_set_size: 0,
            _quota_peak_paged_pool_usage: 0,
            _quota_paged_pool_usage: 0,
            _quota_peak_non_paged_pool_usage: 0,
            _quota_non_paged_pool_usage: 0,
            _pagefile_usage: 0,
            _peak_pagefile_usage: 0,
        };
        // SAFETY: `counters.cb` is initialized to the exact size of `PROCESS_MEMORY_COUNTERS`.
        let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &raw mut counters, counters.cb) };
        (ok != 0 && counters.working_set_size > 0).then_some(counters.working_set_size as u64)
    }

    pub(super) fn active_gpu_memory(
        render_device: Option<&RenderDevice>,
        render_adapter: Option<&RenderAdapter>,
    ) -> Option<GpuMemory> {
        let device_type = render_adapter.map(|a| a.get_info().device_type);
        let system_ram = paragon_assets::cache::system_ram_bytes();
        if is_unified_device_type(device_type) {
            return classify_gpu_memory(device_type, None, None, system_ram);
        }
        let vk_dedicated = render_device.and_then(vulkan_device_local_vram);
        let dxgi = (vk_dedicated.is_none() || render_adapter.is_none())
            .then(|| query_dxgi_vram(render_adapter))
            .flatten()
            .filter(|info| render_adapter.is_none() || info.matched_adapter);
        let dedicated = vk_dedicated.or_else(|| dxgi.as_ref().filter(|d| d.dedicated).map(|d| d.total));
        let shared = dxgi.as_ref().map(|d| d.shared);
        classify_gpu_memory(device_type, dedicated, shared, system_ram)
    }

    pub(super) fn vram_budget(
        render_device: Option<&RenderDevice>,
        render_adapter: Option<&RenderAdapter>,
    ) -> Option<(u64, u64)> {
        if let Some(vk) = render_device.and_then(vulkan_vram_budget)
            && vk.budget > 0
        {
            return Some((vk.process_used, vk.budget));
        }
        let dxgi = query_dxgi_vram(render_adapter)?;
        (dxgi.budget > 0).then_some((dxgi.process_used, dxgi.budget))
    }

    pub(super) fn memory_and_vram(
        gpu_state: &mut GpuSamplerState,
        render_device: Option<&RenderDevice>,
        render_adapter: Option<&RenderAdapter>,
    ) -> (Option<u64>, VramSample) {
        let process_ram = process_ram_bytes();
        let dxgi = query_dxgi_vram(render_adapter);
        let vk = render_device.and_then(vulkan_vram_budget);

        let vram = if let Some(dxgi) = dxgi {
            if !gpu_state.pdh_unavailable && gpu_state.pdh.as_ref().is_none_or(|p| p.dedicated != dxgi.dedicated) {
                gpu_state.pdh = PdhVramQuery::open(dxgi.dedicated);
                if gpu_state.pdh.is_none() {
                    gpu_state.pdh_unavailable = true;
                }
            }
            let pdh_device_used = gpu_state
                .pdh
                .as_mut()
                .and_then(|pdh| pdh.sample_for_luid(Some(dxgi.luid)));
            let device_used = pdh_device_used.or_else(|| {
                (dxgi.total > 0 && dxgi.budget > 0)
                    .then(|| estimate_device_used_from_budget(dxgi.total, dxgi.budget, dxgi.process_used))
            });
            VramSample {
                process_used: Some(dxgi.process_used),
                device_used,
                device_total: (dxgi.total > 0).then_some(dxgi.total),
            }
        } else if let Some(vk) = vk {
            VramSample {
                process_used: Some(vk.process_used),
                device_used: Some(estimate_device_used_from_budget(vk.total, vk.budget, vk.process_used)),
                device_total: Some(vk.total),
            }
        } else {
            VramSample::default()
        };

        (process_ram, vram)
    }

    pub(super) fn device_ram_bytes() -> Option<(u64, u64)> {
        let total = paragon_assets::cache::system_ram_bytes()?;
        let mut status = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            _dw_memory_load: 0,
            _ull_total_phys: 0,
            ull_avail_phys: 0,
            _rest: [0; 5],
        };
        // SAFETY: `status.dw_length` is initialized to the exact size of `MEMORYSTATUSEX`.
        let ok = unsafe { GlobalMemoryStatusEx(&raw mut status) };
        if ok == 0 {
            return None;
        }
        let used = total.saturating_sub(status.ull_avail_phys);
        Some((used, total))
    }

    pub(super) fn process_cpu_seconds() -> Option<f64> {
        let (mut creation, mut exit, mut kernel, mut user) = (
            FileTime::default(),
            FileTime::default(),
            FileTime::default(),
            FileTime::default(),
        );
        // SAFETY: All four output `FILETIME` pointers are valid stack locals.
        let ok = unsafe {
            GetProcessTimes(
                GetCurrentProcess(),
                &raw mut creation,
                &raw mut exit,
                &raw mut kernel,
                &raw mut user,
            )
        };
        if ok == 0 {
            return None;
        }
        let ticks_100ns = kernel.to_u64().saturating_add(user.to_u64());
        Some(ticks_100ns as f64 * 1e-7)
    }

    pub(super) fn system_cpu_ticks() -> Option<(u64, u64)> {
        let (mut idle, mut kernel, mut user) = (FileTime::default(), FileTime::default(), FileTime::default());
        // SAFETY: All three output `FILETIME` pointers are valid stack locals.
        let ok = unsafe { GetSystemTimes(&raw mut idle, &raw mut kernel, &raw mut user) };
        if ok == 0 {
            return None;
        }
        // On Windows `kernel` includes `idle` time.
        let total = kernel.to_u64().saturating_add(user.to_u64());
        let busy = total.saturating_sub(idle.to_u64());
        Some((busy, total))
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::collections::HashSet;
    use std::ffi::{c_char, c_int, c_void};

    use bevy::render::renderer::{RenderAdapter, RenderDevice};

    use super::{
        GpuMemory, VramSample, classify_gpu_memory, estimate_device_used_from_budget, is_unified_device_type,
        parse_drm_fdinfo_vram, parse_hex_id, vulkan_device_local_vram, vulkan_vram_budget,
    };

    const RUSAGE_SELF: i32 = 0;
    const RTLD_LAZY: c_int = 0x1;
    const RTLD_LOCAL: c_int = 0x0;
    const NVIDIA_VENDOR_ID: u32 = 0x10DE;

    #[repr(C)]
    struct Timeval {
        tv_sec: i64,
        tv_usec: i64,
    }

    #[repr(C)]
    struct Rusage {
        ru_utime: Timeval,
        ru_stime: Timeval,
        _rest: [isize; 14],
    }

    #[repr(C)]
    struct NvmlMemory {
        total: u64,
        free: u64,
        used: u64,
    }

    #[repr(C)]
    struct NvmlPciInfo {
        bus_id_legacy: [c_char; 16],
        domain: u32,
        bus: u32,
        device: u32,
        pci_device_id: u32,
        pci_sub_system_id: u32,
        bus_id: [c_char; 32],
    }

    type NvmlInitFn = unsafe extern "C" fn() -> c_int;
    type NvmlShutdownFn = unsafe extern "C" fn() -> c_int;
    type NvmlDeviceGetCountFn = unsafe extern "C" fn(*mut u32) -> c_int;
    type NvmlDeviceGetHandleByIndexFn = unsafe extern "C" fn(u32, *mut *mut c_void) -> c_int;
    type NvmlDeviceGetPciInfoFn = unsafe extern "C" fn(*mut c_void, *mut NvmlPciInfo) -> c_int;
    type NvmlDeviceGetMemoryInfoFn = unsafe extern "C" fn(*mut c_void, *mut NvmlMemory) -> c_int;

    unsafe extern "C" {
        fn getrusage(who: i32, usage: *mut Rusage) -> i32;
        fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
    }

    /// Lazily loaded NVML library handle for whole-device NVIDIA VRAM queries on Linux.
    struct NvmlLibrary {
        handle: *mut c_void,
        shutdown: NvmlShutdownFn,
        device_get_count: NvmlDeviceGetCountFn,
        device_get_handle: NvmlDeviceGetHandleByIndexFn,
        device_get_pci_info: Option<NvmlDeviceGetPciInfoFn>,
        device_get_memory_info: NvmlDeviceGetMemoryInfoFn,
    }

    // SAFETY: `NvmlLibrary` is owned exclusively by `SystemMetricsSampler` and accessed via `&mut self`.
    unsafe impl Send for NvmlLibrary {}
    unsafe impl Sync for NvmlLibrary {}

    impl Drop for NvmlLibrary {
        fn drop(&mut self) {
            // SAFETY: `handle` was opened by `dlopen` and initialized via `nvmlInit_v2`.
            unsafe {
                let _ = (self.shutdown)();
                let _ = dlclose(self.handle);
            }
        }
    }

    impl NvmlLibrary {
        fn load() -> Option<Self> {
            // SAFETY: Dynamic loading of standard NVIDIA Management Library when installed on Linux.
            unsafe {
                let handle = dlopen(c"libnvidia-ml.so.1".as_ptr(), RTLD_LAZY | RTLD_LOCAL);
                if handle.is_null() {
                    return None;
                }
                let sym = |name: &std::ffi::CStr| -> Option<*mut c_void> {
                    let p = dlsym(handle, name.as_ptr());
                    (!p.is_null()).then_some(p)
                };
                let (Some(init_p), Some(shutdown_p), Some(count_p), Some(handle_p), Some(mem_p)) = (
                    sym(c"nvmlInit_v2"),
                    sym(c"nvmlShutdown"),
                    sym(c"nvmlDeviceGetCount_v2"),
                    sym(c"nvmlDeviceGetHandleByIndex_v2"),
                    sym(c"nvmlDeviceGetMemoryInfo"),
                ) else {
                    let _ = dlclose(handle);
                    return None;
                };
                let init: NvmlInitFn = std::mem::transmute(init_p);
                if init() != 0 {
                    let _ = dlclose(handle);
                    return None;
                }
                let pci_fn = sym(c"nvmlDeviceGetPciInfo_v3")
                    .or_else(|| sym(c"nvmlDeviceGetPciInfo_v2"))
                    .map(|p| std::mem::transmute::<*mut c_void, NvmlDeviceGetPciInfoFn>(p));
                Some(Self {
                    handle,
                    shutdown: std::mem::transmute::<*mut c_void, NvmlShutdownFn>(shutdown_p),
                    device_get_count: std::mem::transmute::<*mut c_void, NvmlDeviceGetCountFn>(count_p),
                    device_get_handle: std::mem::transmute::<*mut c_void, NvmlDeviceGetHandleByIndexFn>(handle_p),
                    device_get_pci_info: pci_fn,
                    device_get_memory_info: std::mem::transmute::<*mut c_void, NvmlDeviceGetMemoryInfoFn>(mem_p),
                })
            }
        }

        fn device_vram(&self, wanted_device_id: Option<u32>) -> Option<(u64, u64)> {
            let mut count = 0u32;
            // SAFETY: Function pointers come from initialized `libnvidia-ml.so.1`.
            if unsafe { (self.device_get_count)(&raw mut count) } != 0 || count == 0 {
                return None;
            }
            let mut best: Option<(u64, u64)> = None;
            for idx in 0..count {
                let mut dev: *mut c_void = std::ptr::null_mut();
                if unsafe { (self.device_get_handle)(idx, &raw mut dev) } != 0 || dev.is_null() {
                    continue;
                }
                let mut mem = NvmlMemory {
                    total: 0,
                    free: 0,
                    used: 0,
                };
                if unsafe { (self.device_get_memory_info)(dev, &raw mut mem) } != 0 || mem.total == 0 {
                    continue;
                }
                if let (Some(target_dev), Some(get_pci)) = (wanted_device_id, self.device_get_pci_info) {
                    let mut pci = NvmlPciInfo {
                        bus_id_legacy: [0; 16],
                        domain: 0,
                        bus: 0,
                        device: 0,
                        pci_device_id: 0,
                        pci_sub_system_id: 0,
                        bus_id: [0; 32],
                    };
                    if unsafe { get_pci(dev, &raw mut pci) } == 0 {
                        // NVML packs `(device_id << 16) | vendor_id` into `pciDeviceId`.
                        let pci_dev = (pci.pci_device_id >> 16) & 0xFFFF;
                        if pci_dev == target_dev {
                            return Some((mem.used, mem.total));
                        }
                    }
                }
                if best.is_none_or(|(_, prev_total)| mem.total > prev_total) {
                    best = Some((mem.used, mem.total));
                }
            }
            best
        }
    }

    #[derive(Default)]
    pub(super) struct GpuSamplerState {
        nvml: Option<NvmlLibrary>,
        nvml_unavailable: bool,
    }

    impl GpuSamplerState {
        pub(super) fn reset(&mut self) {
            self.nvml = None;
            self.nvml_unavailable = false;
        }
    }

    fn process_ram_bytes() -> Option<u64> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
                return (kb > 0).then_some(kb.saturating_mul(1024));
            }
        }
        None
    }

    fn fdinfo_process_vram() -> Option<u64> {
        let entries = std::fs::read_dir("/proc/self/fdinfo").ok()?;
        let mut seen_clients = HashSet::new();
        let mut total = 0u64;
        let mut found = false;
        for entry in entries.flatten() {
            let Ok(content) = std::fs::read_to_string(entry.path()) else {
                continue;
            };
            let Some((client_id, bytes)) = parse_drm_fdinfo_vram(&content) else {
                continue;
            };
            if let Some(id) = client_id
                && !seen_clients.insert(id)
            {
                continue;
            }
            total = total.saturating_add(bytes);
            found = true;
        }
        found.then_some(total)
    }

    /// Reads whole-device VRAM `(used, total)` from Linux DRM sysfs (`amdgpu`, etc.).
    fn sysfs_device_vram(wanted_ids: Option<(u32, u32)>, exact_only: bool) -> Option<(u64, u64)> {
        let entries = std::fs::read_dir("/sys/class/drm").ok()?;
        let mut best: Option<(u64, u64)> = None;
        for entry in entries.flatten() {
            let dev_dir = entry.path().join("device");
            let Ok(total_text) = std::fs::read_to_string(dev_dir.join("mem_info_vram_total")) else {
                continue;
            };
            let Ok(used_text) = std::fs::read_to_string(dev_dir.join("mem_info_vram_used")) else {
                continue;
            };
            let (Ok(total), Ok(used)) = (total_text.trim().parse::<u64>(), used_text.trim().parse::<u64>()) else {
                continue;
            };
            if total == 0 {
                continue;
            }
            if let Some((want_vendor, want_device)) = wanted_ids {
                let vendor = std::fs::read_to_string(dev_dir.join("vendor"))
                    .ok()
                    .and_then(|s| parse_hex_id(&s));
                let device = std::fs::read_to_string(dev_dir.join("device"))
                    .ok()
                    .and_then(|s| parse_hex_id(&s));
                if vendor == Some(want_vendor) && device == Some(want_device) {
                    return Some((used, total));
                }
            }
            if !exact_only && best.is_none_or(|(_, prev_total)| total > prev_total) {
                best = Some((used, total));
            }
        }
        best
    }

    pub(super) fn active_gpu_memory(
        render_device: Option<&RenderDevice>,
        render_adapter: Option<&RenderAdapter>,
    ) -> Option<GpuMemory> {
        let info = render_adapter.map(|a| a.get_info());
        let device_type = info.as_ref().map(|i| i.device_type);
        let system_ram = paragon_assets::cache::system_ram_bytes();
        if is_unified_device_type(device_type) {
            return classify_gpu_memory(device_type, None, None, system_ram);
        }
        let wanted_ids = info.as_ref().map(|i| (i.vendor, i.device));
        let dedicated = render_device
            .and_then(vulkan_device_local_vram)
            .or_else(|| sysfs_device_vram(wanted_ids, wanted_ids.is_some()).map(|(_, total)| total));
        classify_gpu_memory(device_type, dedicated, None, system_ram)
    }

    pub(super) fn vram_budget(
        render_device: Option<&RenderDevice>,
        render_adapter: Option<&RenderAdapter>,
    ) -> Option<(u64, u64)> {
        if let Some(vk) = render_device.and_then(vulkan_vram_budget)
            && vk.budget > 0
        {
            return Some((vk.process_used, vk.budget));
        }
        let wanted_ids = render_adapter.map(|a| {
            let info = a.get_info();
            (info.vendor, info.device)
        });
        sysfs_device_vram(wanted_ids, false)
    }

    pub(super) fn memory_and_vram(
        gpu_state: &mut GpuSamplerState,
        render_device: Option<&RenderDevice>,
        render_adapter: Option<&RenderAdapter>,
    ) -> (Option<u64>, VramSample) {
        let process_ram = process_ram_bytes();
        let wanted_ids = render_adapter.map(|a| {
            let info = a.get_info();
            (info.vendor, info.device)
        });
        let vk = render_device.and_then(vulkan_vram_budget);

        let process_used = vk.map(|b| b.process_used).or_else(fdinfo_process_vram);

        let device_vram = sysfs_device_vram(wanted_ids, false).or_else(|| {
            let try_nvml = wanted_ids.is_none_or(|(vendor, _)| vendor == NVIDIA_VENDOR_ID);
            if try_nvml && !gpu_state.nvml_unavailable {
                if gpu_state.nvml.is_none() {
                    gpu_state.nvml = NvmlLibrary::load();
                    if gpu_state.nvml.is_none() {
                        gpu_state.nvml_unavailable = true;
                    }
                }
                if let Some(nvml) = &gpu_state.nvml
                    && let Some(res) = nvml.device_vram(wanted_ids.map(|(_, dev)| dev))
                {
                    return Some(res);
                }
            }
            vk.map(|b| {
                (
                    estimate_device_used_from_budget(b.total, b.budget, b.process_used),
                    b.total,
                )
            })
        });

        let (device_used, device_total) = match device_vram {
            Some((used, total)) => (Some(used), Some(total)),
            None => (None, vk.map(|b| b.total)),
        };

        (
            process_ram,
            VramSample {
                process_used,
                device_used,
                device_total,
            },
        )
    }

    pub(super) fn device_ram_bytes() -> Option<(u64, u64)> {
        let total = paragon_assets::cache::system_ram_bytes()?;
        let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
        let avail_kb: u64 = meminfo.lines().find_map(|line| {
            line.strip_prefix("MemAvailable:")?
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })?;
        let avail = avail_kb.saturating_mul(1024);
        Some((total.saturating_sub(avail), total))
    }

    pub(super) fn process_cpu_seconds() -> Option<f64> {
        let mut usage = Rusage {
            ru_utime: Timeval { tv_sec: 0, tv_usec: 0 },
            ru_stime: Timeval { tv_sec: 0, tv_usec: 0 },
            _rest: [0; 14],
        };
        // SAFETY: `usage` matches Linux 64-bit `struct rusage`.
        let rc = unsafe { getrusage(RUSAGE_SELF, &raw mut usage) };
        if rc != 0 {
            return None;
        }
        let user = usage.ru_utime.tv_sec as f64 + usage.ru_utime.tv_usec as f64 * 1e-6;
        let sys = usage.ru_stime.tv_sec as f64 + usage.ru_stime.tv_usec as f64 * 1e-6;
        Some(user + sys)
    }

    pub(super) fn system_cpu_ticks() -> Option<(u64, u64)> {
        let stat = std::fs::read_to_string("/proc/stat").ok()?;
        let line = stat.lines().next()?.strip_prefix("cpu ")?;
        let mut cols = line.split_whitespace().filter_map(|v| v.parse::<u64>().ok());
        let user = cols.next()?;
        let nice = cols.next()?;
        let system = cols.next()?;
        let idle = cols.next()?;
        let iowait = cols.next().unwrap_or(0);
        let rest: u64 = cols.sum();
        let total = user
            .saturating_add(nice)
            .saturating_add(system)
            .saturating_add(idle)
            .saturating_add(iowait)
            .saturating_add(rest);
        let idle_all = idle.saturating_add(iowait);
        Some((total.saturating_sub(idle_all), total))
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
mod platform {
    use bevy::render::renderer::{RenderAdapter, RenderDevice};

    use super::{GpuMemory, VramSample, classify_gpu_memory};

    #[derive(Default)]
    pub(super) struct GpuSamplerState;

    impl GpuSamplerState {
        pub(super) fn reset(&mut self) {}
    }

    pub(super) fn active_gpu_memory(
        _render_device: Option<&RenderDevice>,
        render_adapter: Option<&RenderAdapter>,
    ) -> Option<GpuMemory> {
        classify_gpu_memory(
            render_adapter.map(|a| a.get_info().device_type),
            None,
            None,
            paragon_assets::cache::system_ram_bytes(),
        )
    }

    pub(super) fn vram_budget(
        _render_device: Option<&RenderDevice>,
        _render_adapter: Option<&RenderAdapter>,
    ) -> Option<(u64, u64)> {
        None
    }

    pub(super) fn memory_and_vram(
        _gpu_state: &mut GpuSamplerState,
        _render_device: Option<&RenderDevice>,
        _render_adapter: Option<&RenderAdapter>,
    ) -> (Option<u64>, VramSample) {
        (None, VramSample::default())
    }

    pub(super) fn device_ram_bytes() -> Option<(u64, u64)> {
        None
    }

    pub(super) fn process_cpu_seconds() -> Option<f64> {
        None
    }

    pub(super) fn system_cpu_ticks() -> Option<(u64, u64)> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn cpu_percentage_helpers_handle_deltas_and_edge_cases() {
        // 0.25s of CPU time across 0.5s wall time on 4 cores = 12.5%.
        assert_eq!(compute_process_cpu_pct(1.0, 1.25, 0.5, 4.0), Some(12.5));
        assert_eq!(compute_process_cpu_pct(2.0, 1.0, 0.5, 4.0), None);
        assert_eq!(compute_process_cpu_pct(1.0, 2.0, 0.0, 4.0), None);
        // Clamps above 100%.
        assert_eq!(compute_process_cpu_pct(0.0, 10.0, 1.0, 4.0), Some(100.0));

        // System ticks: +30 busy out of +100 total = 30.0%.
        assert_eq!(compute_system_cpu_pct((100, 500), (130, 600)), Some(30.0));
        assert_eq!(compute_system_cpu_pct((100, 500), (100, 500)), None);
        assert_eq!(compute_system_cpu_pct((100, 500), (90, 400)), None);
    }

    #[test]
    fn cross_platform_vram_parsing_and_budget_helpers() {
        const GIB: u64 = 1024 * 1024 * 1024;
        // Total 16 GiB, OS budget 12 GiB (4 GiB used by OS/other apps), process uses 3 GiB -> 9 GiB headroom -> 7 GiB used.
        assert_eq!(estimate_device_used_from_budget(16 * GIB, 12 * GIB, 3 * GIB), 7 * GIB);
        // Over-budget process clamps cleanly to total.
        assert_eq!(estimate_device_used_from_budget(8 * GIB, 4 * GIB, 6 * GIB), 8 * GIB);

        // Linux DRM fdinfo parsing.
        let fdinfo = "pos:\t0\ndrm-driver:\tamdgpu\ndrm-client-id:\t42\ndrm-memory-vram:\t1536 MiB\n";
        assert_eq!(parse_drm_fdinfo_vram(fdinfo), Some((Some(42), 1536 * 1024 * 1024)));
        assert_eq!(parse_drm_size_bytes("2048 KiB"), Some(2048 * 1024));
        assert_eq!(parse_drm_size_bytes("4 GiB"), Some(4 * GIB));
        assert_eq!(parse_drm_size_bytes("128 B"), Some(128));
        assert_eq!(parse_drm_size_bytes("100 bogus"), None);

        // Linux sysfs hex PCI ID parsing.
        assert_eq!(parse_hex_id("0x10de\n"), Some(0x10DE));
        assert_eq!(parse_hex_id("0X1002"), Some(0x1002));
        assert_eq!(parse_hex_id("not-hex"), None);

        // Windows PDH GPU Adapter Memory instance LUID matching.
        assert!(pdh_instance_matches_luid(
            "luid_0x00000000_0x00012A3F_phys_0",
            0,
            0x0001_2A3F
        ));
        assert!(!pdh_instance_matches_luid(
            "luid_0x00000000_0x00012A3F_phys_0",
            0,
            0x0001_2A40
        ));
    }

    #[test]
    fn sampler_reports_live_memory_vram_and_resets_cpu_baselines() {
        let mut sampler = SystemMetricsSampler::default();
        let t0 = Instant::now();
        let first = sampler.sample(t0, None, None);

        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        {
            let ram = first.process_ram_bytes.expect("process RAM available on desktop OS");
            assert!(ram > 0, "process RAM must be positive");

            let (used, total) = first.device_ram_bytes.expect("device RAM available on desktop OS");
            assert!(total > 0 && used <= total, "device RAM {used}/{total} out of range");
        }
        #[cfg(target_os = "macos")]
        {
            let (vram_used, vram_total) = first
                .device_vram_bytes
                .expect("device VRAM available via Metal/IOKit on macOS");
            assert!(vram_total > 0, "device VRAM total must be positive");
            assert!(vram_used > 0, "device VRAM used on live macOS desktop must be positive");
        }
        assert!(first.process_cpu_pct.is_none(), "first sample establishes baseline");
        assert!(first.system_cpu_pct.is_none(), "first sample establishes baseline");

        // Second sample after a brief interval produces bounded CPU percentages.
        std::thread::sleep(Duration::from_millis(15));
        let second = sampler.sample(Instant::now(), None, None);
        if let Some(cpu) = second.process_cpu_pct {
            assert!((0.0..=100.0).contains(&cpu), "process CPU {cpu}% out of range");
        }
        if let Some(sys) = second.system_cpu_pct {
            assert!((0.0..=100.0).contains(&sys), "system CPU {sys}% out of range");
        }

        sampler.reset();
        let after_reset = sampler.sample(Instant::now(), None, None);
        assert!(after_reset.process_cpu_pct.is_none());
        assert!(after_reset.system_cpu_pct.is_none());
    }

    #[test]
    fn classify_gpu_memory_respects_active_adapter_device_type() {
        const MIB: u64 = 1024 * 1024;
        const GIB: u64 = 1024 * 1024 * 1024;

        // Discrete GPU uses its own dedicated VRAM, not system RAM.
        assert_eq!(
            classify_gpu_memory(
                Some(wgpu::DeviceType::DiscreteGpu),
                Some(8 * GIB),
                Some(16 * GIB),
                Some(32 * GIB),
            ),
            Some(GpuMemory::Dedicated(8 * GIB))
        );

        // Integrated GPU always classifies as unified system RAM even when BIOS carves out
        // dedicated video memory (e.g. 512 MiB in DXGI) or a discrete GPU is also installed.
        assert_eq!(
            classify_gpu_memory(
                Some(wgpu::DeviceType::IntegratedGpu),
                Some(512 * MIB),
                Some(8 * GIB),
                Some(16 * GIB),
            ),
            Some(GpuMemory::Unified(16 * GIB))
        );

        // Software / virtual adapters fall back to unified RAM.
        for kind in [
            wgpu::DeviceType::VirtualGpu,
            wgpu::DeviceType::Cpu,
            wgpu::DeviceType::Other,
        ] {
            assert_eq!(
                classify_gpu_memory(Some(kind), Some(4 * GIB), None, Some(16 * GIB)),
                Some(GpuMemory::Unified(16 * GIB)),
                "{kind:?}"
            );
        }

        // Discrete GPU without a readable VRAM total falls back to unified memory.
        assert_eq!(
            classify_gpu_memory(Some(wgpu::DeviceType::DiscreteGpu), None, Some(8 * GIB), Some(32 * GIB)),
            Some(GpuMemory::Unified(32 * GIB))
        );
        assert_eq!(
            classify_gpu_memory(Some(wgpu::DeviceType::IntegratedGpu), None, Some(8 * GIB), None),
            Some(GpuMemory::Unified(8 * GIB))
        );
        assert_eq!(classify_gpu_memory(None, None, None, None), None);
    }

    #[test]
    fn largest_device_local_heap_ignores_host_heaps_and_pcie_bar_window() {
        const MIB: u64 = 1024 * 1024;
        const GIB: u64 = 1024 * 1024 * 1024;

        // Non-ReBAR discrete GPU (e.g. RTX 2080): 8 GiB VRAM + 16 GiB host RAM + 214 MiB BAR.
        assert_eq!(
            largest_device_local_heap([(true, 8 * GIB), (false, 16 * GIB), (true, 214 * MIB)]),
            Some(8 * GIB)
        );
        assert_eq!(largest_device_local_heap([(false, 16 * GIB), (true, 0)]), None);

        assert_eq!(
            primary_device_local_budget([
                (true, 5 * GIB, 7 * GIB, 8 * GIB),
                (false, 2 * GIB, 14 * GIB, 16 * GIB),
                (true, 100 * MIB, 200 * MIB, 214 * MIB),
            ]),
            Some((5 * GIB, 7 * GIB, 8 * GIB))
        );
        assert_eq!(primary_device_local_budget([(false, 1, 2, 16 * GIB)]), None);
    }
}
