//! A cutscene shake's noise (`ASHK`, type 20): the tables its constructor makes (0x007DA990, the loop 0x007DAB73..0x007DAC59), as
//! `CutsceneShake_MakeNoise` (0x00A3C530) makes each, read in the exe and traced by hand in x87 (DAOLib dev/CUTSCENES.md, "The
//! shake's noise"; two independent readings agree).
//!
//! - Every table of one action is the same noise, restarted from the same seed: only the curve at `start + k x 0.01` (0x007D30B0,
//!   multiplied at 0x007DAC45) tells the axes apart. n = trunc(duration / 0.01) + 1 samples at 100 Hz, the CRT's `rand()` (0x008E6A8E,
//!   `x = x * 0x343FD + 0x269EC3`) turned to `rand() / 16383.5 - 1` (0x00A3C030), so -1 to 1.
//! - Type 0 is white; correlated it is filtered (0x00A3C110): out[k] = (1 / 2m) x the sum over i < 2m of exp(-((m - i) / m)^2) x
//!   noise[k + i], m = max(1, trunc(1 / (0.01 f))), over n + 2m white values. It divides by 2m, not by the weights' sum, so the
//!   amplitude falls.
//! - Types 1 and 2 are one routine (0x00A3C1E0): octaves 0 for a type 1, for a type 2 clamp(trunc(log2(1 / (0.01 f))) + 1, 3, 100); the
//!   loop is inclusive, so octaves + 1 run. Octave o has frequency 2^o f and amplitude roughness^o, and is reseeded from the draws made
//!   right after `srand(seed)`; its coarse noise is `trunc(duration x frequency) + 2` white values (smoothed (0.25, 0.5, 0.25) with
//!   0.75/0.25 ends when correlated), read at k x 0.01 by cosine interpolation (`CutsceneShake_CosineInterpolate`, 0x00A3C0C0: weight (1 - cos(x pi)) / 2 on the second). The sum is not normalised.
//! - Then the ramps (0x00A3C7C2): a sample over k x 0.01 / rampIn while k x 0.01 < rampIn, and over (duration - k x 0.01) / rampOut
//!   while k x 0.01 > duration - rampOut, each only where the ramp is over 0.001.
//! - Any other type leaves the engine's table uninitialised: none is made here, and the shake does nothing.

use daolib_sys::CutsceneAction;

/// A float's 0.01 as the double the engine multiplies by (0x00AE7FF0).
const DT: f64 = 0.009_999_999_776_482_582;
/// The double holding pi's float (0x00AF14C8), which the cosine interpolation multiplies by.
const PI: f64 = 3.141_592_741_012_573_2;

/// The double 0.5 (0x00AE70F8) the cosine interpolation halves `1 - cos` by (0x00A3C0E7).
const HALF: f64 = 0.5;

/// `CutsceneShake_CosineInterpolate` (0x00A3C0C0): the value `x` of the way from `a` to `b`, eased by a half cosine: the weight
/// (1 - cos(x pi)) / 2 on `b`, one less it on `a`. The angle `x pi` is stored as a float before `_CIcos` (0x00A3C0CA) and the cosine
/// as a float after it (0x00A3C0D7); the weight and the blend stay on the x87 stack, and only the result is stored as a float
/// (0x00A3C0FB). `x` is not clamped: outside 0 to 1 the cosine simply goes on.
pub fn cutscene_shake_cosine_interpolate(a: f32, b: f32, x: f32) -> f32 {
    let angle = (f64::from(x) * PI) as f32;
    let cosine = f64::from(angle).cos() as f32;
    let weight = (1.0 - f64::from(cosine)) * HALF;
    (weight * f64::from(b) + f64::from(a) * (1.0 - weight)) as f32
}

/// The CRT's `rand()`.
struct Rand(u32);

impl Rand {
    fn srand(&mut self, seed: u32) {
        self.0 = seed;
    }

    fn rand(&mut self) -> i32 {
        self.0 = self.0.wrapping_mul(214_013).wrapping_add(2_531_011);
        i32::try_from((self.0 >> 16) & 0x7FFF).unwrap_or(0)
    }
}

/// `white` (0x00A3C030).
fn white(rand: &mut Rand, count: usize) -> Vec<f32> {
    (0..count)
        .map(|_| (f64::from(rand.rand()) / 16383.5 - 1.0) as f32)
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

/// `Fractal` (0x00A3C1E0): `octaves + 1` octaves summed over `n` samples.
#[allow(clippy::too_many_arguments)]
fn fractal(
    rand: &mut Rand,
    duration: f32,
    seed: u32,
    freq: f32,
    correlated: bool,
    roughness: f32,
    octaves: usize,
    n: usize,
) -> Vec<f32> {
    rand.srand(seed);
    let seeds: Vec<u32> = (0..=octaves).map(|_| rand.rand() as u32).collect();
    let mut table = vec![0.0f32; n];
    for (o, &octave_seed) in seeds.iter().enumerate() {
        rand.srand(octave_seed);
        let frequency = 2.0f32.powi(o as i32) * freq;
        let amplitude = roughness.powi(o as i32);
        let period = 1.0f32 / frequency;
        let size = (f64::from(duration) / f64::from(period)) as usize + 2;
        let mut coarse = white(rand, size);
        if correlated {
            let before = coarse.clone();
            for j in 1..size.saturating_sub(1) {
                coarse[j] = 0.25 * before[j - 1] + 0.5 * before[j] + 0.25 * before[j + 1];
            }
            if size >= 2 {
                coarse[0] = 0.75 * before[0] + 0.25 * before[1];
                coarse[size - 1] = 0.25 * before[size - 2] + 0.75 * before[size - 1];
            }
        }
        for (k, out) in table.iter_mut().enumerate() {
            let t = (k as f64 * DT) as f32;
            let index = (f64::from(t) / f64::from(period)) as usize;
            let fraction = (t - index as f32 * period) / period;
            let value = cutscene_shake_cosine_interpolate(coarse[index], coarse[index + 1], fraction);
            *out += value * amplitude;
        }
    }
    table
}

/// The noise of a shake before the curves, for `n` samples of a run of `duration` seconds. None for a type the engine makes none of.
#[allow(clippy::too_many_arguments)]
fn noise(
    duration: f32,
    seed: u32,
    freq: f32,
    kind: u8,
    correlated: bool,
    roughness: f32,
    ramp_in: f32,
    ramp_out: f32,
) -> Option<Vec<f32>> {
    let n = (f64::from(duration) / 0.01) as usize + 1;
    let mut rand = Rand(0);
    let mut table = match kind {
        0 => {
            rand.srand(seed);
            if correlated {
                let m = ((1.0 / (f64::from(freq) * DT)) as usize).max(1);
                let source = white(&mut rand, n + 2 * m);
                filtered(n, m, &source)
            } else {
                white(&mut rand, n)
            }
        }
        1 => fractal(&mut rand, duration, seed, freq, correlated, 0.0, 0, n),
        2 => {
            let octaves = ((1.0 / (DT * f64::from(freq))).ln() / std::f64::consts::LN_2) as i64 + 1;
            let octaves = octaves.clamp(3, 100) as usize;
            fractal(&mut rand, duration, seed, freq, correlated, roughness, octaves, n)
        }
        _ => return None,
    };
    let duration = f64::from(duration);
    if f64::from(ramp_in) > 0.001 {
        for (k, v) in table.iter_mut().enumerate() {
            let at = k as f64 * DT;
            if at >= f64::from(ramp_in) {
                break;
            }
            *v *= (at as f32) / ramp_in;
        }
    }
    if f64::from(ramp_out) > 0.001 {
        for (k, v) in table.iter_mut().enumerate().rev() {
            let at = k as f64 * DT;
            if at <= duration - f64::from(ramp_out) {
                break;
            }
            *v *= ((duration - f64::from(at as f32)) as f32) / ramp_out;
        }
    }
    Some(table)
}

/// A shake's three tables, each the noise multiplied by one of its curves at `start + k x 0.01`; empty where it has fewer than three
/// curves or its noise type is one the engine makes no table of.
pub fn tables(x: &CutsceneAction) -> Vec<Vec<f32>> {
    let duration = x.stop - x.start;
    let Some(base) = noise(
        duration,
        x.shake_seed,
        x.shake_frequency,
        x.shake_noise_type,
        x.shake_correlated,
        x.shake_roughness,
        x.shake_ramp_in,
        x.shake_ramp_out,
    ) else {
        return Vec::new();
    };
    if x.curves.len() < 3 {
        return Vec::new();
    }
    x.curves
        .iter()
        .take(3)
        .map(|curve| {
            base.iter()
                .enumerate()
                .map(|(k, v)| v * curve.value_at(x.start + (k as f64 * DT) as f32))
                .collect()
        })
        .collect()
}

/// The values a shake gives at a time `local` seconds into it: the sample at `trunc(local / 0.01)` of each table, with no
/// interpolation. The engine reads with no bounds check; a read past a table's end is clamped to its last sample here, a defined
/// difference (it can only arise within a frame of the stop, where the engine reads whatever follows the table).
pub fn sample(tables: &[Vec<f32>], local: f32) -> Option<[f32; 3]> {
    let [a, b, c] = tables else { return None };
    let at = ((f64::from(local) / DT) as usize).min(a.len().checked_sub(1)?);
    Some([a[at], b[at.min(b.len() - 1)], c[at.min(c.len() - 1)]])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The CRT's generator: srand(1) then rand().
    #[test]
    fn the_generator_is_the_crts() {
        let mut rand = Rand(1);
        assert_eq!([(); 5].map(|()| rand.rand()), [41, 18467, 6334, 26500, 19169]);
    }

    /// The white noise from seed 1 (the first samples read from the engine's formula, `rand() / 16383.5 - 1`), a run of one second.
    #[test]
    fn white_noise_is_the_generators_values_scaled() {
        let table = noise(1.0, 1, 10.0, 0, false, 0.0, 0.0, 0.0).expect("white");
        assert_eq!(table.len(), 101);
        for (got, want) in table.iter().zip([-0.997_497_5, 0.127_170_62, -0.613_391_5]) {
            assert!((got - want).abs() < 1e-6, "{got} against {want}");
        }
        // An undefined type has no table.
        assert!(noise(1.0, 1, 10.0, 3, false, 0.0, 0.0, 0.0).is_none());
    }

    /// The other noises and the ramps are checked against reader a's transcription of the routine (not a live table of the game):
    /// shapes and sizes, and values to within what the x87 arithmetic leaves.
    #[test]
    fn the_other_noises_agree_with_the_readers_transcription() {
        // Type 2, correlated, run 2 s, seed 7, frequency 4, roughness 0.5, ramps 0.2 and 0.3.
        let fractal = noise(2.0, 7, 4.0, 2, true, 0.5, 0.2, 0.3).expect("fractal");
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
        let smooth = noise(2.0, 7, 4.0, 1, false, 0.0, 0.0, 0.0).expect("smooth");
        for (at, want) in [(0, -0.985_534_25), (50, 0.807_184_04), (200, -0.887_142_5)] {
            assert!((smooth[at] - want).abs() < 1e-4, "{at}: {} against {want}", smooth[at]);
        }
        // Type 0 correlated: the filtered white, its amplitude below the white's.
        let correlated = noise(1.0, 3, 20.0, 0, true, 0.0, 0.0, 0.0).expect("correlated");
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
        let table = noise(2.0, 7, 1.0, 1, false, 0.0, 0.0, 0.0).expect("smooth");
        let mut rand = Rand(7);
        let octave_seed = rand.rand() as u32;
        rand.srand(octave_seed);
        let coarse = white(&mut rand, 4);
        assert_eq!(table[0], coarse[0]);
        let fraction = (0.25f64 * 100.0 * DT) as f32;
        let want = cutscene_shake_cosine_interpolate(coarse[0], coarse[1], fraction);
        assert!((table[25] - want).abs() < 1e-6, "{} against {want}", table[25]);
    }

    /// A read samples the table at trunc(local / 0.01), and past its end the last sample.
    #[test]
    fn a_sample_is_the_table_entry_with_no_interpolation() {
        let tables = [vec![1.0, 2.0, 3.0], vec![4.0, 5.0, 6.0], vec![7.0, 8.0, 9.0]];
        assert_eq!(sample(&tables, 0.015), Some([2.0, 5.0, 8.0]));
        assert_eq!(sample(&tables, 5.0), Some([3.0, 6.0, 9.0]));
        assert_eq!(sample(&tables[..2], 0.0), None);
    }
}
