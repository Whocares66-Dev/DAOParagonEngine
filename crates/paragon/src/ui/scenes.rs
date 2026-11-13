//! The full-screen scenes, one table (#366): each screen's id, name, movie, class, book bit, whether it keeps the HUD up, and the
//! engine's hooks for its show and its close.
//!
//! What was taken from where:
//! - The table is the scene list the engine builds in `DragonAgeGUISystem`'s constructor (0x00613B40; DAOLib dev/GUI.md, the
//!   61-scene list): a scene's id (script.ldf's `GUI_*`), the movie file it plays, the class `FinishScene` is called on, the
//!   book-frame bit (scene bit 8, the world blurred behind it) and its place among the twelve panels
//!   `IsFullScreenPanelShown` (0x00606DB0) names, which keep the HUD up.
//! - A scene's show and close are the engine's `OnShow` and `Close`, called by `GUISystem::ShowScene` and `CloseScreen` whichever
//!   way the scene came or went: its own button, a hide by message, a Tab to another screen, a mode's leave popping the stack.
//!   Here each is a hook in the table, run once by [`hooks`] as the screen comes up or goes (closes first, as the engine closes the
//!   screens up before it shows the next, `ShowOnlyFullScreen` 0x00611740), where each was a system watching for the change.
//!   - Options: the show copies the live options into the backup and every close puts the backup back (`GUIOptions::OnShow`
//!     0x0072EBE0, `Close` 0x0072EC00).
//!   - The save and load screen: the close sets `SaveLoadProxy::SetMode(0)` (0x0072DFB0).
//!   - The inventory: the close moves a lone off-hand item to the main hand (0x00731855-0x00731881).
//!   - The journal: the close empties its notices and keeps the selection (0x00707CB0).
//!   - The store: the close is `CloseStoreMessage` (0x00729820, 0x007EC8B0).
//!   - The chanter's board: the close lets the board go.
//!   - The party picker: the show keeps the application's pause and lifts it, the close puts it back (`GUIPartyPicker::OnShow`
//!     0x0072B5B0, `Close` 0x0072B550); the list is built as the picker opens (party.rs).
//!   - Done by systems that watch their screens: the credits' text and music (0x0071FBC0, 0x0071F620: credits.rs), the map's
//!     creatures and notes (0x0072F410: map.rs), the item upgrade's lists, made while it is up and dropped with it (0x00730280,
//!     0x00730440: gui.rs), the fade cover's clear (0x007281C0: party.rs). `GUITactics::OnShow` (0x0072DAE0) counts its shows in a
//!     field nothing reads.
//!
//! The scenes the list above leaves out, each settled from the exe's own hook (dev/exe_ledger.csv has each row):
//! - Done by the screen's own system when it shows: Crafting's show (0x007276E0: core's crafting.rs, ui/crafting.rs), Skills and
//!   SpellsTalents' show (0x0072FBB0, 0x0072FF10: ui/abilities.rs), the inventory's show (0x00731280) and the record's show and
//!   close (0x0073C1D0, 0x0073BF30: ui/paperdoll.rs), Death's close besides the hint (0x0072E250: ui/death.rs), Bookback's show and
//!   close (0x007169D0, 0x00717090: ui/gui.rs and core's views.rs).
//! - Replaced or not needed (dev/ledger_notes.csv): Crafting's close (0x00727BF0, the view is derived while the screen is up),
//!   StartMenu's close (0x0072E6C0, the movie's lifetime is the Ruffle host's), CharGen's show and close (0x007354D0, 0x007355D0:
//!   ui/stage.rs), CustomLoading's close (0x007281D0, no movie in the install), and the online screens' hooks (Screenshots,
//!   ContentManager, PurchaseConfirm, the scoreboard, AchievementUnlocked, CommunityFeatures, Login): no online side.
//!
//! The hooks run in [`hooks`], a frame after the change at the earliest, where the engine runs them in the call that shows or
//! closes: the one difference of timing, which no scene's hook reads (each reads the state the change left).

use crate::ui::gui::{Cx, SharedTree};
use crate::ui::tree::Screen;
use bevy::prelude::*;

/// What the engine does as a scene comes up or goes.
pub(crate) type Hook = fn(&mut Cx);

/// A full-screen scene.
pub(crate) struct SceneDef {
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
    pub on_show: Option<Hook>,
    pub on_close: Option<Hook>,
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
        on_show: None,
        on_close: None,
    }
}

/// Every screen, [`Screen::None`] first.
pub(crate) static SCENES: [SceneDef; 22] = [
    scene(Screen::None, -1, "", "", "", false, false),
    SceneDef {
        on_close: Some(crate::ui::saves::inventory_close),
        ..scene(Screen::Inventory, 8, "Inventory", "inventory", "Inventory", true, true)
    },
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
    SceneDef {
        on_close: Some(crate::ui::saves::save_load_close),
        ..scene(Screen::SaveLoad, 21, "SaveLoad", "saveload", "SaveLoad", false, false)
    },
    SceneDef {
        on_close: Some(crate::ui::journal::close),
        ..scene(Screen::Journal, 9, "Journal", "journal", "Journal", true, true)
    },
    scene(Screen::Map, 15, "Map", "map", "Map", true, true),
    scene(Screen::WorldMap, 16, "WorldMap", "worldmap", "WorldMap", true, true),
    SceneDef {
        alias: Some("OptionsMenu"),
        on_show: Some(crate::ui::options_menu::show),
        on_close: Some(crate::ui::options_menu::close),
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
    SceneDef {
        on_close: Some(crate::ui::store::close),
        ..scene(Screen::Store, 32, "Store", "store", "Store", true, true)
    },
    SceneDef {
        on_show: Some(crate::ui::party::scene::on_show),
        on_close: Some(crate::ui::party::scene::close),
        ..scene(
            Screen::PartyPicker,
            // GUI_PARTYPICKER, as the scene list of 0x00613B40 has it.
            27,
            "PartyPicker",
            "partypicker",
            "PartyPicker",
            false,
            false,
        )
    },
    SceneDef {
        on_close: Some(crate::ui::chanters::close),
        ..scene(Screen::Chanters, 22, "Chanters", "chanters", "Chanters", false, true)
    },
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
pub(crate) fn def(screen: Screen) -> &'static SceneDef {
    SCENES.iter().find(|d| d.screen == screen).unwrap_or(&SCENES[0])
}

/// The screen a name is given for (`ToggleFullScreenGUI Inventory`, or `OptionsMenu` as its class names it).
pub(crate) fn named(name: &str) -> Option<Screen> {
    let name = name.trim();
    SCENES
        .iter()
        .skip(1)
        .find(|d| d.name == name || d.alias == Some(name))
        .map(|d| d.screen)
}

/// The screen a movie is the scene of (the first of two that share one, `abilities`); none for a HUD movie.
pub(crate) fn of_movie(movie: &str) -> Screen {
    SCENES
        .iter()
        .skip(1)
        .find(|d| d.movie == movie)
        .map_or(Screen::None, |d| d.screen)
}

/// The rows of the screens that went and that came between `was` and `now`, which becomes `was`.
fn edges(was: &mut [bool], now: &[bool]) -> (Vec<usize>, Vec<usize>) {
    let (mut gone, mut came) = (Vec::new(), Vec::new());
    for (i, (w, n)) in was.iter_mut().zip(now).enumerate() {
        if *w && !n {
            gone.push(i);
        } else if !*w && *n {
            came.push(i);
        }
        *w = *n;
    }
    (gone, came)
}

/// The scene hooks, run as a screen comes up or goes: the closes first (the engine closes the full-screen screens up before it
/// shows the next), then the shows. A screen is up as the base or pushed over it ([`crate::ui::tree::Tree::up`]).
pub(crate) fn hooks(
    tree: Res<SharedTree>,
    mut world: ResMut<crate::scripting::ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Res<crate::conversation::dialogue::Talks>,
    mut job: ResMut<crate::ui::saves::SaveJob>,
    mut chargen: ResMut<crate::ui::gui::CharGenState>,
    mut was: Local<[bool; SCENES.len()]>,
) {
    let now: Vec<bool> = {
        let t = tree.0.lock().unwrap();
        SCENES
            .iter()
            .map(|d| d.screen != Screen::None && t.up(d.screen))
            .collect()
    };
    let (gone, came) = edges(&mut *was, &now);
    for i in &gone {
        info!("gui: scene {} closed", SCENES[*i].name);
    }
    for i in &came {
        info!("gui: scene {} shown", SCENES[*i].name);
    }
    let closed: Vec<Hook> = gone.into_iter().filter_map(|i| SCENES[i].on_close).collect();
    let shown: Vec<Hook> = came.into_iter().filter_map(|i| SCENES[i].on_show).collect();
    if closed.is_empty() && shown.is_empty() {
        return;
    }
    let mut cx = Cx {
        tree: &tree,
        world: &mut world,
        install: &install.0,
        cache: &mut cache,
        talks: &talks,
        job: &mut job,
        chargen: &mut chargen,
    };
    for hook in closed.into_iter().chain(shown) {
        hook(&mut cx);
    }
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
    fn a_screen_that_goes_is_told_before_the_one_that_comes() {
        let row = |screen| SCENES.iter().position(|d| d.screen == screen).unwrap();
        let mut was = vec![false; SCENES.len()];
        let mut now = was.clone();
        now[row(Screen::Options)] = true;
        assert_eq!(edges(&mut was, &now), (vec![], vec![row(Screen::Options)]));
        // Nothing changed: nothing told.
        assert_eq!(edges(&mut was, &now), (vec![], vec![]));
        // A Tab from the options to the Escape menu: the one that went, and the one that came.
        now[row(Screen::Options)] = false;
        now[row(Screen::MainMenu)] = true;
        assert_eq!(
            edges(&mut was, &now),
            (vec![row(Screen::Options)], vec![row(Screen::MainMenu)])
        );
        // The options carry the hooks of the revert, the inventory's the off-hand move.
        assert!(def(Screen::Options).on_show.is_some() && def(Screen::Options).on_close.is_some());
        assert!(def(Screen::Inventory).on_close.is_some() && def(Screen::Inventory).on_show.is_none());
    }

    /// `GUIOptions::Close` (0x0072EC00): however the options screen goes (a Tab to another screen here), its revert is the
    /// Options row's close hook, told as the screen goes, the generic close being the screen taken down (the tail jump at
    /// 0x0072EC11 to `GUIScene::Close` 0x00A55910).
    #[test]
    fn close_0x0072ec00_reverts_whenever_the_options_screen_goes() {
        let row = |screen| SCENES.iter().position(|d| d.screen == screen).unwrap();
        let mut was = vec![false; SCENES.len()];
        let mut now = was.clone();
        now[row(Screen::Options)] = true;
        edges(&mut was, &now);
        now[row(Screen::Options)] = false;
        now[row(Screen::Journal)] = true;
        let (gone, _) = edges(&mut was, &now);
        assert_eq!(gone, vec![row(Screen::Options)]);
        assert_eq!(
            def(Screen::Options).on_close.map(|h| h as usize),
            Some(crate::ui::options_menu::close as Hook as usize)
        );
    }

    /// The journal's `Close` (0x00707CB0) runs as its screen goes, after the base close (0x00707CD6) has taken it down.
    #[test]
    fn the_journal_runs_its_close_when_its_screen_goes() {
        let row = SCENES.iter().position(|d| d.screen == Screen::Journal).unwrap();
        let mut was = vec![false; SCENES.len()];
        let mut now = was.clone();
        now[row] = true;
        edges(&mut was, &now);
        now[row] = false;
        assert_eq!(edges(&mut was, &now), (vec![row], vec![]));
        assert!(def(Screen::Journal).on_close.is_some());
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
