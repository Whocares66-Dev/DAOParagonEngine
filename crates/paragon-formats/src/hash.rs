//! 64-bit FNV-1a hashing shared across cache keys and arrangement stamps.

/// The 64-bit FNV-1a offset basis.
pub const FNV1A64_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
/// The 64-bit FNV-1a prime.
pub const FNV1A64_PRIME: u64 = 0x0000_0100_0000_01b3;

/// One byte step of 64-bit FNV-1a.
#[inline]
pub const fn fnv1a64_step(hash: u64, byte: u8) -> u64 {
    (hash ^ (byte as u64)).wrapping_mul(FNV1A64_PRIME)
}

/// 64-bit FNV-1a hash of a byte slice.
#[inline]
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hasher = Fnv1a64::new();
    hasher.update(bytes);
    hasher.finish()
}

/// Incremental 64-bit FNV-1a hasher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fnv1a64(u64);

impl Default for Fnv1a64 {
    fn default() -> Self {
        Self::new()
    }
}

impl Fnv1a64 {
    /// Starts a new 64-bit FNV-1a hash with [`FNV1A64_OFFSET`].
    #[inline]
    pub const fn new() -> Self {
        Self(FNV1A64_OFFSET)
    }

    /// Feeds one byte into the hash.
    #[inline]
    pub fn update_byte(&mut self, byte: u8) {
        self.0 = fnv1a64_step(self.0, byte);
    }

    /// Feeds a byte slice into the hash.
    #[inline]
    pub fn update(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.update_byte(byte);
        }
    }

    /// Feeds an iterator of bytes into the hash.
    #[inline]
    pub fn update_iter(&mut self, bytes: impl IntoIterator<Item = u8>) {
        for byte in bytes {
            self.update_byte(byte);
        }
    }

    /// Returns the finished 64-bit hash value.
    #[inline]
    pub const fn finish(self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv1a64_matches_standard_vectors_and_incremental_updates() {
        // Standard 64-bit FNV-1a test vectors (draft-eastlake-fnv).
        assert_eq!(fnv1a64(b""), FNV1A64_OFFSET);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);

        let mut incremental = Fnv1a64::new();
        incremental.update(b"foo");
        incremental.update_byte(b'b');
        incremental.update_iter(*b"ar");
        assert_eq!(incremental.finish(), fnv1a64(b"foobar"));
    }
}
