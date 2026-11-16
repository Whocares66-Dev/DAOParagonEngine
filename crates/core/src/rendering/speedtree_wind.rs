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

use crate::math::Vec3;

/// The area's wind as `LoadWinds` is given it (core's `wind::WindOf`, `dl_wind_read`): strength, direction, the gusts'
/// strengths, the frequency a second, the gusts' durations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AreaWind {
    pub strength: f32,
    pub direction: Vec3,
    pub gust_strength: [f32; 2],
    pub gust_frequency: f32,
    pub gust_duration: [f32; 2],
}

impl AreaWind {
    /// From the nine numbers `wind_read` gives: strength, direction, gust min and max, frequency, duration min and max.
    pub fn from_values(v: &[f32; 9]) -> Self {
        let [
            strength,
            direction_x,
            direction_y,
            direction_z,
            gust_low,
            gust_high,
            gust_frequency,
            duration_low,
            duration_high,
        ] = *v;
        Self {
            strength,
            direction: Vec3::new(direction_x, direction_y, direction_z),
            gust_strength: [gust_low, gust_high],
            gust_frequency,
            gust_duration: [duration_low, duration_high],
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

/// The most wind matrices a wind has (`SetNumWindMatricesAndLeafAngles` 0x00A571F0: CMP EAX, 0x7 at 0x00A57205,
/// MOV EAX, 0x7 at 0x00A5720A).
const MAX_WIND_MATRICES: usize = 7;

/// The double at 0x00AF6EC8: what `GetWindByFraction` 0x0052D060 takes from the fraction before it scales it by the
/// count (FSUB at 0x0052D081), so a fraction of exactly 1 picks the last instance.
const FRACTION_BIAS: f64 = 1e-5;

/// The instances of the area's world wind: `ChunkManager::LoadWind` 0x005C8830 asks `CSpeedTreeWind::Create`
/// 0x00A57610 for 5 (PUSH 0x5 at 0x005C887E).
pub const LOAD_WIND_INSTANCES: usize = 5;

/// The double at 0x00AF7078: what `WindProxy::WindProxy` 0x0052E630 divides its `rand()` by (FDIV at 0x0052E66B), the
/// C runtime's largest draw, so the fraction runs 0 to 1.
const WIND_PROXY_RAND_SCALE: f64 = 32767.0;

/// A sampler of the world's wind (`GraphicsStructures::SpeedTreeWorld::WindProxy`, 0x30 bytes, made by
/// `SpeedTreeWorld::CreateWindProxy` 0x00536570): where it samples, the fraction that picks its instance of the world's
/// wind ([`Wind::get_wind_by_fraction`]), and the instance picked. The world it was made for (+0x4) is whoever holds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindProxy {
    /// The instance of the world's wind picked (+0x8), an index into its instances: none until a pick.
    pub wind: Option<usize>,
    /// The position it was made at (+0x10, +0x14, +0x18).
    pub position: Vec3,
    /// The fraction it picks by (+0x20), 0 to 1.
    pub fraction: f32,
}

impl WindProxy {
    /// `SpeedTreeWorld::WindProxy::WindProxy` 0x0052E630: a proxy at `position` with no instance picked (0 at +0x8,
    /// 0x0052E644) and the fraction one draw of the C runtime's `rand()` (0x008E6A8E, `rand`: the shared stream,
    /// [`crate::random::Randoms::crt_rand`]) over [`WIND_PROXY_RAND_SCALE`] (FILD, FDIV, FSTP at 0x0052E665 to
    /// 0x0052E671).
    pub fn new(position: Vec3, rand: &mut dyn FnMut() -> u32) -> Self {
        let draw = rand() as i32;
        Self {
            wind: None,
            position,
            fraction: (f64::from(draw) / WIND_PROXY_RAND_SCALE) as f32,
        }
    }

    /// `SpeedTreeWorld::WindProxy::UpdateWind` 0x0052D0E0: the proxy re-picks its instance of the world's wind
    /// (`winds`, the instances of its world's +0x4, none when `SetWind` 0x005329C0 stored none) by its fraction
    /// ([`Wind::get_wind_by_fraction`] at 0x0052D0F1, the fraction at +0x20 and the position at +0x10 passed), and keeps
    /// the pick at +0x8 (0x0052D0F6): none when it picks none.
    pub fn update_wind(&mut self, winds: Option<&[Wind]>) {
        self.wind = winds.and_then(|all| {
            let picked = Wind::get_wind_by_fraction(Some(all), self.fraction)?;
            all.iter().position(|wind| std::ptr::eq(wind, picked))
        });
    }
}

/// The float at 0x00AE7110: how far the world's time must be past the last advance's before `SpeedTreeWorld::Update`
/// 0x0052E5A0 advances the wind again (FCOMP at 0x0052E5C5).
const WORLD_UPDATE_STEP: f32 = 0.001;

/// The float at 0x00AE7530: the max bend angle `CSpeedTreeWind::CSpeedTreeWind` stores (+0x4, 0x00A574BB).
const CONSTRUCTED_MAX_BEND_ANGLE: f32 = 35.0;
/// The float at 0x00B169EC: the response the constructor stores (+0x8, 0x00A574CA).
const CONSTRUCTED_RESPONSE: f32 = 0.4;
/// The float at 0x00AF7498: the acceleration limit the constructor stores (+0xC, 0x00A574D8), and an oscillation's
/// low speed (`OscillationParameters::OscillationParameters`, 0x00A55C93).
const CONSTRUCTED_LIMIT: f32 = 0.01;
/// The float at 0x00AE72F8: the gust frequency the constructor stores (+0x20, 0x00A574F7), and an oscillation's low
/// amplitude (0x00A55C80).
const CONSTRUCTED_TEN: f32 = 10.0;
/// The float at 0x00ADEF1C: an oscillation's high amplitude (0x00A55C8A).
const CONSTRUCTED_HIGH_AMPLITUDE: f32 = 4.0;
/// The float at 0x00AF7614: an oscillation's high speed (0x00A55C9C).
const CONSTRUCTED_HIGH_SPEED: f32 = 0.3;

impl WindParameters {
    /// What `CSpeedTreeWind::CSpeedTreeWind` 0x00A57490 gives a wind before a .wnd is loaded: one matrix and one leaf
    /// angle (`SetNumWindMatricesAndLeafAngles(1, 1)` at 0x00A57558), bend 35 (+0x4), response 0.4 (+0x8), limit 0.01
    /// (+0xC), gusts of strength 0 to 1 (+0x10, +0x14) lasting 0 to 1 seconds (+0x18, +0x1C) at 10 a second (+0x20),
    /// exponents 1 (+0x24, +0x28), strength 1 (+0x34), and each of the four oscillations
    /// `OscillationParameters::OscillationParameters` 0x00A55C80's: amplitude 10 to 4 (+0x0, +0x4), speed 0.01 to 0.3
    /// (+0x8, +0xC).
    fn constructed() -> Self {
        let oscillation = OscillationParameters::new(
            CONSTRUCTED_TEN,
            CONSTRUCTED_LIMIT,
            CONSTRUCTED_HIGH_AMPLITUDE,
            CONSTRUCTED_HIGH_SPEED,
        );
        Self {
            matrices: 1,
            leaf_angles: 1,
            response: CONSTRUCTED_RESPONSE,
            limit: CONSTRUCTED_LIMIT,
            max_bend_angle: CONSTRUCTED_MAX_BEND_ANGLE,
            branch_exponent: 1.0,
            leaf_exponent: 1.0,
            gust_strength: [0.0, 1.0],
            gust_duration: [0.0, 1.0],
            gust_frequency: CONSTRUCTED_TEN,
            branch_x: oscillation,
            branch_y: oscillation,
            leaf_rocking: oscillation,
            leaf_rustling: oscillation,
            strength: 1.0,
        }
    }
}

/// The root struct of a .wnd as `LoadWnd` 0x00A57680 reads it: each field looked up by its id
/// (`TemplateView::FindFieldById` 0x004D5230 on the root struct's template, `ImageView::GetRootStructReader`
/// 0x004D5360) and read at its offset whatever its type. Each answers none when the struct has no field of that id,
/// and `LoadWnd` then takes the default it passes.
pub trait WndFields {
    /// `StructReader::ReadFloat` 0x004EBF70.
    fn float(&self, id: u32) -> Option<f32>;
    /// `StructReader::ReadByte` 0x004EBFC0.
    fn byte(&self, id: u32) -> Option<u8>;
    /// `StructReader::ReadFloatVector3` 0x00587F20.
    fn vector3(&self, id: u32) -> Option<Vec3>;
    /// `StructReader::ReadFloatVector4` 0x0057E6E0.
    fn vector4(&self, id: u32) -> Option<[f32; 4]>;
}

/// A .wnd's first dword, `GFF ` (compared at 0x00A57723).
const WND_MAGIC: u32 = 0x2046_4647;
/// A .wnd's second dword, `V4.0` (compared at 0x00A5772B).
const WND_VERSION: u32 = 0x302E_3456;
/// The size a .wnd must be above (compared at 0x00A5771E).
const WND_HEADER_SIZE: usize = 0x1C;
/// The field `WndStrength` (pushed at 0x00A5776F).
const WND_STRENGTH: u32 = 0x55F3;
/// The field `WndDirection` (pushed at 0x00A577AB).
const WND_DIRECTION: u32 = 0x55F4;
/// The field of the gusts' least strength (pushed at 0x00A5780E).
const WND_GUST_STRENGTH_MIN: u32 = 0x55FA;
/// The field of the gusts' greatest strength (pushed at 0x00A57841).
const WND_GUST_STRENGTH_MAX: u32 = 0x55FB;
/// The field of the gusts' least duration (pushed at 0x00A57874).
const WND_GUST_DURATION_MIN: u32 = 0x55FC;
/// The field of the gusts' greatest duration (pushed at 0x00A578A7).
const WND_GUST_DURATION_MAX: u32 = 0x55FD;
/// The field of the gusts a minute (pushed at 0x00A578DE).
const WND_GUST_FREQUENCY: u32 = 0xE92;
/// The float at 0x00B593F4: the gusts a minute of a .wnd without the field (loaded at 0x00A578D8).
const WND_GUST_FREQUENCY_DEFAULT: f32 = 9.96;
/// The double at 0x00B03BF8: what the gusts a minute are divided by (0x00A5790B).
const SECONDS_PER_MINUTE: f64 = 60.0;
/// The field of the wind matrices' count, a byte (pushed at 0x00A57952).
const WND_MATRICES: u32 = 0x5604;
/// The field of the leaf angles' count, a byte (pushed at 0x00A57987).
const WND_LEAF_ANGLES: u32 = 0x5605;
/// The field of the smoothers' response (pushed at 0x00A579BF).
const WND_RESPONSE: u32 = 0x5606;
/// The field of the smoothers' acceleration limit (pushed at 0x00A579F4).
const WND_LIMIT: u32 = 0x5607;
/// The field of the max bend angle (pushed at 0x00A57A40).
const WND_MAX_BEND_ANGLE: u32 = 0x5608;
/// The field of the branch exponent (pushed at 0x00A57A82).
const WND_BRANCH_EXPONENT: u32 = 0x5609;
/// The field of the leaf exponent (pushed at 0x00A57AB5).
const WND_LEAF_EXPONENT: u32 = 0x560A;
/// The field of the branches' oscillation about X (pushed at 0x00A57B0E).
const WND_BRANCH_X: u32 = 0x560B;
/// The field of the branches' oscillation about Y (pushed at 0x00A57B79).
const WND_BRANCH_Y: u32 = 0x560C;
/// The field of the leaves' rocking (pushed at 0x00A57BE4).
const WND_LEAF_ROCKING: u32 = 0x560D;
/// The field of the leaves' rustling (pushed at 0x00A57C4F).
const WND_LEAF_RUSTLING: u32 = 0x560E;
/// An oscillation's vector when the .wnd has no such field: (0, 0, 0, 1), FLDZ three times and FLD1 (0x00A57AFF to
/// 0x00A57B22, and the same before each of the other three reads).
const WND_OSCILLATION_DEFAULT: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// A value that follows its target with a response, its acceleration limited (`Smoother::Advance` 0x00A56140).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Smoother {
    /// +0x0: what the value follows.
    pub target: f32,
    /// +0x4: the value.
    pub value: f32,
    /// +0x8 and +0xC: the last step and the (clamped) interval it took.
    pub step: f32,
    pub interval: f32,
}

impl Smoother {
    /// `Smoother::Advance` 0x00A56140: one step toward the target, `dt` clamped to at most 1 (a NaN kept, 0x00A5614D). With
    /// a limit of 0 the step is taken as it is and not remembered (0x00A5617F). Otherwise a step no larger than the last
    /// (or unordered against it, 0x00A561A9), an interval not above 0 (0x00A561B8) or a last interval not above 0
    /// (0x00A561C8) is taken as it is; any other has its acceleration over the last step's clamped first below to
    /// `-limit`, then above to `limit` (0x00A561F9, 0x00A5620E). The step taken and the interval are remembered.
    /// Products and quotients are the FPU's, cut to a float where the exe stores them.
    #[allow(clippy::neg_cmp_op_on_partial_ord)] // the exe's comparisons send a NaN down the plain step's branch
    pub fn advance(&mut self, dt: f32, response: f32, limit: f32) {
        let a = if dt > 1.0 { 1.0 } else { dt };
        let step = ((f64::from(self.target) - f64::from(self.value)) * (f64::from(a) * f64::from(response))) as f32;
        if limit == 0.0 {
            self.value += step;
            return;
        }
        let taken = if !(self.step.abs() < step.abs()) || !(a > 0.0) || !(self.interval > 0.0) {
            step
        } else {
            // The acceleration the step asks of the last one, limited.
            let mut acceleration =
                (f64::from(step) / f64::from(a) - f64::from(self.step) / f64::from(self.interval)) as f32;
            if acceleration < -limit {
                acceleration = -limit;
            }
            if acceleration > limit {
                acceleration = limit;
            }
            (f64::from(acceleration) * f64::from(a) + f64::from(self.step)) as f32
        };
        self.step = taken;
        self.interval = a;
        self.value += taken;
    }
}

/// A sine oscillation of `n` values, a phase apart by 2 pi / n (`Oscillation::Fill` 0x00A562B0).
#[derive(Clone, Debug, Default)]
pub struct Oscillation {
    /// +0x0: the phase, advanced by each fill.
    pub phase: f32,
    /// +0x4 and +0x8: the values and their count.
    pub values: Vec<f32>,
}

/// The exe's constant 0x00B593A8 (a double, 2 pi cut to a float's bits).
const FULL_TURN: f64 = 6.283_185_005_187_988;

impl Oscillation {
    /// An oscillation of `n` values, all 0, at phase 0.
    pub fn new(n: usize) -> Self {
        Self {
            phase: 0.0,
            values: vec![0.0; n],
        }
    }

    /// `Oscillation::Fill` 0x00A562B0: the amplitude and speed are the low ones toward the high by `t`, each a float
    /// (0x00A562D0, 0x00A562E3); the phase takes speed * dt (0x00A562F5); value `i` is the float sine of the float
    /// i * (2 pi / n) + phase (0x00A5632D, 0x00A5633A) times the amplitude (0x00A56361). Sums and products are the FPU's,
    /// cut to a float where the exe stores them.
    pub fn fill(&mut self, p: &OscillationParameters, dt: f32, t: f32) {
        let t = f64::from(t);
        let amplitude =
            ((f64::from(p.high_amplitude) - f64::from(p.low_amplitude)) * t + f64::from(p.low_amplitude)) as f32;
        let speed = ((f64::from(p.high_speed) - f64::from(p.low_speed)) * t + f64::from(p.low_speed)) as f32;
        self.phase = (f64::from(speed) * f64::from(dt) + f64::from(self.phase)) as f32;
        let n = self.values.len();
        let step = f64::from((FULL_TURN / n as f64) as f32);
        let phase = f64::from(self.phase);
        for (i, v) in self.values.iter_mut().enumerate() {
            let angle = (i as f64 * step + phase) as f32;
            *v = (f64::from(angle).sin() as f32) * amplitude;
        }
    }
}

/// `Matrix4x4f::RotateAxis` 0x00A55F40: the whole matrix, an angle in degrees about (x, y, z). The angle in radians,
/// its sine, its cosine and one less the cosine are floats; the products are the FPU's, grouped as the exe's, and
/// each element is cut to a float as it is stored.
pub fn rotate_axis(degrees: f32, x: f32, y: f32, z: f32) -> [f32; 16] {
    let radians = f64::from((f64::from(degrees) / DEGREES_PER_RADIAN) as f32);
    let (s, c) = radians.sin_cos();
    let (s, c) = (f64::from(s as f32), f64::from(c as f32));
    let t = f64::from((1.0 - c) as f32);
    let (x, y, z) = (f64::from(x), f64::from(y), f64::from(z));
    let xt = x * t;
    let yxt = y * xt;
    let zxt = z * xt;
    let ty = t * y;
    let tyz = ty * z;
    let (sz, sy, sx) = (s * z, s * y, s * x);
    [
        (x * xt + c) as f32,
        (sz + yxt) as f32,
        (zxt - sy) as f32,
        0.0,
        (yxt - sz) as f32,
        (c + ty * y) as f32,
        (sx + tyz) as f32,
        0.0,
        (sy + zxt) as f32,
        (tyz - sx) as f32,
        (z * (t * z) + c) as f32,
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

/// The exe's degrees-to-radians divisor in `Matrix4x4f::RotateAxis`, `RotateX`, `RotateY` and `RotateZ` and in the leaf angles' arctangent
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

/// `Matrix4x4f::Matrix4x4f` 0x00A55F00, what a new matrix holds: not the identity but diag(1, 1, 1.1, 1), the third
/// element the float at 0x00B38438 (0x00A55F25). `Matrix4x4fArray::Resize` 0x00A567F0 makes each new matrix so.
#[rustfmt::skip]
const DEFAULT_MATRIX: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0,
    0.0, 1.0, 0.0, 0.0,
    0.0, 0.0, LEAF_MATRIX_SCALE, 0.0,
    0.0, 0.0, 0.0, 1.0,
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
    /// A wind at rest (`WindInstance::WindInstance` 0x00A572E0: its time, gust, oscillation phases and values, smoothers,
    /// bend and phase accumulator 0, its matrices [`DEFAULT_MATRIX`]), its counts set as `SetNumWindMatricesAndLeafAngles`
    /// 0x00A571F0 sets them after, and its strength and direction set by [`Wind::set_strength_and_direction`] with
    /// `all`, as `LoadWnd` 0x00A57680 sets them (0x00A57807).
    pub fn new(parameters: WindParameters, direction: Vec3) -> Self {
        let strength = parameters.strength;
        let mut wind = Self::at_rest(parameters);
        wind.set_strength_and_direction(strength, direction, true);
        wind
    }

    /// `CSpeedTreeWind::Create` 0x00A57610: a new `CSpeedTreeWind` (`CSpeedTreeWind::CSpeedTreeWind` 0x00A57490 at
    /// 0x00A57655) of `count` instances (`WindInstance::WindInstance` 0x00A572E0, 0x00A57570 to 0x00A575B4), none for
    /// 0. Each is at rest with the constructor's parameters ([`WindParameters::constructed`]): no
    /// `SetStrengthAndDirection` is called, so its smoothers' targets and values are all 0 though the strength before
    /// gusts is 1. `ChunkManager::LoadWind` 0x005C8830 asks for 5 (0x005C887E) and loads the area's .wnd over them.
    ///
    /// A [`Wind`] is the exe's owner and one instance together, so each of the `count` holds the owner's parameters.
    /// Left: the allocation's failure (null at 0x00A5766A, a `Vec` cannot fail so), and the cloth's parameters
    /// (`ClothParameters::ClothParameters` 0x00A55E30 at 0x00A5753A), which [`WindParameters`] does not hold: the
    /// cloth reads its own from the .wnd.
    pub fn create(count: usize) -> Vec<Self> {
        (0..count)
            .map(|_| Self::at_rest(WindParameters::constructed()))
            .collect()
    }

    /// `EC::ChunkManager::LoadWind` 0x005C8830: the area's world wind, `load` run on the area's wind name (the wstring
    /// at +0x2C, `EnvAreaGlobalwindResRef` read by `ReadGlobalWindName` 0x005CFD60). An empty name (its length, +0x40,
    /// 0 at 0x005C8833) gives none: the `SpeedTreeWorld` is switched off (`EnableSpeedTreeWorld` 0x00537C80 with false,
    /// 0x005C88CE) and nothing is loaded. Otherwise the wind is made, [`LOAD_WIND_INSTANCES`] of it ([`Wind::create`],
    /// 0x005C8880), and the named .wnd loaded into it ([`Wind::load_wnd`], 0x005C8890): what `load` answers. A load
    /// that fails (false at 0x005C8897) gives none too, the world switched off again (0x005C88B5); one that succeeds
    /// is the world's wind (+0x53C, `SetWind` 0x005329C0 at 0x005C88A7). The answer replaces the area's earlier wind
    /// whatever it is (the old one is taken off the world and released first, 0x005C8869 and 0x005C887B), so the
    /// caller keeps only it. `load` is generic so the app can take, from the same file, what the world's wind gives
    /// the cloth (`ClothWind::SampleWorldWind` 0x005865F0 finds no wind with no world, 0x0058661E).
    ///
    /// Left: the `SpeedTreeWorld` object itself (made at 0x005C8846, the exe's scene plumbing: here the world is
    /// whoever holds the answer), and the exe's ownership of the wind (the handle at +0x53C stored at 0x005C8899 for
    /// the next call's release, the releases at 0x005C887B and 0x005C88C6, the re-test of the handle at 0x005C8871
    /// that cannot fail after 0x005C884B): the answer is owned, and replacing it drops the earlier one.
    pub fn load_wind<T>(name: &str, load: impl FnOnce(&str) -> Option<T>) -> Option<T> {
        if name.is_empty() {
            return None;
        }
        load(name)
    }

    /// `SpeedTreeWorld::GetWindByFraction` 0x0052D060: the instance of the world's wind (`winds`, the instances of the
    /// `CSpeedTreeWind` `SetWind` 0x005329C0 stored at +0x4, none when it stored none) a wind proxy's fraction picks.
    /// None when there is no wind (0x0052D06A) or it has no instances (its count, the vtable's +0x4, 0 at 0x0052D078).
    /// Otherwise the index is the count (an unsigned dword: FILD, and 2^32 added when it reads negative, 0x0052D093)
    /// times the fraction less [`FRACTION_BIAS`], cut toward zero (the control word's rounding bits set, `OR EAX, 0xC00`
    /// at 0x0052D0A7) into a qword whose low dword is the index (0x0052D0B4). So a fraction of 0 to 1 picks every
    /// instance alike, 1 itself the last. A product a qword cannot hold (or a NaN) is the integer indefinite, low dword
    /// 0: the first instance. The instance is `GetWindInstance` 0x00A566C0's (the vtable's +0x8): none past the count
    /// (0x00A566CA, the array's default, a null pointer), so a negative product picks none. Of its two arguments the exe
    /// reads the fraction alone ([ESP+0x14] at 0x0052D07A), so the pick takes the fraction and the world's wind.
    pub fn get_wind_by_fraction(winds: Option<&[Self]>, fraction: f32) -> Option<&Self> {
        let winds = winds?;
        let count = winds.len() as u32;
        if count == 0 {
            return None;
        }
        let product = (f64::from(fraction) - FRACTION_BIAS) * f64::from(count);
        let truncated = product.trunc();
        // FISTP's invalid operation: what is outside an i64, and a NaN, stores 0x8000_0000_0000_0000.
        let least = i64::MIN as f64;
        let qword = if truncated >= least && truncated < -least {
            truncated as i64
        } else {
            i64::MIN
        };
        winds.get(qword as u32 as usize)
    }

    /// `SpeedTreeWorld::Update` 0x0052E5A0: the world's wind (`winds`, the instances at +0x4, none when `SetWind`
    /// 0x005329C0 stored none) advanced to the world's time (`g_debugSpeedTreeWorldTime` 0x00C31668), only when that
    /// is more than [`WORLD_UPDATE_STEP`] past the last advance's (`last_time`, +0x8: the float difference compared at
    /// 0x0052E5C5, a NaN not past) and there is a wind (0x0052E5D2). Every instance is advanced
    /// (`CSpeedTreeWind::Advance` 0x00A57270, the vtable's +0xC) with the camera's position (`CSpeedTreeRT::GetCamera`
    /// 0x0090A440's first vector) given as the leaf matrices' direction (both flags true), and `last_time` becomes the
    /// world's time (0x0052E621). Nothing in the exe writes the world's time, so in the game this never advances.
    pub fn update(
        winds: Option<&mut [Self]>,
        last_time: &mut f32,
        time: f32,
        camera: Vec3,
        rand: &mut dyn FnMut() -> u32,
    ) {
        // A NaN difference is unordered, so not past the step.
        if (time - *last_time).partial_cmp(&WORLD_UPDATE_STEP) != Some(std::cmp::Ordering::Greater) {
            return;
        }
        let Some(winds) = winds else {
            return;
        };
        for wind in winds {
            wind.advance(time, rand, Some(camera));
        }
        *last_time = time;
    }

    /// `SpeedTreeWorld::UpdateWindProxies` 0x005324E0: every wind proxy of the world (`proxies`, its array at +0x10,
    /// counted once at 0x005324F0, in order) re-picks its instance of the world's wind (`winds`, the instances at
    /// +0x4, none when `SetWind` 0x005329C0 stored none) with [`WindProxy::update_wind`] (0x0052D0E0, called at
    /// 0x00532521). The array's default for an index past its count (0x0053251A) is never read: the count does not
    /// change in the loop.
    pub fn update_wind_proxies(winds: Option<&[Self]>, proxies: &mut [WindProxy]) {
        for proxy in proxies {
            proxy.update_wind(winds);
        }
    }

    /// `SpeedTreeWorld::CreateWindProxy` 0x00536570: a new wind proxy of the world at `position`
    /// ([`WindProxy::new`], 0x0052E630 at 0x0053658A: one `rand()` drawn), which picks its instance of the world's wind
    /// (`winds`, the instances at +0x4, none when `SetWind` 0x005329C0 stored none) at once ([`WindProxy::update_wind`],
    /// 0x0052D0E0 at 0x0053659B) and is then appended to the world's proxies (`proxies`, the vector at +0xC,
    /// `push_back` at 0x005365A8). The world keeps it; what is returned is where (the exe returns the proxy itself,
    /// 0x005365AE). A failed allocation (0x00536580) is not modelled.
    pub fn create_wind_proxy(
        winds: Option<&[Self]>,
        proxies: &mut Vec<WindProxy>,
        position: Vec3,
        rand: &mut dyn FnMut() -> u32,
    ) -> usize {
        let mut proxy = WindProxy::new(position, rand);
        proxy.update_wind(winds);
        proxies.push(proxy);
        proxies.len() - 1
    }

    /// `WindInstance::WindInstance` 0x00A572E0 with its counts set: everything 0, the matrices [`DEFAULT_MATRIX`].
    fn at_rest(parameters: WindParameters) -> Self {
        // `SetMatrixAndLeafAngleCounts` 0x00A56B10 and `SetNumWindMatricesAndLeafAngles` 0x00A571F0: 1 to 7 matrices, at least one leaf angle.
        let n = parameters.matrices.clamp(1, MAX_WIND_MATRICES);
        let leaves = parameters.leaf_angles.max(1);
        Self {
            time: 0.0,
            gust: 0.0,
            gust_end: 0.0,
            strength: Smoother::default(),
            direction: [Smoother::default(); 3],
            branch_x: Oscillation::new(n),
            branch_y: Oscillation::new(n),
            rocking: Oscillation::new(leaves),
            rustling: Oscillation::new(leaves),
            bend: 0.0,
            matrices: vec![DEFAULT_MATRIX; n],
            phase: 0.0,
            leaf_matrices: vec![DEFAULT_MATRIX; leaves],
            parameters,
        }
    }

    /// What the wind advances by, its owner's (`CSpeedTreeWind` +0x4 to +0x8C).
    pub fn parameters(&self) -> &WindParameters {
        &self.parameters
    }

    /// `CSpeedTreeWind::SetNumWindMatricesAndLeafAngles` 0x00A571F0 on a wind that exists: the counts, 1 to 7 matrices
    /// (0x00A571FC, 0x00A57208) and at least one leaf angle (0x00A57216), become the owner's (+0x2C, +0x30), and
    /// `WindInstance::SetMatrixAndLeafAngleCounts` 0x00A56B10 frees and makes anew the wind matrices (+0x88) and the
    /// two branch oscillations' values (+0x18, +0x24), that many, and the two leaf oscillations' values (+0x30,
    /// +0x3C) and the leaf angle matrices (+0x90), as many as the leaf angles: every matrix [`DEFAULT_MATRIX`], every
    /// value 0 as [`Wind::at_rest`] has them. The oscillations' phases (+0x14, +0x20, +0x2C, +0x38) are not touched.
    fn set_num_wind_matrices_and_leaf_angles(&mut self, matrices: i32, leaf_angles: i32) {
        let n = (matrices.max(1) as usize).min(MAX_WIND_MATRICES);
        let leaves = leaf_angles.max(1) as usize;
        self.parameters.matrices = n;
        self.parameters.leaf_angles = leaves;
        self.matrices = vec![DEFAULT_MATRIX; n];
        self.branch_x.values = vec![0.0; n];
        self.branch_y.values = vec![0.0; n];
        self.rocking.values = vec![0.0; leaves];
        self.rustling.values = vec![0.0; leaves];
        self.leaf_matrices = vec![DEFAULT_MATRIX; leaves];
    }

    /// `CSpeedTreeWind::LoadWnd` 0x00A57680: loads a .wnd into a wind, every instance of it (`winds`, what
    /// [`Wind::create`] made). `data` is the resource's bytes, none when there is none (0x00A576D9); it must be more
    /// than 0x1C bytes and begin `GFF V4.0` (0x00A5771C to 0x00A57732). Otherwise nothing is read, the wind is as it
    /// was and the answer is false. `fields` gives the reader of the file's root struct, asked only for a file taken.
    /// Then, a float the file lacks being 0 and a byte 0 unless said:
    /// - `WndStrength` (0x55F3) and `WndDirection` (0x55F4, a vector3), the direction [`Vec3::normalized`] (0x00A577E6), go
    ///   to [`Wind::set_strength_and_direction`] with `all` (0x00A57807), which normalises it once more;
    /// - the gusts' strength, least and greatest (0x55FA, 0x55FB to +0x10, +0x14: `Stub::SetFloatPair_0x10` 0x005BDE60),
    ///   their duration (0x55FC, 0x55FD to +0x18, +0x1C: `SetGustDurationMinMax` 0x00A55D40) and their frequency
    ///   (+0x20, `Stub::SetFloat_0x20` 0x00A55D60): field 0xE92, the gusts a minute, 9.96 when the file lacks it,
    ///   divided by the double 60 and cut to a float (0x00A5790B, 0x00A57916). None is reordered or clamped;
    /// - the counts (0x5604, 0x5605), bytes taken as signed (MOVSX at 0x00A579B0 and 0x00A579B3), through
    ///   `SetNumWindMatricesAndLeafAngles` 0x00A571F0 (0x00A579BA);
    /// - the response and limit (0x5606, 0x5607: `SetResponseAndLimit` 0x00A55CF0), the max bend angle (0x5608:
    ///   `SetMaxBendAngle` 0x00A55D10), the branch and leaf exponents (0x5609, 0x560A to +0x24, +0x28:
    ///   `Stub::SetFloat2_0x24` 0x00A55D20);
    /// - the four oscillations (0x560B to 0x560E), each a vector4 of (low amplitude, low speed, high amplitude, high
    ///   speed): the setters (0x00A55D70, 0x00A55D90, 0x00A55DB0, 0x00A55DD0) are given elements 0, 2, 1, 3
    ///   (0x00A57B41 to 0x00A57B62) for the owner's amplitudes then speeds. (0, 0, 0, 1) when the file lacks one.
    ///
    /// A [`Wind`] is the exe's owner and one instance together, so each of `winds` takes the owner's parameters.
    /// Left: the cloth's block (fields 0x560F to 0x5619 into +0x90 to +0xCC, 0x00A57CAB to 0x00A57F40), which
    /// [`WindParameters`] does not hold: the cloth reads its own from the .wnd (`daolib_sys::wind_cloth_read`). The
    /// resource's finding and release (`Resources::Find` 0x004D5BA0, 0x004D5890) are the caller's, who has the bytes.
    pub fn load_wnd<F: WndFields>(winds: &mut [Self], data: Option<&[u8]>, fields: impl FnOnce(&[u8]) -> F) -> bool {
        let Some(data) = data else {
            return false;
        };
        if data.len() <= WND_HEADER_SIZE
            || data[0..4] != WND_MAGIC.to_le_bytes()
            || data[4..8] != WND_VERSION.to_le_bytes()
        {
            return false;
        }
        let root = fields(data);
        let float = |id| root.float(id).unwrap_or(0.0);
        // A byte is a signed char to the counts.
        let count = |id| i32::from(root.byte(id).unwrap_or(0) as i8);
        let oscillation = |id| {
            let [la, ls, ha, hs] = root.vector4(id).unwrap_or(WND_OSCILLATION_DEFAULT);
            OscillationParameters::new(la, ls, ha, hs)
        };
        let strength = float(WND_STRENGTH);
        let direction = root.vector3(WND_DIRECTION).unwrap_or(Vec3::ZERO).normalized();
        let gust_strength = [float(WND_GUST_STRENGTH_MIN), float(WND_GUST_STRENGTH_MAX)];
        let gust_duration = [float(WND_GUST_DURATION_MIN), float(WND_GUST_DURATION_MAX)];
        let per_minute = root.float(WND_GUST_FREQUENCY).unwrap_or(WND_GUST_FREQUENCY_DEFAULT);
        let gust_frequency = (f64::from(per_minute) / SECONDS_PER_MINUTE) as f32;
        let (matrices, leaf_angles) = (count(WND_MATRICES), count(WND_LEAF_ANGLES));
        let (response, limit) = (float(WND_RESPONSE), float(WND_LIMIT));
        let max_bend_angle = float(WND_MAX_BEND_ANGLE);
        let (branch_exponent, leaf_exponent) = (float(WND_BRANCH_EXPONENT), float(WND_LEAF_EXPONENT));
        let branch_x = oscillation(WND_BRANCH_X);
        let branch_y = oscillation(WND_BRANCH_Y);
        let leaf_rocking = oscillation(WND_LEAF_ROCKING);
        let leaf_rustling = oscillation(WND_LEAF_RUSTLING);
        for wind in winds {
            wind.set_strength_and_direction(strength, direction, true);
            wind.set_num_wind_matrices_and_leaf_angles(matrices, leaf_angles);
            let p = &mut wind.parameters;
            p.gust_strength = gust_strength;
            p.gust_duration = gust_duration;
            p.gust_frequency = gust_frequency;
            p.response = response;
            p.limit = limit;
            p.max_bend_angle = max_bend_angle;
            p.branch_exponent = branch_exponent;
            p.leaf_exponent = leaf_exponent;
            p.branch_x = branch_x;
            p.branch_y = branch_y;
            p.leaf_rocking = leaf_rocking;
            p.leaf_rustling = leaf_rustling;
        }
        true
    }

    /// `SetStrengthAndDirection` 0x00A56450: the strength clamped to 0 to 1 (above 1 is 1, below 0 is 0, a NaN kept:
    /// 0x00A56467, 0x00A5647D) becomes the wind's (+0x34) and its strength smoother's target (+0x44); the direction,
    /// [`Vec3::normalized`] (`Vector3::Normalized` 0x00451A30 at 0x00A56498, so one too short is (1, 0, 0)), the direction
    /// smoothers' targets (+0x54, +0x64, +0x74). With `all` the smoothers' values (+0x48, +0x58, +0x68, +0x78) take
    /// them too, so the wind is there at once; without, it moves toward them as it advances.
    pub fn set_strength_and_direction(&mut self, strength: f32, direction: Vec3, all: bool) {
        let strength = strength.clamp(0.0, 1.0);
        self.parameters.strength = strength;
        let unit = direction.normalized();
        let smoothers = std::iter::once(&mut self.strength).chain(&mut self.direction);
        for (smoother, v) in smoothers.zip(std::iter::once(strength).chain(unit.to_array())) {
            smoother.target = v;
            if all {
                smoother.value = v;
            }
        }
    }

    /// `WindInstance::Advance` 0x00A56BC0 to `time` (seconds). `rand` is the C runtime's `rand()`, 0 to 32767: once the
    /// gust has ended (its end before `time`, a NaN not, 0x00A56BE2) one is drawn whatever the frequency (0x00A56C02)
    /// and a gust starts when it over 32767 is below the frequency times the interval, a double (0x00A56BFE), two more
    /// drawn for its strength and end. Given the camera's direction (the `b` flag, 0x00A56FF1) the leaf angle matrices
    /// are made as well, turned toward it; without it only the wind matrices are. Sums, products, powers and angles are
    /// the FPU's, cut to a float where the exe stores them.
    ///
    /// Left: the `a` flag off (0x00A56E7E), which makes no wind matrices: `CSpeedTreeWind::Advance` 0x00A57270 hands on
    /// what `SpeedTreeWorld::Update` 0x0052E5A0 pushes, 1 (0x0052E5FD, 0x0052E603). The shared defaults an index past
    /// a count takes (0x00A56F0B, 0x00A56F20, 0x00A56F65, 0x00A5705C, 0x00A570CB, 0x00A570EA):
    /// `SetMatrixAndLeafAngleCounts` 0x00A56B10 sizes the values to the counts the loops run over.
    pub fn advance(&mut self, time: f32, rand: &mut dyn FnMut() -> u32, camera_direction: Option<Vec3>) {
        let p = &self.parameters;
        let dt = time - self.time;
        self.time = time;
        if self.gust_end < time {
            self.gust = 0.0;
            if f64::from(rand()) / 32767.0 < f64::from(p.gust_frequency) * f64::from(dt) {
                let r = (f64::from(rand()) / 32767.0) as f32;
                let [least, greatest] = p.gust_strength.map(f64::from);
                // 0x00A56C3A to 0x00A56C4A.
                self.gust = (((greatest - least) * f64::from(r) + least) * f64::from(p.strength)) as f32;
                let r = (f64::from(rand()) / 32767.0) as f32;
                let [shortest, longest] = p.gust_duration.map(f64::from);
                // 0x00A56C67 to 0x00A56C83: the duration a float (0x00A56C74) before the time is added.
                let duration = ((longest - shortest) * f64::from(r) + shortest) as f32;
                self.gust_end = duration + time;
            }
        }
        self.strength.target = (p.strength + self.gust).clamp(0.0, 1.0);
        self.strength.advance(dt, p.response, p.limit);
        self.strength.value = self.strength.value.clamp(0.0, 1.0);
        for d in &mut self.direction {
            d.advance(dt, p.response, p.limit);
        }
        let strength = self.strength.value;
        // 0x00A56D6F to 0x00A56D99: `_CIpow` of the floats, each power a float.
        let power = |exponent: f32| f64::from(strength).powf(f64::from(exponent)) as f32;
        let branch = power(p.branch_exponent);
        let leaf = power(p.leaf_exponent);
        let [x, y, z] = self.direction.each_ref().map(|d| f64::from(d.value));
        // 0x00A56D9D to 0x00A56DDC: z*z + (x*x + y*y), a float, then its root, a float.
        let length = ((z * z + (x * x + y * y)) as f32).sqrt();
        // 0x00A56DE0 to 0x00A56DFA.
        self.bend = (f64::from(length) * (f64::from(p.max_bend_angle) * f64::from(branch))) as f32;
        self.branch_x.fill(&p.branch_x, dt, branch);
        self.branch_y.fill(&p.branch_y, dt, branch);
        self.rocking.fill(&p.leaf_rocking, dt, leaf);
        self.rustling.fill(&p.leaf_rustling, dt, leaf);
        // 0x00A56E84 to 0x00A56ED3: the angle `atan2(x, y)` a float, its sine and cosine (FSINCOS) floats.
        let (sa, ca) = f64::from(x.atan2(y) as f32).sin_cos();
        let (sa, ca) = (sa as f32, ca as f32);
        for (m, matrix) in self.matrices.iter_mut().enumerate() {
            let first = rotate_axis(self.branch_y.values[m] + self.bend, -ca, sa, 0.0);
            let second = rotate_axis(self.branch_x.values[m], -sa, -ca, 0.0);
            *matrix = multiply_3x3(&first, &second);
        }
        if let Some(direction) = camera_direction {
            // 0x00A57006 to 0x00A5702A: the azimuth `atan2(y, x)` and the elevation `-asin(z)`, in degrees.
            let (x, y, z) = (f64::from(direction.x), f64::from(direction.y), f64::from(direction.z));
            let azimuth = (f64::from(y.atan2(x) as f32) * DEGREES_PER_RADIAN) as f32;
            let elevation = -((f64::from(z.asin() as f32) * DEGREES_PER_RADIAN) as f32);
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
        // 0x00A57114 to 0x00A57138: the accumulator takes `pow(strength, 1) * s_phaseRate * dt`, `strength` the strength
        // smoother's value as clamped above (+0x48: the smoother is at +0x44, 0x00A56C8C), on the FPU and cut to a float
        // as it is stored.
        self.phase = (f64::from(strength) * f64::from(PHASE_RATE) * f64::from(dt) + f64::from(self.phase)) as f32;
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

    /// `GetRockAngles` 0x00A56410: the leaf rock angles (degrees) copied into `out` when it holds exactly as many as
    /// there are (0x00A5641A), answering whether they were; `out` is left as it was otherwise.
    pub fn get_rock_angles(&self, out: &mut [f32]) -> bool {
        if out.len() != self.rocking.values.len() {
            return false;
        }
        out.copy_from_slice(&self.rocking.values);
        true
    }

    /// `GetRustleAngles` 0x00A563D0: the leaf rustle angles (degrees) copied into `out` when it holds exactly as many as
    /// there are (0x00A563DA), answering whether they were; `out` is left as it was otherwise.
    pub fn get_rustle_angles(&self, out: &mut [f32]) -> bool {
        if out.len() != self.rustling.values.len() {
            return false;
        }
        out.copy_from_slice(&self.rustling.values);
        true
    }

    /// The smoothed strength (0 to 1) and direction (`GetSmoothedOscillationValues` 0x00A55CC0 gives the direction's three,
    /// the smoother's value at +0x54, +0x64 and +0x74), as the cloth's `SampleWorldWind` reads them.
    pub fn strength_and_direction(&self) -> (f32, Vec3) {
        (
            self.strength.value,
            Vec3::from_array(self.direction.each_ref().map(|d| d.value)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_rand() -> u32 {
        32767
    }

    /// A world's wind of two instances, as `LoadWnd` leaves them: the area's strength and direction, at rest.
    fn world_winds() -> Vec<Wind> {
        let area = AreaWind::from_values(&[0.5, 1.0, 0.0, 0.0, 0.25, 1.0, 0.0, 2.0, 5.0]);
        let p = WindParameters::text_defaults(&area);
        vec![Wind::new(p.clone(), area.direction), Wind::new(p, area.direction)]
    }

    fn matrices(wind: &Wind) -> ([f32; 16], [f32; 16]) {
        (
            *wind.get_wind_matrix(0).unwrap(),
            *wind.get_leaf_angle_matrix(0).unwrap(),
        )
    }

    /// 0x0052E5BA to 0x0052E5D0: the wind advances only when the world's time is more than 0.001 past the last
    /// advance's; exactly 0.001, less, or a time gone back leaves it and the last time as they were.
    #[test]
    fn update_advances_only_when_the_time_is_past_the_step() {
        let mut winds = world_winds();
        let rest = matrices(&winds[0]);
        let mut last = 2.0;
        for time in [2.0, 2.0 + WORLD_UPDATE_STEP / 2.0, 1.0] {
            Wind::update(
                Some(&mut winds),
                &mut last,
                time,
                Vec3::new(1.0, 0.0, 0.0),
                &mut no_rand,
            );
            assert_eq!(last, 2.0);
            assert_eq!(matrices(&winds[0]), rest);
        }
        let mut last = 0.0;
        Wind::update(
            Some(&mut winds),
            &mut last,
            WORLD_UPDATE_STEP,
            Vec3::new(1.0, 0.0, 0.0),
            &mut no_rand,
        );
        assert_eq!(last, 0.0);
        assert_eq!(matrices(&winds[0]), rest);
        Wind::update(Some(&mut winds), &mut last, 0.5, Vec3::new(1.0, 0.0, 0.0), &mut no_rand);
        assert_eq!(last, 0.5);
        assert_ne!(matrices(&winds[0]), rest);
    }

    /// TEST AH, 0x41 at 0x0052E5CD: an unordered compare sets C0 and C3, so a NaN time is not past the step.
    #[test]
    fn update_does_not_advance_at_a_nan_time() {
        let mut winds = world_winds();
        let rest = matrices(&winds[0]);
        let mut last = 0.0;
        Wind::update(
            Some(&mut winds),
            &mut last,
            f32::NAN,
            Vec3::new(1.0, 0.0, 0.0),
            &mut no_rand,
        );
        assert_eq!(last, 0.0);
        assert_eq!(matrices(&winds[0]), rest);
    }

    /// 0x0052E5D2 to 0x0052E5D6: with no wind nothing is advanced and the last time stays.
    #[test]
    fn update_without_a_wind_keeps_the_last_time() {
        let mut last = 0.0;
        Wind::update(None, &mut last, 1.0, Vec3::new(1.0, 0.0, 0.0), &mut no_rand);
        assert_eq!(last, 0.0);
    }

    /// 0x0052E5D8 to 0x0052E621: every instance is advanced to the world's time (`CSpeedTreeWind::Advance` 0x00A57270),
    /// given the camera's position for the leaf matrices, and the time becomes the last advance's, so the next advance
    /// waits for the time to pass it by more than 0.001.
    #[test]
    fn update_advances_every_instance_to_the_time_and_keeps_it() {
        let camera = Vec3::new(0.0, 0.6, 0.8);
        let mut winds = world_winds();
        let mut expected = world_winds();
        for wind in &mut expected {
            wind.advance(1.0, &mut no_rand, Some(camera));
        }
        let mut last = 0.0;
        Wind::update(Some(&mut winds), &mut last, 1.0, camera, &mut no_rand);
        assert_eq!(last, 1.0);
        for (wind, expected) in winds.iter().zip(&expected) {
            assert_eq!(matrices(wind), matrices(expected));
            assert_eq!(wind.get_elapsed_time(), expected.get_elapsed_time());
        }
        let advanced = matrices(&winds[1]);
        Wind::update(
            Some(&mut winds),
            &mut last,
            1.0 + WORLD_UPDATE_STEP / 2.0,
            camera,
            &mut no_rand,
        );
        assert_eq!(last, 1.0);
        assert_eq!(matrices(&winds[1]), advanced);
        Wind::update(Some(&mut winds), &mut last, 1.5, camera, &mut no_rand);
        assert_eq!(last, 1.5);
        for wind in &mut expected {
            wind.advance(1.5, &mut no_rand, Some(camera));
        }
        assert_eq!(matrices(&winds[1]), matrices(&expected[1]));
    }

    /// Nothing in the exe writes `g_debugSpeedTreeWorldTime` (0x00C31668): a world time that never grows never
    /// advances the wind, so each instance keeps the file's strength and direction, as the cloth samples them.
    #[test]
    fn update_at_a_time_that_never_grows_keeps_the_files_wind() {
        let mut winds = world_winds();
        let rest = matrices(&winds[0]);
        let mut last = 0.0;
        for _ in 0..10 {
            Wind::update(Some(&mut winds), &mut last, 0.0, Vec3::new(1.0, 0.0, 0.0), &mut no_rand);
        }
        for wind in &winds {
            assert_eq!(wind.strength_and_direction(), (0.5, Vec3::new(1.0, 0.0, 0.0)));
            assert_eq!(matrices(wind), rest);
        }
        assert_eq!(last, 0.0);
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
        assert_eq!(area.direction, Vec3::new(0.0, 2.0, 0.0));
        let p = WindParameters::text_defaults(&area);
        assert_eq!(p.strength, 0.6);
        let (strength, direction) = Wind::new(p, area.direction).strength_and_direction();
        assert_eq!(strength, 0.6);
        assert_eq!(direction, Vec3::new(0.0, 1.0, 0.0));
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
        let (_, Vec3 { x, y, z }) = wind.strength_and_direction();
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
        assert_eq!(wind.strength_and_direction().1, Vec3::new(0.0, 0.0, 1.0));
        wind.advance(1.0, &mut no_rand, None);
        assert_eq!(wind.strength_and_direction().1, Vec3::new(0.0, 0.0, 1.0));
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
        assert!(Wind::new(many, Vec3::new(0.0, 1.0, 0.0)).get_wind_matrix(6).is_some());
        assert!(
            Wind::new(WindParameters::text_defaults(&area), Vec3::ZERO)
                .get_wind_matrix(0)
                .is_some()
        );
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
        assert_eq!(
            wind.get_leaf_angle_matrix(0),
            Some(&DEFAULT_MATRIX),
            "as the constructor made it (0x00A55F00)"
        );
        // The camera looking along +x: azimuth 0, elevation 0; the leaves here do not rustle or rock.
        wind.advance(2.0, &mut no_rand, Some(Vec3::new(1.0, 0.0, 0.0)));
        let m = wind.get_leaf_angle_matrix(0).unwrap();
        assert!((m[0] - 1.0).abs() < 1e-6 && (m[5] - 1.0).abs() < 1e-6 && (m[10] - LEAF_MATRIX_SCALE).abs() < 1e-6);
        // Looking along +y: the azimuth is 90 degrees, a turn of the first two axes by `rotate_z`.
        wind.advance(3.0, &mut no_rand, Some(Vec3::new(0.0, 1.0, 0.0)));
        let m = wind.get_leaf_angle_matrix(0).unwrap();
        assert!(m[0].abs() < 1e-6 && (m[1] - 1.0).abs() < 1e-6 && (m[4] + 1.0).abs() < 1e-6);
        assert!(wind.get_leaf_angle_matrix(7).is_none());
    }

    /// `RotateAxis` 0x00A55F40's sine, cosine and one less the cosine: the degrees over the double at 0x00B363C0, cut
    /// to a float (0x00A55F5D); FSINCOS of that, each cut to a float (0x00A55F6B, 0x00A55F71); 1 - c cut to a float
    /// (0x00A55F7D). All as f64 holding a float's value.
    fn rotate_axis_sct(degrees: f32) -> (f64, f64, f64) {
        let radians = f64::from((f64::from(degrees) / DEGREES_PER_RADIAN) as f32);
        let s = f64::from(radians.sin() as f32);
        let c = f64::from(radians.cos() as f32);
        let t = f64::from((1.0 - c) as f32);
        (s, c, t)
    }

    /// A plain angle and an axis of no special length, for the elements' tests.
    const ANGLE: f32 = 37.0;
    const AXIS: Vec3 = Vec3::new(0.3, -0.7, 0.6);

    fn axis() -> (f64, f64, f64) {
        (f64::from(AXIS.x), f64::from(AXIS.y), f64::from(AXIS.z))
    }

    fn rotated() -> [f32; 16] {
        rotate_axis(ANGLE, AXIS.x, AXIS.y, AXIS.z)
    }

    /// The angle is degrees, over 57.29578, made a float, then its sine and cosine floats: about the unit z axis
    /// element 0 and 5 are the cosine, element 1 the sine, and element 10 t + c.
    #[test]
    fn rotate_axis_takes_degrees_through_float_sine_and_cosine() {
        for degrees in [50.0_f32, -123.4, 720.5] {
            let (s, c, t) = rotate_axis_sct(degrees);
            let m = rotate_axis(degrees, 0.0, 0.0, 1.0);
            assert_eq!(m[0], c as f32, "{degrees}");
            assert_eq!(m[5], c as f32, "{degrees}");
            assert_eq!(m[1], s as f32, "{degrees}");
            assert_eq!(m[4], -s as f32, "{degrees}");
            assert_eq!(m[10], (t + c) as f32, "{degrees}");
        }
        let m = rotate_axis(90.0, 0.0, 0.0, 1.0);
        assert!(m[0].abs() < 1e-6 && (m[1] - 1.0).abs() < 1e-6);
    }

    /// Element 0 (0x00A55F8D to 0x00A55F95): x * (x * t) + c.
    #[test]
    fn rotate_axis_element_0_is_x_x_t_plus_c() {
        let (_, c, t) = rotate_axis_sct(ANGLE);
        let (x, _, _) = axis();
        assert_eq!(rotated()[0], (x * (x * t) + c) as f32);
        assert_eq!(rotate_axis(0.0, 0.3, -0.7, 0.6)[0], 1.0);
    }

    /// Element 1 (0x00A55FAD to 0x00A55FBD): s * z + y * (x * t).
    #[test]
    fn rotate_axis_element_1_is_s_z_plus_y_x_t() {
        let (s, _, t) = rotate_axis_sct(ANGLE);
        let (x, y, z) = axis();
        assert_eq!(rotated()[1], (s * z + y * (x * t)) as f32);
    }

    /// Element 2 (0x00A55FC0 to 0x00A55FD8): z * (x * t) - s * y.
    #[test]
    fn rotate_axis_element_2_is_z_x_t_minus_s_y() {
        let (s, _, t) = rotate_axis_sct(ANGLE);
        let (x, y, z) = axis();
        assert_eq!(rotated()[2], (z * (x * t) - s * y) as f32);
    }

    /// Element 4 (0x00A55FE2 to 0x00A55FE6): y * (x * t) - s * z.
    #[test]
    fn rotate_axis_element_4_is_y_x_t_minus_s_z() {
        let (s, _, t) = rotate_axis_sct(ANGLE);
        let (x, y, z) = axis();
        assert_eq!(rotated()[4], (y * (x * t) - s * z) as f32);
    }

    /// Element 5 (0x00A55FE9 to 0x00A55FF5): c + (t * y) * y.
    #[test]
    fn rotate_axis_element_5_is_c_plus_t_y_y() {
        let (_, c, t) = rotate_axis_sct(ANGLE);
        let (_, y, _) = axis();
        assert_eq!(rotated()[5], (c + (t * y) * y) as f32);
    }

    /// Element 6 (0x00A55FF8 to 0x00A56006): s * x + (t * y) * z.
    #[test]
    fn rotate_axis_element_6_is_s_x_plus_t_y_z() {
        let (s, _, t) = rotate_axis_sct(ANGLE);
        let (x, y, z) = axis();
        assert_eq!(rotated()[6], (s * x + (t * y) * z) as f32);
    }

    /// Element 8 (0x00A5600E to 0x00A56016): s * y + z * (x * t).
    #[test]
    fn rotate_axis_element_8_is_s_y_plus_z_x_t() {
        let (s, _, t) = rotate_axis_sct(ANGLE);
        let (x, y, z) = axis();
        assert_eq!(rotated()[8], (s * y + z * (x * t)) as f32);
    }

    /// Element 9 (0x00A5601B to 0x00A5601F): (t * y) * z - s * x.
    #[test]
    fn rotate_axis_element_9_is_t_y_z_minus_s_x() {
        let (s, _, t) = rotate_axis_sct(ANGLE);
        let (x, y, z) = axis();
        assert_eq!(rotated()[9], ((t * y) * z - s * x) as f32);
    }

    /// Element 10 (0x00A56022 to 0x00A5602E): z * (t * z) + c.
    #[test]
    fn rotate_axis_element_10_is_z_t_z_plus_c() {
        let (_, c, t) = rotate_axis_sct(ANGLE);
        let (_, _, z) = axis();
        assert_eq!(rotated()[10], (z * (t * z) + c) as f32);
    }

    /// Elements 3, 7, 11 and 12 to 14 are 0 and element 15 is 1 (0x00A55FDD, 0x00A5600B, 0x00A56031 to 0x00A56040),
    /// whatever the angle and axis.
    #[test]
    fn rotate_axis_fills_the_last_row_and_column_with_the_identitys() {
        for (degrees, axis) in [(ANGLE, AXIS), (-200.0, Vec3::new(5.0, 0.0, -3.0)), (0.0, Vec3::ZERO)] {
            let m = rotate_axis(degrees, axis.x, axis.y, axis.z);
            for i in [3, 7, 11, 12, 13, 14] {
                assert_eq!(m[i], 0.0, "element {i}");
            }
            assert_eq!(m[15], 1.0);
        }
    }

    /// A positive angle about the unit z axis puts +sine in element 1 and -sine in element 4 (rows turn x toward y);
    /// the axis is not normalised (nothing in 0x00A55F40 to 0x00A56046 does), so twice the axis gives twice the sine
    /// terms and four times the t term.
    #[test]
    fn rotate_axis_turns_rows_about_the_axis_as_given() {
        let m = rotate_axis(30.0, 0.0, 0.0, 1.0);
        assert!((m[1] - 0.5).abs() < 1e-6 && (m[4] + 0.5).abs() < 1e-6);
        let (s, c, t) = rotate_axis_sct(30.0);
        let doubled = rotate_axis(30.0, 0.0, 0.0, 2.0);
        assert_eq!(doubled[1], (2.0 * s) as f32);
        assert_eq!(doubled[4], (-2.0 * s) as f32);
        assert_eq!(doubled[0], c as f32);
        assert_eq!(doubled[10], (2.0 * (t * 2.0) + c) as f32);
    }

    /// `WindInstance::Advance` 0x00A56BC0 hands `RotateAxis` the bend in degrees about (-cos a, sin a, 0): a full
    /// strength wind along +y, its oscillations still, bends its matrix 35 degrees about -x.
    #[test]
    fn advance_bends_by_rotate_axis_in_degrees() {
        let area = AreaWind::from_values(&[1.0, 0.0, 1.0, 0.0, 0.25, 1.0, 0.0, 2.0, 5.0]);
        let still = OscillationParameters::new(0.0, 0.0, 0.0, 0.0);
        let parameters = WindParameters {
            branch_x: still,
            branch_y: still,
            ..WindParameters::text_defaults(&area)
        };
        let mut wind = Wind::new(parameters, area.direction);
        wind.advance(1.0, &mut no_rand, None);
        let m = wind.get_wind_matrix(0).unwrap();
        let want = rotate_axis(35.0, -1.0, 0.0, 0.0);
        for i in 0..16 {
            assert!(
                (m[i] - want[i]).abs() < 1e-6,
                "element {i}: {} against {}",
                m[i],
                want[i]
            );
        }
        let (s, c) = 35.0_f32.to_radians().sin_cos();
        assert!((m[5] - c).abs() < 1e-6 && (m[6] + s).abs() < 1e-6 && (m[9] - s).abs() < 1e-6);
    }

    fn smoother(target: f32, value: f32, step: f32, interval: f32) -> Smoother {
        Smoother {
            target,
            value,
            step,
            interval,
        }
    }

    /// `Smoother::Advance` 0x00A56140's asked step (0x00A5615D to 0x00A5616A): (target - value) * (a * response), a float.
    fn asked(target: f32, value: f32, a: f32, response: f32) -> f32 {
        ((f64::from(target) - f64::from(value)) * (f64::from(a) * f64::from(response))) as f32
    }

    /// The acceleration (0x00A561CE to 0x00A561DC): step / a - last / last interval, a float.
    fn acceleration(step: f32, a: f32, last: f32, interval: f32) -> f32 {
        (f64::from(step) / f64::from(a) - f64::from(last) / f64::from(interval)) as f32
    }

    /// The accelerated step (0x00A5621A to 0x00A5621F): acceleration * a + last, a float.
    fn accelerated(acceleration: f32, a: f32, last: f32) -> f32 {
        (f64::from(acceleration) * f64::from(a) + f64::from(last)) as f32
    }

    /// 0x00A56146 to 0x00A5614D: an interval above 1 is 1; one of 1 or less, and a NaN, are kept.
    #[test]
    fn smoother_advance_clamps_the_interval_to_one() {
        let mut s = smoother(1.0, 0.0, 0.0, 0.0);
        s.advance(5.0, 0.4, 0.0);
        assert_eq!(s.value, asked(1.0, 0.0, 1.0, 0.4));
        let mut s = smoother(1.0, 0.0, 0.0, 0.0);
        s.advance(0.5, 0.4, 0.0);
        assert_eq!(s.value, asked(1.0, 0.0, 0.5, 0.4));
        let mut s = smoother(1.0, 0.0, 0.0, 0.0);
        s.advance(f32::NAN, 0.4, 0.5);
        assert!(
            s.interval.is_nan(),
            "a NaN interval is kept, not made 1: {}",
            s.interval
        );
        assert!(s.value.is_nan());
    }

    /// 0x00A5615D to 0x00A5616A: the step asked is (target - value) * (a * response), cut to a float.
    #[test]
    fn smoother_advance_asks_target_less_value_times_interval_and_response() {
        let mut s = smoother(3.0, 1.0, 0.0, 0.0);
        s.advance(0.25, 0.4, 0.0);
        assert_eq!(s.value, 1.0 + asked(3.0, 1.0, 0.25, 0.4));
        let mut s = smoother(-2.0, 0.7, 0.0, 0.0);
        s.advance(0.3, 0.9, 0.0);
        assert_eq!(s.value, 0.7 + asked(-2.0, 0.7, 0.3, 0.9));
    }

    /// 0x00A5617F to 0x00A562AA: with a limit of 0 the step is taken and neither it nor the interval is remembered; a NaN
    /// limit is not 0, so it remembers them.
    #[test]
    fn smoother_advance_with_no_limit_remembers_nothing() {
        let mut s = smoother(1.0, 0.0, 0.7, 0.3);
        s.advance(0.5, 1.0, 0.0);
        assert_eq!(s.value, asked(1.0, 0.0, 0.5, 1.0));
        assert_eq!((s.step, s.interval), (0.7, 0.3));
        let mut s = smoother(1.0, 0.0, 0.7, 0.3);
        s.advance(0.5, 1.0, f32::NAN);
        assert_eq!((s.step, s.interval), (0.5, 0.5));
        assert_eq!(s.value, 0.5);
    }

    /// 0x00A561A2 to 0x00A561A9: a step no larger than the last (or unordered against it) is taken as it is, and
    /// remembered with its interval.
    #[test]
    fn smoother_advance_takes_a_step_no_larger_than_the_last() {
        let mut s = smoother(1.0, 0.0, 0.5, 0.5);
        s.advance(0.1, 1.0, 0.01);
        let step = asked(1.0, 0.0, 0.1, 1.0);
        assert_eq!((s.value, s.step, s.interval), (step, step, 0.1));
        // Equal in magnitude, the other sign.
        let mut s = smoother(1.0, 0.0, -0.25, 0.5);
        s.advance(0.25, 1.0, 0.01);
        assert_eq!((s.value, s.step, s.interval), (0.25, 0.25, 0.25));
        // A NaN last step: unordered, the step is taken as it is.
        let mut s = smoother(1.0, 0.0, f32::NAN, 0.5);
        s.advance(0.25, 1.0, 0.01);
        assert_eq!((s.value, s.step, s.interval), (0.25, 0.25, 0.25));
    }

    /// 0x00A561B1 to 0x00A561B8: a larger step with an interval not above 0 is taken as it is.
    #[test]
    fn smoother_advance_takes_a_step_of_no_interval_as_it_is() {
        let mut s = smoother(1.0, 0.0, 0.0, 1.0);
        s.advance(-0.5, 1.0, 0.01);
        assert_eq!((s.value, s.step, s.interval), (-0.5, -0.5, -0.5));
    }

    /// 0x00A561C0 to 0x00A561C8: a larger step after a last interval not above 0 (a fresh smoother's first) is taken
    /// as it is.
    #[test]
    fn smoother_advance_takes_the_first_step_as_it_is() {
        let mut s = smoother(1.0, 0.0, 0.0, 0.0);
        s.advance(0.1, 0.4, 0.01);
        let step = asked(1.0, 0.0, 0.1, 0.4);
        assert_eq!((s.value, s.step, s.interval), (step, step, 0.1));
        let mut s = smoother(1.0, 0.0, 0.01, -1.0);
        s.advance(0.5, 1.0, 0.01);
        assert_eq!((s.value, s.step, s.interval), (0.5, 0.5, 0.5));
    }

    /// 0x00A561CE to 0x00A56232: otherwise the step is the last plus the acceleration (step / a - last / last
    /// interval) times a, each a float; it is remembered with a and added to the value.
    #[test]
    fn smoother_advance_accelerates_from_the_last_step() {
        let mut s = smoother(1.0, 0.2, 0.1, 0.3);
        s.advance(0.4, 0.9, 10.0);
        let step = asked(1.0, 0.2, 0.4, 0.9);
        let want = accelerated(acceleration(step, 0.4, 0.1, 0.3), 0.4, 0.1);
        assert_eq!((s.step, s.interval), (want, 0.4));
        assert_eq!(s.value, 0.2 + want);
    }

    /// 0x00A561F0 to 0x00A5620E: the acceleration is raised to -limit, then lowered to limit; a negative limit gives
    /// the limit itself, and a NaN limit leaves it as asked.
    #[test]
    fn smoother_advance_limits_the_acceleration_below_then_above() {
        // Asked 0.5 after 0.1 over 0.5: an acceleration of 0.8.
        let mut s = smoother(1.0, 0.0, 0.1, 0.5);
        s.advance(0.5, 1.0, 0.3);
        assert_eq!(s.step, accelerated(0.3, 0.5, 0.1));
        // Asked -0.5: an acceleration of -1.2, raised to -0.3.
        let mut s = smoother(-1.0, 0.0, 0.1, 0.5);
        s.advance(0.5, 1.0, 0.3);
        assert_eq!(s.step, accelerated(-0.3, 0.5, 0.1));
        // A limit of -0.3: 0.8 is not below 0.3, then is above -0.3, so it is -0.3.
        let mut s = smoother(1.0, 0.0, 0.1, 0.5);
        s.advance(0.5, 1.0, -0.3);
        assert_eq!(s.step, accelerated(-0.3, 0.5, 0.1));
        // A limit of -0.3 and an acceleration of -1.2: raised to 0.3, then lowered to -0.3.
        let mut s = smoother(-1.0, 0.0, 0.1, 0.5);
        s.advance(0.5, 1.0, -0.3);
        assert_eq!(s.step, accelerated(-0.3, 0.5, 0.1));
        // A NaN limit: the acceleration of 0.8 as asked.
        let mut s = smoother(1.0, 0.0, 0.1, 0.5);
        s.advance(0.5, 1.0, f32::NAN);
        assert_eq!(s.step, accelerated(acceleration(0.5, 0.5, 0.1, 0.5), 0.5, 0.1));
    }

    /// The target (+0x0) is never written; the value ends as itself plus the step taken, a float.
    #[test]
    fn smoother_advance_keeps_the_target_and_adds_the_step_taken() {
        let mut s = smoother(0.8, 0.1, 0.0, 0.0);
        let mut value = 0.1_f32;
        for (dt, limit) in [(0.2, 0.01), (0.3, 0.01), (2.0, 0.0), (0.1, 0.5)] {
            s.advance(dt, 0.4, limit);
            let taken = if limit == 0.0 {
                asked(0.8, value, 1.0, 0.4)
            } else {
                s.step
            };
            assert_eq!(s.value, value + taken);
            assert_eq!(s.target, 0.8);
            value = s.value;
        }
    }

    /// Amplitudes 1 to 3 and speeds 2 to 6, as the exe holds them (+0x0 low, +0x4 high amplitude; +0x8 low, +0xC high
    /// speed).
    const OSCILLATION: OscillationParameters = OscillationParameters {
        low_amplitude: 1.0,
        high_amplitude: 3.0,
        low_speed: 2.0,
        high_speed: 6.0,
    };

    /// `Oscillation::Fill` 0x00A562B0's low-to-high by `t` (0x00A562B5 to 0x00A562E3), a float.
    fn toward(low: f32, high: f32, t: f32) -> f32 {
        ((f64::from(high) - f64::from(low)) * f64::from(t) + f64::from(low)) as f32
    }

    /// Value `i` (0x00A5631B to 0x00A56365): the float sine of the float i * step + phase, times the amplitude.
    fn oscillation_value(i: usize, n: usize, phase: f32, amplitude: f32) -> f32 {
        let step = f64::from((FULL_TURN / n as f64) as f32);
        let angle = (i as f64 * step + f64::from(phase)) as f32;
        (f64::from(angle).sin() as f32) * amplitude
    }

    /// 0x00A562B5 to 0x00A562D0: the amplitude is (high - low) * t + low, a float; at phase 0 a quarter of four values
    /// is a sine of 1, so value 1 is the amplitude itself.
    #[test]
    fn oscillation_fill_takes_the_amplitude_from_low_toward_high() {
        for t in [0.0_f32, 0.3, 1.0, 1.7] {
            let mut o = Oscillation::new(4);
            o.fill(&OSCILLATION, 0.0, t);
            assert_eq!(o.values[1], toward(1.0, 3.0, t), "t {t}");
        }
    }

    /// 0x00A562D4 to 0x00A562F5: the speed is (high - low) * t + low, a float, and the phase takes speed * dt.
    #[test]
    fn oscillation_fill_takes_the_speed_from_low_toward_high() {
        let mut o = Oscillation::new(4);
        o.fill(&OSCILLATION, 0.5, 0.3);
        let speed = toward(2.0, 6.0, 0.3);
        assert_eq!(o.phase, (f64::from(speed) * 0.5) as f32);
        let mut o = Oscillation::new(4);
        o.fill(&OSCILLATION, 0.25, 1.0);
        assert_eq!(o.phase, 1.5);
    }

    /// 0x00A562E7 to 0x00A562F5: the phase advances once a call, from where the last left it, with values or without.
    #[test]
    fn oscillation_fill_advances_the_phase_once_a_call() {
        for n in [0, 1, 6] {
            let mut o = Oscillation::new(n);
            o.fill(&OSCILLATION, 0.5, 0.0);
            assert_eq!(o.phase, 1.0, "{n} values");
            o.fill(&OSCILLATION, 0.25, 1.0);
            assert_eq!(o.phase, 2.5, "{n} values");
            o.fill(&OSCILLATION, 0.1, 0.5);
            let speed = toward(2.0, 6.0, 0.5);
            assert_eq!(o.phase, (f64::from(speed) * 0.1 + 2.5) as f32, "{n} values");
        }
        assert!(Oscillation::new(0).values.is_empty());
    }

    /// 0x00A562F7 to 0x00A5630D: the values are FULL_TURN (0x00B593A8) over their count apart, that step a float.
    #[test]
    fn oscillation_fill_spaces_the_values_a_turn_over_the_count_apart() {
        let flat = OscillationParameters {
            low_amplitude: 1.0,
            high_amplitude: 1.0,
            ..OSCILLATION
        };
        for n in [1, 3, 7] {
            let mut o = Oscillation::new(n);
            o.fill(&flat, 0.0, 0.0);
            let step = (FULL_TURN / n as f64) as f32;
            for (i, v) in o.values.iter().enumerate() {
                let angle = (i as f64 * f64::from(step)) as f32;
                assert_eq!(*v, f64::from(angle).sin() as f32, "value {i} of {n}");
            }
        }
        // Four values: sin 0, sin pi/2, sin pi, sin 3 pi/2.
        let mut o = Oscillation::new(4);
        o.fill(&flat, 0.0, 0.0);
        for (v, w) in o.values.iter().zip([0.0, 1.0, 0.0, -1.0]) {
            assert!((v - w).abs() < 1e-6, "{v} {w}");
        }
    }

    /// 0x00A5631B to 0x00A56365: value i is the float sine of the float i * step + the phase just advanced, times the
    /// amplitude.
    #[test]
    fn oscillation_fill_gives_the_sine_at_the_advanced_phase_times_the_amplitude() {
        let mut o = Oscillation::new(5);
        o.fill(&OSCILLATION, 0.2, 0.4);
        o.fill(&OSCILLATION, 0.3, 0.7);
        let amplitude = toward(1.0, 3.0, 0.7);
        for (i, v) in o.values.iter().enumerate() {
            assert_eq!(*v, oscillation_value(i, 5, o.phase, amplitude), "value {i}");
        }
        assert_ne!(o.values[0], 0.0, "the phase is the advanced one, not 0");
    }

    /// 0x00A56313 to 0x00A56367: every value is written each call; none of the last call's stays.
    #[test]
    fn oscillation_fill_overwrites_every_value() {
        let mut o = Oscillation::new(6);
        o.fill(&OSCILLATION, 0.4, 1.0);
        assert!(o.values.iter().any(|v| *v != 0.0));
        let silent = OscillationParameters {
            low_amplitude: 0.0,
            high_amplitude: 0.0,
            ..OSCILLATION
        };
        o.fill(&silent, 0.4, 1.0);
        assert!(o.values.iter().all(|v| *v == 0.0), "{:?}", o.values);
    }

    /// A full strength wind of three leaf angles, its rustling [`OSCILLATION`] and its rocking ten times as wide.
    fn rustling_wind() -> Wind {
        let area = AreaWind::from_values(&[1.0, 0.0, 1.0, 0.0, 0.25, 1.0, 0.0, 2.0, 5.0]);
        let parameters = WindParameters {
            leaf_angles: 3,
            leaf_rustling: OSCILLATION,
            leaf_rocking: OscillationParameters {
                low_amplitude: 10.0,
                high_amplitude: 30.0,
                ..OSCILLATION
            },
            ..WindParameters::text_defaults(&area)
        };
        Wind::new(parameters, area.direction)
    }

    /// `GetRustleAngles` 0x00A563D0: an out array of the rustle count (+0x40) takes the rustling's values in order,
    /// and the answer is true. At full strength after half a second: amplitude 3, phase 3.
    #[test]
    fn get_rustle_angles_copies_into_an_array_of_the_count() {
        let mut wind = rustling_wind();
        wind.advance(0.5, &mut no_rand, None);
        let mut out = [9.0; 3];
        assert!(wind.get_rustle_angles(&mut out));
        for (i, v) in out.iter().enumerate() {
            assert_eq!(*v, oscillation_value(i, 3, 3.0, 3.0), "angle {i}");
        }
    }

    /// 0x00A563D8 to 0x00A563DD: an out array of another count is refused (false) and left as it was.
    #[test]
    fn get_rustle_angles_refuses_an_array_of_another_count() {
        let mut wind = rustling_wind();
        wind.advance(0.5, &mut no_rand, None);
        let mut short = [9.0; 2];
        assert!(!wind.get_rustle_angles(&mut short));
        assert_eq!(short, [9.0; 2]);
        let mut long = [9.0; 4];
        assert!(!wind.get_rustle_angles(&mut long));
        assert_eq!(long, [9.0; 4]);
    }

    /// The angles are the rustling's (+0x38, from the leaf rustling at +0x80, 0x00A56E61), not the rocking's.
    #[test]
    fn get_rustle_angles_gives_the_rustling_not_the_rocking() {
        let mut wind = rustling_wind();
        wind.advance(0.5, &mut no_rand, None);
        let mut out = [0.0; 3];
        assert!(wind.get_rustle_angles(&mut out));
        let mut rock = [0.0; 3];
        assert!(wind.get_rock_angles(&mut rock));
        assert_ne!(out, rock);
        assert_eq!(out[1], oscillation_value(1, 3, 3.0, 3.0));
        assert_eq!(rock[1], oscillation_value(1, 3, 3.0, 30.0));
    }

    /// 0x00A563DF to 0x00A56409: counts that match at 0 copy nothing and answer true. A wind's count is never 0 (at
    /// least one leaf angle, `SetNumWindMatricesAndLeafAngles` 0x00A571F0), so an empty out array is one of another
    /// count and is refused.
    #[test]
    fn get_rustle_angles_with_no_angles_copies_nothing() {
        let parameters = WindParameters {
            leaf_angles: 0,
            ..WindParameters::text_defaults(&AreaWind::from_values(&[1.0, 0.0, 1.0, 0.0, 0.25, 1.0, 0.0, 2.0, 5.0]))
        };
        let wind = Wind::new(parameters, Vec3::new(0.0, 1.0, 0.0));
        let mut empty: [f32; 0] = [];
        assert!(!wind.get_rustle_angles(&mut empty));
        let mut one = [9.0];
        assert!(wind.get_rustle_angles(&mut one));
        assert_eq!(one, [0.0]);
    }

    /// 0x00A563D0 to 0x00A5640C only reads: the angles are as the last advance left them (0 before any), and asking
    /// twice gives the same.
    #[test]
    fn get_rustle_angles_gives_the_last_advances_angles() {
        let mut wind = rustling_wind();
        let mut out = [9.0; 3];
        assert!(wind.get_rustle_angles(&mut out));
        assert_eq!(out, [0.0; 3]);
        wind.advance(0.5, &mut no_rand, None);
        let mut first = [0.0; 3];
        let mut again = [1.0; 3];
        assert!(wind.get_rustle_angles(&mut first) && wind.get_rustle_angles(&mut again));
        assert_eq!(first, again);
        wind.advance(1.0, &mut no_rand, None);
        assert!(wind.get_rustle_angles(&mut again));
        assert_ne!(first, again);
        for (i, v) in again.iter().enumerate() {
            assert_eq!(*v, oscillation_value(i, 3, 6.0, 3.0), "angle {i}");
        }
    }

    /// A .wnd's root struct: floats (one for a float, three or four for a vector) and bytes by field id.
    #[derive(Default)]
    struct Wnd {
        floats: std::collections::HashMap<u32, Vec<f32>>,
        bytes: std::collections::HashMap<u32, u8>,
    }

    impl Wnd {
        fn with(mut self, id: u32, v: &[f32]) -> Self {
            self.floats.insert(id, v.to_vec());
            self
        }

        fn with_byte(mut self, id: u32, b: u8) -> Self {
            self.bytes.insert(id, b);
            self
        }
    }

    impl WndFields for Wnd {
        fn float(&self, id: u32) -> Option<f32> {
            self.floats.get(&id).map(|v| v[0])
        }
        fn byte(&self, id: u32) -> Option<u8> {
            self.bytes.get(&id).copied()
        }
        fn vector3(&self, id: u32) -> Option<Vec3> {
            self.floats.get(&id).map(|v| Vec3::new(v[0], v[1], v[2]))
        }
        fn vector4(&self, id: u32) -> Option<[f32; 4]> {
            self.floats.get(&id).map(|v| [v[0], v[1], v[2], v[3]])
        }
    }

    /// A file of 0x1D bytes headed `GFF V4.0`, the least `LoadWnd` takes.
    fn wnd_file() -> Vec<u8> {
        let mut data = b"GFF V4.0".to_vec();
        data.resize(0x1D, 0);
        data
    }

    /// Two created winds with `wnd` loaded into them.
    fn loaded(wnd: Wnd) -> Vec<Wind> {
        let mut winds = Wind::create(2);
        assert!(Wind::load_wnd(&mut winds, Some(&wnd_file()), |_| wnd));
        winds
    }

    /// `LoadWnd` 0x00A57680 (0x00A576D9): no resource answers false and the wind is as `Create` left it.
    #[test]
    fn load_wnd_without_a_resource_loads_nothing() {
        let mut winds = Wind::create(1);
        assert!(!Wind::load_wnd(&mut winds, None, |_| -> Wnd { panic!("read") }));
        assert_eq!(winds[0].parameters(), Wind::create(1)[0].parameters());
        assert_eq!(winds[0].strength_and_direction(), (0.0, Vec3::ZERO));
    }

    /// 0x00A5771E to 0x00A57732: more than 0x1C bytes headed `GFF ` then `V4.0`, or false and nothing read.
    #[test]
    fn load_wnd_takes_only_a_gff_v4_file_longer_than_its_header() {
        assert_eq!(
            (WND_MAGIC.to_le_bytes(), WND_VERSION.to_le_bytes()),
            (*b"GFF ", *b"V4.0")
        );
        let mut short = wnd_file();
        short.truncate(WND_HEADER_SIZE);
        let mut magic = wnd_file();
        magic[0] = b'X';
        let mut version = wnd_file();
        version[5] = b'3';
        for data in [short, magic, version] {
            let mut winds = Wind::create(1);
            assert!(!Wind::load_wnd(&mut winds, Some(&data), |_| -> Wnd { panic!("read") }));
            assert_eq!(winds[0].parameters(), Wind::create(1)[0].parameters());
            assert_eq!(winds[0].strength_and_direction(), (0.0, Vec3::ZERO));
        }
        let mut winds = Wind::create(1);
        assert!(Wind::load_wnd(&mut winds, Some(&wnd_file()), |_| Wnd::default()));
    }

    /// 0x00A577E6 and 0x00A57807: the strength and direction are set with `all`, the direction normalised twice (here
    /// and in `SetStrengthAndDirection` 0x00A56450), the strength clamped; absent, 0 and (1, 0, 0).
    #[test]
    fn load_wnd_sets_the_strength_and_direction_at_once() {
        let winds = loaded(
            Wnd::default()
                .with(WND_STRENGTH, &[0.5])
                .with(WND_DIRECTION, &[0.0, 3.0, 4.0]),
        );
        let twice = Vec3::new(0.0, 3.0, 4.0).normalized().normalized();
        assert_eq!(winds[0].strength_and_direction(), (0.5, twice));
        assert_eq!(winds[0].parameters().strength, 0.5);
        let winds = loaded(Wnd::default().with(WND_STRENGTH, &[2.0]));
        assert_eq!(winds[0].strength_and_direction(), (1.0, Vec3::new(1.0, 0.0, 0.0)));
        assert_eq!(winds[0].parameters().strength, 1.0);
        let winds = loaded(Wnd::default());
        assert_eq!(winds[0].strength_and_direction(), (0.0, Vec3::new(1.0, 0.0, 0.0)));
    }

    /// 0x00A57929 and `SetGustDurationMinMax` 0x00A55D40 (0x00A57940): the gusts' strength and duration, least and
    /// greatest as read, none reordered; absent, 0.
    #[test]
    fn load_wnd_reads_the_gusts_as_they_are() {
        let winds = loaded(
            Wnd::default()
                .with(WND_GUST_STRENGTH_MIN, &[0.7])
                .with(WND_GUST_STRENGTH_MAX, &[0.3])
                .with(WND_GUST_DURATION_MIN, &[2.0])
                .with(WND_GUST_DURATION_MAX, &[1.0]),
        );
        assert_eq!(winds[0].parameters().gust_strength, [0.7, 0.3]);
        assert_eq!(winds[0].parameters().gust_duration, [2.0, 1.0]);
        let winds = loaded(Wnd::default());
        let p = winds[0].parameters();
        assert_eq!((p.gust_strength, p.gust_duration), ([0.0; 2], [0.0; 2]));
    }

    /// 0x00A578D8 to 0x00A5794D: the gusts a minute (9.96 at 0x00B593F4 when absent) over the double 60 (0x00B03BF8).
    #[test]
    fn load_wnd_takes_the_gusts_a_minute_over_60() {
        let winds = loaded(Wnd::default().with(WND_GUST_FREQUENCY, &[30.0]));
        assert_eq!(winds[0].parameters().gust_frequency, 0.5);
        let winds = loaded(Wnd::default());
        assert_eq!((WND_GUST_FREQUENCY_DEFAULT, SECONDS_PER_MINUTE), (9.96, 60.0));
        let expected = (f64::from(WND_GUST_FREQUENCY_DEFAULT) / SECONDS_PER_MINUTE) as f32;
        assert_eq!(winds[0].parameters().gust_frequency, expected);
    }

    /// 0x00A579B0 and `SetNumWindMatricesAndLeafAngles` 0x00A571F0: signed bytes, 1 to 7 matrices and at least one leaf
    /// angle, the instance resized to default matrices and zero angles.
    #[test]
    fn load_wnd_sets_the_counts_from_signed_bytes() {
        let counts = |matrices: u8, leaves: u8| {
            let winds = loaded(
                Wnd::default()
                    .with_byte(WND_MATRICES, matrices)
                    .with_byte(WND_LEAF_ANGLES, leaves),
            );
            let p = winds[0].parameters();
            (p.matrices, p.leaf_angles)
        };
        assert_eq!(counts(3, 5), (3, 5));
        assert_eq!(counts(9, 20), (7, 20));
        assert_eq!(counts(200, 200), (1, 1), "200 is -56");
        assert_eq!(counts(0, 0), (1, 1));
        let winds = loaded(Wnd::default());
        assert_eq!(
            (winds[0].parameters().matrices, winds[0].parameters().leaf_angles),
            (1, 1)
        );
        // A wind that has advanced has its matrices and angles made anew.
        let mut winds = Wind::create(1);
        winds[0].advance(1.0, &mut no_rand, None);
        let wnd = Wnd::default().with_byte(WND_MATRICES, 2).with_byte(WND_LEAF_ANGLES, 3);
        assert!(Wind::load_wnd(&mut winds, Some(&wnd_file()), |_| wnd));
        assert_eq!(winds[0].get_wind_matrix(0), Some(&DEFAULT_MATRIX));
        assert_eq!(winds[0].get_wind_matrix(1), Some(&DEFAULT_MATRIX));
        assert!(winds[0].get_wind_matrix(2).is_none());
        let (mut rock, mut rustle) = ([9.0; 3], [9.0; 3]);
        assert!(winds[0].get_rock_angles(&mut rock) && winds[0].get_rustle_angles(&mut rustle));
        assert_eq!((rock, rustle), ([0.0; 3], [0.0; 3]));
    }

    /// `SetResponseAndLimit` 0x00A55CF0 (0x00A57A39) and `SetMaxBendAngle` 0x00A55D10 (0x00A57A7B): fields 0x5606,
    /// 0x5607 and 0x5608; absent, 0.
    #[test]
    fn load_wnd_reads_the_response_limit_and_bend() {
        let winds = loaded(
            Wnd::default()
                .with(WND_RESPONSE, &[0.5])
                .with(WND_LIMIT, &[0.25])
                .with(WND_MAX_BEND_ANGLE, &[20.0]),
        );
        let p = winds[0].parameters();
        assert_eq!((p.response, p.limit, p.max_bend_angle), (0.5, 0.25, 20.0));
        let winds = loaded(Wnd::default());
        let p = winds[0].parameters();
        assert_eq!((p.response, p.limit, p.max_bend_angle), (0.0, 0.0, 0.0));
    }

    /// 0x00A57AFA: the branch exponent is 0x5609 and the leaf exponent 0x560A, in that order; absent, 0.
    #[test]
    fn load_wnd_reads_the_branch_then_leaf_exponent() {
        let winds = loaded(
            Wnd::default()
                .with(WND_BRANCH_EXPONENT, &[3.0])
                .with(WND_LEAF_EXPONENT, &[5.0]),
        );
        let p = winds[0].parameters();
        assert_eq!((p.branch_exponent, p.leaf_exponent), (3.0, 5.0));
        let winds = loaded(Wnd::default());
        let p = winds[0].parameters();
        assert_eq!((p.branch_exponent, p.leaf_exponent), (0.0, 0.0));
    }

    /// 0x00A57B41 to 0x00A57CA6: each oscillation's vector4 is (low amplitude, low speed, high amplitude, high speed),
    /// the setters taking elements 0, 2, 1, 3; absent, (0, 0, 0, 1).
    #[test]
    fn load_wnd_reads_each_oscillation_in_order() {
        let winds = loaded(
            Wnd::default()
                .with(WND_BRANCH_X, &[1.0, 2.0, 3.0, 4.0])
                .with(WND_BRANCH_Y, &[5.0, 6.0, 7.0, 8.0])
                .with(WND_LEAF_ROCKING, &[9.0, 10.0, 11.0, 12.0])
                .with(WND_LEAF_RUSTLING, &[13.0, 14.0, 15.0, 16.0]),
        );
        let o = |la, ls, ha, hs| OscillationParameters {
            low_amplitude: la,
            low_speed: ls,
            high_amplitude: ha,
            high_speed: hs,
        };
        let p = winds[0].parameters();
        assert_eq!(p.branch_x, o(1.0, 2.0, 3.0, 4.0));
        assert_eq!(p.branch_y, o(5.0, 6.0, 7.0, 8.0));
        assert_eq!(p.leaf_rocking, o(9.0, 10.0, 11.0, 12.0));
        assert_eq!(p.leaf_rustling, o(13.0, 14.0, 15.0, 16.0));
        let winds = loaded(Wnd::default());
        let p = winds[0].parameters();
        for v in [p.branch_x, p.branch_y, p.leaf_rocking, p.leaf_rustling] {
            assert_eq!(v, o(0.0, 0.0, 0.0, 1.0));
        }
    }

    /// Every instance takes the file's values (`SetStrengthAndDirection` 0x00A56450 and
    /// `SetNumWindMatricesAndLeafAngles` 0x00A571F0 walk them all; the rest is the owner's, which all share).
    #[test]
    fn load_wnd_loads_every_instance() {
        let mut winds = Wind::create(5);
        let wnd = Wnd::default()
            .with(WND_STRENGTH, &[0.25])
            .with(WND_DIRECTION, &[0.0, 2.0, 0.0])
            .with(WND_RESPONSE, &[0.5])
            .with(WND_LEAF_RUSTLING, &[1.0, 2.0, 3.0, 4.0])
            .with_byte(WND_MATRICES, 4)
            .with_byte(WND_LEAF_ANGLES, 2);
        assert!(Wind::load_wnd(&mut winds, Some(&wnd_file()), |_| wnd));
        assert_eq!(winds.len(), 5);
        for wind in &winds {
            assert_eq!(wind.strength_and_direction(), (0.25, Vec3::new(0.0, 1.0, 0.0)));
            assert_eq!(wind.parameters(), winds[0].parameters());
            assert_eq!(wind.parameters().response, 0.5);
            assert_eq!(wind.parameters().leaf_rustling.high_speed, 4.0);
            assert!(wind.get_wind_matrix(3).is_some() && wind.get_wind_matrix(4).is_none());
            assert!(wind.get_rock_angles(&mut [0.0; 2]));
        }
    }

    /// 0x00A57807 before 0x00A579BA: the counts' resize leaves the smoothers the load set.
    #[test]
    fn load_wnd_keeps_the_strength_and_direction_through_the_resize() {
        let winds = loaded(
            Wnd::default()
                .with(WND_STRENGTH, &[0.5])
                .with(WND_DIRECTION, &[0.0, 0.0, 2.0])
                .with_byte(WND_MATRICES, 6)
                .with_byte(WND_LEAF_ANGLES, 8),
        );
        assert_eq!(winds[0].strength_and_direction(), (0.5, Vec3::new(0.0, 0.0, 1.0)));
        assert!(winds[0].get_wind_matrix(5).is_some());
    }

    /// `SetMatrixAndLeafAngleCounts` 0x00A56B10 frees the oscillations' values (+0x18, +0x24, +0x30, +0x3C), not their
    /// phases: a wind loaded again goes on from its phase, so a rocking of speed 1 and amplitude 1 is at phase 2 after
    /// a second before the load and a second after.
    #[test]
    fn load_wnd_again_keeps_the_oscillations_phases() {
        let wnd = || {
            Wnd::default()
                .with(WND_STRENGTH, &[0.5])
                .with(WND_LEAF_ROCKING, &[1.0, 1.0, 1.0, 1.0])
                .with_byte(WND_LEAF_ANGLES, 1)
        };
        let mut winds = Wind::create(1);
        assert!(Wind::load_wnd(&mut winds, Some(&wnd_file()), |_| wnd()));
        winds[0].advance(1.0, &mut no_rand, None);
        assert!(Wind::load_wnd(&mut winds, Some(&wnd_file()), |_| wnd()));
        let mut rock = [9.0];
        assert!(winds[0].get_rock_angles(&mut rock));
        assert_eq!(rock, [0.0], "the values are new");
        winds[0].advance(2.0, &mut no_rand, None);
        assert!(winds[0].get_rock_angles(&mut rock));
        assert_eq!(rock[0], oscillation_value(0, 1, 2.0, 1.0));
    }

    /// A wind loaded with `matrices` wind matrices and `leaves` leaf angles (bytes, as the .wnd gives them), its two
    /// leaf oscillations of amplitude 10 and speed 1 so an advance leaves their values off 0.
    fn counted(winds: &mut [Wind], matrices: u8, leaves: u8) {
        let wnd = Wnd::default()
            .with(WND_STRENGTH, &[0.5])
            .with(WND_LEAF_ROCKING, &[10.0, 1.0, 10.0, 1.0])
            .with(WND_LEAF_RUSTLING, &[10.0, 1.0, 10.0, 1.0])
            .with_byte(WND_MATRICES, matrices)
            .with_byte(WND_LEAF_ANGLES, leaves);
        assert!(Wind::load_wnd(winds, Some(&wnd_file()), |_| wnd));
    }

    /// `SetNumWindMatricesAndLeafAngles` 0x00A571F0 (0x00A571F4 to 0x00A5720A): the matrix count, signed, is 1 below 1
    /// (a byte of 128 is -128), [`MAX_WIND_MATRICES`] above it, kept between.
    #[test]
    fn set_num_wind_matrices_and_leaf_angles_holds_the_matrices_to_1_to_7() {
        for (byte, kept) in [
            (128_u8, 1),
            (0, 1),
            (1, 1),
            (6, 6),
            (7, MAX_WIND_MATRICES),
            (8, MAX_WIND_MATRICES),
            (127, 7),
        ] {
            let mut winds = Wind::create(1);
            counted(&mut winds, byte, 1);
            assert_eq!(winds[0].parameters().matrices, kept, "{byte}");
            assert_eq!(wind_matrix_count(&winds[0]), kept, "{byte}");
        }
    }

    /// 0x00A5720F to 0x00A57218: the leaf angle count is 1 below 1 and kept above, with no upper limit.
    #[test]
    fn set_num_wind_matrices_and_leaf_angles_gives_at_least_one_leaf_angle() {
        for (byte, kept) in [(255_u8, 1_usize), (0, 1), (1, 1), (8, 8), (127, 127)] {
            let mut winds = Wind::create(1);
            counted(&mut winds, 1, byte);
            assert_eq!(winds[0].parameters().leaf_angles, kept, "{byte}");
            assert!(winds[0].get_rock_angles(&mut vec![0.0; kept]), "{byte}");
        }
    }

    /// 0x00A57227 and 0x00A5722A: the held counts become the owner's (+0x2C, +0x30), the ones each advance then runs
    /// by: an advance after makes that many wind matrices and fills that many leaf angles.
    #[test]
    fn set_num_wind_matrices_and_leaf_angles_makes_the_counts_the_owners() {
        let mut winds = Wind::create(1);
        counted(&mut winds, 9, 0);
        let p = winds[0].parameters();
        assert_eq!((p.matrices, p.leaf_angles), (MAX_WIND_MATRICES, 1));
        winds[0].advance(1.0, &mut no_rand, Some(Vec3::new(1.0, 0.0, 0.0)));
        assert_eq!(wind_matrix_count(&winds[0]), MAX_WIND_MATRICES);
        let mut one = [0.0];
        assert!(winds[0].get_rock_angles(&mut one) && winds[0].get_rustle_angles(&mut one));
        assert_ne!(one, [0.0], "the one leaf angle advanced");
    }

    /// 0x00A5722F to 0x00A57260: every instance is resized (`SetMatrixAndLeafAngleCounts` 0x00A56B10), so all five of
    /// a world's wind end with the owner's counts and default matrices, an advanced one too.
    #[test]
    fn set_num_wind_matrices_and_leaf_angles_resizes_every_instance() {
        let mut winds = Wind::create(LOAD_WIND_INSTANCES);
        counted(&mut winds, 2, 2);
        winds[3].advance(1.0, &mut no_rand, None);
        counted(&mut winds, 4, 3);
        for (n, wind) in winds.iter().enumerate() {
            assert_eq!(
                (wind.parameters().matrices, wind.parameters().leaf_angles),
                (4, 3),
                "instance {n}"
            );
            assert_eq!(wind_matrix_count(wind), 4, "instance {n}");
            for i in 0..4 {
                assert_eq!(
                    wind.get_wind_matrix(i),
                    Some(&DEFAULT_MATRIX),
                    "instance {n} matrix {i}"
                );
            }
            let mut rock = [9.0; 3];
            assert!(wind.get_rock_angles(&mut rock), "instance {n}");
            assert_eq!(rock, [0.0; 3], "instance {n}");
        }
    }

    /// The wind matrices a wind has.
    fn wind_matrix_count(wind: &Wind) -> usize {
        (0..).take_while(|&i| wind.get_wind_matrix(i).is_some()).count()
    }

    /// `SetMatrixAndLeafAngleCounts` 0x00A56B10 (0x00A56B18 to 0x00A56B2B): below 1 matrix is 1, above
    /// [`MAX_WIND_MATRICES`] (7) is 7, between is kept; a byte of 255 is -1.
    #[test]
    fn set_matrix_and_leaf_angle_counts_holds_the_matrices_to_1_to_7() {
        assert_eq!(MAX_WIND_MATRICES, 7);
        for (byte, kept) in [(0, 1), (255, 1), (1, 1), (4, 4), (7, 7), (8, 7), (100, 7)] {
            let mut winds = Wind::create(1);
            counted(&mut winds, byte, 1);
            assert_eq!(wind_matrix_count(&winds[0]), kept, "{byte} matrices");
        }
    }

    /// 0x00A56B34 to 0x00A56B39: below 1 leaf angle is 1, and there is no upper limit.
    #[test]
    fn set_matrix_and_leaf_angle_counts_gives_at_least_one_leaf_angle() {
        for (byte, kept) in [(0_u8, 1_usize), (200, 1), (1, 1), (9, 9), (100, 100)] {
            let mut winds = Wind::create(1);
            counted(&mut winds, 1, byte);
            let mut out = vec![9.0; kept];
            assert!(winds[0].get_rock_angles(&mut out), "{byte} leaf angles");
            assert!(winds[0].get_rustle_angles(&mut out), "{byte} leaf angles");
            assert!(!winds[0].get_rock_angles(&mut vec![9.0; kept + 1]));
        }
    }

    /// 0x00A56B3E to 0x00A56B4E: the wind matrices are cleared then made anew, so even those an advance wrote, and
    /// those within the old count, are all the default matrix.
    #[test]
    fn set_matrix_and_leaf_angle_counts_makes_every_wind_matrix_anew() {
        let mut winds = Wind::create(1);
        counted(&mut winds, 3, 1);
        winds[0].advance(1.0, &mut no_rand, None);
        for i in 0..3 {
            assert_ne!(winds[0].get_wind_matrix(i), Some(&DEFAULT_MATRIX), "advanced {i}");
        }
        for (matrices, count) in [(3, 3), (2, 2), (5, 5)] {
            winds[0].advance(2.0, &mut no_rand, None);
            counted(&mut winds, matrices, 1);
            assert_eq!(wind_matrix_count(&winds[0]), count);
            for i in 0..count {
                assert_eq!(
                    winds[0].get_wind_matrix(i),
                    Some(&DEFAULT_MATRIX),
                    "{matrices}: matrix {i}"
                );
            }
        }
    }

    /// 0x00A56B8A, 0x00A56B92 and 0x00A56BAA: the leaf angle matrices are cleared then made anew at the leaf angle
    /// count, each the default matrix, whatever an advance with a camera direction made of them.
    #[test]
    fn set_matrix_and_leaf_angle_counts_makes_every_leaf_angle_matrix_anew() {
        let mut winds = Wind::create(1);
        counted(&mut winds, 7, 3);
        winds[0].advance(1.0, &mut no_rand, Some(Vec3::new(0.0, 1.0, 0.0)));
        for i in 0..3 {
            assert_ne!(winds[0].get_leaf_angle_matrix(i), Some(&DEFAULT_MATRIX), "advanced {i}");
        }
        counted(&mut winds, 7, 5);
        for i in 0..5 {
            assert_eq!(
                winds[0].get_leaf_angle_matrix(i),
                Some(&DEFAULT_MATRIX),
                "leaf matrix {i}"
            );
        }
        // Past the leaf angles, `GetLeafAngleMatrix` 0x00A563A0 answers its identity: there are 5, no more.
        assert_eq!(winds[0].get_leaf_angle_matrix(5), Some(&IDENTITY));
    }

    /// 0x00A56B53 to 0x00A56B71: the two branch oscillations' values are made anew at the matrix count, so a wind that
    /// grows from 1 matrix to 7 advances all 7 (each matrix takes its own branch values, `Advance` 0x00A56BC0).
    #[test]
    fn set_matrix_and_leaf_angle_counts_sizes_the_branch_values_to_the_matrices() {
        let mut winds = Wind::create(1);
        counted(&mut winds, 1, 1);
        winds[0].advance(1.0, &mut no_rand, None);
        counted(&mut winds, 7, 1);
        winds[0].advance(2.0, &mut no_rand, None);
        assert_eq!(wind_matrix_count(&winds[0]), 7);
        for i in 0..7 {
            assert_ne!(winds[0].get_wind_matrix(i), Some(&DEFAULT_MATRIX), "matrix {i}");
        }
    }

    /// 0x00A56B76 to 0x00A56BA2: the rocking and rustling values are made anew at the leaf angle count, every one 0,
    /// whatever an advance left in them.
    #[test]
    fn set_matrix_and_leaf_angle_counts_zeroes_the_leaf_values() {
        let mut winds = Wind::create(1);
        counted(&mut winds, 1, 2);
        winds[0].advance(1.0, &mut no_rand, None);
        let (mut rock, mut rustle) = ([0.0; 2], [0.0; 2]);
        assert!(winds[0].get_rock_angles(&mut rock) && winds[0].get_rustle_angles(&mut rustle));
        assert!(rock.iter().chain(&rustle).all(|v| *v != 0.0), "{rock:?} {rustle:?}");
        for leaves in [2, 4] {
            winds[0].advance(2.0, &mut no_rand, None);
            counted(&mut winds, 1, leaves);
            let (mut rock, mut rustle) = (vec![9.0; leaves.into()], vec![9.0; leaves.into()]);
            assert!(winds[0].get_rock_angles(&mut rock) && winds[0].get_rustle_angles(&mut rustle));
            assert!(
                rock.iter().chain(&rustle).all(|v| *v == 0.0),
                "{leaves}: {rock:?} {rustle:?}"
            );
        }
    }

    /// `CSpeedTreeWind::Create` 0x00A57610: exactly `count` instances (0x00A57564 to 0x00A575B4), none for 0
    /// (0x00A5756B).
    #[test]
    fn create_gives_count_instances() {
        assert!(Wind::create(0).is_empty());
        assert_eq!(Wind::create(1).len(), 1);
        assert_eq!(Wind::create(5).len(), 5);
    }

    /// What `LoadWind` 0x005C8830 loads for a name: [`LOAD_WIND_INSTANCES`] created, the file loaded into them.
    fn load_world_wind(name: &str, data: Option<Vec<u8>>, wnd: Wnd) -> Option<Vec<Wind>> {
        Wind::load_wind(name, |_| {
            let mut winds = Wind::create(LOAD_WIND_INSTANCES);
            Wind::load_wnd(&mut winds, data.as_deref(), |_| wnd).then_some(winds)
        })
    }

    /// 0x005C8833 to 0x005C883D, 0x005C88CE: an empty wind name gives no world wind, and nothing is loaded.
    #[test]
    fn load_wind_without_a_name_gives_no_wind_and_loads_nothing() {
        let wind: Option<Vec<Wind>> = Wind::load_wind("", |_| panic!("load"));
        assert!(wind.is_none());
    }

    /// 0x005C8890 to 0x005C88A7: a name gives the file's wind, loaded from that name.
    #[test]
    fn load_wind_with_a_name_gives_the_loaded_wind() {
        let mut asked = None;
        let wind = Wind::load_wind("lak200d_13380", |name| {
            asked = Some(name.to_owned());
            Some(7)
        });
        assert_eq!(wind, Some(7));
        assert_eq!(asked.as_deref(), Some("lak200d_13380"));
        let winds = load_world_wind("w", Some(wnd_file()), Wnd::default().with(WND_STRENGTH, &[0.5]))
            .expect("the world's wind");
        assert_eq!(winds[0].strength_and_direction().0, 0.5);
    }

    /// 0x005C8897 and 0x005C88B5: a file that is missing or not a GFF V4.0 .wnd gives no world wind.
    #[test]
    fn load_wind_whose_file_fails_gives_no_wind() {
        assert!(Wind::load_wind("w", |_| None::<u32>).is_none());
        assert!(load_world_wind("w", None, Wnd::default()).is_none());
        let mut bad = wnd_file();
        bad[0] = b'X';
        assert!(load_world_wind("w", Some(bad), Wnd::default()).is_none());
    }

    /// 0x005C887E: the world's wind is five instances, each with the file's values.
    #[test]
    fn load_wind_makes_five_instances_each_loaded() {
        assert_eq!(LOAD_WIND_INSTANCES, 5);
        let wnd = Wnd::default()
            .with(WND_STRENGTH, &[0.25])
            .with(WND_DIRECTION, &[0.0, 2.0, 0.0])
            .with(WND_RESPONSE, &[0.5]);
        let winds = load_world_wind("w", Some(wnd_file()), wnd).expect("the world's wind");
        assert_eq!(winds.len(), 5);
        for wind in &winds {
            assert_eq!(wind.strength_and_direction(), (0.25, Vec3::new(0.0, 1.0, 0.0)));
            assert_eq!(wind.parameters().response, 0.5);
        }
    }

    /// 0x005C8869 and 0x005C887B: a new area's load replaces the earlier wind; none of it is left, even when the new
    /// area has no wind or its file fails.
    #[test]
    fn load_wind_replaces_the_earlier_areas_wind() {
        let mut world = load_world_wind("a", Some(wnd_file()), Wnd::default().with(WND_STRENGTH, &[0.25]));
        assert!(world.is_some());
        world = load_world_wind("b", Some(wnd_file()), Wnd::default().with(WND_STRENGTH, &[0.75]));
        assert_eq!(world.as_ref().expect("b's wind")[0].strength_and_direction().0, 0.75);
        world = load_world_wind("c", None, Wnd::default());
        assert!(world.is_none());
        world = load_world_wind("a", Some(wnd_file()), Wnd::default());
        assert!(world.is_some());
        world = load_world_wind("", Some(wnd_file()), Wnd::default());
        assert!(world.is_none());
    }

    /// `SetNumWindMatricesAndLeafAngles(1, 1)` at 0x00A57558 and `SetMatrixAndLeafAngleCounts(1, 1)` at 0x00A573D0:
    /// each instance has one wind matrix, one rock angle and one rustle angle.
    #[test]
    fn create_sizes_each_instance_to_one_matrix_and_one_leaf_angle() {
        for wind in Wind::create(3) {
            assert!(wind.get_wind_matrix(0).is_some() && wind.get_wind_matrix(1).is_none());
            assert!(wind.get_leaf_angle_matrix(0).is_some() && wind.get_leaf_angle_matrix(1).is_none());
            assert!(wind.get_rock_angles(&mut [9.0]) && !wind.get_rock_angles(&mut [9.0; 2]));
            assert!(wind.get_rustle_angles(&mut [9.0]) && !wind.get_rustle_angles(&mut [9.0; 2]));
        }
    }

    /// `WindInstance::WindInstance` 0x00A572E0, and no `SetStrengthAndDirection`: each instance's smoothed strength is
    /// 0, its direction (0, 0, 0) and its elapsed time 0.
    #[test]
    fn create_leaves_each_instance_at_rest_with_zero_smoothers() {
        for wind in Wind::create(2) {
            assert_eq!(wind.strength_and_direction(), (0.0, Vec3::ZERO));
            assert_eq!(wind.get_elapsed_time(), 0.0);
        }
    }

    /// 0x00A574CA and 0x00A574D8: response 0.4 (0x00B169EC) and limit 0.01 (0x00AF7498). A first step is the
    /// response times the interval of the way (0.4 * 0.25 toward x = 1); a step that accelerates from a still last
    /// one is the limit times its interval (0.01 * 0.5 toward y = 1).
    #[test]
    fn create_smooths_at_response_0_4_and_limit_0_01() {
        assert_eq!((CONSTRUCTED_RESPONSE, CONSTRUCTED_LIMIT), (0.4, 0.01));
        let mut wind = Wind::create(1).remove(0);
        wind.set_strength_and_direction(1.0, Vec3::new(1.0, 0.0, 0.0), false);
        wind.advance(0.25, &mut no_rand, None);
        let first = (0.25 * f64::from(CONSTRUCTED_RESPONSE)) as f32;
        assert_eq!(wind.strength_and_direction().1, Vec3::new(first, 0.0, 0.0));
        wind.set_strength_and_direction(1.0, Vec3::new(0.0, 1.0, 0.0), false);
        wind.advance(0.75, &mut no_rand, None);
        let limited = (f64::from(CONSTRUCTED_LIMIT) * 0.5) as f32;
        assert_eq!(wind.strength_and_direction().1.y, limited);
    }

    /// 0x00A57508: the strength before gusts is 1 (+0x34), so an advance that draws no gust smooths the strength from
    /// 0 toward 1: 0.4 * 0.05 of the way.
    #[test]
    fn create_sets_the_strength_before_gusts_to_1() {
        let mut wind = Wind::create(1).remove(0);
        wind.advance(0.05, &mut no_rand, None);
        let step = (f64::from(0.05_f32) * f64::from(CONSTRUCTED_RESPONSE)) as f32;
        assert_eq!(wind.strength_and_direction().0, step);
    }

    /// 0x00A574E5 to 0x00A574FD: gusts of strength 0 to 1 (+0x10, +0x14) lasting 0 to 1 seconds (+0x18, +0x1C), 10 a
    /// second (0x00AE72F8). Over 0.05 seconds a draw below half the range starts one (two more draws) and one at half
    /// does not. At a strength of 0.25 the weakest gust adds nothing and the strongest 0.25 (the target 0.5, a tenth
    /// of the way over 0.25 seconds); the shortest ends as it starts and the longest a second after.
    #[test]
    fn create_gusts_from_0_to_1_for_0_to_1_seconds_at_10_a_second() {
        assert_eq!(CONSTRUCTED_TEN, 10.0);
        for (draw, draws) in [(16383, 3), (16384, 1)] {
            let mut wind = Wind::create(1).remove(0);
            let mut count = 0;
            wind.advance(
                0.05,
                &mut || {
                    count += 1;
                    draw
                },
                None,
            );
            assert_eq!(count, draws, "draw {draw}");
        }
        // The draws after the chance's: the gust's strength and its duration, both the least (0) or both the most.
        // Past a gust's end a draw of 32767 over a quarter second or more starts another (three draws).
        for (draw, target, draws_by_half, draws_by_end, draws_after) in [(0, 0.25_f32, 3, 3, 3), (32767, 0.5, 0, 0, 3)]
        {
            let mut wind = Wind::create(1).remove(0);
            wind.set_strength_and_direction(0.25, Vec3::new(1.0, 0.0, 0.0), true);
            let mut count = 0;
            wind.advance(
                0.25,
                &mut || {
                    count += 1;
                    if count == 1 { 0 } else { draw }
                },
                None,
            );
            assert_eq!(count, 3, "draw {draw}");
            let step = ((f64::from(target) - 0.25) * (0.25 * f64::from(CONSTRUCTED_RESPONSE))) as f32;
            assert_eq!(wind.strength_and_direction().0, 0.25 + step, "draw {draw}");
            // The gust's end: 0.25 for the shortest, 1.25 for the longest. No draw is made until the time is past it.
            let mut count = 0;
            for (time, draws) in [(0.5, draws_by_half), (1.25, draws_by_end), (1.5, draws_after)] {
                wind.advance(
                    time,
                    &mut || {
                        count += 1;
                        32767
                    },
                    None,
                );
                assert_eq!(count, draws, "draw {draw} at {time}");
            }
        }
    }

    /// 0x00A574BB and 0x00A57502 to 0x00A57505: max bend 35 (0x00AE7530), branch and leaf exponents 1. A wind of
    /// strength 0.25 along +y, no time passed (its oscillations still), bends 0.25^1 * 35 degrees about -x.
    #[test]
    fn create_bends_35_with_exponents_1() {
        assert_eq!(CONSTRUCTED_MAX_BEND_ANGLE, 35.0);
        let mut wind = Wind::create(1).remove(0);
        wind.set_strength_and_direction(0.25, Vec3::new(0.0, 1.0, 0.0), true);
        wind.advance(0.0, &mut no_rand, None);
        let want = rotate_axis(0.25 * CONSTRUCTED_MAX_BEND_ANGLE, -1.0, 0.0, 0.0);
        assert_eq!(wind.get_wind_matrix(0).unwrap(), &want);
    }

    /// `OscillationParameters::OscillationParameters` 0x00A55C80 for all four (0x00A57514 to 0x00A5752F): amplitude
    /// 10 (0x00AE72F8) to 4 (0x00ADEF1C), speed 0.01 (0x00AF7498) to 0.3 (0x00AF7614). After half a second a wind of
    /// no strength rocks, rustles and sways its branches at the low ones, and one of full strength rocks and rustles
    /// at the high ones.
    #[test]
    fn create_gives_every_oscillation_the_constructors() {
        assert_eq!((CONSTRUCTED_HIGH_AMPLITUDE, CONSTRUCTED_HIGH_SPEED), (4.0, 0.3));
        for (strength, amplitude, speed) in [
            (0.0, CONSTRUCTED_TEN, CONSTRUCTED_LIMIT),
            (1.0, CONSTRUCTED_HIGH_AMPLITUDE, CONSTRUCTED_HIGH_SPEED),
        ] {
            let mut wind = Wind::create(1).remove(0);
            wind.set_strength_and_direction(strength, Vec3::new(0.0, 1.0, 0.0), true);
            wind.advance(0.5, &mut no_rand, None);
            let phase = (f64::from(speed) * 0.5) as f32;
            let value = oscillation_value(0, 1, phase, amplitude);
            assert_ne!(value, 0.0);
            let (mut rock, mut rustle) = ([9.0], [9.0]);
            assert!(wind.get_rock_angles(&mut rock) && wind.get_rustle_angles(&mut rustle));
            assert_eq!((rock, rustle), ([value], [value]), "strength {strength}");
            if strength == 0.0 {
                // No bend: branch Y's value turns about -x, then branch X's about -y.
                let y = rotate_axis(value, -1.0, 0.0, 0.0);
                let x = rotate_axis(value, 0.0, -1.0, 0.0);
                let m = wind.get_wind_matrix(0).unwrap();
                for row in 0..3 {
                    for col in 0..3 {
                        let want: f32 = (0..3).map(|k| y[row * 4 + k] * x[k * 4 + col]).sum();
                        let got = m[row * 4 + col];
                        assert!((got - want).abs() < 1e-6, "element {row} {col}: {got} against {want}");
                    }
                }
            }
        }
    }

    /// `GetRockAngles` 0x00A56410: an out array of the rock count (+0x34) takes the rocking's values in order, and the
    /// answer is true. At full strength after half a second: amplitude 30, phase 3.
    #[test]
    fn get_rock_angles_copies_into_an_array_of_the_count() {
        let mut wind = rustling_wind();
        wind.advance(0.5, &mut no_rand, None);
        let mut out = [9.0; 3];
        assert!(wind.get_rock_angles(&mut out));
        for (i, v) in out.iter().enumerate() {
            assert_eq!(*v, oscillation_value(i, 3, 3.0, 30.0), "angle {i}");
        }
    }

    /// 0x00A56418 to 0x00A5641D: an out array of another count is refused (false) and left as it was.
    #[test]
    fn get_rock_angles_refuses_an_array_of_another_count() {
        let mut wind = rustling_wind();
        wind.advance(0.5, &mut no_rand, None);
        let mut short = [9.0; 2];
        assert!(!wind.get_rock_angles(&mut short));
        assert_eq!(short, [9.0; 2]);
        let mut long = [9.0; 4];
        assert!(!wind.get_rock_angles(&mut long));
        assert_eq!(long, [9.0; 4]);
    }

    /// The angles are the rocking's (+0x2C, from the leaf rocking at +0x70, 0x00A56E40), not the rustling's (+0x38).
    #[test]
    fn get_rock_angles_gives_the_rocking_not_the_rustling() {
        let mut wind = rustling_wind();
        wind.advance(0.5, &mut no_rand, None);
        let mut rock = [0.0; 3];
        let mut rustle = [0.0; 3];
        assert!(wind.get_rock_angles(&mut rock));
        assert!(wind.get_rustle_angles(&mut rustle));
        assert_ne!(rock, rustle);
        assert_eq!(rock[1], oscillation_value(1, 3, 3.0, 30.0));
        assert_eq!(rustle[1], oscillation_value(1, 3, 3.0, 3.0));
    }

    /// 0x00A5641F to 0x00A56449: counts that match at 0 copy nothing and answer true. A wind's count is never 0 (at
    /// least one leaf angle, `SetNumWindMatricesAndLeafAngles` 0x00A571F0), so an empty out array is one of another
    /// count and is refused.
    #[test]
    fn get_rock_angles_with_no_angles_copies_nothing() {
        let parameters = WindParameters {
            leaf_angles: 0,
            ..WindParameters::text_defaults(&AreaWind::from_values(&[1.0, 0.0, 1.0, 0.0, 0.25, 1.0, 0.0, 2.0, 5.0]))
        };
        let wind = Wind::new(parameters, Vec3::new(0.0, 1.0, 0.0));
        let mut empty: [f32; 0] = [];
        assert!(!wind.get_rock_angles(&mut empty));
        let mut one = [9.0];
        assert!(wind.get_rock_angles(&mut one));
        assert_eq!(one, [0.0]);
    }

    /// 0x00A56410 to 0x00A5644C only reads: the angles are as the last advance left them (0 before any), and asking
    /// twice gives the same.
    #[test]
    fn get_rock_angles_gives_the_last_advances_angles() {
        let mut wind = rustling_wind();
        let mut out = [9.0; 3];
        assert!(wind.get_rock_angles(&mut out));
        assert_eq!(out, [0.0; 3]);
        wind.advance(0.5, &mut no_rand, None);
        let mut first = [0.0; 3];
        let mut again = [1.0; 3];
        assert!(wind.get_rock_angles(&mut first) && wind.get_rock_angles(&mut again));
        assert_eq!(first, again);
        wind.advance(1.0, &mut no_rand, None);
        assert!(wind.get_rock_angles(&mut again));
        assert_ne!(first, again);
        for (i, v) in again.iter().enumerate() {
            assert_eq!(*v, oscillation_value(i, 3, 6.0, 30.0), "angle {i}");
        }
    }

    /// A wind of strength 1 blowing along x, its smoothers of the given response with no acceleration limit (so an
    /// advance of 1 second at response 1 takes each value to its target), gusts of 0 to 1 at the given frequency.
    fn settable_wind(response: f32, gust_frequency: f32) -> Wind {
        let area = AreaWind::from_values(&[1.0, 1.0, 0.0, 0.0, 0.0, 1.0, gust_frequency, 2.0, 5.0]);
        let parameters = WindParameters {
            response,
            limit: 0.0,
            ..WindParameters::text_defaults(&area)
        };
        Wind::new(parameters, area.direction)
    }

    /// `SetStrengthAndDirection` 0x00A56450, 0x00A56467 to 0x00A56487: above 1 is 1, below 0 is 0, between is kept,
    /// and a NaN (unordered, neither branch taken) is kept.
    #[test]
    fn set_strength_and_direction_clamps_the_strength_to_0_to_1() {
        let mut wind = settable_wind(1.0, 0.0);
        for (given, kept) in [(2.0, 1.0), (1.0, 1.0), (-0.5, 0.0), (0.0, 0.0), (0.3, 0.3)] {
            wind.set_strength_and_direction(given, Vec3::new(1.0, 0.0, 0.0), true);
            assert_eq!(wind.strength_and_direction().0, kept, "strength {given}");
        }
        wind.set_strength_and_direction(f32::NAN, Vec3::new(1.0, 0.0, 0.0), true);
        assert!(wind.strength_and_direction().0.is_nan());
    }

    /// 0x00A56490: the clamped strength is the wind's own (+0x34), the base `WindInstance::Advance` 0x00A56BC0 adds the
    /// gust to and scales the gust by: 0.25 with a full gust (max 1, `rand()` 32767) of 1 * 0.25 makes a target of 0.5,
    /// where the strength the wind was made with (1) would make 1.
    #[test]
    fn set_strength_and_direction_sets_the_strength_advance_builds_on() {
        let mut wind = settable_wind(1.0, 2.0);
        wind.set_strength_and_direction(0.25, Vec3::new(1.0, 0.0, 0.0), false);
        wind.advance(1.0, &mut no_rand, None);
        assert_eq!(wind.strength_and_direction().0, 0.5);
    }

    /// 0x00A56498, `Vector3::Normalized` 0x00451A30: the direction is made unit length (multiplied by the float
    /// reciprocal of its length), and one whose squared length is 1e-6 or less is (1, 0, 0), not zero.
    #[test]
    fn set_strength_and_direction_normalises_the_direction() {
        let mut wind = settable_wind(1.0, 0.0);
        wind.set_strength_and_direction(0.5, Vec3::new(3.0, 4.0, 0.0), true);
        let k = 1.0 / 5.0_f32;
        assert_eq!(wind.strength_and_direction().1, Vec3::new(k * 3.0, k * 4.0, 0.0));
        wind.set_strength_and_direction(0.5, Vec3::new(0.0, 0.0, -4.0), true);
        assert_eq!(wind.strength_and_direction().1, Vec3::new(0.0, 0.0, -1.0));
        wind.set_strength_and_direction(0.5, Vec3::new(0.0, 0.0, 0.0), true);
        assert_eq!(wind.strength_and_direction().1, Vec3::new(1.0, 0.0, 0.0));
        wind.set_strength_and_direction(0.5, Vec3::new(0.0, 5e-4, 0.0), true);
        assert_eq!(
            wind.strength_and_direction().1,
            Vec3::new(1.0, 0.0, 0.0),
            "squared length 2.5e-7"
        );
    }

    /// `LoadWnd` 0x00A57680 sets a new wind with `all` (0x00A57807): a wind made with a zero direction and a strength
    /// above 1 is at strength 1 along (1, 0, 0) at once.
    #[test]
    fn a_new_wind_has_its_strength_and_direction_set_with_all() {
        let area = AreaWind::from_values(&[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 2.0, 5.0]);
        let parameters = WindParameters {
            strength: 2.0,
            ..WindParameters::text_defaults(&area)
        };
        let wind = Wind::new(parameters, Vec3::ZERO);
        assert_eq!(wind.strength_and_direction(), (1.0, Vec3::new(1.0, 0.0, 0.0)));
    }

    /// 0x00A5666D to 0x00A5667C: with `all` or without, the smoothers' targets (+0x44, +0x54, +0x64, +0x74) take the
    /// strength and unit direction, so an advance that takes each value to its target lands on them.
    #[test]
    fn set_strength_and_direction_sets_the_targets_with_all_or_without() {
        for all in [false, true] {
            let mut wind = settable_wind(1.0, 0.0);
            wind.set_strength_and_direction(0.5, Vec3::new(0.0, 2.0, 0.0), all);
            wind.advance(1.0, &mut no_rand, None);
            assert_eq!(
                wind.strength_and_direction(),
                (0.5, Vec3::new(0.0, 1.0, 0.0)),
                "all {all}"
            );
        }
    }

    /// 0x00A56681 to 0x00A56692: with `all` the smoothers' values (+0x48, +0x58, +0x68, +0x78) take them too, so the
    /// wind gives them at once, and an advance toward the same targets keeps them.
    #[test]
    fn set_strength_and_direction_with_all_sets_the_values_at_once() {
        let mut wind = settable_wind(0.5, 0.0);
        wind.set_strength_and_direction(0.5, Vec3::new(0.0, 0.0, 3.0), true);
        assert_eq!(wind.strength_and_direction(), (0.5, Vec3::new(0.0, 0.0, 1.0)));
        wind.advance(1.0, &mut no_rand, None);
        assert_eq!(wind.strength_and_direction(), (0.5, Vec3::new(0.0, 0.0, 1.0)));
    }

    /// JZ at 0x00A5667F: without `all` the values stay as they were, and an advance at response 0.5 moves them half
    /// way to the new targets.
    #[test]
    fn set_strength_and_direction_without_all_leaves_the_values_to_follow() {
        let mut wind = settable_wind(0.5, 0.0);
        wind.set_strength_and_direction(0.5, Vec3::new(0.0, 1.0, 0.0), false);
        assert_eq!(wind.strength_and_direction(), (1.0, Vec3::new(1.0, 0.0, 0.0)));
        wind.advance(1.0, &mut no_rand, None);
        assert_eq!(wind.strength_and_direction(), (0.75, Vec3::new(0.5, 0.5, 0.0)));
    }

    /// 0x00A56450 to 0x00A566B2 writes only the strength and the smoothers: the phase accumulator, the wind matrices and
    /// the leaf angles are as the last advance left them.
    #[test]
    fn set_strength_and_direction_leaves_the_rest_of_the_wind() {
        let mut wind = settable_wind(0.5, 0.0);
        wind.advance(0.5, &mut no_rand, None);
        wind.advance(1.0, &mut no_rand, None);
        let elapsed = wind.get_elapsed_time();
        let matrix = *wind.get_wind_matrix(0).unwrap();
        let mut rock = [0.0; 8];
        assert!(wind.get_rock_angles(&mut rock));
        wind.set_strength_and_direction(0.1, Vec3::new(0.0, 1.0, 0.0), true);
        assert_eq!(wind.get_elapsed_time(), elapsed);
        assert_eq!(*wind.get_wind_matrix(0).unwrap(), matrix);
        let mut after = [0.0; 8];
        assert!(wind.get_rock_angles(&mut after));
        assert_eq!(after, rock);
    }

    /// `WindInstance::WindInstance` 0x00A572E0, 0x00A57308 to 0x00A5731A: the time of the last advance, the gust and
    /// its end are 0, so the first advance's interval is its whole time (the phase 6 * 0.5 = 3 at full strength) and a
    /// gust may begin at once (three draws: the chance, its strength and its duration).
    #[test]
    fn a_new_wind_starts_at_time_0_with_no_gust() {
        let mut wind = rustling_wind();
        wind.advance(0.5, &mut no_rand, None);
        let mut out = [0.0; 3];
        assert!(wind.get_rock_angles(&mut out));
        for (i, v) in out.iter().enumerate() {
            assert_eq!(*v, oscillation_value(i, 3, 3.0, 30.0), "angle {i}");
        }
        let mut wind = settable_wind(1.0, 2.0);
        wind.set_strength_and_direction(0.25, Vec3::new(1.0, 0.0, 0.0), true);
        let mut draws = 0;
        wind.advance(
            1.0,
            &mut || {
                draws += 1;
                32767
            },
            None,
        );
        assert_eq!(draws, 3);
        assert_eq!(wind.strength_and_direction().0, 0.5, "0.25 and a full gust of 0.25");
    }

    /// 0x00A57322 to 0x00A57361: the oscillations' phases are 0, so the first fill's phase is speed * interval alone,
    /// for the rustling as for the rocking.
    #[test]
    fn a_new_winds_oscillations_start_at_phase_0() {
        let mut wind = rustling_wind();
        let (mut rock, mut rustle) = ([9.0; 3], [9.0; 3]);
        assert!(wind.get_rock_angles(&mut rock) && wind.get_rustle_angles(&mut rustle));
        assert_eq!((rock, rustle), ([0.0; 3], [0.0; 3]));
        wind.advance(0.25, &mut no_rand, None);
        assert!(wind.get_rock_angles(&mut rock) && wind.get_rustle_angles(&mut rustle));
        for i in 0..3 {
            assert_eq!(rock[i], oscillation_value(i, 3, 1.5, 30.0), "rock {i}");
            assert_eq!(rustle[i], oscillation_value(i, 3, 1.5, 3.0), "rustle {i}");
        }
    }

    /// 0x00A57379 to 0x00A57391 (`VectorUA4f::VectorUA4f` 0x0095BA40): the smoothers' last step and interval are 0, so
    /// the first step is the plain one even where the acceleration limit would cut it: response 0.5 over 1 second
    /// goes half way, with a limit of 0.01.
    #[test]
    fn a_new_winds_first_smoothed_step_is_not_limited() {
        let area = AreaWind::from_values(&[1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 2.0, 5.0]);
        let parameters = WindParameters {
            response: 0.5,
            limit: 0.01,
            ..WindParameters::text_defaults(&area)
        };
        let mut wind = Wind::new(parameters, area.direction);
        wind.set_strength_and_direction(0.5, Vec3::new(0.0, 1.0, 0.0), false);
        wind.advance(1.0, &mut no_rand, None);
        assert_eq!(wind.strength_and_direction(), (0.75, Vec3::new(0.5, 0.5, 0.0)));
    }

    /// 0x00A573C1: the phase accumulator (+0x98) is 0, so the first advance's (a second at strength 1: 40, 0x00A57114
    /// to 0x00A57138) is all it holds.
    #[test]
    fn a_new_winds_phase_accumulator_is_0() {
        let mut wind = settable_wind(1.0, 0.0);
        assert_eq!(wind.get_elapsed_time(), 0.0);
        wind.advance(1.0, &mut no_rand, None);
        assert_eq!(wind.get_elapsed_time(), PHASE_RATE);
    }

    /// 0x00A573D0, `SetMatrixAndLeafAngleCounts` 0x00A56B10 with `Matrix4x4fArray::Resize` 0x00A567F0: every wind and
    /// leaf angle matrix is new, `Matrix4x4f::Matrix4x4f` 0x00A55F00's diag(1, 1, 1.1, 1), not the identity; an advance
    /// writes the wind matrices, and the leaf angle matrices only with a camera direction.
    #[test]
    fn a_new_winds_matrices_are_the_default_matrix() {
        assert_eq!(DEFAULT_MATRIX[10], LEAF_MATRIX_SCALE);
        assert_ne!(DEFAULT_MATRIX, IDENTITY);
        // Six wind matrices and three leaf angles.
        let mut wind = rustling_wind();
        for i in 0..6 {
            assert_eq!(wind.get_wind_matrix(i), Some(&DEFAULT_MATRIX), "wind matrix {i}");
        }
        for i in 0..3 {
            assert_eq!(wind.get_leaf_angle_matrix(i), Some(&DEFAULT_MATRIX), "leaf matrix {i}");
        }
        wind.advance(0.5, &mut no_rand, None);
        for i in 0..6 {
            assert_ne!(wind.get_wind_matrix(i), Some(&DEFAULT_MATRIX), "wind matrix {i}");
        }
        for i in 0..3 {
            assert_eq!(wind.get_leaf_angle_matrix(i), Some(&DEFAULT_MATRIX), "leaf matrix {i}");
        }
    }

    /// `SetMatrixAndLeafAngleCounts` 0x00A56B10 (0x00A56B18 to 0x00A56B39): the counts are 1 to 7 wind matrices and
    /// at least one leaf angle, each matrix the default one.
    #[test]
    fn a_new_wind_has_1_to_7_matrices_and_at_least_one_leaf_angle() {
        let area = AreaWind::from_values(&[1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 2.0, 5.0]);
        for (matrices, kept) in [(0, 1), (1, 1), (7, 7), (9, 7)] {
            let parameters = WindParameters {
                matrices,
                leaf_angles: 0,
                ..WindParameters::text_defaults(&area)
            };
            let wind = Wind::new(parameters, area.direction);
            assert_eq!(
                wind.get_wind_matrix(kept - 1),
                Some(&DEFAULT_MATRIX),
                "{matrices} matrices"
            );
            assert!(wind.get_wind_matrix(kept).is_none(), "{matrices} matrices");
            let mut one = [9.0];
            assert!(wind.get_rock_angles(&mut one) && wind.get_rustle_angles(&mut one));
        }
    }

    /// 0x00A5731D: the instance keeps its owner, whose parameters each advance reads: the same wind with a gust
    /// frequency of 0 draws once and keeps its strength, with 2 draws three times and gusts.
    #[test]
    fn a_new_wind_advances_by_its_owners_parameters() {
        for (frequency, draws_made, strength) in [(0.0, 1, 0.25), (2.0, 3, 0.5)] {
            let mut wind = settable_wind(1.0, frequency);
            wind.set_strength_and_direction(0.25, Vec3::new(1.0, 0.0, 0.0), true);
            let mut draws = 0;
            wind.advance(
                1.0,
                &mut || {
                    draws += 1;
                    32767
                },
                None,
            );
            assert_eq!(
                (draws, wind.strength_and_direction().0),
                (draws_made, strength),
                "frequency {frequency}"
            );
        }
    }

    /// `WindInstance::Advance` 0x00A56BC0 fills the leaf rocking with the interval and the strength raised to the leaf
    /// exponent: at full strength the high amplitude and speed, one value for each leaf angle.
    #[test]
    fn advance_fills_the_rocking_by_the_interval_and_the_leaf_strength() {
        let area = AreaWind::from_values(&[1.0, 0.0, 1.0, 0.0, 0.25, 1.0, 0.0, 2.0, 5.0]);
        let parameters = WindParameters {
            leaf_rocking: OSCILLATION,
            ..WindParameters::text_defaults(&area)
        };
        let leaves = parameters.leaf_angles;
        let mut wind = Wind::new(parameters, area.direction);
        wind.advance(0.5, &mut no_rand, None);
        let mut rock = vec![0.0; leaves];
        assert!(wind.get_rock_angles(&mut rock));
        for (i, v) in rock.iter().enumerate() {
            assert_eq!(*v, oscillation_value(i, leaves, 3.0, 3.0), "leaf {i}");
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

    /// A wind of `strength` along +x that follows its targets in one second (response 1, no limit), with no gusts,
    /// no bend and still oscillations, `change` made to its parameters first.
    fn plain_wind(strength: f32, change: impl FnOnce(&mut WindParameters)) -> Wind {
        let area = AreaWind::from_values(&[strength, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0]);
        let still = OscillationParameters::new(0.0, 0.0, 0.0, 0.0);
        let mut parameters = WindParameters {
            response: 1.0,
            limit: 0.0,
            max_bend_angle: 0.0,
            branch_x: still,
            branch_y: still,
            leaf_rocking: still,
            leaf_rustling: still,
            ..WindParameters::text_defaults(&area)
        };
        change(&mut parameters);
        Wind::new(parameters, area.direction)
    }

    /// The sine and cosine of the wind's angle as `Advance` takes them (0x00A56E84 to 0x00A56EBD): `atan2(x, y)` of
    /// the floats cut to a float, then its sine and cosine each cut to a float.
    fn wind_angle_sin_cos(x: f32, y: f32) -> (f32, f32) {
        let (s, c) = f64::from(f64::from(x).atan2(f64::from(y)) as f32).sin_cos();
        (s as f32, c as f32)
    }

    /// The draws an advance to `time` makes, each answering `draw(n)` for the n-th (from 0).
    fn draws_at(wind: &mut Wind, time: f32, camera: Option<Vec3>, draw: impl Fn(u32) -> u32) -> u32 {
        let mut count = 0;
        wind.advance(
            time,
            &mut || {
                count += 1;
                draw(count - 1)
            },
            camera,
        );
        count
    }

    /// `CSpeedTreeWind::Advance` 0x00A57270 (0x00A57286 to 0x00A572C1): every instance is advanced once, to the same
    /// time with the same camera direction: three instances alike end alike, each as one advanced alone.
    #[test]
    fn speedtree_wind_advance_advances_every_instance_with_the_same_arguments() {
        let make = || {
            plain_wind(0.5, |p| {
                p.leaf_angles = 2;
                p.leaf_rocking = OSCILLATION;
                p.branch_y = OSCILLATION;
            })
        };
        let camera = Vec3::new(0.0, 0.6, 0.8);
        let mut winds = vec![make(), make(), make()];
        let mut last = 0.0;
        Wind::update(Some(&mut winds), &mut last, 1.0, camera, &mut no_rand);
        let mut alone = make();
        alone.advance(1.0, &mut no_rand, Some(camera));
        for (n, wind) in winds.iter().enumerate() {
            assert_eq!(wind.get_wind_matrix(0), alone.get_wind_matrix(0), "instance {n}");
            assert_eq!(
                wind.get_leaf_angle_matrix(1),
                alone.get_leaf_angle_matrix(1),
                "instance {n}"
            );
            assert_eq!(wind.get_elapsed_time(), alone.get_elapsed_time(), "instance {n}");
        }
        assert_ne!(
            winds[0].get_leaf_angle_matrix(0),
            Some(&DEFAULT_MATRIX),
            "the camera reached each"
        );
    }

    /// 0x00A57286 to 0x00A572C1: the instances are advanced first to last from one `rand()` stream, so the first
    /// takes the first three draws (a gust of 0) and the second the next three (a full gust).
    #[test]
    fn speedtree_wind_advance_draws_for_the_instances_in_order_from_one_stream() {
        let make = || {
            plain_wind(0.25, |p| {
                p.gust_frequency = 1000.0;
                p.gust_strength = [0.0, 1.0];
                p.gust_duration = [5.0, 5.0];
            })
        };
        let mut winds = vec![make(), make()];
        let stream = [0, 0, 0, 0, 32767, 0];
        let mut count = 0;
        let mut last = 0.0;
        Wind::update(Some(&mut winds), &mut last, 1.0, Vec3::new(1.0, 0.0, 0.0), &mut || {
            count += 1;
            stream[count - 1]
        });
        assert_eq!(count, 6);
        assert_eq!(winds[0].strength_and_direction().0, 0.25, "no gust");
        assert_eq!(winds[1].strength_and_direction().0, 0.5, "a gust of 0.25");
    }

    /// 0x00A5727D to 0x00A5727F: a wind of no instances advances nothing and draws nothing.
    #[test]
    fn speedtree_wind_advance_of_no_instances_does_nothing() {
        let mut winds = Wind::create(0);
        let mut count = 0;
        let mut last = 0.0;
        Wind::update(Some(&mut winds), &mut last, 1.0, Vec3::new(1.0, 0.0, 0.0), &mut || {
            count += 1;
            0
        });
        assert_eq!(count, 0);
        assert!(winds.is_empty());
    }

    /// 0x00A56BD3 and 0x00A56BDC: the interval is the time less the last advance's, which the time becomes; a new
    /// wind's is 0. At a steady strength of 1 the phase takes 40 a second of it: 0.5 s, then 1.5 s, then none.
    #[test]
    fn advance_takes_the_interval_from_the_last_advance() {
        let mut wind = plain_wind(1.0, |_| {});
        wind.advance(0.5, &mut no_rand, None);
        assert_eq!(wind.get_elapsed_time(), 0.5 * PHASE_RATE);
        wind.advance(2.0, &mut no_rand, None);
        assert_eq!(wind.get_elapsed_time(), 2.0 * PHASE_RATE);
        wind.advance(2.0, &mut no_rand, None);
        assert_eq!(wind.get_elapsed_time(), 2.0 * PHASE_RATE);
    }

    /// 0x00A56BE2 to 0x00A56BE9: while the gust's end is not before the time no draw is made and the gust keeps its
    /// strength; one ending at 3 draws again only past 3. An end that is a NaN never ends.
    #[test]
    fn advance_draws_nothing_while_a_gust_runs() {
        let mut wind = plain_wind(0.25, |p| {
            p.gust_frequency = 1000.0;
            p.gust_strength = [0.5, 0.5];
            p.gust_duration = [2.0, 2.0];
        });
        assert_eq!(draws_at(&mut wind, 1.0, None, |_| 0), 3);
        assert_eq!(wind.strength_and_direction().0, 0.375, "0.25 and a gust of 0.5 * 0.25");
        assert_eq!(draws_at(&mut wind, 2.0, None, |_| 0), 0);
        assert_eq!(wind.strength_and_direction().0, 0.375, "the gust kept");
        assert_eq!(
            draws_at(&mut wind, 3.0, None, |_| 0),
            0,
            "an end at the time has not passed"
        );
        assert_eq!(draws_at(&mut wind, 3.5, None, |_| 0), 3);
        let mut wind = plain_wind(0.25, |p| {
            p.gust_frequency = 1000.0;
            p.gust_duration = [f32::NAN, f32::NAN];
        });
        assert_eq!(draws_at(&mut wind, 1.0, None, |_| 0), 3);
        assert_eq!(draws_at(&mut wind, 2.0, None, |_| 0), 0);
        assert_eq!(draws_at(&mut wind, 100.0, None, |_| 0), 0);
    }

    /// 0x00A56BEF to 0x00A56C02: past the gust one draw is made whatever the frequency, 0 too; with 0 no gust starts.
    /// A draw at the chance itself starts none (below, not at: 0x00A56C15).
    #[test]
    fn advance_draws_once_past_a_gust_whatever_the_frequency() {
        let mut wind = plain_wind(0.25, |_| {});
        assert_eq!(draws_at(&mut wind, 1.0, None, |_| 0), 1);
        assert_eq!(draws_at(&mut wind, 2.0, None, |_| 0), 1);
        assert_eq!(wind.strength_and_direction().0, 0.25);
        let mut wind = plain_wind(0.25, |p| p.gust_frequency = 1.0);
        assert_eq!(draws_at(&mut wind, 1.0, None, |_| 32767), 1, "1 is not below 1 * 1");
        let mut wind = plain_wind(0.25, |p| p.gust_frequency = 1.0);
        assert_eq!(draws_at(&mut wind, 1.0, None, |_| 32766), 3);
    }

    /// 0x00A56BF7 to 0x00A56C15: the chance is the frequency times the interval kept as a double (FSTP double at
    /// 0x00A56BFE), not cut to a float: a draw just under that product starts a gust though the float product is at
    /// or below it.
    #[test]
    fn advance_compares_the_draw_with_the_double_chance() {
        let found = (1..200_u32)
            .flat_map(|d| [3.0_f32, 5.0, 7.0, 11.0].map(move |dt| (d, dt)))
            .find_map(|(d, dt)| {
                let r = f64::from(d) / 32767.0;
                let start = ((r / f64::from(dt)) as f32).to_bits();
                (start.saturating_sub(4)..start + 64)
                    .map(f32::from_bits)
                    .find(|&f| f64::from(f) * f64::from(dt) > r && f64::from(f * dt) <= r)
                    .map(|f| (d, dt, f))
            });
        let (d, dt, f) = found.expect("a frequency whose float product falls to the draw");
        let mut wind = plain_wind(0.25, |p| p.gust_frequency = f);
        assert_eq!(
            draws_at(&mut wind, dt, None, |n| if n == 0 { d } else { 0 }),
            3,
            "draw {d} at {f} over {dt}"
        );
    }

    /// 0x00A56C20 to 0x00A56C83: a gust's strength is ((greatest - least) * r + least) * the strength and its end
    /// (longest - shortest) * r + shortest + the time, each r a draw over 32767 cut to a float.
    #[test]
    fn advance_draws_a_gusts_strength_and_end() {
        let mut wind = plain_wind(0.5, |p| {
            p.gust_frequency = 1000.0;
            p.gust_strength = [0.2, 0.6];
            p.gust_duration = [1.0, 3.0];
        });
        let draws = [0, 16383, 32767];
        assert_eq!(draws_at(&mut wind, 1.0, None, |n| draws[n as usize]), 3);
        let r = (16383.0 / 32767.0_f64) as f32;
        // The chain stays on the FPU and is cut to a float once, as the gust is stored (0x00A56C4A).
        let (least, greatest) = (f64::from(0.2_f32), f64::from(0.6_f32));
        let gust = (((greatest - least) * f64::from(r) + least) * 0.5) as f32;
        assert_eq!(wind.strength_and_direction().0, 0.5 + gust);
        // The longest duration (r = 1): 2 + 1 + 1, the end 4.
        for time in [2.0, 3.0, 4.0] {
            assert_eq!(draws_at(&mut wind, time, None, |_| 32767), 0, "at {time}");
        }
        assert_eq!(
            draws_at(&mut wind, 4.5, None, |_| 32767),
            3,
            "past the end: the chance and a new gust"
        );
    }

    /// 0x00A56C86 to 0x00A56CBE: the strength's target is the strength and the gust, above 1 is 1 and below 0 is 0, a
    /// NaN kept. The wind follows its target in one step here.
    #[test]
    fn advance_clamps_the_strength_target_to_0_to_1() {
        for (strength, gust, want) in [(1.0, 1.0, 1.0), (0.5, -3.0, 0.0), (0.5, 0.5, 0.75)] {
            let mut wind = plain_wind(strength, |p| {
                p.gust_frequency = 1000.0;
                p.gust_strength = [gust, gust];
                p.gust_duration = [10.0, 10.0];
            });
            wind.advance(1.0, &mut no_rand, None);
            assert_eq!(wind.strength_and_direction().0, want, "{strength} and {gust}");
        }
        let mut wind = plain_wind(0.5, |p| {
            p.gust_frequency = 1000.0;
            p.gust_strength = [f32::NAN, f32::NAN];
        });
        wind.advance(1.0, &mut no_rand, None);
        assert!(wind.strength_and_direction().0.is_nan());
    }

    /// 0x00A56CD8 to 0x00A56D01: the strength smoother steps by the interval, response and limit, and its value is then
    /// held to 0 to 1, a NaN kept: a response of 2 overshoots to 2 (held at 1) or to -1 (held at 0).
    #[test]
    fn advance_clamps_the_smoothed_strength_to_0_to_1() {
        let x = Vec3::new(1.0, 0.0, 0.0);
        for (from, to, want) in [(0.0, 1.0, 1.0), (1.0, 0.0, 0.0)] {
            let mut wind = plain_wind(1.0, |p| p.response = 2.0);
            wind.set_strength_and_direction(from, x, true);
            wind.set_strength_and_direction(to, x, false);
            wind.advance(1.0, &mut no_rand, None);
            assert_eq!(wind.strength_and_direction().0, want, "{from} to {to}");
        }
        let mut wind = plain_wind(1.0, |p| p.response = f32::NAN);
        wind.set_strength_and_direction(0.0, x, true);
        wind.set_strength_and_direction(1.0, x, false);
        wind.advance(1.0, &mut no_rand, None);
        assert!(wind.strength_and_direction().0.is_nan());
    }

    /// 0x00A56D21, 0x00A56D44 and 0x00A56D67: the direction smoothers step toward their targets, which the advance
    /// leaves: half way from +x to +y in a second, then half the rest.
    #[test]
    fn advance_smooths_the_direction_toward_its_target() {
        let mut wind = plain_wind(1.0, |p| p.response = 0.5);
        wind.set_strength_and_direction(1.0, Vec3::new(0.0, 1.0, 0.0), false);
        wind.advance(1.0, &mut no_rand, None);
        assert_eq!(wind.strength_and_direction().1, Vec3::new(0.5, 0.5, 0.0));
        wind.advance(2.0, &mut no_rand, None);
        assert_eq!(wind.strength_and_direction().1, Vec3::new(0.25, 0.75, 0.0));
    }

    /// 0x00A56D72 to 0x00A56DFA: the bend is pow(strength, branch exponent) * the max bend angle * the length of the
    /// direction's values, here 0.25^2 * 40 * |(0.5, 0.5, 0)|, about (-cos a, sin a, 0) with a = atan2(x, y).
    #[test]
    fn advance_bends_by_the_branch_strength_and_the_directions_length() {
        let mut wind = plain_wind(0.25, |p| {
            p.response = 0.5;
            p.branch_exponent = 2.0;
            p.max_bend_angle = 40.0;
        });
        wind.set_strength_and_direction(0.25, Vec3::new(0.0, 1.0, 0.0), false);
        wind.advance(1.0, &mut no_rand, None);
        assert_eq!(wind.strength_and_direction(), (0.25, Vec3::new(0.5, 0.5, 0.0)));
        let length = (0.5_f32 * 0.5 + 0.5 * 0.5 + 0.0 * 0.0).sqrt();
        let bend = 0.25_f32.powf(2.0) * 40.0 * length;
        assert!((bend - 2.5 * 0.5_f32.sqrt()).abs() < 1e-6);
        let (sa, ca) = wind_angle_sin_cos(0.5, 0.5);
        let want = multiply_3x3(&rotate_axis(bend, -ca, sa, 0.0), &rotate_axis(0.0, -sa, -ca, 0.0));
        assert_eq!(wind.get_wind_matrix(0), Some(&want));
    }

    /// 0x00A56E0C to 0x00A56E71: the branch oscillations fill with pow(strength, branch exponent), the leaf ones with
    /// pow(strength, leaf exponent): at 0.25, exponents 2 and 0.5 give 0.0625 and 0.5, by the interval.
    #[test]
    fn advance_fills_the_branches_and_leaves_by_their_exponents() {
        let rustle = OscillationParameters::new(2.0, 1.0, 6.0, 3.0);
        let mut wind = plain_wind(0.25, |p| {
            p.matrices = 3;
            p.leaf_angles = 3;
            p.branch_exponent = 2.0;
            p.leaf_exponent = 0.5;
            p.branch_y = OSCILLATION;
            p.leaf_rocking = OSCILLATION;
            p.leaf_rustling = rustle;
        });
        wind.set_strength_and_direction(0.25, Vec3::new(0.0, 1.0, 0.0), true);
        wind.advance(0.5, &mut no_rand, None);
        let filled = |p: &OscillationParameters, t: f32| {
            let mut o = Oscillation::new(3);
            o.fill(p, 0.5, t);
            o.values
        };
        let (mut rock, mut rustling) = ([0.0; 3], [0.0; 3]);
        assert!(wind.get_rock_angles(&mut rock) && wind.get_rustle_angles(&mut rustling));
        assert_eq!(rock.to_vec(), filled(&OSCILLATION, 0.5));
        assert_eq!(rustling.to_vec(), filled(&rustle, 0.5));
        // Along +y the angle is 0: matrix m turns by branch Y value m about -x, the X turn (still) the identity.
        for (m, y) in filled(&OSCILLATION, 0.0625).into_iter().enumerate() {
            let want = multiply_3x3(&rotate_axis(y, -1.0, 0.0, 0.0), &rotate_axis(0.0, -0.0, -1.0, 0.0));
            assert_eq!(wind.get_wind_matrix(m), Some(&want), "matrix {m}");
        }
    }

    /// 0x00A56E84 to 0x00A56FE9: wind matrix m is RotateAxis(branch Y m + bend, -cos a, sin a, 0) times (Multiply3x3)
    /// RotateAxis(branch X m, -sin a, -cos a, 0), a = atan2(x, y) of the direction's values; the other order differs.
    #[test]
    fn advance_makes_each_wind_matrix_of_its_two_turns() {
        let sway = OscillationParameters::new(5.0, 2.0, 5.0, 2.0);
        let mut wind = plain_wind(1.0, |p| {
            p.matrices = 2;
            p.max_bend_angle = 10.0;
            p.branch_x = OSCILLATION;
            p.branch_y = sway;
        });
        wind.set_strength_and_direction(1.0, Vec3::new(3.0, 4.0, 0.0), true);
        wind.advance(0.5, &mut no_rand, None);
        let Vec3 { x, y, z } = wind.strength_and_direction().1;
        // The squares summed on the FPU, z's to x's and y's, a float before the root (0x00A56DB6).
        let (xd, yd, zd) = (f64::from(x), f64::from(y), f64::from(z));
        let length = ((zd * zd + (xd * xd + yd * yd)) as f32).sqrt();
        let bend = (f64::from(length) * 10.0) as f32;
        let (sa, ca) = wind_angle_sin_cos(x, y);
        let filled = |p: &OscillationParameters| {
            let mut o = Oscillation::new(2);
            o.fill(p, 0.5, 1.0);
            o.values
        };
        let (bx, by) = (filled(&OSCILLATION), filled(&sway));
        for m in 0..2 {
            let first = rotate_axis(by[m] + bend, -ca, sa, 0.0);
            let second = rotate_axis(bx[m], -sa, -ca, 0.0);
            let got = wind.get_wind_matrix(m).copied();
            assert_eq!(got, Some(multiply_3x3(&first, &second)), "matrix {m}");
            assert_ne!(got, Some(multiply_3x3(&second, &first)), "matrix {m}");
        }
    }

    /// 0x00A56FFF to 0x00A570FF: given a camera direction each leaf angle matrix is diag(1, 1, 1.1, 1) turned by
    /// RotateZ(azimuth atan2(y, x)), RotateY(-asin(z)), both in degrees, then RotateZ(its rustle) and RotateX(its rock).
    #[test]
    fn advance_turns_each_leaf_matrix_toward_the_camera_then_by_its_angles() {
        let mut wind = plain_wind(1.0, |p| {
            p.leaf_angles = 2;
            p.leaf_rocking = OSCILLATION;
            p.leaf_rustling = OscillationParameters::new(7.0, 1.0, 7.0, 1.0);
        });
        let camera = Vec3::new(0.0, 0.6, 0.8);
        wind.advance(0.5, &mut no_rand, Some(camera));
        let (mut rock, mut rustle) = ([0.0; 2], [0.0; 2]);
        assert!(wind.get_rock_angles(&mut rock) && wind.get_rustle_angles(&mut rustle));
        assert!(rock.iter().chain(&rustle).all(|v| *v != 0.0));
        // `_CIatan2` and `_CIasin` of the floats, each a float (0x00A57010, 0x00A5702A) before the double 57.29578.
        let azimuth = (f64::from(f64::from(0.6_f32).atan2(0.0) as f32) * DEGREES_PER_RADIAN) as f32;
        let elevation = -((f64::from(f64::from(0.8_f32).asin() as f32) * DEGREES_PER_RADIAN) as f32);
        for i in 0..2 {
            let m = rotate_z(&DEFAULT_MATRIX, azimuth);
            let m = rotate_y(&m, elevation);
            let m = rotate_z(&m, rustle[i]);
            let want = rotate_x(&m, rock[i]);
            assert_eq!(wind.get_leaf_angle_matrix(i), Some(&want), "leaf {i}");
        }
    }

    /// 0x00A56FF9: with no camera direction the leaf angle matrices are as the last advance with one left them,
    /// though the leaves' angles have moved on.
    #[test]
    fn advance_without_a_camera_leaves_the_leaf_matrices() {
        let mut wind = plain_wind(1.0, |p| {
            p.leaf_angles = 2;
            p.leaf_rocking = OSCILLATION;
        });
        wind.advance(0.5, &mut no_rand, Some(Vec3::new(0.0, 1.0, 0.0)));
        let before: Vec<_> = (0..2).map(|i| *wind.get_leaf_angle_matrix(i).unwrap()).collect();
        let mut rock = [0.0; 2];
        assert!(wind.get_rock_angles(&mut rock));
        wind.advance(1.0, &mut no_rand, None);
        let mut moved = [0.0; 2];
        assert!(wind.get_rock_angles(&mut moved));
        assert_ne!(rock, moved);
        for (i, m) in before.iter().enumerate() {
            assert_eq!(wind.get_leaf_angle_matrix(i), Some(m), "leaf {i}");
        }
    }

    /// 0x00A57114 to 0x00A57138: the phase accumulator takes the strength smoother's value as held to 0 to 1 (+0x48),
    /// times `s_phaseRate` (40, 0x00C1CDEC), times the interval: 0.25 over half a second is 5, then a second 10 more;
    /// a strength that overshoots to 2 counts as 1.
    #[test]
    fn advance_accumulates_the_phase_by_the_strength_value() {
        assert_eq!(PHASE_RATE, 40.0);
        let mut wind = plain_wind(0.25, |_| {});
        wind.advance(0.5, &mut no_rand, None);
        assert_eq!(wind.get_elapsed_time(), 5.0);
        wind.advance(1.5, &mut no_rand, None);
        assert_eq!(wind.get_elapsed_time(), 15.0);
        let mut wind = plain_wind(1.0, |p| p.response = 2.0);
        wind.set_strength_and_direction(0.0, Vec3::new(1.0, 0.0, 0.0), true);
        wind.set_strength_and_direction(1.0, Vec3::new(1.0, 0.0, 0.0), false);
        wind.advance(1.0, &mut no_rand, None);
        assert_eq!(wind.get_elapsed_time(), PHASE_RATE);
    }

    /// A full strength wind along +y whose branches sway only about the bend's axis: matrix m is
    /// `RotateAxis(bend + branch_y[m], -1, 0, 0)` (the X sway still, its rotation the identity).
    fn swaying_wind() -> (Wind, OscillationParameters) {
        let area = AreaWind::from_values(&[1.0, 0.0, 1.0, 0.0, 0.25, 1.0, 0.0, 2.0, 5.0]);
        let sway = OscillationParameters {
            low_amplitude: 4.0,
            high_amplitude: 4.0,
            low_speed: 1.0,
            high_speed: 1.0,
        };
        let parameters = WindParameters {
            branch_x: OscillationParameters {
                low_amplitude: 0.0,
                high_amplitude: 0.0,
                ..sway
            },
            branch_y: sway,
            ..WindParameters::text_defaults(&area)
        };
        (Wind::new(parameters, area.direction), sway)
    }

    /// `GetWindMatrix` 0x00A56380: below the count (+0x8C), the matrix at that index (+0x88 + index * 64).
    #[test]
    fn get_wind_matrix_gives_the_matrix_at_the_index() {
        let (mut wind, sway) = swaying_wind();
        wind.advance(0.5, &mut no_rand, None);
        let mut branch_y = Oscillation::new(6);
        branch_y.fill(&sway, 0.5, 1.0);
        for (m, y) in branch_y.values.iter().enumerate() {
            let want = rotate_axis(35.0 + y, -1.0, 0.0, 0.0);
            assert_eq!(wind.get_wind_matrix(m), Some(&want), "matrix {m}");
        }
        assert_ne!(wind.get_wind_matrix(0), wind.get_wind_matrix(1));
    }

    /// 0x00A56384 to 0x00A5638C: an index at or past the count (compared unsigned) gives none; count - 1 is the last.
    #[test]
    fn get_wind_matrix_gives_none_at_or_past_the_count() {
        let (mut wind, _) = swaying_wind();
        wind.advance(0.5, &mut no_rand, None);
        assert!(wind.get_wind_matrix(5).is_some());
        assert!(wind.get_wind_matrix(6).is_none());
        assert!(wind.get_wind_matrix(7).is_none());
        assert!(wind.get_wind_matrix(usize::MAX).is_none());
    }

    /// 0x00A56380 to 0x00A56399 only reads: the matrix is the one stored, as the last advance left it (before any, as
    /// `Matrix4x4f::Matrix4x4f` 0x00A55F00 made it: diag(1, 1, 1.1, 1)), the same storage each call.
    #[test]
    fn get_wind_matrix_gives_the_stored_matrix() {
        let (mut wind, _) = swaying_wind();
        assert_eq!(wind.get_wind_matrix(2), Some(&DEFAULT_MATRIX));
        wind.advance(0.5, &mut no_rand, None);
        let first = *wind.get_wind_matrix(2).unwrap();
        assert_ne!(first, DEFAULT_MATRIX);
        assert!(std::ptr::eq(
            wind.get_wind_matrix(2).unwrap(),
            wind.get_wind_matrix(2).unwrap()
        ));
        assert_eq!(wind.get_wind_matrix(2), Some(&first));
        wind.advance(1.0, &mut no_rand, None);
        assert_ne!(wind.get_wind_matrix(2), Some(&first));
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

    /// The index of the instance `GetWindByFraction` picks, none when it picks none.
    fn picked(winds: &[Wind], fraction: f32) -> Option<usize> {
        let wind = Wind::get_wind_by_fraction(Some(winds), fraction)?;
        winds.iter().position(|w| std::ptr::eq(w, wind))
    }

    /// 0x0052D066: a world with no wind set (+0x4 null) picks no instance.
    #[test]
    fn get_wind_by_fraction_without_a_wind_picks_none() {
        assert!(Wind::get_wind_by_fraction(None, 0.5).is_none());
    }

    /// 0x0052D078: a wind with no instances (its count 0) picks none.
    #[test]
    fn get_wind_by_fraction_of_a_wind_without_instances_picks_none() {
        let winds = Wind::create(0);
        assert!(Wind::get_wind_by_fraction(Some(&winds), 0.5).is_none());
    }

    /// 0x0052D0A7 and 0x0052D0B4: count * (fraction - 1e-5) cut toward zero, not rounded.
    #[test]
    fn get_wind_by_fraction_cuts_the_index_toward_zero() {
        let winds = Wind::create(5);
        assert_eq!(picked(&winds, 0.5), Some(2));
        // 5 * 0.38999 = 1.94995: rounding would give 2.
        assert_eq!(picked(&winds, 0.39), Some(1));
        assert_eq!(picked(&winds, 0.99), Some(4));
    }

    /// The bias (0x00AF6EC8) takes 0 slightly below zero, which cuts to the first instance.
    #[test]
    fn get_wind_by_fraction_of_0_picks_the_first() {
        let winds = Wind::create(5);
        assert_eq!(picked(&winds, 0.0), Some(0));
    }

    /// The bias keeps a fraction of exactly 1 off the count: the last instance.
    #[test]
    fn get_wind_by_fraction_of_1_picks_the_last() {
        let winds = Wind::create(5);
        assert_eq!(picked(&winds, 1.0), Some(4));
        let winds = Wind::create(3);
        assert_eq!(picked(&winds, 1.0), Some(2));
    }

    /// An index of -1 or less is a huge unsigned low dword, past the count: `GetWindInstance` 0x00A566C0 answers its
    /// null default.
    #[test]
    fn get_wind_by_fraction_below_0_picks_none() {
        let winds = Wind::create(5);
        assert_eq!(picked(&winds, -0.5), None);
        assert_eq!(picked(&winds, -0.3), None);
    }

    /// 0x00A566CA: an index of the count or more picks none.
    #[test]
    fn get_wind_by_fraction_past_the_count_picks_none() {
        let winds = Wind::create(5);
        assert_eq!(picked(&winds, 1.5), None);
        assert_eq!(picked(&winds, 1.2), None);
    }

    /// FISTP's integer indefinite (0x8000_0000_0000_0000) for a NaN or a product no qword holds: low dword 0, the
    /// first instance.
    #[test]
    fn get_wind_by_fraction_beyond_a_qword_picks_the_first() {
        let winds = Wind::create(5);
        assert_eq!(picked(&winds, f32::NAN), Some(0));
        assert_eq!(picked(&winds, f32::INFINITY), Some(0));
        assert_eq!(picked(&winds, f32::NEG_INFINITY), Some(0));
        assert_eq!(picked(&winds, 1e30), Some(0));
    }

    /// The pick is the instance itself (`GetWindInstance`'s pointer): what it answers is what that instance was set to.
    #[test]
    fn get_wind_by_fraction_picks_the_loaded_instance() {
        let mut winds = Wind::create(5);
        winds[3].set_strength_and_direction(0.75, Vec3::new(0.0, 1.0, 0.0), true);
        let wind = Wind::get_wind_by_fraction(Some(&winds), 0.7).unwrap();
        assert_eq!(wind.strength_and_direction(), (0.75, Vec3::new(0.0, 1.0, 0.0)));
    }

    /// A new proxy has picked no instance (0 at +0x8, 0x0052E644).
    #[test]
    fn wind_proxy_0x0052e630_picks_no_instance() {
        let proxy = WindProxy::new(Vec3::new(1.0, 2.0, 3.0), &mut || 100);
        assert_eq!(proxy.wind, None);
    }

    /// The position is kept as given, x, y, z (+0x10, +0x14, +0x18).
    #[test]
    fn wind_proxy_0x0052e630_keeps_its_position() {
        let proxy = WindProxy::new(Vec3::new(-4.5, 0.25, 1e6), &mut || 0);
        assert_eq!(proxy.position, Vec3::new(-4.5, 0.25, 1e6));
    }

    /// One `rand()` is drawn from the C runtime's shared stream (CALL 0x008E6A8E at 0x0052E65C), no more.
    #[test]
    fn wind_proxy_0x0052e630_draws_the_crt_stream_once() {
        let mut stream = crate::random::Randoms::default();
        let mut other = stream;
        let want = other.crt_rand();
        let proxy = WindProxy::new(Vec3::ZERO, &mut || stream.crt_rand());
        assert_eq!(stream, other, "one draw");
        assert_eq!(proxy.fraction, (f64::from(want) / WIND_PROXY_RAND_SCALE) as f32);
    }

    /// The fraction is the draw over 32767 (0x00AF7078): 0 gives 0, 32767 gives 1, the middle half.
    #[test]
    fn wind_proxy_0x0052e630_fraction_is_the_draw_over_32767() {
        assert_eq!(WindProxy::new(Vec3::ZERO, &mut || 0).fraction, 0.0);
        assert_eq!(WindProxy::new(Vec3::ZERO, &mut || 32767).fraction, 1.0);
        assert_eq!(
            WindProxy::new(Vec3::ZERO, &mut || 1).fraction,
            (1.0 / WIND_PROXY_RAND_SCALE) as f32
        );
        assert_eq!(
            WindProxy::new(Vec3::ZERO, &mut || 16384).fraction,
            (16384.0 / WIND_PROXY_RAND_SCALE) as f32
        );
        assert_eq!(
            WindProxy::new(Vec3::ZERO, &mut || 41).fraction,
            (41.0f64 / WIND_PROXY_RAND_SCALE) as f32
        );
    }

    /// Two proxies take consecutive draws of the stream, in order.
    #[test]
    fn wind_proxy_0x0052e630_takes_consecutive_draws() {
        let mut stream = crate::random::Randoms::default();
        let mut other = stream;
        let (first, second) = (other.crt_rand(), other.crt_rand());
        let a = WindProxy::new(Vec3::ZERO, &mut || stream.crt_rand());
        let b = WindProxy::new(Vec3::ZERO, &mut || stream.crt_rand());
        assert_eq!(a.fraction, (f64::from(first) / WIND_PROXY_RAND_SCALE) as f32);
        assert_eq!(b.fraction, (f64::from(second) / WIND_PROXY_RAND_SCALE) as f32);
        assert_ne!(a.fraction, b.fraction);
    }

    /// The fraction is what `GetWindByFraction` 0x0052D060 picks by: a draw of 32767 picks the last of five instances,
    /// a draw of 0 the first.
    #[test]
    fn wind_proxy_0x0052e630_fraction_picks_by_get_wind_by_fraction() {
        let mut winds = Wind::create(5);
        winds[0].set_strength_and_direction(0.25, Vec3::new(1.0, 0.0, 0.0), true);
        winds[4].set_strength_and_direction(0.5, Vec3::new(0.0, 0.0, 1.0), true);
        let last = WindProxy::new(Vec3::ZERO, &mut || 32767);
        let first = WindProxy::new(Vec3::ZERO, &mut || 0);
        let picked = Wind::get_wind_by_fraction(Some(&winds), last.fraction).unwrap();
        assert_eq!(picked.strength_and_direction(), (0.5, Vec3::new(0.0, 0.0, 1.0)));
        let picked = Wind::get_wind_by_fraction(Some(&winds), first.fraction).unwrap();
        assert_eq!(picked.strength_and_direction(), (0.25, Vec3::new(1.0, 0.0, 0.0)));
    }

    /// A proxy with the given fraction, picking nothing yet.
    fn proxy(fraction: f32) -> WindProxy {
        WindProxy {
            wind: None,
            position: Vec3::new(1.0, 2.0, 3.0),
            fraction,
        }
    }

    /// Every proxy re-picks what `GetWindByFraction` 0x0052D060 picks for its own fraction (stored at +0x8,
    /// 0x0052D0F6), each by its own, in the array's order.
    #[test]
    fn update_wind_proxies_0x005324e0_every_proxy_picks_by_its_fraction() {
        let winds = Wind::create(5);
        let mut proxies = [proxy(0.0), proxy(0.5), proxy(1.0), proxy(0.39)];
        Wind::update_wind_proxies(Some(&winds), &mut proxies);
        let got: Vec<_> = proxies.iter().map(|p| p.wind).collect();
        assert_eq!(got, [Some(0), Some(2), Some(4), Some(1)]);
        for p in &proxies {
            assert_eq!(p.wind, picked(&winds, p.fraction));
        }
    }

    /// The pick is the instance itself: what it reads is what that instance of the world's wind was set to.
    #[test]
    fn update_wind_proxies_0x005324e0_the_pick_is_the_loaded_instance() {
        let mut winds = Wind::create(5);
        winds[3].set_strength_and_direction(0.75, Vec3::new(0.0, 1.0, 0.0), true);
        let mut proxies = [proxy(0.7)];
        Wind::update_wind_proxies(Some(&winds), &mut proxies);
        let index = proxies[0].wind.unwrap();
        assert_eq!(winds[index].strength_and_direction(), (0.75, Vec3::new(0.0, 1.0, 0.0)));
    }

    /// A pick from an earlier wind is replaced by the pick from the world's current wind, whatever it was.
    #[test]
    fn update_wind_proxies_0x005324e0_replaces_an_earlier_pick() {
        let five = Wind::create(5);
        let two = Wind::create(2);
        let mut proxies = [proxy(0.9), proxy(0.2)];
        Wind::update_wind_proxies(Some(&five), &mut proxies);
        assert_eq!(proxies.map(|p| p.wind), [Some(4), Some(0)]);
        Wind::update_wind_proxies(Some(&two), &mut proxies);
        assert_eq!(proxies.map(|p| p.wind), [Some(1), Some(0)]);
        // An index the old wind gave is not kept where the new wind picks none.
        let mut stale = [WindProxy {
            wind: Some(4),
            ..proxy(1.5)
        }];
        Wind::update_wind_proxies(Some(&two), &mut stale);
        assert_eq!(stale[0].wind, None);
    }

    /// No wind set (+0x4 null, 0x0052D06A): every proxy's pick becomes none, an earlier pick dropped.
    #[test]
    fn update_wind_proxies_0x005324e0_without_a_wind_picks_none() {
        let mut proxies = [
            WindProxy {
                wind: Some(2),
                ..proxy(0.5)
            },
            proxy(0.0),
        ];
        Wind::update_wind_proxies(None, &mut proxies);
        assert_eq!(proxies.map(|p| p.wind), [None, None]);
    }

    /// A wind with no instances (count 0, 0x0052D078): every proxy's pick becomes none.
    #[test]
    fn update_wind_proxies_0x005324e0_of_a_wind_without_instances_picks_none() {
        let winds = Wind::create(0);
        let mut proxies = [
            WindProxy {
                wind: Some(1),
                ..proxy(0.5)
            },
            proxy(1.0),
        ];
        Wind::update_wind_proxies(Some(&winds), &mut proxies);
        assert_eq!(proxies.map(|p| p.wind), [None, None]);
    }

    /// A fraction that picks none (below 0, past the count) leaves that proxy with none; the others still pick.
    #[test]
    fn update_wind_proxies_0x005324e0_a_proxy_picking_none_does_not_stop_the_rest() {
        let winds = Wind::create(5);
        let mut proxies = [proxy(-0.5), proxy(0.5), proxy(1.5), proxy(1.0)];
        Wind::update_wind_proxies(Some(&winds), &mut proxies);
        assert_eq!(proxies.map(|p| p.wind), [None, Some(2), None, Some(4)]);
    }

    /// A NaN fraction is FISTP's integer indefinite in `GetWindByFraction`: the first instance, not none.
    #[test]
    fn update_wind_proxies_0x005324e0_a_nan_fraction_picks_the_first() {
        let winds = Wind::create(5);
        let mut proxies = [proxy(f32::NAN)];
        Wind::update_wind_proxies(Some(&winds), &mut proxies);
        assert_eq!(proxies[0].wind, Some(0));
    }

    /// No proxies (an empty or null array, 0x005324EC, 0x005324FC): nothing to do, the wind untouched.
    #[test]
    fn update_wind_proxies_0x005324e0_without_proxies_does_nothing() {
        let mut winds = Wind::create(5);
        winds[1].set_strength_and_direction(0.5, Vec3::new(0.0, 0.0, 1.0), true);
        Wind::update_wind_proxies(Some(&winds), &mut []);
        Wind::update_wind_proxies(None, &mut []);
        assert_eq!(winds[1].strength_and_direction(), (0.5, Vec3::new(0.0, 0.0, 1.0)));
    }

    /// `UpdateWind` 0x0052D0E0 writes only +0x8: each proxy keeps its fraction and position, and the instances read
    /// are not changed.
    #[test]
    fn update_wind_proxies_0x005324e0_changes_only_the_pick() {
        let mut winds = Wind::create(5);
        for (i, wind) in winds.iter_mut().enumerate() {
            wind.set_strength_and_direction(i as f32 * 0.25, Vec3::new(1.0, 0.0, 0.0), true);
        }
        let before: Vec<_> = winds.iter().map(|w| w.strength_and_direction()).collect();
        let mut proxies = [
            WindProxy {
                wind: None,
                position: Vec3::new(-4.5, 0.25, 1e6),
                fraction: 0.3,
            },
            WindProxy {
                wind: Some(0),
                position: Vec3::new(7.0, -8.0, 9.0),
                fraction: 0.95,
            },
        ];
        Wind::update_wind_proxies(Some(&winds), &mut proxies);
        assert_eq!(
            proxies,
            [
                WindProxy {
                    wind: Some(1),
                    position: Vec3::new(-4.5, 0.25, 1e6),
                    fraction: 0.3,
                },
                WindProxy {
                    wind: Some(4),
                    position: Vec3::new(7.0, -8.0, 9.0),
                    fraction: 0.95,
                },
            ]
        );
        let after: Vec<_> = winds.iter().map(|w| w.strength_and_direction()).collect();
        assert_eq!(before, after);
    }

    /// The pick hangs on the proxy's fraction alone: `GetWindByFraction` reads the fraction `UpdateWind` passes
    /// (0x0052D0E3, its [ESP+0x14] at 0x0052D07A) and the world's wind, so proxies far apart with one fraction pick alike.
    #[test]
    fn update_wind_proxies_0x005324e0_the_position_does_not_pick() {
        let winds = Wind::create(5);
        let mut proxies = [
            WindProxy {
                position: Vec3::ZERO,
                ..proxy(0.5)
            },
            WindProxy {
                position: Vec3::new(1e6, -1e6, 3.0),
                ..proxy(0.5)
            },
        ];
        Wind::update_wind_proxies(Some(&winds), &mut proxies);
        assert_eq!(proxies.map(|p| p.wind), [Some(2), Some(2)]);
    }

    /// The new proxy is at the position given (`WindProxy::WindProxy` 0x0052E630 passed it at 0x00536586).
    #[test]
    fn create_wind_proxy_0x00536570_keeps_the_position() {
        let winds = Wind::create(5);
        let mut proxies = Vec::new();
        let at = Wind::create_wind_proxy(Some(&winds), &mut proxies, Vec3::new(-4.5, 0.25, 1e6), &mut || 7);
        assert_eq!(proxies[at].position, Vec3::new(-4.5, 0.25, 1e6));
    }

    /// One `rand()` of the shared stream is drawn, and the fraction is it over 32767.
    #[test]
    fn create_wind_proxy_0x00536570_draws_the_crt_stream_once() {
        let winds = Wind::create(5);
        let mut stream = crate::random::Randoms::default();
        let mut other = stream;
        let want = other.crt_rand();
        let mut proxies = Vec::new();
        let at = Wind::create_wind_proxy(Some(&winds), &mut proxies, Vec3::ZERO, &mut || stream.crt_rand());
        assert_eq!(stream, other, "one draw");
        assert_eq!(proxies[at].fraction, (f64::from(want) / WIND_PROXY_RAND_SCALE) as f32);
    }

    /// The proxy has already picked by its fraction (`UpdateWind` 0x0052D0E0 at 0x0053659B), not none as
    /// `WindProxy::WindProxy` leaves it.
    #[test]
    fn create_wind_proxy_0x00536570_picks_at_once() {
        let winds = Wind::create(5);
        let mut proxies = Vec::new();
        for draw in [0u32, 16384, 32767, 13000] {
            let at = Wind::create_wind_proxy(Some(&winds), &mut proxies, Vec3::ZERO, &mut || draw);
            let fraction = (f64::from(draw) / WIND_PROXY_RAND_SCALE) as f32;
            assert_eq!(proxies[at].wind, picked(&winds, fraction));
        }
        let got: Vec<_> = proxies.iter().map(|p| p.wind).collect();
        assert_eq!(got, [Some(0), Some(2), Some(4), Some(1)]);
    }

    /// The pick is the instance of the world's wind its fraction reads.
    #[test]
    fn create_wind_proxy_0x00536570_the_pick_is_the_loaded_instance() {
        let mut winds = Wind::create(5);
        winds[4].set_strength_and_direction(0.5, Vec3::new(0.0, 0.0, 1.0), true);
        let mut proxies = Vec::new();
        let at = Wind::create_wind_proxy(Some(&winds), &mut proxies, Vec3::ZERO, &mut || 32767);
        let index = proxies[at].wind.unwrap();
        assert_eq!(winds[index].strength_and_direction(), (0.5, Vec3::new(0.0, 0.0, 1.0)));
    }

    /// Without a wind, or with one of no instances, the new proxy picks none, and is still kept.
    #[test]
    fn create_wind_proxy_0x00536570_without_a_wind_picks_none() {
        let mut proxies = Vec::new();
        let at = Wind::create_wind_proxy(None, &mut proxies, Vec3::ZERO, &mut || 100);
        assert_eq!(proxies[at].wind, None);
        let at = Wind::create_wind_proxy(Some(&[]), &mut proxies, Vec3::ZERO, &mut || 100);
        assert_eq!(proxies[at].wind, None);
        assert_eq!(proxies.len(), 2);
    }

    /// The proxy goes on the end of the world's proxies (`push_back` at 0x005365A8), those there left as they were.
    #[test]
    fn create_wind_proxy_0x00536570_appends_to_the_proxies() {
        let winds = Wind::create(5);
        let earlier = [
            WindProxy {
                wind: Some(3),
                ..proxy(0.1)
            },
            proxy(0.9),
        ];
        let mut proxies = earlier.to_vec();
        Wind::create_wind_proxy(Some(&winds), &mut proxies, Vec3::new(5.0, 6.0, 7.0), &mut || 0);
        assert_eq!(proxies.len(), 3);
        assert_eq!(proxies[..2], earlier);
        assert_eq!(proxies[2].position, Vec3::new(5.0, 6.0, 7.0));
        assert_eq!(proxies[2].wind, Some(0));
    }

    /// What is returned finds the new proxy among the world's: the last.
    #[test]
    fn create_wind_proxy_0x00536570_returns_the_new_proxy() {
        let winds = Wind::create(5);
        let mut proxies = vec![proxy(0.2), proxy(0.4)];
        let at = Wind::create_wind_proxy(Some(&winds), &mut proxies, Vec3::new(9.0, 8.0, 7.0), &mut || 32767);
        assert_eq!(at, 2);
        assert_eq!(proxies[at].position, Vec3::new(9.0, 8.0, 7.0));
        assert_eq!(proxies[at].fraction, 1.0);
    }

    /// A later `UpdateWindProxies` 0x005324E0 re-picks the made proxy with the rest, by the same fraction.
    #[test]
    fn create_wind_proxy_0x00536570_is_re_picked_by_update_wind_proxies() {
        let five = Wind::create(5);
        let two = Wind::create(2);
        let mut proxies = Vec::new();
        let at = Wind::create_wind_proxy(Some(&five), &mut proxies, Vec3::ZERO, &mut || 32767);
        assert_eq!(proxies[at].wind, Some(4));
        Wind::update_wind_proxies(Some(&two), &mut proxies);
        assert_eq!(proxies[at].wind, Some(1));
    }
}
