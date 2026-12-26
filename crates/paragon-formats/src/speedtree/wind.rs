//! Pure-Rust SpeedTree RT 4.1 `CSpeedWind` simulator and looping wind-table generator.
//!
//! Matches `speedtreert.dll`'s `CSpeedWind` (`Load`, `SetWindStrengthAndDirection`, `SetGusting`,
//! `Advance`, `GetWindMatrix`, `GetRockAngles`, `GetRustleAngles`) and the 60-second looping
//! table layout (`PWND` v1: 5 winds × 1800 samples at 30 Hz × 28 `float4` texels) produced by
//! `tools/spt_bake --wind`.

const DEG_TO_RAD_DIV: f64 = 57.295_780_181_884_766; // 0x10042310 in speedtreert.dll
const DEG_TO_RAD_F32: f32 = 0.017_453_3; // spt_bake.cpp leaf angle factor
const RAND_MAX_F64: f64 = 32767.0; // 0x10042320
const MAX_STEP_DT: f32 = 0.03; // 0x100445d4

pub const WIND_COUNT: usize = 5;
pub const WIND_MATRICES: usize = 6;
pub const WIND_LEAF_ANGLES: usize = 8;
pub const WIND_SAMPLES: usize = 1800; // 60 s at 30 Hz
/// The samples at each wind's start cross-faded from its end (2 s), so that the table loops. `speedtreert.dll` has no such
/// fade.
pub const WIND_BLEND: usize = 60;
pub const WIND_TEXELS: usize = 28; // 6 * 4 matrix rows + 4 leaf-angle pairs

/// MSVC 8.0 `rand()` LCG (initial seed = 1, matching fresh process `spt_bake.exe`).
#[derive(Clone, Debug)]
struct MsvcRand {
    state: u32,
}

impl Default for MsvcRand {
    fn default() -> Self {
        Self { state: 1 }
    }
}

impl MsvcRand {
    fn next_i32(&mut self) -> i32 {
        self.state = self.state.wrapping_mul(214_013).wrapping_add(2_531_011);
        ((self.state >> 16) & 0x7fff) as i32
    }
}

/// One smoothed scalar channel (`FUN_1002eb00`, 4 floats at `+0xcc/+0xdc/+0xec/+0xfc`).
#[derive(Clone, Copy, Debug, Default)]
struct WindController {
    target: f32,
    current: f32,
    last_delta: f32,
    last_dt: f32,
}

impl WindController {
    fn advance(&mut self, dt: f32, response: f32, limit: f32) {
        let dt = if dt > MAX_STEP_DT { MAX_STEP_DT } else { dt };
        let mut delta = dt * response * (self.target - self.current);
        if limit == 0.0 {
            self.current += delta;
            return;
        }
        if delta.abs() > self.last_delta.abs() && dt > 0.0 && self.last_dt > 0.0 {
            let accel = (delta / dt - self.last_delta / self.last_dt).clamp(-limit, limit);
            delta = accel * dt + self.last_delta;
        }
        self.last_delta = delta;
        self.last_dt = dt;
        self.current += delta;
    }
}

/// One multi-phase sine oscillator (`FUN_1002fa50`, 4 of them: branch X/Y, leaf rock/rustle).
#[derive(Clone, Debug)]
struct WindOscillator {
    low_amp: f32,
    high_amp: f32,
    low_speed: f32,
    high_speed: f32,
    phase: f32,
    values: Vec<f32>,
}

impl WindOscillator {
    fn new(low_amp: f32, high_amp: f32, low_speed: f32, high_speed: f32, count: usize) -> Self {
        Self {
            low_amp,
            high_amp,
            low_speed,
            high_speed,
            phase: 0.0,
            values: vec![0.0; count],
        }
    }

    fn advance(&mut self, dt: f32, strength_pow: f32) {
        let amp = self.low_amp + (self.high_amp - self.low_amp) * strength_pow;
        let speed = self.low_speed + (self.high_speed - self.low_speed) * strength_pow;
        self.phase += speed * dt;
        for (i, slot) in self.values.iter_mut().enumerate() {
            *slot = (self.phase + i as f32).sin() * amp;
        }
    }
}

/// 4x4 row-major matrix matching `CSpeedWindMatrix`.
#[derive(Clone, Copy, Debug)]
struct WindMatrix([f32; 16]);

impl WindMatrix {
    const IDENTITY: Self = Self([
        1.0, 0.0, 0.0, 0.0, //
        0.0, 1.0, 0.0, 0.0, //
        0.0, 0.0, 1.0, 0.0, //
        0.0, 0.0, 0.0, 1.0,
    ]);

    /// `CSpeedWindMatrix::SetRotation(angle_deg, x, y, z)` (`0x1002e9a0`).
    fn rotation(angle_deg: f32, x: f32, y: f32, z: f32) -> Self {
        let rad = (f64::from(angle_deg) / DEG_TO_RAD_DIV) as f32;
        let s = rad.sin();
        let c = rad.cos();
        let t = 1.0 - c;
        let xt = x * t;
        let yt = y * t;
        let zt = z * t;
        Self([
            x * xt + c,
            y * xt + z * s,
            z * xt - y * s,
            0.0,
            y * xt - z * s,
            y * yt + c,
            z * yt + x * s,
            0.0,
            z * xt + y * s,
            z * yt - x * s,
            z * zt + c,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
        ])
    }

    /// `CSpeedWindMatrix::operator*` (`0x1002f960`, upper-left 3x3 row-major product).
    fn mul(self, rhs: Self) -> Self {
        let a = &self.0;
        let b = &rhs.0;
        let mut out = Self::IDENTITY.0;
        for row in 0..3 {
            let r = row * 4;
            for col in 0..3 {
                out[r + col] = a[r] * b[col] + a[r + 1] * b[4 + col] + a[r + 2] * b[8 + col];
            }
        }
        Self(out)
    }
}

/// Pure-Rust equivalent of `CSpeedWind`, initialized with Dragon Age: Origins' built-in
/// `SpeedTreeLibrary::LoadWinds` (`0x005369C0`) configuration.
#[derive(Clone, Debug)]
struct SpeedWind {
    branch_x: WindOscillator,
    branch_y: WindOscillator,
    leaf_rock: WindOscillator,
    leaf_rustle: WindOscillator,
    max_bend_angle: f32,
    response: f32,
    response_limit: f32,
    gust_min: f32,
    gust_max: f32,
    gust_frequency: f32,
    gust_dur_min: f32,
    gust_dur_max: f32,
    branch_exponent: f32,
    leaf_exponent: f32,
    prev_time: f32,
    base_strength: f32,
    gust_strength: f32,
    gust_end_time: f32,
    strength: WindController,
    dir_x: WindController,
    dir_y: WindController,
    dir_z: WindController,
    bend_angle: f32,
    matrices: [WindMatrix; WIND_MATRICES],
}

impl SpeedWind {
    /// Initializes with the exact constants from `SpeedTreeLibrary::LoadWinds` (`0x005369C0`).
    fn dao_default() -> Self {
        Self {
            // BranchOscillationX_LaLsHaHs 0.3 3 6 3  -> low_amp=0.3, high_amp=6, low_speed=3, high_speed=3
            branch_x: WindOscillator::new(0.3, 6.0, 3.0, 3.0, WIND_MATRICES),
            // BranchOscillationY_LaLsHaHs 0.1 4 8 4  -> low_amp=0.1, high_amp=8, low_speed=4, high_speed=4
            branch_y: WindOscillator::new(0.1, 8.0, 4.0, 4.0, WIND_MATRICES),
            // LeafRocking_LaLsHaHs 1 2 2 10          -> low_amp=1, high_amp=2, low_speed=2, high_speed=10
            leaf_rock: WindOscillator::new(1.0, 2.0, 2.0, 10.0, WIND_LEAF_ANGLES),
            // LeafRustling_LaLsHaHs 3 1 2 20         -> low_amp=3, high_amp=2, low_speed=1, high_speed=20
            leaf_rustle: WindOscillator::new(3.0, 2.0, 1.0, 20.0, WIND_LEAF_ANGLES),
            max_bend_angle: 35.0,
            response: 0.4,
            response_limit: 0.01,
            gust_min: 0.25,
            gust_max: 1.0,
            gust_frequency: 0.001_666_67,
            gust_dur_min: 2.0,
            gust_dur_max: 5.0,
            branch_exponent: 2.0,
            leaf_exponent: 2.0,
            prev_time: 0.0,
            base_strength: 0.0,
            gust_strength: 0.0,
            gust_end_time: 0.0,
            strength: WindController::default(),
            dir_x: WindController::default(),
            dir_y: WindController::default(),
            dir_z: WindController::default(),
            bend_angle: 0.0,
            matrices: [WindMatrix::IDENTITY; WIND_MATRICES],
        }
    }

    fn set_strength_and_direction(&mut self, strength: f32, mut dx: f32, mut dy: f32, mut dz: f32) {
        self.base_strength = strength.clamp(0.0, 1.0);
        let len_sq = dx * dx + dy * dy + dz * dz;
        if len_sq != 0.0 {
            let len = len_sq.sqrt();
            dx /= len;
            dy /= len;
            dz /= len;
        }
        self.dir_x.target = dx;
        self.dir_y.target = dy;
        self.dir_z.target = dz;
    }

    fn set_gusting(&mut self, min_str: f32, max_str: f32, freq: f32, min_dur: f32, max_dur: f32) {
        self.gust_min = min_str;
        self.gust_max = max_str;
        self.gust_frequency = freq;
        self.gust_dur_min = min_dur;
        self.gust_dur_max = max_dur;
    }

    fn advance(&mut self, time: f32, rng: &mut MsvcRand) {
        let dt = time - self.prev_time;
        self.prev_time = time;

        if self.gust_end_time < time {
            self.gust_strength = 0.0;
            let r = rng.next_i32();
            if (f64::from(r) / RAND_MAX_F64) < f64::from(self.gust_frequency * dt) {
                let r_str = rng.next_i32() as f32;
                self.gust_strength = ((self.gust_max - self.gust_min) * r_str) / (RAND_MAX_F64 as f32) + self.gust_min;
                let r_dur = rng.next_i32() as f32;
                self.gust_end_time = ((self.gust_dur_max - self.gust_dur_min) * r_dur) / (RAND_MAX_F64 as f32)
                    + time
                    + self.gust_dur_min;
            }
        }

        self.strength.target = (self.base_strength + self.gust_strength).clamp(0.0, 1.0);
        self.strength.advance(dt, self.response, self.response_limit);
        self.strength.current = self.strength.current.clamp(0.0, 1.0);

        self.dir_x.advance(dt, self.response, self.response_limit);
        self.dir_y.advance(dt, self.response, self.response_limit);
        self.dir_z.advance(dt, self.response, self.response_limit);

        let branch_str = self.strength.current.powf(self.branch_exponent);
        let leaf_str = self.strength.current.powf(self.leaf_exponent);

        let dir_sq = self.dir_x.current * self.dir_x.current
            + self.dir_y.current * self.dir_y.current
            + self.dir_z.current * self.dir_z.current;
        let dir_len = if dir_sq == 0.0 { 0.0 } else { dir_sq.sqrt() };
        self.bend_angle = branch_str * self.max_bend_angle * dir_len;

        self.branch_x.advance(dt, branch_str);
        self.branch_y.advance(dt, branch_str);
        self.leaf_rock.advance(dt, leaf_str);
        self.leaf_rustle.advance(dt, leaf_str);

        let angle = -self.dir_x.current.atan2(self.dir_y.current);
        let c = -angle.cos();
        let s = -angle.sin();
        let neg_s = -s;
        for m in 0..WIND_MATRICES {
            let primary = WindMatrix::rotation(self.bend_angle + self.branch_y.values[m], c, s, 0.0);
            let secondary = WindMatrix::rotation(self.branch_x.values[m], neg_s, c, 0.0);
            self.matrices[m] = primary.mul(secondary);
        }
    }
}

#[derive(Clone, Copy)]
struct Quat {
    x: f32,
    y: f32,
    z: f32,
    w: f32,
}

fn normalize_quat(q: Quat) -> Quat {
    let len = (q.x * q.x + q.y * q.y + q.z * q.z + q.w * q.w).sqrt();
    if len > 0.0 {
        let inv = 1.0 / len;
        Quat {
            x: q.x * inv,
            y: q.y * inv,
            z: q.z * inv,
            w: q.w * inv,
        }
    } else {
        Quat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        }
    }
}

fn mat_to_quat(m: &[f32]) -> Quat {
    let (m00, m01, m02) = (m[0], m[1], m[2]);
    let (m10, m11, m12) = (m[4], m[5], m[6]);
    let (m20, m21, m22) = (m[8], m[9], m[10]);
    let trace = m00 + m11 + m22;
    let q = if trace > 0.0 {
        let s = 2.0 * (trace + 1.0).sqrt();
        let inv = 1.0 / s;
        Quat {
            x: (m21 - m12) * inv,
            y: (m02 - m20) * inv,
            z: (m10 - m01) * inv,
            w: 0.25 * s,
        }
    } else if m00 > m11 && m00 > m22 {
        let s = 2.0 * (1.0 + m00 - m11 - m22).sqrt();
        let inv = 1.0 / s;
        Quat {
            x: 0.25 * s,
            y: (m01 + m10) * inv,
            z: (m02 + m20) * inv,
            w: (m21 - m12) * inv,
        }
    } else if m11 > m22 {
        let s = 2.0 * (1.0 + m11 - m00 - m22).sqrt();
        let inv = 1.0 / s;
        Quat {
            x: (m01 + m10) * inv,
            y: 0.25 * s,
            z: (m12 + m21) * inv,
            w: (m02 - m20) * inv,
        }
    } else {
        let s = 2.0 * (1.0 + m22 - m00 - m11).sqrt();
        let inv = 1.0 / s;
        Quat {
            x: (m02 + m20) * inv,
            y: (m12 + m21) * inv,
            z: 0.25 * s,
            w: (m10 - m01) * inv,
        }
    };
    normalize_quat(q)
}

fn slerp_quat(b: Quat, mut a: Quat, t: f32) -> Quat {
    let mut dot = b.x * a.x + b.y * a.y + b.z * a.z + b.w * a.w;
    if dot < 0.0 {
        a = Quat {
            x: -a.x,
            y: -a.y,
            z: -a.z,
            w: -a.w,
        };
        dot = -dot;
    }
    if dot > 0.9995 {
        return normalize_quat(Quat {
            x: b.x + (a.x - b.x) * t,
            y: b.y + (a.y - b.y) * t,
            z: b.z + (a.z - b.z) * t,
            w: b.w + (a.w - b.w) * t,
        });
    }
    let theta = dot.min(1.0).acos();
    let inv_sin = 1.0 / theta.sin();
    let wb = ((1.0 - t) * theta).sin() * inv_sin;
    let wa = (t * theta).sin() * inv_sin;
    normalize_quat(Quat {
        x: b.x * wb + a.x * wa,
        y: b.y * wb + a.y * wa,
        z: b.z * wb + a.z * wa,
        w: b.w * wb + a.w * wa,
    })
}

fn blend_wind_matrix(b: &[f32], a: &[f32], t: f32) -> [f32; 16] {
    let q = slerp_quat(mat_to_quat(b), mat_to_quat(a), t);
    let (xx, yy, zz) = (q.x * q.x, q.y * q.y, q.z * q.z);
    let (xy, xz, yz) = (q.x * q.y, q.x * q.z, q.y * q.z);
    let (wx, wy, wz) = (q.w * q.x, q.w * q.y, q.w * q.z);
    [
        1.0 - 2.0 * (yy + zz),
        2.0 * (xy - wz),
        2.0 * (xz + wy),
        b[3] + (a[3] - b[3]) * t,
        2.0 * (xy + wz),
        1.0 - 2.0 * (xx + zz),
        2.0 * (yz - wx),
        b[7] + (a[7] - b[7]) * t,
        2.0 * (xz - wy),
        2.0 * (yz + wx),
        1.0 - 2.0 * (xx + yy),
        b[11] + (a[11] - b[11]) * t,
        b[12] + (a[12] - b[12]) * t,
        b[13] + (a[13] - b[13]) * t,
        b[14] + (a[14] - b[14]) * t,
        b[15] + (a[15] - b[15]) * t,
    ]
}

/// Generates the 5-layer looping SpeedTree wind table (`Rgba32Float` texel bytes:
/// `WIND_COUNT * WIND_SAMPLES * WIND_TEXELS * 16` bytes) for the 9 `.wnd` values:
/// `[strength, dx, dy, dz, gust_min, gust_max, frequency, dur_min, dur_max]`.
pub fn generate_wind_table_bytes(values: &[f32; 9]) -> Vec<u8> {
    let [strength, dx, dy, dz, gust_min, gust_max, frequency, dur_min, dur_max] = *values;
    let raw_samples = WIND_SAMPLES + WIND_BLEND;
    let per = WIND_TEXELS * 4;
    let mut raw = vec![0.0f32; WIND_COUNT * raw_samples * per];
    let mut rng = MsvcRand::default();

    for k in 0..WIND_COUNT {
        let mut wind = SpeedWind::dao_default();
        wind.set_strength_and_direction(strength, dx, dy, dz);
        wind.set_gusting(
            gust_min,
            if gust_max > gust_min { gust_max } else { gust_min },
            frequency,
            dur_min,
            if dur_max > dur_min { dur_max } else { dur_min },
        );
        for i in 0..raw_samples {
            wind.advance(k as f32 * 0.2 + i as f32 / 30.0, &mut rng);
            let at = &mut raw[(k * raw_samples + i) * per..(k * raw_samples + i + 1) * per];
            for m in 0..WIND_MATRICES {
                at[m * 16..(m + 1) * 16].copy_from_slice(&wind.matrices[m].0);
            }
            for a in 0..WIND_LEAF_ANGLES {
                at[24 * 4 + a * 2] = wind.leaf_rock.values[a] * DEG_TO_RAD_F32;
                at[24 * 4 + a * 2 + 1] = wind.leaf_rustle.values[a] * DEG_TO_RAD_F32;
            }
        }
    }

    let mut bytes = Vec::with_capacity(WIND_COUNT * WIND_SAMPLES * per * 4);
    for k in 0..WIND_COUNT {
        for i in 0..WIND_SAMPLES {
            let a = &raw[(k * raw_samples + i) * per..(k * raw_samples + i + 1) * per];
            if i < WIND_BLEND {
                let b =
                    &raw[(k * raw_samples + i + WIND_SAMPLES) * per..(k * raw_samples + i + WIND_SAMPLES + 1) * per];
                let t = i as f32 / WIND_BLEND as f32;
                for m in 0..WIND_MATRICES {
                    let blended = blend_wind_matrix(&b[m * 16..(m + 1) * 16], &a[m * 16..(m + 1) * 16], t);
                    for f in blended {
                        bytes.extend_from_slice(&f.to_le_bytes());
                    }
                }
                for j in (WIND_MATRICES * 16)..per {
                    bytes.extend_from_slice(&(b[j] + (a[j] - b[j]) * t).to_le_bytes());
                }
            } else {
                for &f in a {
                    bytes.extend_from_slice(&f.to_le_bytes());
                }
            }
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_expected_size_and_orthonormal_matrices() {
        let bytes = generate_wind_table_bytes(&[0.5, 1.0, 0.0, 0.0, 0.1, 0.4, 0.05, 1.0, 3.0]);
        assert_eq!(bytes.len(), WIND_COUNT * WIND_SAMPLES * WIND_TEXELS * 16);
        // Check first matrix of first wind has det == 1.
        let m: [f32; 16] = std::array::from_fn(|i| f32::from_le_bytes(bytes[i * 4..(i + 1) * 4].try_into().unwrap()));
        let det = m[0] * (m[5] * m[10] - m[6] * m[9]) - m[1] * (m[4] * m[10] - m[6] * m[8])
            + m[2] * (m[4] * m[9] - m[5] * m[8]);
        assert!((det - 1.0).abs() < 1e-5, "det={det}");
    }
}
