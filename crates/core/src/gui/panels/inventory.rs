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

use crate::gui::tree::Tree;
use crate::gui::views::ItemView;

/// The switch that shows the container's page (+0x22C), which the movie writes 0 as it closes (Container.as:88).
pub(crate) const SHOW_CONTAINER: &str = "GUIInventory.ShowContainer";

impl Tree {
    /// A path below `GUIInventory`.
    pub(crate) fn inventory_path(&self, rest: &[&str]) -> Option<String> {
        let container = self.container.as_ref();
        match rest {
            ["ShowContainer"] => Some(u8::from(container.is_some()).to_string()),
            ["ContainerHasPlotItems"] => Some(u8::from(container.is_some_and(|c| c.has_plot_items)).to_string()),
            ["CanAddItemsToContainer"] => Some(u8::from(container.is_some_and(|c| c.can_add)).to_string()),
            ["ContainerView"] => container.map(|_| String::new()),
            ["PartyBackpackView" | "PartyPlotItemsView"] => Some(String::new()),
            ["PartyBackpackView", n, tail @ ..] => {
                let at = n.parse::<usize>().ok()?;
                let item = self.backpack_items.get(at)?;
                // Only the backpack's view has the creature (GUIInventory +0x1FC, `SetCreatureId` 0x007FBBF0 from the
                // scene's `SelectedGUICharacterChangedMessage` 0x007319E0).
                let instance = self.backpack_instances.get(at).and_then(Option::as_ref);
                match tail {
                    ["AbilityInstance"] => Some(instance.map_or(0, |s| s.ability).to_string()),
                    ["AbilityInstance", field @ ..] => Self::slot(instance?, field),
                    _ => entry(item, tail),
                }
            }
            // The plot items' and the container's views have none: their entries hold a null instance (0x007FBA35).
            [view @ ("PartyPlotItemsView" | "ContainerView"), n, tail @ ..] => {
                let items = if *view == "ContainerView" {
                    &container?.items
                } else {
                    &self.plot_items
                };
                let item = items.get(n.parse::<usize>().ok()?)?;
                match tail {
                    ["AbilityInstance"] => Some("0".into()),
                    _ => entry(item, tail),
                }
            }
            _ => None,
        }
    }

    /// A path below `Container`: the object the loot panel is open on; nothing while none is.
    pub(crate) fn container_path(&self, rest: &[&str]) -> Option<String> {
        let c = self.container.as_ref()?;
        match rest {
            ["ID"] => Some(c.id.to_string()),
            ["Name"] => Some(c.name.clone()),
            ["Tag"] => Some(c.tag.clone()),
            ["Inventory"] => Some(c.items.len().to_string()),
            _ => None,
        }
    }

    /// How many entries an inventory view or the container holds, none for another path.
    pub(crate) fn inventory_count(&self, path: &str) -> Option<usize> {
        match path {
            "GUIInventory.PartyBackpackView" => Some(self.backpack_items.len()),
            "GUIInventory.PartyPlotItemsView" => Some(self.plot_items.len()),
            "Container.Inventory" | "GUIInventory.ContainerView" => {
                Some(self.container.as_ref().map_or(0, |c| c.items.len()))
            }
            _ => None,
        }
    }
}

/// An entry's group size and item (`FilteredGroupedItemView`'s Entry, 0x007F8800: `GroupSize` 1 at least).
fn entry(item: &ItemView, tail: &[&str]) -> Option<String> {
    match tail {
        ["GroupSize"] => Some(item.group_size.max(1).to_string()),
        ["Item", field @ ..] => item.field(field),
        _ => None,
    }
}
