//! Save discovery, hero selection, and the lists sent to the save screen.

use crate::conversation::dialogue::talks::Talks;
use paragon_core::gui::tree::{SaveView, Tree};
use paragon_core::gui::views::PartyHero;
use paragon_data::save::catalog::{heroes, heroes_for_import, playing_hero, save_listing};

/// Host inputs shared by mode changes, death, load and resume. Use the assigned folder even if
/// another hero has the same display name.
pub(crate) fn party_listing<'a>(
    tree: &Tree,
    world: &paragon_core::world::World,
    install: &'a paragon_assets::Index,
    talks: &'a Talks,
) -> (Option<PartyHero>, impl FnOnce(&mut SaveView) + use<'a>) {
    let folder = crate::save::savewrite::current_hero_folder(world.ecs());
    (
        playing_hero(tree, world, folder.as_deref()),
        save_listing(tree, world, install, talks),
    )
}

/// Which character [`refresh`] chooses once the hero list is made again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choose {
    /// The one chosen before stays (the list made again after a save is deleted).
    Keep,
    /// `SaveLoadProxy::ResetForPregame` (0x006D0720), as the start menu coming up does (`GameModePregame::Enter`
    /// 0x0064CB50): the choice emptied, then the list's first hero where there is one
    /// ([`paragon_core::gui::views::SaveView::reset_for_pregame`]).
    ResetForPregame,
}

/// The lists made again (the heroes, `RefreshHeroes(0)` 0x006CFB60, and the saves of the character chosen, 0x006D1160),
/// the character chosen as `choose` says.
pub fn refresh(
    tree: &crate::ui::gui::SharedTree,
    world: &paragon_core::world::World,
    install: &paragon_assets::Index,
    talks: &Talks,
    choose: Choose,
) {
    let heroes = heroes(install, talks, None);
    let mut t = tree.lock();
    t.handle_message_refresh_heroes_message(heroes); // RefreshHeroes(0), CALL 0x006D074B in ResetForPregame
    match choose {
        Choose::Keep => {
            if !t.saves.heroes.iter().any(|h| h.folder == t.saves.hero) {
                t.saves.reset_for_pregame();
            }
        }
        Choose::ResetForPregame => t.saves.reset_for_pregame(), // 0x006D077C
    }
    let list = save_listing(&t, world, install, talks);
    list(&mut t.saves);
}

/// `SaveLoadProxy::HandleMessage_RefreshHeroesForImportMessage` (0x006D08A0): the hero list made again for the import
/// (`RefreshHeroes(1)` 0x006CFB60, [`heroes`] with the module being played), and, the list left with no hero, the
/// creation screen's ImportEnabled set to 0 ([`paragon_core::gui::panels::saves::import_enabled_after_refresh`]; the
/// screen's attribute is the tree's `chargen_import` once the screen is open). The saves' list is not made again.
pub(super) fn handle_message_refresh_heroes_for_import_message(
    tree: &crate::ui::gui::SharedTree,
    world: &paragon_core::world::World,
    install: &paragon_assets::Index,
    talks: &Talks,
) {
    let heroes = heroes(install, talks, Some(&world.module_lists().module_name));
    heroes_for_import(&mut tree.lock(), heroes);
}

pub(super) fn last_played() -> Option<String> {
    paragon_data::save::catalog::last_played(|| crate::ui::options::game_value("GameOptions.LastPlayedGame"))
}
