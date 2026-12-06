//! The store screen (#148): the game's store movie (store.gfx, scene 0x20) over the store OpenStore opened, its buying and
//! selling done as the engine's `Store` does them (paragon-core's store.rs).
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
//! - The close is CloseStoreMessage (0x007EC8B0): every item's mark cleared (prices read it), the sold and the bought
//!   added again so stacks merge.
//! - A purchase or a sale is handled inside the movie's send, as the exe's `Messages::Send` (0x004D20C0) does: the trade
//!   is made and the purse the movie reads (`GUI.Party.Money`'s total) set in the same call, so its check of the purse right
//!   after its BuyItem sees the change.
//!
//! The screen opens once the conversation whose line asked for it has ended (the plots' GEN_OPEN_STORE is set by a reply's
//! action): `OPENSTORE` (0x0065A8B0) sends OpenStoreMessage, whose handler (0x007EB9D0) sends SetFullScreenGUIMessage("Store"), whose
//! handler (0x0060B260) requests the GUI mode (`SetGameMode(3)`), and `GameModeController::TakeRequest` (0x00640C60) holds a request
//! while a conversation or cutscene runs: core's panels/openers.rs files the message and the full-screen stack keeps the
//! scene for the conversation's end.

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::tree::{Invoke, Tree};

/// The store screen's close (`GUIStore::Close` 0x00729820): core's end of the visit, the store let go.
pub(crate) fn close(cx: &mut crate::ui::gui::dispatch::Cx) {
    crate::scripting::with_world_functions(cx.world, cx.install, cx.cache, Some(cx.talks), |f| {
        paragon_core::game::store::visit::close(&mut f.game)
    });
    info!("gui: store closed");
}

/// The store screen's show (`GUIStore::OnShow` 0x007296B0): its views made anew (core's `Tree::show_panel`).
pub(crate) fn on_show(cx: &mut crate::ui::gui::dispatch::Cx) {
    cx.tree.lock().show_panel(cx.world, Screen::Store);
    info!("gui: store {:?} opened", cx.world.interface().store);
}

/// The callback `Store::BuyItem` (0x007ECF00 at 0x007ED14C) sends when the backpack refuses: `Store.FlashFullOverlay` with the text of
/// the move's message, `LocString::GetText`. Nothing writes the message of an `ItemMove` (its constructor 0x007617F0 resets it and
/// `MoveItemToSlot` 0x00762C40 never sets it), and an unset one resolves to no text, so the argument is the empty string.
fn flash_full_overlay() -> Invoke {
    let mut invoke = Invoke::new("store", "Store", "FlashFullOverlay");
    invoke.argument = Some(String::new());
    invoke
}

/// The store screen's messages: a purchase, a sale (`Store::HandleMessage_SellItemMessage` 0x007EC740, the handler of the screen's
/// SellItemMessage), a tab, the item split's box. True where
/// it was one.
pub(crate) fn message(
    message: &str,
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &Talks,
) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let n: Vec<i64> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
    match name {
        "Store.BuyItem" | "Store.SellItem" => {
            let Some(store) = world.interface().store else {
                return true;
            };
            let (Some(&who), Some(&item)) = (n.first(), n.get(1)) else {
                return true;
            };
            // The message's count is 0 where the movie sends none (`BuyItemMessage` and `SellItemMessage` construct it 0,
            // include/BuyItemMessage.h:10): the handlers (0x007ED340, 0x007EC740) pass it on as it is.
            let count = n.get(2).copied().unwrap_or(0) as i32;
            let (who, item) = (who as u32, item as u32);
            let done = crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                if name == "Store.BuyItem" {
                    paragon_core::game::store::trade::buy(&mut f.game, store, who, item, count)
                } else {
                    paragon_core::game::store::trade::sell(&mut f.game, store, who, item, count)
                }
            });
            // The purse as the movie reads it, before the send returns.
            let party = world.party();
            tree.lock().money = world.money(party);
            match done {
                Ok(copper) => info!("gui: {name} {item} x{count}: {copper} copper"),
                Err(why) => {
                    info!("gui: {name} {item} x{count} refused: {why:?}");
                    // A purchase the backpack refused flashes the store's full overlay (`Store::BuyItem` 0x007ECF00).
                    if why == paragon_core::game::store::Refused::NoRoom && name == "Store.BuyItem" {
                        tree.lock().invokes.push(flash_full_overlay());
                    }
                }
            }
        }
        // `SetItemListFilterMessage` (GUIStore's handler 0x00729A00): both views (the party's backpack and the store's) take the
        // tab's key as their filter (`FilteredGroupedItemView::SetFilterByKey`); the tree's one category stands for both.
        "GUIStore.SetItemListFilter" => {
            let key = n.first().copied().unwrap_or(0) as i32;
            return handle_message_set_item_list_filter_message(&mut tree.lock(), key);
        }
        // GUIStore's `SetBackpackSortMessage` handler (0x00729A70): the party's sort (`CCParty::SetBackpackSort` 0x00630380).
        "GUIStore.SetBackpackSort" | "GUIStore.SetSort" => {
            let sort = n.first().copied().unwrap_or(0) as i32;
            return handle_message_set_backpack_sort_message(&mut tree.lock(), world, sort);
        }
        // The item split's box (the store's how-many, a stack's split): written under GUIPopupLayer by the movie that asked.
        "GUI.ShowItemSplitDialog" => {
            return handle_message_show_item_split_dialog_message(&mut tree.lock());
        }
        _ => return false,
    }
    true
}

/// `GUI::GUIStore::HandleMessage_SetItemListFilterMessage` 0x00729A00: the tab's key (the message's +4) is the filter of
/// both views, the party's backpack (+0xC0) and the store's (+0xD0), by `FilteredGroupedItemView::SetFilterByKey`
/// (0x007FBBD0); the tree's one category stands for both, and both lists are rebuilt from it. Always handled (AL = 1 at
/// 0x00729A63).
fn handle_message_set_item_list_filter_message(t: &mut Tree, key: i32) -> bool {
    t.category = key;
    true
}

/// `GUI::GUIStore::HandleMessage_SetBackpackSortMessage` 0x00729A70: the message's sort (+4) is the party's backpack sort
/// (`CCParty::SetBackpackSort` 0x00630380), and the backpack's view is rebuilt in it (`Refresh` 0x007FB570; the tree's
/// sort is what the list is built by). The store's own view is not touched. Always handled (AL = 1 at 0x00729AB9).
fn handle_message_set_backpack_sort_message(t: &mut Tree, world: &mut paragon_core::world::World, sort: i32) -> bool {
    world.party_state_mut().backpack_sort = sort;
    t.sort = sort;
    true
}

/// `GUI::DragonAgeGUISystem::HandleMessage_ShowItemSplitDialogMessage` 0x0060B960: the popup layer up (shown only if it is
/// not), then `PopupLayer.ShowItemSplitDialogFromGame` on its movie. Always handled (AL = 1 at 0x0060B9B0).
fn handle_message_show_item_split_dialog_message(t: &mut Tree) -> bool {
    t.popup = true;
    t.invokes
        .push(Invoke::new("popuplayer", "PopupLayer", "ShowItemSplitDialogFromGame"));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::gui::panels::item_list::{ItemFilter, refresh};
    use paragon_core::gui::tree::{ItemView, StoreView};
    use paragon_core::world::World;

    /// `Store::BuyItem` 0x007ECF00: the refusal callback carries the (empty) text of the move's message.
    #[test]
    fn the_full_overlay_callback_carries_the_empty_move_text() {
        let invoke = flash_full_overlay();
        assert_eq!(invoke.method, "FlashFullOverlay");
        assert_eq!(invoke.argument.as_deref(), Some(""));
    }

    /// `ItemMove::ItemMove` 0x007617F0 clears the success byte (+0, 0x0076181B): a move that stops at the default is
    /// answered not done.
    #[test]
    fn a_default_item_move_is_not_done() {
        assert!(!paragon_core::game::items::GuiItemMove::default().done);
    }

    /// `ItemMove::ItemMove` 0x007617F0 leaves the moved items empty (+0x20, 0x0076183D) and the merge byte 0 (+0x30,
    /// 0x00761849): a move that stops at the default moves nothing, so the screen gets no click and no full overlay.
    /// The drop of an id that is no item (`GetItemById` answering 0, 0x006A732A) stops there, for an id naming no object
    /// and for an object of another kind alike.
    #[test]
    fn a_move_that_stops_at_the_default_moves_nothing() {
        use paragon_core::game::items::{GuiItemMove, drop_item_gui};
        use paragon_core::math::Vec3 as CoreVec3;
        use paragon_core::world::state::object::ObjectType;
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), CoreVec3::ZERO);
        let placeable = w.add(ObjectType::Placeable, "p", "p", area, CoreVec3::ZERO);
        let mut f = paragon_core::scripting::delivery::functions(&mut w);
        let none = GuiItemMove::default();
        assert_eq!(
            drop_item_gui(&mut f.game, 0x7FFF_0001, 0x7FFF_0000),
            none,
            "an absent id"
        );
        assert_eq!(drop_item_gui(&mut f.game, 0x7FFF_0001, placeable), none, "a placeable");
        assert_eq!((none.sound_row, none.flash_full), (None, false));
    }

    /// Items of ids 1, 2, 3 made by `with` from the location's order of `fields`.
    fn items<T: Copy>(fields: [T; 3], with: impl Fn(u32, T) -> ItemView) -> Vec<ItemView> {
        (1..).zip(fields).map(|(id, f)| with(id, f)).collect()
    }

    /// Two swords (slot mask 1, the main hand) and a shield (mask 2, the off hand alone).
    fn armoury() -> Vec<ItemView> {
        items([1, 2, 1], |id, slots| ItemView {
            id,
            slots,
            ..Default::default()
        })
    }

    /// Three items named "b", "c", "a" (ids 1, 2, 3), in the location's order.
    fn named() -> Vec<ItemView> {
        items(["b", "c", "a"], |id, name| ItemView {
            id,
            name: name.into(),
            ..Default::default()
        })
    }

    /// A list's ids as the screen builds it from `items` by the tree's category and `sort`.
    fn listed(items: Vec<ItemView>, filter: ItemFilter, sort: i32) -> Vec<u32> {
        refresh(items, filter, &[], sort, false).iter().map(|i| i.id).collect()
    }

    /// The message's keys, in order, and the category, filter and backpack list (sorted ids) they leave; each row named
    /// by the rule it holds to.
    #[test]
    fn set_item_list_filter_0x00729a00() {
        let rows: [(&str, &[i32], ItemFilter, &[u32]); 5] = [
            // 0x00729A1A..0x00729A27: the key is the backpack view's filter; its list holds only what that filter
            // accepts.
            ("the key filters the backpack", &[2], ItemFilter::Armour, &[2]),
            // 0x00729A46..0x00729A53: the same key is the store view's filter, the same filter as the backpack's (one
            // category is read by both lists).
            (
                "the store takes the backpack's filter",
                &[1],
                ItemFilter::Weapons,
                &[1, 3],
            ),
            // SetFilterByKey's lookup (0x004DFE40) inserts a null filter for an unknown key: every item is listed
            // again.
            ("an unknown key lists everything", &[2, 42], ItemFilter::All, &[1, 2, 3]),
            // The filter is set, not combined: the last tab chosen is the one shown.
            ("a key replaces the earlier key", &[1, 2], ItemFilter::Armour, &[2]),
            // 0x00729A63: handled on every path, key 0 among them.
            ("key 0 is handled too", &[1, 0, 42], ItemFilter::All, &[1, 2, 3]),
        ];
        for (rule, keys, filter, ids) in rows {
            let mut t = Tree::default();
            for &key in keys {
                // 0x00729A63: AL = 1 on every path; the message is handled.
                assert!(handle_message_set_item_list_filter_message(&mut t, key), "{rule}");
            }
            assert_eq!(t.category, *keys.last().expect("a key"), "{rule}");
            assert_eq!(ItemFilter::from_key(t.category), filter, "{rule}");
            let mut backpack = listed(armoury(), ItemFilter::from_key(t.category), 0);
            backpack.sort();
            assert_eq!(backpack, ids, "{rule}");
        }
    }

    /// The tree and world after the backpack sort messages of `sorts`, each answered handled (0x00729AB9: AL = 1 on
    /// every path).
    fn sorted(sorts: &[i32]) -> (Tree, World) {
        let (mut t, mut w) = (Tree::default(), World::default());
        for &sort in sorts {
            assert!(handle_message_set_backpack_sort_message(&mut t, &mut w, sort));
        }
        (t, w)
    }

    /// 0x00729A95..0x00729A9B: the value is the party's backpack sort (`CCParty::SetBackpackSort` 0x00630380).
    #[test]
    fn set_backpack_sort_sets_the_partys_backpack_sort() {
        assert_eq!(sorted(&[]).1.party_state().backpack_sort, 0);
        assert_eq!(sorted(&[1]).1.party_state().backpack_sort, 1);
        // Sort 0 is handled as any other (0x00729AB9) and set back.
        assert_eq!(sorted(&[1, 0]).1.party_state().backpack_sort, 0);
    }

    /// 0x00729AAB: the backpack view is rebuilt in the sort just set (1, by name).
    #[test]
    fn set_backpack_sort_rebuilds_the_backpack_in_the_new_sort() {
        let (t, _) = sorted(&[1]);
        assert_eq!(t.sort, 1);
        assert_eq!(listed(named(), ItemFilter::All, t.sort), [3, 1, 2]);
    }

    /// Only the backpack view (+0xC0) is told: the store's view (+0xD0) and its list are left as they were.
    #[test]
    fn set_backpack_sort_leaves_the_stores_list_alone() {
        let (mut t, mut w) = sorted(&[]);
        t.store = Some(StoreView {
            id: 9,
            items: named(),
            ..Default::default()
        });
        handle_message_set_backpack_sort_message(&mut t, &mut w, 1);
        let ids: Vec<u32> = t
            .store
            .as_ref()
            .expect("the store")
            .items
            .iter()
            .map(|i| i.id)
            .collect();
        assert_eq!(ids, [1, 2, 3]);
    }

    /// The sort is set, not combined: the last one given is the party's and the list's.
    #[test]
    fn set_backpack_sort_replaces_the_earlier_sort() {
        let (t, w) = sorted(&[1, 2]);
        assert_eq!((w.party_state().backpack_sort, t.sort), (2, 2));
    }

    /// `CCParty::SetBackpackSort` 0x00630380 hands its argument to the attribute's setter as it is (0x006303AB): a sort
    /// outside 0..=2 is kept unclamped, and the list leaves it in the reversed order as it does newest first.
    #[test]
    fn set_backpack_sort_keeps_any_value_as_given() {
        let (t, w) = sorted(&[7]);
        assert_eq!((w.party_state().backpack_sort, t.sort), (7, 7));
        assert_eq!(listed(named(), ItemFilter::All, t.sort), [3, 2, 1]);
        let (t, w) = sorted(&[7, -1]);
        assert_eq!((w.party_state().backpack_sort, t.sort), (-1, -1));
    }

    /// The tree after the item split's message, from a popup layer up or not; the message is handled (0x0060B9B0: AL =
    /// 1 on every path).
    fn split(popup: bool) -> Tree {
        let mut t = Tree {
            popup,
            ..Default::default()
        };
        assert!(handle_message_show_item_split_dialog_message(&mut t));
        t
    }

    /// 0x0060B973..0x0060B983: the popup layer (Scene 0x1E) is shown when it is not up.
    /// 0x0060B99D..0x0060B9AA: one `PopupLayer.ShowItemSplitDialogFromGame` on the popup layer's movie, no argument.
    /// 0x0060B97A: a popup layer already up is not shown again; it stays up and the movie is still invoked once.
    #[test]
    fn show_item_split_dialog_0x0060b960_brings_the_popup_layer_up_and_invokes_it_once() {
        for up in [false, true] {
            let t = split(up);
            assert!(t.popup, "up before: {up}");
            let [invoke] = t.invokes.as_slice() else {
                panic!("one invoke, up before: {up}")
            };
            assert_eq!(
                (invoke.movie.as_str(), invoke.object.as_str(), invoke.method.as_str()),
                ("popuplayer", "PopupLayer", "ShowItemSplitDialogFromGame")
            );
            assert_eq!(invoke.argument, None);
        }
        // 0x0060B9B0: the message sent again on the same tree, the popup layer now up, is handled again.
        let mut t = split(false);
        assert!(handle_message_show_item_split_dialog_message(&mut t));
    }
}
