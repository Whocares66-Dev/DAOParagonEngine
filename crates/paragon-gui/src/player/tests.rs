use super::*;

/// ResizeView (0x005111B0) leaves a full-size viewport unscaled. Below 1024 by
/// 768 the limiting side is the width through 4:3, then the height. These are
/// the drawing factors Ruffle needs after rounding the scale and its reciprocal.
#[test]
fn resize_view_0x005111b0_scales_the_viewport_to_fit_the_stage() {
    for (view, expected) in [
        ((1024, 768), 1.0),
        ((1920, 1080), 1.0),
        ((1280, 1024), 1.0),
        ((800, 600), 0.78125),
        ((640, 600), 0.625),
        ((1000, 900), f32::from_bits(0x3F79_FFFF)),
        ((800, 900), 0.78125),
        ((1280, 720), f32::from_bits(0x3F6F_FFFF)),
        ((1024, 700), f32::from_bits(0x3F69_5556)),
        ((900, 600), 0.78125),
        // Pillarboxed movie rectangles.
        ((1066, 600), 0.78125),
        ((1365, 768), 1.0),
    ] {
        assert_eq!(view_scale(view), f64::from(expected), "{view:?}");
    }
}
