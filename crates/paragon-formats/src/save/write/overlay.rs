//! Overlaying a [`Save`] or [`Meta`] model onto an existing `.das` / `.das.met` file, preserving untouched fields,
//! allocating fresh object ids for newly created objects (`id == Some(0)`), and returning the original bytes verbatim
//! whenever the overlaid save equals the parsed base.

use std::collections::{HashMap, HashSet};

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
    fn new(save: &Save, base: &Save) -> Self {
        let mut last_id = save.last_object_id().max(base.last_object_id());
        // The overlay can retain objects from either input, including whole
        // unloaded areas. A missing pool cursor does not make their IDs free.
        for source in [save, base] {
            visit_object_ids(source, |id| {
                if OBJECT_IDS.contains(&id) {
                    last_id = last_id.max(id);
                }
            });
        }
        Self { last_id, allocated: 0 }
    }

    fn next(&mut self) -> u32 {
        self.last_id = self.last_id.saturating_add(1);
        self.allocated += 1;
        self.last_id
    }
}

// The outer option records whether the base object exists, the inner one whether it has this field.
fn overlay_opt<T: Copy + PartialEq>(base: Option<Option<T>>, value: Option<T>, default: T) -> Option<T> {
    match (base, value) {
        (base, None) => base.flatten(),
        (Some(None), Some(v)) if v == default => None,
        (_, value) => value,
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
            let flags = overlay_opt(b.map(|x| x.flags), e.flags, 0);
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
        position: overlay_opt(base.map(|b| b.position), i.position, [0.0; 3]),
        cost: overlay_opt(base.map(|b| b.cost), i.cost, 0),
        base_cost: overlay_opt(base.map(|b| b.base_cost), i.base_cost, 0),
        // Kept as the model has it, never left out for a record that lacked it: `CCItem::LoadFromStruct` (0x00758340)
        // reads ItemStackSize with the item's own size for the default, which is not the 0 the writer leaves in a slot
        // the model has none for.
        stack: i.stack.or_else(|| base.and_then(|b| b.stack)),
        ability: overlay_opt(base.map(|b| b.ability), i.ability, 0),
        has_property_lists: base.unwrap_or(i).has_property_lists,
        properties: i.properties.clone(),
        powers: i.powers.clone(),
        property_effects: i.property_effects.clone(),
        property_vfx: i.property_vfx.clone(),
        subitems: i.subitems.clone(),
        crafting_recipe: overlay_opt(base.map(|b| b.crafting_recipe), i.crafting_recipe, 0),
        droppable: overlay_opt(base.map(|b| b.droppable), i.droppable, false),
        damaged: overlay_opt(base.map(|b| b.damaged), i.damaged, 0),
        irremovable: overlay_opt(base.map(|b| b.irremovable), i.irremovable, false),
        indestructible: overlay_opt(base.map(|b| b.indestructible), i.indestructible, false),
        stealable: overlay_opt(base.map(|b| b.stealable), i.stealable, false),
        infinite: overlay_opt(base.map(|b| b.infinite), i.infinite, false),
        plot: overlay_opt(base.map(|b| b.plot), i.plot, false),
        material: overlay_opt(base.map(|b| b.material), i.material, 0),
        vars: i.vars.clone(),
        effects: overlay_effects(&i.effects, base.map_or(&[], |b| b.effects.as_slice())),
        current_vfx: i.current_vfx,
        current_vfx_power: i.current_vfx_power,
        heraldry: i.heraldry,
    }
}

/// Match live objects to their first record in the previous save, in live order.
/// Missing IDs and zero (new objects) never inherit fields. Use an index only
/// for large lists, such as merchant stock or a populated area's placeables.
fn with_prior<'a, T>(
    live: &'a [T],
    base: &'a [T],
    id: impl Fn(&T) -> Option<u32> + 'a,
) -> impl Iterator<Item = (&'a T, Option<&'a T>)> {
    let index = (live.len().min(base.len()) >= 128).then(|| {
        let mut by_id = HashMap::with_capacity(base.len());
        for entry in base {
            if let Some(key) = id(entry) {
                by_id.entry(key).or_insert(entry);
            }
        }
        by_id
    });
    live.iter().map(move |entry| {
        let prior = id(entry).filter(|&key| key != 0).and_then(|key| match &index {
            Some(index) => index.get(&key).copied(),
            None => base.iter().find(|old| id(old) == Some(key)),
        });
        (entry, prior)
    })
}

fn overlay_items(list: &[SavedItem], base: &[SavedItem], alloc: &mut IdAlloc) -> Vec<SavedItem> {
    with_prior(list, base, |item| item.id)
        .map(|(item, old)| overlay_item(item, old, alloc))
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
            Stat {
                property: s.property,
                base: overlay_opt(b.map(|x| x.base), s.base, 0.0),
                modifier: overlay_opt(b.map(|x| x.modifier), s.modifier, 0.0),
                current: s.current,
                regen: s.regen,
                combat_regen: s.combat_regen,
            }
        })
        .collect()
}

fn overlay_portrait(p: Option<&SavedPortrait>, base: Option<&SavedPortrait>) -> Option<SavedPortrait> {
    match p {
        Some(p) => Some(SavedPortrait {
            pitch: overlay_opt(base.map(|b| b.pitch), p.pitch, 0.0),
            yaw: overlay_opt(base.map(|b| b.yaw), p.yaw, 0.0),
            tint: overlay_opt(base.map(|b| b.tint), p.tint, 0.0),
            expression: overlay_opt(base.map(|b| b.expression), p.expression, 0.0),
            distance: p.distance.or_else(|| base.and_then(|b| b.distance)),
            position_h: overlay_opt(base.map(|b| b.position_h), p.position_h, 0.0),
            position_v: overlay_opt(base.map(|b| b.position_v), p.position_v, 0.0),
        }),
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
        gore: overlay_opt(ba.map(|x| x.gore), app.gore, 0.0),
        decapitated: overlay_opt(ba.map(|x| x.decapitated), app.decapitated, false),
        heraldry: overlay_opt_vec(hb, ba.and_then(|x| x.heraldry.as_ref()), app.heraldry.as_ref()),
        morph_name: overlay_str(hb, ba.and_then(|x| x.morph_name.as_ref()), app.morph_name.as_ref()),
    };
    // The orientation, Active, the group, the team, Controllable, Interactive, Trackable and the follow flag are written
    // as the model has them, and never left out for a record that lacked them. `overlay_opt` leaves a field out where
    // the live value is the one a record without it loads as, which holds only for a value of 0: the writer leaves 0
    // in a slot the model has none for. These load as something else. `CCCreature::LoadFromStruct` (0x006BE980) reads
    // SavegamePartyMemberFollow with a default of 1, and SavegameGroupID, SavegameCreatureTrackable,
    // SavegameCreatureInteractive and SavegameCreatureControllable with the creature's own value for the default, as
    // `CCObject::LoadFromStruct` (0x00698ED0) reads the Orientation (a quaternion, only where the record has the
    // field), SavegameObjectActive and SavegameTeamID; the constructors start the group at -1, the team at none and
    // the four flags on (`CCObject` 0x00699670, `CCCreature` 0x006B9ED0), and a template may give others. So a
    // follower told to stay, a creature made inactive or one moved to group 0 keeps that over a record with no such
    // field, where leaving the 0 out gave the base's bytes back for the load to turn it on again; and one whose value
    // is on, -1 or the identity rotation is never written as the 0 of an empty slot (four zeros are no rotation).
    SavedCreature {
        plot_giver: overlay_opt(base.map(|b| b.plot_giver), c.plot_giver, false),
        id: overlay_id(hb, base.and_then(|b| b.id), c.id, alloc, !is_hero),
        template: overlay_str(hb, base.and_then(|b| b.template.as_ref()), c.template.as_ref()),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), c.tag.as_ref()),
        position: overlay_opt(base.map(|b| b.position), c.position, [0.0; 3]),
        orientation: c.orientation.or_else(|| base.and_then(|b| b.orientation)),
        interaction_radius: overlay_opt(base.map(|b| b.interaction_radius), c.interaction_radius, 0.0),
        looping_animation: c.looping_animation,
        active: c.active.or_else(|| base.and_then(|b| b.active)),
        follower_state: overlay_opt(base.map(|b| b.follower_state), c.follower_state, 0),
        event_script: overlay_str(hb, base.and_then(|b| b.event_script.as_ref()), c.event_script.as_ref()),
        name_strref: overlay_no_strref(base.and_then(|b| b.name_strref), c.name_strref),
        name: c.name.as_ref().filter(|n| !n.is_empty()).cloned(),
        immortal: overlay_opt(base.map(|b| b.immortal), c.immortal, false),
        plot: overlay_opt(base.map(|b| b.plot), c.plot, false),
        group: c.group.or_else(|| base.and_then(|b| b.group)),
        team: c.team.or_else(|| base.and_then(|b| b.team)),
        race: overlay_opt(base.map(|b| b.race), c.race, 0),
        rank: overlay_opt(base.map(|b| b.rank), c.rank, 0),
        importance: overlay_opt(base.map(|b| b.importance), c.importance, LOADER_IMPORTANCE),
        no_perm_death: c.no_perm_death,
        time_since_death: c.time_since_death,
        body_bag_id: overlay_no_object(hb, base.and_then(|b| b.body_bag_id), c.body_bag_id),
        stealth: overlay_opt(base.map(|b| b.stealth), c.stealth, 0),
        ghost: c.ghost.or_else(|| base.and_then(|b| b.ghost)),
        is_statue: c.is_statue.or_else(|| base.and_then(|b| b.is_statue)),
        treasure_category: c.treasure_category.or_else(|| base.and_then(|b| b.treasure_category)),
        can_change_equipment: c
            .can_change_equipment
            .or_else(|| base.and_then(|b| b.can_change_equipment)),
        show_as_ally_on_map: c
            .show_as_ally_on_map
            .or_else(|| base.and_then(|b| b.show_as_ally_on_map)),
        minimized_skill_headers: overlay_opt_vec(
            hb,
            base.and_then(|b| b.minimized_skill_headers.as_ref()),
            c.minimized_skill_headers.as_ref(),
        ),
        minimized_talent_headers: overlay_opt_vec(
            hb,
            base.and_then(|b| b.minimized_talent_headers.as_ref()),
            c.minimized_talent_headers.as_ref(),
        ),
        items_scaled: overlay_opt(base.map(|b| b.items_scaled), c.items_scaled, false),
        can_level_up: overlay_opt(base.map(|b| b.can_level_up), c.can_level_up, 0),
        controllable: c.controllable.or_else(|| base.and_then(|b| b.controllable)),
        interactive: c.interactive.or_else(|| base.and_then(|b| b.interactive)),
        trackable: c.trackable.or_else(|| base.and_then(|b| b.trackable)),
        non_party: overlay_opt(base.map(|b| b.non_party), c.non_party, false),
        follower_substate: overlay_opt(base.map(|b| b.follower_substate), c.follower_substate, 0),
        follower_locked: overlay_opt(base.map(|b| b.follower_locked), c.follower_locked, false),
        follower_follow: c.follower_follow.or_else(|| base.and_then(|b| b.follower_follow)),
        heartbeat_interval: overlay_opt(base.map(|b| b.heartbeat_interval), c.heartbeat_interval, 0.0),
        roam_radius: overlay_opt(base.map(|b| b.roam_radius), c.roam_radius, 0.0),
        roam_center: overlay_opt(base.map(|b| b.roam_center), c.roam_center, [0.0; 3]),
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
        current_quickbar: overlay_opt(base.map(|b| b.current_quickbar), c.current_quickbar, 0),
        quickbar_locked: overlay_opt(base.map(|b| b.quickbar_locked), c.quickbar_locked, false),
        auto_level_up: overlay_opt(base.map(|b| b.auto_level_up), c.auto_level_up, 0),
        module_names: overlay_str(hb, base.and_then(|b| b.module_names.as_ref()), c.module_names.as_ref()),
        module_overrides: overlay_str(
            hb,
            base.and_then(|b| b.module_overrides.as_ref()),
            c.module_overrides.as_ref(),
        ),
        appearance,
        equipment_set: overlay_opt(base.map(|b| b.equipment_set), c.equipment_set, 0),
        equipment: overlay_opt_items(hb, base.and_then(|b| b.equipment.as_ref()), c.equipment.as_ref(), alloc),
        backpack: overlay_opt_items(hb, base.and_then(|b| b.backpack.as_ref()), c.backpack.as_ref(), alloc),
        plot_items: overlay_opt_items(
            hb,
            base.and_then(|b| b.plot_items.as_ref()),
            c.plot_items.as_ref(),
            alloc,
        ),
        money: overlay_opt(base.map(|b| b.money), c.money, 0),
        max_items: c.max_items,
        recipes: overlay_opt_vec(hb, base.and_then(|b| b.recipes.as_ref()), c.recipes.as_ref()),
        effects: overlay_effects(&c.effects, base.map_or(&[], |b| b.effects.as_slice())),
        vars: c.vars.clone(),
        morph: c.morph.clone(),
        sound_set: overlay_str(hb, base.and_then(|b| b.sound_set.as_ref()), c.sound_set.as_ref()),
        default_sound_set: overlay_str(
            hb,
            base.and_then(|b| b.default_sound_set.as_ref()),
            c.default_sound_set.as_ref(),
        ),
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
    let mut campaign = SavedCampaign {
        journal_active: overlay_quests(&c.journal_active, &base.journal_active),
        journal_completed: overlay_quests(&c.journal_completed, &base.journal_completed),
        journal_bare: overlay_quests(&c.journal_bare, &base.journal_bare),
        journal_story_text: overlay_no_strref(base.journal_story_text, c.journal_story_text),
        ..c.clone()
    };
    // An unchanged literal may be absent from a partial overlay. Match its
    // original row, never a different pin that happens to share its tag.
    for map in &mut campaign.world_map.maps {
        let Some(old) = base.world_map.maps.iter().find(|m| m.tag == map.tag) else {
            continue;
        };
        for (index, pin) in map.pins.iter_mut().enumerate() {
            if pin.name.is_some() {
                continue;
            }
            let prior = old
                .pins
                .get(index)
                .filter(|p| p.tag == pin.tag && p.id == pin.id)
                .or_else(|| old.pins.iter().find(|p| p.tag == pin.tag && p.id == pin.id));
            if let Some(name) = prior.and_then(|p| p.name.as_ref()).filter(|n| n.strref == NO_STRREF) {
                pin.name = Some(name.clone());
            }
        }
    }
    campaign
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
    // A description's own text goes with its string reference (the record's `LocString` is one value, CCParty.cpp:
    // 3014 and 1988). A model that gives no text for a record keeps the base's while the record's description still
    // has the base's string reference; a description given another reference since is another string, with no text
    // of the base's.
    let mut approval_desc_text = p.approval_desc_text.clone();
    if let Some(b) = base {
        let strref_in = |list: &[(i32, u32)], id: i32| list.iter().find(|&&(did, _)| did == id).map(|&(_, sr)| sr);
        for (id, text) in &b.approval_desc_text {
            let kept = strref_in(&approval_desc, *id);
            if kept.is_some()
                && kept == strref_in(&b.approval_desc, *id)
                && !approval_desc_text.iter().any(|(tid, _)| tid == id)
            {
                approval_desc_text.push((*id, text.clone()));
            }
        }
    }
    SavedParty {
        id: p.id,
        pool: with_prior(&p.pool, base_pool, |c| c.id)
            .map(|(c, old)| overlay_creature(c, old, alloc, false))
            .collect(),
        backpack: overlay_opt_items(hb, base.and_then(|b| b.backpack.as_ref()), p.backpack.as_ref(), alloc),
        plot_items: overlay_opt_items(
            hb,
            base.and_then(|b| b.plot_items.as_ref()),
            p.plot_items.as_ref(),
            alloc,
        ),
        money: overlay_opt(base.map(|b| b.money), p.money, 0),
        max_items: p.max_items,
        recipes: overlay_opt_vec(hb, base.and_then(|b| b.recipes.as_ref()), p.recipes.as_ref()),
        selected,
        leader: overlay_opt(base.map(|b| b.leader), p.leader, 0),
        approval: p.approval.clone(),
        approval_desc,
        approval_desc_text,
        picker_gui_status: p.picker_gui_status,
        hold_positions: p.hold_positions,
        run_in_drive_mode: p.run_in_drive_mode,
        quickbar_locked: p.quickbar_locked,
        auto_level_default: p.auto_level_default,
        backpack_sort: overlay_opt(base.map(|b| b.backpack_sort), p.backpack_sort, 0),
        quickbar_expand: overlay_opt(base.map(|b| b.quickbar_expand), p.quickbar_expand, 0.0),
        stored_items: p.stored_items.clone(),
        new_items: p.new_items.clone(),
        plots: p.plots.clone(),
        seen_lines: p.seen_lines.clone(),
        unread_codex: p.unread_codex.clone(),
    }
}

fn overlay_placeable(p: &SavedPlaceable, base: Option<&SavedPlaceable>, alloc: &mut IdAlloc) -> SavedPlaceable {
    let hb = base.is_some();
    // The orientation, Useable, Active and the team are written as the model has them, and never left out for a record
    // that lacked them, for the reason [`overlay_creature`] gives for its own: none of them loads as 0 from a record
    // without it. `CCObject::LoadFromStruct` (0x00698ED0) reads the Orientation only where the record has the field,
    // and SavegameObjectActive and SavegameTeamID with the object's own value for the default (Active starts on, the
    // team at none); `CCPlaceable::LoadFromStruct` (0x0074FE30) reads SavegameAreaPlaceableUseable with the
    // placeable's own interactive flag for the default. So a placeable made inactive or not useable keeps that over a
    // record with no such field, and the identity rotation and the team -1 are never written as the 0 of an empty
    // slot.
    SavedPlaceable {
        plot_giver: overlay_opt(base.map(|b| b.plot_giver), p.plot_giver, false),
        id: overlay_id(hb, base.and_then(|b| b.id), p.id, alloc, true),
        template: overlay_str(hb, base.and_then(|b| b.template.as_ref()), p.template.as_ref()),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), p.tag.as_ref()),
        position: overlay_opt(base.map(|b| b.position), p.position, [0.0; 3]),
        orientation: p.orientation.or_else(|| base.and_then(|b| b.orientation)),
        state: overlay_opt(base.map(|b| b.state), p.state, 0),
        useable: p.useable.or_else(|| base.and_then(|b| b.useable)),
        active: p.active.or_else(|| base.and_then(|b| b.active)),
        immortal: overlay_opt(base.map(|b| b.immortal), p.immortal, false),
        plot: overlay_opt(base.map(|b| b.plot), p.plot, false),
        health: overlay_opt(base.map(|b| b.health), p.health, 0),
        max_health: overlay_opt(base.map(|b| b.max_health), p.max_health, 0),
        event_script: overlay_str(hb, base.and_then(|b| b.event_script.as_ref()), p.event_script.as_ref()),
        items: overlay_items(&p.items, base.map_or(&[], |b| b.items.as_slice()), alloc),
        max_items: p.max_items,
        treasure_group: overlay_opt(base.map(|b| b.treasure_group), p.treasure_group, 0),
        rank: overlay_opt(base.map(|b| b.rank), p.rank, 0),
        team: p.team.or_else(|| base.and_then(|b| b.team)),
        pick_lock: overlay_opt(base.map(|b| b.pick_lock), p.pick_lock, 0),
        trap_detected: overlay_opt(base.map(|b| b.trap_detected), p.trap_detected, false),
        detect_check: p.detect_check,
        disarm_check: p.disarm_check,
        name_strref: overlay_no_strref(base.and_then(|b| b.name_strref), p.name_strref),
        name_text: p.name_text.as_ref().filter(|t| !t.is_empty()).cloned(),
        body_bag: overlay_opt(base.map(|b| b.body_bag), p.body_bag, false),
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
    m.map(|m| SavedMusic {
        enter_state: overlay_opt(base.map(|b| b.enter_state), m.enter_state, 0),
        exit_state: overlay_opt(base.map(|b| b.exit_state), m.exit_state, 0),
        enter_delay_s: overlay_opt(base.map(|b| b.enter_delay_s), m.enter_delay_s, 0.0),
        exit_delay_s: overlay_opt(base.map(|b| b.exit_delay_s), m.exit_delay_s, 0.0),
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
        position: overlay_opt(base.map(|b| b.position), t.position, [0.0; 3]),
        // The orientation and Active as the model has them, never left out: `CCTrigger`'s load goes through
        // `CCObject::LoadFromStruct` (0x00698ED0), as [`overlay_placeable`] has it.
        orientation: t.orientation.or_else(|| base.and_then(|b| b.orientation)),
        active: t.active.or_else(|| base.and_then(|b| b.active)),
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
        position: overlay_opt(base.map(|b| b.position), e.position, [0.0; 3]),
        // The orientation as the model has it, never left out: the area-of-effect object's load goes through
        // `CCObject::LoadFromStruct` (0x00698ED0), as [`overlay_placeable`] has it.
        orientation: e.orientation.or_else(|| base.and_then(|b| b.orientation)),
        event_script: overlay_str(hb, base.and_then(|b| b.event_script.as_ref()), e.event_script.as_ref()),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), e.tag.as_ref()),
        row: overlay_opt(base.map(|b| b.row), e.row, 0),
        shape: overlay_opt(base.map(|b| b.shape), e.shape, 0),
        radius: overlay_opt(base.map(|b| b.radius), e.radius, 0.0),
        width: overlay_opt(base.map(|b| b.width), e.width, 0.0),
        length: overlay_opt(base.map(|b| b.length), e.length, 0.0),
        creator: overlay_no_object(hb, base.and_then(|b| b.creator), e.creator),
        duration_ms: overlay_opt(base.map(|b| b.duration_ms), e.duration_ms, 0),
        duration_type: overlay_opt(base.map(|b| b.duration_type), e.duration_type, 0),
        linked: overlay_opt(base.map(|b| b.linked), e.linked, false),
        ability: overlay_opt(base.map(|b| b.ability), e.ability, 0),
        flags,
        stationary: overlay_opt(base.map(|b| b.stationary), e.stationary, false),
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
        id: overlay_opt(base.map(|b| b.id), w.id, 0),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), w.tag.as_ref()),
        position: overlay_opt(base.map(|b| b.position), w.position, [0.0; 3]),
        // The orientation and Active as the model has them, never left out: `CCWayPoint::Load` (0x007C4520) goes
        // through `CCObject::LoadFromStruct` (0x00698ED0), as [`overlay_placeable`] has it.
        orientation: w.orientation.or_else(|| base.and_then(|b| b.orientation)),
        active: w.active.or_else(|| base.and_then(|b| b.active)),
        map_note,
    }
}

fn overlay_store(s: &SavedStore, base: Option<&SavedStore>, alloc: &mut IdAlloc) -> SavedStore {
    let hb = base.is_some();
    SavedStore {
        id: overlay_opt(base.map(|b| b.id), s.id, 0),
        template: overlay_str(hb, base.and_then(|b| b.template.as_ref()), s.template.as_ref()),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), s.tag.as_ref()),
        position: overlay_opt(base.map(|b| b.position), s.position, [0.0; 3]),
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
        with_prior(&s.aoe_objects, base_aoes, |e| e.id.filter(|&id| id != NO_OBJECT))
            .map(|(e, old)| overlay_aoe(e, old, alloc))
            .collect()
    };

    SavedArea {
        tag: s.tag.clone(),
        id: s.id,
        placeables: with_prior(&s.placeables, base_placeables, |p| p.id)
            .map(|(p, old)| overlay_placeable(p, old, alloc))
            .collect(),
        creatures: with_prior(&s.creatures, base_creatures, |c| c.id)
            .map(|(c, old)| overlay_creature(c, old, alloc, false))
            .collect(),
        triggers: with_prior(&s.triggers, base_triggers, |t| t.id)
            .enumerate()
            .map(|(idx, (t, old))| {
                let b = old.or_else(|| base_triggers.get(idx).filter(|x| x.tag == t.tag));
                overlay_trigger(t, b, s.whole, alloc)
            })
            .collect(),
        waypoints: with_prior(&s.waypoints, base_waypoints, |w| w.id)
            .map(|(w, old)| overlay_waypoint(w, old))
            .collect(),
        rooms_viewed: s.rooms_viewed.clone(),
        effects: overlay_effects(&s.effects, base.map_or(&[], |b| b.effects.as_slice())),
        vars: s.vars.clone(),
        aoe_objects,
        sound_objects,
        stores: with_prior(&s.stores, base_stores, |st| st.id)
            .enumerate()
            .map(|(idx, (st, old))| {
                let b = old.or_else(|| {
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

/// Walk object definitions only. Leaders, owners, new-item lists and other
/// references do not claim IDs. Allocation and duplicate detection must agree.
fn visit_object_ids(save: &Save, mut visit: impl FnMut(u32)) {
    fn items(list: &[SavedItem], visit: &mut impl FnMut(u32)) {
        list.iter().filter_map(|i| i.id).for_each(visit);
    }
    fn creature(c: &SavedCreature, visit: &mut impl FnMut(u32)) {
        if let Some(id) = c.id {
            visit(id);
        }
        for list in [&c.equipment, &c.backpack, &c.plot_items].into_iter().flatten() {
            items(list, visit);
        }
    }
    visit(save.campaign.id);
    for map in &save.campaign.world_map.maps {
        if let Some(id) = map.id {
            visit(id);
        }
        map.pins.iter().filter_map(|p| p.id).for_each(&mut visit);
    }
    if let Some(hero) = &save.hero {
        creature(hero, &mut visit);
    }
    if let Some(party) = &save.party {
        visit(party.id);
        for c in &party.pool {
            creature(c, &mut visit);
        }
        for list in [&party.backpack, &party.plot_items].into_iter().flatten() {
            items(list, &mut visit);
        }
    }
    for a in &save.areas {
        visit(a.id);
        for c in &a.creatures {
            creature(c, &mut visit);
        }
        for (id, held) in a
            .placeables
            .iter()
            .map(|p| (p.id, &p.items))
            .chain(a.stores.iter().map(|s| (s.id, &s.items)))
        {
            if let Some(id) = id {
                visit(id);
            }
            items(held, &mut visit);
        }
        a.triggers.iter().filter_map(|t| t.id).for_each(&mut visit);
        a.waypoints.iter().filter_map(|w| w.id).for_each(&mut visit);
        a.sound_objects.iter().map(|s| s.id).for_each(&mut visit);
        a.aoe_objects.iter().filter_map(|e| e.id).for_each(&mut visit);
    }
}

fn collect_duplicate_ids(save: &Save) -> Vec<u32> {
    let mut seen = HashSet::new();
    let mut dups = Vec::new();
    visit_object_ids(save, |id| {
        if id != 0 && id != NO_OBJECT && !seen.insert(id) && !dups.contains(&id) {
            dups.push(id);
        }
    });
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

    // The add-ins: a live save's list (`Some(...)`) replaces the base's whole, including `Some(Vec::new())` when every
    // add-in is disabled (`AddInsManager::WriteToSave` 0x005F03D0 calls `list.ResizeList(0)`). `None` (a model built
    // without an add-in manager) preserves the base's list.
    let add_ins = save.add_ins.clone().or_else(|| base.add_ins.clone());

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
    use crate::save::meta::{ADD_IN_LANGUAGES, SavedAddIn};
    use crate::save::write::blank;

    /// The rotation of an object that is not turned.
    const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
    /// The team of an object on none.
    const NO_TEAM: i32 = -1;

    fn make_save(hero: SavedCreature, areas: Vec<SavedArea>) -> Save {
        Save::from_parts(SavedCampaign::default(), hero, SavedParty::default(), areas, 0, 0)
    }

    /// The fields of a creature that a record without them does not load as 0.
    fn kept_fields(c: &SavedCreature) -> [Option<i32>; 7] {
        let flag = |f: Option<bool>| f.map(i32::from);
        [
            flag(c.active),
            c.group,
            c.team,
            flag(c.controllable),
            flag(c.interactive),
            flag(c.trackable),
            flag(c.follower_follow),
        ]
    }

    /// A creature with those fields: every flag `flag`, in `group` and on `team`.
    fn with_kept_fields(flag: bool, group: i32, team: i32) -> SavedCreature {
        SavedCreature {
            id: Some(7),
            active: Some(flag),
            group: Some(group),
            team: Some(team),
            controllable: Some(flag),
            interactive: Some(flag),
            trackable: Some(flag),
            follower_follow: Some(flag),
            ..Default::default()
        }
    }

    /// `CCCreature::LoadFromStruct` (0x006BE980) reads the follow flag with a default of 1 and the group, the team,
    /// Active, Controllable, Interactive and Trackable with the creature's own value, so over a record that has none
    /// of them the overlay shall keep each as the model has it: off and group 0 are not left out (the load would turn
    /// them on again), and on and -1 are not left out either (the writer leaves 0 in an empty slot).
    #[test]
    fn load_from_struct_0x006be980_fields_that_do_not_load_as_0_are_kept_over_a_record_without_them() {
        let bare = SavedCreature {
            id: Some(7),
            ..Default::default()
        };
        assert_eq!(kept_fields(&bare), [None; 7]);
        let mut alloc = IdAlloc {
            last_id: 7,
            allocated: 0,
        };
        for (flag, group, team) in [(false, 0, 0), (true, -1, NO_TEAM), (true, 3, 12)] {
            let live = with_kept_fields(flag, group, team);
            for base in [Some(&bare), None] {
                let out = overlay_creature(&live, base, &mut alloc, false);
                assert_eq!(
                    kept_fields(&out),
                    kept_fields(&live),
                    "flags {flag}, group {group}, team {team}"
                );
            }
        }
        assert_eq!(alloc.allocated, 0);
    }

    /// A model that gives none of those fields shall leave the record's as they are, present or not, and one that gives
    /// them shall replace the record's.
    #[test]
    fn load_from_struct_0x006be980_fields_the_model_leaves_out_stay_the_records() {
        let bare = SavedCreature {
            id: Some(7),
            ..Default::default()
        };
        let had = with_kept_fields(false, 5, 9);
        let mut alloc = IdAlloc {
            last_id: 7,
            allocated: 0,
        };
        assert_eq!(
            kept_fields(&overlay_creature(&bare, Some(&had), &mut alloc, false)),
            kept_fields(&had)
        );
        assert_eq!(
            kept_fields(&overlay_creature(&bare, Some(&bare), &mut alloc, false)),
            [None; 7]
        );
        let live = with_kept_fields(true, -1, NO_TEAM);
        assert_eq!(
            kept_fields(&overlay_creature(&live, Some(&had), &mut alloc, false)),
            kept_fields(&live)
        );
    }

    /// `CCObject::LoadFromStruct` (0x00698ED0) reads the Orientation only where the record has it and Active and the
    /// team with the object's own value, `CCPlaceable::LoadFromStruct` (0x0074FE30) reads Useable with the placeable's
    /// own, and `CCItem::LoadFromStruct` (0x00758340) the stack with the item's own: over a record that has none of
    /// them the overlay shall keep each as the model has it, whether the value is the one the object starts with (the
    /// writer leaves 0 in an empty slot) or not (the load would put the object's own back).
    #[test]
    fn load_from_struct_0x00698ed0_fields_of_the_other_objects_are_kept_over_a_record_without_them() {
        const TURNED: [f32; 4] = [0.0, 0.0, 0.6, 0.8];
        let mut alloc = IdAlloc {
            last_id: 7,
            allocated: 0,
        };
        for (turn, flag, team, stack) in [
            (IDENTITY, true, NO_TEAM, 1),
            (TURNED, false, 0, 0),
            (TURNED, true, 4, 9),
        ] {
            let placeable = SavedPlaceable {
                id: Some(7),
                orientation: Some(turn),
                useable: Some(flag),
                active: Some(flag),
                team: Some(team),
                ..Default::default()
            };
            let trigger = SavedTrigger {
                id: Some(7),
                orientation: Some(turn),
                active: Some(flag),
                ..Default::default()
            };
            let waypoint = SavedWaypoint {
                id: Some(7),
                orientation: Some(turn),
                active: Some(flag),
                ..Default::default()
            };
            let aoe = SavedAoe {
                id: Some(7),
                orientation: Some(turn),
                ..Default::default()
            };
            let creature = SavedCreature {
                id: Some(7),
                orientation: Some(turn),
                ..Default::default()
            };
            let item = SavedItem {
                id: Some(7),
                stack: Some(stack),
                ..Default::default()
            };
            let bare_placeable = SavedPlaceable {
                id: Some(7),
                ..Default::default()
            };
            let bare_trigger = SavedTrigger {
                id: Some(7),
                ..Default::default()
            };
            let bare_waypoint = SavedWaypoint {
                id: Some(7),
                ..Default::default()
            };
            let bare_aoe = SavedAoe {
                id: Some(7),
                ..Default::default()
            };
            let bare_creature = SavedCreature {
                id: Some(7),
                ..Default::default()
            };
            let bare_item = SavedItem {
                id: Some(7),
                ..Default::default()
            };

            let out = overlay_placeable(&placeable, Some(&bare_placeable), &mut alloc);
            assert_eq!(
                (out.orientation, out.useable, out.active, out.team),
                (Some(turn), Some(flag), Some(flag), Some(team))
            );
            let out = overlay_trigger(&trigger, Some(&bare_trigger), true, &mut alloc);
            assert_eq!((out.orientation, out.active), (Some(turn), Some(flag)));
            let out = overlay_waypoint(&waypoint, Some(&bare_waypoint));
            assert_eq!((out.orientation, out.active), (Some(turn), Some(flag)));
            assert_eq!(overlay_aoe(&aoe, Some(&bare_aoe), &mut alloc).orientation, Some(turn));
            assert_eq!(
                overlay_creature(&creature, Some(&bare_creature), &mut alloc, false).orientation,
                Some(turn)
            );
            assert_eq!(overlay_item(&item, Some(&bare_item), &mut alloc).stack, Some(stack));

            // A model that gives none of them leaves the record's as they are, present or not.
            let out = overlay_placeable(&bare_placeable, Some(&placeable), &mut alloc);
            assert_eq!(
                (out.orientation, out.useable, out.active, out.team),
                (Some(turn), Some(flag), Some(flag), Some(team))
            );
            let out = overlay_placeable(&bare_placeable, Some(&bare_placeable), &mut alloc);
            assert_eq!(
                (out.orientation, out.useable, out.active, out.team),
                (None, None, None, None)
            );
            assert_eq!(overlay_item(&bare_item, Some(&item), &mut alloc).stack, Some(stack));
            assert_eq!(overlay_item(&bare_item, Some(&bare_item), &mut alloc).stack, None);
        }
        assert_eq!(alloc.allocated, 0);
    }

    /// The party with these approval records, descriptions and own texts.
    fn party_with_approvals(approval: &[(i32, i32)], desc: &[(i32, u32)], text: &[(i32, &str)]) -> SavedParty {
        SavedParty {
            id: 9,
            approval: approval.to_vec(),
            approval_desc: desc.to_vec(),
            approval_desc_text: text.iter().map(|&(id, t)| (id, t.to_owned())).collect(),
            ..Default::default()
        }
    }

    /// An approval description is one `LocString`, its string reference and the text of its own together
    /// (`CCParty::Load` 0x00637D50, CCParty.cpp:3014). A model that gives no text for a record shall keep the base's
    /// while the record's description has the base's string reference still (a literal's unset reference, which the
    /// overlay keeps for a record the model gives no description, included), and shall keep none of the base's for a
    /// description given another reference, for a record that is gone, or over a text the model gives itself.
    #[test]
    fn an_approval_descriptions_own_text_stays_with_its_string_reference() {
        let records = [(1, 10), (2, 20), (3, 30), (4, 40)];
        let base = party_with_approvals(
            &[(1, 10), (2, 20), (3, 30), (4, 40), (5, 50)],
            &[(1, 700), (2, NO_STRREF), (3, 900), (4, 400), (5, 500)],
            &[(1, "one"), (2, "two"), (3, "three"), (4, "four"), (5, "five")],
        );
        let mut alloc = IdAlloc {
            last_id: 9,
            allocated: 0,
        };
        // The model: 1 as it was, 2 with no description (a literal's is not the world's), 3 given another string, 4
        // with a text of the model's own, and 5 gone.
        let live = party_with_approvals(&records, &[(1, 700), (3, 901), (4, 400)], &[(4, "fresh")]);
        let out = overlay_party(&live, Some(&base), &mut alloc);
        assert_eq!(out.approval_desc, [(1, 700), (3, 901), (4, 400), (2, NO_STRREF)]);
        assert_eq!(
            out.approval_desc_text,
            [(4, "fresh".to_owned()), (1, "one".to_owned()), (2, "two".to_owned())]
        );
        // With no base there is nothing to keep, and a save read and written back is the base.
        assert_eq!(
            overlay_party(&live, None, &mut alloc).approval_desc_text,
            live.approval_desc_text
        );
        assert_eq!(overlay_party(&base, Some(&base), &mut alloc), base);
    }

    fn add_in(uid: &str) -> SavedAddIn {
        SavedAddIn {
            uid: uid.to_owned(),
            names: vec![format!("{uid} title"); ADD_IN_LANGUAGES],
        }
    }

    /// `AddInsManager::WriteToSave` (0x005F03D0) resizes the save's list to the add-ins enabled now and writes each
    /// anew, so a live save's add-ins (`Some(...)`) replace the base's whole, including `Some(vec![])` clearing stale
    /// add-ins when every add-in is disabled; `None` preserves the base's list.
    #[test]
    fn write_to_save_0x005f03d0_a_live_saves_add_ins_replace_the_bases() {
        let mut old = make_save(
            SavedCreature {
                id: Some(1),
                ..Default::default()
            },
            vec![],
        );
        old.add_ins = Some(vec![add_in("dao_prc_cp_1"), add_in("dao_prc_promo_1")]);
        let first = old.write_original(&blank()).unwrap().bytes;
        assert_eq!(Save::parse(&first).unwrap().add_ins, old.add_ins);

        let mut live = Save::parse(&first).unwrap();
        live.add_ins = Some(vec![add_in("dao_prc_cp_1"), add_in("dao_prc_ep_1")]);
        let second = live.write_original(&first).unwrap().bytes;
        assert_eq!(Save::parse(&second).unwrap().add_ins, live.add_ins);

        // `None` (caller did not supply add-ins) preserves `base.add_ins`.
        let mut bare = Save::parse(&second).unwrap();
        bare.add_ins = None;
        let third = bare.write_original(&second).unwrap().bytes;
        assert_eq!(Save::parse(&third).unwrap().add_ins, live.add_ins);

        // `Some(vec![])` (every add-in disabled) clears `base.add_ins` to an empty list.
        let mut cleared = Save::parse(&third).unwrap();
        cleared.add_ins = Some(Vec::new());
        let fourth = cleared.write_original(&third).unwrap().bytes;
        assert_eq!(Save::parse(&fourth).unwrap().add_ins, Some(Vec::new()));
    }

    #[test]
    fn item_overlay_keeps_live_order_and_the_first_old_match_at_any_size() {
        let item = |id, cost| SavedItem {
            id,
            cost,
            ..Default::default()
        };
        for count in [5, 300] {
            let mut base: Vec<_> = (1..=count).map(|id| item(Some(id), Some(id as i32))).collect();
            base.extend([item(Some(2), Some(-1)), item(Some(0), Some(-2)), item(None, Some(-3))]);
            let mut live: Vec<_> = (2..=count).rev().map(|id| item(Some(id), None)).collect();
            live.extend([
                item(Some(0), None),
                item(None, None),
                item(Some(2), None),
                item(Some(900), None),
            ]);
            let mut alloc = IdAlloc {
                last_id: 900,
                allocated: 0,
            };
            let actual = overlay_items(&live, &base, &mut alloc);
            let mut expected: Vec<_> = base[1..count as usize].iter().rev().cloned().collect();
            expected.extend([
                item(Some(901), None),
                item(None, None),
                item(Some(2), Some(2)),
                item(Some(900), None),
            ]);
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn fresh_items_cannot_take_the_module_or_party_id() {
        for (module, party) in [(2, 3), (3, 2)] {
            let mut save = make_save(
                SavedCreature {
                    id: Some(1),
                    ..Default::default()
                },
                vec![],
            );
            save.campaign.id = module;
            let group = save.party.as_mut().unwrap();
            group.id = party;
            group.backpack = Some(vec![SavedItem {
                id: Some(0),
                template: Some("new".into()),
                ..Default::default()
            }]);
            let out = save.write_original(&blank()).unwrap();
            let parsed = Save::parse(&out.bytes).unwrap();
            assert_eq!(parsed.party.unwrap().backpack.unwrap()[0].id, Some(4));
            assert!(out.duplicate_ids.is_empty());
        }
    }

    #[test]
    fn a_new_item_skips_ids_in_an_unloaded_area_retained_from_the_base() {
        let old = make_save(
            SavedCreature {
                id: Some(1),
                ..Default::default()
            },
            vec![SavedArea {
                tag: "away".into(),
                id: 2,
                ..Default::default()
            }],
        );
        let bytes = old.write_original(&blank()).unwrap().bytes;
        let mut partial = Save::parse(&bytes).unwrap();
        partial.areas.clear();
        partial.party.as_mut().unwrap().backpack = Some(vec![SavedItem {
            id: Some(0),
            template: Some("new".into()),
            ..Default::default()
        }]);
        let out = partial.write_original(&bytes).unwrap();
        assert!(out.duplicate_ids.is_empty());
        let saved = Save::parse(&out.bytes).unwrap();
        assert_eq!(saved.areas[0].id, 2);
        assert_eq!(saved.party.unwrap().backpack.unwrap()[0].id, Some(3));
        assert_eq!(saved.id_pools, [(OBJECT_GROUP, 3)]);
    }

    #[test]
    fn report_collisions_with_map_pins_and_area_objects_but_not_references() {
        let mut save = make_save(
            SavedCreature {
                id: Some(41),
                ..Default::default()
            },
            vec![SavedArea {
                id: 10,
                tag: "area".into(),
                triggers: vec![SavedTrigger {
                    id: Some(10),
                    ..Default::default()
                }],
                ..Default::default()
            }],
        );
        let party = save.party.as_mut().unwrap();
        party.id = 9;
        party.leader = Some(41);
        party.new_items.push(9);
        assert_eq!(save.write_original(&blank()).unwrap().duplicate_ids, [10]);
        save.campaign.world_map.maps.push(crate::save::SavedMap {
            pins: vec![crate::save::SavedPin {
                id: Some(41),
                ..Default::default()
            }],
            ..Default::default()
        });
        let mut ids = save.write_original(&blank()).unwrap().duplicate_ids;
        ids.sort();
        assert_eq!(ids, [10, 41]);
    }

    #[test]
    fn scalar_overlay_distinguishes_missing_objects_and_missing_fields() {
        for (base, unchanged, explicit_default) in [
            (None, None, Some(1)),
            (Some(None), None, None),
            (Some(Some(5)), Some(5), Some(1)),
        ] {
            assert_eq!(overlay_opt(base, None, 1), unchanged);
            assert_eq!(overlay_opt(base, Some(1), 1), explicit_default);
            assert_eq!(overlay_opt(base, Some(7), 1), Some(7));
        }
        assert_eq!(overlay_opt(Some(None), Some(-0.0_f32), 0.0), None);
        assert!(overlay_opt(Some(None), Some(f32::NAN), 0.0).unwrap().is_nan());
        assert_eq!(overlay_opt(Some(None), Some(IDENTITY), IDENTITY), None);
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
        // A writer that always outputs NO_OBJECT would also appear to clear all three links.
        let original = Save::parse(&first.bytes).unwrap();
        assert_eq!(original.hero.unwrap().body_bag_id, Some(202));
        assert_eq!(original.areas[0].creatures[0].body_bag_id, Some(202));
        assert_eq!(original.areas[0].placeables[0].lootable_object, Some(201));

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
