//! Combined Tausworthe generator behind `Random` (`RandomGenerator::Next` 0x004E7050, `Seed` 0x004E70F0).

use super::Randoms;

/// The four combined Tausworthe components' degree k, left shift q and shift s (the constructor's, +0x30, +0x40 and
/// +0x50): the mask is `!0 << (32 - k)` and the right shift `k - s` (`RandomGenerator::Seed`, 0x004E70F0).
pub(super) const COMPONENTS: [(u32, u32, u32); 4] = [(31, 6, 20), (29, 2, 12), (28, 13, 7), (25, 3, 15)];

impl Randoms {
    /// `RandomGenerator::Seed` (0x004E70F0): each seed replaces its word only when it is above its component's
    /// minimum, `1 << (k - s)` (an unsigned `JBE` keeps the word at or below it), and then the generator steps once,
    /// its value dropped. The masks and right shifts it also sets are [`COMPONENTS`]' own, and the seeded flag it
    /// raises (+0x60) nothing here reads.
    #[inline]
    pub fn seed(&mut self, seeds: [u32; 4]) {
        for ((word, seed), &(k, _, s)) in self.words.iter_mut().zip(seeds).zip(&COMPONENTS) {
            if seed > 1 << (k - s) {
                *word = seed;
            }
        }
        self.next_word();
    }

    /// `Random`'s next 32-bit value (`RandomGenerator::Next`, 0x004E7050): the four components' XOR.
    #[inline]
    pub fn next_word(&mut self) -> u32 {
        for (z, &(k, q, s)) in self.words.iter_mut().zip(&COMPONENTS) {
            *z = (((*z << q) ^ *z) >> (k - s)) ^ ((*z & (!0 << (32 - k))) << s);
        }
        self.words[0] ^ self.words[1] ^ self.words[2] ^ self.words[3]
    }

    /// `Random(n)` (0x0064EAB0): n = 0 answers 0 with no draw, else the next value modulo n. The exe's `DIV` is
    /// unsigned (0x0064EAEA), so a negative n divides by 2^32 - |n|, and the remainder is then negated (0x0064EAF2):
    /// the draw is made and the answer is minus a remainder.
    #[inline]
    pub fn below(&mut self, n: i32) -> i32 {
        if n == 0 {
            return 0;
        }
        let remainder = (self.next_word() % n as u32) as i32;
        if n < 0 { remainder.wrapping_neg() } else { remainder }
    }
}
