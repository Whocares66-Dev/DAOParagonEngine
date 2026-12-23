//! Shared display resolution choices and label formatting for the in-game Options menu and launcher.

/// Minimum resolution accepted when merging a monitor's native size or a custom configured size
/// (matches the device's 200x200 windowed floor in `ResetDevice` 0x00865B40).
pub const MIN_RESOLUTION: (u32, u32) = (200, 200);

/// Curated modern desktop resolutions (sorted ascending, unique) spanning 16:9, 16:10, 21:9, and 32:9/32:10.
pub const PRESET_RESOLUTIONS: &[(u32, u32)] = &[
    (1280, 720),
    (1280, 800),
    (1440, 900),
    (1600, 900),
    (1680, 1050),
    (1920, 1080),
    (1920, 1200),
    (2560, 1080),
    (2560, 1440),
    (2560, 1600),
    (2880, 1800),
    (3440, 1440),
    (3840, 1080),
    (3840, 1200),
    (3840, 1600),
    (3840, 2160),
    (3840, 2400),
    (5120, 1440),
    (5120, 2160),
    (5120, 2880),
    (7680, 2160),
];

/// Aspect-ratio label suffix matching `CClientOptions::BuildResolutionChoices` (0x005E40F0,
/// `MatchesAspectRatio` with tolerance `1e-6f`), extended with common ultrawide (`21:9`, `32:10`, `32:9`) ratios.
pub fn aspect_ratio_suffix(w: u32, h: u32) -> &'static str {
    if h == 0 {
        return "";
    }
    let ratio = w as f32 / h as f32;
    let matches = |target: f32| {
        const TOLERANCE: f32 = 0.000_001_f32;
        ratio + TOLERANCE >= target && ratio - TOLERANCE <= target
    };
    if matches(1.25_f32) {
        " (5:4)"
    } else if matches(1.333_333_4_f32) {
        " (4:3)"
    } else if matches(1.6_f32) {
        " (16:10)"
    } else if matches(1.777_777_8_f32) {
        " (16:9)"
    } else if matches(21.0_f32 / 9.0_f32)
        || matches(64.0_f32 / 27.0_f32)
        || matches(43.0_f32 / 18.0_f32)
        || matches(12.0_f32 / 5.0_f32)
    {
        " (21:9)"
    } else if matches(32.0_f32 / 10.0_f32) {
        " (32:10)"
    } else if matches(32.0_f32 / 9.0_f32) {
        " (32:9)"
    } else {
        ""
    }
}

/// Formats a resolution label for the Options menu and launcher dropdown, e.g. `"1920 x 1080 (16:9)"`.
pub fn format_resolution(w: u32, h: u32) -> String {
    format!("{w} x {h}{}", aspect_ratio_suffix(w, h))
}

fn is_valid_size((w, h): (u32, u32)) -> bool {
    w >= MIN_RESOLUTION.0 && h >= MIN_RESOLUTION.1
}

/// Builds the sorted, deduplicated resolution choice list for a monitor of `native` physical size,
/// merging in any currently `configured` size (when at least [`MIN_RESOLUTION`]).
///
/// When `native` is known, only presets that fit within `(native.0, native.1)` and match either 16:9 or the
/// monitor's own aspect ratio are kept, plus the monitor's exact native size. When `native` is `None` (or below
/// [`MIN_RESOLUTION`]), all [`PRESET_RESOLUTIONS`] are listed.
pub fn resolution_choices(native: Option<(u32, u32)>, configured: Option<(u32, u32)>) -> Vec<(u32, u32)> {
    let mut list = match native.filter(|&size| is_valid_size(size)) {
        Some((nw, nh)) => {
            let native_aspect = aspect_ratio_suffix(nw, nh);
            let native_ratio = nw as f32 / nh as f32;
            let mut choices: Vec<(u32, u32)> = PRESET_RESOLUTIONS
                .iter()
                .copied()
                .filter(|&(w, h)| {
                    if w > nw || h > nh {
                        return false;
                    }
                    let aspect = aspect_ratio_suffix(w, h);
                    if aspect == " (16:9)" {
                        return true;
                    }
                    if !native_aspect.is_empty() {
                        aspect == native_aspect
                    } else {
                        ((w as f32 / h as f32) - native_ratio).abs() <= 0.1
                    }
                })
                .collect();
            choices.push((nw, nh));
            choices
        }
        None => PRESET_RESOLUTIONS.to_vec(),
    };
    if let Some(size) = configured.filter(|&size| is_valid_size(size)) {
        list.push(size);
    }
    list.sort_unstable();
    list.dedup();
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_strictly_sorted() {
        assert!(PRESET_RESOLUTIONS.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn format_resolution_appends_standard_aspect_ratios() {
        assert_eq!(format_resolution(1280, 1024), "1280 x 1024 (5:4)");
        assert_eq!(format_resolution(1024, 768), "1024 x 768 (4:3)");
        assert_eq!(format_resolution(1366, 768), "1366 x 768");
        assert_eq!(format_resolution(1920, 1200), "1920 x 1200 (16:10)");
        assert_eq!(format_resolution(3840, 2400), "3840 x 2400 (16:10)");
        assert_eq!(format_resolution(3840, 2160), "3840 x 2160 (16:9)");
        assert_eq!(format_resolution(2560, 1080), "2560 x 1080 (21:9)");
        assert_eq!(format_resolution(3440, 1440), "3440 x 1440 (21:9)");
        assert_eq!(format_resolution(3840, 1600), "3840 x 1600 (21:9)");
        assert_eq!(format_resolution(5120, 2160), "5120 x 2160 (21:9)");
        assert_eq!(format_resolution(3840, 1200), "3840 x 1200 (32:10)");
        assert_eq!(format_resolution(3840, 1080), "3840 x 1080 (32:9)");
        assert_eq!(format_resolution(5120, 1440), "5120 x 1440 (32:9)");
        assert_eq!(format_resolution(7680, 2160), "7680 x 2160 (32:9)");
        assert_eq!(format_resolution(3024, 1964), "3024 x 1964");
    }

    #[test]
    fn filters_to_monitor_bounds_and_aspect_without_oversized_or_unrelated_modes() {
        assert_eq!(
            resolution_choices(Some((1920, 1080)), None),
            vec![(1280, 720), (1600, 900), (1920, 1080)]
        );
        assert_eq!(
            resolution_choices(Some((3840, 2160)), None),
            vec![(1280, 720), (1600, 900), (1920, 1080), (2560, 1440), (3840, 2160)]
        );
        assert_eq!(
            resolution_choices(Some((3440, 1440)), None),
            vec![
                (1280, 720),
                (1600, 900),
                (1920, 1080),
                (2560, 1080),
                (2560, 1440),
                (3440, 1440),
            ]
        );
        assert_eq!(
            resolution_choices(Some((5120, 1440)), None),
            vec![
                (1280, 720),
                (1600, 900),
                (1920, 1080),
                (2560, 1440),
                (3840, 1080),
                (5120, 1440),
            ]
        );
        assert_eq!(
            resolution_choices(Some((1280, 800)), None),
            vec![(1280, 720), (1280, 800)]
        );
        assert_eq!(
            resolution_choices(Some((1366, 768)), None),
            vec![(1280, 720), (1366, 768)]
        );
        assert_eq!(resolution_choices(Some((1024, 768)), None), vec![(1024, 768)]);
    }

    #[test]
    fn includes_non_standard_native_and_configured_custom_sizes() {
        let macbook = resolution_choices(Some((3024, 1964)), None);
        assert!(macbook.contains(&(3024, 1964)));
        assert!(macbook.contains(&(2560, 1600)));
        assert!(macbook.contains(&(1920, 1080)));
        assert!(!macbook.contains(&(3440, 1440)));
        assert!(!macbook.contains(&(3840, 2160)));

        // Configured custom size is preserved; bogus tiny sizes are ignored.
        let with_custom = resolution_choices(Some((1920, 1080)), Some((1024, 768)));
        assert_eq!(with_custom, vec![(1024, 768), (1280, 720), (1600, 900), (1920, 1080)]);
        assert_eq!(
            resolution_choices(Some((1920, 1080)), Some((100, 100))),
            vec![(1280, 720), (1600, 900), (1920, 1080)]
        );
        // Unknown monitor falls back to full curated presets.
        assert_eq!(resolution_choices(None, None), PRESET_RESOLUTIONS.to_vec());
        assert_eq!(resolution_choices(None, Some((100, 100))), PRESET_RESOLUTIONS.to_vec());
    }
}
