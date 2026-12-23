//! The store screen (#148): the game's store movie (store.gfx, scene 0x20) over the store OpenStore opened, its buying
//! and selling done as the engine's `Store` does them (paragon-core's store.rs).
//!
//! What was taken from where:
//! - OpenStore (0x0065A8B0) sends the store OpenStoreMessage, which binds it to the data tree's `Store` and opens the
//!   full-screen GUI `Store` (GUI mode, which pauses) (DAOLib dev/script_commands/stores.md).
//! - The movie's side (store.gfx's ActionScript, FFDec export of the install's movie): it reads `Store.Name`,
//!   `Store.MarkUp` and `Store.MarkDown`, lists `GUIStore.StoreView` and `GUIStore.PartyBackpackView` (each member's
//!   `.Item.*` as the inventory's, `.Item.StoreFlag` and `.Item.InfiniteStock` among them), prices each item itself
//!   from its Cost and the two percentages (StoreItemEntry.GetCost, the engine's rule), and sends `Store.BuyItem
//!   <buyer> <item> <n>`, `Store.SellItem <seller> <item> <n>`, `GUIStore.SetItemListFilter <tab>` and
//!   `GUI.HideFullScreenGUI`; a stack asks how many through the popup layer's item split (`Popups.ShowItemSplitDialog`,
//!   `GUI.ShowItemSplitDialog`).
//! - Showing the scene raises EVENT_TYPE_GUI_OPENED with GUI_STORE (32), as every ShowScene does (DAOLib dev/GUI.md;
//!   gui.rs's scene_events): module_core's store tutorial follows.
//!
//! - The close is CloseStoreMessage (0x007EC8B0): every item's mark cleared (prices read it), the sold and the bought
//!   added again so stacks merge.
//! - A purchase or a sale is handled inside the movie's send, as the exe's `Messages::Send` (0x004D20C0) does: the
//!   trade is made and the purse the movie reads (`GUI.Party.Money`'s total) set in the same call, so its check of the
//!   purse right after its BuyItem sees the change.
//!
//! The screen opens once the conversation whose line asked for it has ended (the plots' GEN_OPEN_STORE is set by a
//! reply's action): `OPENSTORE` (0x0065A8B0) sends OpenStoreMessage, whose handler (0x007EB9D0) sends
//! SetFullScreenGUIMessage("Store"), whose handler (0x0060B260) requests the GUI mode (`SetGameMode(3)`), and
//! `GameModeController::TakeRequest` (0x00640C60) holds a request while a conversation or cutscene runs: core's
//! panels/openers.rs files the message and the full-screen stack keeps the scene for the conversation's end.

use crate::ui::gui::dispatch::{Cx, numeric_args};
use bevy::prelude::*;
use paragon_core::game::store::trade;
use paragon_core::gui::full_screen::Screen;

/// The store screen's close (`GUIStore::Close` 0x00729820): core's end of the visit, the store let go.
pub(crate) fn close(cx: &mut Cx) {
    crate::scripting::with_world_functions(cx.world, cx.install, cx.cache, Some(cx.talks), |f| {
        paragon_core::game::store::visit::close(&mut f.game);
    });
    info!("gui: store closed");
}

/// The store screen's show (`GUIStore::OnShow` 0x007296B0): its views made anew (core's `Tree::show_panel`).
pub(crate) fn on_show(cx: &mut Cx) {
    cx.tree.lock().show_panel(cx.world, Screen::Store);
    info!("gui: store {:?} opened", cx.world.interface().store);
}

/// The store screen's messages: a purchase, a sale (`Store::HandleMessage_SellItemMessage` 0x007EC740, the handler of
/// the screen's SellItemMessage), a tab, the item split's box. True where it was one.
pub(crate) fn message(cx: &mut Cx, message: &str) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    match name {
        "Store.BuyItem" | "Store.SellItem" => {
            let Some(store) = cx.world.interface().store else {
                return true;
            };
            let mut numbers = numeric_args(args);
            let (Some(who), Some(item)) = (numbers.next(), numbers.next()) else {
                return true;
            };
            // The message's count is 0 where the movie sends none (`BuyItemMessage` and `SellItemMessage` construct it
            // 0, include/BuyItemMessage.h:10): the handlers (0x007ED340, 0x007EC740) pass it on as it is.
            let count = numbers.next().unwrap_or(0) as i32;
            let (who, item) = (who as u32, item as u32);
            // A previous callback can move or shrink this stack before the movie refreshes.
            let buying = name == "Store.BuyItem";
            let done = crate::scripting::with_world_functions(cx.world, cx.install, cx.cache, Some(cx.talks), |f| {
                if buying {
                    trade::buy_selected(&mut f.game, store, who, item, count)
                } else {
                    trade::sell_selected(&mut f.game, store, who, item, count)
                }
            });
            // The purse as the movie reads it, before the send returns.
            cx.tree.lock().money = cx.world.money(cx.world.party());
            if let Some(why) = done.refused {
                if done.count > 0 {
                    info!(
                        "gui: {name} {item} x{}/{count}: {} copper, stopped: {why:?}",
                        done.count, done.copper
                    );
                } else {
                    info!("gui: {name} {item} x{count} refused: {why:?}");
                }
                // A purchase the backpack refused flashes the store's full overlay (`Store::BuyItem` 0x007ECF00).
                if why == paragon_core::game::store::Refused::NoRoom && buying {
                    cx.tree
                        .lock()
                        .invokes
                        .push(paragon_core::gui::panels::store::flash_full_overlay());
                }
            } else {
                info!("gui: {name} {item} x{}: {} copper", done.count, done.copper);
            }
        }
        "Store.SellAllJunk" => {
            let Some(store) = cx.world.interface().store else {
                return true;
            };
            let seller = numeric_args(args)
                .next()
                .map(|id| id as u32)
                .filter(|id| cx.world.get(*id).is_some())
                .unwrap_or_else(|| paragon_core::game::party::selection::controlled(cx.world.party_state()));
            let junk_ids: Vec<u32> = {
                let t = cx.tree.lock();
                cx.world
                    .party_backpack()
                    .into_iter()
                    .filter(|id| t.controller.junk_items.contains(id))
                    .collect()
            };
            let mut sold_ids = Vec::new();
            for item in junk_ids {
                let done =
                    crate::scripting::with_world_functions(cx.world, cx.install, cx.cache, Some(cx.talks), |f| {
                        trade::sell_selected(&mut f.game, store, seller, item, 0)
                    });
                if done.count > 0 && cx.world.item(item).is_none_or(|i| i.owner != cx.world.party()) {
                    sold_ids.push(item);
                }
            }
            let mut t = cx.tree.lock();
            for id in sold_ids {
                t.controller.unjunk_item(id);
            }
            t.money = cx.world.money(cx.world.party());
        }
        // `SetItemListFilterMessage` (GUIStore's handler 0x00729A00): both views (the party's backpack and the store's)
        // take the tab's key as their filter (`FilteredGroupedItemView::SetFilterByKey`); the tree's one category
        // stands for both.
        "GUIStore.SetItemListFilter" => {
            let key = numeric_args(args).next().unwrap_or(0) as i32;
            return cx.tree.lock().handle_message_set_item_list_filter_message(key);
        }
        // GUIStore's `SetBackpackSortMessage` handler (0x00729A70): the party's sort (`CCParty::SetBackpackSort`
        // 0x00630380).
        "GUIStore.SetBackpackSort" | "GUIStore.SetSort" => {
            let sort = numeric_args(args).next().unwrap_or(0) as i32;
            return cx.tree.lock().handle_message_set_backpack_sort_message(cx.world, sort);
        }
        // The item split's box (the store's how-many, a stack's split): written under GUIPopupLayer by the movie that
        // asked.
        "GUI.ShowItemSplitDialog" => {
            return cx.tree.lock().handle_message_show_item_split_dialog_message();
        }
        _ => return false,
    }
    true
}
