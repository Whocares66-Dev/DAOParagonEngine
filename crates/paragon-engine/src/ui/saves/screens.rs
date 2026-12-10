//! Release the save and inventory screens and the world state held by them.

use super::inventory_let_go;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::game_modes::enter_leave::ModeStates;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::{GameMode, Interface, full_screen::Screen};
use paragon_core::world::ActiveModule;

/// A game loaded, by the load screen, the death screen's Load last save or the remote control (#159): every screen let
/// go and the front end the game's, from the start menu too.
pub fn into_game(world: &mut World) {
    finish_screens(world, true);
}

/// Every screen let go (a save or a load has begun: the game goes on without them), with what the screens held of the
/// world they were over: the loot panel's container, the store, the party picker, the Chanter's board. The save and
/// load screen's close (GUISaveLoad::Close 0x0072DFB0): SaveLoadProxy::SetMode(0), which sets the mode to 0 and the
/// open slot to -1 and empties the save list ([`paragon_core::gui::views::SaveView::gui_save_load_close`]). The proxy
/// the exe reaches through its global (0x0072DFB5) is the tree's `saves`.
pub(crate) fn save_load_close(tree: &SharedTree) {
    tree.lock().saves.gui_save_load_close();
}

/// The inventory's show (`GUIInventory::OnShow` 0x00731280): its backpack view made anew, so unfiltered (core's
/// `Tree::show_panel`); the views' entries are the tree's refresh.
pub(crate) fn inventory_show(tree: &SharedTree) {
    tree.lock().category = paragon_core::gui::panels::item_list::ALL_ITEMS_KEY;
}

/// The inventory's close (GUIInventory::Close 0x007317B9-0x0073189E; #351's gui-28, reconciled): each active member
/// whose main hand is empty and whose off hand holds anything but a shield gets it moved to the main hand. The loot
/// panel is the same scene, so its close does it too. Then [`inventory_let_go`].
pub(crate) fn inventory_close(cx: &mut crate::ui::gui::dispatch::Cx) {
    crate::scripting::with_world_functions(cx.world, cx.install, cx.cache, Some(cx.talks), |f| {
        paragon_core::game::items::move_lone_off_hands(&mut f.game);
    });
    inventory_let_go(&mut cx.tree.lock(), cx.world);
}

pub(super) fn close_screens(world: &mut World) {
    finish_screens(world, false);
}

fn finish_screens(world: &mut World, enter_game: bool) {
    world
        .run_system_cached_with(clear_screens, enter_game)
        .expect("screen cleanup accepts an app without the GUI");
}

fn clear_screens(
    In(enter_game): In<bool>,
    tree: Option<Res<SharedTree>>,
    module: Option<Res<ActiveModule>>,
    modes: Option<Res<GameModeController>>,
    interface: Option<ResMut<Interface>>,
    mut states: Option<ResMut<ModeStates>>,
) {
    let Some(tree) = tree else { return };
    let mut tree = tree.lock();
    if let (Some(_), Some(modes), Some(mut interface)) = (module, modes, interface) {
        // Mirrors Tree::close_screens. The controller owns the GUI mode's private finished flag.
        tree.full_screens.pop_all();
        tree.full_screens.close(Screen::FadeToBlackLoading);
        tree.full_screens.remove(Screen::PopupLayer);
        if modes.mode() == GameMode::Gui {
            states.as_deref_mut().expect("GUI mode has mode state").finish_gui();
        }
        interface.popup_up = false;
        tree.popup = false;
        tree.saves.mode = 0;
        tree.container = None;
        tree.store = None;
        tree.picker = None;
        tree.chanters = None;
    }
    if enter_game {
        tree.front_end = 2;
    }
}
