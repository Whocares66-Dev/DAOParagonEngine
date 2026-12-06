//! The engine's two random streams, as the exe keeps them (DAOLib `dev/script_commands/math.md`, read 2026-10-18 by
//! lib-agent-2 and checked here against 0x004E7050 and 0x004E70F0).
//!
//! Both are process-wide in the exe: nothing reseeds either at a load, a new game or an area change, so a load goes on
//! from wherever the stream stood. A host therefore keeps one [`Randoms`] for the whole run and hands it from each
//! world to the next (the world's [`Randoms`] resource), and seeds it from entropy once, at launch
//! ([`Randoms::from_entropy`]).
//!
//! A test that needs a fixed stream takes [`Randoms::default`], the exe's state at its first instant: `RandomFloat`'s
//! launch state (the exe's too, every launch) and `Random`'s fixed initial words, which the exe overwrites with
//! entropy.

/// A 15-bit draw's scale to [0, 1]: the double at 0x00AF7EB0, which holds 1/32767 as a float, widened (a little under
/// the double 1/32767). `RandomUnitFloat` (`FMUL` at 0x0053DF14), `RandomFloat` (0x0064EB4C), the look-at's own stream
/// (0x006CB21B) and the emitters' and physics actors' draws multiply by it.
pub const UNIT_SCALE: f64 = 3.051_850_944_757_461_5e-5;

/// A 15-bit draw's scale to [0, 2]: the double at 0x00AF7EB8, which holds 2/32767 as a float, widened (a little under
/// the double 2/32767). `RandomSignedUnitFloat` (`FMUL` at 0x0053DF54) and the emitters', the cloth wind's and the
/// random wave's signed draws multiply by it, then take 1 off.
pub const SIGNED_UNIT_SCALE: f64 = 6.103_701_889_514_923e-5;

/// `RandomFloat`'s state at launch (`0x00C349AC`, written by nothing but `RandomFloat` itself): 0. The address is past
/// the end of `.data`'s bytes in the file (the section's file size is 0x2E000 from 0x00BF0000, so 0x00C1E000 and up is
/// zero-filled by the loader), as the other function-local seeds here are.
const FLOAT_LAUNCH: u32 = 0;

/// The generator behind `Random` (`RandomGenerator`, 0x004E7510 sets these before it seeds): the four words' fixed
/// initial states.
const WORDS_LAUNCH: [u32; 4] = [0x1745_D12D, 0x2492_48ED, 0x3333_32F9, 0x383E_F9FA];

/// The four combined Tausworthe components' degree k, left shift q and shift s (the constructor's, +0x30, +0x40 and
/// +0x50): the mask is `!0 << (32 - k)` and the right shift `k - s` (`RandomGenerator::Seed`, 0x004E70F0).
const COMPONENTS: [(u32, u32, u32); 4] = [(31, 6, 20), (29, 2, 12), (28, 13, 7), (25, 3, 15)];

/// The MSVC generator's multiplier (`IMUL EAX, EAX, 0x343fd` at 0x00A62AEB in `MovementPath::RandomWaitMs` 0x00A62AE0).
const LCG_MULTIPLIER: u32 = 0x343FD;
/// Its increment (`ADD EAX, 0x269ec3` at 0x00A62AF1 in `MovementPath::RandomWaitMs` 0x00A62AE0).
const LCG_INCREMENT: u32 = 0x0026_9EC3;
/// The bits drawn (`SHR EAX, 0x10` at 0x00A62B02 in `MovementPath::RandomWaitMs` 0x00A62AE0).
const LCG_SHIFT: u32 = 16;
/// The mask of the drawn bits (`AND EAX, 0x7fff` at 0x00A62B05 in `MovementPath::RandomWaitMs` 0x00A62AE0).
const LCG_MASK: u32 = 0x7FFF;
/// The wait's lower bound in ms (`s_randomWaitMinMs` 0x00C1CEC4, read at 0x00A62AE5 in `MovementPath::RandomWaitMs`
/// 0x00A62AE0), data of 200.
const WAIT_MIN_MS: u32 = 200;
/// The wait's upper bound in ms (`s_randomWaitMaxMs` 0x00C1CEC8, read at 0x00A62AFC in `MovementPath::RandomWaitMs`
/// 0x00A62AE0), data of 400.
const WAIT_MAX_MS: u32 = 400;

/// The streams, one resource of the Bevy world under [`World`](crate::world::World) (#532): the rules reach it through
/// [`World::random`](crate::world::World::random) and [`World::random_mut`](crate::world::World::random_mut), a host's
/// system that draws through `ResMut<Randoms>`. A module unloaded keeps it; a world moved in brings its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::resource::Resource)]
pub struct Randoms {
    /// `RandomFloat`'s MSVC `rand` state.
    float: u32,
    /// `Random`'s generator: the four words.
    words: [u32; 4],
    /// The C runtime's `rand` (0x008E6A8E: the thread's `_holdrand`, 1 until seeded), a state of its own that neither
    /// `RandomFloat`'s inlined copy of the same generator (0x00C349AC) nor `Random` shares. Every reseed of it, the six
    /// callers of `srand` (0x008E6A81), which writes the seed over the state ([`Randoms::crt_srand`]):
    /// - `CClientExoApp::Initialize` (0x005DB7F0): the clock, once at start-up ([`Randoms::from_entropy`]);
    /// - `GUI::GUIMap::StampBrush` (0x0072F040): the bits of the stamp's `x * 10 + y`, before its one draw, for every
    ///   explored cell the map's mask is stamped with (`crate::gui::panels::fog::stamp_angle`);
    /// - `CutsceneShake_MakeNoise` (0x00A3C530, a type 0 noise) and `CutsceneShake_MakeOctaveNoise` (0x00A3C1E0, types
    ///   1 and 2: the shake's seed, then each octave's own drawn seed), as a shake action is made
    ///   (`crate::conversation::cutscene::shake::noise`);
    /// - `GraphicsStructures::SpeedTreeInstance::SpeedTreeInstance` (0x00531D00) and
    ///   `EC::CExteriorChunk::BuildTreeForests` (0x005CBDE0), as the trees are made: not here, the trees being the
    ///   host's baked drawing with no rule of theirs.
    crt: u32,
    /// The stream at 0x00C31994 that `RandomBelow` (0x0053DF70) and `RandomUnitFloat` (0x0053DEF0) draw: the same MSVC
    /// generator, never seeded (0 at launch), and shared with the particle's birth (0x0053F980). The look-at's glance
    /// roll and its look-away speed draw it (0x006CAD80).
    shared: u32,
    /// The look-at's own: the function-local `s_randomSeed` of `LookAt::Update` (0x00C35780, read and written only at
    /// 0x006CB1C3 and 0x006CB1D6), 0 at launch, drawn for the turn-speed multiplier on gaining a target.
    look_at: u32,
    /// `g_randomSymmetricSeed` (0x00C36C10, 0 at launch): the same generator, drawn by `RandomSymmetric` (0x0073D540:
    /// the jump's landing angle, `JumpToObject` 0x007A3C80) and by the walk grid's fan search (0x0073DF70).
    symmetric: u32,
    /// `RandomWaitMs::s_seed` (0x00C4C364, 0 at launch; nothing else writes it): the same generator, drawn by the
    /// in-the-way wait.
    wait: u32,
    /// `ChooseAwayGoal::s_randomSeed` (0x00C389D8, read and written only by `CSSubActionHandler::ChooseAwayGoal`
    /// 0x007A5450 at 0x007A54CE..0x007A54DE and 0x007A5623..0x007A5633): the same generator, drawn for the away goal's
    /// spin and jitter. Taken as 0 at launch, as the other function-local seeds are.
    away_goal: u32,
}

impl Default for Randoms {
    fn default() -> Self {
        Self {
            float: FLOAT_LAUNCH,
            words: WORDS_LAUNCH,
            crt: 1,
            shared: 0,
            look_at: 0,
            symmetric: 0,
            wait: 0,
            away_goal: 0,
        }
    }
}

impl Randoms {
    /// The state a launch begins with: `RandomFloat` as ever, `Random`'s words seeded from entropy. The exe folds
    /// uninitialised stack, the performance counter and the system record into four words (0x004E7510); here the
    /// operating system's, and a word too small for its component (`Seed`'s test, `1 << (k - s)`) keeps the fixed one.
    ///
    /// `RandomGenerator::RandomGenerator` (0x004E7510): the fixed words and the components ([`WORDS_LAUNCH`],
    /// [`COMPONENTS`]), then four seeds to `Seed` in order (0x004E76BD-0x004E76C3), which steps once. Left as they
    /// are, none of them something a caller can tell from this:
    /// - where the seeds come from (`AddSystemEntropy` 0x004E7490 at 0x004E75DB, `GenerateEntropyString` 0x004E7250 at
    ///   0x004E75E9, the first dword of each 4-character piece of its 16-character string, 0x004E7616-0x004E76AE):
    ///   they differ every launch, so only their freshness is the rule. The code of neither is at hand, and
    ///   `GenerateEntropyString` calls `Next`, so the word a refused seed leaves in the exe may be a stepped one
    ///   rather than the fixed one kept here: one launch's word of an unpredictable stream either way;
    /// - the pool at +0x64 and its count at +0x68 (0x004E75CA-0x004E75D8), the performance counter at +0x70..+0x8C
    ///   and the tick count at +0x90 (0x004E76DB-0x004E7709): the entropy functions' own, which `Next` and `Seed`
    ///   never read;
    /// - the seeded flag at +0x60 (cleared at 0x004E7558), which nothing here reads.
    pub fn from_entropy() -> Self {
        use std::hash::{BuildHasher, Hasher};
        let mut randoms = Self::default();
        let seeds = std::array::from_fn(|i| {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_usize(i);
            hasher.finish() as u32
        });
        randoms.seed(seeds);
        let clock = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_secs() as u32);
        randoms.crt = clock;
        randoms
    }

    /// The C runtime's `srand(seed)` (0x008E6A81): the seed written over the stream's state (`_holdrand`), so the next
    /// [`Randoms::crt_rand`] is the seed's first draw. Its callers are listed at the stream ([`Randoms`]' `crt`).
    pub fn crt_srand(&mut self, seed: u32) {
        self.crt = seed;
    }

    /// The C runtime's `rand()`: `_holdrand * 0x343FD + 0x269EC3`, bits 16 to 30 (0 to 32767); what the idle twitch's
    /// countdown and pick draw (`ResetTwitchCountdown` 0x006A59D0, `PickPauseTwitchAnimation` 0x006A01E0).
    pub fn crt_rand(&mut self) -> u32 {
        self.crt = self.crt.wrapping_mul(0x343FD).wrapping_add(0x0026_9EC3);
        (self.crt >> 16) & 0x7FFF
    }

    /// `RandomBelow(n)` (0x0053DF70): the shared stream's next 15 bits modulo `n` (a roll of 100 for the look-at's
    /// glance). `n` of 0 is a divide fault in the exe; here 0, with no draw.
    pub fn random_below(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        self.shared = self.shared.wrapping_mul(0x343FD).wrapping_add(0x0026_9EC3);
        ((self.shared >> 16) & 0x7FFF) % n
    }

    /// `RandomUnitFloat()` (0x0053DEF0): the shared stream's next 15 bits times [`UNIT_SCALE`] (`FMUL` at 0x0053DF14),
    /// 0 to 1.
    pub fn random_unit_float(&mut self) -> f32 {
        self.shared = self.shared.wrapping_mul(0x343FD).wrapping_add(0x0026_9EC3);
        (f64::from((self.shared >> 16) & 0x7FFF) * UNIT_SCALE) as f32
    }

    /// The look-at's own stream (`LookAt::Update`'s `s_randomSeed`, 0x00C35780): the next 15 bits times [`UNIT_SCALE`]
    /// (`AND EDI, 0x7fff` at 0x006CB20A, `FMUL` at 0x006CB21B).
    pub fn look_at_unit(&mut self) -> f32 {
        self.look_at = self.look_at.wrapping_mul(0x343FD).wrapping_add(0x0026_9EC3);
        (f64::from((self.look_at >> 16) & 0x7FFF) * UNIT_SCALE) as f32
    }

    /// `RandomSymmetric(n)` (0x0073D540): the next 15 bits of the stream at 0x00C36C10 modulo 2n, less n, so from -n to
    /// n - 1 for a positive n. The divisor is `n + n` wrapped (`LEA` at 0x0073D563) and the division signed (`IDIV` at
    /// 0x0073D566), so the remainder keeps the draw's sign and a negative n gives `draw % -2n - n`, from -n up; the
    /// `SUB` at 0x0073D56B wraps. A divisor of 0 (n of 0 or `i32::MIN`) is a divide fault in the exe; here 0, with no
    /// draw.
    pub fn symmetric(&mut self, n: i32) -> i32 {
        let divisor = n.wrapping_mul(2);
        if divisor == 0 {
            return 0;
        }
        self.symmetric = self.symmetric.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
        let draw = ((self.symmetric >> LCG_SHIFT) & LCG_MASK) as i32;
        draw.wrapping_rem(divisor).wrapping_sub(n)
    }

    /// The next 15 bits of the stream at 0x00C36C10 (`RandomSymmetric`'s, 0x0073D540) modulo `n`, as
    /// `CCArea::FanSearch` draws its jitter inline (0x0073E0AD to 0x0073E0EA). `n` of 0 answers 0 with no draw.
    pub fn symmetric_stream_below(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        self.symmetric = self.symmetric.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
        ((self.symmetric >> LCG_SHIFT) & LCG_MASK) % n
    }

    /// `MovementPath::RandomWaitMs` (0x00A62AE0): the next 15 bits of its own stream modulo the span of the wait's
    /// bounds, plus the lower. The bounds (`s_randomWaitMinMs` 0x00C1CEC4 = 200, `s_randomWaitMaxMs` 0x00C1CEC8 = 400,
    /// initialised data nothing writes) give 200 to 399 ms.
    pub fn random_wait_ms(&mut self) -> i32 {
        self.wait = self.wait.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT); // 0x00A62AEB, 0x00A62AF1
        (((self.wait >> LCG_SHIFT) & LCG_MASK) % (WAIT_MAX_MS - WAIT_MIN_MS) + WAIT_MIN_MS) as i32
    }

    /// `CSSubActionHandler::ChooseAwayGoal`'s draw (0x007A5450, inline at 0x007A54CE and 0x007A5623): the next 15 bits
    /// of its own stream ([`Self::away_goal`]'s) modulo `n`. `n` of 0 answers 0 with no draw.
    pub fn away_goal_below(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        self.away_goal = self.away_goal.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
        ((self.away_goal >> LCG_SHIFT) & LCG_MASK) % n
    }

    /// `RandomGenerator::Seed` (0x004E70F0): each seed replaces its word only when it is above its component's
    /// minimum, `1 << (k - s)` (an unsigned `JBE` keeps the word at or below it), and then the generator steps once,
    /// its value dropped. The masks and right shifts it also sets are [`COMPONENTS`]' own, and the seeded flag it
    /// raises (+0x60) nothing here reads.
    pub fn seed(&mut self, seeds: [u32; 4]) {
        for ((word, seed), &(k, _, s)) in self.words.iter_mut().zip(seeds).zip(&COMPONENTS) {
            if seed > 1 << (k - s) {
                *word = seed;
            }
        }
        self.next_word();
    }

    /// `Random`'s next 32-bit value (`RandomGenerator::Next`, 0x004E7050): the four components' XOR.
    pub fn next_word(&mut self) -> u32 {
        for (z, &(k, q, s)) in self.words.iter_mut().zip(&COMPONENTS) {
            *z = (((*z << q) ^ *z) >> (k - s)) ^ ((*z & (!0 << (32 - k))) << s);
        }
        self.words.iter().fold(0, |x, w| x ^ w)
    }

    /// `Random(n)` (0x0064EAB0): n = 0 answers 0 with no draw, else the next value modulo n. The exe's `DIV` is
    /// unsigned (0x0064EAEA), so a negative n divides by 2^32 - |n|, and the remainder is then negated (0x0064EAF2):
    /// the draw is made and the answer is minus a remainder.
    pub fn below(&mut self, n: i32) -> i32 {
        if n == 0 {
            return 0;
        }
        let remainder = (self.next_word() % n as u32) as i32;
        if n < 0 { remainder.wrapping_neg() } else { remainder }
    }

    /// `RandomFloat()` (0x0064EB20): MSVC's `rand` on its own state, bits 16 to 30 times [`UNIT_SCALE`] (`FMUL` at
    /// 0x0064EB4C), so 0 to 1 inclusive.
    pub fn unit(&mut self) -> f32 {
        self.float = self.float.wrapping_mul(0x343FD).wrapping_add(0x0026_9EC3);
        (f64::from((self.float >> 16) & 0x7FFF) * UNIT_SCALE) as f32
    }
}

/// 0x0073E0AD to 0x0073E0EA: FanSearch's inline draw is the same stream's next 15 bits, so modulo 2n less n it is
/// `RandomSymmetric(n)`'s draw (0x0073D540), and the two advance the stream alike.
#[test]
fn the_inline_draw_is_the_symmetric_streams() {
    let (mut a, mut b) = (Randoms::default(), Randoms::default());
    for _ in 0..50 {
        assert_eq!(a.symmetric_stream_below(60) as i32 - 30, b.symmetric(30));
    }
    assert_eq!(a.symmetric_stream_below(0), 0);
    assert_eq!(a.symmetric(7), b.symmetric(7), "a modulus of 0 draws nothing");
}

#[cfg(test)]
mod tests {
    /// `RandomSymmetric` (0x0073D540) draws from -n to n - 1 on the generator the CRT's `rand` is: from launch state 0
    /// its first draw is the known 38 of `srand(0)`.
    #[test]
    fn the_symmetric_draw_stays_within_its_bound_and_follows_the_crt_stream() {
        let mut r = Randoms::default();
        assert_eq!(r.symmetric(360), 38 - 360);
        assert!((0..1000).all(|_| (-360..360).contains(&r.symmetric(360))));
    }

    /// `RandomSymmetric` (0x0073D540, 0x0073D549 to 0x0073D554) steps the stream at 0x00C36C10 once per call, whatever
    /// n is, and the step persists: the stream it leaves is the one the next draw of the same stream (FanSearch's)
    /// takes up.
    #[test]
    fn each_symmetric_draw_steps_the_shared_stream_once_for_any_n() {
        for n in [360, 1, -5, 0x4000_0000, i32::MAX] {
            let (mut a, mut b) = (Randoms::default(), Randoms::default());
            a.symmetric(n);
            b.symmetric_stream_below(1);
            assert_eq!(
                a.symmetric_stream_below(30_000),
                b.symmetric_stream_below(30_000),
                "n = {n}"
            );
        }
    }

    /// The draw is bits 16 to 30 of `seed * 0x343FD + 0x269EC3` (0x0073D549 to 0x0073D55C): with 2n of 32768 the
    /// modulus leaves the draw whole, so the answer is the draw less n, step after step from launch state 0.
    #[test]
    fn the_symmetric_draw_is_the_generators_fifteen_bits() {
        let mut r = Randoms::default();
        let mut seed = 0u32;
        for _ in 0..100 {
            seed = seed.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
            let draw = ((seed >> LCG_SHIFT) & LCG_MASK) as i32;
            assert_eq!(r.symmetric(16384), draw - 16384);
        }
    }

    /// For a positive n the answer is the draw modulo 2n, less n (IDIV at 0x0073D566, remainder at 0x0073D569, SUB at
    /// 0x0073D56B): from launch state 0, the draws 38, 7719, 21238 give these for n of 360 and 10.
    #[test]
    fn a_positive_n_answers_the_draw_modulo_two_n_less_n() {
        let mut r = Randoms::default();
        assert_eq!(r.symmetric(360), 38 - 360);
        assert_eq!(r.symmetric(10), 7719 % 20 - 10);
        assert_eq!(r.symmetric(360), 21238 % 720 - 360);
        let mut r = Randoms::default();
        let all: Vec<i32> = (0..2000).map(|_| r.symmetric(3)).collect();
        assert!(all.iter().all(|v| (-3..3).contains(v)));
        assert!(
            (-3..3).all(|v| all.contains(&v)),
            "every value from -n to n - 1 is reached"
        );
    }

    /// A negative n divides signed by a negative 2n (IDIV at 0x0073D566): the draw is never negative, so the remainder
    /// is the draw modulo |2n|, and less n the answer is from |n| to 3|n| - 1.
    #[test]
    fn a_negative_n_answers_the_draw_modulo_minus_two_n_less_n() {
        let mut r = Randoms::default();
        assert_eq!(r.symmetric(-360), 38 + 360);
        assert_eq!(r.symmetric(-10), 7719 % 20 + 10);
        let mut r = Randoms::default();
        assert!((0..1000).all(|_| (5..15).contains(&r.symmetric(-5))));
    }

    /// The doubling wraps (LEA at 0x0073D563) and so does the subtraction (SUB at 0x0073D56B): n of 0x40000000 divides
    /// by i32::MIN, which leaves the draw whole; n of i32::MAX divides by -2, and the remainder less i32::MAX stays in
    /// range.
    #[test]
    fn the_doubling_and_the_subtraction_wrap() {
        let mut r = Randoms::default();
        assert_eq!(r.symmetric(0x4000_0000), 38 - 0x4000_0000);
        let mut r = Randoms::default();
        assert_eq!(r.symmetric(i32::MAX), 38 % 2 - i32::MAX);
        assert_eq!(r.symmetric(-0x4000_0001), 7719 + 0x4000_0001);
    }

    /// A divisor of 0 (n of 0, or i32::MIN, whose doubling wraps to 0) is the exe's divide fault at 0x0073D566; here it
    /// answers 0 and leaves the stream where it stood.
    #[test]
    fn a_divisor_of_zero_answers_zero_with_no_draw() {
        let mut r = Randoms::default();
        assert_eq!(r.symmetric(0), 0);
        assert_eq!(r.symmetric(i32::MIN), 0);
        assert_eq!(r, Randoms::default());
        assert_eq!(r.symmetric(360), 38 - 360);
    }

    use super::*;

    /// When the game is launched, RandomFloat's state shall be 0, so a launch's first RandomFloat is the draw 38 (bits
    /// 16 to 30 of 0 * 0x343FD + 0x269EC3) times the scale, and every launch's sequence is the same. [0x00C349AC is
    /// zero-filled at load; `MOV EAX, [0x00C349AC]; IMUL EAX, EAX, 0x343FD; ADD EAX, 0x269EC3` at 0x0064EB21]
    #[test]
    fn random_float_begins_as_the_exes_launch_does_and_stays_in_range() {
        let mut r = Randoms::default();
        assert_eq!(r.unit(), (38.0 * UNIT_SCALE) as f32);
        for _ in 0..10_000 {
            assert!((0.0..=1.0).contains(&r.unit()));
        }
    }

    /// `RandomFloat` (0x0064EB20) steps its state at 0x00C349AC by `state * 0x343FD + 0x269EC3`, wrapping (0x0064EB21
    /// to 0x0064EB31), from [`FLOAT_LAUNCH`], and each number is the new state's bits 16 to 30 times the double at
    /// 0x00AF7EB0, rounded to a float (0x0064EB36 to 0x0064EB52): call after call, the exe's sequence exactly.
    #[test]
    fn random_float_0x0064eb20_steps_its_state_and_scales_bits_16_to_30() {
        let mut r = Randoms::default();
        let mut state = FLOAT_LAUNCH;
        for _ in 0..1000 {
            state = state.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
            let draw = (state >> LCG_SHIFT) & LCG_MASK;
            assert_eq!(r.unit(), (f64::from(draw) * UNIT_SCALE) as f32);
        }
    }

    /// The number runs from 0 (a draw of 0) to 32767 times the double at 0x00AF7EB0 as a float (a draw of 0x7FFF), both
    /// reached, and never past them.
    #[test]
    fn random_float_0x0064eb20_reaches_both_ends_of_its_range() {
        let top = (32767.0 * UNIT_SCALE) as f32;
        let mut r = Randoms::default();
        let (mut low, mut high) = (false, false);
        for _ in 0..2_000_000 {
            let v = r.unit();
            assert!((0.0..=top).contains(&v), "{v}");
            low |= v == 0.0;
            high |= v == top;
            if low && high {
                break;
            }
        }
        assert!(low && high, "both ends reached");
    }

    /// `RandomFloat`'s state is its own (0x00C349AC, read and written only by 0x0064EB20): drawing every other stream
    /// leaves its sequence where it was, and drawing it leaves theirs.
    #[test]
    fn random_float_0x0064eb20_shares_no_stream() {
        let mut busy = Randoms::default();
        busy.next_word();
        busy.crt_rand();
        busy.random_below(100);
        busy.look_at_unit();
        busy.symmetric(10);
        busy.random_wait_ms();
        busy.away_goal_below(10);
        let mut quiet = Randoms::default();
        for _ in 0..10 {
            assert_eq!(busy.unit(), quiet.unit());
        }
        let mut drawn = Randoms::default();
        for _ in 0..10 {
            drawn.unit();
        }
        let mut fresh = Randoms::default();
        assert_eq!(drawn.next_word(), fresh.next_word());
        assert_eq!(drawn.crt_rand(), fresh.crt_rand());
        assert_eq!(drawn.random_below(30_000), fresh.random_below(30_000));
        assert_eq!(drawn.symmetric(16384), fresh.symmetric(16384));
    }

    /// A load goes on from where the stream stood, not from a fixed seed: a state handed on carries the sequence (the
    /// exe reseeds neither stream), where a fresh default repeats it from the start.
    #[test]
    fn a_carried_stream_goes_on_and_a_fresh_one_repeats() {
        let mut run = Randoms::default();
        let first = (run.unit(), run.next_word());
        let carried_next = run.unit();
        let mut fresh = Randoms::default();
        assert_eq!((fresh.unit(), fresh.next_word()), first);
        assert_ne!(Randoms::default().unit(), carried_next);
    }

    /// The C runtime's `rand` is its own stream, the classic LCG from seed 1: its first draws are the textbook ones,
    /// and moving it leaves `RandomFloat` and `Random` where they were.
    #[test]
    fn the_crt_rand_is_a_stream_of_its_own() {
        let mut r = Randoms::default();
        assert_eq!(r.crt_rand(), 41);
        assert_eq!(r.crt_rand(), 18467);
        let mut untouched = Randoms::default();
        assert_eq!((r.unit(), r.next_word()), (untouched.unit(), untouched.next_word()));
    }

    /// `srand` (0x008E6A81) writes the seed over the C runtime's state and nothing else: the next draw is the seed's
    /// first (`srand(0)` gives 38, `srand(1)` 41), whatever was drawn before, and the other streams are where they
    /// were.
    #[test]
    fn srand_0x008e6a81_restarts_the_crt_stream_from_its_seed_alone() {
        let mut r = Randoms::default();
        r.crt_rand();
        r.crt_rand();
        r.random_below(10);
        let before = r;
        r.crt_srand(0);
        assert_eq!(r.crt_rand(), 38);
        r.crt_srand(1);
        assert_eq!(r.crt_rand(), 41);
        assert_eq!(r.crt_rand(), 18467);
        let mut other = before;
        other.crt_srand(1);
        other.crt_rand();
        other.crt_rand();
        assert_eq!(r, other, "the state after the seed's draws, whatever came before");
        let mut shared = before;
        assert_eq!(
            r.random_below(30_000),
            shared.random_below(30_000),
            "the shared stream untouched"
        );
    }

    /// The shared stream and the look-at's own are two generators from 0: the first draws are the textbook ones
    /// (41, 18467) of the MSVC LCG, each stream moves alone, and a unit is that draw times the double at 0x00AF7EB0.
    #[test]
    fn the_shared_and_look_at_streams_are_their_own() {
        let mut r = Randoms::default();
        assert_eq!(r.random_below(100000), 38);
        assert_eq!(r.random_below(100000), 7719);
        let mut fresh = Randoms::default();
        assert_eq!(fresh.look_at_unit(), (38.0 * UNIT_SCALE) as f32);
        assert_eq!(fresh.random_unit_float(), (38.0 * UNIT_SCALE) as f32);
        assert_eq!(fresh.random_unit_float(), (7719.0 * UNIT_SCALE) as f32);
        assert_eq!(fresh.random_below(0), 0);
    }

    /// `RandomUnitFloat` (0x0053DEF0) steps the shared state at 0x00C31994 once a call, `state * 0x343FD + 0x269EC3`
    /// wrapping (0x0053DEF6 to 0x0053DF01), from 0 at launch, and each number is the new state's bits 16 to 30
    /// (0x0053DF06, 0x0053DF09) times the double at 0x00AF7EB0, rounded to a float (0x0053DF1A): call after call, the
    /// exe's sequence.
    #[test]
    fn random_unit_float_0x0053def0_steps_the_shared_state_and_scales_bits_16_to_30() {
        let mut r = Randoms::default();
        let mut state = 0u32;
        for _ in 0..1000 {
            state = state.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
            let draw = (state >> LCG_SHIFT) & LCG_MASK;
            assert_eq!(r.random_unit_float(), (f64::from(draw) * UNIT_SCALE) as f32);
        }
    }

    /// `RandomUnitFloat` and `RandomBelow` (0x0053DF70) draw one stream (0x00C31994): from launch the first two draws
    /// are 38 and 7719 whichever function takes each, and the interleaved sequence is the single stream's.
    #[test]
    fn random_unit_float_0x0053def0_shares_its_stream_with_random_below() {
        let mut r = Randoms::default();
        assert_eq!(r.random_unit_float(), (38.0 * UNIT_SCALE) as f32);
        assert_eq!(r.random_below(100_000), 7719);
        let mut s = Randoms::default();
        assert_eq!(s.random_below(100_000), 38);
        assert_eq!(s.random_unit_float(), (7719.0 * UNIT_SCALE) as f32);

        let mut mixed = Randoms::default();
        let mut alone = Randoms::default();
        for i in 0..200 {
            let expected = alone.random_below(32_768);
            if i % 2 == 0 {
                assert_eq!(mixed.random_unit_float(), (f64::from(expected) * UNIT_SCALE) as f32);
            } else {
                assert_eq!(mixed.random_below(32_768), expected);
            }
        }
    }

    /// `RandomBelow(n)` (0x0053DF70) steps the shared state at 0x00C31994 once a call, `state * 0x343FD + 0x269EC3`
    /// wrapping (0x0053DF75 to 0x0053DF80), from 0 at launch, and answers the new state's bits 16 to 30 modulo n,
    /// unsigned (`DIV` at 0x0053DF8F): call after call, the exe's sequence, whatever n each call is given.
    #[test]
    fn random_below_0x0053df70_steps_the_shared_state_and_takes_bits_16_to_30_modulo_n() {
        let mut r = Randoms::default();
        let mut state = 0u32;
        for i in 0..1000u32 {
            let n = [1, 2, 7, 100, 1000, 32767, 32768, u32::MAX][(i % 8) as usize];
            state = state.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
            let draw = (state >> LCG_SHIFT) & LCG_MASK;
            assert_eq!(r.random_below(n), draw % n);
        }
    }

    /// The answer is always below n; for n above 32767 it is the 15-bit draw itself (38, then 7719, from launch); n of
    /// 1 answers 0 but still steps the stream.
    #[test]
    fn random_below_0x0053df70_is_below_n_and_the_draw_itself_past_15_bits() {
        let mut r = Randoms::default();
        assert_eq!(r.random_below(32_768), 38);
        assert_eq!(r.random_below(u32::MAX), 7719);
        let mut one = Randoms::default();
        assert_eq!(one.random_below(1), 0);
        assert_eq!(one.random_below(100_000), 7719);
        let mut s = Randoms::default();
        for n in 1..2000u32 {
            assert!(s.random_below(n) < n);
        }
    }

    /// A roll of 100, as `ReactToCreatureInTheWay` (0x007A3A20) and `LookAt::Update` (0x006CAD80) draw it, gives every
    /// number from 0 to 99 and nothing else.
    #[test]
    fn random_below_0x0053df70_a_roll_of_100_covers_0_to_99() {
        let mut r = Randoms::default();
        let mut seen = [false; 100];
        for _ in 0..100_000 {
            let v = r.random_below(100);
            assert!(v < 100, "{v}");
            seen[v as usize] = true;
        }
        assert!(seen.iter().all(|&s| s));
    }

    /// The shared stream is not `RandomFloat`'s (0x00C349AC) nor the look-at's (0x00C35780): drawing those leaves
    /// `RandomUnitFloat`'s sequence where it was.
    #[test]
    fn random_unit_float_0x0053def0_is_not_moved_by_the_other_unit_streams() {
        let mut busy = Randoms::default();
        busy.unit();
        busy.look_at_unit();
        busy.next_word();
        busy.crt_rand();
        let mut quiet = Randoms::default();
        for _ in 0..10 {
            assert_eq!(busy.random_unit_float(), quiet.random_unit_float());
        }
    }

    /// The number runs from 0 (a draw of 0) to 32767 times the double at 0x00AF7EB0 (a draw of 0x7FFF): that product is
    /// a little under 1, but the float store (0x0053DF1A) rounds it to 1, so both 0 and 1 are reached and nothing past
    /// them.
    #[test]
    fn random_unit_float_0x0053def0_runs_from_zero_to_one_inclusive() {
        let top = (32767.0 * UNIT_SCALE) as f32;
        assert_eq!(top, 1.0);
        let mut r = Randoms::default();
        let (mut low, mut high) = (false, false);
        for _ in 0..2_000_000 {
            let v = r.random_unit_float();
            assert!((0.0..=top).contains(&v), "{v}");
            low |= v == 0.0;
            high |= v == top;
            if low && high {
                break;
            }
        }
        assert!(low && high, "both ends reached");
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

    /// One component's step as `RandomGenerator::Next` (0x004E7050) takes it, from its own word alone: the left shift q
    /// (+0x40), the right shift k - s (+0x20) and the mask `0xFFFFFFFF << (32 - k)` (+0x10), shifted left by s (+0x50).
    fn component_step(z: u32, (k, q, s): (u32, u32, u32)) -> u32 {
        (((z << q) ^ z) >> (k - s)) ^ ((z & (0xFFFF_FFFF << (32 - k))) << s)
    }

    /// Each word steps on its own component, as the constructor (0x004E7510) sets the degrees 31/29/28/25, the left
    /// shifts 6/2/13/3 and the shifts 20/12/7/15: from the launch words the four words step to 0x12D8C633, 0x248EDB6D,
    /// 0x99997AAB and 0x7CFE724D, and the first value is their XOR.
    #[test]
    fn each_word_steps_by_its_own_component() {
        assert_eq!(COMPONENTS, [(31, 6, 20), (29, 2, 12), (28, 13, 7), (25, 3, 15)]);
        let stepped: Vec<u32> = WORDS_LAUNCH
            .iter()
            .zip(COMPONENTS)
            .map(|(&z, c)| component_step(z, c))
            .collect();
        assert_eq!(stepped, [0x12D8_C633, 0x248E_DB6D, 0x9999_7AAB, 0x7CFE_724D]);
        assert_eq!(
            Randoms::default().next_word(),
            0x12D8_C633 ^ 0x248E_DB6D ^ 0x9999_7AAB ^ 0x7CFE_724D
        );
    }

    /// The value returned is the XOR of the four new words (0x004E70D4 to 0x004E70DC), not of the words it began from.
    #[test]
    fn the_value_is_the_xor_of_the_new_words() {
        let first = Randoms::default().next_word();
        assert_eq!(first, 0xD331_15B8);
        assert_ne!(first, WORDS_LAUNCH.iter().fold(0, |x, w| x ^ w));
    }

    /// A word's next value comes from that word alone: over many calls the stream is the XOR of four streams each
    /// stepped apart from the others.
    #[test]
    fn the_words_step_apart_from_one_another() {
        let mut r = Randoms::default();
        let mut words = WORDS_LAUNCH;
        for _ in 0..1000 {
            for (z, &c) in words.iter_mut().zip(&COMPONENTS) {
                *z = component_step(*z, c);
            }
            assert_eq!(r.next_word(), words[0] ^ words[1] ^ words[2] ^ words[3]);
        }
    }

    /// The new words are written back (0x004E7088, 0x004E70A4, 0x004E70BF, 0x004E70D4): the next call goes on from
    /// them, so it gives the sequence's second value, and two generators in the same state give the same sequence.
    #[test]
    fn the_state_carries_to_the_next_call() {
        let mut r = Randoms::default();
        let first = r.next_word();
        let second = r.next_word();
        let twice: Vec<u32> = WORDS_LAUNCH
            .iter()
            .zip(COMPONENTS)
            .map(|(&z, c)| component_step(component_step(z, c), c))
            .collect();
        assert_eq!(second, twice[0] ^ twice[1] ^ twice[2] ^ twice[3]);
        assert_ne!(second, first);
        let mut a = Randoms::default();
        let mut b = Randoms::default();
        assert!((0..100).all(|_| a.next_word() == b.next_word()));
    }

    /// Each component's minimum seed, `1 << (k - s)` (`RandomGenerator::Seed` 0x004E7162 to 0x004E71AD).
    fn minimums() -> [u32; 4] {
        COMPONENTS.map(|(k, _, s)| 1 << (k - s))
    }

    /// The first value drawn after `Seed` left these words: Seed's own step (0x004E71BC), then the draw's.
    fn first_after_seed(words: [u32; 4]) -> u32 {
        let twice: Vec<u32> = words
            .iter()
            .zip(COMPONENTS)
            .map(|(&z, c)| component_step(component_step(z, c), c))
            .collect();
        twice[0] ^ twice[1] ^ twice[2] ^ twice[3]
    }

    /// A seed above its component's minimum (2^11, 2^17, 2^21, 2^10) takes its word's place.
    #[test]
    fn a_seed_above_its_minimum_replaces_its_word() {
        assert_eq!(minimums(), [1 << 11, 1 << 17, 1 << 21, 1 << 10]);
        let seeds = minimums().map(|m| m + 1);
        let mut r = Randoms::default();
        r.seed(seeds);
        assert_eq!(r.next_word(), first_after_seed(seeds));
        let seeds = [0xDEAD_BEEF, 0x8000_0000, 0xFFFF_FFFF, 0x1234_5678];
        let mut r = Randoms::default();
        r.seed(seeds);
        assert_eq!(r.next_word(), first_after_seed(seeds));
    }

    /// A seed at or below its minimum, the minimum itself or 0 among them, leaves its word as it was (the unsigned
    /// `JBE` at 0x004E7175, 0x004E7188, 0x004E71A0 and 0x004E71B5).
    #[test]
    fn a_seed_at_or_below_its_minimum_keeps_the_word() {
        for seeds in [minimums(), [0; 4], minimums().map(|m| m - 1), [1; 4]] {
            let mut r = Randoms::default();
            r.seed(seeds);
            assert_eq!(r.next_word(), first_after_seed(WORDS_LAUNCH), "seeds {seeds:x?}");
        }
    }

    /// Each seed is judged against its own component's minimum: a seed of 2^12 is above word 0's minimum (2^11) and
    /// word 3's (2^10) but not word 1's (2^17) or word 2's (2^21), and one refused seed leaves the others kept.
    #[test]
    fn each_seed_is_judged_by_its_own_component() {
        let mut r = Randoms::default();
        r.seed([1 << 12; 4]);
        assert_eq!(
            r.next_word(),
            first_after_seed([1 << 12, WORDS_LAUNCH[1], WORDS_LAUNCH[2], 1 << 12])
        );
        let mut r = Randoms::default();
        r.seed([0, 0x7777_7777, 0, 0x5555_5555]);
        assert_eq!(
            r.next_word(),
            first_after_seed([WORDS_LAUNCH[0], 0x7777_7777, WORDS_LAUNCH[2], 0x5555_5555])
        );
    }

    /// Seed steps the generator once and drops the value (0x004E71BC): with every seed refused, the first draw after it
    /// is the launch words' second value, not their first.
    #[test]
    fn seeding_steps_the_generator_once() {
        let mut stream = Randoms::default();
        let first = stream.next_word();
        let second = stream.next_word();
        let mut seeded = Randoms::default();
        seeded.seed([0; 4]);
        let drawn = seeded.next_word();
        assert_eq!(drawn, second);
        assert_ne!(drawn, first);
    }

    /// Seed sets the parameters Next steps by, the mask all ones << (32 - k) and the right shift k - s: the stream
    /// after seeding goes on by them, draw after draw.
    #[test]
    fn the_stream_after_seeding_steps_by_the_seeded_masks_and_shifts() {
        let seeds = [0x0BAD_F00D, 0xCAFE_BABE, 0x0F0F_0F0F, 0xFEDC_BA98];
        let mut r = Randoms::default();
        r.seed(seeds);
        let mut words = seeds;
        for (z, &c) in words.iter_mut().zip(&COMPONENTS) {
            *z = component_step(*z, c);
        }
        for _ in 0..1000 {
            for (z, &c) in words.iter_mut().zip(&COMPONENTS) {
                *z = component_step(*z, c);
            }
            assert_eq!(r.next_word(), words[0] ^ words[1] ^ words[2] ^ words[3]);
        }
    }

    /// The constructor's fixed words before any seed (0x004E755B to 0x004E756F): the state a default generator holds,
    /// whose first value is the XOR of their first steps.
    #[test]
    fn construction_begins_from_the_fixed_words() {
        assert_eq!(WORDS_LAUNCH, [0x1745_D12D, 0x2492_48ED, 0x3333_32F9, 0x383E_F9FA]);
        let stepped: Vec<u32> = WORDS_LAUNCH
            .iter()
            .zip([(31, 6, 20), (29, 2, 12), (28, 13, 7), (25, 3, 15)])
            .map(|(&z, c)| component_step(z, c))
            .collect();
        assert_eq!(
            Randoms::default().next_word(),
            stepped[0] ^ stepped[1] ^ stepped[2] ^ stepped[3]
        );
    }

    /// The constructor's components (0x004E7576 to 0x004E75C3): degrees 31/29/28/25 at +0x30, left shifts 6/2/13/3 at
    /// +0x40 and shifts 20/12/7/15 at +0x50, in word order.
    #[test]
    fn construction_fixes_the_four_components() {
        assert_eq!(COMPONENTS.map(|(k, _, _)| k), [31, 29, 28, 25]);
        assert_eq!(COMPONENTS.map(|(_, q, _)| q), [6, 2, 13, 3]);
        assert_eq!(COMPONENTS.map(|(_, _, s)| s), [20, 12, 7, 15]);
    }

    /// The four seed words go to `Seed` in word order (the pushes at 0x004E76BD to 0x004E76C0, the first piece's word
    /// last): each lands on its own word, and the generator is left one step past them, so the first draw after
    /// construction is the second step. Swapping two seeds gives another stream.
    #[test]
    fn construction_seeds_the_words_in_order_and_is_left_one_step_past_them() {
        let seeds = [0x1111_1111, 0x2222_2222, 0x3333_3333, 0x4444_4444];
        let mut r = Randoms::default();
        r.seed(seeds);
        let drawn = r.next_word();
        assert_eq!(drawn, first_after_seed(seeds));
        assert_ne!(drawn, first_after_seed([seeds[3], seeds[2], seeds[1], seeds[0]]));
        let once: Vec<u32> = seeds
            .iter()
            .zip(COMPONENTS)
            .map(|(&z, c)| component_step(z, c))
            .collect();
        assert_ne!(drawn, once[0] ^ once[1] ^ once[2] ^ once[3]);
    }

    /// The seeds are fresh entropy at each construction (0x004E75DB, 0x004E75E9): two launches' streams differ, and
    /// neither is the stream of the fixed words, seeded or not.
    #[test]
    fn construction_seeds_from_fresh_entropy_each_launch() {
        let draws = |mut r: Randoms| -> Vec<u32> { (0..4).map(|_| r.next_word()).collect() };
        let (a, b) = (draws(Randoms::from_entropy()), draws(Randoms::from_entropy()));
        assert_ne!(a, b);
        let mut refused = Randoms::default();
        refused.seed([0; 4]);
        for fixed in [draws(Randoms::default()), draws(refused)] {
            assert_ne!(a, fixed);
            assert_ne!(b, fixed);
        }
    }

    /// `MovementPath::RandomWaitMs` (0x00A62AE0, 0x00A62AEB to 0x00A62AF6): each wait steps its own seed (0x00C4C364)
    /// once by the MSVC generator from 0, and the step persists into the next call: from launch the draws are the CRT's
    /// 38, 7719, 21238, 2437.
    #[test]
    fn random_wait_ms_steps_its_own_seed_once_per_call() {
        let mut r = Randoms::default();
        let span = WAIT_MAX_MS - WAIT_MIN_MS;
        for draw in [38u32, 7719, 21238, 2437] {
            assert_eq!(r.random_wait_ms(), (draw % span + WAIT_MIN_MS) as i32);
        }
    }

    /// 0x00A62B02 and 0x00A62B05: the draw is bits 16 to 30 of the generator's new seed, followed step by step from 0.
    #[test]
    fn random_wait_ms_draws_the_generators_fifteen_bits() {
        let mut r = Randoms::default();
        let mut seed = 0u32;
        for _ in 0..200 {
            seed = seed.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
            let draw = (seed >> LCG_SHIFT) & LCG_MASK;
            assert_eq!(
                r.random_wait_ms(),
                (draw % (WAIT_MAX_MS - WAIT_MIN_MS) + WAIT_MIN_MS) as i32
            );
        }
    }

    /// 0x00A62B0A to 0x00A62B13: the draw modulo the bounds' span (`s_randomWaitMaxMs` - `s_randomWaitMinMs`, 400 -
    /// 200), plus the lower: the first wait is 238 ms, and the waits cover 200 to 399 ms and nothing else.
    #[test]
    fn random_wait_ms_answers_the_draw_modulo_the_span_plus_the_lower_bound() {
        let mut r = Randoms::default();
        assert_eq!(r.random_wait_ms(), 238);
        let waits: Vec<i32> = (0..20_000).map(|_| r.random_wait_ms()).collect();
        let (min, max) = (WAIT_MIN_MS as i32, WAIT_MAX_MS as i32);
        assert!(waits.iter().all(|w| (min..max).contains(w)));
        assert!(
            waits.contains(&min) && waits.contains(&(max - 1)),
            "both ends of the span are reached"
        );
    }

    /// The wait's stream (0x00C4C364) is not the shared one (0x00C31994) `RandomBelow` (0x0053DF70) draws:
    /// `ReactToCreatureInTheWay` (0x007A3A20) rolls on the shared stream and then waits on its own, and neither draw
    /// moves the other's stream.
    #[test]
    fn random_wait_ms_and_random_below_keep_their_own_streams() {
        let mut r = Randoms::default();
        assert_eq!(r.random_below(100), 38);
        assert_eq!(r.random_wait_ms(), 238, "the roll left the wait's stream at launch");
        assert_eq!(
            r.random_below(100),
            7719 % 100,
            "the wait left the shared stream where the roll put it"
        );
        assert_eq!(r.random_wait_ms(), 7719 % 200 + 200);
        let mut fresh = Randoms::default();
        fresh.random_wait_ms();
        fresh.random_wait_ms();
        assert_eq!(
            fresh.symmetric(360),
            38 - 360,
            "nor does it move RandomSymmetric's stream"
        );
    }

    /// `ChooseAwayGoal::s_randomSeed` (0x00C389D8): the MSVC generator on a seed of its own, from 0 its first draw the
    /// known 38, modulo the bound; it moves neither the shared stream nor `Random`.
    #[test]
    fn choose_away_goal_0x007a5450_draws_its_own_stream() {
        let mut r = Randoms::default();
        assert_eq!(r.away_goal_below(720), 38);
        assert_eq!(r.away_goal_below(20), 7719 % 20);
        assert_eq!(r.away_goal_below(0), 0);
        let mut fresh = Randoms::default();
        assert_eq!(r.random_below(100000), fresh.random_below(100000));
        assert_eq!(r.next_word(), fresh.next_word());
    }

    /// 0x00AF7EB0 and 0x00AF7EB8 hold 1/32767 and 2/32767 rounded to floats and widened back to doubles: each a little
    /// under the true double, so the top draw, 32767, gives a little under 1 (and under 2).
    #[test]
    fn the_draw_scales_are_floats_widened() {
        assert_eq!(UNIT_SCALE, f64::from((1.0f64 / 32767.0) as f32));
        assert_eq!(SIGNED_UNIT_SCALE, f64::from((2.0f64 / 32767.0) as f32));
        const { assert!(UNIT_SCALE < 1.0 / 32767.0 && SIGNED_UNIT_SCALE < 2.0 / 32767.0) };
        const { assert!(32767.0 * UNIT_SCALE < 1.0) };
    }
}
