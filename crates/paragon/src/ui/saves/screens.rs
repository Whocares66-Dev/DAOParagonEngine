//! Release the save and inventory screens and the world state held by them.

use super::inventory_let_go;
use crate::scripting::rules;
use bevy::prelude::*;

/// A game loaded, by the load screen, the death screen's Load last save or the remote control (#159): every screen let
/// go and the front end the game's, from the start menu too.
pub fn into_game(world: &mut World) {
    // Without the interface (PARAGON_GUI=off) there are no screens.
    let Some(tree) = world.get_resource::<crate::ui::gui::SharedTree>().cloned() else {
        return;
    };
    let mut tree = tree.lock();
    if rules::has_rules(world) {
        tree.close_screens(paragon_core::world::World::from_ecs_mut(world));
    }
    tree.front_end = 2;
}

/// Every screen let go (a save or a load has begun: the game goes on without them), with what the screens held of the
/// world they were over: the loot panel's container, the store, the party picker, the Chanter's board. The save and
/// load screen's close (GUISaveLoad::Close 0x0072DFB0): SaveLoadProxy::SetMode(0), which sets the mode to 0 and the
/// open slot to -1 and empties the save list ([`paragon_core::gui::views::SaveView::gui_save_load_close`]). The proxy
/// the exe reaches through its global (0x0072DFB5) is the tree's `saves`.
pub(crate) fn save_load_close(cx: &mut crate::ui::gui::dispatch::Cx) {
    cx.tree.lock().saves.gui_save_load_close();
}

/// The inventory's show (`GUIInventory::OnShow` 0x00731280): its backpack view made anew, so unfiltered (core's
/// `Tree::show_panel`); the views' entries are the tree's refresh.
pub(crate) fn inventory_show(cx: &mut crate::ui::gui::dispatch::Cx) {
    cx.tree
        .0
        .lock()
        .unwrap()
        .show_panel(cx.world, paragon_core::gui::full_screen::Screen::Inventory);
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
    let Some(tree) = world.get_resource::<crate::ui::gui::SharedTree>().cloned() else {
        return;
    };
    if !rules::has_rules(world) {
        return;
    }
    // Dismissing a modal can finish its GUI mode and update the world's screen state.
    tree.lock()
        .close_screens(paragon_core::world::World::from_ecs_mut(world));
}
