//! Restore a creature's saved state over the object made from its template.

use super::{apply_effects, apply_script_state, restore_item};
use crate::save::savegame::world_restore::RACES_TABLE;
use paragon_core::game::Game;
use paragon_core::game::items::saved::{Holding, position_to_location};
use paragon_core::game::party::membership;
use paragon_core::math::{Vec2, Vec3};
use paragon_core::scripting::commands::Functions;
use paragon_core::world::World;
use paragon_core::world::properties::PropertyValue;
use paragon_formats::save::{SavedAppearance, SavedCreature, Stat};

#[cfg(test)]
mod profile_tests;

/// A hero import starts a new campaign using an existing character record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreatureLoad {
    SavedGame,
    HeroImport,
}

/// A party member's quick bars and module history as the stats' load puts them
/// (`paragon_core::gui::quickbar::load_quickbars`, 0x0062C3D0, and its module lists,
/// `paragon_core::world::creature::module_history::load_module_history`). A creature saved without the party's data
/// (no CPS1) has none.
pub fn restore_quickbars(world: &mut World, id: u32, c: &SavedCreature) {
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
        c.current_quickbar.unwrap_or(0),
        c.quickbar_locked.unwrap_or(false),
        c.auto_level_up.unwrap_or(0),
    );
    // The same load's last two fields, the module list (0x3FD3) and the override list (0x3FD4), each where the stats
    // have it: a saved game's and an imported hero's alike.
    paragon_core::world::creature::module_history::load_module_history(
        world,
        id,
        c.module_names.as_deref(),
        c.module_overrides.as_deref(),
    );
}

/// A creature's saved state put on its object in the script world: where it is, its states, its
/// variables, abilities, properties, effects and what it wears and carries. No event is raised
/// (the engine's restore of a saved object sends none: the events queued meanwhile are dropped).
/// A pool member's backpack is the party's, restored with the party. The stats' load is
/// `CCCreatureStats::LoadFromStruct`'s call of `CreatureProperties::Load` (CALL 0x0071EDE2), which is handed the flag
/// `+0x7D4 == 1` (`CMP` and `SETZ` at 0x0071EDD0).
///
/// The heartbeat interval (0x405B, +0xC98) is read (0x006BF4E5 to 0x006BF508) unless a hero is being imported: the two
/// bytes tested before it (0x006BF4D3, 0x006BF4DC) are the save proxy's +0x180 and +0x181, which only
/// `SaveLoadProxy::ImportHeroFromSave` (0x006D1850) sets (0x006D1960, 0x006D1957) and clears again (0x006D1A3E,
/// 0x006D1A37), so a saved game's load restores it and the creature's HEARTBEAT2 goes on.
pub fn apply_creature(f: &mut Functions<'_>, id: u32, c: &SavedCreature) {
    read_creature(f, id, c, CreatureLoad::SavedGame);
}

pub(in crate::save::savegame) fn read_creature(f: &mut Functions<'_>, id: u32, c: &SavedCreature, load: CreatureLoad) {
    // Every field of the record is named here, so one added to it cannot be forgotten: it will not compile until it is
    // restored below or listed with its reason.
    let SavedCreature {
        plot_giver: _,
        active: _,
        position: _,
        orientation: _,
        interaction_radius: _,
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
        heartbeat_interval: _,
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
        max_items: _,
        recipes: _,
        effects: _,
        vars: _,
        sound_set: _,
        default_sound_set: _,
        commands: _,
        current_command: _,
        current_subactions: _,
        tactics: _,
        id: _,             // the caller keys the object
        template: _,       // restored by the common fields after the caller's template load
        tag: _,            // restored by the common fields (`CCObject::LoadFromStruct` 0x00698ED0)
        follower_state: _, // through SetFollowerState below (0x006BEAA1), a state 0 left to the caller
        name_strref: _,    // with the common object fields
        importance: _,     // after the common fields, before joining the pool
        ghost,
        is_statue,
        treasure_category: _, // after the inventory, before the appearance
        can_change_equipment,
        show_as_ally_on_map,
        minimized_skill_headers,  // onto the creature's folded headers below (0x006BF309)
        minimized_talent_headers, // with the skills' (0x006BF3E8)
        no_perm_death: _,         // with the states below (0x006BF699)
        can_level_up: _,          // not restored: derived from the points (CanLevelUp 0x006ACBC0)
        controllable,             // through ForScript_SetControllable below (0x006BEEA1)
        non_party,                // through AddNonPartyFollower below
        pool_name,                // the area's pool it joins (SetLocation 0x006B6E0B, CCArea::AddPooledObject)
        pool_available,           // the pool reference's available byte (0x405F)
        money: _,                 // restored with the personal inventory
        class_ranks,              // each entry through SetClassRank (CALL 0x006BEF48 in 0x006BE980), below
        morph: _,                 // the hero's head, embedded by the caller
        portrait,                 // onto the creature's portrait record below (0x006BF0C6)
        quickslots: _,            // restored with the quick bars (restore_quickbars), with the stats
        has_quickbar: _,          // restored with the quick bars
        current_quickbar: _,      // restored with the quick bars
        quickbar_locked: _,       // restored with the quick bars
        auto_level_up: _,         // restored with the quick bars (the party data's, LoadQuickbars 0x0062C3D0)
        module_names: _,          // restored with the quick bars (the same load's last fields)
        module_overrides: _,      // restored with the quick bars
        looping_animation: _,     // restored when the creature is drawn (LoopingRows)
    } = c;
    // The load's first step (0x006BE980's head, before the common object read): the first-entry flag (+0xC54) set, so
    // that being put in an area sends the creature no SPAWN again (`CCCreature::SetLocation` 0x006B6BC0); a hero's
    // import alone clears it (the save proxy's +0x180 and +0x181, as for the heartbeat below).
    if let Some(lifecycle) = f.game.world.lifecycle_mut(id) {
        lifecycle.spawned = load == CreatureLoad::SavedGame;
    }
    let queued = f.game.world.queue_len();
    // An area's pooled creature rejoins its area's pool, in the order the area's creatures are restored (the exe's
    // SetLocation 0x006B6E0B adds it as it enters). The party's own pool is another thing.
    // LoadFromStruct 0x006BF5E0..: the name (0x405E) ensures the reference, and the byte (0x405F), where the save has
    // one, sets it (its constructor leaves it available); then SetLocation adds it to its area's pool.
    let pool_name = pool_name.as_deref().unwrap_or("");
    if !pool_name.is_empty()
        && !membership::in_pool(f.game.world, id)
        && let Some(area) = f.game.world.place(id).map(|o| o.area)
    {
        f.game.world.ensure_pool_ref(id, pool_name);
        if let Some(available) = *pool_available {
            f.game.world.set_pool_available(id, available);
        }
        f.game.world.add_pooled_object(area, id);
    }
    // SavegameCreatureClassRankList (16464): each class and rank (16465, 16466) handed to `ForScript_SetClassRank`
    // (0x006B6120) in the list's order, over the template's list (`CCCreature::LoadFromStruct` 0x006BE980, 0x006BEEA6
    // to 0x006BEF54).
    for &(class, rank) in class_ranks.as_deref().unwrap_or(&[]) {
        paragon_core::world::creature::setters::set_class_rank(f.game.world, id, class, rank); // CALL 0x006BEF48
    }
    restore_fields(&mut f.game, id, c);
    // After the object's base read (`CCCreature::LoadFromStruct` 0x006BE980): a nonzero saved follower state
    // (SavegamePartyMembers 16203) through SetFollowerState (CALL 0x006BEAA1), then the saved non-party byte (0x3F97)
    // through AddNonPartyFollower (0x006342E0, CALL 0x006BEB09), which refuses a pool member.
    if let Some(state) = c.follower_state.filter(|&s| s != 0) {
        membership::set_follower_state(f.game.world, id, state);
    }
    if non_party.unwrap_or(false) {
        membership::add_non_party_follower(&mut f.game, id);
    }
    apply_script_state(f.game.world, id, &c.vars, c.event_script.as_deref().unwrap_or(""));
    apply_effects(f.game.world, id, &c.effects, true);
    // Where the save has SavegameFollowerSubState (0x3F98): it through `ForScript_SetFollowerSubState` (CALL 0x00632880
    // at 0x006BEC1B), SavegameFollowerLocked (0x3F99, default 0) through `ForScript_SetFollowerLocked` (CALL 0x00632950)
    // and SavegameFollowerFollow (default 1) through `ForScript_SetFollowPartyLeader` (CALL 0x00632A20), each byte made
    // a bool.
    if let Some(sub_state) = c.follower_substate {
        use paragon_core::game::party::follower_info as info;
        info::for_script_set_follower_sub_state(f.game.world, id, sub_state);
        info::for_script_set_follower_locked(f.game.world, id, c.follower_locked.unwrap_or(false));
        info::for_script_set_follow_party_leader(f.game.world, id, c.follower_follow.unwrap_or(true));
    }
    // LoadFromStruct reads the ghost byte and statue flag before equipment. Equip callbacks
    // need the saved ghost state when they restore the hand items' visual effects.
    if let Some(cd) = f.game.world.creature_mut(id) {
        if let Some(value) = *ghost {
            cd.controller.ghost = i32::from(value);
        }
        if let Some(value) = *is_statue {
            cd.statue.is_statue = value;
        }
    }
    // SavegameCreatureControllable (0x404A) through `ForScript_SetControllable` (0x006A5F40), called whether the save has
    // the field or not, the creature's own value its default: one saved uncontrollable is deselected as a script's call
    // leaves it.
    let current = f.game.world.creature(id).is_some_and(|c| c.control.controllable);
    paragon_core::game::party::selection::for_script_set_controllable(
        f.game.world,
        id,
        controllable.unwrap_or(current),
    ); // CALL 0x006BEEA1
    // The stats' abilities and modes (`CCCreatureStats::LoadFromStruct` 0x0071EDC0): the save's load fills the list
    // IsModalAbilityActive reads (SavegameCreatureModalAbilityList, through 0x0071DA90(id, 1, 1), quiet: the caller's
    // call at 0x0071DC47 still queues the mode's blend tree, its value 0; DAOLib dev/ABILITIES.md): the upkeep effects
    // restored with the creature do not run their apply script again, so without it a follower's mode is switched on a
    // second time.
    paragon_core::game::abilities::lists::load_from_struct(
        &mut f.game,
        id,
        &c.talents,
        &c.spells,
        &c.skills,
        &c.modal_abilities,
    );
    // The quick bars, the stats' own load's (`CreatureAbilities::LoadQuickbars` 0x0062C3D0 within
    // `CCCreatureStats::LoadFromStruct` 0x0071EDC0), before the creature's inventory: an item slot names its item by tag.
    restore_quickbars(f.game.world, id, c);
    // Immortal under `HasField` (`CCObject::LoadFromStruct` 0x00698ED0).
    if let Some(immortal) = c.immortal {
        paragon_core::world::creature::immortal::restore_immortal(f.game.world, id, immortal.into());
    }
    // SavegameDefaultSoundSet (16952) into the default (+0x988), then SavegamePlayerSoundSet (16951) through SetSoundSet
    // without the default (the save load 0x006BE980, 0x006BF04A to 0x006BF0A9), each where the record has it.
    if let Some(default) = &c.default_sound_set
        && let Some(cd) = f.game.world.creature_mut(id)
    {
        default.clone_into(&mut cd.voice.default_sound_set);
    }
    if let Some(sound_set) = &c.sound_set {
        paragon_core::world::creature::set_sound_set::set_sound_set(f.game.world, id, sound_set, false);
    }
    // The portrait record (+0x598), each of its seven floats where the struct has it (0x006BF0C6 to 0x006BF271): the
    // player's struct alone has them, in a saved game and in the save a hero is imported from.
    if let Some(portrait) = portrait {
        paragon_core::world::creature::portrait::load_portrait_properties(f.game.world, id, portrait);
    }
    restore_properties(f.game.world, id, c);
    // A death on top and health above 0: dead through the death, as the load's `SetCurrentHealth(0, 1)` makes it.
    paragon_core::world::creature::life::die_if_saved_dead(&mut f.game, id); // 0x006BEBA9
    restore_inventory(&mut f.game, id, c);
    // The equipment lock and map marker follow equipment and appearance in LoadFromStruct.
    if let Some(cd) = f.game.world.creature_mut(id) {
        if let Some(value) = *can_change_equipment {
            cd.gear.can_change_equipment = value;
        }
        if let Some(value) = *show_as_ally_on_map {
            cd.ally_marker.show_as_ally_on_map = value;
        }
    }
    // The folded skill and talent headers (+0x70C, +0x728), each list where the struct has it (0x006BF309 to
    // 0x006BF462), after the map marker.
    paragon_core::world::creature::minimized_headers::load_minimized_headers(
        f.game.world,
        id,
        minimized_skill_headers.as_deref(),
        minimized_talent_headers.as_deref(),
    );
    // CCObject::LoadFromStruct (0x006993E7) resumes commands only when loading a saved game
    // (`loadedFromSave` set, not during area-list swaps).
    if load == CreatureLoad::SavedGame {
        if f.game.world.save_marks().loaded_from_save() {
            crate::save::savecommand::restore_commands(
                f.game.world,
                id,
                c.current_command.as_ref(),
                &c.commands,
                c.current_subactions.as_deref(),
            );
        }
        // Keep the template interval on import or if the field is absent (0x006BF4D3..0x006BF508).
        if let Some(interval) = c.heartbeat_interval
            && let Some(cd) = f.game.world.creature_mut(id)
        {
            cd.heartbeat = Some(interval);
        }
    }
    paragon_core::game::effects::death::restore_pending_death(f.game.world, id);
    if let Some(t) = &c.tactics {
        crate::save::savecommand::restore_tactics(f.game.world, id, t);
    }
    // `RestoreState` (0x006A8AC0, from `CCArea::RestoreStateOnObjects`): the player's character's items droppable, and
    // the creature's IsHostile cached (`OnGroupChanged` 0x006B8250).
    paragon_core::world::creature::restore_state::restore_state(f.game.world, f.game.tables, id);
    f.game.world.truncate_queue(queued);
}

fn restore_fields(game: &mut Game<'_>, id: u32, c: &SavedCreature) {
    // Its saved Active, which a follower saved ACTIVE or LOCKED_ACTIVE overrides (0x006BEA6D).
    // When SavegameObjectActive (16201) is absent, preserve the existing/template active flag
    // (`CCObject::LoadFromStruct` 0x00698ED0 only updates active under `HasField`).
    let current_active = game.world.activity(id).is_none_or(|a| a.active);
    let active = paragon_core::game::party::membership::load_from_struct_active(
        c.active.unwrap_or(current_active),
        c.follower_state.unwrap_or(0),
    );
    if c.active.is_some() || active != current_active {
        game.world.set_loaded_active(id, active);
    }
    // Each field read over the value the creature has, an absent one leaving it (`CCObject::LoadFromStruct` 0x00698ED0:
    // the position's default is the current one, the orientation and Plot under `HasField`, TeamID's default the
    // current; `CCCreature::LoadFromStruct` 0x006BE980: the group, plot giver, trackable, stealth and rank read with the
    // current value as the default, the race and interactive byte under `HasField`).
    if let Some(at) = game.world.place_mut(id) {
        if let Some(position) = c.position {
            at.position = Vec3::from_array(position);
        }
        if let Some(q) = c.orientation {
            at.load_rotation(paragon_core::math::Quat::from_array(q));
        }
        if let Some(radius) = c.interaction_radius {
            at.interaction_radius = radius;
        }
    }
    for (key, value) in [
        ("allegiance.group", c.group),
        ("allegiance.team", c.team),
        ("creature.profile.rank", c.rank),
        ("creature.identity.race", c.race),
        ("protection.plot", c.plot.map(i32::from)),
        ("map_marker.plot_giver", c.plot_giver.map(i32::from)),
        ("interaction.interactive", c.interactive.map(i32::from)),
        ("creature.concealment.trackable", c.trackable.map(i32::from)),
        ("creature.concealment.stealth_mode", c.stealth),
        ("creature.gear.active_weapon_set", c.equipment_set),
    ] {
        if let Some(value) = value {
            game.world
                .set_object_field(id, key, paragon_core::world::state::record::Value::Int(value));
        }
    }
    // CCObject::LoadFromStruct (0x00698ED0) restores TemplateResRef separately from the pool's name, then
    // SavegameObjectTag (16222, falling back to TemplateResRef when saved empty: 0x00699366..0x0069939D).
    // The area overlay used the file stem to build the model. Scripts and future saves need the full name.
    if let Some(template) = &c.template
        && let Some(o) = game.world.get_mut(id)
    {
        template.clone_into(&mut o.resref);
    }
    if let Some(saved_tag) = c.tag.as_deref() {
        let tag = if saved_tag.is_empty() {
            c.template.as_deref().unwrap_or("")
        } else {
            saved_tag
        };
        if game.world.get(id).is_some_and(|o| o.tag != tag) {
            game.world.retag(id, tag);
        }
    }
    if game.world.get(id).is_some() {
        // SavegameCreatureNoPermDeath (0x4060, +0xBD8, the store at 0x006BF699), which the decay reads: stored only
        // where the save's struct has the field (`HasField` and not `IsFieldUnset`, CCCreature.cpp:13541), else the
        // template's stands.
        if let Some(no_perm_death) = c.no_perm_death {
            game.world.set_object_field(
                id,
                "creature.profile.no_permanent_death",
                paragon_core::world::state::record::Value::Int(no_perm_death.into()),
            );
        }
        // The follower's locked flag, sub-state and follow flag (SavegameFollowerLocked, -SubState, -Follow), put back
        // after `set_follower_state` has cleared them (its renewed entry): scripts read them (commands 146 and 400).
        // They go through `ForScript_SetFollowerSubState`, `ForScript_SetFollowerLocked` and
        // `ForScript_SetFollowPartyLeader` (CALL 0x00632880 at 0x006BEC1B, CALL 0x00632950 at 0x006BEC55, CALL
        // 0x00632A20 at 0x006BEC89), after this borrow. The corpse's bag (+0x790) and clock (+0xC88, TimeSinceDeath),
        // which the decay tick goes on adding to.
        // The party creature's name is a TlkString (0x0069B7F0). Keep its reference
        // alongside any literal override so a localized name survives a second save.
        let strref = c.name_strref.filter(|&r| r != paragon_formats::save::NO_STRREF);
        let text = c.name.as_ref().filter(|n| !n.is_empty());
        if strref.is_some() || text.is_some() {
            paragon_core::world::objects::placeables::for_script_set_loc_name(
                game.world,
                id,
                text.cloned(),
                strref.map(|r| r as i32),
            );
        }
        let area = game.world.place(id).map_or(0, |p| p.area);
        if let Some(cd) = game.world.creature_mut(id) {
            cd.profile.importance = c.importance.unwrap_or(-1);
            cd.has_saved_stats = c.has_stats;
            if let Some(bag) = c
                .body_bag_id
                .filter(|&id| id != 0 && id != paragon_core::scripting::value::OBJECT_INVALID)
            {
                cd.corpse.body_bag = Some(bag);
            }
            // TimeSinceDeath (0x4061) under the same test as NoPermDeath's (CCCreature.cpp:13546).
            if let Some(time_since_death) = c.time_since_death {
                cd.decay.dead_ms = f64::from(time_since_death);
            }
            // ItemsScaled (+0xCC4), read where the save has it (0x006BEDE5; DAOLib dev/ITEMS.md).
            if let Some(scaled) = c.items_scaled {
                cd.items_scaled = scaled;
            }
            // The roam centre and radius, each read independently where the save has it set
            // (`CCCreature::LoadFromStruct` 0x006BE980: 0x006BF530 to 0x006BF5D0).
            if let Some(radius) = c.roam_radius {
                cd.roam_radius = radius;
            }
            if let Some(center) = c.roam_center {
                cd.roam = Some(paragon_core::game::commands::Location {
                    area,
                    position: Vec3::from_array(center),
                    facing: 0.0,
                    orientation: None,
                });
            }
        }
    }
}

fn restore_properties(world: &mut World, id: u32, c: &SavedCreature) {
    // The three property lists through `CreatureProperties::Load` (0x00795E30, core's `world::properties::load`): the
    // own (0x3FDE), the heroic (0x3FDF) and the party-wide (0x3FE0), which it reads for the hero only, after its
    // follower state has built the set (DAOLib dev/PROPERTIES.md, dev/SAVES.md). A creature whose save has no stats
    // keeps its template's own ones (core's `stats` none: the template's Combatant flag).
    // `CreaturePropertySimple::ReadFromSave` (0x0079D1E0) and `CreaturePropertyAttribute::ReadFromSave` (0x0079D200)
    // pass the property's current base and modifier as defaults when a saved struct omits those fields.
    let elements = |stats: &[Stat], offset: i32| -> Vec<paragon_core::world::properties::property::SavedProperty> {
        stats
            .iter()
            .map(|s| {
                let prop_id = offset + s.property;
                paragon_core::world::properties::property::SavedProperty {
                    index: s.property,
                    base: s
                        .base
                        .unwrap_or_else(|| world.property(id, prop_id, PropertyValue::Base)),
                    modifier: s
                        .modifier
                        .unwrap_or_else(|| world.property(id, prop_id, PropertyValue::Modifier)),
                    current: s.current,
                    regen: s.regen,
                    combat_regen: s.combat_regen,
                }
            })
            .collect()
    };
    let own = if c.has_stats { elements(&c.stats, 0) } else { Vec::new() };
    let heroic = elements(&c.heroic_stats, 1000);
    let party = elements(&c.heroic_party_stats, 2000);
    paragon_core::world::properties::save::load(world, id, &own, &heroic, &party); // CALL 0x0071EDE2
    // The saved modifiers hold the unconditional passives and not the conditional ones; the equipment's on-equips
    // below put those on for the hands (#303).
    if c.has_stats {
        paragon_core::game::abilities::passives::properties_loaded(world, id);
        // The level-up flag (+0xB84) from the points the stats brought, as the restore's UpdateCanLevelUp does
        // (0x006BE980).
        paragon_core::world::properties::update_can_level_up(world, id);
    }
}

fn restore_inventory(game: &mut Game<'_>, id: u32, c: &SavedCreature) {
    for item in c.equipment.as_deref().unwrap_or(&[]) {
        // `SlotItemLocation::PositionToLocation` (0x00797420): the Position's x and y truncated to the slot and the
        // weapon set.
        let [x, y, _] = item.position.unwrap_or_default();
        let (slot, set) = position_to_location(Vec2::new(x, y)); // 0x00797420
        restore_item(game, id, item, Holding::Slot { slot, set });
    }
    // Made ammunition is never saved: the equipment's adds make it again.
    paragon_core::game::items::make_ammo(game, id);
    if !membership::in_pool(game.world, id) && id != game.world.hero() {
        super::load_inventory(
            game,
            id,
            c.backpack.as_deref(),
            c.plot_items.as_deref(),
            c.money,
            c.max_items,
            c.recipes.as_deref(),
        );
    }
    if let Some(category) = c.treasure_category
        && let Some(cd) = game.world.creature_mut(id)
    {
        cd.profile.treasure_category = category;
    }
    load_appearance(game, id, &c.appearance);
}

/// `CAppearance::LoadFromStruct` (0x0074A890), reached after the equipment's and the inventory's loads (0x006BF007 in
/// `CCCreature::LoadFromStruct` 0x006BE980): each field read only where the save has it.
fn load_appearance(game: &mut Game<'_>, id: u32, a: &SavedAppearance) {
    let data = game.tables;
    if let Some(kind) = a.kind {
        if let Some(m) = game.world.model_state_mut(id) {
            m.appearance = kind;
        }
        // Sized before the saved gender is set (`SizeFromAprBase` 0x00748A40 at 0x0074A8F7, `SetGender` at 0x0074A99A
        // below): the height is the gender's the creature had before the load, its template's.
        paragon_core::world::creature::appearance::size_from_apr_base(game.world, data, id);
        // 0x0074A8FC: with the type read, the original type is the Appearance column (0x052BEA01) of the races table
        // (table 5) at the appearance's +0x54, else 0 means the type itself (`SetOriginalType`, CALL
        // 0x0074A8F7..0x0074A931). +0x54 is the creature's race: `CCCreature::SetRacialType` (0x006A7D50) writes the
        // stats' race and `SetUnk54` together, and the save's race is read before the appearance (CCCreature.cpp:13432
        // to 13436 before :13485).
        if let Some(cd) = game.world.creature_mut(id) {
            let from_race = data
                .m2da_int(RACES_TABLE, "Appearance", cd.identity.race, "")
                .filter(|&t| t != 0);
            cd.original_appearance = Some(from_race.unwrap_or(kind));
        }
    }
    // `CAppearance::SetGore` (0x00747C40) keeps the gore between 0 and 1, and not a number is 1.
    if let Some(gore) = a.gore {
        game.world.set_gore(id, gore); // CALL 0x0074A9D1
    }
    let Some(cd) = game.world.creature_mut(id) else {
        return;
    };
    // SavegameAppearanceOriginalType (16327, the appearance's +0x5A): what SetAppearanceType(-1) goes back to, so a
    // creature saved shapechanged turns back into itself when the shape's effect is removed after a load. A saved 0 is
    // not stored (`JZ` at 0x0074A965).
    if let Some(original) = a.original.filter(|&t| t != 0) {
        cd.original_appearance = Some(original);
    }
    // `CAppearance::SetGender` (CALL 0x0074A99A): 1 to 3 are kept, any other gender is 1.
    if let Some(gender) = a.gender {
        cd.identity.gender = paragon_core::world::creature::appearance::set_gender(gender);
    }
    if let Some(decapitated) = a.decapitated {
        cd.decapitated = decapitated;
    }
    // The heraldry list (0x3FC6) over what the equips wrote, one byte each (`GetListElementByte`).
    if let Some(heraldry) = &a.heraldry {
        let heraldry: Vec<u8> = heraldry.iter().map(|&h| h as u8).collect();
        cd.slot_looks.load_from_struct(&heraldry);
    }
    // A head-morph name the save holds (0x3FC8) through `SetMorphName` (0x0074AAF6); an empty one leaves the name it has
    // (the length test at 0x0074AAC8).
    if let Some(morph_name) = a.morph_name.as_deref().filter(|m| !m.is_empty()) {
        cd.morph_name = paragon_core::animation::character::set_morph_name(morph_name).to_owned();
    }
}
