//! The full-screen scenes' hooks (#366): what the engine does as each comes up and goes. The table of the scenes (id,
//! name, movie, class, book bit, panel) is paragon-core's (`gui/scenes.rs`).
//!
//! What was taken from where:
//! - The table is the scene list the engine builds in `DragonAgeGUISystem`'s constructor (0x00613B40; DAOLib
//!   dev/GUI.md, the 61-scene list): a scene's id (script.ldf's `GUI_*`), the movie file it plays, the class
//!   `FinishScene` is called on, the book-frame bit (scene bit 8, the world blurred behind it) and its place among the
//!   twelve panels `IsFullScreenPanelShown` (0x00606DB0) names, which keep the HUD up.
//! - A scene's show and close are the engine's `OnShow` and `Close`, called by `GUISystem::ShowScene` and `CloseScreen`
//!   whichever way the scene came or went: its own button, a hide by message, a Tab to another screen, a mode's leave
//!   popping the stack. Here each is a hook in the table, run once by [`hooks`] as the screen comes up or goes (closes
//!   first, as the engine closes the screens up before it shows the next, `ShowOnlyFullScreen` 0x00611740), where each
//!   was a system watching for the change.
//!   - Options: the show copies the live options into the backup and every close puts the backup back
//!     (`GUIOptions::OnShow` 0x0072EBE0, `Close` 0x0072EC00).
//!   - The save and load screen: the close sets `SaveLoadProxy::SetMode(0)` (0x0072DFB0).
//!   - The inventory: the show makes its backpack view anew, unfiltered (0x00731280); the close moves a lone off-hand
//!     item to the main hand (0x00731855-0x00731881).
//!   - The journal: the close empties its notices and keeps the selection (0x00707CB0).
//!   - The store: the show makes its views anew (0x007296B0); the close is `CloseStoreMessage` (0x00729820,
//!     0x007EC8B0).
//!   - The chanter's board: the show reads the journal's board, the close lets it go.
//!   - Crafting: the show makes the recipes (0x007276E0), the close empties them and keeps the Skill (0x00727BF0).
//!   - The party picker: the show keeps the application's pause and lifts it, the close puts it back
//!     (`GUIPartyPicker::OnShow` 0x0072B5B0, `Close` 0x0072B550); the list is built as the picker opens (party.rs).
//!   - The character record: the show tells the module at once of the selected creature
//!     (`EVENT_TYPE_CHAR_RECORD_OPENED`, `GUICharacterRecord::OnShow` 0x0073C1D0); its paperdoll, made anew, is the
//!     paperdoll system's (ui/paperdoll.rs).
//!   - Done by systems that watch their screens: the credits' text and music (0x0071FBC0, 0x0071F620: credits.rs), the
//!     map's creatures and notes (0x0072F410: map.rs), the item upgrade's lists, made while it is up and dropped with
//!     it (0x00730280, 0x00730440: gui.rs), the fade cover's clear (0x007281C0: party.rs). `GUITactics::OnShow`
//!     (0x0072DAE0) counts its shows in a field nothing reads.
//!
//! The scenes the list above leaves out, each settled from the exe's own hook (dev/exe_ledger.csv has each row):
//! - Done by the screen's own system when it shows: Skills and
//!   SpellsTalents' show (0x0072FBB0, 0x0072FF10: core's gui/panels/abilities.rs), the inventory's lists and paperdoll
//!   (0x00731280), the record's paperdoll at its show and its close (0x0073C1D0, 0x0073BF30: ui/paperdoll.rs), Death's
//!   close, which empties the hint (0x0072E250: core's screens.rs, called by ui/death.rs), Bookback's show and close
//!   (0x007169D0, 0x00717090: ui/gui.rs and core's views.rs).
//! - Replaced or not needed (dev/ledger_notes.csv): StartMenu's close (0x0072E6C0, the movie's lifetime is the Ruffle
//!   host's), CharGen's show and close (0x007354D0, 0x007355D0: ui/stage.rs), CustomLoading's close (0x007281D0, no
//!   movie in the install), and the online screens' hooks (Screenshots, ContentManager, PurchaseConfirm, the
//!   scoreboard, Login): no online side.
//!
//! The shows and closes are the core stack's own record of its `ShowScene` and `CloseScene` calls, in their order
//! (`FullScreenStack::take_changes`), not a scene's state compared frame to frame: a scene closed and shown again in
//! one frame (`ShowOnlyFullScreen` 0x00611740 of the scene up) runs its `Close` and its `OnShow`. [`hooks`] runs them,
//! a frame after the change at the earliest, where the engine runs them in the call that shows or closes: the one
//! difference of timing, which no scene's hook reads (each reads the state the change left). It also tells the app
//! each one ([`SceneChange`]) for the screens' own systems that do their show's or close's work.

use crate::ui::gui::{
    SharedTree,
    dispatch::{Cx, HookResources, with_cx},
};
use bevy::prelude::*;
use paragon_core::gui::full_screen::Screen;

/// A full-screen scene shown (`shown`: its `OnShow`, from `ShowScene` 0x0060AEB0) or closed (its `Close`, from
/// `CloseScene` 0x00606650), told by [`hooks`] in the order the stack called them.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneChange {
    pub screen: Screen,
    pub shown: bool,
}

/// What the engine does as a scene comes up or goes.
enum Hook {
    Tree(fn(&SharedTree)),
    Rules(fn(&mut Cx)),
}

/// A scene's `OnShow`, for the screens that have one of their own.
fn on_show(screen: Screen) -> Option<Hook> {
    match screen {
        Screen::CommunityFeatures => Some(Hook::Rules(crate::ui::profile::show)),
        Screen::Options => Some(Hook::Rules(crate::ui::options_menu::show)),
        Screen::PartyPicker => Some(Hook::Rules(crate::ui::party::scene::on_show)),
        Screen::Inventory => Some(Hook::Tree(crate::ui::saves::inventory_show)),
        Screen::Store => Some(Hook::Rules(crate::ui::store::on_show)),
        Screen::Chanters => Some(Hook::Rules(crate::ui::chanters::on_show)),
        Screen::Crafting => Some(Hook::Rules(crate::ui::crafting::on_show)),
        Screen::MainMenu => Some(Hook::Rules(|cx| cx.world.gui_main_menu_on_show())),
        _ => None,
    }
}

/// A scene's `Close`, for the screens that have one of their own.
fn on_close(screen: Screen) -> Option<Hook> {
    match screen {
        Screen::Inventory => Some(Hook::Rules(crate::ui::saves::inventory_close)),
        Screen::CommunityFeatures => Some(Hook::Tree(crate::ui::profile::close)),
        Screen::SaveLoad => Some(Hook::Tree(crate::ui::saves::save_load_close)),
        Screen::Journal => Some(Hook::Rules(crate::ui::journal::close)),
        Screen::Options => Some(Hook::Rules(crate::ui::options_menu::close)),
        Screen::Store => Some(Hook::Rules(crate::ui::store::close)),
        Screen::PartyPicker => Some(Hook::Rules(crate::ui::party::scene::close)),
        Screen::Chanters => Some(Hook::Rules(crate::ui::chanters::close)),
        Screen::Crafting => Some(Hook::Rules(crate::ui::crafting::close)),
        _ => None,
    }
}

/// The scene hooks, run for each scene shown or closed since the last frame, in the order the stack showed and closed
/// them (the closes of `ShowOnlyFullScreen` 0x00611740 before its show), and each told the app.
pub(crate) fn hooks(
    tree: Option<Res<SharedTree>>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
    mut interface: Option<ResMut<paragon_core::gui::Interface>>,
    ready: Option<HookResources>,
    mut told: MessageWriter<SceneChange>,
    mut commands: Commands,
) {
    let (Some(tree), Some(_)) = (tree, talks) else {
        return;
    };
    let changes = {
        let mut t = tree.lock();
        let changes = t.full_screens.take_changes();
        // The book's show and hide, in the calls' order and before the movies' next tick, as the exe's run inside the
        // show and the close: a book screen's movie asks for the contents at its second frame, after them.
        t.book_scene(&changes);
        changes
    };
    for &(screen, up) in &changes {
        info!("gui: scene {} {}", screen.name(), if up { "shown" } else { "closed" });
        if !up && let Some(interface) = interface.as_deref_mut() {
            interface.gui_shown.retain(|&id| id != screen.id());
        }
        told.write(SceneChange { screen, shown: up });
    }
    let hooks = changes
        .into_iter()
        .filter_map(|(screen, up)| if up { on_show(screen) } else { on_close(screen) })
        .collect::<Vec<_>>();
    if hooks.is_empty() || ready.is_none() {
        return;
    }
    if hooks.iter().any(|hook| matches!(hook, Hook::Rules(_))) {
        let tree = tree.clone();
        commands.queue(move |world: &mut World| {
            with_cx(world, &tree, |cx| {
                for hook in hooks {
                    match hook {
                        Hook::Tree(hook) => hook(cx.tree),
                        Hook::Rules(hook) => hook(cx),
                    }
                }
            });
        });
    } else {
        for hook in hooks {
            if let Hook::Tree(hook) = hook {
                hook(&tree);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::gui::full_screen::FullScreenStack;

    /// What the hooks get of the stack's calls: each scene closed and shown, in the order called.
    fn changes(f: impl FnOnce(&mut FullScreenStack)) -> Vec<(Screen, bool)> {
        let mut s = FullScreenStack::default();
        f(&mut s);
        s.take_changes()
    }

    #[test]
    fn a_screen_that_goes_is_told_before_the_one_that_comes() {
        // A Tab from the options to the Escape menu: the one that went, and the one that came.
        assert_eq!(
            changes(|s| {
                s.show_and_push(Screen::Options);
                s.take_changes();
                s.show_only(Screen::MainMenu);
            }),
            [(Screen::Options, false), (Screen::MainMenu, true)]
        );
        // The options carry the hooks of the revert, the inventory's the backpack view made anew (0x00731280) and the
        // off-hand move.
        assert!(on_show(Screen::Options).is_some() && on_close(Screen::Options).is_some());
        assert!(on_close(Screen::Inventory).is_some() && on_show(Screen::Inventory).is_some());
    }

    /// `GUIOptions::Close` (0x0072EC00): however the options screen goes (a Tab to another screen here, or shown again
    /// over itself), its revert is the Options row's close hook, told as the screen goes, the generic close being the
    /// screen taken down (the tail jump at 0x0072EC11 to `GUIScene::Close` 0x00A55910).
    #[test]
    fn close_0x0072ec00_reverts_whenever_the_options_screen_goes() {
        let again = changes(|s| {
            s.show_and_push(Screen::Options);
            s.take_changes();
            s.show_only(Screen::Options);
        });
        assert_eq!(
            again,
            [(Screen::Options, false), (Screen::Options, true)],
            "closed and shown again"
        );
        let Some(Hook::Rules(close)) = on_close(Screen::Options) else {
            panic!("options close hook");
        };
        assert!(std::ptr::fn_addr_eq(
            close,
            crate::ui::options_menu::close as fn(&mut Cx)
        ));
    }

    /// The journal's `Close` (0x00707CB0) runs as its screen goes, after the base close (0x00707CD6) has taken it down.
    #[test]
    fn the_journal_runs_its_close_when_its_screen_goes() {
        assert_eq!(
            changes(|s| {
                s.show_and_push(Screen::Journal);
                s.take_changes();
                s.pop();
            }),
            [(Screen::Journal, false)]
        );
        assert!(on_close(Screen::Journal).is_some());
    }
}
