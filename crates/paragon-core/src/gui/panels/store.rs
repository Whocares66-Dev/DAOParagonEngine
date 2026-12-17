//! The store screen as its movie reads it: the store OpenStore bound as the data tree's root `Store` (its ID, Name,
//! MarkUp and MarkDown, `Store::HandleMessage_OpenStoreMessage` 0x007EB9D0) and the scene's two item views,
//! `GUIStore.StoreView` and `GUIStore.PartyBackpackView` (`GUIStore::OnShow` 0x007296B0: each a
//! `FilteredGroupedItemView`, whose entries are a group size and an item). Nothing answers while no store is up.
//! The screen's tab, sort and item split messages are the tree's handlers here; the trade's are the store's
//! (`crate::game::store::trade`).

use super::item_list::item_entry;
use crate::gui::tree::Tree;
use crate::gui::views::{Invoke, ItemView, StoreView};
use crate::world::World;

/// The popup layer's method that shows the item split (`PopupLayer.ShowItemSplitDialogFromGame`, the string at
/// 0x00B02C68 pushed at 0x0060B9A3).
const SHOW_ITEM_SPLIT_DIALOG_FROM_GAME: &str = "ShowItemSplitDialogFromGame";

/// The two views' paths, which the movie counts (`GetNumMembers`).
pub const STORE_VIEW: &str = "GUIStore.StoreView";
pub const BACKPACK_VIEW: &str = "GUIStore.PartyBackpackView";

/// A path below `Store`: the store's own attributes; the root alone answers its id.
pub fn store_path(store: Option<&StoreView>, rest: &[&str]) -> Option<String> {
    let s = store?;
    match rest {
        [] | ["ID"] => Some(s.id.to_string()),
        ["Name"] => Some(s.name.clone()),
        ["MarkUp"] => Some(s.markup.to_string()),
        ["MarkDown"] => Some(s.markdown.to_string()),
        _ => None,
    }
}

/// A path below `GUIStore`: a view's entry (`GroupSize`, the item's fields; a store's entries hold no ability instance,
/// `FilteredGroupedItemView::Refresh` 0x007FBA35), or a view itself, a list whose own text is empty and which tells its
/// observers when an entry's item, stack or trade mark changes (lists.rs).
pub fn scene_path(store: Option<&StoreView>, backpack: &[ItemView], rest: &[&str]) -> Option<String> {
    let stock = store.map_or(&[][..], |s| &s.items[..]);
    match rest {
        ["StoreView" | "PartyBackpackView"] => Some(String::new()),
        ["StoreView", n, tail @ ..] => item_entry(stock, &[], n, tail),
        ["PartyBackpackView", n, tail @ ..] => item_entry(backpack, &[], n, tail),
        _ => None,
    }
}

/// How many entries a view has, none for another path.
pub fn count(store: Option<&StoreView>, backpack: &[ItemView], path: &str) -> Option<usize> {
    match path {
        STORE_VIEW => Some(store.map_or(0, |s| s.items.len())),
        BACKPACK_VIEW => Some(backpack.len()),
        _ => None,
    }
}

/// The callback `Store::BuyItem` (0x007ECF00 at 0x007ED14C) sends when the backpack refuses: `Store.FlashFullOverlay`
/// with the text of the move's message, `LocString::GetText`. Nothing writes the message of an `ItemMove` (its
/// constructor 0x007617F0 resets it and `MoveItemToSlot` 0x00762C40 never sets it), and an unset one resolves to no
/// text, so the argument is the empty string.
pub fn flash_full_overlay() -> Invoke {
    let mut invoke = Invoke::new("store", "Store", "FlashFullOverlay");
    invoke.argument = Some(String::new());
    invoke
}

/// The store screen's handlers of its messages (`GUI::GUIStore`'s) and the item split's, which the store's how-many
/// asks for.
impl Tree {
    /// `GUI::GUIStore::HandleMessage_SetItemListFilterMessage` 0x00729A00: the tab's key (the message's +4) is the
    /// filter of both views, the party's backpack (+0xC0) and the store's (+0xD0), by
    /// `FilteredGroupedItemView::SetFilterByKey` (0x007FBBD0); the tree's one category stands for both, and both lists
    /// are rebuilt from it. Always handled (AL = 1 at 0x00729A63).
    pub fn handle_message_set_item_list_filter_message(&mut self, key: i32) -> bool {
        self.category = key;
        true
    }

    /// `GUI::GUIStore::HandleMessage_SetBackpackSortMessage` 0x00729A70: the message's sort (+4) is the party's
    /// backpack sort (`CCParty::SetBackpackSort` 0x00630380), and the backpack's view is rebuilt in it (`Refresh`
    /// 0x007FB570; the tree's sort is what the list is built by). The store's own view is not touched. Always handled
    /// (AL = 1 at 0x00729AB9). `GUIInventory`'s handler (0x00731D60) is the same code over the inventory's backpack
    /// view, and comes here too.
    pub fn handle_message_set_backpack_sort_message(&mut self, world: &mut World, sort: i32) -> bool {
        world.party_state_mut().backpack_sort = sort;
        self.sort = sort;
        true
    }

    /// `GUI::DragonAgeGUISystem::HandleMessage_ShowItemSplitDialogMessage` 0x0060B960: the popup layer's scene shown
    /// where it is not (+0xBC tested at 0x0060B973), then `PopupLayer.ShowItemSplitDialogFromGame` on its movie, as the
    /// box's show does (0x0060BB60, [`Tree::show_popup_layer`]). Always handled (AL = 1 at 0x0060B9B0).
    pub fn handle_message_show_item_split_dialog_message(&mut self) -> bool {
        self.show_popup_layer(SHOW_ITEM_SPLIT_DIALOG_FROM_GAME);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::full_screen::Screen;
    use crate::gui::panels::item_list::{ItemFilter, refresh};

    /// `Store::BuyItem` 0x007ECF00: the refusal callback carries the (empty) text of the move's message.
    #[test]
    fn the_full_overlay_callback_carries_the_empty_move_text() {
        let invoke = flash_full_overlay();
        assert_eq!(invoke.method, "FlashFullOverlay");
        assert_eq!(invoke.argument.as_deref(), Some(""));
    }

    /// `ItemMove::ItemMove` 0x007617F0 leaves the moved items empty (+0x20, 0x0076183D) and the merge byte 0 (+0x30,
    /// 0x00761849): a move that stops at the default moves nothing, so the screen gets no click and no full overlay.
    /// The drop of an id that is no item (`GetItemById` answering 0, 0x006A732A) stops there, for an id naming no
    /// object and for an object of another kind alike.
    #[test]
    fn dropping_a_missing_or_non_item_id_reports_no_move_sound_or_overlay() {
        use crate::game::items::{GuiItemMove, drop_item_gui};
        use crate::math::Vec3;
        use crate::world::state::object::ObjectType;
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let placeable = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let mut f = crate::scripting::delivery::functions(&mut w);
        for item in [0x7FFF_0000, placeable] {
            assert_eq!(
                drop_item_gui(&mut f.game, 0x7FFF_0001, item),
                GuiItemMove {
                    done: false,
                    sound_row: None,
                    flash_full: false
                },
                "item {item}"
            );
        }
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
                assert!(t.handle_message_set_item_list_filter_message(key), "{rule}");
            }
            assert_eq!(t.category, *keys.last().expect("a key"), "{rule}");
            assert_eq!(ItemFilter::from_key(t.category), filter, "{rule}");
            let mut backpack = listed(armoury(), ItemFilter::from_key(t.category), 0);
            backpack.sort();
            assert_eq!(backpack, ids, "{rule}");
        }
    }

    /// GUIStore 0x00729A70 updates only the backpack. CCParty::SetBackpackSort
    /// 0x00630380 stores even unknown values, which Refresh 0x007FB570 leaves in reverse order.
    #[test]
    fn backpack_sort_replaces_the_party_and_view_sort_without_reordering_the_store() {
        for (sorts, expected) in [(&[1][..], 1), (&[1, 0], 0), (&[1, 2], 2), (&[7], 7), (&[7, -1], -1)] {
            let mut w = World::default();
            let mut t = Tree {
                store: Some(StoreView {
                    id: 9,
                    items: named(),
                    ..Default::default()
                }),
                ..Default::default()
            };
            for &sort in sorts {
                assert!(t.handle_message_set_backpack_sort_message(&mut w, sort));
            }
            assert_eq!(
                (w.party_state().backpack_sort, t.sort),
                (expected, expected),
                "{sorts:?}"
            );
            if expected == 1 {
                assert_eq!(listed(named(), ItemFilter::All, t.sort), [3, 1, 2]);
            } else if expected != 0 {
                assert_eq!(listed(named(), ItemFilter::All, t.sort), [3, 2, 1]);
            }
            let store = t.store.as_ref().expect("the store");
            assert_eq!(store.items.iter().map(|i| i.id).collect::<Vec<_>>(), [1, 2, 3]);
        }
    }

    /// The tree after the item split's message, from a popup layer up or not; the message is handled (0x0060B9B0: AL =
    /// 1 on every path).
    fn split(popup: bool) -> Tree {
        let mut t = Tree::default();
        if popup {
            t.client_initialize_scenes();
        }
        assert!(t.handle_message_show_item_split_dialog_message());
        t
    }

    /// 0x0060B973..0x0060B983: the popup layer (Scene 0x1E) is shown when it is not up.
    /// 0x0060B99D..0x0060B9AA: one `PopupLayer.ShowItemSplitDialogFromGame` on the popup layer's movie, no argument.
    /// 0x0060B97A: a popup layer already up is not shown again; it stays up and the movie is still invoked once.
    #[test]
    fn show_item_split_dialog_0x0060b960_brings_the_popup_layer_up_and_invokes_it_once() {
        for up in [false, true] {
            let t = split(up);
            assert!(!t.popup && t.up(Screen::PopupLayer), "up before: {up}");
            assert!(!t.any_screen(), "not pushed, up before: {up}");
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
        assert!(t.handle_message_show_item_split_dialog_message());
    }
}
