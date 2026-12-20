//! SpeedTree RT 4.1 `CBezierSpline` parser and 500-sample lookup table evaluator
//! (`FUN_1003b630`, `FUN_1003a370`, `FUN_1003ab40`, `FUN_1003a0f0`, `FUN_1003a950`).

use super::random::SpeedTreeRng;

const NUM_SAMPLES: usize = 500;
const INV_SAMPLES_MINUS_1: f64 = 0.002_004_008_041_694_760_3; // 0x10044ce0 (1.0 / 499.0 as f32 promoted to f64)

/// A 2D cubic Bezier spline sampled into a 500-entry uniform-X lookup table,
/// with `[min, max]` output range and symmetric `variance`.
#[derive(Clone, Debug)]
pub struct BezierSpline {
    pub variance: f32,
    pub min: f32,
    pub max: f32,
    pub num_points: usize,
    /// Pre-sampled Y values at `x = i / 499` for `i in 0..500`.
    samples: [f32; NUM_SAMPLES],
}

impl Default for BezierSpline {
    fn default() -> Self {
        Self {
            variance: 0.0,
            min: 0.0,
            max: 1.0,
            num_points: 0,
            samples: [0.0; NUM_SAMPLES],
        }
    }
}

impl BezierSpline {
    /// Constant 1.0 spline used by `FUN_10033240` for uninitialized supplemental curves.
    pub fn constant_one() -> Self {
        Self::parse("BezierSpline 0 1 0 { 2 0 1 1 0 0.1 1 1 1 0 0.1 }")
    }

    /// Parses a SpeedTree ASCII spline string:
    /// `BezierSpline <min> <max> <variance> { <n> (<px> <py> <tx> <ty> <len>)* }`
    pub fn parse(text: &str) -> Self {
        let mut spline = Self::default();
        let mut tokens = text.split_ascii_whitespace();
        if tokens.next() != Some("BezierSpline") {
            return spline;
        }
        spline.min = tokens.next().map_or(0.0, parse_speedtree_f32);
        spline.max = tokens.next().map_or(1.0, parse_speedtree_f32);
        spline.variance = tokens.next().map_or(0.0, parse_speedtree_f32);
        if tokens.next() != Some("{") {
            return spline;
        }
        let n: usize = tokens.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        spline.num_points = n;
        if n < 2 {
            return spline;
        }

        let mut pts: Vec<[f32; 2]> = Vec::with_capacity(n);
        let mut tangents: Vec<[f32; 2]> = Vec::with_capacity(n);
        let mut lengths: Vec<f32> = Vec::with_capacity(n);
        let mut ctrl: Vec<[f32; 2]> = Vec::with_capacity(n * 3 - 2);

        for i in 0..n {
            let px: f32 = tokens.next().map_or(0.0, parse_speedtree_f32);
            let py: f32 = tokens.next().map_or(0.0, parse_speedtree_f32);
            let mut tx: f32 = tokens.next().map_or(1.0, parse_speedtree_f32);
            let mut ty: f32 = tokens.next().map_or(0.0, parse_speedtree_f32);
            let len: f32 = tokens.next().map_or(0.0, parse_speedtree_f32);
            // FUN_1003c0b0 normalizes the tangent vector.
            let mag = (tx * tx + ty * ty).sqrt();
            if mag > 0.0 {
                tx /= mag;
                ty /= mag;
            }
            if i > 0 {
                let prev_p = pts[i - 1];
                let prev_t = tangents[i - 1];
                let prev_l = lengths[i - 1];
                // Outgoing control point from previous knot: prev_p + prev_t * prev_l
                ctrl.push([prev_p[0] + prev_t[0] * prev_l, prev_p[1] + prev_t[1] * prev_l]);
                // Incoming control point to current knot: p - t * len
                ctrl.push([px - tx * len, py - ty * len]);
            }
            pts.push([px, py]);
            tangents.push([tx, ty]);
            lengths.push(len);
            ctrl.push([px, py]);
        }

        spline.build_lut(&pts, &ctrl);
        spline
    }

    /// Replicates `FUN_1003ab40(this, 500)`: samples the piecewise cubic Bezier at 500
    /// parameter steps, then resamples onto a uniform X grid `i / 500` (endpoints exact).
    fn build_lut(&mut self, pts: &[[f32; 2]], ctrl: &[[f32; 2]]) {
        let n = pts.len();
        if n < 2 {
            return;
        }
        let segments = n - 1;
        let step = segments as f32 / (NUM_SAMPLES - 1) as f32;
        let mut curve = vec![[0.0f32; 2]; NUM_SAMPLES];
        let mut out_idx = 0usize;
        let mut t = 0.0f32;
        for seg in 0..segments {
            if out_idx >= NUM_SAMPLES {
                break;
            }
            let base = seg * 3;
            while t < 1.0 && out_idx < NUM_SAMPLES {
                curve[out_idx] = eval_cubic_bezier(ctrl[base], ctrl[base + 1], ctrl[base + 2], ctrl[base + 3], t);
                t += step;
                out_idx += 1;
            }
            t -= 1.0;
        }
        if out_idx < NUM_SAMPLES {
            curve[out_idx] = pts[n - 1];
        }

        self.samples[0] = pts[0][1];
        let mut cursor = 0usize;
        for (i, sample) in self.samples.iter_mut().enumerate().take(NUM_SAMPLES - 1).skip(1) {
            let x = i as f32 / NUM_SAMPLES as f32;
            while cursor < NUM_SAMPLES - 1 {
                if curve[cursor][0] <= x && x < curve[cursor + 1][0] {
                    break;
                }
                cursor += 1;
            }
            let idx = cursor.min(NUM_SAMPLES - 2);
            let denom = curve[idx + 1][0] - curve[idx][0];
            let frac = if denom == 0.0 { 0.0 } else { (x - curve[idx][0]) / denom };
            *sample = curve[idx][1] + (curve[idx + 1][1] - curve[idx][1]) * frac;
        }
        self.samples[NUM_SAMPLES - 1] = pts[n - 1][1];
    }

    /// Evaluates the normalized spline curve (before `[min, max]` mapping) at `x` in `[0, 1]`.
    fn sample_normalized(&self, x: f32) -> f32 {
        let clamped = x.clamp(0.0, 1.0);
        let idx = ((clamped * (NUM_SAMPLES - 1) as f32) as usize).min(NUM_SAMPLES - 1);
        if idx == NUM_SAMPLES - 1 {
            self.samples[NUM_SAMPLES - 1]
        } else {
            let y0 = self.samples[idx];
            let y1 = self.samples[idx + 1];
            let frac = ((f64::from(clamped) - idx as f64 * INV_SAMPLES_MINUS_1) / INV_SAMPLES_MINUS_1) as f32;
            y0 + (y1 - y0) * frac
        }
    }

    /// Evaluates the spline at `x` in `[0, 1]` without random variance (`FUN_1003a0f0`).
    pub fn evaluate(&self, x: f32) -> f32 {
        let y = self.sample_normalized(x);
        self.min + (self.max - self.min) * y
    }

    /// Evaluates the spline at `x` in `[0, 1]` with random variance (`FUN_1003a950`).
    pub fn evaluate_with_variance(&self, x: f32, rng: &mut SpeedTreeRng, scale_variance_by_value: bool) -> f32 {
        let y = self.sample_normalized(x);
        let mut delta = rng.uniform(-self.variance, self.variance);
        if scale_variance_by_value {
            delta *= y;
        }
        self.min + (self.max - self.min) * y + delta
    }

    /// Evaluates symmetric variance-only random offset scaled by the uninterpolated spline sample (`FUN_1003aa70`).
    pub fn evaluate_variance_only(&self, x: f32, rng: &mut SpeedTreeRng) -> f32 {
        let clamped = x.clamp(0.0, 1.0);
        let idx = ((f64::from(clamped) * (NUM_SAMPLES - 1) as f64 + 0.5) as usize).min(NUM_SAMPLES - 1);
        let amp = self.samples[idx] * self.variance;
        rng.uniform(-amp, amp)
    }
}

/// De Casteljau cubic Bezier evaluation (`FUN_1003a5f0`).
fn eval_cubic_bezier(p0: [f32; 2], p1: [f32; 2], p2: [f32; 2], p3: [f32; 2], t: f32) -> [f32; 2] {
    let a0 = [p0[0] + t * (p1[0] - p0[0]), p0[1] + t * (p1[1] - p0[1])];
    let a1 = [p1[0] + t * (p2[0] - p1[0]), p1[1] + t * (p2[1] - p1[1])];
    let a2 = [p2[0] + t * (p3[0] - p2[0]), p2[1] + t * (p3[1] - p2[1])];
    let b0 = [a0[0] + t * (a1[0] - a0[0]), a0[1] + t * (a1[1] - a0[1])];
    let b1 = [a1[0] + t * (a2[0] - a1[0]), a1[1] + t * (a2[1] - a1[1])];
    [b0[0] + t * (b1[0] - b0[0]), b0[1] + t * (b1[1] - b0[1])]
}

/// SpeedTree's custom ASCII float parser (`FUN_1003a790`) used by `CBezierSpline::Parse`.
/// Multiplies fractional digits by `0.1f32` (`0x3dcccccd`) iteratively, producing exact
/// SpeedTree rounding (e.g. `"0.01"` -> `0x3c23d70b`, +1 ULP above IEEE `0.01f32`).
fn parse_speedtree_f32(s: &str) -> f32 {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | b'\r') {
        i += 1;
    }
    let mut neg = false;
    if i < b.len() && b[i] == b'-' {
        neg = true;
        i += 1;
    } else if i < b.len() && b[i] == b'+' {
        i += 1;
    }
    let mut val = 0.0f32;
    while i < b.len() && b[i].is_ascii_digit() {
        let d = (b[i] - b'0') as i32;
        val = ((f64::from(val) * 10.0) as f32) + d as f32;
        i += 1;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let step_tenth = f64::from(0.1f32); // 0x100425e0
        let mut place = 0.1f32; // 0x100424a0
        while i < b.len() && b[i].is_ascii_digit() {
            let d = (b[i] - b'0') as i32;
            val = (f64::from(val) + f64::from(d) * f64::from(place)) as f32;
            place = (f64::from(place) * step_tenth) as f32;
            i += 1;
        }
    }
    if i < b.len()
        && matches!(b[i], b'e' | b'E')
        && let Ok(exp) = s[i + 1..].parse::<i32>()
    {
        let scale = 10.0f64.powi(exp) as f32;
        val *= scale;
    }
    if neg { -val } else { val }
}
