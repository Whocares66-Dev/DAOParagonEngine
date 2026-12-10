//! Small, zero-dependency bounded LRU cache shared across asset and host caches.

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;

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

    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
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

    /// Inserts `value` with tracked size `bytes`. Entries larger than `max_bytes` are not cached.
    pub fn insert(&mut self, key: K, value: V, bytes: usize) {
        if bytes > self.max_bytes {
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
        self.evict_if_needed();
    }

    fn evict_if_needed(&mut self) {
        if self.entries.len() <= self.max_entries && self.bytes <= self.max_bytes {
            return;
        }
        let target_entries = (self.max_entries * 3 / 4).max(1);
        let target_bytes = if self.max_bytes == usize::MAX {
            usize::MAX
        } else {
            self.max_bytes * 3 / 4
        };
        let mut order: Vec<(u64, K)> = self.entries.iter().map(|(k, v)| (v.last_used, k.clone())).collect();
        order.sort_unstable_by_key(|(used, _)| *used);
        for (_, key) in order {
            if self.entries.len() <= target_entries && self.bytes <= target_bytes {
                break;
            }
            if let Some(removed) = self.entries.remove(&key) {
                self.bytes = self.bytes.saturating_sub(removed.bytes);
            }
        }
    }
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
}
