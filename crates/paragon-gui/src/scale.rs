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
//!
//! The console's movies are authored for the whole of a 1280×720 screen instead: [`console_ui_scale`] fits that.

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
    let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
    let s = if size.0 >= 1024 && size.1 >= 768 {
        1.0
    } else if size.0 as f32 / size.1.max(1) as f32 <= 1.333_333_4_f32 {
        MIN_STAGE_WIDTH as f32 / w
    } else {
        MIN_STAGE_HEIGHT as f32 / h
    };
    f64::from(1.0 / s)
}

/// Automatic scaling and stage dimensions use Ruffle’s native f64 viewport units for drawing and hit testing.
///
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

/// The screen the console's movies are authored for, in stage pixels (their header's stage).
pub const CONSOLE_STAGE: (f64, f64) = (1280.0, 720.0);

/// Scale factor of a console movie for a physical viewport `size`: the largest at which [`CONSOLE_STAGE`] fits, so a
/// 16:9 view is exactly the console's screen. No user scale applies: their panels and shading are drawn from edge to
/// edge of that stage and stop short of the edges of a larger one (conversation.gfx's `ResponseBg_mc` is 1280 wide,
/// and its subtitle's backing starts `sm_rSafeZone.y` above the text).
pub fn console_ui_scale(size: (u32, u32)) -> f64 {
    let (w, h) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
    (w / CONSOLE_STAGE.0).min(h / CONSOLE_STAGE.1).max(0.1)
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

    /// UiScale in paragon-plugin uses the same stage dimensions for drawing and input.
    #[test]
    fn auto_scale_keeps_the_stage_at_reference_height_unless_a_menu_would_clip() {
        for (view, user, expected_scale, stage) in [
            ((1280, 720), 1.0, 0.75, (1707, 960)),
            ((1920, 1080), 1.0, 1.125, (1707, 960)),
            ((2560, 1440), 1.0, 1.5, (1707, 960)),
            ((3840, 2160), 1.0, 2.25, (1707, 960)),
            ((5120, 2880), 1.0, 3.0, (1707, 960)),
            // Ultrawide and super-ultrawide share the 1440p scale with their pillarboxed dialogue.
            ((3440, 1440), 1.0, 1.5, (2293, 960)),
            ((5120, 1440), 1.0, 1.5, (3413, 960)),
            ((1024, 768), 1.0, 0.8, (1280, 960)),
            // Portrait reaches the minimum width, maximum user scale the minimum height.
            ((1000, 1200), 1.0, 0.9765625, (1024, 1229)),
            ((3840, 2160), 2.0, 2.8125, (1365, 768)),
        ] {
            let scale = auto_ui_scale(view, user);
            assert!((scale - expected_scale).abs() < 1e-6, "{view:?} at {user} gave {scale}");
            assert_eq!(ui_stage_size(view, scale), stage, "{view:?} at {user}");
        }
    }

    #[test]
    fn console_movies_have_the_consoles_screen_or_more_on_one_axis() {
        for (view, stage) in [
            ((1280, 720), (1280, 720)),
            ((1920, 1080), (1280, 720)),
            ((3840, 2160), (1280, 720)),
            ((3440, 1440), (1720, 720)),
            ((1024, 768), (1280, 960)),
        ] {
            assert_eq!(ui_stage_size(view, console_ui_scale(view)), stage, "{view:?}");
        }
    }
}
