//! The exe's own wind: `GraphicsStructures::CSpeedTreeWind` (a `WindInstance` each), as a pure computation.
//!
//! What was read (GOG exe, 2026-11-05, #382). `ChunkManager::LoadWind` 0x005C8830 (its wind load from 0x005C8880) builds one (`Create` 0x00A57610), loads
//! the area's .wnd into it (`LoadWnd` 0x00A57680) and installs it as the world's wind (`SpeedTreeWorld::SetWind`
//! 0x005329C0): the wind proxies hand it to what samples the world's wind (`ClothWind::SampleWorldWind` 0x005865F0).
//! `Advance` 0x00A57270 steps each instance: `WindInstance::Advance` 0x00A56BC0 with `Smoother::Advance` 0x00A56140,
//! `Oscillation::Fill` 0x00A562B0, `Matrix4x4f::RotateAxis` 0x00A55F40 and `Multiply3x3` 0x00A56050.
//!
//! It is not the trees' wind. The trees' shaders take their matrices and leaf angles from five `CSpeedWind`s of
//! speedtreert.dll (`SpeedTree::UpdateWinds` 0x0052ED90, `GetInstanceWindMatrices` 0x00534E80), loaded from the text
//! `SpeedTreeLibrary::LoadWinds` 0x005369C0 builds. The two share a shape (the same text keys, smoothers and
//! oscillations) but are not the same numbers: the tests hold what the DLL gave at a fixed wind. The matrices settle to
//! the DLL's within a thousandth; the start differs and the leaf angles are of another form (the DLL's are not the
//! exe's `n` phases of one sine). So the trees keep the DLL's winds, baked by tools/spt_bake, and this is the world's
//! wind for the cloth and what else samples it.
//!
//! Angles are degrees through `RotateAxis` and in the leaf arrays; matrices are the exe's 16 floats, row vectors.
//! The instance's phase accumulator (+0x98, [`Wind::get_elapsed_time`], `GetElapsedTime` 0x00A55CE0) and its leaf angle
//! matrices (the `b` flag, [`Wind::get_leaf_angle_matrix`], `GetLeafAngleMatrix` 0x00A563A0) are here too. Both are reached only
//! through the instance's vtable (0x00B593C0 is `CSpeedTreeWind::Advance`, 0x00B593E0 `GetLeafAngleMatrix`): nothing in the exe's
//! own code calls them directly.

/// The area's wind as `LoadWinds` is given it (core's `wind::WindOf`, `dl_wind_read`): strength, direction, the gusts'
/// strengths, the frequency a second, the gusts' durations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AreaWind {
    pub strength: f32,
    pub direction: [f32; 3],
    pub gust_strength: [f32; 2],
    pub gust_frequency: f32,
    pub gust_duration: [f32; 2],
}

impl AreaWind {
    /// From the nine numbers `wind_read` gives: strength, direction, gust min and max, frequency, duration min and max.
    pub fn from_values(v: &[f32; 9]) -> Self {
        Self {
            strength: v[0],
            direction: [v[1], v[2], v[3]],
            gust_strength: [v[4], v[5]],
            gust_frequency: v[6],
            gust_duration: [v[7], v[8]],
        }
    }
}

/// An oscillation's four numbers as the text gives them: (low amplitude, low speed, high amplitude, high speed).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OscillationParameters {
    pub low_amplitude: f32,
    pub low_speed: f32,
    pub high_amplitude: f32,
    pub high_speed: f32,
}

impl OscillationParameters {
    const fn new(la: f32, ls: f32, ha: f32, hs: f32) -> Self {
        Self {
            low_amplitude: la,
            low_speed: ls,
            high_amplitude: ha,
            high_speed: hs,
        }
    }
}

/// What a wind is made of (`LoadWnd` 0x00A57680 reads these from the .wnd; the names are the text's keys).
#[derive(Clone, Debug, PartialEq)]
pub struct WindParameters {
    /// `NumWindMatricesAndLeafAngles`.
    pub matrices: usize,
    pub leaf_angles: usize,
    /// `WindResponseAndLimit`: the smoothers' response and acceleration limit.
    pub response: f32,
    pub limit: f32,
    /// `MaxBendAngle`.
    pub max_bend_angle: f32,
    /// `BranchExponent`, `LeafExponent`: the strength is raised to these.
    pub branch_exponent: f32,
    pub leaf_exponent: f32,
    /// `GustStrengthMinMax`, `GustDurationMinMax`, `GustFrequency`.
    pub gust_strength: [f32; 2],
    pub gust_duration: [f32; 2],
    pub gust_frequency: f32,
    pub branch_x: OscillationParameters,
    pub branch_y: OscillationParameters,
    pub leaf_rocking: OscillationParameters,
    pub leaf_rustling: OscillationParameters,
    /// The strength before gusts (`SetStrengthAndDirection` 0x00A56450), 0 to 1.
    pub strength: f32,
}

impl WindParameters {
    /// The text `LoadWinds` 0x005369C0 builds (6 matrices, 8 leaf angles, response 0.4, limit 0.01, bend 35, exponents
    /// 2, the oscillations of its four lines), with the area's wind as it gives it to the DLL: the strength, and
    /// `SetGusting(min, max(min, max2), frequency, durationMin, max(durationMin, durationMax))`. Each of those two is
    /// the max unless it is below its min (FCOMPP, TEST AH,5 and JP at 0x00536BA8 and 0x00536BC3): equal values and an
    /// unordered pair (a NaN in either) give the max as the area has it.
    pub fn text_defaults(area: &AreaWind) -> Self {
        let [gust_min, gust_max] = area.gust_strength;
        let [duration_min, duration_max] = area.gust_duration;
        let at_least = |min: f32, max: f32| if max < min { min } else { max };
        Self {
            matrices: 6,
            leaf_angles: 8,
            response: 0.4,
            limit: 0.01,
            max_bend_angle: 35.0,
            branch_exponent: 2.0,
            leaf_exponent: 2.0,
            gust_strength: [gust_min, at_least(gust_min, gust_max)],
            gust_duration: [duration_min, at_least(duration_min, duration_max)],
            gust_frequency: area.gust_frequency,
            branch_x: OscillationParameters::new(0.3, 3.0, 6.0, 3.0),
            branch_y: OscillationParameters::new(0.1, 4.0, 8.0, 4.0),
            leaf_rocking: OscillationParameters::new(1.0, 2.0, 2.0, 10.0),
            leaf_rustling: OscillationParameters::new(3.0, 1.0, 2.0, 20.0),
            strength: area.strength.clamp(0.0, 1.0),
        }
    }
}

/// A value that follows its target with a response, its acceleration limited (`Smoother::Advance` 0x00A56140).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Smoother {
    target: f32,
    value: f32,
    /// The last step and the (clamped) interval it took.
    step: f32,
    interval: f32,
}

impl Smoother {
    fn set(&mut self, v: f32) {
        self.target = v;
        self.value = v;
    }

    fn advance(&mut self, dt: f32, response: f32, limit: f32) {
        let a = dt.min(1.0);
        let step = a * response * (self.target - self.value);
        let taken = if limit == 0.0 || step.abs() <= self.step.abs() || a <= 0.0 || self.interval <= 0.0 {
            step
        } else {
            // The acceleration the step asks of the last one, limited.
            let acceleration = (step / a - self.step / self.interval).clamp(-limit, limit);
            acceleration * a + self.step
        };
        if limit != 0.0 {
            self.step = taken;
            self.interval = a;
        }
        self.value += taken;
    }
}

/// A sine oscillation of `n` values, a phase apart by 2 pi / n (`Oscillation::Fill` 0x00A562B0).
#[derive(Clone, Debug, Default)]
struct Oscillation {
    phase: f32,
    values: Vec<f32>,
}

/// The exe's constant 0x00B593A8 (a double, 2 pi cut to a float's bits).
const FULL_TURN: f64 = 6.283_185_005_187_988;

impl Oscillation {
    fn new(n: usize) -> Self {
        Self {
            phase: 0.0,
            values: vec![0.0; n],
        }
    }

    fn fill(&mut self, p: &OscillationParameters, dt: f32, t: f32) {
        let amplitude = (p.high_amplitude - p.low_amplitude) * t + p.low_amplitude;
        let speed = (p.high_speed - p.low_speed) * t + p.low_speed;
        self.phase += speed * dt;
        let n = self.values.len();
        let step = (FULL_TURN / n as f64) as f32;
        for (i, v) in self.values.iter_mut().enumerate() {
            *v = (i as f32 * step + self.phase).sin() * amplitude;
        }
    }
}

/// `Matrix4x4f::RotateAxis` 0x00A55F40: the whole matrix, an angle in degrees about (x, y, z).
fn rotate_axis(degrees: f32, x: f32, y: f32, z: f32) -> [f32; 16] {
    let radians = degrees / 57.29578;
    let (s, c) = radians.sin_cos();
    let t = 1.0 - c;
    [
        x * x * t + c,
        y * x * t + z * s,
        z * x * t - y * s,
        0.0,
        x * y * t - z * s,
        c + y * y * t,
        z * y * t + x * s,
        0.0,
        y * s + z * x * t,
        z * y * t - x * s,
        z * z * t + c,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ]
}

/// `Matrix4x4f::Multiply3x3` 0x00A56050: the left's upper 3x3 times the right's (row vectors), the rest the identity.
fn multiply_3x3(left: &[f32; 16], right: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0; 16];
    out[15] = 1.0;
    for row in 0..3 {
        for col in 0..3 {
            out[row * 4 + col] = (0..3).map(|k| left[row * 4 + k] * right[k * 4 + col]).sum();
        }
    }
    out
}

/// The exe's degrees-to-radians divisor in `Matrix4x4f::RotateX`, `RotateY` and `RotateZ` and in the leaf angles' arctangent
/// (a double at 0x00B363C0: 57.29578 as a float's bits).
const DEGREES_PER_RADIAN: f64 = 57.295_780_181_884_77;
/// `s_phaseRate`, the float at 0x00C1CDEC: the rate the phase accumulator runs at (`WindInstance::Advance`, 0x00A57127).
const PHASE_RATE: f32 = 40.0;
/// The float at 0x00B38438, the third diagonal element of a leaf angle matrix before its rotations (`Advance`, 0x00A57091).
const LEAF_MATRIX_SCALE: f32 = 1.1;

/// `Matrix4x4f::RotateZ` 0x00A56A60: the matrix turned about Z by `degrees`, the 3x3 product of the rotation
/// `[[c, s, 0], [-s, c, 0], [0, 0, 1]]` with the matrix (`Multiply3x3` 0x00A56050 at 0x00A56AE7).
fn rotate_z(m: &[f32; 16], degrees: f32) -> [f32; 16] {
    let (s, c) = ((f64::from(degrees) / DEGREES_PER_RADIAN) as f32).sin_cos();
    #[rustfmt::skip]
    let r = [
        c, s, 0.0, 0.0,
        -s, c, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    multiply_3x3(&r, m)
}

/// `Matrix4x4f::RotateY` 0x00A569B0: as [`rotate_z`] with the rotation `[[c, 0, -s], [0, 1, 0], [s, 0, c]]`
/// (`Multiply3x3` at 0x00A56A37).
fn rotate_y(m: &[f32; 16], degrees: f32) -> [f32; 16] {
    let (s, c) = ((f64::from(degrees) / DEGREES_PER_RADIAN) as f32).sin_cos();
    #[rustfmt::skip]
    let r = [
        c, 0.0, -s, 0.0,
        0.0, 1.0, 0.0, 0.0,
        s, 0.0, c, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    multiply_3x3(&r, m)
}

/// `Matrix4x4f::RotateX` 0x00A56900: as [`rotate_z`] with the rotation `[[1, 0, 0], [0, c, s], [0, -s, c]]`
/// (`Multiply3x3` at 0x00A56987).
fn rotate_x(m: &[f32; 16], degrees: f32) -> [f32; 16] {
    let (s, c) = ((f64::from(degrees) / DEGREES_PER_RADIAN) as f32).sin_cos();
    #[rustfmt::skip]
    let r = [
        1.0, 0.0, 0.0, 0.0,
        0.0, c, s, 0.0,
        0.0, -s, c, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    multiply_3x3(&r, m)
}

const IDENTITY: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// One wind, advanced in time (`CSpeedTreeWind::WindInstance`, constructed at 0x00A572E0).
#[derive(Clone, Debug)]
pub struct Wind {
    parameters: WindParameters,
    /// The time of the last advance, the gust in progress (its strength, its end).
    time: f32,
    gust: f32,
    gust_end: f32,
    strength: Smoother,
    direction: [Smoother; 3],
    branch_x: Oscillation,
    branch_y: Oscillation,
    rocking: Oscillation,
    rustling: Oscillation,
    /// The matrix angle's base: strength^exponent * max bend * the direction's length.
    bend: f32,
    matrices: Vec<[f32; 16]>,
    /// +0x98: the phase accumulator (`Advance`, 0x00A57132 to 0x00A57138).
    phase: f32,
    /// The leaf angle matrices (+0x90), one for each leaf angle, made by an advance with the `b` flag.
    leaf_matrices: Vec<[f32; 16]>,
}

impl Wind {
    /// A wind at rest, its strength and direction set (`SetStrengthAndDirection` 0x00A56450 with `all`: the smoothers'
    /// targets and values together; the direction is normalised, and the strength clamped to 0 to 1).
    pub fn new(parameters: WindParameters, direction: [f32; 3]) -> Self {
        let length = direction.iter().map(|d| d * d).sum::<f32>().sqrt();
        let unit = if length == 0.0 {
            [0.0; 3]
        } else {
            direction.map(|d| d / length)
        };
        let mut strength = Smoother::default();
        strength.set(parameters.strength.clamp(0.0, 1.0));
        let mut smoothers = [Smoother::default(); 3];
        for (s, d) in smoothers.iter_mut().zip(unit) {
            s.set(d);
        }
        // `SetMatrixAndLeafAngleCounts` 0x00A56B10 and `SetNumWindMatricesAndLeafAngles` 0x00A571F0: 1 to 7 matrices, at least one leaf angle.
        let n = parameters.matrices.clamp(1, 7);
        let leaves = parameters.leaf_angles.max(1);
        Self {
            time: 0.0,
            gust: 0.0,
            gust_end: 0.0,
            strength,
            direction: smoothers,
            branch_x: Oscillation::new(n),
            branch_y: Oscillation::new(n),
            rocking: Oscillation::new(leaves),
            rustling: Oscillation::new(leaves),
            bend: 0.0,
            matrices: vec![IDENTITY; n],
            phase: 0.0,
            leaf_matrices: vec![IDENTITY; leaves],
            parameters,
        }
    }

    /// `WindInstance::Advance` 0x00A56BC0 to `time` (seconds). `rand` is the C runtime's `rand()`, 0 to 32767, drawn for the
    /// gusts: none while the frequency is 0. Given the camera's direction (the `b` flag, 0x00A56FF1) the leaf angle matrices are
    /// made as well, turned toward it; without it only the wind matrices are.
    pub fn advance(&mut self, time: f32, rand: &mut dyn FnMut() -> u32, camera_direction: Option<[f32; 3]>) {
        let p = &self.parameters;
        let dt = time - self.time;
        self.time = time;
        if self.gust_end < time {
            self.gust = 0.0;
            if f64::from(rand()) / 32767.0 < f64::from(p.gust_frequency * dt) {
                let r = (f64::from(rand()) / 32767.0) as f32;
                self.gust = ((p.gust_strength[1] - p.gust_strength[0]) * r + p.gust_strength[0]) * p.strength;
                let r = (f64::from(rand()) / 32767.0) as f32;
                self.gust_end = (p.gust_duration[1] - p.gust_duration[0]) * r + p.gust_duration[0] + time;
            }
        }
        self.strength.target = (p.strength + self.gust).clamp(0.0, 1.0);
        self.strength.advance(dt, p.response, p.limit);
        self.strength.value = self.strength.value.clamp(0.0, 1.0);
        for d in &mut self.direction {
            d.advance(dt, p.response, p.limit);
        }
        let strength = self.strength.value;
        let branch = strength.powf(p.branch_exponent);
        let leaf = strength.powf(p.leaf_exponent);
        let [dx, dy, dz] = self.direction.each_ref().map(|d| d.value);
        let length = (dx * dx + dy * dy + dz * dz).sqrt();
        self.bend = branch * p.max_bend_angle * length;
        self.branch_x.fill(&p.branch_x, dt, branch);
        self.branch_y.fill(&p.branch_y, dt, branch);
        self.rocking.fill(&p.leaf_rocking, dt, leaf);
        self.rustling.fill(&p.leaf_rustling, dt, leaf);
        let (sa, ca) = dx.atan2(dy).sin_cos();
        for (m, matrix) in self.matrices.iter_mut().enumerate() {
            let first = rotate_axis(self.branch_y.values[m] + self.bend, -ca, sa, 0.0);
            let second = rotate_axis(self.branch_x.values[m], -sa, -ca, 0.0);
            *matrix = multiply_3x3(&first, &second);
        }
        if let Some(direction) = camera_direction {
            // 0x00A57006 to 0x00A5702A: the azimuth `atan2(y, x)` and the elevation `-asin(z)`, in degrees.
            let [x, y, z] = direction;
            let azimuth = (f64::from(y.atan2(x)) * DEGREES_PER_RADIAN) as f32;
            let elevation = -((f64::from(z.asin()) * DEGREES_PER_RADIAN) as f32);
            for (i, matrix) in self.leaf_matrices.iter_mut().enumerate() {
                #[rustfmt::skip]
                let mut m = [
                    1.0, 0.0, 0.0, 0.0,
                    0.0, 1.0, 0.0, 0.0,
                    0.0, 0.0, LEAF_MATRIX_SCALE, 0.0,
                    0.0, 0.0, 0.0, 1.0,
                ];
                m = rotate_z(&m, azimuth); // CALL 0x00A56A60 at 0x00A570B2
                m = rotate_y(&m, elevation); // CALL 0x00A569B0 at 0x00A570C1
                m = rotate_z(&m, self.rustling.values.get(i).copied().unwrap_or(0.0)); // CALL 0x00A56A60 at 0x00A570E0
                m = rotate_x(&m, self.rocking.values.get(i).copied().unwrap_or(0.0)); // CALL 0x00A56900 at 0x00A570FF
                *matrix = m;
            }
        }
        // 0x00A57114 to 0x00A57138: the accumulator takes `pow(step, 1) * s_phaseRate * dt`, `step` the strength smoother's
        // last step (+0x48).
        self.phase += self.strength.step * PHASE_RATE * dt;
    }

    /// `GetElapsedTime` 0x00A55CE0: the phase accumulator.
    pub fn get_elapsed_time(&self) -> f32 {
        self.phase
    }

    /// `GetLeafAngleMatrix` 0x00A563A0: the leaf angle matrix `index`; the exe answers none for an index past the wind
    /// matrices' count and a default (identity) one past the leaf angle matrices'.
    pub fn get_leaf_angle_matrix(&self, index: usize) -> Option<&[f32; 16]> {
        if index >= self.matrices.len() {
            return None;
        }
        Some(self.leaf_matrices.get(index).unwrap_or(&IDENTITY))
    }

    /// `GetWindMatrix` 0x00A56380: the matrix `index`, 16 floats (four rows of four), none past the count.
    pub fn get_wind_matrix(&self, index: usize) -> Option<&[f32; 16]> {
        self.matrices.get(index)
    }

    /// `GetRockAngles` 0x00A56410, in degrees.
    pub fn rock_angles(&self) -> &[f32] {
        &self.rocking.values
    }

    /// `GetRustleAngles` 0x00A563D0, in degrees.
    pub fn rustle_angles(&self) -> &[f32] {
        &self.rustling.values
    }

    /// The smoothed strength (0 to 1) and direction (`GetSmoothedOscillationValues` 0x00A55CC0 gives the direction's three,
    /// the smoother's value at +0x54, +0x64 and +0x74), as the cloth's `SampleWorldWind` reads them.
    pub fn strength_and_direction(&self) -> (f32, [f32; 3]) {
        (self.strength.value, self.direction.each_ref().map(|d| d.value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_rand() -> u32 {
        32767
    }

    /// `LoadWinds` 0x005369C0's text: 6 matrices and 8 leaf angles, response 0.4 and limit 0.01, bend 35, exponents 2,
    /// and the four oscillations as (low amplitude, low speed, high amplitude, high speed).
    #[test]
    fn load_winds_loads_the_exes_text() {
        let area = AreaWind::from_values(&[0.5, 1.0, 0.0, 0.0, 0.25, 1.0, 0.0, 2.0, 5.0]);
        let p = WindParameters::text_defaults(&area);
        assert_eq!((p.matrices, p.leaf_angles), (6, 8));
        assert_eq!((p.response, p.limit), (0.4, 0.01));
        assert_eq!(p.max_bend_angle, 35.0);
        assert_eq!((p.branch_exponent, p.leaf_exponent), (2.0, 2.0));
        let four = |o: OscillationParameters| [o.low_amplitude, o.low_speed, o.high_amplitude, o.high_speed];
        assert_eq!(four(p.branch_x), [0.3, 3.0, 6.0, 3.0]);
        assert_eq!(four(p.branch_y), [0.1, 4.0, 8.0, 4.0]);
        assert_eq!(four(p.leaf_rocking), [1.0, 2.0, 2.0, 10.0]);
        assert_eq!(four(p.leaf_rustling), [3.0, 1.0, 2.0, 20.0]);
    }

    /// `SetWindStrengthAndDirection(+0x10, +0x0, +0x4, +0x8)` (0x00536B9D): the area's strength and direction, in the
    /// order `wind_read` gives them (strength first, then x, y, z).
    #[test]
    fn load_winds_gives_the_areas_strength_and_direction() {
        let area = AreaWind::from_values(&[0.6, 0.0, 2.0, 0.0, 0.25, 1.0, 0.0, 2.0, 5.0]);
        assert_eq!(area.strength, 0.6);
        assert_eq!(area.direction, [0.0, 2.0, 0.0]);
        let p = WindParameters::text_defaults(&area);
        assert_eq!(p.strength, 0.6);
        let (strength, direction) = Wind::new(p, area.direction).strength_and_direction();
        assert_eq!(strength, 0.6);
        assert_eq!(direction, [0.0, 1.0, 0.0]);
    }

    /// `SetGusting`'s first two (0x00536BBD to 0x00536BD4): the area's minimum, and its maximum unless that is below
    /// the minimum, when the minimum stands for it.
    #[test]
    fn load_winds_raises_a_gust_strength_maximum_to_its_minimum() {
        let below = AreaWind::from_values(&[0.5, 1.0, 0.0, 0.0, 0.7, 0.3, 0.0, 2.0, 5.0]);
        assert_eq!(WindParameters::text_defaults(&below).gust_strength, [0.7, 0.7]);
        let above = AreaWind::from_values(&[0.5, 1.0, 0.0, 0.0, 0.3, 0.7, 0.0, 2.0, 5.0]);
        assert_eq!(WindParameters::text_defaults(&above).gust_strength, [0.3, 0.7]);
        let equal = AreaWind::from_values(&[0.5, 1.0, 0.0, 0.0, 0.4, 0.4, 0.0, 2.0, 5.0]);
        assert_eq!(WindParameters::text_defaults(&equal).gust_strength, [0.4, 0.4]);
        // Unordered (FCOMPP sets C0 and C2, so JP at 0x00536BCA takes the maximum): the maximum as the area has it.
        let nan_max = AreaWind::from_values(&[0.5, 1.0, 0.0, 0.0, 0.4, f32::NAN, 0.0, 2.0, 5.0]);
        let p = WindParameters::text_defaults(&nan_max);
        assert_eq!(p.gust_strength[0], 0.4);
        assert!(p.gust_strength[1].is_nan());
        let nan_min = AreaWind::from_values(&[0.5, 1.0, 0.0, 0.0, f32::NAN, 0.9, 0.0, 2.0, 5.0]);
        let p = WindParameters::text_defaults(&nan_min);
        assert!(p.gust_strength[0].is_nan());
        assert_eq!(p.gust_strength[1], 0.9);
    }

    /// `SetGusting`'s last two (0x00536BA2 to 0x00536BB9): the area's minimum duration, and its maximum unless that is
    /// below the minimum, when the minimum stands for it.
    #[test]
    fn load_winds_raises_a_gust_duration_maximum_to_its_minimum() {
        let below = AreaWind::from_values(&[0.5, 1.0, 0.0, 0.0, 0.25, 1.0, 0.0, 4.0, 1.0]);
        assert_eq!(WindParameters::text_defaults(&below).gust_duration, [4.0, 4.0]);
        let above = AreaWind::from_values(&[0.5, 1.0, 0.0, 0.0, 0.25, 1.0, 0.0, 1.0, 4.0]);
        assert_eq!(WindParameters::text_defaults(&above).gust_duration, [1.0, 4.0]);
        let equal = AreaWind::from_values(&[0.5, 1.0, 0.0, 0.0, 0.25, 1.0, 0.0, 3.0, 3.0]);
        assert_eq!(WindParameters::text_defaults(&equal).gust_duration, [3.0, 3.0]);
        // Unordered (FCOMPP sets C0 and C2, so JP at 0x00536BAF takes the maximum): the maximum as the area has it.
        let nan_max = AreaWind::from_values(&[0.5, 1.0, 0.0, 0.0, 0.25, 1.0, 0.0, 3.0, f32::NAN]);
        let p = WindParameters::text_defaults(&nan_max);
        assert_eq!(p.gust_duration[0], 3.0);
        assert!(p.gust_duration[1].is_nan());
        let nan_min = AreaWind::from_values(&[0.5, 1.0, 0.0, 0.0, 0.25, 1.0, 0.0, f32::NAN, 4.0]);
        let p = WindParameters::text_defaults(&nan_min);
        assert!(p.gust_duration[0].is_nan());
        assert_eq!(p.gust_duration[1], 4.0);
    }

    /// `SetGusting`'s frequency is the area's (+0x24), and the text's own gust lines (0.25 to 1, 2 to 5 s, 0.00166667)
    /// are replaced: none of them survives.
    #[test]
    fn load_winds_replaces_the_texts_gusts_with_the_areas() {
        let area = AreaWind::from_values(&[0.5, 1.0, 0.0, 0.0, 0.5, 0.8, 0.1, 1.0, 3.0]);
        let p = WindParameters::text_defaults(&area);
        assert_eq!(p.gust_frequency, 0.1);
        assert_eq!(p.gust_strength, [0.5, 0.8]);
        assert_eq!(p.gust_duration, [1.0, 3.0]);
    }

    /// The loop of five (0x00536B0F to 0x00536C0F) gives every tree wind the same text and the same area settings: one
    /// area makes one set of parameters, whichever wind it is for.
    #[test]
    fn load_winds_gives_every_tree_wind_the_same_settings() {
        let area = AreaWind::from_values(&[0.3, 0.0, 0.0, 1.0, 0.2, 0.9, 0.05, 1.5, 2.5]);
        let first = WindParameters::text_defaults(&area);
        for _ in 1..5 {
            assert_eq!(WindParameters::text_defaults(&area), first);
        }
    }

    /// `GetSmoothedOscillationValues` 0x00A55CC0: out3 is +0x58, +0x68, +0x78, the x, y and z smoothers' values, in
    /// that order.
    #[test]
    fn get_smoothed_oscillation_values_gives_x_y_z_in_order() {
        let area = AreaWind::from_values(&[0.5, 2.0, 3.0, 6.0, 0.25, 1.0, 0.0, 2.0, 5.0]);
        let wind = Wind::new(WindParameters::text_defaults(&area), area.direction);
        let (_, [x, y, z]) = wind.strength_and_direction();
        assert!((x - 2.0 / 7.0).abs() < 1e-6, "{x}");
        assert!((y - 3.0 / 7.0).abs() < 1e-6, "{y}");
        assert!((z - 6.0 / 7.0).abs() < 1e-6, "{z}");
    }

    /// The values are the smoothers' (+0x58, not the target's +0x54): `SetStrengthAndDirection` 0x00A56450 with `all`
    /// writes the normalised direction to both, so a wind set so gives back its unit direction, not the raw one, and
    /// still does after an advance toward the same target.
    #[test]
    fn get_smoothed_oscillation_values_gives_the_normalised_smoothed_direction() {
        let area = AreaWind::from_values(&[0.5, 0.0, 0.0, 4.0, 0.25, 1.0, 0.0, 2.0, 5.0]);
        let mut wind = Wind::new(WindParameters::text_defaults(&area), area.direction);
        assert_eq!(wind.strength_and_direction().1, [0.0, 0.0, 1.0]);
        wind.advance(1.0, &mut no_rand, None);
        assert_eq!(wind.strength_and_direction().1, [0.0, 0.0, 1.0]);
    }

    #[test]
    fn matrices_are_counted_as_the_exe_counts_them() {
        let area = AreaWind::from_values(&[0.0, 0.0, 1.0, 0.0, 0.25, 1.0, 0.0, 2.0, 5.0]);
        let mut wind = Wind::new(WindParameters::text_defaults(&area), area.direction);
        wind.advance(1.0, &mut no_rand, None);
        assert_eq!(wind.get_wind_matrix(5).map(|m| m[15]), Some(1.0));
        assert!(wind.get_wind_matrix(6).is_none());
        let many = WindParameters {
            matrices: 40,
            ..WindParameters::text_defaults(&area)
        };
        assert!(Wind::new(many, [0.0, 1.0, 0.0]).get_wind_matrix(6).is_some());
        assert!(
            Wind::new(WindParameters::text_defaults(&area), [0.0; 3])
                .get_wind_matrix(0)
                .is_some()
        );
    }

    /// `Advance`'s phase accumulator (0x00A57132): the strength smoother's last step (+0x48) times the rate 40 times the
    /// interval, added each advance.
    #[test]
    fn the_phase_accumulates_the_strength_step() {
        // A gust (frequency 1000 a second) lifts the strength's target at the second advance, so the smoother steps.
        let area = AreaWind::from_values(&[0.2, 0.0, 1.0, 0.0, 1.0, 1.0, 1000.0, 2.0, 2.0]);
        let mut wind = Wind::new(WindParameters::text_defaults(&area), area.direction);
        wind.advance(0.0, &mut no_rand, None);
        assert_eq!(wind.get_elapsed_time(), 0.0, "no interval, no phase");
        wind.advance(1.0, &mut no_rand, None);
        let step = wind.strength.step;
        assert!(step > 0.0);
        assert!((wind.get_elapsed_time() - step * PHASE_RATE).abs() < 1e-5);
    }

    /// `Advance` with `b` (0x00A56FF1): a leaf angle matrix is the 1.1-scaled diagonal turned by the camera's azimuth and
    /// elevation, then the leaf's rustle and rock; without `b` none is made, and `GetLeafAngleMatrix` answers by the wind
    /// matrices' count (0x00A563A0).
    #[test]
    fn the_leaf_angle_matrices_follow_the_camera_when_asked() {
        let area = AreaWind::from_values(&[0.0, 0.0, 1.0, 0.0, 0.25, 1.0, 0.0, 2.0, 5.0]);
        let still = OscillationParameters::new(0.0, 0.0, 0.0, 0.0);
        let parameters = WindParameters {
            leaf_rocking: still,
            leaf_rustling: still,
            ..WindParameters::text_defaults(&area)
        };
        let mut wind = Wind::new(parameters, area.direction);
        wind.advance(1.0, &mut no_rand, None);
        assert_eq!(wind.get_leaf_angle_matrix(0), Some(&IDENTITY));
        // The camera looking along +x: azimuth 0, elevation 0; the leaves here do not rustle or rock.
        wind.advance(2.0, &mut no_rand, Some([1.0, 0.0, 0.0]));
        let m = wind.get_leaf_angle_matrix(0).unwrap();
        assert!((m[0] - 1.0).abs() < 1e-6 && (m[5] - 1.0).abs() < 1e-6 && (m[10] - LEAF_MATRIX_SCALE).abs() < 1e-6);
        // Looking along +y: the azimuth is 90 degrees, a turn of the first two axes by `rotate_z`.
        wind.advance(3.0, &mut no_rand, Some([0.0, 1.0, 0.0]));
        let m = wind.get_leaf_angle_matrix(0).unwrap();
        assert!(m[0].abs() < 1e-6 && (m[1] - 1.0).abs() < 1e-6 && (m[4] + 1.0).abs() < 1e-6);
        assert!(wind.get_leaf_angle_matrix(7).is_none());
    }

    #[test]
    fn rotate_axis_turns_a_quarter_about_z() {
        let m = rotate_axis(90.0, 0.0, 0.0, 1.0);
        assert!((m[1] - 1.0).abs() < 1e-6 && (m[4] + 1.0).abs() < 1e-6 && m[0].abs() < 1e-6);
    }

    #[test]
    fn the_smoother_follows_its_target_and_clamps_its_interval() {
        let mut s = Smoother {
            target: 1.0,
            ..Smoother::default()
        };
        s.advance(5.0, 0.4, 0.0);
        assert!(
            (s.value - 0.4).abs() < 1e-6,
            "the interval is clamped to 1: {}",
            s.value
        );
        // With a limit, the first step (no last one to accelerate from) is taken as it is.
        let mut s = Smoother {
            target: 1.0,
            ..Smoother::default()
        };
        s.advance(0.1, 0.4, 0.01);
        assert!((s.value - 0.04).abs() < 1e-6);
    }

    #[test]
    fn an_oscillation_is_n_phases_of_a_sine() {
        let mut o = Oscillation::new(4);
        o.fill(&OscillationParameters::new(1.0, 1.0, 3.0, 1.0), 0.0, 0.5);
        // Amplitude 2 at t = 0.5, phase 0: sin(0), sin(pi/2), sin(pi), sin(3 pi / 2).
        let want = [0.0, 2.0, 0.0, -2.0];
        for (v, w) in o.values.iter().zip(want) {
            assert!((v - w).abs() < 1e-4, "{v} {w}");
        }
    }

    #[test]
    fn a_gust_raises_the_strength_for_its_duration() {
        let area = AreaWind::from_values(&[0.2, 0.0, 1.0, 0.0, 1.0, 1.0, 1000.0, 2.0, 2.0]);
        let mut wind = Wind::new(WindParameters::text_defaults(&area), area.direction);
        wind.advance(0.0, &mut no_rand, None);
        wind.advance(1.0, &mut no_rand, None);
        // Frequency 1000 a second: the gust (strength 1 * 0.2 on top of 0.2) starts at once and lasts until t = 3.
        assert!(wind.gust > 0.0 && (wind.gust_end - 3.0).abs() < 1e-5);
        assert!(wind.strength_and_direction().0 > 0.2);
    }

    /// What the DLL's own `CSpeedWind` gave through tools/spt_bake (--wind 0.6 0.8 0.5 0.1 0.25 1 0 2 5, wind 0, no
    /// gusts) at 16.7 s, sample 500 of the 30 Hz table, matrix 0 (first three rows). The matrices agree with this port
    /// to a thousandth once the smoothers have settled; the transient differs and the leaf angles do not (the DLL's
    /// are not the exe's n phases of a sine), so the DLL's winds stay baked for the trees (#382).
    #[test]
    fn the_matrices_settle_where_the_dlls_do() {
        let area = AreaWind::from_values(&[0.6, 0.8, 0.5, 0.1, 0.25, 1.0, 0.0, 2.0, 5.0]);
        let mut wind = Wind::new(WindParameters::text_defaults(&area), area.direction);
        for i in 0..=500 {
            wind.advance(i as f32 / 30.0, &mut no_rand, None);
        }
        let dll = [
            0.9867, -0.0063, -0.1622, -0.0083, 0.996, -0.0887, 0.1621, 0.0889, 0.9828,
        ];
        let mine = wind.get_wind_matrix(0).unwrap();
        for (n, want) in dll.iter().enumerate() {
            let got = mine[n / 3 * 4 + n % 3];
            assert!(
                (got - want).abs() < 0.005,
                "element {n}: {got} against the DLL's {want}"
            );
        }
    }
}
