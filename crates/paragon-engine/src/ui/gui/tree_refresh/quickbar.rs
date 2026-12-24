use super::inventory::hash_item_state;
use crate::conversation::dialogue::talks::Talks;
use crate::scripting::{install_data::InstallData, rules};
use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::gui::tree::{Slot, Tree};
use paragon_data::item_views::{ItemCache, gone_item_view, item_view};
use paragon_data::tables::{Cell, Tables};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

/// Cached per-selected-creature `CanUseItem` (`0x006AE8B0`) results for party backpack consumables so
/// `GUI.HasPotions`, `GUI.HasPoisons`, `GUI.HasLitany`, and `Party.HealingPotionCount` reflect items
/// the selected character can actually use without running item restriction scripts on idle frames.
#[derive(Resource, Default)]
pub(in crate::ui::gui) struct RadialConsumableCache {
    pub(super) populated: bool,
    pub(super) selected_id: u32,
    fingerprint: u64,
    pub(super) usable_items: HashSet<u32>,
}

/// Fingerprint of the selected character's usability-relevant state and the party backpack's
/// consumable items so [`refresh_radial_consumable_cache`] only executes item restriction scripts
/// when character stats, learned skills/talents, quickbar lock, or backpack consumables change.
fn radial_consumable_fingerprint(w: &paragon_core::world::World, selected_id: u32) -> u64 {
    use paragon_core::game::abilities::held::AbilityType;
    use paragon_core::world::properties::PropertyValue;

    let mut hasher = DefaultHasher::new();
    selected_id.hash(&mut hasher);
    paragon_core::game::party::membership::in_pool(w, selected_id).hash(&mut hasher);
    w.get(selected_id).map(|o| o.tag.as_str()).hash(&mut hasher);
    if let Some(c) = w.creature(selected_id) {
        c.gear.can_change_equipment.hash(&mut hasher);
    }
    w.interface()
        .quickbars
        .get(&selected_id)
        .is_some_and(|b| b.locked)
        .hash(&mut hasher);
    if let Some(held) = w.abilities(selected_id) {
        for kind in [AbilityType::Talent, AbilityType::Spell, AbilityType::Skill] {
            held.of_type(kind).hash(&mut hasher);
        }
    }
    for prop in [1, 2, 3, 4, 5, 6, 27, 28, 29] {
        w.property(selected_id, prop, PropertyValue::Base)
            .to_bits()
            .hash(&mut hasher);
        w.property(selected_id, prop, PropertyValue::Modifier)
            .to_bits()
            .hash(&mut hasher);
    }
    for item_id in w.party_backpack() {
        let Some(item) = w.item(item_id) else {
            continue;
        };
        if item.ability <= 0 {
            continue;
        }
        item_id.hash(&mut hasher);
        item.ability.hash(&mut hasher);
        item.base_item.hash(&mut hasher);
        item.material.hash(&mut hasher);
        item.damaged.hash(&mut hasher);
        item.stack.hash(&mut hasher);
        item.props.properties.hash(&mut hasher);
        item.reservations.len().hash(&mut hasher);
    }
    hasher.finish()
}

/// Evaluates `CCCreature::ForScript_CanUseItem` (`0x006AE8B0`) for each party backpack consumable
/// whenever the selected character or backpack consumable state changes.
pub(crate) fn refresh_radial_consumable_cache(
    game: &mut paragon_core::game::Game<'_>,
    cache: &mut RadialConsumableCache,
    selected_id: u32,
) {
    let fingerprint = radial_consumable_fingerprint(game.world, selected_id);
    if cache.populated && cache.selected_id == selected_id && cache.fingerprint == fingerprint {
        return;
    }
    let candidates: Vec<u32> = game
        .world
        .party_backpack()
        .into_iter()
        .filter(|&item_id| game.world.item(item_id).is_some_and(|item| item.ability > 0))
        .collect();
    cache.usable_items.clear();
    for item_id in candidates {
        if paragon_core::game::items::can_use::can_use_item(game, selected_id, item_id) {
            cache.usable_items.insert(item_id);
        }
    }
    cache.selected_id = selected_id;
    cache.fingerprint = fingerprint;
    cache.populated = true;
}

fn update_radial_consumable_cache(world: &mut World, selected_id: u32) {
    if !rules::has_rules(world) || !world.contains_resource::<RadialConsumableCache>() {
        return;
    }
    let fingerprint = radial_consumable_fingerprint(rules::rules(world), selected_id);
    {
        let cache = world.resource::<RadialConsumableCache>();
        if cache.populated && cache.selected_id == selected_id && cache.fingerprint == fingerprint {
            return;
        }
    }
    let mut cache = std::mem::take(world.resource_mut::<RadialConsumableCache>().into_inner());
    rules::with_game(world, |f| {
        refresh_radial_consumable_cache(&mut f.game, &mut cache, selected_id);
    });
    *world.resource_mut::<RadialConsumableCache>() = cache;
}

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
            commands.queue(move |world: &mut World| {
                rules::with_game(world, |f| paragon_core::gui::quickbar::update_quickbars(&mut f.game));
                update_radial_consumable_cache(world, selected);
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
            if run_update {
                update_radial_consumable_cache(world, selected);
            }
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
    usable_consumables: Option<&RadialConsumableCache>,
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
        if depleted {
            slot.error = paragon_core::game::abilities::gate::REASON_NO_ITEM;
        } else if let Some(ref view) = slot.source
            && let Some(usable) = usable_consumables.filter(|c| c.populated && c.selected_id == selected_id)
        {
            if !usable.usable_items.contains(&view.id) {
                slot.error = 0;
            } else if slot.error == 0 {
                slot.error = -1;
            }
        } else if let Some(bar) = quickbar {
            let bar_err = bar.error(slot.ability, &tag);
            if bar_err != -1 {
                slot.error = bar_err;
            }
        }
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
/// sends `GUI.RMUpdateAbilitiesMessage <category>`, classified directly from `abi_base.gda` and `bitm_base.gda`
/// and evaluating `CanUseAbility` (`0x0071CE90`) / `CanUseItem` (`0x006AE8B0`) for every slot (including
/// unbound abilities and consumables not bound to the 6-slot Battle Menu).
pub(in crate::ui::gui) fn build_radial_subwheel_slots(
    w: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
    selected_id: u32,
    category: i32,
) -> Vec<Slot> {
    use paragon_core::game::abilities::gate::{REASON_NO_ITEM, can_use_ability};
    use paragon_core::game::abilities::held::AbilityType;
    use paragon_core::game::items::can_use::can_use_item;
    use paragon_core::gui::controller::{ability_category, consumable_radial_category, radial_page};
    use paragon_core::tables::abi_base;

    if category == radial_page::INNER || category == radial_page::ADVANCED {
        return Vec::new();
    }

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
            let mut seen = HashSet::new();
            let mut abilities = Vec::new();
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
                        abilities.push(ability);
                    }
                }
            }
            let mut errors = Vec::with_capacity(abilities.len());
            crate::scripting::with_world_functions(w, install, cache, Some(talks), |f| {
                for &ability in &abilities {
                    let error = match can_use_ability(&mut f.game, selected_id, ability, Some("")) {
                        Ok(_) => -1,
                        Err(refusal) => refusal.reason.unwrap_or(-1),
                    };
                    errors.push(error);
                }
            });
            let creature = w.creature(selected_id);
            let quickbar = w.interface().quickbars.get(&selected_id);
            let cooldowns = w
                .abilities(selected_id)
                .map(paragon_core::game::abilities::held::Abilities::cooldowns);
            let cooling = |ability, tag: &str| cooldowns.map_or(0.0, |timers| timers.fraction(ability, tag));
            for (ability, error) in abilities.into_iter().zip(errors) {
                let mut slot = ability_slot(install, talks, ability);
                slot.cooling = cooling(ability, "");
                slot.pending = quickbar.is_some_and(|bar| bar.pending(ability, ""));
                slot.error = error;
                slot.unusable = slot.error != -1;
                slot.status = creature.map_or(0, |c| c.ability_status(ability));
                slots.push(slot);
            }
        }
        radial_page::POTIONS | radial_page::TRAPS | radial_page::POISONS | radial_page::PLOT => {
            let mut seen = HashSet::new();
            let mut items = Vec::new();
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
                items.push((item_id, item.ability, obj.tag.clone(), obj.resref.clone()));
            }
            let mut errors = Vec::with_capacity(items.len());
            crate::scripting::with_world_functions(w, install, cache, Some(talks), |f| {
                for (item_id, ability, tag, _) in &items {
                    let error = if can_use_item(&mut f.game, selected_id, *item_id) {
                        match can_use_ability(&mut f.game, selected_id, *ability, Some(tag)) {
                            Ok(_) => -1,
                            Err(refusal)
                                if refusal.reason == Some(REASON_NO_ITEM) && f.game.world.item(*item_id).is_some() =>
                            {
                                -1
                            }
                            Err(refusal) => refusal.reason.unwrap_or(-1),
                        }
                    } else {
                        0
                    };
                    errors.push(error);
                }
            });
            let creature = w.creature(selected_id);
            let quickbar = w.interface().quickbars.get(&selected_id);
            let cooldowns = w
                .abilities(selected_id)
                .map(paragon_core::game::abilities::held::Abilities::cooldowns);
            let cooling = |ability, tag: &str| cooldowns.map_or(0.0, |timers| timers.fraction(ability, tag));
            for ((item_id, ability, tag, resref), error) in items.into_iter().zip(errors) {
                let view = item_view(w, install, talks, &mut item_names, item_id);
                let mut slot = ability_slot(install, talks, ability);
                if let Some(ref v) = view {
                    slot.icon.clone_from(&v.icon);
                }
                slot.source = view;
                slot.ref_template = resref;
                slot.cooling = cooling(ability, &tag);
                slot.pending = quickbar.is_some_and(|bar| bar.pending(ability, &tag));
                slot.error = error;
                slot.unusable = slot.error != -1;
                slot.status = creature.map_or(0, |c| c.ability_status(ability));
                slots.push(slot);
            }
        }
        _ => {}
    }

    slots
}

/// Refreshes console radial-wheel availability flags (`GUI.HasAbilities`, `GUI.HasModalAbilities`,
/// `GUI.HasPotions`, `GUI.HasPoisons`, `GUI.HasLitany`, `Party.HealingPotionCount`) directly from live
/// `World` creature abilities and party backpack items via `abi_base.gda`, `bitm_base.gda`, and cached
/// `CanUseItem` (`0x006AE8B0`) usability results for `selected_id`.
pub(super) fn refresh_radial_availability(
    tree: &mut Tree,
    w: &paragon_core::world::World,
    install: &paragon_assets::Index,
    talks: &Talks,
    selected_id: u32,
    usable_consumables: Option<&RadialConsumableCache>,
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
    let item_usable = |item_id: u32| -> bool {
        usable_consumables
            .filter(|c| c.populated && c.selected_id == selected_id)
            .is_none_or(|c| c.usable_items.contains(&item_id))
    };
    for item_id in w.party_backpack() {
        let Some(item) = w.item(item_id) else {
            continue;
        };
        if item.ability <= 0 || !item_usable(item_id) {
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
                None,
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

    #[test]
    fn radial_availability_and_subwheel_respect_item_restrictions_and_ability_usability() {
        use crate::scripting::install_data::test_table;
        use paragon_core::game::items::ItemData;
        use paragon_core::gui::controller::{ability_category, consumable_base_item, radial_page};
        use paragon_core::scripting::machine::{Op, Script};
        use paragon_core::world::properties::PropertyValue;
        use paragon_core::world::state::object::ObjectType;
        use paragon_formats::gda::Cell::{Float, Int, Text};

        let install =
            paragon_assets::Index::build(&std::env::temp_dir().join("paragon-radial-usability"), None, None).unwrap();
        install.add_virtual_file(
            "test",
            "m2da_base.gda",
            test_table(
                &["ID", "Worksheet"],
                &[
                    &[Int(1), Text("abi_base".into())],
                    &[Int(6), Text("bitm_base".into())],
                    &[Int(107), Text("itemprps".into())],
                ],
            ),
        );
        // Abilities:
        // - 500: War Cry (activated talent, cost 30)
        // - 200010: Lesser Health Poultice (item ability, herbalism potion)
        // - 200020: Lesser Lyrium Potion (item ability, herbalism potion with Mage restriction)
        // - 200030: Venom (item ability, poison with Poison-Making restriction)
        install.add_virtual_file(
            "test",
            "abi_base.gda",
            test_table(
                &["ID", "Label", "AbilityType", "GUIType", "UseType", "Cost"],
                &[
                    &[
                        Int(500),
                        Text("WAR_CRY".into()),
                        Int(1),
                        Int(1),
                        Int(i64::from(ability_category::USE_TYPE_ACTIVATED)),
                        Float(30.0),
                    ],
                    &[
                        Int(200_010),
                        Text("HEALTH_POULTICE".into()),
                        Int(4),
                        Int(i64::from(ability_category::GUI_TYPE_ITEM_ACTIVE_HIDDEN)),
                        Int(1),
                        Float(0.0),
                    ],
                    &[
                        Int(200_020),
                        Text("LYRIUM_POTION".into()),
                        Int(4),
                        Int(i64::from(ability_category::GUI_TYPE_ITEM_ACTIVE_HIDDEN)),
                        Int(1),
                        Float(0.0),
                    ],
                    &[
                        Int(200_030),
                        Text("VENOM".into()),
                        Int(4),
                        Int(i64::from(ability_category::GUI_TYPE_ITEM_ACTIVE_HIDDEN)),
                        Int(1),
                        Float(0.0),
                    ],
                ],
            ),
        );
        install.add_virtual_file(
            "test",
            "bitm_base.gda",
            test_table(
                &["ID", "EquippableSlots", "ReqProp1", "ReqProp1Val"],
                &[
                    &[
                        Int(i64::from(consumable_base_item::HERBALISM)),
                        Int(0),
                        Int(0),
                        Float(0.0),
                    ],
                    &[Int(i64::from(consumable_base_item::POISON)), Int(0), Int(0), Float(0.0)],
                ],
            ),
        );
        // Restriction property 9001: leaves `item_condition_result` at 0 (simulates missing Poison-Making / non-Mage Lyrium).
        install.add_virtual_file(
            "test",
            "itemprps.gda",
            test_table(
                &["ID", "IPType", "ConditionScript"],
                &[&[Int(9001), Int(3), Text("deny_restrict".into())]],
            ),
        );
        let deny_script = Script::assemble("deny_restrict", vec![Op::Retn]);
        let cache = crate::scripting::ScriptCache::default();
        cache.insert_for_test("deny_restrict", deny_script);

        let talks = Talks::from_tables(default());
        let mut w = paragon_core::world::World::default();
        let hero = w.hero();
        crate::scripting::with_world_functions(&mut w, &install, &cache, Some(&talks), |f| {
            paragon_core::game::abilities::lists::load_from_struct(&mut f.game, hero, &[500], &[], &[], &[]);
        });
        // Give hero only 10 stamina so War Cry (cost 30) is unusable even when unbound from quickbar.
        w.store_property(
            hero,
            paragon_core::game::combat::MANA_STAMINA,
            PropertyValue::Base,
            10.0,
        );
        w.store_property(
            hero,
            paragon_core::game::combat::MANA_STAMINA,
            PropertyValue::Current,
            10.0,
        );

        let party = w.party();
        let add_consumable = |w: &mut paragon_core::world::World,
                              tag: &str,
                              base_item: i32,
                              ability: i32,
                              stack: i32,
                              restricted: bool|
         -> u32 {
            let id = w.add(ObjectType::Item, tag, tag, party, default());
            let mut item = ItemData::of(&default());
            item.owner = party;
            item.base_item = base_item;
            item.ability = ability;
            item.stack = stack;
            if restricted {
                item.props.properties.push(9001);
            }
            w.insert_part(id, item);
            w.holdings_mut(party).unwrap().inventory.push(id);
            id
        };

        let lyrium_id = add_consumable(&mut w, "lyrium_pot", consumable_base_item::HERBALISM, 200_020, 2, true);
        let poison_id = add_consumable(&mut w, "venom_flask", consumable_base_item::POISON, 200_030, 3, true);

        // 1. With only restricted Lyrium Potion and restricted Poison in backpack, neither inner-ring button is active.
        let mut consumable_cache = RadialConsumableCache::default();
        crate::scripting::with_world_functions(&mut w, &install, &cache, Some(&talks), |f| {
            refresh_radial_consumable_cache(&mut f.game, &mut consumable_cache, hero);
        });
        assert!(!consumable_cache.usable_items.contains(&lyrium_id));
        assert!(!consumable_cache.usable_items.contains(&poison_id));

        let mut tree = Tree::default();
        refresh_radial_availability(&mut tree, &w, &install, &talks, hero, Some(&consumable_cache));
        assert!(
            !tree.controller.has_poisons,
            "unusable poisons must leave GUI.HasPoisons off"
        );
        assert!(
            !tree.controller.has_potions,
            "unusable lyrium potions alone must leave GUI.HasPotions off"
        );
        assert_eq!(tree.controller.healing_potion_count, 0);

        // 2. Add a usable Health Poultice: HasPotions turns on while HasPoisons stays off.
        let poultice_id = add_consumable(
            &mut w,
            "health_poultice",
            consumable_base_item::HERBALISM,
            200_010,
            4,
            false,
        );
        crate::scripting::with_world_functions(&mut w, &install, &cache, Some(&talks), |f| {
            refresh_radial_consumable_cache(&mut f.game, &mut consumable_cache, hero);
        });
        assert!(consumable_cache.usable_items.contains(&poultice_id));
        refresh_radial_availability(&mut tree, &w, &install, &talks, hero, Some(&consumable_cache));
        assert!(!tree.controller.has_poisons);
        assert!(tree.controller.has_potions);
        assert_eq!(tree.controller.healing_potion_count, 4);

        // 3. Potions sub-wheel marks Health Poultice usable and Lyrium Potion unusable (`IsError = 1`).
        let potion_slots = build_radial_subwheel_slots(&mut w, &install, &cache, &talks, hero, radial_page::POTIONS);
        let lyrium_slot = potion_slots.iter().find(|s| s.ability == 200_020).expect("lyrium slot");
        let poultice_slot = potion_slots
            .iter()
            .find(|s| s.ability == 200_010)
            .expect("poultice slot");
        assert!(lyrium_slot.unusable && lyrium_slot.error == 0);
        assert!(!poultice_slot.unusable && poultice_slot.error == -1);

        // 4. Unbound talent sub-wheel evaluates CanUseAbility (War Cry costs 30 > 10 stamina -> unusable).
        let ability_slots = build_radial_subwheel_slots(&mut w, &install, &cache, &talks, hero, radial_page::ABILITIES);
        let war_cry = ability_slots.iter().find(|s| s.ability == 500).expect("war cry slot");
        assert!(
            war_cry.unusable && war_cry.error != -1,
            "unbound talent lacking stamina must be marked unusable in radial sub-wheel: {war_cry:?}"
        );
    }
}
