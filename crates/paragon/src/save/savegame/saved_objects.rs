//! A saved object applied to the world: a creature, a placeable, a store, with their variables, effects and items.

use crate::save::savegame::SavedObject;
use crate::save::savegame::world_restore::RACES_TABLE;
use crate::vector::ToCore;
use bevy::prelude::*;
use daolib_sys::save::{SavedCreature, SavedEffect, SavedItem, SavedPlaceable, SavedStore, Var, VarValue};
use paragon_core::game::effects::EffectData;
use paragon_core::game::items::saved::Holding;
use paragon_core::scripting::commands::Functions;
use paragon_core::world::World;
use paragon_core::world::state::script_variables::Locals;

/// The hero's turn in the scene from its saved quaternion: about z by the angle the loaded creature faces
/// (`paragon_core::world::state::object::place::Place::loaded_facing`, degrees), made radians for Bevy's rotation.
pub fn hero_turn(q: [f32; 4]) -> Quat {
    let facing =
        paragon_core::world::state::object::place::Place::loaded_facing(paragon_core::math::Quat::from_array(q));
    Quat::from_rotation_z(paragon_core::math::angle::degrees_to_radians(facing))
}

pub(super) fn turn_of(q: [f32; 4]) -> Quat {
    Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize()
}

fn locals_of(vars: &[Var]) -> Locals {
    let mut l = Locals::default();
    set_vars(&mut l, vars);
    l
}

/// Variables set over an object's (the template's, the area's): the save's win (`Locals::read_from_save`).
pub(crate) fn set_vars(over: &mut Locals, vars: &[Var]) {
    for v in vars {
        let value = match &v.value {
            VarValue::Int(i) => paragon_core::world::state::script_variables::SavedVar::Int(*i),
            VarValue::Float(f) => paragon_core::world::state::script_variables::SavedVar::Float(*f),
            VarValue::Text(t) => paragon_core::world::state::script_variables::SavedVar::Text(t.clone()),
            VarValue::Object(o) => paragon_core::world::state::script_variables::SavedVar::Object(*o),
            VarValue::Resource(r) => paragon_core::world::state::script_variables::SavedVar::Resource(r.clone()),
        };
        over.read_from_save(&v.name, value);
    }
}

/// An effect as a save holds it, listed and not applied ([`paragon_data::saved_effects::effect`]).
pub(super) fn effect_of(e: &SavedEffect) -> EffectData {
    paragon_data::saved_effects::effect(e)
}

pub(super) fn item_of(i: &SavedItem) -> paragon_core::game::items::saved::SavedItem {
    paragon_core::game::items::saved::SavedItem {
        id: i.id,
        resref: i.template.clone(),
        tag: i.tag.clone(),
        stack: i.stack,
        droppable: i.droppable,
        damaged: i.damaged,
        irremovable: i.irremovable,
        indestructible: i.indestructible,
        stealable: i.stealable,
        plot: i.plot,
        // The save's schema declares SavegameItemMaterialType for every item (`CCItem::SaveSchema`), so the field is there
        // in every item a save holds; the shim's 0 for an absent one would be a material of 0 all the same.
        material: Some(i.material),
        ability: i.ability,
        value: i.cost,
        // The shim gives the field as 0 where the save lacks it, so a 0 is taken as absent (no presence flag crosses it).
        base_cost: (i.base_cost != 0).then_some(i.base_cost),
        subitems: i.subitems.clone(),
        locals: locals_of(&i.vars),
        props: paragon_core::game::items::ItemProps {
            properties: i.properties.clone(),
            powers: i.powers.clone(),
            property_effects: i.property_effects.clone(),
            crafting_recipe: i.crafting_recipe,
            infinite: i.infinite,
            stacking_group: i.position[1],
        },
        // The item loader's base (0x00758340 -> 0x00698ED0) reads SavegameEffectList back (0x0079F220 -> 0x00A64B10):
        // the effects made with their saved ids and put in the record (0x00A64900), not applied (#318).
        effects: i.effects.iter().map(effect_of).collect(),
        property_vfx: i.property_vfx.clone(),
        current_vfx: i.current_vfx,
        current_vfx_power: i.current_vfx_power,
        heraldry: i.heraldry,
    }
}

/// A party member's quick bars as the stats' load puts them (`paragon_core::gui::quickbar::load_quickbars`, 0x0062C3D0). A creature saved
/// without the party's data (no CPS1) has none.
pub(crate) fn restore_quickbars(world: &mut World, id: u32, c: &SavedCreature) {
    if !c.has_quickbar {
        return;
    }
    let slots: Vec<_> = c
        .quickslots
        .iter()
        .map(|q| paragon_core::gui::quickbar::SavedQuickslot {
            ability: q.ability,
            item_tag: q.item_tag.clone(),
            template: q.template.clone(),
            number: q.number,
            bar: q.bar,
        })
        .collect();
    paragon_core::gui::quickbar::load_quickbars(
        world,
        id,
        &slots,
        c.current_quickbar,
        c.quickbar_locked,
        c.auto_level_up,
    );
}

/// A creature's saved state put on its object in the script world: where it is, its states, its
/// variables, abilities, properties, effects and what it wears and carries. No event is raised
/// (the engine's restore of a saved object sends none: the events queued meanwhile are dropped).
/// A pool member's backpack is the party's, restored with the party. The stats' load is `CCCreatureStats::LoadFromStruct`'s call of
/// `CreatureProperties::Load` (CALL 0x0071EDE2), which is handed the flag `+0x7D4 == 1` (`CMP` and `SETZ` at 0x0071EDD0).
///
/// Left of `CCCreature::LoadFromStruct` (0x006BE980), for DAOLib's creature record (`dl_sv_creature`) does not carry them:
/// the ghost and statue bytes (0x4053, 0x4056), CanChangeEquipment (0x404F), ShowAsAllyOnMap (0x4055), the treasure group
/// (0x3F7E), the minimized skill and talent headers (0x4057, 0x4058) and the default sound set (0x4238); the template's
/// stand. The importance (0x3F87, +0xCF8) is kept by the spawn, from the area's saved list. The heartbeat interval (0x405B)
/// is read only outside a saved game's load (the load-mode bytes at 0x006BF4D3 and 0x006BF4DC).
pub fn apply_creature(f: &mut Functions<'_>, id: u32, c: &SavedCreature) {
    // Every field of the record is named here, so one added to it cannot be forgotten: it will not compile until it is
    // restored below or listed with its reason.
    let SavedCreature {
        plot_giver: _,
        active: _,
        position: _,
        orientation: _,
        event_script: _,
        name: _,
        immortal: _,
        plot: _,
        group: _,
        team: _,
        race: _,
        rank: _,
        time_since_death: _,
        body_bag_id: _,
        stealth: _,
        items_scaled: _,
        interactive: _,
        trackable: _,
        follower_substate: _,
        follower_locked: _,
        follower_follow: _,
        roam_radius: _,
        roam_center: _,
        has_stats: _,
        spells: _,
        talents: _,
        skills: _,
        modal_abilities: _,
        stats: _,
        heroic_stats: _,
        heroic_party_stats: _,
        appearance: _,
        equipment_set: _,
        equipment: _,
        backpack: _,
        plot_items: _,
        effects: _,
        vars: _,
        sound_set: _,
        commands: _,
        current_command: _,
        current_subactions: _,
        tactics: _,
        id: _,                      // the caller keys the object
        template: _,                // the caller makes the object from it
        tag: _,                     // the caller names the object
        follower_state: _,          // restored by the caller before this, as SetFollowerState's (0x006BEAA1)
        name_strref: _,             // not restored: the name is the template's unless the save has a text
        importance: _,              // the caller's spawn keeps it (the Placed's importance, `Profile::importance`)
        no_perm_death: _,           // with the states below (0x006BF699)
        no_perm_death_absent: _,    // read with it
        time_since_death_absent: _, // read with the corpse's clock below
        can_level_up: _,            // not restored: derived from the points (CanLevelUp 0x006ACBC0)
        controllable,               // through ForScript_SetControllable below (0x006BEEA1)
        non_party,                  // through AddNonPartyFollower below
        pool_name,                  // the area's pool it joins (SetLocation 0x006B6E0B, CCArea::AddPooledObject)
        pool_available,             // the pool reference's available byte (0x405F)
        money: _,                   // the party's purse, restored with the party
        class_ranks,                // each entry through SetClassRank (CALL 0x006BEF48 in 0x006BE980), below
        morph: _,                   // the hero's head, embedded by the caller
        portrait: _,                // the hero's portrait camera, read by the portrait screen
        quickslots: _,              // restored with the quick bars (restore_quickbars), once the backpack is back
        has_quickbar: _,            // restored with the quick bars
        current_quickbar: _,        // restored with the quick bars
        quickbar_locked: _,         // restored with the quick bars
        auto_level_up: _,           // restored with the quick bars (the party data's, LoadQuickbars 0x0062C3D0)
        module_names: _,            // kept from the file by the capture
        module_overrides: _,
        looping_animation: _, // played by the drawn creature's clips (area_contents.rs, `SavedAnimation`)
    } = c;
    let queued = f.game.world.queue_len();
    // An area's pooled creature rejoins its area's pool, in the order the area's creatures are restored (the exe's
    // SetLocation 0x006B6E0B adds it as it enters). The party's own pool is another thing.
    // LoadFromStruct 0x006BF5E0..: the name (0x405E) ensures the reference, and the byte (0x405F), where the save has one,
    // sets it (its constructor leaves it available); then SetLocation adds it to its area's pool.
    if !pool_name.is_empty()
        && !paragon_core::game::party::membership::pool(f.game.world).contains(&id)
        && let Some(area) = f.game.world.place(id).map(|o| o.area)
    {
        f.game.world.ensure_pool_ref(id, pool_name);
        if let Some(available) = *pool_available {
            f.game.world.set_pool_available(id, available);
        }
        f.game.world.add_pooled_object(area, id);
    }
    // SavegameCreatureClassRankList (16464): each class and rank (16465, 16466) handed to `ForScript_SetClassRank`
    // (0x006B6120) in the list's order, over the template's list (`CCCreature::LoadFromStruct` 0x006BE980, 0x006BEEA6 to 0x006BEF54).
    for &(class, rank) in class_ranks {
        paragon_core::world::creature::setters::set_class_rank(f.game.world, id, class, rank); // CALL 0x006BEF48
    }
    // The saved non-party byte (0x3F97) goes through AddNonPartyFollower (0x006342E0, called from CCCreature::LoadFromStruct
    // 0x006BE980 at 0x006BEB09), after the follower state: a pool member is refused, as the exe refuses it.
    if *non_party {
        paragon_core::game::party::membership::add_non_party_follower(&mut f.game, id); // CALL 0x006BEB09 in 0x006BE980
    }
    let data = f.game.tables;
    // Its saved Active, which a follower saved ACTIVE or LOCKED_ACTIVE overrides (0x006BEA6D).
    f.game.world.set_loaded_active(
        id,
        paragon_core::game::party::membership::load_from_struct_active(c.active, c.follower_state),
    );
    if let Some(at) = f.game.world.place_mut(id) {
        at.position = paragon_core::math::Vec3::from_array(c.position);
        at.load_rotation(paragon_core::math::Quat::from_array(c.orientation));
    }
    for (key, value) in [
        ("allegiance.group", c.group),
        ("allegiance.team", c.team),
        ("creature.profile.rank", c.rank),
        ("creature.identity.race", c.race),
        ("protection.plot", c.plot.into()),
        ("map_marker.plot_giver", c.plot_giver.into()),
        ("interaction.interactive", c.interactive.into()),
        ("creature.concealment.trackable", c.trackable.into()),
        ("creature.concealment.stealth_mode", c.stealth),
        ("creature.gear.active_weapon_set", c.equipment_set),
    ] {
        f.game
            .world
            .set_object_field(id, key, paragon_core::world::state::record::Value::Int(value));
    }
    // The appearance's row (`CAppearance::LoadFromStruct` 0x0074A890, the type 0x3FC1) and its gore:
    // `CAppearance::SetGore` (0x00747C40) keeps the gore between 0 and 1, and not a number is 1: the FCOM against 1.0
    // is unordered, so the JP at 0x00747C4D is taken.
    if let Some(kind) = c.appearance.kind
        && let Some(m) = f.game.world.model_state_mut(id)
    {
        m.appearance = kind;
        // Sized before the saved gender is set (`SizeFromAprBase` 0x00748A40 at 0x0074A8F7, `SetGender` at 0x0074A99A
        // below): the height is the gender's the creature had before the load, its template's.
        let data = f.game.tables();
        paragon_core::world::creature::appearance::size_from_apr_base(f.game.world, data, id);
    }
    f.game.world.set_gore(id, c.appearance.gore); // CALL 0x0074A9D1
    if f.game.world.get(id).is_some() {
        // SavegameCreatureNoPermDeath (0x4060, +0xBD8, the store at 0x006BF699), which the decay reads: stored only where
        // the save's struct has the field (`HasField` and not `IsFieldUnset`, CCCreature.cpp:13541), else the
        // template's stands.
        if !c.no_perm_death_absent {
            f.game.world.set_object_field(
                id,
                "creature.profile.no_permanent_death",
                paragon_core::world::state::record::Value::Int(c.no_perm_death.into()),
            );
        }
        // The follower's locked flag, sub-state and follow flag (SavegameFollowerLocked, -SubState, -Follow), put back after
        // `set_follower_state` has cleared them (its renewed entry): scripts read them (commands 146 and 400).
        // They go through `ForScript_SetFollowerSubState`, `ForScript_SetFollowerLocked` and `ForScript_SetFollowPartyLeader`
        // (CALL 0x00632880 at 0x006BEC1B, CALL 0x00632950 at 0x006BEC55, CALL 0x00632A20 at 0x006BEC89), after this borrow.
        // The corpse's bag (+0x790) and clock (+0xC88, TimeSinceDeath), which the decay tick goes on adding to.
        if let Some(cd) = f.game.world.creature_mut(id) {
            if let Some(bag) = c.body_bag_id {
                cd.corpse.body_bag = Some(bag);
            }
            // TimeSinceDeath (0x4061) under the same test as NoPermDeath's (CCCreature.cpp:13546).
            if !c.time_since_death_absent {
                cd.decay.dead_ms = f64::from(c.time_since_death.max(0));
            }
            // ItemsScaled (+0xCC4), as the creature's load 0x006BEDE5 restores it (DAOLib dev/ITEMS.md).
            cd.items_scaled = c.items_scaled;
            // `CAppearance::SetGender` (0x0074A890 calls it at 0x0074A99A): 1 to 3 are kept, any other gender is 1.
            if let Some(gender) = c.appearance.gender {
                cd.identity.gender = paragon_core::world::creature::appearance::set_gender(gender); // CALL 0x0074A99A
            }
        }
        if let Some(kind) = c.appearance.kind {
            // 0x0074A8FC: with the type read, the original type is the Appearance column (0x052BEA01) of the races table (table 5)
            // at the appearance's +0x54, else 0 means the type itself (`SetOriginalType`, CALL 0x0074A8F7..0x0074A931). A saved original
            // type (below) replaces it. +0x54 is the creature's race: `CCCreature::SetRacialType` (0x006A7D50) writes the stats'
            // race and `SetUnk54` together, every writer of the race goes through it (the template's Race, the save's 0x404C
            // above, SetCreatureRace), and the save's race is set before the appearance is loaded (CCCreature.cpp:13432-13436
            // before :13485).
            let race = f.game.world.creature(id).map_or(0, |cd| cd.identity.race);
            let from_race = data
                .and_then(|d| d.m2da_int(RACES_TABLE, "Appearance", race, ""))
                .filter(|&t| t != 0);
            if let Some(cd) = f.game.world.creature_mut(id) {
                cd.original_appearance = Some(from_race.unwrap_or(kind));
            }
        }
        // SavegameAppearanceOriginalType (16327), the appearance's +0x5A (the writer 0x00748E90, DAOLib
        // dev/SAVE_WRITER.md section H; read back by 0x0074A890 with the type): what SetAppearanceType(-1) goes back
        // to, so a creature saved shapechanged turns back into itself when the shape's effect is removed after a load. A saved 0
        // is not stored (`JZ` at 0x0074A965).
        if let Some(original) = c.appearance.original.filter(|&t| t != 0)
            && let Some(cd) = f.game.world.creature_mut(id)
        {
            cd.original_appearance = Some(original);
        }
        if let Some(name) = &c.name
            && let Some(o) = f.game.world.get_mut(id)
        {
            o.name.text = Some(name.clone());
        }
        if let Some(cd) = f.game.world.creature_mut(id) {
            // `CAppearance::LoadFromStruct` (0x0074A890): the decapitated byte (0x3FC5).
            cd.decapitated = c.appearance.decapitated;
            // `CAppearance::LoadFromStruct` (0x0074A890): a head-morph name the save holds (0x3FC8) is the appearance's,
            // through `SetMorphName` (0x0074AAF6); an empty one leaves the name it has (the length test at 0x0074AAC8).
            if !c.appearance.morph_name.is_empty() {
                cd.morph_name = paragon_core::animation::character::set_morph_name(&c.appearance.morph_name).to_owned();
            }
        }
        if let Some(cd) = f.game.world.creature_mut(id) {
            cd.roam_radius = c.roam_radius;
            if c.roam_radius > 0.0 {
                cd.roam = Some(paragon_core::game::commands::Location {
                    area: 0,
                    position: paragon_core::math::Vec3::from_array(c.roam_center),
                    facing: 0.0,
                    orientation: None,
                });
            }
        }
    }
    if let Some(s) = f.game.world.script_state_mut(id) {
        set_vars(&mut s.locals, &c.vars);
        if !c.event_script.is_empty() {
            s.script = c.event_script.clone();
        }
    }
    if let Some(listed) = f.game.world.effects_mut(id) {
        *listed = c.effects.iter().map(effect_of).collect();
        paragon_core::game::effects::visuals::make_loaded(listed);
    }
    // SavegameFollowerSubState (0x3F98) through `ForScript_SetFollowerSubState`: kept only where the creature's restored state
    // gave it a follower-map entry.
    paragon_core::game::party::follower_info::for_script_set_follower_sub_state(f.game.world, id, c.follower_substate); // CALL 0x00632880 at 0x006BEC1B
    // SavegameFollowerLocked (0x3F99), its byte made a bool (`SETNZ` at 0x006BEC47), through `ForScript_SetFollowerLocked`.
    paragon_core::game::party::follower_info::for_script_set_follower_locked(f.game.world, id, c.follower_locked); // CALL 0x00632950 at 0x006BEC55
    // SavegameFollowerFollow, its byte made a bool (`SETNZ` at 0x006BEC7B), through `ForScript_SetFollowPartyLeader`.
    paragon_core::game::party::follower_info::for_script_set_follow_party_leader(f.game.world, id, c.follower_follow); // CALL 0x00632A20 at 0x006BEC89
    // SavegameCreatureControllable (0x404A) through `ForScript_SetControllable` (0x006A5F40), read whether the save has the
    // field or not: one saved uncontrollable is deselected as a script's call leaves it.
    paragon_core::game::party::selection::for_script_set_controllable(f.game.world, id, *controllable); // CALL 0x006BEEA1
    // The stats' abilities and modes (`CCCreatureStats::LoadFromStruct` 0x0071EDC0): the save's load fills the list
    // IsModalAbilityActive reads (SavegameCreatureModalAbilityList, through 0x0071DA90(id, 1, 1), quiet: the caller's call
    // at 0x0071DC47 still queues the mode's blend tree, its value 0; DAOLib dev/ABILITIES.md): the upkeep effects restored
    // with the creature do not run their apply script again, so without it a follower's mode is switched on a second time.
    paragon_core::game::abilities::lists::load_from_struct(
        &mut f.game,
        id,
        &c.talents,
        &c.spells,
        &c.skills,
        &c.modal_abilities,
    );
    paragon_core::world::creature::immortal::restore_immortal(f.game.world, id, c.immortal.into());
    // SavegamePlayerSoundSet (16951) through SetSoundSet without the default (the save load 0x006BE980, 0x006BF06C to
    // 0x006BF0A9), where the record has one. SavegameDefaultSoundSet (16952, +0x988) is not carried by the save's
    // record: the default stays the template's.
    if !c.sound_set.is_empty() {
        paragon_core::world::creature::set_sound_set::set_sound_set(f.game.world, id, &c.sound_set, false);
    }
    // The three property lists through `CreatureProperties::Load` (0x00795E30, core's `world::properties::load`): the own (0x3FDE),
    // the heroic (0x3FDF) and the party-wide (0x3FE0), which it reads for the hero only, after its follower state has
    // built the set (DAOLib dev/PROPERTIES.md, dev/SAVES.md). A creature whose save has no stats keeps its template's own
    // ones (core's `stats` none: the template's Combatant flag).
    let elements = |stats: &[daolib_sys::save::Stat]| -> Vec<paragon_core::world::properties::property::SavedProperty> {
        stats
            .iter()
            .map(|s| paragon_core::world::properties::property::SavedProperty {
                index: s.property,
                base: s.base,
                modifier: s.modifier,
                current: s.current,
                regen: s.regen,
                combat_regen: s.combat_regen,
            })
            .collect()
    };
    let own = if c.has_stats { elements(&c.stats) } else { Vec::new() };
    paragon_core::world::properties::save::load(
        f.game.world,
        id,
        &own,
        &elements(&c.heroic_stats),
        &elements(&c.heroic_party_stats),
    ); // CALL 0x0071EDE2
    // The saved modifiers hold the unconditional passives and not the conditional ones; the equipment's on-equips
    // below put those on for the hands (#303).
    if c.has_stats {
        paragon_core::game::abilities::passives::properties_loaded(f.game.world, id);
        // The level-up flag (+0xB84) from the points the stats brought, as the restore's UpdateCanLevelUp does (0x006BE980).
        paragon_core::world::properties::update_can_level_up(f.game.world, id);
    }
    // A death on top and health above 0: dead through the death, as the load's `SetCurrentHealth(0, 1)` makes it.
    paragon_core::world::creature::life::die_if_saved_dead(&mut f.game, id); // 0x006BEBA9
    for item in &c.equipment {
        // `SlotItemLocation::PositionToLocation` (0x00797420): the Position's x and y truncated to the slot and the weapon set.
        let (slot, set) = paragon_core::game::items::saved::position_to_location(
            Vec2::new(item.position[0], item.position[1]).core(),
        ); // 0x00797420
        let holding = Holding::Slot { slot, set };
        let saved = item_of(item);
        paragon_core::game::items::saved::restore_item(&mut f.game, id, &saved, holding);
    }
    // Made ammunition is never saved: the equipment's adds make it again.
    paragon_core::game::items::make_ammo(&mut f.game, id);
    // `CAppearance::LoadFromStruct` (0x0074A890, reached at 0x006BF007 after the equipment's load at 0x006BEF69): the saved
    // heraldry list (0x3FC6) over what the equips wrote.
    if let Some(cd) = f.game.world.creature_mut(id) {
        let heraldry: Vec<u8> = c.appearance.heraldry.iter().map(|&h| h as u8).collect(); // GetListElementByte: one byte
        cd.slot_looks.load_from_struct(&heraldry);
    }
    if !paragon_core::game::party::membership::pool(f.game.world).contains(&id) && id != f.game.world.hero() {
        for item in c.backpack.iter().chain(&c.plot_items) {
            let saved = item_of(item);
            paragon_core::game::items::saved::restore_item(&mut f.game, id, &saved, Holding::Pack);
        }
    }
    // Its commands and, for a party member, its tactics (the creature's restore, 0x006BE980, after its stats).
    crate::save::savecommand::restore_commands(
        f.game.world,
        id,
        c.current_command.as_ref(),
        &c.commands,
        c.current_subactions.as_deref(),
    );
    if let Some(t) = &c.tactics {
        crate::save::savecommand::restore_tactics(f.game.world, id, t);
    }
    // `RestoreState` (0x006A8AC0, from `CCArea::RestoreStateOnObjects`): the player's character's items droppable, and
    // the creature's IsHostile cached (`OnGroupChanged` 0x006B8250).
    paragon_core::world::creature::restore_state::restore_state(f.game.world, id);
    f.game.world.truncate_queue(queued);
}

/// A placeable's saved struct over the object its template and its instance made: its class's load
/// (`CCPlaceable::LoadFromStruct` 0x0074FE30, core's `placeable::saved::load_from_struct`) over the struct the record was
/// read from where it was read from an original's file, else over the record by label ([`PlaceableRecord`]: Paragon's own
/// saves and the areas left in this game); its lists (effects, variables, commands, items) from the record, at their places
/// ([`PlaceableLists`]).
pub fn apply_placeable(f: &mut Functions<'_>, id: u32, p: &SavedPlaceable) {
    use paragon_core::world::objects::placeable::saved::load_from_struct;
    let queued = f.game.world.queue_len();
    let mut lists = PlaceableLists(p);
    let loaded = p.fields.as_ref().and_then(|saved| {
        paragon_data::fields::with_saved_struct(saved, |fields| {
            load_from_struct(&mut f.game, id, fields, &mut lists);
        })
    });
    if loaded.is_none() {
        load_from_struct(&mut f.game, id, &PlaceableRecord(p), &mut lists);
    }
    f.game.world.truncate_queue(queued);
}

/// A placeable's record of Paragon's own model as the PLC1 struct it stands for, by label: what the model (paragon-data's
/// read of a save) and Paragon's JSON keep of each field. A field the record keeps as absent (none) is absent here, as a
/// struct without it.
pub struct PlaceableRecord<'a>(pub &'a SavedPlaceable);

impl paragon_core::world::state::record::Source for PlaceableRecord<'_> {
    fn get(
        &self,
        label: paragon_core::world::state::record::Label,
        width: paragon_core::world::state::record::Width,
    ) -> Option<paragon_core::world::state::record::Value> {
        use paragon_core::save::labels as l;
        use paragon_core::world::state::object::TlkString;
        use paragon_core::world::state::record::{Label, Value};
        let p = self.0;
        let Label::Number(label) = label else { return None };
        let int = match label {
            l::POSITION => return Some(Value::Floats(p.position.to_vec())),
            l::ORIENTATION => return Some(Value::Floats(p.orientation.to_vec())),
            l::TEMPLATE_RES_REF => return Some(Value::Text(p.template.clone())),
            l::OBJECT_TAG => return Some(Value::Text(p.tag.clone())),
            l::OBJECT_EVENT_SCRIPT => return Some(Value::Text(p.event_script.clone())),
            l::OBJECT_INTERACTION_RADIUS => return p.interaction_radius.map(Value::Float),
            l::OBJECT_NAME => {
                return p.name_strref.map(|s| {
                    Value::Tlk(TlkString {
                        strref: Some(s as i32),
                        text: None,
                    })
                });
            }
            l::OBJECT_ID => Some(p.id as i32),
            l::AREA_PLACEABLE_STATE => Some(p.state.max(0)),
            l::AREA_PLACEABLE_USEABLE => Some(i32::from(p.useable)),
            l::OBJECT_ACTIVE => Some(i32::from(p.active)),
            l::OBJECT_IMMORTAL => Some(i32::from(p.immortal)),
            l::OBJECT_PLOT => Some(i32::from(p.plot)),
            l::OBJECT_HEALTH => Some(p.health as i32),
            l::OBJECT_MAX_HEALTH => Some(p.max_health as i32),
            l::OBJECT_TREASURE_GROUP => Some(p.treasure_group),
            l::OBJECT_RANK => Some(p.rank),
            l::TEAM_ID => Some(p.team),
            l::OBJECT_PICK_LOCK => Some(p.pick_lock),
            l::OBJECT_TRAP_DETECTED => Some(i32::from(p.trap_detected)),
            l::OBJECT_DC_DETECT_CHECK => p.detect_check,
            l::OBJECT_DC_DISARM_CHECK => p.disarm_check,
            l::IS_BODYBAG => Some(i32::from(p.body_bag)),
            l::LOOTABLE_OBJECT_ID => p.lootable_object.map(|o| o as i32),
            l::OBJECT_LOOTABLE_CREATURE_APPEARANCE_TYPE => p.lootable_appearance.map(i32::from),
            l::IS_PLOT_GIVER => Some(i32::from(p.plot_giver)),
            _ => None,
        };
        int.map(|v| Value::Int(width.narrow(i64::from(v))))
    }
}

/// A placeable's lists as its record keeps them, each loaded where its class's load reads it.
pub struct PlaceableLists<'a>(pub &'a SavedPlaceable);

impl paragon_core::world::state::object::saved::LoadLists for PlaceableLists<'_> {
    fn effects(&mut self, game: &mut paragon_core::game::Game<'_>, id: u32) {
        if let Some(listed) = game.world.effects_mut(id) {
            *listed = self.0.effects.iter().map(effect_of).collect();
        }
    }

    fn variables(&mut self, game: &mut paragon_core::game::Game<'_>, id: u32) {
        if let Some(o) = game.world.script_state_mut(id) {
            set_vars(&mut o.locals, &self.0.vars);
        }
    }

    fn commands(&mut self, game: &mut paragon_core::game::Game<'_>, id: u32) {
        let p = self.0;
        crate::save::savecommand::restore_commands(
            game.world,
            id,
            p.current_command.as_ref(),
            &p.commands,
            p.current_subactions.as_deref(),
        );
    }

    /// MaxItems (16226) read before the list with the current limit as its default and set whatever it reads, 0 and below
    /// (unlimited) included (`ListItemLocation::LoadItemList` 0x007CA990, slot 0x54 at 0x007CA9C6, no test before it); then
    /// each item, whose add tells the placeable (`ItemLocation::Add` 0x00762240, the owner told at 0x00762589), whose
    /// `OnItemAdded` (0x0074BE00) makes it interactive: the marker its class shows is given.
    fn items(&mut self, game: &mut paragon_core::game::Game<'_>, id: u32) {
        if let Some(slots) = self.0.max_items {
            game.world.set_max_slots(id, slots); // CALL 0x007CA9C6
        }
        for item in &self.0.items {
            let saved = item_of(item);
            paragon_core::game::items::saved::restore_item(game, id, &saved, Holding::Pack);
            paragon_core::game::effects::shimmer::set_object_interactive(game, id, true);
        }
    }
}

/// A store the save kept, loaded over its template: the record handed to core's store load (`Store::LoadFromAreaStruct`
/// 0x007EB7F0, the save's branch), which has the rule. False where the store has no template.
pub fn apply_store(
    f: &mut Functions<'_>,
    id: u32,
    template: Option<&paragon_core::game::store::StoreTemplate>,
    s: &SavedStore,
) -> bool {
    // Every field of the record is named here, so one added to it cannot be forgotten: it will not compile until it is
    // restored below or listed with its reason.
    let SavedStore {
        event_script,
        markup,
        markdown,
        gold,
        max_buy_price,
        will_not_buy,
        will_only_buy,
        items,
        id: _,       // the caller keys the object
        template: _, // the caller makes the object from it
        tag: _,      // the caller names the object
        position: _, // the store object is placed by its area
        max_items,
    } = s;
    let items: Vec<_> = items.iter().map(item_of).collect();
    let rows = |list: &[u32]| list.iter().map(|r| *r as i32).collect();
    let saved = paragon_core::game::store::load::SavedStore {
        event_script,
        fields: paragon_core::game::store::StoreFields {
            markup: *markup,
            markdown: *markdown,
            money: *gold,
            max_buy_price: *max_buy_price,
            will_not_buy: rows(will_not_buy),
            will_only_buy: rows(will_only_buy),
        },
        max_items: *max_items,
        items: &items,
    };
    paragon_core::game::store::load::load(
        &mut f.game,
        id,
        template,
        paragon_core::game::store::load::Source::Save(&saved),
    )
}

/// A saved creature or placeable restored onto an object just made for it.
pub fn apply_saved(f: &mut Functions<'_>, id: u32, saved: &SavedObject) {
    match saved {
        SavedObject::Creature(c) => apply_creature(f, id, c),
        SavedObject::Placeable(p) => apply_placeable(f, id, p),
        SavedObject::Trigger(t) => {
            if let Some(a) = f.game.world.activity_mut(id) {
                a.active = t.active;
            }
            if let Some(o) = f.game.world.script_state_mut(id) {
                set_vars(&mut o.locals, &t.vars);
                // Its event script, where the save kept one: the common read `CCObject::LoadFromStruct` 0x00698ED0 reads
                // 16221 (0x3f5d) and sets it over the template's only past 0x00699177 `CMP dword ptr [ESP + 0x48],0x0; JZ
                // 0x006991b0` (an empty one is left) and 0x0069919B `JZ 0x006991b0` (one equal to the script it has, +0x26C, is left).
                if !t.event_script.is_empty() {
                    o.script = t.event_script.clone();
                }
            }
            crate::save::savecommand::restore_commands(
                f.game.world,
                id,
                t.current_command.as_ref(),
                &t.commands,
                t.current_subactions.as_deref(),
            );
        }
        SavedObject::Waypoint(w) => {
            if let Some(a) = f.game.world.activity_mut(id) {
                a.active = w.active;
            }
            crate::ui::fog::set_map_note(f.game.world.waypoint_mut(id), w.map_note);
        }
        SavedObject::Store(s) => {
            let template = f.game.tables.and_then(|d| d.store_template(&s.template));
            apply_store(f, id, template.as_ref(), s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::savegame::tests_support::saved_effect;
    use daolib_sys::save::SavedWaypoint;
    use paragon_core::world::state::object::ObjectType;

    /// abi_base's row 200203 as an item ability (AbilityType 4).
    struct ItemAbility;
    impl paragon_core::world::game::Data for ItemAbility {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == 1 && row == 200203).then_some(if column.eq_ignore_ascii_case("AbilityType") {
                4
            } else {
                0
            })
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// The quick bars come back as the stats' load puts them (0x0062C3D0, #196): each list its bar, each slot at its
    /// number, the bar shown and the lock; an item slot whose item is not held is kept with its copies and no item, greyed
    /// with 244342 (DAOLib dev/GUI.md, "The quickbar: ... a slot's item"), and written back with them; a creature saved
    /// without the party's data has none.
    /// ItemsScaled (+0xCC4) comes back with the creature, as the engine's load 0x006BEDE5 restores it, so a later
    /// ScaleEquippedItems at level 0 leaves its items alone.
    #[test]
    fn items_scaled_comes_back() {
        let mut world = World::default();
        let id = world.add(
            ObjectType::Creature,
            "c",
            "c",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        for scaled in [true, false] {
            let saved = SavedCreature {
                items_scaled: scaled,
                ..Default::default()
            };
            apply_creature(
                &mut paragon_core::scripting::delivery::functions(&mut world),
                id,
                &saved,
            );
            assert_eq!(world.creature(id).unwrap().items_scaled, scaled);
        }
    }

    /// A saved waypoint made and loaded as the area's load does it: `add_waypoint`, its note set, then its record applied
    /// (`CCWayPoint::Load` 0x007C4520 from `CCArea::ReadWaypointList` 0x0067DE40).
    fn waypoint_loaded(saved: SavedWaypoint) -> (World, u32) {
        let mut world = World::default();
        let module = world.module();
        let area = world.add(ObjectType::Area, "area", "area", module, paragon_core::math::Vec3::ZERO);
        let id = paragon_core::world::area::add_waypoint(
            &mut world,
            area,
            Some(saved.id),
            &saved.tag,
            "",
            paragon_core::math::Vec3::from_array(saved.position),
            saved.active,
            paragon_core::math::Quat::IDENTITY,
        );
        crate::ui::fog::set_map_note(world.waypoint_mut(id), saved.map_note);
        apply_saved(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &SavedObject::Waypoint(saved),
        );
        (world, id)
    }

    fn note(enabled: bool) -> daolib_sys::MapNote {
        daolib_sys::MapNote {
            enabled,
            kind: 4,
            text: 1234,
        }
    }

    /// `CCWayPoint::Load` (0x007C4520): HasMapNote (0x4146) set, the note's enabled byte (0x4147), its type (0x4149) and its
    /// text (0x414A) are the waypoint's.
    #[test]
    fn load_0x007c4520_a_saved_map_note_is_the_waypoints() {
        let (world, id) = waypoint_loaded(SavedWaypoint {
            id: 300,
            tag: "wp".into(),
            active: true,
            map_note: Some(note(true)),
            ..Default::default()
        });
        let n = &world.waypoint(id).unwrap().map_note;
        assert_eq!((n.has, n.enabled, n.kind, n.text), (true, true, 4, Some(1234)));
    }

    /// 0x007C46FD `MOVZX EDX, AL` stored at 0x007C470C: a note saved disabled is loaded disabled.
    #[test]
    fn load_0x007c4520_a_note_saved_disabled_stays_disabled() {
        let (world, id) = waypoint_loaded(SavedWaypoint {
            id: 300,
            tag: "wp".into(),
            map_note: Some(note(false)),
            ..Default::default()
        });
        let n = &world.waypoint(id).unwrap().map_note;
        assert_eq!((n.has, n.enabled), (true, false));
        assert_eq!(crate::ui::fog::map_note_of(world.waypoint(id)), Some(note(false)));
    }

    /// 0x007C46E1 `JZ 0x007c483a`: HasMapNote zero is no note, the rest unread.
    #[test]
    fn load_0x007c4520_no_map_note_leaves_none() {
        let (world, id) = waypoint_loaded(SavedWaypoint {
            id: 300,
            tag: "wp".into(),
            map_note: None,
            ..Default::default()
        });
        assert_eq!(crate::ui::fog::map_note_of(world.waypoint(id)), None);
        assert_eq!(
            world.waypoint(id).unwrap().map_note,
            paragon_core::world::objects::waypoint::MapNote::default(),
            "the note as made: none, the rest unread"
        );
    }

    /// SaveToStruct (0x007C3C30) writes +0x440, +0x444, +0x448 and the text, Load reads them back: a note a script disabled
    /// comes back disabled after a save and a load.
    #[test]
    fn load_0x007c4520_a_note_comes_back_as_it_was_left() {
        let (mut world, id) = waypoint_loaded(SavedWaypoint {
            id: 300,
            tag: "wp".into(),
            map_note: Some(note(true)),
            ..Default::default()
        });
        // SetMapPinState's change of the enabled flag (+0x444).
        world.waypoint_mut(id).unwrap().map_note.enabled = false;
        let kept = crate::ui::fog::map_note_of(world.waypoint(id));
        assert_eq!(kept, Some(note(false)));
        let (world, id) = waypoint_loaded(SavedWaypoint {
            id: 300,
            tag: "wp".into(),
            map_note: kept,
            ..Default::default()
        });
        assert_eq!(crate::ui::fog::map_note_of(world.waypoint(id)), Some(note(false)));
    }

    /// SetNamedSlot (0x00602650 at 0x007C4859), with a note or without: the loaded waypoint is found by its tag.
    #[test]
    fn load_0x007c4520_the_waypoint_is_found_by_its_tag() {
        for map_note in [None, Some(note(true))] {
            let (world, id) = waypoint_loaded(SavedWaypoint {
                id: 300,
                tag: "wp_dest".into(),
                map_note,
                ..Default::default()
            });
            assert_eq!(world.by_tag("wp_dest", 0), Some(id));
        }
    }

    /// A world with one active placeable in the module, the object a save's placeable record is restored onto.
    fn placeable_in_world() -> (World, u32) {
        let mut world = World::default();
        let module = world.module();
        let id = world.add(ObjectType::Placeable, "p", "p", module, paragon_core::math::Vec3::ZERO);
        world.activity_mut(id).unwrap().active = true;
        (world, id)
    }

    /// The placeable `saved` is restored onto, with the record's Active set as the world's placeable is.
    fn placeable_loaded(saved: SavedPlaceable) -> (World, u32) {
        let (mut world, id) = placeable_in_world();
        let saved = SavedPlaceable { active: true, ..saved };
        apply_placeable(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        (world, id)
    }

    fn state_of(world: &World, id: u32, key: &str) -> Option<i32> {
        world.object_field(id, key).and_then(|v| v.word())
    }

    /// `CCPlaceable::LoadFromStruct` (0x0074FE30): a set body-bag flag (0x40D9) goes through `SetIsBodyBag(1)` (0x0074FF15),
    /// so the bag is flagged and hidden at once.
    #[test]
    fn load_from_struct_0x0074fe30_a_saved_body_bag_is_flagged_and_hidden() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            body_bag: true,
            ..Default::default()
        });
        assert_eq!(
            state_of(&world, id, paragon_core::world::objects::placeables::IS_BODY_BAG),
            Some(1)
        );
        assert!(!paragon_core::world::objects::scene::drawn(&world, id));
        assert_eq!(paragon_core::world::objects::scene::scene_alpha(&world, id), 0.0);
    }

    /// 0x0074FF0F `MOVZX EDX, AL` then the call with no test: a clear flag goes through `SetIsBodyBag(0)` too, the flag 0 and
    /// the placeable shown at once, a bag hidden before the load included.
    #[test]
    fn load_from_struct_0x0074fe30_a_clear_body_bag_flag_shows_the_placeable() {
        let (mut world, id) = placeable_in_world();
        paragon_core::world::objects::placeables::set_is_body_bag(&mut world, id, 1);
        let saved = SavedPlaceable {
            active: true,
            body_bag: false,
            ..Default::default()
        };
        apply_placeable(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        assert_eq!(
            state_of(&world, id, paragon_core::world::objects::placeables::IS_BODY_BAG),
            Some(0)
        );
        assert!(paragon_core::world::objects::scene::drawn(&world, id));
        assert_eq!(paragon_core::world::objects::scene::scene_alpha(&world, id), 1.0);
    }

    /// 0x0074FE62: the saved state (0x3EE4) is stored as the current state (+0x658), not set through SetPlaceableState: no
    /// transition is begun.
    #[test]
    fn load_from_struct_0x0074fe30_the_state_is_stored_without_a_transition() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            state: 2,
            ..Default::default()
        });
        let placeable = world.placeable(id).unwrap();
        assert_eq!(placeable.state(), 2);
        assert!(!placeable.transition_playing());
    }

    /// SetMaxHealth (slot 0x12C) with 0x3F7C and SetCurrentHealth (slot 0x124) with 0x3F7B: the saved maximum and health.
    #[test]
    fn load_from_struct_0x0074fe30_the_saved_health_and_maximum_come_back() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            health: 20.0,
            max_health: 50.0,
            ..Default::default()
        });
        assert_eq!(state_of(&world, id, "placeable.durability.health"), Some(20));
        assert_eq!(state_of(&world, id, "placeable.durability.max_health"), Some(50));
    }

    /// SetObjectInteractive with 0x3EE6 (0x0074FEEB) comes after SetCurrentHealth: a saved health of 0 on an empty placeable
    /// does not leave it not interactive where the save says it is useable, and a not-useable one stays so.
    #[test]
    fn load_from_struct_0x0074fe30_interactive_is_the_saved_useable_after_the_health() {
        for useable in [true, false] {
            let (world, id) = placeable_loaded(SavedPlaceable {
                health: 0.0,
                useable,
                ..Default::default()
            });
            assert_eq!(
                state_of(&world, id, "interaction.interactive"),
                Some(useable.into()),
                "useable {useable}"
            );
        }
    }

    /// The interactive byte (+0x42C) is taken before the item list's load (0x0075008B) and put back after it (0x007500AD):
    /// a placeable saved as not usable stays so though its items are added.
    #[test]
    fn load_from_struct_0x0074fe30_the_items_leave_the_interactive_flag_as_saved() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            useable: false,
            items: vec![SavedItem {
                template: "x".into(),
                stack: 1,
                ..Default::default()
            }],
            ..Default::default()
        });
        assert_eq!(world.holdings(id).unwrap().inventory.len(), 1);
        assert_eq!(state_of(&world, id, "interaction.interactive"), Some(0));
    }

    /// 0x0074FF30: the lootable object (0x40DA, +0x664) is read whatever the body-bag flag: a placeable not flagged keeps it.
    #[test]
    fn load_from_struct_0x0074fe30_the_lootable_object_is_kept_without_the_flag() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            body_bag: false,
            lootable_object: Some(7),
            ..Default::default()
        });
        assert_eq!(state_of(&world, id, "placeable.container.lootable_object"), Some(7));
    }

    /// Rank (0x3F7D), PickLock (0x3F82) and TreasureCategory (0x3F7E) replace the template's.
    #[test]
    fn load_from_struct_0x0074fe30_rank_lock_and_treasure_are_the_saves() {
        let (mut world, id) = placeable_in_world();
        if let Some(h) = world.placeable_mut(id) {
            h.lock.pick_lock = 10;
        }
        let saved = SavedPlaceable {
            active: true,
            rank: 3,
            pick_lock: 40,
            treasure_group: 6,
            ..Default::default()
        };
        apply_placeable(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        assert_eq!(state_of(&world, id, "placeable.container.treasure_rank"), Some(3));
        assert_eq!(state_of(&world, id, "placeable.lock.pick_lock"), Some(40));
        assert_eq!(state_of(&world, id, "placeable.container.treasure_category"), Some(6));
    }

    /// 0x0074FFCD: the lootable creature appearance (0x3F81, +0x668) is kept as saved.
    #[test]
    fn load_from_struct_0x0074fe30_the_lootable_appearance_is_kept() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            lootable_appearance: Some(3),
            ..Default::default()
        });
        assert_eq!(
            state_of(&world, id, paragon_core::world::doors::BODY_BAG_APPEARANCE),
            Some(3)
        );
    }

    /// SetPlotGiver (slot 0x188) with 0x4047, non-zero as 1 (0x00750005 SETNZ).
    #[test]
    fn load_from_struct_0x0074fe30_the_plot_giver_flag_comes_back() {
        for giver in [true, false] {
            let (world, id) = placeable_loaded(SavedPlaceable {
                plot_giver: giver,
                ..Default::default()
            });
            assert_eq!(state_of(&world, id, "map_marker.plot_giver"), Some(giver.into()));
        }
    }

    /// 0x0075003B: the trap-detected flag (0x3F83, +0x5EC) is the saved byte.
    #[test]
    fn load_from_struct_0x0074fe30_the_trap_detected_flag_comes_back() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            trap_detected: true,
            ..Default::default()
        });
        assert_eq!(world.placeable(id).unwrap().trap_detected(), 1);
    }

    /// HasField at 0x00750048 and 0x0075006D: the trap's detection (0x3F84) and disarm (0x3F85) difficulties are replaced
    /// only where the record has them; otherwise the template's stay.
    #[test]
    fn load_from_struct_0x0074fe30_trap_difficulties_only_where_saved() {
        let (mut world, id) = placeable_in_world();
        if let Some(h) = world.placeable_mut(id) {
            h.trap.checks.detection = 5;
        }
        if let Some(h) = world.placeable_mut(id) {
            h.trap.checks.disarm = 6;
        }
        let saved = SavedPlaceable {
            active: true,
            detect_check: Some(9),
            disarm_check: None,
            ..Default::default()
        };
        apply_placeable(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        assert_eq!(state_of(&world, id, "placeable.trap.checks.detection"), Some(9));
        assert_eq!(state_of(&world, id, "placeable.trap.checks.disarm"), Some(6));
    }

    /// The item list (0x3F5F, the item location's load at 0x007500AB) puts the saved items in the placeable, in order.
    #[test]
    fn load_from_struct_0x0074fe30_the_saved_items_are_held() {
        let item = |id: u32| SavedItem {
            id,
            template: "x".into(),
            stack: 1,
            ..Default::default()
        };
        let (world, id) = placeable_loaded(SavedPlaceable {
            useable: true,
            items: vec![item(500), item(501)],
            ..Default::default()
        });
        assert_eq!(world.holdings(id).unwrap().inventory, vec![500, 501]);
    }

    /// 0x0074FE50: a record loaded sets the first-entry flag (+0x6D0) to 1, so the placeable's entry into its area sends no
    /// SPAWN (the area's loader marks it, `World::mark_spawned`); with no record (0x0074FE3B, the flag 0 at 0x007500BF) the
    /// first entry sends one.
    #[test]
    fn load_from_struct_0x0074fe30_a_loaded_placeable_sends_no_spawn_and_a_fresh_one_does() {
        let (mut world, id) = placeable_loaded(SavedPlaceable::default());
        world.mark_spawned(id);
        let queued = world.queue_len();
        world.add_to_area(id);
        assert_eq!(world.queue_len(), queued, "loaded: no SPAWN");
        let (mut world, fresh) = placeable_in_world();
        world.script_state_mut(fresh).unwrap().disabled_events.clear();
        let queued = world.queue_len();
        world.add_to_area(fresh);
        assert_eq!(world.queue_len(), queued + 1, "no record: its SPAWN");
    }

    /// SetMaxHealth (slot 0x12C, 0x00750F70) leaves the current health, and SetCurrentHealth (0x0074E8E0) stores the saved one
    /// with no clamp: a saved health above the saved maximum is kept.
    #[test]
    fn load_from_struct_0x0074fe30_the_saved_health_is_not_clamped_to_the_maximum() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            health: 30.0,
            max_health: 10.0,
            useable: true,
            ..Default::default()
        });
        assert_eq!(state_of(&world, id, "placeable.durability.health"), Some(30));
        assert_eq!(state_of(&world, id, "placeable.durability.max_health"), Some(10));
    }

    /// SetCurrentHealth (slot 0x124, 0x0074E8E0) with a saved 0: a type removed when dead has its shapes take Items alone; a
    /// type that stays keeps them; a saved health above 0 keeps them for either type. (Its walk patch at the same health is
    /// `ApplyWalkPatch`'s, asked in core's `world/objects/walk_patch.rs`.)
    #[test]
    fn load_from_struct_0x0074fe30_a_saved_dead_placeable_of_a_removed_type_has_no_collision() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            health: 0.0,
            useable: true,
            ..Default::default()
        });
        let activity = world.activity(id).unwrap();
        assert_eq!(
            paragon_core::world::objects::placeables::placeable_shapes(
                world.placeable(id),
                activity,
                false,
                false,
                || true
            ),
            paragon_core::world::objects::placeables::Shapes::Dead
        );
        assert_eq!(
            paragon_core::world::objects::placeables::placeable_shapes(
                world.placeable(id),
                activity,
                false,
                false,
                || false
            ),
            paragon_core::world::objects::placeables::Shapes::Own
        );
        let (world, id) = placeable_loaded(SavedPlaceable {
            health: 5.0,
            useable: true,
            ..Default::default()
        });
        let activity = world.activity(id).unwrap();
        assert_eq!(
            paragon_core::world::objects::placeables::placeable_shapes(
                world.placeable(id),
                activity,
                false,
                false,
                || true
            ),
            paragon_core::world::objects::placeables::Shapes::Own
        );
    }

    /// HasField at 0x0074FFB1: with no corpse appearance in the record (0x3F81), the one the placeable had stays.
    #[test]
    fn load_from_struct_0x0074fe30_no_saved_lootable_appearance_keeps_the_one_it_had() {
        let (mut world, id) = placeable_in_world();
        if let Some(h) = world.placeable_mut(id) {
            h.container.body_bag_appearance = 4;
        }
        let saved = SavedPlaceable {
            active: true,
            lootable_appearance: None,
            ..Default::default()
        };
        apply_placeable(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        assert_eq!(
            state_of(&world, id, paragon_core::world::doors::BODY_BAG_APPEARANCE),
            Some(4)
        );
    }

    /// 0x0074FF3C: with no lootable object in the record, the corpse link the placeable had stays.
    #[test]
    fn load_from_struct_0x0074fe30_no_saved_lootable_object_keeps_the_link() {
        let (mut world, id) = placeable_in_world();
        if let Some(h) = world.placeable_mut(id) {
            h.container.lootable_object = Some(9_u32);
        }
        let saved = SavedPlaceable {
            active: true,
            lootable_object: None,
            ..Default::default()
        };
        apply_placeable(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        assert_eq!(state_of(&world, id, "placeable.container.lootable_object"), Some(9));
    }

    /// 0x0075003B stores the byte as +0x5EC with no `ForScript_SetTrapDetected` (0x0074FBD0): a trap saved undetected is
    /// undetected after the load though the template's was detected.
    #[test]
    fn load_from_struct_0x0074fe30_a_saved_undetected_trap_is_undetected() {
        let (mut world, id) = placeable_in_world();
        world.placeable_mut(id).unwrap().load_trap_detected(1);
        let saved = SavedPlaceable {
            active: true,
            trap_detected: false,
            ..Default::default()
        };
        apply_placeable(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        assert_eq!(world.placeable(id).unwrap().trap_detected(), 0);
    }

    /// SetIsBodyBag (0x0074FF15) after SetObjectInteractive (0x0074FEEB): a body bag saved usable is flagged, hidden and
    /// still usable.
    #[test]
    fn load_from_struct_0x0074fe30_a_usable_body_bag_stays_usable() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            body_bag: true,
            useable: true,
            ..Default::default()
        });
        assert_eq!(
            state_of(&world, id, paragon_core::world::objects::placeables::IS_BODY_BAG),
            Some(1)
        );
        assert_eq!(state_of(&world, id, "interaction.interactive"), Some(1));
    }

    /// When a saved placeable is loaded, its interaction radius shall be the struct's where the struct has the field, and
    /// the one it had where it has none. [CCObject::LoadFromStruct 0x00698ED0: HasField 0x3F86, GetFloat]
    #[test]
    fn a_loaded_placeables_interaction_radius_is_the_saves() {
        for (saved, after) in [(Some(2.5), 2.5), (None, 1.0)] {
            let (mut world, id) = placeable_in_world();
            world.place_mut(id).unwrap().interaction_radius = 1.0;
            let record = SavedPlaceable {
                active: true,
                interaction_radius: saved,
                ..Default::default()
            };
            apply_placeable(
                &mut paragon_core::scripting::delivery::functions(&mut world),
                id,
                &record,
            );
            assert_eq!(world.place(id).unwrap().interaction_radius, after, "saved {saved:?}");
        }
    }

    /// When a saved placeable is loaded not useable, the load shall make it not interactive and take away the interactive
    /// marker it held. [CCPlaceable::LoadFromStruct 0x0074FE30: SetObjectInteractive 0x0069BA70 at 0x0074FEEB;
    /// RemoveInnateType2Effects 0x0069B830]
    #[test]
    fn a_placeable_loaded_not_useable_loses_its_marker() {
        /// The saved marker: an innate effect of the marker's type (2).
        const MARKER_TYPE: i32 = 2;
        let marker = daolib_sys::save::SavedEffect {
            kind: MARKER_TYPE,
            duration_type: paragon_core::game::effects::DURATION_INNATE,
            ..saved_effect()
        };
        let (world, id) = placeable_loaded(SavedPlaceable {
            useable: false,
            effects: vec![marker],
            ..Default::default()
        });
        assert!(!world.standing(id).unwrap().interaction.interactive);
        assert!(
            !world.effects(id).unwrap().valid().any(|e| e.kind == MARKER_TYPE),
            "the marker is taken away"
        );
    }

    /// When a saved placeable is loaded, its body bag's appearance shall be the struct's where the struct has the field, 0
    /// included. [CCPlaceable::LoadFromStruct 0x0074FE30: HasField 0x3F81 at 0x0074FFB1, stored at 0x0074FFCD]
    #[test]
    fn a_loaded_placeables_body_bag_appearance_of_0_is_stored() {
        let (mut world, id) = placeable_in_world();
        if let Some(h) = world.placeable_mut(id) {
            h.container.body_bag_appearance = 4;
        }
        let saved = SavedPlaceable {
            active: true,
            lootable_appearance: Some(0),
            ..Default::default()
        };
        apply_placeable(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        assert_eq!(
            state_of(&world, id, paragon_core::world::doors::BODY_BAG_APPEARANCE),
            Some(0)
        );
    }

    /// A world with an area and one creature in it, the object a save's creature record is restored onto.
    fn creature_in_area() -> (World, u32, u32) {
        let mut world = World::default();
        let module = world.module();
        let area = world.add(ObjectType::Area, "area", "area", module, paragon_core::math::Vec3::ZERO);
        let id = world.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO);
        (world, id, area)
    }

    /// `CCCreature::LoadFromStruct` (0x006BE980) runs the common object read first (CALL 0x00698ED0 at 0x006BE9FB): the
    /// creature comes back where it was saved, with its saved Plot, team and variables.
    #[test]
    fn load_from_struct_0x006be980_reads_the_common_fields_first() {
        let (mut world, id, _) = creature_in_area();
        let saved = SavedCreature {
            position: [1.0, 2.0, 3.0],
            plot: true,
            team: 5,
            vars: vec![Var {
                name: "SAVED".into(),
                value: VarValue::Int(4),
            }],
            ..Default::default()
        };
        apply_creature(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        let place = world.place(id).unwrap();
        assert_eq!(place.position, paragon_core::math::Vec3::new(1.0, 2.0, 3.0));
        let standing = world.standing(id).unwrap();
        assert_eq!((standing.protection.plot, standing.allegiance.team), (true, 5));
        assert_eq!(world.script_state(id).unwrap().locals.ints.get("SAVED"), Some(&4));
    }

    /// 0x006BEA6D: a creature saved ACTIVE (1) or LOCKED_ACTIVE (7) comes back active though saved inactive; saved
    /// AVAILABLE (2), or with no state (0), it keeps the Active it was saved with.
    #[test]
    fn load_from_struct_0x006be980_an_active_follower_comes_back_active() {
        for (state, active) in [(1, true), (7, true), (2, false), (0, false)] {
            let (mut world, id, _) = creature_in_area();
            let saved = SavedCreature {
                active: false,
                follower_state: state,
                ..Default::default()
            };
            apply_creature(
                &mut paragon_core::scripting::delivery::functions(&mut world),
                id,
                &saved,
            );
            assert_eq!(world.activity(id).unwrap().active, active, "state {state}");
        }
        let (mut world, id, _) = creature_in_area();
        let saved = SavedCreature {
            active: true,
            ..Default::default()
        };
        apply_creature(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        assert!(world.activity(id).unwrap().active, "a saved Active stays");
    }

    /// 0x006BEB09: a set non-party byte (0x3F97) makes the creature a non-party follower (AddNonPartyFollower).
    #[test]
    fn load_from_struct_0x006be980_a_non_party_byte_lists_the_creature() {
        let (mut world, id, _) = creature_in_area();
        let saved = SavedCreature {
            active: true,
            non_party: true,
            ..Default::default()
        };
        apply_creature(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        assert!(paragon_core::game::party::membership::is_non_party_follower(&world, id));
    }

    /// 0x006BEEF3 to 0x006BEF54: each saved class and rank goes through SetClassRank in the list's order, so a later 0 takes
    /// out the class an earlier entry gave.
    #[test]
    fn load_from_struct_0x006be980_class_ranks_go_through_set_class_rank_in_order() {
        let (mut world, id, _) = creature_in_area();
        let saved = SavedCreature {
            class_ranks: vec![(1, 3), (2, 4), (1, 0)],
            ..Default::default()
        };
        apply_creature(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        assert_eq!(world.creature(id).unwrap().class_ranks, [(2, 4)]);
    }

    /// 0x006BF60E and 0x006BF644: a saved pool name makes the creature's pool reference, and the saved available byte sets it.
    #[test]
    fn load_from_struct_0x006be980_a_pool_name_makes_the_reference_and_its_byte_sets_it() {
        let (mut world, id, _) = creature_in_area();
        let saved = SavedCreature {
            pool_name: "pool_a".into(),
            pool_available: Some(false),
            ..Default::default()
        };
        apply_creature(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        let pool = world.creature(id).unwrap().pool.as_ref().expect("a pool reference");
        assert_eq!(pool.name, "pool_a");
        assert!(!world.get_pool_available(id));
    }

    /// 0x006BEDE5 and 0x006BF6D8: ItemsScaled (+0xCC4) and TimeSinceDeath (+0xC88) come back as saved.
    #[test]
    fn load_from_struct_0x006be980_items_scaled_and_time_since_death_come_back() {
        let (mut world, id, _) = creature_in_area();
        let saved = SavedCreature {
            items_scaled: true,
            time_since_death: 1500,
            ..Default::default()
        };
        apply_creature(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        assert!(world.creature(id).unwrap().items_scaled);
        assert_eq!(world.creature(id).unwrap().decay.dead_ms, 1500.0);
    }

    /// 0x006BF0A9: SavegamePlayerSoundSet goes through SetSoundSet without the default flag: the set is the saved one, and the
    /// default stays the template's.
    #[test]
    fn load_from_struct_0x006be980_the_saved_sound_set_is_set_without_the_default() {
        let (mut world, id, _) = creature_in_area();
        paragon_core::world::creature::set_sound_set::load_sound_set(&mut world, id, "template_set");
        let saved = SavedCreature {
            sound_set: "saved_set".into(),
            ..Default::default()
        };
        apply_creature(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        assert_eq!(
            paragon_core::world::creature::set_sound_set::sound_set(&world, id),
            "saved_set"
        );
        assert_eq!(world.creature(id).unwrap().voice.default_sound_set, "template_set");
    }

    /// 0x006BEB97 then 0x006BEB9E: the saved stats are loaded, then UpdateCanLevelUp runs over them: saved attribute points
    /// (property 34) leave the creature able to level up.
    #[test]
    fn load_from_struct_0x006be980_the_stats_load_then_update_can_level_up() {
        let (mut world, id, _) = creature_in_area();
        let saved = SavedCreature {
            has_stats: true,
            stats: vec![daolib_sys::save::Stat {
                property: 34,
                base: 2.0,
                ..Default::default()
            }],
            ..Default::default()
        };
        apply_creature(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        assert!(world.interface().can_level_up.contains(&id));
    }

    /// 0x006BEE41 and 0x006BEE79: the saved racial type and Interactive are the creature's after the load.
    #[test]
    fn load_from_struct_0x006be980_race_and_interactive_come_back() {
        let (mut world, id, _) = creature_in_area();
        let saved = SavedCreature {
            race: 3,
            interactive: true,
            ..Default::default()
        };
        apply_creature(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        assert_eq!(
            (
                world.creature(id).unwrap().identity.race,
                world.standing(id).unwrap().interaction.interactive
            ),
            (3, true)
        );
    }

    /// 0x006BEBA9 to 0x006BEBCF: with a death effect among the restored effects and health above 0, SetCurrentHealth(0)
    /// runs: the creature comes back dead. Without one it lives.
    #[test]
    fn load_from_struct_0x006be980_a_death_effect_leaves_the_creature_dead() {
        let (mut world, id, _) = creature_in_area();
        apply_creature(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &SavedCreature::default(),
        );
        assert!(!world.creature_dead(id));
        let saved = SavedCreature {
            effects: vec![SavedEffect {
                duration_type: paragon_core::game::effects::DURATION_DEATH,
                ..Default::default()
            }],
            ..Default::default()
        };
        apply_creature(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        assert!(world.creature_dead(id));
    }

    /// 0x006BEC1B, 0x006BEC55 and 0x006BEC89: the saved sub-state, locked flag and follow-leader flag are the follower's, a
    /// creature its restored follower state (0x006BEAA1) put in the pool, whose follower-map entry ForScript_SetFollowerSubState
    /// (0x00632880) writes.
    #[test]
    fn load_from_struct_0x006be980_the_follower_sub_state_locked_and_follow_come_back() {
        let (mut world, id, _) = creature_in_area();
        paragon_core::game::party::membership::set_follower_state(&mut world, id, 2); // AVAILABLE, as the caller restores it first
        let saved = SavedCreature {
            follower_substate: 4,
            follower_locked: true,
            follower_follow: false, // a fresh entry's is 1 (0x0063A0D5): the saved 0 is what shows the write
            ..Default::default()
        };
        apply_creature(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        let r = paragon_core::game::party::follower_info::record(&world, id).unwrap();
        assert_eq!((r.sub_state, r.locked, r.follows_leader), (4, true, false));
    }

    /// 0x006BEC1B, 0x006BEC55 and 0x006BEC89: a creature outside the pool has no follower-map entry, so
    /// ForScript_SetFollowerSubState (0x00632880), ForScript_SetFollowerLocked (0x00632950) and ForScript_SetFollowPartyLeader
    /// (0x00632A20) keep none of its saved sub-state, locked flag and follow flag (0x006328C3, 0x00632993, 0x00632A63).
    #[test]
    fn load_from_struct_0x006be980_a_creature_outside_the_pool_keeps_no_sub_state() {
        let (mut world, id, _) = creature_in_area();
        let saved = SavedCreature {
            follower_substate: 4,
            follower_locked: true,
            follower_follow: false,
            ..Default::default()
        };
        apply_creature(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        assert_eq!(paragon_core::game::party::follower_info::record(&world, id), None);
    }

    /// 0x006BEEA1: the saved Controllable byte goes through ForScript_SetControllable (0x006A5F40): the flag is stored as
    /// saved, and the selected creature saved uncontrollable is deselected, control going to a living controllable member.
    #[test]
    fn load_from_struct_0x006be980_controllable_goes_through_set_controllable() {
        let (mut world, id, area) = creature_in_area();
        for (saved, state) in [(true, 1), (false, 0)] {
            let saved = SavedCreature {
                controllable: saved,
                ..Default::default()
            };
            apply_creature(
                &mut paragon_core::scripting::delivery::functions(&mut world),
                id,
                &saved,
            );
            assert_eq!(world.creature(id).unwrap().control.controllable, state != 0);
        }
        let hero = world.hero();
        let member = world.add(ObjectType::Creature, "m", "m", area, paragon_core::math::Vec3::ZERO);
        paragon_core::game::party::membership::set_follower_state(&mut world, member, 1);
        paragon_core::game::party::selection::set_selection(&mut world, hero, false);
        assert_eq!(
            paragon_core::game::party::selection::controlled(world.party_state()),
            hero
        );
        apply_creature(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            hero,
            &SavedCreature::default(),
        );
        assert_eq!(
            paragon_core::game::party::selection::controlled(world.party_state()),
            member
        );
    }

    /// When a creature is loaded from a save, the engine shall store the save's NoPermDeath where the creature's struct
    /// has the field, and leave the creature's own (its template's) where the struct lacks it; the corpse's clock
    /// likewise. [CCCreature::LoadFromStruct 0x006BE980: the tests of 0x4060 and 0x4061 before the store at 0x006BF699]
    #[test]
    fn a_loaded_creature_keeps_its_templates_no_perm_death_where_the_save_has_none() {
        let no_perm =
            |world: &paragon_core::world::World, id: u32| world.creature(id).unwrap().profile.no_permanent_death;
        for saved in [true, false] {
            let (mut world, id, _) = creature_in_area();
            let record = SavedCreature {
                no_perm_death: saved,
                ..Default::default()
            };
            apply_creature(
                &mut paragon_core::scripting::delivery::functions(&mut world),
                id,
                &record,
            );
            assert_eq!(no_perm(&world, id), saved, "the save has the field: it is stored");
        }
        let (mut world, id, _) = creature_in_area();
        let with_template = SavedCreature {
            no_perm_death: true,
            time_since_death: 1500,
            ..Default::default()
        };
        apply_creature(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &with_template,
        );
        let absent = SavedCreature {
            no_perm_death: false,
            no_perm_death_absent: true,
            time_since_death: 0,
            time_since_death_absent: true,
            ..Default::default()
        };
        apply_creature(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &absent,
        );
        assert!(
            no_perm(&world, id),
            "the save lacks the field: the creature's own stands"
        );
        assert_eq!(
            world.creature(id).unwrap().decay.dead_ms,
            1500.0,
            "and its corpse's clock"
        );
    }

    /// A creature saved shapechanged (the bear's row 9, its own 3 as SavegameAppearanceOriginalType) comes back as the
    /// bear, with its own row kept for SetAppearanceType(-1).
    #[test]
    fn the_original_appearance_comes_back() {
        let mut world = World::default();
        let id = world.add(
            ObjectType::Creature,
            "c",
            "c",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        let saved = SavedCreature {
            appearance: daolib_sys::save::SavedAppearance {
                kind: Some(9),
                original: Some(3),
                ..Default::default()
            },
            ..Default::default()
        };
        apply_creature(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            id,
            &saved,
        );
        assert_eq!(
            (
                world.model_state(id).unwrap().appearance,
                world.creature(id).unwrap().original_appearance
            ),
            (9, Some(3))
        );
    }

    /// A creature made in an empty world and given `saved` by `apply_creature`.
    fn appearance_loaded(saved: &SavedCreature) -> (World, u32) {
        let mut world = World::default();
        let id = world.add(
            ObjectType::Creature,
            "c",
            "c",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        let mut f = paragon_core::scripting::delivery::functions(&mut world);
        apply_creature(&mut f, id, saved);
        (world, id)
    }

    /// `CAppearance::LoadFromStruct` (0x0074A890): with the type in the save and no races table to read, the original type is
    /// the type itself (`GetInt` leaves 0, `JNZ` at 0x0074A925 not taken).
    #[test]
    fn load_from_struct_0x0074a890_original_is_the_type_where_the_race_gives_0() {
        let saved = SavedCreature {
            appearance: daolib_sys::save::SavedAppearance {
                kind: Some(9),
                ..Default::default()
            },
            ..Default::default()
        };
        let (world, id) = appearance_loaded(&saved);
        assert_eq!(world.model_state(id).unwrap().appearance, 9);
        assert_eq!(world.creature(id).unwrap().original_appearance, Some(9));
    }

    /// `CAppearance::LoadFromStruct` (0x0074A890): the gender goes through `SetGender` (0x0074A99A): 1 to 3 kept, any other 1.
    #[test]
    fn load_from_struct_0x0074a890_gender_goes_through_set_gender() {
        for (saved_gender, kept) in [(1, 1), (2, 2), (3, 3), (0, 1), (4, 1)] {
            let saved = SavedCreature {
                appearance: daolib_sys::save::SavedAppearance {
                    gender: Some(saved_gender),
                    ..Default::default()
                },
                ..Default::default()
            };
            let (world, id) = appearance_loaded(&saved);
            assert_eq!(
                Some(world.creature(id).unwrap().identity.gender),
                Some(kept),
                "{saved_gender}"
            );
        }
    }

    /// `CAppearance::LoadFromStruct` (0x0074A890): the saved type is sized (`SizeFromAprBase` 0x00748A40 at 0x0074A8F7) before
    /// the saved gender is set (0x0074A99A), so the appearance keeps the height of the gender the creature had before the load.
    #[test]
    fn load_from_struct_0x0074a890_sizes_before_the_gender() {
        /// Fixture: an apr_base row of the elves' heights.
        const ROW: i32 = 1;
        const MAN: f32 = 1.6;
        const WOMAN: f32 = 1.55;
        struct Heights;
        impl paragon_core::world::game::Data for Heights {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
                match (table, column, row) {
                    (paragon_core::tables::apr_base::ID, "Height", ROW) => Some(MAN),
                    (paragon_core::tables::apr_base::ID, "Height_F", ROW) => Some(WOMAN),
                    _ => None,
                }
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let mut world = World::default();
        let id = world.add(
            ObjectType::Creature,
            "c",
            "c",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        world.creature_mut(id).unwrap().identity.gender = 1;
        let saved = SavedCreature {
            appearance: daolib_sys::save::SavedAppearance {
                kind: Some(ROW),
                gender: Some(2),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut f = paragon_core::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Heights);
        apply_creature(&mut f, id, &saved);
        assert_eq!(world.creature(id).unwrap().identity.gender, 2);
        assert_eq!(
            paragon_core::world::objects::get_height(&world, &Heights, id, true),
            MAN
        );
    }

    /// `CAppearance::LoadFromStruct` (0x0074A890): a save without the gender leaves the creature's as it was (`HasField`,
    /// 0x0074A97D).
    #[test]
    fn load_from_struct_0x0074a890_no_gender_leaves_it() {
        let (world, id) = appearance_loaded(&SavedCreature::default());
        assert_eq!(world.creature(id).unwrap().identity.gender, 0);
    }

    /// `CAppearance::LoadFromStruct` (0x0074A890): the gore goes through `SetGore` (0x0074A9D1): kept within 0 and 1, NaN 1.
    #[test]
    fn load_from_struct_0x0074a890_gore_goes_through_set_gore() {
        for (saved_gore, kept) in [(0.5, 0.5), (2.0, 1.0), (-1.0, 0.0), (f32::NAN, 1.0)] {
            let saved = SavedCreature {
                appearance: daolib_sys::save::SavedAppearance {
                    gore: saved_gore,
                    ..Default::default()
                },
                ..Default::default()
            };
            let (world, id) = appearance_loaded(&saved);
            assert_eq!(world.model_state(id).unwrap().gore, kept, "{saved_gore}");
        }
    }

    /// `CAppearance::LoadFromStruct` (0x0074A890): the decapitated byte is kept as a bool (`SETNZ` at 0x0074AA00).
    #[test]
    fn load_from_struct_0x0074a890_keeps_the_decapitated_byte() {
        for decapitated in [false, true] {
            let saved = SavedCreature {
                appearance: daolib_sys::save::SavedAppearance {
                    decapitated,
                    ..Default::default()
                },
                ..Default::default()
            };
            let (world, id) = appearance_loaded(&saved);
            assert_eq!(world.creature(id).unwrap().decapitated, decapitated);
        }
    }

    /// The name `CAppearance::SaveToStruct` (0x00748E90) writes at 0x3FC8 is read back by `LoadFromStruct` (0x0074A890)
    /// through `SetMorphName` (0x0074AAF6): a saved name is the creature's, cut before its first '.'.
    #[test]
    fn appearance_save_to_struct_0x00748e90_a_saved_head_morph_name_is_the_creatures_after_a_load() {
        for (written, kept) in [("dm_saved", "dm_saved"), ("dm_saved.mor", "dm_saved")] {
            let saved = SavedCreature {
                appearance: daolib_sys::save::SavedAppearance {
                    morph_name: written.into(),
                    ..Default::default()
                },
                ..Default::default()
            };
            let (world, id) = appearance_loaded(&saved);
            assert_eq!(world.creature(id).unwrap().morph_name, kept);
        }
    }

    /// The empty name `CAppearance::SaveToStruct` (0x00748E90) leaves for a head named "Head_Morph", or writes for a head
    /// with no name, changes nothing at the load (`LoadFromStruct` 0x0074A890, the length test at 0x0074AAC8): the
    /// creature keeps the name its template gave it.
    #[test]
    fn appearance_save_to_struct_0x00748e90_an_empty_saved_name_leaves_the_templates() {
        let mut world = World::default();
        let id = world.add(
            ObjectType::Creature,
            "c",
            "c",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        world.creature_mut(id).unwrap().morph_name = "dm_template".into();
        let mut f = paragon_core::scripting::delivery::functions(&mut world);
        apply_creature(&mut f, id, &SavedCreature::default());
        assert_eq!(world.creature(id).unwrap().morph_name, "dm_template");
    }

    /// `CAppearance::LoadFromStruct` (0x0074A890): the saved heraldry list gives each of the seven slots its byte, slot `i`
    /// element `i` (0x0074AA50 to 0x0074AA74).
    #[test]
    fn load_from_struct_0x0074a890_restores_the_heraldry_list() {
        let saved = SavedCreature {
            appearance: daolib_sys::save::SavedAppearance {
                heraldry: vec![1, 2, 3, 4, 5, 6, 7],
                ..Default::default()
            },
            ..Default::default()
        };
        let (world, id) = appearance_loaded(&saved);
        assert_eq!(
            world.creature(id).unwrap().slot_looks.saved_heraldry(),
            [1, 2, 3, 4, 5, 6, 7]
        );
    }

    /// The creature's load reaches `CAppearance::LoadFromStruct` (0x006BF007) after its equipment (0x006BEF69): the saved
    /// heraldry list wins over the byte the chest's equip wrote in its appearance slot (inventory slot 4, appearance slot 0).
    #[test]
    fn load_from_struct_0x0074a890_heraldry_list_comes_after_the_equips() {
        let chest = SavedItem {
            template: "chest".into(),
            position: [4.0, 0.0, 0.0],
            heraldry: Some(9),
            stack: 1,
            ..Default::default()
        };
        let without_list = SavedCreature {
            equipment: vec![chest.clone()],
            ..Default::default()
        };
        let (world, id) = appearance_loaded(&without_list);
        assert_eq!(
            world.creature(id).unwrap().slot_looks.heraldry[0],
            Some(9),
            "the equip writes the slot"
        );
        let with_list = SavedCreature {
            equipment: vec![chest],
            appearance: daolib_sys::save::SavedAppearance {
                heraldry: vec![1, 2, 3, 4, 5, 6, 7],
                ..Default::default()
            },
            ..Default::default()
        };
        let (world, id) = appearance_loaded(&with_list);
        assert_eq!(world.creature(id).unwrap().slot_looks.heraldry[0], Some(1));
    }

    #[test]
    fn the_quick_bars_come_back_by_bar_and_number() {
        let mut world = World::default();
        let hero = world.add_as(
            Some(7),
            ObjectType::Creature,
            "player",
            "player",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        let slot = |bar, number, ability, tag: &str| daolib_sys::save::Quickslot {
            ability,
            item_tag: tag.into(),
            template: String::new(),
            number: Some(number),
            bar,
        };
        let saved = SavedCreature {
            has_quickbar: true,
            current_quickbar: 1,
            quickbar_locked: true,
            quickslots: vec![
                slot(0, 4, 11, ""),
                slot(0, 4, 12, ""),
                slot(1, 9, 100071, ""),
                slot(0, 6, 200203, "gen_im_missing"),
                slot(1, 7, 200203, "gen_im_missing"),
            ],
            ..Default::default()
        };
        restore_quickbars(&mut world, hero, &saved);
        let bar = &world.interface().quickbars[&hero];
        assert_eq!(bar.current, 1);
        assert!(bar.locked);
        let of = |k| bar.slots.get(&k).map(|s| (s.ability, s.item));
        assert_eq!(
            of((0, 4)),
            Some((11, paragon_core::scripting::value::OBJECT_INVALID)),
            "the first of a key is kept"
        );
        assert_eq!(of((1, 9)).map(|s| s.0), Some(100071));
        assert_eq!(
            of((0, 6)),
            Some((200203, paragon_core::scripting::value::OBJECT_INVALID)),
            "an item not held: kept"
        );
        assert_eq!(bar.slots[&(0, 6)].tag, "gen_im_missing", "with its copies");
        assert!(!bar.slots[&(0, 4)].is_item(), "an ability's slot has no copies");
        assert!(
            !bar.slots.contains_key(&(0, 0)),
            "slots keep their numbers, not their order"
        );
        // Greyed on the current bar (1): the has-item test, first of CanUseAbility's, whatever the tables.
        let usable = {
            let mut f = paragon_core::scripting::delivery::functions(&mut world);
            f.game.tables = Some(&ItemAbility);
            paragon_core::gui::quickbar::quickslot_usable(&mut f, hero, 7)
        };
        assert_eq!(usable, Err(Some(paragon_core::game::abilities::gate::REASON_NO_ITEM)));
        // Written back with its copies (the writer 0x0062B1E0), the slot number always.
        let written = crate::save::capture::object_records::quickslots_of(&world, hero);
        let gone = written.iter().find(|q| (q.bar, q.number) == (0, Some(6))).unwrap();
        assert_eq!((gone.ability, gone.item_tag.as_str()), (200203, "gen_im_missing"));
        let other = world.add_as(
            Some(8),
            ObjectType::Creature,
            "c",
            "c",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        restore_quickbars(&mut world, other, &SavedCreature::default());
        assert!(!world.interface().quickbars.contains_key(&other));
    }

    /// #303: a dual-wielding hero restored from a save takes Dual-Weapon Finesse's attack and defense +5 back from its
    /// restored weapons, as the equipment loader's on-equip does in the game (`restore_passives`). Over the player's
    /// `PARAGON_LOAD_TEST=<character>/<slot>` with `PARAGON_ADDINS` (Lyna/Slot_10: the game's own reading after the load,
    /// attack 90.5 and defense 89, in `PARAGON_LOAD_TEST_EXPECT="90.5,89"`).
    #[test]
    #[ignore = "reads the install and the player's save"]
    fn a_saved_dual_wielder_has_its_conditional_passives() {
        let Ok(name) = std::env::var("PARAGON_LOAD_TEST") else {
            return;
        };
        let path = daolib_sys::save::find_save(&name).expect("no such save");
        let save = paragon_data::savegame::open(&path).expect("save");
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        // The add-ins' plain copies (PARAGON_ADDINS) and the player's AddIns.xml, as main.rs builds the index: the hero's
        // weapons are an add-in's.
        let copies = std::env::var_os("PARAGON_ADDINS").map(std::path::PathBuf::from);
        let documents = daolib_sys::documents_folder().map(|d| d.join("BioWare").join("Dragon Age"));
        let cache = std::env::temp_dir().join("paragon-index");
        let install =
            daolib_sys::Index::build_with_copies(&game, documents.as_deref(), Some(&cache), copies.as_deref())
                .expect("index");
        let mut world = World::default();
        let hero = world.add_as(
            Some(save.hero.id),
            ObjectType::Creature,
            "player",
            &save.hero.template,
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::from_array(save.hero.position),
        );
        crate::scripting::install_data::with_install_data(&mut world, &install, |f| {
            apply_creature(f, hero, &save.hero)
        });
        let (attack, defense) = (
            world.property(hero, 9, paragon_core::world::properties::PropertyValue::Total),
            world.property(hero, 10, paragon_core::world::properties::PropertyValue::Total),
        );
        println!(
            "attack {attack} defense {defense}, condition {:?}",
            world.abilities(hero).unwrap().weapon_style()
        );
        if let Ok(expect) = std::env::var("PARAGON_LOAD_TEST_EXPECT") {
            let v: Vec<f32> = expect.split(',').filter_map(|t| t.parse().ok()).collect();
            assert_eq!((attack, defense), (v[0], v[1]));
        }
    }

    /// `CGameEffect::ReadFromSave` (0x00A656F0): the id is the save's (0x40E5 into +0x20, 0x00A6574F), not one drawn
    /// anew, and the type the save's (0x40E6 into +0x24, 0x00A6575C).
    #[test]
    fn read_from_save_the_id_and_type_are_the_saves() {
        let e = effect_of(&saved_effect());
        assert_eq!((e.id, e.kind), (41, 1014));
        let again = effect_of(&saved_effect());
        assert_eq!(again.id, 41, "a second read draws no new id");
    }

    /// The duration type (0x40E7 into +0x28, 0x00A65775) and the duration (0x40E8 into +0x2C, 0x00A657A0) are the save's:
    /// +0x2C is stored as read, so the duration is not fitted to a visual again.
    #[test]
    fn read_from_save_the_duration_type_and_duration_are_the_saves() {
        let e = effect_of(&saved_effect());
        assert_eq!(e.duration_type, paragon_core::game::effects::DURATION_TEMPORARY);
        assert_eq!(e.duration_ms, 12_000);
        assert_eq!(
            e.visual,
            paragon_core::game::effects::Visual::None,
            "no visual, so no fit, until its list is filled"
        );
    }

    /// The saved time (0x40EA into +0x30, 0x00A657AA) is the effect's elapsed time, read as it is whatever the duration
    /// type: 5 seconds into 12 is 5,000 ms elapsed, and the load starts no effect's time again.
    #[test]
    fn read_from_save_the_saved_time_is_the_effects_elapsed_time() {
        assert_eq!(effect_of(&saved_effect()).elapsed_ms, 5000);
        let lasting = SavedEffect {
            duration_type: paragon_core::game::effects::DURATION_INNATE,
            ..saved_effect()
        };
        assert_eq!(effect_of(&lasting).elapsed_ms, 5000);
    }

    /// The animation (0x40EB into +0x34, 0x00A657C9) and the priority (0x40EC into +0x38, 0x00A657E9) are the save's,
    /// each in its own field.
    #[test]
    fn read_from_save_the_animation_and_priority_are_the_saves() {
        let e = effect_of(&saved_effect());
        assert_eq!((e.animation, e.priority), (148, 981));
    }

    /// The creator (0x40ED through `SetCreator` 0x00A65250 into +0x40, 0x00A65804) and the ability (0x40EE into +0x44,
    /// 0x00A65828) are the save's.
    #[test]
    fn read_from_save_the_creator_and_ability_are_the_saves() {
        let e = effect_of(&saved_effect());
        assert_eq!((e.creator, e.ability), (77, 10_001));
    }

    /// The flags word is the save's (0x40F3 into +0x3C, 0x00A6587B).
    #[test]
    fn read_from_save_the_flags_are_the_saves() {
        assert_eq!(effect_of(&saved_effect()).flags, 0x30);
    }

    /// The script data comes from struct 0x4100 into the effect's own arrays (0x00A659A4) and the engine data from struct
    /// 0x40F0 into the second arrays at +0x54 (0x00A658E6): the two are kept apart, each array as saved.
    #[test]
    fn read_from_save_the_script_data_and_the_engine_data_are_kept_apart() {
        use paragon_core::math::Vec3;
        let e = effect_of(&saved_effect());
        assert_eq!(e.script.ints(), [7, 8]);
        assert_eq!(e.script.floats(), [1.5, 2.5]);
        assert_eq!(e.script.objects(), [21, 22]);
        assert_eq!(e.script.strings(), ["script"]);
        assert_eq!(
            e.script.vectors(),
            [Vec3::from_array([4.0, 5.0, 6.0]), Vec3::from_array([0.25, 0.0, 0.0])]
        );
        assert_eq!(e.engine.ints(), [1, 2, 3]);
        assert_eq!(e.engine.floats(), [0.5]);
        assert_eq!(e.engine.objects(), [9]);
        assert_eq!(e.engine.vectors(), [Vec3::from_array([1.0, 2.0, 3.0])]);
        assert_eq!(e.script.flags(), [0, 1]);
        assert_eq!(
            e.script
                .to_lists()
                .quaternions
                .iter()
                .map(|q| q.to_array())
                .collect::<Vec<_>>(),
            [[1.0, 0.0, 0.0, 0.0]]
        );
        assert_eq!(e.engine.flags(), [1], "the engine set's bools are its flag list");
        assert_eq!(e.engine.strings(), ["engine"]);
        assert_eq!(
            e.engine
                .to_lists()
                .quaternions
                .iter()
                .map(|q| q.to_array())
                .collect::<Vec<_>>(),
            [[0.0, 0.0, 0.0, 1.0]]
        );
    }

    /// The read only fills the effect (the function calls field readers, `SetCreator` and `CDataArrays::ReadFromSave`
    /// alone): it comes back valid, its engine flags the save's and no other set, and nothing stopped or skipped.
    #[test]
    fn read_from_save_the_effect_is_only_filled() {
        let e = effect_of(&saved_effect());
        assert!(!e.invalid && !e.top_skipped && !e.visual.is_made());
        assert_eq!(e.engine.flags(), saved_effect().engine.bools);
    }

    /// The engine set's flags are one list (`CDataArrays` +0xC of the effect's second set at +0x54): `CDataArrays::ReadFromSave`
    /// fills the list `GetFlag` (0x00A5A280) reads, so after a load a rule sees the flag the save holds. A visual effect saved
    /// with its held flag (flag 5) is still held to `IsHeldOrNonVisualEffect` (0x0079F380).
    #[test]
    fn read_from_save_a_saved_engine_flag_is_the_one_the_rules_read() {
        use paragon_core::game::effects::{HELD_MARK, TYPE_VISUAL_EFFECT};
        let mut held = paragon_core::game::data_arrays::DataArrays::default();
        held.set(HELD_MARK, 1);
        let bools = paragon_data::saved_effects::saved_arrays(&held).bools;
        let saved = SavedEffect {
            kind: TYPE_VISUAL_EFFECT,
            engine: daolib_sys::save::DataArrays {
                bools,
                ..saved_effect().engine
            },
            ..saved_effect()
        };
        assert!(effect_of(&saved).keeps_its_duration());
        let unheld = SavedEffect {
            kind: TYPE_VISUAL_EFFECT,
            ..saved_effect()
        };
        assert!(!effect_of(&unheld).keeps_its_duration());
    }

    /// The same list is the one a save writes (`CDataArrays::WriteToSave` 0x00A5AA60 writes +0xC as the set's bools, and
    /// `SetFlag` 0x00A5B890 writes +0xC): a flag a rule sets after a load is in the next save, beside the flags loaded.
    #[test]
    fn write_to_save_a_flag_set_after_a_load_is_in_the_next_save() {
        const FLAG: usize = 3;
        let mut e = effect_of(&saved_effect());
        e.engine.set_flag(FLAG, 1);
        let written = crate::save::capture::object_records::effects_of(&vec![e].into());
        assert_eq!(written[0].engine.bools, [1, 0, 0, 1]);
    }
}
