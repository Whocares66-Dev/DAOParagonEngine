//! The store screen as its movie reads it: the store OpenStore bound as the data tree's root `Store` (its ID, Name,
//! MarkUp and MarkDown, `Store::HandleMessage_OpenStoreMessage` 0x007EB9D0) and the scene's two item views,
//! `GUIStore.StoreView` and `GUIStore.PartyBackpackView` (`GUIStore::OnShow` 0x007296B0: each a
//! `FilteredGroupedItemView`, whose entries are a group size and an item). Nothing answers while no store is up.

use crate::gui::views::{ItemView, StoreView};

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
/// `FilteredGroupedItemView::Refresh` 0x007FBA35), or a view itself, whose text changes whenever an entry's item, stack
/// or trade mark does, so that the movie watching it is told the list was rebuilt.
pub fn scene_path(store: Option<&StoreView>, backpack: &[ItemView], rest: &[&str]) -> Option<String> {
    let stock = store.map_or(&[][..], |s| &s.items[..]);
    match rest {
        ["StoreView"] => Some(list_text(stock)),
        ["PartyBackpackView"] => Some(list_text(backpack)),
        ["StoreView", n, tail @ ..] => entry(stock, n, tail),
        ["PartyBackpackView", n, tail @ ..] => entry(backpack, n, tail),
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

/// A view's text: each entry's item, stack and trade mark.
fn list_text(items: &[ItemView]) -> String {
    items
        .iter()
        .map(|i| format!("{}x{}s{}", i.id, i.stack, i.store_flag))
        .collect::<Vec<_>>()
        .join(",")
}

/// One entry of a view, by its index.
fn entry(items: &[ItemView], n: &str, tail: &[&str]) -> Option<String> {
    let item = items.get(n.parse::<usize>().ok()?)?;
    match tail {
        ["GroupSize"] => Some(item.group_size.max(1).to_string()),
        ["AbilityInstance"] => Some("0".into()),
        ["Item", field @ ..] => item.field(field),
        _ => None,
    }
}
