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
//! Improvement over the exe, a vanilla bug fix (DAOLib `src/fix/LightFlicker.cpp`, issues #150 & #313, 4cb0aeed1): the
//! original exe's compiled clamp zeroes out the ease between `held` and `next` (0x00815791..0x008157B3), causing torches
//! and fires to strobe abruptly up to 20x/sec (data periods are mostly 0.075 s ± 0.025 s). Here we smoothstep-ease
//! between `held` and `next` and stretch cycles shorter than [`SHORTEST_PERIOD`] (0.5 s) while preserving each light's
//! relative spread and swing depth.
//! Every wave draws from one generator (`Animation::g_randomWaveSeed` 0x00C39778, 0 at the start, MSVC's `rand`).

/// The waves' one generator, `Animation::g_randomWaveSeed` (0x00C39778), 0 at the start.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaveSeed(pub u32);

/// Shortest average cycle length in seconds (DAOLib `LightFlicker.cpp` `kShortestPeriod`, issues #150 & #313).
/// Slower lights keep their authored period; faster lights have their period and spread stretched proportionally.
const SHORTEST_PERIOD: f32 = 0.5;

impl WaveSeed {
    /// One draw in [-1, 1]: the next 15 bits times 2/32767 (the double at 0x00AF7EB8), less 1.
    pub fn draw(&mut self) -> f32 {
        let bits = paragon_math::random::lcg_draw(&mut self.0);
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

    /// RandomWaveSample, called three times by 0x008155F0. The first five 15-bit samples from seed zero
    /// are 38, 7719, 21238, 2437 and 8855.
    #[test]
    fn a_draw_is_the_c_runtimes_next_bits_scaled_to_minus_one_to_one() {
        let mut seed = WaveSeed(0);
        for expected in [-0.997_680_6, -0.528_855_26, 0.296_304_2, -0.851_252_8, -0.459_517_2] {
            assert!((seed.draw() - expected).abs() < 1e-6);
        }
        assert_eq!(seed.0, 0xa297_4c77);
        for _ in 0..10_000 {
            assert!((-1.0..=1.0).contains(&seed.draw()));
        }
    }

    /// 0x008155F0 draws a period, start and target. At rollover 0x008156E0 promotes the target and
    /// draws just the next period and target. Seed zero, base 1, variation 0.5.
    #[test]
    fn a_wave_draws_three_when_made_and_two_on_rollover() {
        let mut seed = WaveSeed(0);
        let mut wave = Wave::of(0.5, 1.0, 0.0, &mut seed).unwrap();
        assert!((wave.update(0.0, &mut seed) - 0.735_572_4).abs() < 1e-6);
        assert_eq!(seed.0, 0xd2f6_5b55);
        assert!((wave.update(1.01, &mut seed) - 1.148_152_1).abs() < 1e-6);
        assert_eq!(seed.0, 0xa297_4c77);
    }

    /// Improvement over the exe (the module's vanilla bug fix): `RandomWaveController::Update` (0x008156E0) tests
    /// f > 1 && f < 0, so the exe holds the start until the cycle's end and strobes; Paragon eases from it to the
    /// target through the cycle.
    #[test]
    fn flicker_eases_through_the_cycle() {
        let mut seed = WaveSeed(42);
        let mut wave = Wave::of(0.5, 1.0, 0.0, &mut seed).unwrap();
        let start = wave.update(0.0, &mut seed);
        assert_ne!(wave.update(0.5, &mut seed), start);
        assert!((wave.update(0.49, &mut seed) - wave.next).abs() < 0.01);
    }

    /// Improvement over the exe (the module's vanilla bug fix): the exe keeps a 0.1 s cycle as authored
    /// (`RandomWaveController` 0x008155F0) and strobes; Paragon stretches it to 0.5 s, so it rolls over only past that.
    #[test]
    fn a_short_cycle_is_stretched_to_half_a_second() {
        let mut seed = WaveSeed(0);
        let mut wave = Wave::of(0.5, 0.1, 0.0, &mut seed).unwrap();
        wave.update(0.11, &mut seed);
        assert_eq!(seed.0, 0xd2f6_5b55, "no rollover at 0.11 s");
        assert!((wave.update(0.4, &mut seed) - 1.148_152_1).abs() < 1e-6);
        assert_eq!(seed.0, 0xa297_4c77);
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
