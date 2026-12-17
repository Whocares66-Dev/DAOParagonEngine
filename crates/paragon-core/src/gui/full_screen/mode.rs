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

    /// The GUI mode as the screens make it, once a frame, the one rule the host's frame runs (its system only finds
    /// the tree and the world): a full-screen screen up or one kept for the mode (0x0060B2B1) asks for it
    /// (`World::ask_gui_mode`), the last one gone finishes it (`World::finish_gui_mode`); its enter (0x007187D0) selects
    /// the screens' default character (`SelectDefaultCharacter` 0x0060C890), then shows the kept screen alone (the loot
    /// panel let go as [`Self::shown_alone_lets_container_go`] says), the answer, whose show hooks the host runs. A mode
    /// that takes 3 away by itself (a conversation, a cutscene, a load) is its leave, whose pop of every screen is told
    /// ([`crate::gui::PopAllFullScreens`], [`Self::pop_full_screens`]).
    ///
    /// Which screens ask: not the party picker's (its own mode, 12) nor the level-up's (character creation's, 11, shown
    /// by that mode's enter); and not the death screen's load screen, pushed with no mode asked
    /// (`PushGUIScreenMessage`), whose dead mode stays under it until its leave pops it. The loot panel is the
    /// inventory on the stack (`ShowInventoryGUIMessage` 0x0060C530 sets "Inventory" full screen).
    pub fn follow_gui_mode(&mut self, world: &mut World, follow: &mut GuiModeFollow) -> Option<Screen> {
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
            follow.entered = false;
            if asks {
                world.ask_gui_mode();
            } else {
                world.finish_gui_mode();
            }
            return None;
        }
        if !asks {
            return None;
        }
        if mode == GameMode::Gui && !follow.entered {
            follow.entered = true;
            let redirect = default_character_redirect(world);
            self.select_default_character(redirect);
            let screen = self.full_screens.take_waiting()?;
            let inventory_was_up = self.up(Screen::Inventory);
            self.full_screens.show_only(screen);
            if world.interface().open_container.is_some()
                && Self::shown_alone_lets_container_go(screen, inventory_was_up)
            {
                world.interface_mut().open_container = None;
            }
            return Some(screen);
        } else if mode != GameMode::Gui {
            follow.entered = false;
        }
        None
    }

    /// Part of `GameModeGUI::Leave` (0x007188C0): its [`crate::gui::PopAllFullScreens`] carried out (the GUI's slot
    /// 0x40), every scene closed, the top first, and what the store, the Chanter's board and crafting
    /// held of the world let go with their scenes (`GUIStore::Close` 0x00729820 and the others' closes).
    pub fn pop_full_screens(&mut self) {
        self.full_screens.pop_all();
        self.store = None;
        self.chanters = None;
        self.crafting.recipes.clear();
    }

    /// Every screen let go (a save or a load has begun: the game goes on without them), with what the screens held of
    /// the world they were over: the loot panel's container, the store, the party picker, the Chanter's board. The
    /// picker's cover, shown on no stack, is closed as the picker's leave closes it (`CloseScene(0x22)`,
    /// `GameModePartyPicker::Leave` 0x0076BEC0).
    pub fn close_screens(&mut self, world: &mut World) {
        self.full_screens.pop_all();
        self.full_screens.close(Screen::FadeToBlackLoading);
        self.handle_message_dialog_box_closed_message(world);
        self.saves.mode = 0;
        self.container = None;
        self.store = None;
        self.picker = None;
        self.chanters = None;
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
