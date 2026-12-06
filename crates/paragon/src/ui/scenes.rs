//! The full-screen scenes' hooks (#366): what the engine does as each comes up and goes. The table of the scenes (id, name,
//! movie, class, book bit, panel) is paragon-core's (`gui/scenes.rs`).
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
//!   - The inventory: the show makes its backpack view anew, unfiltered (0x00731280); the close moves a lone off-hand item to
//!     the main hand (0x00731855-0x00731881).
//!   - The journal: the close empties its notices and keeps the selection (0x00707CB0).
//!   - The store: the show makes its views anew (0x007296B0); the close is `CloseStoreMessage` (0x00729820, 0x007EC8B0).
//!   - The chanter's board: the show reads the journal's board, the close lets it go.
//!   - Crafting: the show makes the recipes (0x007276E0), the close empties them and keeps the Skill (0x00727BF0).
//!   - The party picker: the show keeps the application's pause and lifts it, the close puts it back (`GUIPartyPicker::OnShow`
//!     0x0072B5B0, `Close` 0x0072B550); the list is built as the picker opens (party.rs).
//!   - The character record: the show tells the module at once of the selected creature (`EVENT_TYPE_CHAR_RECORD_OPENED`,
//!     `GUICharacterRecord::OnShow` 0x0073C1D0); its paperdoll, made anew, is the paperdoll system's (ui/paperdoll.rs).
//!   - Done by systems that watch their screens: the credits' text and music (0x0071FBC0, 0x0071F620: credits.rs), the map's
//!     creatures and notes (0x0072F410: map.rs), the item upgrade's lists, made while it is up and dropped with it (0x00730280,
//!     0x00730440: gui.rs), the fade cover's clear (0x007281C0: party.rs). `GUITactics::OnShow` (0x0072DAE0) counts its shows in a
//!     field nothing reads.
//!
//! The scenes the list above leaves out, each settled from the exe's own hook (dev/exe_ledger.csv has each row):
//! - Done by the screen's own system when it shows: Skills and
//!   SpellsTalents' show (0x0072FBB0, 0x0072FF10: ui/abilities.rs), the inventory's lists and paperdoll (0x00731280), the record's paperdoll at its show
//!   and its close (0x0073C1D0, 0x0073BF30: ui/paperdoll.rs), Death's close, which empties the hint (0x0072E250: core's screens.rs, called by ui/death.rs), Bookback's show and
//!   close (0x007169D0, 0x00717090: ui/gui.rs and core's views.rs).
//! - Replaced or not needed (dev/ledger_notes.csv): StartMenu's close (0x0072E6C0, the movie's lifetime is the Ruffle host's), CharGen's show and close (0x007354D0, 0x007355D0:
//!   ui/stage.rs), CustomLoading's close (0x007281D0, no movie in the install), and the online screens' hooks (Screenshots,
//!   ContentManager, PurchaseConfirm, the scoreboard, AchievementUnlocked, CommunityFeatures, Login): no online side.
//!
//! The hooks run in [`hooks`], a frame after the change at the earliest, where the engine runs them in the call that shows or
//! closes: the one difference of timing, which no scene's hook reads (each reads the state the change left).

use crate::ui::gui::{SharedTree, dispatch::Cx};
use bevy::prelude::*;
use paragon_core::gui::full_screen::{SCREENS, Screen};
use paragon_core::gui::system::edges;

/// What the engine does as a scene comes up or goes.
pub(crate) type Hook = fn(&mut Cx);

/// A scene's `OnShow`, for the screens that have one of their own.
pub(crate) fn on_show(screen: Screen) -> Option<Hook> {
    match screen {
        Screen::Options => Some(crate::ui::options_menu::show),
        Screen::PartyPicker => Some(crate::ui::party::scene::on_show),
        Screen::CharacterRecord => Some(crate::ui::gui::screen_messages::character_record_show),
        Screen::Inventory => Some(crate::ui::saves::inventory_show),
        Screen::Store => Some(crate::ui::store::on_show),
        Screen::Chanters => Some(crate::ui::chanters::on_show),
        Screen::Crafting => Some(crate::ui::crafting::on_show),
        _ => None,
    }
}

/// A scene's `Close`, for the screens that have one of their own.
pub(crate) fn on_close(screen: Screen) -> Option<Hook> {
    match screen {
        Screen::Inventory => Some(crate::ui::saves::inventory_close),
        Screen::SaveLoad => Some(crate::ui::saves::save_load_close),
        Screen::Journal => Some(crate::ui::journal::close),
        Screen::Options => Some(crate::ui::options_menu::close),
        Screen::Store => Some(crate::ui::store::close),
        Screen::PartyPicker => Some(crate::ui::party::scene::close),
        Screen::Chanters => Some(crate::ui::chanters::close),
        Screen::Crafting => Some(crate::ui::crafting::close),
        _ => None,
    }
}

/// The scene hooks, run as a screen comes up or goes: the closes first (the engine closes the full-screen screens up before it
/// shows the next), then the shows. A screen is up as the base or pushed over it ([`paragon_core::gui::tree::Tree::up`]).
/// Exclusive: a hook runs the rules whole (a scene's show runs its scripts), with the save job and creation's state
/// scoped out of the world for it.
pub(crate) fn hooks(world: &mut World, mut was: Local<[bool; SCREENS.len()]>) {
    if !world.contains_resource::<crate::conversation::dialogue::talks::Talks>() {
        return;
    }
    let Some(tree) = world.get_resource::<SharedTree>().cloned() else {
        return;
    };
    let now: Vec<bool> = {
        let t = tree.0.lock().unwrap();
        SCREENS.iter().map(|s| t.up(*s)).collect()
    };
    let (gone, came) = edges(&mut *was, &now);
    for i in &gone {
        info!("gui: scene {} closed", SCREENS[*i].name());
    }
    for i in &came {
        info!("gui: scene {} shown", SCREENS[*i].name());
    }
    let closed: Vec<Hook> = gone.into_iter().filter_map(|i| on_close(SCREENS[i])).collect();
    let shown: Vec<Hook> = came.into_iter().filter_map(|i| on_show(SCREENS[i])).collect();
    if closed.is_empty() && shown.is_empty() {
        return;
    }
    world.try_resource_scope(|world, mut job: Mut<crate::ui::saves::SaveJob>| {
        world.try_resource_scope(
            |world, mut chargen: Mut<crate::ui::gui::chargen_messages::CharGenState>| {
                crate::scripting::rules::with_scripts(world, |rules, install, cache, talks| {
                    let Some(talks) = talks else { return };
                    let mut cx = Cx {
                        tree: &tree,
                        world: rules,
                        install,
                        cache,
                        talks,
                        job: &mut job,
                        chargen: &mut chargen,
                    };
                    for hook in closed.into_iter().chain(shown) {
                        hook(&mut cx);
                    }
                });
            },
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_that_goes_is_told_before_the_one_that_comes() {
        let row = |screen| SCREENS.iter().position(|s| *s == screen).unwrap();
        let mut was = vec![false; SCREENS.len()];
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
        // The options carry the hooks of the revert, the inventory's the backpack view made anew (0x00731280) and the
        // off-hand move.
        assert!(on_show(Screen::Options).is_some() && on_close(Screen::Options).is_some());
        assert!(on_close(Screen::Inventory).is_some() && on_show(Screen::Inventory).is_some());
    }

    /// `GUIOptions::Close` (0x0072EC00): however the options screen goes (a Tab to another screen here), its revert is the
    /// Options row's close hook, told as the screen goes, the generic close being the screen taken down (the tail jump at
    /// 0x0072EC11 to `GUIScene::Close` 0x00A55910).
    #[test]
    fn close_0x0072ec00_reverts_whenever_the_options_screen_goes() {
        let row = |screen| SCREENS.iter().position(|s| *s == screen).unwrap();
        let mut was = vec![false; SCREENS.len()];
        let mut now = was.clone();
        now[row(Screen::Options)] = true;
        edges(&mut was, &now);
        now[row(Screen::Options)] = false;
        now[row(Screen::Journal)] = true;
        let (gone, _) = edges(&mut was, &now);
        assert_eq!(gone, vec![row(Screen::Options)]);
        assert_eq!(
            on_close(Screen::Options).map(|h| h as usize),
            Some(crate::ui::options_menu::close as Hook as usize)
        );
    }

    /// The journal's `Close` (0x00707CB0) runs as its screen goes, after the base close (0x00707CD6) has taken it down.
    #[test]
    fn the_journal_runs_its_close_when_its_screen_goes() {
        let row = SCREENS.iter().position(|s| *s == Screen::Journal).unwrap();
        let mut was = vec![false; SCREENS.len()];
        let mut now = was.clone();
        now[row] = true;
        edges(&mut was, &now);
        now[row] = false;
        assert_eq!(edges(&mut was, &now), (vec![row], vec![]));
        assert!(on_close(Screen::Journal).is_some());
    }
}
