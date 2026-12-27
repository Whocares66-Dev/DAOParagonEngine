//! Small, zero-dependency bounded LRU cache shared across asset and host caches.

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::OnceLock;

/// Total physical system RAM in bytes, queried once per process from the OS.
pub fn system_ram_bytes() -> Option<u64> {
    static RAM: OnceLock<Option<u64>> = OnceLock::new();
    *RAM.get_or_init(detect_system_ram_bytes)
}

#[cfg(target_os = "macos")]
fn detect_system_ram_bytes() -> Option<u64> {
    unsafe extern "C" {
        fn sysctlbyname(
            name: *const std::ffi::c_char,
            oldp: *mut std::ffi::c_void,
            oldlenp: *mut usize,
            newp: *const std::ffi::c_void,
            newlen: usize,
        ) -> std::ffi::c_int;
    }
    let mut memsize: u64 = 0;
    let mut size = std::mem::size_of::<u64>();
    // SAFETY: `memsize` is a valid 8-byte buffer and `"hw.memsize"` is NUL-terminated.
    let ok = unsafe {
        sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&raw mut memsize).cast(),
            &raw mut size,
            std::ptr::null(),
            0,
        )
    };
    (ok == 0 && memsize > 0).then_some(memsize)
}

#[cfg(target_os = "windows")]
fn detect_system_ram_bytes() -> Option<u64> {
    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
    }
    let mut status = MemoryStatusEx {
        dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };
    // SAFETY: `status.dw_length` is initialized to the exact struct size expected by `GlobalMemoryStatusEx`.
    let ok = unsafe { GlobalMemoryStatusEx(&raw mut status) };
    (ok != 0 && status.ull_total_phys > 0).then_some(status.ull_total_phys)
}

#[cfg(target_os = "linux")]
fn detect_system_ram_bytes() -> Option<u64> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    for line in meminfo.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return (kb > 0).then_some(kb.saturating_mul(1024));
        }
    }
    None
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn detect_system_ram_bytes() -> Option<u64> {
    None
}

/// Computes a byte budget as `bytes / divisor` clamped to `[min_bytes, max_bytes]`, falling back to `default_bytes`
/// when total memory is unknown.
pub fn scaled_budget(
    total_bytes: Option<u64>,
    divisor: u64,
    min_bytes: usize,
    default_bytes: usize,
    max_bytes: usize,
) -> usize {
    let Some(total) = total_bytes.filter(|&v| v > 0) else {
        return default_bytes;
    };
    let scaled = usize::try_from(total / divisor.max(1)).unwrap_or(max_bytes);
    scaled.clamp(min_bytes, max_bytes)
}

/// Computes a CPU cache byte budget scaled from system RAM (`ram / divisor`, clamped to `[min_bytes, max_bytes]`).
pub fn ram_budget(divisor: u64, min_bytes: usize, default_bytes: usize, max_bytes: usize) -> usize {
    scaled_budget(system_ram_bytes(), divisor, min_bytes, default_bytes, max_bytes)
}

/// Scales a base entry limit by `1x..=8x` relative to an 8 GiB baseline system.
pub fn ram_scaled_entries(base_entries: usize) -> usize {
    const BASELINE_RAM: u64 = 8 * 1024 * 1024 * 1024;
    let mult = system_ram_bytes().map_or(1, |ram| (ram / BASELINE_RAM).clamp(1, 8)) as usize;
    base_entries.saturating_mul(mult)
}

struct Entry<V> {
    value: V,
    bytes: usize,
    last_used: u64,
}

/// Entry- and byte-bounded LRU cache.
///
/// Eviction runs lazily once `entries.len() > max_entries` or `bytes > max_bytes`, trimming back to 75% of the limit
/// so lookups remain O(1) and eviction is amortized O(1) with no unsafe code or extra dependencies.
pub struct LruCache<K, V> {
    entries: HashMap<K, Entry<V>>,
    bytes: usize,
    tick: u64,
    max_entries: usize,
    max_bytes: usize,
}

impl<K: Eq + Hash + Clone, V> LruCache<K, V> {
    /// Creates an entry-bounded cache with no byte limit.
    pub fn with_max_entries(max_entries: usize) -> Self {
        Self::with_budget(max_entries, usize::MAX)
    }

    /// Creates a cache bounded by both entry count and total tracked bytes.
    pub fn with_budget(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            bytes: 0,
            tick: 0,
            max_entries: max_entries.max(1),
            max_bytes,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Updates the tracked byte budget, evicting least-recently-used entries if current usage exceeds it.
    pub fn set_max_bytes(&mut self, max_bytes: usize) {
        self.max_bytes = max_bytes;
        self.trim_to(max_bytes);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }

    /// Evicts least-recently-used entries until tracked bytes are at most `target_bytes` (or empty when
    /// `target_bytes == 0`). Returns the number of tracked bytes freed.
    pub fn trim_to(&mut self, target_bytes: usize) -> usize {
        if self.entries.is_empty() || (target_bytes > 0 && self.bytes <= target_bytes) {
            return 0;
        }
        let before = self.bytes;
        if target_bytes == 0 {
            self.clear();
            return before;
        }
        let mut order: Vec<(u64, K)> = self.entries.iter().map(|(k, v)| (v.last_used, k.clone())).collect();
        order.sort_unstable_by_key(|(used, _)| *used);
        for (_, key) in order {
            if self.bytes <= target_bytes {
                break;
            }
            if let Some(removed) = self.entries.remove(&key) {
                self.bytes = self.bytes.saturating_sub(removed.bytes);
            }
        }
        before.saturating_sub(self.bytes)
    }

    pub fn get<Q>(&mut self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        let entry = self.entries.get_mut(key)?;
        self.tick = self.tick.wrapping_add(1);
        entry.last_used = self.tick;
        Some(&entry.value)
    }

    /// Inserts `value` with tracked size `bytes`. Disabled (`max_bytes == 0`) or oversized entries are not cached.
    pub fn insert(&mut self, key: K, value: V, bytes: usize) {
        if self.max_bytes == 0 || bytes > self.max_bytes {
            return;
        }
        self.tick = self.tick.wrapping_add(1);
        if let Some(old) = self.entries.insert(
            key,
            Entry {
                value,
                bytes,
                last_used: self.tick,
            },
        ) {
            self.bytes = self.bytes.saturating_sub(old.bytes);
        }
        self.bytes = self.bytes.saturating_add(bytes);
        self.evict_if_needed(bytes);
    }

    fn evict_if_needed(&mut self, keep_bytes: usize) {
        if self.entries.len() <= self.max_entries && self.bytes <= self.max_bytes {
            return;
        }
        let target_entries = if self.max_entries == usize::MAX {
            usize::MAX
        } else {
            three_quarters(self.max_entries).max(1)
        };
        let target_bytes = if self.max_bytes == usize::MAX {
            usize::MAX
        } else {
            three_quarters(self.max_bytes).max(keep_bytes)
        };
        let mut order: Vec<(u64, K)> = self.entries.iter().map(|(k, v)| (v.last_used, k.clone())).collect();
        order.sort_unstable_by_key(|(used, _)| *used);
        for (_, key) in order {
            if self.entries.len() <= target_entries && self.bytes <= target_bytes {
                break;
            }
            if self.entries.len() <= 1 && self.bytes <= self.max_bytes {
                break;
            }
            if let Some(removed) = self.entries.remove(&key) {
                self.bytes = self.bytes.saturating_sub(removed.bytes);
            }
        }
    }
}

/// Computes `floor(limit * 3 / 4)` without overflowing even near `usize::MAX`.
fn three_quarters(limit: usize) -> usize {
    (limit / 4) * 3 + (limit % 4) * 3 / 4
}

#[cfg(test)]
mod tests {
    use super::LruCache;

    #[test]
    fn evicts_least_recently_used_when_entry_limit_exceeded() {
        let mut cache = LruCache::with_max_entries(3);
        cache.insert("a".to_owned(), 1, 0);
        cache.insert("b".to_owned(), 2, 0);
        cache.insert("c".to_owned(), 3, 0);
        assert_eq!(cache.get("a"), Some(&1));
        cache.insert("d".to_owned(), 4, 0);
        assert!(cache.len() <= 3);
        assert_eq!(cache.get("a"), Some(&1));
        assert_eq!(cache.get("d"), Some(&4));
        assert_eq!(cache.get("b"), None);
    }

    #[test]
    fn enforces_byte_budget_and_skips_oversized_items() {
        let mut cache = LruCache::with_budget(64, 2000);
        cache.insert(0u32, "too big", 2500);
        assert!(cache.is_empty());

        cache.insert(1, "one", 800);
        cache.insert(2, "two", 800);
        assert_eq!(cache.get(&1), Some(&"one"));
        cache.insert(3, "three", 800);
        assert!(cache.bytes() <= 2000);
        assert_eq!(cache.get(&2), None);
        assert_eq!(cache.get(&3), Some(&"three"));
    }

    #[test]
    fn scaled_budget_scales_with_memory_and_clamps() {
        use super::scaled_budget;
        const MIB: usize = 1024 * 1024;
        const GIB: u64 = 1024 * 1024 * 1024;
        assert_eq!(scaled_budget(None, 4, 256 * MIB, 512 * MIB, 8192 * MIB), 512 * MIB);
        assert_eq!(scaled_budget(Some(GIB), 4, 256 * MIB, 512 * MIB, 8192 * MIB), 256 * MIB);
        assert_eq!(
            scaled_budget(Some(24 * GIB), 4, 256 * MIB, 512 * MIB, 8192 * MIB),
            6144 * MIB
        );
        assert_eq!(
            scaled_budget(Some(64 * GIB), 4, 256 * MIB, 512 * MIB, 8192 * MIB),
            8192 * MIB
        );
    }

    #[test]
    fn unbounded_entry_limit_with_byte_budget_evicts_without_overflow() {
        let mut cache = LruCache::with_budget(usize::MAX, 10);
        cache.insert("first", 1, 6);
        cache.insert("second", 2, 6);
        assert!(cache.bytes() <= 10);
        assert_eq!(cache.get(&"first"), None);
        assert_eq!(cache.get(&"second"), Some(&2));

        // A finite budget near usize::MAX must still evict without overflowing.
        let mut huge = LruCache::with_budget(usize::MAX - 1, usize::MAX - 1);
        huge.insert("first", 1, usize::MAX - 2);
        huge.insert("second", 2, 2);
        assert_eq!(huge.get(&"first"), None);
        assert_eq!(huge.get(&"second"), Some(&2));
        assert_eq!(huge.bytes(), 2);
    }

    #[test]
    fn large_entry_above_three_quarters_budget_is_not_self_evicted() {
        let mut cache = LruCache::with_budget(usize::MAX, 1000);
        cache.insert("small", 1, 300);
        // Inserting an 850-byte entry (> 75% of 1000) evicts "small" but must retain "big".
        cache.insert("big", 2, 850);
        assert_eq!(cache.get(&"small"), None);
        assert_eq!(cache.get(&"big"), Some(&2));
        assert_eq!(cache.bytes(), 850);
    }

    #[test]
    fn set_max_bytes_evicts_lru_entries_and_zero_disables_caching() {
        let mut cache = LruCache::with_budget(usize::MAX, 1000);
        cache.insert("a", 1, 300);
        cache.insert("b", 2, 300);
        cache.insert("c", 3, 300);
        // Touch "a" so "b" is now least recently used.
        assert_eq!(cache.get(&"a"), Some(&1));

        cache.set_max_bytes(600);
        assert_eq!(cache.max_bytes(), 600);
        assert_eq!(cache.bytes(), 600);
        assert_eq!(cache.get(&"b"), None);
        assert_eq!(cache.get(&"a"), Some(&1));
        assert_eq!(cache.get(&"c"), Some(&3));

        // Growing the budget preserves existing entries.
        cache.set_max_bytes(2000);
        assert_eq!(cache.max_bytes(), 2000);
        assert_eq!(cache.bytes(), 600);

        // Setting budget to 0 clears existing entries and prevents caching even 0-byte items.
        cache.set_max_bytes(0);
        assert!(cache.is_empty());
        assert_eq!(cache.bytes(), 0);
        cache.insert("zero", 4, 0);
        cache.insert("nonzero", 5, 16);
        assert!(cache.is_empty());
    }

    #[test]
    fn zero_byte_budget_disables_caching_and_trim_to_evicts_lru_first() {
        let mut disabled = LruCache::with_budget(usize::MAX, 0);
        disabled.insert("zero", 1, 0);
        disabled.insert("nonzero", 2, 16);
        assert!(disabled.is_empty());

        let mut cache = LruCache::with_budget(usize::MAX, 1000);
        cache.insert("a", 1, 300);
        cache.insert("b", 2, 300);
        cache.insert("c", 3, 300);
        // Touch "a" so "b" is now least recently used.
        assert_eq!(cache.get(&"a"), Some(&1));

        let freed = cache.trim_to(600);
        assert_eq!(freed, 300);
        assert_eq!(cache.bytes(), 600);
        assert_eq!(cache.get(&"b"), None);
        assert_eq!(cache.get(&"a"), Some(&1));
        assert_eq!(cache.get(&"c"), Some(&3));

        // Trimming to 0 clears everything.
        assert_eq!(cache.trim_to(0), 600);
        assert!(cache.is_empty());
        assert_eq!(cache.bytes(), 0);
    }
}
