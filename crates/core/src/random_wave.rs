//! `Animation::RandomWaveController<float>`: the wave a point light's flicker multiplier (the node's +0x1BC) follows, for a
//! layout's lamp and an effect's alike (`ObjectNodePointLightBlueprint::Instantiate` 0x0055FAC0 makes it only for an
//! IntensityVariation above 0).
//!
//! As read: a random number is `rand15 * [0x00AF7EB8] - 1`, in [-1, 1), from the C runtime's generator
//! `seed * 0x343FD + 0x269EC3`, `(seed >> 16) & 0x7FFF`, one seed for all controllers (`Animation::g_randomWaveSeed`
//! 0x00C39778, in the data as 0, touched by nothing else). The constructor (0x008155F0) draws three: the first cycle's
//! length `period + r * delta` (a double), the value to start from `base + r * variation * base` and the value to go to,
//! likewise. `Update(dt)` (0x008156E0) adds dt to the time gone; while the time is within the cycle it writes
//! `from * (1 - h) + to * h`, h the smoothstep `x * x * (3 - 2x)` (the 3.0 at 0x00AF0C38) of x = time / cycle. Past the
//! cycle's end the time goes to 0 (no carry), the cycle is redrawn, `from` takes `to`, `to` is redrawn, and `from` is
//! written.
//!
//! **The ease is broken in vanilla and the quirk is kept**: the clamp of x (0x00815791-0x008157B3) takes the branch that
//! stores 0 whenever x is not above 1 (and a time within the cycle never is), so h is always 0 and the light holds `from`
//! the whole cycle, then steps to the next value at the cycle's end. Hence a torch steps between brightnesses, each held
//! for a cycle (the data's, mostly 0.075 s give or take 0.025: a strobe, as the original's).


/// The generator's seed, `Animation::g_randomWaveSeed` (0x00C39778), 0 at the start.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct RandomWaveSeed(pub u32);

impl RandomWaveSeed {
    /// One draw in [-1, 1) (the constructor's and `Update`'s `rand * [0x00AF7EB8] - 1`).
    pub fn draw(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(0x343FD).wrapping_add(0x269EC3);
        let r = (self.0 >> 16) & 0x7FFF;
        (f64::from(r) * crate::random::SIGNED_UNIT_SCALE - 1.0) as f32
    }
}

/// `Animation::RandomWaveController<float>` (0x30 bytes).
#[derive(Clone, Debug, PartialEq)]
pub struct RandomWave {
    base: f32,
    variation: f32,
    period: f32,
    period_delta: f32,
    from: f32,
    to: f32,
    cycle: f64,
    time: f64,
}

impl RandomWave {
    /// The constructor (0x008155F0): three draws, cycle length, `from`, `to`.
    pub fn new(base: f32, variation: f32, period: f32, period_delta: f32, seed: &mut RandomWaveSeed) -> Self {
        let cycle = f64::from(seed.draw() * period_delta + period);
        let amplitude = base * variation;
        let from = seed.draw() * amplitude + base;
        let to = amplitude * seed.draw() + base;
        Self {
            base,
            variation,
            period,
            period_delta,
            from,
            to,
            cycle,
            time: 0.0,
        }
    }

    /// `Update` (0x008156E0): the value written to the target after `dt` seconds.
    pub fn update(&mut self, dt: f64, seed: &mut RandomWaveSeed) -> f32 {
        self.time += dt;
        if self.time <= self.cycle {
            let x = quirk_clamp((self.time / self.cycle) as f32);
            let h = x * x * (3.0 - 2.0 * x);
            return (1.0 - h) * self.from + self.to * h;
        }
        self.time = 0.0;
        self.cycle = f64::from(seed.draw() * self.period_delta + self.period);
        self.from = self.to;
        self.to = self.variation * self.base * seed.draw() + self.base;
        self.from
    }
}

/// The clamp of x as vanilla compiles it (0x00815791-0x008157B3): the branch for "x not above 1" stores 0, and so does
/// "x not below 0" after it, whatever x (a number that is not one fails both compares and also stores 0), so the share
/// is always 0 and the ease never leaves its first value. Kept as the game has it.
fn quirk_clamp(_x: f32) -> f32 {
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_generator_is_the_c_runtime_s() {
        let mut seed = RandomWaveSeed(0);
        // 0 * 0x343FD + 0x269EC3 = 0x269EC3; >> 16 = 0x26; & 0x7FFF = 38.
        let first = seed.draw();
        assert_eq!(seed.0, 0x0026_9EC3);
        assert!((first - (38.0 * 6.1037e-5 - 1.0)).abs() < 1e-4);
    }

    /// The draw's scale is the double the exe holds at 0x00AF7EB8: 2/32767 as a float, widened, a little under the double
    /// 2/32767. The greatest draw, 32767, therefore falls short of 1 by more than the double's would.
    #[test]
    fn a_draw_is_scaled_by_the_float_the_exe_holds_widened() {
        // The seed whose next state's 15 bits are all set is not searched for: the scale is tested on the bits themselves.
        let greatest = (f64::from(0x7FFFu32) * crate::random::SIGNED_UNIT_SCALE - 1.0) as f32;
        assert_eq!(
            greatest,
            (f64::from(0x7FFFu32) * f64::from((2.0f64 / 32767.0) as f32) - 1.0) as f32
        );
        assert!(f64::from(0x7FFFu32) * crate::random::SIGNED_UNIT_SCALE < 2.0);
    }

    #[test]
    fn the_ease_is_broken_as_vanilla_s_is() {
        let mut seed = RandomWaveSeed(0);
        let mut wave = RandomWave::new(1.0, 0.4, 0.075, 0.025, &mut seed);
        let from = wave.from;
        // Within a cycle every call writes `from`: the share x is clamped to 0.
        for _ in 0..3 {
            assert_eq!(wave.update(0.001, &mut seed), from);
        }
        // Past the end the next value is stepped to, at once.
        let to = wave.to;
        let stepped = wave.update(1.0, &mut seed);
        assert_eq!(stepped, to);
        assert_eq!(wave.time, 0.0);
        assert_ne!(wave.to, to);
    }

    #[test]
    fn a_value_stays_within_the_variation() {
        let mut seed = RandomWaveSeed(0);
        let mut wave = RandomWave::new(1.0, 0.3, 0.075, 0.025, &mut seed);
        for _ in 0..1000 {
            let v = wave.update(0.02, &mut seed);
            assert!((0.7 - 1e-4..=1.3 + 1e-4).contains(&v), "{v}");
        }
    }
}
