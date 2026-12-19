//! Creature records, including equipment, properties, and quickbars.

use super::items::item_of;
use super::{
    effects_of, is_active, object_pose, partition_items_of, saved_event_script, script_variable_table_write_to_save,
};
use crate::save::savecommand::Live;
use paragon_core::world::World;
use paragon_formats::save::{Quickslot, SavedAppearance, SavedCreature, SavedItem, Stat};

/// A save element as the record keeps it: what the property's `WriteToSave` wrote (core's
/// `world::properties::save::write_to_save`), its index the list's. Simple properties omit `Modifier` so new-game
/// saves write `SMPL` rather than `ATTR`.
fn stat_of(
    world: &World,
    owner: u32,
    offset: i32,
    saved: paragon_core::world::properties::property::SavedProperty,
) -> Stat {
    let modifier =
        paragon_core::save::worker::property_has_modifier(world, owner, offset + saved.index).then_some(saved.modifier);
    Stat {
        property: saved.index,
        base: Some(saved.base),
        modifier,
        current: saved.current,
        regen: saved.regen,
        combat_regen: saved.combat_regen,
    }
}

/// A creature's quick bars as the writer 0x0062B1E0 puts them (`paragon_core::gui::quickbar::save_quickbars`).
pub fn quickslots_of(world: &World, id: u32) -> Vec<Quickslot> {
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

pub(in crate::save::capture) fn creature_of(
    world: &World,
    id: u32,
    hero: bool,
    live: Live<'_>,
) -> Option<SavedCreature> {
    creature_of_with_commands(world, id, hero, live, true)
}

pub(in crate::save::capture) fn creature_of_with_commands(
    world: &World,
    id: u32,
    hero: bool,
    live: Live<'_>,
    save_commands: bool,
) -> Option<SavedCreature> {
    use paragon_core::game::party::{follower_info, membership};

    let o = world.get(id)?;
    let place = world.place(id)?;
    let appearance = world.model_state(id)?.appearance;
    let held = world.holdings(id)?;
    let standing = world.standing(id)?;
    // `CCCreature::SaveToStruct` (0x006B2470): a creature's record alone.
    let c = world.creature(id)?;
    let state = world.script_state(id)?;
    let effects = world.effects(id)?;
    let abilities = world.abilities(id)?;
    let own_properties = world.properties(id)?;
    let headers = world.minimized_headers(id);
    let modules = world.module_history(id);

    let set = c.gear.active_weapon_set;
    let equipment: Vec<SavedItem> = held
        .equipped
        .iter()
        .map(|(&slot, &item)| (slot, set, item))
        .chain(held.weapon_sets.iter().map(|(&(s, slot), &item)| (slot, s, item)))
        .filter_map(|(slot, s, item)| item_of(world, item, world.item(item)?, [slot as f32, s as f32, 0.0]))
        .collect();
    let pooled = membership::in_pool(world, id) || id == world.hero();
    let (plot_items, backpack) = if pooled {
        (Vec::new(), Vec::new())
    } else {
        partition_items_of(world, &held.inventory)
    };
    let (commands, current_command, current_subactions) = if save_commands {
        crate::save::savecommand::commands_of(world, id, live)
    } else {
        (Vec::new(), None, None)
    };
    let [talents, spells, skills] = paragon_core::game::abilities::lists::saved_lists(abilities);
    // The bar shown, the lock and the auto level-up, the writer 0x0062B1E0's, with party data only.
    let quickbar = paragon_core::gui::quickbar::save_quickbars_state(world, id);
    // The properties as `CCCreatureStats::SaveToStruct` 0x0071BA40 writes them (its passives taken off for its weapon
    // condition and put on for none), then the three lists `CreatureProperties::WriteToSave` 0x00797000 fills from
    // them.
    let written = world.with_tables(|data| {
        paragon_core::game::abilities::passives::saved_properties(
            data.unwrap_or(&paragon_core::game::NoTables),
            abilities,
            own_properties,
        )
    });
    let properties = paragon_core::world::properties::save::write_to_save(world, &written, hero);
    let stats_of = |offset: i32, list: Vec<paragon_core::world::properties::property::SavedProperty>| -> Vec<Stat> {
        list.into_iter().map(|s| stat_of(world, id, offset, s)).collect()
    };
    let (position, orientation) = object_pose(world, id, o, place);
    let appearance_kind = (appearance > 0).then_some(appearance);
    Some(SavedCreature {
        plot_giver: Some(standing.map_marker.plot_giver),
        id: Some(id),
        template: Some(o.resref.clone()),
        tag: Some(o.tag.clone()),
        position: Some(position),
        orientation: Some(orientation),
        interaction_radius: Some(place.interaction_radius),
        active: Some(is_active(world, id)),
        follower_state: Some(membership::follower_state(world, id)),
        event_script: Some(saved_event_script(Some(state))),
        name_strref: o.name.strref.map(|r| r as u32),
        name: o.name.text.clone(),
        immortal: Some(standing.protection.immortal != 0),
        plot: Some(standing.protection.plot),
        // A group not given is the constructor's -1 (0x00699670, +0x3C0), as the core reads it.
        group: Some(standing.allegiance.group),
        team: Some(standing.allegiance.team),
        race: Some(c.identity.race),
        rank: Some(c.profile.rank),
        // `CCCreature::SaveToStruct` (0x006B2470): the importance +0xCF8 as 0x3F87 (0x006B24CB), NoPermDeath +0xBD8 as
        // 0x4060 (0x006B2F23).
        importance: Some(c.profile.importance),
        no_perm_death: Some(c.profile.no_permanent_death),
        // The corpse's clock (+0xC88, ms) and its body bag (+0x790), kept as the engine saves them (SAVES.md "Dead
        // creatures").
        time_since_death: Some(c.decay.dead_ms as i32),
        body_bag_id: c.corpse.body_bag,
        stealth: Some(c.concealment.stealth_mode),
        ghost: Some(c.controller.ghost as u8),
        is_statue: Some(c.statue.is_statue),
        treasure_category: Some(c.profile.treasure_category),
        can_change_equipment: Some(c.gear.can_change_equipment),
        show_as_ally_on_map: Some(c.ally_marker.show_as_ally_on_map),
        // The folded headers (+0x70C, +0x728), each list resized to the creature's and filled in its order (0x006B2C72
        // to 0x006B2E02); a creature that has folded none writes both empty.
        minimized_skill_headers: Some(headers.map_or_default(|h| h.skills.clone())),
        minimized_talent_headers: Some(headers.map_or_default(|h| h.talents.clone())),
        items_scaled: Some(c.items_scaled),
        can_level_up: Some(0),
        // The controllable byte +0x7F9 as 0x404A (0x006B28BC), as `ForScript_SetControllable` left it.
        controllable: Some(c.control.controllable),
        interactive: Some(paragon_core::world::interact::interactive(standing)),
        trackable: Some(c.concealment.trackable != 0),
        non_party: Some(membership::is_non_party_follower(world, id)),
        // The record's fields, 0, 0 and 1 for a creature with none (0x006B2470).
        follower_substate: Some(follower_info::for_script_get_follower_sub_state(world, id)),
        follower_locked: Some(follower_info::for_script_is_follower_locked(world, id)),
        follower_follow: Some(follower_info::for_script_get_follow_party_leader(world, id)),
        // The heartbeat's interval +0xC98 as 0x405B, written whether or not it beats (`SetFloat` after the `HasField`
        // of DAODecomp `CCCreature.cpp`:9746): 0 for a creature with none, as the constructor and EndHeartbeat leave it.
        heartbeat_interval: Some(c.heartbeat.unwrap_or(0.0)),
        roam_radius: Some(c.roam_radius),
        roam_center: Some(c.roam.as_ref().map_or([0.0; 3], |r| r.position.to_array())),
        // The pool reference (+0xB60): the name (0x405E) is the resource's, with its extension, as the exe's CreatePool
        // keeps it.
        pool_name: Some(c.pool.as_ref().map_or_default(|p| p.name.clone())),
        pool_available: c.pool.as_ref().map(|p| p.available),
        // SaveToStruct (0x006B24E1) tests Combatant (+0xBD4). An untouched property
        // set still needs the stats struct to carry abilities, modes and quickbars.
        // Also retain records already present in the file, including noncombatant NPCs.
        has_stats: c.profile.combatant == 0 || c.has_saved_stats,
        spells,
        talents,
        skills,
        // In the order switched on, as the exe keeps and saves them.
        modal_abilities: c.modal.clone(),
        stats: stats_of(0, properties.own),
        heroic_stats: stats_of(1000, properties.heroic),
        // The party-wide properties (ids 2000 and up, SavegameHeroicPartyStatList 16352): the hero's record's alone.
        heroic_party_stats: stats_of(2000, properties.party),
        quickslots: super::quickslots_of(world, id),
        has_quickbar: quickbar.is_some(),
        current_quickbar: Some(quickbar.map_or(0, |q| q.current)),
        quickbar_locked: Some(quickbar.is_some_and(|q| q.locked)),
        auto_level_up: Some(quickbar.map_or(0, |q| q.auto_level_up)),
        // The module list (0x3FD3) and the override list (0x3FD4) as the creature stores them; the module being played
        // is added where the save is written (`savewrite::metadata`, `SaveQuickbars` 0x0062B1E0).
        module_names: Some(modules.map_or_default(|m| m.names.clone())),
        module_overrides: Some(modules.map_or_default(|m| m.overrides.clone())),
        appearance: SavedAppearance {
            kind: appearance_kind,
            gender: Some(c.identity.gender),
            // The appearance's original row (+0x5A, SavegameAppearanceOriginalType 16327, written always by
            // 0x00748E90): as SetAppearanceType last made it, else the row itself. [I] That +0x5A starts as the
            // template's row (the template load's write of it is not read).
            original: c.original_appearance.or(appearance_kind),
            // `GetCreatureGoreLevel` (0x00748F24): 0 with the client's gore option off.
            gore: Some(world.gore_level(id)),
            // 0x00748F50: the appearance's +0x5D byte.
            decapitated: Some(c.decapitated),
            // 0x00748FD2: `GetSlotHeraldry(0..6)` into a list resized to 7.
            heraldry: Some(c.slot_looks.saved_heraldry().iter().map(|&h| i32::from(h)).collect()),
            // 0x00748FD5 to 0x00749003: the head-morph name (+0x1C8), not written where it is "Head_Morph"; the
            // record's "" is the field as the save's making left it.
            morph_name: Some(
                paragon_core::animation::character::saved_morph_name(&c.morph_name)
                    .unwrap_or_default()
                    .to_owned(),
            ),
        },
        equipment_set: Some(set),
        equipment: Some(equipment),
        // A pool member's backpack is the party's: kept once, with the party.
        backpack: Some(backpack),
        // A plot item of a creature (a key it carries) is in its plot list, as the party's are.
        plot_items: Some(plot_items),
        money: Some(if pooled { 0 } else { held.purse.money }),
        // CCCreature::SaveToStruct (0x006B2470) calls Inventory::Save (0x0073FC70) only outside the pool.
        max_items: (!pooled).then_some(held.purse.max_slots),
        recipes: (!pooled).then(|| held.recipes.clone()),
        effects: effects_of(effects),
        vars: script_variable_table_write_to_save(&state.locals), // CALL 0x006980E8
        morph: Vec::new(),
        // SavegamePlayerSoundSet (16951): the creature's set (+0x96C).
        sound_set: Some(paragon_core::world::creature::set_sound_set::sound_set(world, id).to_owned()),
        default_sound_set: world.creature(id).map(|c| c.voice.default_sound_set.clone()),
        // SavegameCreatureClassRankList (16464): the class list (+0x544) in its order, class and rank
        // (`SaveSchema::AddCreatureCommonFields` 0x006B7A30).
        class_ranks: Some(c.class_ranks.clone()),
        commands,
        current_command,
        current_subactions,
        tactics: crate::save::savecommand::tactics_of(world, id),
        // The portrait record (+0x598), all seven floats as the creature holds them (0x006B2AE1 to 0x006B2C11): what a
        // load, an import or character creation gave it, the constructor's for one nothing has written.
        portrait: paragon_core::world::creature::portrait::saved_portrait(world, id),
        // The next animation (+0x140, `CCObject::SaveToStruct` 0x00697EE0 at 0x00697FB2) is the drawn creature's clip
        // set's, out of the world this reads: laid over the record by [`super::LoopingNow`].
        looping_animation: None,
    })
}
