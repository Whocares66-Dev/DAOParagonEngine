//! The full-screen scenes, one table (#366): each screen's id, name, movie, class, book bit and whether it keeps the HUD up.
//!
//! The table is the scene list the engine builds in `DragonAgeGUISystem`'s constructor (0x00613B40; DAOLib dev/GUI.md, the
//! 61-scene list): a scene's id (script.ldf's `GUI_*`), the movie file it plays, the class `FinishScene` is called on, the
//! book-frame bit (scene bit 8, the world blurred behind it) and its place among the twelve panels
//! `IsFullScreenPanelShown` (0x00606DB0) names, which keep the HUD up. What the engine does as a scene comes up or goes
//! (its `OnShow` and `Close`) is the host's, by screen.

use super::tree::Screen;

/// A full-screen scene.
pub struct SceneDef {
    pub screen: Screen,
    /// script.ldf's `GUI_*` id.
    pub id: i32,
    /// The name `ToggleFullScreenGUI` and `SetFullScreenGUI` are given.
    pub name: &'static str,
    /// Another name the movies give it.
    pub alias: Option<&'static str>,
    /// The movie file, without `.gfx`.
    pub movie: &'static str,
    /// The scene class the movie registers, whose `FinishScene` the engine calls on a hide.
    pub class: &'static str,
    /// The book-frame bit (scene bit 8).
    pub book: bool,
    /// One of the twelve `IsFullScreenPanelShown` names, which keep the HUD up.
    pub panel: bool,
}

const fn scene(
    screen: Screen,
    id: i32,
    name: &'static str,
    movie: &'static str,
    class: &'static str,
    book: bool,
    panel: bool,
) -> SceneDef {
    SceneDef {
        screen,
        id,
        name,
        alias: None,
        movie,
        class,
        book,
        panel,
    }
}

/// Every screen, [`Screen::None`] first.
pub static SCENES: [SceneDef; 22] = [
    scene(Screen::None, -1, "", "", "", false, false),
    scene(Screen::Inventory, 8, "Inventory", "inventory", "Inventory", true, true),
    scene(
        Screen::CharacterRecord,
        0,
        "CharacterRecord",
        "characterrecord",
        "CharacterRecord",
        true,
        true,
    ),
    scene(Screen::LevelUp, 46, "LevelUp", "levelup", "LevelUp", true, true),
    scene(Screen::MainMenu, 20, "MainMenu", "mainmenu", "MainMenu", false, false),
    scene(Screen::SaveLoad, 21, "SaveLoad", "saveload", "SaveLoad", false, false),
    scene(Screen::Journal, 9, "Journal", "journal", "Journal", true, true),
    scene(Screen::Map, 15, "Map", "map", "Map", true, true),
    scene(Screen::WorldMap, 16, "WorldMap", "worldmap", "WorldMap", true, true),
    SceneDef {
        alias: Some("OptionsMenu"),
        ..scene(
            Screen::Options,
            17,
            "Options",
            "optionsmenu",
            "OptionsMenu",
            false,
            false,
        )
    },
    scene(Screen::Store, 32, "Store", "store", "Store", true, true),
    scene(
        Screen::PartyPicker,
        // GUI_PARTYPICKER, as the scene list of 0x00613B40 has it.
        27,
        "PartyPicker",
        "partypicker",
        "PartyPicker",
        false,
        false,
    ),
    scene(Screen::Chanters, 22, "Chanters", "chanters", "Chanters", false, true),
    scene(Screen::Tactics, 23, "Tactics", "tactics", "Tactics", true, true),
    scene(Screen::Crafting, 38, "Crafting", "crafting", "Crafting", true, true),
    scene(Screen::Credits, 62, "Credits", "credits", "Credits", false, false),
    // GUISkills' and GUISpellsTalents' show (0x0072FBB0, 0x0072FF10) give the scene the file `abilities` there.
    scene(Screen::Skills, 13, "Skills", "abilities", "AbilityScene", true, true),
    scene(
        Screen::SpellsTalents,
        10,
        "SpellsTalents",
        "abilities",
        "AbilityScene",
        true,
        true,
    ),
    scene(
        Screen::ItemExamine,
        58,
        "ItemExamine",
        "itemexamine",
        "ItemExamine",
        false,
        false,
    ),
    scene(
        Screen::ItemUpgrade,
        0x25,
        "ItemUpgrade",
        "itemupgrade",
        "ItemUpgrade",
        false,
        false,
    ),
    scene(Screen::FadeMap, 0x1F, "FadeMap", "fademap", "FadeMap", false, false),
    // FadeToBlackLoading (0x22): shown by the party picker's exit (0x00765960), hidden by the picker's leave (0x0076BEC0). Its
    // OnShow (0x007281C0) clears the byte its FadeCompleteMessage (0x007281B0) sets; party.rs does so as it shows it.
    scene(
        Screen::FadeToBlackLoading,
        0x22,
        "FadeToBlackLoading",
        "load_fade",
        "GUIFadeToBlackLoading",
        false,
        false,
    ),
];

/// The row of a screen.
pub fn def(screen: Screen) -> &'static SceneDef {
    SCENES.iter().find(|d| d.screen == screen).unwrap_or(&SCENES[0])
}

/// The screen a name is given for (`ToggleFullScreenGUI Inventory`, or `OptionsMenu` as its class names it).
pub fn named(name: &str) -> Option<Screen> {
    let name = name.trim();
    SCENES
        .iter()
        .skip(1)
        .find(|d| d.name == name || d.alias == Some(name))
        .map(|d| d.screen)
}

/// The screen a movie is the scene of (the first of two that share one, `abilities`); none for a HUD movie.
pub fn of_movie(movie: &str) -> Screen {
    SCENES
        .iter()
        .skip(1)
        .find(|d| d.movie == movie)
        .map_or(Screen::None, |d| d.screen)
}

/// The bit of a scene's `b` (`GUIScene`'s fourth argument, kept at +0xA0) that has the world not drawn while the scene is
/// up: `GUIScene::OnShow` tests it at 0x00A55850 to switch the drawing off, `GUIScene::Close` at 0x00A55919 to give it back.
pub const SCENE_B_WORLD_OFF: u8 = 1;
/// The bit of `b` whose scene plays the interface sound row 2, "Click", as it is shown: tested at 0x00A5587C.
pub const SCENE_B_CLICK: u8 = 2;
/// The bit of `b` whose scene goes by its movie's Outro: tested at 0x00A55934.
pub const SCENE_B_OUTRO: u8 = 4;
/// The bit of `b` of the book's screens: tested at 0x00A558BF as the scene is shown, at 0x00A5595E as it closes.
pub const SCENE_B_BOOK: u8 = 8;

/// The row of the interface sounds `GUIScene::OnShow` plays for a scene with [`SCENE_B_CLICK`] (the `PUSH 0x2` at
/// 0x00A55898, `GUIManager::PlayGUISound`'s row).
pub const SCENE_SHOW_SOUND_ROW: i32 = 2;
/// The sound's name in that row (the wide string at 0xB05DAC, pushed at 0x00A55885).
pub const SCENE_SHOW_SOUND: &str = "Click";

/// What `GUIScene::OnShow` does besides showing the scene's movie, in the exe's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneShow {
    /// The world is not drawn (the graphics' slot 0x98 with 0, 0x00A55869), before the movie is shown.
    pub world_off: bool,
    /// The interface sound [`SCENE_SHOW_SOUND_ROW`], [`SCENE_SHOW_SOUND`] is played (0x00A558A9), after the movie is shown
    /// (the GUI system's slot 0x44 with the scene's name, 0x00A5587A).
    pub click: bool,
    /// `SetShowBookBack(true)` (the GUI system's slot 0x64 with 1, 0x00A558E9), then `ShowScene` of the book's back, scene
    /// 0x3B (slot 0x34, the `PUSH 0x3B` at 0x00A558FB), after the scene is marked shown: `BookBack::book_shown`.
    pub book_back_up: bool,
}

/// `GUI::GUIScene::OnShow` 0x00A55820, the show every scene's own OnShow ends in, by the scene's `b` (+0xA0): a scene with
/// [`SCENE_B_WORLD_OFF`] has the world's drawing switched off first; the scene's movie is shown (by its name); one with
/// [`SCENE_B_CLICK`] plays "Click"; the scene is then shown (+0xBC set, +0xBD cleared, 0x00A558C6 and 0x00A558CD,
/// whatever its bits); and a scene with [`SCENE_B_BOOK`] puts the book's back up. Each bit is read on its own.
///
/// Left: the test at 0x00A55846 is the length of the scene's name (the string at +0x58, its length at +0x6C), which no
/// scene lacks: each of `DragonAgeGUISystem`'s scenes (0x00613B40) is built with its name. The pointers the calls go
/// through (`g_graphics`, the GUI system at +0xB8, `g_clientExoApp` +0x158) are the exe's way to them, and the two shown
/// bytes are one state here, as in [`gui_scene_close`]: a scene is up or not (the tree's screen, `BookBack::back_up`, the
/// load screen's `up`).
pub fn gui_scene_on_show(b: u8) -> SceneShow {
    SceneShow {
        world_off: b & SCENE_B_WORLD_OFF != 0,
        click: b & SCENE_B_CLICK != 0,
        book_back_up: b & SCENE_B_BOOK != 0,
    }
}

/// How `GUIScene::Close` takes a scene's movie down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneLeave {
    /// `GUISystem::CloseScreen` (the GUI system's slot 0x48, 0x00A5595C): the movie is finished and dropped at once.
    CloseScreen,
    /// `PlayOutro` (slot 0x144, 0x00A5594F): the movie plays its Outro and is dropped when it names itself to be stopped.
    PlayOutro,
}

/// What `GUIScene::Close` does, in the exe's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneClose {
    /// The world is drawn again (the graphics' slot 0x98 with 1, 0x00A55932), before the movie is touched.
    pub world_on: bool,
    /// The way the movie goes.
    pub leave: SceneLeave,
    /// `SetShowBookBack(false)` follows (the GUI system's slot 0x64 with 0, 0x00A55987).
    pub book_back_off: bool,
}

/// `GUI::GUIScene::Close` 0x00A55910, the close every scene's own Close runs, by the scene's `b` (+0xA0): a scene with
/// [`SCENE_B_WORLD_OFF`] gives the world's drawing back first; one with [`SCENE_B_OUTRO`] plays its movie's Outro and
/// stays until the movie closes it, any other is closed at once through `CloseScreen`; the scene is then not shown (both
/// bytes cleared, 0x00A55965 and 0x00A5596C, whichever way the movie goes); and a scene with [`SCENE_B_BOOK`] ends with
/// `SetShowBookBack(false)`.
///
/// Left: the test at 0x00A55913 is the length of the scene's name (the string at +0x58, its length at +0x6C), which no
/// scene lacks: each of `DragonAgeGUISystem`'s scenes (0x00613B40) is built with its name. The GUI system's pointer
/// (+0xB8) and its slots are the exe's way to the calls, and the two shown bytes are one state here: a scene is up or not
/// (the tree's screen, `BookBack::back_up`, the load screen's `up`).
pub fn gui_scene_close(b: u8) -> SceneClose {
    SceneClose {
        world_on: b & SCENE_B_WORLD_OFF != 0,
        leave: if b & SCENE_B_OUTRO != 0 {
            SceneLeave::PlayOutro
        } else {
            SceneLeave::CloseScreen
        },
        book_back_off: b & SCENE_B_BOOK != 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GUIScene::Close` (0x00A55910) gives the world's drawing back (graphics slot 0x98 with 1, 0x00A55932) for a scene
    /// whose b has bit 1 (the test at 0x00A55919) and for no other: LightLoading's 1 and Loading's 5 do, the saving
    /// screen's 6, the world map's 8 and a plain scene's 0 do not.
    #[test]
    fn gui_scene_close_0x00a55910_gives_world_drawing_back_for_the_world_off_bit_alone() {
        assert_eq!(SCENE_B_WORLD_OFF, 1);
        assert!(gui_scene_close(1).world_on);
        assert!(gui_scene_close(5).world_on);
        for b in [0, 2, 4, 6, 8, 10] {
            assert!(!gui_scene_close(b).world_on, "b {b}");
        }
    }

    /// `GUICharacterRecord::Close` (0x0073BF30) ends in `GUIScene::Close` (the JMP to 0x00A55910 at 0x0073BF53): the record, a
    /// book scene, is closed at once through `CloseScreen`, gives no world drawing back and turns the book's back off.
    #[test]
    fn gui_character_record_close_0x0073bf30_ends_in_the_scenes_close_of_a_book_scene() {
        assert!(def(Screen::CharacterRecord).book);
        let close = gui_scene_close(SCENE_B_BOOK);
        assert_eq!(close.leave, SceneLeave::CloseScreen);
        assert!(!close.world_on);
        assert!(close.book_back_off);
    }

    /// A scene whose b has bit 4 (the test at 0x00A55934) is not closed: its movie plays its Outro (GUI system slot
    /// 0x144, 0x00A5594F). Loading (5), the saving screen (6) and the fade screen (4) go so.
    #[test]
    fn gui_scene_close_0x00a55910_plays_the_outro_of_a_scene_with_the_outro_bit() {
        assert_eq!(SCENE_B_OUTRO, 4);
        for b in [4, 5, 6] {
            assert_eq!(gui_scene_close(b).leave, SceneLeave::PlayOutro, "b {b}");
        }
    }

    /// A scene whose b has no bit 4 takes the JZ at 0x00A55941 to `CloseScreen` (slot 0x48, 0x00A5595C): it is dropped
    /// at once and no Outro is played. LightLoading (b 1, `GUILightLoading` 0x007280B0), the world map (8), the book's
    /// screens (8, 10) and a plain scene (0) go so.
    #[test]
    fn gui_scene_close_0x00a55910_closes_a_scene_without_the_outro_bit_at_once() {
        for b in [0, 1, 2, 8, 10] {
            assert_eq!(gui_scene_close(b).leave, SceneLeave::CloseScreen, "b {b}");
        }
    }

    /// A scene whose b has bit 8 (the test at 0x00A5595E) ends with `SetShowBookBack(false)` (slot 0x64 with 0,
    /// 0x00A55987), and no other does.
    #[test]
    fn gui_scene_close_0x00a55910_clears_show_book_back_for_the_book_bit_alone() {
        assert_eq!(SCENE_B_BOOK, 8);
        assert!(gui_scene_close(8).book_back_off);
        assert!(gui_scene_close(10).book_back_off);
        for b in [0, 1, 2, 4, 5, 6] {
            assert!(!gui_scene_close(b).book_back_off, "b {b}");
        }
    }

    /// The three tests read the same b one after another (0x00A55919, 0x00A55934, 0x00A5595E) and none skips another:
    /// every mask of the three bits gives each effect by its own bit.
    #[test]
    fn gui_scene_close_0x00a55910_follows_each_bit_on_its_own() {
        for b in 0..16u8 {
            let close = gui_scene_close(b);
            assert_eq!(close.world_on, b & 1 != 0, "b {b}");
            assert_eq!(close.leave == SceneLeave::PlayOutro, b & 4 != 0, "b {b}");
            assert_eq!(close.book_back_off, b & 8 != 0, "b {b}");
        }
    }

    /// `GUIScene::OnShow` (0x00A55820) switches the world's drawing off (graphics slot 0x98 with 0, 0x00A55869) for a scene
    /// whose b has bit 1 (the test at 0x00A55850), and for no other.
    #[test]
    fn gui_scene_on_show_0x00a55820_switches_the_world_off_for_the_world_off_bit_alone() {
        assert_eq!(SCENE_B_WORLD_OFF, 1);
        assert!(gui_scene_on_show(1).world_off);
        assert!(gui_scene_on_show(5).world_off);
        for b in [0, 2, 4, 6, 8, 10] {
            assert!(!gui_scene_on_show(b).world_off, "b {b}");
        }
    }

    /// A scene whose b has bit 2 (the test at 0x00A5587C) plays the interface sound row 2, "Click" (0x00A55898, the string
    /// at 0xB05DAC), as it is shown; no other does.
    #[test]
    fn gui_scene_on_show_0x00a55820_clicks_for_the_click_bit_alone() {
        assert_eq!(SCENE_B_CLICK, 2);
        assert_eq!(SCENE_SHOW_SOUND_ROW, 2);
        assert_eq!(SCENE_SHOW_SOUND, "Click");
        for b in [2, 6, 10] {
            assert!(gui_scene_on_show(b).click, "b {b}");
        }
        for b in [0, 1, 4, 5, 8] {
            assert!(!gui_scene_on_show(b).click, "b {b}");
        }
    }

    /// A scene whose b has bit 8 (the test at 0x00A558BF) puts the book's back up (`SetShowBookBack(true)`, slot 0x64 with 1,
    /// 0x00A558E9; `ShowScene(0x3B)`, 0x00A558FD); no other does.
    #[test]
    fn gui_scene_on_show_0x00a55820_raises_the_book_back_for_the_book_bit_alone() {
        assert_eq!(SCENE_B_BOOK, 8);
        assert!(gui_scene_on_show(8).book_back_up);
        assert!(gui_scene_on_show(10).book_back_up);
        for b in [0, 1, 2, 4, 5, 6] {
            assert!(!gui_scene_on_show(b).book_back_up, "b {b}");
        }
    }

    /// The three tests read the same b one after another (0x00A55850, 0x00A5587C, 0x00A558BF) and none skips another;
    /// the outro bit (4) does nothing to the show.
    #[test]
    fn gui_scene_on_show_0x00a55820_follows_each_bit_on_its_own() {
        for b in 0..16u8 {
            let show = gui_scene_on_show(b);
            assert_eq!(show.world_off, b & 1 != 0, "b {b}");
            assert_eq!(show.click, b & 2 != 0, "b {b}");
            assert_eq!(show.book_back_up, b & 8 != 0, "b {b}");
            assert_eq!(show, gui_scene_on_show(b & !SCENE_B_OUTRO), "b {b}");
        }
    }

    /// The show marks the scene shown and not closing (+0xBC = 1, +0xBD = 0; 0x00A558C6, 0x00A558CD) whatever its bits:
    /// a screen shown while another was closing is the one up, and nothing is closing.
    #[test]
    fn gui_scene_on_show_0x00a55820_marks_the_scene_shown_and_not_closing() {
        for screen in [Screen::Options, Screen::Journal, Screen::WorldMap] {
            let mut t = super::super::tree::Tree {
                closing: true,
                ..Default::default()
            };
            t.show_screen(screen);
            assert_eq!(t.screen, screen);
            assert!(t.up(screen));
            assert!(!t.closing, "{screen:?}");
        }
    }

    /// The show's world-off and book back are undone by the close of the same b (`GUIScene::Close` 0x00A55910): what the
    /// show switches off the close gives back, what the show raises the close lets go, and nothing else.
    #[test]
    fn gui_scene_on_show_0x00a55820_is_undone_by_the_close_of_the_same_b() {
        for b in 0..16u8 {
            let (show, close) = (gui_scene_on_show(b), gui_scene_close(b));
            assert_eq!(show.world_off, close.world_on, "b {b}");
            assert_eq!(show.book_back_up, close.book_back_off, "b {b}");
        }
    }

    /// The book back goes up after the scene is marked shown (0x00A558C6 before 0x00A558E9): a book screen shown is up
    /// first, and the book's back follows it, raised as the book is seen up.
    #[test]
    fn gui_scene_on_show_0x00a55820_raises_the_book_back_once_the_scene_is_up() {
        let mut t = super::super::tree::Tree {
            front_end: 2,
            ..Default::default()
        };
        assert!(gui_scene_on_show(SCENE_B_CLICK | SCENE_B_BOOK).book_back_up);
        t.show_screen(Screen::Journal);
        assert!(t.book_up());
        assert!(!t.bookback.back_up, "not before the show is seen");
        let (mut was_up, mut was_map) = (false, false);
        t.book_scene(&mut was_up, &mut was_map);
        assert!(t.bookback.back_up);
    }

    /// The scenes by their constructors' b: the book screens and `abilities` (10) click and raise the book, the saving
    /// screen (6) and the achievement popup (2) click, the inventory, level-up, crafting, tactics and world map (8) raise
    /// the book alone, Loading (5) and LightLoading (1) switch the world off alone, a plain scene (0) does none.
    #[test]
    fn gui_scene_on_show_0x00a55820_by_the_scenes_b() {
        let show = |b| {
            let s = gui_scene_on_show(b);
            (s.world_off, s.click, s.book_back_up)
        };
        assert_eq!(show(SCENE_B_CLICK | SCENE_B_BOOK), (false, true, true));
        assert_eq!(show(SCENE_B_CLICK | SCENE_B_OUTRO), (false, true, false));
        assert_eq!(show(SCENE_B_CLICK), (false, true, false));
        assert_eq!(show(SCENE_B_BOOK), (false, false, true));
        assert_eq!(show(SCENE_B_WORLD_OFF | SCENE_B_OUTRO), (true, false, false));
        assert_eq!(show(SCENE_B_WORLD_OFF), (true, false, false));
        assert_eq!(show(0), (false, false, false));
    }

    #[test]
    fn every_screen_has_one_row_and_names_find_it_back() {
        for (i, d) in SCENES.iter().enumerate() {
            assert_eq!(
                SCENES.iter().filter(|o| o.screen == d.screen).count(),
                1,
                "{:?}",
                d.screen
            );
            assert_eq!(def(d.screen).id, d.id);
            if i > 0 {
                assert_eq!(named(d.name), Some(d.screen));
            }
        }
        assert_eq!(named("OptionsMenu"), Some(Screen::Options));
        assert_eq!(named("NoSuch"), None);
    }

    #[test]
    fn a_movie_names_its_scene_and_the_two_that_share_abilities_give_the_first() {
        assert_eq!(of_movie("optionsmenu"), Screen::Options);
        assert_eq!(of_movie("abilities"), Screen::Skills);
        assert_eq!(of_movie("quickbar"), Screen::None);
        assert_eq!(def(Screen::SpellsTalents).movie, "abilities");
    }

    #[test]
    fn the_twelve_panels_and_the_book_scenes_are_as_the_engine_lists_them() {
        let panels: Vec<Screen> = SCENES.iter().filter(|d| d.panel).map(|d| d.screen).collect();
        assert_eq!(panels.len(), 12);
        assert!(SCENES.iter().filter(|d| d.book).all(|d| d.panel));
        assert!(!def(Screen::Options).panel && !def(Screen::MainMenu).panel);
        // The ids the scripts name them by.
        assert_eq!(def(Screen::Inventory).id, 8);
        assert_eq!(def(Screen::SpellsTalents).id, 10);
    }

    /// `GUIJournal`'s constructor (0x007083F0) gives the scene the name "Journal" (0xB02464) and the movie "journal"
    /// (0xB15DD0), its `b` with the book bit (0xA, 0x00708443).
    #[test]
    fn gui_journal_0x007083f0_is_the_journal_scene_of_the_journal_movie() {
        let d = def(Screen::Journal);
        assert_eq!(d.name, "Journal");
        assert_eq!(d.movie, "journal");
        assert_eq!(named("Journal"), Some(Screen::Journal));
        assert_eq!(of_movie("journal"), Screen::Journal);
        assert!(d.book);
    }

    /// `GUISkills::GUISkills` (0x0072FD10) names the scene "Skills" (0xB1750C, pushed at 0x0072FD4A), the name the toggle
    /// and set messages give.
    #[test]
    fn gui_skills_0x0072fd10_is_the_scene_named_skills() {
        assert_eq!(def(Screen::Skills).name, "Skills");
        assert_eq!(named("Skills"), Some(Screen::Skills));
        assert_eq!(named("skills"), None);
    }

    /// `GUISkills::GUISkills` (0x0072FD10) gives the file "skills" (0xB1A0D0, 0x0072FD3C), which the install has not; its
    /// show (0x0072FBB0) replaces it with `abilities`, the movie the spells' scene shares, so no `skills` movie names it.
    #[test]
    fn gui_skills_0x0072fd10_plays_the_abilities_movie_not_skills() {
        assert_eq!(def(Screen::Skills).movie, "abilities");
        assert_eq!(def(Screen::Skills).movie, def(Screen::SpellsTalents).movie);
        assert_eq!(of_movie("skills"), Screen::None);
        assert!(def(Screen::Skills).book);
    }

    /// `GUISpellsTalents::GUISpellsTalents` (0x00730080) names the scene "SpellsTalents" (0xB1A1AC, pushed at 0x007300BA).
    #[test]
    fn gui_spells_talents_0x00730080_is_the_scene_named_spells_talents() {
        assert_eq!(def(Screen::SpellsTalents).name, "SpellsTalents");
        assert_eq!(named("SpellsTalents"), Some(Screen::SpellsTalents));
        assert_eq!(named("spellstalents"), None);
    }

    /// `GUISpellsTalents::GUISpellsTalents` (0x00730080) gives no file (the empty string 0xADEF14, 0x007300AC); its show
    /// (0x0072FF10) gives it `abilities`, which names the Skills scene first, and an empty name names no scene.
    #[test]
    fn gui_spells_talents_0x00730080_plays_abilities_from_its_show_and_no_file_of_its_own() {
        assert_eq!(def(Screen::SpellsTalents).movie, "abilities");
        assert_eq!(of_movie("abilities"), Screen::Skills);
        assert_eq!(of_movie(""), Screen::None);
        assert!(def(Screen::SpellsTalents).book);
    }

    /// `GUIItemUpgrade`'s constructor (0x00730490) gives `GUIScene` (0x00A55AC0) the name and the movie "ItemUpgrade", both
    /// the string at 0xB1A2C0 (0x007304BD, 0x007304CB): the scene `ItemUpgrade` (id 0x25) plays itemupgrade.gfx.
    #[test]
    fn gui_item_upgrade_0x00730490_is_the_item_upgrade_scene_of_its_movie() {
        let d = def(Screen::ItemUpgrade);
        assert_eq!(d.name, "ItemUpgrade");
        assert_eq!(d.movie, "itemupgrade");
        assert_eq!(d.class, "ItemUpgrade");
        assert_eq!(d.id, 0x25);
        assert_eq!(named("ItemUpgrade"), Some(Screen::ItemUpgrade));
        assert_eq!(of_movie("itemupgrade"), Screen::ItemUpgrade);
    }

    /// `GUIItemUpgrade`'s constructor (0x00730490) builds its scene with layer 3, `b` 0 and flags 0 (0x007304E1-0x007304E5):
    /// no book frame, and it is not one of the panels that keep the HUD up.
    #[test]
    fn gui_item_upgrade_0x00730490_has_no_book_and_is_no_panel() {
        let d = def(Screen::ItemUpgrade);
        assert!(!d.book, "b 0: no book bit");
        assert!(!d.panel, "not one of the twelve panels");
    }
}
