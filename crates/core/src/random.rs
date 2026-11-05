//! The engine's two random streams, as the exe keeps them (DAOLib `dev/script_commands/math.md`, read 2026-10-18 by
//! lib-agent-2 and checked here against 0x004E7050 and 0x004E70F0).
//!
//! Both are process-wide in the exe: nothing reseeds either at a load, a new game or an area change, so a load goes on
//! from wherever the stream stood. A host therefore keeps one [`Randoms`] for the whole run and hands it from each
//! world to the next (the world's `random`), and seeds it from entropy once, at launch ([`Randoms::from_entropy`]).
//!
//! A test that needs a fixed stream takes [`Randoms::default`], the exe's state at its first instant: `RandomFloat`'s
//! launch state (the exe's too, every launch) and `Random`'s fixed initial words, which the exe overwrites with entropy.

/// `RandomFloat`'s state at launch (`0x00C349AC`, written by nothing else).
const FLOAT_LAUNCH: u32 = 0x8317_1015;

/// The generator behind `Random` (`RandomGenerator`, 0x004E7510 sets these before it seeds): the four words' fixed
/// initial states.
const WORDS_LAUNCH: [u32; 4] = [0x1745_D12D, 0x2492_48ED, 0x3333_32F9, 0x383E_F9FA];

/// The four combined Tausworthe components' degree k, left shift q and shift s (the constructor's, +0x30, +0x40 and
/// +0x50): the mask is `!0 << (32 - k)` and the right shift `k - s` (`RandomGenerator::Seed`, 0x004E70F0).
const COMPONENTS: [(u32, u32, u32); 4] = [(31, 6, 20), (29, 2, 12), (28, 13, 7), (25, 3, 15)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Randoms {
    /// `RandomFloat`'s MSVC `rand` state.
    float: u32,
    /// `Random`'s generator: the four words.
    words: [u32; 4],
    /// The C runtime's `rand` (0x008E6A8E: the thread's `_holdrand`, 1 until seeded), a state of its own that neither
    /// `RandomFloat`'s inlined copy of the same generator (0x00C349AC) nor `Random` shares. The exe seeds it from the
    /// clock (`srand(time)`) at start-up (`CClientExoApp::Initialize`) and again as trees are built.
    crt: u32,
}

impl Default for Randoms {
    fn default() -> Self {
        Self {
            float: FLOAT_LAUNCH,
            words: WORDS_LAUNCH,
            crt: 1,
        }
    }
}

impl Randoms {
    /// The state a launch begins with: `RandomFloat` as ever, `Random`'s words seeded from entropy. The exe folds
    /// uninitialised stack, the performance counter and the system record into four words (0x004E7510); here the
    /// operating system's, and a word too small for its component (`Seed`'s test, `1 << (k - s)`) keeps the fixed one.
    pub fn from_entropy() -> Self {
        use std::hash::{BuildHasher, Hasher};
        let mut randoms = Self::default();
        for (i, &(k, _, s)) in COMPONENTS.iter().enumerate() {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_usize(i);
            let seed = hasher.finish() as u32;
            if seed > 1 << (k - s) {
                randoms.words[i] = seed;
            }
        }
        randoms.next_word();
        let clock = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_secs() as u32);
        randoms.crt = clock;
        randoms
    }

    /// The C runtime's `rand()`: `_holdrand * 0x343FD + 0x269EC3`, bits 16 to 30 (0 to 32767); what the idle twitch's
    /// countdown and pick draw (`ResetTwitchCountdown` 0x006A59D0, `PickPauseTwitchAnimation` 0x006A01E0).
    pub fn crt_rand(&mut self) -> u32 {
        self.crt = self.crt.wrapping_mul(0x343FD).wrapping_add(0x0026_9EC3);
        (self.crt >> 16) & 0x7FFF
    }

    /// `Random`'s next 32-bit value (`RandomGenerator::Next`, 0x004E7050): the four components' XOR.
    pub fn next_word(&mut self) -> u32 {
        for (z, &(k, q, s)) in self.words.iter_mut().zip(&COMPONENTS) {
            *z = (((*z << q) ^ *z) >> (k - s)) ^ ((*z & (!0 << (32 - k))) << s);
        }
        self.words.iter().fold(0, |x, w| x ^ w)
    }

    /// `Random(n)` (0x0064EAB0): n = 0 answers 0 with no draw, else the next value modulo n. A negative n is garbage in
    /// the exe (a divisor of 2^32 - |n|); here 0, with no draw, as no script asks it.
    pub fn below(&mut self, n: i32) -> i32 {
        if n <= 0 {
            return 0;
        }
        (self.next_word() % n as u32) as i32
    }

    /// `RandomFloat()` (0x0064EB20): MSVC's `rand` on its own state, bits 16 to 30 times 1/32767, so 0 to 1 inclusive.
    pub fn unit(&mut self) -> f32 {
        self.float = self.float.wrapping_mul(0x343FD).wrapping_add(0x0026_9EC3);
        (f64::from((self.float >> 16) & 0x7FFF) * (1.0 / 32767.0)) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The stream is the exe's own: from the launch state `RandomFloat` begins at the same first number on every
    /// launch, and so the first number is a known one (0x83171015 * 0x343FD + 0x269EC3, bits 16 to 30).
    #[test]
    fn random_float_begins_as_the_exes_launch_does_and_stays_in_range() {
        let mut r = Randoms::default();
        assert_eq!(r.unit(), 0x4766u32 as f32 / 32767.0);
        for _ in 0..10_000 {
            assert!((0.0..=1.0).contains(&r.unit()));
        }
    }

    /// A load goes on from where the stream stood, not from a fixed seed: a state handed on carries the sequence (the exe
    /// reseeds neither stream), where a fresh default repeats it from the start.
    #[test]
    fn a_carried_stream_goes_on_and_a_fresh_one_repeats() {
        let mut run = Randoms::default();
        let first = (run.unit(), run.next_word());
        let carried_next = run.unit();
        let mut fresh = Randoms::default();
        assert_eq!((fresh.unit(), fresh.next_word()), first);
        assert_ne!(Randoms::default().unit(), carried_next);
    }

    /// The C runtime's `rand` is its own stream, the classic LCG from seed 1: its first draws are the textbook ones, and
    /// moving it leaves `RandomFloat` and `Random` where they were.
    #[test]
    fn the_crt_rand_is_a_stream_of_its_own() {
        let mut r = Randoms::default();
        assert_eq!(r.crt_rand(), 41);
        assert_eq!(r.crt_rand(), 18467);
        let mut untouched = Randoms::default();
        assert_eq!((r.unit(), r.next_word()), (untouched.unit(), untouched.next_word()));
    }

    /// `Random(n)` stays within 0 to n-1 and covers it, whatever the seed (a launch seeds from entropy).
    #[test]
    fn random_covers_its_range() {
        let mut r = Randoms::from_entropy();
        let mut seen = [false; 6];
        for _ in 0..2000 {
            let n = r.below(6);
            assert!((0..6).contains(&n));
            seen[n as usize] = true;
        }
        assert!(seen.iter().all(|&s| s));
        assert_eq!(r.below(0), 0);
    }
}
