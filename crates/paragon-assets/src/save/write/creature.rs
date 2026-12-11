use super::overlay::{overlay_id, overlay_no_object, overlay_no_strref, overlay_opt, overlay_str};
use super::state::{command, commands, effects, subactions, vars};
use super::{IDENTITY, IdAlloc, LOADER_IMPORTANCE, NO_TEAM, fmt};
use crate::save::{SavedCreature, SavedItem, SavedPortrait, SavedTacticEntry, SavedTactics, Stat};

fn item(i: &SavedItem, base: Option<&fmt::item::SavedItem>, alloc: &mut IdAlloc) -> fmt::item::SavedItem {
    let hb = base.is_some();
    fmt::item::SavedItem {
        id: overlay_id(hb, base.and_then(|b| b.id), i.id, alloc, true),
        template: overlay_str(hb, base.and_then(|b| b.template.as_ref()), &i.template),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), &i.tag),
        position: overlay_opt(hb, base.and_then(|b| b.position.as_ref()), i.position, &[0.0; 3]),
        cost: overlay_opt(hb, base.and_then(|b| b.cost.as_ref()), i.cost, &0),
        base_cost: overlay_opt(hb, base.and_then(|b| b.base_cost.as_ref()), i.base_cost, &0),
        stack: overlay_opt(hb, base.and_then(|b| b.stack.as_ref()), i.stack, &1),
        ability: overlay_opt(hb, base.and_then(|b| b.ability.as_ref()), i.ability, &0),
        properties: i.properties.clone(),
        powers: i.powers.clone(),
        property_effects: i.property_effects.clone(),
        property_vfx: i.property_vfx.clone(),
        subitems: i.subitems.clone(),
        crafting_recipe: overlay_opt(hb, base.and_then(|b| b.crafting_recipe.as_ref()), i.crafting_recipe, &0),
        droppable: overlay_opt(hb, base.and_then(|b| b.droppable.as_ref()), i.droppable, &false),
        damaged: overlay_opt(hb, base.and_then(|b| b.damaged.as_ref()), i.damaged, &false),
        irremovable: overlay_opt(hb, base.and_then(|b| b.irremovable.as_ref()), i.irremovable, &false),
        indestructible: overlay_opt(
            hb,
            base.and_then(|b| b.indestructible.as_ref()),
            i.indestructible,
            &false,
        ),
        stealable: overlay_opt(hb, base.and_then(|b| b.stealable.as_ref()), i.stealable, &false),
        infinite: overlay_opt(hb, base.and_then(|b| b.infinite.as_ref()), i.infinite, &false),
        plot: overlay_opt(hb, base.and_then(|b| b.plot.as_ref()), i.plot, &false),
        material: overlay_opt(hb, base.and_then(|b| b.material.as_ref()), i.material, &0),
        vars: vars(&i.vars),
        effects: effects(&i.effects, base.map_or(&[], |b| b.effects.as_slice())),
        current_vfx: i.current_vfx,
        current_vfx_power: i.current_vfx_power,
        heraldry: i.heraldry,
    }
}

pub(super) fn items(
    list: &[SavedItem],
    base: &[fmt::item::SavedItem],
    alloc: &mut IdAlloc,
) -> Vec<fmt::item::SavedItem> {
    list.iter()
        .map(|i| {
            let b = (i.id != 0).then(|| base.iter().find(|x| x.id == Some(i.id))).flatten();
            item(i, b, alloc)
        })
        .collect()
}

pub(super) fn opt_items(
    has_base: bool,
    base: Option<&Vec<fmt::item::SavedItem>>,
    list: &[SavedItem],
    alloc: &mut IdAlloc,
) -> Option<Vec<fmt::item::SavedItem>> {
    if has_base && base.is_none() && list.is_empty() {
        None
    } else {
        Some(items(list, base.map_or(&[], Vec::as_slice), alloc))
    }
}

fn stats(list: &[Stat], base: &[fmt::creature::Stat]) -> Vec<fmt::creature::Stat> {
    list.iter()
        .map(|s| {
            let b = base.iter().find(|x| x.property == s.property);
            let hb = b.is_some();
            fmt::creature::Stat {
                property: s.property,
                base: overlay_opt(hb, b.and_then(|x| x.base.as_ref()), s.base, &0.0),
                modifier: overlay_opt(hb, b.and_then(|x| x.modifier.as_ref()), s.modifier, &0.0),
                current: s.current,
                regen: s.regen,
                combat_regen: s.combat_regen,
            }
        })
        .collect()
}

fn tactic_entries(rows: &[SavedTacticEntry]) -> Vec<fmt::creature::SavedTacticEntry> {
    rows.iter()
        .map(|e| fmt::creature::SavedTacticEntry {
            target_object: e.target_object,
            condition_object: e.condition_object,
            enabled: e.enabled,
            target: e.target,
            condition: e.condition,
            command: e.command,
            command_param: e.command_param,
            item_tag: e.item_tag.clone(),
            item_resref: e.item_resref.clone(),
        })
        .collect()
}

fn tactics(t: &SavedTactics) -> fmt::creature::SavedTactics {
    fmt::creature::SavedTactics {
        enabled: t.enabled,
        dirty: t.dirty,
        preset_type: t.preset_type,
        preset_index: t.preset_index,
        entries: tactic_entries(&t.entries),
        preset_list: t.preset_list.clone(),
        custom: t.custom.iter().map(|rows| tactic_entries(rows)).collect(),
    }
}

fn portrait(
    p: Option<&SavedPortrait>,
    base: Option<&fmt::creature::SavedPortrait>,
) -> Option<fmt::creature::SavedPortrait> {
    match p {
        Some(p) => {
            let hb = base.is_some();
            Some(fmt::creature::SavedPortrait {
                pitch: overlay_opt(hb, base.and_then(|b| b.pitch.as_ref()), p.pitch, &0.0),
                yaw: overlay_opt(hb, base.and_then(|b| b.yaw.as_ref()), p.yaw, &0.0),
                tint: overlay_opt(hb, base.and_then(|b| b.tint.as_ref()), p.tint, &0.0),
                expression: overlay_opt(hb, base.and_then(|b| b.expression.as_ref()), p.expression, &0.0),
                distance: Some(p.distance),
                position_h: overlay_opt(hb, base.and_then(|b| b.position_h.as_ref()), p.position_h, &0.0),
                position_v: overlay_opt(hb, base.and_then(|b| b.position_v.as_ref()), p.position_v, &0.0),
            })
        }
        None => base.filter(|b| b.distance.is_none()).copied(),
    }
}

pub(super) fn creature(
    c: &SavedCreature,
    base: Option<&fmt::creature::SavedCreature>,
    alloc: &mut IdAlloc,
    is_hero: bool,
) -> fmt::creature::SavedCreature {
    let hb = base.is_some();
    let ba = base.map(|b| &b.appearance);
    let app = &c.appearance;
    let appearance = fmt::creature::SavedAppearance {
        kind: app.kind,
        gender: app.gender,
        original: app.original,
        gore: overlay_opt(hb, ba.and_then(|x| x.gore.as_ref()), app.gore, &0.0),
        decapitated: overlay_opt(hb, ba.and_then(|x| x.decapitated.as_ref()), app.decapitated, &false),
        heraldry: if hb && ba.is_some_and(|x| x.heraldry.is_none()) && app.heraldry.is_empty() {
            None
        } else {
            Some(app.heraldry.clone())
        },
        morph_name: overlay_str(hb, ba.and_then(|x| x.morph_name.as_ref()), &app.morph_name),
    };
    fmt::creature::SavedCreature {
        plot_giver: overlay_opt(hb, base.and_then(|b| b.plot_giver.as_ref()), c.plot_giver, &false),
        id: overlay_id(hb, base.and_then(|b| b.id), c.id, alloc, !is_hero),
        template: overlay_str(hb, base.and_then(|b| b.template.as_ref()), &c.template),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), &c.tag),
        position: overlay_opt(hb, base.and_then(|b| b.position.as_ref()), c.position, &[0.0; 3]),
        orientation: overlay_opt(hb, base.and_then(|b| b.orientation.as_ref()), c.orientation, &IDENTITY),
        looping_animation: c.looping_animation,
        active: overlay_opt(hb, base.and_then(|b| b.active.as_ref()), c.active, &false),
        follower_state: overlay_opt(hb, base.and_then(|b| b.follower_state.as_ref()), c.follower_state, &0),
        event_script: overlay_str(hb, base.and_then(|b| b.event_script.as_ref()), &c.event_script),
        name_strref: overlay_no_strref(base.and_then(|b| b.name_strref), c.name_strref),
        name: c.name.as_ref().filter(|n| !n.is_empty()).cloned(),
        immortal: overlay_opt(hb, base.and_then(|b| b.immortal.as_ref()), c.immortal, &false),
        plot: overlay_opt(hb, base.and_then(|b| b.plot.as_ref()), c.plot, &false),
        group: overlay_opt(hb, base.and_then(|b| b.group.as_ref()), c.group, &0),
        team: overlay_opt(hb, base.and_then(|b| b.team.as_ref()), c.team, &NO_TEAM),
        race: overlay_opt(hb, base.and_then(|b| b.race.as_ref()), c.race, &0),
        rank: overlay_opt(hb, base.and_then(|b| b.rank.as_ref()), c.rank, &0),
        importance: overlay_opt(
            hb,
            base.and_then(|b| b.importance.as_ref()),
            c.importance,
            &LOADER_IMPORTANCE,
        ),
        no_perm_death: (!c.no_perm_death_absent).then_some(c.no_perm_death),
        time_since_death: (!c.time_since_death_absent).then_some(c.time_since_death),
        body_bag_id: overlay_no_object(hb, base.and_then(|b| b.body_bag_id), c.body_bag_id),
        stealth: overlay_opt(hb, base.and_then(|b| b.stealth.as_ref()), c.stealth, &0),
        items_scaled: overlay_opt(hb, base.and_then(|b| b.items_scaled.as_ref()), c.items_scaled, &false),
        can_level_up: overlay_opt(hb, base.and_then(|b| b.can_level_up.as_ref()), c.can_level_up, &0),
        controllable: overlay_opt(hb, base.and_then(|b| b.controllable.as_ref()), c.controllable, &false),
        interactive: overlay_opt(hb, base.and_then(|b| b.interactive.as_ref()), c.interactive, &false),
        trackable: overlay_opt(hb, base.and_then(|b| b.trackable.as_ref()), c.trackable, &false),
        non_party: overlay_opt(hb, base.and_then(|b| b.non_party.as_ref()), c.non_party, &false),
        follower_substate: overlay_opt(
            hb,
            base.and_then(|b| b.follower_substate.as_ref()),
            c.follower_substate,
            &0,
        ),
        follower_locked: overlay_opt(
            hb,
            base.and_then(|b| b.follower_locked.as_ref()),
            c.follower_locked,
            &false,
        ),
        follower_follow: overlay_opt(
            hb,
            base.and_then(|b| b.follower_follow.as_ref()),
            c.follower_follow,
            &false,
        ),
        roam_radius: overlay_opt(hb, base.and_then(|b| b.roam_radius.as_ref()), c.roam_radius, &0.0),
        roam_center: overlay_opt(hb, base.and_then(|b| b.roam_center.as_ref()), c.roam_center, &[0.0; 3]),
        pool_name: overlay_str(hb, base.and_then(|b| b.pool_name.as_ref()), &c.pool_name),
        pool_available: c.pool_available,
        has_stats: c.has_stats,
        spells: c.spells.clone(),
        talents: c.talents.clone(),
        skills: c.skills.clone(),
        modal_abilities: c.modal_abilities.clone(),
        stats: stats(&c.stats, base.map_or(&[], |b| b.stats.as_slice())),
        heroic_stats: stats(&c.heroic_stats, base.map_or(&[], |b| b.heroic_stats.as_slice())),
        heroic_party_stats: stats(
            &c.heroic_party_stats,
            base.map_or(&[], |b| b.heroic_party_stats.as_slice()),
        ),
        quickslots: c
            .quickslots
            .iter()
            .map(|q| fmt::creature::Quickslot {
                ability: q.ability,
                item_tag: q.item_tag.clone(),
                template: q.template.clone(),
                number: q.number,
                bar: q.bar,
            })
            .collect(),
        has_quickbar: c.has_quickbar,
        current_quickbar: overlay_opt(
            hb,
            base.and_then(|b| b.current_quickbar.as_ref()),
            c.current_quickbar,
            &0,
        ),
        quickbar_locked: overlay_opt(
            hb,
            base.and_then(|b| b.quickbar_locked.as_ref()),
            c.quickbar_locked,
            &false,
        ),
        auto_level_up: overlay_opt(hb, base.and_then(|b| b.auto_level_up.as_ref()), c.auto_level_up, &0),
        module_names: overlay_str(hb, base.and_then(|b| b.module_names.as_ref()), &c.module_names),
        module_overrides: overlay_str(hb, base.and_then(|b| b.module_overrides.as_ref()), &c.module_overrides),
        appearance,
        equipment_set: overlay_opt(hb, base.and_then(|b| b.equipment_set.as_ref()), c.equipment_set, &0),
        equipment: opt_items(hb, base.and_then(|b| b.equipment.as_ref()), &c.equipment, alloc),
        backpack: opt_items(hb, base.and_then(|b| b.backpack.as_ref()), &c.backpack, alloc),
        plot_items: opt_items(hb, base.and_then(|b| b.plot_items.as_ref()), &c.plot_items, alloc),
        money: overlay_opt(hb, base.and_then(|b| b.money.as_ref()), c.money, &0),
        effects: effects(&c.effects, base.map_or(&[], |b| b.effects.as_slice())),
        vars: vars(&c.vars),
        morph: c.morph.clone(),
        sound_set: overlay_str(hb, base.and_then(|b| b.sound_set.as_ref()), &c.sound_set),
        class_ranks: if hb && base.is_some_and(|b| b.class_ranks.is_none()) && c.class_ranks.is_empty() {
            None
        } else {
            Some(c.class_ranks.clone())
        },
        commands: commands(&c.commands),
        current_command: c.current_command.as_ref().map(command),
        current_subactions: subactions(c.current_subactions.as_deref()),
        tactics: c.tactics.as_ref().map(tactics),
        portrait: portrait(c.portrait.as_ref(), base.and_then(|b| b.portrait.as_ref())),
    }
}
