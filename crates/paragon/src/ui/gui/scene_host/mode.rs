//! HUD visibility and mode follow for full-screen panels.

use super::GuiModeFollow;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::game::party::{PartyData, selection};
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::{GameMode, Interface};
use paragon_core::world::WorldState;
use paragon_core::world::state::{effects_holder::Effects, object_table::Objects};
use paragon_core::world::worldmap::WorldMap;

/// The HUD for the movies (`Tree::hud`), as core's mode switch left it
/// ([`paragon_core::gui::Interface::on_game_mode_changed`], `OnGameModeChanged` 0x0060BC60), with what that switch asks
/// of the screens reported first: whether one of the twelve panels is up (`IsFullScreenPanelShown` 0x00606DB0) and
/// whether a box is. A training mode's change runs the rule again (`SetTrainingMode` 0x00692E90 calls
/// `OnGameModeChanged` after every change, 0x0069316A). The Escape menu's show hides the HUD whatever the mode's change
/// left (`GUIMainMenu::OnShow` 0x0072E130 → HideHud), and nothing undoes that until the next change; the same show
/// turns the tutorials off first ([`paragon_core::world::World::gui_main_menu_on_show`]).
pub(in crate::ui::gui) fn hud_on_mode_change(
    tree: Option<Res<SharedTree>>,
    state: Option<Res<WorldState>>,
    objects: Option<Res<Objects>>,
    mut interface: Option<ResMut<Interface>>,
    mode: Option<Res<GameModeController>>,
    object_data: Query<(), With<paragon_core::world::state::object::Object>>,
    mut last_training: Local<Option<i32>>,
    mut menu_was_up: Local<bool>,
) {
    let (Some(tree), Some(state), Some(objects), Some(interface), Some(mode)) =
        (tree, state, objects, interface.as_deref_mut(), mode)
    else {
        return;
    };
    let training = interface.training_mode;
    let mut t = tree.lock();
    t.training = training != 0;
    t.report_screens(interface);
    if last_training.is_some_and(|last| last != training) {
        interface.on_game_mode_changed(mode.mode());
    }
    *last_training = Some(training);
    let menu = t.up(Screen::MainMenu);
    if menu && !*menu_was_up {
        if objects
            .entity(state.module())
            .is_some_and(|entity| object_data.contains(entity))
        {
            interface.tutorials.enabled = false;
        }
        interface.hide_hud();
    }
    *menu_was_up = menu;
    t.hud = interface.hud;
}

// Keep the host's screen-stack rules in step with Tree::follow_gui_mode.
const IN_GAME: u8 = 2;
pub(super) const SUMMON_LINK: i32 = 0x3F1;

/// Follow the full-screen stack and report its panels before filing a mode change.
pub(in crate::ui::gui) fn screen_pause(
    state: Option<Res<WorldState>>,
    tree: Option<Res<SharedTree>>,
    mut mode: Option<ResMut<GameModeController>>,
    mut interface: Option<ResMut<Interface>>,
    map: Option<Res<WorldMap>>,
    party: Option<Res<PartyData>>,
    objects: Option<Res<Objects>>,
    effects: Query<&Effects>,
    mut follow: Local<GuiModeFollow>,
    mut commands: Commands,
) {
    let (Some(_), Some(tree), Some(mode), Some(interface), Some(map), Some(party), Some(objects)) =
        (state, tree, mode.as_mut(), interface.as_mut(), map, party, objects)
    else {
        return;
    };
    let mut tree = tree.lock();
    let current = mode.mode();
    let any_screen = tree.any_screen();
    follow.over_death = paragon_core::game_modes::screens::pushed_over_death(follow.over_death, current, any_screen);
    let asks = tree.front_end == IN_GAME
        && (tree.full_screens.ids().contains(&Screen::PopupLayer)
            || (!matches!(tree.full_screens.base(), Screen::PartyPicker | Screen::LevelUp)
                && any_screen
                && !follow.over_death));
    let panel_shown = tree.is_full_screen_panel_shown();
    if interface.full_screen_panel != panel_shown {
        interface.full_screen_panel = panel_shown;
    }
    if std::mem::replace(&mut follow.asked, asks) != asks {
        follow.entered = false;
        if asks && current != GameMode::Gui {
            mode.set_game_mode(GameMode::Gui, false, None);
        } else if !asks && current == GameMode::Gui {
            commands.queue(|world: &mut World| {
                paragon_core::world::World::from_ecs_mut(world).finish_gui_mode();
            });
        }
        return;
    }
    if !asks {
        return;
    }
    if current == GameMode::Gui && !follow.entered {
        follow.entered = true;
        let controlled = selection::controlled(&party);
        let redirect = objects
            .entity(controlled)
            .and_then(|entity| effects.get(entity).ok())
            .and_then(|effects| summoned_default(&party, controlled, effects));
        tree.select_default_character(redirect);
    } else if current != GameMode::Gui && follow.entered {
        follow.entered = false;
        let map_loading = current == GameMode::Loading && interface.loading_world_map_asked;
        if !paragon_core::gui::system::keeps_world_map_up(
            map_loading,
            tree.up(Screen::WorldMap),
            map.travel_state().number(),
        ) {
            tree.pop_full_screens();
        }
    }
}

/// The GUI mode selects a controlled party summon's summoner when it has exactly one summon link.
fn summoned_default(party: &PartyData, controlled: u32, effects: &Effects) -> Option<u32> {
    use paragon_core::scripting::value::OBJECT_INVALID;

    if !party.membership.pool().contains(&controlled) {
        return None;
    }
    let mut links = effects
        .with_invalid()
        .iter()
        .filter(|effect| effect.kind == SUMMON_LINK);
    let link = links.next()?;
    if links.next().is_some() {
        return None;
    }
    let summoner = *link.script.objects().first()?;
    (summoner != controlled && summoner != OBJECT_INVALID).then_some(summoner)
}

/// `GameModeExplore::Enter` (0x0070E820, the combat mode's enter too) has the GUI system select its default character
/// (0x0070E959, [`paragon_core::gui::tree::Tree::select_default_character`]): a follower the screens' arrows left
/// selected goes back to the controlled creature. Not in the GUI mode, so no summon's redirect (0x0060C8FF). Run at the
/// enter of explore or combat (crate::modes).
pub(in crate::ui::gui) fn explore_select_default(tree: Res<SharedTree>) {
    tree.lock().select_default_character(None);
}
