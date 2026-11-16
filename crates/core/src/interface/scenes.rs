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
/// up: `GUIScene::Close` tests it at 0x00A55919 to give the drawing back.
pub const SCENE_B_WORLD_OFF: u8 = 1;
/// The bit of `b` whose scene goes by its movie's Outro: tested at 0x00A55934.
pub const SCENE_B_OUTRO: u8 = 4;
/// The bit of `b` of the book's screens: tested at 0x00A5595E.
pub const SCENE_B_BOOK: u8 = 8;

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
