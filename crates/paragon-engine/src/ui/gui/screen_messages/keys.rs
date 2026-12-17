use crate::ui::gui::scene_host::QuickSaveKey;
use crate::ui::gui::{Messages, SharedTree};
use bevy::prelude::*;
use paragon_core::gui::{GameMode, full_screen::Screen};

/// The keys' messages of the screens and of the explore and combat modes (input.rs; `Input::RegisterActions`
/// 0x006E30D0), each let through only by the groups on (`RegisterInputMessages` 0x006DC900): a `Toggle<Screen>`
/// action's `ToggleFullScreenGUIMessage <Screen>`, `ToggleMainMenu`'s `ToggleFullScreenGUIMessage MainMenu` (Escape,
/// barred while an ability is aimed), Escape's fixed `PopGUIScreenMessage` (the screen and death modes'),
/// `QuickLoad`'s `LoadGameMessage -1 2`, `SwapWeaponSets`' `InvokeCallbackMessage Quickbar Quickbar.SwitchWeaponSet`
/// and `HideMainInterface`'s `ToggleMainInterfaceMessage`.
///
/// INFERRED (#169), until the interface pushes its own contexts (`PushContext` 0x005205A0): a popup, a pushed screen,
/// the Escape menu and the world map's travel keep the screens' keys from opening another, as the movies' contexts
/// would. (A movie's `PushContext` fscommand, 0x005205A0, pushes its context on the input stack, 0x00890CA0: which
/// messages a pushed context lets through is the movie's own `EnableGameMessage` and `BlockGameMessage` calls.)
pub(in crate::ui::gui) fn screen_keys(
    mut keys: MessageReader<crate::input::KeyMessage>,
    tree: Res<SharedTree>,
    messages: Res<Messages>,
    mode: Res<State<paragon_core::gui::GameMode>>,
    mut quicksave: ResMut<QuickSaveKey>,
    quickbar: Option<Res<crate::ui::hud::RealHud>>,
) {
    use crate::input::KeyMessage;
    let mut tree = tree.lock();
    // A screen asked for during a conversation or a cutscene is shown when the mode that held its request is over.
    if tree.front_end == 2
        && !tree.game_mode.is_dialog_or_cutscene()
        && let Some(screen) = tree.full_screens.take_waiting()
    {
        messages
            .0
            .lock()
            .unwrap()
            .push(format!("GUI.SetFullScreenGUI {}", screen.name()));
    }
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
    let playing = mode.get().is_explore_or_combat() && !tree.popup && !tree.any_screen() && tree.container.is_none();
    let mut escape = false;
    let mut menu = false;
    for m in keys.read() {
        match *m {
            KeyMessage::PopGUIScreen => escape = true,
            KeyMessage::ToggleScreen("MainMenu") => menu = true,
            // No navbar button for the world map: the navbar's are CharacterRecord to MainMenu, Map the area's.
            KeyMessage::ToggleScreen(scene) => {
                if !tree.popup && !tree.up(Screen::MainMenu) && tree.full_screens.ids().len() <= 1 {
                    out.push(format!("GUI.ToggleFullScreenGUI {scene}"));
                }
            }
            KeyMessage::CycleScreen(right) => out.push(
                if right {
                    "CycleFullScreenGUIRightMessage"
                } else {
                    "CycleFullScreenGUILeftMessage"
                }
                .into(),
            ),
            KeyMessage::ToggleMainInterface => out.push("ToggleMainInterfaceMessage".into()),
            KeyMessage::QuickLoad if playing => out.push("LoadGameMessage -1 2".into()),
            KeyMessage::QuickSave if playing && !quicksave.0 => quicksave.0 = true,
            // `ActivateQuickslotN`'s `InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot N` (0x006E30D0): the
            // movie decides what the slot does. With no Quickbar movie played, hud.rs uses the slot itself.
            KeyMessage::ActivateQuickslot(n) if quickbar.is_some() => {
                out.push(format!("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot {n}"));
            }
            KeyMessage::SwitchWeaponSet if playing => {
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
    // Dead, the one binding is PopGUIScreenMessage: Escape closes the load screen pushed over the death screen.
    if tree.game_mode == GameMode::Dead {
        if escape && tree.any_screen() {
            let top = tree.top();
            out.push(format!("GameModeController.HideGUIScreen {}", top.class()));
        }
        return;
    }
    // (Nor while the world map animates a travel: its movie has pushed the DisableAll context.)
    if (escape || menu)
        && !tree.popup
        && !tree.up(Screen::PartyPicker)
        && tree.map_leg == paragon_core::gui::panels::world_map::Leg::None
    {
        if tree.full_screens.ids().len() > 1 {
            out.push(format!("GameModeController.HideGUIScreen {}", tree.top().class()));
        } else if tree.up(Screen::MainMenu) {
            out.push("GameModeController.HideGUIScreen MainMenu".into());
        } else if tree.any_screen() || tree.container.is_some() {
            out.push("GUI.HideFullScreenGUI".into());
        } else if menu {
            // The explore context's own binding: the Escape menu.
            out.push("GUI.ToggleFullScreenGUI MainMenu".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the Quickbar movie played, each quickslot key sends the movie its callback, in order, whatever the slot
    /// holds: the movie decides. [Input::RegisterActions 0x006E30D0: ActivateQuickslotN's InvokeCallbackMessage]
    #[test]
    fn a_quickslot_key_calls_the_quickbar_movie() {
        use crate::input::KeyMessage;
        let mut app = App::new();
        app.init_resource::<SharedTree>()
            .init_resource::<Messages>()
            .init_resource::<QuickSaveKey>()
            .insert_resource(crate::ui::hud::RealHud)
            .insert_resource(State::new(GameMode::Explore))
            .add_message::<KeyMessage>()
            .add_systems(Update, screen_keys);
        app.world().resource::<SharedTree>().lock().front_end = 2;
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
