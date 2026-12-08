use super::ItemFilter;
use crate::game::crafting::BASE_ITEM_RECIPE;
use crate::gui::panels::item_order::sorted;
use crate::gui::views::{ContainerView, ItemView};

fn item_included(item: &ItemView, filter: ItemFilter, known_recipes: &[i32]) -> bool {
    filter.accepts(item) && !(item.base_item == BASE_ITEM_RECIPE && known_recipes.contains(&item.recipe))
}

/// The entry an item makes is `Entry::Entry(item, count)` (0x007F8800), from the build at 0x007FB8E2; a tab's choice is
/// `SetFilterByKey` (0x007FBBD0) over `SetFilter` (0x007FBBB0), which rebuilds the list. The entries are read back by
/// `GetEntry` (0x007F85C0) and `GetEntryCount` (0x007F89C0), as the data tree's paths `GUIStore.StoreView.<n>.Item` and
/// the movie's list length.
///
/// What `Refresh` makes of a location's items (`items`, in the location's order) for the list's filter and the
/// location's sort mode. `known_recipes` are the party's learnt recipes (its inventory +0x20C list +0x38),
/// `grouping_off` the client option `DisableItemGrouping`. Each item returned stands for its entry: its `group_size` is
/// the entry's `GroupSize`, it shows as newly acquired if any item of its group is (which
/// [`super::NewlyAcquiredShown::write_back`] writes back to the world), and its `instance_key` is the ability and tag of its
/// group's item walked last.
///
/// The steps, as read: collect the items the filter accepts, leaving out a recipe (base item 108) whose `RecipeID` the
/// party knows; walk them from the last to the first, folding an item into the newest entry when its `StackingGroupID`
/// is not 0 and equals the previous entry's and grouping is not off; then sort.
pub fn refresh(
    mut items: Vec<ItemView>,
    filter: ItemFilter,
    known_recipes: &[i32],
    sort: i32,
    grouping_off: bool,
) -> Vec<ItemView> {
    items.retain_mut(|item| {
        item.group_size = 1;
        item_included(item, filter, known_recipes)
    });
    items.reverse();
    if !grouping_off {
        items.dedup_by(|item, newest| {
            let grouped = item.stacking_group != 0 && item.stacking_group == newest.stacking_group;
            if grouped {
                newest.group_size += 1;
                newest.newly_acquired |= item.newly_acquired;
                // The removed item's tag can become the representative's AbilityInstance key.
                newest.instance_key = (item.ability, std::mem::take(&mut item.tag));
            }
            grouped
        });
    }
    for item in items.iter_mut().filter(|item| item.group_size == 1) {
        item.instance_key.0 = item.ability;
        item.instance_key.1.clone_from(&item.tag);
    }
    sorted(items, sort)
}

/// `GUI::GUIInventory::OnShow` (0x00731280): the `ContainerHasPlotItems` byte (+0x23C) as the inventory's show in its
/// container mode (`ShowContainer`, +0x22C) sets it. It is first 0 (0x00731423); then, the container's view (+0x21C)
/// made over its items, the view filtered by key 6 ([`ItemFilter::Plot`], 0x007314F3) and by key 0
/// ([`ItemFilter::All`], 0x00731511), and the byte set to 1 (0x00731544) where the two entry counts (`GetEntryCount`
/// 0x007F89C0) are equal: every entry a plot item, an empty container too. The view is made once a show (its attribute
/// null, 0x00731445; the close 0x007315E0 empties it), so the byte is the show's and holds while the panel is up,
/// whatever is taken from it after: `shown` is the panel as it stands (none before its show), `container` the one it is
/// to show, and a panel already up over that container keeps its byte. `items` are the container's, as [`refresh`]
/// takes them.
///
/// Left of the show: the paperdoll made anew at 270 by 459 (0x007312D5), the party's backpack and plot views
/// (0x00731330, 0x007313A2), the token observers' refreshes (0x005C7CE0), the scene's own show and the paperdoll's
/// refresh and movie (0x00731560-0x007315C6), all of which the app's stage, paperdoll and list systems derive each
/// frame; the container found by its token (0x0073144B), kept here as the interface's open container; and the opening
/// sound (0x007314EE), asked where OpenInventory opens the panel.
pub fn gui_inventory_on_show(
    shown: Option<&ContainerView>,
    container: u32,
    items: &[ItemView],
    known_recipes: &[i32],
    grouping_off: bool,
) -> bool {
    if let Some(up) = shown.filter(|up| up.id == container) {
        return up.has_plot_items;
    }
    // Sorting changes no count. Walk borrowed items with Refresh's filtering and run grouping instead.
    let count = |filter: ItemFilter| {
        let mut last = None;
        items
            .iter()
            .rev()
            .filter(|i| item_included(i, filter, known_recipes))
            .filter(|i| {
                let group = i.stacking_group;
                let new_entry = grouping_off || group == 0 || last != Some(group);
                last = Some(group);
                new_entry
            })
            .count()
    };
    count(ItemFilter::Plot) == count(ItemFilter::All)
}
