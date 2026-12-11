//! Lightweight cross-platform OS metrics sampler for the performance stats overlay.
//!
//! Queries process RSS, system RAM, process CPU %, and system CPU % directly from native OS APIs
//! with zero extra dependencies and zero background work when the overlay is disabled.

use std::time::Instant;

/// Snapshot of process and system resource usage sampled while the stats overlay is visible.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct MetricsSnapshot {
    /// Current process resident memory in bytes.
    pub process_rss_bytes: Option<u64>,
    /// System physical memory `(used_bytes, total_bytes)`.
    pub system_ram_bytes: Option<(u64, u64)>,
    /// Process CPU usage normalized across all logical cores (`0.0..=100.0`).
    pub process_cpu_pct: Option<f32>,
    /// Overall system CPU usage (`0.0..=100.0`).
    pub system_cpu_pct: Option<f32>,
}

/// Stateful sampler that tracks previous CPU counters to compute per-interval CPU percentages.
pub(super) struct SystemMetricsSampler {
    prev_process_cpu: Option<(Instant, f64)>,
    prev_system_cpu: Option<(u64, u64)>,
    logical_cores: f64,
}

impl Default for SystemMetricsSampler {
    fn default() -> Self {
        let cores = std::thread::available_parallelism().map_or(1.0, |n| n.get() as f64);
        Self {
            prev_process_cpu: None,
            prev_system_cpu: None,
            logical_cores: cores.max(1.0),
        }
    }
}

impl SystemMetricsSampler {
    /// Clears cached CPU baselines so re-enabling the overlay starts a fresh measurement window.
    pub(super) fn reset(&mut self) {
        self.prev_process_cpu = None;
        self.prev_system_cpu = None;
    }

    /// Captures a new [`MetricsSnapshot`] at `now`.
    pub(super) fn sample(&mut self, now: Instant) -> MetricsSnapshot {
        let process_rss_bytes = process_rss_bytes();
        let system_ram_bytes = system_ram_bytes();
        let process_cpu_pct = process_cpu_seconds().and_then(|cpu_secs| self.update_process_cpu(now, cpu_secs));
        let system_cpu_pct = system_cpu_ticks().and_then(|ticks| self.update_system_cpu(ticks));

        MetricsSnapshot {
            process_rss_bytes,
            system_ram_bytes,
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

#[cfg(target_os = "macos")]
mod platform {
    const KERN_SUCCESS: i32 = 0;
    const MACH_TASK_BASIC_INFO: i32 = 20;
    const MACH_TASK_BASIC_INFO_COUNT: u32 = 12;
    const HOST_CPU_LOAD_INFO: i32 = 3;
    const HOST_CPU_LOAD_INFO_COUNT: u32 = 4;
    const HOST_VM_INFO64: i32 = 4;
    const HOST_VM_INFO64_COUNT: u32 = 38;
    const RUSAGE_SELF: i32 = 0;

    #[repr(C)]
    struct MachTaskBasicInfo {
        _virtual_size: u64,
        resident_size: u64,
        _rest: [u32; 8],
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

    pub(super) fn process_rss_bytes() -> Option<u64> {
        let mut info = MachTaskBasicInfo {
            _virtual_size: 0,
            resident_size: 0,
            _rest: [0; 8],
        };
        let mut count = MACH_TASK_BASIC_INFO_COUNT;
        // SAFETY: `info` matches `mach_task_basic_info_data_t` (48 bytes = 12 `natural_t` words).
        let kr = unsafe {
            task_info(
                mach_task_self_,
                MACH_TASK_BASIC_INFO,
                (&raw mut info).cast(),
                &raw mut count,
            )
        };
        (kr == KERN_SUCCESS && info.resident_size > 0).then_some(info.resident_size)
    }

    pub(super) fn system_ram_bytes() -> Option<(u64, u64)> {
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
        ull_total_phys: u64,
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

    pub(super) fn process_rss_bytes() -> Option<u64> {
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

    pub(super) fn system_ram_bytes() -> Option<(u64, u64)> {
        let mut status = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            _dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            _rest: [0; 5],
        };
        // SAFETY: `status.dw_length` is initialized to the exact size of `MEMORYSTATUSEX`.
        let ok = unsafe { GlobalMemoryStatusEx(&raw mut status) };
        if ok == 0 || status.ull_total_phys == 0 {
            return None;
        }
        let used = status.ull_total_phys.saturating_sub(status.ull_avail_phys);
        Some((used, status.ull_total_phys))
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
    const RUSAGE_SELF: i32 = 0;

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

    unsafe extern "C" {
        fn getrusage(who: i32, usage: *mut Rusage) -> i32;
    }

    pub(super) fn process_rss_bytes() -> Option<u64> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
                return (kb > 0).then_some(kb.saturating_mul(1024));
            }
        }
        None
    }

    pub(super) fn system_ram_bytes() -> Option<(u64, u64)> {
        let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
        let mut total_kb: Option<u64> = None;
        let mut avail_kb: Option<u64> = None;
        for line in meminfo.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                total_kb = rest.split_whitespace().next().and_then(|v| v.parse().ok());
            } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                avail_kb = rest.split_whitespace().next().and_then(|v| v.parse().ok());
            }
            if total_kb.is_some() && avail_kb.is_some() {
                break;
            }
        }
        let total = total_kb?.saturating_mul(1024);
        let avail = avail_kb?.saturating_mul(1024);
        (total > 0).then_some((total.saturating_sub(avail), total))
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
    pub(super) fn process_rss_bytes() -> Option<u64> {
        None
    }

    pub(super) fn system_ram_bytes() -> Option<(u64, u64)> {
        None
    }

    pub(super) fn process_cpu_seconds() -> Option<f64> {
        None
    }

    pub(super) fn system_cpu_ticks() -> Option<(u64, u64)> {
        None
    }
}

use platform::{process_cpu_seconds, process_rss_bytes, system_cpu_ticks, system_ram_bytes};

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
    fn sampler_reports_live_memory_and_resets_cpu_baselines() {
        let mut sampler = SystemMetricsSampler::default();
        let t0 = Instant::now();
        let first = sampler.sample(t0);

        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        {
            let rss = first.process_rss_bytes.expect("process RSS available on desktop OS");
            assert!(rss > 0, "process RSS must be positive");

            let (used, total) = first.system_ram_bytes.expect("system RAM available on desktop OS");
            assert!(total > 0 && used <= total, "system RAM {used}/{total} out of range");
        }
        assert!(first.process_cpu_pct.is_none(), "first sample establishes baseline");
        assert!(first.system_cpu_pct.is_none(), "first sample establishes baseline");

        // Second sample after a brief interval produces bounded CPU percentages.
        std::thread::sleep(Duration::from_millis(15));
        let second = sampler.sample(Instant::now());
        if let Some(cpu) = second.process_cpu_pct {
            assert!((0.0..=100.0).contains(&cpu), "process CPU {cpu}% out of range");
        }
        if let Some(sys) = second.system_cpu_pct {
            assert!((0.0..=100.0).contains(&sys), "system CPU {sys}% out of range");
        }

        sampler.reset();
        let after_reset = sampler.sample(Instant::now());
        assert!(after_reset.process_cpu_pct.is_none());
        assert!(after_reset.system_cpu_pct.is_none());
    }
}
