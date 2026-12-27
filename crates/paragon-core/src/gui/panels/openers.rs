//! The panels a script opens: the store, the Chanter's board, crafting, the item upgrade, the Fade map and the loot
//! panel. Each script command sends the GUI system one message, once, in the call (`Messages::Send`):
//! `SetFullScreenGUIMessage` with the scene's name, for crafting `ShowCraftingGUIMessage` with its skill, for a
//! container `ShowContainerGUIMessage`; the system shows the scene alone in the GUI mode, or keeps it as the mode's
//! screen while a conversation or a cutscene holds the mode's request.
//!
//! What happens, in order:
//! 1. the command does its own part (OpenStore binds the store as the data tree's `Store`, 0x007EB9D0; ShowChantersGUI
//!    builds the journal's board, 0x00662F40) and files its message ([`ask`]);
//! 2. the host hands each message to the GUI system once, in the order filed ([`take_screen_asks`], then
//!    [`Tree::handle_screen_ask`]): the full-screen stack's own handler (`SetFullScreenGUIMessage` 0x0060B260) shows
//!    the scene alone, refuses the world map at GUI status 0, or keeps it for the end of a conversation;
//! 3. the scene's show fills what the panel shows ([`Tree::show_panel`]: the store's views made anew, the board read
//!    from the journal), and its close lets it go ([`Tree::close_panel`]: crafting's recipes emptied,
//!    `GUICrafting::Close` 0x00727BF0).
//!
//! A message is handled once: a scene closed is not opened again until a script asks again.

use super::super::full_screen::Screen;
use super::super::tree::Tree;
use crate::gui::GameMode;
use crate::world::World;

/// A message a script command sends the GUI system to open a panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenAsk {
    /// `SetFullScreenGUIMessage` of the scene: OpenStore's (through `OpenStoreMessage` 0x007EB9D0), ShowChantersGUI's
    /// (0x00662F40), OpenItemUpgradeGUI's (0x0065AC40) and OpenFadeMap's (`ForScript_OpenFadeMap` 0x007000A0).
    FullScreen(Screen),
    /// `ShowCraftingGUIMessage` (ShowCraftingGUI 0x00663AB0) with the crafting skill the screen opens on.
    Crafting { skill: i32 },
    /// `ShowContainerGUIMessage` (OpenInventory 0x0065FA40), its container the world's open one
    /// (`Interface::open_container`).
    Container,
}

/// The message filed for the host, as the command's `Messages::Send` to the GUI system.
pub fn ask(world: &mut World, ask: ScreenAsk) {
    world.interface_mut().screen_asks.push(ask);
}

/// Takes the messages scripts sent since the host last took them into `out` in order, reusing `out`'s allocation.
pub fn take_screen_asks_into(interface: &mut crate::gui::Interface, out: &mut Vec<ScreenAsk>) {
    out.clear();
    std::mem::swap(out, &mut interface.screen_asks);
}

/// The messages the scripts sent since the host last took them, in order.
pub fn take_screen_asks(world: &mut World) -> Vec<ScreenAsk> {
    let mut asks = Vec::new();
    take_screen_asks_into(world.interface_mut(), &mut asks);
    asks
}

impl Tree {
    /// One script's message handled by the GUI system: answers the scene it showed, none where nothing was shown (a
    /// screen refused, kept for the GUI mode's enter, or crafting up already). A container's is
    /// `HandleMessage_ShowInventoryGUIMessage` (0x0060C530, through `ShowContainerGUIMessage` 0x0060C670):
    /// `GUIInventory.ShowContainer` set (the movie's own write of it at its last close gives way), then the inventory
    /// set full screen. Any other screen shown alone closes the loot panel with the rest of the stack
    /// (`ShowOnlyFullScreen` 0x00611740 pops the inventory, its view).
    pub fn handle_screen_ask(&mut self, world: &mut World, ask: ScreenAsk) -> Option<Screen> {
        let status = world.world_map().gui_status();
        let mode = world.game_mode_controller().mode();
        self.handle_screen_ask_with(world.interface_mut(), status, mode, ask)
    }

    /// Split-resource entry point for [`Self::handle_screen_ask`] so parallel ECS systems share the same handler.
    pub fn handle_screen_ask_with(
        &mut self,
        interface: &mut crate::gui::Interface,
        world_map_status: i32,
        mode: GameMode,
        ask: ScreenAsk,
    ) -> Option<Screen> {
        let shown = match ask {
            ScreenAsk::FullScreen(screen) => {
                self.handle_message_set_full_screen_gui_message(screen.name(), world_map_status, mode)
            }
            ScreenAsk::Crafting { skill } => {
                self.handle_message_show_crafting_gui_message(skill, world_map_status, mode)
            }
            ScreenAsk::Container => {
                self.written.remove(super::inventory::SHOW_CONTAINER);
                self.inventory_over = None;
                return self.handle_message_set_full_screen_gui_message(
                    Screen::Inventory.name(),
                    world_map_status,
                    mode,
                );
            }
        };
        if shown.is_some() && interface.open_container.is_some() {
            interface.open_container = None;
        }
        shown
    }

    /// Whether a scene shown alone lets the open container go (`Interface::open_container`), given whether the
    /// inventory was up before the show. `ShowOnlyFullScreen` (0x00611740) pops every screen that is up and then shows
    /// the one asked: the inventory popped is the loot panel closed, so its container is let go. The inventory shown
    /// where it was not up closes nothing: it is the container's own view where a script's OpenInventory asked for it
    /// under a conversation or a cutscene. There the container's token and the scene's `isContainer` are set as the
    /// message is handled (`HandleMessage_ShowInventoryGUIMessage` 0x0060C530), the scene is only kept as the GUI
    /// mode's screen (`GameModeGUI::SetScreen` 0x007183C0 shows it at once in the GUI mode alone), and the mode's
    /// enter shows it once the conversation is over (`GameModeGUI::Enter` 0x007187D0, `ShowOnlyFullScreen` of the kept
    /// screen), with nothing between that resets them: the panel opens on the container (the Aeducan shield's
    /// sarcophagus, whose plot script calls OpenInventory from a reply's action).
    pub fn shown_alone_lets_container_go(shown: Screen, inventory_was_up: bool) -> bool {
        shown != Screen::Inventory || inventory_was_up
    }

    /// `DragonAgeGUISystem::HandleMessage_ShowCraftingGUIMessage` (0x0060B300): the skill becomes the crafting scene's
    /// Skill first (the scene's slot +0x54 at 0x0060B34D), whatever its state; a scene shown (+0xBC, 0x0060B34F) is
    /// left so, else `SetFullScreenGUIMessage("Crafting")` is handled (0x0060B384). The movie's own write of the Skill
    /// gives way to it, as the attribute is one.
    pub fn handle_message_show_crafting_gui_message(
        &mut self,
        skill: i32,
        world_map_status: i32,
        mode: GameMode,
    ) -> Option<Screen> {
        self.crafting.skill = skill;
        self.written.remove(super::crafting::SKILL);
        if self.up(Screen::Crafting) {
            return None;
        }
        self.handle_message_set_full_screen_gui_message(Screen::Crafting.name(), world_map_status, mode)
    }

    /// What a panel's scene does as it is shown, for the panels whose data the tree holds: the store's two views and
    /// the inventory's backpack view made anew (`GUIStore::OnShow` 0x007296B0, `GUIInventory::OnShow` 0x00731280: each
    /// a new `FilteredGroupedItemView`, whose filter is the constructor's, all items, 0x007FAEB0), the board read from
    /// the journal (`Journal.ChanterBoard`, which ShowChantersGUI built). Crafting's recipes need the install's
    /// templates: the host makes them ([`super::crafting::gui_crafting_on_show`]).
    pub fn show_panel(&mut self, world: &World, screen: Screen) {
        match screen {
            Screen::Store | Screen::Inventory => self.category = super::item_list::ALL_ITEMS_KEY,
            Screen::Chanters => self.chanters.clone_from(world.chanter_board()),
            _ => {}
        }
    }

    /// What a panel's scene does as it is closed: crafting's recipes emptied and its Skill kept (`GUICrafting::Close`
    /// 0x00727BF0, `DestroyAll` of +0xD0); the board's copy dropped (the movie's FinishScene clears the journal's).
    pub fn close_panel(&mut self, screen: Screen) {
        match screen {
            Screen::Crafting => self.crafting.recipes.clear(),
            Screen::Chanters => self.chanters = None,
            _ => {}
        }
    }
}

/// `"1"` or `"0"` for a data-tree boolean attribute.
pub(super) fn flag(b: bool) -> String {
    if b { "1" } else { "0" }.to_owned()
}

/// Parses a path index segment as `usize`.
pub(super) fn index(s: &str) -> Option<usize> {
    s.parse().ok()
}

pub(super) use crate::gui::tree::with_parts;

/// Strips `prefix` from `s` ASCII-case-insensitively, returning the remainder.
pub(super) fn strip_prefix_no_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    s.get(..prefix.len())
        .filter(|head| head.eq_ignore_ascii_case(prefix))
        .map(|_| &s[prefix.len()..])
}

/// Joins formatted items with `','` into a single `String` without intermediate per-item allocations.
pub(super) fn join_comma<T>(
    items: impl IntoIterator<Item = T>,
    mut write_one: impl FnMut(&mut String, T) -> std::fmt::Result,
) -> String {
    let mut out = String::new();
    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write_one(&mut out, item);
    }
    out
}
