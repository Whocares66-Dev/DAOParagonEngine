//! The game's options (issue #19; the Options screen is gui_options.rs): what the player's profile holds, and Paragon's changes.
//!
//! **Where the values come from.** The game keeps its options in `Documents\BioWare\Dragon Age\Settings\DragonAge.ini` (found as
//! [`daolib_sys::profile_folder`] says), sections `GameOptions`, `AudioOptions`, `VideoOptions`,
//! `ControlOptions` and `OnlineOptions`; the movie reads each as `ClientOptions.<section>.<key>` (DAOLib dev/GUI.md, "Changing
//! one of the game's movies": `OptionsUtils.MakeOptionToggleInit("GameOptions.ShowGore", ...)`, and the clicks as
//! `ClientOptions.SetClientOptionMessage <option> <value>`, OK as `ClientOptions.CommitOptions`, Restore Defaults as
//! `ClientOptions.RestoreDefaults <tab>`, the tabs numbered Game 0, Online 1, Controls 2, Audio 3, Video 4). That file is never
//! written. What the player changes here is kept in Paragon's own file, `%LOCALAPPDATA%\Paragon\options.ini` (the keys that differ
//! from the game's), and read over the game's values.
//!
//! **What takes effect.** The difficulty (`GetGameDifficulty`), the subtitles, the damage numbers (floaty.rs), the options
//! the scripts' getters read (the pause at a fight's start, the plot assist, the special moves' floaties, the graphics
//! detail: scripting.rs's `client_options`), the gore, the tutorials, the autosave, the loot's shimmer, the mouse's
//! options, the sound volumes and switches (mixer.rs, audio.rs), the video tab's (the vsync, the gamma, the texture
//! quality, the graphics detail, the frame effects, the multisampling), and the display: the window starts at the file's
//! resolution and mode as the game's does ([`Options::resolution`], [`Options::display_mode`]; PARAGON_SIZE overrides the
//! size), and an OK or Alt+Enter that changes the resolution or Full Screen sets the mode again (options_menu.rs) and
//! tells the module (`EVENT_TYPE_OPTIONS_CHANGED`). The rest ([`NOT_USED`]: the stereo switch and the Online tab's) show
//! the game's values and change what they show only: nothing is done with them, and the screen says so. The lists of
//! resolutions and anti-aliasing levels are stand-ins for the device's.
//!
//! A change is live (the engine's options object is changed by `SetClientOptionMessage` at once; the resolution's and the
//! anti-aliasing's choices and the vsync wait for OK, `ApplyVideoSelections` 0x005DEE10) but kept only by OK: leaving
//! every close of the screen puts the kept values back, and its show takes the live ones as the backup (options_menu.rs; GUIOptions::OnShow 0x0072EBE0, Close 0x0072EC00, DAOLib dev/GUI.md).

// What the Options screen alone uses is not used in a build without the interface.
#![cfg_attr(not(feature = "gui"), allow(dead_code))]

use bevy::prelude::*;
use std::path::PathBuf;

use paragon_core::gui::panels::options::Options;
use paragon_core::gui::panels::options::{parse, profile_value};

/// The player's profile, whose `Settings` folder holds the game's ini files ([`daolib_sys::profile_folder`]).
fn documents() -> Option<PathBuf> {
    daolib_sys::profile_folder()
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

/// The game's file with Paragon's kept changes over it, as the renderer's start leaves them: `SetLowEndHardwareMode`
/// (0x004591C0, from `StartRenderer` 0x00529D44) with Paragon's device, which has the capability the game asks for.
pub fn load() -> Options {
    let game = documents()
        .iter()
        .find_map(|r| std::fs::read_to_string(r.join("Settings").join("DragonAge.ini")).ok());
    let own = own_file().and_then(|p| std::fs::read_to_string(p).ok());
    let mut options = Options::from_texts(game.as_deref(), own.as_deref());
    options.set_low_end_hardware_mode(false);
    options
}

/// A save: the values are kept, in Paragon's file (the keys that differ from the game's).
pub fn commit(options: &mut Options) {
    write_own(&options.commit());
}

/// OK and Alt+Enter (`HandleMessage_CommitOptionsMessage` 0x005E6B60, [`Options::commit_options_message`]): the save, and
/// the display change it asks for held for options_menu.rs's apply.
pub fn commit_options_message(options: &mut Options) {
    write_own(&options.commit_options_message());
}

/// Paragon's own copy of one of the game's settings files (KeyBindings.ini), beside its options file: what Paragon writes
/// in place of the game's.
pub fn own_settings_file(name: &str) -> Option<PathBuf> {
    own_file().and_then(|p| p.parent().map(|dir| dir.join(name)))
}

/// Paragon's file written with `text`.
fn write_own(text: &str) {
    if let Some(path) = own_file() {
        write_file(&path, text);
    }
}

/// One of Paragon's own files written with `text`, its folder made where there is none.
pub fn write_file(path: &std::path::Path, text: &str) {
    if let Some(dir) = path.parent() {
        _ = std::fs::create_dir_all(dir);
    }
    // Written whole beside the file and renamed over it, so a failed write leaves the old one.
    let temp = path.with_extension("tmp");
    if std::fs::write(&temp, text).is_ok()
        && let Err(e) = std::fs::rename(&temp, path)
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
