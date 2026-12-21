use super::{Options, option_text};
use crate::gui::panels::openers::index;

/// The modes the resolution picker lists (a stand-in for the device's), and the anti-aliasing sample counts.
const RESOLUTIONS: [(u32, u32); 14] = [
    (1280, 720),
    (1920, 1080),
    (1920, 1200),
    (2560, 1080),
    (2560, 1440),
    (3440, 1440),
    (3840, 1080),
    (3840, 1200),
    (3840, 1600),
    (3840, 2160),
    (3840, 2400),
    (5120, 1440),
    (5120, 2160),
    (7680, 2160),
];
pub(super) const SAMPLES: [i32; 4] = [0, 2, 4, 8];

/// The movie's resolution choice, an index in the resolutions listed (`CClientOptions` +0x8C0, read by
/// `ApplyVideoSelections` 0x005DEE14).
pub(super) const SCREEN_RES_INDEX: &str = "ScreenResIndex";

/// The movie's anti-aliasing choice, an index in the levels listed (`CClientOptions` +0x90C, read by
/// `ApplyVideoSelections` 0x005DEF4F).
pub(super) const ANTIALIAS_INDEX: &str = "AntialiasIndex";

/// The options whose change `ApplyChangedOptions` (0x005E1370) answers with `SetDisplayMode`, in the order it compares
/// them (0x005E1CF0, 0x005E1DE6, 0x005E1EE0).
const DISPLAY_MODE_OPTIONS: [&str; 3] = [
    "VideoOptions.ResolutionWidth",
    "VideoOptions.ResolutionHeight",
    "VideoOptions.FullScreen",
];

/// The options whose change, the mode unchanged, `ApplyChangedOptions` answers with the device's reset (0x005E2165,
/// 0x005E2289; `g_graphics` slot 0xE0 at 0x005E2591).
const DEVICE_RESET_OPTIONS: [&str; 2] = ["VideoOptions.AntialiasingLevel", "VideoOptions.UseVSync"];

/// The mode the device is given (`EclipseGame::SetDisplayMode` 0x004027E0, `D3DGraphicsDriver::SetDisplayMode`
/// 0x0086ADF0): the back buffer's size and whether it is windowed (the driver's +0x130, stored at 0x0086AE09, and the
/// request's `pp.Windowed`, +0x30, at 0x0086AE42).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayMode {
    pub width: u32,
    pub height: u32,
    pub windowed: bool,
}

/// What an OK asks of the display (`ApplyChangedOptions` 0x005E1370, [`Options::changed_display`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayChange {
    /// `SetDisplayMode` with the options' mode.
    Mode(DisplayMode),
    /// The device reset as it is (`g_graphics` slot 0xE0): the vsync and the multisampling taken again.
    Reset,
}

/// A full-screen mode a display lists: its size, bits per pixel and refresh rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListedMode {
    pub width: u32,
    pub height: u32,
    pub bits: u16,
    pub refresh_millihertz: u32,
}

/// The bits per pixel of the format the listed modes are matched against (`FindClosestDisplayResolution` 0x00866250, a
/// mode's +0xC with the request's +8, 0x008662E9): the creation parameters' format, A8R8G8B8 (0x15) where none is asked
/// (`ApplyCreationParameterDefaults` 0x00865420), 32 bits per pixel; the adapter's list holds the modes of X8R8G8B8
/// alone (`CD3DEnumeration::EnumerateAdapters` 0x0086DC80), 32 bits per pixel too. The display's mode list (winit's)
/// gives a mode's format as its bits per pixel.
const FULL_SCREEN_BITS: u16 = 32;

/// The least width and height of a mode the adapter's list keeps: `CD3DEnumeration::CD3DEnumeration` (0x0086D630) sets
/// its minWidth 800 and minHeight 600, which `EnumerateAdapters` (0x0086DC80) holds each enumerated mode to (its
/// maximums and the refresh's bounds are the widest a value can be: no bound).
const LEAST_LISTED_SIZE: (u32, u32) = (800, 600);

/// The distance `FindClosestDisplayResolution` (0x00866250) starts from (0x0086627A): a mode farther than this is never
/// taken.
const CLOSEST_RESOLUTION_LIMIT: i32 = 100_000;

/// The full-screen mode the device is made or changed at (`AcquireGraphicsDriver` 0x00865860 at the start,
/// `D3DGraphicsDriver::SetDisplayMode` 0x0086ADF0 after, both through `FitCreationParametersToMode` 0x00866E00), from
/// the modes of [`FULL_SCREEN_BITS`] at least [`LEAST_LISTED_SIZE`]. Ties follow the adapter order of
/// `CD3DEnumeration::EnumerateAdapters` (0x0086DC80, `DisplayModeLess` at 0x0086BF10), wider first, then taller,
/// then higher refresh.
///
/// - The size: `D3DGraphicsDriverManager::FindClosestDisplayResolution` (0x00866250): of the adapter's modes, the first
///   with the least |dw| + |dh| from the wanted size (a later one only where strictly nearer, under
///   [`CLOSEST_RESOLUTION_LIMIT`]; an exact size ends the search). Each unsigned difference is cast to a 32-bit int
///   before its `abs` and the sum is an int, all wrapping (0x00866250): a width of `u32::MAX` against 0 is -1, 1 away. None where the adapter lists no mode (the request
///   handed back, false).
/// - The refresh rate: `SetDisplayMode` zeroes its match options' refresh rate (+0x34, 0x0086AE57), as
///   `AcquireGraphicsDriver` does its own (the fourteenth, 0), so `FitCreationParametersToMode` (0x00866E00) takes
///   neither the request's rate (option 1, 0x00867520) nor the one nearest it (option 2, 0x00867531) but starts from
///   the desktop's (0x00867536: [ESP+0x68], the RefreshRate of the mode the adapter's `GetAdapterDisplayMode`, the
///   Direct3D object's slot +0x20, wrote at 0x00866E41) and takes, of the adapter's modes of that size, the first with
///   the least |refresh - desktop's|, an exact rate ending the search (0x008675CC to 0x008675E7). The search starts
///   from a distance of 100000 Hz (0x0086755B), which no two rates a display lists are apart, so it is left out. With
///   no desktop rate known (winit's `None`; the exe's 0 skips the search, 0x00867544), the size's first in the
///   adapter's list.
pub fn full_screen_mode(listed: &[ListedMode], want: (u32, u32), desktop_refresh: Option<u32>) -> Option<ListedMode> {
    use std::cmp::Reverse;

    let (min_width, min_height) = LEAST_LISTED_SIZE;
    let desktop = desktop_refresh.filter(|&r| r != 0);
    listed
        .iter()
        .copied()
        .filter(|m| m.bits == FULL_SCREEN_BITS && m.width >= min_width && m.height >= min_height)
        .filter_map(|m| {
            let apart = |have: u32, want: u32| (have.wrapping_sub(want) as i32).wrapping_abs();
            let distance = apart(m.width, want.0).wrapping_add(apart(m.height, want.1));
            (distance < CLOSEST_RESOLUTION_LIMIT).then_some((distance, m))
        })
        .min_by_key(|(distance, m)| {
            (
                *distance,
                Reverse(m.width),
                Reverse(m.height),
                desktop.map_or(0, |r| m.refresh_millihertz.abs_diff(r)),
                Reverse(m.refresh_millihertz),
            )
        })
        .map(|(_, m)| m)
}

impl Options {
    /// The UseVSync option as it is now (+0x450), which the load and the apply copy into the global.
    pub(super) fn use_vsync_option(&self) -> bool {
        self.number("VideoOptions.UseVSync") != 0.0
    }

    /// The display's part of `CClientOptions::ApplyChangedOptions` (0x005E1370), each option's text compared with the
    /// one kept (0x004C0E50 on the two attributes' slot +0x30 texts): ResolutionWidth (0x005E1E09), then
    /// ResolutionHeight (0x005E1F46), then FullScreen (0x005E206A), the first that differs giving
    /// `EclipseGame::SetDisplayMode` (0x004027E0) the options' width (+0x420), height (+0x430) and whether the mode is
    /// windowed (FullScreen +0x410 zero, `SETZ` at 0x005E223F), 0x005E2232 to 0x005E2262; with none of them changed, a
    /// changed AntialiasingLevel (0x005E239B) or UseVSync (0x005E24EE) resets the device (`g_graphics` slot 0xE0,
    /// 0x005E264D). Nothing changed asks for nothing.
    pub fn changed_display(&self) -> Option<DisplayChange> {
        let changed = |option: &str| option_text(&self.kept, option) != option_text(&self.values, option);
        if DISPLAY_MODE_OPTIONS.iter().any(|o| changed(o)) {
            Some(DisplayChange::Mode(self.display_mode()))
        } else if DEVICE_RESET_OPTIONS.iter().any(|o| changed(o)) {
            Some(DisplayChange::Reset)
        } else {
            None
        }
    }

    /// Option text parsed as `u32`, `0` where missing or unparseable.
    fn parse_u32(&self, option: &str) -> u32 {
        self.text(option).and_then(|t| t.trim().parse().ok()).unwrap_or(0)
    }

    /// The mode `ApplyChangedOptions` (0x005E1370, 0x005E2232-0x005E2262) and the graphics' start
    /// (`EclipseGame::InitializeGraphics` 0x0040E4F0, 0x0040E588-0x0040E5B0) give the device: ResolutionWidth (+0x420)
    /// and ResolutionHeight (+0x430) as read (`SmartData::Attribute::Get`, a number of the text, 0 where it is none),
    /// windowed where FullScreen (+0x410) is 0.
    pub fn display_mode(&self) -> DisplayMode {
        DisplayMode {
            width: self.parse_u32("VideoOptions.ResolutionWidth"),
            height: self.parse_u32("VideoOptions.ResolutionHeight"),
            windowed: self.number("VideoOptions.FullScreen") == 0.0,
        }
    }

    /// The display change the last OK asked for, taken by the app to apply (`SetDisplayMode` or the device's reset).
    pub fn take_display_change(&mut self) -> Option<DisplayChange> {
        self.display_change.take()
    }

    /// Alt+Enter (`Eclipse::PlatformWin32::OnWindowMessage` 0x00414970, WM_SYSKEYUP with VK_RETURN, 0x00414E76): the
    /// FullScreen byte (+0x410) set to whether it was 0 (`SETZ` 0x00414E9E, slot +0x54 0x00414EA4), then a
    /// `CommitOptionsMessage` (vtable 0x00AE00EC) sent to the client options at once (`Messages::Send` 0x004D20C0),
    /// which is [`Self::commit_options_message`]: the caller sends it.
    pub fn toggle_full_screen(&mut self) {
        let full_screen = self.number("VideoOptions.FullScreen") != 0.0;
        self.set("VideoOptions.FullScreen", if full_screen { "0" } else { "1" });
    }

    /// The window's size, for the resolution the file does not give.
    pub fn set_window(&mut self, size: (u32, u32)) {
        self.window = size;
    }

    /// Sets the display resolutions enumerated from the graphics adapter (`BuildResolutionChoices` 0x005E40F0),
    /// filtering out sizes smaller than 800 x 600, sorting ascending and deduplicating.
    pub fn set_display_resolutions(&mut self, modes: impl IntoIterator<Item = (u32, u32)>) {
        let (min_w, min_h) = LEAST_LISTED_SIZE;
        let mut list: Vec<(u32, u32)> = modes.into_iter().filter(|&(w, h)| w >= min_w && h >= min_h).collect();
        list.sort_unstable();
        list.dedup();
        self.display_resolutions = list;
    }

    fn base_resolutions(&self) -> &[(u32, u32)] {
        if self.display_resolutions.is_empty() {
            &RESOLUTIONS
        } else {
            &self.display_resolutions
        }
    }

    /// The resolutions listed: the adapter's (or built-in presets) merged with the current configured size.
    fn resolutions(&self) -> impl Iterator<Item = (u32, u32)> {
        with_current(self.base_resolutions(), self.size())
    }

    /// The size the game makes its window's client area at start: `PlatformWin32` slot 3 (0x00416760) creates the
    /// window through 0x00413B10 (AdjustWindowRectEx over that client rect, centred on the desktop) at the client
    /// options' +0x420 and +0x430 (`VideoOptions.ResolutionWidth`/`ResolutionHeight`, 1024 by 768 by default; DAOLib
    /// dev/GUI.md), and the device's windowed reset (0x00865B40) keeps it at least 200 by 200. The interface's movies
    /// are laid out against it (NoScale, 0x005111B0), so the window's size is what sets how large they look.
    pub fn resolution(&self) -> (u32, u32) {
        (
            self.parse_u32("VideoOptions.ResolutionWidth").max(200),
            self.parse_u32("VideoOptions.ResolutionHeight").max(200),
        )
    }

    /// Whether the game waits for the display's refresh: `VideoOptions.UseVSync`, kept by `ApplyVideoSelections`
    /// (0x005DEE10, its last store, 0x005DF071) in 0x00C1EB50, which the device's reset (`ResetDevice` 0x00865B40,
    /// 0x00865B83) turns into the present parameters' PresentationInterval: DEFAULT (0, the display's refresh) when it
    /// is set, IMMEDIATE (0x80000000) when not. The option at CClientOptions+0x450 that store reads is UseVSync (its
    /// name, 0x005EB6B1; `LoadFromDragonAgeIni` also writes 0x00C1EB50, at 0x005E66A1, and the options' apply takes a
    /// changed UseVSync to the graphics' slot 0xE0). The RefreshRate and the triple buffering are the full-screen
    /// device's and go unused here (a windowed device's refresh is the desktop's). The global is the option as last
    /// applied (the save's `ApplyVideoSelections` or the load): a change on the screen waits for OK, and neither a show
    /// nor a close sets it.
    pub fn vsync(&self) -> bool {
        self.use_vsync
    }

    /// `CClientOptions::ApplyVideoSelections` (0x005DEE10), the save's first act: the screen's choices made the
    /// options. The resolution chosen ([`SCREEN_RES_INDEX`], +0x8C0) becomes ResolutionWidth and ResolutionHeight
    /// (+0x420, +0x430) from the resolutions listed, and the anti-aliasing chosen ([`ANTIALIAS_INDEX`], +0x90C)
    /// AntialiasingLevel (+0x4D0); a choice below 0 or past its list's end changes nothing (the `JL` and `JGE` at
    /// 0x005DEE24/0x005DEE4C, 0x005DEF5E/ 0x005DEF8D). The lists are built again from the options
    /// (`BuildResolutionChoices`), so a choice applied is spent. The refresh rate's and +0x92C's choices are the
    /// device's lists, which Paragon does not offer; the vsync's global is [`Self::vsync`].
    pub(super) fn apply_video_selections(&mut self) {
        let chosen = |o: &Self, key: &str| {
            o.values
                .get(key)
                .and_then(|v| v.trim().parse::<i64>().ok())
                .and_then(|i| usize::try_from(i).ok())
        };
        if let Some((w, h)) = chosen(self, SCREEN_RES_INDEX).and_then(|i| self.resolutions().nth(i)) {
            self.values.insert("VideoOptions.ResolutionWidth".into(), w.to_string());
            self.values
                .insert("VideoOptions.ResolutionHeight".into(), h.to_string());
        }
        if let Some(s) = chosen(self, ANTIALIAS_INDEX).and_then(|i| self.samples().get(i).copied()) {
            self.values
                .insert("VideoOptions.AntialiasingLevel".into(), s.to_string());
        }
        self.build_resolution_choices();
        // The global from UseVSync, whatever the choices (0x005DF064-0x005DF071).
        self.use_vsync = self.use_vsync_option();
    }

    /// The texture quality the start-up gives `SetTextureQuality` (0x00459060): `VideoOptions.TexturePack`, the client
    /// option at +0x4A0, as read and unclamped (`EclipseGame::InitializeGraphics` 0x0040E4F0, 0x0040E601 to
    /// 0x0040E60D), unlike the graphics detail it clamps just before (core's `shadow_maps::graphics_detail_of`).
    pub fn texture_quality(&self) -> i32 {
        self.number("VideoOptions.TexturePack") as i32
    }

    /// The configured size (the file's, else the window's).
    fn size(&self) -> (u32, u32) {
        let n = |k: &str| self.values.get(k).and_then(|t| t.parse::<u32>().ok());
        match (n("VideoOptions.ResolutionWidth"), n("VideoOptions.ResolutionHeight")) {
            (Some(w), Some(h)) => (w, h),
            _ => self.window,
        }
    }

    /// Sets the anti-aliasing sample counts supported by the graphics adapter (e.g. `[0, 2, 4]` on macOS Metal where
    /// 8x MSAA is unsupported), always including `0`, sorted ascending and deduplicated.
    pub fn set_antialias_samples(&mut self, samples: impl IntoIterator<Item = i32>) {
        let mut list: Vec<i32> = samples.into_iter().filter(|&s| s >= 0).collect();
        list.push(0);
        list.sort_unstable();
        list.dedup();
        self.antialias_samples = list;
    }

    /// The anti-aliasing levels listed: the adapter's supported counts when set, else the built-in stand-ins merged
    /// with the current one.
    fn samples(&self) -> Vec<i32> {
        if self.antialias_samples.is_empty() {
            with_current(&SAMPLES, self.sample_count()).collect()
        } else {
            self.antialias_samples.clone()
        }
    }

    fn antialias_choice_index(&self) -> String {
        if let Some(pending) = self.values.get(ANTIALIAS_INDEX) {
            return pending.clone();
        }
        let current = self.sample_count();
        if self.antialias_samples.is_empty() {
            return SAMPLES
                .binary_search(&current)
                .unwrap_or_else(|insertion| insertion)
                .to_string();
        }
        // Clamp to the highest supported sample count `<= current` (matching the renderer's MSAA fallback).
        let idx = self.antialias_samples.iter().rposition(|&s| s <= current).unwrap_or(0);
        idx.to_string()
    }

    fn sample_count(&self) -> i32 {
        self.number("VideoOptions.AntialiasingLevel") as i32
    }

    /// `ClientOptions.<rest>` as the movie reads it.
    pub fn get(&self, rest: &[&str]) -> Option<String> {
        match rest {
            [SCREEN_RES_INDEX] => Some(self.choice_index(SCREEN_RES_INDEX, self.base_resolutions(), || self.size())),
            ["ScreenResList", n] => {
                let (w, h) = self.resolutions().nth(index(n)?)?;
                Some(format!("{w} x {h}{}", aspect_ratio_suffix(w, h)))
            }
            [ANTIALIAS_INDEX] => Some(self.antialias_choice_index()),
            ["AntialiasList", n] => self.samples().get(index(n)?).map(ToString::to_string),
            [section, key] => self.text(&format!("{section}.{key}")).map(str::to_owned),
            _ => None,
        }
    }

    fn choice_index<T: Ord>(&self, key: &str, base: &[T], current: impl FnOnce() -> T) -> String {
        self.values.get(key).cloned().unwrap_or_else(|| {
            base.binary_search(&current())
                .unwrap_or_else(|insertion| insertion)
                .to_string()
        })
    }

    /// The size of a list the movie counts.
    pub fn count(&self, list: &str) -> Option<usize> {
        match list {
            "ScreenResList" => Some(self.resolutions().count()),
            "AntialiasList" => Some(self.samples().len()),
            _ => None,
        }
    }

    /// `Renderer::SetLowEndHardwareMode` (0x004591C0), which the renderer's start (`StartRenderer` 0x00529D44) calls
    /// with whether the device lacks the capability it asks for (slot 0xC with 3 on the device's caps, 0x00529D2C):
    /// `g_lowEndHardwareMode` (0x00C1EB51) takes it, then for a low-end device the detail is 0
    /// (`SetGraphicsDetailLevel(0)`, 0x004591D6) and, the client options being there,
    /// `VideoOptions.GraphicsDetailLevel` (+0x4F0) is set to 0 and `ForceLowSettings` (+0x500) to 1 (slot 0x54,
    /// 0x004591F3 and 0x00459206); for any other device `ForceLowSettings` is set to 0 (0x0045921F), whatever the file
    /// said. Here the options are the client options, and the detail the start-up then applies is the option's, so a
    /// low-end device starts at 0. The flag also makes every later `SetGraphicsDetailLevel` apply 0 (0x00458EBD);
    /// Paragon's device has the capability (the app's `load` gives false), so that is never the case.
    pub fn set_low_end_hardware_mode(&mut self, low_end: bool) {
        /// The level a low-end device is given: the 0 pushed at 0x004591D4 and 0x004591F1.
        const LOW_END_DETAIL: &str = "0";
        /// `ForceLowSettings` for a low-end device: the 1 pushed at 0x00459204.
        const FORCED: &str = "1";
        /// `ForceLowSettings` for any other device: the 0 pushed at 0x0045921D.
        const NOT_FORCED: &str = "0";
        if low_end {
            self.set("VideoOptions.GraphicsDetailLevel", LOW_END_DETAIL);
            self.set("VideoOptions.ForceLowSettings", FORCED);
        } else {
            self.set("VideoOptions.ForceLowSettings", NOT_FORCED);
        }
    }

    /// `CClientOptions::BuildResolutionChoices` (0x005E40F0): the resolutions and anti-aliasing levels listed are made
    /// again from the options, and each choice set back to the current one's place (its index set to 0, then to the
    /// entry equal to the option). Here the lists and the current places are derived from the options ([`Self::get`]),
    /// so a choice not yet applied is dropped.
    pub(super) fn build_resolution_choices(&mut self) {
        self.values.remove(SCREEN_RES_INDEX);
        self.values.remove(ANTIALIAS_INDEX);
    }
}

/// Aspect-ratio label suffix matching `CClientOptions::BuildResolutionChoices` (0x005E40F0, `MatchesAspectRatio`
/// with tolerance `1e-6f`), extended with common ultrawide (`21:9`, `32:10`, `32:9`) ratios.
fn aspect_ratio_suffix(w: u32, h: u32) -> &'static str {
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

/// The sorted choices, with the current value inserted if it is absent from the sorted base.
fn with_current<T: Copy + Ord>(base: &[T], current: T) -> impl Iterator<Item = T> {
    let (index, extra) = match base.binary_search(&current) {
        Ok(index) => (index, None),
        Err(index) => (index, Some(current)),
    };
    let (before, after) = base.split_at(index);
    before.iter().copied().chain(extra).chain(after.iter().copied())
}
