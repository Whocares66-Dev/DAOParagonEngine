//! HUD visibility and mode follow for full-screen panels.

use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use crate::ui::gui::{dispatch::with_cx, screen_messages::full_screen_shown};
use bevy::prelude::*;
use paragon_core::gui::Interface;
use paragon_core::gui::full_screen::{GuiModeFollow, Screen};

/// The HUD for the movies (`Tree::hud`), as core's mode switch left it
/// ([`paragon_core::gui::Interface::on_game_mode_changed`], `OnGameModeChanged` 0x0060BC60), with what that switch asks
/// of the screens reported first: whether one of the twelve panels is up (`IsFullScreenPanelShown` 0x00606DB0) and
/// whether a box is. A training mode's change runs the rule again in core's `SetTrainingMode` (0x00692E90 calls
/// `OnGameModeChanged` after every change, 0x0069316A). The Escape menu's show hides the HUD whatever the mode's change
/// left, and nothing undoes that until the next change: that show is a scene hook ([`main_menu_on_show`]).
pub(in crate::ui::gui) fn hud_on_mode_change(tree: Option<Res<SharedTree>>, mut interface: Option<ResMut<Interface>>) {
    let (Some(tree), Some(interface)) = (tree, interface.as_deref_mut()) else {
        return;
    };
    let training = interface.training_mode;
    let mut t = tree.lock();
    t.training = training != 0;
    t.report_screens(interface);
    t.hud = interface.hud;
}

/// `GUIMainMenu::OnShow` (0x0072E130), at each show of the Escape menu's scene: the tutorials off where there is a
/// module ([`paragon_core::world::World::gui_main_menu_on_show`]), then the HUD hidden (the menu's +0xB8, slot +0x74,
/// `HideHud` 0x00606D50, at 0x0072E179) whatever the mode's change left.
pub(crate) fn main_menu_on_show(cx: &mut crate::ui::gui::dispatch::Cx) {
    cx.world.gui_main_menu_on_show();
    cx.world.interface_mut().hide_hud();
}

/// The GUI mode follows the full-screen stack once a frame: core's rule
/// ([`paragon_core::gui::tree::Tree::follow_gui_mode`]) over the shared tree and the rules' world. This system only
/// finds the two, keeps the rule's memory between frames, and runs the show hooks of the screen the mode's enter shows
/// (`GameModeGUI::Enter` 0x007187D0), as a message's show runs them.
pub(in crate::ui::gui) fn screen_pause(world: &mut World, mut follow: Local<GuiModeFollow>) {
    if !rules::has_rules(world) {
        return;
    }
    let Some(tree) = world.get_resource::<SharedTree>().cloned() else {
        return;
    };
    let mut t = tree.lock();
    let was_up = t.up(Screen::Inventory);
    let shown = t.follow_gui_mode(rules::rules_mut(world), &mut follow);
    drop(t);
    if let Some(screen) = shown {
        with_cx(world, &tree, |cx| {
            full_screen_shown(cx.tree, cx.world, cx.install, cx.cache, cx.talks, screen, was_up);
        });
    }
}

/// Part of `GameModeExplore::Enter` (0x0070E820, the combat mode's enter too) has the GUI system select its default
/// character (0x0070E959, [`paragon_core::gui::tree::Tree::select_default_character`]): a follower the screens' arrows
/// left selected goes back to the controlled creature. Not in the GUI mode, so no summon's redirect (0x0060C8FF). Run
/// at the enter of explore or combat (crate::modes).
pub(in crate::ui::gui) fn explore_select_default(tree: Res<SharedTree>) {
    tree.lock().select_default_character(None);
}

/// Part of `GameModeGUI::Leave` (0x007188C0): its `PopAllFullScreens`, told at the frame's switch, carried out on the
/// screens right after it, before any movie or message of the frame reads or changes the stack.
pub(in crate::ui::gui) fn pop_full_screens_on_leave(
    mut pops: MessageReader<paragon_core::gui::PopAllFullScreens>,
    tree: Res<SharedTree>,
) {
    for _ in pops.read() {
        tree.lock().pop_full_screens();
    }
}

#[test]
fn closing_stacked_popup_behind_dialog_does_not_leave_gui_paused() {
    use paragon_core::game_modes::game_mode_controller::NoHost;
    use paragon_core::gui::full_screen::Screen;
    use paragon_core::gui::{ConversationRequest, GameMode, Popup};

    fn frame_head(world: &mut World) {
        rules::rules_mut(world).update_game_mode(&mut NoHost);
    }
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
