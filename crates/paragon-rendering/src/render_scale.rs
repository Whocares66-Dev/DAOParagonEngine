//! Resolution-class render scaling rules: keep the window's live aspect ratio when resized or maximized,
//! while capping the internal render pixel budget to the player's selected resolution class (e.g. HD vs QHD vs 4K).

/// Tolerance above the selected pixel budget (1%) before engaging offscreen downscaling, avoiding
/// unnecessary offscreen blit targets for minor window-frame rounding differences.
const NATIVE_AREA_TOLERANCE: f64 = 1.01;

/// Minimum clamp for explicit `PARAGON_RENDER_SCALE` overrides.
pub const MIN_RENDER_SCALE: f32 = 0.25;

/// Computes the effective internal render resolution `(width, height)` for a window of `window_physical`
/// physical pixels when the player selected `selected` in Video Options / `DragonAge.ini`.
///
/// - Never supersamples above `window_physical` (returns `window_physical` 1:1 when the window has fewer
///   or roughly equal pixels compared to `selected`).
/// - When `window_physical` exceeds `selected`'s pixel budget (for example, maximizing an HD-configured
///   window onto a 4K/5K macOS Retina display), scales both dimensions proportionally by
///   `sqrt((sel_w * sel_h) / (win_w * win_h))` and rounds to even dimensions (`>= 2`) so the live window
///   aspect ratio is preserved without stretching or letterboxing.
/// - When `explicit_scale` is `Some(s)`, scales `window_physical` directly by `s.clamp(0.25, 1.0)`
///   instead of using `selected`.
pub fn effective_render_size(window_physical: [u32; 2], selected: [u32; 2], explicit_scale: Option<f32>) -> [u32; 2] {
    let [win_w, win_h] = window_physical;
    if win_w == 0 || win_h == 0 {
        return window_physical;
    }

    let scale = if let Some(s) = explicit_scale {
        let clamped = f64::from(s.clamp(MIN_RENDER_SCALE, 1.0));
        if clamped >= 0.999 {
            return window_physical;
        }
        clamped
    } else {
        let [sel_w, sel_h] = selected;
        if sel_w == 0 || sel_h == 0 {
            return window_physical;
        }
        let target_pixels = f64::from(sel_w) * f64::from(sel_h);
        let window_pixels = f64::from(win_w) * f64::from(win_h);
        if window_pixels <= target_pixels * NATIVE_AREA_TOLERANCE {
            return window_physical;
        }
        (target_pixels / window_pixels).sqrt()
    };

    let out_w = round_even((f64::from(win_w) * scale).round() as u32).clamp(2.min(win_w), win_w);
    let out_h = round_even((f64::from(win_h) * scale).round() as u32).clamp(2.min(win_h), win_h);
    [out_w, out_h]
}

/// Maps a point in window physical pixels into effective render physical pixels.
pub fn window_to_render_point(point: [f64; 2], window_physical: [u32; 2], render_physical: [u32; 2]) -> [f64; 2] {
    let [win_w, win_h] = window_physical;
    let [ren_w, ren_h] = render_physical;
    if win_w == 0 || win_h == 0 || (win_w == ren_w && win_h == ren_h) {
        return point;
    }
    [
        point[0] * f64::from(ren_w) / f64::from(win_w),
        point[1] * f64::from(ren_h) / f64::from(win_h),
    ]
}

fn round_even(v: u32) -> u32 {
    (v + 1) & !1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hd_selected_stays_native_at_1080p_and_smaller() {
        assert_eq!(effective_render_size([1920, 1080], [1920, 1080], None), [1920, 1080]);
        assert_eq!(effective_render_size([1280, 720], [1920, 1080], None), [1280, 720]);
    }

    #[test]
    fn hd_selected_caps_4k_and_macbook_retina_to_hd_class_preserving_aspect() {
        assert_eq!(effective_render_size([3840, 2160], [1920, 1080], None), [1920, 1080]);

        let mac = effective_render_size([3456, 2234], [1920, 1080], None);
        assert_eq!(mac, [1792, 1158]);
        let win_aspect = 3456.0 / 2234.0;
        let ren_aspect = f64::from(mac[0]) / f64::from(mac[1]);
        assert!((win_aspect - ren_aspect).abs() < 0.005);
        assert!(mac[0].is_multiple_of(2) && mac[1].is_multiple_of(2));
    }

    #[test]
    fn wuxga_and_qhd_and_4k_classes_scale_appropriately() {
        assert_eq!(effective_render_size([3456, 2234], [1920, 1200], None), [1888, 1220]);
        assert_eq!(effective_render_size([3840, 2160], [2560, 1440], None), [2560, 1440]);
        assert_eq!(effective_render_size([3456, 2234], [3840, 2160], None), [3456, 2234]);
        assert_eq!(effective_render_size([3840, 2160], [3840, 2160], None), [3840, 2160]);
    }

    #[test]
    fn explicit_scale_override_works_and_clamps() {
        assert_eq!(
            effective_render_size([3840, 2160], [3840, 2160], Some(0.5)),
            [1920, 1080]
        );
        assert_eq!(
            effective_render_size([3840, 2160], [1920, 1080], Some(1.0)),
            [3840, 2160]
        );
        assert_eq!(effective_render_size([3840, 2160], [3840, 2160], Some(0.1)), [960, 540]);
    }

    #[test]
    fn pointer_mapping_is_exact_for_scaled_and_native() {
        assert_eq!(
            window_to_render_point([1920.0, 1080.0], [3840, 2160], [1920, 1080]),
            [960.0, 540.0]
        );
        assert_eq!(
            window_to_render_point([100.0, 200.0], [1920, 1080], [1920, 1080]),
            [100.0, 200.0]
        );
    }
}
