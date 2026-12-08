//! A saved game of the original read by paragon-formats ([`paragon_formats::save`]) into Paragon's model of a save:
//! paragon-assets's [`paragon_assets::save::Save`] and its `Saved*` records, the one model Paragon's own saves (the app's
//! capture) share and DAOLib's typed writer writes. The model stays paragon-assets's until the writer is Paragon's (#565,
//! stage 4's writing half); only the reading is paragon-formats'.
//!
//! The records are taken field for field. Where paragon-formats gives a field as none (the struct lacks it, or, where
//! the engine's loader asks `IsFieldUnset`, leaves it unset) the model takes:
//! - none, where the model's field is an `Option` too: the load keeps the object's own value, and DAOLib's typed writer
//!   leaves the file's field as it is;
//! - the value the engine's loader takes for none, where paragon-formats' doc names one (a creature's importance, the
//!   effect counter, the player's map zoom);
//! - for a creature's corpse clock, which the model keeps with its absence, the raw value of an unset slot (every bit
//!   set), which DAOLib's typed writer lays back over a field the file has;
//! - else the value DAOLib's reader gave for an absent field (0, false, empty, team -1, the identity orientation). For
//!   a field paragon-formats gives as none because it is unset (its loader asks `IsFieldUnset`), DAOLib's reader gave
//!   the slot's raw value instead (-1, a NaN, 255); the model has no room for the difference, and takes the absent
//!   field's value, which is what the loaders end with for an unset field (the object keeps what it was made with).
//!
//! Where paragon-formats follows the exe and DAOLib did not, the model takes the exe's: an item's stack is the file's
//! (DAOLib raised it to 1), the follower state is read as the signed byte the engine reads, the time played of an unset
//! field is 0, an area's creature filter and the corpses' decay time are none where absent or unset (the loaders' -1
//! and 60000), and the party's run flag is none where unset.

use paragon_assets::MapNote;
use paragon_assets::save as model;
use paragon_core::save::story_so_far::{StoryEvent, StoryItem, StoryLevelUp, StorySoFar};
use paragon_formats::save as read;
use std::path::Path;
use std::sync::Arc;

/// The talk tables' id of no string, as a field holds it.
const NO_STRREF: u32 = u32::MAX;

/// A quaternion that turns nothing (x, y, z, w): the orientation DAOLib's reader gave an object whose struct has none.
const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// The team DAOLib's reader gave a creature or a placeable whose struct has none: no team.
const NO_TEAM: i32 = -1;

/// The importance the creature loader takes where the field is absent or unset (paragon-formats'
/// `SavedCreature::importance`).
const LOADER_IMPORTANCE: i32 = -1;

/// The effect counter the load takes where the field is absent or unset (`GameModeLoading::UpdateGameLoad` 0x006C76F0;
/// paragon-formats' `Save::next_effect_id`).
const LOADER_NEXT_EFFECT_ID: i32 = 1;

/// An unset slot's raw value (`IsFieldUnset` 0x004DB240: every byte 0xFF), read as a dword.
const UNSET_I32: i32 = -1;

/// The save in a `.das`'s bytes, read whole: an error for bytes that are no save, and for a save with no hero, which
/// the engine's load refuses (`LoadFromSavegame` fails, `LoadFailureCharacter`).
pub fn parse(bytes: &[u8]) -> Result<model::Save, String> {
    parse_with_story(bytes).map(|(save, _)| save)
}

/// [`parse`], with the save's story so far as core holds it (16008, [`paragon_core::save::story_so_far`]), which the
/// model of a save has no room for: the load puts it into the world, and a save writes it ([`write_story_so_far`]).
pub fn parse_with_story(bytes: &[u8]) -> Result<(model::Save, StorySoFar), String> {
    let mut save = read::Save::parse(bytes).map_err(|e| e.to_string())?;
    let story = story_of(std::mem::take(&mut save.story));
    let file: Arc<[u8]> = Arc::from(bytes);
    Ok((save_of(save, &file)?, story))
}

/// A save's bytes with the story so far written over them (paragon-formats' `story::write`): a list that reads as given
/// is left byte for byte, one that does not is written anew at the end of the data.
pub fn write_story_so_far(bytes: &[u8], story: &StorySoFar) -> Result<Vec<u8>, String> {
    read::story::write(bytes, &story_for_file(story)).map_err(|e| e.to_string())
}

/// The file's story so far as core holds it, field for field.
fn story_of(s: read::story::StorySoFar) -> StorySoFar {
    StorySoFar {
        events: s
            .events
            .into_iter()
            .map(|e| StoryEvent {
                id: e.id,
                play_time: e.play_time,
                logged_at: e.logged_at,
                screenshot: e.screenshot,
            })
            .collect(),
        level_ups: s
            .level_ups
            .into_iter()
            .map(|u| StoryLevelUp {
                id: u.id,
                play_time: u.play_time,
                logged_at: u.logged_at,
                area: u.area,
                level: u.level,
                money: u.money,
                current_health: u.current_health,
                total_health: u.total_health,
                current_stamina: u.current_stamina,
                total_stamina: u.total_stamina,
                current_xp: u.current_xp,
                spells: u.spells,
                talents: u.talents,
                skills: u.skills,
                attributes: u.attributes,
                equipment: u
                    .equipment
                    .into_iter()
                    .map(|i| StoryItem {
                        slot: i.slot,
                        resref: i.resref,
                        stack: i.stack,
                        properties: i.properties,
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// Core's story so far as the file's records, field for field ([`story_of`]'s inverse).
fn story_for_file(s: &StorySoFar) -> read::story::StorySoFar {
    read::story::StorySoFar {
        events: s
            .events
            .iter()
            .map(|e| read::story::StoryEvent {
                id: e.id,
                play_time: e.play_time,
                logged_at: e.logged_at,
                screenshot: e.screenshot.clone(),
            })
            .collect(),
        level_ups: s
            .level_ups
            .iter()
            .map(|u| read::story::StoryLevelUp {
                id: u.id,
                play_time: u.play_time,
                logged_at: u.logged_at,
                area: u.area.clone(),
                level: u.level,
                money: u.money,
                current_health: u.current_health,
                total_health: u.total_health,
                current_stamina: u.current_stamina,
                total_stamina: u.total_stamina,
                current_xp: u.current_xp,
                spells: u.spells.clone(),
                talents: u.talents.clone(),
                skills: u.skills.clone(),
                attributes: u.attributes.clone(),
                equipment: u
                    .equipment
                    .iter()
                    .map(|i| read::story::StoryItem {
                        slot: i.slot,
                        resref: i.resref.clone(),
                        stack: i.stack,
                        properties: i.properties.clone(),
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// A save's `.das` file, read whole.
pub fn open(path: &Path) -> Result<model::Save, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&bytes)
}

/// A save's metadata (`.das.met`), every string whole.
pub fn meta(bytes: &[u8]) -> Result<model::Meta, String> {
    let m = read::meta::Meta::parse(bytes).map_err(|e| e.to_string())?;
    Ok(model::Meta {
        area: m.area,
        character: m.character,
        name: m.name,
        seconds_played: m.seconds_played,
        level: m.level,
        class: m.class,
        gender: m.gender,
        race: m.race,
        background: m.background,
        story: m.story,
        modules: m.modules,
        module_overrides: m.module_overrides,
    })
}

fn save_of(s: read::Save, file: &Arc<[u8]>) -> Result<model::Save, String> {
    let last_object_id = s.last_object_id();
    let area_tags = s.area_tags().map(str::to_owned).collect();
    let hero = s.hero.ok_or("the save has no hero (SavegamePlayerCharChar)")?;
    let has_party = s.party.is_some();
    // The model's own maker gives a new party's map settings (1.0 and false, `CreateParty` 0x0069D200), which the
    // player's load leaves where the save has no zoom (`CCPlayer::LoadFromSavegame` 0x0069DBB0, 0x0069DC53).
    let mut save = model::Save::from_parts(
        campaign(s.campaign),
        creature(hero),
        s.party.map_or_default(party),
        s.areas.into_iter().map(|a| area(a, file)).collect(),
        area_tags,
        s.seconds_played,
        last_object_id,
    );
    save.has_party = has_party;
    save.build = s.version.build;
    save.save_version = s.version.save_version;
    save.cheat_used = s.version.cheat_used;
    if let Some(zoom) = s.map_zoom {
        save.map_zoom = zoom;
        save.map_legend = s.map_legend.unwrap_or(false);
    }
    save.add_ins = s
        .add_ins
        .into_iter()
        .map(|a| model::SavedAddIn {
            uid: a.uid,
            names: a.names,
        })
        .collect();
    save.world_timer = s.world_timer;
    save.next_effect_id = s.next_effect_id.unwrap_or(LOADER_NEXT_EFFECT_ID);
    save.id_pools = s.id_pools;
    save.events = s.events.into_iter().map(event).collect();
    Ok(save)
}

fn data(d: read::effect::DataArrays) -> model::DataArrays {
    model::DataArrays {
        ints: d.ints,
        floats: d.floats,
        bools: d.bools,
        objects: d.objects,
        strings: d.strings,
        vectors: d.vectors,
        quaternions: d.quaternions,
    }
}

fn vars(v: Vec<read::variables::Var>) -> Vec<model::Var> {
    use read::variables::VarValue as R;
    v.into_iter()
        .map(|v| model::Var {
            name: v.name,
            value: match v.value {
                R::Int(i) => model::VarValue::Int(i),
                R::Float(f) => model::VarValue::Float(f),
                R::Text(t) => model::VarValue::Text(t),
                R::Object(o) => model::VarValue::Object(o),
                R::Resource(r) => model::VarValue::Resource(r),
            },
        })
        .collect()
}

fn effects(e: Vec<read::effect::SavedEffect>) -> Vec<model::SavedEffect> {
    e.into_iter()
        .map(|e| model::SavedEffect {
            priority: e.priority(),
            id: e.id,
            kind: e.kind,
            duration_type: e.duration_type,
            duration_ms: e.duration_ms,
            elapsed_ms: e.elapsed_ms,
            animation: e.animation,
            creator: e.creator,
            ability: e.ability,
            flags: e.flags.unwrap_or(0),
            engine: data(e.engine),
            data: data(e.data),
        })
        .collect()
}

fn command(c: read::effect::SavedCommand) -> model::SavedCommand {
    model::SavedCommand {
        kind: c.kind,
        is_static: c.is_static,
        player_issued: c.player_issued,
        data: data(c.data),
    }
}

fn commands(c: Vec<read::effect::SavedCommand>) -> Vec<model::SavedCommand> {
    c.into_iter().map(command).collect()
}

fn subactions(s: Option<Vec<read::effect::SavedSubaction>>) -> Option<Vec<model::SavedSubaction>> {
    s.map(|list| {
        list.into_iter()
            .map(|s| model::SavedSubaction {
                kind: s.kind,
                flag: s.flag,
                interruptable: s.interruptable,
                elapsed_ms: s.elapsed_ms,
                last_ms: s.last_ms,
                length_ms: s.length_ms,
                delay_ms: s.delay_ms,
                data: data(s.data),
            })
            .collect()
    })
}

fn items(i: Vec<read::item::SavedItem>) -> Vec<model::SavedItem> {
    i.into_iter()
        .map(|i| model::SavedItem {
            id: i.id.unwrap_or(0),
            template: i.template.unwrap_or_default(),
            tag: i.tag.unwrap_or_default(),
            position: i.position.unwrap_or_default(),
            cost: i.cost.unwrap_or(0),
            base_cost: i.base_cost.unwrap_or(0),
            // The file's, as the exe sets it (0x00758340); one where the struct has none, as DAOLib's reader gave.
            stack: i.stack.unwrap_or(1),
            ability: i.ability.unwrap_or(0),
            properties: i.properties,
            powers: i.powers,
            property_effects: i.property_effects,
            subitems: i.subitems,
            crafting_recipe: i.crafting_recipe.unwrap_or(0),
            droppable: i.droppable.unwrap_or(false),
            damaged: i.damaged.unwrap_or(false),
            irremovable: i.irremovable.unwrap_or(false),
            indestructible: i.indestructible.unwrap_or(false),
            stealable: i.stealable.unwrap_or(false),
            infinite: i.infinite.unwrap_or(false),
            plot: i.plot.unwrap_or(false),
            material: i.material.unwrap_or(0),
            vars: vars(i.vars),
            effects: effects(i.effects),
            property_vfx: i.property_vfx,
            current_vfx: i.current_vfx,
            current_vfx_power: i.current_vfx_power,
            heraldry: i.heraldry,
        })
        .collect()
}

fn stats(s: Vec<read::creature::Stat>) -> Vec<model::Stat> {
    s.into_iter()
        .map(|s| model::Stat {
            property: s.property,
            base: s.base.unwrap_or(0.0),
            modifier: s.modifier.unwrap_or(0.0),
            current: s.current,
            regen: s.regen,
            combat_regen: s.combat_regen,
        })
        .collect()
}

fn tactic_entries(e: Vec<read::creature::SavedTacticEntry>) -> Vec<model::SavedTacticEntry> {
    e.into_iter()
        .map(|e| model::SavedTacticEntry {
            target_object: e.target_object,
            condition_object: e.condition_object,
            enabled: e.enabled,
            target: e.target,
            condition: e.condition,
            command: e.command,
            command_param: e.command_param,
            item_tag: e.item_tag,
            item_resref: e.item_resref,
        })
        .collect()
}

/// The hero's portrait camera where its distance is there, as DAOLib's reader gave one; each other field 0 where none.
fn portrait(p: Option<read::creature::SavedPortrait>) -> Option<model::SavedPortrait> {
    let p = p.filter(|p| p.distance.is_some())?;
    let f = |v: Option<f32>| v.unwrap_or(0.0);
    Some(model::SavedPortrait {
        pitch: f(p.pitch),
        yaw: f(p.yaw),
        tint: f(p.tint),
        expression: f(p.expression),
        distance: f(p.distance),
        position_h: f(p.position_h),
        position_v: f(p.position_v),
    })
}

fn creature(c: read::creature::SavedCreature) -> model::SavedCreature {
    let a = c.appearance;
    model::SavedCreature {
        plot_giver: c.plot_giver.unwrap_or(false),
        id: c.id.unwrap_or(0),
        template: c.template.unwrap_or_default(),
        tag: c.tag.unwrap_or_default(),
        position: c.position.unwrap_or_default(),
        orientation: c.orientation.unwrap_or(IDENTITY),
        active: c.active.unwrap_or(false),
        follower_state: c.follower_state.unwrap_or(0),
        event_script: c.event_script.unwrap_or_default(),
        name_strref: c.name_strref.filter(|s| *s != NO_STRREF),
        name: c.name.filter(|n| !n.is_empty()),
        immortal: c.immortal.unwrap_or(false),
        plot: c.plot.unwrap_or(false),
        group: c.group.unwrap_or(0),
        team: c.team.unwrap_or(NO_TEAM),
        race: c.race.unwrap_or(0),
        rank: c.rank.unwrap_or(0),
        importance: c.importance.unwrap_or(LOADER_IMPORTANCE),
        no_perm_death: c.no_perm_death.unwrap_or(false),
        no_perm_death_absent: c.no_perm_death.is_none(),
        time_since_death: c.time_since_death.unwrap_or(UNSET_I32),
        time_since_death_absent: c.time_since_death.is_none(),
        body_bag_id: c.body_bag_id.filter(|v| *v != read::NO_OBJECT),
        stealth: c.stealth.unwrap_or(0),
        items_scaled: c.items_scaled.unwrap_or(false),
        can_level_up: c.can_level_up.unwrap_or(0),
        controllable: c.controllable.unwrap_or(false),
        interactive: c.interactive.unwrap_or(false),
        trackable: c.trackable.unwrap_or(false),
        non_party: c.non_party.unwrap_or(false),
        follower_substate: c.follower_substate.unwrap_or(0),
        follower_locked: c.follower_locked.unwrap_or(false),
        follower_follow: c.follower_follow.unwrap_or(false),
        roam_radius: c.roam_radius.unwrap_or(0.0),
        roam_center: c.roam_center.unwrap_or_default(),
        pool_name: c.pool_name.unwrap_or_default(),
        pool_available: c.pool_available,
        has_stats: c.has_stats,
        spells: c.spells,
        talents: c.talents,
        skills: c.skills,
        modal_abilities: c.modal_abilities,
        stats: stats(c.stats),
        heroic_stats: stats(c.heroic_stats),
        heroic_party_stats: stats(c.heroic_party_stats),
        quickslots: c
            .quickslots
            .into_iter()
            .map(|q| model::Quickslot {
                ability: q.ability,
                item_tag: q.item_tag,
                template: q.template,
                number: q.number,
                bar: q.bar,
            })
            .collect(),
        has_quickbar: c.has_quickbar,
        current_quickbar: c.current_quickbar.unwrap_or(0),
        quickbar_locked: c.quickbar_locked.unwrap_or(false),
        auto_level_up: c.auto_level_up.unwrap_or(0),
        module_names: c.module_names.unwrap_or_default(),
        module_overrides: c.module_overrides.unwrap_or_default(),
        appearance: model::SavedAppearance {
            kind: a.kind,
            gender: a.gender,
            original: a.original,
            gore: a.gore.unwrap_or(0.0),
            decapitated: a.decapitated.unwrap_or(false),
            heraldry: a.heraldry.unwrap_or_default(),
            morph_name: a.morph_name.unwrap_or_default(),
        },
        equipment_set: c.equipment_set.unwrap_or(0),
        equipment: items(c.equipment.unwrap_or_default()),
        backpack: items(c.backpack.unwrap_or_default()),
        plot_items: items(c.plot_items.unwrap_or_default()),
        money: c.money.unwrap_or(0),
        effects: effects(c.effects),
        vars: vars(c.vars),
        morph: c.morph,
        sound_set: c.sound_set.unwrap_or_default(),
        class_ranks: c.class_ranks.unwrap_or_default(),
        commands: commands(c.commands),
        current_command: c.current_command.map(command),
        current_subactions: subactions(c.current_subactions),
        tactics: c.tactics.map(|t| model::SavedTactics {
            enabled: t.enabled,
            dirty: t.dirty,
            preset_type: t.preset_type,
            preset_index: t.preset_index,
            entries: tactic_entries(t.entries),
            preset_list: t.preset_list,
            custom: t.custom.into_iter().map(tactic_entries).collect(),
        }),
        portrait: portrait(c.portrait),
        looping_animation: c.looping_animation,
    }
}

fn placeable(p: read::placeable::SavedPlaceable, file: &Arc<[u8]>) -> model::SavedPlaceable {
    model::SavedPlaceable {
        plot_giver: p.plot_giver.unwrap_or(false),
        id: p.id.unwrap_or(0),
        template: p.template.unwrap_or_default(),
        tag: p.tag.unwrap_or_default(),
        position: p.position.unwrap_or_default(),
        orientation: p.orientation.unwrap_or(IDENTITY),
        state: p.state.unwrap_or(0),
        useable: p.useable.unwrap_or(false),
        active: p.active.unwrap_or(false),
        immortal: p.immortal.unwrap_or(false),
        plot: p.plot.unwrap_or(false),
        health: p.health.unwrap_or(0) as f32,
        max_health: p.max_health.unwrap_or(0) as f32,
        event_script: p.event_script.unwrap_or_default(),
        items: items(p.items),
        max_items: p.max_items,
        treasure_group: p.treasure_group.unwrap_or(0),
        rank: p.rank.unwrap_or(0),
        team: p.team.unwrap_or(NO_TEAM),
        pick_lock: p.pick_lock.unwrap_or(0),
        trap_detected: p.trap_detected.unwrap_or(false),
        detect_check: p.detect_check,
        disarm_check: p.disarm_check,
        name_strref: p.name_strref.filter(|s| *s != NO_STRREF),
        body_bag: p.body_bag.unwrap_or(false),
        lootable_object: p.lootable_object.filter(|v| *v != read::NO_OBJECT),
        lootable_appearance: p.lootable_appearance,
        interaction_radius: p.interaction_radius,
        effects: effects(p.effects),
        vars: vars(p.vars),
        commands: commands(p.commands),
        current_command: p.current_command.map(command),
        current_subactions: subactions(p.current_subactions),
        fields: Some(model::SavedStruct {
            file: file.clone(),
            template: p.source.template,
            offset: p.source.offset,
        }),
    }
}

fn sounds(s: Vec<read::area::SavedSound>) -> Vec<model::SavedSound> {
    s.into_iter()
        .map(|s| model::SavedSound {
            id: s.id,
            tag: s.tag,
            event: s.event,
            position: s.position,
            orientation: s.orientation,
            active: s.active,
            volume: s.volume,
            pitch: s.pitch,
            fade_in_ms: s.fade_in_ms,
            fade_out_ms: s.fade_out_ms,
            max_distance_mult: s.max_distance_mult,
            cone_inside: s.cone_inside,
            cone_outside: s.cone_outside,
            cone_volume: s.cone_volume,
            priority: s.priority,
            occludable: s.occludable,
        })
        .collect()
}

/// The class `CCTrigger::Create` (0x0067A690) makes for a trigger's type: 0 a plain trigger to 5 a music region as they
/// are, any other (and an absent one, 0x00687B9D) a plain trigger, as DAOLib's reader gave it (core's `KindOf`).
fn trigger_class(t: Option<i32>) -> i32 {
    /// The last class `CCTrigger::Create` has a case for: a music region.
    const MUSIC_REGION: i32 = 5;
    t.filter(|t| (0..=MUSIC_REGION).contains(t)).unwrap_or(0)
}

fn trigger(t: read::trigger::SavedTrigger) -> model::SavedTrigger {
    model::SavedTrigger {
        id: t.id.unwrap_or(0),
        kind: t.kind,
        template: t.template.unwrap_or_default(),
        tag: t.tag.unwrap_or_default(),
        position: t.position.unwrap_or_default(),
        orientation: t.orientation.unwrap_or(IDENTITY),
        active: t.active.unwrap_or(false),
        event_script: t.event_script.unwrap_or_default(),
        geometry: t.geometry,
        vars: vars(t.vars),
        commands: commands(t.commands),
        current_command: t.current_command.map(command),
        current_subactions: subactions(t.current_subactions),
        reverb: t.reverb,
        sounds: sounds(t.sounds),
        music: t.music.map(|m| model::SavedMusic {
            enter_state: m.enter_state.unwrap_or(0),
            exit_state: m.exit_state.unwrap_or(0),
            enter_delay_s: m.enter_delay_s.unwrap_or(0.0),
            exit_delay_s: m.exit_delay_s.unwrap_or(0.0),
        }),
        trigger_type: Some(trigger_class(t.trigger_type)),
    }
}

fn aoe(e: read::area::SavedAoe) -> model::SavedAoe {
    let flags = e.flags_loaded().unwrap_or(0);
    model::SavedAoe {
        id: e.id.unwrap_or(read::NO_OBJECT),
        position: e.position.unwrap_or_default(),
        orientation: e.orientation.unwrap_or(IDENTITY),
        event_script: e.event_script.unwrap_or_default(),
        tag: e.tag.unwrap_or_default(),
        row: e.row.unwrap_or(0),
        shape: e.shape.unwrap_or(0),
        radius: e.radius.unwrap_or(0.0),
        width: e.width.unwrap_or(0.0),
        length: e.length.unwrap_or(0.0),
        creator: e.creator.unwrap_or(read::NO_OBJECT),
        duration_ms: e.duration_ms.unwrap_or(0),
        duration_type: e.duration_type.unwrap_or(0),
        linked: e.linked.unwrap_or(false),
        ability: e.ability.unwrap_or(0),
        flags,
        stationary: e.stationary.unwrap_or(false),
    }
}

fn waypoint(w: read::area::SavedWaypoint) -> model::SavedWaypoint {
    model::SavedWaypoint {
        id: w.id.unwrap_or(0),
        tag: w.tag.unwrap_or_default(),
        position: w.position.unwrap_or_default(),
        orientation: w.orientation.unwrap_or(IDENTITY),
        active: w.active.unwrap_or(false),
        map_note: w.map_note.map(|m| MapNote {
            enabled: m.enabled,
            kind: m.kind as i32,
            text: m.text.unwrap_or(NO_STRREF),
        }),
    }
}

fn store(s: read::area::SavedStore) -> model::SavedStore {
    model::SavedStore {
        id: s.id.unwrap_or(0),
        template: s.template.unwrap_or_default(),
        tag: s.tag.unwrap_or_default(),
        position: s.position.unwrap_or_default(),
        event_script: s.event_script.unwrap_or_default(),
        markup: s.markup,
        markdown: s.markdown,
        gold: s.gold,
        max_buy_price: s.max_buy_price,
        will_not_buy: s.will_not_buy,
        will_only_buy: s.will_only_buy,
        items: items(s.items),
        max_items: s.max_items,
    }
}

fn area(a: read::area::SavedArea, file: &Arc<[u8]>) -> model::SavedArea {
    model::SavedArea {
        tag: a.tag,
        id: a.id,
        placeables: a.placeables.into_iter().map(|p| placeable(p, file)).collect(),
        creatures: a.creatures.into_iter().map(creature).collect(),
        triggers: a.triggers.into_iter().map(trigger).collect(),
        waypoints: a.waypoints.into_iter().map(waypoint).collect(),
        rooms_viewed: a.rooms_viewed,
        effects: effects(a.effects),
        vars: vars(a.vars),
        aoes: a.aoe_objects.len(),
        aoe_objects: a.aoe_objects.into_iter().map(aoe).collect(),
        sounds: a.sound_objects.len(),
        sound_objects: sounds(a.sound_objects),
        stores: a.stores.into_iter().map(store).collect(),
        explored: a.explored,
        min_creature_importance: a.min_creature_importance,
        // An original's area struct holds every list, which the area's load takes whole (`CCArea::ReadFromSave`
        // 0x006882C0).
        whole: true,
    }
}

fn quests(q: Vec<read::journal::SavedQuest>) -> Vec<model::SavedQuest> {
    q.into_iter()
        .map(|q| model::SavedQuest {
            resref: q.resref,
            parent: q.parent,
            group: q.group,
            completed: q.completed,
            title: q.title.filter(|s| *s != NO_STRREF),
            text: q.text.filter(|s| *s != NO_STRREF),
            updated: Some(q.updated),
            area: q.area,
            offer_id: q.offer_id,
        })
        .collect()
}

fn campaign(c: read::campaign::SavedCampaign) -> model::SavedCampaign {
    model::SavedCampaign {
        id: c.id,
        resource: c.resource,
        creature_time_before_decay: c.creature_time_before_decay,
        vars: vars(c.vars),
        entry_area: c.entry_area,
        entry_area_list: c.entry_area_list,
        entry_position: c.entry_position,
        entry_orientation: c.entry_orientation,
        groups: c.groups,
        journal_active: quests(c.journal_active),
        journal_completed: quests(c.journal_completed),
        journal_bare: quests(c.journal_bare),
        plot_actions: c.plot_actions,
        plot_actions_enabled: c.plot_actions_enabled,
        plot_actions_set: Some(c.plot_actions_set),
        world_map: c.world_map,
        world_map_secondary: c.world_map_secondary,
        world_map_gui: c.world_map_gui,
        world_map_pins: c.world_map_pins,
        world_map_activated: Some(c.world_map_activated),
        world_map_maps: c
            .world_map_maps
            .into_iter()
            .map(|m| model::SavedWorldMapMap {
                tag: m.tag,
                player: m.player,
                before: m.before,
                after: m.after,
            })
            .collect(),
        world_map_flashing: c.world_map_flashing,
        world_map_pin_names: c.world_map_pin_names.into_iter().filter(|p| p.2 != NO_STRREF).collect(),
        world_map_pin_last_states: c.world_map_pin_last_states,
        world_map_last_pin: c.world_map_last_pin,
        plot_destinations: c.plot_destinations,
        journal_groups: c
            .journal_groups
            .into_iter()
            .map(|g| model::SavedJournalGroup {
                resref: g.resref,
                priority: g.priority,
                open_in_current: g.open_in_current,
                open_in_completed: g.open_in_completed,
            })
            .collect(),
        journal_conversations: c.journal_conversations,
        journal_marked: c.journal_marked,
        journal_story_text: c.journal_story_text.filter(|s| *s != NO_STRREF),
        ambient_dialogs: c
            .ambient_dialogs
            .into_iter()
            .map(|b| model::SavedBark {
                owner: b.owner,
                speaker: b.speaker,
                conversation: b.conversation,
                line: b.line,
            })
            .collect(),
    }
}

fn party(p: read::party::SavedParty) -> model::SavedParty {
    model::SavedParty {
        id: p.id,
        pool: p.pool.into_iter().map(creature).collect(),
        backpack: items(p.backpack.unwrap_or_default()),
        plot_items: items(p.plot_items.unwrap_or_default()),
        money: p.money.unwrap_or(0),
        max_items: p.max_items,
        recipes: p.recipes.unwrap_or_default(),
        // No selection is 0 in the model, as DAOLib's reader gave it (the load's step 0x15 selects none for 0).
        selected: if p.selected == read::NO_OBJECT { 0 } else { p.selected },
        leader: p.leader.unwrap_or(0),
        approval: p.approval,
        approval_desc: p.approval_desc.into_iter().filter(|a| a.1 != NO_STRREF).collect(),
        picker_gui_status: p.picker_gui_status,
        hold_positions: p.hold_positions,
        run_in_drive_mode: p.run_in_drive_mode,
        quickbar_locked: p.quickbar_locked,
        auto_level_default: p.auto_level_default,
        backpack_sort: p.backpack_sort.unwrap_or(0),
        quickbar_expand: p.quickbar_expand.unwrap_or(0.0),
        stored_items: p
            .stored_items
            .into_iter()
            .map(|s| model::SavedStoredItem {
                item: s.item,
                owner: s.owner,
                slot: s.slot,
                weapon_set: s.weapon_set,
            })
            .collect(),
        new_items: p.new_items,
        plots: p
            .plots
            .into_iter()
            .map(|p| model::SavedPlot {
                guid: p.guid,
                words: p.words,
            })
            .collect(),
        seen_lines: p.seen_lines,
        unread_codex: p.unread_codex,
    }
}

fn event(e: read::events::SavedEvent) -> model::SavedEvent {
    model::SavedEvent {
        kind: e.kind,
        day: e.day,
        time: e.time,
        caller: e.caller,
        target: e.target,
        id: e.id,
        script: e.script.map(|s| model::SavedScriptEvent {
            kind: s.kind,
            creator: s.creator,
            target: s.target,
            script: s.script,
            data: data(s.data),
        }),
    }
}
