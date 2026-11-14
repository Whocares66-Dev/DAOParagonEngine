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

#[cfg(test)]
mod tests {
    use super::*;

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
