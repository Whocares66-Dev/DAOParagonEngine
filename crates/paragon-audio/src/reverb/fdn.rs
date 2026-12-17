//! Feedback delay network ([`Fdn`]) audio-sample processor.

use super::{ReverbDesign, ReverbProps};

/// The buses' sample rate.
pub const RATE: f32 = 44100.0;

pub const LINES: usize = 8;

/// The network's delay lengths in milliseconds (mutually prime sample counts, 30 to 73 ms), before density's scale.
pub const LINE_MS: [f32; LINES] = [29.7, 37.1, 41.1, 43.7, 53.3, 59.9, 67.1, 73.3];

pub const LINE_CAP: usize = 8192;

pub const INPUT_CAP: usize = 1 << 15;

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

/// The samples between recomputations of the line coefficients while the length scale glides: our reverb's own design
/// (FMOD's reverb DSP is closed, so the exe holds no value to cite).
pub const REFRESH_EVERY: usize = 256;

fn shelf_coeff(hf_reference: f32) -> f32 {
    1.0 - f64::from(-std::f32::consts::TAU * hf_reference / RATE).exp() as f32
}

fn normalized_tap_gains() -> [f32; TAPS.len()] {
    let norm = TAPS.iter().map(|t| t.1 * t.1).sum::<f32>().sqrt();
    let mut gains = [0.0f32; TAPS.len()];
    for (dst, &(_, g)) in gains.iter_mut().zip(TAPS.iter()) {
        *dst = g / norm;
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
    // smoothed
    early_gain: f32,
    late_gain: f32,
    scale: f32,
    // cached per-design coefficients
    cached_hf_ref: f32,
    shelf_a: f32,
    tap_gains: [f32; TAPS.len()],
    // input chain
    input: Vec<f32>,
    pos: usize,
    shelf: f32,
    // allpass stages (input diffusion)
    allpass0: [f32; ALLPASS[0]],
    allpass0_pos: usize,
    allpass1: [f32; ALLPASS[1]],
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
        let off = ReverbDesign::of(&ReverbProps::OFF);
        let mut f = Self {
            design: off,
            early_gain: 0.0,
            late_gain: 0.0,
            scale: 1.0,
            cached_hf_ref: off.hf_reference,
            shelf_a: shelf_coeff(off.hf_reference),
            tap_gains: normalized_tap_gains(),
            input: vec![0.0; INPUT_CAP],
            pos: 0,
            shelf: 0.0,
            allpass0: [0.0; ALLPASS[0]],
            allpass0_pos: 0,
            allpass1: [0.0; ALLPASS[1]],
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

    /// Takes a new design. The coefficients follow the design (the delay lengths glide, so a change in density never
    /// clicks); an effect that turns off forgets its tail, as FMOD's does at Room -10000.
    pub fn set_design(&mut self, design: ReverbDesign) {
        if self.design.active && !design.active {
            self.clear();
        }
        self.design = design;
        self.cached_hf_ref = design.hf_reference;
        self.shelf_a = shelf_coeff(design.hf_reference);
        self.coefficients();
    }

    fn clear(&mut self) {
        self.input.fill(0.0);
        self.lines.fill(0.0);
        self.allpass0.fill(0.0);
        self.allpass1.fill(0.0);
        self.damp = [0.0; LINES];
        self.shelf = 0.0;
        self.early_gain = 0.0;
        self.late_gain = 0.0;
    }

    /// The per-line loop gains from the decay time and the one-pole low-pass that gives the high-frequency decay: a
    /// line of gain `g` at low and `h` at high frequencies is `g (1 - k) / (1 - k z^-1)` with `k = (g - h) / (g + h)`.
    fn coefficients(&mut self) {
        for (i, ms) in LINE_MS.iter().enumerate() {
            // Milliseconds to seconds, then to samples.
            self.lens[i] = ms * 0.001 * RATE * self.scale;
            let (g, h) = self.design.loop_gains(self.lens[i] / RATE);
            self.loop_gain[i] = g;
            let denom = g + h;
            self.damp_k[i] = if denom > 0.0 { (g - h) / denom } else { 0.0 };
        }
    }

    /// One frame in, one out.
    pub fn tick(&mut self, input: [f32; 2]) -> [f32; 2] {
        if !self.design.active {
            return [0.0; 2];
        }
        let d = self.design;
        // Gains and the length scale glide to the design's.
        self.early_gain += (d.early_gain - self.early_gain) * 0.002;
        self.late_gain += (d.late_gain - self.late_gain) * 0.002;
        if (self.scale - d.length_scale).abs() > 1e-6 {
            self.scale += (d.length_scale - self.scale).clamp(-1e-5, 1e-5);
            if self.pos.is_multiple_of(REFRESH_EVERY) {
                self.coefficients();
            }
        }
        // The wet input: mono, its high frequencies down by RoomHF above the reference (a shelf).
        if d.hf_reference != self.cached_hf_ref {
            self.cached_hf_ref = d.hf_reference;
            self.shelf_a = shelf_coeff(d.hf_reference);
        }
        let mono = 0.5 * (sanitize(input[0]) + sanitize(input[1]));
        self.shelf = sanitize(self.shelf + self.shelf_a * (mono - self.shelf));
        let wet = sanitize(self.shelf + (mono - self.shelf) * d.hf_gain);
        self.input[self.pos & INPUT_MASK] = wet;
        let at = |delay_s: f32, pos: usize, buf: &[f32]| -> f32 {
            let n = ((delay_s * RATE) as usize).min(INPUT_MASK);
            buf[pos.wrapping_sub(n) & INPUT_MASK]
        };
        // Early reflections: taps after the first reflection's delay, alternately to each side.
        let mut early = [0.0f32; 2];
        for (k, (&(ms, _), &gain)) in TAPS.iter().zip(self.tap_gains.iter()).enumerate() {
            early[k % 2] += gain * at(d.early_delay + ms * 0.001, self.pos, &self.input);
        }
        // The late input: the wet after the late delay, through the diffusion allpasses.
        let x = at(d.late_delay, self.pos, &self.input);
        let x = step_allpass(&mut self.allpass0, &mut self.allpass0_pos, d.diffusion, x);
        let x = step_allpass(&mut self.allpass1, &mut self.allpass1_pos, d.diffusion, x);
        // The network.
        let mut y = [0.0f32; LINES];
        for (i, line) in self.lines.as_chunks::<LINE_CAP>().0.iter().enumerate() {
            let read = self.pos as f32 - self.lens[i];
            let n = read.floor();
            let frac = read - n;
            let n = n as isize;
            let s0 = line[(n as usize) & LINE_MASK];
            let s1 = line[(n.wrapping_add(1) as usize) & LINE_MASK];
            let v = s0 + (s1 - s0) * frac;
            let k = self.damp_k[i];
            self.damp[i] = sanitize(self.loop_gain[i] * (1.0 - k) * v + k * self.damp[i]);
            y[i] = self.damp[i];
        }
        let sum: f32 = y.iter().sum();
        let spread = 2.0 / LINES as f32 * sum;
        let feed = x * 0.35;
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
