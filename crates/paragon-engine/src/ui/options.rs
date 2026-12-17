//! The game's options (issue #19; the Options screen is gui_options.rs): what the player's profile holds, and Paragon's
//! changes.
//!
//! **Where the values come from.** The game keeps its options in `Documents\BioWare\Dragon Age\Settings\DragonAge.ini`
//! (found as [`paragon_assets::profile_folder`] says), sections `GameOptions`, `AudioOptions`, `VideoOptions`,
//! `ControlOptions` and `OnlineOptions`; the movie reads each as `ClientOptions.<section>.<key>` (DAOLib dev/GUI.md,
//! "Changing one of the game's movies": `OptionsUtils.MakeOptionToggleInit("GameOptions.ShowGore", ...)`, and the
//! clicks as `ClientOptions.SetClientOptionMessage <option> <value>`, OK as `ClientOptions.CommitOptions`, Restore
//! Defaults as `ClientOptions.RestoreDefaults <tab>`, the tabs numbered Game 0, Online 1, Controls 2, Audio 3, Video
//! 4). That file is never written. What the player changes here is kept in Paragon's own file,
//! `%LOCALAPPDATA%\Paragon\options.ini` (the keys that differ from the game's), and read over the game's values.
//!
//! **What takes effect.** The difficulty (`GetGameDifficulty`), the subtitles, the damage numbers (floaty.rs), the
//! options the scripts' getters read (the pause at a fight's start, the plot assist, the special moves' floaties, the
//! graphics detail: scripting.rs's `client_options`), the gore, the tutorials, the autosave, the loot's shimmer, the
//! mouse's options, the sound volumes and switches (mixer.rs, audio.rs), the video tab's (the vsync, the gamma, the
//! texture quality, the graphics detail, the frame effects, the multisampling), and the display: the window starts at
//! the file's resolution and mode as the game's does ([`Options::resolution`], [`Options::display_mode`]; PARAGON_SIZE
//! overrides the size), and an OK or Alt+Enter that changes the resolution or Full Screen sets the mode again
//! (options_menu.rs) and tells the module (`EVENT_TYPE_OPTIONS_CHANGED`); the stereo switch is read at the start by
//! the mixer. The rest ([`NOT_USED`]: the Online tab's) show the game's values and change what they show only: nothing
//! is done with them, and the screen says so. The lists of resolutions and anti-aliasing levels are stand-ins for the device's.
//!
//! A change is live (the engine's options object is changed by `SetClientOptionMessage` at once; the resolution's and
//! the anti-aliasing's choices and the vsync wait for OK, `ApplyVideoSelections` 0x005DEE10) but kept only by OK:
//! leaving every close of the screen puts the kept values back, and its show takes the live ones as the backup
//! (options_menu.rs; GUIOptions::OnShow 0x0072EBE0, Close 0x0072EC00, DAOLib dev/GUI.md).

// What the Options screen alone uses is not used in a build without the interface.
#![cfg_attr(not(feature = "gui"), allow(dead_code))]

use bevy::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use paragon_core::gui::panels::options::Options;
use paragon_core::gui::panels::options::{parse, profile_value};

/// A file of the player's `Settings` folder (KeyBindings.ini), where it is there: the profile's
/// ([`paragon_assets::profile_folder`]) holds the game's ini files.
pub fn settings_file(name: &str) -> Option<PathBuf> {
    Some(paragon_assets::profile_folder()?.join("Settings").join(name)).filter(|p| p.is_file())
}

/// The game's own DragonAge.ini, read now; the file is never written.
fn game_ini() -> Option<String> {
    std::fs::read_to_string(settings_file("DragonAge.ini")?).ok()
}

/// Paragon's own options file.
pub(crate) fn env_options_file() -> Option<PathBuf> {
    std::env::var_os("PARAGON_OPTIONS")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn own_file(override_path: Option<&Path>) -> Option<PathBuf> {
    override_path
        .map(Path::to_path_buf)
        .or_else(|| paragon_assets::save::app_data_dir().map(|dir| dir.join("options.ini")))
}

/// A value of the game's own DragonAge.ini (`Section.Key`), read now.
pub fn game_value(key: &str) -> Option<String> {
    parse(&game_ini()?).remove(key)
}

/// A value of the game's DragonAge.ini by section and key, compared without case as `GetPrivateProfileStringW` does
/// (ReadIniEntry 0x00674E90); the file is read at each call, as the exe reads it.
pub fn game_ini_value(section: &str, key: &str) -> Option<String> {
    let wanted = format!("{section}.{key}").to_lowercase();
    parse(&game_ini()?)
        .into_iter()
        .find(|(k, _)| k.to_lowercase() == wanted)
        .map(|(_, v)| profile_value(&v))
}

/// The game's file with Paragon's kept changes over it, as the renderer's start leaves them: `SetLowEndHardwareMode`
/// (0x004591C0, from `StartRenderer` 0x00529D44) with Paragon's device, which has the capability the game asks for.
pub fn load() -> Options {
    load_from(env_options_file().as_deref())
}

pub(crate) fn load_from(override_path: Option<&Path>) -> Options {
    let game = game_ini();
    let own = own_file(override_path).and_then(|p| std::fs::read_to_string(p).ok());
    let mut options = Options::from_texts(game.as_deref(), own.as_deref());
    options.set_low_end_hardware_mode(false);
    options
}

/// A save: the values are kept, in Paragon's file (the keys that differ from the game's).
pub fn commit(options: &mut Options) {
    commit_to(options, env_options_file().as_deref());
}

pub(crate) fn commit_to(options: &mut Options, override_path: Option<&Path>) {
    if let Err(err) = try_commit_to(options, override_path) {
        warn!("options: failed to persist options: {err}");
    }
}

pub(crate) fn try_commit_to(options: &mut Options, override_path: Option<&Path>) -> std::io::Result<PathBuf> {
    write_own(&options.commit(), override_path)
}

/// OK and Alt+Enter (`HandleMessage_CommitOptionsMessage` 0x005E6B60, [`Options::commit_options_message`]): the save,
/// and the display change it asks for held for options_menu.rs's apply.
pub fn commit_options_message(options: &mut Options) {
    commit_message_to(options, env_options_file().as_deref());
}

pub(crate) fn commit_message_to(options: &mut Options, override_path: Option<&Path>) {
    if let Err(err) = try_commit_message_to(options, override_path) {
        warn!("options: failed to persist options: {err}");
    }
}

pub(crate) fn try_commit_message_to(options: &mut Options, override_path: Option<&Path>) -> std::io::Result<PathBuf> {
    write_own(&options.commit_options_message(), override_path)
}

/// Paragon's own copy of one of the game's settings files (KeyBindings.ini), beside its options file: what Paragon
/// writes in place of the game's.
pub fn own_settings_file(name: &str) -> Option<PathBuf> {
    own_settings_file_at(name, env_options_file().as_deref())
}

pub(crate) fn own_settings_file_at(name: &str, override_path: Option<&Path>) -> Option<PathBuf> {
    own_file(override_path).and_then(|p| p.parent().map(|dir| dir.join(name)))
}

/// Paragon's file written with `text`.
fn write_own(text: &str, override_path: Option<&Path>) -> std::io::Result<PathBuf> {
    let path = own_file(override_path).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no persistent per-user options directory available",
        )
    })?;
    try_write_file(&path, text)?;
    Ok(path)
}

/// One of Paragon's own files written atomically with `text`, its folder made where there is none, returning
/// any I/O failure to the caller.
pub fn try_write_file(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("options.ini");
    // Written whole beside the file under a unique temp name and renamed over it, so a failed write leaves the old one.
    let temp = path.with_file_name(format!(".{name}.{}.{seq}.tmp", std::process::id()));
    if let Err(err) = std::fs::write(&temp, text) {
        let _ = std::fs::remove_file(&temp);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(err);
    }
    Ok(())
}

/// One of Paragon's own files written with `text`, its folder made where there is none, logging any persistence error.
pub fn write_file(path: &std::path::Path, text: &str) {
    if let Err(err) = try_write_file(path, text) {
        warn!("options: failed to write {}: {err}", path.display());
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

    #[test]
    fn default_options_file_resolves_to_persistent_user_dir_and_propagates_write_errors() {
        if paragon_assets::save::app_data_dir().is_some() {
            let resolved = own_file(None).expect("persistent per-user options.ini path");
            assert!(resolved.ends_with("options.ini"));
            assert!(!resolved.starts_with(std::env::temp_dir()));
        }

        let dir = std::env::temp_dir().join(format!("paragon-options-err-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let blocker = dir.join("blocked");
        std::fs::write(&blocker, b"file").unwrap();

        let mut opts = options();
        opts.set("GameOptions.DifficultyLevel", "3");
        // Writing under a file-as-directory must return an error instead of silently succeeding.
        let blocked_path = blocker.join("options.ini");
        assert!(try_commit_to(&mut opts, Some(&blocked_path)).is_err());

        // Writing to a valid path succeeds and persists the updated option.
        let ok_path = dir.join("nested").join("options.ini");
        assert_eq!(try_commit_to(&mut opts, Some(&ok_path)).unwrap(), ok_path);
        let text = std::fs::read_to_string(&ok_path).unwrap();
        assert!(text.contains("DifficultyLevel=3"), "got: {text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
