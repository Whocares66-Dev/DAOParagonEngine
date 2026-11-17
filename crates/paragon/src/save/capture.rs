//! Paragon's own saved game (issue #20): the script world written out as the same model a loaded save
//! is read into (`daolib_sys::save::Save`), as JSON in a folder of Paragon's own (never the game's
//! profile), and read back by the loader that reads the original's saves. One model, so a save of
//! either kind opens the same way, and an area left can come back from it.
//!
//! The game's own format is not written (DAOLib's core has the GFF4 Editor, which changes a file
//! it has; building a save from nothing is the writer asked of lib-agent in dev/PARAGON_SAVES.md).
//! What is kept: the creatures', placeables' and triggers' commands (the one under way and the queue), the party's
//! tactics, the event queue's events and the clocks (the world timer, the time played). What is not kept yet: the journal and
//! plot actions (copied from the save loaded, if there was one), a command's sub-actions, the items' properties, an
//! effect's engine data beyond what the script world holds. An area's sound objects and audio regions are the audio host's (`AudioNow`). A store is kept as the
//! engine keeps it (#154): its money, marks, buy lists and stock, not its variables nor its items' trade state.

#![cfg_attr(not(feature = "remote"), allow(dead_code))]

use crate::save::savecommand::{self, Live};
use crate::save::savegame;
use bevy::prelude::*;
use daolib_sys::save::{
    DataArrays, Quickslot, Save, SavedAppearance, SavedArea, SavedCampaign, SavedCommand, SavedCreature, SavedEffect,
    SavedEvent, SavedItem, SavedMusic, SavedParty, SavedPlaceable, SavedPlot, SavedQuest, SavedScriptEvent, SavedSound,
    SavedStore, SavedSubaction, SavedTrigger, SavedWaypoint, Stat, Var, VarValue,
};
use paragon_core::world::World;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::ObjectType;
use paragon_core::world::state::script_variables::Locals;
use std::path::{Path, PathBuf};

/// The folder Paragon keeps its saves in: PARAGON_SAVES, else `%LOCALAPPDATA%\Paragon\saves`.
pub fn saves_dir() -> PathBuf {
    daolib_sys::save::own_saves_dir()
}

/// A save's file by its name (`paragon:<name>` on a load names one here): the name's letters, digits, `-` and
/// `_`, as `<name>.json`.
pub fn save_file(name: &str) -> PathBuf {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    saves_dir().join(format!("{clean}.json"))
}

/// The corpse decay's total time to keep (field 16499, `Decays::saved_total`): kept where the save it came from had one.
fn decay_total(world: &World, base: Option<&Save>) -> Option<i32> {
    let had = base.is_some_and(|b| b.campaign.creature_time_before_decay.is_some());
    world.decay.saved_total(had)
}

/// An object's variables as `ScriptVariableTable::WriteToSave` (0x00705A70) writes them (`Locals::write_to_save`). Called
/// as the exe does: `CCObject::SaveToStruct` for an object (0x006980E8), `CCArea::WriteToSave` for an area (0x00683D6A),
/// `CCModule::WriteToSave` for the module (0x005FEF26).
fn script_variable_table_write_to_save(l: &Locals) -> Vec<Var> {
    l.write_to_save()
        .into_iter()
        .map(|(name, value)| Var {
            name,
            value: match value {
                paragon_core::world::state::script_variables::SavedVar::Int(i) => VarValue::Int(i),
                paragon_core::world::state::script_variables::SavedVar::Float(f) => VarValue::Float(f),
                paragon_core::world::state::script_variables::SavedVar::Text(t) => VarValue::Text(t),
                paragon_core::world::state::script_variables::SavedVar::Object(o) => VarValue::Object(o),
                paragon_core::world::state::script_variables::SavedVar::Resource(r) => VarValue::Resource(r),
            },
        })
        .collect()
}

pub(super) fn effects_of(effects: &paragon_core::game::effects::EffectList, now: f64) -> Vec<SavedEffect> {
    // The holder's writer 0x00A64E20 (`SEffectsHolder::WriteToSave` 0x0079F200) writes each effect whose invalid word is not
    // 1 (0x00A64F33), in order: the valid ones.
    effects
        .valid()
        .map(|e| SavedEffect {
            id: e.id,
            kind: e.kind,
            duration_type: e.duration_type,
            duration: e.duration,
            time_index: e.saved_time_index(now),
            animation: e.animation,
            // `CGameEffect::GetAnimationPriority` (0x00A65380), written at 0x00A6555D to 0x40EC.
            priority: paragon_core::game::effects::animation::animation_priority(e), // the call at 0x00A6555D
            creator: e.creator,
            ability: e.ability,
            flags: e.flags,
            engine: DataArrays {
                ints: e.engine.ints.clone(),
                floats: e.engine.floats.clone(),
                // The engine set's flag list (`CDataArrays::WriteToSave` 0x00A5AA60 writes +0xC as the set's bools).
                bools: e.marks.clone(),
                objects: e.engine.objects.clone(),
                strings: e.kept.as_ref().map(|k| k.engine_strings.clone()).unwrap_or_default(),
                vectors: e.engine.vectors.iter().map(|v| v.to_array()).collect(),
                quaternions: e
                    .kept
                    .as_ref()
                    .map(|k| k.engine_quaternions.clone())
                    .unwrap_or_default(),
            },
            data: DataArrays {
                ints: e.ints.clone(),
                floats: e.floats.clone(),
                bools: e.kept.as_ref().map(|k| k.bools.clone()).unwrap_or_default(),
                objects: e.objects.clone(),
                strings: e.strings.clone(),
                vectors: e.vectors.iter().map(|v| v.to_array()).collect(),
                quaternions: e.kept.as_ref().map(|k| k.quaternions.clone()).unwrap_or_default(),
            },
        })
        .collect()
}

/// A journal entry as `Journal::write_to_save` gives it (0x006ED770): Updated and the offer only where its list writes them.
fn quest_of(w: &paragon_core::world::plots::journal::JournalWritten<'_>) -> SavedQuest {
    let e = w.entry;
    SavedQuest {
        resref: e.resref.clone(),
        parent: e.parent.clone(),
        group: e.group.clone(),
        completed: e.completed,
        title: e.title,
        text: e.text,
        updated: w.updated,
        area: Some(e.area.clone()).filter(|s| !s.is_empty()),
        offer_id: w.offer_id.filter(|s| !s.is_empty()).map(str::to_owned),
    }
}

/// An item as the save keeps it, at `position` (a slot and a weapon set in equipment).
fn item_of(world: &World, id: u32, position: [f32; 3]) -> Option<SavedItem> {
    let o = world.get(id)?;
    let i = o.item.as_ref()?;
    // Made ammunition is never saved (item +0x5D0): a load makes it again.
    if i.made {
        return None;
    }
    Some(SavedItem {
        id,
        template: o.resref.clone(),
        tag: o.tag.clone(),
        position,
        cost: i.value,
        base_cost: i.base_cost,
        stack: i.stack,
        ability: i.ability,
        properties: i.props.properties.clone(),
        powers: i.props.powers.clone(),
        property_effects: i.props.property_effects.clone(),
        // ItemSubitemsResRefs from the rune slots (the writer 0x00754020).
        subitems: paragon_core::game::items::saved::saved_subitems(world, &i.runes),
        crafting_recipe: i.props.crafting_recipe,
        droppable: i.droppable,
        damaged: i.damaged,
        irremovable: i.irremovable,
        indestructible: i.indestructible,
        stealable: i.stealable,
        infinite: i.props.infinite,
        plot: i.plot,
        material: i.material,
        vars: script_variable_table_write_to_save(&o.locals), // CALL 0x006980E8
        // The item's effect record (+0x158): the base writer 0x00697EE0 writes SavegameEffectList (16623) from the
        // holder's slot 2 as a creature's (DAOLib dev/SAVE_WRITER.md; #318).
        effects: effects_of(&o.effects, world.now),
        // ItemPropertyVFXID (1018), one per property, and the property shown (16233, 16234): the writer 0x00754020 writes
        // them for every item.
        property_vfx: paragon_core::game::items::saved::saved_property_vfx(
            &i.property_vfx.effects,
            i.props.properties.len(),
        ),
        current_vfx: Some(i.property_vfx.current),
        current_vfx_power: Some(i.property_vfx.power),
        // The byte at +0x46C (SetItemHeraldry's low byte) as field 16237 (0x3F6D, 0x007545A4).
        heraldry: Some(i32::from(i.heraldry as u8)),
    })
}

/// A container's or backpack's items, each at Position (index, StackingGroupID, 0): the list writer (0x00761D10) writes the
/// index and the item's +0x600 over each Position (DAOLib dev/SAVES.md), the index being the writer's own (the item's place
/// in the list); only the equipment's override (0x00797490) writes a place ({0, 0, x, y}). The Position and the location a
/// list's item has are the index and the group, rounded (`ListItemLocation::PositionToLocation` 0x007CA6C0,
/// `LocationToPosition` 0x007CA730); an equipment's the slot and the weapon set (`SlotItemLocation::PositionToLocation`
/// 0x00797420).
fn items_of(world: &World, ids: &[u32]) -> Vec<SavedItem> {
    ids.iter()
        .enumerate()
        .filter_map(|(index, id)| {
            let group = world.get(*id)?.item.as_ref()?.props.stacking_group;
            // The writer (0x00761D10) sets each element's Position from the item's location in this list
            // (the item's location found, then the location's slot 0x64 at 0x00761E83):
            // the item's index, then the group. A made item (+0x5D0, skipped at 0x00761DBD) is no item here; `item_of` drops it.
            item_of(world, *id, [index as f32, group, 0.0])
        })
        .collect()
}

/// The own list's elements: `o` is the creature as `save_to_struct` answers it, `own` the ids its list gets
/// (`paragon_core::world::properties::write_to_save`).
fn stats_of(world: &World, o: &Object, own: Vec<i32>) -> Vec<Stat> {
    own.into_iter()
        .map(|p| {
            // A depletable's regeneration properties (16304, 16303), its own or its row's.
            let regeneration = paragon_core::world::properties::regeneration_of(world, o, p);
            Stat {
                property: p,
                base: paragon_core::world::properties::saved_base(world, o, p),
                modifier: paragon_core::world::properties::saved_modifier(o, p),
                // Each property's slot 0x44 (its WriteToSave) from `CreatureProperties::WriteToSaveList` 0x00796CD0.
                current: paragon_core::world::properties::saved_current(world, o, p), // CALL EDX at 0x00796E43
                regen: regeneration.map(|r| r.0),
                combat_regen: regeneration.map(|r| r.1),
            }
        })
        .collect()
}

/// A creature's quick bars as the writer 0x0062B1E0 puts them (`paragon_core::gui::quickbar::save_quickbars`).
pub(crate) fn quickslots_of(world: &World, id: u32) -> Vec<Quickslot> {
    paragon_core::gui::quickbar::save_quickbars(world, id)
        .into_iter()
        .map(|q| Quickslot {
            ability: q.ability,
            item_tag: q.item_tag,
            template: q.template,
            number: q.number,
            bar: q.bar,
        })
        .collect()
}

fn creature_of(world: &World, id: u32, hero: bool, live: Live<'_>) -> Option<SavedCreature> {
    let o = world.get(id)?;
    let state = |k: &str| o.state.get(k).copied();
    let set = state("weapon_set").unwrap_or(0);
    let mut equipment: Vec<SavedItem> = o
        .equipped
        .iter()
        .filter_map(|(slot, item)| item_of(world, *item, [*slot as f32, set as f32, 0.0]))
        .collect();
    equipment.extend(
        o.weapon_sets
            .iter()
            .filter_map(|((s, slot), item)| item_of(world, *item, [*slot as f32, *s as f32, 0.0])),
    );
    let pooled = paragon_core::game::party::membership::pool(world).contains(&id) || id == world.hero();
    let (plot, plain): (Vec<u32>, Vec<u32>) = o
        .inventory
        .iter()
        .partition(|id| world.get(**id).and_then(|o| o.item.as_ref()).is_some_and(|i| i.plot));
    let (commands, current_command, current_subactions) = crate::save::savecommand::commands_of(world, id, live);
    let mut abilities: Vec<i32> = o.abilities.iter().copied().collect();
    abilities.sort_unstable();
    // In the order switched on, as the exe keeps and saves them.
    let modal: Vec<i32> = o.creature.modal.clone();
    // The bar shown, the lock and the auto level-up, the writer 0x0062B1E0's, with party data only.
    let quickbar = paragon_core::gui::quickbar::save_quickbars_state(world, id);
    // The properties as `CCCreatureStats::SaveToStruct` 0x0071BA40 writes them (its passives taken off for its weapon
    // condition and put on for none), then the three lists `CreatureProperties::WriteToSave` 0x00797000 fills from them.
    let written = paragon_core::world::properties::save_to_struct(world, o);
    let properties = paragon_core::world::properties::write_to_save(world, &written, hero);
    Some(SavedCreature {
        plot_giver: state("plot_giver").unwrap_or(0) != 0,
        id,
        template: o
            .creature
            .pool
            .as_ref()
            .map_or_else(|| o.resref.clone(), |p| p.name.clone()),
        tag: o.tag.clone(),
        position: o.position.to_array(),
        orientation: o.saved_rotation().to_array(),
        active: o.active,
        follower_state: state("follower_state").unwrap_or(0),
        event_script: o.script.clone(),
        name_strref: None,
        name: o.strings.get("name").cloned(),
        immortal: state("immortal").unwrap_or(0) != 0,
        plot: state("plot").unwrap_or(0) != 0,
        // A group not given is the constructor's -1 (0x00699670, +0x3C0), as the core reads it.
        group: state("group").unwrap_or(-1),
        team: state("team").unwrap_or(-1),
        race: state("race").unwrap_or(0),
        rank: state("rank").unwrap_or(0),
        // `CCCreature::SaveToStruct` (0x006B2470): the importance +0xCF8 as 0x3F87 (0x006B24CB), NoPermDeath +0xBD8 as
        // 0x4060 (0x006B2F23).
        importance: state(paragon_core::world::area_index::CREATURE_IMPORTANCE).unwrap_or(0),
        no_perm_death: state("no_perm_death").unwrap_or(0) != 0,
        // The corpse's clock (+0xC88, ms) and its body bag (+0x790), kept as the engine saves them (SAVES.md "Dead creatures").
        time_since_death: o.creature.decay.dead_ms as i32,
        body_bag_id: state("body_bag").map(|b| b as u32),
        stealth: state("stealth").unwrap_or(0),
        items_scaled: o.creature.items_scaled,
        can_level_up: 0,
        // The controllable byte +0x7F9 as 0x404A (0x006B28BC), as `ForScript_SetControllable` left it.
        controllable: state("controllable").unwrap_or(1) != 0,
        interactive: state("interactive").unwrap_or(1) != 0,
        trackable: state("can_be_tracked").unwrap_or(1) != 0,
        non_party: paragon_core::game::party::membership::is_non_party_follower(world, id),
        follower_substate: state("follower_substate").unwrap_or(0),
        follower_locked: state("follower_locked").unwrap_or(0) != 0,
        follower_follow: state("follow_party_leader").unwrap_or(1) != 0,
        roam_radius: o.roam_radius,
        roam_center: o.roam.as_ref().map_or([0.0; 3], |r| r.position.to_array()),
        // The pool reference (+0xB60): the name (0x405E) is the resource's, with its extension, as the exe's CreatePool keeps it.
        pool_name: o.creature.pool.as_ref().map(|p| p.name.clone()).unwrap_or_default(),
        pool_available: o.creature.pool.as_ref().map(|p| p.available),
        has_stats: !o.properties.is_empty(),
        spells: Vec::new(),
        talents: abilities,
        skills: Vec::new(),
        modal_abilities: modal,
        stats: stats_of(world, &written, properties.own),
        heroic_stats: properties
            .heroic
            .into_iter()
            .map(|(property, base, modifier)| Stat {
                property,
                base,
                modifier,
                current: None,
                regen: None,
                combat_regen: None,
            })
            .collect(),
        // The party-wide properties (ids 2000 and up, SavegameHeroicPartyStatList 16352): the hero's record's alone.
        heroic_party_stats: properties
            .party
            .into_iter()
            .map(|(index, base)| Stat {
                property: index,
                base,
                ..Stat::default()
            })
            .collect(),
        quickslots: quickslots_of(world, id),
        has_quickbar: quickbar.is_some(),
        current_quickbar: quickbar.map_or(0, |q| q.current),
        quickbar_locked: quickbar.is_some_and(|q| q.locked),
        auto_level_up: quickbar.map_or(0, |q| q.auto_level_up),
        module_names: String::new(),
        module_overrides: String::new(),
        appearance: SavedAppearance {
            kind: (o.appearance > 0).then_some(o.appearance),
            gender: state("gender"),
            // The appearance's original row (+0x5A, SavegameAppearanceOriginalType 16327, written always by
            // 0x00748E90): as SetAppearanceType last made it, else the row itself. [I] That +0x5A starts as the
            // template's row (the template load's write of it is not read).
            original: o
                .creature
                .original_appearance
                .or((o.appearance > 0).then_some(o.appearance)),
            // `GetCreatureGoreLevel` (0x00748F24): 0 with the client's gore option off.
            gore: world.gore_level(id),
            // 0x00748F50: the appearance's +0x5D byte.
            decapitated: o.creature.decapitated,
            // 0x00748FD2: `GetSlotHeraldry(0..6)` into a list resized to 7.
            heraldry: o
                .creature
                .slot_looks
                .saved_heraldry()
                .iter()
                .map(|&h| i32::from(h))
                .collect(),
            // 0x00748FD5 to 0x00749003: the head-morph name (+0x1C8), not written where it is "Head_Morph"; the record's
            // "" is the field as the save's making left it.
            morph_name: paragon_core::animation::character::saved_morph_name(&o.creature.morph_name)
                .unwrap_or_default()
                .to_owned(),
        },
        equipment_set: set,
        equipment,
        // A pool member's backpack is the party's: kept once, with the party.
        backpack: if pooled { Vec::new() } else { items_of(world, &plain) },
        // A plot item of a creature (a key it carries) is in its plot list, as the party's are.
        plot_items: if pooled { Vec::new() } else { items_of(world, &plot) },
        money: 0,
        effects: effects_of(&o.effects, world.now),
        vars: script_variable_table_write_to_save(&o.locals), // CALL 0x006980E8
        morph: if hero {
            crate::creature::character::hero_morph_bytes()
        } else {
            Vec::new()
        },
        // SavegamePlayerSoundSet (16951): the creature's set (+0x96C).
        sound_set: paragon_core::world::creature::sound_set(world, id).to_owned(),
        // SavegameCreatureClassRankList (16464): the class list (+0x544) in its order, class and rank (`SaveSchema::AddCreatureCommonFields`
        // 0x006B7A30).
        class_ranks: world.get(id).map_or_else(Vec::new, |o| o.creature.class_ranks.clone()),
        commands,
        current_command,
        current_subactions,
        tactics: crate::save::savecommand::tactics_of(world, id),
        // Not laid over the file's (save_write.inc): the hero's portrait camera rides along as the save had it.
        portrait: None,
    })
}

fn placeable_of(world: &World, id: u32, o: &Object, live: Live<'_>) -> SavedPlaceable {
    let state = |k: &str| o.state.get(k).copied();
    let (commands, current_command, current_subactions) = crate::save::savecommand::commands_of(world, id, live);
    SavedPlaceable {
        plot_giver: state("plot_giver").unwrap_or(0) != 0,
        id,
        template: o.resref.clone(),
        tag: o.tag.clone(),
        position: o.position.to_array(),
        orientation: o.saved_rotation().to_array(),
        state: state(paragon_core::world::objects::PLACEABLE_STATE).unwrap_or(0),
        useable: state("interactive").unwrap_or(1) != 0,
        active: o.active,
        immortal: state("immortal").unwrap_or(0) != 0,
        plot: state("plot").unwrap_or(0) != 0,
        health: state("health").unwrap_or(0) as f32,
        max_health: state("max_health").unwrap_or(0) as f32,
        event_script: o.script.clone(),
        items: items_of(world, &o.inventory),
        max_items: Some(world.max_slots(id)), // CALL 0x007CA82B
        treasure_group: state("treasure_category").unwrap_or(0),
        rank: state("rank").unwrap_or(0),
        team: state("team").unwrap_or(-1),
        pick_lock: state("pick_lock_level").unwrap_or(0),
        // SavegameObjectTrapDetected (16259), the byte at +0x5EC (DAOLib dev/SAVE_WRITER.md): kept as a flag, the
        // script's value (SetTrapDetected's, an int stored whole at +0x5EC, 0x0074FBD0) being any nonzero; the writer keeps its
        // low byte (0x0074D7D8 `MOV AL, byte ptr [EDI + 0x5ec]`), which scripts' 0 and 1 fill alike.
        trap_detected: state("trap_detected").unwrap_or(0) as u8 != 0,
        // SavegameObjectDCDetectCheck / DCDisarmCheck (16260, 16261: +0x644, +0x648; DAOLib dev/SAVE_WRITER.md), written
        // where the placeable has them, as `CCPlaceable::SaveToStruct` does where the template has them.
        detect_check: state("trap_detection_difficulty"),
        disarm_check: state("trap_disarm_difficulty"),
        name_strref: None,
        // IsBodyBag (0x40D9) is the flag `SetIsBodyBag` stores (+0x600, `!= 0`, 0x0074D600), whatever the link; LootableObjectId
        // (0x40DA, +0x664) is the corpse the bag holds the loot of, -1 with none.
        body_bag: state(paragon_core::world::objects::placeables::IS_BODY_BAG).unwrap_or(0) != 0,
        lootable_object: state("body_bag_of").map(|c| c as u32),
        lootable_appearance: state(paragon_core::world::doors::BODY_BAG_APPEARANCE)
            .filter(|&a| a != 0)
            .and_then(|a| u16::try_from(a).ok()),
        // The object's +0x3CC, written wherever the struct has the field (`HasField` tested at 0x0074D7B3, SetFloat 0x3F86 at
        // 0x0074D7C3).
        interaction_radius: Some(o.interaction_radius),
        effects: effects_of(&o.effects, world.now),
        vars: script_variable_table_write_to_save(&o.locals), // CALL 0x006980E8
        commands,
        current_command,
        current_subactions,
    }
}

/// A store as the engine writes it (STO1, `Store::SaveToStruct` 0x007EB510) and reads it (`Store::LoadFromStruct` 0x007EB7F0): its
/// markdown (16150, +0x464), markup (16151, +0x454), gold (16152, +0x474) and most it pays (16153, +0x478), its buy lists in
/// their order (16154 +0x480, 16155 +0x490), and its stock with the repository's MaxItems (16156). Its variables are not
/// saved (the struct has none), nor its items' trade state (item +0x5C0).
fn store_of(world: &World, id: u32, o: &Object) -> SavedStore {
    let d = o.store.clone().unwrap_or_default();
    let rows = |l: &[i32]| l.iter().map(|r| *r as u32).collect();
    SavedStore {
        id,
        template: o.resref.clone(),
        tag: o.tag.clone(),
        position: o.position.to_array(),
        event_script: o.script.clone(),
        markup: Some(d.markup),
        markdown: Some(d.markdown),
        gold: Some(d.gold),
        max_buy_price: Some(d.max_buy_price),
        will_not_buy: rows(&d.will_not_buy),
        will_only_buy: rows(&d.will_only_buy),
        items: items_of(world, &o.inventory),
        // The repository's own save (+0x444's slot 0x10 at 0x007EB6DF, `ListItemLocation::SaveItemList` 0x007CA810) writes
        // its MaxItems (16226, 0x007CA840) after the list: a store's -1 unless a script set it.
        max_items: Some(world.max_slots(id)),
    }
}

/// The area object's saved struct: what the script world holds in it, and from `fixtures` what its load made that the script
/// world does not hold (the triggers' classes and points). The struct holds every list of the area (`whole`), as the engine's
/// writer 0x00683C80 writes it, when `fixtures` are this area's, the audio host's fields laid over by [`AudioNow`]; else the
/// triggers go without their shapes and the earlier struct's audio is carried ([`keep_audio`]).
pub(crate) fn area_of(
    world: &World,
    area: u32,
    fixtures: &crate::world::area::Fixtures,
    live: Live<'_>,
) -> Option<SavedArea> {
    let a = world.get(area)?;
    let travelling = paragon_core::game::party::membership::travelling(world);
    let whole = fixtures.areas.contains(&area);
    let mut out = SavedArea {
        whole,
        tag: a.tag.clone(),
        id: area,
        vars: script_variable_table_write_to_save(&a.locals),
        effects: effects_of(&a.effects, world.now),
        // What the party has explored (SavegameAreaMap), as the fog keeps it.
        explored: world
            .interface
            .explored
            .get(&a.tag.to_ascii_lowercase())
            .cloned()
            .unwrap_or_default(),
        // AreaMinImportance (0x3E94) from the area's +0x23C (0x00684092).
        min_creature_importance: a
            .state
            .get(paragon_core::world::area_index::AREA_MIN_IMPORTANCE)
            .copied(),
        ..SavedArea::default()
    };
    // The area's object-id array in its own order (`CCArea` +0x694, the list kept sorted by x: `WriteToSave` 0x00683C80 walks it
    // from the first, 0x00683EAD), so each saved list is in the order the area's load puts its objects back in.
    for id in paragon_core::world::creature::area_by_x(world, area) {
        let Some(o) = world.get(id).filter(|o| o.area == area && !travelling.contains(&id)) else {
            continue;
        };
        match o.kind {
            ObjectType::Creature => out.creatures.extend(creature_of(world, id, false, live)),
            ObjectType::Placeable => out.placeables.push(placeable_of(world, id, o, live)),
            ObjectType::Trigger => {
                let (commands, current_command, current_subactions) =
                    crate::save::savecommand::commands_of(world, id, live);
                let shape = fixtures.triggers.get(&id).filter(|_| whole);
                out.triggers.push(SavedTrigger {
                    commands,
                    current_command,
                    current_subactions,
                    id,
                    kind: paragon_core::world::area::trigger_save_label(shape.map(|s| s.trigger_type)).to_string(),
                    template: o.resref.clone(),
                    tag: o.tag.clone(),
                    position: o.position.to_array(),
                    orientation: o.saved_rotation().to_array(),
                    active: o.active,
                    event_script: o.script.clone(),
                    // Each point less the trigger's place, x, y and z, as the engine's writer keeps it (0x00799E10).
                    geometry: shape.map(|s| s.geometry.clone()).unwrap_or_default(),
                    vars: script_variable_table_write_to_save(&o.locals),
                    trigger_type: shape.map(|s| s.trigger_type),
                    // The audio regions' fields are the audio host's (`AudioNow`).
                    reverb: None,
                    sounds: Vec::new(),
                    music: None,
                });
            }
            ObjectType::Store => out.stores.push(store_of(world, id, o)),
            ObjectType::AreaOfEffect => out.aoe_objects.extend(crate::save::savegame::aoe_of(o)),
            ObjectType::Waypoint => out.waypoints.push(SavedWaypoint {
                id,
                tag: o.tag.clone(),
                position: o.position.to_array(),
                orientation: o.saved_rotation().to_array(),
                active: o.active,
                map_note: crate::ui::fog::map_note_of(o),
            }),
            _ => {}
        }
    }
    Some(out)
}

/// An area's audio carried from its earlier struct (`before`): what the script world does not hold whole, since a sound
/// object's fields (its event, volume, cones) and the reverb and sounds regions' are the audio host's (a music region is a
/// script object, and takes its states and its kind from the earlier trigger of its id). The shown area's is then laid
/// over from the host and the area's sound objects in the script world ([`AudioNow`]).
pub(crate) fn keep_audio(saved: &mut SavedArea, before: &SavedArea) {
    saved.sound_objects.clone_from(&before.sound_objects);
    saved.sounds = saved.sound_objects.len();
    for t in &mut saved.triggers {
        if let Some(b) = before.triggers.iter().find(|b| b.id == t.id) {
            t.kind.clone_from(&b.kind);
            t.reverb.clone_from(&b.reverb);
            t.sounds.clone_from(&b.sounds);
            t.music = b.music;
        }
    }
    for b in &before.triggers {
        if (b.reverb.is_some() || !b.sounds.is_empty()) && !saved.triggers.iter().any(|t| t.id == b.id) {
            saved.triggers.push(b.clone());
        }
    }
}

/// A sound object as the save holds it (0x007C2970).
fn sound_of(s: &daolib_sys::AreaSound) -> SavedSound {
    SavedSound {
        id: s.id,
        tag: s.tag.clone(),
        event: s.event.clone(),
        position: s.at,
        orientation: s.turn,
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
    }
}

/// An audio trigger of the area shown, as the audio host holds it.
struct AudioTrigger {
    kind: i32,
    tag: String,
    template: String,
    at: [f32; 3],
    turn: [f32; 4],
    active: bool,
    /// Its points less its place, x, y and z (16101).
    geometry: Vec<[f32; 3]>,
    /// The id a save gave it.
    saved_id: Option<u32>,
    reverb: String,
    sounds: Vec<SavedSound>,
    music: Option<SavedMusic>,
}

/// The audio of the area shown, as the host holds it now: the sound objects with the Active flag a script left
/// (`ActivateSoundByTag`, core's `SoundObjectState::set_active`), the reverb and sounds regions' presets and sounds, the
/// music regions' states (`SetMusicVolumeStateByTag`). What the writers 0x007C2970, 0x0079A450, 0x0079A600 (its sound list
/// 0x00799B90) and 0x00799FA0 write of them.
pub(crate) struct AudioNow {
    tag: String,
    /// The area was made without a save's struct, so a trigger the save lacks is the file's own and may be added.
    unsaved: bool,
    sounds: Option<Vec<SavedSound>>,
    /// The area's sound objects as its load made them, for a struct held whole when the ambience made none (the
    /// engine's writer 0x00683C80 writes every sound object of the area).
    own_sounds: Vec<SavedSound>,
    triggers: Vec<AudioTrigger>,
}

/// The area's own sound objects as the save writes them (0x007C2970), each over its object in the script world (`objects`,
/// the area's load's, in the list's order), which is what the scripts' sound commands change: its id and its Active flag
/// (`SOUND_ACTIVE`). One with no such object is written as the list holds it.
fn own_sounds_of(
    script: Option<&paragon_core::world::World>,
    list: &[daolib_sys::AreaSound],
    objects: &[u32],
) -> Vec<SavedSound> {
    list.iter()
        .enumerate()
        .map(|(i, s)| {
            let mut saved = sound_of(s);
            let object = objects
                .get(i)
                .and_then(|&id| script?.get(id))
                .filter(|o| o.kind == ObjectType::Sound);
            if let Some(o) = object {
                saved.id = o.id;
                saved.active = o.sound_active();
            }
            saved
        })
        .collect()
}

impl AudioNow {
    /// An area's audio, with what the ambience and the music host hold of it (`music`, the music regions' states) and its
    /// own sound objects as the script world holds them (`objects`, `KeptArea::sounds`).
    fn of_area(
        world: &bevy::ecs::world::World,
        shown: &crate::world::area::Area,
        music: &[(usize, paragon_core::audio::MusicVolumeTrigger)],
        objects: &[u32],
    ) -> Self {
        let ambience = world.get_resource::<crate::audio::ambience::Ambience>();
        let script = world.get_resource::<crate::scripting::ScriptWorld>().map(|s| &s.0);
        let made = ambience.and_then(|a| a.saved(&shown.tag));
        let triggers = shown
            .triggers
            .iter()
            .enumerate()
            .filter(|(_, t)| matches!(t.kind, 3..=5))
            .map(|(i, t)| {
                let at = t.placed.at;
                let sounds = match &made {
                    Some((_, regions)) => regions
                        .iter()
                        .find(|(r, _)| *r == i)
                        .map(|(_, l)| l.iter().map(sound_of).collect())
                        .unwrap_or_default(),
                    None => t.sounds.iter().map(sound_of).collect(),
                };
                let music = (t.kind == 5).then(|| {
                    music.iter().find(|(r, _)| *r == i).map_or_else(
                        || {
                            t.saved_music.unwrap_or_else(|| {
                                let m = paragon_core::audio::MusicVolumeTrigger::from_file(
                                    t.music.enter_state,
                                    t.music.exit_state,
                                    t.music.enter_delay_ms,
                                    t.music.exit_delay_ms,
                                );
                                SavedMusic {
                                    enter_state: m.enter_state,
                                    exit_state: m.exit_state,
                                    enter_delay_s: m.enter_delay_s,
                                    exit_delay_s: m.exit_delay_s,
                                }
                            })
                        },
                        |(_, m)| SavedMusic {
                            enter_state: m.enter_state,
                            exit_state: m.exit_state,
                            enter_delay_s: m.enter_delay_s,
                            exit_delay_s: m.exit_delay_s,
                        },
                    )
                });
                AudioTrigger {
                    kind: t.kind,
                    tag: t.placed.tag.clone(),
                    template: t.placed.template.clone(),
                    at: at.to_array(),
                    turn: t.placed.turn.to_array(),
                    active: t.placed.active,
                    geometry: t.geometry.clone(),
                    saved_id: t.placed.saved.as_ref().map(|s| s.id()),
                    reverb: t.reverb.clone(),
                    sounds,
                    music,
                }
            })
            .collect();
        Self {
            tag: shown.tag.clone(),
            unsaved: shown.saved_id.is_none(),
            sounds: made.map(|(own, _)| own_sounds_of(script, &own, objects)),
            own_sounds: own_sounds_of(script, &shown.sounds, objects),
            triggers,
        }
    }

    /// The audio of the area shown, if one is: what the area's writer (`CCArea::WriteToSave` 0x00683C80) asks of each sound
    /// object and audio region through its slot 21.
    pub(crate) fn of(world: &bevy::ecs::world::World) -> Option<Self> {
        let shown = world.get_resource::<crate::world::level::AreaToShow>()?.0.as_ref()?;
        let music = world
            .get_resource::<crate::audio::music::Music>()
            .map(|m| m.saved_regions())
            .unwrap_or_default();
        // Its own sound objects, the ones its load made (the area object shown, while it is this area).
        let objects = world
            .get_resource::<crate::world::level::ShownArea>()
            .and_then(|s| s.0)
            .and_then(|id| world.get_resource::<crate::world::area::KeptAreas>()?.0.get(&id))
            .filter(|k| k.area.tag.eq_ignore_ascii_case(&shown.tag))
            .map(|k| k.sounds.clone())
            .unwrap_or_default();
        Some(Self::of_area(world, shown, &music, &objects))
    }

    /// The audio of an area of the list in memory that is not shown: its load's, as the audio host holds only the area
    /// shown's (every area of the list is built whole at the list's load, its sound objects too), with its own sound
    /// objects as the script world holds them.
    pub(crate) fn of_kept(world: &bevy::ecs::world::World, kept: &crate::world::area::KeptArea) -> Self {
        Self::of_area(world, &kept.area, &[], &kept.sounds)
    }

    /// Lays it over the area's saved struct, if it is the area shown.
    pub(crate) fn apply(&self, saved: &mut SavedArea) {
        if !saved.tag.eq_ignore_ascii_case(&self.tag) {
            return;
        }
        if let Some(sounds) = self.sounds.as_ref().or(saved.whole.then_some(&self.own_sounds)) {
            saved.sounds = sounds.len();
            saved.sound_objects.clone_from(sounds);
        }
        for t in &self.triggers {
            // The same trigger as the load pairs them (`overlay_area`): the tag or template, within a metre.
            let found = saved
                .triggers
                .iter()
                .enumerate()
                .filter(|(_, s)| s.tag.eq_ignore_ascii_case(&t.tag) || s.template.eq_ignore_ascii_case(&t.template))
                .map(|(i, s)| (i, Vec3::from_array(s.position).distance(Vec3::from_array(t.at))))
                .filter(|(_, d)| *d < 1.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i);
            let at = match found {
                Some(i) => i,
                // A region the audio host makes alone is added when the save knows its id, or has no struct of the area
                // (a new game): else the file's own record of it stays as it is.
                None if t.kind != 5 && (t.saved_id.is_some() || self.unsaved) => {
                    saved.triggers.push(SavedTrigger {
                        id: t.saved_id.unwrap_or(0),
                        template: t.template.clone(),
                        tag: t.tag.clone(),
                        position: t.at,
                        orientation: t.turn,
                        active: t.active,
                        geometry: t.geometry.clone(),
                        ..SavedTrigger::default()
                    });
                    saved.triggers.len() - 1
                }
                None => continue,
            };
            let s = &mut saved.triggers[at];
            s.kind = match t.kind {
                3 => "TRAR",
                4 => "TRAV",
                _ => "TRAM",
            }
            .into();
            if t.kind != 5 {
                s.reverb = Some(t.reverb.clone());
            }
            if t.kind == 4 {
                s.sounds.clone_from(&t.sounds);
            }
            s.music = t.music;
        }
    }
}

/// The tests' [`capture_of_kind`]: a manual save's, with no tables.
#[cfg(test)]
pub fn capture(
    world: &World,
    base: Option<&Save>,
    tree: &savegame::SaveTree,
    fixtures: &crate::world::area::Fixtures,
    live: Live<'_>,
) -> Result<Save, String> {
    capture_of_kind(
        world,
        base,
        tree,
        fixtures,
        live,
        paragon_core::game_modes::screens::SAVE_KIND_MANUAL,
        None,
    )
}

/// The game as it is, written as a save: the area the party is in from the script world, every other area the
/// save tree holds (those left, those of the save loaded) as the tree has it. `base` is the save it was loaded
/// from. `save_kind` is the proxy's kind of the save and `data` the install's tables (a post-campaign save's entry is the
/// table's: `paragon_core::world::transition::module_write_to_save_entry`).
pub fn capture_of_kind(
    world: &World,
    base: Option<&Save>,
    tree: &savegame::SaveTree,
    fixtures: &crate::world::area::Fixtures,
    live: Live<'_>,
    save_kind: i32,
    data: Option<&dyn paragon_core::world::game::Data>,
) -> Result<Save, String> {
    let hero = world.hero();
    let h = world.get(hero).ok_or("no hero")?;
    // `CCModule::WriteToSave` (0x005FEC00): the list, the area and the creature of the entry. None is not a save in play (a world
    // of no area list): the hero's area, the base's list and the place of the creature led, as before this port.
    let entry = paragon_core::world::transition::module_write_to_save_entry(world, save_kind, data);
    let lead = entry
        .as_ref()
        .and_then(|e| world.get(e.creature))
        .or_else(|| world.get(paragon_core::game::party::selection::controlled(world)))
        .unwrap_or(h);
    let here = world.get(h.area).map(|a| a.tag.clone()).unwrap_or_default();
    // The areas the script world has objects of: each as a saved struct; the base's others kept.
    let mut areas: Vec<SavedArea> = Vec::new();
    let mut area_objects: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|id| world.get(*id).is_some_and(|o| o.kind == ObjectType::Area))
        .collect();
    area_objects.sort_unstable();
    for id in area_objects {
        if let Some(mut a) = area_of(world, id, fixtures, live) {
            if let Some(before) = tree.area(&a.tag) {
                if !a.whole {
                    keep_audio(&mut a, &before);
                }
                a.rooms_viewed = before.rooms_viewed;
            }
            // The area shown keeps the rooms seen so far.
            if a.tag == here {
                a.rooms_viewed = crate::world::rooms::viewed_now(std::mem::take(&mut a.rooms_viewed));
            }
            areas.push(a);
        }
    }
    // The areas not loaded are the tree's: those left, and those of the save the game came from.
    for tag in tree.tags() {
        if !areas.iter().any(|a| a.tag.eq_ignore_ascii_case(&tag))
            && let Some(a) = tree.area(&tag)
        {
            areas.push(a);
        }
    }
    let module = world.get(world.module());
    let groups = world.saved_hostility_rows();
    // The journal's three lists (`Journal::WriteToSave` 0x006ED770).
    let journal_lists = world.journal.write_to_save();
    let campaign = SavedCampaign {
        id: world.module(),
        resource: base.map(|b| b.campaign.resource.clone()).unwrap_or_default(),
        creature_time_before_decay: decay_total(world, base),
        vars: module
            // Only the changed ones, as for every object (`script_variable_table_write_to_save`).
            .map(|m| script_variable_table_write_to_save(&m.locals)) // CALL 0x005FEF26
            .unwrap_or_default(),
        entry_area: entry.as_ref().map_or(here, |e| e.area.clone()),
        entry_area_list: match &entry {
            Some(e) => e.area_list.clone(),
            None => base.map(|b| b.campaign.entry_area_list.clone()).unwrap_or_default(),
        },
        // The controlled character's place, not the hero's: an original save (Brecilian Forest, the
        // hero leading and Morrigan selected, SavegameSelectedCharacter 26306) keeps hers here, 0.8 m
        // from the hero's own record: `CCModule::WriteToSave` (0x005FEC00) writes the controlled creature's place (the player's
        // controlled creature, its position +0x120 and orientation +0x130) as the entry place.
        entry_position: lead.position.to_array(),
        entry_orientation: {
            let t = Quat::from_rotation_z(lead.facing().to_radians()) * Vec3::Y;
            [t.x, t.y, t.z]
        },
        groups,
        journal_active: journal_lists[0].iter().map(quest_of).collect(),
        journal_completed: journal_lists[1].iter().map(quest_of).collect(),
        journal_bare: journal_lists[2].iter().map(quest_of).collect(),
        // Every group of the journal's PlotGroups, in its order (the GROU list, 0x408D: `Journal::WriteToSave` 0x006ED770 writes
        // each of +0xA0, the loop at 0x006EE182 to 0x006EE23B, an unset Priority as its 0xFFFF).
        journal_groups: world
            .journal
            .groups
            .iter()
            .map(|g| daolib_sys::save::SavedJournalGroup {
                resref: g.resref.clone(),
                priority: g.priority,
                open_in_current: g.open_in_current,
                open_in_completed: g.open_in_completed,
            })
            .collect(),
        plot_actions: {
            let mut ids: Vec<i32> = world
                .plot_actions
                .states
                .keys()
                .chain(world.plot_actions.counts.keys())
                .copied()
                .collect();
            ids.sort_unstable();
            ids.dedup();
            ids.into_iter()
                .map(|id| {
                    [
                        id,
                        world.plot_actions.states.get(&id).copied().unwrap_or(0),
                        world.plot_actions.counts.get(&id).copied().unwrap_or(-1),
                        i32::from(world.plot_actions.updated.contains(&id)),
                    ]
                })
                .collect()
        },
        plot_actions_enabled: world.plot_actions.enabled,
        plot_actions_set: Some(world.plot_actions.set),
        world_map: {
            let wm = &world.interface.world_map;
            wm.maps.get(&wm.primary).map(|m| m.tag.clone()).unwrap_or_default()
        },
        world_map_secondary: {
            let wm = &world.interface.world_map;
            wm.maps.get(&wm.secondary).map(|m| m.tag.clone()).unwrap_or_default()
        },
        world_map_gui: world.interface.world_map.gui_status,
        plot_destinations: world.interface.plot_destinations.clone(),
        journal_marked: world.journal.marked.clone(),
        // The journal's story text (+0x1A4), written as 0x407F by `Journal::WriteToSave` (0x006ED770: `LEA EAX,[ESI+0x1a4] / PUSH
        // 0x407f / CALL 0x00630810` at 0x006EE249-0x006EE257), the current one, before the marked resref (0x407E, 0x006EE2B6).
        journal_story_text: (world.interface.story_text != u32::MAX).then_some(world.interface.story_text),
        journal_conversations: world.journal.conversations.clone(),
        // The barks are the dialogue's (`capture_any` fills them).
        ambient_dialogs: Vec::new(),
        // Every pin by its map's tag and its own, with its status.
        world_map_pins: {
            let wm = &world.interface.world_map;
            let mut pins: Vec<(String, String, i32)> = wm
                .pins
                .values()
                .map(|p| {
                    let map = wm.maps.get(&p.map).map(|m| m.tag.clone()).unwrap_or_default();
                    (map, p.def.tag.clone(), p.status)
                })
                .collect();
            pins.sort();
            pins
        },
        world_map_activated: {
            let wm = &world.interface.world_map;
            let mut flagged: Vec<(String, String)> = wm
                .pins
                .values()
                .filter(|p| p.activated)
                .map(|p| {
                    let map = wm.maps.get(&p.map).map(|m| m.tag.clone()).unwrap_or_default();
                    (map, p.def.tag.clone())
                })
                .collect();
            flagged.sort();
            Some(flagged)
        },
        world_map_flashing: {
            let wm = &world.interface.world_map;
            wm.pins
                .values()
                .filter(|p| p.flash)
                .map(|p| {
                    (
                        wm.maps.get(&p.map).map(|m| m.tag.clone()).unwrap_or_default(),
                        p.def.tag.clone(),
                    )
                })
                .collect()
        },
        // The pins' `LastState` (+0x98, field 0x4199, written by `MapLocation::SaveToStruct` 0x007F6B60 at 0x007F6BF7): those
        // that are not 0, which the Fade map's movie sets.
        world_map_pin_last_states: {
            let wm = &world.interface.world_map;
            wm.pins
                .values()
                .filter(|p| p.last_state != 0)
                .map(|p| {
                    let map = wm.maps.get(&p.map).map(|m| m.tag.clone()).unwrap_or_default();
                    (map, p.def.tag.clone(), p.last_state)
                })
                .collect()
        },
        // The pins given a name of their own (`SetWorldMapLocationLocName`): the others show their file's.
        world_map_pin_names: {
            let wm = &world.interface.world_map;
            wm.pins
                .values()
                .filter(|p| p.name != p.def.name)
                .map(|p| {
                    let map = wm.maps.get(&p.map).map(|m| m.tag.clone()).unwrap_or_default();
                    (map, p.def.tag.clone(), p.name)
                })
                .collect()
        },
        world_map_last_pin: world.interface.world_map.last_pin_clicked,
        // Each map's player pin and route (fields 16785, 16796, 16797).
        world_map_maps: world
            .world_map_routes()
            .into_iter()
            .map(|(tag, player, before, after)| daolib_sys::save::SavedWorldMapMap {
                tag,
                player,
                before,
                after,
            })
            .collect(),
    };
    let party_id = world.party();
    let pack: Vec<u32> = world.backpack(hero).to_vec();
    let (plot_items, backpack): (Vec<u32>, Vec<u32>) = pack
        .into_iter()
        .partition(|id| world.get(*id).and_then(|o| o.item.as_ref()).is_some_and(|i| i.plot));
    // The party's own part, as `CCParty::WriteToSave` (0x006343A0) writes it.
    let written = paragon_core::game::party::membership::write_to_save(world);
    let party = SavedParty {
        id: party_id,
        // The active party in its order, then the rest of the pool in the pool's: a load joins them in this order.
        pool: written
            .pool
            .iter()
            .filter_map(|&m| creature_of(world, m, false, live))
            .collect(),
        backpack: items_of(world, &backpack),
        plot_items: items_of(world, &plot_items),
        money: world
            .get(party_id)
            .and_then(|p| p.state.get("money"))
            .copied()
            .unwrap_or(0),
        max_items: Some(world.max_slots(hero)), // CALL 0x007CA82B
        recipes: world.recipes.clone(),
        selected: written.selected,
        leader: written.leader,
        approval: written.approval.iter().map(|r| (r.0, r.1)).collect(),
        approval_desc: written.approval.iter().filter_map(|r| r.2.map(|d| (r.0, d))).collect(),
        picker_gui_status: written.picker_gui_status,
        hold_positions: Some(written.hold_positions),
        run_in_drive_mode: Some(written.run),
        quickbar_locked: Some(written.quickbar_locked),
        auto_level_default: Some(written.auto_level_default),
        backpack_sort: written.backpack_sort,
        quickbar_expand: written.quickbar_expand,
        stored_items: written
            .stored_items
            .iter()
            .map(|&(item, s)| daolib_sys::save::SavedStoredItem {
                item,
                owner: s.owner,
                slot: s.slot,
                weapon_set: s.weapon_set,
            })
            .collect(),
        new_items: written.new_items,
        // Every plot the manager holds, in its list's order, zero words included (`PlotManager::WriteToSave` 0x0075CE00).
        plots: world
            .plots_stored()
            .into_iter()
            .map(|(guid, words)| SavedPlot { guid, words })
            .collect(),
        // The plot manager's list (PLMR 0x4089, `PlotManager::WriteToSave` 0x0075CE00): the codex's Updated entries
        // (`GetUnreadCodexEntryNames` 0x006F1EE0).
        unread_codex: world.journal.codex.get_unread_codex_entry_names(),
        seen_lines: written.seen_lines,
    };
    let mut hero_saved = creature_of(world, hero, true, live).ok_or("no hero")?;
    // The hero is in the party unless a script made it a follower of another state (the Fade).
    if hero_saved.follower_state == 0 {
        hero_saved.follower_state = 1;
    }
    let area_tags = areas.iter().map(|a| a.tag.clone()).collect();
    // The first id pool's cursor: the last object id the world handed out (`WorldDatabase::WriteToSave` 0x004D5AD0).
    let mut next = world.id_cursors()[0];
    next = next.max(base.map_or(0, |b| b.last_object_id));
    let mut save = Save::from_parts(
        campaign,
        hero_saved,
        party,
        areas,
        area_tags,
        world.play_time() as i32,
        next,
    );
    // The id pool list, all three pools (`WorldDatabase::WriteToSave` 0x004D5AD0): a load puts each back. The `.das` writer
    // (native `save_write.inc`) does not take it from the model: it keeps its original's list and raises pool 0's last id.
    save.id_pools = world.world_database_write_to_save().to_vec();
    save.world_timer = world.world_timer();
    save.next_effect_id = paragon_core::game::effects::effect_counter(world);
    // The version struct's cheat byte (16007), which SetCheatUsedFlag (0x00643570) sets on the game's save.
    save.cheat_used = world.interface.cheat_used;
    // The player's map settings, PLYR's 16295 and 16296.
    save.map_zoom = world.map_zoom;
    save.map_legend = world.legend_visible;
    save.events = events_of(world);
    if let Some(base) = base {
        keep_stored_poses(&mut save, base, tree);
        // An imported hero's module history stands as the file had it.
        save.hero.module_names = base.hero.module_names.clone();
        save.hero.module_overrides = base.hero.module_overrides.clone();
        for c in &mut save.party.pool {
            if let Some(b) = base.party.pool.iter().find(|b| b.id == c.id) {
                c.module_names = b.module_names.clone();
                c.module_overrides = b.module_overrides.clone();
            }
        }
    }
    Ok(save)
}

/// An object that has not moved keeps the pose the file stored. The script world holds a facing in degrees and a position
/// as `f32`, from which the quaternion and the vector are made again, a few units in the last place off the file's: within
/// [`POSE_EPSILON`] the stored bits are written back, so a save with no play gives back what it read (#373).
const POSE_EPSILON: f32 = 1e-4;

fn keep_pose(position: &mut [f32; 3], orientation: &mut [f32; 4], before: ([f32; 3], [f32; 4])) {
    let near = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < POSE_EPSILON);
    if near(position, &before.0) {
        *position = before.0;
    }
    // The quaternion is the exe's own rule (`Object::saved_rotation`, `CCObject::SaveToStruct` 0x00697EE0), its tilt and a
    // placeable's roll included: only its rounding is put back.
    if near(orientation, &before.1) {
        *orientation = before.1;
    }
}

/// The vectors of a command's data (a move's target, a turn's direction) are made again from the script world's place and
/// facing, a unit in the last place off the file's: within [`POSE_EPSILON`] the stored ones stay.
fn keep_vectors(data: &mut DataArrays, before: &DataArrays) {
    let near = |a: &[f32; 3], b: &[f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < POSE_EPSILON);
    if data.vectors.len() == before.vectors.len() && data.vectors.iter().zip(&before.vectors).all(|(a, b)| near(a, b)) {
        data.vectors.clone_from(&before.vectors);
    }
}

/// A creature's, placeable's or trigger's commands: the vectors of those that are the file's still.
fn keep_commands(
    (current, queue, subs): (
        &mut Option<SavedCommand>,
        &mut [SavedCommand],
        &mut Option<Vec<SavedSubaction>>,
    ),
    (b_current, b_queue, b_subs): (&Option<SavedCommand>, &[SavedCommand], &Option<Vec<SavedSubaction>>),
) {
    // A command the world still holds as the file's restores to is written as the file has it: the data arrays of a command
    // are re-made in one shape per kind (`saved_from_command`), which a file's of another shape (a play-animation of 6 ints,
    // a floats array of 4) does not have. It is the file's when both translate to the same command.
    let same = |c: &SavedCommand, b: &SavedCommand| {
        *c == savecommand::saved_from_command(&savecommand::command_from_saved(b, 0, 0.0))
    };
    if let (Some(c), Some(b)) = (current, b_current)
        && c.kind == b.kind
    {
        keep_vectors(&mut c.data, &b.data);
        if same(c, b) {
            *c = b.clone();
        }
    }
    for (c, b) in queue.iter_mut().zip(b_queue) {
        if c.kind == b.kind {
            keep_vectors(&mut c.data, &b.data);
            if same(c, b) {
                *c = b.clone();
            }
        }
    }
    if let (Some(c), Some(b)) = (subs, b_subs) {
        for (c, b) in c.iter_mut().zip(b) {
            if c.kind == b.kind {
                keep_vectors(&mut c.data, &b.data);
                if savecommand::subaction_from_saved(c) == savecommand::subaction_from_saved(b) {
                    *c = b.clone();
                }
            }
        }
    }
}

fn keep_stored_poses(save: &mut Save, base: &Save, tree: &savegame::SaveTree) {
    // An event due at the same moment, to the millisecond or so of the clocks' rounding, keeps the file's day and time.
    // An event already due when the file was saved keeps its own moment (`World::load`, 0x0064AAD0), and one the file has
    // that is still overdue keeps the file's moment.
    let moment = |e: &SavedEvent| i64::from(e.day) * paragon_core::world::state::timer::DAY_MS + i64::from(e.time);
    let clock = |t: (i32, i32)| i64::from(t.0) * paragon_core::world::state::timer::DAY_MS + i64::from(t.1);
    let (was, now) = (clock(base.world_timer), clock(save.world_timer));
    // The script's own target is the entry's where the file had none, and the caller the script's creator (`World::load`):
    // an event that is the file's still is written as the file has it, with its none and its caller.
    let script = |e: &SavedEvent| {
        e.script.clone().map(|mut s| {
            if s.target == u32::MAX {
                s.target = e.target;
            }
            s
        })
    };
    for e in &mut save.events {
        let due = |b: &SavedEvent| {
            (moment(b) - moment(e)).abs() <= 5 || (moment(b) <= was && moment(e) <= now + 5 && moment(e) >= moment(b))
        };
        if let Some(b) = base
            .events
            .iter()
            .find(|b| (b.id, b.target) == (e.id, e.target) && script(b) == script(e) && due(b))
        {
            *e = b.clone();
        }
    }
    keep_pose(
        &mut save.hero.position,
        &mut save.hero.orientation,
        (base.hero.position, base.hero.orientation),
    );
    keep_commands(
        (
            &mut save.hero.current_command,
            &mut save.hero.commands,
            &mut save.hero.current_subactions,
        ),
        (
            &base.hero.current_command,
            &base.hero.commands,
            &base.hero.current_subactions,
        ),
    );
    for c in &mut save.party.pool {
        if let Some(b) = base.party.pool.iter().find(|b| b.id == c.id) {
            keep_pose(&mut c.position, &mut c.orientation, (b.position, b.orientation));
            keep_commands(
                (&mut c.current_command, &mut c.commands, &mut c.current_subactions),
                (&b.current_command, &b.commands, &b.current_subactions),
            );
        }
    }
    let entry = &mut save.campaign;
    let before = &base.campaign;
    if entry.entry_area.eq_ignore_ascii_case(&before.entry_area) {
        let near = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < POSE_EPSILON);
        if near(&entry.entry_position, &before.entry_position) {
            entry.entry_position = before.entry_position;
        }
        if near(&entry.entry_orientation, &before.entry_orientation) {
            entry.entry_orientation = before.entry_orientation;
        }
    }
    for a in &mut save.areas {
        let Some(b) = tree.area(&a.tag) else {
            continue;
        };
        for c in &mut a.creatures {
            if let Some(b) = b.creatures.iter().find(|b| b.id == c.id) {
                keep_pose(&mut c.position, &mut c.orientation, (b.position, b.orientation));
                keep_commands(
                    (&mut c.current_command, &mut c.commands, &mut c.current_subactions),
                    (&b.current_command, &b.commands, &b.current_subactions),
                );
            }
        }
        for p in &mut a.placeables {
            if let Some(b) = b.placeables.iter().find(|b| b.id == p.id) {
                keep_pose(&mut p.position, &mut p.orientation, (b.position, b.orientation));
                keep_commands(
                    (&mut p.current_command, &mut p.commands, &mut p.current_subactions),
                    (&b.current_command, &b.commands, &b.current_subactions),
                );
            }
        }
        for s in &mut a.stores {
            if let Some(b) = b.stores.iter().find(|b| b.id == s.id)
                && s.position
                    .iter()
                    .zip(&b.position)
                    .all(|(x, y)| (x - y).abs() < POSE_EPSILON)
            {
                s.position = b.position;
            }
        }
        for w in &mut a.waypoints {
            if let Some(b) = b.waypoints.iter().find(|b| b.id == w.id) {
                keep_pose(&mut w.position, &mut w.orientation, (b.position, b.orientation));
            }
        }
    }
}

/// The events waiting in the world's queue as the save keeps them: [`World::write_event_queue`]
/// (`AIMaster::WriteEventQueue` 0x0064A9D0) put in the save's records.
pub(crate) fn events_of(world: &World) -> Vec<SavedEvent> {
    world
        .write_event_queue()
        .into_iter()
        .map(|w| SavedEvent {
            kind: if w.script_template { "ESCR" } else { "EBAS" }.into(),
            day: w.day,
            time: w.time,
            caller: w.caller,
            target: w.target,
            id: w.id,
            script: w.data.map(|q| {
                let e = &q.event;
                SavedScriptEvent {
                    kind: e.kind,
                    creator: e.creator,
                    target: e.target,
                    script: q.script.clone().unwrap_or_default(),
                    data: DataArrays {
                        ints: e.ints.clone(),
                        floats: e.floats.clone(),
                        bools: Vec::new(),
                        objects: e.objects.clone(),
                        strings: e.strings.clone(),
                        vectors: Vec::new(),
                        quaternions: Vec::new(),
                    },
                }
            }),
        })
        .collect()
}

/// Writes a save as JSON.
pub fn write(save: &Save, path: &Path) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let json = serde_json::to_vec(save).map_err(|e| e.to_string())?;
    // Read back before it is let near the file, flushed, then renamed over: a failed or interrupted write leaves the old.
    serde_json::from_slice::<Save>(&json).map_err(|e| format!("the written save does not read back: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
        f.write_all(&json)
            .and_then(|()| f.sync_all())
            .map_err(|e| format!("{}: {e}", tmp.display()))?;
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })
}

/// Reads a save written by [`write`].
pub fn read(path: &Path) -> Result<Save, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// The running game as a save (the model), with the save it was loaded from if there was one.
/// Whether a save may be taken is not asked here but where it is asked for (`saving::ask`, `screens::save_allowed`: the
/// handler 0x006D1C60 gates the message, and the write runs later in the loading mode, whose flag is off).
pub fn capture_game(world: &bevy::ecs::world::World) -> Result<(Save, Option<std::sync::Arc<Save>>), String> {
    capture_any(world, paragon_core::game_modes::screens::SAVE_KIND_MANUAL)
}

/// The running game as a save of the proxy's kind `save_kind`, whatever the mode (the gate is `saving::ask`'s).
pub fn capture_any(
    world: &bevy::ecs::world::World,
    save_kind: i32,
) -> Result<(Save, Option<std::sync::Arc<Save>>), String> {
    let script = world.resource::<crate::scripting::ScriptWorld>();
    let base = world.get_resource::<savegame::LoadedGame>().map(|l| l.save.clone());
    let fixtures = world
        .get_resource::<crate::world::area::Fixtures>()
        .cloned()
        .unwrap_or_default();
    let tree = world.get_resource::<savegame::SaveTree>().cloned().unwrap_or_default();
    let live = crate::scripting::commands::live_of(world);
    let install = world.get_resource::<crate::world::level::Install>();
    let data = install.map(|i| crate::scripting::install_data::InstallData::new(&i.0, None));
    let mut save = capture_of_kind(
        &script.0,
        base.as_deref(),
        &tree,
        &fixtures,
        &live,
        save_kind,
        data.as_ref().map(|d| d as &dyn paragon_core::world::game::Data),
    )?;
    // The sound objects and audio regions, which the audio host holds (the shown area's; the others of the list in memory are
    // their loads', and those of other lists the tree's).
    if let Some(audio) = AudioNow::of(world) {
        save.areas.iter_mut().for_each(|a| audio.apply(a));
    }
    if let Some(kept) = world.get_resource::<crate::world::area::KeptAreas>() {
        let shown = world.get_resource::<crate::world::level::ShownArea>().and_then(|s| s.0);
        for (id, k) in kept.0.iter().filter(|(id, _)| Some(**id) != shown) {
            let audio = AudioNow::of_kept(world, k);
            for a in save.areas.iter_mut().filter(|a| a.id == *id) {
                audio.apply(a);
                // The rooms seen in it when it was last shown.
                if !k.rooms_viewed.is_empty() {
                    a.rooms_viewed.clone_from(&k.rooms_viewed);
                }
            }
        }
    }
    // The ambient dialogue manager's barks (list 16530), which live with the dialogue's entities.
    save.campaign.ambient_dialogs = crate::conversation::dialogue::saved_barks(world);
    if let Some(install) = world.get_resource::<crate::world::level::Install>() {
        split_save_abilities(&mut save, &install.0);
    }
    Ok((save, base))
}

/// The running game as the loading mode's worker saves it (`GameModeLoading::Worker` 0x006C6520): [`capture_any`], with the
/// hero's record at the place and turn the worker's state 5 writes it with
/// (`paragon_core::world::transition::game_mode_loading_worker_hero_place`: a post-campaign save's are the table's). The state's
/// move of the hero there and back is made first: it leaves the world as it was but for the events it queues, which the
/// engine's later state 7 writes too, and what the states before it write (the module's entry, the areas, the party) is
/// of the hero where it stands, as it does again by then.
pub fn capture_saving(
    world: &mut bevy::ecs::world::World,
    save_kind: i32,
) -> Result<(Save, Option<std::sync::Arc<Save>>), String> {
    let place = worker_hero_place(world, save_kind);
    let (mut save, base) = capture_any(world, save_kind)?;
    if let Some((position, orientation)) = place {
        save.hero.position = position;
        save.hero.orientation = orientation;
    }
    Ok((save, base))
}

/// The worker's state 5 over the app's script world, with the install's tables; none without an install (no table).
fn worker_hero_place(world: &mut bevy::ecs::world::World, save_kind: i32) -> Option<([f32; 3], [f32; 4])> {
    use crate::scripting::{ScriptCache, ScriptWorld};
    use bevy::prelude::Mut;
    if !world.contains_resource::<ScriptWorld>() || !world.contains_resource::<ScriptCache>() {
        return None;
    }
    world.resource_scope(|world, mut script: Mut<ScriptWorld>| {
        world.resource_scope(|world, mut cache: Mut<ScriptCache>| {
            let install = world.get_resource::<crate::world::level::Install>()?;
            crate::scripting::with_functions(&mut script, &install.0, &mut cache, None, |f| {
                paragon_core::world::transition::game_mode_loading_worker_hero_place(f, save_kind)
            })
        })
    })
}

/// [`split_abilities`] over every creature of a save, by the install's abi_base.
pub fn split_save_abilities(save: &mut Save, install: &daolib_sys::Index) {
    let areas = save.areas.iter_mut().flat_map(|a| a.creatures.iter_mut());
    let creatures = areas
        .chain(save.party.pool.iter_mut())
        .chain(std::iter::once(&mut save.hero));
    split_abilities(creatures, &|a| {
        install
            .worksheet_cell(1, a, "AbilityType")
            .ok()
            .and_then(|c| c.number())
            .map(|n| n as i32)
    });
}

/// Each creature's abilities into the three lists a save keeps, by abi_base's AbilityType: talents 16306, spells 16305 and
/// skills 16307 (the writer's lists, `CCCreatureStats::WriteToSave` 0x0071EDC0's mirror, SAVE_WRITER.md), each in the order
/// given (`AddAbility` 0x0071EAC0 appends to its type's vector). An item's ability (type 4) is not saved: the item gives
/// it again; one with no row is in none (`AddAbility` returns before the add).
fn split_abilities<'a>(creatures: impl Iterator<Item = &'a mut SavedCreature>, type_of: &dyn Fn(i32) -> Option<i32>) {
    use paragon_core::game::combat::abilities::{
        Abilities, SKILL as SKILL_ABILITY, SPELL as SPELL_ABILITY, TALENT as TALENT_ABILITY,
    };
    for c in creatures {
        let mut all = Abilities::default();
        all.extend(std::mem::take(&mut c.talents));
        c.talents = all.of_type(TALENT_ABILITY, type_of);
        c.spells = all.of_type(SPELL_ABILITY, type_of);
        c.skills = all.of_type(SKILL_ABILITY, type_of);
    }
}

/// The running game saved under `name` (a file of Paragon's saves folder); its path.
pub fn save_game(world: &mut bevy::ecs::world::World, name: &str) -> Result<PathBuf, String> {
    let (save, _) = capture_game(world)?;
    write_named(&save, name)
}

/// The running game saved under `name` as a save of the proxy's kind `save_kind`, whatever the mode ([`capture_any`]); its
/// path.
pub fn save_game_any(world: &mut bevy::ecs::world::World, name: &str, save_kind: i32) -> Result<PathBuf, String> {
    let (save, _) = capture_saving(world, save_kind)?;
    write_named(&save, name)
}

fn write_named(save: &Save, name: &str) -> Result<PathBuf, String> {
    let path = save_file(name);
    write(save, &path)?;
    remember_played(&format!("paragon:{name}"));
    Ok(path)
}

use paragon_core::gui::panels::saves::{autosave_name, post_campaign_name};

/// SaveGamePostCampaign's request (script command 832, kind 3), answered as the proxy does (`HandleMessage_SaveGameMessage`
/// 0x006D1C60, whose BeginSave call is 0x006D1E0C): the save at slot 1, no name
/// ([`autosave`] is the kind 1's). The save itself is the loading mode's, under the Saving scene (saving.rs).
pub fn post_campaign_save(world: &mut bevy::ecs::world::World) {
    let asked = world
        .get_resource_mut::<crate::scripting::ScriptWorld>()
        .is_some_and(|mut w| paragon_core::gui::interface_queues::take_post_campaign_save(&mut w.0));
    if !asked {
        return;
    }
    let character = {
        let w = &world.resource::<crate::scripting::ScriptWorld>().0;
        w.get(w.hero())
            .map(|h| h.strings.get("name").cloned().unwrap_or_else(|| h.tag.clone()))
            .unwrap_or_default()
    };
    if world.get_resource::<crate::save::saving::Saving>().is_some() {
        // SaveGameMessage slot -1, kind 3 (`case 3` of 0x006D1C60); the proxy's +0x9C as its listing leaves it, the one slot.
        crate::save::saving::ask(
            world,
            paragon_core::game_modes::screens::SAVE_KIND_POST_CAMPAIGN,
            -1,
            paragon_core::game_modes::screens::SINGLE_SAVE_SLOT,
            |_| post_campaign_name(&character),
            String::new(),
        );
    }
}

/// The slot a character's next autosave takes, as the proxy computes it (0x006D1C60 → 0x006D15D0 → 0x006D1160 →
/// 0x006D0A50, into +0x7C): the first free slot of 1 to 4, else the oldest autosave's (the list at +0x134 sorted newest
/// first by the `.das` time; here the file's). `file` names a save's file ([`save_file`]).
pub fn autosave_slot(character: &str, file: impl Fn(&str) -> PathBuf) -> u32 {
    paragon_core::gui::panels::saves::autosave_slot_of(|n| {
        std::fs::metadata(file(&autosave_name(character, n)))
            .and_then(|m| m.modified())
            .ok()
    })
}

/// DoAutoSave's request (script command 513, DAOLib dev/script_commands/players.md): with the options' `AutoSave` on, the
/// engine sends the save proxy a SaveGameMessage of slot -1 (the proxy chooses) and kind 1, an autosave with no name. The
/// mode controller's check (0x006CB740) is made as the script asks (`paragon_core::interface::may_autosave`: refused
/// only around loading), and the proxy's +0x5C (GM_DEAD's) does not gate it. The slot is the character's first free of
/// four, else its oldest ([`autosave_slot`]), chosen as the message is handled, loaded with `paragon:<name>`. The option
/// is read from the game's ini when asked for. The save itself is the loading mode's, under the Saving scene (saving.rs);
/// beside it go the sidecar the load list reads (`gui_saves::write_meta`, with no name: the engine's autosave has none,
/// so the list shows `Auto-save (<n>) - <area>`) and the picture.
pub fn autosave(world: &mut bevy::ecs::world::World) {
    let asked = world
        .get_resource_mut::<crate::scripting::ScriptWorld>()
        .is_some_and(|mut w| paragon_core::gui::interface_queues::take_autosave(&mut w.0));
    if !asked || crate::ui::options::load().number("GameOptions.AutoSave") == 0.0 {
        return;
    }
    let character = {
        let w = &world.resource::<crate::scripting::ScriptWorld>().0;
        w.get(w.hero())
            .map(|h| h.strings.get("name").cloned().unwrap_or_else(|| h.tag.clone()))
            .unwrap_or_default()
    };
    // The slot's file by its stem, in the format saves are written in now (saving.rs).
    let file = |stem: &str| {
        if crate::save::saving::json_format() {
            save_file(stem)
        } else {
            paragon_core::gui::panels::saves::slot_folder_of(stem)
                .and_then(|slot| {
                    daolib_sys::save::find_save(&format!(
                        "own:{}/{slot}",
                        paragon_core::gui::panels::saves::hero_folder(&character)
                    ))
                })
                .unwrap_or_default()
        }
    };
    // The proxy's +0x7C as its listing leaves it (0x006D0A50).
    let slot = autosave_slot(&character, file) as i32;
    if world.get_resource::<crate::save::saving::Saving>().is_some() {
        crate::save::saving::ask(
            world,
            paragon_core::game_modes::screens::SAVE_KIND_AUTO,
            -1,
            slot,
            |slot| autosave_name(&character, slot as u32),
            String::new(),
        );
    }
}

/// Where the last game saved or loaded is kept: the engine's client option LastPlayedGame (DragonAge.ini's GameOptions, set on
/// every save and every load, 0x00646622, 0x00645799, through `SetLastPlayedGame` 0x006CB8D0; DAOLib SAVES.md:247), whatever asked for it (a screen, a script, the
/// remote control). The game's ini is never written, so Paragon's is a file of its own beside its saves (a test's
/// PARAGON_SAVES keeps its own), holding a load name (`<character>/<slot>`, or `paragon:<name>`).
pub fn last_played_file() -> PathBuf {
    saves_dir().join("last_played")
}

/// A game saved or loaded becomes the last played (the save's and the load's own step, as the engine's):
/// [`set_last_played_game`] on Paragon's own file, a failure logged and the save or load carried on.
pub fn remember_played(load: &str) {
    if let Err(e) = set_last_played_game(&last_played_file(), load) {
        bevy::log::warn!("last played: {e}");
    }
}

/// `CClientOptions::SetLastPlayedGame` (0x006CB8D0): `load` becomes the last played game kept in `file`
/// ([`last_played_file`]), whole and in place of the one before it (the option's own setter, slot +0x54 of the
/// `ClientOptions`' +0x1A0, the CALL at 0x006CB8EF), and is on disk as the call returns (`SaveToDragonAgeIni` 0x005E6280
/// at 0x006CB8F3): the file's folder is made where it is not there yet. An error where the file is not written.
///
/// Not followed: the value is Paragon's load name (`<character>/<slot>`, `own:` or `paragon:`), not the exe's
/// savegame.das path: its one reader, the resume lookup (`ui::saves::last_played`), takes the load name first and the
/// game's LastPlayedGame path after it.
///
/// Not ported:
/// - The skip where there are no client options (`g_ClientOptions` 0x00C32938 null, 0x006CB8D7): the callers are
///   `SaveGame::Read` (0x00645799) and `SaveGame::Write` (0x00646622), which run in play, after start-up has made them.
/// - The rest of `SaveToDragonAgeIni`: the whole DragonAge.ini rewritten, pending video choices applied first
///   (0x005E62B2). Paragon never writes the game's ini, and the video choices are pending only while the options screen
///   is open, where no save or load runs.
/// - `CopyToSaved(true)` (0x005E4880 at 0x006CB8FC), the live options copied into the saved set: outside the options
///   screen the two are already equal (`paragon_core::gui::panels::options::Options::commit`, `revert`), and the last played
///   is read from the file, not from the saved set.
pub fn set_last_played_game(file: &std::path::Path, load: &str) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(file, load)
}

#[cfg(test)]
mod plain_events_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector::ToCore;

    /// A folder of the test's own for a last-played file, not made yet.
    fn last_played_test_dir(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("paragon-last-played-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// `CClientOptions::SetLastPlayedGame` (0x006CB8D0) hands the value to the option's setter as it is (0x006CB8EF): what
    /// is kept is the string given, whole.
    #[test]
    fn set_last_played_game_0x006cb8d0_keeps_the_value_given_whole() {
        let dir = last_played_test_dir("whole");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("last_played");
        let set = set_last_played_game(&file, "own:Hero Of Ferelden/Slot_4");
        let kept = std::fs::read_to_string(&file);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(set.is_ok());
        assert_eq!(kept.unwrap(), "own:Hero Of Ferelden/Slot_4");
    }

    /// The setter assigns (0x006CB8EF): a later game saved or loaded takes the place of the one before it, none of the
    /// earlier value left, a shorter one after a longer one too.
    #[test]
    fn set_last_played_game_0x006cb8d0_a_later_value_replaces_the_earlier() {
        let dir = last_played_test_dir("replace");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("last_played");
        set_last_played_game(&file, "own:Hero Of Ferelden/AutoSave_2").unwrap();
        set_last_played_game(&file, "paragon:a").unwrap();
        let kept = std::fs::read_to_string(&file);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(kept.unwrap(), "paragon:a");
    }

    /// The value is on disk as the call returns (`SaveToDragonAgeIni` at 0x006CB8F3): the store is made where it is not
    /// there yet, and a write that cannot be made is answered as an error.
    #[test]
    fn set_last_played_game_0x006cb8d0_is_on_disk_as_it_returns() {
        let dir = last_played_test_dir("disk");
        // The folder is not there yet: it is made with the file.
        let file = dir.join("saves").join("last_played");
        let set = set_last_played_game(&file, "Hero/Slot_1");
        let kept = std::fs::read_to_string(&file);
        // A file stands where the folder would be: nothing can be written under it.
        let blocked = set_last_played_game(&file.join("last_played"), "Hero/Slot_1");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(set.is_ok());
        assert_eq!(kept.unwrap(), "Hero/Slot_1");
        assert!(blocked.is_err());
    }

    /// `ScriptVariableTable::WriteToSave` (0x00705A70) writes a variable only when its changed byte is set, and only the five
    /// types of `GetSaveLabelForType` (0x007024A0): a variable never set stays out, and a player or item-property variable is
    /// not written at all, however it was set. Written into an original's format and read back, a creature's list is exactly those.
    #[test]
    fn only_changed_variables_of_the_five_types_are_written() {
        use paragon_core::scripting::value::Value;
        let mut l = Locals::default();
        l.ints.declare("DECLARED".into(), 5);
        l.floats.insert("F".into(), 1.5);
        l.strings.insert("S".into(), "x".into());
        l.objects.insert("O".into(), 7);
        l.resources.insert("R".into(), "res".into());
        l.players.insert("P".into(), Value::Int(1));
        l.item_properties.insert("IP".into(), Value::Int(2));
        l.set_int("SET", 3);
        let vars = script_variable_table_write_to_save(&l);
        let names: Vec<&str> = vars.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(
            names,
            ["F", "O", "R", "S", "SET"],
            "DECLARED was never set; P and IP are not of the five types, so nothing writes them"
        );

        let mut save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        save.hero = SavedCreature {
            id: 4,
            template: "default_player".into(),
            tag: "player".into(),
            active: true,
            ..Default::default()
        };
        save.areas.push(SavedArea {
            tag: "bhn100ar_castle_cousland".into(),
            id: 9,
            creatures: vec![SavedCreature {
                id: 11,
                template: "gen00fl_alistair".into(),
                vars: vars.clone(),
                ..Default::default()
            }],
            placeables: vec![SavedPlaceable {
                id: 12,
                template: "plc_x".into(),
                vars: vars.clone(),
                ..Default::default()
            }],
            vars: vars.clone(),
            ..Default::default()
        });
        let blank = daolib_sys::save::blank().expect("core makes a blank");
        let written = save.write_original(&blank).expect("written");
        let back = Save::parse(&written.bytes).expect("reads");
        let area = back.area("bhn100ar_castle_cousland").expect("the area reads back");
        let mut got: Vec<_> = area.creatures[0].vars.clone();
        got.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(got, vars);
        assert_eq!(area.placeables[0].vars.len(), vars.len());
        assert_eq!(area.vars.len(), vars.len());
    }

    /// The abilities in the order given become the talent, spell and skill lists, each in its order; an item's ability and
    /// one with no row are in none.
    #[test]
    fn abilities_split_into_the_three_lists() {
        let kind = |a: i32| match a {
            100 | 200 | 300 => Some(1),
            1000 | 2000 => Some(2),
            600 => Some(3),
            700 => Some(4),
            _ => None,
        };
        let mut c = SavedCreature {
            talents: vec![300, 1000, 100, 700, 600, 2000, 200, 9],
            ..Default::default()
        };
        split_abilities(std::iter::once(&mut c), &kind);
        assert_eq!(c.talents, [300, 100, 200]);
        assert_eq!(c.spells, [1000, 2000]);
        assert_eq!(c.skills, [600]);
    }

    /// A character's autosaves fill slots 1 to 4, then the oldest is taken (players.md "The slot and the gates"); another
    /// character's are its own.
    #[test]
    fn autosaves_fill_four_slots_then_take_the_oldest() {
        let dir = std::env::temp_dir().join(format!("paragon-autosave-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str| dir.join(format!("{name}.json"));
        let write = |n: u32, age: u64| {
            let f = std::fs::File::create(file(&autosave_name("Hero", n))).unwrap();
            f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age))
                .unwrap();
        };
        assert_eq!(autosave_slot("Hero", file), 1);
        write(1, 400);
        write(2, 300);
        assert_eq!(autosave_slot("Hero", file), 3);
        write(3, 200);
        write(4, 100);
        assert_eq!(autosave_slot("Hero", file), 1);
        write(1, 0);
        assert_eq!(autosave_slot("Hero", file), 2);
        assert_eq!(autosave_slot("Other", file), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The decay's total is kept where the save the game came from had one (`Decays::saved_total`'s `had`).
    #[test]
    fn the_decay_total_is_kept_where_the_base_save_had_one() {
        let world = World::default();
        let mut base = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        assert_eq!(decay_total(&world, None), None);
        assert_eq!(decay_total(&world, Some(&base)), None);
        base.campaign.creature_time_before_decay = Some(60_000);
        assert_eq!(decay_total(&world, Some(&base)), Some(60_000));
    }

    /// A save of the original loaded into the script world and captured again keeps its hero, its party,
    /// its backpack and purse, its plots and what the area held (PARAGON_TEST_SAVE names the save).
    #[test]
    fn a_loaded_save_is_captured_again() {
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        let Some(name) = std::env::var("PARAGON_TEST_SAVE")
            .ok()
            .filter(|_| game.join("bin_ship").exists())
        else {
            return;
        };
        let Ok(save) = savegame::open(&name) else {
            return;
        };
        let install = std::sync::Arc::new(
            daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index"),
        );
        let talks = crate::conversation::dialogue::Talks::new(install.clone());
        let mut world = savegame::world_from_save(&game, &install, &talks, &save, 0.0);
        // The area as the host makes it: the hero in it, and the objects of the saved area as saved.
        let area = world.add(
            ObjectType::Area,
            &save.campaign.entry_area,
            &save.campaign.entry_area,
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        // The selection and the leader, as the host restores them (savegame.rs).
        let known = |id: u32| if world.get(id).is_some() { id } else { world.hero() };
        let (selected, leader) = (known(save.party.selected), known(save.party.leader));
        paragon_core::game::party::selection::restore_selected(&mut world, selected, leader);
        let again = capture(
            &world,
            Some(&save),
            &savegame::SaveTree::of(save.clone()),
            &Default::default(),
            &|_, _| None,
        )
        .expect("capture");
        assert_eq!(again.hero.id, save.hero.id);
        assert_eq!(again.hero.equipment.len(), save.hero.equipment.len());
        assert_eq!(again.hero.stats.len(), save.hero.stats.len());
        let ids = |s: &Save| s.party.pool.iter().map(|m| m.id).collect::<Vec<_>>();
        let (mut a, mut b) = (ids(&again), ids(&save));
        a.sort_unstable();
        b.sort_unstable();
        assert_eq!(a, b);
        assert_eq!(
            again.party.backpack.len() + again.party.plot_items.len(),
            save.party.backpack.len() + save.party.plot_items.len()
        );
        assert_eq!(again.party.money, save.party.money);
        let lit = |s: &Save| s.party.plots.iter().filter(|p| p.words != [0; 4]).count();
        assert_eq!(lit(&again), lit(&save));
        assert_eq!(again.campaign.entry_area, save.campaign.entry_area);
        // The hero stands where the save left them, in the campaign's entry and the hero's own record.
        let apart = |a: [f32; 3], b: [f32; 3]| Vec3::from_array(a).distance(Vec3::from_array(b));
        assert!(
            apart(again.campaign.entry_position, save.campaign.entry_position) < 0.01,
            "entry {:?} captured as {:?}",
            save.campaign.entry_position,
            again.campaign.entry_position
        );
        assert!(
            apart(again.hero.position, save.hero.position) < 0.01,
            "hero {:?} captured as {:?}",
            save.hero.position,
            again.hero.position
        );
        // And through JSON.
        let path = std::env::temp_dir().join("paragon-capture-test.json");
        write(&again, &path).expect("write");
        let read = read(&path).expect("read");
        assert_eq!(read.hero, again.hero);
        let _ = std::fs::remove_file(path);
    }

    /// A world with a hero in an area, its world timer set to (`day`, `ms`) at `now` 10 and then run to `now` 10 + `run`.
    fn timer_world(day: i32, ms: i32, run: f64) -> World {
        let mut world = World::default();
        world.now = 10.0;
        world.set_clocks(day, ms, 0.0);
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        world.hero();
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        world.now = 10.0 + run;
        world
    }

    /// The world timer a capture saves (`WorldTimer::Save` 0x00A35FD0's 16701 and 16702).
    fn saved_timer(world: &World) -> (i32, i32) {
        let tree = savegame::SaveTree::default();
        capture(world, None, &tree, &Default::default(), &|_, _| None)
            .expect("capture")
            .world_timer
    }

    /// `WorldTimer::Save` (0x00A35FD0) writes the day `WorldTime` reads at the save (16701): the day the timer has run
    /// into, not the one it was set at.
    #[test]
    fn save_0x00a35fd0_writes_the_timers_day() {
        let day_ms = paragon_core::world::state::timer::DAY_MS as i32;
        assert_eq!(saved_timer(&timer_world(450_280, 1_000, 2.0)).0, 450_280);
        assert_eq!(saved_timer(&timer_world(450_280, day_ms - 1_000, 2.0)).0, 450_281);
        assert_eq!(saved_timer(&timer_world(7, 0, 3.0 * 7_200.0)).0, 10);
    }

    /// `WorldTimer::Save` (0x00A35FD0) writes the milliseconds into the day `WorldTime` reads at the save (16702), below a
    /// day.
    #[test]
    fn save_0x00a35fd0_writes_the_timers_milliseconds_into_the_day() {
        let day_ms = paragon_core::world::state::timer::DAY_MS as i32;
        assert_eq!(saved_timer(&timer_world(450_280, 1_000, 2.5)).1, 3_500);
        assert_eq!(saved_timer(&timer_world(450_280, day_ms - 1_000, 2.0)).1, 1_000);
        assert_eq!(saved_timer(&timer_world(450_280, 0, 0.0)).1, 0);
    }

    /// `WorldTimer::Save` (0x00A35FD0) writes what `WorldTime` reads, so a held (frozen) timer saves the reading it was frozen
    /// at, however long the world has been held.
    #[test]
    fn save_0x00a35fd0_writes_a_frozen_timers_kept_reading() {
        let mut world = timer_world(450_280, 1_000, 2.0);
        world.set_held(true);
        world.tick(world.now + 50.0);
        assert_eq!(saved_timer(&world), (450_280, 3_000));
    }

    /// The pair `WorldTimer::Save` (0x00A35FD0) writes is what `WorldTimer::Load` (0x00A36010) sets: a world loaded from it at
    /// any clock saves the same pair, and goes on from it.
    #[test]
    fn save_0x00a35fd0_writes_the_pair_a_load_goes_on_from() {
        let saved = saved_timer(&timer_world(450_280, 5_610_030, 2.0));
        assert_eq!(saved, (450_280, 5_612_030));
        let mut loaded = timer_world(saved.0, saved.1, 0.0);
        loaded.now = 900.0;
        loaded.set_clocks(saved.0, saved.1, 0.0);
        assert_eq!(saved_timer(&loaded), saved);
        loaded.now = 905.0;
        assert_eq!(saved_timer(&loaded), (450_280, 5_617_030));
    }

    /// A world whose party is in the loaded area `tst100ar`, of the list `al_tst` with `tst200ar` (not loaded), captured over
    /// `tree`: the areas the save holds.
    fn captured_areas(tree: &savegame::SaveTree) -> Vec<SavedArea> {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        world.set_area_lists([
            ("tst100ar".to_owned(), "al_tst".to_owned()),
            ("tst200ar".to_owned(), "al_tst".to_owned()),
        ]);
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        world.enter(area);
        capture(&world, None, tree, &Default::default(), &|_, _| None)
            .expect("capture")
            .areas
    }

    /// A struct the tree held for an area, told from a fresh one by its count of areas of effect (a fresh one of an empty
    /// area has none).
    fn stale(tag: &str) -> SavedArea {
        SavedArea {
            tag: tag.into(),
            aoes: 7,
            ..Default::default()
        }
    }

    /// `CSAreaList::PrepareSaveStructs` (0x006FB3A0): a loaded area the save already holds has its old struct removed
    /// (`RemoveListElement` on a name match, 0x006FB6FF and 0x006FB784) and one fresh struct of its name added (0x006FB985):
    /// the save holds that name once, the struct written now.
    #[test]
    fn prepare_save_structs_0x006fb3a0_replaces_a_loaded_areas_old_struct() {
        let mut tree = savegame::SaveTree::default();
        tree.write(stale("tst100ar"));
        let areas = captured_areas(&tree);
        let of_name: Vec<&SavedArea> = areas
            .iter()
            .filter(|a| a.tag.eq_ignore_ascii_case("tst100ar"))
            .collect();
        assert_eq!(of_name.len(), 1);
        assert_eq!(of_name[0].aoes, 0);
    }

    /// `CSAreaList::PrepareSaveStructs` (0x006FB3A0): a loaded area the save does not hold yet gets a struct of its own (the
    /// list grown at 0x006FB817, the name set at 0x006FB985).
    #[test]
    fn prepare_save_structs_0x006fb3a0_adds_a_struct_for_a_loaded_area_new_to_the_save() {
        let areas = captured_areas(&savegame::SaveTree::default());
        assert_eq!(
            areas.iter().filter(|a| a.tag.eq_ignore_ascii_case("tst100ar")).count(),
            1
        );
    }

    /// `CSAreaList::PrepareSaveStructs` (0x006FB3A0): only the names of loaded areas are matched for removal (pushed where
    /// `GetAreaById` answers an area, 0x006FB4D6), so an area the save holds that is not loaded keeps its struct as it was.
    #[test]
    fn prepare_save_structs_0x006fb3a0_keeps_an_unloaded_areas_struct() {
        let mut tree = savegame::SaveTree::default();
        tree.write(stale("tst100ar"));
        tree.write(stale("tst300ar"));
        let areas = captured_areas(&tree);
        let kept: Vec<&SavedArea> = areas
            .iter()
            .filter(|a| a.tag.eq_ignore_ascii_case("tst300ar"))
            .collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].aoes, 7);
    }

    /// `CSAreaList::PrepareSaveStructs` (0x006FB3A0): an entry of the list whose area is not loaded (`GetAreaById` null,
    /// 0x006FB4D6 and 0x006FB8A1) adds no struct.
    #[test]
    fn prepare_save_structs_0x006fb3a0_adds_nothing_for_an_unloaded_entry() {
        let areas = captured_areas(&savegame::SaveTree::default());
        assert!(!areas.iter().any(|a| a.tag.eq_ignore_ascii_case("tst200ar")));
    }

    /// `CSAreaList::PrepareSaveStructs` (0x006FB3A0): an area is matched by its name as a whole (`operator==` on the struct's
    /// field 1, 0x006FB6F1), so a struct of another area whose name only begins the same is kept.
    #[test]
    fn prepare_save_structs_0x006fb3a0_matches_the_whole_name() {
        let mut tree = savegame::SaveTree::default();
        tree.write(stale("tst100ar_b"));
        let areas = captured_areas(&tree);
        assert_eq!(areas.iter().filter(|a| a.tag == "tst100ar").count(), 1);
        assert!(areas.iter().any(|a| a.tag == "tst100ar_b" && a.aoes == 7));
    }

    /// A world with one area of the party's and one placeable in it, `plc_x` tagged `door`, captured: the placeable as saved.
    fn captured_placeable(set: impl Fn(&mut paragon_core::world::state::object::Object)) -> SavedPlaceable {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        // `World::add` takes the tag before the resref.
        let door = world.add(
            ObjectType::Placeable,
            "door",
            "plc_x",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        set(world.get_mut(door).unwrap());
        let tree = savegame::SaveTree::default();
        let save = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let area = save.areas.iter().find(|a| a.tag == "tst100ar").expect("the area");
        area.placeables
            .iter()
            .find(|p| p.tag == "door")
            .cloned()
            .expect("the placeable")
    }

    /// `CCObject::SaveToStruct` (0x00697EE0): field 4 is the object's position (+0x120) as it stands (0x00697F24 to
    /// 0x00697F2F).
    #[test]
    fn save_to_struct_0x00697ee0_writes_the_position_as_it_stands() {
        let saved = captured_placeable(|o| o.position = paragon_core::math::Vec3::new(4.0, -5.0, 6.0));
        assert_eq!(saved.position, [4.0, -5.0, 6.0]);
    }

    /// `CCObject::SaveToStruct` (0x00697EE0): the immortal byte (+0x2C0, field 0x3F5C at 0x0069805A) and the plot byte
    /// (+0x2C4, field 0x3F7A at 0x00698085) are written each as it stands, and the resref (+0x1CC) as field 3 (0x006980CF).
    #[test]
    fn save_to_struct_0x00697ee0_writes_the_immortal_and_plot_bytes_and_the_resref() {
        let plain = captured_placeable(|_| {});
        assert_eq!(
            (plain.immortal, plain.plot, plain.template.as_str()),
            (false, false, "plc_x")
        );
        let immortal = captured_placeable(|o| {
            o.state.insert("immortal", 1);
        });
        assert_eq!((immortal.immortal, immortal.plot), (true, false));
        let plot = captured_placeable(|o| {
            o.state.insert("plot", 1);
        });
        assert_eq!((plot.immortal, plot.plot), (false, true));
    }

    /// Commands, tactics, queued events and the clocks go into a save of Paragon's own and come back: a world restored
    /// from what another captured captures the same (save, load, save).
    #[test]
    fn commands_tactics_events_and_clocks_round_trip() {
        use paragon_core::{
            game::commands::{CommandData, WAIT},
            scripting::events::Queued,
        };
        let mut world = World::default();
        world.now = 40.0;
        world.set_clocks(450_280, 5_610_030, 4_241.0);
        world.now = 50.0;
        let hero = world.hero();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let door = world.add(
            ObjectType::Placeable,
            "door",
            "door",
            area,
            Vec3::new(1.0, 2.0, 0.0).core(),
        );
        for (o, seconds) in [(hero, 1.5), (hero, 2.0), (door, 0.5)] {
            world.add_command(
                o,
                CommandData {
                    kind: WAIT,
                    floats: vec![seconds],
                    ..CommandData::default()
                },
            );
        }
        let walking = CommandData {
            kind: paragon_core::game::commands::MOVE_TO_LOCATION,
            ints: vec![1],
            flags: vec![false, true],
            location: Some(paragon_core::game::commands::Location {
                area,
                position: Vec3::new(3.0, 4.0, 0.0).core(),
                facing: 90.0,
                orientation: None,
            }),
            ..CommandData::default()
        };
        world.add_command(hero, walking);
        world.start_next(hero);
        let tactics = crate::save::savecommand::tactics_of(&world, hero).expect("the hero has tactics");
        let tactics = daolib_sys::save::SavedTactics {
            enabled: false,
            preset_type: 2,
            preset_list: vec![4],
            entries: vec![daolib_sys::save::SavedTacticEntry {
                enabled: true,
                target: 1,
                condition: 2,
                command: 3,
                command_param: 4,
                target_object: 99,
                condition_object: 0,
                item_tag: "tag".into(),
                item_resref: "resref".into(),
            }],
            ..tactics
        };
        crate::save::savecommand::restore_tactics(&mut world, hero, &tactics);
        let mut event = paragon_core::scripting::events::EventData::new(1001);
        event.creator = hero;
        event.target = hero;
        event.ints = vec![5];
        world.queue(Queued {
            at: 53.5,
            event,
            script: Some("gen00pt_test".into()),
        });
        let tree = savegame::SaveTree::default();
        let first = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        assert_eq!(first.world_timer, (450_280, 5_620_030));
        assert_eq!(first.seconds_played, 4_251);
        // The move under way has no sub-actions to keep: it is saved at the queue's front (it begins again on a load).
        assert_eq!(first.hero.commands.len(), 3, "the move in front of the queue behind it");
        assert!(first.hero.current_command.is_none());
        assert_eq!(first.hero.tactics.as_ref(), Some(&tactics));
        assert_eq!(first.events.len(), 1);
        assert_eq!((first.events[0].day, first.events[0].time), (450_280, 5_623_530));
        let placed = first.areas.iter().find(|a| a.tag == "tst100ar").expect("the area");
        assert_eq!(placed.placeables[0].commands.len(), 1);

        // Through JSON, then into a world with another clock: the same save again.
        let path = std::env::temp_dir().join("paragon-capture-roundtrip.json");
        write(&first, &path).expect("write");
        let read = read(&path).expect("read");
        let _ = std::fs::remove_file(path);
        assert_eq!(read.hero.commands, first.hero.commands);
        let mut again = World::default();
        again.now = 900.0;
        again.set_clocks(read.world_timer.0, read.world_timer.1, f64::from(read.seconds_played));
        let hero2 = again.hero();
        let area2 = again.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut again, area2);
        crate::save::savecommand::restore_commands(
            &mut again,
            hero2,
            read.hero.current_command.as_ref(),
            &read.hero.commands,
            read.hero.current_subactions.as_deref(),
        );
        crate::save::savecommand::restore_tactics(&mut again, hero2, read.hero.tactics.as_ref().unwrap());
        savegame::restore_events(&mut again, &read);
        again.now = 905.0;
        let second = capture(&again, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        assert_eq!(
            second.world_timer,
            (450_280, 5_625_030),
            "the clock goes on from the save's"
        );
        assert_eq!(second.seconds_played, 4_256);
        // The command under way began again from the front of the queue; nothing else changed.
        let kinds = |c: &daolib_sys::save::SavedCreature| {
            c.current_command
                .iter()
                .chain(&c.commands)
                .map(|c| (c.kind, c.data.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(kinds(&second.hero), kinds(&first.hero));
        assert_eq!(second.hero.tactics, first.hero.tactics);
        assert_eq!(second.events.len(), 1);
        assert_eq!(second.events[0].script, first.events[0].script);
        // Due 3.5 s after the first capture; 5 s on in the second world it is overdue and not yet delivered, and keeps its
        // own due time: `AIMaster::WriteEventQueue` (0x0064A9D0) writes each node's day (+4) and milliseconds (+8) as they
        // stand (`CAIEvent::WriteBaseToSave` 0x0079BE40, fields 0x40F7 and 0x40F8 at 0x0079BE44 and 0x0079BE61), and
        // `AIMaster::Load` (0x0064AAD0) queues what it reads with that time unchanged.
        assert_eq!(
            (second.events[0].day, second.events[0].time),
            (first.events[0].day, first.events[0].time)
        );
    }

    /// The world's approval records, not the base save's, go into a save, through its JSON, and come back (#161).
    #[test]
    fn approval_round_trips() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let id = world.add(
            ObjectType::Creature,
            "alistair",
            "alistair",
            area,
            Vec3::new(1.0, 2.0, 0.0).core(),
        );
        paragon_core::game::party::membership::restore_follower_state(&mut world, id, 1);
        paragon_core::game::party::approval::restore_approval(&mut world, &[(id as i32, 37, Some(555))]);
        let tree = savegame::SaveTree::default();
        let first = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        assert_eq!(first.party.approval, vec![(id as i32, 37)]);
        assert_eq!(first.party.approval_desc, vec![(id as i32, 555)]);
        let path = std::env::temp_dir().join("paragon-capture-approval.json");
        write(&first, &path).expect("write");
        let read = read(&path).expect("read");
        let _ = std::fs::remove_file(path);
        assert_eq!(read.party.approval, first.party.approval);
        assert_eq!(read.party.approval_desc, first.party.approval_desc);
        let mut again = World::default();
        let area2 = again.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut again, area2);
        let id2 = again.add(
            ObjectType::Creature,
            "alistair",
            "alistair",
            area2,
            Vec3::new(1.0, 2.0, 0.0).core(),
        );
        assert_eq!(id2, id);
        let records: Vec<(i32, i32, Option<u32>)> = read
            .party
            .approval
            .iter()
            .map(|&(i, l)| (i, l, read.party.approval_desc.iter().find(|d| d.0 == i).map(|d| d.1)))
            .collect();
        paragon_core::game::party::approval::restore_approval(&mut again, &records);
        assert_eq!(
            paragon_core::game::party::approval::approval_records(&again),
            paragon_core::game::party::approval::approval_records(&world)
        );
    }

    /// A follower's locked flag, sub-state and follow flag come back from its record, after the follower state's restore has
    /// cleared them.
    #[test]
    fn a_followers_locked_substate_and_follow_flags_come_back() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let id = world.add(
            ObjectType::Creature,
            "sten",
            "sten",
            area,
            Vec3::new(1.0, 2.0, 0.0).core(),
        );
        paragon_core::game::party::membership::restore_follower_state(&mut world, id, 1);
        let saved = SavedCreature {
            follower_state: 1,
            follower_locked: true,
            follower_substate: 3,
            follower_follow: false,
            ..Default::default()
        };
        {
            let mut f = paragon_core::scripting::functions::Functions::new(&mut world);
            savegame::apply_creature(&mut f, id, &saved);
        }
        let again = creature_of(&world, id, false, &|_, _| None).expect("captured");
        assert!(again.follower_locked && !again.follower_follow);
        assert_eq!(again.follower_substate, 3);
    }

    /// The follower states (ACTIVE 1, AVAILABLE 2, LOCKEDACTIVE 7) and a creature's active modes go into a save of
    /// Paragon's own and come back as they were: save, JSON, load, save.
    #[test]
    fn follower_states_and_modes_round_trip() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let states = [("sten", 1), ("morrigan", 2), ("wynne", 7)];
        for (tag, state) in states {
            let id = world.add(ObjectType::Creature, tag, tag, area, Vec3::new(1.0, 2.0, 0.0).core());
            paragon_core::game::party::membership::restore_follower_state(&mut world, id, state);
            if tag == "sten" {
                world.get_mut(id).unwrap().creature.modal.extend([200, 201]);
            }
        }
        let tree = savegame::SaveTree::default();
        let first = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let of = |s: &Save, tag: &str| s.party.pool.iter().find(|m| m.tag == tag).cloned().expect(tag);
        for (tag, state) in states {
            assert_eq!(of(&first, tag).follower_state, state, "{tag}");
        }
        assert_eq!(of(&first, "sten").modal_abilities, vec![200, 201]);
        assert!(of(&first, "morrigan").modal_abilities.is_empty());
        assert!(of(&first, "wynne").in_party() && !of(&first, "morrigan").in_party());
        assert_eq!(first.hero.follower_state, 1);

        let path = std::env::temp_dir().join("paragon-capture-party.json");
        write(&first, &path).expect("write");
        let read = read(&path).expect("read");
        let _ = std::fs::remove_file(path);

        // Loaded as savegame.rs loads a member: the state and the modes, in a world of its own.
        let mut again = World::default();
        let area2 = again.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut again, area2);
        for m in &read.party.pool {
            let id = again.add(
                ObjectType::Creature,
                &m.template,
                &m.tag,
                area2,
                paragon_core::math::Vec3::from_array(m.position),
            );
            paragon_core::game::party::membership::restore_follower_state(&mut again, id, m.follower_state);
            again
                .get_mut(id)
                .unwrap()
                .creature
                .modal
                .extend(m.modal_abilities.iter().copied());
        }
        let second = capture(&again, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        for (tag, state) in states {
            assert_eq!(of(&second, tag).follower_state, state, "{tag} again");
            assert_eq!(
                of(&second, tag).modal_abilities,
                of(&first, tag).modal_abilities,
                "{tag}"
            );
        }
        assert_eq!(
            paragon_core::game::party::membership::members(&again).len(),
            3,
            "the hero, Sten and Wynne"
        );
    }

    /// A Paragon save from before the state was kept wrote a bool: true reads as ACTIVE.
    /// A creature alone in an empty world, changed by `set`, as `creature_of` saves its appearance.
    fn saved_appearance(set: impl FnOnce(&mut World, u32)) -> SavedAppearance {
        let mut world = World::default();
        let c = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "c",
            "c",
            u32::MAX,
            paragon_core::math::Vec3::ZERO,
        );
        set(&mut world, c);
        creature_of(&world, c, false, &|_, _| None)
            .expect("creature")
            .appearance
    }

    /// `CAppearance::SaveToStruct` (0x00748E90): the appearance type (0x3FC1) is the appearance's row (+0x58, 0x00748EAC).
    #[test]
    fn appearance_save_to_struct_0x00748e90_writes_the_appearance_row() {
        let saved = saved_appearance(|w, c| w.get_mut(c).unwrap().appearance = 27);
        assert_eq!(saved.kind, Some(27));
    }

    /// `CAppearance::SaveToStruct` (0x00748E90): the original type (0x3FC7) is the appearance's original row (+0x5A,
    /// 0x00748ED5): the one kept when the type was changed, else the row itself.
    #[test]
    fn appearance_save_to_struct_0x00748e90_writes_the_original_row() {
        let changed = saved_appearance(|w, c| {
            let o = w.get_mut(c).unwrap();
            o.appearance = 40;
            o.creature.original_appearance = Some(27);
        });
        assert_eq!((changed.kind, changed.original), (Some(40), Some(27)));
        let own = saved_appearance(|w, c| w.get_mut(c).unwrap().appearance = 27);
        assert_eq!(own.original, Some(27));
    }

    /// `CAppearance::SaveToStruct` (0x00748E90): the gender (0x3FC2) is the appearance's byte (+0x50, 0x00748EFE).
    #[test]
    fn appearance_save_to_struct_0x00748e90_writes_the_gender() {
        let saved = saved_appearance(|w, c| _ = w.get_mut(c).unwrap().state.insert("gender", 2));
        assert_eq!(saved.gender, Some(2));
    }

    /// `CAppearance::SaveToStruct` (0x00748E90): the gore (0x3FC4) is `GetCreatureGoreLevel`'s answer (0x00748F28): the
    /// creature's gore, 0 with the client's gore option off.
    #[test]
    fn appearance_save_to_struct_0x00748e90_writes_the_gore_level() {
        let shown = saved_appearance(|w, c| {
            w.interface.show_gore = true;
            w.get_mut(c).unwrap().set_gore(0.5);
        });
        assert_eq!(shown.gore, 0.5);
        let off = saved_appearance(|w, c| {
            w.interface.show_gore = false;
            w.get_mut(c).unwrap().set_gore(0.5);
        });
        assert_eq!(off.gore, 0.0);
    }

    /// `CAppearance::SaveToStruct` (0x00748E90): the decapitated byte (0x3FC5) is the appearance's (+0x5D, 0x00748F52).
    #[test]
    fn appearance_save_to_struct_0x00748e90_writes_the_decapitated_byte() {
        assert!(saved_appearance(|w, c| w.get_mut(c).unwrap().creature.decapitated = true).decapitated);
        assert!(!saved_appearance(|_, _| ()).decapitated);
    }

    /// `CAppearance::SaveToStruct` (0x00748E90): the heraldry list (0x3FC6) is resized to 7 (0x00748F99) and element `i` is
    /// slot `i`'s `GetSlotHeraldry` byte (0x00748FA6 to 0x00748FD2), a slot nothing wrote holding 0xFF.
    #[test]
    fn appearance_save_to_struct_0x00748e90_writes_seven_heraldry_bytes_in_slot_order() {
        let saved = saved_appearance(|w, c| {
            let looks = &mut w.get_mut(c).unwrap().creature.slot_looks;
            looks.set_slot_heraldry(0, 9);
            looks.set_slot_heraldry(6, 4);
        });
        assert_eq!(saved.heraldry, [9, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 4]);
    }

    /// `CAppearance::SaveToStruct` (0x00748E90): the head-morph name (0x3FC8) is the appearance's (+0x1C8, 0x00749003) where
    /// it is not exactly "Head_Morph": an empty one, a template's, one that only begins with it and one in another case.
    #[test]
    fn appearance_save_to_struct_0x00748e90_writes_the_head_morph_name() {
        for name in ["", "dm_camp_bodahn", "Head_Morph3", "head_morph"] {
            let saved = saved_appearance(|w, c| w.get_mut(c).unwrap().creature.morph_name = name.to_owned());
            assert_eq!(saved.morph_name, name);
        }
    }

    /// `CAppearance::SaveToStruct` (0x00748E90): a head-morph name of exactly "Head_Morph" is not written (0x00748FF2 to
    /// 0x00748FF9), so the field is the empty one the save was made with.
    #[test]
    fn appearance_save_to_struct_0x00748e90_does_not_write_the_name_head_morph() {
        let saved = saved_appearance(|w, c| {
            w.get_mut(c).unwrap().creature.morph_name =
                paragon_core::animation::character::UNSAVED_MORPH_NAME.to_owned();
        });
        assert_eq!(saved.morph_name, "");
    }

    /// The engine's made ammunition is never written (item +0x5D0), a real item in the same slot is.
    #[test]
    fn made_ammunition_is_not_saved() {
        use paragon_core::game::items::ItemData;
        use paragon_core::game::items::ItemTemplate;
        use paragon_core::world::state::object::ObjectType;
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", u32::MAX, paragon_core::math::Vec3::ZERO);
        let mut item = |made: bool, slot: i32| {
            let id = world.add(ObjectType::Item, "i", "i", u32::MAX, paragon_core::math::Vec3::ZERO);
            let mut data = ItemData::of(&ItemTemplate::default());
            data.made = made;
            world.get_mut(id).unwrap().item = Some(data);
            world.get_mut(c).unwrap().equipped.insert(slot, id);
        };
        item(true, 2);
        item(false, 0);
        let saved = creature_of(&world, c, false, &|_, _| None).expect("creature");
        assert_eq!(saved.equipment.len(), 1);
        assert_eq!(saved.equipment[0].position[0], 0.0);
    }

    /// A creature with an item in `slot` of the active set (the creature's `weapon_set` `active`) and one in `stowed_slot` of
    /// the other set; the saved equipment by item id.
    fn saved_equipment(active: i32, slot: i32, stowed_slot: i32) -> (u32, u32, Vec<SavedItem>) {
        use paragon_core::game::items::ItemData;
        use paragon_core::game::items::ItemTemplate;
        use paragon_core::world::state::object::ObjectType;
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", u32::MAX, paragon_core::math::Vec3::ZERO);
        let mut item = || {
            let id = world.add(ObjectType::Item, "i", "i", u32::MAX, paragon_core::math::Vec3::ZERO);
            world.get_mut(id).unwrap().item = Some(ItemData::of(&ItemTemplate::default()));
            id
        };
        let worn = item();
        let stowed = item();
        let o = world.get_mut(c).unwrap();
        o.state.insert("weapon_set", active);
        o.equipped.insert(slot, worn);
        o.weapon_sets.insert((1 - active, stowed_slot), stowed);
        let saved = creature_of(&world, c, false, &|_, _| None).expect("creature");
        (worn, stowed, saved.equipment)
    }

    fn position_of(equipment: &[SavedItem], id: u32) -> [f32; 3] {
        equipment.iter().find(|i| i.id == id).expect("saved").position
    }

    /// 0x00797497, 0x007974B1: an equipped item's Position x is its slot.
    #[test]
    fn location_to_position_0x00797490_x_is_the_slot() {
        let (worn, stowed, equipment) = saved_equipment(0, 4, 9);
        assert_eq!(position_of(&equipment, worn)[0], 4.0);
        assert_eq!(position_of(&equipment, stowed)[0], 9.0);
    }

    /// 0x007974B3, 0x007974BF: its Position y is its own weapon set: the stowed set's item is saved with that set, not the
    /// active one.
    #[test]
    fn location_to_position_0x007974bf_y_is_the_items_own_weapon_set() {
        for active in [0, 1] {
            let (worn, stowed, equipment) = saved_equipment(active, 0, 1);
            assert_eq!(position_of(&equipment, worn)[1], active as f32, "active set {active}");
            assert_eq!(
                position_of(&equipment, stowed)[1],
                (1 - active) as f32,
                "active set {active}"
            );
        }
    }

    /// 0x007974C2: its Position z is 0.
    #[test]
    fn location_to_position_0x007974c2_z_is_zero() {
        let (worn, stowed, equipment) = saved_equipment(1, 3, 2);
        assert_eq!(position_of(&equipment, worn)[2], 0.0);
        assert_eq!(position_of(&equipment, stowed)[2], 0.0);
    }

    /// `PositionToLocation` (0x00797420) reads the Position written back as the same slot and set.
    #[test]
    fn location_to_position_0x00797490_reads_back_through_position_to_location_0x00797420() {
        let (worn, stowed, equipment) = saved_equipment(1, 5, 7);
        let back = |id: u32| {
            let p = position_of(&equipment, id);
            paragon_core::game::items::saved::position_to_location(paragon_core::math::Vec2::new(p[0], p[1]))
        };
        assert_eq!(back(worn), (5, 1));
        assert_eq!(back(stowed), (7, 0));
    }

    /// A container's or backpack's list is written with each item's Position x its place in the list (`ItemLocation::SaveItemList`
    /// 0x00761D10 at 0x00761E83), so a diff of the save against the engine's shows the same places.
    #[test]
    fn a_backpacks_items_are_saved_at_their_index_in_the_list() {
        use paragon_core::game::items::ItemData;
        use paragon_core::game::items::ItemTemplate;
        use paragon_core::world::state::object::ObjectType;
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", u32::MAX, paragon_core::math::Vec3::ZERO);
        let ids: Vec<u32> = (0..3)
            .map(|_| {
                let id = world.add(ObjectType::Item, "i", "i", u32::MAX, paragon_core::math::Vec3::ZERO);
                world.get_mut(id).unwrap().item = Some(ItemData::of(&ItemTemplate::default()));
                id
            })
            .collect();
        world.get_mut(c).unwrap().inventory = ids.clone();
        let saved = items_of(&world, &ids);
        let xs: Vec<f32> = saved.iter().map(|i| i.position[0]).collect();
        let indices: Vec<f32> = (0..ids.len()).map(|i| i as f32).collect();
        assert_eq!(xs, indices);
    }

    /// An event queued to object 9 a second on, of handler type `kind`, plain (an engine event) where `plain` is given.
    fn queue_event(world: &mut World, kind: i32, plain: Option<i32>) {
        let mut event = paragon_core::scripting::events::EventData::new(kind);
        event.creator = 7;
        event.target = 9;
        event.plain = plain;
        assert!(world.add_event_delta_time(9, 0, 1000, event, None));
    }

    fn saved_kinds(world: &World) -> Vec<(i32, String)> {
        events_of(world).into_iter().map(|e| (e.id, e.kind)).collect()
    }

    /// `CAIEvent::GetSaveStructType` (0x0079BDF0): type 10, the script event, takes the script template, ESCR (0x0079BE09),
    /// whether queued by a script or as a plain event of that type.
    #[test]
    fn a_type_10_event_is_saved_as_escr() {
        let mut world = World::default();
        queue_event(&mut world, 81, None);
        queue_event(
            &mut world,
            paragon_core::world::state::ai_master::SCRIPT_EVENT,
            Some(paragon_core::world::state::ai_master::SCRIPT_EVENT),
        );
        let escr = (paragon_core::world::state::ai_master::SCRIPT_EVENT, "ESCR".to_owned());
        assert_eq!(saved_kinds(&world), [escr.clone(), escr]);
    }

    /// Every other type takes the base template, EBAS (0x0079BE0F): one in the jump table's range (11, a destroy) and ones
    /// below and above it (3, 30: the JA at 0x0079BDF9).
    #[test]
    fn every_other_event_type_is_saved_as_ebas() {
        let mut world = World::default();
        for id in [11, 3, 30] {
            queue_event(&mut world, id, Some(id));
        }
        // The queue's order is not this function's: the ids are compared sorted.
        let mut got = saved_kinds(&world);
        got.sort();
        assert_eq!(
            got,
            [3, 11, 30].map(|id| (id, "EBAS".to_owned())),
            "all base, whatever the range"
        );
    }

    /// The location event (24) carries data yet takes EBAS: only type 10 is ESCR.
    #[test]
    fn the_location_event_is_saved_as_ebas_with_its_data() {
        let mut world = World::default();
        queue_event(
            &mut world,
            1001,
            Some(paragon_core::world::state::ai_master::LOCATION_EVENT),
        );
        let written = events_of(&world);
        assert_eq!(
            (written[0].id, written[0].kind.as_str()),
            (paragon_core::world::state::ai_master::LOCATION_EVENT, "EBAS")
        );
        assert!(written[0].script.is_some(), "its data kept");
    }

    /// Items for a list location, each (made, stacking group), in the order given.
    fn list_items(world: &mut World, items: &[(bool, f32)]) -> Vec<u32> {
        use paragon_core::game::items::ItemData;
        use paragon_core::game::items::ItemTemplate;
        use paragon_core::world::state::object::ObjectType;
        items
            .iter()
            .map(|&(made, group)| {
                let id = world.add(ObjectType::Item, "i", "i", u32::MAX, paragon_core::math::Vec3::ZERO);
                let mut data = ItemData::of(&ItemTemplate::default());
                data.made = made;
                data.props.stacking_group = group;
                world.get_mut(id).unwrap().item = Some(data);
                id
            })
            .collect()
    }

    /// `ItemLocation::SaveItemList` (0x00761D10): the location's items in its order, each once (the loop 0x00761D86 on),
    /// whatever their ids' order.
    #[test]
    fn a_lists_items_are_saved_in_the_locations_order() {
        let mut world = World::default();
        let mut ids = list_items(&mut world, &[(false, 0.0); 3]);
        ids.reverse();
        let saved: Vec<u32> = items_of(&world, &ids).iter().map(|i| i.id).collect();
        assert_eq!(saved, ids);
    }

    /// A made item (+0x5D0, 0x00761DBD) is not in the saved list.
    #[test]
    fn a_made_item_is_left_out_of_the_list() {
        let mut world = World::default();
        let ids = list_items(&mut world, &[(false, 0.0), (true, 0.0), (false, 0.0)]);
        let saved: Vec<u32> = items_of(&world, &ids).iter().map(|i| i.id).collect();
        assert_eq!(saved, [ids[0], ids[2]]);
    }

    /// The Position x is the item's place in the location (0x007612E0, then 0x007CA730 at 0x00761E83), a made item before it
    /// counted: the item after a made one is at 2, not 1.
    #[test]
    fn the_position_index_counts_the_made_items_before_it() {
        let mut world = World::default();
        let ids = list_items(&mut world, &[(false, 0.0), (true, 0.0), (false, 0.0)]);
        let xs: Vec<f32> = items_of(&world, &ids).iter().map(|i| i.position[0]).collect();
        assert_eq!(xs, [0.0, 2.0]);
    }

    /// A list location's Position is (index, stacking group, 0) (0x007CA730), set over the item's own (0x00761E90).
    #[test]
    fn the_position_is_the_index_the_stacking_group_and_zero() {
        let mut world = World::default();
        let ids = list_items(&mut world, &[(false, 7.0), (false, 3.0)]);
        let positions: Vec<[f32; 3]> = items_of(&world, &ids).iter().map(|i| i.position).collect();
        assert_eq!(positions, [[0.0, 7.0, 0.0], [1.0, 3.0, 0.0]]);
    }

    /// A store goes into a save of Paragon's own and comes back as the engine's load gives it (#154): its money, marks
    /// and max price as left, the buy lists added to the template's (each row once), its stock in place of the
    /// template's under the items' ids, an infinite item still so; save, JSON, load, save.
    #[test]
    fn a_store_round_trips() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let store = world.add(
            ObjectType::Store,
            "store_tst",
            "store_tst",
            area,
            Vec3::new(4.0, 5.0, 0.0).core(),
        );
        world.get_mut(store).unwrap().store = Some(paragon_core::game::store::StoreData {
            markup: 150,
            markdown: 50,
            gold: 400,
            max_buy_price: 900,
            will_not_buy: vec![5, 7],
            will_only_buy: Vec::new(),
        });
        let mut f = paragon_core::scripting::functions::Functions::new(&mut world);
        for (resref, stack, infinite) in [("gen_im_wep_sword", 1, false), ("gen_im_potion", 3, true)] {
            let item = paragon_core::game::items::saved::SavedItem {
                resref: resref.into(),
                stack,
                value: 70,
                props: paragon_core::game::items::ItemProps {
                    infinite,
                    ..Default::default()
                },
                ..Default::default()
            };
            paragon_core::game::items::saved::restore_item(
                &mut f,
                store,
                &item,
                paragon_core::game::items::saved::Holding::Pack,
            );
        }
        let tree = savegame::SaveTree::default();
        let first = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let placed = first.areas.iter().find(|a| a.tag == "tst100ar").expect("the area");
        assert_eq!(placed.stores.len(), 1);
        let s = &placed.stores[0];
        assert_eq!(
            (s.tag.as_str(), s.markup, s.markdown, s.gold, s.max_buy_price),
            ("store_tst", Some(150), Some(50), Some(400), Some(900))
        );
        assert_eq!(s.will_not_buy, [5, 7]);
        assert_eq!(s.items.len(), 2);
        assert!(s.items[1].infinite && s.items[1].stack == 3);

        let path = std::env::temp_dir().join("paragon-capture-store.json");
        write(&first, &path).expect("write");
        let read = read(&path).expect("read");
        let _ = std::fs::remove_file(path);
        let saved = read.areas.iter().find(|a| a.tag == "tst100ar").unwrap().stores[0].clone();
        assert_eq!(&saved, s);

        // Loaded as level.rs places a saved store: a new id, its template's values, then the save's over them.
        let mut again = World::default();
        let area2 = again.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut again, area2);
        let store2 = again.add(
            ObjectType::Store,
            "store_tst",
            "store_tst",
            area2,
            paragon_core::math::Vec3::from_array(saved.position),
        );
        again.get_mut(store2).unwrap().store = Some(paragon_core::game::store::StoreData {
            will_not_buy: vec![5],
            ..Default::default()
        });
        savegame::apply_store(
            &mut paragon_core::scripting::functions::Functions::new(&mut again),
            store2,
            &saved,
        );
        let d = again.get(store2).unwrap().store.clone().unwrap();
        assert_eq!((d.markup, d.markdown, d.gold, d.max_buy_price), (150, 50, 400, 900));
        assert_eq!(d.will_not_buy, [5, 7], "the template's row once, the save's added");
        let second = capture(&again, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let s2 = &second.areas.iter().find(|a| a.tag == "tst100ar").unwrap().stores[0];
        assert_eq!(s2.items, s.items, "the stock under the same ids");
        assert_eq!(
            (s2.markup, s2.markdown, s2.gold, &s2.will_not_buy),
            (s.markup, s.markdown, s.gold, &s.will_not_buy)
        );
    }

    /// A store of `data` in an area, captured: its record, with `slots` set as a script's `SetMaxInventorySize` would.
    fn captured_store(data: paragon_core::game::store::StoreData, slots: Option<i32>) -> SavedStore {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let store = world.add(
            ObjectType::Store,
            "store_tst",
            "store_tst",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        world.get_mut(store).unwrap().store = Some(data);
        if let Some(slots) = slots {
            world.set_max_slots(store, slots);
        }
        let tree = savegame::SaveTree::default();
        let save = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let placed = save.areas.iter().find(|a| a.tag == "tst100ar").expect("the area");
        placed.stores[0].clone()
    }

    /// 0x007EB546 / 0x007EB566: the markdown (+0x464) is written to 16150 and the markup (+0x454) to 16151, each its own.
    #[test]
    fn store_save_to_struct_0x007eb510_writes_markdown_and_markup_apart() {
        let s = captured_store(
            paragon_core::game::store::StoreData {
                markup: 130,
                markdown: 40,
                ..Default::default()
            },
            None,
        );
        assert_eq!((s.markdown, s.markup), (Some(40), Some(130)));
    }

    /// 0x007EB581 / 0x007EB59C: the gold (+0x474) to 16152 and the most it pays (+0x478) to 16153, as they stand: -1 too.
    #[test]
    fn store_save_to_struct_0x007eb510_writes_gold_and_max_buy_price_as_they_stand() {
        let s = captured_store(
            paragon_core::game::store::StoreData {
                gold: 250,
                max_buy_price: -1,
                ..Default::default()
            },
            None,
        );
        assert_eq!((s.gold, s.max_buy_price), (Some(250), Some(-1)));
        let s = captured_store(
            paragon_core::game::store::StoreData {
                gold: -1,
                max_buy_price: 75,
                ..Default::default()
            },
            None,
        );
        assert_eq!((s.gold, s.max_buy_price), (Some(-1), Some(75)));
    }

    /// 0x007EB5A1 to 0x007EB632: WillNotBuy (16154) is the list resized to its count and each row set at its index: whole,
    /// in its order; empty, empty.
    #[test]
    fn store_save_to_struct_0x007eb510_writes_will_not_buy_whole_in_order() {
        let s = captured_store(
            paragon_core::game::store::StoreData {
                will_not_buy: vec![9, 2, 5],
                ..Default::default()
            },
            None,
        );
        assert_eq!(s.will_not_buy, [9, 2, 5]);
        assert!(s.will_only_buy.is_empty());
        let s = captured_store(paragon_core::game::store::StoreData::default(), None);
        assert!(s.will_not_buy.is_empty());
    }

    /// 0x007EB634 to 0x007EB6C5: WillOnlyBuy (16155), +0x490, written whole and in order, apart from WillNotBuy.
    #[test]
    fn store_save_to_struct_0x007eb510_writes_will_only_buy_apart() {
        let s = captured_store(
            paragon_core::game::store::StoreData {
                will_not_buy: vec![1],
                will_only_buy: vec![8, 3],
                ..Default::default()
            },
            None,
        );
        assert_eq!(s.will_only_buy, [8, 3]);
        assert_eq!(s.will_not_buy, [1]);
    }

    /// 0x007EB6DF: the repository's own save (`ListItemLocation::SaveItemList` 0x007CA810) writes MaxItems (16226,
    /// 0x007CA840) after the stock: -1 for a store's (`Store::ReadFields` 0x007EBDD0), a script's limit where it set one.
    #[test]
    fn store_save_to_struct_0x007eb510_writes_the_repositorys_max_items() {
        let s = captured_store(paragon_core::game::store::StoreData::default(), None);
        assert_eq!(s.max_items, Some(-1));
        let s = captured_store(paragon_core::game::store::StoreData::default(), Some(20));
        assert_eq!(s.max_items, Some(20));
    }

    /// An area of effect goes into the save and comes back (#322): its fields as 0x007E4C70 writes them, captured,
    /// written and read; restored under its id as its load reads it (no first heartbeat, no effect linked); the creature
    /// standing in it, whose membership no save keeps, is listed again by its next crossing with ENTER.
    #[test]
    fn an_area_of_effect_round_trips() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let aoe = world.add(ObjectType::AreaOfEffect, "", "", area, Vec3::new(4.0, 5.0, 0.5).core());
        let pad = world.add(
            ObjectType::Placeable,
            "pad",
            "pad",
            area,
            Vec3::new(4.0, 5.0, 0.5).core(),
        );
        {
            let o = world.get_mut(aoe).unwrap();
            o.set_facing(90.0);
            o.script = "bdn200ip_floor_pad".into();
            o.tag = "AOE_PRESSURE_PLATE_SQR_DWF".into();
            o.aoe = Some(paragon_core::game::combat::aoe::AoeData {
                row: 10,
                shape: b'R',
                width: 1.5,
                length: 1.5,
                radius: 1.5f32.hypot(1.5) / 2.0,
                creator: pad,
                flags: 1,
                owner: pad,
                effect: 7,
                heartbeat_pending: false,
                ..Default::default()
            });
        }
        let tree = savegame::SaveTree::default();
        let first = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let placed = first.areas.iter().find(|a| a.tag == "tst100ar").expect("the area");
        assert_eq!(placed.aoe_objects.len(), 1);
        let s = &placed.aoe_objects[0];
        assert_eq!(
            (
                s.id,
                s.row,
                s.shape,
                s.creator,
                s.flags,
                s.duration_type,
                s.event_script.as_str()
            ),
            (aoe, 10, b'R', pad, 1, 3, "bdn200ip_floor_pad")
        );

        let path = std::env::temp_dir().join("paragon-capture-aoe.json");
        write(&first, &path).expect("write");
        let read = read(&path).expect("read");
        let _ = std::fs::remove_file(path);
        let saved = read.areas.iter().find(|a| a.tag == "tst100ar").unwrap().aoe_objects[0].clone();
        assert_eq!(&saved, s);

        let mut again = World::default();
        let area2 = again.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut again, area2);
        let id = savegame::restore_aoe(
            &mut paragon_core::scripting::functions::Functions::new(&mut again),
            area2,
            &saved,
        );
        assert_eq!(id, aoe);
        let o = again.get(id).unwrap();
        let a = o.aoe.as_ref().unwrap();
        assert_eq!(
            (o.area, o.position.to_array(), o.script.as_str(), o.tag.as_str()),
            (
                area2,
                [4.0, 5.0, 0.5],
                "bdn200ip_floor_pad",
                "AOE_PRESSURE_PLATE_SQR_DWF"
            )
        );
        assert!((o.facing() - 90.0).abs() < 1e-3);
        assert_eq!(
            (a.row, a.shape, a.width, a.length, a.creator, a.flags),
            (10, b'R', 1.5, 1.5, pad, 1)
        );
        assert!((a.radius - 1.5f32.hypot(1.5) / 2.0).abs() < 1e-6);
        assert!(!a.heartbeat_pending && a.effect == -1);
        let second = capture(&again, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let s2 = &second.areas.iter().find(|a| a.tag == "tst100ar").unwrap().aoe_objects[0];
        // The facing through a quaternion and back: the same to a rounding.
        let unturned = daolib_sys::save::SavedAoe {
            orientation: s.orientation,
            ..s2.clone()
        };
        assert_eq!(&unturned, s);

        // A creature on it after the load: listed again by its crossing, with ENTER queued to the area of effect.
        let c = again.add(ObjectType::Creature, "c", "c", area2, Vec3::new(4.2, 5.1, 0.5).core());
        again.get_mut(c).unwrap().properties.insert((7, 3), 50.0);
        paragon_core::game::combat::aoe::creatures_moved(&mut again);
        assert!(again.get(c).unwrap().creature.regions.contains(&id));
        assert!(
            again
                .pending_events()
                .iter()
                .any(|(to, q)| *to == id && q.event.kind == 8 && q.event.target == c)
        );
    }

    /// An item's effect record goes into the save and comes back (#318): a stored item's visual effect, captured,
    /// written and read, restored under its id into the record and not applied; the same item restored worn outside
    /// the weapons' slots has it replayed by the on-equip (holder slot 5, 0x006C1859).
    #[test]
    fn an_items_effect_record_round_trips() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let store = world.add(
            ObjectType::Store,
            "store_tst",
            "store_tst",
            area,
            Vec3::new(4.0, 5.0, 0.0).core(),
        );
        world.get_mut(store).unwrap().store = Some(paragon_core::game::store::StoreData::default());
        let mut f = paragon_core::scripting::functions::Functions::new(&mut world);
        let boots = paragon_core::game::items::saved::SavedItem {
            resref: "gen_im_arm_boo".into(),
            stack: 1,
            ..Default::default()
        };
        let id = paragon_core::game::items::saved::restore_item(
            &mut f,
            store,
            &boots,
            paragon_core::game::items::saved::Holding::Pack,
        )
        .expect("item");
        let visual = paragon_core::game::effects::EffectData {
            id: 900,
            kind: 4,
            duration_type: 3,
            creator: id,
            ints: vec![77],
            ..Default::default()
        };
        world
            .get_mut(id)
            .unwrap()
            .effects
            .with_invalid_mut()
            .push(visual.clone());
        let tree = savegame::SaveTree::default();
        let first = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let saved = first.areas.iter().find(|a| a.tag == "tst100ar").unwrap().stores[0].items[0].clone();
        assert_eq!(saved.effects.len(), 1);
        assert_eq!((saved.effects[0].id, saved.effects[0].kind), (900, 4));

        let path = std::env::temp_dir().join("paragon-capture-item-effects.json");
        write(&first, &path).expect("write");
        let read = read(&path).expect("read");
        let _ = std::fs::remove_file(path);
        let saved = read.areas.iter().find(|a| a.tag == "tst100ar").unwrap().stores[0].clone();

        // Into a store: back in the record under its id, not applied.
        let mut again = World::default();
        let area2 = again.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut again, area2);
        let store2 = again.add(
            ObjectType::Store,
            "store_tst",
            "store_tst",
            area2,
            paragon_core::math::Vec3::from_array(saved.position),
        );
        again.get_mut(store2).unwrap().store = Some(paragon_core::game::store::StoreData::default());
        savegame::apply_store(
            &mut paragon_core::scripting::functions::Functions::new(&mut again),
            store2,
            &saved,
        );
        let item = again.get(saved.items[0].id).expect("the item under its id");
        assert_eq!(item.effects.with_invalid().len(), 1);
        assert_eq!(
            (
                item.effects.with_invalid()[0].id,
                item.effects.with_invalid()[0].ints.clone()
            ),
            (900, vec![77])
        );
        assert!(again.applied_visuals.is_empty());

        // Worn in the boots' slot: the on-equip replays it.
        let hero = again.hero();
        let worn = paragon_core::game::items::saved::SavedItem {
            effects: vec![visual],
            ..boots
        };
        let mut f = paragon_core::scripting::functions::Functions::new(&mut again);
        let w = paragon_core::game::items::saved::restore_item(
            &mut f,
            hero,
            &worn,
            paragon_core::game::items::saved::Holding::Slot { slot: 6, set: 0 },
        )
        .expect("worn");
        assert_eq!(again.applied_visuals, [(w, 900, 77)]);
    }

    /// An area of a save of Paragon's from before stores were kept wrote their count: it reads as none.
    #[test]
    fn an_old_save_s_store_count_reads_as_none() {
        let mut json = serde_json::to_value(SavedArea::default()).expect("json");
        json.as_object_mut().unwrap().insert("stores".into(), 3.into());
        let a: SavedArea = serde_json::from_value(json).expect("old");
        assert!(a.stores.is_empty());
    }

    #[test]
    fn an_old_save_s_party_member_bool_reads_as_active() {
        let mut json = serde_json::to_value(daolib_sys::save::SavedCreature::default()).expect("json");
        let fields = json.as_object_mut().unwrap();
        fields.remove("follower_state");
        fields.insert("party_member".into(), true.into());
        let c: daolib_sys::save::SavedCreature = serde_json::from_value(json.clone()).expect("old");
        assert_eq!(c.follower_state, 1);
        let fields = json.as_object_mut().unwrap();
        fields.remove("party_member");
        fields.insert("follower_state".into(), 7.into());
        let c: daolib_sys::save::SavedCreature = serde_json::from_value(json).expect("new");
        assert!(c.in_party());
    }

    /// `CCArea::WriteToSave` (0x00683C80) writes the area's +0x23C as AreaMinImportance (0x00684092), and its lists in the order of
    /// the area's object-id array (0x00683EAD), which is kept sorted by x.
    #[test]
    fn ccarea_write_to_save_writes_the_minimum_importance_and_the_lists_in_the_areas_order() {
        /// Fixture: a minimum importance.
        const FIXTURE_MIN: i32 = 1;
        /// Fixture: x positions that put the later-made creature first.
        const FIXTURE_XS: [f32; 2] = [5.0, 1.0];
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let [first, second] =
            FIXTURE_XS.map(|x| world.add(ObjectType::Creature, "c", "tst_c", area, Vec3::new(x, 0.0, 0.0).core()));
        let fixtures = crate::world::area::Fixtures::default();
        let saved = area_of(&world, area, &fixtures, &|_, _| None).unwrap();
        assert_eq!(
            saved.min_creature_importance, None,
            "an area whose creatures were not chosen has none"
        );
        assert_eq!(
            saved.creatures.iter().map(|c| c.id).collect::<Vec<_>>(),
            [second, first]
        );
        world
            .get_mut(area)
            .unwrap()
            .state
            .insert(paragon_core::world::area_index::AREA_MIN_IMPORTANCE, FIXTURE_MIN);
        let saved = area_of(&world, area, &fixtures, &|_, _| None).unwrap();
        assert_eq!(saved.min_creature_importance, Some(FIXTURE_MIN));
    }

    /// A world with one area, "tst_area"; its id.
    fn one_area(world: &mut World) -> u32 {
        world.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        )
    }

    /// 0x00683D5A, 0x00683D6A: the area's struct carries its id (field 0x17) and its changed variables only.
    #[test]
    fn ccarea_write_to_save_0x00683d6a_writes_the_areas_id_and_changed_variables() {
        let mut world = World::default();
        let area = one_area(&mut world);
        let locals = &mut world.get_mut(area).unwrap().locals;
        locals.ints.declare("DECLARED".into(), 5);
        locals.set_int("SET", 3);
        let saved = area_of(&world, area, &Default::default(), &|_, _| None).unwrap();
        assert_eq!(saved.id, area);
        assert_eq!(
            saved.vars.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
            ["SET"],
            "a variable never set is not written"
        );
    }

    /// The script's FOLLOWER_STATE_AVAILABLE: a follower in the pool, not in the active party.
    const FOLLOWER_AVAILABLE: i32 = 2;

    /// 0x00683F0D, 0x00683F14: a creature of the party pool is not written with the area, even one standing in it out of the
    /// active party; a non-party follower is.
    #[test]
    fn ccarea_write_to_save_0x00683f14_leaves_the_party_pool_out_and_keeps_a_non_party_follower() {
        let mut world = World::default();
        let area = one_area(&mut world);
        let here =
            |w: &mut World, x: f32| w.add(ObjectType::Creature, "c", "tst_c", area, Vec3::new(x, 0.0, 0.0).core());
        let pooled = here(&mut world, 1.0);
        let follower = here(&mut world, 2.0);
        let stranger = here(&mut world, 3.0);
        paragon_core::game::party::membership::set_follower_state(&mut world, pooled, FOLLOWER_AVAILABLE);
        assert!(paragon_core::game::party::membership::add_non_party_follower(
            &mut world, follower
        ));
        let saved = area_of(&world, area, &Default::default(), &|_, _| None).unwrap();
        assert_eq!(
            saved.creatures.iter().map(|c| c.id).collect::<Vec<_>>(),
            [follower, stranger]
        );
    }

    /// 0x00683F4B-0x006845BE: each object goes in its class's list, a placeable, a trigger and a waypoint each in their own,
    /// and an object of another area in none.
    #[test]
    fn ccarea_write_to_save_0x00683f4b_sorts_each_object_into_its_classs_list() {
        let mut world = World::default();
        let area = one_area(&mut world);
        let other = world.add(
            ObjectType::Area,
            "tst_other",
            "tst_other",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let at = |x: f32| Vec3::new(x, 0.0, 0.0).core();
        let placeable = world.add(ObjectType::Placeable, "p", "tst_p", area, at(1.0));
        let trigger = world.add(ObjectType::Trigger, "t", "tst_t", area, at(2.0));
        let waypoint = world.add(ObjectType::Waypoint, "w", "tst_w", area, at(3.0));
        world.add(ObjectType::Placeable, "elsewhere", "tst_p", other, at(4.0));
        let saved = area_of(&world, area, &Default::default(), &|_, _| None).unwrap();
        assert_eq!(saved.placeables.iter().map(|p| p.id).collect::<Vec<_>>(), [placeable]);
        assert_eq!(saved.triggers.iter().map(|t| t.id).collect::<Vec<_>>(), [trigger]);
        assert_eq!(saved.waypoints.iter().map(|w| w.id).collect::<Vec<_>>(), [waypoint]);
        assert!(saved.creatures.is_empty());
    }

    /// The trigger's class: an audio region's (3, the reverb region).
    const REVERB_REGION: i32 = 3;

    /// 0x00684201, 0x0068420B: a trigger's struct is of its class, so with the area's own load at hand it keeps its class and
    /// its points.
    #[test]
    fn ccarea_write_to_save_0x00684201_a_trigger_keeps_its_class() {
        let mut world = World::default();
        let area = one_area(&mut world);
        let trigger = world.add(ObjectType::Trigger, "t", "tst_t", area, Vec3::ZERO.core());
        let mut fixtures = crate::world::area::Fixtures::default();
        fixtures.areas.insert(area);
        let geometry = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]];
        fixtures.triggers.insert(
            trigger,
            crate::world::area::TriggerShape {
                trigger_type: REVERB_REGION,
                geometry: geometry.clone(),
            },
        );
        let saved = area_of(&world, area, &fixtures, &|_, _| None).unwrap();
        let t = &saved.triggers[0];
        assert_eq!(t.trigger_type, Some(REVERB_REGION));
        assert_eq!(
            t.kind,
            paragon_core::world::area::trigger_save_label(Some(REVERB_REGION))
        );
        assert_eq!(t.geometry, geometry);
    }

    /// 0x00684603, 0x00684620: the explored map is the area's explored grid's bytes, one an element, as they are.
    #[test]
    fn ccarea_write_to_save_0x00684620_writes_the_explored_grids_bytes() {
        let mut world = World::default();
        let area = one_area(&mut world);
        let bits = vec![0x01, 0xFF, 0x00, 0x80];
        world.interface.explored.insert("tst_area".into(), bits.clone());
        let saved = area_of(&world, area, &Default::default(), &|_, _| None).unwrap();
        assert_eq!(saved.explored, bits);
    }

    /// A corpse's clock and body bag, a bag's corpse and its loot, and the hostility of a group above 8 come back
    /// from what is captured (#186).
    #[test]
    fn a_body_bag_its_corpse_and_the_groups_round_trip() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let corpse = world.add(
            ObjectType::Creature,
            "dead_one",
            "tst_corpse",
            area,
            Vec3::new(1.0, 2.0, 0.0).core(),
        );
        let bag = world.add(
            ObjectType::Placeable,
            "gen_ip_bodybag",
            "gen_ip_bodybag",
            area,
            Vec3::new(1.0, 2.0, 0.0).core(),
        );
        world.get_mut(corpse).unwrap().state.insert("body_bag", bag as i32);
        world.get_mut(corpse).unwrap().creature.decay.dead_ms = 45_000.0;
        world.get_mut(bag).unwrap().state.insert("body_bag_of", corpse as i32);
        world
            .get_mut(bag)
            .unwrap()
            .state
            .insert(paragon_core::world::objects::placeables::IS_BODY_BAG, 1);
        world.set_hostile(18, 0, true);
        world.set_hostile(18, 4, true);

        let creature = creature_of(&world, corpse, false, &|_, _| None).unwrap();
        assert_eq!((creature.body_bag_id, creature.time_since_death), (Some(bag), 45_000));
        let placeable = placeable_of(&world, bag, world.get(bag).unwrap(), &|_, _| None);
        assert!(placeable.body_bag);
        assert_eq!(placeable.lootable_object, Some(corpse));

        let mut fresh = World::default();
        let area = fresh.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let corpse = fresh.add_as(
            Some(corpse),
            ObjectType::Creature,
            "dead_one",
            "tst_corpse",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        let bag = fresh.add_as(
            Some(bag),
            ObjectType::Placeable,
            "gen_ip_bodybag",
            "gen_ip_bodybag",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        {
            let mut f = paragon_core::scripting::functions::Functions::new(&mut fresh);
            savegame::apply_creature(&mut f, corpse, &creature);
            savegame::apply_placeable(&mut f, bag, &placeable);
        }
        let c = fresh.get(corpse).unwrap();
        assert_eq!(c.state.get("body_bag"), Some(&(bag as i32)));
        assert_eq!(c.creature.decay.dead_ms, 45_000.0);
        assert_eq!(fresh.get(bag).unwrap().state.get("body_bag_of"), Some(&(corpse as i32)));

        let groups = world.saved_hostility_rows();
        let hostile_to = |a: i32| groups.iter().find(|(g, _)| *g == a).map(|(_, h)| h.clone()).unwrap();
        assert_eq!(hostile_to(18), vec![0, 4]);
        assert!(!hostile_to(0).contains(&18) && groups.iter().all(|(g, _)| *g != 4));
    }

    /// A bag whose corpse has decayed keeps the corpse's appearance (+0x668, LootableCreatureAppearanceType) through a save:
    /// what names the model it is drawn and met by once loaded.
    #[test]
    fn a_decayed_bag_keeps_its_corpse_appearance() {
        /// Fixture: the appearance the decayed bag keeps.
        const KEPT: i32 = 3;
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let bag = world.add(
            ObjectType::Placeable,
            "gen_ip_bodybag",
            "gen_ip_bodybag",
            area,
            Vec3::new(1.0, 2.0, 0.0).core(),
        );
        world
            .get_mut(bag)
            .unwrap()
            .state
            .insert(paragon_core::world::doors::BODY_BAG_APPEARANCE, KEPT);
        let placeable = placeable_of(&world, bag, world.get(bag).unwrap(), &|_, _| None);
        assert_eq!(placeable.lootable_appearance, Some(3));

        let mut fresh = World::default();
        let area = fresh.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let bag = fresh.add_as(
            Some(bag),
            ObjectType::Placeable,
            "gen_ip_bodybag",
            "gen_ip_bodybag",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        {
            let mut f = paragon_core::scripting::functions::Functions::new(&mut fresh);
            savegame::apply_placeable(&mut f, bag, &placeable);
        }
        assert_eq!(
            fresh
                .get(bag)
                .unwrap()
                .state
                .get(paragon_core::world::doors::BODY_BAG_APPEARANCE),
            Some(&KEPT)
        );
    }

    /// The party's settings a vanilla save keeps (`CCParty::Load` 0x00637D50 reads what `WriteToSave` 0x006343A0 writes) go
    /// into a save of Paragon's own and come back: the quick bar's lock and expansion, the backpack's sort, the auto level-up
    /// default, a member's own auto level-up (2, forced, is not a bool), the stored items and which items are newly
    /// acquired. Save, JSON, load, save: the same.
    #[test]
    fn the_partys_settings_round_trip() {
        let item = |id: u32, resref: &str| paragon_core::game::items::saved::SavedItem {
            id,
            resref: resref.into(),
            stack: 1,
            ..Default::default()
        };
        let pack = |world: &mut World| {
            let party = world.party();
            let mut f = paragon_core::scripting::functions::Functions::new(world);
            let new = paragon_core::game::items::saved::restore_item(
                &mut f,
                party,
                &item(0, "gen_im_new"),
                paragon_core::game::items::saved::Holding::Pack,
            );
            let old = paragon_core::game::items::saved::restore_item(
                &mut f,
                party,
                &item(0, "gen_im_old"),
                paragon_core::game::items::saved::Holding::Pack,
            );
            (new.unwrap(), old.unwrap())
        };
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let hero = world.hero();
        let (new, old) = pack(&mut world);
        world.get_mut(new).unwrap().item.as_mut().unwrap().newly_acquired = true;
        world.party_state.quickbar_locked = true;
        world.party_state.quickbar_expand = 94.0;
        world.party_state.backpack_sort = 1;
        world.party_state.auto_level_default = true;
        let stored = paragon_core::game::party::stored_items::StoredItem {
            owner: hero,
            slot: 3,
            weapon_set: 1,
        };
        world.party_state.stored_items.insert(old, stored);
        world
            .interface
            .quickbars
            .insert(hero, paragon_core::gui::quickbar::Quickbar::default());
        world.interface.auto_level_up.insert(hero, 2);
        let tree = savegame::SaveTree::default();
        let first = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        assert_eq!(first.party.new_items, vec![new], "only the item marked new");
        assert_eq!(first.hero.auto_level_up, 2);

        let path = std::env::temp_dir().join("paragon-capture-party-settings.json");
        write(&first, &path).expect("write");
        let read = read(&path).expect("read");
        let _ = std::fs::remove_file(path);
        let mut again = World::default();
        let area = again.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut again, area);
        let party = again.party();
        {
            let mut f = paragon_core::scripting::functions::Functions::new(&mut again);
            for (id, resref) in [(new, "gen_im_new"), (old, "gen_im_old")] {
                paragon_core::game::items::saved::restore_item(
                    &mut f,
                    party,
                    &item(id, resref),
                    paragon_core::game::items::saved::Holding::Pack,
                );
            }
        }
        let hero = again.hero();
        savegame::restore_quickbars(&mut again, hero, &read.hero);
        savegame::restore_party_settings(&mut again, &read.party);
        let second = capture(&again, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let settings = |p: &daolib_sys::save::SavedParty| {
            (
                p.quickbar_locked,
                p.quickbar_expand,
                p.backpack_sort,
                p.auto_level_default,
                p.stored_items.clone(),
                p.new_items.clone(),
            )
        };
        assert_eq!(settings(&second.party), settings(&first.party));
        assert_eq!(second.hero.auto_level_up, 2);
    }

    /// A world with the party in an area, and a creature of each tag in it with its follower state.
    fn party_world(members: &[(&str, i32)]) -> (World, Vec<u32>) {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let ids = members
            .iter()
            .map(|&(tag, state)| {
                let id = world.add(ObjectType::Creature, tag, tag, area, paragon_core::math::Vec3::ZERO);
                paragon_core::game::party::membership::restore_follower_state(&mut world, id, state);
                id
            })
            .collect();
        (world, ids)
    }

    fn captured(world: &World) -> Save {
        let tree = savegame::SaveTree::default();
        capture(world, None, &tree, &Default::default(), &|_, _| None).expect("capture")
    }

    /// An item in no area with three properties, which `set` changes; its record as `CCItem::SaveToStruct` (0x00754020)
    /// writes it.
    fn item_written(set: impl FnOnce(&mut paragon_core::game::items::ItemData)) -> SavedItem {
        let mut world = World::default();
        let id = world.add(
            ObjectType::Item,
            "it",
            "gen_im_it",
            u32::MAX,
            paragon_core::math::Vec3::ZERO,
        );
        let mut data = paragon_core::game::items::ItemData::of(&paragon_core::game::items::ItemTemplate {
            stack: 1,
            ..paragon_core::game::items::ItemTemplate::default()
        });
        data.props.properties = vec![10, 11, 12];
        data.props.powers = vec![1, 2, 3];
        data.props.property_effects = vec![-1, 70, -1];
        set(&mut data);
        world.get_mut(id).unwrap().item = Some(data);
        item_of(&world, id, [0.0; 3]).expect("item")
    }

    /// `CCItem::SaveToStruct` (0x00754020): the object's own record comes first (CCObject::SaveToStruct 0x00697EE0, called at
    /// 0x0075406C), so an item's changed script variable is in its record.
    #[test]
    fn save_to_struct_0x00754020_writes_the_objects_own_record() {
        let mut world = World::default();
        let id = world.add(
            ObjectType::Item,
            "it",
            "gen_im_it",
            u32::MAX,
            paragon_core::math::Vec3::ZERO,
        );
        world.get_mut(id).unwrap().item = Some(paragon_core::game::items::ItemData::of(
            &paragon_core::game::items::ItemTemplate {
                stack: 1,
                ..paragon_core::game::items::ItemTemplate::default()
            },
        ));
        world.get_mut(id).unwrap().locals.set_int("SET", 3);
        let saved = item_of(&world, id, [0.0; 3]).expect("item");
        assert_eq!(saved.vars.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["SET"]);
    }

    /// `CCItem::SaveToStruct` (0x00754020): ItemProperties, their powers, their effect ids and their visual ids are each
    /// written with one entry per property (all four resized to the property count, 0x0075431B to 0x0075433E), in the list's
    /// order (the loop 0x00754360 to 0x00754436); a property with no visual writes -1.
    #[test]
    fn save_to_struct_0x00754020_writes_the_property_lists_one_entry_per_property() {
        let saved = item_written(|d| d.property_vfx.effects = vec![5]);
        assert_eq!(saved.properties, [10, 11, 12]);
        assert_eq!(saved.powers, [1, 2, 3]);
        assert_eq!(saved.property_effects, [-1, 70, -1]);
        assert_eq!(saved.property_vfx, [5, -1, -1]);
    }

    /// `CCItem::SaveToStruct` (0x00754020): the shown on-hit property (+0x6D8) and its power (+0x6DC) are written as 16233
    /// (0x0075445E) and 16234 (0x00754481).
    #[test]
    fn save_to_struct_0x00754020_writes_the_shown_on_hit_visual_and_its_power() {
        let saved = item_written(|d| {
            d.property_vfx.current = 11;
            d.property_vfx.power = 2;
        });
        assert_eq!((saved.current_vfx, saved.current_vfx_power), (Some(11), Some(2)));
    }

    /// `CCItem::SaveToStruct` (0x00754020): the heraldry field 16237 is the byte at +0x46C (MOV CL,byte ptr [EBP+0x46C] at
    /// 0x007545A6, SetUInt8 at 0x007545BC): a heraldry past a byte writes its low byte.
    #[test]
    fn save_to_struct_0x00754020_writes_the_heraldry_low_byte() {
        assert_eq!(item_written(|d| d.heraldry = 0x1_07).heraldry, Some(7));
        assert_eq!(item_written(|d| d.heraldry = 9).heraldry, Some(9));
    }

    /// `CCItem::SaveToStruct` (0x00754020): the stack size (0x3EA) is the item's current stack (+0x5F0, 0x007540DA).
    #[test]
    fn save_to_struct_0x00754020_writes_the_current_stack() {
        assert_eq!(item_written(|d| d.stack = 4).stack, 4);
    }

    /// A world with the party in an area and one creature of it outside the party, which `set` changes; the creature's
    /// record as `CCCreature::SaveToStruct` (0x006B2470) writes it.
    fn written(set: impl FnOnce(&mut World, u32)) -> SavedCreature {
        let (mut world, _) = party_world(&[]);
        let area = world.get(world.hero()).map_or(u32::MAX, |h| h.area);
        let c = world.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO);
        set(&mut world, c);
        creature_of(&world, c, false, &|_, _| None).expect("creature")
    }

    /// A plain item object.
    fn plain_item(world: &mut World) -> u32 {
        let id = world.add(ObjectType::Item, "i", "i", u32::MAX, paragon_core::math::Vec3::ZERO);
        world.get_mut(id).unwrap().item = Some(paragon_core::game::items::ItemData::of(
            &paragon_core::game::items::ItemTemplate::default(),
        ));
        id
    }

    /// 0x006B249F: with no struct nothing is written; Paragon's like is a creature that is not there, which gets no record.
    #[test]
    fn save_to_struct_0x006b2470_writes_nothing_for_no_creature() {
        let world = World::default();
        assert!(creature_of(&world, 0x7FFF_0000, false, &|_, _| None).is_none());
    }

    /// 0x006B24A8: the object's own part (`CCObject::SaveToStruct` 0x00697EE0) is in the record: its id, tag and place.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_objects_own_fields() {
        let mut id = 0;
        let saved = written(|w, c| {
            id = c;
            w.get_mut(c).unwrap().position = paragon_core::math::Vec3::new(1.0, 2.0, 3.0);
        });
        assert_eq!(
            (saved.id, saved.tag.as_str(), saved.position),
            (id, "c", [1.0, 2.0, 3.0])
        );
    }

    /// 0x006B24CB: the importance (+0xCF8) is written as it stands, not as 0.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_importance() {
        let saved = written(|w, c| {
            w.get_mut(c)
                .unwrap()
                .state
                .insert(paragon_core::world::area_index::CREATURE_IMPORTANCE, 1);
        });
        assert_eq!(saved.importance, 1);
        assert_eq!(written(|_, _| {}).importance, 0);
    }

    /// 0x006B25AE: a creature outside the party pool writes follower state 0, whatever a pool member writes.
    #[test]
    fn save_to_struct_0x006b2470_writes_follower_state_0_outside_the_pool() {
        assert_eq!(written(|_, _| {}).follower_state, 0);
        let (world, ids) = party_world(&[("sten", 2)]);
        let member = creature_of(&world, ids[0], false, &|_, _| None).expect("sten");
        assert_eq!(member.follower_state, 2);
    }

    /// 0x006B25CF: the non-party byte is `IsNonPartyFollower`'s answer.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_non_party_byte() {
        assert!(!written(|_, _| {}).non_party);
        let saved = written(|w, c| {
            assert!(paragon_core::game::party::membership::add_non_party_follower(w, c));
        });
        assert!(saved.non_party);
    }

    /// 0x006B268C to 0x006B26BB: with no follower entry the sub-state is 0, locked 0 and follow 1.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_follower_defaults_without_an_entry() {
        let saved = written(|_, _| {});
        assert_eq!(
            (saved.follower_substate, saved.follower_locked, saved.follower_follow),
            (0, false, true)
        );
    }

    /// 0x006B275A, 0x006B276D: the group (+0x3C0) and team (+0x3C4) as they stand.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_group_and_team() {
        let saved = written(|w, c| {
            let o = w.get_mut(c).unwrap();
            o.state.insert("group", 5);
            o.state.insert("team", 9);
        });
        assert_eq!((saved.group, saved.team), (5, 9));
    }

    /// 0x006B2F23: NoPermDeath (+0xBD8) is the creature's own byte.
    #[test]
    fn save_to_struct_0x006b2470_writes_no_perm_death() {
        assert!(!written(|_, _| {}).no_perm_death);
        let saved = written(|w, c| {
            w.get_mut(c).unwrap().state.insert("no_perm_death", 1);
        });
        assert!(saved.no_perm_death);
    }

    /// 0x006B28BC: the controllable byte (+0x7F9) as `ForScript_SetControllable` left it; a creature never set is controllable.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_controllable_byte() {
        assert!(written(|_, _| {}).controllable);
        let saved = written(|w, c| paragon_core::game::party::selection::for_script_set_controllable(w, c, false));
        assert!(!saved.controllable);
    }

    /// 0x006B2926 to 0x006B29CA: one element per class of the list, in its order, with its class and rank.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_class_ranks_in_order() {
        let saved = written(|w, c| {
            paragon_core::world::creature::set_class_rank(w, c, 4, 2);
            paragon_core::world::creature::set_class_rank(w, c, 1, 7);
        });
        assert_eq!(saved.class_ranks, vec![(4, 2), (1, 7)]);
    }

    /// 0x006B29F6: the backpack is written for a creature whose follower state is 0; a pool member's is the party's.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_backpack_only_outside_the_pool() {
        let saved = written(|w, c| {
            let i = plain_item(w);
            w.get_mut(c).unwrap().inventory = vec![i];
        });
        assert_eq!(saved.backpack.len(), 1);
        let (mut world, ids) = party_world(&[("sten", 1)]);
        let i = plain_item(&mut world);
        world.get_mut(ids[0]).unwrap().inventory = vec![i];
        let member = creature_of(&world, ids[0], false, &|_, _| None).expect("sten");
        assert!(member.backpack.is_empty());
    }

    /// 0x006B2A20, 0x006B2F46: the corpse's bag (+0x790) and its time since death (+0xC88).
    #[test]
    fn save_to_struct_0x006b2470_writes_the_body_bag_and_time_since_death() {
        let saved = written(|w, c| {
            let o = w.get_mut(c).unwrap();
            o.state.insert("body_bag", 42);
            o.creature.decay.dead_ms = 1500.0;
        });
        assert_eq!((saved.body_bag_id, saved.time_since_death), (Some(42), 1500));
    }

    /// 0x006B2E3C, 0x006B2E5F: the roam radius and centre.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_roam_radius_and_centre() {
        let saved = written(|w, c| {
            let o = w.get_mut(c).unwrap();
            o.roam_radius = 6.0;
            o.roam = Some(paragon_core::game::commands::Location {
                area: 0,
                position: paragon_core::math::Vec3::new(4.0, 5.0, 0.0),
                facing: 0.0,
                orientation: None,
            });
        });
        assert_eq!((saved.roam_radius, saved.roam_center), (6.0, [4.0, 5.0, 0.0]));
    }

    /// 0x006B2EB7, 0x006B2EF8: the pool reference's name and its available byte.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_pool_reference() {
        let saved = written(|w, c| {
            w.ensure_pool_ref(c, "wolf.utc");
            w.set_pool_available(c, false);
        });
        assert_eq!(
            (saved.pool_name.as_str(), saved.pool_available),
            ("wolf.utc", Some(false))
        );
    }

    /// 0x006B2ADC: the player sound set (+0x96C).
    #[test]
    fn save_to_struct_0x006b2470_writes_the_sound_set() {
        let saved = written(|w, c| paragon_core::world::creature::set_sound_set(w, c, "ss_test", false));
        assert_eq!(saved.sound_set, "ss_test");
    }

    /// 0x006B285A, 0x006B283F: stealth (+0xB94) and ItemsScaled (+0xCC4).
    #[test]
    fn save_to_struct_0x006b2470_writes_stealth_and_items_scaled() {
        let saved = written(|w, c| {
            let o = w.get_mut(c).unwrap();
            o.state.insert("stealth", 1);
            o.creature.items_scaled = true;
        });
        assert_eq!((saved.stealth, saved.items_scaled), (1, true));
    }

    /// The saved selection (0x3F8E) is the controlled creature (`GetControlledCreatureId` at 0x0063463A), not the hero.
    #[test]
    fn the_saved_selection_is_the_controlled_creature() {
        let (mut world, ids) = party_world(&[("sten", 1)]);
        world.party_state.selection = vec![ids[0]];
        assert_eq!(captured(&world).party.selected, ids[0]);
    }

    /// With none controlled the saved selection is -1 (0x0063462D), never the hero in its place.
    #[test]
    fn no_controlled_creature_saves_an_invalid_selection() {
        let (mut world, _) = party_world(&[("sten", 1)]);
        world.party_state.selection.clear();
        let saved = captured(&world);
        assert_eq!(saved.party.selected, paragon_core::scripting::value::OBJECT_INVALID);
        assert_ne!(saved.party.selected, world.hero());
    }

    /// The pool list: the active party in its order (the leader moved to its head), the hero left out, then the pool's
    /// others; none twice.
    #[test]
    fn the_pool_is_the_active_party_in_order_then_the_rest() {
        let (mut world, ids) = party_world(&[("sten", 1), ("morrigan", 2), ("wynne", 1)]);
        // The leader set, the selection left (`restore_selected` with a saved -1).
        paragon_core::game::party::selection::restore_selected(
            &mut world,
            paragon_core::scripting::value::OBJECT_INVALID,
            ids[2],
        );
        let saved = captured(&world);
        let tags: Vec<&str> = saved.party.pool.iter().map(|m| m.tag.as_str()).collect();
        assert_eq!(tags, ["wynne", "sten", "morrigan"]);
    }

    /// The leader saved (0x3F96) is the party's leader.
    #[test]
    fn the_saved_leader_is_the_partys() {
        let (mut world, ids) = party_world(&[("sten", 1), ("wynne", 1)]);
        paragon_core::game::party::selection::restore_selected(
            &mut world,
            paragon_core::scripting::value::OBJECT_INVALID,
            ids[1],
        );
        assert_eq!(captured(&world).party.leader, ids[1]);
    }

    /// The stored items (0x3FA0) in the map's key order, each with its owner, slot and weapon set.
    #[test]
    fn stored_items_are_written_in_item_order() {
        let (mut world, _) = party_world(&[]);
        let hero = world.hero();
        for (item, slot) in [(30, 3), (10, 1), (20, 2)] {
            let stored = paragon_core::game::party::stored_items::StoredItem {
                owner: hero,
                slot,
                weapon_set: 1,
            };
            world.party_state.stored_items.insert(item, stored);
        }
        let saved = captured(&world);
        let got: Vec<(u32, u32, u32, u32)> = saved
            .party
            .stored_items
            .iter()
            .map(|s| (s.item, s.owner, s.slot, s.weapon_set))
            .collect();
        assert_eq!(got, [(10, hero, 1, 1), (20, hero, 2, 1), (30, hero, 3, 1)]);
    }

    /// The new-item list (0x3FA2): the backpack's flagged items, then the plot items', the unflagged left out.
    #[test]
    fn new_items_are_the_backpacks_then_the_plot_items() {
        let (mut world, _) = party_world(&[]);
        let party = world.party();
        let item = |resref: &str| paragon_core::game::items::saved::SavedItem {
            resref: resref.into(),
            stack: 1,
            ..Default::default()
        };
        let [plot, pack, old] = {
            let mut f = paragon_core::scripting::functions::Functions::new(&mut world);
            ["gen_im_plot", "gen_im_new", "gen_im_old"].map(|r| {
                paragon_core::game::items::saved::restore_item(
                    &mut f,
                    party,
                    &item(r),
                    paragon_core::game::items::saved::Holding::Pack,
                )
                .unwrap()
            })
        };
        for (id, is_plot, new) in [(plot, true, true), (pack, false, true), (old, false, false)] {
            let data = world.get_mut(id).unwrap().item.as_mut().unwrap();
            data.plot = is_plot;
            data.newly_acquired = new;
        }
        assert_eq!(captured(&world).party.new_items, vec![pack, plot]);
    }

    /// The party's settings are saved as they stand.
    #[test]
    fn the_partys_settings_are_saved_as_they_stand() {
        let (mut world, _) = party_world(&[]);
        world.interface.party_picker = 1;
        world.party_state.backpack_sort = 2;
        world.party_state.auto_level_default = true;
        world.party_state.quickbar_locked = true;
        world.party_state.hold = true;
        world.party_state.run = true;
        world.party_state.quickbar_expand = 40.0;
        let p = captured(&world).party;
        assert_eq!(p.picker_gui_status, 1);
        assert_eq!(p.backpack_sort, 2);
        assert_eq!(p.auto_level_default, Some(true));
        assert_eq!(p.quickbar_locked, Some(true));
        assert_eq!(p.hold_positions, Some(true));
        assert_eq!(p.run_in_drive_mode, Some(true));
        assert_eq!(p.quickbar_expand, 40.0);
    }

    /// The save's journal lists (`Journal::WriteToSave` 0x006ED770): the active entries keep Updated and the offer, the
    /// completed and the third list's write neither.
    #[test]
    fn only_active_journal_entries_save_updated_and_the_offer() {
        let (mut world, _) = party_world(&[]);
        let entry = |resref: &str| paragon_core::world::plots::journal::JournalEntry {
            resref: resref.into(),
            updated: true,
            offer_id: "offer".into(),
            ..Default::default()
        };
        world.journal.active = vec![entry("a")];
        world.journal.completed = vec![entry("c")];
        world.journal.bare = vec![entry("b")];
        let c = captured(&world).campaign;
        assert_eq!(c.journal_active[0].updated, Some(true));
        assert_eq!(c.journal_active[0].offer_id.as_deref(), Some("offer"));
        for q in [&c.journal_completed[0], &c.journal_bare[0]] {
            assert_eq!(q.updated, None, "{}", q.resref);
            assert_eq!(q.offer_id, None, "{}", q.resref);
        }
    }

    /// The marked quest (0x407E) is its resref, "" with none marked (0x006EE264-0x006EE2CF).
    #[test]
    fn the_marked_quest_is_saved_by_resref_or_empty() {
        let (mut world, _) = party_world(&[]);
        assert_eq!(captured(&world).campaign.journal_marked, "");
        world.journal.marked = "q1".into();
        assert_eq!(captured(&world).campaign.journal_marked, "q1");
    }

    /// The story text (0x407F) is the journal's current one (+0x1A4, 0x006EE249).
    #[test]
    fn the_story_text_saved_is_the_current_one() {
        let (mut world, _) = party_world(&[]);
        world.interface.story_text = 4242;
        assert_eq!(captured(&world).campaign.journal_story_text, Some(4242));
    }

    /// The plot groups (0x408D) in their order, each with its resref, its two open flags and its priority, an unset one
    /// as 0xFFFF.
    #[test]
    fn the_plot_groups_are_saved_in_order_with_their_values() {
        let (mut world, _) = party_world(&[]);
        world.journal.groups = vec![
            paragon_core::world::plots::journal::PlotGroup {
                resref: "g2".into(),
                name: 1,
                priority: 3,
                open_in_current: false,
                open_in_completed: true,
            },
            paragon_core::world::plots::journal::PlotGroup {
                resref: "g1".into(),
                name: 2,
                priority: paragon_core::world::plots::journal::PLOT_GROUP_UNSET,
                open_in_current: true,
                open_in_completed: false,
            },
        ];
        let got: Vec<_> = captured(&world)
            .campaign
            .journal_groups
            .iter()
            .map(|g| (g.resref.clone(), g.priority, g.open_in_current, g.open_in_completed))
            .collect();
        assert_eq!(
            got,
            [
                ("g2".to_owned(), 3, false, true),
                (
                    "g1".to_owned(),
                    paragon_core::world::plots::journal::PLOT_GROUP_UNSET,
                    true,
                    false
                )
            ]
        );
    }

    /// The conversation records (0x4084) in their order, each line its speaker, line and reply.
    #[test]
    fn the_conversation_records_are_saved_in_order() {
        let (mut world, _) = party_world(&[]);
        let records = vec![vec![[7, 8, 0], [0, 9, 1]], vec![[5, 6, 0]]];
        world.journal.conversations = records.clone();
        assert_eq!(captured(&world).campaign.journal_conversations, records);
    }

    /// The plot destinations (0x4081, `Journal::WriteToSave` 0x006EDD56 to 0x006EDEE6): each tag of the journal's map in the
    /// map's order (0x4082), with its GUIDs in theirs (0x4083).
    #[test]
    fn the_plot_destinations_are_saved_in_the_maps_order_with_their_guids() {
        let (mut world, _) = party_world(&[]);
        let destinations = vec![
            ("alpha".to_owned(), vec!["g2".to_owned(), "g1".to_owned()]),
            ("beta".to_owned(), vec!["g3".to_owned()]),
        ];
        world.interface.plot_destinations = destinations.clone();
        assert_eq!(captured(&world).campaign.plot_destinations, destinations);
    }

    /// Each approval record: the follower's id, its approval and its description.
    #[test]
    fn approval_records_keep_id_value_and_description() {
        let (mut world, ids) = party_world(&[("sten", 2)]);
        let state = &mut world.get_mut(ids[0]).unwrap().state;
        state.insert("approval_enabled", 1);
        state.insert("approval", -12);
        state.insert("approval_description", 371);
        let p = captured(&world).party;
        assert!(p.approval.contains(&(ids[0] as i32, -12)));
        assert!(p.approval_desc.contains(&(ids[0] as i32, 371)));
    }

    /// Fixture: how long after the world's time the door's destroy is due (seconds).
    const DESTROY_AFTER_S: f64 = 1.5;

    /// A pending destroy (`DestroyObject`'s plain event 0xB) is in the save's event queue and comes back: on its object, or,
    /// for an object placed only after the load (an area's, under its saved id), on that object once it is added, and it
    /// stays in a save made before then.
    #[test]
    fn a_pending_destroy_survives_a_save() {
        let mut world = World::default();
        world.set_clocks(450_280, 5_610_030, 10.0);
        world.now = 50.0;
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let door = world.add(
            ObjectType::Placeable,
            "door",
            "door",
            area,
            Vec3::new(1.0, 2.0, 0.0).core(),
        );
        let due = world.now + DESTROY_AFTER_S;
        paragon_core::world::destroy::queue(&mut world, door, due);
        let tree = savegame::SaveTree::default();
        let first = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let destroy = first
            .events
            .iter()
            .find(|e| e.target == door)
            .expect("the door's destroy");
        assert_eq!(
            (destroy.id, destroy.script.is_none()),
            (paragon_core::world::destroy::DESTROY_EVENT, true)
        );

        // A world without the door yet, as a load is before its area's objects are placed.
        let mut again = World::default();
        again.now = 900.0;
        again.set_clocks(first.world_timer.0, first.world_timer.1, 10.0);
        let area = again.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut again, area);
        savegame::restore_events(&mut again, &first);
        let kept = capture(&again, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        assert!(
            kept.events
                .iter()
                .any(|e| e.target == door && e.id == paragon_core::world::destroy::DESTROY_EVENT)
        );
        let placed = again.add_as(
            Some(door),
            ObjectType::Placeable,
            "door",
            "door",
            area,
            Vec3::new(1.0, 2.0, 0.0).core(),
        );
        assert_eq!(
            paragon_core::world::destroy::due_at(&again, placed),
            Some(901.5),
            "due as far on as it was"
        );
        again.now = 902.0;
        assert!(again.next_due().is_none(), "the destroy runs no script");
        assert!(again.get(door).is_none());
    }

    /// A trap found (+0x5EC) is saved and given back by a load.
    #[test]
    fn a_detected_trap_survives_a_save() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let chest = world.add(
            ObjectType::Placeable,
            "chest",
            "chest",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        assert!(!placeable_of(&world, chest, world.get(chest).unwrap(), &|_, _| None).trap_detected);
        world.get_mut(chest).unwrap().state.insert("trap_detected", 1);
        let placeable = placeable_of(&world, chest, world.get(chest).unwrap(), &|_, _| None);
        assert!(placeable.trap_detected);

        let mut fresh = World::default();
        let area = fresh.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let chest = fresh.add_as(
            Some(chest),
            ObjectType::Placeable,
            "chest",
            "chest",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        {
            let mut f = paragon_core::scripting::functions::Functions::new(&mut fresh);
            savegame::apply_placeable(&mut f, chest, &placeable);
        }
        assert_eq!(fresh.get(chest).unwrap().state.get("trap_detected"), Some(&1));
    }

    #[test]
    fn a_placeables_lock_rank_treasure_and_maximum_health_survive_a_save() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let chest = world.add(
            ObjectType::Placeable,
            "chest",
            "chest",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        const KEPT: [(&str, i32); 6] = [
            ("trap_detection_difficulty", 30),
            ("trap_disarm_difficulty", 35),
            ("max_health", 40),
            ("rank", 2),
            ("treasure_category", 7),
            ("pick_lock_level", 25),
        ];
        let state = &mut world.get_mut(chest).unwrap().state;
        state.extend(KEPT);
        state.insert("health", 10);
        let placeable = placeable_of(&world, chest, world.get(chest).unwrap(), &|_, _| None);

        let mut fresh = World::default();
        let area = fresh.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let chest = fresh.add_as(
            Some(chest),
            ObjectType::Placeable,
            "chest",
            "chest",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        fresh.get_mut(chest).unwrap().state.insert("pick_lock_level", 10_000);
        {
            let mut f = paragon_core::scripting::functions::Functions::new(&mut fresh);
            savegame::apply_placeable(&mut f, chest, &placeable);
        }
        let state = &fresh.get(chest).unwrap().state;
        for (key, value) in KEPT {
            assert_eq!(state.get(key), Some(&value), "{key}");
        }
        assert_eq!(state.get("health"), Some(&10));
    }

    fn placed(tag: &str, at: [f32; 3]) -> crate::world::area::Placed {
        crate::world::area::Placed::from(&daolib_sys::AreaObject {
            template: String::new(),
            tag: tag.into(),
            at,
            turn: [0.0, 0.0, 0.0, 1.0],
            active: true,
            importance: 0,
            vars: Vec::new(),
            floats: Vec::new(),
            texts: Vec::new(),
            state: 0,
            rooms: (-1, -1),
            weapons_drawn: false,
            map_note: None,
            fields: Default::default(),
            reactions: Default::default(),
        })
    }

    fn audio_area() -> crate::world::area::Area {
        use crate::world::area::{Area, Trigger};
        let ring = |at: Vec3| {
            vec![
                at.truncate(),
                at.truncate() + Vec2::X * 4.0,
                at.truncate() + Vec2::Y * 4.0,
            ]
        };
        let (a, b) = (Vec3::new(10.0, 10.0, 0.0), Vec3::new(30.0, 10.0, 0.0));
        let mut region = placed("sounds_region", a.to_array());
        region.at = a;
        let mut music = placed("music_region", b.to_array());
        music.at = b;
        Area {
            tag: "tst100ar_audio".into(),
            sounds: vec![daolib_sys::AreaSound {
                tag: "amb_a".into(),
                active: true,
                ..Default::default()
            }],
            triggers: vec![
                Trigger {
                    placed: region,
                    kind: 4,
                    class: 4,
                    script: String::new(),
                    outline: ring(a),
                    geometry: Vec::new(),
                    reverb: "cave".into(),
                    sounds: vec![daolib_sys::AreaSound {
                        tag: "in_region".into(),
                        active: true,
                        ..Default::default()
                    }],
                    music: Default::default(),
                    saved_music: None,
                },
                Trigger {
                    placed: music,
                    kind: 5,
                    class: 5,
                    script: String::new(),
                    outline: ring(b),
                    geometry: Vec::new(),
                    reverb: String::new(),
                    sounds: Vec::new(),
                    music: daolib_sys::MusicRegion {
                        enter_state: 3,
                        enter_delay_ms: 500,
                        exit_state: 1,
                        exit_delay_ms: 2000,
                    },
                    saved_music: None,
                },
            ],
            ..Default::default()
        }
    }

    /// The audio host's state reaches a saved area and comes back on the area made from the save: a region's preset, its
    /// sounds and a music region's states (the loads 0x0079A9D0, 0x0079AB40, 0x0079AAA0), and an area's sound objects
    /// replace the file's when the save holds them (0x007C2BE0). A save of Paragon's from before them reads as it did.
    #[test]
    fn the_audio_regions_come_back_from_a_saved_area() {
        let mut host = bevy::ecs::world::World::new();
        host.insert_resource(crate::world::level::AreaToShow(Some(audio_area())));
        let now = AudioNow::of(&host).expect("an area is shown");
        // The script world holds the music region as a trigger, with an id.
        let mut saved = SavedArea {
            tag: "tst100ar_audio".into(),
            id: 9,
            triggers: vec![SavedTrigger {
                id: 0x7F00_0002,
                kind: "TRGR".into(),
                tag: "music_region".into(),
                position: [30.0, 10.0, 0.0],
                ..Default::default()
            }],
            ..Default::default()
        };
        // The sound objects the host made, one of them switched off by a script.
        saved.sound_objects = vec![daolib_sys::save::SavedSound {
            tag: "amb_a".into(),
            active: false,
            ..Default::default()
        }];
        now.apply(&mut saved);
        let kinds: Vec<&str> = saved.triggers.iter().map(|t| t.kind.as_str()).collect();
        assert_eq!(kinds, ["TRAM", "TRAV"]);
        let json = serde_json::to_vec(&saved).expect("json");
        let saved: SavedArea = serde_json::from_slice(&json).expect("reads");
        let mut again = audio_area();
        again.triggers.iter_mut().for_each(|t| t.reverb.clear());
        savegame::overlay_area(&mut again, &saved, 1);
        assert_eq!(again.triggers[0].reverb, "cave");
        assert_eq!(again.triggers[0].sounds.len(), 1);
        let music = again.triggers[1].saved_music.expect("the music region's states");
        assert_eq!((music.enter_state, music.exit_state, music.enter_delay_s), (3, 1, 0.5));
        assert!(!again.sounds[0].active, "the object a script switched off stays off");
    }

    /// The area's own sound object is written as its object in the script world stands: the writer 0x007C2970 writes the
    /// object's Active as a script's `ActivateSoundByTag` left it (`CCArea::ActivateSoundByTag` 0x0067C230 over the area's
    /// list) and its id, the one it was read with (`CCArea::ReadSoundList` 0x0067DA40), for the area shown and for one the
    /// list keeps in memory alike; the fields the save also holds are the audio host's.
    #[test]
    fn an_areas_sound_object_is_saved_as_its_object_in_the_script_world_stands() {
        const READ_ID: u32 = 0x7F00_0020;
        let mut script = paragon_core::world::World::default();
        let module = script.module();
        let area = script.add(
            ObjectType::Area,
            "tst100ar_audio",
            "tst100ar_audio",
            module,
            paragon_core::math::Vec3::ZERO,
        );
        let sound = paragon_core::world::area::add_sound(
            &mut script,
            area,
            paragon_core::world::area::SoundObject {
                id: Some(READ_ID),
                tag: "amb_a",
                at: paragon_core::math::Vec3::ZERO,
                turn: paragon_core::math::Quat::IDENTITY,
                active: true,
            },
        );
        // ActivateSoundByTag("amb_a", FALSE), as core keeps it on the object.
        script
            .get_mut(sound)
            .unwrap()
            .state
            .insert(paragon_core::gui::sound::SOUND_ACTIVE, 0);
        let mut host = bevy::ecs::world::World::new();
        host.insert_resource(crate::scripting::ScriptWorld(script));
        host.insert_resource(crate::world::level::AreaToShow(Some(audio_area())));
        host.insert_resource(crate::world::level::ShownArea(Some(area)));
        let kept = crate::world::area::KeptArea {
            area: audio_area(),
            outlines: Vec::new(),
            sounds: vec![sound],
            rooms_viewed: Vec::new(),
        };
        let written = |now: AudioNow| {
            let mut saved = SavedArea {
                tag: "tst100ar_audio".into(),
                whole: true,
                ..Default::default()
            };
            now.apply(&mut saved);
            saved.sound_objects
        };
        let of_kept = written(AudioNow::of_kept(&host, &kept));
        host.insert_resource(crate::world::area::KeptAreas([(area, kept)].into_iter().collect()));
        let shown = written(AudioNow::of(&host).expect("an area is shown"));
        for sounds in [shown, of_kept] {
            assert_eq!(sounds.len(), 1);
            assert_eq!((sounds[0].id, sounds[0].active), (READ_ID, false));
            assert_eq!(sounds[0].tag, "amb_a");
        }
    }

    /// A save of Paragon's from before the sound objects and regions were kept has none of the fields, and leaves the
    /// area's own: it reads, and the area shown keeps its `.are`'s sounds.
    #[test]
    fn an_old_save_without_the_audio_fields_reads_and_leaves_the_areas_sounds() {
        let mut json = serde_json::to_value(SavedArea::default()).expect("json");
        let area = json.as_object_mut().unwrap();
        area.remove("sound_objects");
        area.insert(
            "triggers".into(),
            serde_json::json!([serde_json::to_value(SavedTrigger::default()).unwrap()]),
        );
        let t = area["triggers"][0].as_object_mut().unwrap();
        for k in ["reverb", "sounds", "music"] {
            t.remove(k);
        }
        let old: SavedArea = serde_json::from_value(json).expect("an old save reads");
        assert!(old.sound_objects.is_empty() && old.triggers[0].music.is_none());
        let mut area = audio_area();
        savegame::overlay_area(&mut area, &old, 1);
        assert_eq!(area.sounds.len(), 1);
        assert!(area.sounds[0].active);
    }

    /// The sounds region (TRAV) of `audio_area` with `sounds`, saved as the area's writer lays the audio host over it.
    fn saved_sounds_region(sounds: Vec<daolib_sys::AreaSound>) -> SavedTrigger {
        let mut area = audio_area();
        area.triggers[0].sounds = sounds;
        let mut host = bevy::ecs::world::World::new();
        host.insert_resource(crate::world::level::AreaToShow(Some(area)));
        let now = AudioNow::of(&host).expect("an area is shown");
        let mut saved = SavedArea {
            tag: "tst100ar_audio".into(),
            ..Default::default()
        };
        now.apply(&mut saved);
        saved
            .triggers
            .into_iter()
            .find(|t| t.kind == "TRAV")
            .expect("the sounds region is saved")
    }

    /// `CCTriggerAudioVolume::WriteSoundListToSave` (0x00799B90) resizes the 16111 list to the region's sound count (+0x53C,
    /// 0x00799BB0) and fills entry i with the region's i-th sound object (+0x538, 0x00799BEE; the entry by the same index,
    /// 0x00799BD0): one entry for each sound, in the region's order.
    #[test]
    fn a_sounds_regions_list_holds_each_of_its_sounds_in_its_order() {
        let sound = |tag: &str| daolib_sys::AreaSound {
            tag: tag.into(),
            active: true,
            ..Default::default()
        };
        let region = saved_sounds_region(vec![sound("first"), sound("second"), sound("third")]);
        let tags: Vec<&str> = region.sounds.iter().map(|s| s.tag.as_str()).collect();
        assert_eq!(tags, ["first", "second", "third"]);
    }

    /// Each entry is the sound object as its own writer writes it (slot +0x54 on the object `GetSoundObjectById` returns,
    /// 0x00799C15, `CCSoundObject`'s 0x007C2970): every field it holds, its Active flag as it was left among them.
    #[test]
    fn each_entry_is_its_sound_object_written_whole() {
        let s = daolib_sys::AreaSound {
            id: 7,
            event: "amb/cave/drip".into(),
            tag: "drip".into(),
            at: [1.0, 2.0, 3.0],
            turn: [0.0, 0.0, 0.5, 0.5],
            active: false,
            volume: -6.0,
            pitch: 0.25,
            fade_in_ms: 100,
            fade_out_ms: 200,
            max_distance_mult: 1.5,
            cone_inside: 30.0,
            cone_outside: 90.0,
            cone_volume: -3.0,
            present: 0xF,
            priority: 4,
            occludable: true,
        };
        let region = saved_sounds_region(vec![s]);
        assert_eq!(
            region.sounds,
            [daolib_sys::save::SavedSound {
                id: 7,
                tag: "drip".into(),
                event: "amb/cave/drip".into(),
                position: [1.0, 2.0, 3.0],
                orientation: [0.0, 0.0, 0.5, 0.5],
                active: false,
                volume: -6.0,
                pitch: 0.25,
                fade_in_ms: 100,
                fade_out_ms: 200,
                max_distance_mult: 1.5,
                cone_inside: 30.0,
                cone_outside: 90.0,
                cone_volume: -3.0,
                priority: 4,
                occludable: true,
            }]
        );
    }

    /// `audio_area` with its sounds region made a reverb region (kind 3, `CCTriggerAudioReverb`) of preset `reverb`, and the
    /// area's structs as the audio host lays itself over `saved`.
    fn saved_reverb_region(reverb: &str, saved: Vec<SavedTrigger>) -> Vec<SavedTrigger> {
        let mut area = audio_area();
        let t = &mut area.triggers[0];
        t.kind = 3;
        t.class = 3;
        t.sounds.clear();
        t.reverb = reverb.into();
        t.placed.active = false;
        t.geometry = vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0]];
        let mut host = bevy::ecs::world::World::new();
        host.insert_resource(crate::world::level::AreaToShow(Some(area)));
        let now = AudioNow::of(&host).expect("an area is shown");
        let mut area = SavedArea {
            tag: "tst100ar_audio".into(),
            triggers: saved,
            ..Default::default()
        };
        now.apply(&mut area);
        area.triggers
    }

    /// `CCTriggerAudioReverb::SaveToStruct` (0x0079A450) writes the plain trigger's struct first (`CCTrigger::SaveToStruct`
    /// 0x00799E10, 0x0079A459) and then the preset (16108, 0x0079A46C): a reverb region the audio host alone holds is saved
    /// with a trigger's fields, its tag, place, orientation, Active flag and points, and its preset.
    #[test]
    fn a_reverb_region_saves_a_triggers_fields_and_its_preset() {
        let triggers = saved_reverb_region("cave", Vec::new());
        let t = triggers
            .iter()
            .find(|t| t.tag == "sounds_region")
            .expect("the reverb region is saved");
        assert_eq!(t.kind, "TRAR");
        assert_eq!(t.position, [10.0, 10.0, 0.0]);
        assert_eq!(t.orientation, [0.0, 0.0, 0.0, 1.0]);
        assert!(!t.active);
        assert_eq!(t.geometry, [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0]]);
        assert_eq!(t.reverb.as_deref(), Some("cave"));
    }

    /// The base writer's fields of a trigger the script world saved stay as they are, and the preset written after them
    /// (0x0079A465, the region's +0x510 as it is now) replaces the one an earlier save held.
    #[test]
    fn a_reverb_regions_current_preset_is_written_over_its_trigger_struct() {
        let before = SavedTrigger {
            id: 0x7F00_0001,
            kind: "TRGR".into(),
            tag: "sounds_region".into(),
            position: [10.0, 10.0, 0.0],
            event_script: "trg_region".into(),
            active: true,
            reverb: Some("cave".into()),
            ..Default::default()
        };
        let triggers = saved_reverb_region("hall", vec![before]);
        assert_eq!(triggers.len(), 1, "the region is the trigger already saved");
        let t = &triggers[0];
        assert_eq!(
            (t.id, t.event_script.as_str(), t.active),
            (0x7F00_0001, "trg_region", true)
        );
        assert_eq!(t.kind, "TRAR");
        assert_eq!(t.reverb.as_deref(), Some("hall"));
    }

    /// A sounds region's writer (`CCTriggerAudioVolume::SaveToStruct` 0x0079A600) calls the reverb region's first, so its
    /// struct carries the preset (16108) as well as its sound list (16111).
    #[test]
    fn a_sounds_region_carries_its_reverb_preset() {
        let region = saved_sounds_region(vec![daolib_sys::AreaSound {
            tag: "in_region".into(),
            ..Default::default()
        }]);
        assert_eq!(region.reverb.as_deref(), Some("cave"));
        assert_eq!(region.sounds.len(), 1);
    }

    /// `CCTriggerAudioVolume::SaveToStruct` (0x0079A600) writes the reverb region's struct first (0x0079A450 at 0x0079A609):
    /// a sounds region the audio host alone holds is saved with a trigger's fields, its tag, place, orientation and Active
    /// flag, and its preset (16108).
    #[test]
    fn a_sounds_region_saves_a_triggers_fields_and_its_preset() {
        let region = saved_sounds_region(Vec::new());
        assert_eq!(region.kind, "TRAV");
        assert_eq!(region.tag, "sounds_region");
        assert_eq!(region.position, [10.0, 10.0, 0.0]);
        assert_eq!(region.orientation, [0.0, 0.0, 0.0, 1.0]);
        assert!(region.active);
        assert_eq!(region.reverb.as_deref(), Some("cave"));
    }

    /// The preset and then the sound list (0x00799B90 at 0x0079A611) are written into the one struct (blockRef, EDI, passed
    /// to both): a sounds region the script world saved keeps its trigger fields, and the same struct gains the preset and
    /// the sounds, with no second struct made for it.
    #[test]
    fn a_sounds_regions_trigger_fields_preset_and_sounds_share_one_struct() {
        let mut area = audio_area();
        area.triggers.truncate(1);
        area.triggers[0].sounds = vec![
            daolib_sys::AreaSound {
                tag: "first".into(),
                ..Default::default()
            },
            daolib_sys::AreaSound {
                tag: "second".into(),
                ..Default::default()
            },
        ];
        let mut host = bevy::ecs::world::World::new();
        host.insert_resource(crate::world::level::AreaToShow(Some(area)));
        let now = AudioNow::of(&host).expect("an area is shown");
        let mut saved = SavedArea {
            tag: "tst100ar_audio".into(),
            triggers: vec![SavedTrigger {
                id: 0x7F00_0001,
                kind: "TRGR".into(),
                tag: "sounds_region".into(),
                position: [10.0, 10.0, 0.0],
                event_script: "trg_region".into(),
                active: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        now.apply(&mut saved);
        assert_eq!(saved.triggers.len(), 1, "one struct for the region");
        let t = &saved.triggers[0];
        assert_eq!((t.id, t.event_script.as_str()), (0x7F00_0001, "trg_region"));
        assert_eq!(t.kind, "TRAV");
        assert_eq!(t.reverb.as_deref(), Some("cave"));
        let tags: Vec<&str> = t.sounds.iter().map(|s| s.tag.as_str()).collect();
        assert_eq!(tags, ["first", "second"]);
    }

    /// A region with no sound objects resizes the list to 0 and writes nothing into it (0x00799BC9 skips the loop).
    #[test]
    fn a_sounds_region_without_sounds_saves_an_empty_list() {
        let region = saved_sounds_region(Vec::new());
        assert!(region.sounds.is_empty());
    }

    /// A world at a timer with nothing queued.
    fn event_world() -> World {
        let mut w = World::default();
        w.now = 50.0;
        w.set_clocks(450_162, 2_000_000, 0.0);
        w
    }

    /// An event with data a save would hold: `kind` from `creator` to `to`, due in 2 s, one of each array.
    fn data_event(w: &World, kind: i32, creator: u32, to: u32) -> paragon_core::scripting::events::Queued {
        let mut event = paragon_core::scripting::events::EventData::new(kind);
        event.creator = creator;
        event.target = to;
        event.ints = vec![3];
        event.floats = vec![1.0, 2.0, 3.0];
        event.objects = vec![42];
        event.strings = vec!["s".into()];
        paragon_core::scripting::events::Queued {
            at: w.now + 2.0,
            event,
            script: Some("gen00pt_test".into()),
        }
    }

    /// A script event (type 10) is written with its data (`CAIEvent::WriteToSave` 0x0079BF10: case 10 jumps to
    /// `WriteToSaveWithData` 0x0079BED0): its script record carries the event's kind, creator, target, script and arrays.
    #[test]
    fn write_to_save_0x0079bf10_a_script_event_is_written_with_its_data() {
        let mut w = event_world();
        let q = data_event(&w, 81, 7, 9);
        w.queue_restored(9, q);
        let written = events_of(&w);
        assert_eq!(written.len(), 1);
        let e = &written[0];
        assert_eq!(
            (e.id, e.target),
            (paragon_core::world::state::ai_master::SCRIPT_EVENT, 9)
        );
        let s = e.script.as_ref().expect("written with its data");
        assert_eq!(
            (s.kind, s.creator, s.target, s.script.as_str()),
            (81, 7, 9, "gen00pt_test")
        );
        assert_eq!(s.data.ints, vec![3]);
        assert_eq!(s.data.floats, vec![1.0, 2.0, 3.0]);
        assert_eq!(s.data.objects, vec![42]);
        assert_eq!(s.data.strings, vec!["s".to_owned()]);
    }

    /// An engine event 24 (0x18) takes the same case as 10 (0x0079BF22 -> 0x0079BF2E): written with its data, its floats
    /// and objects included.
    #[test]
    fn write_to_save_0x0079bf10_event_24_is_written_with_its_data() {
        let mut w = event_world();
        let q = data_event(&w, 1001, 7, 9);
        w.restore_location_event(9, q);
        let written = events_of(&w);
        assert_eq!(written.len(), 1);
        let s = written[0].script.as_ref().expect("written with its data");
        assert_eq!((s.kind, s.creator, s.target), (1001, 7, 9));
        assert_eq!(s.data.floats, vec![1.0, 2.0, 3.0]);
        assert_eq!(s.data.objects, vec![42]);
    }

    /// Every other type takes the default case (0x0079BF19 / 0x0079BF29, `WriteBaseToSave` 0x0079BE40): its base fields
    /// alone, no data record. The pending destroy (0xB) and the item's use (0x10) among them.
    #[test]
    fn write_to_save_0x0079bf10_any_other_type_is_written_without_data() {
        let mut w = event_world();
        let at = w.now + 2.0;
        assert!(w.restore_plain_event(paragon_core::world::destroy::DESTROY_EVENT, 7, 9, at));
        // 0x10: the item's use of its stack (`CCItem::EventHandler` 0x00753B10).
        assert!(w.restore_plain_event(0x10, 11, 12, at));
        let written = events_of(&w);
        assert_eq!(written.len(), 2);
        assert_eq!(
            (written[0].id, written[0].caller, written[0].target),
            (paragon_core::world::destroy::DESTROY_EVENT, 7, 9)
        );
        assert_eq!((written[1].id, written[1].caller, written[1].target), (0x10, 11, 12));
        assert!(written.iter().all(|e| e.script.is_none()), "base fields only");
    }

    /// Event 24 is written under its own id (the type at +0x14 is not changed before the write), not as a script event's 10,
    /// beside a script event that keeps 10.
    #[test]
    fn write_to_save_0x0079bf10_event_24_keeps_its_own_id() {
        let mut w = event_world();
        let script = data_event(&w, 81, 7, 9);
        w.queue_restored(9, script);
        let location = data_event(&w, 1001, 7, 9);
        w.restore_location_event(9, location);
        let ids: Vec<i32> = events_of(&w).iter().map(|e| e.id).collect();
        assert_eq!(
            ids,
            vec![
                paragon_core::world::state::ai_master::SCRIPT_EVENT,
                paragon_core::world::state::ai_master::LOCATION_EVENT
            ]
        );
    }
}
