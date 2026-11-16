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
//!   list (`RefreshCreditEntries` 0x0064D7A0: `dao`, then each add-in of AddIns.xml with a credits resource) is the tree's
//!   `credit_entries`, made when the movie's Credits button sends `GameModePregame.RefreshCreditEntries` (StartMenu.as,
//!   `ExternalCommands.SendMessage`); the movie then counts `GameModePregame.CreditEntryNames` (the entries' titles, shown
//!   by its module list when there are more than one: StartMenu.ms_CreditsList is set, the list's rows are `GameModePregame.CreditEntryNames.<i>` read by `GetString`, and a row's action calls `ShowCredits(i)`) and calls `ShowCredits(0)` if there is one. An `n` outside the list
//!   does nothing. The scene holds the entry's file name.
//!
//! The music object's two bytes outlive the module (the sound manager's): here they are the tree's `end_credits` and
//! `credits_chargen`, taken from the script world before the start over makes it again.

use crate::audio::music::MusicCommand;
use crate::conversation::dialogue::Talks;
use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::GameMode;
use paragon_core::gui_tree::Screen;
use paragon_core::mode_effects::{BASE_CREDITS_ENTRY, credits_file_name};

/// The base game's credits entry title, the talk-table string `LocString(0x63788)` (0x0064D806).
const CREDITS_TITLE_STRING: u32 = 0x63788;

/// The credits' scene id (GUISystem.as's GUI_CREDITS).
pub const CREDITS_SCENE: i32 = 62;

/// The credits' text and its CR LF pairs: the credits file the scene holds (`<name>_<language>.cre`, an entry's file name,
/// [`paragon_core::mode_effects::credits_file_name`]), UTF-16 after its byte order mark (0x0071FBC0, which finds the
/// +0xF8 name as a resource).
fn read_credits(install: &daolib_sys::Index, file_name: &str) -> Option<(String, usize)> {
    let bytes = install.read(file_name).ok()?;
    let rest = bytes.strip_prefix(&[0xFF, 0xFE])?;
    let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    let text = String::from_utf16_lossy(&units);
    let newlines = paragon_core::mode_effects::count_newlines(&units);
    Some((text, newlines))
}

/// The credits' entries over the install: the add-ins AddIns.xml lists, and the resource manager's `HasResource` (the index's
/// copies). The base entry's title is the talk-table string 0x63788; an add-in's is its title in the game's language
/// (`AddInRecord::GetLocalizedText` 0x005EDEE0 with the options' Locale, [`daolib_sys::Index::addins`]).
fn refresh_credit_entries(install: &daolib_sys::Index, talks: &Talks) -> Vec<paragon_core::mode_effects::CreditEntry> {
    let records = install.addins(); // the manager's records, 0x0064D8C4 to 0x0064D8D5
    let add_ins: Vec<(&str, &str)> = records.iter().map(|r| (r.name.as_str(), r.title.as_str())).collect();
    use paragon_core::mode_effects::handle_message_refresh_credit_entries_message as refresh;
    let title = talks.string(CREDITS_TITLE_STRING).unwrap_or_default();
    refresh(&title, &add_ins, &daolib_sys::language(), |file| install.has(file)) // text factory 0x00788FA0; GetLocalizedText 0x005EDEE0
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
        music.write(enter_pregame(&mut t));
    }
    *in_menu = menu;
}

/// The theme `GameModePregame::Enter` (0x0064CB50) sets: the wide string at 0x00B06C0C, `SetTheme` with false at 0x0064CC91.
pub(crate) const PREGAME_THEME: &str = "music/_menu";

/// `GameModePregame::Enter` (0x0064CB50) on the tree, the start menu shown: the data's scene pushed when it is not -1 (`CMP -1`
/// at 0x0064CCCF, `ShowAndPushScene` 0x00610CE0 at 0x0064CCD7), and taken, so the menu shown again pushes nothing; the scene
/// is ShowStartMenu's 62 (the credits) or -1 ([`paragon_core::World::return_to_start_menu`], `fail_load`). Answers the theme
/// [`PREGAME_THEME`] for the music.
pub(crate) fn enter_pregame(t: &mut paragon_core::gui_tree::Tree) -> MusicCommand {
    if std::mem::replace(&mut t.pregame_scene, -1) == CREDITS_SCENE {
        // The base game's (ShowStartMenu names the credits `dao`, 0x00AEB428; the file is made by 0x0064CD70).
        t.credits_name = credits_file_name(BASE_CREDITS_ENTRY, &daolib_sys::language()); // 0x0064CD70
        t.pushed.push(Screen::Credits);
    }
    MusicCommand::Theme(PREGAME_THEME.into()) // SetTheme, CALL 0x005BB510 at 0x0064CC91
}

/// The theme the credits play at the game's end (the string at 0x00AFED64).
pub(crate) const END_OF_GAME_CREDITS_THEME: &str = "music/_EndOfGameCredits";
/// The track the credits play when opened from character creation (the string at 0x00AFED1C).
pub(crate) const CHARGEN_CREDITS_TRACK: &str = "chargen";
/// The track the credits play otherwise (the string at 0x00AFED4C).
pub(crate) const DEFAULT_CREDITS_TRACK: &str = "credits_df";

/// `MusicController::StartCreditsMusic` (0x005BBA20): with the end-of-game flag (+0x94) the theme
/// [`END_OF_GAME_CREDITS_THEME`] (`SetTheme`, flag false); else, in the theme playing, the track [`CHARGEN_CREDITS_TRACK`]
/// with +0x95 set or [`DEFAULT_CREDITS_TRACK`] without, at once and not handing back to `main` (`SetTrack(name, 0, 0)`).
/// The exe skips the track when no theme is set (+0x58 null, 0x005BBA7D); the music system refuses a track then.
pub(crate) fn start_credits_music(end_credits: bool, chargen: bool) -> MusicCommand {
    let track = |name: &str| MusicCommand::Track {
        name: name.into(),
        return_to_main: false,
        delay: 0.0,
    };
    if end_credits {
        MusicCommand::Theme(END_OF_GAME_CREDITS_THEME.into())
    } else if chargen {
        track(CHARGEN_CREDITS_TRACK)
    } else {
        track(DEFAULT_CREDITS_TRACK)
    }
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
    if up {
        t.credits_text = read_credits(&install.0, &t.credits_name);
        if t.credits_text.is_none() {
            warn!("credits: no {}", t.credits_name);
        }
        music.write(start_credits_music(t.end_credits, t.credits_chargen)); // 0x005BBA20, from GUICredits::OnShow 0x0071FBC0
    } else {
        t.credits_text = None;
        music.write(end_credits_music(&mut t));
    }
}

/// The theme the credits' end puts back after the end-of-game credits (the wide string at 0x00AFED94, pushed at 0x005BBB2F).
pub(crate) const END_CREDITS_THEME: &str = "music/_menu";

/// The track the credits' end asks for otherwise (the wide string at 0x00AFEBD8, pushed at 0x005BBB82).
pub(crate) const END_CREDITS_TRACK: &str = "main";

/// `MusicController::EndCreditsMusic` (0x005BBB00), run by the credits' hide (`GUICredits::Close` 0x0071F620): with the
/// end-of-game credits flag (+0x94, the tree's `end_credits`) the theme `music/_menu` (SetTheme 0x005BB510, false) and the
/// flag cleared (0x005BBB64); else the track `main` in the theme playing (SetTrack 0x005B6D40 with 0, 0: no hand-back, at
/// once), which the music refuses when no theme is set (+0x58 null, 0x005BBB80; `music::play_track`).
pub(crate) fn end_credits_music(t: &mut paragon_core::gui_tree::Tree) -> MusicCommand {
    if std::mem::take(&mut t.end_credits) {
        MusicCommand::Theme(END_CREDITS_THEME.into())
    } else {
        MusicCommand::Track {
            name: END_CREDITS_TRACK.into(),
            return_to_main: false,
            delay: 0.0,
        }
    }
}

/// The start menu's Credits: `GameModePregame.RefreshCreditEntries` makes the list (0x0064D7A0, built by the text factory
/// 0x00788FA0), `GameModePregame.ShowCredits <n>` shows entry n (0x0064D050). True where it was one.
pub(crate) fn message(message: &str, tree: &SharedTree, install: &daolib_sys::Index, talks: &Talks) -> bool {
    credit_message(message, tree, || refresh_credit_entries(install, talks))
}

/// [`message`] with the list's making given (the install's, or a test's).
fn credit_message(
    message: &str,
    tree: &SharedTree,
    entries: impl FnOnce() -> Vec<paragon_core::mode_effects::CreditEntry>,
) -> bool {
    tree.0.lock().unwrap().credit_message(message, entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::mode_effects::CreditEntry;

    /// Fixture: how many entries the fixture list holds (the base entry and one add-in).
    const FIXTURE_ENTRY_COUNT: usize = 2;
    /// Fixture: the base entry's title.
    const FIXTURE_BASE_TITLE: &str = "Dragon Age: Origins";
    /// Fixture: an add-in's title.
    const FIXTURE_ADDIN_TITLE: &str = "An add-in";
    /// Fixture: the base entry's credits file.
    const FIXTURE_BASE_FILE: &str = "dao_en-us.cre";
    /// Fixture: the add-in's credits file.
    const FIXTURE_ADDIN_FILE: &str = "addin_en-us.cre";

    fn fixture_entries() -> Vec<CreditEntry> {
        vec![
            CreditEntry {
                title: FIXTURE_BASE_TITLE.into(),
                file_name: FIXTURE_BASE_FILE.into(),
            },
            CreditEntry {
                title: FIXTURE_ADDIN_TITLE.into(),
                file_name: FIXTURE_ADDIN_FILE.into(),
            },
        ]
    }

    /// The start menu's Credits button (StartMenu.as): it sends RefreshCreditEntries, counts `CreditEntryNames` (more than
    /// one: the module list is played, each row's text `CreditEntryNames.<i>`), and a pick of row i calls ShowCredits(i),
    /// which names entry i's file for the scene and sets the chargen music flag for any row but the first.
    #[test]
    fn the_credits_list_is_filled_by_the_refresh_and_a_pick_shows_that_entry() {
        let tree = SharedTree::default();
        assert!(credit_message(
            "GameModePregame.RefreshCreditEntries",
            &tree,
            fixture_entries
        ));
        {
            let t = tree.0.lock().unwrap();
            assert_eq!(t.count("GameModePregame.CreditEntryNames"), FIXTURE_ENTRY_COUNT);
            assert_eq!(
                t.get("GameModePregame.CreditEntryNames.1").as_deref(),
                Some(FIXTURE_ADDIN_TITLE)
            );
        }
        assert!(credit_message("GameModePregame.ShowCredits 1", &tree, Vec::new));
        let t = tree.0.lock().unwrap();
        assert_eq!(t.credits_name, FIXTURE_ADDIN_FILE);
        assert!(t.credits_chargen);
        assert!(t.up(Screen::Credits));
    }

    /// EndCreditsMusic with +0x94 set: the theme `music/_menu`, and no track (it returns at 0x005BBB7B).
    #[test]
    fn the_credits_end_after_the_game_sets_the_menu_theme() {
        let mut t = paragon_core::gui_tree::Tree {
            end_credits: true,
            ..Default::default()
        };
        match end_credits_music(&mut t) {
            MusicCommand::Theme(name) => assert_eq!(name, END_CREDITS_THEME),
            other => panic!("expected the theme, got {other:?}"),
        }
    }

    /// EndCreditsMusic clears +0x94 (0x005BBB64): a second close of the credits asks for the track `main`.
    #[test]
    fn the_credits_end_clears_the_end_of_game_flag_so_the_next_end_plays_main() {
        let mut t = paragon_core::gui_tree::Tree {
            end_credits: true,
            ..Default::default()
        };
        end_credits_music(&mut t);
        assert!(!t.end_credits);
        assert!(matches!(
            end_credits_music(&mut t),
            MusicCommand::Track { ref name, .. } if name == END_CREDITS_TRACK
        ));
    }

    /// EndCreditsMusic without +0x94: SetTrack(`main`, 0, 0), at once and with no hand-back; no theme is set, and the
    /// flag stays clear.
    #[test]
    fn the_credits_end_without_the_flag_asks_for_main_at_once_without_hand_back() {
        let mut t = paragon_core::gui_tree::Tree::default();
        match end_credits_music(&mut t) {
            MusicCommand::Track {
                name,
                return_to_main,
                delay,
            } => {
                assert_eq!(name, END_CREDITS_TRACK);
                assert!(!return_to_main);
                assert_eq!(delay, 0.0);
            }
            other => panic!("expected the track, got {other:?}"),
        }
        assert!(!t.end_credits);
    }

    /// EndCreditsMusic reads only +0x94: the chargen flag (+0x95, which the credits' start reads) changes nothing at the
    /// end and is left as it is.
    #[test]
    fn the_credits_end_ignores_the_chargen_flag() {
        let mut t = paragon_core::gui_tree::Tree {
            credits_chargen: true,
            ..Default::default()
        };
        assert!(matches!(
            end_credits_music(&mut t),
            MusicCommand::Track { ref name, .. } if name == END_CREDITS_TRACK
        ));
        assert!(t.credits_chargen);
    }

    /// With one entry the movie calls ShowCredits(0): the base file, no chargen music; before a refresh, or past the
    /// list's end, nothing is shown (0x0064D09F).
    #[test]
    fn show_credits_zero_names_the_base_file_and_an_unlisted_entry_shows_nothing() {
        let tree = SharedTree::default();
        assert!(credit_message("GameModePregame.ShowCredits 0", &tree, Vec::new));
        assert!(!tree.0.lock().unwrap().up(Screen::Credits), "no list yet");
        credit_message("GameModePregame.RefreshCreditEntries", &tree, || {
            fixture_entries().into_iter().take(1).collect()
        });
        credit_message("GameModePregame.ShowCredits 1", &tree, Vec::new);
        assert!(!tree.0.lock().unwrap().up(Screen::Credits), "entry 1 is not listed");
        credit_message("GameModePregame.ShowCredits 0", &tree, Vec::new);
        let t = tree.0.lock().unwrap();
        assert_eq!(t.credits_name, FIXTURE_BASE_FILE);
        assert!(!t.credits_chargen);
        assert!(t.up(Screen::Credits));
    }

    /// The theme a command sets, or none for any other command.
    fn theme(c: &MusicCommand) -> Option<&str> {
        match c {
            MusicCommand::Theme(name) => Some(name),
            _ => None,
        }
    }

    /// The track a command asks for, with its hand-back flag and delay, or none for any other command.
    fn track(c: &MusicCommand) -> Option<(&str, bool, f32)> {
        match c {
            MusicCommand::Track {
                name,
                return_to_main,
                delay,
            } => Some((name, *return_to_main, *delay)),
            _ => None,
        }
    }

    /// With the end-of-game flag (+0x94, tested at 0x005BBA46) the theme `music/_EndOfGameCredits` is set
    /// (`SetTheme`, 0x005BBA6E) and no track is asked for.
    #[test]
    fn end_of_game_credits_set_their_theme() {
        let c = start_credits_music(true, false);
        assert_eq!(theme(&c), Some(END_OF_GAME_CREDITS_THEME));
        assert!(track(&c).is_none());
    }

    /// +0x94 comes first: the chargen flag (+0x95) is not looked at on that branch.
    #[test]
    fn end_of_game_credits_ignore_the_chargen_flag() {
        let c = start_credits_music(true, true);
        assert_eq!(theme(&c), Some(END_OF_GAME_CREDITS_THEME));
        assert!(track(&c).is_none());
    }

    /// The theme is set whether or not a theme plays: the null test of +0x58 (0x005BBA79) is on the other branch alone, and
    /// a theme command does not go through the track gate.
    #[test]
    fn end_of_game_credits_need_no_theme_playing() {
        let c = start_credits_music(true, false);
        assert!(matches!(c, MusicCommand::Theme(_)));
        assert!(track(&c).is_none());
    }

    /// Credits opened from character creation (+0x95 set, +0x94 clear) ask for the track `chargen` at once, not handing back
    /// to `main` (`SetTrack(name, 0, 0)` at 0x005BBAAA).
    #[test]
    fn chargen_credits_ask_for_the_chargen_track_at_once() {
        let c = start_credits_music(false, true);
        assert_eq!(track(&c), Some((CHARGEN_CREDITS_TRACK, false, 0.0)));
        assert!(theme(&c).is_none());
    }

    /// With neither flag the track `credits_df` is asked for at once, not handing back to `main` (0x005BBAD7).
    #[test]
    fn other_credits_ask_for_the_default_track_at_once() {
        let c = start_credits_music(false, false);
        assert_eq!(track(&c), Some((DEFAULT_CREDITS_TRACK, false, 0.0)));
        assert!(theme(&c).is_none());
    }

    /// Without +0x94 and with no theme (+0x58 null, JZ at 0x005BBA7D) nothing plays: the track the credits ask for is refused
    /// by the music system's gate, and with a theme it plays at once.
    #[test]
    fn a_credits_track_with_no_theme_playing_does_nothing() {
        use paragon_core::audio::{PlayTrack, play_track};
        for chargen in [false, true] {
            let (_, _, delay) = track(&start_credits_music(false, chargen)).expect("a track");
            assert_eq!(play_track(false, delay), PlayTrack::Refused);
            assert_eq!(play_track(true, delay), PlayTrack::Now);
        }
    }

    /// `GameModePregame::Enter` (0x0064CB50) pushes the data's scene unless it is -1 (`CMP -1` at 0x0064CCCF): with
    /// ShowStartMenu(TRUE)'s 62 the credits are pushed (0x0064CCD7) with the base game's file and the data's scene taken, so a
    /// second enter pushes nothing; with -1 (ShowStartMenu(FALSE), a failed load) none is pushed (`JZ` at 0x0064CCD2).
    #[test]
    fn pregame_enter_0x0064cb50_pushes_the_data_scene_unless_minus_one() {
        let mut t = paragon_core::gui_tree::Tree {
            pregame_scene: CREDITS_SCENE,
            ..Default::default()
        };
        enter_pregame(&mut t);
        assert_eq!(t.pushed, [Screen::Credits]);
        assert_eq!(
            t.credits_name,
            credits_file_name(BASE_CREDITS_ENTRY, &daolib_sys::language())
        );
        assert_eq!(t.pregame_scene, -1);
        enter_pregame(&mut t);
        assert_eq!(t.pushed, [Screen::Credits], "pushed once");

        let mut t = paragon_core::gui_tree::Tree {
            pregame_scene: -1,
            ..Default::default()
        };
        enter_pregame(&mut t);
        assert!(t.pushed.is_empty());
        assert!(!t.up(Screen::Credits));
    }

    /// `GameModePregame::Enter` (0x0064CB50) sets the theme `music/_menu` (0x00B06C0C, `SetTheme` at 0x0064CC91), with or
    /// without a scene.
    #[test]
    fn pregame_enter_0x0064cb50_sets_the_menu_theme() {
        for scene in [-1, CREDITS_SCENE] {
            let mut t = paragon_core::gui_tree::Tree {
                pregame_scene: scene,
                ..Default::default()
            };
            assert_eq!(theme(&enter_pregame(&mut t)), Some(PREGAME_THEME));
        }
        assert_eq!(PREGAME_THEME, "music/_menu");
    }

    /// The start writes no flag: the tree's `end_credits` and `credits_chargen` are as before, and the end (0x005BBB00)
    /// is what clears +0x94.
    #[test]
    fn starting_the_credits_music_leaves_the_flags() {
        let tree = SharedTree::default();
        {
            let mut t = tree.0.lock().unwrap();
            t.end_credits = true;
            t.credits_chargen = true;
        }
        let t = tree.0.lock().unwrap();
        start_credits_music(t.end_credits, t.credits_chargen);
        assert!(t.end_credits);
        assert!(t.credits_chargen);
    }
}
