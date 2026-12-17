use super::SelectionChanged;
use super::text::{TalkStrings, replace_text};
use crate::conversation::dialogue::talks::Talks;
use crate::ui::portrait::PortraitNames;
use bevy::prelude::*;
use paragon_core::gui::tree::{Member, Tree, effect_icons};
use paragon_data::item_views::{ItemCache, item_view};
use paragon_data::tables::{Cell, Tables};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct PartyViewCache {
    class: HashMap<i32, String>,
    tints: HashMap<String, i32>,
    race: HashMap<i32, String>,
    equipment_layout: HashMap<String, paragon_core::game::items::can_use::EquipmentLayout>,
    uses_mana: HashMap<i32, bool>,
    effect_hostile: HashMap<i32, bool>,
}

impl PartyViewCache {
    pub(super) fn clear(&mut self) {
        self.class.clear();
        self.tints.clear();
        self.race.clear();
        self.equipment_layout.clear();
        self.uses_mana.clear();
        self.effect_hostile.clear();
    }
}

pub(super) fn refresh(
    tree: &mut Tree,
    w: &paragon_core::world::World,
    install: &paragon_assets::Index,
    talks: &Talks,
    portraits: &PortraitNames,
    cache: &mut PartyViewCache,
    names: &mut TalkStrings,
    item_names: &mut ItemCache,
    selection_changes: &mut MessageReader<SelectionChanged>,
) -> u32 {
    let PartyViewCache {
        class: class_names,
        race: race_names,
        tints,
        equipment_layout: equipment_layouts,
        uses_mana,
        effect_hostile,
    } = cache;

    let screen_up = tree.any_screen() || tree.container.is_some();
    let pool_screen_up = tree.picker.is_some() || screen_up;
    // What the party bar says a command is (`Party.Members.<n>.CurrentAction` and `CurrentActionIcon`, the portraits'
    // party action beside each portrait in combat, Portrait.as `UpdateCurrentCommand`), as the engine makes them:
    // `CCCreature::RefreshCommandDisplayStrings` (0x006AE550, called at 0x0062FF67 by `CCParty::UpdateMemberGuiStats`)
    // gives the current command's `Command::GetDisplayName` (0x00744A80) and `GetIconName` (0x00743B20), the first
    // waiting one's (the front of the queue list at +0x2CC) for `PendingAction`, and blank (the empty string) for none.
    // Both answer blank unless commands.gda's row (table 0x5E) of the command's type has DisplayInGUI (0x749A882A,
    // 0x00744AD0, 0x00743B5A). An ability's use (type 0x19, with its data) gives its abi_base row's name (NameStrRef,
    // 0x3273F70D, else "?(" and its Label, ")") and, with an item (the command's object 1, `GetItemById`), the item's
    // icon (`CCItem::GetIconName` 0x00743990, the +0x570 attribute) in place of the ability's Icon (0xBCDDB871);
    // another command its row's StrRef (0x406341BE, else "?(" Label ")") and Icon.
    let shown = |c: &paragon_core::game::commands::CommandData, items: &mut ItemCache| -> (String, String) {
        let cell = |table: i32, row: i32, column: &str| install.worksheet_cell(table, row, column).ok();
        let number = |table, row, column: &str| cell(table, row, column).and_then(|c| c.number());
        let text = |table, row, column: &str| match cell(table, row, column)? {
            Cell::Text(text) => Some(text),
            Cell::Number(_) => None,
        };
        let mut icon = |item| item_view(w, install, talks, items, item).map(|item| item.icon);
        paragon_core::gui::views::command_strings(c, &number, &text, &|string| talks.string(string), &mut icon) // 0x006AE58A, 0x006AE5C0, 0x00743BC8
    };
    // The bar `CCParty::RebuildBar` builds (0x00635B60), called at 0x0063623B by `SetPartyLeader` and at 0x006373B5 by
    // `OnSelectionChanged`.
    let bar = paragon_core::game::party::party_bar::party_bar(w); // 0x0063623B, 0x006373B5
    let ids = &bar.members;
    let data = crate::scripting::install_data::InstallData::new(install, Some(talks));
    let defined_properties = paragon_core::world::properties::property_ids(w);
    let heroic_properties = paragon_core::world::properties::heroic_property_ids(w);
    let party_properties = paragon_core::world::properties::party_property_ids(w);
    let mut view = |id: u32, member: &mut Member, names: &mut TalkStrings| -> Option<()> {
        let o = w.get(id)?;
        // A member is a creature: its own fields.
        let c = w.creature(id)?;
        // Every property the creature has (own, heroic, party-wide) and the two bars (7 health, 8 mana or stamina).
        let written_properties = w.properties(id)?.written_ids();
        let properties = defined_properties
            .iter()
            .copied()
            .chain(heroic_properties.iter().copied())
            .chain(party_properties.iter().copied())
            .chain([7, 8])
            .chain(written_properties);
        let holdings = if screen_up { Some(w.holdings(id)?) } else { None };
        let orders = w.orders(id)?;
        let abilities = w.abilities(id)?;
        let effects = w.effects(id)?;
        // Each property's mirror as the engine's producer fills it (CCreatureStats 0x0071E300, DAOLib dev/GUI.md "A
        // creature's Attributes.<id>.<field> tokens").
        member.attributes.clear();
        member.bases.clear();
        for p in properties {
            if let std::collections::hash_map::Entry::Vacant(entry) = member.attributes.entry(p) {
                let a = paragon_core::world::properties::refresh_creature_attribute(w, id, p);
                entry.insert((a.current, a.total));
                member.bases.insert(p, (a.base, a.modifier));
            }
        }
        member.equipment.clear();
        if let Some(holdings) = holdings {
            member.equipment.extend(
                holdings
                    .equipped
                    .iter()
                    .filter_map(|(&slot, &item)| Some((slot, item_view(w, install, talks, item_names, item)?))),
            );
        }
        // CCCreature 0x006ACBC0, which GuiExternal::CanLevelUpFromCharacterSheet 0x00713FE0 answers: attribute, skill
        // or talent points, or a specialisation point with a specialisation open (#302). The achievements it asks are
        // the script world's, seeded from the player's profile at the world's start (scripting.rs `seed_achievements`).
        let can_level_up = paragon_core::world::properties::can_level_up(w, &data, id);
        let layout = if let Some(&cached) = equipment_layouts.get(o.tag.as_str()) {
            cached
        } else {
            let computed = paragon_core::game::items::can_use::equipment_layout(&data, &o.tag); // 0x006A3EB0, called at 0x006AC064
            equipment_layouts.insert(o.tag.clone(), computed);
            computed
        };
        let commands = paragon_core::gui::views::refresh_command_display_strings(
            orders.current.as_ref(),
            &orders.commands,
            &mut |c| shown(c, item_names),
        ); // CALL 0x0062FF67
        member.quickbar_locked_out = paragon_core::game::items::can_use::quickbar_locked_out(w, id);
        // The command under way and the first that waits (the queue's front, 0x006AE550).
        member.action = commands.action;
        member.pending = commands.pending;
        member.race = c.identity.race;
        member
            .race_name
            .clone_from(race_names.entry(c.identity.race).or_insert_with_key(|race| {
                let name = install
                    .worksheet_cell(paragon_core::gui::views::RACES_TABLE, *race, "Name")
                    .ok()
                    .and_then(|c| c.number());
                paragon_core::gui::views::race_name(name, |strref| talks.string(strref)) // CALL 0x006A7D74
            }));
        member.gender = paragon_core::world::creature::appearance::gender(Some(c));
        // SetCombatState (0x006AE0A0) sets the token to combat state 1.
        member.in_combat = c.combat.state().is_in_combat();
        member.ability_upkeep_cost = c.ability_upkeep_cost;
        member.equipment_locked = !c.gear.can_change_equipment;
        member.equipment_layout = layout.layout;
        member.can_switch_weapon_sets = layout.can_switch_weapon_sets;
        // The party data's attribute CCCreatureStats::GetAutoLevelUp (0x0071A1F0) reads, which CCParty::Add writes.
        member.auto_level = w.interface().auto_level_up_of(id);
        member.can_level_up = can_level_up;
        member.portrait_level_up = w.interface().can_level_up.contains(&id);
        member.weapon_set = c.gear.active_weapon_set;
        member.abilities.clone_from(abilities);
        let tactics = paragon_core::ai::tactics::party_tactics::PartyTactics::of(w, id);
        if member.tactics.as_ref() != tactics {
            member.tactics = tactics.cloned();
        }
        for effect in effects.valid() {
            effect_hostile
                .entry(effect.kind)
                .or_insert_with(|| paragon_core::game::effects::queries::considers_hostile(&data, effect.kind));
        }
        member.effects = effect_icons(effects.valid(), |kind| effect_hostile[&kind]);
        member.quickbar_locked = w.interface().quickbars.get(&id).is_some_and(|b| b.locked);
        member.id = id;
        replace_text(&mut member.name, names.resolve(&o.name));
        member.tag.clone_from(&o.tag);
        if member.portrait.as_ref() != portraits.0.get(&id) {
            member.portrait = portraits.0.get(&id).cloned();
        }
        member.portrait_tint = paragon_core::gui::portrait::member_tint(c.portrait_background, || {
            if let Some(&tint) = tints.get(o.tag.as_str()) {
                return tint;
            }
            let tint = crate::ui::portrait::tint_of(install, &o.tag);
            tints.insert(o.tag.clone(), tint);
            tint
        });
        // CCCreatureStats::SetClassHasMana (0x0071A070) uses the base class; the displayed class name uses the total.
        let base_class = w.property(id, 27, paragon_core::world::properties::PropertyValue::Base) as i32;
        member.class_has_mana = *uses_mana
            .entry(base_class)
            .or_insert_with(|| paragon_core::game::abilities::gate::uses_mana(&data, base_class));
        member.class_name.clone_from(
            class_names
                .entry(w.property(id, 27, paragon_core::world::properties::PropertyValue::Total) as i32)
                .or_insert_with_key(|class| {
                    install
                        .worksheet_cell(3, *class, "NameStrRef")
                        .ok()
                        .and_then(|c| c.number())
                        .and_then(|n| talks.string(n as u32))
                        .unwrap_or_default()
                }),
        );
        Some(())
    };
    refresh_members(&mut tree.members, ids, |id, member| view(id, member, names));
    // A pool member on the bar reuses the view just made there; inactive camp-pool members skip full rebuilds
    // while no pool-consuming screen (`party_picker`, `characterrecord`, `inventory`, etc.) is open.
    let pool = w.party_state().membership.pool();
    if pool_screen_up {
        refresh_members(&mut tree.pool_members, pool, |id, member| {
            if let Some(source) = tree.members.iter().find(|m| m.id == id) {
                member.clone_from(source);
                Some(())
            } else {
                view(id, member, names)
            }
        });
    } else {
        refresh_members(&mut tree.pool_members, pool, |id, member| {
            if let Some(source) = tree.members.iter().find(|m| m.id == id) {
                member.id = source.id;
                replace_text(&mut member.name, &source.name);
                if member.effects != source.effects {
                    member.effects.clone_from(&source.effects);
                }
                Some(())
            } else {
                let o = w.get(id)?;
                member.id = id;
                replace_text(&mut member.name, names.resolve(&o.name));
                Some(())
            }
        });
    }
    for (summon, id) in tree.summons.iter_mut().zip(bar.summon_slots()) {
        refresh_optional(summon, Some(id), |id, member| view(id, member, names));
    }
    tree.selectable_members = bar.selectable;
    tree.selected_count = bar.selected;
    // The creature the creation screen works on, which StartCharGen publishes as `CharGenCreature` (0x0066B0E0, its
    // +0x18 under that token; DAOLib dev/CHARGEN.md, "The creature"): the hero, whom each of the screen's events
    // changes at once. Its tokens are a creature's own, read live, so the pages read the points the scripts left
    // (`Attributes.34`, `35`, `36`) and the attributes as each assignment changes them (AttributeAdjuster observes
    // `Attributes.<n>.Total`).
    refresh_optional(
        &mut tree.chargen_creature,
        (tree.front_end == 1).then(|| w.hero()),
        |id, member| view(id, member, names),
    );

    let controlled = paragon_core::game::party::selection::controlled(w.party_state());
    tree.in_camp = paragon_core::game::party::membership::in_camp(w);
    // A selection's change makes the screens' creature the controlled one (`CCParty::OnSelectionChanged` 0x00637220,
    // the only caller of `CCPlayer::SetControlled`, so a change of the controlled creature is one of these): told by
    // the party's observer, a load's restored selection's included, never read off the controlled id.
    if selection_changes.read().count() > 0 {
        tree.on_selection_changed(controlled);
    }
    // Nobody controlled: no member is the selected one.
    let selected_id = tree.selected_char.unwrap_or(controlled);
    tree.selected = ids.iter().position(|&i| i == selected_id).unwrap_or(usize::MAX);
    refresh_optional(
        &mut tree.outsider,
        (tree.selected == usize::MAX).then_some(selected_id),
        |id, member| view(id, member, names),
    );

    // `GuiFSCommand::GetObjectNameByID` (0x007160B0) answers any object's name (`GetObjectById`, its +0xD4 attribute):
    // the movie asks for the pool's, the tactics screen's per-follower targets and conditions, and for the objects a
    // row's TargetID and ConditionID name, which a follower that left the pool may still be.
    let mut count = 0;
    for member in &tree.pool_members {
        publish_name(&mut tree.object_names, &mut count, member.id, &member.name);
    }
    for &member in w.party_state().membership.pool() {
        let rows = paragon_core::ai::tactics::party_tactics::PartyTactics::of(w, member).map_or(&[][..], |t| t.rows());
        for e in rows {
            for id in [e.target_follower(), e.condition_follower()]
                .into_iter()
                .filter_map(paragon_core::ai::tactics::row::NamedFollower::follower)
            {
                if !tree.object_names[..count].iter().any(|(n, _)| *n == id)
                    && let Some(o) = w.get(id)
                {
                    publish_name(&mut tree.object_names, &mut count, id, names.resolve(&o.name));
                }
            }
        }
    }
    tree.object_names.truncate(count);
    // The party's inventory, for the item list and `IsCommandValid`'s.
    tree.selection.clear();
    tree.selection
        .extend(w.party_state().selection.ids().iter().copied().filter(|&id| {
            w.get(id)
                .is_some_and(|object| object.kind == paragon_core::world::state::object::ObjectType::Creature)
        }));
    tree.picker_status = w.interface().party_picker;
    tree.hold = w.party_state().hold;
    tree.quickbar_locked = w.party_state().quickbar_locked;
    tree.quickbar_expand = w.party_state().quickbar_expand;
    tree.map_zoom = w.interface().map_zoom;
    tree.legend_visible = w.interface().legend_visible;
    tree.sort = w.party_state().backpack_sort;

    selected_id
}

/// Refresh a compact list in order, reusing each output until the list actually shrinks.
fn refresh_members(members: &mut Vec<Member>, ids: &[u32], mut refresh: impl FnMut(u32, &mut Member) -> Option<()>) {
    let mut count = 0;
    for &id in ids {
        if count == members.len() {
            members.push(Member::default());
        }
        count += usize::from(refresh(id, &mut members[count]).is_some());
    }
    members.truncate(count);
}

fn refresh_optional(
    member: &mut Option<Member>,
    id: Option<u32>,
    mut refresh: impl FnMut(u32, &mut Member) -> Option<()>,
) {
    if id
        .and_then(|id| refresh(id, member.get_or_insert_with(Member::default)))
        .is_none()
    {
        *member = None;
    }
}

fn publish_name(names: &mut Vec<(u32, String)>, count: &mut usize, id: u32, text: &str) {
    if let Some((key, name)) = names.get_mut(*count) {
        *key = id;
        replace_text(name, text);
    } else {
        names.push((id, text.to_owned()));
    }
    *count += 1;
}
