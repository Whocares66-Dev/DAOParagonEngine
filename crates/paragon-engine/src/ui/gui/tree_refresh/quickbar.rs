use super::inventory::hash_item_state;
use crate::conversation::dialogue::talks::Talks;
use crate::scripting::{install_data::InstallData, rules};
use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::gui::tree::{Slot, Tree};
use paragon_data::item_views::{ItemCache, gone_item_view, item_view};
use paragon_data::tables::{Cell, Tables};
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

/// Fingerprints of quickbar and inventory-instance item views so idle frames skip per-frame
/// `ItemView` construction (strings, properties, and socketed runes).
#[derive(Default)]
pub(super) struct QuickbarCache {
    generation: u64,
    slots: Vec<Option<u64>>,
    backpack: Vec<Option<u64>>,
}

impl QuickbarCache {
    pub(super) fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.slots.clear();
        self.backpack.clear();
    }
}

fn live_item_fingerprint(w: &paragon_core::world::World, id: u32, generation: u64) -> u64 {
    let mut hasher = DefaultHasher::new();
    1u8.hash(&mut hasher);
    generation.hash(&mut hasher);
    hash_item_state(w, id, &mut hasher);
    hasher.finish()
}

fn gone_item_fingerprint(id: u32, tag: &str, template: &str, generation: u64) -> u64 {
    let mut hasher = DefaultHasher::new();
    2u8.hash(&mut hasher);
    generation.hash(&mut hasher);
    id.hash(&mut hasher);
    tag.hash(&mut hasher);
    template.hash(&mut hasher);
    hasher.finish()
}

/// The party's per-frame quickbar step (`CCParty::UpdateMemberGuiStats` 0x0062FD60, from the explore, combat, GUI and
/// creation modes' updates): `paragon_core::gui::quickbar::update_quickbars`, one slot of each member's bar asked
/// `CanUseAbility` and the reasons published once a bar's cycle ends (0x0071D4A0), before the tree reads them. The
/// interface's selected character, which the step also refreshes, is the screens' creature (the tree's), handed to the
/// world first: each `SetSelectedChar` (0x0060C830) the tree took since the last frame, in order
/// (`paragon_core::gui::quickbar::set_selected_char`), then the one it holds.
pub(in crate::ui::gui) fn quickbars_update(
    tree: Option<Res<SharedTree>>,
    party: Option<Res<paragon_core::game::party::PartyData>>,
    interface: Option<ResMut<paragon_core::gui::Interface>>,
    mode: Option<Res<paragon_core::game_modes::game_mode_controller::GameModeController>>,
    scripts: Option<rules::ScriptResources>,
    mut commands: Commands,
) {
    use paragon_core::gui::GameMode;

    let (Some(tree), Some(party), Some(interface), Some(mode)) = (tree, party, interface, mode) else {
        return;
    };
    if scripts.is_none() {
        return;
    }
    let (asks, selected) = {
        let mut t = tree.lock();
        let asks = if t.selected_asks.is_empty() {
            Vec::new()
        } else {
            std::mem::take(&mut t.selected_asks)
        };
        (asks, t.selected_char)
    };
    let selected = selected.unwrap_or_else(|| paragon_core::game::party::selection::controlled(&party));
    let run_update = matches!(
        mode.mode(),
        GameMode::Explore | GameMode::Combat | GameMode::Gui | GameMode::CharGen
    ) && (!party.membership.active().is_empty() || !party.membership.pool().is_empty());
    if asks.is_empty() {
        interface
            .map_unchanged(|interface| &mut interface.selected_char)
            .set_if_neq(Some(selected));
        if run_update {
            commands.queue(|world: &mut World| {
                rules::with_game(world, |f| paragon_core::gui::quickbar::update_quickbars(&mut f.game));
            });
        }
    } else {
        commands.queue(move |world: &mut World| {
            rules::with_game(world, |f| {
                for creature in asks {
                    paragon_core::gui::quickbar::set_selected_char(&mut f.game, creature);
                }
                if f.game.world.interface().selected_char != Some(selected) {
                    f.game.world.interface_mut().selected_char = Some(selected);
                }
                if run_update {
                    paragon_core::gui::quickbar::update_quickbars(&mut f.game);
                }
            });
        });
    }
}

pub(super) fn refresh(
    tree: &mut Tree,
    w: &paragon_core::world::World,
    install: &paragon_assets::Index,
    talks: &Talks,
    selected_id: u32,
    (cache, item_names, quickbar_cache): (&mut HashMap<i32, Slot>, &mut ItemCache, &mut QuickbarCache),
    pressed: Option<usize>,
) {
    // The selected creature's quickbar (`SetSelectedChar` 0x0060C830 rebuilds it, 0x0071D4A0; the controlled one but
    // for the screens' arrows): its current bar's slots, as the party data's QuickSlots list is rebuilt from the bar
    // (0x0062E680: entry n of the list is the current bar's slot n, none for an empty one; read for #196), each slot's
    // ability row read once. An item slot shows its item (0x0062D760: SourceItem, its tag, name and template, and the
    // item's own icon in place of the ability's).
    let quickbar = w.interface().quickbars.get(&selected_id);
    let creature = w.creature(selected_id);
    let cooldowns = w
        .abilities(selected_id)
        .map(paragon_core::game::abilities::held::Abilities::cooldowns);
    let cooling = |ability, tag: &str| cooldowns.map_or(0.0, |timers| timers.fraction(ability, tag));

    let slot_count = paragon_core::gui::quickbar::QUICKSLOTS as usize;
    tree.slots.resize_with(slot_count, Slot::default);
    quickbar_cache.slots.resize(slot_count, None);
    let generation = quickbar_cache.generation;
    let range = pressed.map_or(0..tree.slots.len(), |i| i..i + 1);
    for n in range {
        let Some(slot) = tree.slots.get_mut(n) else { continue };
        let cached_sig = &mut quickbar_cache.slots[n];
        let record = quickbar.and_then(|bar| bar.slots.get(&(bar.current, n as i32)));
        let tag = record.map_or("", |record| record.tag.as_str());
        if let Some(record) = record.filter(|record| record.ability != 0) {
            let item = record.item(w, selected_id);
            if w.get(item).is_some() && w.item(item).is_some() {
                let sig = live_item_fingerprint(w, item, generation);
                if *cached_sig != Some(sig) || slot.source.as_ref().is_none_or(|v| v.id != item) {
                    slot.source = item_view(w, install, talks, item_names, item);
                    *cached_sig = Some(sig);
                }
            } else if record.is_item() {
                // A gone item retains its template's icon and name and is shown with a stack of 0 (0x0062D760).
                let sig = gone_item_fingerprint(item, &record.tag, &record.template, generation);
                if *cached_sig != Some(sig) || slot.source.as_ref().is_none_or(|v| v.id != item) {
                    slot.source = Some(gone_item_view(install, talks, item_names, item, record));
                    *cached_sig = Some(sig);
                }
            } else {
                slot.source = None;
                *cached_sig = None;
            }
            let template = w
                .get(item)
                .map(|o| o.resref.as_str())
                .or_else(|| record.is_item().then_some(record.template.as_str()))
                .unwrap_or_default();
            let ability = record.ability;
            let base = cache
                .entry(ability)
                .or_insert_with(|| ability_slot(install, talks, ability));
            refresh_slot_metadata(slot, base, template);
        } else {
            if slot.ability != 0 {
                *slot = Slot::default();
            }
            *cached_sig = None;
        }
        // Even an empty slot reads the cooldown for ability 0 and its record's error, where it has a record.
        let active = slot.ability != 0;
        slot.cooling = cooling(slot.ability, tag);
        slot.pending = active && quickbar.is_some_and(|bar| bar.pending(slot.ability, tag));
        slot.error = quickbar
            .zip(record)
            .map_or(-1, |(bar, record)| bar.error(record.ability, tag));
        slot.unusable = active && slot.error != -1;
        slot.status = creature
            .filter(|_| active)
            .map_or(0, |c| c.ability_status(slot.ability));
    }

    if pressed.is_some() {
        return;
    }
    let data = InstallData::new(install, Some(talks));
    // GUIInventory's entries resolve their ability instances by ability and tag (0x007FB9CB, 0x00719A70).
    tree.backpack_instances.resize_with(tree.backpack_items.len(), || None);
    quickbar_cache.backpack.resize(tree.backpack_items.len(), None);
    for (entry, (instance, cached_sig)) in tree
        .backpack_items
        .iter()
        .zip(tree.backpack_instances.iter_mut().zip(&mut quickbar_cache.backpack))
    {
        let (ability, tag) = (entry.instance_key.0, entry.instance_key.1.as_str());
        let Some(source) =
            paragon_core::game::combat::ability::get_ability_gui_info(w, &data, selected_id, ability, tag)
        else {
            *instance = None;
            *cached_sig = None;
            continue;
        };
        let template = w.get(source).map_or("", |o| o.resref.as_str());
        let base = cache
            .entry(ability)
            .or_insert_with(|| ability_slot(install, talks, ability));
        let slot = instance.get_or_insert_with(|| base.clone());
        if w.get(source).is_some() && w.item(source).is_some() {
            let sig = live_item_fingerprint(w, source, generation);
            if *cached_sig != Some(sig) || slot.source.as_ref().is_none_or(|v| v.id != source) {
                slot.source = item_view(w, install, talks, item_names, source);
                *cached_sig = Some(sig);
            }
        } else {
            slot.source = None;
            *cached_sig = None;
        }
        refresh_slot_metadata(slot, base, template);
        slot.cooling = cooling(ability, tag);
        slot.pending = quickbar.is_some_and(|bar| bar.pending(ability, tag));
        slot.error = quickbar.map_or(-1, |bar| bar.error(ability, tag));
        slot.unusable = slot.error != -1;
        slot.status = creature.map_or(0, |c| c.ability_status(ability));
    }

    // Refresh active console radial sub-wheel slots (cooldowns, usability, and live item stacks).
    for slot in &mut tree.controller.radial_slots {
        if slot.ability == 0 {
            continue;
        }
        let tag = slot.source.as_ref().map_or("", |s| s.tag.as_str()).to_owned();
        if let Some(ref view) = slot.source {
            let live_item = if w.get(view.id).is_some() && w.item(view.id).is_some() {
                Some(view.id)
            } else {
                paragon_core::game::party::item_abilities::instance_of(w, selected_id, slot.ability, &tag)
                    .map(|inst| inst.item)
                    .filter(|&id| w.get(id).is_some() && w.item(id).is_some())
            };
            if let Some(item_id) = live_item {
                let stack_changed = w.item(item_id).is_some_and(|i| i.stack != view.stack);
                if item_id != view.id || stack_changed {
                    slot.source = item_view(w, install, talks, item_names, item_id);
                    if let Some(ref updated) = slot.source {
                        slot.icon.clone_from(&updated.icon);
                    }
                }
            } else if view.stack != 0
                && let Some(ref mut v) = slot.source
            {
                v.id = paragon_core::scripting::value::OBJECT_INVALID;
                v.stack = 0;
            }
        }
        let depleted = slot.source.as_ref().is_some_and(|v| v.stack == 0);
        slot.cooling = cooling(slot.ability, &tag);
        slot.pending = !depleted && quickbar.is_some_and(|bar| bar.pending(slot.ability, &tag));
        slot.error = if depleted {
            paragon_core::game::abilities::gate::REASON_NO_ITEM
        } else {
            quickbar.map_or(-1, |bar| bar.error(slot.ability, &tag))
        };
        slot.unusable = slot.error != -1;
        slot.status = creature.map_or(0, |c| c.ability_status(slot.ability));
    }
}

/// Keep each live slot's buffers and copy the worksheet metadata only when its ability changes.
fn refresh_slot_metadata(slot: &mut Slot, base: &Slot, template: &str) {
    if slot.ability != base.ability {
        slot.ability = base.ability;
        slot.name.clone_from(&base.name);
        slot.columns.clone_from(&base.columns);
    }
    let icon = slot.source.as_ref().map_or(&base.icon, |item| &item.icon);
    if slot.icon != *icon {
        slot.icon.clone_from(icon);
    }
    let template = if slot.source.is_some() { template } else { "" };
    if slot.ref_template != template {
        slot.ref_template.clear();
        slot.ref_template.push_str(template);
    }
}

/// Reads the untranslated internal `abi_base.Label` cell for an ability row (empty if absent).
fn abi_base_label(install: &paragon_assets::Index, ability: i32) -> String {
    install
        .worksheet_cell(1, ability, "Label")
        .ok()
        .and_then(|cell| match cell {
            Cell::Text(text) => Some(text),
            Cell::Number(_) => None,
        })
        .unwrap_or_default()
}

/// Builds the dynamic slot list served under `GPRadial.Stats.QuickSlots.12..23` when `radialquickbar.gfx`
/// sends `GUI.RMUpdateAbilitiesMessage <category>`, classified directly from `abi_base.gda` and `bitm_base.gda`.
pub(in crate::ui::gui) fn build_radial_subwheel_slots(
    w: &paragon_core::world::World,
    install: &paragon_assets::Index,
    talks: &Talks,
    selected_id: u32,
    category: i32,
) -> Vec<Slot> {
    use paragon_core::game::abilities::held::AbilityType;
    use paragon_core::gui::controller::{ability_category, consumable_radial_category, radial_page};
    use paragon_core::tables::abi_base;

    if category == radial_page::INNER || category == radial_page::ADVANCED {
        return Vec::new();
    }

    let creature = w.creature(selected_id);
    let quickbar = w.interface().quickbars.get(&selected_id);
    let cooldowns = w
        .abilities(selected_id)
        .map(paragon_core::game::abilities::held::Abilities::cooldowns);
    let cooling = |ability, tag: &str| cooldowns.map_or(0.0, |timers| timers.fraction(ability, tag));
    let data = InstallData::new(install, Some(talks));
    let mut item_names = ItemCache::default();
    let mut slots = Vec::new();

    match category {
        radial_page::ABILITIES | radial_page::MODAL_ABILITIES => {
            let want_use_type = if category == radial_page::MODAL_ABILITIES {
                ability_category::USE_TYPE_MODAL
            } else {
                ability_category::USE_TYPE_ACTIVATED
            };
            let mut seen = std::collections::HashSet::new();
            if let Some(held) = w.abilities(selected_id) {
                for kind in [AbilityType::Talent, AbilityType::Spell, AbilityType::Skill] {
                    for &ability in held.of_type(kind) {
                        if ability <= 0 || !seen.insert(ability) {
                            continue;
                        }
                        if abi_base::use_type(&data, ability) != Some(want_use_type) {
                            continue;
                        }
                        if matches!(
                            abi_base::gui_type(&data, ability),
                            Some(
                                ability_category::GUI_TYPE_HIDDEN
                                    | ability_category::GUI_TYPE_ITEM_ACTIVE_HIDDEN
                                    | ability_category::GUI_TYPE_ITEM_PASSIVE_HIDDEN
                            )
                        ) {
                            continue;
                        }
                        let mut slot = ability_slot(install, talks, ability);
                        slot.cooling = cooling(ability, "");
                        slot.pending = quickbar.is_some_and(|bar| bar.pending(ability, ""));
                        slot.error = quickbar.map_or(-1, |bar| bar.error(ability, ""));
                        slot.unusable = slot.error != -1;
                        slot.status = creature.map_or(0, |c| c.ability_status(ability));
                        slots.push(slot);
                    }
                }
            }
        }
        radial_page::POTIONS | radial_page::TRAPS | radial_page::POISONS | radial_page::PLOT => {
            let mut seen = std::collections::HashSet::new();
            for item_id in w.party_backpack() {
                let (Some(obj), Some(item)) = (w.get(item_id), w.item(item_id)) else {
                    continue;
                };
                if item.ability <= 0 {
                    continue;
                }
                let abi_gui = abi_base::gui_type(&data, item.ability);
                if consumable_radial_category(item.base_item, abi_gui) != Some(category) {
                    continue;
                }
                if !seen.insert((item.ability, obj.tag.to_ascii_lowercase())) {
                    continue;
                }
                let view = item_view(w, install, talks, &mut item_names, item_id);
                let mut slot = ability_slot(install, talks, item.ability);
                if let Some(ref v) = view {
                    slot.icon.clone_from(&v.icon);
                }
                slot.source = view;
                slot.ref_template.clone_from(&obj.resref);
                slot.cooling = cooling(item.ability, &obj.tag);
                slot.pending = quickbar.is_some_and(|bar| bar.pending(item.ability, &obj.tag));
                slot.error = quickbar.map_or(-1, |bar| bar.error(item.ability, &obj.tag));
                slot.unusable = slot.error != -1;
                slot.status = creature.map_or(0, |c| c.ability_status(item.ability));
                slots.push(slot);
            }
        }
        _ => {}
    }

    slots
}

/// Refreshes console radial-wheel availability flags (`GUI.HasAbilities`, `GUI.HasModalAbilities`,
/// `GUI.HasPotions`, `GUI.HasPoisons`, `GUI.HasLitany`, `Party.HealingPotionCount`) directly from live
/// `World` creature abilities and party backpack items via `abi_base.gda` and `bitm_base.gda`.
pub(super) fn refresh_radial_availability(
    tree: &mut Tree,
    w: &paragon_core::world::World,
    install: &paragon_assets::Index,
    talks: &Talks,
    selected_id: u32,
) {
    use paragon_core::game::abilities::held::AbilityType;
    use paragon_core::gui::controller::{
        ability_category, consumable_radial_category, health_poultice_tier, radial_page,
    };
    use paragon_core::tables::abi_base;

    let data = InstallData::new(install, Some(talks));
    let mut has_abilities = false;
    let mut has_modal = false;
    if let Some(held) = w.abilities(selected_id) {
        for kind in [AbilityType::Talent, AbilityType::Spell, AbilityType::Skill] {
            for &ability in held.of_type(kind) {
                if ability <= 0 {
                    continue;
                }
                if matches!(
                    abi_base::gui_type(&data, ability),
                    Some(
                        ability_category::GUI_TYPE_HIDDEN
                            | ability_category::GUI_TYPE_ITEM_ACTIVE_HIDDEN
                            | ability_category::GUI_TYPE_ITEM_PASSIVE_HIDDEN
                    )
                ) {
                    continue;
                }
                match abi_base::use_type(&data, ability) {
                    Some(ability_category::USE_TYPE_ACTIVATED) => has_abilities = true,
                    Some(ability_category::USE_TYPE_MODAL) => has_modal = true,
                    _ => {}
                }
                if has_abilities && has_modal {
                    break;
                }
            }
        }
    }
    let mut has_potions = false;
    let mut has_poisons = false;
    let mut has_litany = false;
    let mut healing_potions = 0i32;
    for item_id in w.party_backpack() {
        let Some(item) = w.item(item_id) else {
            continue;
        };
        if item.ability <= 0 {
            continue;
        }
        let abi_gui = abi_base::gui_type(&data, item.ability);
        match consumable_radial_category(item.base_item, abi_gui) {
            Some(radial_page::POTIONS) => has_potions = true,
            Some(radial_page::POISONS | radial_page::TRAPS) => has_poisons = true,
            Some(radial_page::PLOT) => has_litany = true,
            _ => {}
        }
        let label = if (200_010..=200_013).contains(&item.ability) {
            String::new()
        } else {
            abi_base_label(install, item.ability)
        };
        if health_poultice_tier(item.ability, item.base_item, &label).is_some() {
            has_potions = true;
            healing_potions += item.stack.max(1);
        }
    }
    tree.controller.has_abilities = has_abilities;
    tree.controller.has_modal_abilities = has_modal;
    tree.controller.has_potions = has_potions;
    tree.controller.has_poisons = has_poisons;
    tree.controller.has_litany = has_litany;
    tree.controller.healing_potion_count = healing_potions;
}

/// A quickbar slot of an ability: its abi_base row's name, icon and the columns the movie reads.
pub(in crate::ui::gui) fn ability_slot(install: &paragon_assets::Index, talks: &Talks, ability: i32) -> Slot {
    let raw_use_type = install
        .worksheet_cell(1, ability, "UseType")
        .ok()
        .and_then(|c| c.number());
    let mut columns = crate::ui::gui::ability_columns(install, ability, None);
    if let Some(raw) = raw_use_type {
        columns.insert("UseType", raw as f32);
    }
    // `AbilityTemplate` is the slot's GUI record (`GuiAbilityRecords::Find` 0x0062C730), whose UseType is held to 1
    // to 4.
    let data = crate::scripting::install_data::InstallData::new(install, None);
    if let Some(use_type) = paragon_core::game::combat::gui_ability_record_use_type(&data, ability) {
        columns.insert("UseType", use_type as f32);
    }
    Slot {
        ability,
        name: columns
            .get("NameStrRef")
            .copied()
            .and_then(|n| talks.string(n as u32))
            .unwrap_or_default(),
        icon: install
            .worksheet_cell(1, ability, "Icon")
            .ok()
            .and_then(|cell| match cell {
                Cell::Text(text) => Some(text),
                Cell::Number(_) => None,
            })
            .unwrap_or_default(),
        columns,
        ..Slot::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RebuildMovieQuickSlots (0x0062E680) keeps a spent slot's tag and template.
    /// QuickBarAbilityIcon.OnButtonAction passes SourceItem.ID to PerformAbility.
    #[test]
    fn a_spent_quickslot_never_publishes_another_tags_item_to_the_movie() {
        use paragon_core::game::items::ItemData;
        use paragon_core::game::party::item_abilities::ItemInstance;
        use paragon_core::gui::quickbar::QuickSlot;
        use paragon_core::scripting::value::OBJECT_INVALID;
        use paragon_core::world::state::object::ObjectType;

        let mut w = paragon_core::world::World::default();
        let (hero, party) = (w.hero(), w.party());
        let other = w.add(ObjectType::Item, "b", "book_b", party, default());
        let mut item = ItemData::of(&default());
        item.owner = party;
        item.ability = 200260;
        item.stack = 1;
        w.insert_part(other, item);
        w.holdings_mut(party).unwrap().inventory.push(other);
        let mut slot = QuickSlot::ability(200260);
        slot.tag = "a".into();
        slot.template = "book_a".into();
        w.interface_mut()
            .quickbars
            .entry(hero)
            .or_default()
            .slots
            .insert((0, 0), slot);
        w.party_state_mut().item_abilities.insert(
            hero,
            [("a", OBJECT_INVALID), ("b", other)]
                .map(|(tag, item)| ItemInstance {
                    ability: 200260,
                    tag: tag.into(),
                    item,
                })
                .to_vec(),
        );

        let install =
            paragon_assets::Index::build(&std::env::temp_dir().join("paragon-quickslot-source"), None, None).unwrap();
        let talks = Talks::from_tables(default());
        let mut tree = Tree {
            front_end: 2,
            ..default()
        };
        tree.members.push(default());
        tree.members[0].id = hero;
        let mut cache = HashMap::from([(
            200260,
            Slot {
                ability: 200260,
                ..default()
            },
        )]);
        let mut items = ItemCache::default();
        let mut quickbar_cache = QuickbarCache::default();
        for pressed in [None, Some(0)] {
            refresh(
                &mut tree,
                &w,
                &install,
                &talks,
                hero,
                (&mut cache, &mut items, &mut quickbar_cache),
                pressed,
            );
            let field = |name: &str| tree.get(&format!("GUI.SelectedChar.Stats.QuickSlots.0.{name}"));
            assert_eq!(field("SourceItem.ID"), Some(OBJECT_INVALID.to_string()));
            assert_eq!(field("SourceItemTag").as_deref(), Some("a"));
            assert_eq!(field("RefTemplate").as_deref(), Some("book_a"));
            assert_eq!(field("SourceItem.StackSize").as_deref(), Some("0"));
        }
    }

    #[test]
    fn quickbar_item_view_cache_reuses_unchanged_views_and_rebuilds_on_state_change() {
        use paragon_core::game::items::ItemData;
        use paragon_core::game::party::item_abilities::ItemInstance;
        use paragon_core::gui::quickbar::QuickSlot;
        use paragon_core::world::state::object::ObjectType;

        let mut w = paragon_core::world::World::default();
        let (hero, party) = (w.hero(), w.party());
        let potion = w.add(ObjectType::Item, "potion", "potion_tpl", party, default());
        let mut item = ItemData::of(&default());
        item.owner = party;
        item.ability = 200260;
        item.stack = 2;
        w.insert_part(potion, item);
        w.holdings_mut(party).unwrap().inventory.push(potion);
        let mut slot = QuickSlot::ability(200260);
        slot.tag = "potion".into();
        slot.template = "potion_tpl".into();
        w.interface_mut()
            .quickbars
            .entry(hero)
            .or_default()
            .slots
            .insert((0, 0), slot);
        w.party_state_mut().item_abilities.insert(
            hero,
            vec![ItemInstance {
                ability: 200260,
                tag: "potion".into(),
                item: potion,
            }],
        );

        let install =
            paragon_assets::Index::build(&std::env::temp_dir().join("paragon-quickslot-cache"), None, None).unwrap();
        let talks = Talks::from_tables(default());
        let mut tree = Tree::default();
        let mut cache = HashMap::from([(
            200260,
            Slot {
                ability: 200260,
                ..default()
            },
        )]);
        let mut items = ItemCache::default();
        let mut quickbar_cache = QuickbarCache::default();

        refresh(
            &mut tree,
            &w,
            &install,
            &talks,
            hero,
            (&mut cache, &mut items, &mut quickbar_cache),
            None,
        );
        assert_eq!(tree.slots[0].source.as_ref().unwrap().name, "potion");
        assert_eq!(tree.slots[0].source.as_ref().unwrap().stack, 2);

        // Cache hit leaves the existing ItemView in place without rebuilding.
        tree.slots[0].source.as_mut().unwrap().name.clear();
        refresh(
            &mut tree,
            &w,
            &install,
            &talks,
            hero,
            (&mut cache, &mut items, &mut quickbar_cache),
            None,
        );
        assert!(tree.slots[0].source.as_ref().unwrap().name.is_empty());

        // Changing item stack invalidates the fingerprint and rebuilds the view.
        w.item_mut(potion).unwrap().stack = 5;
        refresh(
            &mut tree,
            &w,
            &install,
            &talks,
            hero,
            (&mut cache, &mut items, &mut quickbar_cache),
            None,
        );
        assert_eq!(tree.slots[0].source.as_ref().unwrap().name, "potion");
        assert_eq!(tree.slots[0].source.as_ref().unwrap().stack, 5);

        // Invalidating the cache (e.g. talk table swap) also rebuilds.
        tree.slots[0].source.as_mut().unwrap().name.clear();
        quickbar_cache.invalidate();
        refresh(
            &mut tree,
            &w,
            &install,
            &talks,
            hero,
            (&mut cache, &mut items, &mut quickbar_cache),
            None,
        );
        assert_eq!(tree.slots[0].source.as_ref().unwrap().name, "potion");
    }

    #[test]
    fn reused_slot_restores_the_ability_icon_and_clears_the_old_item() {
        use paragon_core::gui::tree::ItemView;

        let ability = Slot {
            ability: 42,
            name: "Ability".into(),
            icon: "ability_icon".into(),
            columns: HashMap::from([("UseType", 1.0)]),
            ..Slot::default()
        };
        let mut slot = Slot {
            source: Some(ItemView {
                icon: "item_icon".into(),
                ..ItemView::default()
            }),
            ..Slot::default()
        };
        refresh_slot_metadata(&mut slot, &ability, "item_template");
        assert_eq!(slot.ability, ability.ability);
        assert_eq!(slot.name, ability.name);
        assert_eq!(slot.columns, ability.columns);
        assert_eq!(slot.icon, "item_icon");
        assert_eq!(slot.ref_template, "item_template");
        assert!(slot.source.is_some());

        slot.source = None;
        refresh_slot_metadata(&mut slot, &ability, "");
        assert_eq!(slot.icon, ability.icon);
        assert!(slot.ref_template.is_empty());
        assert!(slot.source.is_none());
    }

    #[test]
    fn worksheet_columns_keep_aliases_precision_and_slot_use_type() {
        use crate::scripting::install_data::test_table;
        use paragon_formats::gda::Cell::{Float, Int, Text};
        let install =
            paragon_assets::Index::build(&std::env::temp_dir().join("paragon-ability-columns"), None, None).unwrap();
        install.add_virtual_file(
            "test",
            "m2da_base.gda",
            test_table(
                &["ID", "Worksheet"],
                &[&[Int(1), Text("abi_base".into())], &[Int(111), Text("guitypes".into())]],
            ),
        );
        install.add_virtual_file(
            "test",
            "abi_base.gda",
            test_table(
                &[
                    "ID",
                    "AbilityType",
                    "GUIType",
                    "UseType",
                    "Condition_Mode",
                    "PrereqAttribute",
                    "PrereqAttValue",
                    "ToolTipStrRef",
                ],
                &[&[
                    Int(42),
                    Float(1.75),
                    Int(16_777_217),
                    Float(8.5),
                    Int(2),
                    Int(3),
                    Float(4.5),
                    Int(5),
                ]],
            ),
        );
        install.add_virtual_file(
            "test",
            "guitypes.gda",
            test_table(
                &["ID", "CombatTraining"],
                &[&[Int(16_777_216), Float(1.5)], &[Int(7), Float(0.75)]],
            ),
        );
        let chain = crate::ui::gui::ability_columns(&install, 42, Some(7));
        assert_eq!(
            chain,
            HashMap::from([
                ("AbilityType", 1.75),
                ("ConditionMode", 2.0),
                ("PrereqAttributeID", 3.0),
                ("PrereqAttributeValue", 4.5),
                ("TooltipStrRef", 5.0),
                ("RequiresCombatTraining", 0.0)
            ])
        );
        let slot = ability_slot(&install, &Talks::from_tables(default()), 42);
        // GUIType rounds through f32 for training. Record validation uses the absent original ID.
        let mut expected = chain;
        expected.insert("RequiresCombatTraining", 1.0);
        expected.insert("UseType", 8.5);
        assert_eq!(slot.columns, expected);
    }
}
