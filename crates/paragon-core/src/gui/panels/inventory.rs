//! The inventory as its movie reads it: the scene's root `GUIInventory` and the root `Container` filed for the loot
//! panel's object.
//!
//! `GUIInventory` (scene 8, 0x25C bytes) has six members: its three item views, `PartyBackpackView`,
//! `PartyPlotItemsView` and `ContainerView` (`FilteredGroupedItemView` pointers, +0x1FC, +0x20C, +0x21C), whose entries
//! are a group size, an ability instance and an item; and the bools `ShowContainer`, `ContainerHasPlotItems` and
//! `CanAddItemsToContainer` (+0x22C, +0x23C, +0x24C), which `HandleMessage_ShowInventoryGUIMessage` (0x0060C530) and
//! the scene's show (0x00731280) set. `Container` is the object the panel is open on, filed by name in the same handler
//! (`TokenManager::RegisterToken`). A view's own text is empty (a list attribute's, lists.rs); its entries change as
//! the view is built again (`FilteredGroupedItemView::Refresh` 0x007FB570), which tells its observers.

use super::item_list::item_entry;
use super::openers::flag;
use crate::gui::tree::Tree;

/// The switch that shows the container's page (+0x22C), which the movie writes 0 as it closes (Container.as:88).
pub(crate) const SHOW_CONTAINER: &str = "GUIInventory.ShowContainer";

impl Tree {
    /// inventory.gfx's TakeAllItems reads the capacity and repository count immediately after
    /// AcquireAllItems to decide whether to close. The regular refresh already counted the slots.
    pub fn refresh_inventory_counts(&mut self, world: &crate::world::World, slots: Option<usize>) {
        let party = world.party();
        self.backpack = (
            slots.unwrap_or_else(|| world.backpack_entries(party)),
            usize::try_from(world.max_slots(party)).unwrap_or(0),
        );
        if let Some(container) = &mut self.container
            && world.interface().open_container == Some(container.id)
        {
            container.inventory_count = world.backpack(container.id).len();
        }
    }

    /// `GUI.ShowInventoryGUI 1`, the console loot window's Inventory button (Container.as's `OpenInventory`): the
    /// inventory stands over the window, which stays open under it and has the pad back once it is popped (its
    /// `DoAction` listens only while no page of the Book is up, and it has a `RegisterForGamepadEvents`). A container
    /// that takes items is what the inventory's A button then puts them in (`PlayerItemList`'s `DoubleClickAction`,
    /// `Container.AcquireItem`), the way to fill the storage chest; over any other it is the plain inventory, whose
    /// items are worn and used (inferred). Answers whether there was a loot window to stand over.
    pub fn show_inventory_over_loot(&mut self) -> bool {
        let over = self.controller.console_ui_active() && self.loot_window_up();
        if over {
            self.inventory_over = self.container.as_ref().map(|c| c.id);
        }
        over
    }

    /// Whether the inventory stands over the open container's loot window, on the console's interface.
    pub fn inventory_over_loot(&self) -> bool {
        self.controller.console_ui_active()
            && self
                .container
                .as_ref()
                .is_some_and(|c| self.inventory_over == Some(c.id))
    }

    /// Whether the open container's own page is the one up: the console's loot window (`gp_container.gfx`), or the
    /// PC inventory's container mode.
    pub fn loot_window_up(&self) -> bool {
        self.container.is_some() && !self.inventory_over_loot()
    }

    /// A path below `GUIInventory`.
    pub(crate) fn inventory_path(&self, rest: &[&str]) -> Option<String> {
        let container = self.container.as_ref();
        match rest {
            ["ShowContainer"] => Some(flag(
                container.is_some_and(|c| c.can_add || !self.inventory_over_loot()),
            )),
            ["Category"] => Some(self.category.to_string()),
            // The inventory over a loot window is there for its own items: the byte, set for an empty container too,
            // would open it on the plot items, which no container takes.
            ["ContainerHasPlotItems"] => Some(flag(
                container.is_some_and(|c| c.has_plot_items) && !self.inventory_over_loot(),
            )),
            ["CanAddItemsToContainer"] => Some(flag(container.is_some_and(|c| c.can_add))),
            // Under `GUIContainer` too, the console's own scene for it (container.gfx).
            ["ContainerView"] => container.map(|_| String::new()),
            ["PartyBackpackView" | "PartyPlotItemsView"] => Some(String::new()),
            // Only the backpack has a creature (GUIInventory +0x1FC, SetCreatureId 0x007FBBF0 from 0x007319E0).
            ["PartyBackpackView", n, tail @ ..] => item_entry(&self.backpack_items, &self.backpack_instances, n, tail),
            ["PartyPlotItemsView", n, tail @ ..] => item_entry(&self.plot_items, &[], n, tail),
            ["ContainerView", n, tail @ ..] => item_entry(&container?.items, &[], n, tail),
            _ => None,
        }
    }

    /// `GUI::GUIInventory::HandleMessage_SetItemListFilterMessage` (0x00731B10): sets the backpack view's filter by
    /// the tab's key (`FilteredGroupedItemView::SetFilterByKey` 0x007FBBD0, which notifies its observers) and keeps
    /// the active filter key on the screen (`+0x1F4`). Always handled (`return true`).
    pub fn handle_message_inventory_set_item_list_filter_message(&mut self, key: i32) -> bool {
        self.category = key;
        true
    }

    /// A path below `Container`: the object the loot panel is open on; nothing while none is.
    pub(crate) fn container_path(&self, rest: &[&str]) -> Option<String> {
        let c = self.container.as_ref()?;
        match rest {
            ["ID"] => Some(c.id.to_string()),
            ["Name"] => Some(c.name.clone()),
            ["Tag"] => Some(c.tag.clone()),
            ["Inventory"] => Some(c.inventory_count.to_string()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::panels::item_list::ItemFilter;

    #[test]
    fn set_item_list_filter_0x00731b10() {
        let mut t = Tree::default();
        for (key, filter) in [
            (1, ItemFilter::Weapons),
            (2, ItemFilter::Armour),
            (0, ItemFilter::All),
            (42, ItemFilter::All),
        ] {
            assert!(t.handle_message_inventory_set_item_list_filter_message(key));
            assert_eq!(t.category, key);
            assert_eq!(ItemFilter::from_key(t.category), filter);
        }
    }
}
