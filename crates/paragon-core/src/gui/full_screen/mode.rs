use super::{Screen, Tree};
use crate::gui::{GameMode, system, tree::IN_GAME};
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
    /// The GUI mode as the screens make it, once a frame: a full-screen screen up asks for it (`World::ask_gui_mode`),
    /// the last one gone finishes it (`World::finish_gui_mode`); its enter selects the screens' default character
    /// (`SelectDefaultCharacter` 0x0060C890, at 0x00718895); a mode that takes 3 away by itself (a conversation, a
    /// cutscene, a load) is its leave, which pops every screen (0x007188C0's call of `PopAllFullScreens` behind +0x95)
    /// unless the world map is the load's screen.
    ///
    /// Which screens ask: not the party picker's (its own mode, 12) nor the level-up's (character creation's, 11, shown
    /// by that mode's enter); and not the death screen's load screen, pushed with no mode asked
    /// (`PushGUIScreenMessage`), whose dead mode stays under it until its leave pops it. The loot panel is the
    /// inventory on the stack (`ShowInventoryGUIMessage` 0x0060C530 sets "Inventory" full screen).
    pub fn follow_gui_mode(&mut self, world: &mut World, follow: &mut GuiModeFollow) {
        let mode = world.game_mode_controller().mode();
        let any_screen = self.any_screen();
        follow.over_death = crate::game_modes::screens::pushed_over_death(follow.over_death, mode, any_screen);
        // The popup layer on the stack (a box shown outside the modes that show one, `SetScreen(0x1E)`), not merely
        // shown: its scene is up the whole run (`CClientExoApp::Initialize`, [`Self::client_initialize_scenes`]).
        let asks = self.front_end == IN_GAME
            && (self.full_screens.ids().contains(&Screen::PopupLayer)
                || (!matches!(self.full_screens.base(), Screen::PartyPicker | Screen::LevelUp)
                    && any_screen
                    && !follow.over_death));
        // The screens as they stand now, which the switch's `OnGameModeChanged` asks of them.
        self.report_screens(world.interface_mut());
        if std::mem::replace(&mut follow.asked, asks) != asks {
            follow.entered = false;
            if asks {
                world.ask_gui_mode();
            } else {
                world.finish_gui_mode();
            }
            return;
        }
        if !asks {
            return;
        }
        if mode == GameMode::Gui && !follow.entered {
            follow.entered = true;
            let redirect = default_character_redirect(world);
            self.select_default_character(redirect);
        } else if mode != GameMode::Gui && follow.entered {
            follow.entered = false;
            let map_loading = mode == GameMode::Loading && world.interface().loading_world_map_asked;
            let map_loading = system::keeps_world_map_up(
                map_loading,
                self.up(Screen::WorldMap),
                world.world_map().travel_state().number(),
            );
            if !map_loading {
                self.pop_full_screens();
            }
        }
    }

    /// `GameModeGUI::Leave` (0x007188C0) popping every full-screen screen (the GUI's slot 0x40), behind the mode's byte
    /// +0x95, which the enter sets (0x0071880C) and the loading mode clears when the world map serves as the loading
    /// screen (0x006C60A8): every scene closed, the top first, and what the store, the Chanter's board and crafting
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
