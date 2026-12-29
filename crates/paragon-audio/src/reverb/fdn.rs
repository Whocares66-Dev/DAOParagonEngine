//! Feedback delay network ([`Fdn`]) audio-sample processor.
//!
//! Matches `fmodex.dll`'s `FMOD_DSP_SFXREVERB` (`DSPSFXReverb` `0x100514bd..0x10051fc5`, `ASfxDsp::DoReverb`
//! `0x100570b0`): 8 mutually-prime delay lines with unitary mixing, integer bitmasked ring indexing (no `f32`
//! precision loss over long sessions), steady-state FDN energy normalization (`sqrt(1 - mean(g_i^2))` per
//! `SetReverb` `0x10051718..0x1005182c`), passive HF damping (`damp_k >= 0` per `0x100514c1`), and smooth
//! per-sample delay-length gliding.

use super::{ReverbDesign, ReverbProps};

/// Default sample rate when constructed with [`Fdn::new`].
pub const RATE: f32 = 44100.0;

pub const LINES: usize = 8;

/// The network's delay lengths in milliseconds (mutually prime sample counts, 30 to 73 ms), before density's scale.
pub const LINE_MS: [f32; LINES] = [29.7, 37.1, 41.1, 43.7, 53.3, 59.9, 67.1, 73.3];

pub const LINE_CAP: usize = 8192;

/// Input pre-delay ring capacity (holds > 0.68 s even at 96 kHz; max FMOD pre-delay is `0.3 + 0.1 = 0.4 s`).
pub const INPUT_CAP: usize = 1 << 16;

const LINE_MASK: usize = LINE_CAP - 1;
const INPUT_MASK: usize = INPUT_CAP - 1;

const _: () = {
    assert!(LINE_CAP.is_power_of_two());
    assert!(INPUT_CAP.is_power_of_two());
};

/// The early reflections' taps: milliseconds after the first, and level.
pub const TAPS: [(f32, f32); 6] = [
    (0.0, 1.0),
    (3.1, 0.8),
    (7.3, 0.65),
    (11.9, 0.5),
    (17.3, 0.4),
    (23.9, 0.3),
];

pub const ALLPASS: [usize; 2] = [142, 107];

/// Samples between loop-gain/damping coefficient recomputations while `scale` glides.
pub const REFRESH_EVERY: usize = 256;

/// Injection scale `1 / sqrt(2)`: with unitary Householder mixing and 4 output lines per stereo channel scaled by
/// `0.5`, each stereo channel's steady-state energy is `0.5 / (1 - mean_g2)`. Multiplying by `sqrt(1 - mean_g2)`
/// yields `sqrt(0.5) * late_gain`, matching `fmodex.dll` `DSPSFXReverb::SetReverb` (`0x10051718..0x1005182c`, where
/// `sqrt(4 / 8) = sqrt(0.5)`).
const LATE_FEED_SCALE: f32 = std::f32::consts::FRAC_1_SQRT_2;

fn shelf_coeff(hf_reference: f32, rate: f32) -> f32 {
    1.0 - f64::from(-std::f32::consts::TAU * hf_reference / rate).exp() as f32
}

fn normalized_tap_gains() -> [f32; TAPS.len()] {
    // Matches `fmodex.dll` `SetReflections` (`0x100516f6..0x1005170d`, early RMS scaled by `sqrt(0.125)` per side).
    let norm = TAPS.iter().map(|t| t.1 * t.1).sum::<f32>().sqrt();
    let scale = 0.5 / norm;
    let mut gains = [0.0f32; TAPS.len()];
    for (dst, &(_, g)) in gains.iter_mut().zip(TAPS.iter()) {
        *dst = g * scale;
    }
    gains
}

/// Flushes subnormal (denormal) and non-finite samples to zero to prevent CPU stalls and NaN latch-up in recursive
/// feedback filters.
#[inline]
fn sanitize(x: f32) -> f32 {
    if x.is_finite() && x.abs() >= 1e-30 { x } else { 0.0 }
}

fn step_allpass(buf: &mut [f32], pos: &mut usize, diffusion: f32, x: f32) -> f32 {
    let delayed = buf[*pos];
    let y = sanitize(delayed - diffusion * x);
    buf[*pos] = sanitize(x + diffusion * y);
    *pos += 1;
    if *pos >= buf.len() {
        *pos = 0;
    }
    y
}

/// The effect: the early taps and the late network, fed by the wet input.
pub struct Fdn {
    pub design: ReverbDesign,
    rate: f32,
    // smoothed
    early_gain: f32,
    late_gain: f32,
    late_norm: f32,
    scale: f32,
    early_delay_samples: f32,
    late_delay_samples: f32,
    // cached per-design coefficients
    cached_hf_ref: f32,
    shelf_a: f32,
    cached_lf_ref: f32,
    lf_shelf_a: f32,
    tap_gains: [f32; TAPS.len()],
    // input chain
    input: Vec<f32>,
    pos: usize,
    shelf: f32,
    lf_shelf: f32,
    // allpass stages (input diffusion, scaled to sample rate)
    allpass0: Vec<f32>,
    allpass0_pos: usize,
    allpass1: Vec<f32>,
    allpass1_pos: usize,
    // the network: LINES contiguous delay lines of length LINE_CAP
    lines: Vec<f32>,
    damp: [f32; LINES],
    loop_gain: [f32; LINES],
    damp_k: [f32; LINES],
    lens: [f32; LINES],
}

impl Default for Fdn {
    fn default() -> Self {
        Self::new()
    }
}

impl Fdn {
    pub fn new() -> Self {
        Self::with_sample_rate(RATE)
    }

    pub fn with_sample_rate(sample_rate: f32) -> Self {
        let rate = sample_rate.max(1.0);
        let off = ReverbDesign::of(&ReverbProps::OFF);
        let allpass0_len = ((ALLPASS[0] as f32 * rate / RATE).round() as usize).max(1);
        let allpass1_len = ((ALLPASS[1] as f32 * rate / RATE).round() as usize).max(1);
        let mut f = Self {
            design: off,
            rate,
            early_gain: 0.0,
            late_gain: 0.0,
            late_norm: 1.0,
            scale: off.length_scale,
            early_delay_samples: off.early_delay * rate,
            late_delay_samples: off.late_delay * rate,
            cached_hf_ref: off.hf_reference,
            shelf_a: shelf_coeff(off.hf_reference, rate),
            cached_lf_ref: off.lf_reference,
            lf_shelf_a: shelf_coeff(off.lf_reference, rate),
            tap_gains: normalized_tap_gains(),
            input: vec![0.0; INPUT_CAP],
            pos: 0,
            shelf: 0.0,
            lf_shelf: 0.0,
            allpass0: vec![0.0; allpass0_len],
            allpass0_pos: 0,
            allpass1: vec![0.0; allpass1_len],
            allpass1_pos: 0,
            lines: vec![0.0; LINES * LINE_CAP],
            damp: [0.0; LINES],
            loop_gain: [0.0; LINES],
            damp_k: [0.0; LINES],
            lens: [0.0; LINES],
        };
        f.set_design(off);
        f
    }

    /// Takes a new design. The coefficients follow the design (the delay lengths and pre-delays glide smoothly per
    /// sample, so changes in density or room delays never click); an effect that turns off forgets its tail, as FMOD's
    /// does at Room -10000.
    pub fn set_design(&mut self, design: ReverbDesign) {
        if self.design.active && !design.active {
            self.clear();
        } else if !self.design.active && design.active {
            // Turning on from silence: snap delay lengths and pre-delays immediately so activation never sweeps.
            self.scale = design.length_scale;
            self.early_delay_samples = design.early_delay * self.rate;
            self.late_delay_samples = design.late_delay * self.rate;
        }
        self.design = design;
        self.cached_hf_ref = design.hf_reference;
        self.shelf_a = shelf_coeff(design.hf_reference, self.rate);
        self.cached_lf_ref = design.lf_reference;
        self.lf_shelf_a = shelf_coeff(design.lf_reference, self.rate);
        self.coefficients();
    }

    pub fn clear(&mut self) {
        self.input.fill(0.0);
        self.lines.fill(0.0);
        self.allpass0.fill(0.0);
        self.allpass1.fill(0.0);
        self.damp = [0.0; LINES];
        self.shelf = 0.0;
        self.lf_shelf = 0.0;
        self.early_gain = 0.0;
        self.late_gain = 0.0;
        self.early_delay_samples = self.design.early_delay * self.rate;
        self.late_delay_samples = self.design.late_delay * self.rate;
        self.pos = 0;
    }

    /// Updates delay lengths from `self.scale`, clamped to valid ring offsets.
    #[inline]
    fn update_lengths(&mut self) {
        let max_len = (LINE_CAP - 2) as f32;
        for (i, ms) in LINE_MS.iter().enumerate() {
            self.lens[i] = (ms * 0.001 * self.rate * self.scale).clamp(1.0, max_len);
        }
    }

    /// Per-line loop gains, passive HF damping (`damp_k >= 0`), and FMOD's steady-state FDN energy normalization
    /// (`sqrt(1 - mean(g_i^2))`, `fmodex.dll` `DSPSFXReverb::SetReverb` `0x10051718..0x1005182c`).
    fn coefficients(&mut self) {
        self.update_lengths();
        let mut sum_g2 = 0.0f32;
        for i in 0..LINES {
            let (g, h) = self.design.loop_gains(self.lens[i] / self.rate);
            self.loop_gain[i] = g;
            sum_g2 += g * g;
            let denom = g + h;
            self.damp_k[i] = if denom > 0.0 { ((g - h) / denom).max(0.0) } else { 0.0 };
        }
        let mean_g2 = sum_g2 / LINES as f32;
        self.late_norm = (1.0 - mean_g2).max(1e-6).sqrt();
    }

    #[cfg(test)]
    pub(super) fn set_pos(&mut self, pos: usize) {
        self.pos = pos;
    }

    /// One stereo frame in, one stereo frame out.
    pub fn tick(&mut self, input: [f32; 2]) -> [f32; 2] {
        self.tick_mono(0.5 * (sanitize(input[0]) + sanitize(input[1])))
    }

    /// One mono wet frame in, one stereo wet frame out.
    pub fn tick_mono(&mut self, mono: f32) -> [f32; 2] {
        if !self.design.active {
            return [0.0; 2];
        }
        let d = self.design;
        let smooth = (1.0 / (self.rate * 0.011)).min(1.0);
        // Gains and the length scale glide to the design's.
        self.early_gain += (d.early_gain - self.early_gain) * smooth;
        self.late_gain += (d.late_gain * self.late_norm - self.late_gain) * smooth;
        if (self.scale - d.length_scale).abs() > 1e-6 {
            self.scale += (d.length_scale - self.scale).clamp(-1e-5, 1e-5);
            self.update_lengths();
            if self.pos.is_multiple_of(REFRESH_EVERY) {
                self.coefficients();
            }
        }
        // The wet input: mono, with HF shelf (`RoomHF` above `HFReference`) and LF shelf (`RoomLF` below `LFReference`).
        if d.hf_reference != self.cached_hf_ref {
            self.cached_hf_ref = d.hf_reference;
            self.shelf_a = shelf_coeff(d.hf_reference, self.rate);
        }
        if d.lf_reference != self.cached_lf_ref {
            self.cached_lf_ref = d.lf_reference;
            self.lf_shelf_a = shelf_coeff(d.lf_reference, self.rate);
        }
        let mono = sanitize(mono);
        self.shelf = sanitize(self.shelf + self.shelf_a * (mono - self.shelf));
        let hf_shaped = sanitize(self.shelf + (mono - self.shelf) * d.hf_gain);
        self.lf_shelf = sanitize(self.lf_shelf + self.lf_shelf_a * (hf_shaped - self.lf_shelf));
        let wet = sanitize((hf_shaped - self.lf_shelf) + self.lf_shelf * d.lf_gain);
        self.input[self.pos & INPUT_MASK] = wet;
        let rate = self.rate;
        let max_input_delay = (INPUT_CAP - 2) as f32;
        let target_early = (d.early_delay * rate).clamp(0.0, max_input_delay);
        let target_late = (d.late_delay * rate).clamp(0.0, max_input_delay);
        self.early_delay_samples += ((target_early - self.early_delay_samples) * smooth).clamp(-0.25, 0.25);
        self.late_delay_samples += ((target_late - self.late_delay_samples) * smooth).clamp(-0.25, 0.25);
        let at_samples = |delay_samples: f32, pos: usize, buf: &[f32]| -> f32 {
            let clamped = delay_samples.clamp(0.0, max_input_delay);
            let n = clamped.floor() as usize;
            let frac = clamped - n as f32;
            let s0 = buf[pos.wrapping_sub(n) & INPUT_MASK];
            let s1 = buf[pos.wrapping_sub(n + 1) & INPUT_MASK];
            s0 + (s1 - s0) * frac
        };
        // Early reflections: taps after the first reflection's delay, alternately to each side.
        let mut early = [0.0f32; 2];
        for (k, (&(ms, _), &gain)) in TAPS.iter().zip(self.tap_gains.iter()).enumerate() {
            early[k % 2] += gain * at_samples(self.early_delay_samples + ms * 0.001 * rate, self.pos, &self.input);
        }
        // The late input: the wet after the late delay, through the diffusion allpasses.
        let x = at_samples(self.late_delay_samples, self.pos, &self.input);
        let x = step_allpass(&mut self.allpass0, &mut self.allpass0_pos, d.diffusion, x);
        let x = step_allpass(&mut self.allpass1, &mut self.allpass1_pos, d.diffusion, x);
        // The network: exact integer bitmasked indexing avoids `f32` precision loss over long sessions (#684).
        let mut y = [0.0f32; LINES];
        for (i, line) in self.lines.as_chunks::<LINE_CAP>().0.iter().enumerate() {
            let delay = self.lens[i];
            let delay_int = delay.floor() as usize;
            let frac = delay - delay_int as f32;
            let i0 = self.pos.wrapping_sub(delay_int) & LINE_MASK;
            let i1 = self.pos.wrapping_sub(delay_int + 1) & LINE_MASK;
            let v = line[i0] + (line[i1] - line[i0]) * frac;
            let k = self.damp_k[i];
            self.damp[i] = sanitize(self.loop_gain[i] * (1.0 - k) * v + k * self.damp[i]);
            y[i] = self.damp[i];
        }
        let sum: f32 = y.iter().sum();
        let spread = 2.0 / LINES as f32 * sum;
        let feed = x * LATE_FEED_SCALE;
        let write_idx = self.pos & LINE_MASK;
        for (i, line) in self.lines.as_chunks_mut::<LINE_CAP>().0.iter_mut().enumerate() {
            let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
            line[write_idx] = sanitize(y[i] - spread + feed * sign);
        }
        let mut late = [0.0f32; 2];
        for (i, v) in y.iter().enumerate() {
            let sign = if (i / 2) % 2 == 0 { 1.0 } else { -1.0 };
            late[i % 2] += sign * v * 0.5;
        }
        self.pos = self.pos.wrapping_add(1);
        let out = [
            early[0] * self.early_gain + late[0] * self.late_gain,
            early[1] * self.early_gain + late[1] * self.late_gain,
        ];
        if !out[0].is_finite() || !out[1].is_finite() {
            self.clear();
            return [0.0; 2];
        }
        out
    }
}
