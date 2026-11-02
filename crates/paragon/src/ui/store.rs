//! The store screen (#148): the game's store movie (store.gfx, scene 0x20) over the store OpenStore opened, its buying and
//! selling done as the engine's `Store` does them (paragon-script's store.rs).
//!
//! What was taken from where:
//! - OpenStore (0x0065A8B0) sends the store OpenStoreMessage, which binds it to the data tree's `Store` and opens the
//!   full-screen GUI `Store` (GUI mode, which pauses) (DAOLib dev/script_commands/stores.md).
//! - The movie's side (store.gfx's ActionScript, FFDec export of the install's movie): it reads `Store.Name`, `Store.MarkUp`
//!   and `Store.MarkDown`, lists `GUIStore.StoreView` and `GUIStore.PartyBackpackView` (each member's `.Item.*` as the
//!   inventory's, `.Item.StoreFlag` and `.Item.InfiniteStock` among them), prices each item itself from its Cost and the
//!   two percentages (StoreItemEntry.GetCost, the engine's rule), and sends `Store.BuyItem <buyer> <item> <n>`,
//!   `Store.SellItem <seller> <item> <n>`, `GUIStore.SetItemListFilter <tab>` and `GUI.HideFullScreenGUI`; a stack asks how
//!   many through the popup layer's item split (`Popups.ShowItemSplitDialog`, `GUI.ShowItemSplitDialog`).
//! - Showing the scene raises EVENT_TYPE_GUI_OPENED with GUI_STORE (32), as every ShowScene does (DAOLib dev/GUI.md;
//!   gui.rs's scene_events): module_core's store tutorial follows.
//!
//! - The close is CloseStoreMessage (0x007EC8B0): every item's trade state cleared (prices read it), the sold and the bought
//!   added again so stacks merge.
//!
//! Inferred: that the screen opens once the conversation whose line asked for it has ended (the plots' GEN_OPEN_STORE is
//! set by a reply's action); the movie's own check of the purse right after its BuyItem (StoreItemEntry plays the error sound when the
//! purse has not changed by then) sees the purse a frame late here, so a purchase sounds as an error.

use crate::conversation::dialogue::Talks;
use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::ui::tree::Screen;
use bevy::prelude::*;

/// The store OpenStore asked for, opened once nothing else is up and no conversation or cutscene runs; the store let go
/// when its screen is closed.
pub(crate) fn open(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Res<Talks>,
    mut up: Local<bool>,
) {
    let mut t = tree.0.lock().unwrap();
    if t.front_end != 2 {
        return;
    }
    if t.screen == Screen::Store {
        *up = true;
        return;
    }
    if *up {
        *up = false;
        // The close (`Store::HandleMessage_CloseStoreMessage` 0x007EC8B0): the trade states cleared and what was sold or
        // bought added again to merge.
        if let Some(store) = world.0.interface.store.take() {
            crate::scripting::with_functions(&mut world, &install.0, &mut cache, Some(&talks), |f| {
                paragon_script::store::close(f, store)
            });
        }
        info!("gui: store closed");
        return;
    }
    let Some(store) = world.0.interface.store else { return };
    if world.0.get(store).is_none() {
        world.0.interface.store = None;
        return;
    }
    if t.game_mode.is_dialog_or_cutscene() || t.popup {
        return;
    }
    t.screen = Screen::Store;
    t.pushed.clear();
    t.closing = false;
    t.finished = false;
    t.category = 0;
    world.0.interface.open_container = None;
    info!("gui: store {store} opened");
}

/// The store screen's messages: a purchase, a sale, a tab, the item split's box. True where it was one.
pub(crate) fn message(
    message: &str,
    tree: &SharedTree,
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &Talks,
) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let n: Vec<i64> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
    match name {
        "Store.BuyItem" | "Store.SellItem" => {
            let Some(store) = world.0.interface.store else {
                return true;
            };
            let (Some(&who), Some(&item)) = (n.first(), n.get(1)) else {
                return true;
            };
            let count = n.get(2).copied().unwrap_or(1) as i32;
            let (who, item) = (who as u32, item as u32);
            let done = crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                if name == "Store.BuyItem" {
                    paragon_script::store::buy(f, store, who, item, count)
                } else {
                    paragon_script::store::sell(f, store, item, count)
                }
            });
            match done {
                Ok(price) => info!("gui: {name} {item} x{count}: {price} copper"),
                Err(why) => {
                    info!("gui: {name} {item} x{count} refused: {why:?}");
                    // A purchase the backpack refused flashes the store's full overlay (`Store.FlashFullOverlay`,
                    // 0x007ECF00). The message argument the movie takes is unused by `Store.ShowFullOverlay`
                    // (a sound and a fade), so none is sent: inferred.
                    if why == paragon_script::store::Refused::NoRoom && name == "Store.BuyItem" {
                        tree.0.lock().unwrap().invokes.push(crate::ui::tree::Invoke::new(
                            "store",
                            "Store",
                            "FlashFullOverlay",
                        ));
                    }
                }
            }
        }
        "GUIStore.SetItemListFilter" => tree.0.lock().unwrap().category = n.first().copied().unwrap_or(0) as i32,
        "GUIStore.SetBackpackSort" | "GUIStore.SetSort" => {
            tree.0.lock().unwrap().sort = n.first().copied().unwrap_or(0) as i32;
        }
        // The item split's box (the store's how-many, a stack's split): written under GUIPopupLayer by the movie that asked.
        "GUI.ShowItemSplitDialog" => {
            let mut t = tree.0.lock().unwrap();
            t.popup = true;
            t.invokes.push(crate::ui::tree::Invoke::new(
                "popuplayer",
                "PopupLayer",
                "ShowItemSplitDialogFromGame",
            ));
        }
        _ => return false,
    }
    true
}
