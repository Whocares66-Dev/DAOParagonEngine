//! The inventory and store screens' item lists, as `FilteredGroupedItemView::Refresh` (0x007FB570) makes them: the
//! filter the tab chose, the recipes the party already knows left out, equal items folded into one entry with a count,
//! and the location's sort (item_order.rs). Read in DAOLib dev/GUI.md (gui-34/35) and checked in the exe's
//! decompilation.

mod filter;
mod refresh;

pub use filter::{ALL_ITEMS_KEY, ItemFilter};
pub use refresh::{gui_inventory_on_show, refresh};

use super::openers::index;
use crate::gui::views::{ItemView, Slot};
use crate::world::World;

/// One entry of an inventory or store item view (`GroupSize`, `AbilityInstance`, `Item.*`).
pub(super) fn item_entry(items: &[ItemView], instances: &[Option<Slot>], n: &str, tail: &[&str]) -> Option<String> {
    let at = index(n)?;
    let item = items.get(at)?;
    let instance = instances.get(at).and_then(Option::as_ref);
    match tail {
        ["AbilityInstance"] => Some(instance.map_or(0, |s| s.ability).to_string()),
        ["AbilityInstance", field @ ..] => crate::gui::tree::Tree::slot(instance?, field),
        ["GroupSize"] => Some(item.group_size.max(1).to_string()),
        ["Item", field @ ..] => item.field(field),
        _ => None,
    }
}

/// The entries a refresh of the interface's lists showed newly acquired whose world items are not, kept from the
/// refresh, which only reads the world, to [`write_back`](Self::write_back), which makes `Refresh`'s write (0x007FB8CF)
/// right after it in the same frame.
#[derive(bevy_ecs::resource::Resource, Debug, Default)]
pub struct NewlyAcquiredShown(pub Vec<ItemView>);

impl NewlyAcquiredShown {
    /// What `Refresh` (0x007FB570) writes back to the items: an item folded into an entry that is newly acquired (item
    /// +0x620, 0x007FB842) makes the entry's own item newly acquired (`GetItemById` of the entry's `Item`, its +0x620
    /// set to 1, 0x007FB8CF), so the flag is the world item's, which the save keeps and `ClearNewlyAcquiredFlag`
    /// clears. The entries kept are [`refresh()`]'s, whose `newly_acquired` is already that, and are let go; one whose
    /// item is gone is skipped (0x007FB8BC).
    pub fn write_back(&mut self, world: &mut World) {
        for e in std::mem::take(&mut self.0).iter().filter(|e| e.newly_acquired) {
            if let Some(i) = world.item_mut(e.id)
                && !i.newly_acquired
            {
                i.newly_acquired = true;
            }
        }
    }
}

#[cfg(test)]
mod tests;
