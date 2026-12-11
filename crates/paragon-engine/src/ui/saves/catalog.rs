//! Save discovery, hero selection, and the lists sent to the save screen.

use crate::conversation::dialogue::talks::Talks;
use paragon_data::save::catalog::heroes;
pub(crate) use paragon_data::save::catalog::list_saves;
pub(super) use paragon_data::save::catalog::{hero_class_id, heroes_for_import, loadable};

/// Resolves the active party hero together with its actual assigned save folder identity (`HeroFolder` /
/// `LoadedGame`), never reconstructing a folder name from the display name.
pub(super) fn playing_hero(
    t: &paragon_core::gui::tree::Tree,
    world: &paragon_core::world::World,
) -> Option<paragon_core::gui::views::PartyHero> {
    let folder = crate::save::savewrite::current_hero_folder(world.ecs());
    paragon_data::save::catalog::playing_hero(t, world, folder.as_deref())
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
    let mut t = tree.lock();
    t.saves.heroes = heroes(install, talks, None); // RefreshHeroes(0), CALL 0x006D074B in ResetForPregame
    match choose {
        Choose::Keep => {
            if !t.saves.heroes.iter().any(|h| h.folder == t.saves.hero) {
                t.saves.reset_for_pregame();
            }
        }
        Choose::ResetForPregame => t.saves.reset_for_pregame(), // 0x006D077C
    }
    refresh_saves(&mut t, world, install, talks);
}

/// `SaveLoadProxy::ChooseHeroAndRefreshSaves` (0x006D15D0) on the tree: the rule is
/// [`paragon_core::gui::views::SaveView::choose_hero_and_refresh_saves`], given here the party's hero and the saves'
/// listing from the install ([`list_saves`], `RefreshSaves` 0x006D1160). The hero list is the one last made (no
/// `RefreshHeroes`). `LoadGameMessage` (0x006D1E60) and `GameModeDead::Enter` (the call at 0x0076E239) come here;
/// SetMode (0x006D1A50) makes the same two calls itself (0x006D1A8A, 0x006D1A91), not this function.
pub fn choose_hero_and_refresh_saves(
    tree: &crate::ui::gui::SharedTree,
    world: &paragon_core::world::World,
    install: &paragon_assets::Index,
    talks: &Talks,
) {
    let mut t = tree.lock();
    let t = &mut *t;
    let (class_id, hero) = (hero_class_id(t), playing_hero(t, world));
    t.saves.choose_hero_and_refresh_saves(hero, |saves| {
        list_saves(saves, class_id, world.play_time(), install, talks); // RefreshSaves 0x006D1160
    });
}

/// `SaveLoadProxy::RefreshSaves` (0x006D1160) on the tree: the chosen hero's saves listed again, the New Save entry's
/// class the party hero's.
pub(super) fn refresh_saves(
    t: &mut paragon_core::gui::tree::Tree,
    world: &paragon_core::world::World,
    install: &paragon_assets::Index,
    talks: &Talks,
) {
    let class_id = hero_class_id(t);
    list_saves(&mut t.saves, class_id, world.play_time(), install, talks);
}

/// `SaveLoadProxy::HandleMessage_RefreshHeroesMessage` (0x006D0890) on the tree: the rule is
/// [`paragon_core::gui::tree::Tree::handle_message_refresh_heroes_message`], given here the hero list made from the
/// install (`RefreshHeroes(0)` 0x006CFB60, [`heroes`] with no module).
pub(super) fn handle_message_refresh_heroes_message(
    tree: &crate::ui::gui::SharedTree,
    install: &paragon_assets::Index,
    talks: &Talks,
) -> bool {
    let heroes = heroes(install, talks, None);
    tree.lock().handle_message_refresh_heroes_message(heroes)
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
