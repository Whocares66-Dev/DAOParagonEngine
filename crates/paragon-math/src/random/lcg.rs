//! MSVC linear congruential generator streams (`rand`, `RandomFloat`, `RandomBelow`, `RandomSymmetric`, wait, look-at,
//! and away-goal draws) on [`Randoms`].

use super::{Randoms, UNIT_SCALE};

/// The MSVC generator's multiplier (`IMUL EAX, EAX, 0x343fd` at 0x00A62AEB in `MovementPath::RandomWaitMs` 0x00A62AE0).
pub(super) const LCG_MULTIPLIER: u32 = 0x343FD;
/// Its increment (`ADD EAX, 0x269ec3` at 0x00A62AF1 in `MovementPath::RandomWaitMs` 0x00A62AE0).
pub(super) const LCG_INCREMENT: u32 = 0x0026_9EC3;
/// The bits drawn (`SHR EAX, 0x10` at 0x00A62B02 in `MovementPath::RandomWaitMs` 0x00A62AE0).
pub(super) const LCG_SHIFT: u32 = 16;
/// The mask of the drawn bits (`AND EAX, 0x7fff` at 0x00A62B05 in `MovementPath::RandomWaitMs` 0x00A62AE0).
pub(super) const LCG_MASK: u32 = 0x7FFF;
/// The wait's lower bound in ms (`s_randomWaitMinMs` 0x00C1CEC4, read at 0x00A62AE5 in `MovementPath::RandomWaitMs`
/// 0x00A62AE0), data of 200.
pub(super) const WAIT_MIN_MS: u32 = 200;
/// The wait's upper bound in ms (`s_randomWaitMaxMs` 0x00C1CEC8, read at 0x00A62AFC in `MovementPath::RandomWaitMs`
/// 0x00A62AE0), data of 400.
pub(super) const WAIT_MAX_MS: u32 = 400;

/// Steps an MSVC `rand` state once and returns bits 16..=30 (`0..=32767`): every stream of the exe's own (each its own
/// global, its state kept by its owner) and the C runtime's.
#[inline]
pub fn lcg_draw(state: &mut u32) -> u32 {
    *state = state.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
    (*state >> LCG_SHIFT) & LCG_MASK
}

impl Randoms {
    /// The C runtime's `srand(seed)` (0x008E6A81): the seed written over the stream's state (`_holdrand`), so the next
    /// [`Randoms::crt_rand`] is the seed's first draw. Its callers are listed at the stream ([`Randoms`]' `crt`).
    #[inline]
    pub fn crt_srand(&mut self, seed: u32) {
        self.crt = seed;
    }

    /// The C runtime's `rand()`: `_holdrand * 0x343FD + 0x269EC3`, bits 16 to 30 (0 to 32767); what the idle twitch's
    /// countdown and pick draw (`ResetTwitchCountdown` 0x006A59D0, `PickPauseTwitchAnimation` 0x006A01E0).
    #[inline]
    pub fn crt_rand(&mut self) -> u32 {
        lcg_draw(&mut self.crt)
    }

    /// `RandomBelow(n)` (0x0053DF70): the shared stream's next 15 bits modulo `n` (a roll of 100 for the look-at's
    /// glance). `n` of 0 is a divide fault in the exe; here 0, with no draw.
    #[inline]
    pub fn random_below(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        lcg_draw(&mut self.shared) % n
    }

    /// `RandomUnitFloat()` (0x0053DEF0): the shared stream's next 15 bits times [`UNIT_SCALE`] (`FMUL` at 0x0053DF14),
    /// 0 to 1.
    #[inline]
    pub fn random_unit_float(&mut self) -> f32 {
        (f64::from(lcg_draw(&mut self.shared)) * UNIT_SCALE) as f32
    }

    /// The look-at's own stream (`LookAt::Update`'s `s_randomSeed`, 0x00C35780): the next 15 bits times [`UNIT_SCALE`]
    /// (`AND EDI, 0x7fff` at 0x006CB20A, `FMUL` at 0x006CB21B).
    #[inline]
    pub fn look_at_unit(&mut self) -> f32 {
        (f64::from(lcg_draw(&mut self.look_at)) * UNIT_SCALE) as f32
    }

    /// `RandomSymmetric(n)` (0x0073D540): the next 15 bits of the stream at 0x00C36C10 modulo 2n, less n, so from -n to
    /// n - 1 for a positive n. The divisor is `n + n` wrapped (`LEA` at 0x0073D563) and the division signed (`IDIV` at
    /// 0x0073D566), so the remainder keeps the draw's sign and a negative n gives `draw % -2n - n`, from -n up; the
    /// `SUB` at 0x0073D56B wraps. A divisor of 0 (n of 0 or `i32::MIN`) is a divide fault in the exe; here 0, with no
    /// draw.
    #[inline]
    pub fn symmetric(&mut self, n: i32) -> i32 {
        let divisor = n.wrapping_mul(2);
        if divisor == 0 {
            return 0;
        }
        let draw = lcg_draw(&mut self.symmetric) as i32;
        draw.wrapping_rem(divisor).wrapping_sub(n)
    }

    /// The next 15 bits of the stream at 0x00C36C10 (`RandomSymmetric`'s, 0x0073D540) modulo `n`, as
    /// `CCArea::FanSearch` draws its jitter inline (0x0073E0AD to 0x0073E0EA). `n` of 0 answers 0 with no draw.
    #[inline]
    pub fn symmetric_stream_below(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        lcg_draw(&mut self.symmetric) % n
    }

    /// `MovementPath::RandomWaitMs` (0x00A62AE0): the next 15 bits of its own stream modulo the span of the wait's
    /// bounds, plus the lower. The bounds (`s_randomWaitMinMs` 0x00C1CEC4 = 200, `s_randomWaitMaxMs` 0x00C1CEC8 = 400,
    /// initialised data nothing writes) give 200 to 399 ms.
    #[inline]
    pub fn random_wait_ms(&mut self) -> i32 {
        (lcg_draw(&mut self.wait) % (WAIT_MAX_MS - WAIT_MIN_MS) + WAIT_MIN_MS) as i32
    }

    /// `CSSubActionHandler::ChooseAwayGoal`'s draw (0x007A5450, inline at 0x007A54CE and 0x007A5623): the next 15 bits
    /// of its own stream ([`Self::away_goal`]'s) modulo `n`. `n` of 0 answers 0 with no draw.
    #[inline]
    pub fn away_goal_below(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        lcg_draw(&mut self.away_goal) % n
    }

    /// `RandomFloat()` (0x0064EB20): MSVC's `rand` on its own state, bits 16 to 30 times [`UNIT_SCALE`] (`FMUL` at
    /// 0x0064EB4C), so 0 to 1 inclusive.
    #[inline]
    pub fn unit(&mut self) -> f32 {
        (f64::from(lcg_draw(&mut self.float)) * UNIT_SCALE) as f32
    }
}
