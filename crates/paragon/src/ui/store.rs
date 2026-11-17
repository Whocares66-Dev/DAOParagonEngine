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
//! - The close is CloseStoreMessage (0x007EC8B0): every item's trade state cleared (prices read it), the sold and the bought
//!   added again so stacks merge.
//!
//! The screen opens once the conversation whose line asked for it has ended (the plots' GEN_OPEN_STORE is set by a reply's
//! action): `OPENSTORE` (0x0065A8B0) sends OpenStoreMessage, whose handler (0x007EB9D0) sends SetFullScreenGUIMessage("Store"), whose
//! handler (0x0060B260) requests the GUI mode (`SetGameMode(3)`), and `GameModeController::TakeRequest` (0x00640C60) holds a request
//! while a conversation or cutscene runs ([`paragon_core::gui::GameMode::take_request`]: neither is interruptible). The movie's own check of the purse right after its BuyItem (StoreItemEntry plays the error sound when the
//! purse has not changed by then) sees the purse a frame late here, so a purchase sounds as an error.

use crate::conversation::dialogue::talks::Talks;
use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::gui::tree::Screen;

/// The store screen's close (`Store::HandleMessage_CloseStoreMessage` 0x007EC8B0, sent by `GUIStore::Close` 0x00729820): the
/// trade states cleared and what was sold or bought added again to merge; the store let go.
pub(crate) fn close(cx: &mut crate::ui::gui::dispatch::Cx) {
    crate::scripting::with_functions(
        cx.world,
        cx.install,
        cx.cache,
        Some(cx.talks),
        paragon_core::game::store::gui_store_close,
    );
    info!("gui: store closed");
}

/// The store OpenStore asked for, opened once nothing else is up and no conversation or cutscene runs.
pub(crate) fn open(tree: Res<SharedTree>, mut world: ResMut<ScriptWorld>, mut up: Local<bool>) {
    let mut t = tree.0.lock().unwrap();
    if t.front_end != 2 {
        return;
    }
    if t.screen == Screen::Store {
        *up = true;
        return;
    }
    // Just closed: the scene's close hook (`close`) lets the store go with the next frame, and it is not opened again meanwhile.
    if *up {
        *up = false;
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
    t.show_screen(Screen::Store);
    t.category = 0;
    world.0.interface.open_container = None;
    info!("gui: store {store} opened");
}

/// The callback `Store::BuyItem` (0x007ECF00 at 0x007ED14C) sends when the backpack refuses: `Store.FlashFullOverlay` with the text of
/// the move's message, `LocString::GetText`. Nothing writes the message of an `ItemMove` (its constructor 0x007617F0 resets it and
/// `MoveItemToSlot` 0x00762C40 never sets it), and an unset one resolves to no text, so the argument is the empty string.
fn flash_full_overlay() -> paragon_core::gui::tree::Invoke {
    let mut invoke = paragon_core::gui::tree::Invoke::new("store", "Store", "FlashFullOverlay");
    invoke.argument = Some(String::new());
    invoke
}

/// The store screen's messages: a purchase, a sale (`Store::HandleMessage_SellItemMessage` 0x007EC740, the handler of the screen's
/// SellItemMessage), a tab, the item split's box. True where
/// it was one.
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
            // `Store::HandleMessage_BuyItemMessage` 0x007ED340, `HandleMessage_SellItemMessage` 0x007EC740: a count of an
            // item that does not stack changes hands one by one.
            let done = crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                if name == "Store.BuyItem" {
                    paragon_core::game::store::handle_message_buy_item_message(f, store, who, item, count)
                } else {
                    paragon_core::game::store::handle_message_sell_item_message(f, store, who, item, count)
                }
            });
            match done {
                Ok(()) => info!("gui: {name} {item} x{count}"),
                Err(why) => {
                    info!("gui: {name} {item} x{count} refused: {why:?}");
                    // A purchase the backpack refused flashes the store's full overlay (`Store::BuyItem` 0x007ECF00).
                    if why == paragon_core::game::store::Refused::NoRoom && name == "Store.BuyItem" {
                        tree.0.lock().unwrap().invokes.push(flash_full_overlay());
                    }
                }
            }
        }
        // `SetItemListFilterMessage` (GUIStore's handler 0x00729A00): both views (the party's backpack and the store's) take the
        // tab's key as their filter (`FilteredGroupedItemView::SetFilterByKey`); the tree's one category stands for both.
        "GUIStore.SetItemListFilter" => {
            let key = n.first().copied().unwrap_or(0) as i32;
            return handle_message_set_item_list_filter_message(&mut tree.0.lock().unwrap(), key);
        }
        // GUIStore's `SetBackpackSortMessage` handler (0x00729A70): the party's sort (`CCParty::SetBackpackSort` 0x00630380).
        "GUIStore.SetBackpackSort" | "GUIStore.SetSort" => {
            let sort = n.first().copied().unwrap_or(0) as i32;
            return handle_message_set_backpack_sort_message(&mut tree.0.lock().unwrap(), &mut world.0, sort);
        }
        // The item split's box (the store's how-many, a stack's split): written under GUIPopupLayer by the movie that asked.
        "GUI.ShowItemSplitDialog" => {
            return handle_message_show_item_split_dialog_message(&mut tree.0.lock().unwrap());
        }
        _ => return false,
    }
    true
}

/// `GUI::GUIStore::HandleMessage_SetItemListFilterMessage` 0x00729A00: the tab's key (the message's +4) is the filter of
/// both views, the party's backpack (+0xC0) and the store's (+0xD0), by `FilteredGroupedItemView::SetFilterByKey`
/// (0x007FBBD0); the tree's one category stands for both, and both lists are rebuilt from it. Always handled (AL = 1 at
/// 0x00729A63).
pub(crate) fn handle_message_set_item_list_filter_message(t: &mut paragon_core::gui::tree::Tree, key: i32) -> bool {
    t.category = key;
    true
}

/// `GUI::GUIStore::HandleMessage_SetBackpackSortMessage` 0x00729A70: the message's sort (+4) is the party's backpack sort
/// (`CCParty::SetBackpackSort` 0x00630380), and the backpack's view is rebuilt in it (`Refresh` 0x007FB570; the tree's
/// sort is what the list is built by). The store's own view is not touched. Always handled (AL = 1 at 0x00729AB9).
pub(crate) fn handle_message_set_backpack_sort_message(
    t: &mut paragon_core::gui::tree::Tree,
    world: &mut paragon_core::world::World,
    sort: i32,
) -> bool {
    world.party_state.backpack_sort = sort;
    t.sort = sort;
    true
}

/// `GUI::DragonAgeGUISystem::HandleMessage_ShowItemSplitDialogMessage` 0x0060B960: the popup layer up (shown only if it is
/// not), then `PopupLayer.ShowItemSplitDialogFromGame` on its movie. Always handled (AL = 1 at 0x0060B9B0).
pub(crate) fn handle_message_show_item_split_dialog_message(t: &mut paragon_core::gui::tree::Tree) -> bool {
    t.popup = true;
    t.invokes.push(paragon_core::gui::tree::Invoke::new(
        "popuplayer",
        "PopupLayer",
        "ShowItemSplitDialogFromGame",
    ));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Store::BuyItem` 0x007ECF00: the refusal callback carries the (empty) text of the move's message.
    #[test]
    fn the_full_overlay_callback_carries_the_empty_move_text() {
        let invoke = flash_full_overlay();
        assert_eq!(invoke.method, "FlashFullOverlay");
        assert_eq!(invoke.argument.as_deref(), Some(""));
    }

    /// `ItemMove::ItemMove` 0x007617F0 clears the success byte (+0, 0x0076181B): a move that stops at the default, here
    /// `CCCreature::Unequip` and `Equip` of an id that is no item, is answered not done.
    #[test]
    fn a_default_item_move_is_not_done() {
        let mut w = paragon_core::world::World::default();
        let mut f = paragon_core::scripting::commands::Functions::new(&mut w);
        assert!(!paragon_core::game::items::unequip_item(
            &mut f,
            0x7FFF_0001,
            0x7FFF_0000
        ));
        assert!(!paragon_core::game::items::equip_item(
            &mut f,
            0x7FFF_0001,
            0x7FFF_0000,
            255
        ));
        assert!(!paragon_core::game::items::GuiItemMove::default().done);
    }

    /// `ItemMove::ItemMove` 0x007617F0 leaves the moved items empty (+0x20, 0x0076183D) and the merge byte 0 (+0x30,
    /// 0x00761849): a move that stops at the default moves nothing, so the screen gets no click and no full overlay.
    #[test]
    fn a_move_that_stops_at_the_default_moves_nothing() {
        let mut w = paragon_core::world::World::default();
        let mut f = paragon_core::scripting::commands::Functions::new(&mut w);
        let none = paragon_core::game::items::GuiItemMove::default();
        assert_eq!(
            paragon_core::game::items::unequip_item_gui(&mut f, 0x7FFF_0001, 0x7FFF_0000),
            none
        );
        assert_eq!(
            paragon_core::game::items::drop_item_gui(&mut f, 0x7FFF_0001, 0x7FFF_0000),
            none
        );
        assert_eq!(
            paragon_core::game::items::equip_item_gui(&mut f, 0x7FFF_0001, 0x7FFF_0000, 255),
            none
        );
        assert_eq!((none.sound_row, none.flash_full), (None, false));
    }

    use paragon_core::gui::panels::item_list::{ItemFilter, refresh};

    /// Two swords (slot mask 1, the main hand) and a shield (mask 2, the off hand alone).
    fn armoury() -> Vec<paragon_core::gui::tree::ItemView> {
        let with = |id, slots| paragon_core::gui::tree::ItemView {
            id,
            slots,
            ..Default::default()
        };
        vec![with(1, 1), with(2, 2), with(3, 1)]
    }

    /// A list as the screen builds it from the tree's one category (gui.rs, the backpack's and the store's).
    fn listed(t: &paragon_core::gui::tree::Tree) -> Vec<u32> {
        refresh(armoury(), ItemFilter::from_key(t.category), &[], 0, false)
            .iter()
            .map(|i| i.id)
            .collect::<Vec<_>>()
    }

    /// 0x00729A63: AL = 1 on every path; the message is handled.
    #[test]
    fn set_item_list_filter_is_always_handled() {
        let mut t = paragon_core::gui::tree::Tree::default();
        assert!(handle_message_set_item_list_filter_message(&mut t, 1));
        assert!(handle_message_set_item_list_filter_message(&mut t, 0));
        assert!(handle_message_set_item_list_filter_message(&mut t, 42));
    }

    /// 0x00729A1A..0x00729A27: the key is the backpack view's filter; its list holds only what that filter accepts.
    #[test]
    fn set_item_list_filter_filters_the_backpack_by_the_key() {
        let mut t = paragon_core::gui::tree::Tree::default();
        handle_message_set_item_list_filter_message(&mut t, 2);
        assert_eq!(ItemFilter::from_key(t.category), ItemFilter::Armour);
        assert_eq!(listed(&t), [2]);
    }

    /// 0x00729A46..0x00729A53: the same key is the store view's filter, the same filter as the backpack's.
    #[test]
    fn set_item_list_filter_gives_the_store_the_backpacks_filter() {
        let mut t = paragon_core::gui::tree::Tree::default();
        handle_message_set_item_list_filter_message(&mut t, 1);
        // One category is read by both lists: the store's filter is the backpack's.
        assert_eq!(ItemFilter::from_key(t.category), ItemFilter::Weapons);
        let mut ids = listed(&t);
        ids.sort();
        assert_eq!(ids, [1, 3]);
    }

    /// SetFilterByKey's lookup (0x004DFE40) inserts a null filter for an unknown key: every item is listed again.
    #[test]
    fn set_item_list_filter_with_an_unknown_key_lists_everything() {
        let mut t = paragon_core::gui::tree::Tree::default();
        handle_message_set_item_list_filter_message(&mut t, 2);
        handle_message_set_item_list_filter_message(&mut t, 42);
        assert_eq!(ItemFilter::from_key(t.category), ItemFilter::All);
        assert_eq!(listed(&t).len(), 3);
    }

    /// The filter is set, not combined: the last tab chosen is the one shown.
    #[test]
    fn set_item_list_filter_replaces_the_earlier_key() {
        let mut t = paragon_core::gui::tree::Tree::default();
        handle_message_set_item_list_filter_message(&mut t, 1);
        handle_message_set_item_list_filter_message(&mut t, 2);
        assert_eq!(t.category, 2);
        assert_eq!(listed(&t), [2]);
    }

    /// Three items named "b", "c", "a" (ids 1, 2, 3), in the location's order.
    fn named() -> Vec<paragon_core::gui::tree::ItemView> {
        let with = |id, name: &str| paragon_core::gui::tree::ItemView {
            id,
            name: name.into(),
            ..Default::default()
        };
        vec![with(1, "b"), with(2, "c"), with(3, "a")]
    }

    /// The backpack's list as the screen builds it, by the tree's sort.
    fn backpack(t: &paragon_core::gui::tree::Tree) -> Vec<u32> {
        refresh(named(), ItemFilter::All, &[], t.sort, false)
            .iter()
            .map(|i| i.id)
            .collect()
    }

    /// 0x00729AB9: AL = 1 on every path; the message is handled.
    #[test]
    fn set_backpack_sort_is_always_handled() {
        let (mut t, mut w) = (
            paragon_core::gui::tree::Tree::default(),
            paragon_core::world::World::default(),
        );
        assert!(handle_message_set_backpack_sort_message(&mut t, &mut w, 1));
        assert!(handle_message_set_backpack_sort_message(&mut t, &mut w, 0));
    }

    /// 0x00729A95..0x00729A9B: the value is the party's backpack sort (`CCParty::SetBackpackSort` 0x00630380).
    #[test]
    fn set_backpack_sort_sets_the_partys_backpack_sort() {
        let (mut t, mut w) = (
            paragon_core::gui::tree::Tree::default(),
            paragon_core::world::World::default(),
        );
        assert_eq!(w.party_state.backpack_sort, 0);
        handle_message_set_backpack_sort_message(&mut t, &mut w, 1);
        assert_eq!(w.party_state.backpack_sort, 1);
    }

    /// 0x00729AAB: the backpack view is rebuilt in the sort just set (1, by name).
    #[test]
    fn set_backpack_sort_rebuilds_the_backpack_in_the_new_sort() {
        let (mut t, mut w) = (
            paragon_core::gui::tree::Tree::default(),
            paragon_core::world::World::default(),
        );
        handle_message_set_backpack_sort_message(&mut t, &mut w, 1);
        assert_eq!(t.sort, 1);
        assert_eq!(backpack(&t), [3, 1, 2]);
    }

    /// Only the backpack view (+0xC0) is told: the store's view (+0xD0) and its list are left as they were.
    #[test]
    fn set_backpack_sort_leaves_the_stores_list_alone() {
        let (mut t, mut w) = (
            paragon_core::gui::tree::Tree::default(),
            paragon_core::world::World::default(),
        );
        t.store = Some(paragon_core::gui::tree::StoreView {
            id: 9,
            items: named(),
            ..Default::default()
        });
        handle_message_set_backpack_sort_message(&mut t, &mut w, 1);
        let ids: Vec<u32> = t.store.as_ref().unwrap().items.iter().map(|i| i.id).collect();
        assert_eq!(ids, [1, 2, 3]);
    }

    /// The sort is set, not combined: the last one given is the party's and the list's.
    #[test]
    fn set_backpack_sort_replaces_the_earlier_sort() {
        let (mut t, mut w) = (
            paragon_core::gui::tree::Tree::default(),
            paragon_core::world::World::default(),
        );
        handle_message_set_backpack_sort_message(&mut t, &mut w, 1);
        handle_message_set_backpack_sort_message(&mut t, &mut w, 2);
        assert_eq!((w.party_state.backpack_sort, t.sort), (2, 2));
    }

    /// `CCParty::SetBackpackSort` 0x00630380 hands its argument to the attribute's setter as it is (0x006303AB): a sort
    /// outside 0..=2 is kept unclamped, and the list leaves it in the reversed order as it does newest first.
    #[test]
    fn set_backpack_sort_keeps_any_value_as_given() {
        let (mut t, mut w) = (
            paragon_core::gui::tree::Tree::default(),
            paragon_core::world::World::default(),
        );
        handle_message_set_backpack_sort_message(&mut t, &mut w, 7);
        assert_eq!((w.party_state.backpack_sort, t.sort), (7, 7));
        assert_eq!(backpack(&t), [3, 2, 1]);
        handle_message_set_backpack_sort_message(&mut t, &mut w, -1);
        assert_eq!((w.party_state.backpack_sort, t.sort), (-1, -1));
    }

    /// The item split's invokes queued on the tree.
    fn split_invokes(t: &paragon_core::gui::tree::Tree) -> usize {
        t.invokes
            .iter()
            .filter(|i| {
                i.movie == "popuplayer" && i.object == "PopupLayer" && i.method == "ShowItemSplitDialogFromGame"
            })
            .count()
    }

    /// 0x0060B9B0: AL = 1 on every path; the message is handled.
    #[test]
    fn show_item_split_dialog_is_always_handled() {
        let mut t = paragon_core::gui::tree::Tree::default();
        assert!(handle_message_show_item_split_dialog_message(&mut t));
        assert!(handle_message_show_item_split_dialog_message(&mut t));
    }

    /// 0x0060B973..0x0060B983: the popup layer (Scene 0x1E) is shown when it is not up.
    #[test]
    fn show_item_split_dialog_brings_the_popup_layer_up() {
        let mut t = paragon_core::gui::tree::Tree::default();
        assert!(!t.popup);
        handle_message_show_item_split_dialog_message(&mut t);
        assert!(t.popup);
    }

    /// 0x0060B99D..0x0060B9AA: one `PopupLayer.ShowItemSplitDialogFromGame` on the popup layer's movie, no argument.
    #[test]
    fn show_item_split_dialog_invokes_the_popup_layer_once_without_argument() {
        let mut t = paragon_core::gui::tree::Tree::default();
        handle_message_show_item_split_dialog_message(&mut t);
        assert_eq!(t.invokes.len(), 1);
        assert_eq!(split_invokes(&t), 1);
        assert_eq!(t.invokes[0].argument, None);
    }

    /// 0x0060B97A: a popup layer already up is not shown again; it stays up and the movie is still invoked once.
    #[test]
    fn show_item_split_dialog_over_an_up_popup_layer_keeps_it_up_and_invokes_once() {
        let mut t = paragon_core::gui::tree::Tree {
            popup: true,
            ..Default::default()
        };
        handle_message_show_item_split_dialog_message(&mut t);
        assert!(t.popup);
        assert_eq!(split_invokes(&t), 1);
    }
}
