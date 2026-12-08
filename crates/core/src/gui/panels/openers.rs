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

/// The messages the scripts sent since the host last took them, in order.
pub fn take_screen_asks(world: &mut World) -> Vec<ScreenAsk> {
    std::mem::take(&mut world.interface_mut().screen_asks)
}

impl Tree {
    /// One script's message handled by the GUI system: answers the scene it showed, none where nothing was shown (a
    /// screen refused, kept for the end of a conversation, or crafting up already). A container's is
    /// `HandleMessage_ShowInventoryGUIMessage` (0x0060C530, through `ShowContainerGUIMessage` 0x0060C670):
    /// `GUIInventory.ShowContainer` set (the movie's own write of it at its last close gives way), then the inventory
    /// set full screen. Any other screen shown alone closes the loot panel with the rest of the stack
    /// (`ShowOnlyFullScreen` 0x00611740 pops the inventory, its view).
    pub fn handle_screen_ask(&mut self, world: &mut World, ask: ScreenAsk) -> Option<Screen> {
        let status = world.world_map().gui_status();
        let mode = world.game_mode_controller().mode();
        let shown = match ask {
            ScreenAsk::FullScreen(screen) => {
                self.handle_message_set_full_screen_gui_message(screen.name(), status, mode)
            }
            ScreenAsk::Crafting { skill } => self.handle_message_show_crafting_gui_message(skill, status, mode),
            ScreenAsk::Container => {
                self.written.remove(super::inventory::SHOW_CONTAINER);
                return self.handle_message_set_full_screen_gui_message(Screen::Inventory.name(), status, mode);
            }
        };
        if shown.is_some() {
            world.interface_mut().open_container = None;
        }
        shown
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

/// Splits a dot-separated path into segments without heap allocation for paths up to 16 segments.
pub(super) fn with_parts<R>(path: &str, f: impl FnOnce(&[&str]) -> R) -> R {
    let mut buf = [""; 16];
    let mut len = 0;
    let mut iter = path.split('.');
    for part in iter.by_ref() {
        if len == buf.len() {
            let mut rest = Vec::with_capacity(len + 4);
            rest.extend_from_slice(&buf);
            rest.push(part);
            rest.extend(iter);
            return f(&rest);
        }
        buf[len] = part;
        len += 1;
    }
    f(&buf[..len])
}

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
