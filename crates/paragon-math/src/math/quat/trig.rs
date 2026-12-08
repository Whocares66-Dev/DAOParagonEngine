//! The exe's polynomial sine and arctangent used by `Quaternion::SlerpImpl` (0x004CB3E0, 0x004CB930).

/// `Math::FastSin`'s (0x004CB3E0) coefficient of x^11: the double at 0x00AF0C30, a float's value widened as all five
/// are.
const SIN_X11: f64 = -2.390_000_020_113_802_7e-8;
/// `Math::FastSin`'s coefficient of x^9: the double at 0x00AF0C28, added (`FADD` at 0x004CB400).
const SIN_X9: f64 = 2.752_600_039_457_320_2e-6;
/// `Math::FastSin`'s coefficient of x^7: the double at 0x00AF0C20, taken off (`FSUB` at 0x004CB418).
const SIN_X7: f64 = 1.984_090_049_518_272_3e-4;
/// `Math::FastSin`'s coefficient of x^5: the double at 0x00AF0C18, added (`FADD` at 0x004CB430).
const SIN_X5: f64 = 8.333_331_905_305_386e-3;
/// `Math::FastSin`'s coefficient of x^3: the double at 0x00AF0C10, taken off (`FSUB` at 0x004CB448).
const SIN_X3: f64 = 1.666_666_716_337_204e-1;

/// `Math::FastAtan2`'s (0x004CB930) coefficient of z^17: the double at 0x00AF0C78.
const ATAN_Z17: f64 = 2.866_225_782_781_839_4e-3;
/// `Math::FastAtan2`'s coefficient of z^15: the double at 0x00AF0C70, taken off (`FSUB` at 0x004CB9D4).
const ATAN_Z15: f64 = 1.616_573_706_269_264_2e-2;
/// `Math::FastAtan2`'s coefficient of z^13: the double at 0x00AF0C68, added (`FADD` at 0x004CB9EC).
const ATAN_Z13: f64 = 4.290_961_474_180_221_6e-2;
/// `Math::FastAtan2`'s coefficient of z^11: the double at 0x00AF0C60, taken off (`FSUB` at 0x004CBA04).
const ATAN_Z11: f64 = 7.528_963_685_035_706e-2;
/// `Math::FastAtan2`'s coefficient of z^9: the double at 0x00AF0C58, added (`FADD` at 0x004CBA1C).
const ATAN_Z9: f64 = 1.065_626_367_926_597_6e-1;
/// `Math::FastAtan2`'s coefficient of z^7: the double at 0x00AF0C50, taken off (`FSUB` at 0x004CBA34).
const ATAN_Z7: f64 = 1.420_889_943_838_119_5e-1;
/// `Math::FastAtan2`'s coefficient of z^5: the double at 0x00AF0C48, added (`FADD` at 0x004CBA4C).
const ATAN_Z5: f64 = 1.999_355_107_545_852_7e-1;
/// `Math::FastAtan2`'s coefficient of z^3: the double at 0x00AF0C40, taken off (`FSUB` at 0x004CBA64).
const ATAN_Z3: f64 = 3.333_314_657_211_303_7e-1;

/// What `Math::FastAtan2` (0x004CB930) starts from when its first argument is the greater: the float at 0x00AF0C80
/// (bytes `D0 0F C9 3F`), a little under a quarter turn.
pub(super) const FAST_ATAN_QUARTER_TURN: f32 = 1.570_795;

/// `Math::FastSin` (0x004CB3E0): x (1 + x²(-c3 + x²(c5 + x²(-c7 + x²(c9 + x² c11))))), the polynomial's every product
/// and sum stored as a float (the `FSTP float` after each, 0x004CB3F8 to 0x004CB46C). For the angles of a slerp, a
/// quarter turn at most.
#[inline]
pub(super) fn fast_sin(x: f32) -> f32 {
    let wide = f64::from;
    let x2 = x * x;
    let mut r = (SIN_X11 * wide(x2)) as f32;
    r = (wide(r) + SIN_X9) as f32;
    r *= x2;
    r = (wide(r) - SIN_X7) as f32;
    r *= x2;
    r = (wide(r) + SIN_X5) as f32;
    r *= x2;
    r = (wide(r) - SIN_X3) as f32;
    r *= x2;
    r += 1.0;
    r * x
}

/// `Math::FastAtan2` (0x004CB930) of (`y`, `x`), both at or over 0: the angle of z = y / x from 0 when x is at least y
/// (and when the two do not compare), of z = -x / y from [`FAST_ATAN_QUARTER_TURN`] when y is the greater (`FCOM`,
/// `TEST AH, 0x5`, `JP` at 0x004CB93F to 0x004CB946); z (1 + z²(-c3 + z²(c5 - ...))) added to that start, every product
/// and sum stored as a float. The exe divides by `RCPSS` with a Newton step (0x004CB94D, 0x004CB986), the processor's
/// estimate; the exact reciprocal is used here.
#[inline]
pub(super) fn fast_atan2(y: f32, x: f32) -> f32 {
    let wide = f64::from;
    let (z, start) = if x < y {
        (-x * (1.0 / y), FAST_ATAN_QUARTER_TURN)
    } else {
        (y * (1.0 / x), 0.0)
    };
    let z2 = z * z;
    let mut r = (ATAN_Z17 * wide(z2)) as f32;
    r = (wide(r) - ATAN_Z15) as f32;
    r *= z2;
    r = (wide(r) + ATAN_Z13) as f32;
    r *= z2;
    r = (wide(r) - ATAN_Z11) as f32;
    r *= z2;
    r = (wide(r) + ATAN_Z9) as f32;
    r *= z2;
    r = (wide(r) - ATAN_Z7) as f32;
    r *= z2;
    r = (wide(r) + ATAN_Z5) as f32;
    r *= z2;
    r = (wide(r) - ATAN_Z3) as f32;
    r *= z2;
    r += 1.0;
    r * z + start
}
