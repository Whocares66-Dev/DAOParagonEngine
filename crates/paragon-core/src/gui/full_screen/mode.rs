use super::{Screen, Tree};
use crate::gui::{GameMode, tree::IN_GAME};
use crate::world::World;

/// The host's memory of the screens and the GUI mode between frames, for [`Tree::follow_gui_mode`].
#[derive(Clone, Copy, Debug, Default)]
pub struct GuiModeFollow {
    /// The screens asked the GUI mode at the last frame.
    asked: bool,
    /// The GUI mode's enter has been seen since it was asked for.
    entered: bool,
    /// The screens up are the death screen's own (its load screen), which ask no GUI mode.
    over_death: bool,
}

impl Tree {
    /// Whether this stack still owns a GUI request. A conversation can be ahead of
    /// it in the FIFO. If the last screen closes then, keep the request until GUI
    /// enters and can be finished, or until the controller clears the queue.
    pub fn asks_gui_mode(
        &self,
        controller: &crate::game_modes::game_mode_controller::GameModeController,
        over_death: &mut bool,
        awaiting_entry: bool,
    ) -> bool {
        let current = controller.mode();
        *over_death = crate::game_modes::screens::pushed_over_death(*over_death, current, self.any_screen());
        // Only a stacked popup requests GUI. The popup scene itself is always shown.
        let stacked = self.front_end == IN_GAME
            && (self.full_screens.ids().contains(&Screen::PopupLayer)
                || self.full_screens.waiting.is_some()
                || (!matches!(self.full_screens.base(), Screen::PartyPicker | Screen::LevelUp)
                    && self.any_screen()
                    && !*over_death));
        stacked
            || (awaiting_entry
                && current != GameMode::Gui
                && controller
                    .requests()
                    .iter()
                    .any(|request| request.mode == GameMode::Gui))
    }

    /// Ask for GUI mode when a screen needs it, and finish it when the last screen goes away.
    /// Only the actual mode entry shows a waiting screen, even when a conversation holds the request.
    pub fn follow_gui_mode(&self, world: &mut World, follow: &mut GuiModeFollow) {
        let mode = world.game_mode_controller().mode();
        let asks = self.asks_gui_mode(
            world.game_mode_controller(),
            &mut follow.over_death,
            follow.asked && !follow.entered,
        );
        // The screens as they stand now, which the switch's `OnGameModeChanged` asks of them: written only where the
        // answer differs, so the interface's change tick stays its readers' (the host's systems that wait on it).
        if world.interface().full_screen_panel != self.is_full_screen_panel_shown() {
            self.report_screens(world.interface_mut());
        }
        if std::mem::replace(&mut follow.asked, asks) != asks {
            if asks {
                world.ask_gui_mode();
            } else {
                world.finish_gui_mode();
            }
        }
        follow.entered = asks && mode == GameMode::Gui;
    }

    /// Part of `GameModeGUI::Enter` (0x007187D0): select the default character, then show the
    /// requested screen alone. Report the resulting stack before OnGameModeChanged reads it.
    pub fn enter_gui_mode(&mut self, world: &mut World) -> Option<Screen> {
        self.select_default_character(default_character_redirect(world));
        let waiting = self.full_screens.take_waiting();
        if let Some(screen) = waiting {
            let inventory_was_up = self.up(Screen::Inventory);
            let cycle = self.book_cycle();
            self.full_screens.show_only_in(screen, cycle);
            if world.interface().open_container.is_some()
                && Self::shown_alone_lets_container_go(screen, inventory_was_up)
            {
                world.interface_mut().open_container = None;
            }
        }
        self.report_screens(world.interface_mut());
        waiting
    }

    /// Part of `GameModeGUI::Leave` (0x007188C0): pop every full-screen scene and report the
    /// resulting stack to the interface before `OnGameModeChanged` reads it.
    pub fn leave_gui_mode(&mut self, world: &mut World) {
        self.pop_full_screens();
        self.report_screens(world.interface_mut());
    }

    /// Part of `GameModeGUI::Leave` (0x007188C0): calls `DragonAgeGUISystem::PopAllFullScreens` (0x0060F240, the GUI's
    /// slot 0x40) synchronously through `FrameHost::leave_gui` and deferred via [`crate::gui::PopAllFullScreens`] when
    /// `~CCPlaceable` (0x00751160 -> `HideFullScreenGUIMessage` 0x0060B2E0) destroys an open container: every scene
    /// closed, the top first, and what the store, the Chanter's board and crafting held of the world let go with their
    /// scenes (`GUIStore::Close` 0x00729820 and the others' closes).
    pub fn pop_full_screens(&mut self) {
        self.full_screens.pop_all();
        self.store = None;
        self.chanters = None;
        self.crafting.recipes.clear();
    }

    /// Every screen let go (a save or a load has begun: the game goes on without them), with what the screens held of
    /// the world they were over: the loot panel's container, the store, the party picker, the Chanter's board,
    /// crafting's recipes, the save list (`SaveView::gui_save_load_close`), and any open or pending popup dialog. The
    /// picker's cover, shown on no stack, is closed as the picker's leave closes it (`CloseScene(0x22)`,
    /// `GameModePartyPicker::Leave` 0x0076BEC0).
    pub fn close_screens(&mut self, world: &mut World) {
        self.pop_full_screens();
        self.full_screens.close(Screen::FadeToBlackLoading);
        self.handle_message_dialog_box_closed_message(world);
        world.interface_mut().popup_pending = None;
        crate::gui::panels::popup::reset_popup_layer(&mut self.popup_layer);
        let popup_movie = Screen::PopupLayer.movie();
        self.invokes.retain(|call| call.movie != popup_movie);
        self.invokes.push(crate::gui::tree::Invoke::new(
            popup_movie,
            "PopupLayer",
            "HideAllPopups",
        ));
        self.saves.gui_save_load_close();
        self.container = None;
        self.container_hidden = false;
        self.picker = None;
    }
}

/// The creature `SelectDefaultCharacter` (0x0060C890) puts the screens on in the GUI mode where the controlled creature
/// is a summon: its summoner (0x0060C906, `GetSummonEffectObject`, the link collected by its type alone).
fn default_character_redirect(world: &World) -> Option<u32> {
    let controlled = crate::game::party::selection::controlled(world.party_state());
    world.effects(controlled).and_then(|o| {
        crate::game::effects::holder::summon_redirect(
            o.with_invalid(),
            controlled,
            crate::game::party::membership::in_pool(world, controlled),
            true,
        )
    })
}

#[cfg(test)]
impl crate::game_modes::game_mode_controller::FrameHost for Tree {
    fn enter_gui(&mut self, world: &mut World) {
        self.enter_gui_mode(world);
    }

    fn leave_gui(&mut self, world: &mut World) {
        self.leave_gui_mode(world);
    }
}
