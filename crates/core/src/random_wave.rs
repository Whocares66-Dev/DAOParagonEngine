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
    /// `Animation::RandomWaveController<float>::RandomWaveController` (0x008155F0): three draws, each stored as a float
    /// (0x00815669, 0x008156AB, 0x008156C5), for the cycle length, `from` and `to`. The rest stays on the x87 stack
    /// unrounded: the cycle `period + r * delta` is stored as a double (0x0081569B), and the amplitude `variation * base`
    /// (0x008156A1) is kept on the stack for both values, each `r * amplitude + base` rounded once, at its float store
    /// (0x008156BC, 0x008156D0).
    pub fn new(base: f32, variation: f32, period: f32, period_delta: f32, seed: &mut RandomWaveSeed) -> Self {
        let cycle = f64::from(seed.draw()) * f64::from(period_delta) + f64::from(period);
        let amplitude = f64::from(variation) * f64::from(base);
        let from = (f64::from(seed.draw()) * amplitude + f64::from(base)) as f32;
        let to = (amplitude * f64::from(seed.draw()) + f64::from(base)) as f32;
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

    /// `Animation::RandomWaveController<float>::Update` (0x008156E0): the value written to the target after `dt`
    /// seconds. Past the cycle's end, as in the constructor, each draw is a float and the rest stays on the x87 stack
    /// unrounded: the cycle `r * delta + period` is stored as a double (0x0081575D), `to` is
    /// `r * (variation * base) + base` rounded once at its float store (0x0081577F).
    pub fn update(&mut self, dt: f64, seed: &mut RandomWaveSeed) -> f32 {
        self.time += dt;
        if self.time <= self.cycle {
            let x = quirk_clamp((self.time / self.cycle) as f32);
            let h = x * x * (3.0 - 2.0 * x);
            return (1.0 - h) * self.from + self.to * h;
        }
        self.time = 0.0;
        self.cycle = f64::from(seed.draw()) * f64::from(self.period_delta) + f64::from(self.period);
        self.from = self.to;
        let amplitude = f64::from(self.variation) * f64::from(self.base);
        self.to = (f64::from(seed.draw()) * amplitude + f64::from(self.base)) as f32;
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

    /// The three draws the constructor takes, from a seed of 0, as the exe makes them: the C runtime's step, the 15 bits,
    /// scaled, less one, stored as a float.
    fn three_draws() -> [f32; 3] {
        draws()
    }

    /// The first `N` draws from a seed of 0, made as `three_draws` makes them.
    fn draws<const N: usize>() -> [f32; N] {
        let mut state = 0u32;
        [(); N].map(|()| {
            state = state.wrapping_mul(0x343FD).wrapping_add(0x269EC3);
            (f64::from((state >> 16) & 0x7FFF) * crate::random::SIGNED_UNIT_SCALE - 1.0) as f32
        })
    }

    fn made() -> RandomWave {
        RandomWave::new(0.7, 0.3, 0.1, 0.03, &mut RandomWaveSeed(0))
    }

    #[test]
    fn making_a_wave_takes_three_steps_of_the_shared_seed() {
        let mut seed = RandomWaveSeed(0);
        RandomWave::new(0.7, 0.3, 0.1, 0.03, &mut seed);
        let mut state = 0u32;
        for _ in 0..3 {
            state = state.wrapping_mul(0x343FD).wrapping_add(0x269EC3);
        }
        assert_eq!(seed.0, state);
        // A second controller goes on from where the first left the seed.
        let mut next = RandomWaveSeed(state);
        RandomWave::new(0.7, 0.3, 0.1, 0.03, &mut next);
        RandomWave::new(0.7, 0.3, 0.1, 0.03, &mut seed);
        assert_eq!(seed, next);
    }

    #[test]
    fn a_draw_is_the_scaled_bits_less_one_stored_as_a_float() {
        let mut seed = RandomWaveSeed(0);
        let draws = [seed.draw(), seed.draw(), seed.draw()];
        assert_eq!(draws, three_draws());
    }

    #[test]
    fn the_first_cycle_is_period_plus_the_first_draw_times_delta_unrounded() {
        let [r1, _, _] = three_draws();
        assert_eq!(made().cycle, f64::from(r1) * f64::from(0.03f32) + f64::from(0.1f32));
    }

    #[test]
    fn the_value_to_start_from_is_base_plus_the_second_draw_times_the_amplitude() {
        let [_, r2, _] = three_draws();
        let amplitude = f64::from(0.3f32) * f64::from(0.7f32);
        assert_eq!(made().from, (f64::from(r2) * amplitude + f64::from(0.7f32)) as f32);
    }

    #[test]
    fn the_value_to_go_to_is_base_plus_the_amplitude_times_the_third_draw() {
        let [_, _, r3] = three_draws();
        let amplitude = f64::from(0.3f32) * f64::from(0.7f32);
        assert_eq!(made().to, (amplitude * f64::from(r3) + f64::from(0.7f32)) as f32);
    }

    #[test]
    fn the_time_gone_starts_at_zero() {
        assert_eq!(made().time, 0.0);
    }

    #[test]
    fn the_wave_keeps_its_base_variation_period_and_delta() {
        let wave = made();
        assert_eq!(
            (wave.base, wave.variation, wave.period, wave.period_delta),
            (0.7, 0.3, 0.1, 0.03)
        );
    }

    /// A wave made from a seed of 0, with the seed it left.
    fn made_with_seed() -> (RandomWave, RandomWaveSeed) {
        let mut seed = RandomWaveSeed(0);
        let wave = RandomWave::new(0.7, 0.3, 0.1, 0.03, &mut seed);
        (wave, seed)
    }

    #[test]
    fn an_update_adds_dt_to_the_time_gone() {
        let (mut wave, mut seed) = made_with_seed();
        wave.update(0.01, &mut seed);
        wave.update(0.02, &mut seed);
        assert_eq!(wave.time, 0.01 + 0.02);
    }

    #[test]
    fn a_time_within_the_cycle_its_end_included_takes_no_draw_and_keeps_the_wave() {
        let (mut wave, mut seed) = made_with_seed();
        let before = wave.clone();
        let seed_before = seed;
        wave.update(wave.cycle, &mut seed);
        assert_eq!(seed, seed_before);
        assert_eq!(wave.time, before.cycle);
        assert_eq!((wave.cycle, wave.from, wave.to), (before.cycle, before.from, before.to));
    }

    #[test]
    fn within_the_cycle_the_value_written_is_always_from() {
        let (mut wave, mut seed) = made_with_seed();
        let (from, to) = (wave.from, wave.to);
        assert_ne!(from, to);
        // Halfway and near the end, where a working ease would be well on its way to `to`.
        assert_eq!(wave.update(wave.cycle * 0.5, &mut seed), from);
        assert_eq!(wave.update(wave.cycle * 0.49, &mut seed), from);
    }

    #[test]
    fn past_the_cycle_s_end_the_time_goes_to_zero_with_nothing_carried() {
        let (mut wave, mut seed) = made_with_seed();
        wave.update(wave.cycle + 0.05, &mut seed);
        assert_eq!(wave.time, 0.0);
    }

    #[test]
    fn past_the_cycle_s_end_two_draws_are_taken() {
        let (mut wave, mut seed) = made_with_seed();
        let mut reference = seed;
        wave.update(1.0, &mut seed);
        reference.draw();
        reference.draw();
        assert_eq!(seed, reference);
    }

    #[test]
    fn the_new_cycle_is_period_plus_the_fourth_draw_times_delta_unrounded() {
        let (mut wave, mut seed) = made_with_seed();
        wave.update(1.0, &mut seed);
        let [_, _, _, r4, _] = draws();
        assert_eq!(wave.cycle, f64::from(r4) * f64::from(0.03f32) + f64::from(0.1f32));
    }

    #[test]
    fn past_the_cycle_s_end_from_takes_the_old_to_and_is_written() {
        let (mut wave, mut seed) = made_with_seed();
        let to = wave.to;
        assert_eq!(wave.update(1.0, &mut seed), to);
        assert_eq!(wave.from, to);
    }

    #[test]
    fn the_new_to_is_base_plus_the_fifth_draw_times_the_amplitude() {
        let (mut wave, mut seed) = made_with_seed();
        wave.update(1.0, &mut seed);
        let [_, _, _, _, r5] = draws();
        let amplitude = f64::from(0.3f32) * f64::from(0.7f32);
        assert_eq!(wave.to, (f64::from(r5) * amplitude + f64::from(0.7f32)) as f32);
    }

    #[test]
    fn past_the_cycle_s_end_the_base_variation_period_and_delta_are_kept() {
        let (mut wave, mut seed) = made_with_seed();
        wave.update(1.0, &mut seed);
        assert_eq!(
            (wave.base, wave.variation, wave.period, wave.period_delta),
            (0.7, 0.3, 0.1, 0.03)
        );
        // The cycle after is drawn from the same four, with the sixth and seventh draws.
        wave.update(1.0, &mut seed);
        let [_, _, _, _, _, r6, r7] = draws();
        assert_eq!(wave.cycle, f64::from(r6) * f64::from(0.03f32) + f64::from(0.1f32));
        let amplitude = f64::from(0.3f32) * f64::from(0.7f32);
        assert_eq!(wave.to, (f64::from(r7) * amplitude + f64::from(0.7f32)) as f32);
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
