use super::*;

/// The factor Ruffle is given for the engine's scale `s` (the viewport's Scale divides what is drawn).
fn factor_of(s: f64) -> f64 {
    1.0 / s
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// `ResizeView` 0x005111B0: at 1024 by 768 and over (0x00511252-0x00511260) the scale stays 1.
#[test]
fn resize_view_0x005111b0_keeps_scale_one_from_1024_by_768_up() {
    assert_eq!(view_scale((1024, 768)), 1.0);
    assert_eq!(view_scale((1920, 1080)), 1.0);
    assert_eq!(view_scale((1280, 1024)), 1.0);
}

/// `ResizeView` 0x005111B0: under 1024 by 768 with width / height at most 4/3, the scale is 1024 / width
/// (0x005112A5), 4/3 itself included (the jump at 0x00511297 is taken on equal).
#[test]
fn resize_view_0x005111b0_scales_a_narrow_small_view_by_its_width() {
    assert!(close(view_scale((800, 600)), factor_of(1024.0 / 800.0)));
    assert!(close(view_scale((640, 600)), factor_of(1024.0 / 640.0)));
    assert!(close(view_scale((1000, 900)), factor_of(1024.0 / 1000.0)));
    // Tall enough but too narrow: still worked from the width.
    assert!(close(view_scale((800, 900)), factor_of(1024.0 / 800.0)));
}

/// `ResizeView` 0x005111B0: under 1024 by 768 with width / height over 4/3, the scale is 768 / height (0x0051129B).
#[test]
fn resize_view_0x005111b0_scales_a_wide_small_view_by_its_height() {
    // Seen in the game at 1280 by 720: drawn at 0.9375.
    assert!(close(view_scale((1280, 720)), 0.9375));
    assert!(close(view_scale((1024, 700)), factor_of(768.0 / 700.0)));
    assert!(close(view_scale((900, 600)), factor_of(768.0 / 600.0)));
}

/// `ResizeView` 0x005111B0 works the scale from the view's rectangle, the pillarbox's when there is one: a 16:9
/// rectangle 1066 by 600 is wider than 4/3 and is worked from its height, where its 1200 by 600 window would be
/// too.
#[test]
fn resize_view_0x005111b0_works_a_pillarboxed_view_from_its_own_size() {
    assert!(close(view_scale((1066, 600)), factor_of(768.0 / 600.0)));
    // A rectangle 1365 by 768 is no smaller than 1024 by 768: scale 1.
    assert_eq!(view_scale((1365, 768)), 1.0);
}
