//! A point light's flicker: the wave its multiplier (the node's +0x1BC) follows,
//! `Animation::RandomWaveController<float>`.
//!
//! A light whose blueprint has an intensity variation above 0 gets a wave when it is made
//! (`ObjectNodePointLightBlueprint::Instantiate` 0x0055FAC0), a layout's torch and an effect's glow alike. The wave
//! holds one value through a cycle, then steps to the next:
//! 1. made (0x008155F0): three draws, the first cycle's length (the period give or take its delta), the value it holds
//!    (1 give or take the variation) and the value it will step to;
//! 2. each update (0x008156E0, from the model's controllers, `Object::UpdateControllers` 0x00547580): the time in the
//!    cycle runs on by the frame's time; past the cycle's end the time starts again from 0, a new length is drawn, the
//!    held value takes the one it was to step to, and a new one of those is drawn.
//!
//! The exe writes an ease between the two values that its compiled clamp always cuts to 0 (0x00815791 to 0x008157B3),
//! so the value never moves within a cycle: a torch steps between brightnesses, each held for a cycle (the data's are
//! mostly 0.075 s give or take 0.025). Every wave draws from one generator (`Animation::g_randomWaveSeed` 0x00C39778, 0
//! at the start, MSVC's `rand`), so the order the waves are made and updated in decides which values each light gets;
//! the sequence is the renderer's own (contract 10), its distribution the game's.

/// The waves' one generator, `Animation::g_randomWaveSeed` (0x00C39778), 0 at the start.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaveSeed(pub u32);

/// MSVC's `rand` step (`seed * 0x343FD + 0x269EC3`, bits 16 to 30).
const RAND_MULTIPLIER: u32 = 0x343FD;
const RAND_INCREMENT: u32 = 0x0026_9EC3;
const RAND_SHIFT: u32 = 16;
const RAND_MASK: u32 = 0x7FFF;

impl WaveSeed {
    /// One draw in [-1, 1]: the next 15 bits times 2/32767 (the double at 0x00AF7EB8), less 1.
    pub fn draw(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(RAND_MULTIPLIER).wrapping_add(RAND_INCREMENT);
        let bits = (self.0 >> RAND_SHIFT) & RAND_MASK;
        (f64::from(bits) * paragon_math::random::SIGNED_UNIT_SCALE - 1.0) as f32
    }
}

/// The value a light's multiplier has before its first update, and the base the wave varies about (the node's 1, handed
/// to the controller as both its target's value and its start, 0x0055FC3E).
const BASE: f32 = 1.0;

/// A light's flicker wave (`Animation::RandomWaveController<float>`, 0x30 bytes).
#[derive(Clone, Debug, PartialEq)]
pub struct Wave {
    variation: f32,
    period: f32,
    period_delta: f32,
    /// The value held through this cycle.
    held: f32,
    /// The value the next cycle holds.
    next: f32,
    cycle: f32,
    time: f32,
}

impl Wave {
    /// The wave of a blueprint's `IntensityVariation`, `IntensityPeriod` and `IntensityPeriodDelta` (bp+0x148, +0x14C,
    /// +0x150), if it has one: only a variation above 0 flickers (0x0055FC08). Made, it draws three values
    /// (0x008155F0).
    pub fn of(variation: f32, period: f32, period_delta: f32, seed: &mut WaveSeed) -> Option<Self> {
        if variation.is_nan() || variation <= 0.0 {
            return None;
        }
        let cycle = period + seed.draw() * period_delta;
        let held = BASE + seed.draw() * variation * BASE;
        let next = BASE + seed.draw() * variation * BASE;
        Some(Self {
            variation,
            period,
            period_delta,
            held,
            next,
            cycle,
            time: 0.0,
        })
    }

    /// One update (0x008156E0) after `dt` seconds: the multiplier the light has now.
    pub fn update(&mut self, dt: f32, seed: &mut WaveSeed) -> f32 {
        self.time += dt;
        if self.time > self.cycle {
            self.time = 0.0;
            self.cycle = self.period + seed.draw() * self.period_delta;
            self.held = self.next;
            self.next = BASE + seed.draw() * self.variation * BASE;
        }
        self.held
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The waves' generator is MSVC's `rand` (0x008155F0): the seed steps as `seed * 0x343FD + 0x269EC3`, and a draw is
    /// its bits 16 to 30 times 2/32767, less 1, in [-1, 1].
    #[test]
    fn a_draw_is_the_c_runtimes_next_bits_scaled_to_minus_one_to_one() {
        let mut seed = WaveSeed(0);
        let first = seed.draw();
        assert_eq!(seed.0, RAND_INCREMENT);
        assert!((first - ((RAND_INCREMENT >> RAND_SHIFT) as f32 * 2.0 / 32767.0 - 1.0)).abs() < 1e-6);
        for _ in 0..10_000 {
            assert!((-1.0..=1.0).contains(&seed.draw()));
        }
    }

    /// A wave is made with three draws (the cycle, the value held, the next) and each step past a cycle's end takes two
    /// (the cycle and the next value); the value stepped to is the one drawn a cycle before (0x008155F0, 0x008156E0).
    #[test]
    fn a_wave_draws_three_when_made_and_two_a_step() {
        let mut seed = WaveSeed(0);
        let mut wave = Wave::of(0.5, 0.1, 0.0, &mut seed).unwrap();
        let mut reference = WaveSeed(0);
        let drawn: Vec<f32> = (0..5).map(|_| reference.draw()).collect();
        assert!((wave.update(0.0, &mut seed) - (1.0 + drawn[1] * 0.5)).abs() < 1e-6);
        assert!((wave.update(0.2, &mut seed) - (1.0 + drawn[2] * 0.5)).abs() < 1e-6);
        assert_eq!(seed, reference);
    }

    /// Only a variation above 0 flickers (0x0055FC08): 0, a negative one and NaN make no wave and draw nothing.
    #[test]
    fn only_a_variation_above_zero_flickers() {
        let mut seed = WaveSeed(0);
        for steady in [0.0, -1.0, f32::NAN] {
            assert!(Wave::of(steady, 0.075, 0.025, &mut seed).is_none());
        }
        assert_eq!(seed, WaveSeed(0));
    }
}
