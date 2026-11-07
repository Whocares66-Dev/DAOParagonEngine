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
use std::path::PathBuf;

pub use paragon_core::panels::options::Options;
use paragon_core::panels::options::parse;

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

/// A value of the game's DragonAge.ini by section and key, compared without case as `GetPrivateProfileStringW` does
/// (ReadIniEntry 0x00674E90); the file is read at each call, as the exe reads it.
pub fn game_ini_value(section: &str, key: &str) -> Option<String> {
    let wanted = format!("{section}.{key}").to_lowercase();
    documents()
        .iter()
        .filter_map(|r| std::fs::read_to_string(r.join("Settings").join("DragonAge.ini")).ok())
        .map(|t| parse(&t))
        .next()?
        .into_iter()
        .find(|(k, _)| k.to_lowercase() == wanted)
        .map(|(_, v)| profile_value(&v))
}

/// The size ReadIniString (0x004E1BF0) gives `GetPrivateProfileStringW` for its buffer (PUSH 0x200 at 0x004E1C4D), in
/// UTF-16 units, the terminator included.
const PROFILE_BUFFER: usize = 0x200;

/// What `GetPrivateProfileStringW` hands back for a value (ReadIniString 0x004E1BF0 gives it a 0x200-unit buffer): a
/// value wholly inside one pair of single or double quotes loses them, and at most one unit fewer than the buffer is kept.
fn profile_value(raw: &str) -> String {
    let mut chars: Vec<char> = raw.chars().collect();
    if let [open @ ('"' | '\''), inner @ .., close] = chars.as_slice()
        && open == close
    {
        chars = inner.to_vec();
    }
    let mut units = 0;
    chars
        .into_iter()
        .take_while(|c| {
            units += c.len_utf16();
            units < PROFILE_BUFFER
        })
        .collect()
}

#[cfg(test)]
mod profile_value_tests {
    use super::profile_value;

    /// The value the script sees is what the Win32 call returns for the file's text: quotes stripped, 511 characters at most.
    #[test]
    fn a_quoted_value_loses_its_quotes_and_a_long_one_is_cut() {
        assert_eq!(profile_value("\"a b\""), "a b");
        assert_eq!(profile_value("'x"), "'x");
        assert_eq!(profile_value(&"y".repeat(600)).len(), 511);
    }
}

/// The game's file with Paragon's kept changes over it.
pub fn load() -> Options {
    let game = documents()
        .iter()
        .find_map(|r| std::fs::read_to_string(r.join("Settings").join("DragonAge.ini")).ok());
    let own = own_file().and_then(|p| std::fs::read_to_string(p).ok());
    Options::from_texts(game.as_deref(), own.as_deref())
}

/// OK: the values are kept, in Paragon's file (the keys that differ from the game's).
pub fn commit(options: &mut Options) {
    let text = options.commit();
    let Some(path) = own_file() else { return };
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::mixer::Volumes;

    fn options() -> Options {
        Options::from_texts(
            Some("[GameOptions]\nDifficultyLevel=2\n[VideoOptions]\nResolutionWidth=1920\nResolutionHeight=1200\n"),
            None,
        )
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
