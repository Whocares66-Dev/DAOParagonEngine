//! Startup-configurable frame-rate limiter (`[Launcher] FpsLimit` / `PARAGON_FPS_LIMIT`, issue #646).
//!
//! Paces consecutive frames in `First` before `TimeSystems` so Bevy's `Time<Real>` and the stats overlay
//! observe the paced frame interval.
//!
//! When vanilla V-Sync (`UseVSync = 1`, `PresentMode::Fifo`) is also enabled, V-Sync synchronizes to the
//! FPS limit:
//! - In exclusive full screen, `app::window::apply_window_mode` selects a display refresh rate matching the
//!   FPS limit (or its smallest integer multiple) when the monitor advertises one.
//! - When the active display refresh rate is already at or below the FPS limit, hardware V-Sync (`Fifo`)
//!   handles pacing 1:1 without competing with a separate software timer.
//! - When the display refresh rate is an integer multiple of the FPS limit (e.g. 60/40/30 FPS on 120 Hz or
//!   30 FPS on 59.94/60 Hz), the frame interval locks to that exact vblank multiple to eliminate phase drift
//!   and judder.
//! - Otherwise, software pacing caps the frame rate while `PresentMode::Fifo` keeps presentation tear-free.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::window::{Monitor, PresentMode, PrimaryMonitor, PrimaryWindow, VideoModeSelection, WindowMode};
use paragon_core::gui::panels::options::{ListedMode, full_screen_mode};
use paragon_types::options::{FpsLimit, KEY_FPS_LIMIT};

use crate::mods::native_options::read_launcher_value;
use crate::settings::Settings;

const INITIAL_OVERSLEEP_MARGIN: Duration = Duration::from_micros(1_500);
const MIN_OVERSLEEP_MARGIN: Duration = Duration::from_micros(500);
const MAX_OVERSLEEP_MARGIN: Duration = Duration::from_micros(4_000);
/// Millihertz tolerance when matching NTSC/fractional display rates (e.g. 59.94 Hz for 60 FPS, 119.88 Hz for 120 FPS).
const REFRESH_MATCH_TOLERANCE_MHZ: f64 = 500.0;

/// Active frame-rate limiter state. Defaults to [`FpsLimit::Off`] (complete no-op for headless tests).
#[derive(Resource, Debug, Clone)]
pub struct FramePacer {
    limit: FpsLimit,
    /// Pending edit from the in-game Options screen, committed on OK and discarded on Cancel/close.
    draft: Option<FpsLimit>,
    /// Set when the committed FPS limit changes at runtime so fullscreen V-Sync re-selects refresh rate.
    refresh_dirty: bool,
    next_deadline: Option<Instant>,
    last_interval: Option<Duration>,
    oversleep_margin: Duration,
}

impl Default for FramePacer {
    fn default() -> Self {
        Self::new(FpsLimit::Off)
    }
}

impl FramePacer {
    pub const fn new(limit: FpsLimit) -> Self {
        Self {
            limit,
            draft: None,
            refresh_dirty: false,
            next_deadline: None,
            last_interval: None,
            oversleep_margin: INITIAL_OVERSLEEP_MARGIN,
        }
    }

    pub const fn limit(&self) -> FpsLimit {
        self.limit
    }

    /// Pending draft value edited on the in-game Options screen, if any.
    pub const fn draft(&self) -> Option<FpsLimit> {
        self.draft
    }

    /// Records a draft edit from the in-game Video tab (waits for OK before taking effect).
    pub fn set_draft(&mut self, limit: FpsLimit) {
        self.draft = Some(limit);
    }

    /// Discards any uncommitted in-game Options screen draft edit.
    pub fn clear_draft(&mut self) {
        self.draft = None;
    }

    /// Commits a pending draft edit if it differs from the active limit, returning the new committed limit.
    pub fn commit_draft(&mut self) -> Option<FpsLimit> {
        let next = self.draft.take()?;
        if next == self.limit {
            return None;
        }
        self.limit = next;
        self.next_deadline = None;
        self.last_interval = None;
        self.refresh_dirty = true;
        if let Some(fps) = next.fps() {
            info!("frame pacing: limiting FPS to {fps}");
        } else {
            info!("frame pacing: FPS limit off");
        }
        Some(next)
    }

    /// Consumes whether a runtime FPS limit commit should re-evaluate fullscreen V-Sync refresh rate.
    pub fn take_refresh_dirty(&mut self) -> bool {
        std::mem::take(&mut self.refresh_dirty)
    }

    /// Resolves the startup FPS limit from `PARAGON_FPS_LIMIT` (if set) or `[Launcher] FpsLimit` in `paragon.ini`.
    pub fn from_settings(settings: &Settings) -> Self {
        let limit = settings.graphics.fps_limit.unwrap_or_else(|| {
            read_launcher_value(settings.options_file.as_deref(), KEY_FPS_LIMIT)
                .as_deref()
                .and_then(FpsLimit::from_ini)
                .unwrap_or_default()
        });
        if let Some(fps) = limit.fps() {
            info!("frame pacing: limiting FPS to {fps}");
        }
        Self::new(limit)
    }

    /// Parses a `ClientOptions.SetClientOptionMessage FpsLimit <index>` token into an [`FpsLimit`].
    pub fn parse_choice_token(raw: &str) -> Option<FpsLimit> {
        let parsed = raw.trim().parse::<f32>().ok()?;
        let idx = (parsed.round() as isize).clamp(0, FpsLimit::SLIDER_MAX_STEP as isize) as usize;
        Some(FpsLimit::from_choice(idx))
    }

    /// Computes the next frame deadline relative to `now` for `target_interval`, without sleeping.
    fn plan_wait(&mut self, now: Instant, target_interval: Option<Duration>) -> Option<Instant> {
        let Some(target) = target_interval else {
            self.last_interval = None;
            self.next_deadline = None;
            return None;
        };
        if self.last_interval != Some(target) {
            self.last_interval = Some(target);
            self.next_deadline = None;
        }
        let deadline = match self.next_deadline {
            Some(prev) if prev > now => prev,
            // Preserve steady cadence on tiny overruns; re-anchor on larger stalls to prevent catch-up bursts.
            Some(prev) if now.saturating_duration_since(prev) < target / 2 => prev,
            _ => now,
        };
        let next = deadline + target;
        self.next_deadline = Some(next);
        (deadline > now).then_some(deadline)
    }

    /// Waits until the planned deadline for the current frame, synchronized to V-Sync when enabled.
    pub fn pace(&mut self, vsync: bool, active_refresh_mhz: Option<u32>) {
        let target = effective_frame_interval(self.limit, vsync, active_refresh_mhz);
        let now = Instant::now();
        if let Some(deadline) = self.plan_wait(now, target) {
            sleep_until(deadline, &mut self.oversleep_margin);
            let wake = Instant::now();
            if let Some(next) = self.next_deadline
                && let Some(interval) = target
                && wake > next
            {
                self.next_deadline = Some(wake + interval);
            }
        }
    }
}

/// Returns whether a Bevy [`PresentMode`] uses V-Sync (`Fifo` / `FifoRelaxed` / `AutoVsync`).
pub(crate) const fn is_vsync_present_mode(mode: PresentMode) -> bool {
    matches!(
        mode,
        PresentMode::Fifo | PresentMode::FifoRelaxed | PresentMode::AutoVsync
    )
}

/// Computes the software frame-pacing interval for `limit`, taking vanilla V-Sync and the active display
/// refresh rate (in millihertz) into account:
/// - `FpsLimit::Off` -> `None`.
/// - V-Sync off -> exact `1 / fps`.
/// - V-Sync on and display refresh `<= fps` (within 0.5 Hz) -> `None` (hardware `Fifo` syncs 1:1 without clock beat).
/// - V-Sync on and display refresh is an integer multiple `k >= 2` of `fps` -> exact `k / refresh` vblank lock.
/// - V-Sync on and non-integer ratio (or unknown refresh) -> `1 / fps` while `Fifo` keeps presentation tear-free.
pub(crate) fn effective_frame_interval(
    limit: FpsLimit,
    vsync: bool,
    active_refresh_mhz: Option<u32>,
) -> Option<Duration> {
    let fps = limit.fps()?;
    let exact_target = Duration::from_secs_f64(1.0 / f64::from(fps));
    if !vsync {
        return Some(exact_target);
    }
    let Some(refresh_mhz) = active_refresh_mhz.filter(|&r| r > 0) else {
        return Some(exact_target);
    };
    let limit_mhz = f64::from(fps) * 1000.0;
    let refresh = f64::from(refresh_mhz);
    if limit_mhz + REFRESH_MATCH_TOLERANCE_MHZ >= refresh {
        return None;
    }
    let divisor = (refresh / limit_mhz).round().max(2.0);
    let synced_mhz = refresh / divisor;
    if (synced_mhz - limit_mhz).abs() <= REFRESH_MATCH_TOLERANCE_MHZ {
        Some(Duration::from_secs_f64(divisor * 1000.0 / refresh))
    } else {
        Some(exact_target)
    }
}

/// Chooses the target refresh rate (in millihertz) for exclusive full-screen mode selection so vanilla V-Sync
/// syncs directly to `fps_limit` when enabled:
/// 1. Exact refresh-rate match (within 0.5 Hz, e.g. 59.94/60 Hz for 60 FPS).
/// 2. Smallest integer multiple `k * fps` (e.g. 120 Hz for 60/40/30 FPS, 144 Hz for 72/48 FPS).
/// 3. Desktop refresh rate (or lowest mode `>= fps` if desktop is below `fps`).
pub(crate) fn preferred_fullscreen_refresh_mhz(
    listed: &[ListedMode],
    want_size: (u32, u32),
    desktop_refresh: Option<u32>,
    fps_limit: FpsLimit,
    vsync: bool,
) -> Option<u32> {
    if !vsync {
        return desktop_refresh;
    }
    let Some(fps) = fps_limit.fps() else {
        return desktop_refresh;
    };
    let Some(matched) = full_screen_mode(listed, want_size, desktop_refresh) else {
        return desktop_refresh;
    };
    let target_mhz = f64::from(fps) * 1000.0;
    let same_size_rates: Vec<u32> = listed
        .iter()
        .filter(|m| m.bits == matched.bits && m.width == matched.width && m.height == matched.height)
        .map(|m| m.refresh_millihertz)
        .filter(|&r| r > 0)
        .collect();

    // 1. Direct hardware refresh-rate match (e.g. 60 Hz or 59.94 Hz for 60 FPS).
    if let Some(&direct) = same_size_rates
        .iter()
        .filter(|&&r| (f64::from(r) - target_mhz).abs() <= REFRESH_MATCH_TOLERANCE_MHZ)
        .min_by_key(|&&r| r.abs_diff(fps * 1000))
    {
        return Some(direct);
    }

    // 2. Smallest integer multiple >= 2x of the FPS limit (e.g. 120 Hz for 60/40/30 FPS).
    if let Some(&multiple) = same_size_rates
        .iter()
        .filter(|&&r| {
            let rf = f64::from(r);
            if rf < target_mhz {
                return false;
            }
            let k = (rf / target_mhz).round();
            k >= 2.0 && ((rf / k) - target_mhz).abs() <= REFRESH_MATCH_TOLERANCE_MHZ
        })
        .min()
    {
        return Some(multiple);
    }

    // 3. Prefer desktop refresh if it is at least the FPS limit; otherwise highest mode >= limit, else desktop.
    if desktop_refresh.is_some_and(|r| f64::from(r) + REFRESH_MATCH_TOLERANCE_MHZ >= target_mhz) {
        return desktop_refresh;
    }
    same_size_rates
        .iter()
        .copied()
        .filter(|&r| f64::from(r) + REFRESH_MATCH_TOLERANCE_MHZ >= target_mhz)
        .min()
        .or(desktop_refresh)
}

fn sleep_until(deadline: Instant, oversleep_margin: &mut Duration) {
    loop {
        let now = Instant::now();
        let Some(remaining) = deadline.checked_duration_since(now) else {
            return;
        };
        if remaining <= *oversleep_margin {
            break;
        }
        let sleep_for = remaining - *oversleep_margin;
        let before = Instant::now();
        std::thread::sleep(sleep_for);
        let actual = before.elapsed();
        if let Some(overshoot) = actual.checked_sub(sleep_for) {
            // Exponential moving average of OS sleep overshoot keeps spin window tight across platforms.
            let prev_us = oversleep_margin.as_micros() as u64;
            let sample_us = (overshoot.as_micros() as u64).saturating_add(250);
            let updated_us = (prev_us * 7 + sample_us) / 8;
            *oversleep_margin = Duration::from_micros(updated_us).clamp(MIN_OVERSLEEP_MARGIN, MAX_OVERSLEEP_MARGIN);
        }
    }
    while Instant::now() < deadline {
        std::hint::spin_loop();
    }
}

/// Paces the main loop to [`FramePacer::limit`] before Bevy updates `Time<Real>`,
/// syncing to vanilla V-Sync and the active display refresh rate when V-Sync is enabled.
pub(crate) fn pace_frame(
    mut pacer: ResMut<FramePacer>,
    windows: Query<&Window, With<PrimaryWindow>>,
    monitors: Query<&Monitor, With<PrimaryMonitor>>,
) {
    if pacer.limit.fps().is_none() {
        return;
    }
    let window = windows.single().ok();
    let vsync = window.is_some_and(|w| is_vsync_present_mode(w.present_mode));
    let active_refresh_mhz = match window.map(|w| w.mode) {
        Some(WindowMode::Fullscreen(_, VideoModeSelection::Specific(v))) if v.refresh_rate_millihertz > 0 => {
            Some(v.refresh_rate_millihertz)
        }
        _ => monitors.single().ok().and_then(|m| m.refresh_rate_millihertz),
    };
    pacer.pace(vsync, active_refresh_mhz);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(width: u32, height: u32, hz: u32) -> ListedMode {
        ListedMode {
            width,
            height,
            bits: 32,
            refresh_millihertz: hz * 1000,
        }
    }

    #[test]
    fn off_limit_never_plans_a_wait() {
        let mut pacer = FramePacer::new(FpsLimit::Off);
        let t0 = Instant::now();
        assert_eq!(
            pacer.plan_wait(t0, effective_frame_interval(FpsLimit::Off, false, Some(60_000))),
            None
        );
        assert_eq!(
            pacer.plan_wait(
                t0 + Duration::from_millis(1),
                effective_frame_interval(FpsLimit::Off, true, Some(120_000))
            ),
            None
        );
    }

    #[test]
    fn limited_pacer_schedules_target_cadence_and_reanchors_after_stall() {
        let mut pacer = FramePacer::new(FpsLimit::Limited(60));
        let target = effective_frame_interval(FpsLimit::Limited(60), false, Some(60_000)).unwrap();
        let t0 = Instant::now();

        assert_eq!(pacer.plan_wait(t0, Some(target)), None);
        let deadline1 = pacer
            .plan_wait(t0 + Duration::from_millis(2), Some(target))
            .expect("must wait");
        assert_eq!(deadline1, t0 + target);
        let deadline2 = pacer
            .plan_wait(deadline1 + Duration::from_millis(3), Some(target))
            .expect("must wait");
        assert_eq!(deadline2, t0 + target * 2);

        // A long stall re-anchors without sleeping or burst catch-up.
        let stalled = deadline2 + Duration::from_millis(100);
        assert_eq!(pacer.plan_wait(stalled, Some(target)), None);
        let after_stall = pacer
            .plan_wait(stalled + Duration::from_millis(2), Some(target))
            .expect("must wait");
        assert_eq!(after_stall, stalled + target);
    }

    #[test]
    fn vsync_syncs_interval_to_display_vblank_multiples_and_yields_when_at_or_above_refresh() {
        // 60 FPS with VSync ON on 60 Hz or 59.94 Hz display: hardware VSync runs 1:1 (no competing software timer).
        assert_eq!(
            effective_frame_interval(FpsLimit::Limited(60), true, Some(60_000)),
            None
        );
        assert_eq!(
            effective_frame_interval(FpsLimit::Limited(60), true, Some(59_940)),
            None
        );
        assert_eq!(
            effective_frame_interval(FpsLimit::Limited(120), true, Some(60_000)),
            None
        );

        // 60 FPS with VSync ON on 119.88 Hz display: locks to exact 2-vblank interval (2 / 119.88s).
        let interval = effective_frame_interval(FpsLimit::Limited(60), true, Some(119_880)).unwrap();
        let expected = Duration::from_secs_f64(2.0 / 119.88);
        assert!(interval.abs_diff(expected) < Duration::from_micros(1));

        // 40 FPS with VSync ON on 120 Hz display: exact 3-vblank interval (25 ms).
        let interval_40 = effective_frame_interval(FpsLimit::Limited(40), true, Some(120_000)).unwrap();
        assert!(interval_40.abs_diff(Duration::from_millis(25)) < Duration::from_micros(1));

        // 30 FPS with VSync ON on 59.94 Hz display: exact 2-vblank interval (2 / 59.94s).
        let interval_30 = effective_frame_interval(FpsLimit::Limited(30), true, Some(59_940)).unwrap();
        assert!(interval_30.abs_diff(Duration::from_secs_f64(2.0 / 59.94)) < Duration::from_micros(1));

        // Non-integer ratio (60 FPS on 144 Hz) paces at 1/60s while Fifo keeps presentation tear-free.
        let interval_non_int = effective_frame_interval(FpsLimit::Limited(60), true, Some(144_000)).unwrap();
        assert!(interval_non_int.abs_diff(Duration::from_secs_f64(1.0 / 60.0)) < Duration::from_micros(1));

        // With VSync OFF, 60 FPS always paces at exact 1/60s even on a 60 Hz display.
        let interval_novsync = effective_frame_interval(FpsLimit::Limited(60), false, Some(60_000)).unwrap();
        assert!(interval_novsync.abs_diff(Duration::from_secs_f64(1.0 / 60.0)) < Duration::from_micros(1));
    }

    #[test]
    fn preferred_fullscreen_refresh_selects_direct_or_integer_multiple_when_vsync_and_limit_enabled() {
        let modes = [mode(1920, 1080, 60), mode(1920, 1080, 120), mode(1920, 1080, 144)];
        // VSync OFF or FpsLimit OFF keeps desktop refresh (144 Hz).
        assert_eq!(
            preferred_fullscreen_refresh_mhz(&modes, (1920, 1080), Some(144_000), FpsLimit::Limited(60), false),
            Some(144_000)
        );
        assert_eq!(
            preferred_fullscreen_refresh_mhz(&modes, (1920, 1080), Some(144_000), FpsLimit::Off, true),
            Some(144_000)
        );
        // VSync ON + 60 FPS selects exact 60 Hz mode.
        assert_eq!(
            preferred_fullscreen_refresh_mhz(&modes, (1920, 1080), Some(144_000), FpsLimit::Limited(60), true),
            Some(60_000)
        );
        // VSync ON + 120 FPS selects exact 120 Hz mode.
        assert_eq!(
            preferred_fullscreen_refresh_mhz(&modes, (1920, 1080), Some(144_000), FpsLimit::Limited(120), true),
            Some(120_000)
        );
        // VSync ON + 40 FPS selects 120 Hz (3x multiple).
        assert_eq!(
            preferred_fullscreen_refresh_mhz(&modes, (1920, 1080), Some(144_000), FpsLimit::Limited(40), true),
            Some(120_000)
        );
        // VSync ON + 72 FPS selects 144 Hz (2x multiple).
        assert_eq!(
            preferred_fullscreen_refresh_mhz(&modes, (1920, 1080), Some(144_000), FpsLimit::Limited(72), true),
            Some(144_000)
        );
        // VSync ON + 30 FPS selects 60 Hz (smallest integer multiple = 2x).
        assert_eq!(
            preferred_fullscreen_refresh_mhz(&modes, (1920, 1080), Some(144_000), FpsLimit::Limited(30), true),
            Some(60_000)
        );
        // VSync ON + 45 FPS (no exact match or multiple) keeps desktop refresh (144 Hz >= 45 Hz).
        assert_eq!(
            preferred_fullscreen_refresh_mhz(&modes, (1920, 1080), Some(144_000), FpsLimit::Limited(45), true),
            Some(144_000)
        );
    }

    #[test]
    fn from_settings_prefers_env_override_over_paragon_ini() {
        let dir = std::env::temp_dir().join(format!("paragon-fps-limit-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let options_file = dir.join("options.ini");
        std::fs::write(dir.join("paragon.ini"), "[Launcher]\nFpsLimit = 60\n").unwrap();

        let mut settings = Settings {
            options_file: Some(options_file),
            ..Default::default()
        };
        assert_eq!(FramePacer::from_settings(&settings).limit(), FpsLimit::Limited(60));

        settings.graphics.fps_limit = Some(FpsLimit::Limited(90));
        assert_eq!(FramePacer::from_settings(&settings).limit(), FpsLimit::Limited(90));

        settings.graphics.fps_limit = Some(FpsLimit::Off);
        assert_eq!(FramePacer::from_settings(&settings).limit(), FpsLimit::Off);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
