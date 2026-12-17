use crate::ui::gui::scene_host::QuickSaveKey;
use crate::ui::gui::{Messages, SharedTree};
use bevy::prelude::*;
use paragon_core::gui::full_screen::Screen;

/// Dispatch the bindings in the order InputMapper::Dispatch (0x0087D690) delivered them.
/// CollectMessages (0x0087C950) already checked the mode, cursor and movie contexts before
/// any key was handled. Escape can therefore mean a menu toggle, a pop, or neither.
pub(in crate::ui::gui) fn screen_keys(
    mut keys: MessageReader<crate::input::KeyMessage>,
    tree: Res<SharedTree>,
    messages: Res<Messages>,
    mut quicksave: ResMut<QuickSaveKey>,
    quickbar: Option<Res<crate::ui::hud::RealHud>>,
) {
    use crate::input::KeyMessage;
    let tree = tree.lock();
    // The creation screen's key for going back a page (`CharGenGoBackMessage`, GameModeCharGen's group): the mode's
    // handler (0x007192A0) invokes `CharGen.GoBack` on the creation movie.
    if tree.front_end == 1 {
        let mut out = messages.0.lock().unwrap();
        for m in keys.read() {
            if let KeyMessage::Other(text) = m
                && text.split(' ').next() == Some("CharGenGoBackMessage")
            {
                out.push("GameModeCharGen.CharGenGoBack".into());
            }
        }
        return;
    }
    if tree.front_end != 2 {
        return;
    }
    let mut out = messages.0.lock().unwrap();
    for m in keys.read() {
        match *m {
            // The loot panel's hide also checks for emptied body bags (Container.InventoryClosedMessage,
            // 0x0074E8D0). A pop over it leaves the container open.
            KeyMessage::PopGUIScreen if tree.container.is_some() && tree.full_screens.ids() == [Screen::Inventory] => {
                out.push("GUI.HideFullScreenGUI".into());
            }
            KeyMessage::PopGUIScreen => out.push("PopGUIScreenMessage".into()),
            KeyMessage::ToggleScreen(scene) => out.push(format!("ToggleFullScreenGUIMessage {scene}")),
            KeyMessage::CycleScreen(right) => out.push(
                if right {
                    "CycleFullScreenGUIRightMessage"
                } else {
                    "CycleFullScreenGUILeftMessage"
                }
                .into(),
            ),
            KeyMessage::ToggleMainInterface => out.push("ToggleMainInterfaceMessage".into()),
            KeyMessage::QuickLoad => out.push("LoadGameMessage -1 2".into()),
            KeyMessage::QuickSave if !quicksave.0 => quicksave.0 = true,
            // `ActivateQuickslotN`'s `InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot N` (0x006E30D0): the
            // movie decides what the slot does. With no Quickbar movie played, hud.rs uses the slot itself.
            KeyMessage::ActivateQuickslot(n) if quickbar.is_some() => {
                out.push(format!("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot {n}"));
            }
            KeyMessage::SwitchWeaponSet => {
                out.push("InvokeCallbackMessage Quickbar Quickbar.SwitchWeaponSet".into());
            }
            // The one GUI message a binding may make (0x00611A20); the groups have let its text through.
            KeyMessage::Other(text) if text.starts_with("InvokeCallbackMessage ") => out.push(text.into()),
            KeyMessage::Other(text) if !paragon_core::gui::panels::messages::bindable(text) => {
                debug!("gui: a binding may not make {text}");
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::KeyMessage;
    use paragon_core::input::bindings::{ActionKeys, Event as InputEvent, Mapper};
    use paragon_core::input::contexts::{ContextCommand, apply};
    use paragon_core::input::modes::{InputModes, Slot};
    use paragon_core::input::tables::{Action, Group, Trigger};

    fn game() -> App {
        let mut app = App::new();
        app.init_resource::<SharedTree>()
            .init_resource::<Messages>()
            .init_resource::<QuickSaveKey>()
            .add_message::<KeyMessage>()
            .add_systems(Update, screen_keys);
        app.world().resource::<SharedTree>().lock().front_end = 2;
        app
    }

    fn press(app: &mut App, modes: &InputModes, actions: &[Action]) -> Vec<String> {
        let bindings = ActionKeys::load(Vec::new(), None);
        let mapper = Mapper::build(&bindings);
        for &action in actions {
            let event = InputEvent {
                word: bindings.get(action, 0),
                trigger: Trigger::Press,
            };
            for key in mapper.collect_messages(event, modes).filter_map(KeyMessage::from_text) {
                app.world_mut().write_message(key);
            }
        }
        app.update();
        std::mem::take(&mut *app.world().resource::<Messages>().0.lock().unwrap())
    }

    #[test]
    fn movie_context_controls_shortcuts_over_a_pushed_screen() {
        let mut app = game();
        {
            let mut tree = app.world().resource::<SharedTree>().lock();
            tree.full_screens.show_and_push(Screen::MainMenu);
            tree.full_screens.show_and_push(Screen::Options);
        }
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeGUI);
        let keys = [Action::ToggleMainMenu, Action::ToggleInventory];
        for name in ["GUIPopup", "DisableAll"] {
            apply(&mut modes, ContextCommand::Push(name.into()));
            assert!(press(&mut app, &modes, &keys).is_empty());
            apply(&mut modes, ContextCommand::Pop(name.into()));
        }
        // Keep the same stack. A movie can allow a single binding or leave both to the GUI group.
        apply(&mut modes, ContextCommand::BlockByDefault("Panel".into()));
        apply(
            &mut modes,
            ContextCommand::Enable("Panel".into(), "ToggleFullScreenGUIMessage Inventory".into()),
        );
        apply(&mut modes, ContextCommand::Push("Panel".into()));
        assert_eq!(press(&mut app, &modes, &keys), ["ToggleFullScreenGUIMessage Inventory"]);
        apply(&mut modes, ContextCommand::Pop("Panel".into()));
        assert_eq!(
            press(&mut app, &modes, &keys),
            ["PopGUIScreenMessage", "ToggleFullScreenGUIMessage Inventory"]
        );
    }

    #[test]
    fn escape_follows_the_mode_and_targeting_context() {
        let mut app = game();
        let mut modes = InputModes::default();
        let escape = [Action::ToggleMainMenu];
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        assert_eq!(
            press(&mut app, &modes, &escape),
            ["ToggleFullScreenGUIMessage MainMenu"]
        );
        modes.activate(Slot::Cursor, Group::TargetingModeOverValidTarget);
        assert!(press(&mut app, &modes, &escape).is_empty());
        modes.deactivate(Slot::Cursor, Group::TargetingModeOverValidTarget);
        modes.activate(Slot::GameMode, Group::GameModePartyPicker);
        assert!(press(&mut app, &modes, &escape).is_empty());
        modes.activate(Slot::GameMode, Group::GameModeDead);
        assert_eq!(press(&mut app, &modes, &escape), ["PopGUIScreenMessage"]);
    }

    #[test]
    fn popping_a_screen_over_loot_leaves_the_container_open() {
        let mut app = game();
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeGUI);
        let escape = [Action::ToggleMainMenu];
        {
            let mut tree = app.world().resource::<SharedTree>().lock();
            tree.container = Some(Default::default());
            tree.full_screens.show_and_push(Screen::Inventory);
            tree.full_screens.show_and_push(Screen::ItemExamine);
        }
        assert_eq!(press(&mut app, &modes, &escape), ["PopGUIScreenMessage"]);
        app.world().resource::<SharedTree>().lock().full_screens.pop();
        assert_eq!(press(&mut app, &modes, &escape), ["GUI.HideFullScreenGUI"]);
    }

    #[test]
    fn the_active_popup_context_controls_save_load_and_swap_keys() {
        let mut app = game();
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        let keys = [Action::QuickSave, Action::QuickLoad, Action::SwapWeaponSets];
        apply(&mut modes, ContextCommand::Push("GUIPopup".into()));
        assert!(press(&mut app, &modes, &keys).is_empty());
        assert!(!app.world().resource::<QuickSaveKey>().0);
        // The view can still show the box after the movie released its context.
        app.world().resource::<SharedTree>().lock().popup = true;
        apply(&mut modes, ContextCommand::Pop("GUIPopup".into()));
        assert_eq!(
            press(&mut app, &modes, &keys),
            [
                "LoadGameMessage -1 2",
                "InvokeCallbackMessage Quickbar Quickbar.SwitchWeaponSet"
            ]
        );
        assert!(app.world().resource::<QuickSaveKey>().0);
    }

    /// With the Quickbar movie played, each quickslot key sends the movie its callback, in order, whatever the slot
    /// holds: the movie decides. [Input::RegisterActions 0x006E30D0: ActivateQuickslotN's InvokeCallbackMessage]
    #[test]
    fn a_quickslot_key_calls_the_quickbar_movie() {
        let mut app = game();
        app.insert_resource(crate::ui::hud::RealHud);
        for slot in [1, 10, 1] {
            app.world_mut().write_message(KeyMessage::ActivateQuickslot(slot));
        }
        app.update();
        let sent = app.world().resource::<Messages>().0.lock().unwrap().clone();
        assert_eq!(
            sent,
            [1, 10, 1].map(|n| format!("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot {n}"))
        );
    }
}
