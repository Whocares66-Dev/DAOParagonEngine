//! The game's options (issue #19; the Options screen is gui_options.rs): what the player's profile holds, and Paragon's changes.
//!
//! **Where the values come from.** The game keeps its options in `Documents\BioWare\Dragon Age\Settings\DragonAge.ini` (found as
//! `PARAGON_DOCUMENTS` or the profile folder says, OneDrive's too), sections `GameOptions`, `AudioOptions`, `VideoOptions`,
//! `ControlOptions` and `OnlineOptions`; the movie reads each as `ClientOptions.<section>.<key>` (DAOLib dev/GUI.md, "Changing
//! one of the game's movies": `OptionsUtils.MakeOptionToggleInit("GameOptions.ShowGore", ...)`, and the clicks as
//! `ClientOptions.SetClientOptionMessage <option> <value>`, OK as `ClientOptions.CommitOptions`, Restore Defaults as
//! `ClientOptions.RestoreDefaults <tab>`, the tabs numbered Game 0, Online 1, Controls 2, Audio 3, Video 4). That file is never
//! written. What the player changes here is kept in Paragon's own file, `%LOCALAPPDATA%\Paragon\options.ini` (the keys that differ
//! from the game's), and read over the game's values.
//!
//! **What takes effect.** The difficulty (`GetGameDifficulty`), the subtitles, the damage numbers (floaty.rs), and the sound
//! volumes and switches (mixer.rs, audio.rs). The rest ([`NOT_USED`]) show the game's values and change what they show only: nothing is done with them, and
//! the screen says so. The window starts at the file's resolution as the game's does
//! ([`Options::resolution`]; PARAGON_SIZE overrides it), windowed; a change of it or of the mode is not applied, the lists of resolutions and anti-aliasing levels are stand-ins for the device's.
//!
//! A change is live (the engine's options object is changed by `SetClientOptionMessage` at once) but kept only by OK: leaving
//! every close of the screen puts the kept values back, and its show takes the live ones as the backup (options_menu.rs; GUIOptions::OnShow 0x0072EBE0, Close 0x0072EC00, DAOLib dev/GUI.md).

// What the Options screen alone uses is not used in a build without the interface.
#![cfg_attr(not(feature = "gui"), allow(dead_code))]

use bevy::prelude::*;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The values of every option as `Section.Key`.
type Values = BTreeMap<String, String>;

/// The options the game keeps, with the values it starts with, by tab group (the movie's: Game 0, Online 1, Controls 2,
/// Audio 3, Video 4). Stand-ins where the file lacks a key: the engine's own defaults are in `CClientOptions` and not read.
const DEFAULTS: &[(i32, &str, &str)] = &[
    (0, "GameOptions.DifficultyLevel", "1"),
    (0, "GameOptions.PlotAssist", "1"),
    (0, "GameOptions.SubtitlesLevel", "0"),
    (0, "GameOptions.ShowGore", "1"),
    (0, "GameOptions.ShowTutorials", "1"),
    (0, "GameOptions.AutoPauseCombat", "0"),
    (0, "GameOptions.AutoSave", "1"),
    (0, "GameOptions.LootShimmer", "1"),
    (0, "GameOptions.ShowPartyDamageNumbers", "1"),
    (0, "GameOptions.ShowHostileDamageNumbers", "1"),
    (0, "GameOptions.ShowSpecialMoveFloaties", "1"),
    (0, "GameOptions.RevealPlotHelp", "0"),
    (1, "OnlineOptions.EnableOnlineTelemetry", "0"),
    (1, "OnlineOptions.AutoDownloadOldEntitlements", "0"),
    (1, "OnlineOptions.AutoScreenshots", "0"),
    (1, "OnlineOptions.AutoScreenshotsNotification", "0"),
    (1, "OnlineOptions.AutoUploadScreenshot", "0"),
    (1, "OnlineOptions.AutoUploadProfile", "0"),
    (2, "ControlOptions.MouseSensitivity", "1"),
    (2, "ControlOptions.MouseZoomSensitivity", "2"),
    (2, "ControlOptions.InvertXAxis", "0"),
    (2, "ControlOptions.InvertYAxis", "0"),
    (2, "ControlOptions.SwapMouseButtons", "0"),
    (3, "AudioOptions.SFXDisabled", "0"),
    (3, "AudioOptions.MusicDisabled", "0"),
    (3, "AudioOptions.DialogDisabled", "0"),
    (3, "AudioOptions.UseStereoSound", "0"),
    (3, "AudioOptions.SoundFXVolume", "10"),
    (3, "AudioOptions.DialogVolume", "10"),
    (3, "AudioOptions.MusicVolume", "10"),
    (4, "VideoOptions.ResolutionWidth", "1024"),
    (4, "VideoOptions.ResolutionHeight", "768"),
    (4, "VideoOptions.FullScreen", "1"),
    (4, "VideoOptions.UseVSync", "1"),
    (4, "VideoOptions.Gamma", "0.5"),
    (4, "VideoOptions.TexturePack", "2"),
    (4, "VideoOptions.GraphicsDetailLevel", "2"),
    (4, "VideoOptions.AntialiasingLevel", "0"),
    (4, "VideoOptions.EnableFrameBufferEffects", "1"),
    (4, "VideoOptions.ForceLowSettings", "0"),
    (4, "VideoOptions.EnableShadows", "1"),
    (4, "VideoOptions.UseTrilinearFiltering", "0"),
    (4, "VideoOptions.AnisotropicFilteringLevel", "0"),
    (4, "VideoOptions.DisableMRT", "0"),
    (4, "VideoOptions.RefreshRate", "60"),
    (4, "VideoOptions.UseTripleBuffering", "0"),
    (4, "VideoOptions.UseDesktopGamma", "0"),
    (4, "VideoOptions.DisableAspectRatioCorrection", "0"),
    (3, "AudioOptions.SoundDisabled", "0"),
    (3, "AudioOptions.MusicSystemDisabled", "0"),
    (1, "OnlineOptions.EnableOnlineFeatures", "0"),
    (1, "OnlineOptions.AutoDownloadOffers", "0"),
];

/// The modes the resolution picker lists (a stand-in for the device's), and the anti-aliasing sample counts.
const RESOLUTIONS: [(u32, u32); 10] = [
    (800, 600),
    (1024, 768),
    (1280, 720),
    (1280, 1024),
    (1366, 768),
    (1600, 900),
    (1920, 1080),
    (1920, 1200),
    (2560, 1440),
    (3840, 2160),
];
const SAMPLES: [i32; 4] = [0, 2, 4, 8];

/// The options Paragon does not act on, with their label's and their tooltip's string in the talk table (the movie's
/// `Localization.Strings.LOC_*`, whose ids the movie asks `GetTlkString` for): the screen shows the game's value and the
/// option does nothing, and says so: a `*` after the label and a line in the tooltip ([`annotate`]). What Paragon does act on
/// is the difficulty, the subtitles, the damage numbers and the sound's switches and volumes.
const NOT_USED: &[(&str, u32, u32)] = &[
    ("GameOptions.PlotAssist", 325579, 394667),
    ("GameOptions.ShowGore", 325577, 394668),
    ("GameOptions.ShowTutorials", 325578, 394675),
    ("GameOptions.AutoPauseCombat", 325581, 394669),
    ("GameOptions.AutoSave", 325582, 394670),
    ("GameOptions.LootShimmer", 400704, 400705),
    ("GameOptions.ShowSpecialMoveFloaties", 393717, 394674),
    ("ControlOptions.MouseSensitivity", 325589, 394676),
    ("ControlOptions.MouseZoomSensitivity", 325590, 394677),
    ("ControlOptions.InvertXAxis", 325591, 394678),
    ("ControlOptions.InvertYAxis", 325592, 394679),
    ("ControlOptions.SwapMouseButtons", 393718, 394680),
    ("AudioOptions.UseStereoSound", 400511, 400512),
    ("VideoOptions.FullScreen", 325599, 394688),
    ("ScreenResIndex", 325600, 394687),
    ("VideoOptions.UseVSync", 325602, 394690),
    ("VideoOptions.Gamma", 325606, 394689),
    ("VideoOptions.TexturePack", 376831, 394692),
    ("VideoOptions.GraphicsDetailLevel", 376830, 394691),
    ("VideoOptions.EnableFrameBufferEffects", 325611, 395035),
    ("AntialiasIndex", 325616, 395034),
    ("OnlineOptions.EnableOnlineTelemetry", 376834, 395675),
    ("OnlineOptions.AutoDownloadOldEntitlements", 376837, 395680),
    ("OnlineOptions.AutoScreenshots", 377347, 395681),
    ("OnlineOptions.AutoScreenshotsNotification", 398680, 398681),
    ("OnlineOptions.AutoUploadScreenshot", 376838, 395682),
    ("OnlineOptions.AutoUploadProfile", 376840, 395684),
];

/// A string of the talk table as the options movie reads it: the label or tooltip of an option Paragon does not act on says so.
pub fn annotate(id: u32, text: String) -> String {
    if NOT_USED.iter().any(|(_, label, _)| *label == id) {
        format!("{text} *")
    } else if NOT_USED.iter().any(|(_, _, tooltip)| *tooltip == id) {
        format!(
            "{text}

* Paragon does not use this setting yet: it shows the game's value and changes nothing."
        )
    } else {
        text
    }
}

/// The game's options as the screen reads them.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// The game's own file (never written).
    game: Values,
    /// Now, and as last kept.
    values: Values,
    kept: Values,
    loaded: bool,
    /// The window's size, which the resolution list holds when the file does not.
    window: (u32, u32),
}

/// The folders the player's `Dragon Age` documents may be in.
fn documents() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = std::env::var_os("PARAGON_DOCUMENTS")
        .map(Into::into)
        .into_iter()
        .collect();
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for base in [home.join("Documents"), home.join("OneDrive").join("Documents")] {
            roots.push(base.join("BioWare").join("Dragon Age"));
        }
    }
    roots
}

/// A file of the player's `Settings` folder (KeyBindings.ini), the first of the documents' folders that has it.
pub fn settings_file(name: &str) -> Option<PathBuf> {
    documents()
        .into_iter()
        .map(|r| r.join("Settings").join(name))
        .find(|p| p.is_file())
}

/// Paragon's own options file.
fn own_file() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("PARAGON_OPTIONS") {
        return Some(p.into());
    }
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Paragon").join("options.ini"))
}

/// A value of the game's own DragonAge.ini (`Section.Key`), read now; the file is never written.
pub fn game_value(key: &str) -> Option<String> {
    documents()
        .iter()
        .filter_map(|r| std::fs::read_to_string(r.join("Settings").join("DragonAge.ini")).ok())
        .map(|t| parse(&t))
        .next()?
        .get(key)
        .cloned()
}

/// An ini's `Section.Key` values.
fn parse(text: &str) -> Values {
    let mut out = Values::new();
    let mut section = String::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.to_owned();
        } else if let Some((k, v)) = line.split_once('=')
            && !section.is_empty()
        {
            out.insert(format!("{section}.{}", k.trim()), v.trim().to_owned());
        }
    }
    out
}

impl Options {
    /// The game's file with Paragon's kept changes over it.
    pub fn load() -> Self {
        let game = documents()
            .iter()
            .filter_map(|r| std::fs::read_to_string(r.join("Settings").join("DragonAge.ini")).ok())
            .map(|t| parse(&t))
            .next()
            .unwrap_or_default();
        let mut values = game.clone();
        if let Some(own) = own_file().and_then(|p| std::fs::read_to_string(p).ok()) {
            values.extend(parse(&own));
        }
        Self {
            game,
            kept: values.clone(),
            values,
            loaded: true,
            window: (0, 0),
        }
    }

    pub fn loaded(&self) -> bool {
        self.loaded
    }

    /// The window's size, for the resolution the file does not give.
    pub fn set_window(&mut self, size: (u32, u32)) {
        self.window = size;
    }

    /// An option's text: the file's, else the start value.
    fn text(&self, option: &str) -> Option<&str> {
        self.values
            .get(option)
            .map(String::as_str)
            .or_else(|| DEFAULTS.iter().find(|d| d.1 == option).map(|d| d.2))
    }

    /// An option as a number (0 where it is none).
    pub fn number(&self, option: &str) -> f32 {
        self.text(option).and_then(|t| t.parse().ok()).unwrap_or(0.0)
    }

    /// The resolutions listed: the stand-ins and the current one.
    fn resolutions(&self) -> Vec<(u32, u32)> {
        let mut list = RESOLUTIONS.to_vec();
        let current = self.size();
        if !list.contains(&current) {
            list.push(current);
            list.sort_unstable();
        }
        list
    }

    /// The size the game makes its window's client area at start: `PlatformWin32` slot 3 (0x00416760) creates the window
    /// through 0x00413B10 (AdjustWindowRectEx over that client rect, centred on the desktop) at the client options' +0x420
    /// and +0x430 (`VideoOptions.ResolutionWidth`/`ResolutionHeight`, 1024 by 768 by default; DAOLib dev/GUI.md), and the
    /// device's windowed reset (0x00865B40) keeps it at least 200 by 200. The interface's movies are laid out against it
    /// (NoScale, 0x005111B0), so the window's size is what sets how large they look.
    pub fn resolution(&self) -> (u32, u32) {
        let n = |k: &str| {
            self.text(k)
                .and_then(|t| t.trim().parse::<u32>().ok())
                .unwrap_or(0)
                .max(200)
        };
        (n("VideoOptions.ResolutionWidth"), n("VideoOptions.ResolutionHeight"))
    }

    /// Whether the game waits for the display's refresh: `VideoOptions.UseVSync`, kept by `ApplyVideoSelections`
    /// (0x005DEE10, its last store, 0x005DF071) in 0x00C1EB50, which the device's reset (`ResetDevice` 0x00865B40,
    /// 0x00865B83) turns into the present parameters' PresentationInterval: DEFAULT (0, the display's refresh) when it is set,
    /// IMMEDIATE (0x80000000) when not. The option at CClientOptions+0x450 that store reads is UseVSync (its name, 0x005EB6B1;
    /// `LoadFromDragonAgeIni` also writes 0x00C1EB50, at 0x005E66A1, and the options' apply takes a changed UseVSync to the
    /// graphics' slot 0xE0). The RefreshRate and the triple
    /// buffering are the full-screen device's and not read here (a windowed device's refresh is the desktop's).
    pub fn vsync(&self) -> bool {
        self.number("VideoOptions.UseVSync") != 0.0
    }

    /// The configured size (the file's, else the window's).
    fn size(&self) -> (u32, u32) {
        let n = |k: &str| self.values.get(k).and_then(|t| t.parse::<u32>().ok());
        match (n("VideoOptions.ResolutionWidth"), n("VideoOptions.ResolutionHeight")) {
            (Some(w), Some(h)) => (w, h),
            _ => self.window,
        }
    }

    /// The anti-aliasing levels listed: the stand-ins and the current one.
    fn samples(&self) -> Vec<i32> {
        let mut list = SAMPLES.to_vec();
        let current = self.number("VideoOptions.AntialiasingLevel") as i32;
        if !list.contains(&current) {
            list.push(current);
            list.sort_unstable();
        }
        list
    }

    /// `ClientOptions.<rest>` as the movie reads it.
    pub fn get(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["ScreenResIndex"] => self
                .resolutions()
                .iter()
                .position(|r| *r == self.size())
                .map(|i| i.to_string()),
            ["ScreenResList", n] => {
                let (w, h) = *self.resolutions().get(n.parse::<usize>().ok()?)?;
                Some(format!("{w} x {h}"))
            }
            ["AntialiasIndex"] => self
                .samples()
                .iter()
                .position(|s| *s == self.number("VideoOptions.AntialiasingLevel") as i32)
                .map(|i| i.to_string()),
            ["AntialiasList", n] => self.samples().get(n.parse::<usize>().ok()?).map(i32::to_string),
            [section, key] => self.text(&format!("{section}.{key}")).map(str::to_owned),
            _ => None,
        }
    }

    /// The size of a list the movie counts.
    pub fn count(&self, list: &str) -> Option<usize> {
        match list {
            "ScreenResList" => Some(self.resolutions().len()),
            "AntialiasList" => Some(self.samples().len()),
            _ => None,
        }
    }

    /// `SetClientOptionMessage <option> <value>`.
    pub fn set(&mut self, option: &str, value: &str) {
        let index = value.trim().parse::<usize>().ok();
        match (option, index) {
            ("ScreenResIndex", Some(i)) => {
                if let Some((w, h)) = self.resolutions().get(i).copied() {
                    self.values.insert("VideoOptions.ResolutionWidth".into(), w.to_string());
                    self.values
                        .insert("VideoOptions.ResolutionHeight".into(), h.to_string());
                }
            }
            ("AntialiasIndex", Some(i)) => {
                if let Some(s) = self.samples().get(i) {
                    self.values
                        .insert("VideoOptions.AntialiasingLevel".into(), s.to_string());
                }
            }
            _ => {
                self.values.insert(option.to_owned(), value.trim().to_owned());
            }
        }
    }

    /// OK: the values are kept, in Paragon's file (the keys that differ from the game's).
    pub fn commit(&mut self) {
        self.kept = self.values.clone();
        let Some(path) = own_file() else { return };
        let mut text = String::new();
        let mut section = "";
        let mut keys: Vec<(&String, &String)> = self
            .values
            .iter()
            .filter(|(k, v)| self.game.get(*k) != Some(*v) && DEFAULTS.iter().any(|d| d.1 == k.as_str()))
            .collect();
        keys.sort();
        for (k, v) in keys {
            let (s, name) = k.split_once('.').unwrap_or(("", k));
            if s != section {
                section = s;
                text.push_str(&format!("[{s}]\n"));
            }
            text.push_str(&format!("{name}={v}\n"));
        }
        if let Some(dir) = path.parent() {
            _ = std::fs::create_dir_all(dir);
        }
        // Written whole beside the file and renamed over it, so a failed write leaves the old one.
        let temp = path.with_extension("tmp");
        if std::fs::write(&temp, text).is_ok()
            && let Err(e) = std::fs::rename(&temp, &path)
        {
            warn!("options: {e}");
        }
    }

    /// The screen's show (`GUIOptions::OnShow` 0x0072EBE0): the live values copied into the backup that a close puts back.
    pub fn backup(&mut self) {
        self.kept = self.values.clone();
    }

    /// Cancel: the kept values are put back.
    pub fn revert(&mut self) -> usize {
        let changed = self
            .values
            .iter()
            .filter(|(k, v)| self.kept.get(*k) != Some(*v))
            .count()
            + self.kept.keys().filter(|k| !self.values.contains_key(*k)).count();
        self.values = self.kept.clone();
        changed
    }

    /// Restore Defaults of a tab: its options take the start values.
    pub fn restore(&mut self, group: i32) {
        for (_, option, value) in DEFAULTS.iter().filter(|d| d.0 == group) {
            // The window's own size is not a default.
            if option.contains("Resolution") {
                continue;
            }
            self.values.insert((*option).to_owned(), (*value).to_owned());
        }
    }

    pub fn difficulty(&self) -> i32 {
        self.number("GameOptions.DifficultyLevel") as i32
    }

    pub fn subtitles(&self) -> i32 {
        self.number("GameOptions.SubtitlesLevel") as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::mixer::Volumes;

    fn options() -> Options {
        let game =
            parse("[GameOptions]\nDifficultyLevel=2\n[VideoOptions]\nResolutionWidth=1920\nResolutionHeight=1200\n");
        Options {
            kept: game.clone(),
            values: game.clone(),
            game,
            loaded: true,
            window: (0, 0),
        }
    }

    #[test]
    fn the_games_values_are_read_by_option() {
        let o = options();
        assert_eq!(o.get(&["GameOptions", "DifficultyLevel"]).as_deref(), Some("2"));
        // A key the file lacks has the start value.
        assert_eq!(o.get(&["GameOptions", "ShowGore"]).as_deref(), Some("1"));
        assert_eq!(o.get(&["Nothing", "Here"]), None);
    }

    #[test]
    fn the_resolution_is_a_list_with_the_configured_size_in_it() {
        let mut o = options();
        let n = o.count("ScreenResList").unwrap();
        let at = o.get(&["ScreenResIndex"]).unwrap().parse::<usize>().unwrap();
        assert_eq!(
            o.get(&["ScreenResList", &at.to_string()]).as_deref(),
            Some("1920 x 1200")
        );
        o.set("ScreenResIndex", "1");
        assert_eq!(o.get(&["VideoOptions", "ResolutionWidth"]).as_deref(), Some("1024"));
        assert_eq!(o.count("ScreenResList"), Some(n));
    }

    #[test]
    fn cancel_puts_back_what_ok_kept() {
        let mut o = options();
        o.set("GameOptions.DifficultyLevel", "3");
        assert_eq!(o.difficulty(), 3);
        o.revert();
        assert_eq!(o.difficulty(), 2);
        o.set("GameOptions.DifficultyLevel", "0");
        o.restore(0);
        assert_eq!(o.difficulty(), 1);
    }

    #[test]
    fn volumes_follow_the_switches_and_sliders() {
        let mut o = options();
        o.set("AudioOptions.MusicVolume", "5");
        o.set("AudioOptions.SFXDisabled", "1");
        let v = Volumes::from_options(&o);
        // 5 is -15 dB (0x005B61B0).
        assert!((v.music - 10f32.powf(-0.75)).abs() < 1e-6);
        assert_eq!((v.effects, v.dialog), (0.0, 1.0));
    }
}
