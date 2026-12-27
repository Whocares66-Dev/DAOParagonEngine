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
    backpack_ids: Vec<u32>,
    plot_ids: Vec<u32>,
    backpack: Option<u64>,
    plot: Option<u64>,
    store: Option<(u32, u64)>,
    container: Option<(u32, u64)>,
    upgrade: Option<u64>,
    object_items: Option<u64>,
}

impl InventoryCache {
    pub(super) fn invalidate_localized(&mut self) {
        self.talks_generation = self.talks_generation.wrapping_add(1);
        self.backpack = None;
        self.plot = None;
        self.store = None;
        self.container = None;
        self.upgrade = None;
        self.object_items = None;
    }
}

pub(super) fn hash_item_state(w: &paragon_core::world::World, id: u32, hasher: &mut DefaultHasher) {
    id.hash(hasher);
    w.detailed_stats().hash(hasher);
    let (Some(o), Some(d)) = (w.get(id), w.item(id)) else {
        0u8.hash(hasher);
        return;
    };
    1u8.hash(hasher);
    o.tag.hash(hasher);
    o.resref.hash(hasher);
    o.name.text.hash(hasher);
    o.name.strref.hash(hasher);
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

    // The items with the junk, where the console's movies are up: only they have a tab for it.
    let junk = tree
        .controller
        .console_ui_active()
        .then(|| tree.controller.junk_items.clone());
    let mut refresh_cached = |items: &mut Vec<ItemView>, ids: &[u32], category, sort, previous| {
        let mut hasher = DefaultHasher::new();
        junk.hash(&mut hasher);
        list_fingerprint(w, ids.iter().copied(), hero, category, sort, recipes, talks_gen).hash(&mut hasher);
        let sig = hasher.finish();
        if previous != Some(sig) {
            items.clear();
            items.extend(ids.iter().copied().filter_map(&mut view));
            if let Some(junk) = &junk {
                items.retain_mut(|item| {
                    item.junk = junk.contains(&item.id);
                    ItemFilter::from_key(category).accepts_on_console(item)
                });
            }
            *items = item_list::refresh(
                std::mem::take(items),
                ItemFilter::from_key(category),
                recipes,
                sort,
                false,
            );
        }
        sig
    };

    // Party.BackpackSize and BackpackMaxSize (0x0063AEA8, 0x0063AF2B) exclude the plot and copper locations.
    let inventory_up = tree.container.is_some() || tree.full_screens.base() == Screen::Inventory;
    let show_pack = inventory_up || tree.full_screens.base() == Screen::Store;
    let slots = (show_pack && !fake)
        .then(|| w.party_inventory_lists(&mut cache.backpack_ids, inventory_up.then_some(&mut cache.plot_ids)));
    tree.refresh_inventory_counts(w, slots);
    if fake {
        cache.backpack = None;
        if tree.backpack_items != *FAKE_BACKPACK {
            tree.backpack_items.clone_from(&FAKE_BACKPACK);
        }
    } else if show_pack {
        if !tree.controller.junk_items.is_empty() {
            tree.controller.prune_junk(|id| cache.backpack_ids.contains(&id));
        }
        cache.backpack = Some(refresh_cached(
            &mut tree.backpack_items,
            &cache.backpack_ids,
            tree.category,
            tree.sort,
            cache.backpack,
        ));
    } else {
        cache.backpack = None;
        tree.backpack_items.clear();
    }
    // The inventory's plot location (0x007313A2) has no tab filter and keeps its constructor's sort.
    if inventory_up && !fake {
        let sort = paragon_core::gui::panels::item_order::SORT_BY_TYPE;
        cache.plot = Some(refresh_cached(
            &mut tree.plot_items,
            &cache.plot_ids,
            item_list::ALL_ITEMS_KEY,
            sort,
            cache.plot,
        ));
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
        let previous = cache.store.and_then(|(id, sig)| (id == store).then_some(sig));
        let sig = refresh_cached(&mut shown.items, w.backpack(store), tree.category, 0, previous);
        cache.store = Some((store, sig));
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
        let party_items = w.party_backpack();
        party_items.len().hash(&mut hasher);
        for &item in &party_items {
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
            upgrade.backpack.extend(party_items.into_iter().filter_map(&mut view));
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

    // `ActionPicker.as` reads `Objects.<itemId>.Name` and `Objects.<itemId>.Icon` for the item IDs
    // `ListTacticItems` (`PartyTactics::ListItems` 0x007AF6C0) returns from the party inventory.
    if tree.full_screens.base() == Screen::Tactics && !fake {
        let tactic_item_ids = w.backpack(w.party()).iter().copied().filter(|&id| {
            w.item(id)
                .is_some_and(|d| d.ability != 0 && paragon_core::game::items::can_use::has_item_ability(d.ability))
        });
        let sig = list_fingerprint(w, tactic_item_ids.clone(), hero, 0, 0, recipes, talks_gen);
        if cache.object_items != Some(sig) {
            tree.object_items.clear();
            tree.object_items.extend(tactic_item_ids.filter_map(&mut view));
            cache.object_items = Some(sig);
        }
    } else {
        cache.object_items = None;
        tree.object_items.clear();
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
        inventory_count: 2,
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

#[test]
fn cached_lists_follow_items_sort_screens_and_store_identity() {
    use paragon_core::game::items::ItemData;
    use paragon_core::scripting::commands::names::SET_NAME;
    use paragon_core::scripting::machine::{Machine, Op, Script};
    use paragon_core::scripting::value::Value;
    use paragon_core::world::state::object::ObjectType;
    const COPPER_BASE_ITEM: i32 = 17;
    let install =
        paragon_assets::Index::build(&std::env::temp_dir().join("paragon-inventory-cache"), None, None).unwrap();
    let talks = Talks::from_tables(default());
    let mut cache = InventoryCache::default();
    let mut text = TalkStrings::default();
    let mut names = ItemCache::default();
    let mut update = |tree: &mut Tree, w: &paragon_core::world::World, fake| {
        refresh(tree, w, &install, &talks, &mut text, &mut names, &mut cache, fake);
    };
    let mut w = paragon_core::world::World::default();
    let party = w.party();
    let [a, b, plot] = ["A", "B", "Quest"].map(|tag| w.add(ObjectType::Item, tag, "", party, default()));
    for id in [a, b, plot] {
        let mut data = ItemData::of(&default());
        data.owner = party;
        data.plot = id == plot;
        w.insert_part(id, data);
    }
    w.holdings_mut(party).unwrap().inventory = vec![a, b, plot];
    let mut tree = Tree::default();
    tree.full_screens.show_only(Screen::Inventory);
    tree.sort = 2;
    let ids = |tree: &Tree| tree.backpack_items.iter().map(|i| i.id).collect::<Vec<_>>();
    update(&mut tree, &w, false);
    assert_eq!(ids(&tree), [b, a]);
    assert_eq!(tree.plot_items[0].id, plot);
    // A hit leaves the existing views in place.
    tree.backpack_items[0].name.clear();
    tree.plot_items[0].name.clear();
    update(&mut tree, &w, false);
    assert_eq!(tree.backpack.0, 2);
    assert!(tree.backpack_items[0].name.is_empty() && tree.plot_items[0].name.is_empty());
    w.item_mut(b).unwrap().stack = 3;
    update(&mut tree, &w, false);
    assert_eq!(tree.backpack_items[0].stack, 3);
    tree.sort = paragon_core::gui::panels::item_order::SORT_BY_NAME;
    update(&mut tree, &w, false);
    assert_eq!(ids(&tree), [a, b]);
    update(&mut tree, &w, true);
    assert_eq!(tree.backpack_items, *FAKE_BACKPACK);
    update(&mut tree, &w, false);
    assert_eq!(ids(&tree), [a, b]);
    assert_eq!(tree.plot_items[0].name, "Quest");
    tree.full_screens.pop_all();
    update(&mut tree, &w, false);
    assert!(tree.backpack_items.is_empty() && tree.plot_items.is_empty());
    tree.full_screens.show_only(Screen::Inventory);
    update(&mut tree, &w, false);
    assert_eq!(ids(&tree), [a, b]);
    assert_eq!(tree.plot_items[0].id, plot);

    // EntryNameLess (0x007F8E11) compares the current names even if the items and their tags did not change.
    let rename = vec![
        Op::Const(Value::String("Z".into())),
        Op::Const(Value::Object(a)),
        Op::Action {
            command: SET_NAME,
            args: 2,
        },
        Op::Retn,
    ];
    let script = std::sync::Arc::new(Script::assemble("rename", rename));
    Machine::default()
        .run(&script, &mut paragon_core::scripting::delivery::functions(&mut w))
        .unwrap();
    assert_eq!(w.get(a).unwrap().name.text.as_deref(), Some("Z"));
    update(&mut tree, &w, false);
    assert_eq!(ids(&tree), [b, a]);
    assert_eq!(tree.backpack_items[1].name, "Z");

    tree.full_screens.show_only(Screen::Store);
    let [first, second] = ["first", "second"].map(|tag| w.add(ObjectType::Store, tag, "", w.module(), default()));
    w.interface_mut().store = Some(first);
    update(&mut tree, &w, false);
    // Identical empty inventories, but only the same store can reuse its views.
    tree.store.as_mut().unwrap().items.push(default());
    w.get_mut(first).unwrap().name.text = Some("Renamed".into());
    w.store_mut(first).unwrap().set_markup(120);
    w.store_mut(first).unwrap().set_markdown(75);
    update(&mut tree, &w, false);
    let store = tree.store.as_ref().unwrap();
    assert_eq!(
        (store.name.as_str(), store.markup, store.markdown, store.items.len()),
        ("Renamed", 120, 75, 1)
    );
    w.interface_mut().store = Some(second);
    update(&mut tree, &w, false);
    let store = tree.store.as_ref().unwrap();
    assert_eq!(store.id, second);
    assert!(store.items.is_empty());

    // GUIItemUpgrade (0x00730280) lists only party backpack items, excluding plot items and money.
    let money = w.add(ObjectType::Item, "money", "", party, default());
    w.insert_part(
        money,
        ItemData::of(&paragon_core::game::items::ItemTemplate {
            base_item: COPPER_BASE_ITEM,
            ..default()
        }),
    );
    w.holdings_mut(party).unwrap().inventory.push(money);
    tree.full_screens.show_only(Screen::ItemUpgrade);
    update(&mut tree, &w, false);
    let upgrade = tree.upgrade.as_ref().unwrap();
    let upgrade_ids: Vec<u32> = upgrade.backpack.iter().map(|i| i.id).collect();
    assert_eq!(upgrade_ids, [a, b]);

    // While `Screen::Tactics` is the base screen, `tree.object_items` publishes party inventory items that have an
    // ability (excluding `NO_ITEM_ABILITY` and 0) for `Objects.<itemId>.Name` / `.Icon`, and clears when Tactics closes.
    assert!(tree.object_items.is_empty());
    let potion = w.add(ObjectType::Item, "potion", "", party, default());
    let mut potion_data = ItemData::of(&default());
    potion_data.owner = party;
    potion_data.ability = 9001;
    w.insert_part(potion, potion_data);
    let zero_ability = w.add(ObjectType::Item, "zero_ability", "", party, default());
    let mut zero_data = ItemData::of(&default());
    zero_data.owner = party;
    zero_data.ability = 0;
    w.insert_part(zero_ability, zero_data);
    w.holdings_mut(party).unwrap().inventory.extend([potion, zero_ability]);

    tree.full_screens.show_only(Screen::Tactics);
    update(&mut tree, &w, false);
    assert_eq!(tree.object_items.iter().map(|i| i.id).collect::<Vec<_>>(), vec![potion]);
    assert_eq!(tree.get(&format!("Objects.{potion}.Name")).as_deref(), Some("potion"));
    // Cache hit leaves existing views intact.
    tree.object_items[0].name.clear();
    update(&mut tree, &w, false);
    assert!(tree.object_items[0].name.is_empty());
    // Closing Tactics clears `object_items`.
    tree.full_screens.pop_all();
    update(&mut tree, &w, false);
    assert!(tree.object_items.is_empty());
}
