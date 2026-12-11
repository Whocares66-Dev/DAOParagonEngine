use super::text::{TalkStrings, replace_text};
use crate::conversation::dialogue::talks::Talks;
use bevy::prelude::*;
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::panels::item_list::{self, ItemFilter, NewlyAcquiredShown};
use paragon_core::gui::system::handle_message_show_container_gui_message;
use paragon_core::gui::tree::{ContainerView, ItemView, Tree};
use paragon_data::item_views::{ItemCache, item_view};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::LazyLock;

/// Fingerprints of the last built item lists so idle frames while Inventory, Store, Container, or Upgrade screens
/// are open skip per-frame `ItemView` construction, grouping, and sorting.
#[derive(Default)]
pub(super) struct InventoryCache {
    last_container: Option<u32>,
    talks_generation: u64,
    backpack: Option<u64>,
    plot: Option<u64>,
    store: Option<(u32, u64)>,
    container: Option<(u32, u64)>,
    upgrade: Option<u64>,
}

impl InventoryCache {
    pub(super) fn invalidate_localized(&mut self) {
        self.talks_generation = self.talks_generation.wrapping_add(1);
        self.backpack = None;
        self.plot = None;
        self.store = None;
        self.container = None;
        self.upgrade = None;
    }
}

fn hash_item_state(w: &paragon_core::world::World, id: u32, hasher: &mut DefaultHasher) {
    id.hash(hasher);
    let (Some(o), Some(d)) = (w.get(id), w.item(id)) else {
        0u8.hash(hasher);
        return;
    };
    1u8.hash(hasher);
    o.tag.hash(hasher);
    o.resref.hash(hasher);
    d.base_item.hash(hasher);
    d.variation.hash(hasher);
    d.sub_group.hash(hasher);
    d.material.hash(hasher);
    d.material_progress.hash(hasher);
    d.stack.hash(hasher);
    d.value.hash(hasher);
    d.unique.hash(hasher);
    d.damaged.hash(hasher);
    d.plot.hash(hasher);
    d.store_mark.flag().hash(hasher);
    d.newly_acquired.hash(hasher);
    d.indestructible.hash(hasher);
    d.made.hash(hasher);
    d.ability.hash(hasher);
    d.irremovable.hash(hasher);
    d.props.stacking_group.to_bits().hash(hasher);
    d.props.crafting_recipe.hash(hasher);
    d.props.infinite.hash(hasher);
    d.props.properties.hash(hasher);
    d.props.powers.hash(hasher);
    d.runes.len().hash(hasher);
    for &rune in &d.runes {
        hash_item_state(w, rune, hasher);
    }
}

fn list_fingerprint(
    w: &paragon_core::world::World,
    ids: impl IntoIterator<Item = u32>,
    hero: u32,
    category: i32,
    sort: i32,
    recipes: &[i32],
    talks_generation: u64,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    hero.hash(&mut hasher);
    category.hash(&mut hasher);
    sort.hash(&mut hasher);
    recipes.hash(&mut hasher);
    talks_generation.hash(&mut hasher);
    let mut count = 0usize;
    for id in ids {
        count += 1;
        hash_item_state(w, id, &mut hasher);
    }
    count.hash(&mut hasher);
    hasher.finish()
}

#[expect(clippy::too_many_arguments, reason = "tree refresh sub-pass state")]
pub(super) fn refresh(
    tree: &mut Tree,
    w: &paragon_core::world::World,
    install: &paragon_assets::Index,
    talks: &Talks,
    text: &mut TalkStrings,
    item_names: &mut ItemCache,
    cache: &mut InventoryCache,
    fake: bool,
) {
    let mut view = |id| item_view(w, install, talks, item_names, id);
    let hero = tree.hero;
    let recipes = w.party_recipes();
    let talks_gen = cache.talks_generation;
    refresh_container(tree, w, text, &mut view, &mut cache.container, hero, talks_gen, fake);

    // Party.BackpackSize and BackpackMaxSize (0x0063AEA8, 0x0063AF2B) exclude the plot and copper locations.
    tree.backpack = (
        w.backpack_entries(w.party()),
        usize::try_from(w.max_slots(w.party())).unwrap_or(0),
    );
    let inventory_up = tree.container.is_some() || tree.full_screens.base() == Screen::Inventory;
    if fake {
        cache.backpack = None;
        if tree.backpack_items != *FAKE_BACKPACK {
            tree.backpack_items.clone_from(&FAKE_BACKPACK);
        }
    } else if inventory_up || tree.full_screens.base() == Screen::Store {
        let sig = list_fingerprint(
            w,
            w.party_backpack(),
            hero,
            tree.category,
            tree.sort,
            recipes,
            talks_gen,
        );
        if cache.backpack != Some(sig) {
            // The inventory and store's backpack views use the backpack location alone (0x00731330, 0x007296B0).
            refresh_list(
                &mut tree.backpack_items,
                w.party_backpack(),
                &mut view,
                ItemFilter::from_key(tree.category),
                recipes,
                tree.sort,
            );
            cache.backpack = Some(sig);
        }
    } else {
        cache.backpack = None;
        tree.backpack_items.clear();
    }
    // The inventory's plot location (0x007313A2) has no tab filter and keeps its constructor's sort.
    if inventory_up && !fake {
        let sort = paragon_core::gui::panels::item_order::SORT_BY_TYPE;
        let sig = list_fingerprint(w, w.party_plot_items(), hero, 0, sort, recipes, talks_gen);
        if cache.plot != Some(sig) {
            refresh_list(
                &mut tree.plot_items,
                w.party_plot_items(),
                &mut view,
                ItemFilter::All,
                recipes,
                sort,
            );
            cache.plot = Some(sig);
        }
    } else {
        cache.plot = None;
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
        let sig = list_fingerprint(
            w,
            w.backpack(store).iter().copied(),
            hero,
            tree.category,
            0,
            recipes,
            talks_gen,
        );
        if cache.store != Some((store, sig)) {
            refresh_list(
                &mut shown.items,
                w.backpack(store).iter().copied(),
                &mut view,
                ItemFilter::from_key(tree.category),
                recipes,
                0,
            );
            cache.store = Some((store, sig));
        }
    } else {
        cache.store = None;
        tree.store = None;
    }

    // GUIItemUpgrade::OnShow (0x00730280) fills the backpack and the pool's inactive weapon sets in their own order.
    // Close (0x00730440) empties both lists.
    if tree.up(Screen::ItemUpgrade) {
        let inactive_ids = paragon_core::gui::panels::upgrade::gui_item_upgrade_on_show(w);
        let mut hasher = DefaultHasher::new();
        hero.hash(&mut hasher);
        talks_gen.hash(&mut hasher);
        let party_items = w.backpack(w.party());
        party_items.len().hash(&mut hasher);
        for &item in party_items {
            hash_item_state(w, item, &mut hasher);
        }
        inactive_ids.len().hash(&mut hasher);
        for &(item, owner) in &inactive_ids {
            owner.hash(&mut hasher);
            hash_item_state(w, item, &mut hasher);
        }
        let sig = hasher.finish();
        if cache.upgrade != Some(sig) || tree.upgrade.is_none() {
            let upgrade = tree.upgrade.get_or_insert_with(Default::default);
            upgrade.backpack.clear();
            upgrade
                .backpack
                .extend(party_items.iter().copied().filter_map(&mut view));
            upgrade.inactive.clear();
            upgrade.inactive.extend(
                inactive_ids
                    .into_iter()
                    .filter_map(|(item, owner)| Some((view(item)?, owner))),
            );
            cache.upgrade = Some(sig);
        }
    } else {
        cache.upgrade = None;
        tree.upgrade = None;
    }
    tree.money = if fake {
        50_425
    } else {
        w.holdings(w.party()).map_or(0, |p| p.purse.money)
    };
    if let Some(c) = &tree.container
        && cache.last_container != Some(c.id)
    {
        info!(
            "gui: loot panel: {} {:?}, {} items, {} in the backpack",
            c.tag,
            c.name,
            c.items.len(),
            tree.backpack_items.len()
        );
    }
    cache.last_container = tree.container.as_ref().map(|c| c.id);
}

#[expect(clippy::too_many_arguments, reason = "container view refresh parameters")]
fn refresh_container(
    tree: &mut Tree,
    w: &paragon_core::world::World,
    text: &mut TalkStrings,
    view: &mut impl FnMut(u32) -> Option<ItemView>,
    cached: &mut Option<(u32, u64)>,
    hero: u32,
    talks_generation: u64,
    fake: bool,
) {
    // The loot panel's container and its canAdd: what OpenInventory opened, while it is still there.
    let Some((id, can_add)) = handle_message_show_container_gui_message(w) else {
        *cached = None;
        if fake {
            if tree.container.as_ref() != Some(&*FAKE_CONTAINER) {
                tree.container = Some(FAKE_CONTAINER.clone());
            }
        } else {
            tree.container = None;
        }
        return;
    };

    let recipes = w.party_recipes();
    let sig = list_fingerprint(
        w,
        w.backpack(id).iter().copied(),
        hero,
        i32::from(can_add),
        0,
        recipes,
        talks_generation,
    );
    if *cached == Some((id, sig))
        && let Some(shown) = tree.container.as_mut()
        && shown.id == id
    {
        shown.can_add = can_add;
        if let Some(object) = w.get(id) {
            replace_text(&mut shown.tag, &object.tag);
            replace_text(&mut shown.name, text.resolve(&object.name));
        }
        return;
    }

    let mut held = tree
        .container
        .as_mut()
        .map_or_else(Vec::new, |c| std::mem::take(&mut c.items));
    held.clear();
    held.extend(w.backpack(id).iter().copied().filter_map(view));
    // ContainerHasPlotItems is set at GUIInventory::OnShow (0x00731280) and kept while the same container stays up.
    let has_plot_items = item_list::gui_inventory_on_show(tree.container.as_ref(), id, &held, recipes, false);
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
    shown.items = item_list::refresh(held, ItemFilter::All, recipes, 0, false);
    *cached = Some((id, sig));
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

pub(super) fn newly_acquired(tree: &Tree, w: &paragon_core::world::World, fake: bool) -> Option<Vec<ItemView>> {
    if fake {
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
