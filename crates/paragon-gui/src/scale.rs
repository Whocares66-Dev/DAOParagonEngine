//! Resolution-independent Scaleform UI scaling.
//!
//! Dragon Age: Origins authored every `.gfx` movie for a 1024×768 base stage (`_root.OriginalStageWidth` /
//! `_root.OriginalStageHeight`) with `StageScaleMode::NoScale` and anchored HUD panels around `Stage.width` and
//! `Stage.height`. The original 2009 executable (`ResizeView` 0x005111B0, [`legacy_view_scale`]) pinned the scale to
//! `1.0` for all viewports at or above 1024×768, making the interface tiny on 1440p, 4K, and Retina displays.
//!
//! [`auto_ui_scale`] targets a constant virtual reference height ([`DEFAULT_UI_REFERENCE_HEIGHT`], 960 stage pixels —
//! 1707×960 at 16:9, matching 1.5× at 1440p and 2.25× at 4K) while guaranteeing the resulting virtual stage is never
//! narrower than [`MIN_STAGE_WIDTH`] (1024) or shorter than [`MIN_STAGE_HEIGHT`] (768), so full-screen menus never
//! clip regardless of aspect ratio or user scale preference.

/// Minimum Scaleform stage width (in stage pixels) required so full-screen menus never clip horizontally.
pub const MIN_STAGE_WIDTH: f64 = 1024.0;

/// Minimum Scaleform stage height (in stage pixels) required so full-screen menus never clip vertically.
pub const MIN_STAGE_HEIGHT: f64 = 768.0;

/// Default virtual reference height (in stage pixels) for resolution-independent UI scaling.
///
/// At 16:9 this gives a constant ~1707×960 stage across 720p, 1080p, 1440p, 4K, and 5K displays so the HUD and menus
/// occupy the same visual proportion of the viewport regardless of game resolution.
pub const DEFAULT_UI_REFERENCE_HEIGHT: f64 = 960.0;

/// Original executable's `ResizeView` (0x005111B0) scale factor: `1.0` from 1024×768 up, and scaled down on smaller
/// viewports so the stage stays at least 1024×768.
pub fn legacy_view_scale(size: (u32, u32)) -> f64 {
    let (w, h) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
    let s = if size.0 >= 1024 && size.1 >= 768 {
        1.0
    } else if size.0 as f32 / size.1.max(1) as f32 <= 1.333_333_4_f32 {
        MIN_STAGE_WIDTH / w
    } else {
        MIN_STAGE_HEIGHT / h
    };
    1.0 / s
}

/// Resolution-independent UI scale factor (`ViewportDimensions::scale_factor`) for a physical viewport `size` and user
/// scale multiplier `user_scale` (default `1.0`).
///
/// Keeps the virtual stage height constant across all 16:9 / 16:10 / 21:9 resolutions while clamping against
/// `MIN_STAGE_WIDTH × MIN_STAGE_HEIGHT` so menus never overflow off-screen even at high user scale settings or narrow
/// aspect ratios.
pub fn auto_ui_scale(size: (u32, u32), user_scale: f64) -> f64 {
    let w = f64::from(size.0.max(1));
    let h = f64::from(size.1.max(1));
    let base = (w / MIN_STAGE_WIDTH).min(h / DEFAULT_UI_REFERENCE_HEIGHT);
    let max_fit = (w / MIN_STAGE_WIDTH).min(h / MIN_STAGE_HEIGHT);
    (base * user_scale.clamp(0.5, 2.0)).min(max_fit).max(0.1)
}

/// Effective virtual stage size (`Stage.width`, `Stage.height`) in stage pixels for a physical viewport `size` rendered
/// at `scale_factor`.
pub fn ui_stage_size(size: (u32, u32), scale_factor: f64) -> (u32, u32) {
    let factor = scale_factor.max(0.1);
    (
        (f64::from(size.0.max(1)) / factor).round().max(1.0) as u32,
        (f64::from(size.1.max(1)) / factor).round().max(1.0) as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn auto_ui_scale_keeps_16_by_9_stage_constant_across_all_resolutions() {
        for (w, h, expected_scale) in [
            (1280, 720, 0.75),
            (1920, 1080, 1.125),
            (2560, 1440, 1.5),
            (3840, 2160, 2.25),
            (5120, 2880, 3.0),
        ] {
            let scale = auto_ui_scale((w, h), 1.0);
            assert!(
                close(scale, expected_scale),
                "{w}x{h}: got scale {scale}, expected {expected_scale}"
            );
            assert_eq!(ui_stage_size((w, h), scale), (1707, 960), "{w}x{h} stage size");
        }
    }

    #[test]
    fn ultrawide_and_pillarboxed_dialogue_share_identical_scale() {
        let wide = auto_ui_scale((3440, 1440), 1.0);
        let pillarboxed = auto_ui_scale((2560, 1440), 1.0);
        assert!(close(wide, 1.5));
        assert!(close(wide, pillarboxed));
        assert_eq!(ui_stage_size((3440, 1440), wide), (2293, 960));
    }

    #[test]
    fn narrow_viewports_and_high_user_scale_never_shrink_stage_below_1024_by_768() {
        // Portrait / narrow viewport clamps width to 1024.
        let narrow = auto_ui_scale((1000, 1200), 1.0);
        let (sw, sh) = ui_stage_size((1000, 1200), narrow);
        assert!(sw >= 1024 && sh >= 768, "narrow stage {sw}x{sh}");

        // Aggressive user scale clamps height to 768 so full-screen menus never clip.
        let maxed = auto_ui_scale((3840, 2160), 2.0);
        let (sw, sh) = ui_stage_size((3840, 2160), maxed);
        assert_eq!((sw, sh), (1365, 768));

        // 4:3 resolutions keep stage >= 1024x768.
        let four_three = auto_ui_scale((1024, 768), 1.0);
        assert_eq!(ui_stage_size((1024, 768), four_three), (1280, 960));
    }
}
