//! The credits (scene 62, `GUI::GUICredits`, credits.gfx) and the music of the menu and the credits (#204), as the exe
//! has them (read in DAOrigins.exe for #204; DAOLib dev/AUDIO.md "The menu", "The credits";
//! dev/script_commands/game_modes.md "ShowStartMenu"):
//!
//! - **ShowStartMenu** (362, 0x0066A5A0) sets the music object's +0x94, "end-of-game credits", to bShowCredits (the
//!   script world's `end_credits_music`), and 0x005DD310 asks GM_PREGAME (8) with a `GameModePregameData` whose scene
//!   is 62 with credits, else -1 (`PregameData::scene`). With credits it names the credits `dao` (0x00AEB428), or the
//!   module's own where that names a resource (0x0064CD70 makes `<name>_<language>.cre`, 0x00B06C38): the module's name
//!   is kept with the scene (`pregame_credits_module`) and the enter names the file
//!   (`return_to_start_menu_credits_name`).
//! - **GameModePregame's enter** (0x0064CB50) tears the module down (here `savegame::start_over`, the Escape menu's
//!   Quit), sets the theme `music/_menu` (0x005BB510; pregame's track is `main`) and pushes the data's scene when it is
//!   not -1 (0x00610CE0).
//! - **The credits' show** (`GUICredits` slot 6, 0x0071FBC0) reads `<name>_<language>.cre` (a UTF-16 text with its byte
//!   order mark, 0xFEFF tested), counts its CR LF pairs (0x0071F8B0: `GUICredits.CreditsNewlines`, which the movie
//!   scales its scroll by) and keeps the text (`GUICredits.CreditsText`); then the music's credits start (0x005BBA20):
//!   with +0x94 the theme `music/_EndOfGameCredits`, else the track `chargen` when +0x95 is set, else `credits_df`, in
//!   the theme playing.
//! - **Their hide** (slot 7, 0x0071F620; the movie sends `GameModeController.HideGUIScreen Credits` on a click, a key
//!   or the text's end) runs the music's credits end (0x005BBB00): with +0x94 the theme `music/_menu` again and +0x94
//!   cleared, else the track `main`.
//! - **The start menu's Credits** (StartMenu.as `ShowCredits(n)`, `GameModePregame.ShowCredits <n>`,
//!   `HandleMessage_ShowCreditsMessage` 0x0064D050): the entry's name, +0x95 = (n != 0), the scene pushed. The entries'
//!   list (`RefreshCreditEntries` 0x0064D7A0: `dao`, then each add-in of AddIns.xml with a credits resource) is the
//!   tree's `credit_entries`, made when the movie's Credits button sends `GameModePregame.RefreshCreditEntries`
//!   (StartMenu.as, `ExternalCommands.SendMessage`); the movie then counts `GameModePregame.CreditEntryNames` (the
//!   entries' titles, shown by its module list when there are more than one: StartMenu.ms_CreditsList is set, the
//!   list's rows are `GameModePregame.CreditEntryNames.<i>` read by `GetString`, and a row's action calls
//!   `ShowCredits(i)`) and calls `ShowCredits(0)` if there is one. An `n` outside the list does nothing. The scene
//!   holds the entry's file name.
//!
//! The music object's two bytes outlive the module (the sound manager's): here they are the tree's `end_credits` and
//! `credits_chargen`, taken from the script world before the start over makes it again.

use crate::audio::music::MusicCommand;
use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::gui::GameMode;
use paragon_core::gui::full_screen::Screen;

/// The base game's credits entry title, the talk-table string `LocString(0x63788)` (0x0064D806).
const CREDITS_TITLE_STRING: u32 = 0x63788;

/// The credits' text and its CR LF pairs: the credits file the scene holds (`<name>_<language>.cre`, an entry's file
/// name, [`paragon_core::gui::mode_effects::credits_file_name`]), UTF-16 after its byte order mark (0x0071FBC0, which
/// finds the +0xF8 name as a resource).
fn read_credits(install: &paragon_assets::Index, file_name: &str) -> Option<(String, usize)> {
    let bytes = install.read(file_name).ok()?;
    let rest = bytes.strip_prefix(&[0xFF, 0xFE])?;
    let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    let text = String::from_utf16_lossy(&units);
    let newlines = paragon_core::gui::mode_effects::count_newlines(&units);
    Some((text, newlines))
}

/// The credits' entries over the install: the add-ins AddIns.xml lists, and the resource manager's `HasResource` (the
/// index's copies). The base entry's title is the talk-table string 0x63788; an add-in's is its title in the game's
/// language (`AddInRecord::GetLocalizedText` 0x005EDEE0 with the options' Locale, [`paragon_assets::Index::addins`]).
fn refresh_credit_entries(
    install: &paragon_assets::Index,
    talks: &Talks,
) -> Vec<paragon_core::gui::mode_effects::CreditEntry> {
    use paragon_core::gui::mode_effects::handle_message_refresh_credit_entries_message as refresh;

    let records = install.addins(); // the manager's records, 0x0064D8C4 to 0x0064D8D5
    let add_ins: Vec<(&str, &str)> = records.iter().map(|r| (r.name.as_str(), r.title.as_str())).collect();
    let title = talks.string(CREDITS_TITLE_STRING).unwrap_or_default();
    refresh(&title, &add_ins, &paragon_assets::language(), |file| install.has(file)) // text factory 0x00788FA0; GetLocalizedText 0x005EDEE0
}

/// ShowStartMenu's switch to GM_PREGAME, taken by the host: the music object's flag kept, the scene the pregame data
/// holds kept for the enter, and the game let go to the start menu (the module's teardown, `gui_saves::run_jobs`). In
/// the start menu, the pregame's enter: the theme `music/_menu` once the start-up movies are over, and the scene
/// pushed.
pub(crate) fn pregame(
    tree: Res<SharedTree>,
    interface: Res<paragon_core::gui::Interface>,
    mode: Res<State<GameMode>>,
    install: Res<Install>,
    mut music: MessageWriter<MusicCommand>,
    switches: Option<MessageReader<StateTransitionEvent<GameMode>>>,
    mut entered: Local<bool>,
) {
    // Each switch into the pregame mode is an enter, done once the start menu is up and its movies over; read every
    // frame, whatever returns below.
    if switches.is_some_and(|mut s| s.read().any(|s| s.entered == Some(GameMode::Pregame))) {
        *entered = true;
    }
    let mut t = tree.lock();
    let i = &*interface;
    if t.front_end == 2 && *mode.get() == GameMode::Pregame && !t.to_start_menu {
        info!(
            "front end: ShowStartMenu (credits music {}, scene {})",
            i.end_credits_music, i.pregame.scene
        );
        t.end_credits = i.end_credits_music;
        t.pregame_scene = i.pregame.scene;
        t.pregame_credits_module = i.pregame.credits_module.clone();
        t.to_start_menu = true;
        return;
    }
    if t.front_end == 0 && !t.movie_playing && std::mem::take(&mut *entered) {
        // `GameModePregame::Enter` (0x0064CB50): the data's scene pushed, and the theme set (SetTheme, CALL 0x005BB510
        // at 0x0064CC91); the credits named as `ReturnToStartMenu` (0x005DD310) does, over the resource manager's
        // `HasResource`.
        let theme = t.game_mode_pregame_enter(&paragon_assets::language(), |file| install.0.has(file));
        info!("front end: the pregame mode entered (theme {theme})");
        music.write(MusicCommand::Theme(theme.into()));
    }
}

/// The theme the credits play at the game's end (the string at 0x00AFED64).
pub(crate) const END_OF_GAME_CREDITS_THEME: &str = "music/_EndOfGameCredits";
/// The track the credits play when opened from character creation (the string at 0x00AFED1C).
pub(crate) const CHARGEN_CREDITS_TRACK: &str = "chargen";
/// The track the credits play otherwise (the string at 0x00AFED4C).
pub(crate) const DEFAULT_CREDITS_TRACK: &str = "credits_df";

/// `MusicController::StartCreditsMusic` (0x005BBA20): with the end-of-game flag (+0x94) the theme
/// [`END_OF_GAME_CREDITS_THEME`] (`SetTheme`, flag false); else, in the theme playing, the track
/// [`CHARGEN_CREDITS_TRACK`] with +0x95 set or [`DEFAULT_CREDITS_TRACK`] without, at once and not handing back to
/// `main` (`SetTrack(name, 0, 0)`). The exe skips the track when no theme is set (+0x58 null, 0x005BBA7D); the music
/// system refuses a track then.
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

/// The credits' show and hide (GUICredits slots 6 and 7, `OnShow` 0x0071FBC0 and `Close` 0x0071F620), at each show
/// and close of their scene ([`crate::ui::scenes::SceneChange`], in the order called): the text read as the scene
/// comes, and the music's credits start and end.
pub(crate) fn show(
    tree: Res<SharedTree>,
    install: Res<Install>,
    mut music: MessageWriter<MusicCommand>,
    changes: Option<MessageReader<crate::ui::scenes::SceneChange>>,
) {
    let Some(mut changes) = changes else { return };
    for change in changes.read().filter(|c| c.screen == Screen::Credits) {
        let mut t = tree.lock();
        if change.shown {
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
}

/// The theme the credits' end puts back after the end-of-game credits (the wide string at 0x00AFED94, pushed at
/// 0x005BBB2F).
pub(crate) const END_CREDITS_THEME: &str = "music/_menu";

/// The track the credits' end asks for otherwise (the wide string at 0x00AFEBD8, pushed at 0x005BBB82).
pub(crate) const END_CREDITS_TRACK: &str = "main";

/// `MusicController::EndCreditsMusic` (0x005BBB00), run by the credits' hide (`GUICredits::Close` 0x0071F620): with the
/// end-of-game credits flag (+0x94, the tree's `end_credits`) the theme `music/_menu` (SetTheme 0x005BB510, false) and
/// the flag cleared (0x005BBB64); else the track `main` in the theme playing (SetTrack 0x005B6D40 with 0, 0: no
/// hand-back, at once), which the music refuses when no theme is set (+0x58 null, 0x005BBB80; `music::play_track`).
pub(crate) fn end_credits_music(t: &mut paragon_core::gui::tree::Tree) -> MusicCommand {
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

/// The start menu's Credits: `GameModePregame.RefreshCreditEntries` makes the list (0x0064D7A0, built by the text
/// factory 0x00788FA0), `GameModePregame.ShowCredits <n>` shows entry n (0x0064D050). True where it was one.
pub(crate) fn message(message: &str, tree: &SharedTree, install: &paragon_assets::Index, talks: &Talks) -> bool {
    credit_message(message, tree, || refresh_credit_entries(install, talks))
}

/// [`message`] with the list's making given (the install's, or a test's).
fn credit_message(
    message: &str,
    tree: &SharedTree,
    entries: impl FnOnce() -> Vec<paragon_core::gui::mode_effects::CreditEntry>,
) -> bool {
    tree.lock().credit_message(message, entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::gui::mode_effects::CreditEntry;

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

    /// The start menu's Credits button (StartMenu.as): it sends RefreshCreditEntries, counts `CreditEntryNames` (more
    /// than one: the module list is played, each row's text `CreditEntryNames.<i>`), and a pick of row i calls
    /// ShowCredits(i), which names entry i's file for the scene and sets the chargen music flag for any row but the
    /// first.
    #[test]
    fn the_credits_list_is_filled_by_the_refresh_and_a_pick_shows_that_entry() {
        let tree = SharedTree::default();
        assert!(credit_message(
            "GameModePregame.RefreshCreditEntries",
            &tree,
            fixture_entries
        ));
        {
            let t = tree.lock();
            assert_eq!(t.count("GameModePregame.CreditEntryNames"), FIXTURE_ENTRY_COUNT);
            assert_eq!(
                t.get("GameModePregame.CreditEntryNames.1").as_deref(),
                Some(FIXTURE_ADDIN_TITLE)
            );
        }
        assert!(credit_message("GameModePregame.ShowCredits 1", &tree, Vec::new));
        let t = tree.lock();
        assert_eq!(t.credits_name, FIXTURE_ADDIN_FILE);
        assert!(t.credits_chargen);
        assert!(t.up(Screen::Credits));
    }

    /// With one entry the movie calls ShowCredits(0): the base file, no chargen music; before a refresh, or past the
    /// list's end, nothing is shown (0x0064D09F).
    #[test]
    fn show_credits_zero_names_the_base_file_and_an_unlisted_entry_shows_nothing() {
        let tree = SharedTree::default();
        assert!(credit_message("GameModePregame.ShowCredits 0", &tree, Vec::new));
        assert!(!tree.lock().up(Screen::Credits), "no list yet");
        credit_message("GameModePregame.RefreshCreditEntries", &tree, || {
            fixture_entries().into_iter().take(1).collect()
        });
        credit_message("GameModePregame.ShowCredits 1", &tree, Vec::new);
        assert!(!tree.lock().up(Screen::Credits), "entry 1 is not listed");
        credit_message("GameModePregame.ShowCredits 0", &tree, Vec::new);
        let t = tree.lock();
        assert_eq!(t.credits_name, FIXTURE_BASE_FILE);
        assert!(!t.credits_chargen);
        assert!(t.up(Screen::Credits));
    }

    /// A command as the theme it sets and the track it asks for (its name, hand-back flag and delay), one of them none.
    fn parts(c: &MusicCommand) -> (Option<&str>, Option<(&str, bool, f32)>) {
        match c {
            MusicCommand::Theme(name) => (Some(name), None),
            MusicCommand::Track {
                name,
                return_to_main,
                delay,
            } => (None, Some((name, *return_to_main, *delay))),
            other => panic!("a theme or a track, not {other:?}"),
        }
    }

    /// `MusicController::StartCreditsMusic` 0x005BBA20 by its two flags, each row named by the rule it holds to. The
    /// start writes no flag (it takes them by value): the end (0x005BBB00) is what clears +0x94.
    #[test]
    fn start_credits_music_0x005bba20() {
        let at_once = |name| (None, Some((name, false, 0.0)));
        for (rule, end_credits, chargen, wanted) in [
            // With the end-of-game flag (+0x94, tested at 0x005BBA46) the theme `music/_EndOfGameCredits` is set
            // (`SetTheme`, 0x005BBA6E) and no track is asked for. The theme is set whether or not a theme plays: the
            // null test of +0x58 (0x005BBA79) is on the other branch alone, and a theme command does not go through the
            // track gate.
            (
                "end-of-game credits set their theme",
                true,
                false,
                (Some(END_OF_GAME_CREDITS_THEME), None),
            ),
            // +0x94 comes first: the chargen flag (+0x95) is not looked at on that branch.
            (
                "end-of-game credits ignore the chargen flag",
                true,
                true,
                (Some(END_OF_GAME_CREDITS_THEME), None),
            ),
            // Credits opened from character creation (+0x95 set, +0x94 clear) ask for the track `chargen` at once, not
            // handing back to `main` (`SetTrack(name, 0, 0)` at 0x005BBAAA).
            (
                "chargen credits ask for the chargen track",
                false,
                true,
                at_once(CHARGEN_CREDITS_TRACK),
            ),
            // With neither flag the track `credits_df` is asked for at once, not handing back to `main` (0x005BBAD7).
            // Without +0x94 the credits ask the theme playing for their track at once (no delay); with no theme the
            // music controller refuses it (`PlayTrack` 0x005B70C8, core's `MusicController::play_track`).
            (
                "other credits ask for the default track",
                false,
                false,
                at_once(DEFAULT_CREDITS_TRACK),
            ),
        ] {
            assert_eq!(parts(&start_credits_music(end_credits, chargen)), wanted, "{rule}");
        }
    }

    /// `MusicController::EndCreditsMusic` 0x005BBB00 from the tree's two flags: the command, and the flags it leaves.
    #[test]
    fn end_credits_music_0x005bbb00() {
        let main = (None, Some((END_CREDITS_TRACK, false, 0.0)));
        for (rule, end_credits, credits_chargen, wanted) in [
            // EndCreditsMusic with +0x94 set: the theme `music/_menu`, and no track (it returns at 0x005BBB7B).
            (
                "after the game: the menu theme",
                true,
                false,
                (Some(END_CREDITS_THEME), None),
            ),
            // EndCreditsMusic without +0x94: SetTrack(`main`, 0, 0), at once and with no hand-back; no theme is set,
            // and the flag stays clear.
            ("without the flag: main at once without hand-back", false, false, main),
            // EndCreditsMusic reads only +0x94: the chargen flag (+0x95, which the credits' start reads) changes
            // nothing at the end and is left as it is.
            ("the chargen flag is ignored", false, true, main),
        ] {
            let mut t = paragon_core::gui::tree::Tree {
                end_credits,
                credits_chargen,
                ..Default::default()
            };
            assert_eq!(parts(&end_credits_music(&mut t)), wanted, "{rule}");
            // EndCreditsMusic clears +0x94 (0x005BBB64): a second close of the credits asks for the track `main`.
            assert!(!t.end_credits, "{rule}");
            assert_eq!(t.credits_chargen, credits_chargen, "{rule}");
            assert_eq!(parts(&end_credits_music(&mut t)), main, "{rule}: the next end");
        }
    }
}
