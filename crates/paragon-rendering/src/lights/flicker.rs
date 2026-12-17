//! A point light's flicker: the wave its multiplier (the node's +0x1BC) follows,
//! `Animation::RandomWaveController<float>`.
//!
//! A light whose blueprint has an intensity variation above 0 gets a wave when it is made
//! (`ObjectNodePointLightBlueprint::Instantiate` 0x0055FAC0), a layout's torch and an effect's glow alike.
//! 1. made (0x008155F0): three draws, the first cycle's length (the period give or take its delta), the value it starts
//!    from (1 give or take the variation) and the target value it eases toward;
//! 2. each update (0x008156E0, from the model's controllers, `Object::UpdateControllers` 0x00547580): the time in the
//!    cycle runs on by the frame's time; past the cycle's end the time starts again from 0, a new length is drawn, the
//!    start value takes the previous target, and a new target is drawn.
//!
//! Vanilla bug fix (DAOLib `src/fix/LightFlicker.cpp`, issues #150 & #313): the original exe's compiled clamp zeroes
//! out the ease between `held` and `next` (0x00815791..0x008157B3), causing torches and fires to strobe abruptly up to
//! 20x/sec (data periods are mostly 0.075 s ± 0.025 s). Here we smoothstep-ease between `held` and `next` and stretch
//! cycles shorter than [`SHORTEST_PERIOD`] (0.5 s) while preserving each light's relative spread and swing depth.
//! Every wave draws from one generator (`Animation::g_randomWaveSeed` 0x00C39778, 0 at the start, MSVC's `rand`).

/// The waves' one generator, `Animation::g_randomWaveSeed` (0x00C39778), 0 at the start.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaveSeed(pub u32);

/// MSVC's `rand` step (`seed * 0x343FD + 0x269EC3`, bits 16 to 30).
const RAND_MULTIPLIER: u32 = 0x343FD;
const RAND_INCREMENT: u32 = 0x0026_9EC3;
const RAND_SHIFT: u32 = 16;
const RAND_MASK: u32 = 0x7FFF;

/// Shortest average cycle length in seconds (DAOLib `LightFlicker.cpp` `kShortestPeriod`, issues #150 & #313).
/// Slower lights keep their authored period; faster lights have their period and spread stretched proportionally.
const SHORTEST_PERIOD: f32 = 0.5;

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

/// Stretch a drawn cycle length when the authored average period is faster than [`SHORTEST_PERIOD`].
fn stretch_cycle(period: f32, cycle: f32) -> f32 {
    if period > 0.0 && period < SHORTEST_PERIOD {
        cycle * (SHORTEST_PERIOD / period)
    } else {
        cycle
    }
}

/// A light's flicker wave (`Animation::RandomWaveController<float>`, 0x30 bytes).
#[derive(Clone, Debug, PartialEq)]
pub struct Wave {
    variation: f32,
    period: f32,
    period_delta: f32,
    /// The starting value of this cycle.
    held: f32,
    /// The target value this cycle eases toward.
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
        let cycle = stretch_cycle(period, period + seed.draw() * period_delta);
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

    /// One update (0x008156E0, eased per DAOLib #150/#313) after `dt` seconds: the multiplier the light has now.
    pub fn update(&mut self, dt: f32, seed: &mut WaveSeed) -> f32 {
        self.time += dt;
        if self.time > self.cycle {
            self.time = 0.0;
            self.cycle = stretch_cycle(self.period, self.period + seed.draw() * self.period_delta);
            self.held = self.next;
            self.next = BASE + seed.draw() * self.variation * BASE;
            return self.held;
        }
        let ratio = self.time / self.cycle;
        let x = if ratio > 0.0 { ratio.min(1.0) } else { 0.0 };
        let h = x * x * (3.0 - 2.0 * x);
        (1.0 - h) * self.held + h * self.next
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

    /// A wave is made with three draws (the cycle, the start value, the next) and each step past a cycle's end takes
    /// two (the cycle and the next value); cycles faster than 0.5 s are stretched and mid-cycle values smoothstep-ease
    /// from `held` to `next` (DAOLib #150, #313).
    #[test]
    fn a_wave_draws_three_when_made_eases_mid_cycle_and_draws_two_on_rollover() {
        let mut seed = WaveSeed(0);
        let mut wave = Wave::of(0.5, 0.1, 0.0, &mut seed).unwrap();
        let mut reference = WaveSeed(0);
        let drawn: Vec<f32> = (0..5).map(|_| reference.draw()).collect();
        let from = 1.0 + drawn[1] * 0.5;
        let to = 1.0 + drawn[2] * 0.5;
        // Period 0.1 s is stretched to SHORTEST_PERIOD (0.5 s).
        assert!((wave.update(0.0, &mut seed) - from).abs() < 1e-6);
        // Halfway through the stretched 0.5 s cycle: smoothstep(0.5) == 0.5.
        assert!((wave.update(0.25, &mut seed) - 0.5 * (from + to)).abs() < 1e-6);
        // Past the 0.5 s cycle end: rolls over to `to` and draws two new values.
        assert!((wave.update(0.3, &mut seed) - to).abs() < 1e-6);
        assert_eq!(seed, reference);
    }

    /// Slower lights (period >= 0.5 s) keep their authored period unstretched.
    #[test]
    fn slower_lights_keep_their_authored_period() {
        let mut seed = WaveSeed(42);
        let mut wave = Wave::of(0.5, 1.0, 0.0, &mut seed).unwrap();
        let start = wave.update(0.0, &mut seed);
        let mid = wave.update(0.5, &mut seed);
        assert_ne!(start, mid);
        let end_before_rollover = wave.update(0.49, &mut seed);
        assert!((end_before_rollover - wave.next).abs() < 0.01);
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

    /// RandomWaveController::Update 0x008156E0 zeroes the fraction until the strict rollover.
    #[test]
    fn geometry_proof_wave_holds_the_value_within_a_cycle() {
        let mut seed = WaveSeed::default();
        let mut wave = Wave::of(0.5, 1.0, 0.0, &mut seed).unwrap();
        let start = wave.update(0.0, &mut seed);
        assert_eq!(wave.update(0.5, &mut seed), start);
    }

    /// RandomWaveController 0x008155F0 and Update 0x008156E0 keep the authored period with zero spread.
    #[test]
    fn geometry_proof_short_wave_consumes_two_draws_on_rollover() {
        let mut seed = WaveSeed::default();
        let mut wave = Wave::of(0.5, 0.1, 0.0, &mut seed).unwrap();
        let mut expected = seed;
        expected.draw();
        expected.draw();
        wave.update(0.125, &mut seed);
        assert_eq!(seed, expected);
    }
}
