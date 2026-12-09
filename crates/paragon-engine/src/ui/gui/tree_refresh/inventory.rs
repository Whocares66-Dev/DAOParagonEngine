use super::text::{TalkStrings, replace_text};
use crate::conversation::dialogue::talks::Talks;
use bevy::prelude::*;
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::panels::item_list::{self, ItemFilter, NewlyAcquiredShown};
use paragon_core::gui::system::handle_message_show_container_gui_message;
use paragon_core::gui::tree::{ContainerView, ItemView, Tree};
use paragon_data::item_views::{ItemCache, item_view};
use std::sync::LazyLock;

pub(super) fn refresh(
    tree: &mut Tree,
    w: &paragon_core::world::World,
    install: &paragon_assets::Index,
    talks: &Talks,
    text: &mut TalkStrings,
    item_names: &mut ItemCache,
    last_container: &mut Option<u32>,
) {
    let fake = fake_loot();
    let mut view = |id| item_view(w, install, talks, item_names, id);
    refresh_container(tree, w, text, &mut view, fake);

    // Party.BackpackSize and BackpackMaxSize (0x0063AEA8, 0x0063AF2B) exclude the plot and copper locations.
    tree.backpack = (
        w.backpack_entries(w.party()),
        usize::try_from(w.max_slots(w.party())).unwrap_or(0),
    );
    let inventory_up = tree.container.is_some() || tree.full_screens.base() == Screen::Inventory;
    if fake {
        if tree.backpack_items != *FAKE_BACKPACK {
            tree.backpack_items.clone_from(&FAKE_BACKPACK);
        }
    } else if inventory_up || tree.full_screens.base() == Screen::Store {
        // The inventory and store's backpack views use the backpack location alone (0x00731330, 0x007296B0).
        refresh_list(
            &mut tree.backpack_items,
            w.party_backpack(),
            &mut view,
            ItemFilter::from_key(tree.category),
            w.party_recipes(),
            tree.sort,
        );
    } else {
        tree.backpack_items.clear();
    }
    // The inventory's plot location (0x007313A2) has no tab filter and keeps its constructor's sort.
    if inventory_up && !fake {
        refresh_list(
            &mut tree.plot_items,
            w.party_plot_items(),
            &mut view,
            ItemFilter::All,
            w.party_recipes(),
            paragon_core::gui::panels::item_order::SORT_BY_TYPE,
        );
    } else {
        tree.plot_items.clear();
    }

    // The store opened by OpenStore has the same tabs and keeps its own sort mode 0.
    if let Some(store) = w.interface().store.filter(|_| tree.up(Screen::Store))
        && let Some(object) = w.get(store)
    {
        let (markup, markdown) = paragon_core::game::store::marks(w, store);
        let shown = tree.store.get_or_insert_with(Default::default);
        shown.id = store;
        replace_text(&mut shown.name, text.resolve(&object.name));
        shown.markup = markup;
        shown.markdown = markdown;
        refresh_list(
            &mut shown.items,
            w.backpack(store).iter().copied(),
            &mut view,
            ItemFilter::from_key(tree.category),
            w.party_recipes(),
            0,
        );
    } else {
        tree.store = None;
    }

    // GUIItemUpgrade::OnShow (0x00730280) fills the backpack and the pool's inactive weapon sets in their own order.
    // Close (0x00730440) empties both lists.
    if tree.up(Screen::ItemUpgrade) {
        let upgrade = tree.upgrade.get_or_insert_with(Default::default);
        upgrade.backpack.clear();
        upgrade
            .backpack
            .extend(w.backpack(w.party()).iter().copied().filter_map(&mut view));
        upgrade.inactive.clear();
        upgrade.inactive.extend(
            paragon_core::gui::panels::upgrade::gui_item_upgrade_on_show(w)
                .into_iter()
                .filter_map(|(item, owner)| Some((view(item)?, owner))),
        );
    } else {
        tree.upgrade = None;
    }
    tree.money = if fake {
        50_425
    } else {
        w.holdings(w.party()).map_or(0, |p| p.purse.money)
    };
    if let Some(c) = &tree.container
        && *last_container != Some(c.id)
    {
        info!(
            "gui: loot panel: {} {:?}, {} items, {} in the backpack",
            c.tag,
            c.name,
            c.items.len(),
            tree.backpack_items.len()
        );
    }
    *last_container = tree.container.as_ref().map(|c| c.id);
}

fn refresh_container(
    tree: &mut Tree,
    w: &paragon_core::world::World,
    text: &mut TalkStrings,
    view: &mut impl FnMut(u32) -> Option<ItemView>,
    fake: bool,
) {
    // The loot panel's container and its canAdd: what OpenInventory opened, while it is still there.
    let Some((id, can_add)) = handle_message_show_container_gui_message(w) else {
        if fake {
            if tree.container.as_ref() != Some(&*FAKE_CONTAINER) {
                tree.container = Some(FAKE_CONTAINER.clone());
            }
        } else {
            tree.container = None;
        }
        return;
    };

    let mut held = tree
        .container
        .as_mut()
        .map_or_else(Vec::new, |c| std::mem::take(&mut c.items));
    held.clear();
    held.extend(w.backpack(id).iter().copied().filter_map(view));
    // ContainerHasPlotItems is set at GUIInventory::OnShow (0x00731280) and kept while the same container stays up.
    let has_plot_items = item_list::gui_inventory_on_show(tree.container.as_ref(), id, &held, w.party_recipes(), false);
    let shown = tree.container.get_or_insert_with(ContainerView::default);
    shown.id = id;
    shown.can_add = can_add;
    shown.has_plot_items = has_plot_items;
    if let Some(object) = w.get(id) {
        replace_text(&mut shown.tag, &object.tag);
        replace_text(&mut shown.name, text.resolve(&object.name));
    } else {
        shown.tag.clear();
        shown.name.clear();
    }
    // ContainerView is a FilteredGroupedItemView (+0x21C), with its own location's sort 0 and no tab filter.
    shown.items = item_list::refresh(held, ItemFilter::All, w.party_recipes(), 0, false);
}

fn refresh_list(
    items: &mut Vec<ItemView>,
    ids: impl IntoIterator<Item = u32>,
    view: &mut impl FnMut(u32) -> Option<ItemView>,
    filter: ItemFilter,
    recipes: &[i32],
    sort: i32,
) {
    items.clear();
    items.extend(ids.into_iter().filter_map(view));
    *items = item_list::refresh(std::mem::take(items), filter, recipes, sort, false);
}

static FAKE_CONTAINER: LazyLock<ContainerView> = LazyLock::new(|| {
    let item = |id, name: &str, icon: &str| ItemView {
        id,
        tag: name.to_owned(),
        name: name.to_owned(),
        icon: icon.to_owned(),
        base_item: 29,
        stack: 1,
        ability: paragon_core::game::items::can_use::NO_ITEM_ABILITY,
        ..Default::default()
    };
    ContainerView {
        id: 1,
        tag: "chest".into(),
        name: "Chest".into(),
        items: vec![item(10, "Shaper's Amulet", "ico_amulet"), item(11, "Belt", "ico_belt")],
        can_add: true,
        has_plot_items: false,
    }
});

static FAKE_BACKPACK: LazyLock<Vec<ItemView>> = LazyLock::new(|| {
    (0..9)
        .map(|i| ItemView {
            id: 100 + i,
            name: format!("Item {i}"),
            icon: "ico_amulet".into(),
            base_item: 29,
            stack: 1,
            ability: paragon_core::game::items::can_use::NO_ITEM_ABILITY,
            ..Default::default()
        })
        .collect()
});

pub(super) fn newly_acquired(tree: &Tree, w: &paragon_core::world::World) -> Option<Vec<ItemView>> {
    if fake_loot() {
        return None;
    }

    // `Refresh`'s write back (0x007FB8CF): an entry newly acquired through an item folded into it makes its own item
    // so.
    let marked: Vec<ItemView> = tree
        .backpack_items
        .iter()
        .chain(&tree.plot_items)
        .chain(tree.container.iter().flat_map(|c| &c.items))
        .chain(tree.store.iter().flat_map(|s| &s.items))
        .filter(|e| e.newly_acquired && w.item(e.id).is_some_and(|i| !i.newly_acquired))
        .map(|entry| ItemView {
            id: entry.id,
            newly_acquired: true,
            ..Default::default()
        })
        .collect();

    (!marked.is_empty()).then_some(marked)
}

/// `Refresh`'s write-back (0x007FB8CF, core's [`NewlyAcquiredShown`]): the items [`super::refresh_tree`] showed newly acquired
/// made so in the world, right after the refresh that read them. A frame with none leaves the world unchanged.
pub(in crate::ui::gui) fn write_back_newly_acquired(
    shown: Option<ResMut<NewlyAcquiredShown>>,
    objects: Option<Res<paragon_core::world::state::object_table::Objects>>,
    mut items: Query<&mut paragon_core::game::items::ItemData>,
) {
    let (Some(mut shown), Some(objects)) = (shown, objects) else {
        return;
    };
    if shown.0.is_empty() {
        return;
    }
    for entry in shown.0.drain(..).filter(|entry| entry.newly_acquired) {
        if let Some(entity) = objects.entity(entry.id)
            && let Ok(item) = items.get_mut(entity)
        {
            item.map_unchanged(|item| &mut item.newly_acquired).set_if_neq(true);
        }
    }
}

/// PARAGON_GUI_FAKE_LOOT, read once.
fn fake_loot() -> bool {
    static FAKE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FAKE.get_or_init(|| std::env::var_os("PARAGON_GUI_FAKE_LOOT").is_some())
}
