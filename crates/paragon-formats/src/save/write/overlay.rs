//! Overlaying a [`Save`] or [`Meta`] model onto an existing `.das` / `.das.met` file, preserving untouched fields,
//! allocating fresh object ids for newly created objects (`id == Some(0)`), and returning the original bytes verbatim
//! whenever the overlaid save equals the parsed base.

use std::collections::HashSet;

use super::{DEFAULT_BUILD_NUMBER, DEFAULT_SAVE_VERSION, write_metadata, write_save};
use crate::save::area::{SavedAoe, SavedArea, SavedMapNote, SavedStore, SavedWaypoint};
use crate::save::campaign::SavedCampaign;
use crate::save::creature::{SavedAppearance, SavedCreature, SavedPortrait, Stat};
use crate::save::effect::SavedEffect;
use crate::save::item::SavedItem;
use crate::save::journal::SavedQuest;
use crate::save::meta::{Meta, Version};
use crate::save::party::SavedParty;
use crate::save::placeable::SavedPlaceable;
use crate::save::trigger::{SavedMusic, SavedTrigger};
use crate::save::{NO_OBJECT, NO_STRREF, OBJECT_GROUP, OBJECT_IDS, Save};

const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const NO_TEAM: i32 = -1;
const LOADER_IMPORTANCE: i32 = -1;
const LOADER_NEXT_EFFECT_ID: i32 = 1;

/// A save written: its bytes and what the writing could not do.
#[derive(Clone, Debug, Default)]
pub struct Written {
    pub bytes: Vec<u8>,
    /// Notes from writing, empty on a clean pure-Rust write.
    pub report: String,
    /// The object ids the written save holds more than once.
    pub duplicate_ids: Vec<u32>,
    /// Objects made that the file had not, objects left out that the model no longer has, objects given a fresh id
    /// because their own was taken, and members that could not be written.
    pub created: u32,
    pub removed: u32,
    pub renumbered: u32,
    pub unwritten: u32,
}

/// Tracks the highest object id and allocates fresh ids for newly created objects (`id == Some(0)`).
struct IdAlloc {
    last_id: u32,
    allocated: u32,
}

impl IdAlloc {
    fn bump(last_id: &mut u32, id: u32) {
        if id != 0 && id != NO_OBJECT && OBJECT_IDS.contains(&id) {
            *last_id = (*last_id).max(id);
        }
    }

    fn bump_opt(last_id: &mut u32, id: Option<u32>) {
        if let Some(id) = id {
            Self::bump(last_id, id);
        }
    }

    fn scan_items(last_id: &mut u32, items: &[SavedItem]) {
        for i in items {
            Self::bump_opt(last_id, i.id);
        }
    }

    fn scan_creature(last_id: &mut u32, c: &SavedCreature) {
        Self::bump_opt(last_id, c.id);
        if let Some(eq) = &c.equipment {
            Self::scan_items(last_id, eq);
        }
        if let Some(bp) = &c.backpack {
            Self::scan_items(last_id, bp);
        }
        if let Some(pi) = &c.plot_items {
            Self::scan_items(last_id, pi);
        }
    }

    fn new(save: &Save, base: &Save) -> Self {
        let mut last_id = save.last_object_id().max(base.last_object_id());
        if let Some(h) = &save.hero {
            Self::scan_creature(&mut last_id, h);
        }
        if let Some(party) = &save.party {
            for c in &party.pool {
                Self::scan_creature(&mut last_id, c);
            }
            if let Some(bp) = &party.backpack {
                Self::scan_items(&mut last_id, bp);
            }
            if let Some(pi) = &party.plot_items {
                Self::scan_items(&mut last_id, pi);
            }
        }
        for a in &save.areas {
            Self::bump(&mut last_id, a.id);
            for c in &a.creatures {
                Self::scan_creature(&mut last_id, c);
            }
            for p in &a.placeables {
                Self::bump_opt(&mut last_id, p.id);
                Self::scan_items(&mut last_id, &p.items);
            }
            for t in &a.triggers {
                Self::bump_opt(&mut last_id, t.id);
            }
            for w in &a.waypoints {
                Self::bump_opt(&mut last_id, w.id);
            }
            for s in &a.stores {
                Self::bump_opt(&mut last_id, s.id);
                Self::scan_items(&mut last_id, &s.items);
            }
            for s in &a.sound_objects {
                Self::bump(&mut last_id, s.id);
            }
            for e in &a.aoe_objects {
                Self::bump_opt(&mut last_id, e.id);
            }
        }
        Self { last_id, allocated: 0 }
    }

    fn next(&mut self) -> u32 {
        self.last_id = self.last_id.saturating_add(1);
        self.allocated += 1;
        self.last_id
    }
}

fn overlay_opt<T: Clone + PartialEq>(has_base: bool, base: Option<&T>, val: Option<&T>, default: &T) -> Option<T> {
    match val {
        None => base.cloned(),
        Some(v) if has_base && base.is_none() && v == default => None,
        Some(v) => Some(v.clone()),
    }
}

fn overlay_str(has_base: bool, base: Option<&String>, val: Option<&String>) -> Option<String> {
    match val {
        None => base.cloned(),
        Some(v) if has_base && base.is_none() && v.is_empty() => None,
        Some(v) => Some(v.clone()),
    }
}

fn overlay_no_strref(base: Option<u32>, val: Option<u32>) -> Option<u32> {
    if val.is_none() && base == Some(NO_STRREF) {
        Some(NO_STRREF)
    } else {
        val
    }
}

fn overlay_no_object(has_base: bool, base: Option<u32>, val: Option<u32>) -> Option<u32> {
    let val = val.filter(|&id| id != 0);
    if has_base && base.is_none() && val.is_none() {
        None
    } else {
        Some(val.unwrap_or(NO_OBJECT))
    }
}

fn overlay_id(
    has_base: bool,
    base: Option<u32>,
    val: Option<u32>,
    alloc: &mut IdAlloc,
    allocate_zero: bool,
) -> Option<u32> {
    match val {
        None => base,
        Some(0) if has_base && base.is_none() => None,
        Some(0) if allocate_zero => Some(alloc.next()),
        Some(v) => Some(v),
    }
}

fn overlay_opt_vec<T: Clone>(has_base: bool, base: Option<&Vec<T>>, val: Option<&Vec<T>>) -> Option<Vec<T>> {
    match val {
        None => base.cloned(),
        Some(v) if has_base && base.is_none() && v.is_empty() => None,
        Some(v) => Some(v.clone()),
    }
}

fn overlay_effects(list: &[SavedEffect], base: &[SavedEffect]) -> Vec<SavedEffect> {
    list.iter()
        .map(|e| {
            let b = base.iter().find(|x| x.id == e.id);
            let saved_priority = match (b, e.saved_priority) {
                (Some(b), Some(p)) if b.saved_priority.is_none() && p == b.priority() => None,
                (_, p) => p,
            };
            let flags = overlay_opt(b.is_some(), b.and_then(|x| x.flags.as_ref()), e.flags.as_ref(), &0);
            SavedEffect {
                saved_priority,
                flags,
                ..e.clone()
            }
        })
        .collect()
}

fn overlay_item(i: &SavedItem, base: Option<&SavedItem>, alloc: &mut IdAlloc) -> SavedItem {
    let hb = base.is_some();
    SavedItem {
        id: overlay_id(hb, base.and_then(|b| b.id), i.id, alloc, true),
        template: overlay_str(hb, base.and_then(|b| b.template.as_ref()), i.template.as_ref()),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), i.tag.as_ref()),
        position: overlay_opt(
            hb,
            base.and_then(|b| b.position.as_ref()),
            i.position.as_ref(),
            &[0.0; 3],
        ),
        cost: overlay_opt(hb, base.and_then(|b| b.cost.as_ref()), i.cost.as_ref(), &0),
        base_cost: overlay_opt(hb, base.and_then(|b| b.base_cost.as_ref()), i.base_cost.as_ref(), &0),
        stack: overlay_opt(hb, base.and_then(|b| b.stack.as_ref()), i.stack.as_ref(), &1),
        ability: overlay_opt(hb, base.and_then(|b| b.ability.as_ref()), i.ability.as_ref(), &0),
        properties: i.properties.clone(),
        powers: i.powers.clone(),
        property_effects: i.property_effects.clone(),
        property_vfx: i.property_vfx.clone(),
        subitems: i.subitems.clone(),
        crafting_recipe: overlay_opt(
            hb,
            base.and_then(|b| b.crafting_recipe.as_ref()),
            i.crafting_recipe.as_ref(),
            &0,
        ),
        droppable: overlay_opt(
            hb,
            base.and_then(|b| b.droppable.as_ref()),
            i.droppable.as_ref(),
            &false,
        ),
        damaged: overlay_opt(hb, base.and_then(|b| b.damaged.as_ref()), i.damaged.as_ref(), &false),
        irremovable: overlay_opt(
            hb,
            base.and_then(|b| b.irremovable.as_ref()),
            i.irremovable.as_ref(),
            &false,
        ),
        indestructible: overlay_opt(
            hb,
            base.and_then(|b| b.indestructible.as_ref()),
            i.indestructible.as_ref(),
            &false,
        ),
        stealable: overlay_opt(
            hb,
            base.and_then(|b| b.stealable.as_ref()),
            i.stealable.as_ref(),
            &false,
        ),
        infinite: overlay_opt(hb, base.and_then(|b| b.infinite.as_ref()), i.infinite.as_ref(), &false),
        plot: overlay_opt(hb, base.and_then(|b| b.plot.as_ref()), i.plot.as_ref(), &false),
        material: overlay_opt(hb, base.and_then(|b| b.material.as_ref()), i.material.as_ref(), &0),
        vars: i.vars.clone(),
        effects: overlay_effects(&i.effects, base.map_or(&[], |b| b.effects.as_slice())),
        current_vfx: i.current_vfx,
        current_vfx_power: i.current_vfx_power,
        heraldry: i.heraldry,
    }
}

fn overlay_items(list: &[SavedItem], base: &[SavedItem], alloc: &mut IdAlloc) -> Vec<SavedItem> {
    list.iter()
        .map(|i| {
            let b =
                i.id.filter(|&id| id != 0)
                    .and_then(|id| base.iter().find(|x| x.id == Some(id)));
            overlay_item(i, b, alloc)
        })
        .collect()
}

fn overlay_opt_items(
    has_base: bool,
    base: Option<&Vec<SavedItem>>,
    list: Option<&Vec<SavedItem>>,
    alloc: &mut IdAlloc,
) -> Option<Vec<SavedItem>> {
    match list {
        None => base.cloned(),
        Some(l) if has_base && base.is_none() && l.is_empty() => None,
        Some(l) => Some(overlay_items(l, base.map_or(&[], Vec::as_slice), alloc)),
    }
}

fn overlay_stats(list: &[Stat], base: &[Stat]) -> Vec<Stat> {
    list.iter()
        .map(|s| {
            let b = base.iter().find(|x| x.property == s.property);
            let hb = b.is_some();
            Stat {
                property: s.property,
                base: overlay_opt(hb, b.and_then(|x| x.base.as_ref()), s.base.as_ref(), &0.0),
                modifier: overlay_opt(hb, b.and_then(|x| x.modifier.as_ref()), s.modifier.as_ref(), &0.0),
                current: s.current,
                regen: s.regen,
                combat_regen: s.combat_regen,
            }
        })
        .collect()
}

fn overlay_portrait(p: Option<&SavedPortrait>, base: Option<&SavedPortrait>) -> Option<SavedPortrait> {
    match p {
        Some(p) => {
            let hb = base.is_some();
            Some(SavedPortrait {
                pitch: overlay_opt(hb, base.and_then(|b| b.pitch.as_ref()), p.pitch.as_ref(), &0.0),
                yaw: overlay_opt(hb, base.and_then(|b| b.yaw.as_ref()), p.yaw.as_ref(), &0.0),
                tint: overlay_opt(hb, base.and_then(|b| b.tint.as_ref()), p.tint.as_ref(), &0.0),
                expression: overlay_opt(
                    hb,
                    base.and_then(|b| b.expression.as_ref()),
                    p.expression.as_ref(),
                    &0.0,
                ),
                distance: p.distance.or_else(|| base.and_then(|b| b.distance)),
                position_h: overlay_opt(
                    hb,
                    base.and_then(|b| b.position_h.as_ref()),
                    p.position_h.as_ref(),
                    &0.0,
                ),
                position_v: overlay_opt(
                    hb,
                    base.and_then(|b| b.position_v.as_ref()),
                    p.position_v.as_ref(),
                    &0.0,
                ),
            })
        }
        None => base.filter(|b| b.distance.is_none()).copied(),
    }
}

fn overlay_creature(
    c: &SavedCreature,
    base: Option<&SavedCreature>,
    alloc: &mut IdAlloc,
    is_hero: bool,
) -> SavedCreature {
    let hb = base.is_some();
    let ba = base.map(|b| &b.appearance);
    let app = &c.appearance;
    let appearance = SavedAppearance {
        kind: app.kind,
        gender: app.gender,
        original: app.original,
        gore: overlay_opt(hb, ba.and_then(|x| x.gore.as_ref()), app.gore.as_ref(), &0.0),
        decapitated: overlay_opt(
            hb,
            ba.and_then(|x| x.decapitated.as_ref()),
            app.decapitated.as_ref(),
            &false,
        ),
        heraldry: overlay_opt_vec(hb, ba.and_then(|x| x.heraldry.as_ref()), app.heraldry.as_ref()),
        morph_name: overlay_str(hb, ba.and_then(|x| x.morph_name.as_ref()), app.morph_name.as_ref()),
    };
    SavedCreature {
        plot_giver: overlay_opt(
            hb,
            base.and_then(|b| b.plot_giver.as_ref()),
            c.plot_giver.as_ref(),
            &false,
        ),
        id: overlay_id(hb, base.and_then(|b| b.id), c.id, alloc, !is_hero),
        template: overlay_str(hb, base.and_then(|b| b.template.as_ref()), c.template.as_ref()),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), c.tag.as_ref()),
        position: overlay_opt(
            hb,
            base.and_then(|b| b.position.as_ref()),
            c.position.as_ref(),
            &[0.0; 3],
        ),
        orientation: overlay_opt(
            hb,
            base.and_then(|b| b.orientation.as_ref()),
            c.orientation.as_ref(),
            &IDENTITY,
        ),
        looping_animation: c.looping_animation,
        active: overlay_opt(hb, base.and_then(|b| b.active.as_ref()), c.active.as_ref(), &false),
        follower_state: overlay_opt(
            hb,
            base.and_then(|b| b.follower_state.as_ref()),
            c.follower_state.as_ref(),
            &0,
        ),
        event_script: overlay_str(hb, base.and_then(|b| b.event_script.as_ref()), c.event_script.as_ref()),
        name_strref: overlay_no_strref(base.and_then(|b| b.name_strref), c.name_strref),
        name: c.name.as_ref().filter(|n| !n.is_empty()).cloned(),
        immortal: overlay_opt(hb, base.and_then(|b| b.immortal.as_ref()), c.immortal.as_ref(), &false),
        plot: overlay_opt(hb, base.and_then(|b| b.plot.as_ref()), c.plot.as_ref(), &false),
        group: overlay_opt(hb, base.and_then(|b| b.group.as_ref()), c.group.as_ref(), &0),
        team: overlay_opt(hb, base.and_then(|b| b.team.as_ref()), c.team.as_ref(), &NO_TEAM),
        race: overlay_opt(hb, base.and_then(|b| b.race.as_ref()), c.race.as_ref(), &0),
        rank: overlay_opt(hb, base.and_then(|b| b.rank.as_ref()), c.rank.as_ref(), &0),
        importance: overlay_opt(
            hb,
            base.and_then(|b| b.importance.as_ref()),
            c.importance.as_ref(),
            &LOADER_IMPORTANCE,
        ),
        no_perm_death: c.no_perm_death,
        time_since_death: c.time_since_death,
        body_bag_id: overlay_no_object(hb, base.and_then(|b| b.body_bag_id), c.body_bag_id),
        stealth: overlay_opt(hb, base.and_then(|b| b.stealth.as_ref()), c.stealth.as_ref(), &0),
        items_scaled: overlay_opt(
            hb,
            base.and_then(|b| b.items_scaled.as_ref()),
            c.items_scaled.as_ref(),
            &false,
        ),
        can_level_up: overlay_opt(
            hb,
            base.and_then(|b| b.can_level_up.as_ref()),
            c.can_level_up.as_ref(),
            &0,
        ),
        controllable: overlay_opt(
            hb,
            base.and_then(|b| b.controllable.as_ref()),
            c.controllable.as_ref(),
            &false,
        ),
        interactive: overlay_opt(
            hb,
            base.and_then(|b| b.interactive.as_ref()),
            c.interactive.as_ref(),
            &false,
        ),
        trackable: overlay_opt(
            hb,
            base.and_then(|b| b.trackable.as_ref()),
            c.trackable.as_ref(),
            &false,
        ),
        non_party: overlay_opt(
            hb,
            base.and_then(|b| b.non_party.as_ref()),
            c.non_party.as_ref(),
            &false,
        ),
        follower_substate: overlay_opt(
            hb,
            base.and_then(|b| b.follower_substate.as_ref()),
            c.follower_substate.as_ref(),
            &0,
        ),
        follower_locked: overlay_opt(
            hb,
            base.and_then(|b| b.follower_locked.as_ref()),
            c.follower_locked.as_ref(),
            &false,
        ),
        follower_follow: overlay_opt(
            hb,
            base.and_then(|b| b.follower_follow.as_ref()),
            c.follower_follow.as_ref(),
            &false,
        ),
        roam_radius: overlay_opt(
            hb,
            base.and_then(|b| b.roam_radius.as_ref()),
            c.roam_radius.as_ref(),
            &0.0,
        ),
        roam_center: overlay_opt(
            hb,
            base.and_then(|b| b.roam_center.as_ref()),
            c.roam_center.as_ref(),
            &[0.0; 3],
        ),
        pool_name: overlay_str(hb, base.and_then(|b| b.pool_name.as_ref()), c.pool_name.as_ref()),
        pool_available: c.pool_available,
        has_stats: c.has_stats,
        spells: c.spells.clone(),
        talents: c.talents.clone(),
        skills: c.skills.clone(),
        modal_abilities: c.modal_abilities.clone(),
        stats: overlay_stats(&c.stats, base.map_or(&[], |b| b.stats.as_slice())),
        heroic_stats: overlay_stats(&c.heroic_stats, base.map_or(&[], |b| b.heroic_stats.as_slice())),
        heroic_party_stats: overlay_stats(
            &c.heroic_party_stats,
            base.map_or(&[], |b| b.heroic_party_stats.as_slice()),
        ),
        quickslots: c.quickslots.clone(),
        has_quickbar: c.has_quickbar,
        current_quickbar: overlay_opt(
            hb,
            base.and_then(|b| b.current_quickbar.as_ref()),
            c.current_quickbar.as_ref(),
            &0,
        ),
        quickbar_locked: overlay_opt(
            hb,
            base.and_then(|b| b.quickbar_locked.as_ref()),
            c.quickbar_locked.as_ref(),
            &false,
        ),
        auto_level_up: overlay_opt(
            hb,
            base.and_then(|b| b.auto_level_up.as_ref()),
            c.auto_level_up.as_ref(),
            &0,
        ),
        module_names: overlay_str(hb, base.and_then(|b| b.module_names.as_ref()), c.module_names.as_ref()),
        module_overrides: overlay_str(
            hb,
            base.and_then(|b| b.module_overrides.as_ref()),
            c.module_overrides.as_ref(),
        ),
        appearance,
        equipment_set: overlay_opt(
            hb,
            base.and_then(|b| b.equipment_set.as_ref()),
            c.equipment_set.as_ref(),
            &0,
        ),
        equipment: overlay_opt_items(hb, base.and_then(|b| b.equipment.as_ref()), c.equipment.as_ref(), alloc),
        backpack: overlay_opt_items(hb, base.and_then(|b| b.backpack.as_ref()), c.backpack.as_ref(), alloc),
        plot_items: overlay_opt_items(
            hb,
            base.and_then(|b| b.plot_items.as_ref()),
            c.plot_items.as_ref(),
            alloc,
        ),
        money: overlay_opt(hb, base.and_then(|b| b.money.as_ref()), c.money.as_ref(), &0),
        effects: overlay_effects(&c.effects, base.map_or(&[], |b| b.effects.as_slice())),
        vars: c.vars.clone(),
        morph: c.morph.clone(),
        sound_set: overlay_str(hb, base.and_then(|b| b.sound_set.as_ref()), c.sound_set.as_ref()),
        class_ranks: overlay_opt_vec(hb, base.and_then(|b| b.class_ranks.as_ref()), c.class_ranks.as_ref()),
        commands: c.commands.clone(),
        current_command: c.current_command.clone(),
        current_subactions: c.current_subactions.clone(),
        tactics: c.tactics.clone(),
        portrait: overlay_portrait(c.portrait.as_ref(), base.and_then(|b| b.portrait.as_ref())),
    }
}

fn overlay_quests(list: &[SavedQuest], base: &[SavedQuest]) -> Vec<SavedQuest> {
    list.iter()
        .enumerate()
        .map(|(idx, q)| {
            let b = base.get(idx).filter(|x| x.resref == q.resref);
            SavedQuest {
                title: overlay_no_strref(b.and_then(|x| x.title), q.title),
                text: overlay_no_strref(b.and_then(|x| x.text), q.text),
                ..q.clone()
            }
        })
        .collect()
}

fn overlay_campaign(c: &SavedCampaign, base: &SavedCampaign) -> SavedCampaign {
    let mut world_map_pin_names = c.world_map_pin_names.clone();
    for (m, t, sr) in &base.world_map_pin_names {
        if *sr == NO_STRREF
            && c.world_map_pins.iter().any(|(pm, pt, _)| pm == m && pt == t)
            && !world_map_pin_names.iter().any(|(nm, nt, _)| nm == m && nt == t)
        {
            world_map_pin_names.push((m.clone(), t.clone(), *sr));
        }
    }
    SavedCampaign {
        journal_active: overlay_quests(&c.journal_active, &base.journal_active),
        journal_completed: overlay_quests(&c.journal_completed, &base.journal_completed),
        journal_bare: overlay_quests(&c.journal_bare, &base.journal_bare),
        world_map_pin_names,
        journal_story_text: overlay_no_strref(base.journal_story_text, c.journal_story_text),
        ..c.clone()
    }
}

fn overlay_party(p: &SavedParty, base: Option<&SavedParty>, alloc: &mut IdAlloc) -> SavedParty {
    let hb = base.is_some();
    let base_pool = base.map_or(&[][..], |b| b.pool.as_slice());
    let selected = if hb && base.is_some_and(|b| b.selected == NO_OBJECT) && p.selected == 0 {
        NO_OBJECT
    } else {
        p.selected
    };
    let mut approval_desc = p.approval_desc.clone();
    if let Some(b) = base {
        for &(id, sr) in &b.approval_desc {
            if sr == NO_STRREF
                && p.approval.iter().any(|&(aid, _)| aid == id)
                && !approval_desc.iter().any(|&(did, _)| did == id)
            {
                approval_desc.push((id, sr));
            }
        }
    }
    SavedParty {
        id: p.id,
        pool: p
            .pool
            .iter()
            .map(|c| {
                let b =
                    c.id.filter(|&id| id != 0)
                        .and_then(|id| base_pool.iter().find(|x| x.id == Some(id)));
                overlay_creature(c, b, alloc, false)
            })
            .collect(),
        backpack: overlay_opt_items(hb, base.and_then(|b| b.backpack.as_ref()), p.backpack.as_ref(), alloc),
        plot_items: overlay_opt_items(
            hb,
            base.and_then(|b| b.plot_items.as_ref()),
            p.plot_items.as_ref(),
            alloc,
        ),
        money: overlay_opt(hb, base.and_then(|b| b.money.as_ref()), p.money.as_ref(), &0),
        max_items: p.max_items,
        recipes: overlay_opt_vec(hb, base.and_then(|b| b.recipes.as_ref()), p.recipes.as_ref()),
        selected,
        leader: overlay_opt(hb, base.and_then(|b| b.leader.as_ref()), p.leader.as_ref(), &0),
        approval: p.approval.clone(),
        approval_desc,
        picker_gui_status: p.picker_gui_status,
        hold_positions: p.hold_positions,
        run_in_drive_mode: p.run_in_drive_mode,
        quickbar_locked: p.quickbar_locked,
        auto_level_default: p.auto_level_default,
        backpack_sort: overlay_opt(
            hb,
            base.and_then(|b| b.backpack_sort.as_ref()),
            p.backpack_sort.as_ref(),
            &0,
        ),
        quickbar_expand: overlay_opt(
            hb,
            base.and_then(|b| b.quickbar_expand.as_ref()),
            p.quickbar_expand.as_ref(),
            &0.0,
        ),
        stored_items: p.stored_items.clone(),
        new_items: p.new_items.clone(),
        plots: p.plots.clone(),
        seen_lines: p.seen_lines.clone(),
        unread_codex: p.unread_codex.clone(),
    }
}

fn overlay_placeable(p: &SavedPlaceable, base: Option<&SavedPlaceable>, alloc: &mut IdAlloc) -> SavedPlaceable {
    let hb = base.is_some();
    SavedPlaceable {
        plot_giver: overlay_opt(
            hb,
            base.and_then(|b| b.plot_giver.as_ref()),
            p.plot_giver.as_ref(),
            &false,
        ),
        id: overlay_id(hb, base.and_then(|b| b.id), p.id, alloc, true),
        template: overlay_str(hb, base.and_then(|b| b.template.as_ref()), p.template.as_ref()),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), p.tag.as_ref()),
        position: overlay_opt(
            hb,
            base.and_then(|b| b.position.as_ref()),
            p.position.as_ref(),
            &[0.0; 3],
        ),
        orientation: overlay_opt(
            hb,
            base.and_then(|b| b.orientation.as_ref()),
            p.orientation.as_ref(),
            &IDENTITY,
        ),
        state: overlay_opt(hb, base.and_then(|b| b.state.as_ref()), p.state.as_ref(), &0),
        useable: overlay_opt(hb, base.and_then(|b| b.useable.as_ref()), p.useable.as_ref(), &false),
        active: overlay_opt(hb, base.and_then(|b| b.active.as_ref()), p.active.as_ref(), &false),
        immortal: overlay_opt(hb, base.and_then(|b| b.immortal.as_ref()), p.immortal.as_ref(), &false),
        plot: overlay_opt(hb, base.and_then(|b| b.plot.as_ref()), p.plot.as_ref(), &false),
        health: overlay_opt(hb, base.and_then(|b| b.health.as_ref()), p.health.as_ref(), &0),
        max_health: overlay_opt(hb, base.and_then(|b| b.max_health.as_ref()), p.max_health.as_ref(), &0),
        event_script: overlay_str(hb, base.and_then(|b| b.event_script.as_ref()), p.event_script.as_ref()),
        items: overlay_items(&p.items, base.map_or(&[], |b| b.items.as_slice()), alloc),
        max_items: p.max_items,
        treasure_group: overlay_opt(
            hb,
            base.and_then(|b| b.treasure_group.as_ref()),
            p.treasure_group.as_ref(),
            &0,
        ),
        rank: overlay_opt(hb, base.and_then(|b| b.rank.as_ref()), p.rank.as_ref(), &0),
        team: overlay_opt(hb, base.and_then(|b| b.team.as_ref()), p.team.as_ref(), &NO_TEAM),
        pick_lock: overlay_opt(hb, base.and_then(|b| b.pick_lock.as_ref()), p.pick_lock.as_ref(), &0),
        trap_detected: overlay_opt(
            hb,
            base.and_then(|b| b.trap_detected.as_ref()),
            p.trap_detected.as_ref(),
            &false,
        ),
        detect_check: p.detect_check,
        disarm_check: p.disarm_check,
        name_strref: overlay_no_strref(base.and_then(|b| b.name_strref), p.name_strref),
        name_text: p.name_text.as_ref().filter(|t| !t.is_empty()).cloned(),
        body_bag: overlay_opt(hb, base.and_then(|b| b.body_bag.as_ref()), p.body_bag.as_ref(), &false),
        lootable_object: overlay_no_object(hb, base.and_then(|b| b.lootable_object), p.lootable_object),
        lootable_appearance: p.lootable_appearance,
        interaction_radius: p.interaction_radius,
        effects: overlay_effects(&p.effects, base.map_or(&[], |b| b.effects.as_slice())),
        vars: p.vars.clone(),
        commands: p.commands.clone(),
        current_command: p.current_command.clone(),
        current_subactions: p.current_subactions.clone(),
        source: base.map_or(p.source, |b| b.source),
    }
}

fn overlay_music(m: Option<&SavedMusic>, base: Option<&SavedMusic>) -> Option<SavedMusic> {
    m.map(|m| {
        let hb = base.is_some();
        SavedMusic {
            enter_state: overlay_opt(
                hb,
                base.and_then(|b| b.enter_state.as_ref()),
                m.enter_state.as_ref(),
                &0,
            ),
            exit_state: overlay_opt(hb, base.and_then(|b| b.exit_state.as_ref()), m.exit_state.as_ref(), &0),
            enter_delay_s: overlay_opt(
                hb,
                base.and_then(|b| b.enter_delay_s.as_ref()),
                m.enter_delay_s.as_ref(),
                &0.0,
            ),
            exit_delay_s: overlay_opt(
                hb,
                base.and_then(|b| b.exit_delay_s.as_ref()),
                m.exit_delay_s.as_ref(),
                &0.0,
            ),
        }
    })
}

fn overlay_trigger(t: &SavedTrigger, base: Option<&SavedTrigger>, whole: bool, alloc: &mut IdAlloc) -> SavedTrigger {
    let hb = base.is_some();
    let trigger_type = match (base.and_then(|b| b.trigger_type), t.trigger_type) {
        (None, Some(0)) if hb => None,
        (Some(bt), Some(0)) if !(0..=5).contains(&bt) => Some(bt),
        (_, tt) => tt,
    };
    SavedTrigger {
        id: overlay_id(hb, base.and_then(|b| b.id), t.id, alloc, true),
        kind: t.kind.clone(),
        template: overlay_str(hb, base.and_then(|b| b.template.as_ref()), t.template.as_ref()),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), t.tag.as_ref()),
        position: overlay_opt(
            hb,
            base.and_then(|b| b.position.as_ref()),
            t.position.as_ref(),
            &[0.0; 3],
        ),
        orientation: overlay_opt(
            hb,
            base.and_then(|b| b.orientation.as_ref()),
            t.orientation.as_ref(),
            &IDENTITY,
        ),
        active: overlay_opt(hb, base.and_then(|b| b.active.as_ref()), t.active.as_ref(), &false),
        event_script: overlay_str(hb, base.and_then(|b| b.event_script.as_ref()), t.event_script.as_ref()),
        geometry: if whole {
            t.geometry.clone()
        } else {
            base.map_or_default(|b| b.geometry.clone())
        },
        vars: t.vars.clone(),
        commands: t.commands.clone(),
        current_command: t.current_command.clone(),
        current_subactions: t.current_subactions.clone(),
        reverb: t.reverb.clone(),
        sounds: t.sounds.clone(),
        music: overlay_music(t.music.as_ref(), base.and_then(|b| b.music.as_ref())),
        trigger_type,
        detect_check: t.detect_check,
        disarm_check: t.disarm_check,
    }
}

fn overlay_aoe(e: &SavedAoe, base: Option<&SavedAoe>, alloc: &mut IdAlloc) -> SavedAoe {
    let hb = base.is_some();
    let flags = match (base, e.flags) {
        (Some(b), Some(f)) if b.flags.is_none() && f == b.flags_loaded().unwrap_or(0) => None,
        (_, f) => f,
    };
    let id = match e.id {
        None => base.and_then(|b| b.id),
        Some(NO_OBJECT) if hb && base.is_some_and(|b| b.id.is_none()) => None,
        Some(0) => Some(alloc.next()),
        Some(v) => Some(v),
    };
    SavedAoe {
        id,
        position: overlay_opt(
            hb,
            base.and_then(|b| b.position.as_ref()),
            e.position.as_ref(),
            &[0.0; 3],
        ),
        orientation: overlay_opt(
            hb,
            base.and_then(|b| b.orientation.as_ref()),
            e.orientation.as_ref(),
            &IDENTITY,
        ),
        event_script: overlay_str(hb, base.and_then(|b| b.event_script.as_ref()), e.event_script.as_ref()),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), e.tag.as_ref()),
        row: overlay_opt(hb, base.and_then(|b| b.row.as_ref()), e.row.as_ref(), &0),
        shape: overlay_opt(hb, base.and_then(|b| b.shape.as_ref()), e.shape.as_ref(), &0),
        radius: overlay_opt(hb, base.and_then(|b| b.radius.as_ref()), e.radius.as_ref(), &0.0),
        width: overlay_opt(hb, base.and_then(|b| b.width.as_ref()), e.width.as_ref(), &0.0),
        length: overlay_opt(hb, base.and_then(|b| b.length.as_ref()), e.length.as_ref(), &0.0),
        creator: overlay_no_object(hb, base.and_then(|b| b.creator), e.creator),
        duration_ms: overlay_opt(
            hb,
            base.and_then(|b| b.duration_ms.as_ref()),
            e.duration_ms.as_ref(),
            &0,
        ),
        duration_type: overlay_opt(
            hb,
            base.and_then(|b| b.duration_type.as_ref()),
            e.duration_type.as_ref(),
            &0,
        ),
        linked: overlay_opt(hb, base.and_then(|b| b.linked.as_ref()), e.linked.as_ref(), &false),
        ability: overlay_opt(hb, base.and_then(|b| b.ability.as_ref()), e.ability.as_ref(), &0),
        flags,
        stationary: overlay_opt(
            hb,
            base.and_then(|b| b.stationary.as_ref()),
            e.stationary.as_ref(),
            &false,
        ),
    }
}

fn overlay_waypoint(w: &SavedWaypoint, base: Option<&SavedWaypoint>) -> SavedWaypoint {
    let hb = base.is_some();
    let map_note = w.map_note.as_ref().map(|n| {
        let bn = base.and_then(|b| b.map_note.as_ref());
        let text_string = if n.text_string.is_empty() {
            bn.map_or_default(|x| x.text_string.clone())
        } else {
            n.text_string.clone()
        };
        SavedMapNote {
            enabled: n.enabled,
            kind: n.kind,
            text: n.text.filter(|&sr| sr != NO_STRREF),
            text_string,
        }
    });
    SavedWaypoint {
        id: overlay_opt(hb, base.and_then(|b| b.id.as_ref()), w.id.as_ref(), &0),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), w.tag.as_ref()),
        position: overlay_opt(
            hb,
            base.and_then(|b| b.position.as_ref()),
            w.position.as_ref(),
            &[0.0; 3],
        ),
        orientation: overlay_opt(
            hb,
            base.and_then(|b| b.orientation.as_ref()),
            w.orientation.as_ref(),
            &IDENTITY,
        ),
        active: overlay_opt(hb, base.and_then(|b| b.active.as_ref()), w.active.as_ref(), &false),
        map_note,
    }
}

fn overlay_store(s: &SavedStore, base: Option<&SavedStore>, alloc: &mut IdAlloc) -> SavedStore {
    let hb = base.is_some();
    SavedStore {
        id: overlay_opt(hb, base.and_then(|b| b.id.as_ref()), s.id.as_ref(), &0),
        template: overlay_str(hb, base.and_then(|b| b.template.as_ref()), s.template.as_ref()),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), s.tag.as_ref()),
        position: overlay_opt(
            hb,
            base.and_then(|b| b.position.as_ref()),
            s.position.as_ref(),
            &[0.0; 3],
        ),
        event_script: overlay_str(hb, base.and_then(|b| b.event_script.as_ref()), s.event_script.as_ref()),
        markup: s.markup,
        markdown: s.markdown,
        gold: s.gold,
        max_buy_price: s.max_buy_price,
        will_not_buy: s.will_not_buy.clone(),
        will_only_buy: s.will_only_buy.clone(),
        items: overlay_items(&s.items, base.map_or(&[], |b| b.items.as_slice()), alloc),
        max_items: s.max_items,
    }
}

fn overlay_area(s: &SavedArea, base: Option<&SavedArea>, alloc: &mut IdAlloc) -> SavedArea {
    let base_placeables = base.map_or(&[][..], |b| b.placeables.as_slice());
    let base_creatures = base.map_or(&[][..], |b| b.creatures.as_slice());
    let base_triggers = base.map_or(&[][..], |b| b.triggers.as_slice());
    let base_waypoints = base.map_or(&[][..], |b| b.waypoints.as_slice());
    let base_stores = base.map_or(&[][..], |b| b.stores.as_slice());
    let base_aoes = base.map_or(&[][..], |b| b.aoe_objects.as_slice());

    let sound_objects = if !s.whole && s.sound_objects.is_empty() {
        base.map_or_default(|b| b.sound_objects.clone())
    } else {
        s.sound_objects.clone()
    };
    let aoe_objects = if !s.whole && s.aoe_objects.is_empty() {
        base.map_or_default(|b| b.aoe_objects.clone())
    } else {
        s.aoe_objects
            .iter()
            .map(|e| {
                let b =
                    e.id.filter(|&id| id != 0 && id != NO_OBJECT)
                        .and_then(|id| base_aoes.iter().find(|x| x.id == Some(id)));
                overlay_aoe(e, b, alloc)
            })
            .collect()
    };

    SavedArea {
        tag: s.tag.clone(),
        id: s.id,
        placeables: s
            .placeables
            .iter()
            .map(|p| {
                let b =
                    p.id.filter(|&id| id != 0)
                        .and_then(|id| base_placeables.iter().find(|x| x.id == Some(id)));
                overlay_placeable(p, b, alloc)
            })
            .collect(),
        creatures: s
            .creatures
            .iter()
            .map(|c| {
                let b =
                    c.id.filter(|&id| id != 0)
                        .and_then(|id| base_creatures.iter().find(|x| x.id == Some(id)));
                overlay_creature(c, b, alloc, false)
            })
            .collect(),
        triggers: s
            .triggers
            .iter()
            .enumerate()
            .map(|(idx, t)| {
                let b =
                    t.id.filter(|&id| id != 0)
                        .and_then(|id| base_triggers.iter().find(|x| x.id == Some(id)))
                        .or_else(|| base_triggers.get(idx).filter(|x| x.tag == t.tag));
                overlay_trigger(t, b, s.whole, alloc)
            })
            .collect(),
        waypoints: s
            .waypoints
            .iter()
            .map(|w| {
                let b =
                    w.id.filter(|&id| id != 0)
                        .and_then(|id| base_waypoints.iter().find(|x| x.id == Some(id)));
                overlay_waypoint(w, b)
            })
            .collect(),
        rooms_viewed: s.rooms_viewed.clone(),
        effects: overlay_effects(&s.effects, base.map_or(&[], |b| b.effects.as_slice())),
        vars: s.vars.clone(),
        aoe_objects,
        sound_objects,
        stores: s
            .stores
            .iter()
            .enumerate()
            .map(|(idx, st)| {
                let b = st
                    .id
                    .filter(|&id| id != 0)
                    .and_then(|id| base_stores.iter().find(|x| x.id == Some(id)))
                    .or_else(|| {
                        base_stores
                            .get(idx)
                            .filter(|x| x.tag == st.tag && x.template == st.template)
                    });
                overlay_store(st, b, alloc)
            })
            .collect(),
        explored: s.explored.clone(),
        min_creature_importance: s.min_creature_importance,
        whole: true,
    }
}

fn visit_id(seen: &mut HashSet<u32>, dups: &mut Vec<u32>, id: Option<u32>) {
    if let Some(id) = id
        && id != 0
        && id != NO_OBJECT
        && !seen.insert(id)
        && !dups.contains(&id)
    {
        dups.push(id);
    }
}

fn visit_item_ids(seen: &mut HashSet<u32>, dups: &mut Vec<u32>, items: &[SavedItem]) {
    for i in items {
        visit_id(seen, dups, i.id);
    }
}

fn visit_creature_ids(seen: &mut HashSet<u32>, dups: &mut Vec<u32>, c: &SavedCreature) {
    visit_id(seen, dups, c.id);
    if let Some(eq) = &c.equipment {
        visit_item_ids(seen, dups, eq);
    }
    if let Some(bp) = &c.backpack {
        visit_item_ids(seen, dups, bp);
    }
    if let Some(pi) = &c.plot_items {
        visit_item_ids(seen, dups, pi);
    }
}

fn collect_duplicate_ids(save: &Save) -> Vec<u32> {
    let mut seen = HashSet::new();
    let mut dups = Vec::new();
    if let Some(h) = &save.hero {
        visit_creature_ids(&mut seen, &mut dups, h);
    }
    if let Some(p) = &save.party {
        for c in &p.pool {
            visit_creature_ids(&mut seen, &mut dups, c);
        }
        if let Some(bp) = &p.backpack {
            visit_item_ids(&mut seen, &mut dups, bp);
        }
        if let Some(pi) = &p.plot_items {
            visit_item_ids(&mut seen, &mut dups, pi);
        }
    }
    for a in &save.areas {
        for c in &a.creatures {
            visit_creature_ids(&mut seen, &mut dups, c);
        }
        for p in &a.placeables {
            visit_id(&mut seen, &mut dups, p.id);
            visit_item_ids(&mut seen, &mut dups, &p.items);
        }
        for s in &a.stores {
            visit_item_ids(&mut seen, &mut dups, &s.items);
        }
    }
    dups
}

/// Overlays `save` onto `original` (an existing `.das` or [`super::blank`]), returning the original bytes verbatim
/// when the overlaid save equals the parsed base.
pub fn write_original(save: &Save, original: &[u8]) -> Result<Written, String> {
    let base = Save::parse(original).map_err(|e| e.to_string())?;
    let mut alloc = IdAlloc::new(save, &base);

    let hero = match (&save.hero, &base.hero) {
        (Some(h), b) => Some(overlay_creature(h, b.as_ref(), &mut alloc, true)),
        (None, b) => b.clone(),
    };
    let party = save
        .party
        .as_ref()
        .map(|p| overlay_party(p, base.party.as_ref(), &mut alloc));

    // Preserve base areas in order, overlaying any area held by the model, then append new areas.
    let mut areas = Vec::with_capacity(base.areas.len().max(save.areas.len()));
    for ba in &base.areas {
        if let Some(sa) = save
            .areas
            .iter()
            .find(|a| a.tag.eq_ignore_ascii_case(&ba.tag))
            .filter(|a| a.used())
        {
            areas.push(overlay_area(sa, Some(ba), &mut alloc));
        } else {
            areas.push(ba.clone());
        }
    }
    for sa in &save.areas {
        if sa.used() && !areas.iter().any(|a| a.tag.eq_ignore_ascii_case(&sa.tag)) {
            areas.push(overlay_area(sa, None, &mut alloc));
        }
    }

    let build = if save.version.build >= 0 {
        save.version.build
    } else if base.version.build >= 0 {
        base.version.build
    } else {
        DEFAULT_BUILD_NUMBER
    };
    let save_version = if save.version.save_version >= 0 {
        save.version.save_version
    } else if base.version.save_version >= 0 {
        base.version.save_version
    } else {
        DEFAULT_SAVE_VERSION
    };

    let (map_zoom, map_legend) = match (save.map_zoom, save.map_legend) {
        (None, None) => (base.map_zoom, base.map_legend),
        (Some(z), l) if base.map_zoom.is_none() && z == 1.0 && !l.unwrap_or(false) => (None, None),
        (z, l) => {
            let zoom = z.or(base.map_zoom);
            let legend = if base.map_zoom.is_some() && base.map_legend.is_none() && !l.unwrap_or(false) {
                None
            } else {
                l.or(base.map_legend)
            };
            (zoom, legend)
        }
    };

    let next_effect_id = match save.next_effect_id {
        None => base.next_effect_id,
        Some(v) if base.next_effect_id.is_none() && (v == LOADER_NEXT_EFFECT_ID || v == 0) => None,
        Some(v) => Some(v),
    };

    let add_ins = if base.add_ins.is_empty() {
        save.add_ins.clone()
    } else if save.add_ins.is_empty() {
        base.add_ins.clone()
    } else {
        save.add_ins.clone()
    };

    let mut id_pools = if base.id_pools.is_empty() {
        save.id_pools.clone()
    } else {
        let mut pools = base.id_pools.clone();
        for &(group, last_id) in &save.id_pools {
            let matched = if group == OBJECT_GROUP {
                pools
                    .iter()
                    .rposition(|(g, last)| *g == OBJECT_GROUP && OBJECT_IDS.contains(last))
                    .or_else(|| pools.iter().rposition(|(g, _)| *g == OBJECT_GROUP))
            } else {
                pools.iter().rposition(|(g, _)| *g == group)
            };
            if let Some(index) = matched {
                if last_id > pools[index].1 {
                    pools[index].1 = last_id;
                }
            } else {
                pools.push((group, last_id));
            }
        }
        pools
    };
    if alloc.allocated > 0 || save.last_object_id() != base.last_object_id() {
        let target = alloc.last_id;
        if target > 0 {
            if let Some(entry) = id_pools
                .iter_mut()
                .rev()
                .find(|(g, last)| *g == OBJECT_GROUP && OBJECT_IDS.contains(last))
            {
                entry.1 = target;
            } else if let Some(entry) = id_pools.iter_mut().rev().find(|(g, _)| *g == OBJECT_GROUP) {
                entry.1 = target;
            } else {
                id_pools.push((OBJECT_GROUP, target));
            }
        }
    }

    let out = Save {
        campaign: overlay_campaign(&save.campaign, &base.campaign),
        hero,
        party,
        areas,
        seconds_played: save.seconds_played,
        version: Version {
            build,
            save_version,
            cheat_used: save.version.cheat_used,
        },
        map_zoom,
        map_legend,
        add_ins,
        world_timer: save.world_timer,
        next_effect_id,
        id_pools,
        events: save.events.clone(),
        story: save.story.clone().or_else(|| base.story.clone()),
    };

    if out == base {
        return Ok(Written {
            bytes: original.to_vec(),
            ..Written::default()
        });
    }

    let duplicate_ids = collect_duplicate_ids(&out);
    let bytes = write_save(&out);
    Ok(Written {
        bytes,
        report: String::new(),
        duplicate_ids,
        created: alloc.allocated,
        removed: 0,
        renumbered: 0,
        unwritten: 0,
    })
}

impl Save {
    /// The save as the original's file: `original` (the `.das` this save was read from, or [`super::blank`]) with
    /// this model's state written into it.
    pub fn write_original(&self, original: &[u8]) -> Result<Written, String> {
        write_original(self, original)
    }
}

impl Meta {
    /// The metadata of a save written: `original`'s (the base slot's `.das.met`) with this one's fields set, or with
    /// no original blank metadata with them set.
    pub fn write(&self, original: Option<&[u8]>) -> Result<Vec<u8>, String> {
        let base = match original {
            Some(bytes) if !bytes.is_empty() => Some((bytes, Self::parse(bytes).map_err(|e| e.to_string())?)),
            _ => None,
        };
        let (default_story, default_modules, default_overrides) = match &base {
            Some((_, b)) => (b.story.clone(), b.modules.clone(), b.module_overrides.clone()),
            None => (String::new(), "single player;".to_owned(), "SP;".to_owned()),
        };
        let story = if self.story.is_empty() {
            default_story
        } else {
            self.story.clone()
        };
        let (modules, module_overrides) = if self.modules.is_empty() {
            (default_modules, default_overrides)
        } else {
            (self.modules.clone(), self.module_overrides.clone())
        };
        let out = Self {
            area: self.area.clone(),
            character: self.character.clone(),
            name: self.name.clone(),
            seconds_played: self.seconds_played,
            level: self.level,
            class: self.class,
            gender: self.gender,
            race: self.race,
            background: self.background,
            story,
            modules,
            module_overrides,
        };
        if let Some((orig, b)) = base
            && out == b
        {
            return Ok(orig.to_vec());
        }
        Ok(write_metadata(&out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::write::blank;

    fn make_save(hero: SavedCreature, areas: Vec<SavedArea>) -> Save {
        Save::from_parts(SavedCampaign::default(), hero, SavedParty::default(), areas, 0, 0)
    }

    #[test]
    fn unlinked_objects_without_base_write_no_object() {
        let blank_bytes = blank();
        let save = make_save(
            SavedCreature {
                id: Some(100),
                template: Some("player".into()),
                tag: Some("player".into()),
                body_bag_id: None,
                ..Default::default()
            },
            vec![SavedArea {
                tag: "test_area".into(),
                id: 200,
                whole: true,
                creatures: vec![SavedCreature {
                    id: Some(201),
                    template: Some("gen_cr_enemy".into()),
                    body_bag_id: None,
                    ..Default::default()
                }],
                placeables: vec![SavedPlaceable {
                    id: Some(202),
                    template: Some("plc_chest".into()),
                    lootable_object: None,
                    ..Default::default()
                }],
                aoe_objects: vec![
                    SavedAoe {
                        id: Some(203),
                        creator: Some(NO_OBJECT),
                        ..Default::default()
                    },
                    SavedAoe {
                        id: Some(204),
                        creator: Some(0),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }],
        );

        let written = save.write_original(&blank_bytes).expect("written");
        let parsed = Save::parse(&written.bytes).expect("parsed");
        assert_eq!(parsed.hero.as_ref().unwrap().body_bag_id, Some(NO_OBJECT));
        assert_eq!(parsed.areas[0].creatures[0].body_bag_id, Some(NO_OBJECT));
        assert_eq!(parsed.areas[0].placeables[0].lootable_object, Some(NO_OBJECT));
        assert_eq!(parsed.areas[0].aoe_objects[0].creator, Some(NO_OBJECT));
        assert_eq!(parsed.areas[0].aoe_objects[1].creator, Some(NO_OBJECT));
    }

    #[test]
    fn clearing_linked_object_ids_writes_no_object_over_base() {
        let blank_bytes = blank();
        let linked = make_save(
            SavedCreature {
                id: Some(100),
                template: Some("player".into()),
                tag: Some("player".into()),
                body_bag_id: Some(202),
                ..Default::default()
            },
            vec![SavedArea {
                tag: "test_area".into(),
                id: 200,
                whole: true,
                creatures: vec![SavedCreature {
                    id: Some(201),
                    template: Some("gen_cr_enemy".into()),
                    body_bag_id: Some(202),
                    ..Default::default()
                }],
                placeables: vec![SavedPlaceable {
                    id: Some(202),
                    template: Some("gen_ip_bodybag".into()),
                    body_bag: Some(true),
                    lootable_object: Some(201),
                    ..Default::default()
                }],
                ..Default::default()
            }],
        );
        let first = linked.write_original(&blank_bytes).expect("linked written");

        let mut cleared = linked;
        cleared.hero.as_mut().unwrap().body_bag_id = None;
        cleared.areas[0].creatures[0].body_bag_id = None;
        cleared.areas[0].placeables[0].lootable_object = None;
        let second = cleared.write_original(&first.bytes).expect("cleared written");
        let parsed = Save::parse(&second.bytes).expect("parsed");
        assert_eq!(parsed.hero.as_ref().unwrap().body_bag_id, Some(NO_OBJECT));
        assert_eq!(parsed.areas[0].creatures[0].body_bag_id, Some(NO_OBJECT));
        assert_eq!(parsed.areas[0].placeables[0].lootable_object, Some(NO_OBJECT));
    }
}
