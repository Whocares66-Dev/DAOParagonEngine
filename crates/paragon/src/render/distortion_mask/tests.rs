use super::MASK_CLEAR;
use super::pass::truncated;
use super::prepare::{NEUTRAL, TOLERANCE};

/// DistortionGeom.psh's `c5.z`, the alpha a passed pixel writes: 1 / sqrt 2.
const ALPHA: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// A8R8G8B8: a float stored as the nearest of 255 steps.
fn stored(v: f32) -> f32 {
    (v.clamp(0.0, 1.0) * 255.0).round() / 255.0
}

/// DistortionMask.sta over one pixel: the shader's colour and alpha (alpha 0 is dropped by the state's alpha test),
/// blended by the target's alpha as the state says, stored in 8 bits.
fn draw(target: [f32; 4], source: [f32; 4]) -> [f32; 4] {
    if source[3] <= 0.0 {
        return target;
    }
    let a = target[3];
    let mix = |s: f32, d: f32| stored(s * a + d * (1.0 - a));
    [
        mix(source[0], target[0]),
        mix(source[1], target[1]),
        mix(source[2], target[2]),
        stored(source[3] * a),
    ]
}

/// The mask the clear leaves, as stored.
fn cleared() -> [f32; 4] {
    truncated(MASK_CLEAR).map(stored)
}

/// Distortion.psh's test of the pixel the offset reaches: undistorted where both components are within the
/// tolerance of 127 / 255.
fn reaches_undistorted(mask: [f32; 4]) -> bool {
    (mask[0] - NEUTRAL).abs() < TOLERANCE && (mask[1] - NEUTRAL).abs() < TOLERANCE
}

/// A quad's corner (fx_d_sphere_m's alpha is 0 there) fails the alpha test and writes nothing: the mask keeps what
/// an earlier particle put there, which is the cut #377 was filed for.
#[test]
fn a_corner_writes_nothing() {
    let held = draw(cleared(), [0.8, 0.5, 0.0, ALPHA]);
    assert_eq!(draw(held, [0.5, 0.5, 0.0, 0.0]), held);
}

/// The state's blend: over the clear, colour moves 0.705 of the way to the source, alpha becomes source alpha times
/// the target's 0.705 (0.4985).
#[test]
fn a_draw_over_the_clear_takes_its_share() {
    let first = draw(cleared(), [0.9, 0.5, 0.0, ALPHA]);
    assert!((first[0] - (0.5 + 0.4 * 0.705)).abs() < 0.01, "{first:?}");
    assert!((first[1] - 0.5).abs() < 0.01);
    assert!((first[3] - ALPHA * 0.705).abs() < 0.01, "{first:?}");
}

/// An overlap shares: a second draw weighs less than the first (the target's alpha fell), so the first stays in the
/// mask where the earlier code's second quad replaced it with the undisplaced frame.
#[test]
fn an_overlap_keeps_the_first_draw() {
    let first = draw(cleared(), [0.9, 0.5, 0.0, ALPHA]);
    let second = draw(first, [0.5, 0.5, 0.0, ALPHA]);
    assert!(second[0] > 0.5 + 0.1, "{second:?}");
    assert!(second[3] < first[3]);
}

/// The game's clear truncates (0x00868490): 0.5 is 127 of 255, the composite's undistorted value, so a pixel
/// nothing drew is undistorted to its test; a 128 is not.
#[test]
fn the_cleared_mask_is_the_undistorted_value() {
    assert_eq!(cleared().map(|c| (c * 255.0).round() as u32), [127, 127, 127, 179]);
    assert!(reaches_undistorted(cleared()));
    assert!(!reaches_undistorted([128.0 / 255.0, 127.0 / 255.0, 0.0, 0.0]));
}

/// The constants are the listing's: 127 / 255 and a tolerance under one step.
#[test]
fn the_composite_constants() {
    assert!((NEUTRAL - 127.0 / 255.0).abs() < 1e-6);
    const { assert!(TOLERANCE < 1.0 / 255.0) };
    assert_eq!(MASK_CLEAR, [0.5, 0.5, 0.5, 0.705]);
}
