use super::*;

/// ResizeView (0x005111B0) leaves a full-size viewport unscaled. Below 1024 by
/// 768 the limiting side is the width through 4:3, then the height. These are
/// the drawing factors Ruffle needs, including the game's 0.9375 at 720p.
#[test]
fn resize_view_0x005111b0_scales_the_viewport_to_fit_the_stage() {
    for (view, expected) in [
        ((1024, 768), 1.0),
        ((1920, 1080), 1.0),
        ((1280, 1024), 1.0),
        ((800, 600), 0.78125),
        ((640, 600), 0.625),
        ((1000, 900), 0.9765625),
        ((800, 900), 0.78125),
        ((1280, 720), 0.9375),
        ((1024, 700), 0.911_458_333_333_333_4),
        ((900, 600), 0.78125),
        // Pillarboxed movie rectangles.
        ((1066, 600), 0.78125),
        ((1365, 768), 1.0),
    ] {
        let scale = view_scale(view);
        if expected == 1.0 {
            assert_eq!(scale, expected, "{view:?}");
        } else {
            assert!(
                (scale - expected).abs() < 1e-9,
                "{view:?} gave {scale}, expected {expected}"
            );
        }
    }
}
