//! HUD visibility and mode follow for full-screen panels.

use super::GuiModeFollow;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::game::party::{PartyData, selection};
use paragon_core::game_modes::enter_leave::ModeStates;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::{GameMode, Interface};
use paragon_core::world::ActiveModule;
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
    module: Option<Res<ActiveModule>>,
    objects: Option<Res<Objects>>,
    mut interface: Option<ResMut<Interface>>,
    mode: Option<Res<GameModeController>>,
    object_data: Query<(), With<paragon_core::world::state::object::Object>>,
    mut last_training: Local<Option<i32>>,
    mut menu_was_up: Local<bool>,
) {
    let (Some(tree), Some(module), Some(objects), Some(interface), Some(mode)) =
        (tree, module, objects, interface.as_deref_mut(), mode)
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
            .entity(module.0)
            .is_some_and(|entity| object_data.contains(entity))
        {
            interface.tutorials.enabled = false;
        }
        interface.hide_hud();
    }
    *menu_was_up = menu;
    t.hud = interface.hud;
}

pub(super) const SUMMON_LINK: i32 = 0x3F1;

/// Follow the full-screen stack and report its panels before filing a mode change.
pub(in crate::ui::gui) fn screen_pause(
    tree: Option<Res<SharedTree>>,
    mut mode: Option<ResMut<GameModeController>>,
    mut interface: Option<ResMut<Interface>>,
    map: Option<Res<WorldMap>>,
    party: Option<Res<PartyData>>,
    objects: Option<Res<Objects>>,
    effects: Query<&Effects>,
    mut follow: Local<GuiModeFollow>,
    mut states: Option<ResMut<ModeStates>>,
) {
    let (Some(tree), Some(mode), Some(interface), Some(map), Some(party), Some(objects)) =
        (tree, mode.as_mut(), interface.as_mut(), map, party, objects)
    else {
        return;
    };
    let mut tree = tree.lock();
    let current = mode.mode();
    let awaiting_entry = follow.asked && !follow.entered;
    let asks = tree.asks_gui_mode(mode, &mut follow.over_death, awaiting_entry);
    let panel_shown = tree.is_full_screen_panel_shown();
    if interface.full_screen_panel != panel_shown {
        interface.full_screen_panel = panel_shown;
    }
    if std::mem::replace(&mut follow.asked, asks) != asks {
        follow.entered = false;
        if asks && current != GameMode::Gui {
            mode.set_game_mode(GameMode::Gui, false, None);
        } else if !asks && current == GameMode::Gui {
            states.as_deref_mut().expect("GUI mode has mode state").finish_gui();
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

#[test]
fn closing_stacked_popup_behind_dialog_does_not_leave_gui_paused() {
    use crate::scripting::rules;
    use paragon_core::game_modes::game_mode_controller::NoHost;
    use paragon_core::gui::{ConversationRequest, Popup};

    fn frame_head(world: &mut World) {
        rules::rules_mut(world).update_game_mode(&mut NoHost);
    }
    let mut app = App::new();
    let tree = SharedTree::default();
    tree.lock().front_end = 2;
    let empty = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("test-empty-install");
    let install = paragon_assets::Index::build(&empty, None, None).unwrap();
    rules::rules_into(app.world_mut(), paragon_core::world::World::default());
    app.insert_resource(tree.clone())
        .insert_resource(crate::world::level::Install(std::sync::Arc::new(install)))
        .init_resource::<crate::conversation::dialogue::talks::Talks>()
        .add_systems(
            Update,
            (frame_head, queue_requests, crate::ui::popup::show, screen_pause).chain(),
        );

    // Both requests originate after the frame head, while Explore still shows pending boxes.
    fn queue_requests(world: &mut World, mut queued: Local<bool>) {
        if std::mem::replace(&mut *queued, true) {
            return;
        }
        let w = rules::rules_mut(world);
        assert_eq!(w.game_mode_controller().mode(), GameMode::Explore);
        let owner = w.hero();
        w.ask_conversation(ConversationRequest {
            owner,
            other: u32::MAX,
            tag: "talker".into(),
            file: "talk".into(),
            forced: false,
        });
        w.interface_mut().popup_pending = Some(Popup {
            message: 1,
            kind: 1,
            owner,
            input: false,
            default_input: 0,
            notice: None,
            argument: None,
        });
    }
    app.update();
    assert!(tree.lock().full_screens.ids().contains(&Screen::PopupLayer));
    app.update();
    let w = rules::rules_mut(app.world_mut());
    assert_eq!(w.game_mode_controller().mode(), GameMode::Dialog);
    tree.lock().handle_message_dialog_box_closed_message(w);
    app.update();
    assert!(rules::rules_mut(app.world_mut()).mark_dialogue_finished());
    for _ in 0..3 {
        app.update();
    }
    let w = rules::rules(app.world());
    assert!(tree.lock().full_screens.is_empty());
    assert_eq!(w.game_mode_controller().mode(), GameMode::Explore);
    assert!(!w.paused());
    assert!(
        !w.game_mode_controller()
            .requests()
            .iter()
            .any(|r| r.mode == GameMode::Gui)
    );
}
