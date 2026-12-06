//! A cutscene shake's noise (`ASHK`, type 20): the tables its constructor makes (0x007DA990, the loop 0x007DAB73..0x007DAC59), as
//! `CutsceneShake_MakeNoise` (0x00A3C530) makes each, read in the exe and traced by hand in x87 (DAOLib dev/CUTSCENES.md, "The
//! shake's noise"; two independent readings agree).
//!
//! - Every table of one action is the same noise, restarted from the same seed: only the curve at `start + k x 0.01` (0x007D30B0,
//!   multiplied at 0x007DAC45) tells the axes apart. n = trunc(duration / 0.01) + 1 samples at 100 Hz, the CRT's `rand()` (0x008E6A8E,
//!   `x = x * 0x343FD + 0x269EC3`) turned to `rand() / 16383.5 - 1` (0x00A3C030), so -1 to 1.
//! - The CRT's stream is the process's own, the one every other caller of `rand` draws ([`Randoms`]' `crt`): the noise
//!   reseeds it with `srand` and draws it, and leaves it where its last draw left it, as the exe does.
//! - Type 0 is white; correlated it is filtered (0x00A3C110): out\[k\] = (1 / 2m) x the sum over i < 2m of exp(-((m - i) / m)^2) x
//!   noise[k + i], m = max(1, trunc(1 / (0.01 f))), over n + 2m white values. It divides by 2m, not by the weights' sum, so the
//!   amplitude falls.
//! - Types 1 and 2 are one routine (0x00A3C1E0): octaves 0 for a type 1, for a type 2 clamp(trunc(log2(1 / (0.01 f))) + 1, 3, 100); the
//!   loop is inclusive, so octaves + 1 run. Octave o has frequency 2^o f and amplitude roughness^o, and is reseeded from the draws made
//!   right after `srand(seed)`; its coarse noise is `trunc(duration x frequency) + 2` white values (smoothed (0.25, 0.5, 0.25) with
//!   0.75/0.25 ends when correlated), read at k x 0.01 by cosine interpolation (`CutsceneShake_CosineInterpolate`, 0x00A3C0C0: weight (1 - cos(x pi)) / 2 on the second). The sum is not normalised.
//! - Then the ramps (0x00A3C7C2): a sample over k x 0.01 / rampIn while k x 0.01 < rampIn, and over (duration - k x 0.01) / rampOut
//!   while k x 0.01 > duration - rampOut, each only where the ramp is over 0.001.
//! - Any other type leaves the engine's table uninitialised: none is made here, and the shake does nothing.
//!
//! Moved from the app's conversation/shake.rs (#392), which keeps `tables`: the file's fields and curves handed to
//! [`action_shake`].

use crate::math::Vec3;
use crate::random::Randoms;
/// A float's 0.01 as the double the engine multiplies by (0x00AE7FF0).
pub const DT: f64 = 0.009_999_999_776_482_582;
/// The double holding pi's float (0x00AF14C8), which the cosine interpolation multiplies by.
const PI: f64 = 3.141_592_741_012_573_2;

/// The weight of the middle sample in the table's smoothing, between the two [`QUARTER`]s of its neighbours: the
/// double 0.5 at 0x00AE70F8.
const MIDDLE_WEIGHT: f64 = 0.5;

/// `CutsceneShake_CosineInterpolate` (0x00A3C0C0): the value `x` of the way from `a` to `b`, eased by a half cosine: the weight
/// (1 - cos(x pi)) / 2 on `b`, one less it on `a`. The angle `x pi` is stored as a float before `_CIcos` (0x00A3C0CA) and the cosine
/// as a float after it (0x00A3C0D7); the weight and the blend stay on the x87 stack, and only the result is stored as a float
/// (0x00A3C0FB). `x` is not clamped: outside 0 to 1 the cosine simply goes on.
pub fn cutscene_shake_cosine_interpolate(a: f32, b: f32, x: f32) -> f32 {
    let angle = (f64::from(x) * PI) as f32;
    let cosine = f64::from(angle).cos() as f32;
    let weight = (1.0 - f64::from(cosine)) * 0.5;
    (weight * f64::from(b) + f64::from(a) * (1.0 - weight)) as f32
}

/// `CutsceneShake_FillRandom` (0x00A3C030): `count` draws of the CRT's stream (`rand` at 0x00A3C041), each
/// `rand() / 16383.5 - 1`.
fn white(random: &mut Randoms, count: usize) -> Vec<f32> {
    (0..count)
        .map(|_| (f64::from(random.crt_rand()) / 16383.5 - 1.0) as f32)
        .collect()
}

/// The correlated filter (0x00A3C110) over `n + 2m` white values.
fn filtered(n: usize, m: usize, noise: &[f32]) -> Vec<f32> {
    let sigma = (f64::from(m as f32) * DT) as f32;
    (0..n)
        .map(|k| {
            let mut sum = 0.0f32;
            for i in 0..2 * m {
                let j = m as i64 - i as i64;
                let x = ((j as f64 * DT) as f32) as f64 / f64::from(sigma);
                let x = x as f32;
                let weight = (-f64::from(x * x)).exp() as f32;
                sum += weight * noise[k + i];
            }
            sum / (2 * m) as f32
        })
        .collect()
}

/// The smoothing's weight on each neighbour (0x00AE7FE8).
const QUARTER: f64 = 0.25;
/// The smoothing's weight on an end value itself (0x00AF7EE8).
const THREE_QUARTERS: f64 = 0.75;

/// `CutsceneShake_MakeOctaveNoise` (0x00A3C1E0): `octaves + 1` octaves summed over `n` samples. The smoothing and the fraction
/// between coarse samples are x87 sums of floats rounded once to a float, exact in doubles. The CRT's stream is reseeded
/// with `seed` (`srand` at 0x00A3C1EB), each octave's seed drawn from it (`rand` at 0x00A3C220), then reseeded with each
/// octave's in turn (`srand` at 0x00A3C268) before its coarse values are drawn.
fn fractal(
    random: &mut Randoms,
    duration: f32,
    seed: u32,
    freq: f32,
    correlated: bool,
    roughness: f32,
    octaves: usize,
    n: usize,
) -> Vec<f32> {
    random.crt_srand(seed); // 0x00A3C1EB
    let seeds: Vec<u32> = (0..=octaves).map(|_| random.crt_rand()).collect(); // 0x00A3C220
    let mut table = vec![0.0f32; n];
    for (o, &octave_seed) in seeds.iter().enumerate() {
        random.crt_srand(octave_seed); // 0x00A3C268
        let frequency = 2.0f32.powi(o as i32) * freq;
        let amplitude = roughness.powi(o as i32);
        let period = 1.0f32 / frequency;
        let size = (f64::from(duration) / f64::from(period)) as usize + 2;
        let mut coarse = white(random, size);
        if correlated {
            let before: Vec<f64> = coarse.iter().map(|&v| f64::from(v)).collect();
            for j in 1..size - 1 {
                coarse[j] = (before[j - 1] * QUARTER + before[j] * MIDDLE_WEIGHT + before[j + 1] * QUARTER) as f32;
            }
            coarse[0] = (before[0] * THREE_QUARTERS + before[1] * QUARTER) as f32;
            let last = size - 1;
            coarse[last] = (before[last - 1] * QUARTER + before[last] * THREE_QUARTERS) as f32;
        }
        let period_wide = f64::from(period);
        for (k, out) in table.iter_mut().enumerate() {
            let t = f64::from((k as f64 * DT) as f32);
            let index = (t / period_wide) as usize;
            let fraction = ((t - index as f64 * period_wide) / period_wide) as f32;
            let value = cutscene_shake_cosine_interpolate(coarse[index], coarse[index + 1], fraction);
            *out += value * amplitude;
        }
    }
    table
}

/// What a ramp must exceed to be applied at all: the double 0.001 at 0x00B23130 (compared at 0x00A3C6E8 and 0x00A3C822).
const RAMP_MIN: f64 = 0.001;

/// The fewest octaves a type 2 noise has (0x00A3C5E3..0x00A3C5E8).
pub const MIN_OCTAVES: usize = 3;
/// The most octaves a type 2 noise has (0x00A3C5D7..0x00A3C5DC).
pub const MAX_OCTAVES: usize = 100;

/// The octaves of a type 2 noise of frequency `freq` (0x00A3C597..0x00A3C5E8): trunc(log2(1 / (0.01 f))) + 1, at least
/// [`MIN_OCTAVES`] and at most [`MAX_OCTAVES`]. The reciprocal, its log and the log of 2 (the double 2.0 at 0x00AE7108) are each
/// stored as a float (0x00A3C59F, 0x00A3C5AC, 0x00A3C5C3) and the quotient of the two logs is taken unrounded.
/// The truncation is [`ftol`]'s: a frequency of 0 (an infinite quotient) or under 0 (the log of a negative, not a number)
/// gives the lowest int, one more than which is still under 3, so [`MIN_OCTAVES`].
pub fn octave_count(freq: f32) -> usize {
    let reciprocal = (1.0 / (DT * f64::from(freq))) as f32;
    let log = f64::from(reciprocal).ln() as f32;
    let log2 = 2.0f64.ln() as f32;
    let octaves = ftol(f64::from(log) / f64::from(log2)).wrapping_add(1);
    octaves.clamp(MIN_OCTAVES as i32, MAX_OCTAVES as i32) as usize
}

/// `_ftol2_sse` (0x008E34F0) as this function calls it: the double truncated to an int by CVTTSD2SI (0x008E3505), which
/// gives the lowest int (0x80000000) for what no int holds: past either end, infinite, or not a number.
fn ftol(value: f64) -> i32 {
    if value > -2_147_483_649.0 && value < 2_147_483_648.0 {
        value as i32
    } else {
        i32::MIN
    }
}

/// The samples on each side of one that a correlated type 0 noise of frequency `freq` is filtered over
/// (0x00A3C674..0x00A3C698): trunc(1 / (0.01 f)), at least 1. The product and the reciprocal stay on the x87 stack. A
/// frequency of 0, under 0, or so small that the reciprocal is past an int truncates to less than 1 ([`ftol`]), so 1.
pub fn correlated_half_width(freq: f32) -> usize {
    ftol(1.0 / (f64::from(freq) * DT)).max(1) as usize
}

/// `CutsceneShake_MakeNoise` (0x00A3C530): the noise of a shake before the curves, for `n` samples of a run of `duration`
/// seconds, ramped in and out: n = trunc(duration / [`DT`]) + 1 (0x00A3C543..0x00A3C553), the float 0.01 widened, not the
/// decimal: a duration of 0.7 has 71 samples, not 70. Its draws are the CRT stream's of
/// `random`, reseeded with `seed` (`srand` at 0x00A3C659 for a type 0, [`fractal`]'s for types 1 and 2) and left after its
/// last draw.
///
/// None for a type other than 0, 1 or 2, with the stream untouched. The engine fills nothing for one (0x00A3C591 jumps past every generator): it
/// ramps and returns the table as the allocator gave it, heap garbage that no reading of the code defines, so no table is
/// made here and the shake does nothing.
///
/// Not ported, being the engine's memory and calling convention and not the rule: the allocation's size saturated on
/// overflow (0x00A3C560..0x00A3C568, counts past 2^30 that no cut's duration in hundredths of a second reaches), the free of
/// the correlated source (0x00A3C6CF), the ramp loops unrolled by four (0x00A3C704, 0x00A3C848: the same test and factor
/// as their one-at-a-time tails), and the count and table written through out-parameters (0x00A3C988).
pub fn noise(
    duration: f32,
    seed: u32,
    freq: f32,
    kind: u8,
    correlated: bool,
    roughness: f32,
    ramp_in: f32,
    ramp_out: f32,
    random: &mut Randoms,
) -> Option<Vec<f32>> {
    // `1 - (int)(duration / -DT)` (FDIV qword [0x00B58D30] at 0x00A3C543, the double 0xBF847AE140000000).
    let n = (f64::from(duration) / DT) as usize + 1;
    let mut table = match kind {
        0 => {
            random.crt_srand(seed); // 0x00A3C659
            if correlated {
                let m = correlated_half_width(freq);
                let source = white(random, n + 2 * m);
                filtered(n, m, &source)
            } else {
                white(random, n)
            }
        }
        1 => fractal(random, duration, seed, freq, correlated, 0.0, 0, n),
        2 => fractal(
            random,
            duration,
            seed,
            freq,
            correlated,
            roughness,
            octave_count(freq),
            n,
        ),
        _ => return None,
    };
    let duration = f64::from(duration);
    if f64::from(ramp_in) > RAMP_MIN {
        for (k, v) in table.iter_mut().enumerate() {
            let at = k as f64 * DT;
            if at >= f64::from(ramp_in) {
                break;
            }
            *v *= (at as f32) / ramp_in;
        }
    }
    if f64::from(ramp_out) > RAMP_MIN {
        for (k, v) in table.iter_mut().enumerate().rev() {
            let at = k as f64 * DT;
            if at <= duration - f64::from(ramp_out) {
                break;
            }
            // The time is stored as a float (0x00A3C871), the rest left on the x87 stack until the factor is stored
            // (0x00A3C875..0x00A3C87B).
            *v *= ((duration - f64::from(at as f32)) / f64::from(ramp_out)) as f32;
        }
    }
    Some(table)
}

/// A shake action's noise as its constructor reads it from the cut (0x007DA990): fields 5603 (the seed), 5604 (the frequency),
/// 5605 (the noise type), 5606 (correlated, any nonzero byte), 5607 (the roughness), 5608 and 5609 (the ramps in and out).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShakeNoise {
    pub seed: u32,
    pub frequency: f32,
    pub noise_type: u8,
    pub correlated: bool,
    pub roughness: f32,
    pub ramp_in: f32,
    pub ramp_out: f32,
}

/// `EC::Cutscene::Actor::ActionShake::ActionShake` (0x007DA990): the action's noise tables, one for each of its `curves`
/// (the table list resized to the curve count, 0x007DAB6E), each the noise `CutsceneShake_MakeNoise` (0x00A3C530) makes from the
/// action's start and stop, sample k then multiplied by `eval_curve(i, float(k x 0.01))` (`Action::EvalCurve` 0x007D30B0: curve
/// i at the action's start plus that; the multiply at 0x007DAC45, stored as a float). The update reads only the first three
/// (0x007D0ED0), and none where there are fewer. A noise type the engine makes no table of gives none here.
///
/// The noise draws `random`'s CRT stream ([`noise`]). Each curve's call reseeds it with the same seed and draws as many,
/// so the stream after the last call is the stream after the first: the noise is made once and shared. With no curves the
/// loop does not run (0x007DAB73), and the stream is not touched.
pub fn action_shake(
    start: f32,
    stop: f32,
    curves: usize,
    shake: &ShakeNoise,
    random: &mut Randoms,
    eval_curve: impl Fn(usize, f32) -> f32,
) -> Vec<Vec<f32>> {
    if curves == 0 {
        return Vec::new();
    }
    let Some(base) = noise(
        stop - start,
        shake.seed,
        shake.frequency,
        shake.noise_type,
        shake.correlated,
        shake.roughness,
        shake.ramp_in,
        shake.ramp_out,
        random,
    ) else {
        return Vec::new();
    };
    (0..curves)
        .map(|i| {
            base.iter()
                .enumerate()
                .map(|(k, v)| eval_curve(i, (k as f64 * DT) as f32) * v)
                .collect()
        })
        .collect()
}

/// The values a shake gives at a time `local` seconds into it: the sample at `trunc(local / 0.01)` of each of its first three
/// tables (0x007D0ED0 reads tables 0 to 2 where it has three or more), with no interpolation. The engine reads with no bounds
/// check; a read past a table's end is clamped to its last sample here, a defined difference (it can only arise within a frame of
/// the stop, where the engine reads whatever follows the table).
pub fn sample(tables: &[Vec<f32>], local: f32) -> Option<Vec3> {
    let [a, b, c, ..] = tables else { return None };
    let at = ((f64::from(local) / DT) as usize).min(a.len().checked_sub(1)?);
    Some(Vec3::new(a[at], b[at.min(b.len() - 1)], c[at.min(c.len() - 1)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The CRT's generator: srand(1) then rand().
    #[test]
    fn the_generator_is_the_crts() {
        let mut random = Randoms::default();
        random.crt_srand(1);
        assert_eq!([(); 5].map(|()| random.crt_rand()), [41, 18467, 6334, 26500, 19169]);
    }

    /// The white noise from seed 1 (the first samples read from the engine's formula, `rand() / 16383.5 - 1`), a run of one second.
    #[test]
    fn white_noise_is_the_generators_values_scaled() {
        let table = noise(1.0, 1, 10.0, 0, false, 0.0, 0.0, 0.0, &mut Randoms::default()).expect("white");
        assert_eq!(table.len(), 101);
        for (got, want) in table.iter().zip([-0.997_497_5, 0.127_170_62, -0.613_391_5]) {
            assert!((got - want).abs() < 1e-6, "{got} against {want}");
        }
        // An undefined type has no table.
        assert!(noise(1.0, 1, 10.0, 3, false, 0.0, 0.0, 0.0, &mut Randoms::default()).is_none());
    }

    /// The other noises and the ramps are checked against reader a's transcription of the routine (not a live table of the game):
    /// shapes and sizes, and values to within what the x87 arithmetic leaves.
    #[test]
    fn the_other_noises_agree_with_the_readers_transcription() {
        // Type 2, correlated, run 2 s, seed 7, frequency 4, roughness 0.5, ramps 0.2 and 0.3.
        let fractal = noise(2.0, 7, 4.0, 2, true, 0.5, 0.2, 0.3, &mut Randoms::default()).expect("fractal");
        assert_eq!(fractal.len(), 201);
        assert_eq!((fractal[0], fractal[200]), (0.0, 0.0), "the ramps' ends");
        for (at, want) in [(50, 0.339_787_42), (100, -0.087_006_35)] {
            assert!(
                (fractal[at] - want).abs() < 1e-4,
                "{at}: {} against {want}",
                fractal[at]
            );
        }
        // Type 1, one octave, no ramps.
        let smooth = noise(2.0, 7, 4.0, 1, false, 0.0, 0.0, 0.0, &mut Randoms::default()).expect("smooth");
        for (at, want) in [(0, -0.985_534_25), (50, 0.807_184_04), (200, -0.887_142_5)] {
            assert!((smooth[at] - want).abs() < 1e-4, "{at}: {} against {want}", smooth[at]);
        }
        // Type 0 correlated: the filtered white, its amplitude below the white's.
        let correlated = noise(1.0, 3, 20.0, 0, true, 0.0, 0.0, 0.0, &mut Randoms::default()).expect("correlated");
        for (at, want) in [(0, -0.067_980_565), (50, -0.145_937_87)] {
            assert!(
                (correlated[at] - want).abs() < 1e-4,
                "{at}: {} against {want}",
                correlated[at]
            );
        }
    }

    /// At x = 0 the cosine is 1 and the weight on the second value 0: the first value comes back whole.
    #[test]
    fn the_interpolation_at_zero_is_the_first_value() {
        assert_eq!(cutscene_shake_cosine_interpolate(3.0, -7.0, 0.0), 3.0);
    }

    /// At x = 1 the angle is pi's float, whose cosine stored as a float is -1: the weight is 1 and the second value comes back.
    #[test]
    fn the_interpolation_at_one_is_the_second_value() {
        assert_eq!(cutscene_shake_cosine_interpolate(3.0, -7.0, 1.0), -7.0);
    }

    /// At x = 0.5 the weights are a half each (to what pi's float leaves): the mean of the two.
    #[test]
    fn the_interpolation_at_a_half_is_the_mean() {
        let got = cutscene_shake_cosine_interpolate(2.0, 4.0, 0.5);
        assert!((got - 3.0).abs() < 1e-6, "{got}");
    }

    /// The ease is a half cosine: a quarter of the way the weight is (1 - cos(pi / 4)) / 2, not a quarter.
    #[test]
    fn the_interpolation_eases_by_a_half_cosine_not_linearly() {
        let got = cutscene_shake_cosine_interpolate(0.0, 1.0, 0.25);
        assert!((got - 0.146_446_6).abs() < 1e-6, "{got}");
        // The weight on the first is one less the weight on the second.
        let back = cutscene_shake_cosine_interpolate(1.0, 0.0, 0.25);
        assert!((back - 0.853_553_4).abs() < 1e-6, "{back}");
    }

    /// x is not clamped: past 1 the cosine goes on, back to the first value at 2 through the mean at 1.5.
    #[test]
    fn the_interpolation_does_not_clamp_x() {
        assert_eq!(cutscene_shake_cosine_interpolate(3.0, -7.0, 2.0), 3.0);
        let got = cutscene_shake_cosine_interpolate(2.0, 4.0, 1.5);
        assert!((got - 3.0).abs() < 1e-5, "{got}");
    }

    /// The angle is stored as a float before the cosine (0x00A3C0CA). At x = 3 x 2^22 the product with pi's float is the whole
    /// number 39530385, which a float holds only to a multiple of 4: the cosine is taken of 39530384, a radian less, about 0.100033
    /// past a whole turn, so the weight is about 0.0025. The unrounded angle would give about 0.2732.
    #[test]
    fn the_interpolation_takes_the_cosine_of_the_angle_as_a_float() {
        let got = cutscene_shake_cosine_interpolate(0.0, 1.0, 12_582_912.0);
        assert!((got - 0.002_499_6).abs() < 1e-4, "{got}");
    }

    /// The fractal noise reads its coarse values through the interpolation: a sample on a coarse value's own time is that value
    /// (x = 0), and one between two of them lies between them. One octave at 1 Hz over 2 s: coarse values at 0 s and 1 s.
    #[test]
    fn the_fractal_noise_reads_its_coarse_values_by_the_interpolation() {
        let table = noise(2.0, 7, 1.0, 1, false, 0.0, 0.0, 0.0, &mut Randoms::default()).expect("smooth");
        let mut random = Randoms::default();
        random.crt_srand(7);
        let octave_seed = random.crt_rand();
        random.crt_srand(octave_seed);
        let coarse = white(&mut random, 4);
        assert_eq!(table[0], coarse[0]);
        let fraction = (0.25f64 * 100.0 * DT) as f32;
        let want = cutscene_shake_cosine_interpolate(coarse[0], coarse[1], fraction);
        assert!((table[25] - want).abs() < 1e-6, "{} against {want}", table[25]);
    }

    /// Octave `o`'s coarse white noise as the exe draws it: srand(seed), octaves + 1 draws, srand(draw o), then `size` values.
    fn octave_white(seed: u32, octaves: usize, o: usize, size: usize) -> Vec<f32> {
        let mut random = Randoms::default();
        random.crt_srand(seed);
        let draws: Vec<u32> = (0..=octaves).map(|_| random.crt_rand()).collect();
        random.crt_srand(draws[o]);
        white(&mut random, size)
    }

    fn make(
        duration: f32,
        seed: u32,
        freq: f32,
        correlated: bool,
        roughness: f32,
        octaves: usize,
        n: usize,
    ) -> Vec<f32> {
        fractal(
            &mut Randoms::default(),
            duration,
            seed,
            freq,
            correlated,
            roughness,
            octaves,
            n,
        )
    }

    /// The table has exactly `count` samples.
    #[test]
    fn the_table_holds_count_samples() {
        assert_eq!(make(2.0, 7, 1.0, false, 0.5, 2, 7).len(), 7);
        assert!(make(2.0, 7, 1.0, false, 0.5, 2, 0).is_empty());
    }

    /// The octave loop is inclusive: octaves 0 is one octave, octaves 1 is two, added into a zeroed table with no normalising.
    #[test]
    fn octaves_plus_one_octaves_are_summed_unnormalised() {
        let c0 = octave_white(7, 0, 0, 4);
        assert_eq!(make(2.0, 7, 1.0, false, 1.0, 0, 201)[0], c0[0]);
        let c0 = octave_white(7, 1, 0, 4);
        let c1 = octave_white(7, 1, 1, 6);
        let table = make(2.0, 7, 1.0, false, 1.0, 1, 201);
        assert_eq!(table[0], c0[0] + c1[0]);
        assert_eq!(table[100], c0[1] + c1[2]);
    }

    /// Each octave is reseeded from its own draw after srand(seed): the same arguments give the same table, another seed another.
    #[test]
    fn each_octave_is_reseeded_from_the_seeds_draws() {
        let table = make(2.0, 11, 1.0, false, 1.0, 1, 201);
        assert_eq!(table, make(2.0, 11, 1.0, false, 1.0, 1, 201));
        assert_ne!(table, make(2.0, 12, 1.0, false, 1.0, 1, 201));
        let c0 = octave_white(11, 1, 0, 4);
        let c1 = octave_white(11, 1, 1, 6);
        assert_eq!(table[200], c0[2] + c1[4]);
    }

    /// Octave o runs at 2^o x the frequency: at t = 0.5 octave 0 (period 1) is halfway, octave 1 (period 0.5) on its sample 1.
    #[test]
    fn octave_o_has_twice_the_previous_frequency() {
        let c0 = octave_white(5, 1, 0, 4);
        let c1 = octave_white(5, 1, 1, 6);
        let table = make(2.0, 5, 1.0, false, 1.0, 1, 201);
        assert_eq!(table[50], cutscene_shake_cosine_interpolate(c0[0], c0[1], 0.5) + c1[1]);
    }

    /// Octave o's amplitude is persistence^o by square-and-multiply in floats; each octave adds float(value x amplitude).
    #[test]
    fn octave_amplitudes_are_float_powers_of_the_persistence() {
        let r = 0.7f32;
        let amplitudes = [1.0, r, r * r, r * (r * r)];
        let mut want = 0.0f32;
        for (o, amplitude) in amplitudes.iter().enumerate() {
            want += octave_white(9, 3, o, 1)[0] * amplitude;
        }
        assert_eq!(make(1.0, 9, 0.1, false, r, 3, 101)[0], want);
    }

    /// The coarse noise is trunc(duration / period) + 2 values: smoothed, the read at t = 2 of a 2 s run at 1 Hz is still an
    /// interior value, so a fourth value exists.
    #[test]
    fn the_coarse_noise_is_trunc_duration_over_period_plus_two() {
        let c: Vec<f64> = octave_white(3, 0, 0, 4).iter().map(|&v| f64::from(v)).collect();
        let table = make(2.0, 3, 1.0, true, 0.0, 0, 201);
        assert_eq!(
            table[200],
            (c[1] * QUARTER + c[2] * MIDDLE_WEIGHT + c[3] * QUARTER) as f32
        );
    }

    /// Correlated, the coarse noise is smoothed from a copy: (0.25, 0.5, 0.25) inside, 0.75 / 0.25 at the ends, each rounded once.
    #[test]
    fn correlated_noise_is_smoothed_with_rounded_once_sums() {
        let c: Vec<f64> = octave_white(4, 0, 0, 3).iter().map(|&v| f64::from(v)).collect();
        let table = make(1.0, 4, 1.0, true, 0.0, 0, 151);
        assert_eq!(table[0], (c[0] * THREE_QUARTERS + c[1] * QUARTER) as f32);
        assert_eq!(
            table[100],
            (c[0] * QUARTER + c[1] * MIDDLE_WEIGHT + c[2] * QUARTER) as f32
        );
        let last = (c[1] * QUARTER + c[2] * THREE_QUARTERS) as f32;
        let middle = table[100];
        assert_eq!(table[150], cutscene_shake_cosine_interpolate(middle, last, 0.5));
    }

    /// Uncorrelated, the coarse noise is the white values as drawn.
    #[test]
    fn uncorrelated_noise_is_the_white_values() {
        let c = octave_white(4, 0, 0, 3);
        let table = make(1.0, 4, 1.0, false, 0.0, 0, 101);
        assert_eq!((table[0], table[100]), (c[0], c[1]));
    }

    /// Sample k is read at float(k x 0.01): index trunc(t / period), fraction (t - index x period) / period unrounded until the end.
    #[test]
    fn a_sample_interpolates_between_the_coarse_values_around_it() {
        let c = octave_white(8, 0, 0, 5);
        let period = 1.0f32 / 3.0;
        let t = f64::from((50.0 * DT) as f32);
        let index = (t / f64::from(period)) as usize;
        assert_eq!(index, 1);
        let fraction = ((t - index as f64 * f64::from(period)) / f64::from(period)) as f32;
        let table = make(1.0, 8, 3.0, false, 0.0, 0, 101);
        assert_eq!(table[50], cutscene_shake_cosine_interpolate(c[1], c[2], fraction));
    }

    /// With one octave the persistence does nothing: octave 0's amplitude is 1.
    #[test]
    fn one_octave_ignores_the_persistence() {
        assert_eq!(
            make(2.0, 6, 4.0, true, 0.3, 0, 201),
            make(2.0, 6, 4.0, true, 0.9, 0, 201)
        );
    }

    /// CutsceneShake_CosineInterpolate: a at 0, b at 1, and at 0.5 the float cosine of float(pi / 2) is kept, not rounded away.
    #[test]
    fn the_cosine_interpolation_keeps_the_float_cosines_remainder() {
        assert_eq!(cutscene_shake_cosine_interpolate(0.3, -0.6, 0.0), 0.3);
        assert_eq!(cutscene_shake_cosine_interpolate(0.3, -0.6, 1.0), -0.6);
        let cos = f64::from(std::f32::consts::FRAC_PI_2).cos() as f32;
        assert_eq!(cutscene_shake_cosine_interpolate(1.0, -1.0, 0.5), cos);
    }

    /// The CRT's generator, written out: srand(seed), then each rand() as `x = x * 0x343FD + 0x269EC3`, bits 16 to 30.
    fn crt(seed: u32) -> impl FnMut() -> u32 {
        let mut x = seed;
        move || {
            x = x.wrapping_mul(0x343FD).wrapping_add(0x269EC3);
            (x >> 16) & 0x7FFF
        }
    }

    /// `count` white values from srand(seed): rand() / 16383.5 - 1 (0x00A3C030).
    fn crt_white(seed: u32, count: usize) -> Vec<f32> {
        let mut rand = crt(seed);
        (0..count).map(|_| (f64::from(rand()) / 16383.5 - 1.0) as f32).collect()
    }

    /// 0x00A3C53B..0x00A3C553: n = trunc(duration / DT) + 1 samples, DT the float 0.01 widened (the double at 0x00B58D30,
    /// 0xBF847AE140000000, negated): 0.7 s is 70.0000004 of them, so 71 samples, where the decimal 0.01 would give 70.
    #[test]
    fn make_noise_0x00a3c530_has_a_sample_every_hundredth_and_one_more() {
        for (duration, n) in [(1.0, 101), (0.5, 51), (2.0, 201), (0.0, 1), (0.015, 2), (0.7, 71)] {
            for kind in [0, 1, 2] {
                let table =
                    noise(duration, 3, 10.0, kind, false, 0.5, 0.0, 0.0, &mut Randoms::default()).expect("a table");
                assert_eq!(table.len(), n, "{duration} s, type {kind}");
            }
        }
    }

    /// 0x00A3C659, 0x00A3C66A: type 0, uncorrelated, is n white values from srand(seed).
    #[test]
    fn make_noise_0x00a3c530_type_0_is_white_from_the_seed() {
        assert_eq!(
            noise(1.0, 9, 10.0, 0, false, 0.5, 0.0, 0.0, &mut Randoms::default()),
            Some(crt_white(9, 101))
        );
        assert_eq!(
            noise(0.5, 1234, 3.0, 0, false, 0.0, 0.0, 0.0, &mut Randoms::default()),
            Some(crt_white(1234, 51))
        );
    }

    /// 0x00A3C674..0x00A3C6C9: correlated, n + 2m white values are filtered, m = max(1, trunc(1 / (0.01 f))). At frequency
    /// 100, m is 1: two weights, exp(-1) on value k and 1 on value k + 1, the sum over 2.
    #[test]
    fn make_noise_0x00a3c530_type_0_correlated_is_the_filtered_white() {
        let white = crt_white(5, 101 + 2);
        let e = (-1.0f64).exp() as f32;
        let table = noise(1.0, 5, 100.0, 0, true, 0.0, 0.0, 0.0, &mut Randoms::default()).expect("correlated");
        assert_eq!(table.len(), 101);
        for (k, got) in table.iter().enumerate() {
            assert_eq!(*got, (e * white[k] + white[k + 1]) / 2.0, "sample {k}");
        }
        // Past 100 Hz, 1 / (0.01 f) truncates to 0, and m is held at 1.
        assert_eq!(
            noise(1.0, 5, 1000.0, 0, true, 0.0, 0.0, 0.0, &mut Randoms::default()),
            Some(table)
        );
    }

    /// 0x00A3C61F..0x00A3C645: type 1 is one octave with roughness 0: the coarse values of the octave seeded by the first
    /// draw after srand(seed), sample 0 the first of them. The call passes 0 octaves (0x00A3C633) and the constant 0 as the
    /// roughness (FLDZ at 0x00A3C635) in place of the action's, so two roughnesses give the same table.
    #[test]
    fn make_noise_0x00a3c530_type_1_is_one_octave_ignoring_the_roughness() {
        let table = noise(2.0, 7, 1.0, 1, false, 0.3, 0.0, 0.0, &mut Randoms::default()).expect("smooth");
        let octave_seed = crt(7)();
        assert_eq!(table[0], crt_white(octave_seed, 1)[0]);
        // At 1 Hz sample 100 is on coarse value 1.
        assert_eq!(table[100], crt_white(octave_seed, 2)[1]);
        assert_eq!(
            Some(table),
            noise(2.0, 7, 1.0, 1, false, 0.9, 0.0, 0.0, &mut Randoms::default())
        );
    }

    /// 0x00A3C597..0x00A3C612: type 2 is the same octave noise with more octaves and the action's roughness: with roughness 0
    /// every octave past the first adds nothing and it is type 1; with a roughness they add.
    #[test]
    fn make_noise_0x00a3c530_type_2_is_the_octave_noise_with_the_roughness() {
        let one = noise(2.0, 7, 1.0, 1, false, 0.0, 0.0, 0.0, &mut Randoms::default());
        assert_eq!(
            noise(2.0, 7, 1.0, 2, false, 0.0, 0.0, 0.0, &mut Randoms::default()),
            one
        );
        assert_ne!(
            noise(2.0, 7, 1.0, 2, false, 0.5, 0.0, 0.0, &mut Randoms::default()),
            one
        );
    }

    /// 0x00A3C59F..0x00A3C5D4: trunc(log2(1 / (0.01 f))) + 1, the reciprocal and both logs stored as floats. At 12.5 + 2^-20 the
    /// reciprocal is 7.99999957, a float 7.9999995 whose log as a float is ln 8's, which is exactly 3 times ln 2's: 3, so 4
    /// octaves, where the unrounded log2 (2.99999992) gives 2 and the count 3.
    #[test]
    fn make_noise_0x00a3c530_the_octave_count_takes_its_logs_as_floats() {
        assert_eq!(octave_count(12.5), 4);
        assert_eq!(octave_count(12.500_001), 4);
        assert_eq!(octave_count(1.0), 7);
        assert_eq!(octave_count(0.1), 10);
    }

    /// 0x00A3C5D7..0x00A3C5E8: the count is held to 3 to 100.
    #[test]
    fn make_noise_0x00a3c530_the_octave_count_is_three_to_a_hundred() {
        assert_eq!(octave_count(25.0), MIN_OCTAVES);
        assert_eq!(octave_count(50.0), MIN_OCTAVES);
        assert_eq!(octave_count(1000.0), MIN_OCTAVES);
        assert_eq!(octave_count(1e-30), MAX_OCTAVES);
    }

    /// 0x00A3C5CF, 0x008E3505: a frequency of 0 has an infinite quotient and one under 0 the log of a negative; CVTTSD2SI
    /// gives the lowest int for both, one more than which is still under 3.
    #[test]
    fn make_noise_0x00a3c530_the_octave_count_of_no_frequency_is_three() {
        assert_eq!(octave_count(0.0), MIN_OCTAVES);
        assert_eq!(octave_count(-1.0), MIN_OCTAVES);
    }

    /// 0x00A3C674..0x00A3C698: m = trunc(1 / (0.01 f)), at least 1. At 50 Hz the reciprocal is 2.00000004, so 2; at 100 Hz
    /// and past it, 1.
    #[test]
    fn make_noise_0x00a3c530_the_correlated_half_width_is_the_period_in_samples() {
        assert_eq!(correlated_half_width(1.0), 100);
        assert_eq!(correlated_half_width(3.0), 33);
        assert_eq!(correlated_half_width(50.0), 2);
        assert_eq!(correlated_half_width(100.0), 1);
        assert_eq!(correlated_half_width(1000.0), 1);
    }

    /// 0x00A3C682, 0x008E3505: a reciprocal no int holds (frequency 0, or 1e-12's 1e14) truncates to the lowest int, and a
    /// frequency under 0 to less than 1: m is 1, and the noise is the 100 Hz one.
    #[test]
    fn make_noise_0x00a3c530_the_correlated_half_width_of_no_frequency_is_one() {
        assert_eq!(correlated_half_width(0.0), 1);
        assert_eq!(correlated_half_width(1e-12), 1);
        assert_eq!(correlated_half_width(-5.0), 1);
        assert_eq!(
            noise(1.0, 5, 0.0, 0, true, 0.0, 0.0, 0.0, &mut Randoms::default()),
            noise(1.0, 5, 100.0, 0, true, 0.0, 0.0, 0.0, &mut Randoms::default())
        );
    }

    /// 0x00A3C6F5..0x00A3C816: sample k is multiplied by float(k x 0.01) / rampIn while k x 0.01 (the double) is under rampIn.
    /// With a ramp of 0.05 that is samples 0 to 5, for 5 x 0.01 is 0.0499999988, under the float 0.05's 0.0500000007.
    #[test]
    fn make_noise_0x00a3c530_ramps_in_over_its_first_samples() {
        let white = crt_white(2, 101);
        let table = noise(1.0, 2, 10.0, 0, false, 0.0, 0.05, 0.0, &mut Randoms::default()).expect("white");
        for k in 0..=5 {
            assert_eq!(table[k], (k as f64 * DT) as f32 / 0.05 * white[k], "sample {k}");
        }
        assert_eq!(table[6..], white[6..]);
    }

    /// 0x00A3C831..0x00A3C977: from the end, while k x 0.01 > duration - rampOut, sample k is multiplied by
    /// float((duration - float(k x 0.01)) / rampOut), the difference not rounded first. A ramp of 0.6 over a second.
    #[test]
    fn make_noise_0x00a3c530_ramps_out_over_its_last_samples() {
        let white = crt_white(2, 101);
        let table = noise(1.0, 2, 10.0, 0, false, 0.0, 0.0, 0.6, &mut Randoms::default()).expect("white");
        let from = 1.0 - f64::from(0.6f32);
        for (k, (got, v)) in table.iter().zip(&white).enumerate() {
            let at = k as f64 * DT;
            let want = if at > from {
                ((1.0 - f64::from(at as f32)) / f64::from(0.6f32)) as f32 * v
            } else {
                *v
            };
            assert_eq!(*got, want, "sample {k}");
        }
        assert_eq!(table[100], 0.0, "the last sample is at the run's end");
        assert_eq!(table[39], white[39]);
    }

    /// 0x00A3C7FA..0x00A3C816, 0x00A3C977: a ramp longer than the run stops at the table's end: every sample is ramped, and
    /// no more. Three samples (0.025 s) under ramps of half a second.
    #[test]
    fn make_noise_0x00a3c530_a_ramp_longer_than_the_run_stops_at_the_tables_end() {
        let white = crt_white(8, 3);
        let ramped_in = noise(0.025, 8, 10.0, 0, false, 0.0, 0.5, 0.0, &mut Randoms::default()).expect("white");
        let ramped_out = noise(0.025, 8, 10.0, 0, false, 0.0, 0.0, 0.5, &mut Randoms::default()).expect("white");
        assert_eq!((ramped_in.len(), ramped_out.len()), (3, 3));
        for k in 0..3 {
            let at = (k as f64 * DT) as f32;
            assert_eq!(ramped_in[k], at / 0.5 * white[k], "in, sample {k}");
            let out = ((f64::from(0.025f32) - f64::from(at)) / 0.5) as f32;
            assert_eq!(ramped_out[k], out * white[k], "out, sample {k}");
        }
    }

    /// The ramp in is applied first, then the ramp out: a sample under both carries both factors, each rounded as stored.
    #[test]
    fn make_noise_0x00a3c530_a_sample_under_both_ramps_takes_both() {
        let white = crt_white(4, 101);
        let table = noise(1.0, 4, 10.0, 0, false, 0.0, 0.7, 0.7, &mut Randoms::default()).expect("white");
        let k = 50;
        let at = (k as f64 * DT) as f32;
        let ramped_in = at / 0.7 * white[k];
        let want = ((1.0 - f64::from(at)) / f64::from(0.7f32)) as f32 * ramped_in;
        assert_eq!(table[k], want);
    }

    /// 0x00A3C6E8, 0x00A3C822: a ramp is applied only above the double 0.001. 0.0009 leaves the noise; the float 0.001 is
    /// 0.00100000005, above it, so it ramps sample 0 (at 0 s) to 0 and the last (at the end) to 0.
    #[test]
    fn make_noise_0x00a3c530_a_ramp_of_a_thousandth_or_less_does_nothing() {
        let white = crt_white(6, 101);
        assert_eq!(
            noise(1.0, 6, 10.0, 0, false, 0.0, 0.0009, 0.0009, &mut Randoms::default()),
            Some(white.clone())
        );
        assert_eq!(
            noise(1.0, 6, 10.0, 0, false, 0.0, 0.0, 0.0, &mut Randoms::default()),
            Some(white.clone())
        );
        let table = noise(1.0, 6, 10.0, 0, false, 0.0, 0.001, 0.001, &mut Randoms::default()).expect("white");
        assert_eq!((table[0], table[100]), (0.0, 0.0));
        assert_eq!(table[1..100], white[1..100]);
    }

    /// A white shake: seed 7, frequency 10, no ramps.
    fn white_shake() -> ShakeNoise {
        ShakeNoise {
            seed: 7,
            frequency: 10.0,
            ..Default::default()
        }
    }

    /// 0x007DAB6E: the table list is resized to the curve count, one table a curve, whatever their number.
    #[test]
    fn action_shake_0x007da990_makes_one_table_for_each_curve() {
        for curves in [1, 3, 4] {
            let tables = action_shake(2.0, 3.0, curves, &white_shake(), &mut Randoms::default(), |_, _| 1.0);
            assert_eq!(tables.len(), curves);
            assert!(tables.iter().all(|t| t.len() == 101));
        }
    }

    /// 0x007DAB73: with no curves the loop does not run, and there is no table.
    #[test]
    fn action_shake_0x007da990_with_no_curves_makes_no_table() {
        assert!(action_shake(2.0, 3.0, 0, &white_shake(), &mut Randoms::default(), |_, _| 1.0).is_empty());
    }

    /// 0x007DABEF: every table is the noise remade from the same seed over stop - start; with every curve 1 they are all it.
    #[test]
    fn action_shake_0x007da990_every_table_is_the_same_noise_over_the_actions_run() {
        let shake = ShakeNoise {
            seed: 5,
            frequency: 4.0,
            noise_type: 2,
            correlated: true,
            roughness: 0.5,
            ramp_in: 0.2,
            ramp_out: 0.3,
        };
        let want = noise(1.0, 5, 4.0, 2, true, 0.5, 0.2, 0.3, &mut Randoms::default()).expect("fractal");
        let tables = action_shake(2.0, 3.0, 3, &shake, &mut Randoms::default(), |_, _| 1.0);
        for table in &tables {
            assert_eq!(table, &want);
        }
    }

    /// 0x007DAC22..0x007DAC4E: sample k is multiplied, as a float, by the curve read at float(k x 0.01) into the action (which
    /// `EvalCurve` 0x007D30B0 adds to the start).
    #[test]
    fn action_shake_0x007da990_multiplies_sample_k_by_the_curve_at_k_hundredths() {
        let base = noise(1.0, 7, 10.0, 0, false, 0.0, 0.0, 0.0, &mut Randoms::default()).expect("white");
        let tables = action_shake(2.0, 3.0, 1, &white_shake(), &mut Randoms::default(), |_, local| local);
        for (k, (got, v)) in tables[0].iter().zip(&base).enumerate() {
            assert_eq!(*got, v * (k as f64 * DT) as f32, "sample {k}");
        }
        assert_eq!(tables[0][0], 0.0);
    }

    /// 0x007DAC40: `EvalCurve(curveIndex, ..)`: table i is shaped by curve i and by no other.
    #[test]
    fn action_shake_0x007da990_table_i_is_shaped_by_curve_i() {
        let base = noise(1.0, 7, 10.0, 0, false, 0.0, 0.0, 0.0, &mut Randoms::default()).expect("white");
        let tables = action_shake(2.0, 3.0, 3, &white_shake(), &mut Randoms::default(), |i, _| {
            [2.0, 0.0, -0.5][i]
        });
        for (table, scale) in tables.iter().zip([2.0f32, 0.0, -0.5]) {
            let want: Vec<f32> = base.iter().map(|v| v * scale).collect();
            assert_eq!(table, &want);
        }
    }

    /// 0x007D0ED0 reads tables 0 to 2 where there are three or more: a fourth curve's table is never read.
    #[test]
    fn a_shake_of_four_curves_is_read_from_its_first_three_tables() {
        let tables = action_shake(2.0, 3.0, 4, &white_shake(), &mut Randoms::default(), |i, _| {
            (i + 1) as f32
        });
        let base = noise(1.0, 7, 10.0, 0, false, 0.0, 0.0, 0.0, &mut Randoms::default()).expect("white");
        assert_eq!(
            sample(&tables, 0.25),
            Some(Vec3::new(base[25], base[25] * 2.0, base[25] * 3.0))
        );
    }

    /// 0x007D0ED0's `2 < count`: a shake of fewer than three curves has fewer tables and gives nothing.
    #[test]
    fn a_shake_of_fewer_than_three_curves_gives_nothing() {
        let tables = action_shake(2.0, 3.0, 2, &white_shake(), &mut Randoms::default(), |_, _| 1.0);
        assert_eq!(tables.len(), 2);
        assert_eq!(sample(&tables, 0.25), None);
    }

    /// A read samples the table at trunc(local / 0.01), and past its end the last sample.
    #[test]
    fn a_sample_is_the_table_entry_with_no_interpolation() {
        let tables = [vec![1.0, 2.0, 3.0], vec![4.0, 5.0, 6.0], vec![7.0, 8.0, 9.0]];
        assert_eq!(sample(&tables, 0.015), Some(Vec3::new(2.0, 5.0, 8.0)));
        assert_eq!(sample(&tables, 5.0), Some(Vec3::new(3.0, 6.0, 9.0)));
        assert_eq!(sample(&tables[..2], 0.0), None);
    }

    /// The shake's noise draws the process's CRT stream, not one of its own: made from a stream anywhere, it is the same
    /// table (each type reseeds first: `srand` at 0x00A3C659 for a type 0, 0x00A3C1EB and 0x00A3C268 for types 1 and 2),
    /// and it leaves the stream where its last draw (`rand` 0x008E6A8E, 0x00A3C041) leaves it, which the next caller of
    /// `rand` takes up. A type the exe makes nothing of leaves the stream as it was.
    #[test]
    fn make_noise_0x00a3c530_reseeds_and_draws_the_crt_stream() {
        let mut fresh = Randoms::default();
        let mut busy = Randoms::default();
        for _ in 0..17 {
            busy.crt_rand();
        }
        for kind in [0, 1, 2] {
            let (mut a, mut b) = (fresh, busy);
            assert_eq!(
                noise(1.0, 9, 10.0, kind, false, 0.5, 0.0, 0.0, &mut a),
                noise(1.0, 9, 10.0, kind, false, 0.5, 0.0, 0.0, &mut b),
                "type {kind}: the seed alone decides the table"
            );
            assert_eq!(a, b, "type {kind}: the stream is left where the seed's draws leave it");
        }
        // Type 0, uncorrelated: srand(9), then 101 draws; the stream's next draw is the 102nd of srand(9).
        let mut after = Randoms::default();
        noise(1.0, 9, 10.0, 0, false, 0.5, 0.0, 0.0, &mut after);
        let mut want = crt(9);
        for _ in 0..101 {
            want();
        }
        assert_eq!(after.crt_rand(), want());
        let before = fresh;
        assert!(noise(1.0, 9, 10.0, 3, false, 0.5, 0.0, 0.0, &mut fresh).is_none());
        assert_eq!(fresh, before, "a type of no table draws nothing");
    }

    /// 0x007DAB73..0x007DABEF: the constructor makes the noise once for each curve, each call reseeding the CRT stream with
    /// the same seed: the stream after it is the stream after one noise, whatever the curves; with no curves no noise is
    /// made and the stream is untouched.
    #[test]
    fn action_shake_0x007da990_leaves_the_crt_stream_as_one_noise_does() {
        let mut one = Randoms::default();
        noise(1.0, 7, 10.0, 0, false, 0.0, 0.0, 0.0, &mut one);
        for curves in [1, 3] {
            let mut random = Randoms::default();
            action_shake(2.0, 3.0, curves, &white_shake(), &mut random, |_, _| 1.0);
            assert_eq!(random, one, "{curves} curves");
        }
        let mut untouched = Randoms::default();
        untouched.crt_rand();
        let before = untouched;
        action_shake(2.0, 3.0, 0, &white_shake(), &mut untouched, |_, _| 1.0);
        assert_eq!(untouched, before);
    }
}
