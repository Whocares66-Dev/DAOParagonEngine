//! A cutscene shake's noise (`ASHK`, type 20): the tables its constructor makes (0x007DA990, the loop
//! 0x007DAB73..0x007DAC59), as `CutsceneShake_MakeNoise` (0x00A3C530) makes each, read in the exe and traced by hand in
//! x87 (DAOLib dev/CUTSCENES.md, "The shake's noise"; two independent readings agree).
//!
//! - Every table of one action is the same noise, restarted from the same seed: only the curve at `start + k x 0.01`
//!   (0x007D30B0, multiplied at 0x007DAC45) tells the axes apart. n = trunc(duration / 0.01) + 1 samples at 100 Hz, the
//!   CRT's `rand()` (0x008E6A8E, `x = x * 0x343FD + 0x269EC3`) turned to `rand() / 16383.5 - 1` (0x00A3C030), so -1
//!   to 1.
//! - The CRT's stream is the process's own, the one every other caller of `rand` draws ([`Randoms`]' `crt`): the noise
//!   reseeds it with `srand` and draws it, and leaves it where its last draw left it, as the exe does.
//! - Type 0 is white; correlated it is filtered (0x00A3C110): out\[k\] = (1 / 2m) x the sum over i < 2m of exp(-((m -
//!   i) / m)^2) x noise[k + i], m = max(1, trunc(1 / (0.01 f))), over n + 2m white values. It divides by 2m, not by the
//!   weights' sum, so the amplitude falls.
//! - Types 1 and 2 are one routine (0x00A3C1E0): octaves 0 for a type 1, for a type 2 clamp(trunc(log2(1 / (0.01 f))) +
//!   1, 3, 100); the loop is inclusive, so octaves + 1 run. Octave o has frequency 2^o f and amplitude roughness^o, and
//!   is reseeded from the draws made right after `srand(seed)`; its coarse noise is `trunc(duration x frequency) + 2`
//!   white values (smoothed (0.25, 0.5, 0.25) with 0.75/0.25 ends when correlated), read at k x 0.01 by cosine
//!   interpolation (`CutsceneShake_CosineInterpolate`, 0x00A3C0C0: weight (1 - cos(x pi)) / 2 on the second). The sum
//!   is not normalised.
//! - Then the ramps (0x00A3C7C2): a sample over k x 0.01 / rampIn while k x 0.01 < rampIn, and over (duration - k x
//!   0.01) / rampOut while k x 0.01 > duration - rampOut, each only where the ramp is over 0.001.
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

/// `CutsceneShake_CosineInterpolate` (0x00A3C0C0): the value `x` of the way from `a` to `b`, eased by a half cosine:
/// the weight (1 - cos(x pi)) / 2 on `b`, one less it on `a`. The angle `x pi` is stored as a float before `_CIcos`
/// (0x00A3C0CA) and the cosine as a float after it (0x00A3C0D7); the weight and the blend stay on the x87 stack, and
/// only the result is stored as a float (0x00A3C0FB). `x` is not clamped: outside 0 to 1 the cosine simply goes on.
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

/// `CutsceneShake_MakeOctaveNoise` (0x00A3C1E0): `octaves + 1` octaves summed over `n` samples. The smoothing and the
/// fraction between coarse samples are x87 sums of floats rounded once to a float, exact in doubles. The CRT's stream
/// is reseeded with `seed` (`srand` at 0x00A3C1EB), each octave's seed drawn from it (`rand` at 0x00A3C220), then
/// reseeded with each octave's in turn (`srand` at 0x00A3C268) before its coarse values are drawn.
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

/// What a ramp must exceed to be applied at all: the double 0.001 at 0x00B23130 (compared at 0x00A3C6E8 and
/// 0x00A3C822).
const RAMP_MIN: f64 = 0.001;

/// The fewest octaves a type 2 noise has (0x00A3C5E3..0x00A3C5E8).
pub const MIN_OCTAVES: usize = 3;
/// The most octaves a type 2 noise has (0x00A3C5D7..0x00A3C5DC).
pub const MAX_OCTAVES: usize = 100;

/// The octaves of a type 2 noise of frequency `freq` (0x00A3C597..0x00A3C5E8): trunc(log2(1 / (0.01 f))) + 1, at least
/// [`MIN_OCTAVES`] and at most [`MAX_OCTAVES`]. The reciprocal, its log and the log of 2 (the double 2.0 at 0x00AE7108)
/// are each stored as a float (0x00A3C59F, 0x00A3C5AC, 0x00A3C5C3) and the quotient of the two logs is taken unrounded.
/// The truncation is [`ftol`]'s: a frequency of 0 (an infinite quotient) or under 0 (the log of a negative, not a
/// number) gives the lowest int, one more than which is still under 3, so [`MIN_OCTAVES`].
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

/// `CutsceneShake_MakeNoise` (0x00A3C530): the noise of a shake before the curves, for `n` samples of a run of
/// `duration` seconds, ramped in and out: n = trunc(duration / [`DT`]) + 1 (0x00A3C543..0x00A3C553), the float 0.01
/// widened, not the decimal: a duration of 0.7 has 71 samples, not 70. Its draws are the CRT stream's of `random`,
/// reseeded with `seed` (`srand` at 0x00A3C659 for a type 0, [`fractal`]'s for types 1 and 2) and left after its last
/// draw.
///
/// None for a type other than 0, 1 or 2, with the stream untouched. The engine fills nothing for one (0x00A3C591 jumps
/// past every generator): it ramps and returns the table as the allocator gave it, heap garbage that no reading of the
/// code defines, so no table is made here and the shake does nothing.
///
/// Not ported, being the engine's memory and calling convention and not the rule: the allocation's size saturated on
/// overflow (0x00A3C560..0x00A3C568, counts past 2^30 that no cut's duration in hundredths of a second reaches), the
/// free of the correlated source (0x00A3C6CF), the ramp loops unrolled by four (0x00A3C704, 0x00A3C848: the same test
/// and factor as their one-at-a-time tails), and the count and table written through out-parameters (0x00A3C988).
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

/// A shake action's noise as its constructor reads it from the cut (0x007DA990): fields 5603 (the seed), 5604 (the
/// frequency), 5605 (the noise type), 5606 (correlated, any nonzero byte), 5607 (the roughness), 5608 and 5609 (the
/// ramps in and out).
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

/// `EC::Cutscene::Actor::ActionShake::ActionShake` (0x007DA990): the action's noise tables, one for each of its
/// `curves` (the table list resized to the curve count, 0x007DAB6E), each the noise `CutsceneShake_MakeNoise`
/// (0x00A3C530) makes from the action's start and stop, sample k then multiplied by `eval_curve(i, float(k x 0.01))`
/// (`Action::EvalCurve` 0x007D30B0: curve i at the action's start plus that; the multiply at 0x007DAC45, stored as a
/// float). The update reads only the first three (0x007D0ED0), and none where there are fewer. A noise type the engine
/// makes no table of gives none here.
///
/// The noise draws `random`'s CRT stream ([`noise`]). Each curve's call reseeds it with the same seed and draws as
/// many, so the stream after the last call is the stream after the first: the noise is made once and shared. With no
/// curves the loop does not run (0x007DAB73), and the stream is not touched.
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

/// The values a shake gives at a time `local` seconds into it: the sample at `trunc(local / 0.01)` of each of its first
/// three tables (0x007D0ED0 reads tables 0 to 2 where it has three or more), with no interpolation. The engine reads
/// with no bounds check; a read past a table's end is clamped to its last sample here, a defined difference (it can
/// only arise within a frame of the stop, where the engine reads whatever follows the table).
pub fn sample(tables: &[Vec<f32>], local: f32) -> Option<Vec3> {
    let [a, b, c, ..] = tables else { return None };
    let at = ((f64::from(local) / DT) as usize).min(a.len().checked_sub(1)?);
    Some(Vec3::new(a[at], b[at.min(b.len() - 1)], c[at.min(c.len() - 1)]))
}

#[cfg(test)]
mod tests;
