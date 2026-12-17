//! The exe's polynomial sine and arctangent used by `Quaternion::SlerpImpl` (0x004CB3E0, 0x004CB930).

/// `Math::FastSin`'s (0x004CB3E0) coefficient of x^11: the double at 0x00AF0C30, a float widened as all five
/// are.
const SIN_X11: f32 = -2.39e-8;
/// `Math::FastSin`'s coefficient of x^9: the double at 0x00AF0C28, added (`FADD` at 0x004CB400).
const SIN_X9: f32 = 2.7526e-6;
/// `Math::FastSin`'s coefficient of x^7: the double at 0x00AF0C20, taken off (`FSUB` at 0x004CB418).
const SIN_X7: f32 = 1.98409e-4;
/// `Math::FastSin`'s coefficient of x^5: the double at 0x00AF0C18, added (`FADD` at 0x004CB430).
const SIN_X5: f32 = 8.333332e-3;
/// `Math::FastSin`'s coefficient of x^3: the double at 0x00AF0C10, taken off (`FSUB` at 0x004CB448).
const SIN_X3: f32 = 1.6666667e-1;

/// `Math::FastAtan2`'s (0x004CB930) coefficient of z^17: the double at 0x00AF0C78.
const ATAN_Z17: f32 = 2.8662258e-3;
/// `Math::FastAtan2`'s coefficient of z^15: the double at 0x00AF0C70, taken off (`FSUB` at 0x004CB9D4).
const ATAN_Z15: f32 = 1.6165737e-2;
/// `Math::FastAtan2`'s coefficient of z^13: the double at 0x00AF0C68, added (`FADD` at 0x004CB9EC).
const ATAN_Z13: f32 = 4.2909615e-2;
/// `Math::FastAtan2`'s coefficient of z^11: the double at 0x00AF0C60, taken off (`FSUB` at 0x004CBA04).
const ATAN_Z11: f32 = 7.528964e-2;
/// `Math::FastAtan2`'s coefficient of z^9: the double at 0x00AF0C58, added (`FADD` at 0x004CBA1C).
const ATAN_Z9: f32 = 1.0656264e-1;
/// `Math::FastAtan2`'s coefficient of z^7: the double at 0x00AF0C50, taken off (`FSUB` at 0x004CBA34).
const ATAN_Z7: f32 = 1.42089e-1;
/// `Math::FastAtan2`'s coefficient of z^5: the double at 0x00AF0C48, added (`FADD` at 0x004CBA4C).
const ATAN_Z5: f32 = 1.9993551e-1;
/// `Math::FastAtan2`'s coefficient of z^3: the double at 0x00AF0C40, taken off (`FSUB` at 0x004CBA64).
const ATAN_Z3: f32 = 3.3333147e-1;

/// What `Math::FastAtan2` (0x004CB930) starts from when its first argument is the greater: the float at 0x00AF0C80
/// (bytes `D0 0F C9 3F`), a little under a quarter turn.
pub(super) const FAST_ATAN_QUARTER_TURN: f32 = 1.570_795;

/// `Math::FastSin` (0x004CB3E0): x (1 + x²(-c3 + x²(c5 + x²(-c7 + x²(c9 + x² c11))))), the polynomial's every product
/// and sum stored as a float (the `FSTP float` after each, 0x004CB3F8 to 0x004CB46C). For the angles of a slerp, a
/// quarter turn at most.
#[inline]
pub(super) fn fast_sin(x: f32) -> f32 {
    let x2 = x * x;
    let mut r = SIN_X11 * x2;
    r += SIN_X9;
    r *= x2;
    r -= SIN_X7;
    r *= x2;
    r += SIN_X5;
    r *= x2;
    r -= SIN_X3;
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
    let (z, start) = if x < y {
        (-x * (1.0 / y), FAST_ATAN_QUARTER_TURN)
    } else {
        (y * (1.0 / x), 0.0)
    };
    let z2 = z * z;
    let mut r = ATAN_Z17 * z2;
    r -= ATAN_Z15;
    r *= z2;
    r += ATAN_Z13;
    r *= z2;
    r -= ATAN_Z11;
    r *= z2;
    r += ATAN_Z9;
    r *= z2;
    r -= ATAN_Z7;
    r *= z2;
    r += ATAN_Z5;
    r *= z2;
    r -= ATAN_Z3;
    r *= z2;
    r += 1.0;
    r * z + start
}
