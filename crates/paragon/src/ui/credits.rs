//! The credits (scene 62, `GUI::GUICredits`, credits.gfx) and the music of the menu and the credits (#204), as the exe has
//! them (read in DAOrigins.exe for #204; DAOLib dev/AUDIO.md "The menu", "The credits"; dev/script_commands/game_modes.md
//! "ShowStartMenu"):
//!
//! - **ShowStartMenu** (362, 0x0066A5A0) sets the music object's +0x94, "end-of-game credits", to bShowCredits (the script
//!   world's `end_credits_music`), and 0x005DD310 asks GM_PREGAME (8) with a `GameModePregameData` whose scene is 62 with
//!   credits, else -1 (`pregame_scene`). With credits it names the credits `dao` (0x00AEB428), or the module's own where
//!   that names a resource (0x0064CD70 makes `<name>_<language>.cre`, 0x00B06C38; not done: the campaign has none).
//! - **GameModePregame's enter** (0x0064CB50) tears the module down (here `savegame::start_over`, the Escape menu's Quit),
//!   sets the theme `music/_menu` (0x005BB510; pregame's track is `main`) and pushes the data's scene when it is not -1
//!   (0x00610CE0).
//! - **The credits' show** (`GUICredits` slot 6, 0x0071FBC0) reads `<name>_<language>.cre` (a UTF-16 text with its byte
//!   order mark, 0xFEFF tested), counts its CR LF pairs (0x0071F8B0: `GUICredits.CreditsNewlines`, which the movie scales
//!   its scroll by) and keeps the text (`GUICredits.CreditsText`); then the music's credits start (0x005BBA20): with +0x94
//!   the theme `music/_EndOfGameCredits`, else the track `chargen` when +0x95 is set, else `credits_df`, in the theme
//!   playing.
//! - **Their hide** (slot 7, 0x0071F620; the movie sends `GameModeController.HideGUIScreen Credits` on a click, a key or
//!   the text's end) runs the music's credits end (0x005BBB00): with +0x94 the theme `music/_menu` again and +0x94
//!   cleared, else the track `main`.
//! - **The start menu's Credits** (StartMenu.as `ShowCredits(n)`, `GameModePregame.ShowCredits <n>`,
//!   `HandleMessage_ShowCreditsMessage` 0x0064D050): the entry's name, +0x95 = (n != 0), the scene pushed. The entries'
//!   list (`RefreshCreditEntries` 0x0064D7A0: `dao`, then each add-in with a credits resource) holds `dao` alone here
//!   (the app keeps no add-in records); an `n` outside it does nothing.
//!
//! The music object's two bytes outlive the module (the sound manager's): here they are the tree's `end_credits` and
//! `credits_chargen`, taken from the script world before the start over makes it again.

use crate::audio::music::MusicCommand;
use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::ui::tree::Screen;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::GameMode;

/// The credits' scene id (GUISystem.as's GUI_CREDITS).
pub const CREDITS_SCENE: i32 = 62;

/// The credits' text and its CR LF pairs: `<name>_<language>.cre`, UTF-16 after its byte order mark (0x0071FBC0). The
/// language is the options' (+0x118), as Paragon configures it (DragonAge.ini's Locale, `daolib_sys::language`); the name is made by
/// `MakeCreditsFileName` (0x0064CD70, [`paragon_core::mode_effects::credits_file_name`]).
fn read_credits(install: &daolib_sys::Index, name: &str) -> Option<(String, usize)> {
    let bytes = install
        .read(&paragon_core::mode_effects::credits_file_name(
            name,
            &daolib_sys::language(),
        ))
        .ok()?;
    let rest = bytes.strip_prefix(&[0xFF, 0xFE])?;
    let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    let text = String::from_utf16_lossy(&units);
    let newlines = units.windows(2).filter(|w| w == &[13, 10]).count();
    Some((text, newlines))
}

/// ShowStartMenu's switch to GM_PREGAME, taken by the host: the music object's flag kept, the scene the pregame data
/// holds kept for the enter, and the game let go to the start menu (the module's teardown, `gui_saves::run_jobs`). In
/// the start menu, the pregame's enter: the theme `music/_menu` once the start-up movies are over, and the scene pushed.
pub(crate) fn pregame(
    tree: Res<SharedTree>,
    world: Res<ScriptWorld>,
    mut music: MessageWriter<MusicCommand>,
    mut in_menu: Local<bool>,
) {
    let mut t = tree.0.lock().unwrap();
    let i = &world.0.interface;
    if t.front_end == 2 && i.game_mode == GameMode::Pregame && !t.to_start_menu {
        info!(
            "front end: ShowStartMenu (credits music {}, scene {})",
            i.end_credits_music, i.pregame_scene
        );
        t.end_credits = i.end_credits_music;
        t.pregame_scene = i.pregame_scene;
        t.to_start_menu = true;
        return;
    }
    let menu = t.front_end == 0 && !t.movie_playing;
    if menu && !*in_menu {
        music.write(MusicCommand::Theme("music/_menu".into()));
        if std::mem::replace(&mut t.pregame_scene, -1) == CREDITS_SCENE {
            t.credits_name = paragon_core::mode_effects::BASE_CREDITS_ENTRY.into();
            t.pushed.push(Screen::Credits);
        }
    }
    *in_menu = menu;
}

/// The credits' show and hide (GUICredits slots 6 and 7): the text read as the scene comes, and the music's credits start
/// and end.
pub(crate) fn show(
    tree: Res<SharedTree>,
    install: Res<Install>,
    mut music: MessageWriter<MusicCommand>,
    mut was_up: Local<bool>,
) {
    let mut t = tree.0.lock().unwrap();
    let up = t.up(Screen::Credits);
    if up == std::mem::replace(&mut *was_up, up) {
        return;
    }
    let track = |name: &str| MusicCommand::Track {
        name: name.into(),
        return_to_main: false,
        delay: 0.0,
    };
    if up {
        t.credits_text = read_credits(&install.0, &t.credits_name);
        if t.credits_text.is_none() {
            warn!("credits: no {}_en-us.cre", t.credits_name);
        }
        music.write(if t.end_credits {
            MusicCommand::Theme("music/_EndOfGameCredits".into())
        } else if t.credits_chargen {
            track("chargen")
        } else {
            track("credits_df")
        });
    } else {
        t.credits_text = None;
        if std::mem::take(&mut t.end_credits) {
            music.write(MusicCommand::Theme("music/_menu".into()));
        } else {
            music.write(track("main"));
        }
    }
}

/// The start menu's Credits (`GameModePregame.ShowCredits <n>`, 0x0064D050). True where it was one.
pub(crate) fn message(message: &str, tree: &SharedTree) -> bool {
    let Some(args) = message.strip_prefix("GameModePregame.ShowCredits") else {
        return false;
    };
    let n: i32 = args.trim().parse().unwrap_or(0);
    let mut t = tree.0.lock().unwrap();
    // The entries' list (RefreshCreditEntries 0x0064D7A0) holds the base game's `dao` alone here (the app keeps no add-in records),
    // and an `n` outside it does nothing (0x0064D09F). The scene lookup (screen 0x3E, slot 0x60, `JZ` at 0x0064D06C) finds
    // Paragon's credits screen always, so that skip never occurs.
    let Some((name, chargen)) = paragon_core::mode_effects::handle_message_show_credits_message(
        &[paragon_core::mode_effects::BASE_CREDITS_ENTRY],
        n,
    ) else {
        return true;
    };
    t.credits_chargen = chargen; // the music object's +0x95 = (n != 0)
    t.credits_name = name.into();
    if !t.up(Screen::Credits) {
        t.pushed.push(Screen::Credits);
    }
    true
}
